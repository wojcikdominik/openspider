//! Unabhängige Abnahme M4-P02a: eigene Prompts in der KI-Warteschlange während des Crawls (04 INTEG-162; 08 AI-012, AI-014,
//! AI-020). Die Seiten übergibt der Test wie die Engine. Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_p02a_support/mod.rs"]
mod support;

use std::path::Path;
use std::sync::Arc;

use os_ai::run::queue::awaiting_confirmation;
use os_ai::run::{confirm_running, DecisionQueue, EnvFactory, RunEnv};
use os_model::ai::hook::{
    AiQueue, AiQueueEnd, AiQueueSession, AiQueueStart, InputSource, PageAiFields, PageLoader,
};
use os_model::ai::prompts::PromptPage;
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use serde_json::json;
use support::*;

const SUCCESS: &str = "Success";
const PENDING: &str = "Pending";

fn crawled(p: &PromptPage) -> PageAiFields {
    PageAiFields {
        url_id: p.url_id,
        url: format!("https://shop.test/mark-url/{}", p.url_id),
        content_class: "html".into(),
        status_code: Some(200),
        indexable: true,
        page_text: p.page_text.clone(),
        source: InputSource::Parsed,
        ..PageAiFields::default()
    }
}

fn begin(
    env: &RunEnv,
    path: &Path,
    cfg: &CrawlConfig,
    all: &[PromptPage],
    resumed: Option<&[PromptPage]>,
) -> Arc<dyn AiQueueSession> {
    let env = env.clone();
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    let existing = resumed.map(|p| {
        let p: Vec<PageAiFields> = p.iter().map(crawled).collect();
        Arc::new(move |_: &Path, _: &CrawlConfig| Ok(p.clone())) as PageLoader
    });
    let session = DecisionQueue::new(factory)
        .begin(AiQueueStart {
            crawl_file: path.to_path_buf(),
            config: cfg.clone(),
            resumed: resumed.is_some(),
            owner_kind: "app",
            existing,
        })
        .expect("Sitzung");
    session.prompt_pages(reader(all));
    session
}

// spec: INTEG-162
// spec: INTEG-173
// acceptance: independent
// Während des Crawls und danach: dieselben Requests, dieselben Ergebnisse, dieselben Vektoren, derselbe Status je Seite.
#[tokio::test]
async fn results_are_the_same_during_and_after_the_crawl() {
    let mut ps = pages(6);
    ps[1].page_text = Some(String::new());
    ps[2].page_text = None;
    ps[3].page_text = Some("MOCK-FLAG:hate".into());
    let cfg = config(&[
        prompt("a", json!({"prompt": "Zu {{title}}"})),
        embed_prompt("v", json!({})),
        moderation_prompt("m"),
    ]);
    let mut seen = Vec::new();
    for during in [true, false] {
        let mock = Mock::start().await;
        let env = env(&mock);
        let dir = tmp("p02a-same");
        let path = crawl(&dir.0, &ps);
        if during {
            let session = begin(&env, &path, &cfg, &ps, None);
            for p in &ps {
                session.page(crawled(p));
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            session.end(AiQueueEnd::Drain).await;
        } else {
            run(&env, &path, &cfg, &ps).await;
        }
        let mut chat: Vec<String> = mock.posts(RESPONSES).into_iter().map(|r| r.body).collect();
        let mut texts: Vec<String> = mock
            .bodies(EMBEDDINGS)
            .iter()
            .flat_map(embedding_texts)
            .collect();
        let mut checks: Vec<String> = mock
            .posts(MODERATIONS)
            .into_iter()
            .map(|r| r.body)
            .collect();
        chat.sort();
        texts.sort();
        checks.sort();
        let found: Vec<_> = ["a", "v", "m"]
            .iter()
            .map(|id| results(&path, &cfg, id))
            .collect();
        seen.push((chat, texts, checks, found, vectors(&path, "v")));
    }
    assert_eq!(seen[0].3[0].len(), 6);
    assert_eq!(seen[0].3[0][&2].0, "Skipped (empty input)");
    assert_eq!(seen[0].3[0][&3].0, "Skipped (input unavailable)");
    assert_eq!(seen[0], seen[1]);
}

// spec: AI-020
// acceptance: independent
// Pause während eines gehaltenen Requests: Er wird übernommen, nichts Neues geht hinaus, jede gecrawlte Seite hat eine Zeile. Nach dem
// Fortsetzen gehen genau die offenen Einträge und die neuen Seiten hinaus, jeder einmal.
#[tokio::test]
async fn pause_and_resume_send_every_entry_once() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-q-pause");
    let ps = pages(8);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("a", json!({})),
        prompt("b", json!({"prompt": "Zwei."})),
    ]);
    mock.hold("openai", 3).await;
    let session = begin(&env, &path, &cfg, &ps, None);
    for p in &ps[..5] {
        session.page(crawled(p));
    }
    for n in 1..=2 {
        mock.until("Request", |_| mock.posts(RESPONSES).len() == n)
            .await;
        mock.release("openai", 1).await;
    }
    mock.until("Request 3", |_| mock.posts(RESPONSES).len() == 3)
        .await;
    let end = session.end(AiQueueEnd::Paused);
    mock.release("openai", 1).await;
    end.await;
    assert_eq!(mock.posts(RESPONSES).len(), 3);
    let all: Vec<String> = ["a", "b"]
        .iter()
        .flat_map(|id| statuses(&path, &cfg, id))
        .collect();
    assert_eq!(
        all.len(),
        10,
        "je gecrawlter Seite und Prompt eine Zeile: {all:?}"
    );
    assert_eq!(all.iter().filter(|s| *s == SUCCESS).count(), 3);
    assert_eq!(all.iter().filter(|s| *s == PENDING).count(), 7);

    let session = begin(&env, &path, &cfg, &ps, Some(&ps[..5]));
    for p in &ps[5..] {
        session.page(crawled(p));
    }
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 8]);
    assert_eq!(statuses(&path, &cfg, "b"), [SUCCESS; 8]);
    let mut bodies: Vec<String> = mock.posts(RESPONSES).into_iter().map(|r| r.body).collect();
    assert_eq!(bodies.len(), 16);
    bodies.sort();
    bodies.dedup();
    assert_eq!(bodies.len(), 16, "kein Request doppelt");
    assert_eq!(logged(&path).len(), 16);
}

