//! Unabhängige Abnahme M4-M01, Teil 1: Texte des Modells im Maßnahmenplan (Zahlprüfung, Verweise, Reihenfolge, Schema).
//!
//! Soll nur aus `docs/spec/08-ai.md` AI-106 und AI-021.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;

use os_ai::tasks::audit::check::Checker;
use os_ai::tasks::audit::{review, schema, Reviewed};
use os_model::ai::audit::{
    AuditFacts, AuditInput, AuditIssue, AuditLanguage, AuditOptions, IssueFact, OverviewFact,
};
use serde_json::{json, Value};

const REMOVED: &str = "[Zahl entfernt]";

/// 37 betroffene Seiten mit 12,5 %, dazu 1.234 gecrawlte URLs in den Kennzahlen, wenn `large`.
fn facts(large: bool) -> AuditFacts {
    let fact = |count, pct| IssueFact {
        count,
        pct: Some(pct),
        indexable_count: count,
        clicks: None,
    };
    let mut out = AuditFacts {
        issues: BTreeMap::from([
            ("h1-missing".to_string(), fact(37, 12.5)),
            ("page-titles-missing".to_string(), fact(5, 1.75)),
        ]),
        ..AuditFacts::default()
    };
    if large {
        out.overview.push(OverviewFact {
            section: "Summary".into(),
            item: "Total URLs Crawled".into(),
            urls: Some(1234),
            pct: None,
        });
    }
    out
}

fn issue(id: &str, priority: &str) -> AuditIssue {
    AuditIssue {
        id: id.into(),
        name: format!("Name {id}"),
        issue_type: "Issue".into(),
        priority: priority.into(),
        description: "Beschreibung".into(),
        how_to_fix: "Behebung".into(),
        examples: Vec::new(),
    }
}

fn input() -> AuditInput {
    AuditInput {
        options: AuditOptions {
            language: AuditLanguage::De,
            ..AuditOptions::default()
        },
        site: "http://m01.example/".into(),
        crawl_date: "2026-12-27".into(),
        total_issues: 2,
        facts: facts(false),
        issues: vec![
            issue("page-titles-missing", "High"),
            issue("h1-missing", "Medium"),
        ],
    }
}

fn action(ids: &[&str], title: &str) -> Value {
    json!({"issue_ids": ids, "title": title, "rationale": "Begründung", "steps": ["Schritt"], "effort": "M"})
}

fn reviewed(actions: Value) -> Reviewed {
    let input = input();
    review(
        &input,
        &input.issues,
        &json!({"summary": "Fazit", "actions": actions}),
    )
}

fn ids(r: &Reviewed) -> Vec<Vec<String>> {
    r.actions.iter().map(|a| a.issue_ids.clone()).collect()
}

fn checked(facts: &AuditFacts, text: &str) -> (String, usize) {
    let c = Checker::new(facts, AuditLanguage::De).check(text);
    (c.text, c.removed)
}

// spec: AI-106
// Erfundene Kennzahlen: Zahl samt Einheit wird ersetzt, der Rest des Satzes bleibt.
#[test]
fn invented_figures_are_replaced_with_their_unit() {
    let facts = facts(false);
    for (text, expected) in [
        ("Betrifft 1.234 Seiten", format!("Betrifft {REMOVED}")),
        ("rund 40 % der URLs", format!("rund {REMOVED} der URLs")),
        ("rund 40% der URLs", format!("rund {REMOVED} der URLs")),
        ("Etwa 40 Prozent fehlen", format!("Etwa {REMOVED} fehlen")),
        ("Betrifft 38 Seiten.", format!("Betrifft {REMOVED}.")),
        (
            "Es gehen 900 Klicks verloren",
            format!("Es gehen {REMOVED} verloren"),
        ),
        ("Rund 250 Fehler", format!("Rund {REMOVED}")),
        ("BETRIFFT 99 URLS", format!("BETRIFFT {REMOVED}")),
        ("Betrifft 1\u{a0}234 Seiten", format!("Betrifft {REMOVED}")),
        (
            "Betrifft 12,75 % davon",
            format!("Betrifft {REMOVED} davon"),
        ),
    ] {
        assert_eq!(checked(&facts, text), (expected, 1), "{text}");
    }
}

// spec: AI-106
#[test]
fn every_invented_figure_of_a_text_is_replaced_and_proven_ones_stay() {
    let (text, removed) = checked(
        &facts(false),
        "Von 37 Seiten sind 36 Seiten wichtig, das sind 99 % und nicht 12,5 %.",
    );
    assert_eq!(
        text,
        format!("Von 37 Seiten sind {REMOVED} wichtig, das sind {REMOVED} und nicht 12,5 %.")
    );
    assert_eq!(removed, 2);
}

// spec: AI-106
// „nach Zahlnormalisierung“: Tausendertrennung und Dezimaltrenner ändern den Wert nicht.
#[test]
fn proven_figures_stay_in_every_notation() {
    let facts = facts(true);
    for text in [
        "Betrifft 37 Seiten",
        "Betrifft 37 URLs",
        "Das sind 12,5 % der Seiten",
        "Das sind 12.5 % der Seiten",
        "Das sind 12,5 Prozent",
        "Nur 1,75 % sind betroffen",
        "Gecrawlt: 1.234 Seiten",
        "Gecrawlt: 1,234 Seiten",
        "Gecrawlt: 1 234 Seiten",
    ] {
        assert_eq!(checked(&facts, text), (text.to_string(), 0), "{text}");
    }
}

