//! Unabhängige Abnahme M4-F02b (os-app): Schalter „KI (Vorschau)“ aus gilt für alle Ausgabewege (05 UI-004,
//! Nachtrag 29.11.2026, Klärung K4-89) – hier die Wege der App: `export.multi`, derselbe Report aus App und echter
//! Kommandozeile (im Prozess, `os_cli::main_entry`) byteweise gleich, der In-App-MCP bei Schalterwechsel ohne
//! Neustart, und der bei der Vollständigkeitsprüfung gefundene App-Weg (Übersicht im Vergleichsmodus).
//!
//! Erwartungen ausschließlich aus der Spec; der Code wurde nur gelesen, um die Schnittstellen zu finden.
//! Fixture: `tests/fixtures/ai/f02b-acceptance/site/` (Host `f-ai.test`). Der ignorierte Test
//! `regenerate_fixture_crawls` erzeugt die Crawl-Dateien `tests/fixtures/ai/f02b-acceptance/crawls/*.ospider`, die
//! die Abnahmetests in os-cli und os-mcp benutzen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_f02b_support;
mod acceptance_s02_support;
mod acceptance_s02b_support;

use std::path::{Path, PathBuf};

use acceptance_f02b_support::*;
use acceptance_s02_support::*;
use acceptance_s02b_support::set_preview;
use os_app::App;
use serde_json::{json, Map, Value};