// spec: AI-020
// acceptance: independent
// Abbruch (Schließen, Beenden): Der gehaltene Request gilt als nicht gesendet; Fortsetzen sendet ihn genau einmal neu.
#[tokio::test]
async fn an_aborted_request_is_not_logged_and_sent_again_once() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-q-abort");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    mock.hold("openai", 1).await;
    let session = begin(&env, &path, &cfg, &ps, None);
    ps.iter().for_each(|p| session.page(crawled(p)));
    mock.until("Request 1", |_| mock.held(RESPONSES) == 1).await;
    session.end(AiQueueEnd::Abort).await;
    assert_eq!(logged(&path).len(), 0);
    assert!(!statuses(&path, &cfg, "a").contains(&SUCCESS.to_string()));
    let session = begin(&env, &path, &cfg, &ps, Some(&ps));
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 2]);
    assert_eq!(mock.posts(RESPONSES).len(), 3);
    assert_eq!(logged(&path).len(), 2);
}

// spec: AI-012
// spec: AI-020
// acceptance: independent
// Über der Schwelle wartet der KI-Teil auf „Starten“ und hält das Crawl-Ende nicht auf; nach der Bestätigung gehen alle Einträge
// hinaus, auch die später gecrawlter Seiten.
#[tokio::test]
async fn the_queue_waits_for_the_confirmation_but_not_the_crawl() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    env.threshold = MicroUsd(1);
    let ps = pages(3);
    let cfg = config(&[prompt("a", json!({}))]);
    let dir = tmp("p02a-q-wait");
    let path = crawl(&dir.0, &ps);
    let session = begin(&env, &path, &cfg, &ps, None);
    ps.iter().for_each(|p| session.page(crawled(p)));
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(statuses(&path, &cfg, "a"), ["Pending (confirmation)"; 3]);
    assert_eq!(mock.log().len(), 0);

    let dir = tmp("p02a-q-confirm");
    let path = crawl(&dir.0, &ps);
    let session = begin(&env, &path, &cfg, &ps, None);
    session.page(crawled(&ps[0]));
    for _ in 0..1000 {
        if awaiting_confirmation(&path) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(confirm_running(&path));
    ps[1..].iter().for_each(|p| session.page(crawled(p)));
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 3]);
    assert_eq!(mock.posts(RESPONSES).len(), 3);
}

// spec: AI-012
// acceptance: independent
// Die Schwelle gilt für die Summe des Crawls: Kommen die Seiten einzeln, darf der Lauf nicht unbemerkt über die Schwelle laufen.
#[tokio::test]
async fn the_threshold_counts_the_whole_crawl_not_each_page() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    let ps = pages(12);
    let cfg = config(&[prompt("a", json!({}))]);
    let dir = tmp("p02a-q-sum");
    let path = crawl(&dir.0, &ps);
    let one = os_ai::tasks::prompts::run::estimate_prompts(
        &env,
        &job(
            &path,
            &cfg,
            &ps[..1],
            os_ai::decisions::exec::Selection::Open,
        ),
    )
    .unwrap()[0]
        .estimate
        .expected
        .unwrap();
    // Eine Seite liegt unter der Schwelle, zwölf weit darüber.
    env.threshold = MicroUsd(one.0 * 3);
    let session = begin(&env, &path, &cfg, &ps, None);
    for (n, p) in ps.iter().enumerate() {
        session.page(crawled(p));
        for _ in 0..200 {
            if mock.posts(RESPONSES).len() > n || awaiting_confirmation(&path) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
    session.end(AiQueueEnd::Drain).await;
    let sent = mock.posts(RESPONSES).len();
    assert!(
        sent <= 4,
        "{sent} von 12 Requests ohne Bestätigung, erwartete Kosten über der Schwelle"
    );
}

// spec: INTEG-166
// spec: AI-009
// spec: AI-014
// acceptance: independent
// Ein nicht ausführbarer Prompt wird gemeldet, die übrigen laufen; Meldungen enthalten weder Seiteninhalt noch Schlüssel.
#[tokio::test]
async fn notes_name_the_prompt_but_no_content_and_no_key() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-q-notes");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt(
            "bild",
            json!({"category": "imageGeneration", "name": "P02A-Bild-Prompt"}),
        ),
        prompt("a", json!({})),
    ]);
    mock.scenario("openai", "401", 1).await;
    let session = begin(&env, &path, &cfg, &ps, None);
    ps.iter().for_each(|p| session.page(crawled(p)));
    session.end(AiQueueEnd::Drain).await;
    assert!(statuses(&path, &cfg, "a")
        .iter()
        .all(|s| s.starts_with("Error: 401 ")));
    let notes = os_ai::run::notes().join("\n");
    assert!(notes.contains("P02A-Bild-Prompt"), "{notes}");
    assert!(
        !notes.contains("MARK-TEXT") && !notes.contains(d01::OPENAI_KEY),
        "{notes}"
    );
}
