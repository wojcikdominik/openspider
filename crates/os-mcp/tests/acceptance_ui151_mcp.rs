//! Unabhängige Abnahme UI-151 (MCP): `list_issues` (AGENT-013) zeigt dieselbe Einstufung wie der Issues-Export desselben Crawls,
//! `query_urls` erreicht den Filter eines abgeschalteten Issues weiter. Fixture laut Spec: `out-basic-site`.
// acceptance: independent

#[path = "tools_support.rs"]
mod support;

use std::path::PathBuf;

use os_analyze::issues::Issues;
use os_export::catalog::bulk_issues;
use os_export::Format;
use os_model::{CrawlConfig, IssueOverride, IssuePriority, IssueType};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

/// Name, Typ, Priorität, Anzahl in der Reihenfolge der Ausgabe.
type Line = (String, String, String, String);

fn stored_file(world: &World, id: &str) -> PathBuf {
    world.dir.path().join(format!("{id}.ospider"))
}

/// Schreibt die Anpassungen in die gespeicherte Crawl-Datei, ohne neu zu crawlen oder zu analysieren.
fn customise(world: &World, id: &str, overrides: Vec<IssueOverride>) -> CrawlConfig {
    let file = CrawlFile::open(&stored_file(world, id), OpenMode::ReadWrite).unwrap();
    let mut cfg = file.config().unwrap();
    cfg.issues.overrides = overrides;
    file.set_config(&cfg).unwrap();
    cfg
}

fn text(v: &Value) -> String {
    cell_text(v)
}

async fn listed(client: &Client, id: &str, extra: Value) -> (Vec<Value>, Vec<Line>) {
    let mut args = json!({"crawl_id": id, "limit": 500});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    let reply = client.call("list_issues", args).await;
    assert!(!reply.is_error, "{:?}", reply.blocks);
    let issues = reply.summary()["issues"].as_array().unwrap().clone();
    assert_eq!(reply.total(), Some(issues.len() as u64));
    let lines = issues
        .iter()
        .map(|i| {
            (
                text(&i["name"]),
                text(&i["type"]),
                text(&i["priority"]),
                text(&i["urls"]),
            )
        })
        .collect();
    (issues, lines)
}

fn exported(world: &World, id: &str, cfg: &CrawlConfig) -> Vec<Line> {
    let file = CrawlFile::open(&stored_file(world, id), OpenMode::ReadOnly).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    bulk_issues::export(&file, cfg, tmp.path(), Format::Csv).unwrap();
    let t = Table::read(&tmp.path().join("issues").join("issues_overview.csv"));
    let col = |n: &str| t.col(n);
    t.rows
        .iter()
        .map(|r| {
            (
                r[col("Issue Name")].clone(),
                r[col("Issue Type")].clone(),
                r[col("Issue Priority")].clone(),
                r[col("URLs")].clone(),
            )
        })
        .collect()
}

