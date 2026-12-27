//! Unabhängige Abnahme M4-D03b – die mitgelieferten Fragen AI-052 (Inhaltsqualität), AI-057 (Seitensprache, zwei
//! Vorlagen) und AI-058 (YMYL) als Daten: genau die Werte, Schwellen, Eingaben und Namen aus `docs/spec/08-ai.md`
//! (Abschnitt C, AI-030, AI-031, AI-037).
// acceptance: independent

use std::collections::BTreeSet;

use os_ai::decisions::format::{self, ParamValue, ParamValues, QuestionDef, QuestionType, Subject};
use os_ai::decisions::library;
use serde_json::{json, Value};

const QUALITY: &str = "content-quality";
const YMYL: &str = "ymyl";
const HTML_LANG: &str = "language-matches-html-lang";
const HREFLANG: &str = "language-matches-hreflang";
const ALL: [&str; 4] = [QUALITY, HTML_LANG, HREFLANG, YMYL];

/// Dateiinhalt unter `resources/ai/questions/library/<id>.question.json` (Abschnitt C, Nachtrag K4-66).
fn raw(id: &str) -> Value {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in ["resources", "ai", "questions", "library"] {
        p.push(part);
    }
    p.push(format!("{id}.question.json"));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap()
}

/// Die mit der App ausgelieferte (eingebettete) Frage.
fn def(id: &str) -> QuestionDef {
    library::bundled()
        .expect("eingebettete Bibliothek lädt")
        .into_iter()
        .find(|q| q.id == id)
        .unwrap_or_else(|| panic!("{id} ist nicht in der ausgelieferten Bibliothek"))
}

/// Eingaben als Menge (Feld, Höchstlänge); doppelte Felder fallen über die Anzahl auf.
fn assert_inputs(id: &str, want: &[(&str, Option<u64>)]) {
    let list: Vec<(String, Option<u64>)> = raw(id)["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| match i {
            Value::String(f) => (f.clone(), None),
            o => (
                o["field"].as_str().unwrap().to_string(),
                o["max_chars"].as_u64(),
            ),
        })
        .collect();
    assert_eq!(list.len(), want.len(), "{id}: {list:?}");
    let have: BTreeSet<_> = list.into_iter().collect();
    let want: BTreeSet<_> = want.iter().map(|(f, n)| (f.to_string(), *n)).collect();
    assert_eq!(have, want, "{id}");
}

// spec: AI-031 [M4]
// spec: AI-052 [M4]
// spec: AI-057 [M4]
// spec: AI-058 [M4]
// acceptance: independent
// Die vier Fragen sind mit der App ausgeliefert, tragen `id` und `name` der Spec und gleichen der Datei der Bibliothek.
#[test]
fn the_four_questions_are_bundled_with_the_names_of_the_spec() {
    for (id, name) in [
        (QUALITY, "AI Content Quality"),
        (HTML_LANG, "AI Language Matches html lang"),
        (HREFLANG, "AI Language Matches hreflang"),
        (YMYL, "AI YMYL"),
    ] {
        let q = def(id);
        assert_eq!(q.name, name, "{id}");
        assert_eq!(q.subject, Subject::Page, "{id}");
        let from_file = format::parse_value(&raw(id)).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert_eq!(from_file, q, "{id}: Datei und eingebettete Fassung");
    }
}

// spec: AI-030 [M4]
// acceptance: independent
// Abschnitt C: `instructions` und Beschreibungen englisch, 1–2.000 Zeichen; Geltungsbereich ohne Angabe in der Spec →
// Standard S (interne HTML-Seiten, 200, indexierbar, kein Segment; Konventionen, K4-45).
#[test]
fn texts_are_english_and_the_scope_is_the_standard_scope() {
    for id in ALL {
        let q = def(id);
        assert!((1..=2000).contains(&q.instructions.chars().count()), "{id}");
        let mut texts = vec![q.instructions.clone()];
        for l in q.levels.iter().flatten() {
            assert!(!l.description.trim().is_empty(), "{id}: {}", l.label);
            texts.push(l.description.clone());
        }
        for t in texts {
            let words: BTreeSet<String> = t
                .split(|c: char| !c.is_alphabetic())
                .map(str::to_lowercase)
                .collect();
            for w in ["der", "die", "das", "und", "ist", "nicht", "oder", "wenn"] {
                assert!(!words.contains(w), "{id}: deutsches Wort {w} in {t}");
            }
            assert!(
                !t.chars().any(|c| "äöüÄÖÜß".contains(c)),
                "{id}: Umlaut in {t}"
            );
        }
        let s = q.scope();
        assert_eq!(s.content_types, vec!["html".to_string()], "{id}");
        assert_eq!(s.status_codes, vec![200], "{id}");
        assert!(s.indexable_only, "{id}");
        assert_eq!(s.segment, None, "{id}");
    }
}

