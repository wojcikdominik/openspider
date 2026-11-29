//! Gemeinsame Hilfen der unabhängigen Abnahmetests M4-S02 (os-app).
//!
//! Erwartungen stammen ausschließlich aus `docs/spec/08-ai.md` (AI-120, AI-121, AI-123 mit den Nachträgen vom 25.11.
//! und 28.11.2026), 01 CRAWL-098/CRAWL-100, 05 UI-064 [M4] und 06 OUT-194 [M4]. Der Code wurde nur gelesen, um die
//! öffentliche Schnittstelle aufzurufen (Command `ai.searchRun`, Form des Ergebnisses, Exportkatalog, Filterzähler,
//! Issues).
//!
//! * App mit eigenem Einstellungsordner, Schlüsselspeicher nur im Arbeitsspeicher, Schalter „KI (Vorschau)“ wählbar.
//! * Fixture-Sites aus `tests/fixtures/ai/s02-acceptance/` (lokal, `*.test` → os-testsite).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_app::dto::{CmdError, OpState, StartRequest, StartScope, StartSource};
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_fetch::secrets::MemorySecretStore;
use os_model::settings::AppSettings;
use os_model::{CrawlConfig, CrawlState};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

/// Die Tests eines Binaries laufen nacheinander (Crawls sollen sich nicht gegenseitig verzögern).
pub static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn serial() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.lock().await
}

pub fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

pub fn window() -> WindowId {
    WindowId("main".into())
}

pub async fn call(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(ctx(), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

pub async fn try_call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(ctx(), name, args).await
}

/// Ergebnis einer Operation abwarten (Fehler der Operation als `Err`).
pub async fn wait_op(app: &App, op: &str) -> Result<Value, CmdError> {
    let status = tokio::time::timeout(Duration::from_secs(180), app.ops().wait(op))
        .await
        .expect("Operation endet in 180 s")
        .expect("Ergebnis der Operation");
    match status.error {
        Some(e) => Err(e),
        None => {
            assert_eq!(status.state, OpState::Done, "{op}");
            Ok(status.result.unwrap_or(Value::Null))
        }
    }
}

/// Ergebnis eines Commands; Operationen werden abgewartet.
pub async fn outcome(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let value = app.dispatch(ctx(), name, args).await?;
    match value.get("opId").and_then(Value::as_str) {
        Some(op) => wait_op(app, op).await,
        None => Ok(value),
    }
}

/// `ai.searchRun` abgewartet.
pub async fn search_run(app: &App, args: Value) -> Result<Value, CmdError> {
    outcome(app, "ai.searchRun", args).await
}

// ---------------------------------------------------------------------------------------------------------------
// App

pub struct Home {
    pub dir: tempfile::TempDir,
    pub app: App,
}

/// Neue App mit eigenem Ordner; `preview` = Schalter „KI (Vorschau)“.
pub fn home(preview: bool) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let config = AppConfig::new(dir.path());
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = preview;
    s.save(&config.paths.settings).unwrap();
    let app = App::new(AppConfig::new(dir.path()).with_secrets(secrets)).expect("App startet");
    Home { dir, app }
}

impl Home {
    /// Speichert das Standardprofil (wird beim Crawl-Start verwendet).
    pub fn profile(&self, cfg: &CrawlConfig) {
        cfg.save_default(&self.app.config().paths.settings).unwrap();
    }
}

/// Profil für eine Fixture-Site: ein Thread, keine automatische Crawl-Analyse, `*.test` → Site, keine Wiederholungen
/// beim robots.txt-Abruf (beschleunigt die Fehlerfälle; die Policy bleibt unberührt).
pub fn profile(site: &TestSite) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.analysis.auto_at_end = false;
    c.speed.threads = 1;
    c.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
    c.robots.retries = 0;
    c
}

/// Startet einen Spider-Crawl (Standardprofil).
pub async fn start_crawl(app: &App, url: &str) -> Value {
    let req = StartRequest {
        source: StartSource::Spider { url: url.into() },
        scope: StartScope::Domain,
        profile: None,
    };
    call(app, "crawl.start", serde_json::to_value(req).unwrap()).await
}

pub fn state(app: &App) -> Option<CrawlState> {
    app.sessions().current(&window()).map(|s| s.state)
}

