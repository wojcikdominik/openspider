// acceptance: independent
//! Unabhängige Abnahme S1d, Desktop-App (OUT-275 Abschnitt „Fortsetzen“, Klärung 7): Die App lehnt „Fortsetzen“,
//! „URLs hinzufügen“ und „Neu crawlen“ für einen mit `block` **und Positivliste** begonnenen Crawl
//! (`private_targets_exceptions = 1`) mit einem Hinweis ab und ruft dabei nichts ab; für einen ohne Schutz begonnenen
//! Crawl bleiben die drei Wege wie bisher. Der Hinweis existiert auf Deutsch und Englisch.
//!
//! Stand S1e (Spec-Änderung vom 14.12.2026 abends, Klärung 7 neu gefasst): Geschrieben wurde die Datei gegen die frühere
//! Fassung („die App lehnt die drei Wege für jeden `block`-Crawl ab“). Nach heutiger Fassung führt die App einen
//! `block`-Crawl **ohne** Positivliste geschützt weiter; abgelehnt wird nur noch, wenn der Crawl eine Positivliste hatte.
//! Die Fixture dieser Datei stellt genau diesen Fall her (`--allow-private-host`), deshalb gelten die drei Ablehnungen
//! unverändert; `cli_crawl` prüft das jetzt ausdrücklich als Voraussetzung. Den Fall `block` ohne Positivliste prüft
//! `acceptance_s1e_app.rs`.
//!
//! Die Crawl-Dateien erzeugt die echte Kommandozeile im Prozess (`os_cli::main_entry`, Dev-Abhängigkeit von os-app) mit
//! eigenem `OPENSPIDER_HOME`: einmal mit `--private-targets block` und Positivliste `eigen.test:<port>` (Host-Auflösung
//! `eigen.test=127.0.0.1` in der eingebetteten Konfiguration, CRAWL-123), einmal ohne Schalter auf demselben Host. Die
//! App öffnet die Datei über `crawl.open` und ruft die Kommandos über den Dispatcher auf. Für „Fortsetzen“ wird die
//! Datei wie in den bestehenden Tests per `set_meta("state", "Paused")` in den Zustand „Pausiert“ gebracht.
//! Die Kommandozeile im Prozess liest die Prozessumgebung; die Tests laufen deshalb seriell und entfernen vorher alle
//! `OPENSPIDER_*`- und Proxy-Variablen aus ihr.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use os_app::dto::{CmdError, CrawlSummaryDto};
use os_app::{App, AppConfig, CallCtx};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const SITE: &str = "synthetic:n=12,links=3,seed=5";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn clean_process_env() {
    for (k, _) in std::env::vars_os() {
        let s = k.to_string_lossy().to_ascii_uppercase();
        if s.starts_with("OPENSPIDER_") || s.ends_with("_PROXY") {
            std::env::remove_var(&k);
        }
    }
}

