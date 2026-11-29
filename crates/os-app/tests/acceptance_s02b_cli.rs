//! Unabhängige Abnahme M4-S02b (os-app + echte Kommandozeile im Prozess): Report `AI:AI Crawler Access` über
//! `--load-crawl` einer in der App gespeicherten Crawl-Datei (06 OUT-194, Nachtrag 29.11.2026, K4-88) und die Auflage
//! aus K4-80 (Wege über `ensure_analysis` mit der Standard-Registry löschen keine gespeicherte Auswertung).
//!
//! Die Kommandozeile läuft über `os_cli::main_entry` (Dev-Abhängigkeit von os-app, keine Manifest-Änderung) mit
//! eigenem `OPENSPIDER_HOME` (Schalter „KI (Vorschau)“ an). stderr ist im Prozess nicht lesbar: „keine Warnung“ wird
//! über Exit-Code 0 mit `--strict` belegt (OUT-194: Warnung → 4 mit `--strict`); den Wortlaut der Warnung prüft
//! `crates/os-cli/tests/acceptance_s02b_cli_report.rs` am Binary.
//! Fixture: `tests/fixtures/ai/s02b-acceptance/site/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s02_support;
mod acceptance_s02b_support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acceptance_s02_support::*;
use acceptance_s02b_support::*;
use os_app::dto::StartScope;
use os_app::App;
use serde_json::json;

const FILE: &str = "ai_ai_crawler_access.csv";

/// Kopie der aktuellen Crawl-Datei der App (`crawl.saveAs`).
async fn save_copy(app: &App, dir: &Path, name: &str) -> PathBuf {
    let dest = dir.join(name);
    outcome(app, "crawl.saveAs", json!({"dest": dest}))
        .await
        .unwrap_or_else(|e| panic!("crawl.saveAs: {e:?}"));
    assert!(dest.is_file(), "Kopie fehlt: {}", dest.display());
    dest
}