/// Führt `openspider <args>` im Prozess aus (eigener Thread); `OPENSPIDER_HOME` mit Schalter `preview`.
async fn cli(home: &Path, preview: bool, args: Vec<String>) -> i32 {
    let mut settings = os_model::settings::AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = preview;
    settings.save(home).unwrap();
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

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()? {
        let p = e.ok()?.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

async fn multi(app: &App, dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    outcome(
        app,
        "export.multi",
        json!({
            "items": [
                {"kind": "report", "name": "Crawl Overview"},
                {"kind": "bulk", "name": "Issues:All Issues"},
                {"kind": "report", "name": "Sidebar:Overview"},
                {"kind": "report", "name": "Sidebar:Issues"},
                {"kind": "tab", "name": "Internal:All"}
            ],
            "format": "csv",
            "dir": dir,
            "singleWorkbook": false,
            "skipEmpty": false
        }),
    )
    .await
    .unwrap_or_else(|e| panic!("export.multi: {e:?}"));
    dir_text(dir)
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89: „Exporte der App“ – Multi-Export (`export.multi`) mit „Crawl Overview“, „Issues:All Issues“, „Sidebar:Overview“,
// „Sidebar:Issues“. Schalter aus → kein KI-Tab, kein KI-Issue, obwohl die Datei Ergebnisse einer KI-Auswertung
// enthält; an → „AI Search“ und `Invalid llms.txt`; wieder aus (ohne Neustart) → wieder ohne. Die Daten in der Datei
// bleiben unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn export_multi_follows_the_switch_off_on_off_without_restart() {
    let _g = serial().await;
    let dir = site_copy(false);
    let site = serve(dir.path()).await;
    let h = ai_crawl(&site).await;
    let work = tempfile::tempdir().unwrap();
    let before = stored_ai(&save_copy(&h.app, &work.path().join("vorher.ospider")).await);

    set_preview(&h.app, false).await;
    let off1 = multi(&h.app, &work.path().join("aus1")).await;
    assert_no_ai("export.multi, Schalter aus", &off1);

    set_preview(&h.app, true).await;
    let on = multi(&h.app, &work.path().join("an")).await;
    assert_has_ai("export.multi, Schalter an", &on);

    set_preview(&h.app, false).await;
    let off2 = multi(&h.app, &work.path().join("aus2")).await;
    assert_no_ai("export.multi, wieder aus", &off2);

    let after = stored_ai(&save_copy(&h.app, &work.path().join("nachher.ospider")).await);
    assert_eq!(before, after, "KI-Daten der Datei unverändert");
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 (gilt für jede Ausgabe gleich): derselbe Report aus App (`export.report`) und Kommandozeile (`--load-crawl`
// derselben Datei) ist bei gleicher Schalterstellung byteweise gleich – aus (ohne KI) und an (mit KI).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_and_cli_reports_are_byte_identical_in_both_switch_states() {
    let _g = serial().await;
    let dir = site_copy(false);
    let site = serve(dir.path()).await;
    let h = ai_crawl(&site).await;
    let work = tempfile::tempdir().unwrap();
    for (i, preview) in [false, true].into_iter().enumerate() {
        set_preview(&h.app, preview).await;
        let app_dir = work.path().join(format!("app{i}"));
        std::fs::create_dir_all(&app_dir).unwrap();
        let result = outcome(
            &h.app,
            "export.report",
            json!({"name": "Crawl Overview", "dir": app_dir, "format": "csv", "singleWorkbook": false}),
        )
        .await
        .unwrap_or_else(|e| panic!("export.report: {e:?}"));
        let app_path = PathBuf::from(result["path"].as_str().expect("Pfad"));
        let app_bytes = std::fs::read(&app_path).unwrap();

        let copy = save_copy(&h.app, &work.path().join(format!("kopie{i}.ospider"))).await;
        let cli_out = work.path().join(format!("cli{i}"));
        let code = cli(
            &work.path().join(format!("home{i}")),
            preview,
            vec![
                "--load-crawl".into(),
                copy.display().to_string(),
                "--save-report".into(),
                "Crawl Overview".into(),
                "--output-folder".into(),
                cli_out.display().to_string(),
            ],
        )
        .await;
        assert_eq!(code, 0, "CLI-Exit-Code (Schalter {preview})");
        let cli_path =
            find_file(&cli_out, "crawl_overview.csv").expect("crawl_overview.csv der CLI");
        let cli_bytes = std::fs::read(&cli_path).unwrap();
        let text = String::from_utf8_lossy(&app_bytes).into_owned();
        if preview {
            assert!(
                text.contains("AI Search"),
                "App-Report mit „AI Search“ bei Schalter an"
            );
        } else {
            assert_no_ai("App-Report „Crawl Overview“, Schalter aus", &text);
        }
        assert!(
            app_bytes == cli_bytes,
            "Schalter {preview}: App und CLI unterscheiden sich\n--- App ---\n{}\n--- CLI ---\n{}",
            text,
            String::from_utf8_lossy(&cli_bytes)
        );
    }
}

async fn mcp_call(server: &os_mcp::server::McpServer, name: &str, args: Value) -> Value {
    let map: Map<String, Value> = args.as_object().cloned().unwrap_or_default();
    serde_json::to_value(server.call(name, Some(map)).await).unwrap()
}

fn is_error(v: &Value) -> bool {
    v["isError"] == json!(true)
}

// spec: UI-004 [M4]
// spec: AGENT-030
// acceptance: independent
// K4-89 (MCP, Server der App): `crawl_overview`, `list_issues`, `query_urls`, `url_details` folgen dem Schalter zum
// Zeitpunkt des Aufrufs – aus → keine KI-Inhalte, `query_urls` mit „AI Search“ → Fehler „unbekannter Tab“; an → da;
// wieder aus → weg, alles ohne Neustart des Servers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_app_mcp_follows_the_switch_at_call_time() {
    let _g = serial().await;
    let dir = site_copy(false);
    let site = serve(dir.path()).await;
    let h = ai_crawl(&site).await;
    let settings = os_app::mcp::load(&h.app).unwrap();
    let server = os_app::mcp::server(&h.app, settings).unwrap();
    let crawls = mcp_call(&server, "list_crawls", json!({})).await;
    let id =
        first_crawl_id(&tool_text(&crawls)).unwrap_or_else(|| panic!("keine Crawl-ID: {crawls}"));

    for (step, preview) in [(1, false), (2, true), (3, false)] {
        set_preview(&h.app, preview).await;
        let overview = mcp_call(&server, "crawl_overview", json!({"crawl_id": id})).await;
        let issues = mcp_call(
            &server,
            "list_issues",
            json!({"crawl_id": id, "limit": 500}),
        )
        .await;
        let details = mcp_call(
            &server,
            "url_details",
            json!({"crawl_id": id, "url": START}),
        )
        .await;
        let query = mcp_call(
            &server,
            "query_urls",
            json!({"crawl_id": id, "tab": "AI Search", "filter": "All"}),
        )
        .await;
        assert!(!is_error(&overview), "{overview}");
        assert!(!is_error(&issues), "{issues}");
        assert!(!is_error(&details), "{details}");
        if preview {
            assert!(
                tool_text(&overview).contains("AI Search"),
                "Schritt {step}: {overview}"
            );
            assert!(
                tool_text(&issues).contains("Invalid llms.txt"),
                "Schritt {step}: {issues}"
            );
            assert!(
                !is_error(&query),
                "Schritt {step}: query_urls „AI Search“ gültig: {query}"
            );
        } else {
            assert_no_ai(
                &format!("Schritt {step}: crawl_overview"),
                &tool_text(&overview),
            );
            assert_no_ai(&format!("Schritt {step}: list_issues"), &tool_text(&issues));
            assert_no_ai(
                &format!("Schritt {step}: url_details"),
                &tool_text(&details),
            );
            assert!(
                is_error(&query),
                "Schritt {step}: query_urls „AI Search“ muss scheitern: {query}"
            );
            assert!(
                tool_text(&query).contains("Unbekannter Tab"),
                "Schritt {step}: Fehler für einen unbekannten Tab: {query}"
            );
        }
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// Vollständigkeit (Punkt 6): App-Vergleich, Übersicht der Seitenleiste (`sidebar.overview` mit `comparison: true`).
// Schalter aus → weder Übersichtszeilen noch Issues des Vergleichs nennen einen KI-Tab; an → `AI Search` enthalten.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_comparison_overview_and_issues_follow_the_switch() {
    let _g = serial().await;
    let work = tempfile::tempdir().unwrap();
    let dir_a = site_copy(false);
    let site_a = serve(dir_a.path()).await;
    let a = ai_crawl(&site_a).await;
    let previous = save_copy(&a.app, &work.path().join("previous.ospider")).await;
    drop(a);
    let dir_b = site_copy(true);
    let site_b = serve(dir_b.path()).await;
    let b = ai_crawl(&site_b).await;
    let current = save_copy(&b.app, &work.path().join("current.ospider")).await;
    drop(b);

    let h = home_en(false);
    outcome(
        &h.app,
        "compare.open",
        json!({"current": current, "previous": previous, "mapping": [], "contentThresholdPct": 10}),
    )
    .await
    .unwrap_or_else(|e| panic!("compare.open: {e:?}"));
    for preview in [false, true] {
        set_preview(&h.app, preview).await;
        let v = call(&h.app, "sidebar.overview", json!({"comparison": true})).await;
        let overview: Vec<&Value> = v["comparison"]["overview"]
            .as_array()
            .unwrap()
            .iter()
            .collect();
        let issues: Vec<&Value> = v["comparison"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .collect();
        let ai_rows = |rows: &[&Value]| -> Vec<String> {
            rows.iter()
                .filter(|r| r["tab"].as_str().is_some_and(|t| AI_TABS.contains(&t)))
                .map(|r| r.to_string())
                .collect()
        };
        if preview {
            assert!(
                !ai_rows(&overview).is_empty(),
                "Schalter an: KI-Zeilen in der Übersicht: {v}"
            );
            assert!(
                !ai_rows(&issues).is_empty(),
                "Schalter an: Issue `Invalid llms.txt` im Vergleich: {v}"
            );
        } else {
            assert_eq!(
                ai_rows(&overview),
                Vec::<String>::new(),
                "Übersicht des Vergleichs, Schalter aus"
            );
            assert_eq!(
                ai_rows(&issues),
                Vec::<String>::new(),
                "Issues des Vergleichs, Schalter aus"
            );
        }
    }
}

// Erzeugt die Crawl-Dateien der Fixture (nur auf ausdrücklichen Aufruf): `previous.ospider` (Site wie im Repo) und
// `current.ospider` (mit `neu.html`), beide in der App bei Schalter an mit Crawl-Analyse und `ai.searchRun`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "erzeugt die Fixture neu"]
async fn regenerate_fixture_crawls() {
    let _g = serial().await;
    let out = repo_file("tests/fixtures/ai/f02b-acceptance/crawls");
    std::fs::create_dir_all(&out).unwrap();
    for (name, extra) in [("previous.ospider", false), ("current.ospider", true)] {
        let dir = site_copy(extra);
        let site = serve(dir.path()).await;
        let h = ai_crawl(&site).await;
        let path = save_copy(&h.app, &out.join(name)).await;
        let _ = stored_ai(&path);
        drop(h);
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    }
}
