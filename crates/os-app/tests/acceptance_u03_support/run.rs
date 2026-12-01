//! KI-Lauf für die Abnahme M4-U03 (Nacharbeit N1: Preise der Überschreibungen und Sitzungsschlüssel im Lauf). Werkzeug:
//! Crawl der KI-Fixture-Site, Einwilligung und Öffnen aus `ai_run_support.rs` (Paket D05, nur Aufbau). Die App bekommt
//! den Mock-Schlüsselbund dieser Abnahme, damit Schlüssel über die Konten-Commands hinterlegt werden.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::base::Keychain;
use crate::run;
use crate::u03;
use os_app::{App, AppConfig};
use os_model::{Clock, CrawlConfig};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

/// Heutiges Datum (UTC) der Systemuhr als (Jahr, Monat, Tag).
pub fn today() -> (i32, u32, u32) {
    let t = os_model::SystemClock.now().to_db();
    (t[0..4].parse().unwrap(), t[5..7].parse().unwrap(), t[8..10].parse().unwrap())
}

/// Setzt die Preistabelle des Prozesses einmalig (`OPENSPIDER_AI_PRICING_FILE`).
pub fn pricing_once(entries: impl FnOnce() -> Value) {
    static DONE: OnceLock<PathBuf> = OnceLock::new();
    DONE.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("u03-run-pricing-{}", std::process::id()));
        let path = u03::pricing_file(&dir, entries());
        std::env::set_var("OPENSPIDER_AI_PRICING_FILE", &path);
        path
    });
}

pub fn cfg() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    run::with_questions(&mut cfg, &[run::page_type()]);
    cfg
}

/// App unter `home` (Einstellungen wie D05: Schalter an, OpenAI auf den Mock) mit dem Schlüsselbund `kc`.
pub fn app(home: &Path, mock: &run::Mock, kc: Arc<Keychain>) -> App {
    drop(run::app_with(home, mock, true, run::NO_CONFIRMATION));
    App::new(AppConfig::new(home).with_secrets(kc)).expect("App startet")
}

/// Neue Crawl-Datei der Fixture-Site unter `dir`, in `app` geöffnet, Einwilligung erteilt.
pub async fn open_new_crawl(app: &App, dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = run::crawled(dir, &cfg()).await;
    run::open_in(app, &path);
    run::grant(app, &[run::page_type()]);
    path
}

/// „KI-Analyse starten“ bis zum Ende; Ergebnis bzw. Fehler als Text.
pub async fn run_decisions(app: &App) -> os_app::dto::OpStatus {
    let op = run::call(app, "ai.decisionsRun", json!({"tasks": [], "confirmed": true}))
        .await
        .expect("ai.decisionsRun angenommen");
    run::wait_op(app, &op).await
}

#[derive(Debug, Clone)]
pub struct Row {
    pub model: String,
    pub endpoint: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_input_tokens: i64,
    pub cost: i64,
    pub price_source: String,
    pub status: String,
}

/// Zeilen des Kostenprotokolls ohne Cache-Treffer.
pub fn requests(path: &Path) -> Vec<Row> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT model, endpoint, COALESCE(input_tokens,0), COALESCE(output_tokens,0), COALESCE(cached_input_tokens,0),
                    COALESCE(cost_microusd,0), COALESCE(price_source,''), COALESCE(status,'')
             FROM ai_requests WHERE cache_hit = 0",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok(Row {
                model: r.get(0)?,
                endpoint: r.get(1)?,
                input_tokens: r.get(2)?,
                output_tokens: r.get(3)?,
                cached_input_tokens: r.get(4)?,
                cost: r.get(5)?,
                price_source: r.get(6)?,
                status: r.get(7)?,
            })
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

pub async fn set_price(app: &App, provider: &str, model: &str, endpoint: &str, input: &str, output: &str) {
    crate::base::act(
        app,
        json!({"action": "setPrice", "provider": provider, "model": model, "endpoint": endpoint,
               "price": {"inputPerMillion": input, "outputPerMillion": output}}),
    )
    .await
    .expect("setPrice");
}

/// Kostenvoranschlag des geöffneten Crawls.
pub async fn estimate(app: &App) -> Value {
    run::call(app, "ai.costEstimate", json!({"tasks": [], "sample": null, "budgetMicroUsd": null}))
        .await
        .expect("ai.costEstimate")
}

/// Zeilen des Abschnitts „KI“ im Voranschlag mit Modell `model`.
pub fn estimate_rows(view: &Value, model: &str) -> Vec<Value> {
    view["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["id"] == "ai")
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .filter(|r| r["model"] == model)
        .collect()
}
