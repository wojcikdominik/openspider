//! Unabhängige Abnahme M4-D02a (os-app): Tab „AI Decisions“ und KI-Spalten auf allen Ausgabewegen der App, der
//! Kommandozeile und des MCP-Servers.
//!
//! * K4-101 (08 AI-039, Nachtrag 01.12.2026, berichtigte Fassung): Schalter an, Crawl geöffnet, keine aktive Frage →
//!   Tab vorhanden, keine Fragenspalten; nach dem Aktivieren einer Frage ihre Spalten.
//! * K4-89 (05 UI-004, Nachtrag 29.11.2026) mit K4-101 (zweites Kriterium): Schalter aus, Crawl-Datei mit KI-Ergebnissen
//!   aus einem Lauf bei Schalter an → keine KI-Tabs und keine KI-Spalte im Raster der App, in Exporten (Tab, Multi,
//!   Bulk), in der Kommandozeile, im MCP-Server und im Vergleich; gespeicherte Spaltenauswahl/Sortierung auf einer
//!   KI-Spalte führt zu keinem Fehler.
//! * AI-037 (K4-72): Schwellwertänderung in der App ändert Filterzähler ohne Request (Mock-Zähler unverändert).
//! * AI-039: Langformat aus App und Kommandozeile gleich.
//!
//! Erwartungen ausschließlich aus der Spec; der Code wurde nur gelesen, um die Commands und Werkzeuge zu finden. Lauf
//! über `ai.decisionsRun` gegen den ai-mock (Fixture-Site `tests/fixtures/ai/site/`, Bibliotheksfragen `page-type` und
//! `soft-404`); Hilfen aus `acceptance_d05_support` (unverändert benutzt).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
#[path = "../../../tests/fixtures/ai/d02a-acceptance/states.rs"]
mod states;

use std::path::{Path, PathBuf};

use acceptance_d05_support::*;
use serde_json::{json, Map, Value};

/// Namen der Fragen der Bibliothek (Spalten `<Q> …`).
const PAGE_TYPE: &str = "AI Page Type";
const SOFT_404: &str = "AI Soft 404";
const AI_TABS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];

fn library(id: &str) -> Value {
    let p = repo_file(&format!(
        "resources/ai/questions/library/{id}.question.json"
    ));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// KI-Spalten der beiden Fragen bzw. der Tab „AI Decisions“ in einem Text (Felder einer Kopfzeile, Antwort).
fn ai_columns_in(text: &str) -> Vec<String> {
    let mut hits: Vec<String> = text
        .split([',', ';', '\t', '\n', '[', ']', '{', '}'])
        .map(|f| {
            f.trim()
                .trim_matches(|c: char| c == '"' || c == '\\')
                .trim()
                .to_string()
        })
        .filter(|f| f.contains(PAGE_TYPE) || f.contains(SOFT_404) || f.contains("AI Decisions"))
        .map(|f| f.chars().take(120).collect())
        .collect();
    hits.sort();
    hits.dedup();
    hits
}

fn names(v: &Value, key: &str) -> Vec<String> {
    v.as_array()
        .unwrap_or_else(|| panic!("Liste erwartet: {v}"))
        .iter()
        .filter_map(|e| e[key].as_str().map(str::to_string))
        .collect()
}

async fn tab_ids(app: &os_app::App) -> Vec<String> {
    names(&call(app, "catalog.tabs", Value::Null).await, "id")
}

async fn columns(app: &os_app::App, tab: &str) -> Vec<String> {
    names(
        &call(app, "catalog.columns", json!({"tab": tab})).await,
        "key",
    )
}

async fn set_preview(app: &os_app::App, on: bool) {
    call(
        app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": on } } }),
    )
    .await;
}

/// Öffnet eine Tabellenansicht mit Spalten und Sortierung; Rückgabe (Spalten der Antwort, Zeilenzahl) oder Fehler.
async fn open_view(
    app: &os_app::App,
    tab: &str,
    cols: &[String],
    sort: Value,
) -> Result<(Vec<String>, u64), String> {
    let spec = json!({"kind": "tab", "tab": tab, "filter": "All", "search": null, "sort": sort, "segment": null, "compare": null});
    let mut h = try_call(app, "view.open", json!({"spec": spec, "columns": cols}))
        .await
        .map_err(|e| format!("view.open: {e:?}"))?;
    if h["state"] == "building" {
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = wait_op(app, op).await;
        }
        h = try_call(app, "view.open", json!({"spec": spec, "columns": cols}))
            .await
            .map_err(|e| format!("view.open: {e:?}"))?;
    }
    let rows = try_call(
        app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 5, "columns": cols}),
    )
    .await
    .map_err(|e| format!("view.rows: {e:?}"))?;
    let _ = try_call(app, "view.close", json!({"viewId": h["viewId"]})).await;
    let cols: Vec<String> = rows["columns"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect();
    Ok((cols, h["total"].as_u64().unwrap_or(0)))
}

