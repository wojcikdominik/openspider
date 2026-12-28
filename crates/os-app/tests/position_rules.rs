//! Linktabellen, Übersicht und Vorschau für „Links nach Position nicht verfolgen“ (INTEG-085).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "runtime_common.rs"]
mod common;

use std::sync::Arc;

use os_app::{dto::CrawlConfigDto, pool::CrawlKey, runtime::sessions::SessionInfo, App, WindowId};
use os_engine::testing::crawl_fixture_from;
use os_model::{CrawlConfig, CrawlState, LinkPositionExclude};
use serde_json::{json, Value};

const COUNTER: &str = "Not Followed By Position Rule (Links)";

struct Fx {
    app: App,
    start: i64,
    config: CrawlConfig,
    _dirs: [tempfile::TempDir; 2],
}

fn footer() -> LinkPositionExclude {
    LinkPositionExclude {
        name: "Fußbereich".into(),
        positions: vec!["Footer".into()],
        ..Default::default()
    }
}

async fn shop(rule: bool) -> Fx {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    if rule {
        cfg.link_positions.exclude = vec![footer()];
    }
    let fx = crawl_fixture_from("integ-link-positions/shop", "http://shop.test/", cfg).await;
    let start = fx
        .file
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE url = 'http://shop.test/'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let config = fx.file.config().unwrap();
    let path = fx.dir.path().join("crawl.ospider");
    let data = tempfile::tempdir().unwrap();
    let app = common::new_app(data.path());
    let key = CrawlKey("shop".into());
    app.register_crawl(key.clone(), path.clone());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path,
            config: Arc::new(config.clone()),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
    Fx {
        app,
        start,
        config,
        _dirs: [fx.dir, data],
    }
}

async fn call(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(common::ctx(), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Spalten der Ansicht (mit Sichtbarkeit) und Zeilen für `To` und `Position Rule`.
async fn outlinks(fx: &Fx, filter: &str) -> (Option<bool>, Vec<[Value; 2]>) {
    let open = json!({"spec": {"kind": "outlinks", "urlIds": [fx.start], "filter": {"id": filter}, "search": null, "sort": []}});
    let mut h = call(&fx.app, "view.open", open.clone()).await;
    for _ in 0..200 {
        if h["state"] != "building" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        h = call(&fx.app, "view.open", open.clone()).await;
    }
    let visible = h["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Position Rule")
        .map(|c| c["defaultVisible"] == true);
    let rows = call(
        &fx.app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 100, "columns": ["To", "Position Rule"]}),
    )
    .await;
    let rows = rows["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| [r[0].clone(), r[1].clone()])
        .collect();
    (visible, rows)
}

// spec: INTEG-085
#[tokio::test]
async fn outlinks_show_the_rule_and_filter_by_it() {
    let fx = shop(true).await;
    let (visible, all) = outlinks(&fx, "All").await;
    assert_eq!(visible, Some(true));
    let (_, hit) = outlinks(&fx, "PositionRule").await;
    assert_eq!(hit.len(), 5);
    assert!(hit.iter().all(|r| r[1] == "Fußbereich"));
    assert_eq!(all.iter().filter(|r| r[1] == "Fußbereich").count(), 5);

    let plain = shop(false).await;
    assert_ne!(outlinks(&plain, "All").await.0, Some(true));
    assert!(outlinks(&plain, "PositionRule").await.1.is_empty());
}

// spec: INTEG-085
#[tokio::test]
async fn the_overview_counts_unfollowed_links_only_for_crawls_with_rules() {
    for (rule, expected) in [(true, true), (false, false)] {
        let fx = shop(rule).await;
        let overview = call(&fx.app, "sidebar.overview", json!({})).await;
        let row = overview["summary"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["key"] == COUNTER)
            .cloned();
        assert_eq!(row.is_some(), expected);
        if let Some(row) = row {
            assert!(row["count"].as_u64().unwrap() > 5, "{row}");
        }
    }
}

// spec: INTEG-085
#[tokio::test]
async fn the_preview_counts_matching_links_of_the_open_crawl_with_the_draft() {
    let fx = shop(false).await;
    let ask = |cfg: CrawlConfig| {
        json!({"config": CrawlConfigDto {
            schema_version: cfg.schema_version,
            generator: cfg.generator.clone(),
            config: serde_json::to_value(&cfg).unwrap(),
        }})
    };
    let mut draft = fx.config.clone();
    draft.link_positions.exclude = vec![
        footer(),
        LinkPositionExclude {
            name: "Mega-Menü".into(),
            path_contains: vec!["div[@id='mega-menu']".into()],
            ..Default::default()
        },
    ];
    let links = call(&fx.app, "config.positionRulePreview", ask(draft)).await["links"].clone();
    let links = links.as_array().unwrap();
    assert_eq!(links.len(), 2);
    // Fünf interne Footer-Links und drei Menülinks je Seite mit Shop-Rahmen.
    let (foot, menu) = (links[0].as_u64().unwrap(), links[1].as_u64().unwrap());
    assert!(foot > 0 && foot % 5 == 0, "{foot}");
    assert_eq!(foot / 5, menu / 3);
}
