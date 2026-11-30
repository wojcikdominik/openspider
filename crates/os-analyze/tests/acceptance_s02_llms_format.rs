//! Unabhängige Abnahme M4-S02 (os-analyze): Formatprüfung llms.txt / llms-full.txt (AI-123) über die öffentlichen
//! Funktionen `os_analyze::ai_search::llms_txt::{check_llms, check_full}` und die Issues der Kategorie „AI Search“ im
//! Issue-Katalog (UI-064 [M4], 1.1-Anteil AI-123).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (AI-123) und `05-ui.md` (UI-063/UI-064). Fixtures:
//! `tests/fixtures/ai/s02-acceptance/llms/*.txt` – je Befundcode ein Fall mit genau diesem einen Mangel.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use os_analyze::ai_search::llms_txt::{check_full, check_llms, Parsed};
use os_analyze::issues;
use os_model::{IssuePriority, IssueType};

fn fixture(name: &str) -> Vec<u8> {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p.push("tests/fixtures/ai/s02-acceptance/llms");
    p.push(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn codes(p: &Parsed) -> Vec<(String, u32)> {
    p.findings
        .iter()
        .map(|f| (f.code.as_str().to_string(), f.line))
        .collect()
}

/// Prüft: Datei ungültig, genau der Befund `code` (einziger Mangel der Fixture), optional an Zeile `line`.
fn assert_single(name: &str, code: &str, line: Option<u32>) {
    let p = check_llms(&fixture(name));
    let found = codes(&p);
    assert!(
        !p.valid(),
        "{name}: Valid = false erwartet, Befunde {found:?}"
    );
    let distinct: std::collections::BTreeSet<&str> =
        found.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(
        distinct.into_iter().collect::<Vec<_>>(),
        vec![code],
        "{name}: genau der Befund {code}"
    );
    if let Some(l) = line {
        assert!(
            found.iter().any(|(c, fl)| c == code && *fl == l),
            "{name}: {code} in Zeile {l} erwartet, ist {found:?}"
        );
    }
    assert!(
        p.findings.iter().all(|f| f.line >= 1),
        "{name}: Zeilennummern 1-basiert: {found:?}"
    );
}

// spec: AI-123
// acceptance: independent
// Gültige Datei (H1, Blockzitat, Fließtext, 2 H2-Abschnitte, `## Optional`, 6 Links mit und ohne `: Beschreibung`) →
// gültig, keine Befunde, 3 Abschnitte, 6 Links; die Links unter `## Optional` sind als verzichtbar gekennzeichnet.
#[test]
fn valid_file_has_three_sections_and_six_links() {
    let p = check_llms(&fixture("valid.txt"));
    assert!(p.valid(), "{:?}", codes(&p));
    assert!(p.findings.is_empty(), "{:?}", codes(&p));
    assert_eq!(p.sections, 3);
    assert_eq!(p.links.len(), 6);
    assert_eq!(p.title.as_deref(), Some("S02 Abnahme-Site"));
    let optional: Vec<&str> = p
        .links
        .iter()
        .filter(|l| l.optional)
        .map(|l| l.title.as_str())
        .collect();
    assert_eq!(optional, vec!["Seite E", "Seite F"]);
    let a = p.links.iter().find(|l| l.title == "Seite A").unwrap();
    assert_eq!(a.href, "https://s2.test/docs/a.html");
    assert_eq!(a.description, "Beschreibung A");
}

// spec: AI-123
// acceptance: independent
#[test]
fn missing_h1() {
    assert_single("missing-h1.txt", "missing_h1", None);
}

// spec: AI-123
// acceptance: independent
#[test]
fn multiple_h1_at_second_h1() {
    assert_single("multiple-h1.txt", "multiple_h1", Some(7));
}

// spec: AI-123
// acceptance: independent
// Überschrift vor der H1: die Zeile ist die der vorangehenden Überschrift (1) oder die der H1 (4) – die Spec legt das
// nicht fest (Bericht, Unklarheit).
#[test]
fn h1_not_first() {
    let p = check_llms(&fixture("h1-not-first.txt"));
    let found = codes(&p);
    assert!(!p.valid(), "{found:?}");
    let distinct: std::collections::BTreeSet<&str> =
        found.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(
        distinct.into_iter().collect::<Vec<_>>(),
        vec!["h1_not_first"]
    );
    assert!(
        found
            .iter()
            .any(|(c, l)| c == "h1_not_first" && (*l == 1 || *l == 4)),
        "{found:?}"
    );
}

// spec: AI-123
// acceptance: independent
#[test]
fn heading_level_h3_as_section() {
    assert_single("heading-level.txt", "heading_level", Some(7));
}

// spec: AI-123
// acceptance: independent
#[test]
fn invalid_link_item() {
    assert_single("invalid-link-item.txt", "invalid_link_item", Some(6));
}

// spec: AI-123
// acceptance: independent
#[test]
fn empty_section() {
    assert_single("empty-section.txt", "empty_section", Some(4));
}

// spec: AI-123
// acceptance: independent
#[test]
fn not_utf8() {
    assert_single("not-utf8.txt", "not_utf8", None);
}

// spec: AI-123
// acceptance: independent
// Datei beginnt mit `<!doctype` bzw. `<html` → `html_instead_of_markdown` (Zeile 1), ungültig. Weitere Befunde
// (z. B. fehlende H1) sind zulässig.
#[test]
fn html_instead_of_markdown_doctype_and_html_tag() {
    for name in ["html-doctype.txt", "html-tag.txt"] {
        let p = check_llms(&fixture(name));
        let found = codes(&p);
        assert!(!p.valid(), "{name}: {found:?}");
        assert!(
            found
                .iter()
                .any(|(c, l)| c == "html_instead_of_markdown" && *l == 1),
            "{name}: {found:?}"
        );
    }
}

// spec: AI-123
// acceptance: independent
// Soft-404-Seiten beginnen meist mit `<!DOCTYPE html>` (Großschreibung; HTML unterscheidet bei der Doctype-Angabe nicht
// zwischen Groß- und Kleinschreibung) → ebenfalls `html_instead_of_markdown`. Die Spec nennt `<!doctype` kleingeschrieben
// (Bericht, Unklarheit).
#[test]
fn html_instead_of_markdown_uppercase_doctype() {
    let p = check_llms(&fixture("html-doctype-upper.txt"));
    let found = codes(&p);
    assert!(!p.valid(), "{found:?}");
    assert!(
        found.iter().any(|(c, _)| c == "html_instead_of_markdown"),
        "{found:?}"
    );
}

// spec: AI-123
// acceptance: independent
// `llms-full.txt`: über der Größenwarnung (Standard 10 MB) → Warnung `large_file`, darunter keine; die Warnung macht
// die Datei nicht ungültig. Die Schwelle ist einstellbar.
#[test]
fn llms_full_size_warning() {
    let body = fixture("full-small.txt");
    let ten_mb = 10 * 1024 * 1024;
    let small = check_full(&body, body.len() as u64, ten_mb);
    assert!(small.findings.is_empty(), "{:?}", codes(&small));
    assert!(small.valid());
    let big = check_full(&body, 11 * 1024 * 1024, ten_mb);
    let found = codes(&big);
    assert!(found.iter().any(|(c, _)| c == "large_file"), "{found:?}");
    assert!(big.valid(), "Warnung macht nicht ungültig: {found:?}");
    let custom = check_full(&body, 2 * 1024 * 1024, 1024 * 1024);
    assert!(
        codes(&custom).iter().any(|(c, _)| c == "large_file"),
        "eigene Schwelle 1 MiB"
    );
    let under = check_full(&body, 9 * 1000 * 1000, ten_mb);
    assert!(!codes(&under).iter().any(|(c, _)| c == "large_file"));
}

// spec: AI-123
// acceptance: independent
// `llms-full.txt`: Kodierung geprüft – ein nicht UTF-8-kodierter Inhalt ergibt `not_utf8`.
#[test]
fn llms_full_encoding() {
    let body = fixture("not-utf8.txt");
    let p = check_full(&body, body.len() as u64, 10 * 1024 * 1024);
    assert!(
        codes(&p).iter().any(|(c, _)| c == "not_utf8"),
        "{:?}",
        codes(&p)
    );
    assert!(!p.valid());
}

// spec: UI-064 [M4]
// spec: AI-123
// acceptance: independent
// Kategorie „AI Search“, 1.1-Anteil AI-123: `Invalid llms.txt` (Warning, Low, `T-W2`/`P-L1`) und `llms.txt With Broken
// Links` (Issue, Low, `T-I1`/`P-L2`) sind im Katalog (UI-063) mit gültigen Codes eingetragen; `Missing llms.txt` ist
// kein Issue.
#[test]
fn ai_search_llms_issues_are_in_the_catalog() {
    let invalid = issues::entry_for("AI Search", "Invalid llms.txt")
        .expect("Katalogeintrag „Invalid llms.txt“ (Tab AI Search)");
    assert_eq!(invalid.issue_type, IssueType::Warning);
    assert_eq!(invalid.priority, IssuePriority::Low);
    assert_eq!(invalid.type_rule, "T-W2");
    assert_eq!(invalid.priority_rule, "P-L1");
    let broken = issues::entry_for("AI Search", "llms.txt With Broken Links")
        .expect("Katalogeintrag „llms.txt With Broken Links“ (Tab AI Search)");
    assert_eq!(broken.issue_type, IssueType::Issue);
    assert_eq!(broken.priority, IssuePriority::Low);
    assert_eq!(broken.type_rule, "T-I1");
    assert_eq!(broken.priority_rule, "P-L2");
    assert!(issues::entry_for("AI Search", "Missing llms.txt").is_none());
    assert!(issues::entry_for("AI Search", "llms.txt Links To Non-Indexable").is_none());
    let problems = issues::validate(issues::catalog());
    assert!(problems.is_empty(), "{problems:?}");
}
