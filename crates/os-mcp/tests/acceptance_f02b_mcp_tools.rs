//! Unabhängige Abnahme M4-F02b (MCP-Werkzeug `compare_crawls` im Prozess): Schalter „KI (Vorschau)“ aus → der Vergleich
//! nennt keinen KI-Tab (05 UI-004, Nachtrag 29.11.2026, K4-89). Im Prozess statt über STDIO, weil der Server die
//! Antwort bei 50 000 Zeichen kürzt und die KI-Tabs als letzte Tabs der Reihenfolge dort abgeschnitten wären; das Werkzeug
//! wird mit derselben Schalterquelle aufgerufen, die ein ausgelieferter Server setzt (`ToolContext::for_server`).
//!
//! Erwartungen ausschließlich aus der Spec. Fixture: `tests/fixtures/ai/f02b-acceptance/crawls/` (Kopien).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use os_mcp::tools::compare_crawls::CompareCrawls;
use os_mcp::{Tool, ToolContext};
use serde_json::json;

fn repo_file(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn crawl_id(path: &Path) -> String {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    f.meta().unwrap().crawl_id.to_string()
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „Vergleich“ im MCP: `compare_crawls` (Übersicht der Filter beider Crawls) – Schalter aus → keine Zeile eines
// KI-Tabs; an → Zeilen von „AI Search“; wieder aus (gleicher Kontext, ohne Neustart) → keine.
#[test]
fn compare_crawls_follows_the_switch_at_call_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut ids = Vec::new();
    for name in ["previous", "current"] {
        let dest = dir.path().join(format!("{name}.ospider"));
        std::fs::copy(
            repo_file(&format!(
                "tests/fixtures/ai/f02b-acceptance/crawls/{name}.ospider"
            )),
            &dest,
        )
        .unwrap();
        ids.push(crawl_id(&dest));
    }
    let on = Arc::new(AtomicBool::new(false));
    let flag = on.clone();
    let ctx = ToolContext::for_server(
        dir.path().to_path_buf(),
        Arc::new(move || {
            if flag.load(Ordering::SeqCst) {
                os_ai::PreviewSwitch::ON
            } else {
                os_ai::PreviewSwitch::OFF
            }
        }),
    );
    for (step, state) in [(1, false), (2, true), (3, false)] {
        on.store(state, Ordering::SeqCst);
        let out = CompareCrawls
            .call(&ctx, json!({"a": ids[1], "b": ids[0]}))
            .unwrap_or_else(|e| panic!("compare_crawls: {e:?}"));
        let rows = out.summary["filters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !rows.is_empty(),
            "Schritt {step}: Filterzeilen erwartet: {}",
            out.summary
        );
        let ai: Vec<String> = rows
            .iter()
            .filter(|r| {
                r["tab"].as_str().is_some_and(|t| {
                    ["AI", "AI Decisions", "AI Suggestions", "AI Search"].contains(&t)
                })
            })
            .map(|r| r.to_string())
            .collect();
        if state {
            assert!(
                ai.iter().any(|r| r.contains("AI Search")),
                "Schritt {step}: Schalter an, Zeilen von „AI Search“ erwartet"
            );
        } else {
            assert!(
                ai.is_empty(),
                "Schritt {step}: KI-Zeilen bei Schalter aus: {ai:#?}"
            );
        }
    }
}
