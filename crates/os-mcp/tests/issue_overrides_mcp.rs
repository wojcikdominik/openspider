//! Angepasste Issues in den Antworten des MCP-Servers (UI-151, AGENT-013).
#[path = "tools_support.rs"]
mod support;

use os_export::Format;
use os_model::{CrawlConfig, IssueOverride, IssuePriority, IssueType};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

fn base_config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    cfg.http.throttle_on_429 = false;
    cfg.robots.retries = 0;
    cfg.robots.retry_delay_s = 0;
    cfg
}

async fn list(client: &Client, id: &str) -> Vec<Value> {
    client
        .call("list_issues", json!({"crawl_id": id, "limit": 500}))
        .await
        .summary()["issues"]
        .as_array()
        .unwrap()
        .clone()
}

// spec: UI-151, AGENT-013
#[tokio::test]
async fn list_issues_uses_the_overrides_stored_in_the_crawl_like_the_export() {
    let world = World::new();
    let stored = world.add("out-basic-site", "/", base_config(), 1).await;
    let client = world.client().await;
    let before = list(&client, &stored.id).await;
    assert!(before.len() >= 3, "{before:?}");
    let off = before[0]["id"].as_str().unwrap().to_string();
    let moved = before
        .iter()
        .rev()
        .find(|i| i["type"] != "Issue" || i["priority"] != "High")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(off, moved);

    // Nur das Profil in der Crawl-Datei ändert sich, ohne neue Crawl-Analyse.
    let path = world.dir.path().join(format!("{}.ospider", stored.id));
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let mut cfg = file.config().unwrap();
    cfg.issues.overrides = vec![
        IssueOverride {
            id: off.clone(),
            enabled: Some(false),
            ..IssueOverride::default()
        },
        IssueOverride {
            id: moved.clone(),
            issue_type: Some(IssueType::Issue),
            priority: Some(IssuePriority::High),
            ..IssueOverride::default()
        },
    ];
    file.set_config(&cfg).unwrap();
    drop(file);

    let after = list(&client, &stored.id).await;
    assert_eq!(after.len(), before.len() - 1);
    assert!(!after.iter().any(|i| i["id"] == off.as_str()));
    let row = after.iter().find(|i| i["id"] == moved.as_str()).unwrap();
    assert_eq!(row["type"], "Issue");
    assert_eq!(row["priority"], "High");

    let tmp = tempfile::tempdir().unwrap();
    os_export::catalog::bulk_issues::export(&stored.fx.file, &cfg, tmp.path(), Format::Csv)
        .unwrap();
    let overview = Table::read(&tmp.path().join("issues").join("issues_overview.csv"));
    let names: Vec<&str> = after.iter().map(|i| i["name"].as_str().unwrap()).collect();
    let column = overview.col("Issue Name");
    let exported: Vec<&str> = overview.rows.iter().map(|r| r[column].as_str()).collect();
    assert_eq!(names, exported, "gleiche Menge und Reihenfolge");

    // Die Kurzliste der Übersicht nimmt dieselbe Einstufung.
    let top = client
        .call("crawl_overview", json!({"crawl_id": stored.id}))
        .await;
    let top = top.summary()["top_issues"].to_string();
    assert!(!top.contains(&off), "{top}");
    client.cancel().await;
}
