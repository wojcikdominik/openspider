//! Gemeinsame Hilfen der Tests `ai_log*.rs` von M4-U02 (per `#[path]` eingebunden, ohne eigene Tests): Crawl-Datei mit
//! Protokollzeilen und Cache-Einträgen aus `tests/fixtures/ai/log/requests.json`, App mit Schalter „KI (Vorschau)“ und
//! geöffneter Crawl-Datei. Kein KI-Anbieter, kein Schlüssel, kein Request.
// Der Aufbau der Fixture-Crawl-Datei geht direkt an `os-store` (wie in den übrigen Fixture-Tests dieses Crates).
#![allow(dead_code)]
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_ai::cost::{
    cache_hit_record, detailed_request_record, LogContext, OutcomeDetails, PriceSource, Rates,
    RequestOutcome, UsageReport,
};
use os_ai::provider::{ReasoningLevel, Usage};
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, CallCtx, CmdError, WindowId};
use os_model::ai::AiStatus;
use os_model::budget::MicroUsd;
use os_model::time::{IdSource, SeededIds};
use os_model::{Clock, CrawlConfig, CrawlMode, CrawlState, SystemClock, Timestamp};
use os_store::ai::cache::CacheRow;
use os_store::ai::requests::insert_with_details;
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

pub fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

pub fn fixture() -> Value {
    let path = repo("tests/fixtures/ai/log/requests.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

/// App unter `home` mit Schalter „KI (Vorschau)“ `on` (App-Einstellungen im Home); keine Schlüssel.
pub fn app(home: &Path, on: bool) -> App {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = on;
    s.save(home).unwrap();
    App::new(AppConfig::new(home)).expect("App startet")
}

pub async fn call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(ctx(), name, args).await
}

fn rates(fx: &Value, model: &str) -> Rates {
    let p = &fx["prices"][model];
    Rates::per_million(
        p["input_per_million"].as_str().unwrap(),
        p["output_per_million"].as_str().unwrap(),
        PriceSource::Table,
    )
    .unwrap()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap().to_string()
}

/// Schreibt die Zeilen des Szenarios `scenario` in die Datei (Beträge aus den Preisen der Fixture über
/// `os_ai::cost::detailed_request_record`, Cache-Treffer über `cache_hit_record`).
pub fn write_rows(f: &CrawlFile, scenario: &str) {
    let fx = fixture();
    f.conn()
        .execute(
            "INSERT OR IGNORE INTO ai_runs(id, started_at, config_json) VALUES(1, '2026-11-24T09:59:00Z', '{}')",
            [],
        )
        .unwrap();
    for (i, address) in fx["addresses"].as_array().unwrap().iter().enumerate() {
        let a = address.as_str().unwrap();
        f.conn()
            .execute(
                "INSERT OR IGNORE INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length)
                 VALUES(?1, ?2, ?2, 'http://ai.test:8080', 1, 'Done', 'Seed', 1, ?3)",
                rusqlite::params![i as i64 + 1, a, a.len() as i64],
            )
            .unwrap();
    }
    for row in fx["scenarios"][scenario].as_array().unwrap() {
        let ctx = LogContext {
            run_id: 1,
            timestamp: s(row, "timestamp"),
            task: s(row, "task"),
            provider: s(row, "provider"),
            model: s(row, "model"),
            endpoint: s(row, "endpoint"),
            url_id: row["address"].as_i64(),
            definition_version: row["version"].as_str().map(str::to_string),
            batch_id: None,
            redactions: 0,
        };
        if row["cacheHit"].as_bool() == Some(true) {
            let rec = cache_hit_record(&ctx, PriceSource::Table, 0);
            os_store::ai::requests::insert(f.conn(), &rec).unwrap();
            continue;
        }
        let mut outcome = RequestOutcome::success(
            Usage {
                input_tokens: row["input"].as_u64(),
                output_tokens: row["output"].as_u64(),
                cached_input_tokens: None,
                cache_write_tokens: None,
                reasoning_tokens: row["reasoning"].as_u64(),
            },
            0,
            40,
        );
        if let Some(code) = row["error"].as_u64() {
            outcome.status = AiStatus::HttpError {
                code: code as u16,
                message: "Internal Server Error".into(),
            };
            outcome.usage = UsageReport::NoResponse;
            outcome.http_status = Some(code as u16);
            outcome.retries = row["retries"].as_u64().unwrap_or(0) as u32;
        }
        let level: Option<ReasoningLevel> = row
            .get("level")
            .map(|l| serde_json::from_value(l.clone()).unwrap());
        let logged = detailed_request_record(
            &ctx,
            &rates(&fx, &ctx.model),
            MicroUsd(100_000),
            &outcome,
            &OutcomeDetails {
                reasoning: level,
                reported_cost: None,
                estimated_output_tokens: None,
            },
        );
        insert_with_details(f.conn(), &logged.record, &logged.details).unwrap();
    }
}

/// Schreibt die Cache-Einträge der Fixture (`ai_cache`).
pub fn write_cache(f: &CrawlFile) {
    for (i, e) in fixture()["cache"].as_array().unwrap().iter().enumerate() {
        os_store::ai::cache::put(
            f.conn(),
            &CacheRow {
                cache_key: format!("{:064x}", i + 1),
                provider: "anthropic".into(),
                model: "mock-claude".into(),
                endpoint: "https://api.anthropic.com".into(),
                definition_id: s(e, "definitionId"),
                definition_version: s(e, "version"),
                input_hash: format!("{:064x}", 100 + i),
                params_hash: format!("{:064x}", 0),
                result_json: json!({"answer": s(e, "input")}).to_string(),
                status: s(e, "status"),
                created_at: "2026-11-24T10:00:00.000Z".into(),
            },
        )
        .unwrap();
    }
}

/// Neue Crawl-Datei `name` unter `dir` mit den Zeilen von `scenario` und (bei `cache`) den Cache-Einträgen.
pub fn crawl(dir: &Path, name: &str, scenario: &str, cache: bool) -> PathBuf {
    let path = dir.join(name);
    let created = Timestamp::from_db("2026-11-24T09:58:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: SeededIds::new(2).new_crawl_id(created),
        mode: CrawlMode::Spider,
        start_url: Some("http://ai.test:8080/".into()),
        list_source: None,
        project: "U02".into(),
        name: "log".into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let f = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    write_rows(&f, scenario);
    if cache {
        write_cache(&f);
    }
    f.set_meta("state", "Completed").unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    path
}

/// Öffnet `path` im Fenster `main` (schreibbar, Zustand `Completed`).
pub fn open_in(app: &App, path: &Path) {
    let cfg = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let key = CrawlKey("u02".into());
    app.register_crawl(key.clone(), path.to_path_buf());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.to_path_buf(),
            config: Arc::new(cfg),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

pub fn set_meta(path: &Path, pairs: &[(&str, String)]) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    for (k, v) in pairs {
        f.set_meta(k, v).unwrap();
    }
    f.checkpoint_and_truncate().unwrap();
}

pub fn iso(offset_ms: i64) -> String {
    Timestamp::from_unix_millis(SystemClock.now().unix_millis() + offset_ms).to_db()
}

/// Zelle `column` einer Zeile der Ansicht.
pub fn cell<'a>(view: &'a Value, row: &'a Value, column: &str) -> &'a str {
    let i = view["columns"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| c == column)
        .unwrap_or_else(|| panic!("Spalte {column}"));
    row[i].as_str().unwrap()
}

/// Mikro-USD als USD mit sechs Nachkommastellen (Schreibweise der Ansicht und des Exports).
pub fn usd6(micro: u64) -> String {
    format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000)
}