async fn filter_count(app: &os_app::App, tab: &str, filter: &str) -> Option<u64> {
    let counts = call(app, "catalog.filterCounts", json!({})).await;
    counts["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["tab"].as_str() == Some(tab) && f["filter"]["id"].as_str() == Some(filter))
        .and_then(|f| f["filter"]["count"].as_u64())
}

fn dir_text(dir: &Path) -> String {
    let mut out = String::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                out.push_str(&dir_text(&p));
            } else {
                out.push_str(&format!("== {}\n", p.display()));
                out.push_str(&String::from_utf8_lossy(
                    &std::fs::read(&p).unwrap_or_default(),
                ));
                out.push('\n');
            }
        }
    }
    out
}

fn find_file(dir: &Path, pred: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()? {
        let p = e.ok()?.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, pred) {
                return Some(f);
            }
        } else if p.file_name().and_then(|n| n.to_str()).is_some_and(pred) {
            return Some(p);
        }
    }
    None
}

/// `openspider <args>` im Prozess (eigener Thread); `OPENSPIDER_HOME` mit Schalter `preview`.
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

async fn mcp_call(server: &os_mcp::server::McpServer, name: &str, args: Value) -> Value {
    let map: Map<String, Value> = args.as_object().cloned().unwrap_or_default();
    serde_json::to_value(server.call(name, Some(map)).await).unwrap()
}

fn first_crawl_id(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(i) = rest.find("crawl_id") {
        rest = &rest[i + 8..];
        let start = rest.find(|c: char| c.is_ascii_hexdigit())?;
        let cand: String = rest[start..].chars().take(36).collect();
        let b = cand.as_bytes();
        if cand.len() == 36 && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-') {
            return Some(cand);
        }
    }
    None
}

async fn save_copy(app: &os_app::App, dest: &Path) -> PathBuf {
    outcome(app, "crawl.saveAs", json!({"dest": dest}))
        .await
        .unwrap_or_else(|e| panic!("crawl.saveAs: {e:?}"));
    dest.to_path_buf()
}

/// Crawl der Fixture-Site mit `page-type` und `soft-404`, danach „KI-Analyse starten“ (bestätigt) bis zum Ende.
async fn crawled_with_answers(mock: &Mock) -> (Home, os_testsite::TestSite) {
    let site = ai_site().await;
    let h = home(mock, Opts::default());
    let mut cfg = profile(&site, &[library("page-type"), library("soft-404")]);
    cfg.ai.auto_run.0 = false;
    cfg.extraction.structured_data.json_ld = true;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let path = crawl_path(&h.app);
    assert!(
        count_status(&path, "page-type", "Success") > 0,
        "Vorbedingung: Ergebnisse von page-type: {:?}",
        statuses(&path, "page-type")
    );
    (h, site)
}

