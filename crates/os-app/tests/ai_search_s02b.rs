//! KI-Suche nach M4-S02b über die App: AI-121 im Teilschritt „AI Search“ der Crawl-Analyse (Klärung K4-80),
//! `Blocked %` bei `robots.txt Error` ohne Grundmenge (K4-87), Host-Zeile der llms.txt-Filter in der Grundmenge des Tabs
//! „AI Search“ (K4-77) und die AI-123-Issues (UI-064 [M4], K4-76).
//!
//! Fixtures `tests/fixtures/ai/robots/` (M4-S01) und `tests/fixtures/ai/llms/`; nur lokale Testsites (`*.test` über
//! `network.resolve`), kein KI-Anbieter.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_analyze::ai_search::access::{self, INTERNAL_COLUMN_SQL, REPORT_NAME};
use os_analyze::ai_search::catalog::{Catalog, Category};
use os_analyze::ai_search::llms_txt::LLMS_FILTERS;
use os_analyze::state::AnalysisSnapshot;
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, CallCtx, CmdError, WindowId};
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::MemorySecretStore;
use os_model::{AnalysisStep, CrawlConfig, CrawlState, RobotsUnreachablePolicy, StepState};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{fixtures_root, TestSite};
use serde_json::{json, Value};

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

/// App mit Schalter „KI (Vorschau)“ `on` im Einstellungsordner `home`.
fn app(home: &Path, on: bool) -> App {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = on;
    s.save(home).unwrap();
    App::new(AppConfig::new(home).with_secrets(Arc::new(MemorySecretStore::new())))
        .expect("App startet")
}

/// Crawl eines Hosts der Testsite (Engine ohne Crawl-Analyse); `*.test` steht in der gespeicherten Konfiguration.
async fn crawl(site: &TestSite, host: &str, mut cfg: CrawlConfig, dir: &Path) -> PathBuf {
    cfg.robots.retries = 0;
    cfg.network.resolve.push(format!("*.test={}", site.addr()));
    let deps = os_engine::testing::test_deps();
    let fetch_cfg =
        os_fetch::FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone())
            .expect("Abruf-Konfiguration");
    let fetcher = Arc::new(os_fetch::HttpFetcher::new(fetch_cfg).expect("Abrufer"));
    let path = dir.join(format!("{host}.ospider"));
    let handle = start_crawl(
        fetcher,
        CrawlRequest {
            config: cfg,
            source: CrawlSource::Spider {
                start_url: format!("http://{host}:{}/", site.port()),
            },
            file: path.clone(),
            project: "ai-s02b".into(),
            name: host.into(),
        },
        deps,
    )
    .await
    .expect("Crawl startet");
    handle.wait().await.expect("Crawl endet");
    path
}

