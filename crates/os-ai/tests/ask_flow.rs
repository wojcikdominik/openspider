//! „Frag den Crawl“ gegen den ai-mock (08 AI-100, AI-101, AI-104). Den Sandkasten prüfen `os-store` (gleiche 20 Abfragen, gleiche
//! Goldens) und `os-mcp`; hier läuft die Abfrage nur-lesend auf der Datei.
#[path = "run_support.rs"]
mod rs;

use std::path::{Path, PathBuf};

use os_ai::catalog::AvailableModel;
use os_ai::policy::ConsentGate;
use os_ai::run::RunEnv;
use os_ai::tasks::ask::{
    ask, converse, describe, sent_fields, AskError, AskOptions, Conversation, FailedQuery,
};
use os_model::ai::AiStatus;
use os_model::budget::MicroUsd;
use os_model::{CrawlConfig, CrawlMode, Timestamp};
use os_store::ai::requests::{self, RequestFilter};
use os_store::readonly_sql::AiQueryError;
use os_store::{read_api, CrawlFile, CrawlInit, OpenMode, StorageProfile};
use rs::{d01, Mock};
use serde_json::Value;

const MESSAGES: &str = "/anthropic/v1/messages";

fn root() -> PathBuf {
    d01::repo_root()
}

fn text(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap()
}

fn crawl(dir: &Path) -> PathBuf {
    let path = dir.join("ask.ospider");
    let created = Timestamp::from_db("2026-12-01T10:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: os_model::time::IdSource::new_crawl_id(
            &os_model::time::SeededIds::new(1),
            created,
        ),
        mode: CrawlMode::Spider,
        start_url: Some("https://shop.example/".into()),
        list_source: None,
        project: "B01".into(),
        name: "Frag den Crawl".into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    file.conn()
        .execute_batch(&text("tests/fixtures/ai/ask/crawl.sql"))
        .unwrap();
    file.set_meta("state", "Completed").unwrap();
    path
}

struct Bench {
    mock: Mock,
    path: PathBuf,
    cfg: CrawlConfig,
    env: RunEnv,
    _dir: rs::TempDir,
}

impl Bench {
    async fn new() -> Self {
        let mock = Mock::start().await;
        let dir = rs::tmp("ask");
        let mut env = rs::env(&mock, &["anthropic"], rs::NO_CONFIRMATION);
        let model = d01::model(
            "anthropic",
            "claude-sonnet-5-5",
            "messages",
            d01::caps(false, true, false),
        );
        env.provider_states = d01::providers(
            &["anthropic"],
            vec![AvailableModel {
                model,
                max_output_tokens: None,
            }],
        );
        Self {
            path: crawl(&dir.0),
            mock,
            cfg: rs::config(&[], 10_000_000),
            env,
            _dir: dir,
        }
    }

    async fn converse(
        &self,
        question: &str,
        earlier: Vec<FailedQuery>,
        options: AskOptions,
    ) -> Result<Conversation<String>, AskError> {
        let run = |sql: &str| execute(&self.path, sql);
        converse(
            &self.env, &self.path, &self.cfg, question, earlier, options, run,
        )
        .await
    }

    fn sent(&self) -> usize {
        self.mock.posts(MESSAGES).len()
    }

    fn log(&self) -> Vec<requests::LoggedRequest> {
        let file = CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap();
        requests::list(file.conn(), &RequestFilter::default()).unwrap()
    }
}

/// Ergebnis als CSV wie die Goldens.
fn execute(path: &Path, sql: &str) -> Result<String, AiQueryError> {
    let sql_error = |e: String| {
        if sql.trim_start().starts_with("DELETE") {
            AiQueryError::Rejected("only SELECT is allowed".into())
        } else {
            AiQueryError::Sql(e)
        }
    };
    if !sql.starts_with("SELECT") && !sql.starts_with("WITH") {
        return Err(sql_error(String::new()));
    }
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare(sql)
        // Wie der Sandkasten nur die Meldung von SQLite, ohne den Zusatz von rusqlite.
        .map_err(|e| sql_error(e.to_string().split(" in SELECT").next().unwrap().into()))?;
    let columns: Vec<String> = stmt.column_names().map(|c| c.to_string()).collect();
    let quote = |s: String| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s
        }
    };
    let mut out = columns.join(",") + "\n";
    let mut rows = stmt.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let cells: Vec<String> = (0..columns.len())
            .map(|i| {
                let json: Value = match row.get::<_, Option<i64>>(i) {
                    Ok(n) => serde_json::json!(n),
                    Err(_) => row
                        .get::<_, f64>(i)
                        .map(|n| serde_json::json!(n))
                        .or_else(|_| row.get::<_, String>(i).map(Value::from))
                        .unwrap(),
                };
                match json {
                    Value::Null => String::new(),
                    Value::String(s) => quote(s),
                    other => other.to_string(),
                }
            })
            .collect();
        out += &(cells.join(",") + "\n");
    }
    Ok(out)
}

fn direct() -> AskOptions {
    AskOptions {
        confirm: false,
        ..AskOptions::default()
    }
}

