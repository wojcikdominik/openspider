//! `suggest_metadata` im MCP-Server der App (10 AGENT-030): dieselben Vorschläge wie „Vorschläge erzeugen“ in der App.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use os_ai::tasks::suggest::Element;
use os_store::ai::suggestions::{self as store, ElementRecord};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

/// Einträge ohne Angaben, die je Lauf verschieden sind.
fn stored(path: &std::path::Path, element: Element) -> Vec<ElementRecord> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut rows = store::load_all(file.conn(), element.id()).unwrap();
    for r in &mut rows {
        (r.request_id, r.generated_at, r.run_id) = (None, None, None);
    }
    rows
}

// spec: AGENT-030
// spec: AI-070 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn suggestions_over_mcp_match_the_run_of_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 1);
    grant(&app, &Element::ALL);
    let own = dir.path().join("app.ospider");
    crawl(&own, Inputs::Stored);
    let id = CrawlFile::open(&own, OpenMode::ReadOnly)
        .unwrap()
        .meta()
        .unwrap()
        .crawl_id
        .to_string();
    let crawls = &app.config().paths.crawls;
    std::fs::create_dir_all(crawls).unwrap();
    let path = crawls.join(format!("{id}.ospider"));
    std::fs::copy(&own, &path).unwrap();
    let mut settings = os_app::mcp::load(&app).unwrap();
    settings.classes = os_mcp::permissions::ALL_CLASSES.into();
    let server = os_app::mcp::server(&app, settings).unwrap();

    open_in(&app, &own);
    for (element, task) in [
        (Element::Title, "suggest-title"),
        (Element::MetaDescription, "suggest-meta"),
    ] {
        let sent = mock.responses().len();
        let args = json!({"tasks": [task], "confirmed": true});
        let op = call(&app, "ai.suggestRun", args).await.unwrap();
        let result = result_of(&app, &op).await;
        let by_app = mock.responses().len() - sent;
        let args = json!({"crawl_id": id, "element": element.id(), "confirm": true});
        let answer = server.call("suggest_metadata", args.as_object().cloned());
        let answer: Value = serde_json::to_value(answer.await).unwrap();
        assert_eq!(answer["isError"], json!(false), "{answer}");
        assert_eq!(mock.responses().len() - sent, 2 * by_app, "{result}");
        let rows = stored(&own, element);
        assert!(!rows.is_empty());
        assert_eq!(stored(&path, element), rows);
        assert!(answer.to_string().contains(first(&rows[0])), "{answer}");
    }
}