async fn site() -> TestSite {
    TestSite::start_spec(
        SITE,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

/// Führt `openspider <args>` im Prozess aus; Rückgabe Exit-Code.
async fn cli(home: &Path, args: Vec<String>) -> i32 {
    let mut settings = os_model::settings::AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = false;
    settings.save(home).unwrap();
    clean_process_env();
    std::env::set_var("OPENSPIDER_HOME", home);
    std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");
    let mut argv = vec!["openspider".to_string()];
    argv.extend(args);
    tokio::task::spawn_blocking(move || {
        std::thread::spawn(move || os_cli::main_entry(argv))
            .join()
            .expect("CLI-Thread")
    })
    .await
    .unwrap()
}

/// Crawl von `http://eigen.test:<port>/` über die Kommandozeile; mit `block` samt Positivliste für den Host.
async fn cli_crawl(home: &Path, site: &TestSite, block: bool) -> PathBuf {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.network.resolve = vec!["eigen.test=127.0.0.1".into()];
    cfg.speed.threads = 1;
    cfg.analysis.auto_at_end = false;
    let cfg_path = home.join("acc-s1d.osconfig");
    cfg.save_file(&cfg_path).unwrap();
    let mut args = vec![
        "--crawl".to_string(),
        format!("http://eigen.test:{}/", site.port()),
        "--config".into(),
        cfg_path.display().to_string(),
    ];
    if block {
        args.extend([
            "--private-targets".into(),
            "block".into(),
            "--allow-private-host".into(),
            format!("eigen.test:{}", site.port()),
        ]);
    }
    let code = cli(home, args).await;
    assert_eq!(code, 0, "CLI-Crawl (block = {block})");
    assert!(
        site.total_requests() > 0,
        "Voraussetzung: der Crawl hat abgerufen"
    );
    let files: Vec<PathBuf> = std::fs::read_dir(home.join("crawls"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ospider"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let want = if block { "block" } else { "allow" };
    assert_eq!(
        manifest_value(&files[0], "private_targets").as_deref(),
        Some(want),
        "Voraussetzung: Manifest der CLI-Datei"
    );
    // S1e: Die Ablehnung nach heutiger Klärung 7 setzt die Positivliste voraus; ohne `block` zählt sie nicht (Klärung 17).
    let exceptions = if block { "1" } else { "0" };
    assert_eq!(
        manifest_value(&files[0], "private_targets_exceptions").as_deref(),
        Some(exceptions),
        "Voraussetzung: private_targets_exceptions der CLI-Datei"
    );
    files[0].clone()
}

fn manifest_value(path: &Path, key: &str) -> Option<String> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    f.conn()
        .query_row("SELECT value FROM q_manifest WHERE key = ?1", [key], |r| {
            r.get::<_, Option<String>>(0)
        })
        .unwrap()
}

fn url_rows(path: &Path) -> Vec<(String, Option<i64>, i64)> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT address, status_code, crawled FROM q_urls ORDER BY address")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn set_paused(path: &Path) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    f.set_meta("state", "Paused").unwrap();
}

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

async fn open_in_app(app_home: &Path, path: &Path) -> App {
    let app = App::new(AppConfig::new(app_home)).unwrap();
    let v = app
        .dispatch(ctx(), "crawl.open", json!({"kind": "path", "path": path}))
        .await
        .unwrap_or_else(|e| panic!("crawl.open: {e:?}"));
    let _summary: CrawlSummaryDto = serde_json::from_value(v).unwrap();
    app
}

/// Ergebnis eines Kommandos: direkter Fehler oder Fehler der Operation.
async fn outcome(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let value = app.dispatch(ctx(), name, args).await?;
    let Some(op) = value.get("opId").and_then(Value::as_str) else {
        return Ok(value);
    };
    let status = tokio::time::timeout(Duration::from_secs(30), app.ops().wait(op))
        .await
        .expect("Operation endet")
        .expect("Ergebnis der Operation");
    match status.error {
        Some(e) => Err(e),
        None => Ok(status.result.unwrap_or(Value::Null)),
    }
}

/// Alle Zeilen `key = …` der Fluent-Dateien einer Sprache unter `apps/desktop/src`.
fn ftl_text(lang: &str, key: &str) -> Option<String> {
    fn walk(dir: &Path, lang: &str, key: &str, out: &mut Option<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, lang, key, out);
            } else if p
                .file_name()
                .is_some_and(|n| n == format!("{lang}.ftl").as_str())
            {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                for line in text.lines() {
                    if let Some(rest) = line.strip_prefix(key) {
                        if let Some(v) = rest.trim_start().strip_prefix('=') {
                            *out = Some(v.trim().to_owned());
                        }
                    }
                }
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("apps")
        .join("desktop")
        .join("src");
    let mut out = None;
    walk(&root, lang, key, &mut out);
    out
}

/// Ablehnung mit Hinweis: Fehler mit i18n-Schlüssel, der in beiden Sprachen einen Text hat; kein Request, Datei gleich.
async fn assert_refused(
    app: &App,
    site: &TestSite,
    file: &Path,
    name: &str,
    args: Value,
) -> CmdError {
    let rows = url_rows(file);
    let requests = site.total_requests();
    let err = outcome(app, name, args).await.expect_err(&format!(
        "{name}: für einen block-Crawl mit Positivliste nicht abgelehnt"
    ));
    // Ein später gestarteter Abruf hätte Zeit, die Fixture zu erreichen.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        site.total_requests(),
        requests,
        "{name}: Request trotz Ablehnung"
    );
    assert_eq!(url_rows(file), rows, "{name}: Crawl-Datei verändert");
    assert_eq!(
        manifest_value(file, "private_targets").as_deref(),
        Some("block")
    );
    assert!(!err.message_key.is_empty(), "{name}: kein Hinweis: {err:?}");
    let de = ftl_text("de", &err.message_key);
    let en = ftl_text("en", &err.message_key);
    assert!(
        de.as_deref().is_some_and(|t| !t.is_empty())
            && en.as_deref().is_some_and(|t| !t.is_empty()),
        "{name}: Hinweis {} nicht in beiden Sprachen (de: {de:?}, en: {en:?})",
        err.message_key
    );
    eprintln!("{name}: {} ({:?})", err.message_key, err.code);
    err
}

async fn wait_requests_above(site: &TestSite, before: u64, what: &str) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while site.total_requests() <= before {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}: kein Abruf"));
}

