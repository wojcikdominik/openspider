//! KI-Suche über die App (M4-S02): `ai.searchRun` gegen gecrawlte Fixture-Sites.
//!
//! * AI-121: `tests/fixtures/ai/robots/` (sechs Hosts, M4-S01) – Auswertung über den robots.txt-Parser des Crawls
//!   (Adapter `CrawlRobots`, `RobotsTxt::group_for`), Speichern, Report „AI Crawler Access“, Lesefunktion der Sperren
//!   je URL, Auswahl der Tokens, keine zusätzlichen Requests (Request-Log der Testsite).
//! * AI-123: `tests/fixtures/ai/search-llms/` – Abruf von `/llms.txt` und `/llms-full.txt` je Host mit Crawl-User-Agent,
//!   robots.txt-Modus und Rate-Limit, Prüfung, Linkabgleich, Marken der llms.txt-Filter.
//!
//! Nur lokale Testsites (`*.test` über `network.resolve`), kein KI-Anbieter, kein Schlüsselbund.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_analyze::ai_search::access::{self, INTERNAL_COLUMN_SQL, REPORT_NAME};
use os_analyze::ai_search::catalog::{Catalog, Category};
use os_analyze::ai_search::llms_txt::{self, LLMS_FILTERS};
use os_analyze::ai_search::robots::REPORT_COLUMNS;
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, CallCtx, CmdError, ErrorCode, WindowId};
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::MemorySecretStore;
use os_model::{CrawlConfig, CrawlState, RobotsUnreachablePolicy};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{fixtures_root, TestSite};
use serde_json::{json, Value};

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

/// App mit Schalter „KI (Vorschau)“ `on`, Speicher-Schlüsselbund.
fn app(home: &Path, on: bool) -> App {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = on;
    s.save(home).unwrap();
    App::new(AppConfig::new(home).with_secrets(Arc::new(MemorySecretStore::new())))
        .expect("App startet")
}

/// Crawl eines Hosts der Testsite; `*.test` steht in der gespeicherten Konfiguration (für die Abrufe der App).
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
            project: "ai-s02".into(),
            name: host.into(),
        },
        deps,
    )
    .await
    .expect("Crawl startet");
    handle.wait().await.expect("Crawl endet");
    path
}

/// Öffnet die Datei in der App; `cfg` überschreibt die gespeicherte Konfiguration der Sitzung (Einstellungsänderung).
fn open_in(app: &App, path: &Path, cfg: Option<CrawlConfig>) {
    let stored = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let key = CrawlKey(format!("s02-{}", path.display()));
    app.register_crawl(key.clone(), path.to_path_buf());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.to_path_buf(),
            config: Arc::new(cfg.unwrap_or(stored)),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

async fn try_run(app: &App, args: Value) -> Result<Value, CmdError> {
    let handle = app.dispatch(ctx(), "ai.searchRun", args).await?;
    let id = handle["opId"].as_str().expect("OpHandle").to_string();
    let status = app.ops().wait(&id).await.expect("Operation bekannt");
    match status.state {
        OpState::Done => Ok(status.result.expect("Ergebnis")),
        _ => Err(status.error.expect("Fehler")),
    }
}

async fn run(app: &App, args: Value) -> Value {
    try_run(app, args).await.expect("ai.searchRun")
}

fn origin(site: &TestSite, host: &str) -> String {
    format!("http://{host}:{}", site.port())
}

fn row<'a>(result: &'a Value, host: &str, token: &str) -> &'a Value {
    result["access"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["host"] == host && r["token"] == token)
        .unwrap_or_else(|| panic!("Zeile {host} {token}"))
}

fn tokens_of(cat: Category) -> Vec<String> {
    Catalog::builtin()
        .default_selection()
        .into_iter()
        .filter(|e| e.category == cat)
        .map(|e| e.token.clone())
        .collect()
}

/// CSV nach RFC 4180 (Anführungszeichen, verdoppelte Anführungszeichen, Zeilenende CRLF oder LF).
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, c) => cell.push(c),
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut cell)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn read_file(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap()
}