// spec: AI-039 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// K4-101 (berichtigte Fassung): „Schalter an, Crawl geöffnet, keine aktive Frage → der Tab „AI Decisions“ ist in der
// Tab-Leiste vorhanden, hat keine Fragenspalten …; nach dem Aktivieren einer Frage zeigt er deren Spalten.“ Die Datei
// hat gespeicherte Antworten (Fixture `d02a-acceptance`), das Profil aber keine aktive Frage.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k4_101_tab_without_active_questions_then_after_activation() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let work = tempfile::tempdir().unwrap();
    let f = states::create(work.path(), "k4101.ospider", states::config_with(&[]));
    let path = f.path().to_path_buf();
    drop(f);
    open(&h.app, &path).await;

    assert!(
        tab_ids(&h.app).await.iter().any(|t| t == "AI Decisions"),
        "Tab vorhanden"
    );
    let before = columns(&h.app, "AI Decisions").await;
    assert!(
        !before.iter().any(|c| c.starts_with("D2A ")),
        "keine Fragenspalten ohne aktive Frage: {before:?}"
    );
    let (_, total) = open_view(&h.app, "AI Decisions", &["Address".into()], json!([]))
        .await
        .expect("Ansicht ohne aktive Frage");
    assert_eq!(
        total,
        states::PAGES.len() as u64,
        "URL-Liste mit den Grundspalten"
    );

    let mut dto = call(&h.app, "config.get", Value::Null).await;
    dto["config"]["ai"]["active_questions"] = json!([states::PRED]);
    call(&h.app, "config.set", dto).await;
    let after = columns(&h.app, "AI Decisions").await;
    assert!(
        after.iter().any(|c| c == states::PRED_NAME)
            && after
                .iter()
                .any(|c| c == &format!("{} Status", states::PRED_NAME)),
        "Spalten der aktivierten Frage: {after:?}"
    );
    assert!(!after.iter().any(|c| c.starts_with(states::CHOICE_NAME)));
    assert_eq!(mock.provider_requests(), 0, "keine KI-Requests");
}

// spec: AI-037 [M4]
// acceptance: independent
// „Schwellwerte sind je Frage einstellbar, wirken sofort ohne neue Requests“ (K4-72: Profil `ai.thresholds.<id>`, auch
// für Systemfragen): `true_at` von `soft-404` über `config.set` auf 0,0001 bzw. 0,9999 ändert den Filterzähler
// `AI Soft 404: True`; der Mock zählt danach keinen weiteren Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threshold_change_updates_filter_counts_without_request() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let (h, _site) = crawled_with_answers(&mock).await;
    let requests = mock.provider_requests();
    let path = crawl_path(&h.app);
    let success = count_status(&path, "soft-404", "Success")
        + count_status(&path, "soft-404", "Success (cached)");
    assert!(success > 0, "{:?}", statuses(&path, "soft-404"));
    let filter = format!("{SOFT_404}: True");
    let mut counts = Vec::new();
    for t in [0.0001, 0.9999] {
        let mut dto = call(&h.app, "config.get", Value::Null).await;
        dto["config"]["ai"]["thresholds"] = json!({"soft-404": {"true_at": t}});
        call(&h.app, "config.set", dto).await;
        counts.push(filter_count(&h.app, "AI Decisions", &filter).await);
    }
    assert_eq!(
        counts[0],
        Some(success),
        "true_at 0,0001: alle Ergebnisse true"
    );
    assert!(
        counts[1].unwrap_or(u64::MAX) < success,
        "true_at 0,9999 senkt den Zähler: {counts:?}"
    );
    assert_eq!(mock.provider_requests(), requests, "kein weiterer Request");
}