// spec: AI-052 [M4]
// acceptance: independent
// „Genau 5 Levels in obiger Reihenfolge, Index 0–4.“ Eingaben, 8.000 Zeichen, `below` 1,5.
#[test]
fn content_quality_has_five_levels_its_inputs_and_the_limit_1_5() {
    let q = def(QUALITY);
    assert_eq!(q.kind, QuestionType::Score);
    assert!(q.choices.is_none());
    let labels: Vec<&str> = q
        .levels
        .as_ref()
        .expect("levels")
        .iter()
        .map(|l| l.label.as_str())
        .collect();
    assert_eq!(
        labels,
        ["unhelpful", "thin", "adequate", "good", "excellent"]
    );
    assert_inputs(
        QUALITY,
        &[
            ("url", None),
            ("title", None),
            ("h1", None),
            ("h2", None),
            ("word_count", None),
            ("page_text", Some(8000)),
        ],
    );
    assert_eq!(raw(QUALITY)["thresholds"]["below"], json!(1.5));
}

// spec: AI-058 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// Eingaben und 3.000 Zeichen; `true_at` und Band, falls angegeben, sind die Standardwerte aus AI-037.
#[test]
fn ymyl_is_a_predicate_with_its_inputs() {
    let q = def(YMYL);
    assert_eq!(q.kind, QuestionType::Predicate);
    assert!(q.choices.is_none() && q.levels.is_none());
    assert!(!q.is_template());
    assert_inputs(
        YMYL,
        &[
            ("url", None),
            ("title", None),
            ("h1", None),
            ("page_text", Some(3000)),
        ],
    );
    assert_default_thresholds(YMYL);
}

fn assert_default_thresholds(id: &str) {
    let r = raw(id);
    for (key, want) in [("true_at", json!(0.5)), ("uncertain", json!([0.35, 0.65]))] {
        if let Some(have) = r["thresholds"].get(key) {
            assert_eq!(have, &want, "{id}: {key}");
        }
    }
}

// spec: AI-057 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// Parametrisierte Systemfragen mit genau dem Parameter `code` (Quelle `html_lang` bzw. `hreflang_self`); Platzhalter in den
// `instructions`; Eingaben `title`, `page_text` (2.000 Zeichen), die deklarierte Sprache nur als Parameter.
#[test]
fn the_language_questions_are_templates_with_the_parameter_code() {
    for (id, source) in [(HTML_LANG, "html_lang"), (HREFLANG, "hreflang_self")] {
        let q = def(id);
        assert_eq!(q.kind, QuestionType::Predicate, "{id}");
        assert!(q.is_template(), "{id}");
        assert_eq!(
            raw(id)["params"],
            json!([{ "name": "code", "type": "string", "source": source }]),
            "{id}"
        );
        assert!(q.instructions.contains("{{code}}"), "{id}");
        assert_inputs(id, &[("title", None), ("page_text", Some(2000))]);
        assert_default_thresholds(id);
    }
}

// spec: AI-057 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// „Nach dem Einsetzen der Parameter ist jede Instanz eine gültige Frage“: der Code steht im Text, kein Platzhalter bleibt,
// `id`, `name` und Version sind die der Vorlage.
#[test]
fn an_instance_is_a_valid_question_naming_the_code() {
    for id in [HTML_LANG, HREFLANG] {
        let template = def(id);
        for code in ["de", "en", "fr", "gsw"] {
            let values =
                ParamValues::from([("code".to_string(), ParamValue::String(code.to_string()))]);
            let q = format::instantiate(&template, &values)
                .unwrap_or_else(|e| panic!("{id} {code}: {e:?}"));
            assert!(!q.instructions.contains("{{"), "{}", q.instructions);
            let named = q
                .instructions
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|w| w == code);
            assert!(named, "{code}: {}", q.instructions);
            assert_eq!(
                (&q.id, &q.name, &q.version),
                (&template.id, &template.name, &template.version)
            );
        }
    }
}
