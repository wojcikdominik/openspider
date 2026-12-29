// acceptance: independent
//! Unabhängige Abnahme Fix 1.1.1, Befund A4-17 – 08 AI-050, Nachtrag 09.12.2026 „Startseite hat Vorrang“, Kriterium 1
//! (Bibliotheksdatei `page-type` in Version 1.1.0, Wortlaut zeichengenau, übrige Felder gegenüber 1.0.0 unverändert) und
//! AI-031 (Minor-Erhöhung, Hinweis „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`; die Sollwerte stehen hier als Text aus der Spec. Vergleichsbasis ist
//! eine eigene eingecheckte Kopie der Version 1.0.0 (`tests/fixtures/ai/fix111-acceptance/page-type-1.0.0.question.json`,
//! unverändert aus dem Stand vor dem Fix übernommen).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use os_ai::decisions::format::{self, Version};
use os_ai::decisions::library::{self, change_kind, next_version, update_notice, ChangeKind};
use serde_json::{Map, Value};

/// `instructions` laut Nachtrag 09.12.2026 (zeichengenau).
const SPEC_INSTRUCTIONS: &str = r#"Classify the page by its main purpose. Use the address, the title, the headings, the detected structured data types and the main content to decide what a visitor mainly finds or does on this page, and pick the one type that fits best. First check the address: the entry page of the website, whose address has no path beyond "/" or only a language or country folder such as "/en/" or "/de-at/", is the homepage, even when it mainly lists products, categories or posts. For every other page, judge the page on its own, not the website as a whole: a page that lists several products or posts is a category page, a page about one single product or offer is a product page. Choose "error" when the page shows an error, says that the content is not available or has no usable content. Choose "other" only when none of the other types applies."#;

/// Beschreibung des Werts `homepage` laut Nachtrag.
const SPEC_HOMEPAGE: &str = "The entry page of the website, reached at the root address or at the root of a language or country version; it introduces the site as a whole and often lists products, categories or posts.";