/// Öffnet die Datei in der App als aktuelle Sitzung des Fensters `main`.
fn open_in(app: &App, path: &Path) {
    let stored = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let key = CrawlKey(format!("s02b-{}", path.display()));
    app.register_crawl(key.clone(), path.to_path_buf());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.to_path_buf(),
            config: Arc::new(stored),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

/// Command mit Operation: Ergebnis der Operation abwarten.
async fn op(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let handle = app.dispatch(ctx(), name, args).await?;
    let id = handle["opId"].as_str().expect("OpHandle").to_string();
    let status = app.ops().wait(&id).await.expect("Operation bekannt");
    match status.state {
        OpState::Done => Ok(status.result.unwrap_or(Value::Null)),
        _ => Err(status.error.expect("Fehler")),
    }
}

async fn search(app: &App, args: Value) -> Value {
    op(app, "ai.searchRun", args).await.expect("ai.searchRun")
}

/// Crawl-Analyse der App (alle Teilschritte, `analysis.start`).
async fn analyse(app: &App) {
    op(app, "analysis.start", json!({"steps": null}))
        .await
        .expect("analysis.start");
}

async fn call(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(ctx(), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn origin(site: &TestSite, host: &str) -> String {
    format!("http://{host}:{}", site.port())
}

fn read_file(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap()
}

fn step_state(path: &Path) -> Option<StepState> {
    AnalysisSnapshot::load(&read_file(path))
        .unwrap()
        .record(AnalysisStep::AiSearch)
        .map(|r| r.state)
}

/// Werte der Internal-Spalten je interner HTML-URL über die SQL-Ausdrücke für M4-D02a.
fn internal_columns(path: &Path) -> Vec<[Option<String>; 3]> {
    let f = read_file(path);
    let sql = format!(
        "SELECT {}, {}, {} FROM urls u WHERE u.is_internal = 1 AND u.content_class = 'HTML' ORDER BY u.id",
        INTERNAL_COLUMN_SQL[0].1, INTERNAL_COLUMN_SQL[1].1, INTERNAL_COLUMN_SQL[2].1
    );
    let mut stmt = f.conn().prepare(&sql).unwrap();
    let rows = stmt
        .query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn training_tokens() -> String {
    Catalog::builtin()
        .default_selection()
        .into_iter()
        .filter(|e| e.category == Category::Training)
        .map(|e| e.token.clone())
        .collect::<Vec<_>>()
        .join(",")
}

/// Zeilen eines llms.txt-Filters in der Grundmenge des Tabs „AI Search“.
fn tab_rows(path: &Path, filter: &str) -> Vec<String> {
    let predicate = LLMS_FILTERS.iter().find(|f| f.0 == filter).unwrap().2;
    let population = os_analyze::tabs::ai_search::POPULATION;
    let f = read_file(path);
    let mut stmt = f
        .conn()
        .prepare(&format!(
            "SELECT u.url FROM urls u WHERE {population} AND {predicate} ORDER BY u.id"
        ))
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Trefferzahl eines Filters über `catalog.filterCounts`.
async fn filter_count(app: &App, tab: &str, filter: &str) -> Option<u64> {
    let counts = call(app, "catalog.filterCounts", json!({})).await;
    counts["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["tab"] == tab && f["filter"]["id"] == filter)
        .and_then(|f| f["filter"]["count"].as_u64())
}

/// Issue-Zeilen des Tabs „AI Search“ (`sidebar.issues`).
async fn ai_search_issues(app: &App) -> Vec<Value> {
    call(app, "sidebar.issues", json!({}))
        .await
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r["tab"] == "AI Search")
        .collect()
}

// spec: AI-121 [M4]
// Nachtrag 29.11.2026 (K4-87): `ai-5xx.test`, „Host als gesperrt behandeln“, kein Abruf außer robots.txt → je Token
// `Access = robots.txt Error`, `Homepage Allowed = false`, `Blocked URLs = 0`, `Blocked % = 100.00` (auch im Report).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_error_with_blocked_host_is_fully_blocked_without_crawled_urls() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let mut cfg = CrawlConfig::default();
    cfg.robots.unreachable_policy = RobotsUnreachablePolicy::BlockHost;
    let path = crawl(&site, "ai-5xx.test", cfg, dir.path()).await;
    let paths: Vec<String> = site
        .requests()
        .iter()
        .filter(|r| r.host == "ai-5xx.test")
        .map(|r| r.path_and_query.clone())
        .collect();
    assert!(
        paths.iter().all(|p| p == "/robots.txt"),
        "nur robots.txt abgerufen: {paths:?}"
    );
    open_in(&app, &path);
    let result = search(&app, json!({"tasks": ["robots"]})).await;
    let h = origin(&site, "ai-5xx.test");
    let rows: Vec<&Value> = result["access"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["host"] == h)
        .collect();
    assert_eq!(rows.len(), Catalog::builtin().default_selection().len());
    for r in rows {
        assert_eq!(r["access"], "robots.txt Error", "{r}");
        assert_eq!(r["homepageAllowed"], false, "{r}");
        assert_eq!(r["blockedUrls"], 0, "{r}");
        assert_eq!(r["totalUrls"], 0, "{r}");
        assert_eq!(r["blockedPct"], "100.00", "{r}");
    }
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let saved = os_export::save_report(
        &read_file(&path),
        &read_file(&path).config().unwrap(),
        REPORT_NAME,
        &out,
        os_export::types::Format::Csv,
    )
    .unwrap();
    let text = std::fs::read_to_string(&saved.files[0].path).unwrap();
    let gpt = text
        .lines()
        .find(|l| l.contains(",GPTBot,"))
        .expect("Zeile GPTBot");
    assert!(gpt.contains(",false,0,100.00,robots.txt Error"), "{gpt}");
}

// spec: AI-121 [M4]
// Nachtrag 29.11.2026 (K4-80): `ai-mixed.test`, Schalter an, Standardprofil → nach der Crawl-Analyse enthalten das
// gespeicherte Ergebnis (Report „AI Crawler Access“) und die Internal-Spalten die Werte, ohne „Zugriff auswerten“; die
// Analyse sendet keinen Request (Request-Log gleich wie mit `analysis.ai_search = false`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crawl_analysis_evaluates_access_without_requests() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let path = crawl(&site, "ai-mixed.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path);
    assert!(access::load(read_file(&path).conn()).unwrap().is_none());
    let before = site.total_requests();
    analyse(&app).await;
    assert_eq!(site.total_requests(), before, "keine Requests der Analyse");
    assert_eq!(step_state(&path), Some(StepState::Done));
    let stored = access::load(read_file(&path).conn()).unwrap().unwrap();
    assert!(stored.default_selection);
    assert_eq!(
        stored.rows.len(),
        Catalog::builtin().default_selection().len()
    );
    let gpt = stored.rows.iter().find(|r| r.token == "GPTBot").unwrap();
    assert_eq!(
        (gpt.access.as_str(), gpt.matched_group.as_str()),
        ("Blocked", "GPTBot")
    );
    let oai = stored
        .rows
        .iter()
        .find(|r| r.token == "OAI-SearchBot")
        .unwrap();
    assert_eq!(oai.access, "Allowed");
    let training = training_tokens();
    let cols = internal_columns(&path);
    assert!(!cols.is_empty());
    for [search, train, user] in &cols {
        assert_eq!((search, user), (&None, &None));
        assert_eq!(train.as_deref(), Some(training.as_str()));
    }
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let saved = os_export::save_report(
        &read_file(&path),
        &read_file(&path).config().unwrap(),
        REPORT_NAME,
        &out,
        os_export::types::Format::Csv,
    )
    .unwrap();
    let text = std::fs::read_to_string(&saved.files[0].path).unwrap();
    assert_eq!(text.lines().count(), 1 + stored.rows.len(), "{text}");

    // Vergleich: derselbe Crawl mit `analysis.ai_search = false` – Teilschritt übersprungen, ebenfalls kein Request.
    let mut off = CrawlConfig::default();
    off.analysis.ai_search = false;
    let site2 = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir2 = tempfile::tempdir().unwrap();
    let path2 = crawl(&site2, "ai-mixed.test", off, dir2.path()).await;
    open_in(&app, &path2);
    let before2 = site2.total_requests();
    analyse(&app).await;
    assert_eq!(site2.total_requests(), before2);
    assert_eq!(before2, before, "Request-Log gleich ohne Teilschritt");
    assert_eq!(step_state(&path2), Some(StepState::Skipped));
    assert!(access::load(read_file(&path2).conn()).unwrap().is_none());
}

// spec: AI-121 [M4]
// Nachtrag 29.11.2026 (K4-80): Ausgewertet werden die zuletzt gewählten Tokens (gespeichert mit dem Ergebnis); die
// Schaltfläche „Zugriff auswerten“ (`ai.searchRun`) wertet mit einer anderen Auswahl neu aus.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crawl_analysis_keeps_the_last_token_selection() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let path = crawl(&site, "ai-mixed.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path);
    search(
        &app,
        json!({"tasks": ["robots"], "tokens": ["GPTBot", "ClaudeBot"]}),
    )
    .await;
    analyse(&app).await;
    let stored = access::load(read_file(&path).conn()).unwrap().unwrap();
    assert!(!stored.default_selection);
    assert_eq!(stored.tokens, ["GPTBot", "ClaudeBot"]);
    let tokens: Vec<&str> = stored.rows.iter().map(|r| r.token.as_str()).collect();
    assert_eq!(tokens, ["GPTBot", "ClaudeBot"]);
    // Zurück zur Standardauswahl über die Schaltfläche; die nächste Analyse bleibt dabei.
    search(&app, json!({"tasks": ["robots"]})).await;
    analyse(&app).await;
    let stored = access::load(read_file(&path).conn()).unwrap().unwrap();
    assert!(stored.default_selection);
    assert_eq!(
        stored.rows.len(),
        Catalog::builtin().default_selection().len()
    );
}

// spec: AI-121 [M4]
// Nachtrag 29.11.2026 (K4-80): Schalter aus → keine Auswertung; ein späterer Export vor erneuter Analyse verwirft eine
// gespeicherte Auswertung nicht. Auflage K4-80: Wege über `ensure_analysis` mit der Standard-Registry (z. B. vor
// analyseabhängigen Exporten) löschen keine gespeicherte Auswertung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switch_off_and_ensure_analysis_keep_a_stored_evaluation() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();

    // Schalter aus von Anfang an: keine Auswertung.
    let off = app(&dir.path().join("home-off"), false);
    let fresh = crawl(&site, "ai-partial.test", CrawlConfig::default(), dir.path()).await;
    open_in(&off, &fresh);
    analyse(&off).await;
    assert_eq!(step_state(&fresh), Some(StepState::Skipped));
    assert!(access::load(read_file(&fresh).conn()).unwrap().is_none());

    // Auswertung mit Schalter an, danach Analyse mit Schalter aus: gespeicherte Auswertung bleibt.
    let on = app(&dir.path().join("home-on"), true);
    let path = crawl(&site, "ai-mixed.test", CrawlConfig::default(), dir.path()).await;
    open_in(&on, &path);
    analyse(&on).await;
    let stored = access::load(read_file(&path).conn()).unwrap().unwrap();
    let cols = internal_columns(&path);
    drop(on);
    open_in(&off, &path);
    analyse(&off).await;
    assert_eq!(step_state(&path), Some(StepState::Skipped));
    assert_eq!(
        access::load(read_file(&path).conn()).unwrap(),
        Some(stored.clone())
    );
    assert_eq!(internal_columns(&path), cols);

    // Export vor erneuter Analyse: `ensure_analysis` mit der Standard-Registry führt den veralteten Teilschritt aus
    // (Stub in os-analyze) und lässt die Auswertung stehen; der Report enthält sie.
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let cfg = file.config().unwrap();
    os_analyze::analysis::mark_stale(&file, &[AnalysisStep::AiSearch]).unwrap();
    let outcome =
        os_analyze::analysis::ensure_analysis(&file, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(outcome
        .steps
        .iter()
        .any(|(s, _)| *s == AnalysisStep::AiSearch));
    drop(file);
    assert_eq!(
        access::load(read_file(&path).conn()).unwrap(),
        Some(stored.clone())
    );
    assert_eq!(internal_columns(&path), cols);
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let saved = os_export::save_report(
        &read_file(&path),
        &cfg,
        REPORT_NAME,
        &out,
        os_export::types::Format::Csv,
    )
    .unwrap();
    let text = std::fs::read_to_string(&saved.files[0].path).unwrap();
    assert_eq!(text.lines().count(), 1 + stored.rows.len());
}

// spec: AI-123
// spec: UI-064 [M4]
// Nachtrag 29.11.2026 (K4-77): Ein Host, dessen Startseite mit 301 weiterleitet und dessen llms.txt ungültig ist → eine
// Zeile in `Invalid llms.txt` (nicht die Startseite), Issue `Invalid llms.txt` mit 1 URL; `llms-404.test` → genau eine
// Zeile in `Missing llms.txt`, kein Issue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn llms_filters_show_one_host_row_within_the_population() {
    let site = TestSite::start_dir(fixtures_root().join("ai/llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);

    let path = crawl(
        &site,
        "llms-redirect.test",
        CrawlConfig::default(),
        dir.path(),
    )
    .await;
    let h = origin(&site, "llms-redirect.test");
    let home: (Option<i64>, String) = read_file(&path)
        .conn()
        .query_row(
            "SELECT status_code, content_class FROM urls WHERE url = ?1",
            [format!("{h}/")],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(home.0, Some(301), "Vorbedingung: Startseite leitet weiter");
    open_in(&app, &path);
    let result = search(&app, json!({"tasks": ["llms"]})).await;
    let file = result["llms"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["host"] == h && f["file"] == "llms.txt")
        .unwrap()
        .clone();
    assert_eq!(file["valid"], false, "{file}");
    assert_eq!(
        tab_rows(&path, "Invalid llms.txt"),
        [format!("{h}/start.html")]
    );
    assert_eq!(
        filter_count(&app, "AI Search", "Invalid llms.txt").await,
        Some(1)
    );
    let issues = ai_search_issues(&app).await;
    let invalid = issues
        .iter()
        .find(|r| r["filter"] == "Invalid llms.txt")
        .unwrap_or_else(|| panic!("Issue fehlt: {issues:?}"));
    assert_eq!(invalid["count"], 1, "{invalid}");
    assert_eq!(invalid["type"], "warning", "{invalid}");
    assert_eq!(invalid["priority"], "low", "{invalid}");

    let path = crawl(&site, "llms-404.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path);
    search(&app, json!({"tasks": ["llms"]})).await;
    let h = origin(&site, "llms-404.test");
    assert_eq!(tab_rows(&path, "Missing llms.txt"), [format!("{h}/")]);
    assert_eq!(
        filter_count(&app, "AI Search", "Missing llms.txt").await,
        Some(1)
    );
    assert!(ai_search_issues(&app).await.is_empty());
}

// spec: UI-064 [M4]
// Plan M4 E1 (E-2 b): Mit Schalter „KI (Vorschau)“ aus erscheinen die AI-Search-Issues nicht, auch wenn die Crawl-Datei
// die Marken einer früheren Prüfung enthält.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ai_search_issues_are_hidden_with_the_switch_off() {
    let site = TestSite::start_dir(fixtures_root().join("ai/llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let on = app(&dir.path().join("home-on"), true);
    let path = crawl(&site, "llms-links.test", CrawlConfig::default(), dir.path()).await;
    open_in(&on, &path);
    search(&on, json!({"tasks": ["llms"]})).await;
    let rows = ai_search_issues(&on).await;
    assert!(
        rows.iter()
            .any(|r| r["filter"] == "llms.txt With Broken Links"),
        "{rows:?}"
    );
    drop(on);
    let off = app(&dir.path().join("home-off"), false);
    open_in(&off, &path);
    assert!(!tab_rows(&path, "llms.txt With Broken Links").is_empty());
    let rows = ai_search_issues(&off).await;
    assert!(
        rows.is_empty(),
        "AI-Search-Issues mit Schalter aus: {rows:?}"
    );
}

/// Alle Textinhalte der Dateien unter `dir` (rekursiv), mit ihren Pfaden.
fn texts_under(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read_to_string(&p).unwrap_or_default()));
            }
        }
    }
    out
}

/// Prüft llms-links.test mit Schalter an; Rückgabe Pfad der Crawl-Datei (Marke „llms.txt With Broken Links“ gesetzt).
async fn checked_links_file(site: &TestSite, dir: &Path) -> PathBuf {
    let on = app(&dir.join("home-on"), true);
    let path = crawl(site, "llms-links.test", CrawlConfig::default(), dir).await;
    open_in(&on, &path);
    search(&on, json!({"tasks": ["llms"]})).await;
    // Crawl-Analyse, damit der Report „Crawl Overview“ verfügbar ist (OUT-112).
    analyse(&on).await;
    assert!(!tab_rows(&path, "llms.txt With Broken Links").is_empty());
    path
}

// spec: UI-064 [M4]
// Plan M4 E1 (E-2 b): Bulk Export › Issues (`Issues:All Issues`) und der Export des Issues-Panels nennen mit Schalter
// aus keine AI-Search-Issues, mit Schalter an schon.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issues_exports_hide_ai_search_issues_with_the_switch_off() {
    let site = TestSite::start_dir(fixtures_root().join("ai/llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = checked_links_file(&site, dir.path()).await;
    for on in [true, false] {
        let app = app(&dir.path().join(format!("home-{on}")), on);
        open_in(&app, &path);
        let out = dir.path().join(format!("bulk-{on}"));
        std::fs::create_dir_all(&out).unwrap();
        op(
            &app,
            "export.bulk",
            json!({"name": "Issues:All Issues", "dir": out, "format": "csv", "singleWorkbook": false}),
        )
        .await
        .expect("export.bulk");
        let panel = dir.path().join(format!("panel-{on}.csv"));
        op(
            &app,
            "export.issues",
            json!({"which": "issues", "path": panel, "format": "csv"}),
        )
        .await
        .expect("export.issues");
        let mut files = texts_under(&out);
        files.push((panel.clone(), std::fs::read_to_string(&panel).unwrap()));
        let hits: Vec<&PathBuf> = files
            .iter()
            .filter(|(p, t)| {
                t.contains("llms.txt With Broken Links") || p.to_string_lossy().contains("llms")
            })
            .map(|(p, _)| p)
            .collect();
        assert_eq!(!hits.is_empty(), on, "Schalter {on}: {hits:?}");
    }
}

// spec: UI-064 [M4]
// Plan M4 E1 (E-2 b): Der Report „Crawl Overview“ zählt mit Schalter aus keine Issues der KI-Tabs und nennt keinen
// KI-Tab; mit Schalter an steht der Tab „AI Search“ darin.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crawl_overview_report_hides_ai_tabs_with_the_switch_off() {
    let site = TestSite::start_dir(fixtures_root().join("ai/llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = checked_links_file(&site, dir.path()).await;
    let mut low_issues = Vec::new();
    for on in [true, false] {
        let app = app(&dir.path().join(format!("home-{on}")), on);
        open_in(&app, &path);
        let out = dir.path().join(format!("overview-{on}"));
        std::fs::create_dir_all(&out).unwrap();
        let result = op(
            &app,
            "export.report",
            json!({"name": "Crawl Overview", "dir": out, "format": "csv", "singleWorkbook": false}),
        )
        .await
        .expect("export.report");
        let text = std::fs::read_to_string(result["path"].as_str().unwrap()).unwrap();
        assert_eq!(text.contains("AI Search"), on, "Schalter {on}");
        let line = text
            .lines()
            .find(|l| l.contains("Issues (Low)"))
            .unwrap_or_else(|| panic!("Zeile Issues (Low): {text}"))
            .to_string();
        low_issues.push(line);
    }
    assert_ne!(low_issues[0], low_issues[1], "{low_issues:?}");
}