/// Wartet (mit `session::poll`) auf einen Zustand.
pub async fn wait_state(app: &App, want: CrawlState, limit: Duration) {
    let start = Instant::now();
    loop {
        let _ = os_app::session::poll(app).await;
        if state(app) == Some(want) {
            return;
        }
        assert!(
            start.elapsed() < limit,
            "Zustand {want:?} nicht erreicht (ist {:?})",
            state(app)
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Crawl starten und bis „Fertig“ abwarten.
pub async fn crawl_to_end(app: &App, url: &str) {
    start_crawl(app, url).await;
    wait_state(app, CrawlState::Completed, Duration::from_secs(120)).await;
}

/// App mit Profil, Crawl bis zum Ende.
pub async fn crawled(_site: &TestSite, cfg: &CrawlConfig, url: &str, preview: bool) -> Home {
    let h = home(preview);
    h.profile(cfg);
    crawl_to_end(&h.app, url).await;
    h
}

// ---------------------------------------------------------------------------------------------------------------
// Fixture-Sites

pub fn repo_file(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

pub const FIXTURE: &str = "tests/fixtures/ai/s02-acceptance";

pub fn fixture(rel: &str) -> PathBuf {
    repo_file(&format!("{FIXTURE}/{rel}"))
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), &target).unwrap();
        }
    }
}

/// Site mit einem virtuellen Host `host`: Seiten aus der Vorlage `template` (unter [`FIXTURE`]), optional eine
/// robots.txt und eine `scenario.toml`. Der Ordner liegt in `dir`.
pub async fn site_for(
    dir: &Path,
    host: &str,
    template: &str,
    robots: Option<&[u8]>,
    scenario: Option<&str>,
) -> TestSite {
    let host_dir = dir.join("hosts").join(host);
    copy_dir(&fixture(template), &host_dir);
    if let Some(body) = robots {
        std::fs::write(host_dir.join("robots.txt"), body).unwrap();
    }
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><title>Wurzel</title>\n",
    )
    .unwrap();
    if let Some(s) = scenario {
        std::fs::write(dir.join("scenario.toml"), s).unwrap();
    }
    TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Fixture-Site startet")
}

/// Statische Fixture-Site unter [`FIXTURE`].
pub async fn static_site(rel: &str) -> TestSite {
    TestSite::start_dir_with(
        fixture(rel),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Fixture-Site startet")
}

pub fn robots_fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixture(&format!("robots/{name}"))).unwrap()
}

/// GET-Requests der Site auf `host` und `path` (ohne Query).
pub fn gets(site: &TestSite, host: &str, path: &str) -> usize {
    site.requests()
        .iter()
        .filter(|r| r.method == "GET" && r.host == host && r.path_and_query == path)
        .count()
}

// ---------------------------------------------------------------------------------------------------------------
// Ergebnis von `ai.searchRun`

/// Zeilen des Reports „AI Crawler Access“ im Ergebnis (`access.rows`).
pub fn access_rows(result: &Value) -> Vec<Value> {
    result["access"]["rows"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("Ergebnis ohne access.rows: {result}"))
}

/// Zeile (Host, Token); Host-Vergleich über den Hostnamen (mit oder ohne Schema).
pub fn access_row(result: &Value, host: &str, token: &str) -> Value {
    access_rows(result)
        .into_iter()
        .find(|r| {
            r["token"].as_str() == Some(token)
                && r["host"].as_str().is_some_and(|h| host_matches(h, host))
        })
        .unwrap_or_else(|| panic!("keine Zeile ({host}, {token}) in {}", result["access"]))
}

pub fn host_matches(value: &str, host: &str) -> bool {
    let v = value
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    v == host || v.split(':').next() == Some(host)
}

/// Dateien der llms.txt-Prüfung (`llms.files`).
pub fn llms_files(result: &Value) -> Vec<Value> {
    result["llms"]["files"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("Ergebnis ohne llms.files: {result}"))
}

/// Zeile (Host, Datei) der llms.txt-Prüfung.
pub fn llms_file(result: &Value, host: &str, file: &str) -> Value {
    llms_files(result)
        .into_iter()
        .find(|f| {
            f["file"].as_str() == Some(file)
                && f["host"].as_str().is_some_and(|h| host_matches(h, host))
        })
        .unwrap_or_else(|| panic!("keine Zeile ({host}, {file}) in {}", result["llms"]))
}

