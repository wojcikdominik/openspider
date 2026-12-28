//! Eigene Prompts während des Crawls (04 INTEG-162; 08 AI-020, AI-039): die KI-Warteschlange gegen den ai-mock. Die Seiten meldet der
//! Test so, wie die Engine sie meldet.
mod prompts_support;

use std::sync::Arc;
use std::time::Duration;

use os_ai::run::{DecisionQueue, EnvFactory, RunEnv};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueSession, AiQueueStart, PageAiFields};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use prompts_support::cs::rs::d01::RESPONSES;
use prompts_support::*;
use serde_json::json;

fn fields(id: i64) -> PageAiFields {
    PageAiFields {
        url_id: id,
        url: address(id),
        content_class: "html".into(),
        status_code: Some(200),
        ..PageAiFields::default()
    }
}

fn begin(
    b: &Bench,
    env: &RunEnv,
    cfg: &CrawlConfig,
    resumed: bool,
) -> Option<Arc<dyn AiQueueSession>> {
    let env = env.clone();
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    let ids: Vec<i64> = b.pages.iter().map(|p| p.url_id).collect();
    let session = DecisionQueue::new(factory).begin(AiQueueStart {
        crawl_file: b.path.clone(),
        config: cfg.clone(),
        resumed,
        owner_kind: "app",
        existing: resumed.then(|| {
            Arc::new(move |_: &std::path::Path, _: &CrawlConfig| {
                Ok(ids.iter().copied().map(fields).collect())
            }) as os_model::ai::hook::PageLoader
        }),
    })?;
    session.prompt_pages(reader(b.pages.clone()));
    Some(session)
}

// spec: INTEG-162
// spec: AI-039
#[tokio::test]
async fn prompts_run_while_crawling_and_wait_for_the_written_page() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("p", json!({}))]);
    let set = |sql: &str| {
        let f = CrawlFile::open(&b.path, OpenMode::ReadWrite).unwrap();
        f.conn().execute_batch(sql).unwrap();
    };
    set("UPDATE urls SET status_code = NULL WHERE id = 2");
    let session = begin(&b, &b.env(), &cfg, false).unwrap();
    for id in 1..=3 {
        session.page(fields(id));
    }
    let mut other = fields(1);
    other.status_code = Some(404);
    session.page(other);
    b.mock
        .until("zwei Seiten", |_| b.mock.posts(RESPONSES).len() == 2)
        .await;
    set("UPDATE urls SET status_code = 200 WHERE id = 2");
    b.mock
        .until("dritte Seite", |_| b.mock.posts(RESPONSES).len() == 3)
        .await;
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
    assert_eq!(b.mock.log().len(), 3);
}

// spec: AI-039
#[tokio::test]
async fn without_automatic_runs_or_prompts_nothing_is_sent() {
    let b = Bench::new(three()).await;
    let mut cfg = config(&[prompt("p", json!({}))]);
    cfg.ai.auto_run = os_model::config::DefaultOn(false);
    cfg.ai.store_inputs = os_model::config::DefaultOn(false);
    assert!(begin(&b, &b.env(), &cfg, false).is_none());
}

// spec: INTEG-165
// Die Segmente stehen erst nach der Analyse fest: während des Crawls läuft nur der Prompt ohne Segment.
#[tokio::test]
async fn a_prompt_with_a_segment_waits_until_after_the_crawl() {
    let b = Bench::new(three()).await;
    let mut cfg = config(&[
        prompt("a", json!({"segment": "Auswahl"})),
        prompt("b", json!({})),
    ]);
    cfg.segments.list = vec![os_model::config::SegmentConfig {
        name: "Auswahl".into(),
        ..Default::default()
    }];
    let session = begin(&b, &b.env(), &cfg, false).unwrap();
    for id in 1..=3 {
        session.page(fields(id));
    }
    session.end(AiQueueEnd::Drain).await;
    assert!(b.results(&cfg, 0).is_empty());
    assert_eq!(b.statuses(&cfg, 1), ["Success"; 3]);
    assert_eq!(b.mock.posts(RESPONSES).len(), 3);
}

// spec: AI-020
#[tokio::test]
async fn pause_keeps_open_entries_and_resume_sends_exactly_those() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("p", json!({}))]);
    b.mock.hold("openai", 1).await;
    let session = begin(&b, &b.env(), &cfg, false).unwrap();
    for id in 1..=3 {
        session.page(fields(id));
    }
    b.mock
        .until("gehalten", |_| b.mock.held(RESPONSES) == 1)
        .await;
    let end = session.end(AiQueueEnd::Paused);
    b.mock.release("openai", 1).await;
    end.await;
    assert_eq!(b.statuses(&cfg, 0), ["Success", "Pending", "Pending"]);
    assert_eq!(b.mock.posts(RESPONSES).len(), 1);

    let session = begin(&b, &b.env(), &cfg, true).unwrap();
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
    assert_eq!(b.mock.posts(RESPONSES).len(), 3);
    let runs: i64 = b
        .file()
        .conn()
        .query_row("SELECT COUNT(*) FROM ai_runs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(runs, 2, "Hilfslauf und eine fortgesetzte Zeile");
}

// spec: AI-020
#[tokio::test]
async fn aborting_drops_the_running_request_and_its_reservation() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("p", json!({}))]);
    b.mock.hold("openai", 1).await;
    let session = begin(&b, &b.env(), &cfg, false).unwrap();
    session.page(fields(1));
    b.mock
        .until("gehalten", |_| b.mock.held(RESPONSES) == 1)
        .await;
    tokio::time::timeout(Duration::from_secs(20), session.end(AiQueueEnd::Abort))
        .await
        .expect("wartet nicht auf die Antwort");
    assert_eq!(b.statuses(&cfg, 0), ["Pending"]);
    assert!(b.log().is_empty());
}

// spec: AI-012
#[tokio::test]
async fn a_confirmation_during_the_crawl_releases_waiting_prompts() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("p", json!({}))]);
    let mut env = b.env();
    env.threshold = os_model::budget::MicroUsd(1);
    let session = begin(&b, &env, &cfg, false).unwrap();
    for id in 1..=3 {
        session.page(fields(id));
    }
    for _ in 0..3000 {
        if os_ai::run::queue::awaiting_confirmation(&b.path) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(b.mock.log().len(), 0);
    assert!(os_ai::run::confirm_running(&b.path));
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
}