// spec: UI-004 [M4]
// spec: AI-039 [M4]
// spec: AI-036 [M4]
// acceptance: independent
// K4-89 / K4-101: Schalter aus, Crawl-Datei mit KI-Ergebnissen aus einem Lauf bei Schalter an. Je Ausgabeweg einzeln:
// Tab-Leiste, Spaltenkatalog und Raster „Internal“ (auch mit gespeicherter Spaltenauswahl und Sortierung auf einer
// KI-Spalte – ohne Fehler), Export der Ansicht mit allen Spalten, Multi-Export mit „Internal:All“, Bulk-Export
// „AI Decisions: All Answers“, MCP (`query_urls` Internal mit allen Spalten, `url_details`, `list_catalog`, `query_urls`
// auf „AI Decisions“), Kommandozeile (`--export-tabs "Internal:All"`, `--bulk-export "AI Decisions: All Answers"`,
// `--save-report "Crawl Overview"`), Vergleich. Gegenprobe: mit Schalter an sind die Spalten da.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_off_hides_ai_decisions_on_every_output_path() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let (h, _site) = crawled_with_answers(&mock).await;
    let app = &h.app;
    let work = tempfile::tempdir().unwrap();
    let copy = save_copy(app, &work.path().join("kopie.ospider")).await;

    // Gegenprobe Schalter an.
    let on_cols = columns(app, "Internal").await;
    assert!(
        on_cols.iter().any(|c| c == PAGE_TYPE),
        "Schalter an: KI-Spalte im Internal-Katalog: {on_cols:?}"
    );
    let ai_cols: Vec<String> = on_cols
        .iter()
        .filter(|c| c.starts_with(PAGE_TYPE) || c.starts_with(SOFT_404))
        .cloned()
        .collect();

    set_preview(app, false).await;
    let mut failures: Vec<String> = Vec::new();
    fn check_into(failures: &mut Vec<String>, what: &str, text: &str) {
        let hits = ai_columns_in(text);
        if !hits.is_empty() {
            failures.push(format!("{what}: {hits:?}"));
        }
    }

    // Tab-Leiste und Spaltenkatalog.
    let tabs = tab_ids(app).await;
    check_into(&mut failures, "catalog.tabs", &tabs.join("\n"));
    assert!(
        !tabs.iter().any(|t| AI_TABS.contains(&t.as_str())),
        "{tabs:?}"
    );
    let off_cols = columns(app, "Internal").await;
    check_into(
        &mut failures,
        "catalog.columns Internal",
        &off_cols.join("\n"),
    );

    // Raster mit der Spaltenliste des Katalogs.
    match open_view(app, "Internal", &off_cols, json!([])).await {
        Ok((cols, _)) => check_into(&mut failures, "Raster Internal", &cols.join("\n")),
        Err(e) => failures.push(format!("Raster Internal: {e}")),
    }
    // Gespeicherter Zustand mit KI-Spalten und Sortierung auf einer KI-Spalte.
    let mut saved = vec!["Address".to_string()];
    saved.extend(ai_cols.iter().cloned());
    match open_view(
        app,
        "Internal",
        &saved,
        json!([{"column": PAGE_TYPE, "dir": "asc"}]),
    )
    .await
    {
        Ok((cols, total)) => {
            check_into(
                &mut failures,
                "Raster Internal (gespeicherter Zustand)",
                &cols.join("\n"),
            );
            assert!(total > 0, "Zeilen trotz gespeicherter KI-Spalten");
        }
        Err(e) => failures.push(format!(
            "gespeicherter Zustand mit KI-Spalte führt zu Fehler: {e}"
        )),
    }

    // Export der Ansicht mit allen Spalten.
    let spec = json!({"kind": "tab", "tab": "Internal", "filter": "All", "search": null, "sort": [], "segment": null, "compare": null});
    let opened = call(app, "view.open", json!({"spec": spec, "columns": off_cols})).await;
    let view_csv = work.path().join("internal_view.csv");
    match outcome(
        app,
        "export.view",
        json!({"viewId": opened["viewId"], "version": opened["version"], "path": view_csv, "format": "csv", "allColumns": true}),
    )
    .await
    {
        Ok(_) => check_into(
            &mut failures,
            "export.view Internal (alle Spalten)",
            &std::fs::read_to_string(&view_csv).unwrap_or_default(),
        ),
        Err(e) => failures.push(format!("export.view: {e:?}")),
    }

    // Multi-Export.
    let multi_dir = work.path().join("multi");
    std::fs::create_dir_all(&multi_dir).unwrap();
    match outcome(
        app,
        "export.multi",
        json!({
            "items": [
                {"kind": "tab", "name": "Internal:All"},
                {"kind": "report", "name": "Crawl Overview"}
            ],
            "format": "csv", "dir": multi_dir, "singleWorkbook": false, "skipEmpty": false
        }),
    )
    .await
    {
        Ok(_) => check_into(&mut failures, "export.multi", &dir_text(&multi_dir)),
        Err(e) => failures.push(format!("export.multi: {e:?}")),
    }

    // Bulk-Export des Langformats: bei Schalter aus kein gültiger Name, keine Datei mit KI-Ergebnissen.
    let bulk_dir = work.path().join("bulk_off");
    std::fs::create_dir_all(&bulk_dir).unwrap();
    let bulk = outcome(
        app,
        "export.bulk",
        json!({"name": "AI Decisions:All Answers", "dir": bulk_dir, "format": "csv", "singleWorkbook": false}),
    )
    .await;
    if bulk.is_ok() {
        failures.push(format!(
            "export.bulk „AI Decisions:All Answers“ bei Schalter aus angenommen: {}",
            dir_text(&bulk_dir).chars().take(400).collect::<String>()
        ));
    }

    // MCP-Server der App.
    let settings = os_app::mcp::load(app).unwrap();
    let server = os_app::mcp::server(app, settings).unwrap();
    let crawls = mcp_call(&server, "list_crawls", json!({})).await;
    let id =
        first_crawl_id(&crawls.to_string()).unwrap_or_else(|| panic!("keine Crawl-ID: {crawls}"));
    let q = mcp_call(
        &server,
        "query_urls",
        json!({"crawl_id": id, "tab": "Internal", "filter": "All", "columns": "all", "limit": 5}),
    )
    .await;
    check_into(
        &mut failures,
        "MCP query_urls Internal (all)",
        &q.to_string().replace("\\n", "\n").replace(',', "\n"),
    );
    let d = mcp_call(
        &server,
        "url_details",
        json!({"crawl_id": id, "url": START}),
    )
    .await;
    check_into(
        &mut failures,
        "MCP url_details",
        &d.to_string().replace(',', "\n"),
    );
    let c = mcp_call(&server, "list_catalog", json!({"crawl_id": id})).await;
    check_into(
        &mut failures,
        "MCP list_catalog",
        &c.to_string().replace(',', "\n"),
    );
    let t = mcp_call(
        &server,
        "query_urls",
        json!({"crawl_id": id, "tab": "AI Decisions", "filter": "All"}),
    )
    .await;
    if t["isError"] != json!(true) {
        failures.push(format!(
            "MCP query_urls „AI Decisions“ bei Schalter aus gültig: {t}"
        ));
    }

    // Kommandozeile.
    let cli_out = work.path().join("cli");
    let code = cli(
        &work.path().join("home_off"),
        false,
        vec![
            "--load-crawl".into(),
            copy.display().to_string(),
            "--export-tabs".into(),
            "Internal:All".into(),
            "--save-report".into(),
            "Crawl Overview".into(),
            "--output-folder".into(),
            cli_out.display().to_string(),
        ],
    )
    .await;
    assert_eq!(code, 0, "CLI-Exit-Code");
    check_into(
        &mut failures,
        "CLI --export-tabs Internal:All, Crawl Overview",
        &dir_text(&cli_out),
    );
    let code = cli(
        &work.path().join("home_off2"),
        false,
        vec![
            "--load-crawl".into(),
            copy.display().to_string(),
            "--bulk-export".into(),
            "AI Decisions: All Answers".into(),
            "--output-folder".into(),
            work.path().join("cli2").display().to_string(),
        ],
    )
    .await;
    if code != 2 {
        failures.push(format!("CLI --bulk-export „AI Decisions: All Answers“ bei Schalter aus: Exit-Code {code} statt 2"));
    }

    // Vergleich (zwei Kopien derselben Datei), Spaltenkatalog und Übersicht.
    let h2 = home(
        &mock,
        Opts {
            preview: false,
            ..Opts::default()
        },
    );
    let other = work.path().join("kopie2.ospider");
    std::fs::copy(&copy, &other).unwrap();
    match outcome(
        &h2.app,
        "compare.open",
        json!({"current": copy, "previous": other, "mapping": [], "contentThresholdPct": 10}),
    )
    .await
    {
        Ok(_) => {
            let cols = names(
                &call(&h2.app, "catalog.columns", json!({"tab": "Internal"})).await,
                "key",
            );
            check_into(
                &mut failures,
                "Vergleich catalog.columns Internal",
                &cols.join("\n"),
            );
            let ov = call(&h2.app, "sidebar.overview", json!({"comparison": true})).await;
            check_into(
                &mut failures,
                "Vergleich sidebar.overview",
                &ov.to_string().replace(',', "\n"),
            );
        }
        Err(e) => failures.push(format!("compare.open: {e:?}")),
    }

    // Gegenprobe: Schalter wieder an → Spalten zurück, Daten unverändert.
    set_preview(app, true).await;
    assert!(columns(app, "Internal")
        .await
        .iter()
        .any(|c| c == PAGE_TYPE));
    assert!(
        failures.is_empty(),
        "KI-Inhalte bei Schalter aus (05 UI-004, K4-89; 08 AI-039 K4-101):\n{}",
        failures.join("\n")
    );
}