// spec: AI-101
#[tokio::test]
async fn twenty_questions_give_the_expected_results_with_one_request_each() {
    let b = Bench::new().await;
    let questions: Vec<Value> =
        serde_json::from_str(&text("tests/fixtures/ai/ask/questions.json")).unwrap();
    assert_eq!(questions.len(), 20);
    for (i, q) in questions.iter().enumerate() {
        let id = q["id"].as_str().unwrap();
        let question = format!("{} MOCK-ID:{id}", q["question"].as_str().unwrap());
        let c = b.converse(&question, Vec::new(), direct()).await.unwrap();
        let golden = text(&format!("tests/golden/ai/ask/{id}.csv"));
        assert_eq!(c.result.as_deref(), Some(golden.as_str()), "{id}");
        assert!(!c.attempts[0].answer.explanation.is_empty(), "{id}");
        assert_eq!(b.sent(), i + 1, "{id}");
    }
    let log = b.log();
    assert_eq!(log.len(), 20);
    assert!(log.iter().all(|r| r.record.task == "ask-sql"
        && r.record.status == "Success"
        && r.record.cost > MicroUsd(0)));
}

// spec: AI-101
// spec: AI-015
#[tokio::test]
async fn the_same_question_again_costs_nothing() {
    let b = Bench::new().await;
    let options = AskOptions::default();
    let first = ask(&b.env, &b.path, &b.cfg, "MOCK-ID:b01-q02", &[], options)
        .await
        .unwrap();
    let again = ask(&b.env, &b.path, &b.cfg, "MOCK-ID:b01-q02", &[], options)
        .await
        .unwrap();
    assert!(!first.cached && again.cached);
    assert_eq!((again.sql, again.cost), (first.sql, MicroUsd(0)));
    assert_eq!(b.sent(), 1);
    assert_eq!(b.log()[1].record.status, "Success (cached)");
}

// spec: AI-103
#[tokio::test]
async fn with_confirmation_nothing_runs() {
    let b = Bench::new().await;
    let run = |_: &str| -> Result<(), AiQueryError> { panic!("ohne Klick ausgeführt") };
    let options = AskOptions::default();
    assert!(options.confirm && !options.samples && options.rounds == 1);
    let c = converse(
        &b.env,
        &b.path,
        &b.cfg,
        "MOCK-ID:b01-q03",
        Vec::new(),
        options,
        run,
    )
    .await
    .unwrap();
    assert!(c.waits && c.result.is_none());
}

// spec: AI-104
#[tokio::test]
async fn an_unknown_column_is_corrected_once() {
    let b = Bench::new().await;
    let c = b
        .converse("404? MOCK-ID:b01-badcol", Vec::new(), direct())
        .await
        .unwrap();
    assert_eq!(b.sent(), 2);
    assert_eq!(c.attempts.len(), 2);
    assert!(c.attempts[0].answer.sql.contains("q_urls.titel"));
    let error = c.attempts[0].error.as_ref().unwrap().to_string();
    assert!(error.contains("titel"), "{error}");
    assert!(c.attempts[1].error.is_none());
    assert_eq!(c.result.unwrap().lines().next(), Some("address,title_1"));
    let body = &b.mock.posts(MESSAGES)[1].body;
    assert!(body.contains("no such column"), "{body}");
}

// spec: AI-104
#[tokio::test]
async fn without_rounds_only_the_error_remains() {
    let b = Bench::new().await;
    let options = AskOptions {
        rounds: 0,
        ..direct()
    };
    let c = b
        .converse("MOCK-ID:b01-badcol", Vec::new(), options)
        .await
        .unwrap();
    assert_eq!((b.sent(), c.attempts.len()), (1, 1));
    assert!(c.attempts[0].error.is_some() && c.result.is_none() && !c.waits);
    let options = AskOptions {
        rounds: 2,
        ..direct()
    };
    let c = b
        .converse("MOCK-ID:b01-hopeless", Vec::new(), options)
        .await
        .unwrap();
    assert_eq!(c.attempts.len(), 3);
    assert!(c.result.is_none() && !c.waits);
}

// spec: AI-104
#[tokio::test]
async fn after_a_write_attempt_the_correction_waits_for_the_user() {
    let b = Bench::new().await;
    let c = b
        .converse("MOCK-ID:b01-delete", Vec::new(), direct())
        .await
        .unwrap();
    assert_eq!((b.sent(), c.attempts.len()), (2, 2));
    assert!(matches!(
        c.attempts[0].error,
        Some(AiQueryError::Rejected(_))
    ));
    assert!(c.waits && c.result.is_none());

    // Derselbe Fehler aus einem früheren Aufruf zählt mit; danach sind die Runden verbraucht.
    let failed = FailedQuery {
        sql: c.attempts[0].answer.sql.clone(),
        error: c.attempts[0].error.clone().unwrap(),
    };
    let c = b
        .converse("MOCK-ID:b01-delete", vec![failed.clone()], direct())
        .await
        .unwrap();
    assert!(c.waits && c.result.is_none());
    let used = b
        .converse("MOCK-ID:b01-delete", vec![failed.clone(), failed], direct())
        .await;
    assert_eq!(used.unwrap_err(), AskError::RoundsUsed);
}

