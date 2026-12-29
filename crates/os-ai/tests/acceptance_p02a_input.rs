//! Unabhängige Abnahme M4-P02a: Was ein eigener Prompt je Seite sendet (04 INTEG-163, -164, -172, -173; 08 AI-018, AI-024,
//! AI-026 Klarstellung 14, AI-070). Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_p02a_support/mod.rs"]
mod support;

use os_ai::policy::{RedactionSettings, Redactor};
use os_ai::provider::Input;
use os_ai::tasks::prompts::input::{compose, fields, Composed};
use os_model::ai::prompts::{PromptDef, PromptPage, UrlDetail};
use os_model::ai::AiStatus;
use serde_json::{json, Value};
use support::*;

fn def(extra: Value) -> PromptDef {
    serde_json::from_value(prompt("p", extra)).unwrap()
}

fn plain() -> Redactor {
    Redactor::new(RedactionSettings::off())
}

fn redacting() -> Redactor {
    Redactor::new(RedactionSettings::default())
}

fn sent(extra: Value, page: &PromptPage) -> Composed {
    compose(&def(extra), page, &plain()).unwrap()
}

/// Inhalt eines Prompts ohne Prompt-Text (nur Inhaltseingabe).
fn content(extra: Value, page: &PromptPage, redactor: &Redactor) -> String {
    let mut extra = extra;
    extra["prompt"] = json!("");
    let mut def = def(extra);
    def.category = "embeddings".into();
    def.limit_content = Some(def.limit_content.unwrap_or(true));
    let c = compose(&def, page, redactor).unwrap();
    assert_eq!(c.parts.len(), 1, "{:?}", c.parts);
    c.parts[0].clone()
}

const MARKERS: [(&str, &str); 9] = [
    ("url", "mark-url"),
    ("title", "MARK-TITLE"),
    ("meta_description", "MARK-META"),
    ("h1", "MARK-HEADONE"),
    ("h2", "MARK-HEADTWO"),
    ("word_count", "4711"),
    ("page_text", "MARK-TEXT"),
    ("html", "MARK-HTML"),
    ("custom_extraction", "MARK-PRICE"),
];

// spec: INTEG-163
// spec: AI-018
// acceptance: independent
// Je Eingabe bzw. Platzhalter enthält die Sendung genau die Marker der gewählten Felder, und die Feldmenge der Einwilligung
// nennt genau diese Felder.
#[test]
fn exactly_the_chosen_fields_are_sent_and_listed_for_consent() {
    let none = json!({"type": "none"});
    let cases: Vec<(Value, Vec<&str>)> = vec![
        (json!({"input": {"type": "pageText"}}), vec!["page_text"]),
        (json!({"input": {"type": "html"}}), vec!["html"]),
        (
            json!({"input": {"type": "customExtraction", "extractor": "Preis"}}),
            vec!["custom_extraction"],
        ),
        (
            json!({"input": {"type": "urlDetails", "fields": ["Title 1", "Word Count"]}}),
            vec!["title", "word_count"],
        ),
        (
            json!({"input": {"type": "urlDetails", "fields": ["Address"]}}),
            vec!["url"],
        ),
        (
            json!({"input": none, "prompt": "Titel: {{title}}"}),
            vec!["title"],
        ),
        (
            json!({"input": none, "prompt": "{{extraction:Preis}} {{h1}}"}),
            vec!["h1", "custom_extraction"],
        ),
        (
            json!({"input": {"type": "pageText"}, "prompt": "{{meta_description}} {{h2}} {{url}}"}),
            vec!["url", "meta_description", "h2", "page_text"],
        ),
    ];
    for (extra, expected) in cases {
        let c = sent(extra.clone(), &page(1));
        let text = c.parts.join("\n");
        let found: Vec<&str> = MARKERS
            .iter()
            .filter(|(_, m)| text.contains(m))
            .map(|(f, _)| *f)
            .collect();
        assert_eq!(found, expected, "gesendet bei {extra}");
        let mut listed: Vec<String> = fields(&def(extra.clone()))
            .ids()
            .iter()
            .map(|s| s.to_string())
            .collect();
        listed.sort();
        let mut expected: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
        expected.sort();
        assert_eq!(listed, expected, "Feldmenge bei {extra}");
    }
}

