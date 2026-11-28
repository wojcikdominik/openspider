//! M4-N01 C4 (K11 Hinweis i, Befund B3-3 der Abnahme K11): Die Verwaltungsliste meldet Art und PID des Besitzers aus
//! `owner_kind`/`owner_pid` der Crawl-Datei wie die geöffnete Sitzung (`session/feed.rs`), statt für jeden nicht eigenen
//! Crawl `cli` ohne PID. Fixture: Crawl-Dateien aus `os-store/tests/acceptance_k11_support`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "../../os-store/tests/acceptance_k11_support/mod.rs"]
mod k11;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use k11::*;
use os_app::dto::{CrawlSummaryDto, OwnerKind};
use os_app::{App, AppConfig, CallCtx};
use os_model::{Clock, CrawlState, ManualClock, SeededIds, Timestamp};
use serde_json::{json, Value};

fn app_at(home: &Path, now: Timestamp) -> (App, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(now));
    let config = AppConfig::new(home)
        .with_ids(Arc::new(SeededIds::new(11)))
        .with_clock(clock.clone());
    (App::new(config).unwrap(), clock)
}

fn crawls_dir(app: &App) -> PathBuf {
    let dir = app.config().paths.crawls.clone();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

async fn list(app: &App) -> Vec<Value> {
    app.dispatch(ctx(), "crawls.list", json!({"show": "all"}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn owner_of(items: &[Value], id: &str) -> Value {
    items
        .iter()
        .find(|i| i["crawl"]["crawlId"] == id)
        .unwrap_or_else(|| panic!("{id} nicht in der Liste"))["crawl"]["owner"]
        .clone()
}

// spec: AI-020 [M4]
// spec: CRAWL-125
// Je Besitzerart (`cli`, `mcp-stdio`, `app` fremd, `scheduler`) und ohne Besitzer: Art und PID in der Liste gleich der
// geöffneten Sitzung (`crawl.open`, lesend).
#[tokio::test]
async fn list_reports_kind_and_pid_like_the_open_session() {
    let home = TempDir::new("n01-c4-list");
    let (app, clock) = app_at(home.path(), base_now());
    let dir = crawls_dir(&app);
    let mut cases = Vec::new();
    for (seed, kind, expected) in [
        (40, Some("cli"), OwnerKind::Cli),
        (41, Some("mcp-stdio"), OwnerKind::Mcp),
        (42, Some("app"), OwnerKind::App),
        (43, Some("scheduler"), OwnerKind::Scheduler),
        (44, None, OwnerKind::Cli),
    ] {
        // `None`: Ende eines 1.0-Laufs aus der Fixture (`owner_kind = cli`, `owner_pid` leer) → `cli` ohne PID.
        let (id, path) = new_crawl(&dir, seed, CrawlState::Completed);
        if let Some(kind) = kind {
            set_owner(&path, kind, FOREIGN_PID, Some(clock.now()));
        }
        cases.push((id.to_string(), path, kind, expected));
    }
    let items = list(&app).await;
    for (id, path, kind, expected) in &cases {
        let owner = owner_of(&items, id);
        let pid = kind.map(|_| FOREIGN_PID.parse::<u32>().unwrap());
        assert_eq!(owner["kind"], json!(expected), "{kind:?}: {owner}");
        assert_eq!(owner["pid"], json!(pid), "{kind:?}: {owner}");

        let open = app
            .dispatch(ctx(), "crawl.open", json!({"kind": "path", "path": path}))
            .await
            .unwrap();
        let summary: CrawlSummaryDto = serde_json::from_value(open).unwrap();
        assert_eq!(
            json!(summary.owner.kind),
            owner["kind"],
            "{kind:?}: wie die Sitzung"
        );
        assert_eq!(
            json!(summary.owner.pid),
            owner["pid"],
            "{kind:?}: wie die Sitzung"
        );
        app.dispatch(ctx(), "crawl.close", Value::Null).await.ok();
    }
}
