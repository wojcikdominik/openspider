//! Zusätzliche Hilfen der unabhängigen Abnahmetests M4-S02b (os-app); baut auf `acceptance_s02_support` auf
//! (unverändert, nur benutzt).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (AI-121, AI-123 mit den Nachträgen vom 29.11.2026),
//! `05-ui.md` (UI-064 [M4], UI-004), `06-output-ops.md` (OUT-194 mit K4-79/K4-88) und `docs/plan/M4.md` (E-2 b).
//! Fixture: `tests/fixtures/ai/s02b-acceptance/site/` (virtuelle Hosts `b-*.test`).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use os_app::dto::{StartRequest, StartScope, StartSource};
use os_app::App;
use os_model::{CrawlConfig, CrawlState};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

use crate::acceptance_s02_support::*;

pub const SITE: &str = "tests/fixtures/ai/s02b-acceptance/site";
pub const TAB: &str = "AI Search";
pub const REPORT: &str = "AI:AI Crawler Access";
/// Wortlaut der Warnung nach 06 OUT-194, Nachtrag 29.11.2026 (K4-79).
pub const WARNING: &str = "report 'AI:AI Crawler Access' requires the AI crawler access evaluation (AI Search analysis step in the app)";
pub const LLMS_FILTERS: [&str; 4] = [
    "Missing llms.txt",
    "Invalid llms.txt",
    "llms.txt With Broken Links",
    "llms.txt Links To Non-Indexable",
];

/// Die eigene Fixture-Site mit Request-Log.
pub async fn site() -> TestSite {
    TestSite::start_dir_with(
        repo_file(SITE),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Fixture-Site startet")
}

/// Crawl mit Bereich `scope` bis „Fertig“.
pub async fn crawl_scope(app: &App, url: &str, scope: StartScope) {
    let req = StartRequest {
        source: StartSource::Spider { url: url.into() },
        scope,
        profile: None,
    };
    call(app, "crawl.start", serde_json::to_value(req).unwrap()).await;
    wait_state(app, CrawlState::Completed, Duration::from_secs(120)).await;
}

/// App (Schalter `preview`) mit Profil `cfg`, Crawl von `url` bis „Fertig“.
pub async fn crawl_with(cfg: &CrawlConfig, url: &str, preview: bool, scope: StartScope) -> Home {
    let h = home(preview);
    h.profile(cfg);
    crawl_scope(&h.app, url, scope).await;
    h
}

/// Wartet auf das Ende einer (automatischen) Crawl-Analyse: `analysis.status` nicht laufend, 100 %.
pub async fn wait_analysis(app: &App) {
    let start = Instant::now();
    loop {
        let _ = os_app::session::poll(app).await;
        let st = call(app, "analysis.status", Value::Null).await;
        if st["running"] == json!(false) && st["percent"] == json!(100) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "Crawl-Analyse endet nicht: {st}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Manuelle Crawl-Analyse (`analysis.start`), abgewartet.
pub async fn analyse(app: &App, steps: Option<Vec<&str>>) -> Value {
    outcome(app, "analysis.start", json!({ "steps": steps }))
        .await
        .unwrap_or_else(|e| panic!("analysis.start: {e:?}"))
}

/// Gespeichertes Ergebnis (`ai.searchRun` mit `tasks: ["results"]`, liest nur).
pub async fn results(app: &App) -> Value {
    search_run(app, json!({"tasks": ["results"]}))
        .await
        .unwrap_or_else(|e| panic!("ai.searchRun results: {e:?}"))
}

/// Schalter „KI (Vorschau)“ zur Laufzeit umstellen (`settings.set`).
pub async fn set_preview(app: &App, on: bool) {
    call(
        app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": on } } }),
    )
    .await;
}

/// Profil der eigenen Site (wie `profile`, Crawl-Analyse am Ende wählbar).
pub fn cfg(site: &TestSite, auto_analysis: bool) -> CrawlConfig {
    let mut c = profile(site);
    c.analysis.auto_at_end = auto_analysis;
    c
}

/// Zeilen eines Tab-Filters: (URL-Kennungen, Adressen, Gesamtzahl). Spalten wie angefordert.
pub async fn tab_rows(
    app: &App,
    filter: &str,
    columns: &[&str],
) -> (Vec<i64>, Vec<Vec<Value>>, u64) {
    let spec = json!({"kind": "tab", "tab": TAB, "filter": filter, "search": null, "sort": [], "segment": null, "compare": null});
    let mut h = call(app, "view.open", json!({"spec": spec, "columns": columns})).await;
    if h["state"] == "building" {
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = wait_op(app, op).await;
        }
        h = call(app, "view.open", json!({"spec": spec, "columns": columns})).await;
    }
    let total = h["total"]
        .as_u64()
        .unwrap_or_else(|| panic!("view.open {filter} ohne total: {h}"));
    let rows = call(
        app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 500, "columns": columns}),
    )
    .await;
    let keys = rows["rowKeys"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_i64)
        .collect();
    let cells = rows["cells"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|r| r.as_array().cloned().unwrap_or_default())
        .collect();
    let _ = try_call(app, "view.close", json!({"viewId": h["viewId"]})).await;
    (keys, cells, total)
}