// spec: AI-106
#[test]
fn numbers_that_are_no_figures_stay() {
    let facts = facts(false);
    for text in [
        "Richten Sie eine 301-Weiterleitung ein",
        "Die Seite antwortet mit Status 404",
        "Fügen Sie eine H1 hinzu",
        "Gliedern Sie mit H2 und H3",
        "Entfernen Sie Zeile 3 der robots.txt",
        "Schritt 2: Vorlage anpassen",
        "1. Vorlage öffnen",
        "seit 2024",
        "Siehe Regel ONPAGE-093",
        "Kürzen Sie den Title auf 60 Zeichen",
        "Nutzen Sie TLS 1.3",
    ] {
        assert_eq!(checked(&facts, text), (text.to_string(), 0), "{text}");
    }
}

// spec: AI-106
#[test]
fn english_text_is_checked_with_english_units() {
    let facts = facts(false);
    let checker = Checker::new(&facts, AuditLanguage::En);
    for text in ["Affects 37 pages", "That is 12.5 percent of all pages"] {
        assert_eq!(checker.check(text).text, text);
    }
    for (text, figure) in [
        ("Affects 1,234 pages today", "1,234 pages"),
        ("About 40 percent are slow", "40 percent"),
        ("Costs 900 clicks", "900 clicks"),
        ("Fix 88 images", "88 images"),
        ("Fix 88 errors", "88 errors"),
    ] {
        let c = checker.check(text);
        assert_eq!(c.removed, 1, "{text}");
        assert!(!c.text.contains(figure), "{text} -> {}", c.text);
        assert!(!c.text.contains(&figure[..2]), "{text} -> {}", c.text);
    }
}

// spec: AI-106
// Titel, Begründung, jeder Schritt und das Kurzfazit sind „Modelltext“.
#[test]
fn every_text_of_the_answer_is_checked_and_its_section_marked() {
    let input = input();
    let mut a = action(&["page-titles-missing"], "Titel für 111 Seiten");
    a["rationale"] = json!("Es fehlen 222 Links");
    a["steps"] = json!(["Prüfen Sie 333 URLs", "Fertig"]);
    let r = review(
        &input,
        &input.issues,
        &json!({"summary": "444 Fehler", "actions": [a, action(&["h1-missing"], "Sauber")]}),
    );
    assert_eq!(r.summary.text, REMOVED);
    assert!(r.summary.checked);
    let first = &r.actions[0];
    assert_eq!(first.title, format!("Titel für {REMOVED}"));
    assert_eq!(first.rationale, format!("Es fehlen {REMOVED}"));
    assert_eq!(
        first.steps,
        [format!("Prüfen Sie {REMOVED}"), "Fertig".to_string()]
    );
    assert!(first.checked);
    assert!(!r.actions[1].checked, "ohne Eingriff keine Markierung");
    assert_eq!(r.removed, 4);
}

// spec: AI-106
#[test]
fn unknown_issue_ids_are_dropped() {
    let r = reviewed(json!([
        action(&["page-titles-missing", "erfunden-1", "h1-missing"], "Eins"),
        action(&["erfunden-2"], "Nur erfunden"),
        action(&["h1-missing"], "Zwei"),
    ]));
    let known = ["page-titles-missing", "h1-missing"];
    assert!(!r.actions.is_empty());
    for a in &r.actions {
        assert!(!a.issue_ids.is_empty(), "{a:?}");
        assert!(a.issue_ids.iter().all(|i| known.contains(&i.as_str())));
        assert_ne!(a.title, "Nur erfunden");
    }
}

// spec: AI-106
#[test]
fn the_answer_does_not_change_the_order() {
    let forward = reviewed(json!([
        action(&["page-titles-missing"], "Titel"),
        action(&["h1-missing"], "H1"),
    ]));
    let backward = reviewed(json!([
        action(&["h1-missing"], "Zuerst!"),
        action(&["page-titles-missing"], "Unwichtig"),
    ]));
    assert_eq!(ids(&forward), [["page-titles-missing"], ["h1-missing"]]);
    assert_eq!(ids(&forward), ids(&backward));
    assert_eq!(backward.actions[0].title, "Unwichtig");
}

// spec: AI-021
// Strikter Modus: jedes Objekt führt alle Properties in `required` und verbietet weitere.
#[test]
fn the_answer_schema_is_strict_on_every_level() {
    fn walk(v: &Value, objects: &mut usize) {
        if v["type"] == "object" {
            *objects += 1;
            assert_eq!(v["additionalProperties"], json!(false), "{v}");
            let mut names: Vec<&String> = v["properties"].as_object().unwrap().keys().collect();
            let mut required: Vec<String> = serde_json::from_value(v["required"].clone()).unwrap();
            names.sort();
            required.sort();
            assert_eq!(names, required.iter().collect::<Vec<_>>());
        }
        match v {
            Value::Object(o) => o.values().for_each(|x| walk(x, objects)),
            Value::Array(a) => a.iter().for_each(|x| walk(x, objects)),
            _ => {}
        }
    }
    let mut objects = 0;
    walk(&schema(), &mut objects);
    assert!(objects >= 2);
}