// spec: INTEG-164
// acceptance: independent
// Text der Website, der selbst wie ein Platzhalter aussieht, bleibt Text: im Platzhalterwert, in der Inhaltseingabe und wenn
// erst die Zusammensetzung mit dem Prompt-Text einen Platzhalter ergäbe.
#[test]
fn placeholders_inside_site_content_are_never_replaced() {
    let mut p = page(1);
    p.details.insert(
        UrlDetail::Title1,
        "{{page_text}} {{extraction:Preis}} {{html}}".into(),
    );
    let c = sent(
        json!({"input": {"type": "none"}, "prompt": "T: {{title}} U: {{url}}"}),
        &p,
    );
    assert_eq!(
        c.parts,
        ["T: {{page_text}} {{extraction:Preis}} {{html}} U: https://shop.test/mark-url/1"]
    );

    let mut p = page(2);
    p.page_text = Some("Vorlage {{title}} und {{html}}".into());
    let c = sent(json!({"prompt": "Frage"}), &p);
    assert_eq!(c.parts.last().unwrap(), "Vorlage {{title}} und {{html}}");

    let mut p = page(3);
    p.details.insert(UrlDetail::Title1, "{{".into());
    p.details.insert(UrlDetail::H1First, "}}".into());
    let c = sent(
        json!({"input": {"type": "none"}, "prompt": "{{title}}page_text{{h1}} {{title}}html}}"}),
        &p,
    );
    assert!(
        !c.parts[0].contains("MARK-"),
        "aus Bruchstücken entstand ein Platzhalter: {:?}",
        c.parts
    );
}

// spec: AI-070
// spec: INTEG-164
// acceptance: independent
// Inhalte der Website stehen nie in der Anweisung (System-Prompt), auch wenn dort ein Platzhalter steht.
#[test]
fn site_content_never_reaches_the_instruction() {
    let all = "{{url}} {{title}} {{meta_description}} {{h1}} {{h2}} {{word_count}} {{page_text}} {{html}} {{extraction:Preis}}";
    let c = sent(
        json!({"systemPrompt": format!("Antworte kurz. {all}"), "prompt": all}),
        &page(1),
    );
    assert!(c.system.starts_with("Antworte kurz."));
    for (_, marker) in MARKERS {
        assert!(!c.system.contains(marker), "{marker} in der Anweisung");
    }
}

// spec: INTEG-172
// spec: AI-024
// acceptance: independent
// Zuerst schwärzen, dann kürzen: Eine Angabe, die über der Schnittstelle liegt, geht nie angeschnitten hinaus. Geprüft für jede
// Lage der Grenze innerhalb der Angabe und für alle Textquellen.
#[test]
fn contact_data_across_the_cut_is_redacted_before_cutting() {
    for (secret, fragments) in [
        ("max.muster@example.com", ["max.", "muster"]),
        ("+49 30 1234567", ["+49", "123"]),
        ("DE89 3704 0044 0532 0130 00", ["DE89", "3704"]),
    ] {
        for inside in 1..secret.chars().count() {
            let limit = 100;
            let text = format!(
                "{} {secret} Ende {}",
                "a".repeat(limit - inside - 1),
                "b".repeat(200)
            );
            let mut p = page(1);
            p.page_text = Some(text.clone());
            p.html = Some(text.clone());
            p.extractions.insert("Preis".into(), text.clone());
            p.details.insert(UrlDetail::Title1, text.clone());
            for extra in [
                json!({"input": {"type": "pageText"}, "prompt": "F"}),
                json!({"input": {"type": "html"}, "prompt": "F"}),
                json!({"input": {"type": "customExtraction", "extractor": "Preis"}, "prompt": "F"}),
                json!({"input": {"type": "none"}, "prompt": "{{title}}"}),
                json!({"input": {"type": "none"}, "prompt": "{{page_text}}"}),
            ] {
                let mut extra = extra;
                extra["maxContentChars"] = json!(limit);
                let c = compose(&def(extra.clone()), &p, &redacting()).unwrap();
                let out = c.parts.last().unwrap();
                for f in fragments {
                    assert!(!out.contains(f), "{f:?} gesendet ({extra}): {out}");
                }
                assert_eq!(out.chars().count(), limit, "genau die Grenze ({extra})");
            }
        }
    }
}