pub fn codes(file: &Value) -> Vec<(String, u64)> {
    file["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            (
                f["code"].as_str().unwrap_or("").to_string(),
                f["line"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Filter, Issues, Export

/// Trefferzahl eines Filters (`catalog.filterCounts`, Zeilen `{tab, filter: {id, count, …}}`); `None`, wenn der Filter fehlt oder (noch) keine Zahl hat.
pub async fn filter_count(app: &App, tab: &str, filter: &str) -> Option<u64> {
    let counts = call(app, "catalog.filterCounts", json!({})).await;
    counts["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["tab"].as_str() == Some(tab) && f["filter"]["id"].as_str() == Some(filter))
        .and_then(|f| f["filter"]["count"].as_u64())
}

/// Ob der Filter im Register des Tabs steht (`catalog.filterCounts`).
pub async fn filter_listed(app: &App, tab: &str, filter: &str) -> bool {
    let counts = call(app, "catalog.filterCounts", json!({})).await;
    counts["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|f| f["tab"].as_str() == Some(tab) && f["filter"]["id"].as_str() == Some(filter))
}

/// Zeilen des Issues-Tabs (`sidebar.issues`).
pub async fn issues(app: &App) -> Vec<Value> {
    call(app, "sidebar.issues", json!({}))
        .await
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Namen der Reports im Exportkatalog.
pub async fn report_names(app: &App) -> Vec<String> {
    let exports = call(app, "export.catalog", Value::Null).await;
    exports["reports"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["items"].as_array().cloned().unwrap_or_default())
        .filter_map(|i| i["name"].as_str().map(str::to_string))
        .collect()
}

/// Name des Reports „AI Crawler Access“ (AI-121) im Exportkatalog: genau dieser Name oder `<Bereich>:AI Crawler Access`.
pub fn is_access_report(name: &str) -> bool {
    name == "AI Crawler Access" || name.ends_with(":AI Crawler Access")
}

/// Exportiert den Report „AI Crawler Access“ als CSV; Rückgabe Kopfzeile und Zeilen.
pub async fn export_access(app: &App, dir: &Path) -> (Vec<String>, Vec<Vec<String>>) {
    let names = report_names(app).await;
    let name = names
        .iter()
        .find(|n| is_access_report(n))
        .unwrap_or_else(|| panic!("Report „AI Crawler Access“ fehlt im Exportkatalog: {names:?}"))
        .clone();
    let result = outcome(
        app,
        "export.report",
        json!({"name": name, "dir": dir, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.report {name}: {e:?}"));
    let path = result["path"].as_str().expect("Pfad der Exportdatei");
    let text = std::fs::read_to_string(path).unwrap();
    let mut rows = parse_csv(text.trim_start_matches('\u{feff}'));
    assert!(!rows.is_empty(), "Export ohne Kopfzeile");
    let header = rows.remove(0);
    (header, rows)
}

/// Einfacher CSV-Leser (RFC 4180: Anführungszeichen, verdoppelte Anführungszeichen, Zeilenumbrüche in Feldern).
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// CSV-Zeilen als Abbildung Spaltenname → Wert.
pub fn records(header: &[String], rows: &[Vec<String>]) -> Vec<BTreeMap<String, String>> {
    rows.iter()
        .map(|r| {
            header
                .iter()
                .cloned()
                .zip(r.iter().cloned().chain(std::iter::repeat(String::new())))
                .collect()
        })
        .collect()
}

/// Die 25 nicht veralteten Tokens der Mindestliste (AI-120) mit Kategorie.
pub const NON_DEPRECATED: [(&str, &str); 25] = [
    ("GPTBot", "training"),
    ("OAI-SearchBot", "search"),
    ("ChatGPT-User", "user-fetch"),
    ("ClaudeBot", "training"),
    ("Claude-SearchBot", "search"),
    ("Claude-User", "user-fetch"),
    ("PerplexityBot", "search"),
    ("Perplexity-User", "user-fetch"),
    ("Google-Extended", "control-token"),
    ("Google-CloudVertexBot", "user-fetch"),
    ("Google-GeminiNotebook", "user-fetch"),
    ("Google-Agent", "user-fetch"),
    ("Applebot", "search"),
    ("Applebot-Extended", "control-token"),
    ("CCBot", "training"),
    ("Bytespider", "training"),
    ("Meta-ExternalAgent", "training"),
    ("Meta-ExternalFetcher", "user-fetch"),
    ("Amazonbot", "search"),
    ("DuckAssistBot", "search"),
    ("MistralAI-User", "user-fetch"),
    ("cohere-ai", "training"),
    ("YouBot", "search"),
    ("AI2Bot", "training"),
    ("Diffbot", "training"),
];

/// Veraltete Tokens der Mindestliste (AI-120).
pub const DEPRECATED: [&str; 2] = ["anthropic-ai", "Google-NotebookLM"];