/// Beschreibung des Werts `category` laut Nachtrag.
const SPEC_CATEGORY: &str = "An overview or listing that leads to several products, posts or other items and is not the entry page of the website.";

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn json_file(rel: &str) -> Value {
    let p = repo(rel);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn current() -> Value {
    json_file("resources/ai/questions/library/page-type.question.json")
}

fn old() -> Value {
    json_file("tests/fixtures/ai/fix111-acceptance/page-type-1.0.0.question.json")
}

fn obj(v: &Value) -> &Map<String, Value> {
    v.as_object()
        .unwrap_or_else(|| panic!("Objekt erwartet: {v}"))
}

fn choices(v: &Value) -> Vec<(String, String)> {
    v["choices"]
        .as_array()
        .unwrap_or_else(|| panic!("choices fehlt: {v}"))
        .iter()
        .map(|c| {
            (
                c["value"].as_str().unwrap_or_default().to_string(),
                c["description"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn description(v: &Value, value: &str) -> String {
    choices(v)
        .into_iter()
        .find(|(k, _)| k == value)
        .unwrap_or_else(|| panic!("Wert {value} fehlt"))
        .1
}

// spec: AI-050 [M4]
// acceptance: independent
// Kriterium 1, erster Teil: Version 1.1.0; `instructions` und die Beschreibungen von `homepage` und `category` entsprechen
// zeichengenau dem Wortlaut des Nachtrags (einschließlich der Ordnerbeispiele "/en/" und "/de-at/").
#[test]
fn ai050_library_file_has_version_1_1_0_and_exact_wording() {
    let q = current();
    assert_eq!(q["id"], "page-type");
    assert_eq!(q["version"], "1.1.0", "Version der Bibliotheksdatei");
    assert_eq!(
        q["instructions"].as_str(),
        Some(SPEC_INSTRUCTIONS),
        "instructions zeichengenau"
    );
    assert_eq!(description(&q, "homepage"), SPEC_HOMEPAGE);
    assert_eq!(description(&q, "category"), SPEC_CATEGORY);
    // Randfall: die Länder-/Sprachordner stehen im Wortlaut genau so (mit Schrägstrichen, ohne Ersatzzeichen).
    let text = q["instructions"].as_str().unwrap();
    assert!(text.contains(r#"such as "/en/" or "/de-at/""#), "{text}");
    assert!(text.contains(r#"no path beyond "/""#), "{text}");
}

// spec: AI-050 [M4]
// acceptance: independent
// Kriterium 1, zweiter Teil: alle übrigen Felder gegenüber 1.0.0 unverändert – die übrigen 12 Werte mit Beschreibungen, die
// Reihenfolge der 14 Werte, `inputs`, `subject`, `type`, `id`, `name`; keine Felder hinzugekommen oder entfallen.
#[test]
fn ai050_other_fields_unchanged_against_checked_in_1_0_0() {
    let (old, new) = (old(), current());
    assert_eq!(
        old["version"], "1.0.0",
        "Vorbedingung: Kopie der Version 1.0.0"
    );

    let (mut o, mut n) = (obj(&old).clone(), obj(&new).clone());
    for k in ["version", "instructions", "choices"] {
        o.remove(k);
        n.remove(k);
    }
    assert_eq!(
        o.keys().collect::<Vec<_>>(),
        n.keys().collect::<Vec<_>>(),
        "gleiche Felder"
    );
    assert_eq!(
        o, n,
        "übrige Felder (inputs, subject, type, id, name …) unverändert"
    );
    for k in ["inputs", "subject", "type"] {
        assert!(n.contains_key(k), "Feld {k} vorhanden");
    }

    let (oc, nc) = (choices(&old), choices(&new));
    assert_eq!(nc.len(), 14, "14 Werte");
    assert_eq!(
        oc.iter().map(|c| &c.0).collect::<Vec<_>>(),
        nc.iter().map(|c| &c.0).collect::<Vec<_>>(),
        "Reihenfolge der 14 Werte unverändert"
    );
    let rest_old: Vec<_> = oc
        .iter()
        .filter(|c| c.0 != "homepage" && c.0 != "category")
        .collect();
    let rest_new: Vec<_> = nc
        .iter()
        .filter(|c| c.0 != "homepage" && c.0 != "category")
        .collect();
    assert_eq!(rest_new.len(), 12, "übrige 12 Werte");
    assert_eq!(
        rest_old, rest_new,
        "übrige 12 Werte und Beschreibungen unverändert"
    );
    // Jeder Wert hat außer `value` und `description` keine weiteren Felder dazubekommen.
    let keys = |v: &Value| -> Vec<Vec<String>> {
        v["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| obj(c).keys().cloned().collect())
            .collect()
    };
    assert_eq!(keys(&old), keys(&new));
    // Die geänderten Beschreibungen weichen tatsächlich von 1.0.0 ab (sonst wäre der Fix nicht angekommen).
    assert_ne!(description(&old, "homepage"), SPEC_HOMEPAGE);
    assert_ne!(description(&old, "category"), SPEC_CATEGORY);
    assert_ne!(old["instructions"].as_str(), Some(SPEC_INSTRUCTIONS));
}

// spec: AI-050 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// Die mit der App ausgelieferte (eingebettete) Systemfrage ist dieselbe Fassung 1.1.0 wie die Datei; die Änderung ist nach
// AI-031 eine Minor-Erhöhung (1.0.0 → 1.1.0), der Hinweis nennt „1.0.0 → 1.1.0“.
#[test]
fn ai050_bundled_question_is_1_1_0_and_a_minor_bump() {
    let bundled = library::bundled().expect("eingebettete Bibliothek gültig");
    let q = bundled
        .iter()
        .find(|q| q.id == "page-type")
        .expect("Systemfrage page-type eingebettet");
    assert_eq!(q.version, Version::new(1, 1, 0));
    assert_eq!(q.instructions, SPEC_INSTRUCTIONS);
    let homepage = q
        .choices
        .iter()
        .flatten()
        .find(|c| c.value == "homepage")
        .unwrap();
    assert_eq!(homepage.description, SPEC_HOMEPAGE);

    let old_text = std::fs::read_to_string(repo(
        "tests/fixtures/ai/fix111-acceptance/page-type-1.0.0.question.json",
    ))
    .unwrap();
    let old = format::parse(&old_text).expect("1.0.0 gültig");
    assert_eq!(old.version, Version::new(1, 0, 0));
    assert_eq!(
        change_kind(&old, q),
        ChangeKind::Content,
        "inhaltliche Änderung"
    );
    assert_eq!(
        next_version(&old, q),
        Version::new(1, 1, 0),
        "Minor-Erhöhung"
    );
    assert_eq!(
        update_notice(old.version, q.version).as_deref(),
        Some("Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?")
    );
}

// spec: AI-050 [M4]
// acceptance: independent
// Die im Repository eingecheckte Kopie der Version 1.0.0, gegen die der Bau vergleicht (`tests/fixtures/ai/library-1.0.0/`),
// ist tatsächlich die Fassung 1.0.0 (inhaltsgleich mit der eigenen Kopie).
#[test]
fn ai050_checked_in_copy_of_1_0_0_is_the_old_version() {
    let theirs = json_file("tests/fixtures/ai/library-1.0.0/page-type.question.json");
    assert_eq!(theirs, old());
}