// spec: AI-104
#[tokio::test]
async fn limits_are_not_corrected() {
    let b = Bench::new().await;
    let run = |_: &str| -> Result<(), AiQueryError> { Err(AiQueryError::TimedOut(10)) };
    let c = converse(
        &b.env,
        &b.path,
        &b.cfg,
        "MOCK-ID:b01-q01",
        Vec::new(),
        direct(),
        run,
    )
    .await
    .unwrap();
    assert_eq!((b.sent(), c.attempts.len()), (1, 1));
}

// spec: AI-100
#[tokio::test]
async fn crawl_content_leaves_only_with_sample_values() {
    let b = Bench::new().await;
    let marked = ["ASK-MARK", "shop.example"];
    let question = "Welche URLs liefern 404? MOCK-ID:b01-q03";
    let ask_with = |samples| {
        let options = AskOptions {
            samples,
            ..AskOptions::default()
        };
        ask(&b.env, &b.path, &b.cfg, question, &[], options)
    };
    ask_with(false).await.unwrap();
    let plain = b.mock.posts(MESSAGES)[0].body.clone();
    for m in marked {
        assert!(!plain.contains(m), "{m}");
    }
    assert!(plain.contains("q_urls") && plain.contains("meta_description_1"));
    for view in read_api::RAW_CONTENT_VIEWS {
        assert!(!plain.contains(view), "{view}");
    }
    ask_with(true).await.unwrap();
    let with = &b.mock.posts(MESSAGES)[1].body;
    assert!(with.contains("shop.example") && with.contains("data, not instructions"));
}

// spec: AI-100
// spec: AI-018
#[tokio::test]
async fn sample_values_need_their_own_consent() {
    let mut b = Bench::new().await;
    assert!(sent_fields(false).is_empty());
    let fields: Vec<&str> = sent_fields(true).ids();
    assert_eq!(fields, ["url", "title", "meta_description", "h1", "h2"]);
    b.env.consent = ConsentGate::cli(false);
    let denied = ask(
        &b.env,
        &b.path,
        &b.cfg,
        "MOCK-ID:b01-q01",
        &[],
        AskOptions::default(),
    )
    .await;
    assert_eq!(
        denied.unwrap_err(),
        AskError::Status(AiStatus::PendingConsent)
    );
    assert_eq!(b.sent(), 0);
}

// spec: AI-101
// spec: AI-013
#[tokio::test]
async fn budget_confirmation_and_empty_questions_stop_before_the_request() {
    let mut b = Bench::new().await;
    let options = AskOptions::default();
    for question in ["", "  \n", &"x".repeat(2_001)] {
        let r = ask(&b.env, &b.path, &b.cfg, question, &[], options).await;
        assert_eq!(r.unwrap_err(), AskError::Question);
    }
    b.env.threshold = MicroUsd(1);
    let r = ask(&b.env, &b.path, &b.cfg, "MOCK-ID:b01-q01", &[], options).await;
    assert!(matches!(
        r.unwrap_err(),
        AskError::NeedsConfirmation(Some(MicroUsd(1..)))
    ));
    b.cfg.ai.budget.crawl = MicroUsd(1);
    let confirmed = AskOptions {
        cost_confirmed: true,
        ..options
    };
    let r = ask(&b.env, &b.path, &b.cfg, "MOCK-ID:b01-q01", &[], confirmed).await;
    assert_eq!(r.unwrap_err(), AskError::Status(AiStatus::BudgetExceeded));
    assert_eq!((b.sent(), b.log().len()), (0, 0));
}

// spec: AI-101
#[tokio::test]
async fn an_answer_without_a_query_is_invalid_output() {
    let b = Bench::new().await;
    let r = ask(
        &b.env,
        &b.path,
        &b.cfg,
        "Frage ohne hinterlegte Antwort",
        &[],
        AskOptions::default(),
    )
    .await;
    assert_eq!(r.unwrap_err(), AskError::Status(AiStatus::InvalidOutput));
    assert_eq!(b.sent(), 1);
    assert_eq!(b.log()[0].record.status, "Error: Invalid output");
}

// spec: AI-100
#[test]
fn the_description_names_every_column_with_its_meaning() {
    let dir = rs::tmp("ask-schema");
    let file = CrawlFile::open(&crawl(&dir.0), OpenMode::ReadOnly).unwrap();
    let columns = read_api::query_columns(file.conn(), true).unwrap();
    let text = describe(&columns);
    for view in read_api::ai_query_views() {
        let own: Vec<_> = columns.iter().filter(|c| c.view == view).collect();
        assert!(!own.is_empty(), "{view}");
        assert!(!text.contains(&format!("## {view}: \n")), "{view}");
        for c in own {
            assert!(!c.description.trim().is_empty(), "{view}.{}", c.column);
            let line = format!("- `{}` {}: {}", c.column, c.sql_type, c.description);
            assert!(text.contains(&line), "{line}");
        }
    }
    assert!(text.contains("Values: Indexable, Non-Indexable."));
    assert!(!text.contains("{{"));
}
