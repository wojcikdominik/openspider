//! M4-N01 C1 (Plan M4, Nacharbeit U01 Frage 3): `ai.costBudget` meldet Warnung und Sperre aus dem Ledger der
//! Crawl-Datei (`warning`, `halted`), auch wenn deren Grenzen von der Konfiguration (Profil) abweichen.
// Der Aufbau der Fixture-Crawl-Datei geht direkt an `os-store` (wie in den übrigen Fixture-Tests dieses Crates).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::path::{Path, PathBuf};

use os_app::commands::ai_cost::cost_snapshot;
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_model::budget::{BudgetLedger, BudgetLimits, MicroUsd};
use os_model::time::{IdSource, SeededIds};
use os_model::{CrawlConfig, CrawlMode, Timestamp};
use os_store::ai::requests::{insert, PriceSource, RequestRecord};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

fn ctx() -> CallCtx {
    CallCtx {
        window: WindowId("main".into()),
        cancel: Default::default(),
    }
}

fn app(home: &Path) -> App {
    App::new(AppConfig::new(home)).expect("App startet")
}

fn row(cost: u64) -> RequestRecord {
    RequestRecord {
        run_id: 1,
        timestamp: "2026-11-26T08:01:00Z".into(),
        task: "suggest-title".into(),
        provider: "anthropic".into(),
        model: "mock-claude".into(),
        endpoint: "messages".into(),
        url_id: Some(1),
        definition_version: Some("1.0.0".into()),
        reservation: MicroUsd(cost),
        redactions: 0,
        input_tokens: Some(1000),
        cached_input_tokens: None,
        cache_write_tokens: None,
        output_tokens: Some(200),
        images: 0,
        token_cost: MicroUsd(cost),
        fixed_fees: MicroUsd(0),
        regional_uplift: MicroUsd(0),
        cost: MicroUsd(cost),
        price_source: PriceSource::Table,
        batch_id: None,
        cache_hit: false,
        status: "Success".into(),
        http_status: Some(200),
        error_code: None,
        error_message: None,
        refusal_reason: None,
        duration_ms: 10,
        provider_request_id: Some("req-u01".into()),
        retries: 0,
        over_reservation: false,
        confidence_mismatch: false,
        estimated_input_tokens: Some(1000),
    }
}

/// Crawl-Datei mit KI-Verbrauch 3,21 USD, Konfiguration mit Standardgrenzen (5,00 USD, Warnschwelle 80 %) und – falls
/// angegeben – eigenen Grenzen in `api_budget`; `over` = die zweite Antwort lag über ihrer Reservierung.
fn crawl(dir: &Path, limits: Option<BudgetLimits>, over: bool) -> PathBuf {
    let created = Timestamp::from_db("2026-11-28T08:00:00.000Z").unwrap();
    let path = dir.join("n01-c1.ospider");
    let init = CrawlInit {
        crawl_id: SeededIds::new(12).new_crawl_id(created),
        mode: CrawlMode::Spider,
        start_url: Some("https://ai.test:8080/".into()),
        list_source: None,
        project: "N01".into(),
        name: "cost".into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let f = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    f.conn()
        .execute_batch(
            "INSERT INTO ai_runs(id, started_at, config_json) VALUES(1, '2026-11-26T08:00:00Z', '{}');
             INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length)
               VALUES(1,'https://ai.test:8080/','https://ai.test:8080/','https://ai.test:8080',1,'Done','Seed',0,21);",
        )
        .unwrap();
    insert(f.conn(), &row(1_000_000)).unwrap();
    let mut second = row(2_210_000);
    if over {
        second.reservation = MicroUsd(2_000_000);
        second.over_reservation = true;
    }
    insert(f.conn(), &second).unwrap();
    if let Some(l) = limits {
        os_store::ai::budget::save_limits(f.conn(), &l).unwrap();
    }
    drop(f);
    path
}

async fn cost_of(path: &Path) -> Value {
    let home = tempfile::tempdir().unwrap();
    let app = app(home.path());
    app.dispatch(ctx(), "crawl.open", json!({"kind": "path", "path": path}))
        .await
        .expect("crawl.open");
    app.dispatch(ctx(), "ai.costBudget", Value::Null)
        .await
        .unwrap()
}

// spec: UI-013 [M4]
// spec: AI-013 [M4]
// Crawl-Datei mit Warnschwelle 50 % (Profil: 80 %): 3,21 von 5,00 USD = 64 % → `warning = true`; die Grenzen der
// Konfiguration allein ergäben keine Warnung.
#[tokio::test]
async fn warning_follows_the_limits_of_the_crawl_file() {
    let dir = tempfile::tempdir().unwrap();
    let limits = BudgetLimits {
        warning_percent: 50,
        ..BudgetLimits::default()
    };
    let s = cost_of(&crawl(dir.path(), Some(limits), false)).await;
    assert_eq!(s["spentMicroUsd"], json!(3_210_000));
    assert_eq!(s["warning"], json!(true), "{s}");
    assert_eq!(s["halted"], json!(false), "{s}");
    assert!(CrawlConfig::default().ai.budget.warning_percent > 64);
}

// spec: UI-013 [M4]
// spec: AI-013 [M4]
// Crawl-Datei mit Budget 10,00 USD und Warnschwelle 95 % (Profil: 5,00 USD, 80 %): 3,21 USD → keine Warnung, Budget aus
// der Datei.
#[tokio::test]
async fn no_warning_when_the_crawl_file_has_higher_limits() {
    let dir = tempfile::tempdir().unwrap();
    let limits = BudgetLimits {
        crawl: MicroUsd(10_000_000),
        warning_percent: 95,
        ..BudgetLimits::default()
    };
    let s = cost_of(&crawl(dir.path(), Some(limits), false)).await;
    assert_eq!(s["budgetMicroUsd"], json!(10_000_000));
    assert_eq!(s["warning"], json!(false), "{s}");
}

// spec: AI-013 [M4]
// Ist-Antwort über ihrer Reservierung (nicht quittiert) → `halted = true` im Snapshot des Felds, auch nach Neuöffnen.
#[tokio::test]
async fn halted_comes_from_the_ledger() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), None, true);
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let ledger = os_store::ai::budget::open_ledger(f.conn(), BudgetLimits::default(), &[]).unwrap();
    let direct = cost_snapshot(&ledger.snapshot().unwrap());
    assert!(direct.halted);
    drop(f);
    let s = cost_of(&path).await;
    assert_eq!(s["halted"], json!(true), "{s}");
}
