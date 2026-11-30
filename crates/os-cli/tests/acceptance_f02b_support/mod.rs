//! Hilfen der unabhängigen Abnahmetests M4-F02b (os-cli). Nur crate-intern über `#[path]`/`mod` eingebunden.
//!
//! Erwartungen ausschließlich aus `docs/spec/05-ui.md` UI-004 (Nachtrag 29.11.2026, K4-89), 06 OUT-203/OUT-212 und
//! 08 AI-121/AI-123. Fixture: `tests/fixtures/ai/f02b-acceptance/` (Site `f-ai.test`, zwei Crawl-Dateien, in der
//! App bei Schalter an mit KI-Auswertung erzeugt, siehe README dort).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

pub const AI_TABS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];
pub const START: &str = "http://f-ai.test/";

pub fn repo_file(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

/// Pfad einer Fixture-Crawl-Datei (`previous` oder `current`).
pub fn fixture_crawl(name: &str) -> PathBuf {
    repo_file(&format!(
        "tests/fixtures/ai/f02b-acceptance/crawls/{name}.ospider"
    ))
}

/// Setzt den Schalter „KI (Vorschau)“ in `settings.toml` des Datenordners (übrige Einstellungen bleiben).
pub fn set_switch(home: &Path, on: bool) {
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.general.language = os_model::UiLanguage::En;
    s.ai_app.preview_enabled = on;
    s.save(home).unwrap();
}

/// Kopiert beide Fixture-Crawls in die Crawl-Verwaltung `crawls/` des Datenordners; Rückgabe (previous, current).
pub fn install_crawls(home: &Path) -> (PathBuf, PathBuf) {
    let dir = home.join("crawls");
    std::fs::create_dir_all(&dir).unwrap();
    let mut out = Vec::new();
    for name in ["previous", "current"] {
        let dest = dir.join(format!("{name}.ospider"));
        std::fs::copy(fixture_crawl(name), &dest).unwrap();
        out.push(dest);
    }
    (out[0].clone(), out[1].clone())
}

/// Crawl-ID einer Datei.
pub fn crawl_id(path: &Path) -> String {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    f.meta().unwrap().crawl_id.to_string()
}

/// Gespeicherte KI-Daten der Datei (llms.txt-Prüfung, Auswertung AI-121) als vergleichbarer Text; prüft zugleich die
/// Vorbedingung, dass die Datei Ergebnisse einer KI-Auswertung enthält.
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

/// Fundstellen von KI-Tabs, ihren Filtern und Issues in einem Ausgabetext (siehe Abnahme os-app, gleiche Regel).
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

pub fn assert_no_ai(what: &str, text: &str) {
    let hits = ai_mentions(text);
    assert!(
        hits.is_empty(),
        "{what}: KI-Inhalte bei Schalter „KI (Vorschau)“ aus (05 UI-004, K4-89): {hits:#?}"
    );
}

pub fn assert_has_ai(what: &str, text: &str, issue: bool) {
    let head: String = text.chars().take(3000).collect();
    assert!(
        text.contains("AI Search"),
        "{what}: „AI Search“ fehlt bei Schalter an:\n{head}"
    );
    if issue {
        assert!(
            text.contains("Invalid llms.txt"),
            "{what}: Issue „Invalid llms.txt“ fehlt bei Schalter an:\n{head}"
        );
    }
}

/// Text aller Dateien unter `dir` (rekursiv, sortiert, mit Dateinamen).
pub fn dir_text(dir: &Path) -> String {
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

/// Datei mit Namen `name` unter `dir` (rekursiv).
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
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
