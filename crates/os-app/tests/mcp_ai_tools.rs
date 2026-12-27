//! KI-Werkzeuge im MCP-Server der App (10 AGENT-030): dieselben Ergebnisse wie „Linkvorschläge“ in der App auf der Website mit
//! 20 Seiten (`tests/fixtures/ai/links`, siehe `ai_link_suggestions.rs`).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use os_app::dto::OpState;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_mcp::server::McpServer;
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::*;

async fn tool(server: &McpServer, name: &str, args: Value) -> Value {
    let answer = server.call(name, args.as_object().cloned()).await;
    serde_json::to_value(answer).unwrap()
}

fn text(answer: &Value) -> String {
    let blocks = answer["content"].as_array().unwrap();
    blocks.iter().map(|b| b["text"].to_string()).collect()
}

// spec: AGENT-030
// spec: AI-090
// spec: AI-018
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn link_suggestions_over_mcp_match_the_run_of_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let home = dir.path().join("home");
    let app = app_with(&home, &mock, true, NO_CONFIRMATION);
    let mut settings = os_app::mcp::load(&app).unwrap();
    settings.classes = os_mcp::permissions::ALL_CLASSES.into();
    let server = os_app::mcp::server(&app, settings).unwrap();

    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    cfg.embeddings.enabled = true;
    let fx = crawl_fixture_with("ai/links", "http://www.links.test/", cfg, test_deps()).await;
    fx.file.checkpoint_and_truncate().unwrap();
    let id = fx.file.meta().unwrap().crawl_id.to_string();
    drop(fx.file);
    let crawls = &app.config().paths.crawls;
    std::fs::create_dir_all(crawls).unwrap();
    let path = crawls.join(format!("{id}.ospider"));
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    open_in(&app, &path);
    let run = |name: &'static str, args: Value| {
        let app = app.clone();
        async move {
            let handle = call(&app, name, args).await.unwrap();
            let op = wait_op(&app, &handle).await;
            assert_eq!(op.state, OpState::Done, "{name}: {op:?}");
        }
    };
    let grant = || async {
        call(&app, "ai.costBudget", Value::Null).await.unwrap();
        let status = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
        let rows = status["requests"].as_array().unwrap();
        let keys: Vec<Value> = rows.iter().map(|r| r["row"]["key"].clone()).collect();
        let args = json!({ "grant": keys });
        call(&app, "ai.consentGrant", args).await.unwrap();
    };
    run("analysis.start", json!({"steps": null})).await;
    grant().await;
    run(
        "ai.semanticRun",
        json!({"tasks": ["embedding"], "confirmed": true}),
    )
    .await;

    let start = std::time::Instant::now();
    loop {
        let active: Vec<String> = app
            .ops()
            .active_statuses()
            .iter()
            .map(|op| op.label_key.to_string())
            .collect();
        if active.is_empty() {
            break;
        }
        let waited = start.elapsed();
        assert!(waited < std::time::Duration::from_secs(60), "{active:?}");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let before = mock.log().len();
    let name = "internal_link_suggestions";
    let refused = tool(&server, name, json!({ "crawl_id": id })).await;
    assert_eq!(refused["isError"], json!(true), "{refused}");
    assert!(text(&refused).contains("consent required"), "{refused}");
    call(&app, "ai.linksPlan", json!({})).await.unwrap();
    grant().await;
    let estimate = tool(&server, name, json!({ "crawl_id": id })).await;
    assert_eq!(estimate["isError"], json!(false), "{estimate}");
    assert!(text(&estimate).contains("confirmation_required"));
    assert_eq!(mock.log().len(), before, "noch nichts gesendet");

    // Dieselben Zahlen wie `weak_pages_get_checked_suggestions_and_a_second_run_sends_nothing`.
    let done = tool(&server, name, json!({"crawl_id": id, "confirm": true})).await;
    assert_eq!(done["isError"], json!(false), "{done}");
    assert_eq!(mock.log().len(), before + 8);
    let shown = text(&done);
    assert!(shown.contains("dichtes Zelt"), "{shown}");
    let list = call(&app, "ai.linksList", Value::Null).await.unwrap();
    assert_eq!(list["counts"]["all"], 4, "{list}");
    for row in list["rows"].as_array().unwrap() {
        assert!(shown.contains(row["anchor"].as_str().unwrap()), "{row}");
    }
}

// spec: AGENT-030
// spec: AGENT-020
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_operation_of_the_app_answers_busy() {
    let (_dir, _mock, app, path) = setup(NO_CONFIRMATION).await;
    let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly).unwrap();
    let id = file.meta().unwrap().crawl_id.to_string();
    drop(file);
    let mut settings = os_app::mcp::load(&app).unwrap();
    settings.classes = os_mcp::permissions::ALL_CLASSES.into();
    let server = os_app::mcp::server(&app, settings).unwrap();
    let crawls = &app.config().paths.crawls;
    std::fs::create_dir_all(crawls).unwrap();
    std::fs::copy(&path, crawls.join(format!("{id}.ospider"))).unwrap();
    let (free, wait) = tokio::sync::oneshot::channel::<()>();
    let op = app.ops().spawn("op-ai-decisions", true, move |_, _| {
        Box::pin(async move {
            let _ = wait.await;
            Ok(Value::Null)
        })
    });
    let args = json!({ "crawl_id": id });
    let answer = tool(&server, "run_decisions", args.clone()).await;
    let code = &answer["structuredContent"]["error"]["code"];
    assert_eq!(code, "busy", "{answer}");
    free.send(()).unwrap();
    wait_op(&app, &serde_json::to_value(op).unwrap()).await;
    let answer = tool(&server, "run_decisions", args).await;
    let code = &answer["structuredContent"]["error"]["code"];
    assert_ne!(code, "busy", "{answer}");
}