/// Adressen (erste Spalte) eines Tab-Filters, sortiert.
pub async fn addresses(app: &App, filter: &str) -> Vec<String> {
    let (_, cells, _) = tab_rows(app, filter, &["Address"]).await;
    let mut v: Vec<String> = cells
        .iter()
        .map(|r| r.first().and_then(Value::as_str).unwrap_or("").to_string())
        .collect();
    v.sort();
    v
}

/// Issue-Zeilen des Tabs „AI Search“.
pub async fn ai_issues(app: &App) -> Vec<Value> {
    issues(app)
        .await
        .into_iter()
        .filter(|r| r["tab"].as_str() == Some(TAB))
        .collect()
}

pub fn issue_count(rows: &[Value], filter: &str) -> Option<u64> {
    rows.iter()
        .find(|r| r["filter"].as_str() == Some(filter))
        .and_then(|r| r["count"].as_u64())
}

/// Text aller Dateien unter `dir` (rekursiv, verlustbehaftet UTF-8).
pub fn all_text(dir: &Path) -> String {
    let mut out = String::new();
    fn walk(p: &Path, out: &mut String) {
        if p.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(p)
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.path()))
                .collect();
            entries.sort();
            for e in entries {
                walk(&e, out);
            }
        } else if let Ok(bytes) = std::fs::read(p) {
            out.push_str(&p.file_name().unwrap().to_string_lossy());
            out.push('\n');
            out.push_str(&String::from_utf8_lossy(&bytes));
            out.push('\n');
        }
    }
    walk(dir, &mut out);
    out
}

/// Eintrag des Reports im Exportkatalog (`enabled`, `disabledReason`).
pub async fn report_item(app: &App, name: &str) -> Option<Value> {
    let exports = call(app, "export.catalog", Value::Null).await;
    exports["reports"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["items"].as_array().cloned().unwrap_or_default())
        .find(|i| i["name"].as_str() == Some(name))
}

/// Exportiert einen Report (CSV) nach `dir`; Rückgabe der Dateitext.
pub async fn export_report_text(app: &App, name: &str, dir: &Path) -> String {
    let result = outcome(
        app,
        "export.report",
        json!({"name": name, "dir": dir, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.report {name}: {e:?}"));
    let path = result["path"].as_str().expect("Pfad der Exportdatei");
    let p = Path::new(path);
    if p.is_dir() {
        all_text(p)
    } else {
        std::fs::read_to_string(p).unwrap()
    }
}

/// `Blocked %` usw. einer Zeile als Text.
pub fn text(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(t) => t.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Requests (Methode, Host, Pfad) eines Log-Ausschnitts, sortiert.
pub fn request_set(site: &TestSite, from: usize, host: &str) -> Vec<String> {
    let mut v: Vec<String> = site.requests()[from..]
        .iter()
        .filter(|r| r.host == host)
        .map(|r| format!("{} {}", r.method, r.path_and_query))
        .collect();
    v.sort();
    v
}