// spec: OUT-275
// acceptance: independent
// OUT-275 Fortsetzen: „Kann eine Oberfläche den Schutz nicht anwenden, lehnt sie das Fortsetzen mit einem Hinweis ab“;
// Klärung 7 (heutige Fassung): „Hatte der Crawl eine Positivliste (private_targets_exceptions = 1), lehnt die App die
// drei Wege wie bisher mit einem Hinweis ab und ändert nichts“ – die Fixture hat eine Positivliste. Akzeptanz: „nie läuft
// der Crawl ungeschützt weiter (Fixture-Server zählt 0 Requests an private Ziele)“. block ohne Positivliste:
// acceptance_s1e_app.rs, resume_of_a_block_crawl_runs_protected_and_stays_block.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_refuses_resume_of_a_block_crawl_with_a_notice() {
    let _g = SERIAL.lock().await;
    let site = site().await;
    let home = tempfile::tempdir().unwrap();
    let app_home = tempfile::tempdir().unwrap();
    let file = cli_crawl(home.path(), &site, true).await;
    set_paused(&file);
    let app = open_in_app(app_home.path(), &file).await;
    assert_refused(&app, &site, &file, "crawl.resume", Value::Null).await;
}

// spec: OUT-275
// acceptance: independent
// Klärung 7 (heutige Fassung), Crawl mit Positivliste: URLs hinzufügen wird abgelehnt. block ohne Positivliste:
// acceptance_s1e_app.rs, add_urls_on_a_block_crawl_runs_protected_and_stays_block.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_refuses_add_urls_on_a_block_crawl_with_a_notice() {
    let _g = SERIAL.lock().await;
    let site = site().await;
    let home = tempfile::tempdir().unwrap();
    let app_home = tempfile::tempdir().unwrap();
    let file = cli_crawl(home.path(), &site, true).await;
    let app = open_in_app(app_home.path(), &file).await;
    let added = format!("http://eigen.test:{}/acc-s1d-added", site.port());
    assert_refused(
        &app,
        &site,
        &file,
        "crawl.addUrls",
        json!({"urls": [added]}),
    )
    .await;
}

// spec: OUT-275
// acceptance: independent
// Klärung 7 (heutige Fassung), Crawl mit Positivliste: Neu crawlen wird abgelehnt. block ohne Positivliste:
// acceptance_s1e_app.rs, recrawl_on_a_block_crawl_runs_protected_and_stays_block.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_refuses_recrawl_on_a_block_crawl_with_a_notice() {
    let _g = SERIAL.lock().await;
    let site = site().await;
    let home = tempfile::tempdir().unwrap();
    let app_home = tempfile::tempdir().unwrap();
    let file = cli_crawl(home.path(), &site, true).await;
    let app = open_in_app(app_home.path(), &file).await;
    assert_refused(
        &app,
        &site,
        &file,
        "crawl.recrawl",
        json!({"selection": {"kind": "ids", "ids": [1]}}),
    )
    .await;
}

// spec: OUT-275
// acceptance: independent
// OUT-275: „Ohne Schalter ändert sich nichts: App und CLI verhalten sich wie bisher.“ Gegenprobe zu den drei Ablehnungen
// mit derselben Herstellung ohne `block`: Fortsetzen wird angenommen, URLs hinzufügen und Neu crawlen rufen ab.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn for_an_allow_crawl_resume_add_urls_and_recrawl_work_as_before() {
    let _g = SERIAL.lock().await;
    let site = site().await;

    // Neu crawlen
    {
        let home = tempfile::tempdir().unwrap();
        let app_home = tempfile::tempdir().unwrap();
        let file = cli_crawl(home.path(), &site, false).await;
        let app = open_in_app(app_home.path(), &file).await;
        let before = site.total_requests();
        let r = outcome(
            &app,
            "crawl.recrawl",
            json!({"selection": {"kind": "ids", "ids": [1]}}),
        )
        .await;
        assert!(r.is_ok(), "crawl.recrawl: {r:?}");
        wait_requests_above(&site, before, "crawl.recrawl").await;
        assert_eq!(
            manifest_value(&file, "private_targets").as_deref(),
            Some("allow")
        );
    }
    // URLs hinzufügen
    {
        let home = tempfile::tempdir().unwrap();
        let app_home = tempfile::tempdir().unwrap();
        let file = cli_crawl(home.path(), &site, false).await;
        let app = open_in_app(app_home.path(), &file).await;
        let before = site.total_requests();
        let added = format!("http://eigen.test:{}/acc-s1d-added", site.port());
        let r = outcome(&app, "crawl.addUrls", json!({"urls": [added]})).await;
        assert!(r.is_ok(), "crawl.addUrls: {r:?}");
        wait_requests_above(&site, before, "crawl.addUrls").await;
    }
    // Fortsetzen
    {
        let home = tempfile::tempdir().unwrap();
        let app_home = tempfile::tempdir().unwrap();
        let file = cli_crawl(home.path(), &site, false).await;
        set_paused(&file);
        let app = open_in_app(app_home.path(), &file).await;
        let r = outcome(&app, "crawl.resume", Value::Null).await;
        assert!(r.is_ok(), "crawl.resume: {r:?}");
    }
}
