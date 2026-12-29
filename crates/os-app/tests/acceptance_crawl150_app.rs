//! Unabhängige Abnahme CRAWL-150 (App-Befehle): Spalten und Filter in der Tabelle, Zähler in der Übersicht ohne Befund, Einstellungen
//! mit klarer Meldung und Wechsel der Strategie in der Pause. Mit echtem Chromium, Fixture `acceptance-crawl150`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
// acceptance: independent

#[path = "session_common.rs"]
mod common;

use common::*;
use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::{CancelToken, RenderWaitStrategy, RenderingMode};
use serde_json::{json, Value};

const LIMIT: &str = "Render Wait Limit Reached";

/// Crawlt drei Seiten (zwei ruhige, eine mit endloser Abfrage) und öffnet die Datei in der App.
async fn opened(paused: bool) -> (tempfile::TempDir, App) {
    let home = tempfile::tempdir().unwrap();
    let mut c = cfg();
    c.rendering.mode = RenderingMode::JavaScript;
    c.rendering.screenshots.enabled = false;
    c.rendering.wait_strategy = RenderWaitStrategy::NetworkIdle;
    c.rendering.idle_max_s = 2;
    c.limits.max_depth = Some(1);
    let fx = crawl_fixture_with("acceptance-crawl150", "/columns.html", c, test_deps()).await;
    os_analyze::analysis::run_after_crawl(fx.file.path(), &CancelToken::new()).unwrap();
    if paused {
        fx.file.set_meta("state", "Paused").unwrap();
        fx.file
            .set_meta("paused_at", "2026-01-01T00:00:10.000Z")
            .unwrap();
        fx.file.set_meta("ended_at", "").unwrap();
    }
    let path = home.path().join("crawl150.ospider");
    fx.file.save_as(&path).unwrap();
    drop(fx);
    let app = app(home.path());
    open(&app, &path).await;
    (home, app)
}

async fn table(app: &App, filter: &str) -> Vec<Vec<Value>> {
    let columns = ["Address", "Render Wait (ms)", "Render Wait Result"];
    let args = json!({"spec": {"kind": "tab", "tab": "JavaScript", "filter": filter, "search": null, "sort": [], "segment": null, "compare": null}, "columns": columns});
    let mut handle = call(app, "view.open", args.clone()).await;
    for _ in 0..5 {
        if handle["state"] != "building" {
            break;
        }
        if let Some(op) = handle["op"]["opId"].as_str() {
            let _ = app.ops().wait(op).await;
        }
        handle = call(app, "view.open", args.clone()).await;
    }
    let rows = call(
        app,
        "view.rows",
        json!({"viewId": handle["viewId"], "version": handle["version"], "offset": 0, "limit": 100, "columns": columns}),
    )
    .await;
    assert_eq!(rows["columns"], json!(columns));
    rows["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_array().unwrap().clone())
        .collect()
}

// spec: CRAWL-150
// spec: TECH-101
// spec: UI-061
#[tokio::test]
async fn the_javascript_table_shows_the_wait_and_the_overview_counts_the_filter() {
    let (_home, app) = opened(false).await;
    let all = table(&app, "All").await;
    assert_eq!(all.len(), 3);
    for row in &all {
        let limited = row[0].as_str().unwrap().ends_with("/polling.html");
        let want = if limited { "Max Reached" } else { "Idle" };
        assert_eq!(row[2], want, "{row:?}");
    }
    let limited = table(&app, LIMIT).await;
    assert_eq!(limited.len(), 1);
    assert!(limited[0][0].as_str().unwrap().ends_with("/polling.html"));

    let overview = call(&app, "sidebar.overview", json!({})).await;
    let entry = overview["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["tab"] == "JavaScript")
        .unwrap()["filters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == LIMIT)
        .unwrap()
        .clone();
    assert_eq!(
        (&entry["count"], &entry["issue"]),
        (&json!(1), &Value::Null)
    );
    // Kein Befund, in keiner Auswahl des Issues-Tabs.
    for show in ["found", "disabled"] {
        let issues = call(&app, "sidebar.issues", json!({"show": show})).await;
        assert!(issues
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["filter"] != LIMIT));
    }
}

// Strategie und Werte lassen sich in der Pause ändern, der Rendering-Modus nicht; Werte außerhalb der Bereiche werden mit Feld und
// Grenzen abgewiesen und nicht gespeichert.
// spec: CRAWL-150
// spec: CRAWL-077
// spec: CRAWL-126
#[tokio::test]
async fn a_paused_crawl_accepts_another_strategy_but_no_invalid_value() {
    let (_home, app) = opened(true).await;
    let set = |dto: Value| app.dispatch(ctx(), "config.set", dto);
    let mut dto = call(&app, "config.get", Value::Null).await;
    dto["config"]["rendering"]["wait_strategy"] = json!("fixed");
    dto["config"]["rendering"]["idle_max_s"] = json!(20);
    set(dto.clone()).await.expect("Wechsel zu fixed");
    dto["config"]["rendering"]["wait_strategy"] = json!("network_idle");
    set(dto.clone()).await.expect("Wechsel zu network_idle");
    let stored = call(&app, "config.get", Value::Null).await;
    assert_eq!(
        stored["config"]["rendering"]["wait_strategy"],
        "network_idle"
    );
    assert_eq!(stored["config"]["rendering"]["idle_max_s"], 20);

    let mut mode = dto.clone();
    mode["config"]["rendering"]["mode"] = json!("text");
    let err = set(mode).await.unwrap_err();
    assert_eq!(err.field.as_deref(), Some("rendering.mode"));

    for (key, value, min, max) in [
        ("idle_window_ms", 99, "100", "5000"),
        ("idle_max_s", 61, "1", "60"),
        ("idle_ignore_open_s", 0, "1", "60"),
    ] {
        let mut bad = dto.clone();
        bad["config"]["rendering"][key] = json!(value);
        let issues = call(&app, "config.validate", bad.clone()).await.to_string();
        assert!(issues.contains(&format!("rendering.{key}")), "{issues}");
        assert!(issues.contains(min) && issues.contains(max), "{issues}");
        let err = set(bad).await.unwrap_err();
        assert_eq!(
            err.field.as_deref(),
            Some(format!("rendering.{key}").as_str())
        );
    }
    assert_eq!(call(&app, "config.get", Value::Null).await, stored);
}