// spec: AI-024
// acceptance: independent
// Alle Textfelder werden geschwärzt, die Zahl der Ersetzungen stimmt; mit ausgeschalteter Schwärzung gehen die Werte hinaus.
#[test]
fn every_text_field_is_redacted_and_counted() {
    let secret = "Kontakt max@example.com oder +49 30 1234567, DE89370400440532013000";
    let mut p = page(1);
    for d in [
        UrlDetail::Title1,
        UrlDetail::MetaDescription1,
        UrlDetail::H1First,
        UrlDetail::H2First,
    ] {
        p.details.insert(d, secret.into());
    }
    p.page_text = Some(secret.into());
    p.html = Some(secret.into());
    p.extractions.insert("Preis".into(), secret.into());
    for name in [
        "title",
        "meta_description",
        "h1",
        "h2",
        "page_text",
        "html",
        "extraction:Preis",
    ] {
        let extra = json!({"input": {"type": "none"}, "prompt": format!("{{{{{name}}}}}")});
        let c = compose(&def(extra.clone()), &p, &redacting()).unwrap();
        assert_eq!(
            c.parts,
            ["Kontakt [EMAIL] oder [PHONE], [IBAN]"],
            "Feld {name}"
        );
        assert_eq!(c.redactions, 3, "Feld {name}");
        let c = compose(&def(extra), &p, &plain()).unwrap();
        assert_eq!((c.parts[0].as_str(), c.redactions), (secret, 0));
    }
}

// spec: INTEG-172
// acceptance: independent
// Standard 5.000 Zeichen; gekürzt wird an einer Zeichengrenze: Umlaut und Emoji auf der Grenze bleiben ganz oder fehlen ganz.
#[test]
fn the_limit_counts_characters_and_never_breaks_one() {
    for c in ['a', 'ä', '€', '😀'] {
        for at in 4_997..=5_002 {
            let text: String = (0..6_000).map(|i| if i == at { c } else { 'x' }).collect();
            let out = content(json!({}), &text_page(1, &text), &plain());
            assert_eq!(out.chars().count(), 5_000);
            assert!(text.starts_with(&out), "Anfang des Texts ({c} an {at})");
            assert_eq!(out.contains(c) && c != 'x', at < 5_000, "{c} an {at}");
        }
    }
    let emojis = "😀".repeat(20_000);
    let out = content(json!({}), &text_page(1, &emojis), &plain());
    assert_eq!(out, "😀".repeat(5_000));
}

// spec: INTEG-172
// acceptance: independent
#[test]
fn a_text_of_exactly_the_limit_is_unchanged_and_one_more_is_cut() {
    for (n, expected) in [
        (4_999, 4_999),
        (5_000, 5_000),
        (5_001, 5_000),
        (20_000, 5_000),
    ] {
        let out = content(json!({}), &text_page(1, &"ü".repeat(n)), &plain());
        assert_eq!(out.chars().count(), expected, "{n} Zeichen");
    }
    let out = content(
        json!({"maxContentChars": 1}),
        &text_page(1, "😀bc"),
        &plain(),
    );
    assert_eq!(out, "😀");
}

// spec: INTEG-172
// acceptance: independent
// Die Grenze gilt je Inhaltswert, auch für Platzhalter; der Prompt-Text selbst wird nicht gekürzt.
#[test]
fn the_limit_applies_to_each_value_but_not_to_the_prompt_text() {
    let mut p = text_page(1, &"t".repeat(20_000));
    p.html = Some("h".repeat(20_000));
    p.details.insert(UrlDetail::Title1, "k".repeat(200));
    let fixed = "z".repeat(7_000);
    let c = sent(
        json!({"input": {"type": "none"}, "prompt": format!("{fixed}|{{{{page_text}}}}|{{{{html}}}}|{{{{title}}}}")}),
        &p,
    );
    let parts: Vec<usize> = c.parts[0].split('|').map(|s| s.chars().count()).collect();
    assert_eq!(parts, [7_000, 5_000, 5_000, 200]);
}

// spec: INTEG-172
// spec: INTEG-180
// acceptance: independent
// Begrenzung aus → ungekürzt, auch sehr lange Werte; bei Embeddings ist sie ohne Angabe aus, bei Chat und Moderation an.
#[test]
fn without_a_limit_long_values_are_sent_whole() {
    let text = "ß😀".repeat(500_000);
    let c = sent(json!({"limitContent": false}), &text_page(1, &text));
    assert_eq!(c.parts.last().unwrap(), &text);
    for (category, whole) in [("chat", false), ("moderation", false), ("embeddings", true)] {
        let c = sent(json!({"category": category}), &text_page(1, &text));
        assert_eq!(c.parts.last().unwrap() == &text, whole, "{category}");
    }
}