/// Werte der Internal-Spalten je URL über die SQL-Ausdrücke für M4-D02a.
fn internal_columns(path: &Path) -> Vec<(String, [Option<String>; 3])> {
    let f = read_file(path);
    let sql = format!(
        "SELECT u.url, {}, {}, {} FROM urls u WHERE u.is_internal = 1 AND u.content_class = 'HTML' ORDER BY u.id",
        INTERNAL_COLUMN_SQL[0].1, INTERNAL_COLUMN_SQL[1].1, INTERNAL_COLUMN_SQL[2].1
    );
    let mut stmt = f.conn().prepare(&sql).unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?])))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

// spec: AI-121 [M4]
// Gegen gespeicherte Crawls über den echten Parser: GPTBot `Blocked` (Gruppe GPTBot), OAI-SearchBot `Allowed` (`*`);
// Ergebnis und Sperren je URL stehen danach in der Crawl-Datei; die Auswertung sendet keinen Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_report_through_the_crawl_parser_without_requests() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);

    // ai-mixed.test: Training gesperrt (eigene Gruppe), Suche erlaubt (`*`).
    let path = crawl(&site, "ai-mixed.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let before = site.total_requests();
    let result = run(&app, json!({"tasks": ["robots"]})).await;
    assert_eq!(site.total_requests(), before, "keine zusätzlichen Requests");
    let h = origin(&site, "ai-mixed.test");
    let gpt = row(&result, &h, "GPTBot");
    assert_eq!(gpt["access"], "Blocked");
    assert_eq!(gpt["matchedGroup"], "GPTBot");
    assert_eq!(gpt["homepageAllowed"], false);
    assert_eq!(gpt["matchedRule"], "Disallow: /");
    let oai = row(&result, &h, "OAI-SearchBot");
    assert_eq!(oai["access"], "Allowed");
    assert_eq!(oai["matchedGroup"], "*");
    assert_eq!(oai["blockedPct"], "0.00");
    // Standardauswahl: alle nicht veralteten Tokens.
    assert_eq!(result["access"]["defaultSelection"], true);
    assert_eq!(
        result["access"]["rows"].as_array().unwrap().len(),
        Catalog::builtin().default_selection().len()
    );
    // Kontroll-Tokens: Hinweis in `Note`.
    let ext = row(&result, &h, "Google-Extended");
    assert_eq!(ext["noteKind"], "control-token");
    assert!(!ext["note"].as_str().unwrap().is_empty());
    // Sperren je URL: nur Training, in Katalogreihenfolge (Lesefunktion und SQL-Ausdrücke für M4-D02a).
    let training = tokens_of(Category::Training).join(",");
    let cols = internal_columns(&path);
    assert_eq!(cols.len(), 3);
    for (url, [search, train, user]) in &cols {
        assert_eq!((search, user), (&None, &None), "{url}");
        assert_eq!(train.as_deref(), Some(training.as_str()), "{url}");
    }
    let f = read_file(&path);
    let all = access::all_url_blocks(f.conn()).unwrap();
    assert_eq!(all.len(), 3);
    let first = all.keys().next().copied().unwrap();
    let one = access::url_blocks(f.conn(), first).unwrap();
    assert_eq!(one.training, tokens_of(Category::Training));
    assert!(one.search.is_empty() && one.user_fetch.is_empty());
    assert_eq!(one.blocked_categories(), [Category::Training]);
    let stored = access::load(f.conn()).unwrap().unwrap();
    assert_eq!(
        stored.rows.len(),
        Catalog::builtin().default_selection().len()
    );

    // ai-partial.test: `Disallow: /intern/` für ClaudeBot, 10 von 40 HTML-URLs → `Partially Blocked`, 25.00.
    let path = crawl(&site, "ai-partial.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let before = site.total_requests();
    let result = run(&app, json!({"tasks": ["robots"]})).await;
    assert_eq!(site.total_requests(), before, "keine zusätzlichen Requests");
    let h = origin(&site, "ai-partial.test");
    let claude = row(&result, &h, "ClaudeBot");
    assert_eq!(claude["access"], "Partially Blocked");
    assert_eq!(claude["blockedPct"], "25.00");
    assert_eq!(
        (claude["blockedUrls"].as_u64(), claude["totalUrls"].as_u64()),
        (Some(10), Some(40))
    );
    assert_eq!(claude["matchedGroup"], "ClaudeBot");
    assert_eq!(row(&result, &h, "GPTBot")["matchedGroup"], "none");
    let blocked: Vec<_> = internal_columns(&path)
        .into_iter()
        .filter(|(_, c)| c[1].is_some())
        .collect();
    assert_eq!(blocked.len(), 10);
    assert!(blocked
        .iter()
        .all(|(url, c)| url.contains("/intern/") && c[1].as_deref() == Some("ClaudeBot")));

    // ai-none.test: keine robots.txt → `No robots.txt`.
    let path = crawl(&site, "ai-none.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let result = run(&app, json!({"tasks": ["robots"]})).await;
    assert!(result["access"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["access"] == "No robots.txt" && r["homepageAllowed"] == true));
    assert!(internal_columns(&path)
        .iter()
        .all(|(_, c)| c.iter().all(Option::is_none)));
}

// spec: AI-121 [M4]
// `ai-5xx.test` mit beiden Einstellungen von `robots.unreachable_policy` → `robots.txt Error`; `Homepage Allowed` und
// `Blocked %` folgen der Einstellung (100.00 bzw. 0.00). Eine neue Auswertung ersetzt die gespeicherten Sperren.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_error_follows_the_unreachable_policy() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let mut allow = CrawlConfig::default();
    allow.robots.unreachable_policy = RobotsUnreachablePolicy::AllowAll;
    let path = crawl(&site, "ai-5xx.test", allow, dir.path()).await;
    let h = origin(&site, "ai-5xx.test");
    let stored = read_file(&path).config().unwrap();

    let mut block = stored.clone();
    block.robots.unreachable_policy = RobotsUnreachablePolicy::BlockHost;
    open_in(&app, &path, Some(block));
    let result = run(&app, json!({"tasks": ["robots"]})).await;
    let gpt = row(&result, &h, "GPTBot");
    assert_eq!(gpt["access"], "robots.txt Error");
    assert_eq!(gpt["homepageAllowed"], false);
    assert_eq!(gpt["blockedPct"], "100.00");
    assert_eq!(result["access"]["unreachablePolicy"], "block_host");
    assert!(internal_columns(&path).iter().all(|(_, c)| c[0].is_some()));

    open_in(&app, &path, Some(stored));
    let result = run(&app, json!({"tasks": ["robots"]})).await;
    let gpt = row(&result, &h, "GPTBot");
    assert_eq!(gpt["access"], "robots.txt Error");
    assert_eq!(gpt["homepageAllowed"], true);
    assert_eq!(gpt["blockedPct"], "0.00");
    assert!(internal_columns(&path)
        .iter()
        .all(|(_, c)| c.iter().all(Option::is_none)));
}

// spec: AI-121 [M4]
// Auswahl der Tokens: nur die gewählten (Schreibweise egal, unbekannte ignoriert); Kontroll-Tokens in keiner
// Internal-Spalte. `tasks: ["results"]` liefert den gespeicherten Stand ohne neue Auswertung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn token_selection_and_stored_results() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let path = crawl(
        &site,
        "ai-block-all.test",
        CrawlConfig::default(),
        dir.path(),
    )
    .await;
    open_in(&app, &path, None);

    let empty = run(&app, json!({"tasks": ["results"]})).await;
    assert_eq!(empty["access"], Value::Null);
    assert_eq!(empty["llms"], Value::Null);
    let catalog = empty["catalog"].as_array().unwrap();
    assert_eq!(catalog.len(), Catalog::builtin().len());
    let defaults = catalog
        .iter()
        .filter(|e| e["defaultSelected"] == true)
        .count();
    assert_eq!(defaults, Catalog::builtin().default_selection().len());
    assert!(catalog
        .iter()
        .filter(|e| e["deprecated"] == true)
        .all(|e| e["defaultSelected"] == false));

    let result = run(
        &app,
        json!({"tasks": ["robots"], "tokens": ["gptbot", "Google-Extended", "gibt-es-nicht"]}),
    )
    .await;
    let rows = result["access"]["rows"].as_array().unwrap();
    let tokens: Vec<&str> = rows.iter().map(|r| r["token"].as_str().unwrap()).collect();
    assert_eq!(tokens, ["GPTBot", "Google-Extended"]);
    assert_eq!(result["access"]["defaultSelection"], false);
    assert_eq!(
        result["access"]["tokens"],
        json!(["GPTBot", "Google-Extended"])
    );
    assert!(rows.iter().all(|r| r["access"] == "Blocked"));
    for (_, [search, training, user]) in internal_columns(&path) {
        assert_eq!(training.as_deref(), Some("GPTBot"));
        assert_eq!((search, user), (None, None));
    }
    let again = run(&app, json!({"tasks": ["results"]})).await;
    assert_eq!(again["access"], result["access"]);
}

