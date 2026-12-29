//! Unabhängige Abnahme CRAWL-150 (MCP): Spalten und Filter im Tab „JavaScript“ über `query_urls`, kein Befund in `list_issues`, die
//! Schlüssel sind über `start_crawl` nicht setzbar. Mit echtem Chromium, Fixture `acceptance-crawl150`.
// acceptance: independent

#[path = "tools_support.rs"]
mod support;

use os_model::{RenderWaitStrategy, RenderingMode};
use serde_json::json;
use support::*;

const LIMIT: &str = "Render Wait Limit Reached";

// spec: CRAWL-150
// spec: AGENT-011
// spec: AGENT-013
#[tokio::test]
async fn query_urls_shows_both_columns_and_the_filter() {
    let mut cfg = base_config();
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.screenshots.enabled = false;
    cfg.rendering.wait_strategy = RenderWaitStrategy::NetworkIdle;
    cfg.rendering.idle_max_s = 2;
    cfg.limits.max_depth = Some(1);
    let world = World::new();
    let stored = world
        .add("acceptance-crawl150", "/columns.html", cfg, 150)
        .await;
    let client = world.client().await;
    let columns = ["Address", "Render Wait (ms)", "Render Wait Result"];
    let args = |filter: &str| json!({"crawl_id": stored.id, "tab": "JavaScript", "filter": filter, "columns": columns});

    let (rows, header, total) = query_all(&client, args("All"), 500).await;
    assert_eq!(header, columns);
    assert_eq!(total, 3);
    for row in &rows {
        let limited = cell_text(&row[0]).ends_with("/polling.html");
        assert_eq!(row[2], if limited { "Max Reached" } else { "Idle" });
        let wait = row[1].as_i64().expect("Zahl");
        assert!(wait >= if limited { 2000 } else { 500 }, "{row:?}");
    }

    let (rows, _, total) = query_all(&client, args(LIMIT), 500).await;
    assert_eq!(total, 1);
    assert!(cell_text(&rows[0][0]).ends_with("/polling.html"));

    let issues = client
        .call("list_issues", json!({"crawl_id": stored.id, "limit": 500}))
        .await;
    assert!(!issues.is_error, "{:?}", issues.blocks);
    assert!(issues.summary()["issues"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["filter"] != LIMIT));
    client.cancel().await;
}

// Klarstellung 29.12.2026: „Die Schlüssel sind über MCP nicht setzbar.“
// spec: CRAWL-150
// spec: AGENT-020
#[test]
fn start_crawl_offers_none_of_the_keys() {
    let tools = os_mcp::tools::all();
    let start = tools.iter().find(|t| t.name() == "start_crawl").unwrap();
    let schema = start.input_schema();
    let overrides = &schema["properties"]["overrides"];
    assert_eq!(overrides["additionalProperties"], false);
    let text = overrides.to_string();
    for key in [
        "wait_strategy",
        "idle_window_ms",
        "idle_max_s",
        "idle_ignore_open_s",
    ] {
        assert!(!text.contains(key), "{key}: {text}");
    }
}