// spec: INTEG-164
// spec: INTEG-173
// acceptance: independent
// Ein leerer Platzhalter wird leer ersetzt; sind alle variablen Werte leer, wird nicht gesendet.
#[test]
fn empty_placeholders_are_replaced_by_nothing_or_skip_the_entry() {
    let mut p = page(1);
    p.details.remove(&UrlDetail::Title1);
    let c = sent(
        json!({"input": {"type": "none"}, "prompt": "Titel: {{title}} / URL: {{url}}"}),
        &p,
    );
    assert_eq!(c.parts, ["Titel:  / URL: https://shop.test/mark-url/1"]);

    let skipped = |extra: Value, p: &PromptPage| compose(&def(extra), p, &redacting()).err();
    let title = json!({"input": {"type": "none"}, "prompt": "Titel: {{title}}"});
    assert_eq!(
        skipped(title.clone(), &p),
        Some(AiStatus::SkippedEmptyInput)
    );
    for blank in ["", "   ", "\n\t", "\u{a0}\u{2003}"] {
        p.details.insert(UrlDetail::Title1, blank.into());
        assert_eq!(
            skipped(title.clone(), &p),
            Some(AiStatus::SkippedEmptyInput),
            "{blank:?}"
        );
    }
}

// spec: INTEG-173
// acceptance: independent
// Leere Inhaltseingabe → nicht senden, gleich welche Eingabe; ein gefüllter Platzhalter im Prompt-Text ändert daran nichts.
#[test]
fn an_empty_content_input_is_never_sent() {
    let empty = PromptPage {
        url_id: 1,
        page_text: Some(" \n ".into()),
        html: Some(String::new()),
        extractions: [("Preis".to_string(), String::new())].into(),
        details: page(1).details,
    };
    for input in [
        json!({"type": "pageText"}),
        json!({"type": "html"}),
        json!({"type": "customExtraction", "extractor": "Preis"}),
        json!({"type": "urlDetails", "fields": ["Title 2", "H1-2"]}),
    ] {
        for text in ["Fasse zusammen.", "Fasse {{url}} zusammen."] {
            for category in ["chat", "moderation", "embeddings"] {
                let d = def(json!({"input": input, "prompt": text, "category": category}));
                assert_eq!(
                    compose(&d, &empty, &plain()).err(),
                    Some(AiStatus::SkippedEmptyInput),
                    "{input} {text} {category}"
                );
            }
        }
    }
}

// spec: INTEG-190
// spec: AI-020
// acceptance: independent
// Fehlt die Voraussetzung (kein gespeichertes HTML), wird nicht gesendet; der Status unterscheidet das von „leer“.
#[test]
fn missing_stored_html_is_input_unavailable() {
    let p = PromptPage {
        page_text: None,
        html: None,
        ..page(1)
    };
    for extra in [
        json!({"input": {"type": "pageText"}}),
        json!({"input": {"type": "html"}}),
        json!({"input": {"type": "none"}, "prompt": "{{url}} {{page_text}}"}),
    ] {
        assert_eq!(
            compose(&def(extra.clone()), &p, &plain()).err(),
            Some(AiStatus::SkippedInputUnavailable),
            "{extra}"
        );
    }
}

// spec: AI-026
// acceptance: independent
// Klarstellung 14: Debug-Ausgaben der Datentypen mit Prompt-Inhalten zeigen keinen Seiteninhalt.
#[test]
fn debug_of_prompt_inputs_shows_no_content() {
    let p = page(1);
    let c = sent(
        json!({"input": {"type": "pageText"}, "prompt": "{{html}} {{title}} {{extraction:Preis}}"}),
        &p,
    );
    for text in [
        format!("{p:?}"),
        format!("{p:#?}"),
        format!("{c:?}"),
        format!("{:?}", compose(&def(json!({})), &p, &plain())),
    ] {
        assert!(!text.contains("MARK-"), "{text}");
    }
}

// spec: AI-026
// acceptance: independent
// Dasselbe für den gemeinsamen Eingabetyp der Anbieter, in dem die Prompts ihre Texte übergeben.
#[test]
fn debug_of_the_provider_input_shows_no_content() {
    let c = sent(json!({}), &page(1));
    let inputs: Vec<Input> = c.inputs();
    let text = format!("{inputs:?}");
    assert!(
        !text.contains("MARK-TEXT"),
        "Seitentext in der Debug-Ausgabe: {text}"
    );
}