// spec: OUT-194 [M4]
// Report „AI:AI Crawler Access“: nach der Auswertung eine Zeile je (Host, Token) mit den Spalten aus AI-121; ohne
// Auswertung nur die Kopfzeile, kein Abbruch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ai_crawler_access_report_is_saved_from_the_stored_result() {
    let site = TestSite::start_dir(fixtures_root().join("ai/robots"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let path = crawl(&site, "ai-mixed.test", CrawlConfig::default(), dir.path()).await;
    let cfg = read_file(&path).config().unwrap();
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();

    let before = os_export::save_report(
        &read_file(&path),
        &cfg,
        REPORT_NAME,
        &out,
        os_export::types::Format::Csv,
    )
    .expect("Report ohne Auswertung");
    let text = std::fs::read_to_string(&before.files[0].path).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");

    open_in(&app, &path, None);
    run(&app, json!({"tasks": ["robots"]})).await;
    let saved = os_export::save_report(
        &read_file(&path),
        &cfg,
        "ai:ai crawler access",
        &out,
        os_export::types::Format::Csv,
    )
    .unwrap();
    let file = &saved.files[0].path;
    assert!(
        file.ends_with("ai_ai_crawler_access.csv"),
        "{}",
        file.display()
    );
    let text = std::fs::read_to_string(file).unwrap();
    let mut lines = csv_rows(text.trim_start_matches('\u{feff}'));
    let header = lines.remove(0);
    assert_eq!(header, REPORT_COLUMNS);
    let rows = lines;
    assert_eq!(rows.len(), Catalog::builtin().default_selection().len());
    let h = origin(&site, "ai-mixed.test");
    let gpt = rows.iter().find(|r| r[1] == "GPTBot").unwrap();
    assert_eq!(gpt[0], h);
    assert_eq!(gpt[3], "training");
    assert_eq!(gpt[4], "GPTBot");
    assert_eq!(gpt[5], "false");
    assert_eq!(gpt[8], "Blocked");
    assert_eq!(gpt[9], "Disallow: /");
    let oai = rows.iter().find(|r| r[1] == "OAI-SearchBot").unwrap();
    assert_eq!(
        (oai[4].as_str(), oai[7].as_str(), oai[8].as_str()),
        ("*", "0.00", "Allowed")
    );
    let ext = rows.iter().find(|r| r[1] == "Google-Extended").unwrap();
    assert!(!ext[10].is_empty());
}

// spec: AI-121 [M4]
// Plan M4 E1 (E-2 b): Ohne Schalter „KI (Vorschau)“ läuft nichts und es geht kein Request hinaus.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switch_off_runs_nothing() {
    let site = TestSite::start_dir(fixtures_root().join("ai/search-llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), false);
    let path = crawl(&site, "llms-valid.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let before = site.total_requests();
    let err = app
        .dispatch(ctx(), "ai.searchRun", json!({}))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
    assert_eq!(err.message_key, "err-ai-preview-off");
    assert_eq!(site.total_requests(), before);
    let f = read_file(&path);
    assert!(access::load(f.conn()).unwrap().is_none());
    assert!(llms_txt::load(f.conn()).unwrap().is_none());
}

fn llms_file<'a>(result: &'a Value, host: &str, file: &str) -> &'a Value {
    result["llms"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["host"] == host && f["file"] == file)
        .unwrap_or_else(|| panic!("{host} {file}"))
}

fn requests_to(site: &TestSite, host: &str, path: &str) -> Vec<os_testsite::RequestRecord> {
    site.requests()
        .into_iter()
        .filter(|r| r.host == host && r.path_and_query == path)
        .collect()
}

fn header(r: &os_testsite::RequestRecord, name: &str) -> Option<String> {
    r.headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

/// Ob die Marke an einer URL steht (über das Prädikat des Filters).
fn filtered(path: &Path, filter: &str) -> Vec<String> {
    let predicate = LLMS_FILTERS.iter().find(|f| f.0 == filter).unwrap().2;
    let f = read_file(path);
    let mut stmt = f
        .conn()
        .prepare(&format!(
            "SELECT u.url FROM urls u WHERE {predicate} ORDER BY u.id"
        ))
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

// spec: AI-123
// Gültige Datei → `Valid = true`, `Sections = 3`, `Links = 6`; einmal je Host mit dem Crawl-User-Agent und im Takt des
// Rate-Limits abgerufen; relative Links gegen die Datei-URL aufgelöst und mit den Crawl-Daten abgeglichen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn valid_llms_txt_is_fetched_once_with_the_crawl_identity() {
    let site = TestSite::start_dir(fixtures_root().join("ai/search-llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let mut cfg = CrawlConfig::default();
    cfg.speed.max_urls_per_sec = Some(10.0);
    let path = crawl(&site, "llms-valid.test", cfg, dir.path()).await;
    open_in(&app, &path, None);
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    assert_eq!(result["access"], Value::Null);
    let h = origin(&site, "llms-valid.test");
    let llms = llms_file(&result, &h, "llms.txt");
    assert_eq!(llms["state"], "checked");
    assert_eq!(llms["statusCode"], 200);
    assert_eq!(llms["valid"], true);
    assert_eq!(llms["sections"], 3);
    assert_eq!(llms["links"], 6);
    assert_eq!(llms["errors"], 0);
    assert_eq!(llms["encoding"], "UTF-8");
    assert_eq!(
        (
            &llms["brokenLinks"],
            &llms["nonIndexableLinks"],
            &llms["externalLinks"]
        ),
        (&json!(0), &json!(0), &json!(0))
    );
    let checks = llms["linkChecks"].as_array().unwrap();
    assert!(checks
        .iter()
        .all(|c| c["source"] == "crawl" && c["internal"] == true));
    let rel = checks.iter().find(|c| c["href"] == "blog/c.html").unwrap();
    assert_eq!(rel["url"], format!("{h}/blog/c.html"));
    let full = llms_file(&result, &h, "llms-full.txt");
    assert_eq!(full["state"], "checked");
    assert_eq!(full["valid"], true);
    assert_eq!(full["warnings"], 0);

    // Einmal je Datei, mit dem User-Agent des Crawls, Abstand nach dem Rate-Limit (10/s → 100 ms).
    let llms_req = requests_to(&site, "llms-valid.test", "/llms.txt");
    let full_req = requests_to(&site, "llms-valid.test", "/llms-full.txt");
    assert_eq!((llms_req.len(), full_req.len()), (1, 1));
    let start = requests_to(&site, "llms-valid.test", "/");
    assert_eq!(
        header(&llms_req[0], "user-agent"),
        header(&start[0], "user-agent")
    );
    assert!(header(&llms_req[0], "user-agent").is_some());
    let ts =
        |r: &os_testsite::RequestRecord| os_model::Timestamp::from_db(&r.ts).unwrap().unix_millis();
    assert!(ts(&full_req[0]) - ts(&llms_req[0]) >= 90, "Rate-Limit");
    // Keine Marke an einer gültigen Datei.
    for (filter, _, _) in LLMS_FILTERS {
        assert!(filtered(&path, filter).is_empty(), "{filter}");
    }
}

// spec: AI-123
// Verlinkte interne URL mit 404 → `Broken Links`; verlinkte `noindex`-URL → `Non-Indexable Links`; relative Links gegen
// die Datei-URL; externe Ziele werden nicht abgerufen. Ohne „verlinkte URLs crawlen“ bleibt die fehlende URL ungeprüft.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn linked_urls_are_matched_or_fetched() {
    let site = TestSite::start_dir(fixtures_root().join("ai/search-llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let path = crawl(&site, "llms-links.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let h = origin(&site, "llms-links.test");
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    let f = llms_file(&result, &h, "llms.txt");
    assert_eq!(f["valid"], true, "{f}");
    assert_eq!(f["links"], 6);
    assert_eq!(f["brokenLinks"], 1);
    assert_eq!(f["nonIndexableLinks"], 2);
    assert_eq!(f["externalLinks"], 1);
    let check = |href: &str| {
        f["linkChecks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["href"] == href)
            .unwrap()
            .clone()
    };
    assert_eq!(check("/fehlt.html")["source"], "fetched");
    assert_eq!(check("/fehlt.html")["statusCode"], 404);
    assert_eq!(check("noindex.html")["url"], format!("{h}/noindex.html"));
    assert_eq!(check("noindex.html")["source"], "crawl");
    assert_eq!(check("noindex.html")["indexable"], false);
    assert_eq!(check("docs/rel.html")["url"], format!("{h}/docs/rel.html"));
    assert_eq!(check("docs/rel.html")["source"], "fetched");
    assert_eq!(check("docs/rel.html")["indexable"], true);
    assert_eq!(check("/blocked/x.html")["source"], "blocked_by_robots");
    assert_eq!(check("https://example.org/seite")["source"], "external");
    assert_eq!(
        requests_to(&site, "llms-links.test", "/fehlt.html").len(),
        1
    );
    assert!(requests_to(&site, "llms-links.test", "/blocked/x.html").is_empty());
    assert!(site.requests().iter().all(|r| r.host.ends_with(".test")));
    assert_eq!(filtered(&path, "llms.txt With Broken Links").len(), 1);
    assert_eq!(filtered(&path, "llms.txt Links To Non-Indexable").len(), 1);
    assert_eq!(
        filtered(&path, "llms.txt With Broken Links")[0],
        format!("{h}/")
    );

    let before = requests_to(&site, "llms-links.test", "/fehlt.html").len();
    let result = run(
        &app,
        json!({"tasks": ["llms"], "llms": {"crawlLinks": false}}),
    )
    .await;
    let f = llms_file(&result, &h, "llms.txt");
    assert_eq!(f["brokenLinks"], 0);
    assert_eq!(result["llms"]["options"]["crawlLinks"], false);
    assert_eq!(
        requests_to(&site, "llms-links.test", "/fehlt.html").len(),
        before
    );
    // Die Marke der defekten Links ist mit der neuen Prüfung verschwunden.
    assert!(filtered(&path, "llms.txt With Broken Links").is_empty());
}

// spec: AI-123
// Antwort 404 → Filter `Missing llms.txt`, nicht `Invalid`; Antwort 200 mit HTML-Fehlerseite → `html_instead_of_markdown`,
// `Valid = false`; Befunde mit Zeilennummer; im robots.txt-Modus „Respektieren“ gesperrt → nicht abgerufen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_soft_404_invalid_and_robots_blocked_files() {
    let site = TestSite::start_dir(fixtures_root().join("ai/search-llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);

    let path = crawl(&site, "llms-404.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    let h = origin(&site, "llms-404.test");
    let f = llms_file(&result, &h, "llms.txt");
    assert_eq!(
        (&f["state"], &f["statusCode"], &f["valid"]),
        (&json!("missing"), &json!(404), &Value::Null)
    );
    assert_eq!(filtered(&path, "Missing llms.txt"), [format!("{h}/")]);
    assert!(filtered(&path, "Invalid llms.txt").is_empty());

    let path = crawl(&site, "llms-html.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    let h = origin(&site, "llms-html.test");
    let f = llms_file(&result, &h, "llms.txt");
    assert_eq!(f["state"], "checked");
    assert_eq!(f["valid"], false);
    assert_eq!(f["findings"][0]["code"], "html_instead_of_markdown");
    assert_eq!(f["findings"][0]["line"], 1);
    assert!(f["contentType"].as_str().unwrap().starts_with("text/html"));
    assert_eq!(filtered(&path, "Invalid llms.txt"), [format!("{h}/")]);
    assert!(filtered(&path, "Missing llms.txt").is_empty());

    let path = crawl(
        &site,
        "llms-invalid-heading-level.test",
        CrawlConfig::default(),
        dir.path(),
    )
    .await;
    open_in(&app, &path, None);
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    let h = origin(&site, "llms-invalid-heading-level.test");
    let f = llms_file(&result, &h, "llms.txt");
    assert_eq!(f["valid"], false);
    assert_eq!(f["errors"], 1);
    assert_eq!(f["findings"][0]["code"], "heading_level");
    assert_eq!(f["findings"][0]["line"], 7);

    let mut cfg = CrawlConfig::default();
    cfg.robots.custom_files.insert(
        "llms-valid.test".into(),
        "User-agent: *\nDisallow: /llms\n".into(),
    );
    let path = crawl(&site, "llms-valid.test", cfg, dir.path()).await;
    open_in(&app, &path, None);
    let before = requests_to(&site, "llms-valid.test", "/llms.txt").len()
        + requests_to(&site, "llms-valid.test", "/llms-full.txt").len();
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    let h = origin(&site, "llms-valid.test");
    for file in ["llms.txt", "llms-full.txt"] {
        assert_eq!(llms_file(&result, &h, file)["state"], "blocked_by_robots");
    }
    assert_eq!(
        requests_to(&site, "llms-valid.test", "/llms.txt").len()
            + requests_to(&site, "llms-valid.test", "/llms-full.txt").len(),
        before
    );
    assert!(filtered(&path, "Missing llms.txt").is_empty());
}

// spec: AI-123
// `llms-full.txt` über 10 MB → Warnung `large_file`; die Datei wird nur bis 50 MB gelesen (Speicherschutz).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn large_full_file_is_read_up_to_fifty_megabytes() {
    let site = TestSite::start_dir(fixtures_root().join("ai/search-llms"), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"), true);
    let path = crawl(&site, "llms-big.test", CrawlConfig::default(), dir.path()).await;
    open_in(&app, &path, None);
    let result = run(&app, json!({"tasks": ["llms"]})).await;
    let h = origin(&site, "llms-big.test");
    let full = llms_file(&result, &h, "llms-full.txt");
    assert_eq!(full["state"], "checked");
    assert_eq!(full["size"], 62_914_560);
    let read = full["readBytes"].as_u64().unwrap();
    assert!(read <= llms_txt::READ_LIMIT_BYTES, "{read}");
    assert!(read > 0);
    assert_eq!(full["warnings"], 1);
    assert_eq!(full["findings"][0]["code"], "large_file");
    assert_eq!(full["valid"], true);
    let small = run(
        &app,
        json!({"tasks": ["llms"], "llms": {"sizeWarningBytes": 100_000_000}}),
    )
    .await;
    assert_eq!(llms_file(&small, &h, "llms-full.txt")["warnings"], 0);
    assert_eq!(llms_file(&small, &h, "llms.txt")["valid"], true);
}
