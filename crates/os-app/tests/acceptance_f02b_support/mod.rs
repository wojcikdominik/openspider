//! Hilfen der unabhängigen Abnahmetests M4-F02b (os-app); baut auf `acceptance_s02_support` und
//! `acceptance_s02b_support` auf (unverändert, nur benutzt).
//!
//! Erwartungen ausschließlich aus `docs/spec/05-ui.md` UI-004 (Nachtrag 29.11.2026, K4-89), `06-output-ops.md`
//! OUT-203/OUT-212 und `08-ai.md` AI-121/AI-123. Fixture: `tests/fixtures/ai/f02b-acceptance/site/` (Host `f-ai.test`).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::settings::AppSettings;
use os_model::{CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

use crate::acceptance_s02_support::*;
use crate::acceptance_s02b_support::wait_analysis;

pub const SITE: &str = "tests/fixtures/ai/f02b-acceptance/site";
pub const START: &str = "http://f-ai.test/";
pub const SEGMENT: &str = "Alle";
/// Die vier KI-Tabs (05 UI-004).
pub const AI_TABS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];

/// Fundstellen von KI-Tabs, ihren Filtern und Issues in einem Ausgabetext (Datei- oder Antworttext): Zeilen mit
/// „AI Search“, „AI Decisions“, „AI Suggestions“, „llms.txt“, ein CSV-Feld „AI“ bzw. „AI:…“/„AI /…“ oder ein
/// Dateiname mit `ai_search`/`ai_decisions`/`ai_suggestions`/`llms`.
pub fn ai_mentions(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        let named = ["AI Search", "AI Decisions", "AI Suggestions", "llms.txt"]
            .iter()
            .any(|n| line.contains(n));
        let file = ["ai_search", "ai_decisions", "ai_suggestions", "llms"]
            .iter()
            .any(|n| lower.contains(n));
        let field = line.split([',', '\t', ';']).any(|f| {
            let f = f.trim().trim_matches('"').trim();
            f == "AI" || f.starts_with("AI:") || f.starts_with("AI /")
        });
        if named || file || field {
            hits.push(line.chars().take(200).collect());
        }
    }
    hits
}

/// Erwartung „Schalter aus“: kein KI-Tab, kein KI-Filter, kein KI-Issue.
pub fn assert_no_ai(what: &str, text: &str) {
    let hits = ai_mentions(text);
    assert!(
        hits.is_empty(),
        "{what}: KI-Inhalte bei Schalter „KI (Vorschau)“ aus (05 UI-004, K4-89): {hits:#?}"
    );
}

/// Erwartung „Schalter an“: Tab „AI Search“ und Issue `Invalid llms.txt` enthalten.
pub fn assert_has_ai(what: &str, text: &str) {
    assert!(
        text.contains("AI Search"),
        "{what}: „AI Search“ fehlt bei Schalter an:\n{}",
        text.chars().take(3000).collect::<String>()
    );
    assert!(
        text.contains("Invalid llms.txt"),
        "{what}: Issue „Invalid llms.txt“ fehlt bei Schalter an:\n{}",
        text.chars().take(3000).collect::<String>()
    );
}

/// App mit eigenem Ordner, Sprache Englisch (wie die CLI-Tests), Schalter `preview`.
pub fn home_en(preview: bool) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let config = AppConfig::new(dir.path());
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::En;
    s.ai_app.preview_enabled = preview;
    s.save(&config.paths.settings).unwrap();
    let app = App::new(AppConfig::new(dir.path()).with_secrets(secrets)).expect("App startet");
    Home { dir, app }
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

/// Kopie der Fixture-Site; `extra` ergänzt die Seite `neu.html` (verlinkt von der Startseite).
pub fn site_copy(extra: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_dir(&repo_file(SITE), dir.path());
    if extra {
        let host = dir.path().join("hosts").join("f-ai.test");
        std::fs::write(
            host.join("neu.html"),
            "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>F02b Neu</title></head><body><h1>F02b Neu</h1><a href=\"/\">Start</a></body></html>",
        )
        .unwrap();
        let index = std::fs::read_to_string(host.join("index.html")).unwrap();
        std::fs::write(
            host.join("index.html"),
            index.replace("</body>", " <a href=\"/neu.html\">Neu</a></body>"),
        )
        .unwrap();
    }
    dir
}

pub async fn serve(dir: &Path) -> TestSite {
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

/// Profil: Site-Anbindung, Crawl-Analyse am Ende, KI im Profil aktiv (`ai.enabled`, ohne aktive Fragen), Segment
/// [`SEGMENT`] über alle Adressen des Hosts.
pub fn ai_profile(site: &TestSite) -> CrawlConfig {
    let mut c = profile(site);
    c.analysis.auto_at_end = true;
    c.ai.enabled = true;
    c.segments.list = vec![SegmentConfig {
        name: SEGMENT.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "f-ai.test".into(),
            }],
        }],
    }];
    c
}

/// Crawl der Site in einer App mit Schalter an, Crawl-Analyse und `ai.searchRun` (Zugriff auswerten, llms.txt
/// prüfen); prüft die Vorbedingung (Filter `Invalid llms.txt` mit einer URL).
pub async fn ai_crawl(site: &TestSite) -> Home {
    let h = home_en(true);
    h.profile(&ai_profile(site));
    crawl_to_end(&h.app, START).await;
    wait_analysis(&h.app).await;
    search_run(&h.app, json!({}))
        .await
        .unwrap_or_else(|e| panic!("ai.searchRun: {e:?}"));
    assert_eq!(
        filter_count(&h.app, "AI Search", "Invalid llms.txt").await,
        Some(1),
        "Vorbedingung: llms.txt-Marke an der Host-Zeile"
    );
    h
}

/// Kopie der Crawl-Datei der App (`crawl.saveAs`).
pub async fn save_copy(app: &App, dest: &Path) -> PathBuf {
    if dest.exists() {
        std::fs::remove_file(dest).unwrap();
    }
    outcome(app, "crawl.saveAs", json!({"dest": dest}))
        .await
        .unwrap_or_else(|e| panic!("crawl.saveAs: {e:?}"));
    assert!(dest.is_file(), "Kopie fehlt: {}", dest.display());
    dest.to_path_buf()
}

/// Gespeicherte KI-Daten der Datei (llms.txt-Prüfung, Auswertung AI-121) als vergleichbarer Text.
pub fn stored_ai(path: &Path) -> String {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let llms = os_analyze::ai_search::llms_txt::load(f.conn()).unwrap();
    let access = os_analyze::ai_search::access::load(f.conn()).unwrap();
    assert!(llms.is_some(), "Vorbedingung: llms.txt-Prüfung gespeichert");
    assert!(
        access.is_some(),
        "Vorbedingung: Auswertung AI-121 gespeichert"
    );
    format!("{llms:?}\n{access:?}")
}

/// Text aller Dateien unter `dir`.
pub fn dir_text(dir: &Path) -> String {
    crate::acceptance_s02b_support::all_text(dir)
}

/// Kennung der ersten Crawl-ID im Text (UUID nach `crawl_id`).
pub fn first_crawl_id(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(i) = rest.find("crawl_id") {
        rest = &rest[i + 8..];
        let start = rest.find(|c: char| c.is_ascii_hexdigit())?;
        let cand: String = rest[start..].chars().take(36).collect();
        let b = cand.as_bytes();
        if cand.len() == 36
            && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
            && cand.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        {
            return Some(cand);
        }
    }
    None
}

/// Antwort eines Werkzeugaufrufs als Text.
pub fn tool_text(result: &Value) -> String {
    result.to_string()
}
