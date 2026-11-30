//! M4-F02b (Klärung K4-89): gemeinsame Filterung der KI-Tabs für die Ausgabewege außerhalb der App
//! (`tabs::without_ai`, `Comparison::hide_ai_tabs`, `notification::content_with`; 05 UI-004, Nachtrag 29.11.2026).
//!
//! Fixture: synthetische Crawl-Dateien `change_detection_fixture` (13 interne HTML-URLs, Grundmenge des Tabs
//! „AI Search“), Konfiguration mit `ai.enabled = true` (Ergebnis einer früheren KI-Auswertung); die Marke
//! `Invalid llms.txt` an der Host-Zeile setzt `llms_txt::save` wie die Prüfung der App.
mod change_detection_fixture;
use change_detection_fixture as fixture;

use os_analyze::ai_search::llms_txt::{self, FileKind, LlmsFile, LlmsOptions, StoredLlms};
use os_analyze::compare::change::{auto, notification};
use os_analyze::compare::{is_ai_task_tab, CompareError, Comparison};
use os_analyze::tabs;
use os_model::{CancelToken, CompareConfig, CrawlConfig};
use os_store::CrawlFile;

const AI_TABS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];

fn ai_config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg
}

/// Marke `Invalid llms.txt` an der Host-Zeile von `https://site.test`.
fn mark_invalid_llms(file: &CrawlFile) {
    let mut conn = os_store::ai::suggestions::Connection::open(file.path()).unwrap();
    let parsed = llms_txt::check_llms(b"no heading here\n");
    let stored = StoredLlms {
        schema: llms_txt::SCHEMA,
        checked_at: "2026-11-30T00:00:00Z".into(),
        options: LlmsOptions::default(),
        files: vec![LlmsFile::checked(
            "https://site.test",
            FileKind::Llms,
            "https://site.test/llms.txt",
            200,
            "text/plain",
            16,
            16,
            &parsed,
        )],
    };
    llms_txt::save(&mut conn, &stored).unwrap();
}

fn tabs_of(c: &mut Comparison) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for row in c.overview(&CancelToken::new()).unwrap() {
        if !seen.contains(&row.tab) {
            seen.push(row.tab);
        }
    }
    seen
}

// spec: UI-004 [M4]
// Die Filterfunktion erkennt die KI-Tabs an der Kennung (auch „AI Decisions“ und „AI“) und lässt alle übrigen Tabs in
// ihrer Reihenfolge stehen.
#[test]
fn without_ai_drops_exactly_the_four_ai_tabs() {
    let all = tabs::configured(&CrawlConfig::default());
    let ids = |t: &[os_analyze::TabDef]| t.iter().map(|t| t.id).collect::<Vec<_>>();
    for tab in AI_TABS {
        assert!(ids(&all).contains(&tab), "{tab} im Register");
        assert!(is_ai_task_tab(tab), "{tab}");
    }
    let without = tabs::without_ai(tabs::configured(&CrawlConfig::default()));
    let expected: Vec<&str> = ids(&all)
        .into_iter()
        .filter(|id| !AI_TABS.contains(id))
        .collect();
    assert_eq!(ids(&without), expected);
    assert_eq!(without.len(), all.len() - AI_TABS.len());
    assert!(tabs::without_ai(Vec::new()).is_empty());
}

// spec: UI-004 [M4]
// spec: OUT-142
// spec: OUT-143
// Vergleich mit `ai.enabled = true` in der Crawl-Datei: ohne Ausblenden (Standard, Schalter an) erscheinen „AI Search“
// und das Issue `Invalid llms.txt`; mit `hide_ai_tabs(true)` fehlen alle KI-Tabs in Overview und Issues, und
// `resolve` kennt sie nicht.
#[test]
fn a_comparison_hides_ai_tabs_on_request_only() {
    let dir = tempfile::tempdir().unwrap();
    let old = fixture::fixture(dir.path(), 1, 1, ai_config());
    let new = fixture::fixture(dir.path(), 2, 2, ai_config());
    mark_invalid_llms(&new);
    let mut c = fixture::comparison(new, old);
    assert!(!c.hides_ai_tabs());
    let shown = tabs_of(&mut c);
    assert!(shown.iter().any(|t| t == "AI Search"), "{shown:?}");
    let issues = c.issues(&CancelToken::new()).unwrap();
    assert!(issues
        .iter()
        .any(|i| i.filter.tab == "AI Search" && i.filter.filter == "Invalid llms.txt"));
    assert!(c.resolve("AI Search", "Invalid llms.txt").is_ok());

    c.hide_ai_tabs(true);
    assert!(c.hides_ai_tabs());
    let hidden = tabs_of(&mut c);
    assert!(hidden.iter().any(|t| t == "Internal"));
    assert!(!hidden.iter().any(|t| is_ai_task_tab(t)), "{hidden:?}");
    assert!(c
        .issues(&CancelToken::new())
        .unwrap()
        .iter()
        .all(|i| !is_ai_task_tab(&i.filter.tab)));
    assert!(matches!(
        c.resolve("AI Search", "Invalid llms.txt"),
        Err(CompareError::Invalid(_))
    ));

    c.hide_ai_tabs(false);
    assert_eq!(tabs_of(&mut c), shown, "Schalter an: unverändert");
}

// spec: UI-004 [M4]
// spec: OUT-152
// spec: OUT-282
// Abschlussmail: `content_with(…, hide_ai = true)` nennt weder in der Issue-Tabelle noch in der Änderungstabelle einen
// KI-Tab; `hide_ai = false` enthält die Zeile `AI Search / Invalid llms.txt`.
#[test]
fn the_completion_mail_content_hides_ai_tabs_on_request_only() {
    let dir = tempfile::tempdir().unwrap();
    let _old = fixture::fixture(dir.path(), 1, 1, ai_config());
    let new = fixture::fixture(dir.path(), 2, 2, ai_config());
    let saved = auto::run(
        new.path(),
        dir.path(),
        &dir.path().join("comparisons"),
        Some(&CompareConfig::default()),
        &CancelToken::new(),
    )
    .unwrap();
    assert!(matches!(saved, auto::AutoResult::Saved(_)));
    // Marke nach dem Vergleich: die Mail liest die Zähler aus der Crawl-Datei zum Zeitpunkt des Versands.
    mark_invalid_llms(&new);

    let hidden = notification::content_with(&new, "F02b", true, false, true).unwrap();
    for body in [&hidden.text, &hidden.html] {
        assert!(body.contains("Internal"), "{body}");
        for tab in ["AI Search", "AI Suggestions", "AI Decisions"] {
            assert!(!body.contains(tab), "{tab} in der Mail:\n{body}");
        }
    }
    let shown = notification::content_with(&new, "F02b", true, false, false).unwrap();
    assert!(
        shown.text.contains("AI Search / Invalid llms.txt\t"),
        "{}",
        shown.text
    );
}