// spec: UI-151
// spec: AGENT-013
// acceptance: independent
// Kriterien 1 und 2 für `list_issues`: abgeschaltetes Issue fehlt, umgestuftes trägt die neue Einstufung und steht an deren Platz;
// Menge, Reihenfolge und Werte wie im Issues-Export; die Filter `type`/`priority` greifen auf die wirksamen Werte zu.
#[tokio::test]
async fn list_issues_and_the_export_show_the_same_customised_list() {
    let world = World::new();
    let stored = world.add("out-basic-site", "/", base_config(), 151).await;
    let client = world.client().await;
    let (before, lines) = listed(&client, &stored.id, json!({})).await;
    assert_eq!(lines, exported(&world, &stored.id, &stored.cfg));
    // Umgestuft wird die letzte Zeile (kein hohes Issue), abgeschaltet die davor.
    let [.., gone, raised] = before.as_slice() else {
        panic!("zu wenige Issues in out-basic-site: {before:?}");
    };
    assert_ne!(
        (&raised["type"], &raised["priority"]),
        (&json!("Issue"), &json!("High"))
    );
    client.cancel().await;

    let cfg = customise(
        &world,
        &stored.id,
        vec![
            IssueOverride {
                id: text(&gone["id"]),
                enabled: Some(false),
                ..IssueOverride::default()
            },
            IssueOverride {
                id: text(&raised["id"]),
                issue_type: Some(IssueType::Issue),
                priority: Some(IssuePriority::High),
                ..IssueOverride::default()
            },
            IssueOverride {
                id: "from-a-newer-version".into(),
                enabled: Some(false),
                ..IssueOverride::default()
            },
        ],
    );
    let client = world.client().await;
    let (after, lines) = listed(&client, &stored.id, json!({})).await;
    assert_eq!(after.len(), before.len() - 1);
    assert!(after.iter().all(|i| i["id"] != gone["id"]));
    let row = after.iter().find(|i| i["id"] == raised["id"]).unwrap();
    assert_eq!(
        (&row["type"], &row["priority"], &row["urls"]),
        (&json!("Issue"), &json!("High"), &raised["urls"])
    );
    assert_eq!(lines, exported(&world, &stored.id, &cfg));

    let (high, _) = listed(
        &client,
        &stored.id,
        json!({"type": "issue", "priority": "high"}),
    )
    .await;
    assert!(high.iter().any(|i| i["id"] == raised["id"]));
    let old = json!({
        "type": text(&raised["type"]).to_lowercase(),
        "priority": text(&raised["priority"]).to_lowercase(),
    });
    let (low, _) = listed(&client, &stored.id, old).await;
    assert!(low.iter().all(|i| i["id"] != raised["id"]));

    // Filter und URL-Liste des abgeschalteten Issues bleiben erreichbar.
    let (rows, _, total) = query_all(
        &client,
        json!({"crawl_id": stored.id, "tab": gone["tab"], "filter": gone["filter"], "columns": ["Address"]}),
        500,
    )
    .await;
    assert_eq!(json!(total), gone["urls"]);
    assert_eq!(json!(rows.len()), gone["urls"]);
    client.cancel().await;
}

// spec: UI-151
// spec: AGENT-010
// spec: AGENT-012
// acceptance: independent
// „Wirksam ist überall dieselbe Einstufung“: `crawl_overview` und `url_details` nennen das umgestufte Issue mit der neuen
// Einstufung und das abgeschaltete gar nicht.
#[tokio::test]
async fn the_other_tools_use_the_same_ratings() {
    let world = World::new();
    let stored = world
        .add("ui/fx-issues-acceptance", "/", base_config(), 152)
        .await;
    let id = &stored.id;
    let cfg = customise(
        &world,
        id,
        vec![
            IssueOverride {
                id: "page-titles-duplicate".into(),
                enabled: Some(false),
                ..IssueOverride::default()
            },
            IssueOverride {
                id: "images-missing-alt-text".into(),
                issue_type: Some(IssueType::Issue),
                priority: Some(IssuePriority::High),
                ..IssueOverride::default()
            },
        ],
    );
    assert!(Issues::new(&cfg).is_customised("images-missing-alt-text"));
    let client = world.client().await;
    let reply = client.call("crawl_overview", json!({"crawl_id": id})).await;
    assert!(!reply.is_error, "{:?}", reply.blocks);
    let top = reply.summary()["top_issues"].to_string();
    assert!(top.contains("Missing Alt Text"), "{top}");
    let details = |path: &str| json!({"crawl_id": id, "url": stored.fx.site.url(path), "sections": ["issues"]});
    let reply = client.call("url_details", details("/logo.png")).await;
    assert!(!reply.is_error, "{:?}", reply.blocks);
    let found = reply.summary()["issues"].as_array().unwrap().clone();
    let alt = found
        .iter()
        .find(|i| i["id"] == "images-missing-alt-text")
        .unwrap_or_else(|| panic!("{found:?}"));
    assert_eq!(
        (&alt["type"], &alt["priority"]),
        (&json!("Issue"), &json!("High"))
    );
    // Ab Werk aus (ONPAGE-182): auch hier nicht genannt.
    assert!(found
        .iter()
        .all(|i| i["id"] != "images-missing-title-attribute"));
    let reply = client.call("url_details", details("/a")).await;
    assert!(!reply.is_error, "{:?}", reply.blocks);
    assert!(reply.summary()["issues"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["id"] != "page-titles-duplicate"));
    client.cancel().await;
}