// spec: AI-039 [M4]
// acceptance: independent
// Export „AI Decisions: All Answers“ aus App (`export.bulk`) und Kommandozeile (`--load-crawl … --bulk-export`) bei
// Schalter an: nach Normalisierung (BOM, Zeilenende) dieselbe Datei; Zeilen = |G| × aktive Seitenfragen (25 × 2), je
// Paar genau eine Zeile, `Skipped (scope)`-Zeilen mit leeren Wertespalten.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn long_format_app_and_cli_are_identical() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let (h, _site) = crawled_with_answers(&mock).await;
    let work = tempfile::tempdir().unwrap();
    let copy = save_copy(&h.app, &work.path().join("kopie.ospider")).await;
    let app_dir = work.path().join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    outcome(
        &h.app,
        "export.bulk",
        json!({"name": "AI Decisions:All Answers", "dir": app_dir, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.bulk: {e:?}"));
    let cli_dir = work.path().join("cli");
    let code = cli(
        &work.path().join("home"),
        true,
        vec![
            "--load-crawl".into(),
            copy.display().to_string(),
            "--bulk-export".into(),
            "AI Decisions: All Answers".into(),
            "--output-folder".into(),
            cli_dir.display().to_string(),
        ],
    )
    .await;
    assert_eq!(code, 0, "CLI-Exit-Code");
    let csv = |n: &str| n.ends_with(".csv");
    let a = find_file(&app_dir, &csv).expect("CSV der App");
    let b = find_file(&cli_dir, &csv).expect("CSV der CLI");
    let norm = |p: &Path| {
        String::from_utf8_lossy(&std::fs::read(p).unwrap())
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
    };
    let (ta, tb) = (norm(&a), norm(&b));
    assert_eq!(ta, tb, "App und CLI unterscheiden sich");
    let lines: Vec<&str> = ta.lines().collect();
    assert_eq!(
        lines[0],
        "Address,Question ID,Question Version,Type,Value,Probability,Score,Confidence,Source,Model,Status"
    );
    assert_eq!(lines.len() - 1, 25 * 2, "|G| × aktive Seitenfragen");
    let mut pairs: Vec<(String, String)> = lines[1..]
        .iter()
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            (f[0].to_string(), f[1].to_string())
        })
        .collect();
    pairs.sort();
    pairs.dedup();
    assert_eq!(pairs.len(), 50, "je (URL, Frage) genau eine Zeile");
    // page-type: 3 × Skipped (scope); soft-404 schließt die noindex-Seite ein (AI-039: 23 im Geltungsbereich) → 2.
    let skipped = lines
        .iter()
        .filter(|l| l.ends_with(",Skipped (scope)"))
        .count();
    assert_eq!(skipped, 3 + 2, "Zeilen mit Skipped (scope)");
}
