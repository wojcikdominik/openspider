//! Unabhängige Abnahme M4-S02b (os-analyze): Issue-Katalog der Kategorie „AI Search“ in Release 1.1 (05 UI-064 [M4]
//! mit Nachtrag 29.11.2026, K4-76; 08 AI-123 „Ausgabe“), Texte de/en (UI-065) und Doku-Seiten `docs/issues/`.
//!
//! Erwartungen ausschließlich aus der Spec; der Katalog wird über die öffentliche Schnittstelle `os_analyze::issues`
//! gelesen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use os_analyze::issues::{self, Lang};
use os_model::{IssuePriority, IssueType};

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

// spec: UI-064 [M4]
// spec: AI-123
// acceptance: independent
// Nachtrag K4-76: In 1.1 enthält die Kategorie „AI Search“ genau die zwei Einträge aus AI-123 – `Invalid llms.txt`
// (Warning, Low, `T-W2`/`P-L1`) und `llms.txt With Broken Links` (Issue, Low, `T-I1`/`P-L2`); `Missing llms.txt`
// ist kein Issue.
#[test]
fn ai_search_category_has_exactly_the_two_ai_123_entries() {
    let entries: Vec<_> = issues::catalog()
        .iter()
        .filter(|e| e.tab == "AI Search")
        .collect();
    let mut names: Vec<&str> = entries.iter().map(|e| e.filter.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Invalid llms.txt", "llms.txt With Broken Links"]);
    let inv = issues::entry_for("AI Search", "Invalid llms.txt").expect("Invalid llms.txt");
    assert_eq!(inv.issue_type, IssueType::Warning);
    assert_eq!(inv.priority, IssuePriority::Low);
    assert_eq!(inv.type_rule, "T-W2");
    assert_eq!(inv.priority_rule, "P-L1");
    let br = issues::entry_for("AI Search", "llms.txt With Broken Links").expect("Broken Links");
    assert_eq!(br.issue_type, IssueType::Issue);
    assert_eq!(br.priority, IssuePriority::Low);
    assert_eq!(br.type_rule, "T-I1");
    assert_eq!(br.priority_rule, "P-L2");
    assert!(issues::entry_for("AI Search", "Missing llms.txt").is_none());
    assert!(issues::entry_for("AI Search", "llms.txt Links To Non-Indexable").is_none());
    assert!(inv.override_reason.is_none() && br.override_reason.is_none());
}

// spec: UI-064 [M4]
// spec: UI-065
// acceptance: independent
// K4-76: Texte in Deutsch und Englisch (was/warum/beheben je nicht leer und je Sprache verschieden) und je eine
// Doku-Seite `docs/issues/<doc_key>.md`, die den Filternamen und beide Sprachfassungen enthält.
#[test]
fn both_entries_have_german_and_english_texts_and_a_doc_page() {
    for filter in ["Invalid llms.txt", "llms.txt With Broken Links"] {
        let e = issues::entry_for("AI Search", filter).unwrap();
        let de = issues::texts(&e.doc_key, Lang::De, &[]).expect("Texte de");
        let en = issues::texts(&e.doc_key, Lang::En, &[]).expect("Texte en");
        for (d, n, part) in [
            (&de.what, &en.what, "what"),
            (&de.why, &en.why, "why"),
            (&de.fix, &en.fix, "fix"),
        ] {
            assert!(!d.trim().is_empty(), "{filter} de {part} leer");
            assert!(!n.trim().is_empty(), "{filter} en {part} leer");
            assert_ne!(d, n, "{filter} {part}: de = en");
        }
        let raw_de = issues::raw_texts(&e.doc_key, Lang::De).expect("Rohtext de");
        assert_eq!(
            raw_de.what, de.what,
            "{filter}: deutscher Text ist kein Rückfall auf Englisch"
        );
        let page = repo(&format!("docs/issues/{}.md", e.doc_key));
        let text = std::fs::read_to_string(&page)
            .unwrap_or_else(|err| panic!("Doku-Seite {}: {err}", page.display()));
        assert!(
            text.contains(filter),
            "{}: Filtername fehlt",
            page.display()
        );
        assert!(
            text.contains(de.what.trim()),
            "{}: deutscher Text fehlt",
            page.display()
        );
        assert!(
            text.contains(en.what.trim()),
            "{}: englischer Text fehlt",
            page.display()
        );
    }
}
