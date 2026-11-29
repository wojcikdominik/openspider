//! Gemeinsame Hilfen der Tests `ai_preview_exports*.rs` (M4-F02b); als `#[path]`-Modul eingebunden, eigenes Testziel
//! ohne Tests. Fixture `out-basic-site` (lokale Testsite) und die Marke `Invalid llms.txt` einer llms.txt-Prüfung.
#![allow(dead_code)]

#[path = "common/mod.rs"]
pub mod common;

use std::path::{Path, PathBuf};

pub use common::site;
use common::{resolve, Env};
use os_analyze::ai_search::llms_txt::{self, FileKind, LlmsFile, LlmsOptions, StoredLlms};

/// Die KI-Tabs aus 05 UI-004 [M4].
pub const AI_TABS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];

/// Schaltet „KI (Vorschau)“ in den App-Einstellungen der Umgebung.
pub fn set_switch(env: &Env, on: bool) {
    let mut s = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    s.ai_app.preview_enabled = on;
    s.save(env.home.path()).unwrap();
}

/// Crawlt `out-basic-site` ohne Exporte; Rückgabe der neuen Crawl-Datei.
pub async fn crawl(env: &Env, site: &os_testsite::TestSite, extra: &[&str]) -> PathBuf {
    let before = env.crawl_files();
    let mut args: Vec<String> = [
        "--crawl",
        "http://site.test/",
        "--resolve",
        &resolve(site),
        "--set",
        "robots.retries=0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.extend(extra.iter().map(|s| s.to_string()));
    let run = env.run_async(args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let new: Vec<PathBuf> = env
        .crawl_files()
        .into_iter()
        .filter(|p| !before.contains(p))
        .collect();
    assert_eq!(new.len(), 1, "{new:?}");
    new[0].clone()
}

/// Speichert eine llms.txt-Prüfung mit ungültiger Datei je internem Host (Marke `Invalid llms.txt` an der
/// Host-Zeile), wie sie die App bei eingeschaltetem Schalter hinterlässt.
pub fn mark_invalid_llms(path: &Path) {
    let mut conn = os_store::ai::suggestions::Connection::open(path).unwrap();
    let origins = llms_txt::internal_origins(&conn).unwrap();
    assert!(!origins.is_empty());
    let parsed = llms_txt::check_llms(b"no heading here\n");
    assert!(!parsed.valid());
    let files = origins
        .iter()
        .map(|o| {
            LlmsFile::checked(
                o,
                FileKind::Llms,
                &format!("{o}/llms.txt"),
                200,
                "text/plain",
                16,
                16,
                &parsed,
            )
        })
        .collect();
    let stored = StoredLlms {
        schema: llms_txt::SCHEMA,
        checked_at: "2026-11-30T00:00:00Z".into(),
        options: LlmsOptions::default(),
        files,
    };
    llms_txt::save(&mut conn, &stored).unwrap();
}

/// Text aller Dateien unter `dir` (rekursiv) samt ihrer Namen.
pub fn texts_under(dir: &Path) -> String {
    let mut out = String::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push_str(&format!("\n== {}\n", p.display()));
                out.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
            }
        }
    }
    out
}

/// Keine Spur eines KI-Tabs oder KI-Issues in den Ausgaben.
pub fn assert_no_ai(text: &str) {
    for needle in [
        "AI Search",
        "AI Suggestions",
        "AI Decisions",
        "llms.txt",
        "ai_search",
    ] {
        assert!(!text.contains(needle), "{needle:?} in der Ausgabe:\n{text}");
    }
}