/// Führt `openspider <args>` im Prozess aus (eigener Thread, eigene Laufzeit der CLI); Rückgabe Exit-Code.
async fn cli(home: &Path, args: Vec<String>) -> i32 {
    let mut settings = os_model::settings::AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = true;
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

fn load_args(file: &Path, out: &Path, strict: bool) -> Vec<String> {
    let mut v = vec![
        "--load-crawl".to_string(),
        file.display().to_string(),
        "--save-report".into(),
        REPORT.into(),
        "--output-folder".into(),
        out.display().to_string(),
    ];
    if strict {
        v.push("--strict".into());
    }
    v
}

fn csv_records(path: &Path) -> (Vec<String>, Vec<BTreeMap<String, String>>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut rows = parse_csv(text.trim_start_matches('\u{feff}'));
    rows.retain(|r| !(r.len() == 1 && r[0].is_empty()));
    let header = rows.remove(0);
    let recs = records(&header, &rows);
    (header, recs)
}

fn sorted(mut v: Vec<BTreeMap<String, String>>) -> Vec<BTreeMap<String, String>> {
    v.sort();
    v
}

fn stored(path: &Path) -> (bool, Option<String>) {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let access = os_analyze::ai_search::access::load(f.conn()).unwrap();
    (access.is_some(), f.get_meta("analysis_state").unwrap())
}

// spec: OUT-194 [M4]
// spec: AI-121 [M4]
// acceptance: independent
// K4-88, Kriterium 2: Kommandozeile, Schalter an, in der App ausgewertete Datei über `--load-crawl` → Zeilen wie in
// der App, keine Warnung (Exit-Code 0 auch mit `--strict`), kein Request. K4-80, Auflage: eine nur über „Zugriff
// auswerten“ gespeicherte Auswertung bei ausstehender Crawl-Analyse – die Kommandozeile führt die Analyse vor den
// Exporten aus (`ensure_analysis`, Standard-Registry) – bleibt erhalten, der Report hat Zeilen. K4-88, Kriterium 1
// (im Prozess): Datei ohne Auswertung → Datei nur mit Kopfzeile, Exit-Code 0, mit `--strict` 4.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn load_crawl_reads_the_app_evaluation_and_warns_without_it() {
    let _g = serial().await;
    let site = site().await;
    let work = tempfile::tempdir().unwrap();

    // (1) In der App über die Crawl-Analyse ausgewertet.
    let mut c = cfg(&site, true);
    c.analysis.auto_at_end = true;
    let h = crawl_with(&c, "http://b-mixed.test/", true, StartScope::Domain).await;
    wait_analysis(&h.app).await;
    let app_dir = work.path().join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    let (header, app_rows) = export_access(&h.app, &app_dir).await;
    assert_eq!(
        app_rows.len(),
        NON_DEPRECATED.len(),
        "Vorbedingung: App-Report mit Zeilen"
    );
    let app_recs = records(&header, &app_rows);
    let copy = save_copy(&h.app, work.path(), "app.ospider").await;
    drop(h);
    let requests = site.requests().len();
    let cli_out = work.path().join("out1");
    let code = cli(&work.path().join("home1"), load_args(&copy, &cli_out, true)).await;
    assert_eq!(code, 0, "Exit-Code mit --strict (keine Warnung)");
    let (_, cli_recs) = csv_records(&cli_out.join(FILE));
    assert_eq!(sorted(cli_recs), sorted(app_recs), "Zeilen wie in der App");
    assert_eq!(site.requests().len(), requests, "kein Request");

    // (2) Nur „Zugriff auswerten“, Crawl-Analyse steht aus → ensure_analysis in der CLI.
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-mixed.test/",
        true,
        StartScope::Domain,
    )
    .await;
    search_run(
        &h.app,
        json!({"tasks": ["robots"], "tokens": ["GPTBot", "ClaudeBot"]}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let copy2 = save_copy(&h.app, work.path(), "button.ospider").await;
    drop(h);
    let (has, state_before) = stored(&copy2);
    assert!(has, "Vorbedingung: Auswertung gespeichert");
    assert_ne!(
        state_before.as_deref(),
        Some("completed"),
        "Vorbedingung: Analyse steht aus"
    );
    let cli_out = work.path().join("out2");
    let code = cli(
        &work.path().join("home2"),
        load_args(&copy2, &cli_out, false),
    )
    .await;
    assert_eq!(code, 0);
    let (has, state_after) = stored(&copy2);
    assert_eq!(
        state_after.as_deref(),
        Some("completed"),
        "CLI hat die Crawl-Analyse ausgeführt"
    );
    assert!(has, "Auswertung nach ensure_analysis noch gespeichert");
    let (_, recs) = csv_records(&cli_out.join(FILE));
    let tokens: std::collections::BTreeSet<&str> =
        recs.iter().map(|r| r["Token"].as_str()).collect();
    assert_eq!(
        tokens.into_iter().collect::<Vec<_>>(),
        ["ClaudeBot", "GPTBot"]
    );

    // (3) Ohne Auswertung (Teilschritt aus).
    let mut c = cfg(&site, true);
    c.analysis.ai_search = false;
    let h = crawl_with(&c, "http://b-mixed.test/", true, StartScope::Domain).await;
    wait_analysis(&h.app).await;
    let copy3 = save_copy(&h.app, work.path(), "none.ospider").await;
    drop(h);
    let cli_out = work.path().join("out3");
    let code = cli(
        &work.path().join("home3"),
        load_args(&copy3, &cli_out, false),
    )
    .await;
    assert_eq!(code, 0, "ohne --strict Exit-Code 0");
    let (header, recs) = csv_records(&cli_out.join(FILE));
    assert!(header.iter().any(|h| h == "Token"), "{header:?}");
    assert!(recs.is_empty(), "nur Kopfzeile: {recs:?}");
    let cli_out = work.path().join("out4");
    let code = cli(
        &work.path().join("home4"),
        load_args(&copy3, &cli_out, true),
    )
    .await;
    assert_eq!(code, 4, "mit --strict Exit-Code 4");
}
