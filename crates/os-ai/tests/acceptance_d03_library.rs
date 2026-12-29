//! Unabhängige Abnahme M4-D03 (1.1-Etappe) – mitgelieferte Fragen als Datendateien: AI-050, AI-051, AI-053, AI-054,
//! AI-055 gegen das Fragenformat (AI-030 samt Nachtrag 28.11.2026 K4-45 und N01 E17), die Bibliothek (AI-031) und das
//! Ersatzweg-Schema (AI-034).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (Abschnitt C, AI-030, AI-031, AI-034, AI-037) und
//! `docs/spec/04-custom-integrations.md` (INTEG-168, Wortliste `search-intent`). Der Code wurde nur gelesen, um die
//! öffentliche Schnittstelle aufzurufen (`os_ai::decisions::{format, library, fallback}`).
//!
//! Ort der Bibliothek: Die Spec nennt `resources/ai/questions/<id>.question.json` (08, Abschnitt C); der Plan M4 weist
//! D03 `resources/ai/questions/library/**` zu. Geprüft wird dieser Ordner (Unklarheit im Bericht).
// acceptance: independent

use std::collections::BTreeSet;
use std::path::PathBuf;

use os_ai::decisions::fallback::answer_schema;
use os_ai::decisions::format::{parse, QuestionDef, QuestionType, Subject};
use os_ai::decisions::library::load_dir;
use serde_json::{json, Value};

/// Die fünf Fragen der 1.1-Etappe (AI-050, AI-051, AI-053, AI-054, AI-055).
const IDS_1_1: [&str; 5] = [
    "page-type",
    "search-intent",
    "soft-404",
    "title-matches-content",
    "meta-description-matches-content",
];

/// AI-050: genau diese 14 Werte in dieser Reihenfolge.
const PAGE_TYPES: [&str; 14] = [
    "homepage",
    "category",
    "product",
    "article",
    "landing",
    "local",
    "contact",
    "about",
    "legal",
    "search-results",
    "account",
    "media",
    "error",
    "other",
];

/// AI-051: genau diese 5 Werte in dieser Reihenfolge.
const INTENTS: [&str; 5] = [
    "informational",
    "navigational",
    "commercial",
    "transactional",
    "unclear",
];

/// 04 INTEG-168, Vorlage `search-intent`: „Antwort genau eines der Wörter `informational`, `navigational`,
/// `commercial`, `transactional`“.
const INTEG_168_SEARCH_INTENT: [&str; 4] = [
    "informational",
    "navigational",
    "commercial",
    "transactional",
];

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn library_dir() -> PathBuf {
    repo("resources/ai/questions/library")
}

fn file_of(id: &str) -> PathBuf {
    library_dir().join(format!("{id}.question.json"))
}

fn raw(id: &str) -> Value {
    let path = file_of(id);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn def(id: &str) -> QuestionDef {
    let path = file_of(id);
    let text = std::fs::read_to_string(&path).unwrap();
    parse(&text).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()))
}

/// Eingaben der Datei als (Feld, max_chars) in Dateireihenfolge.
fn inputs(id: &str) -> Vec<(String, Option<u64>)> {
    raw(id)["inputs"]
        .as_array()
        .expect("inputs ist eine Liste")
        .iter()
        .map(|i| match i {
            Value::String(f) => (f.clone(), None),
            Value::Object(m) => (
                m["field"].as_str().expect("field").to_string(),
                m.get("max_chars").and_then(Value::as_u64),
            ),
            other => panic!("{id}: unerwartetes Eingabeelement {other}"),
        })
        .collect()
}

fn field_set(id: &str) -> BTreeSet<String> {
    inputs(id).into_iter().map(|(f, _)| f).collect()
}

fn max_chars(id: &str) -> Option<u64> {
    inputs(id)
        .into_iter()
        .find(|(f, _)| f == "page_text")
        .and_then(|(_, m)| m)
}

fn choice_values(id: &str) -> Vec<String> {
    raw(id)["choices"]
        .as_array()
        .unwrap_or_else(|| panic!("{id}: choices fehlt"))
        .iter()
        .map(|c| c["value"].as_str().unwrap().to_string())
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Englischer Text (Spec: „ihre `instructions` sind englisch“): keine deutschen Sonderzeichen, typische englische
/// Funktionswörter vorhanden, keine typischen deutschen Funktionswörter.
fn assert_english(id: &str, text: &str) {
    assert!(
        !text.chars().any(|c| "äöüÄÖÜß".contains(c)),
        "{id}: deutsche Sonderzeichen in instructions"
    );
    let words: BTreeSet<String> = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let english = ["the", "is", "if", "of", "and", "page", "or", "a"];
    let hits = english.iter().filter(|w| words.contains(**w)).count();
    assert!(
        hits >= 4,
        "{id}: instructions wirken nicht englisch: {text}"
    );
    let german = [
        "der", "die", "das", "und", "ist", "nicht", "seite", "wenn", "oder",
    ];
    let found: Vec<_> = german.iter().filter(|w| words.contains(**w)).collect();
    assert!(
        found.is_empty(),
        "{id}: deutsche Wörter {found:?} in instructions"
    );
}

/// Standard-Geltungsbereich S (08 Konventionen): interne HTML-URLs mit 200, indexierbar, ohne Segment.
fn assert_standard_scope(q: &QuestionDef) {
    let s = q.scope();
    assert_eq!(s.content_types, vec!["html".to_string()], "{}", q.id);
    assert_eq!(s.status_codes, vec![200], "{}", q.id);
    assert!(s.indexable_only, "{}: S ist nur indexierbar", q.id);
    assert_eq!(s.segment, None, "{}", q.id);
}

/// Schwellwerte: fehlen (Standards aus AI-037, K4-45) oder entsprechen den Standards.
fn assert_default_thresholds(id: &str) {
    let r = raw(id);
    let Some(t) = r.get("thresholds") else {
        return;
    };
    let defaults = json!({
        "true_at": 0.5,
        "uncertain": [0.35, 0.65],
        "low_confidence_below": 0.6,
    });
    for (k, v) in t.as_object().expect("thresholds ist ein Objekt") {
        if let Some(d) = defaults.get(k) {
            assert_eq!(
                v, d,
                "{id}: Schwellwert {k} weicht vom Standard aus AI-037 ab"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Bibliothek als Ganzes

// spec: AI-030 [M4]
// acceptance: independent
// „Jede mitgelieferte … Frage validiert gegen das Schema (CI-Test für die Bibliothek)“: alle Dateien gegen
// `resources/ai/questions/schema/question.schema.json` (JSON Schema) und die Regeln des Formats (`format::parse`).
#[test]
fn every_library_file_validates_against_the_question_schema() {
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("resources/ai/questions/schema/question.schema.json"))
            .expect("Fragenschema vorhanden"),
    )
    .unwrap();
    let validator = jsonschema::validator_for(&schema).expect("Schema kompiliert");
    let mut seen = 0;
    for e in std::fs::read_dir(library_dir()).expect("Bibliotheksordner") {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            name.ends_with(".question.json"),
            "fremde Datei in der Bibliothek: {name}"
        );
        let text = std::fs::read_to_string(&p).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let errors: Vec<String> = match validator.validate(&v) {
            Ok(()) => Vec::new(),
            Err(errs) => errs.map(|e| e.to_string()).collect(),
        };
        assert!(errors.is_empty(), "{name}: {errors:?}");
        let q = parse(&text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(
            name,
            format!("{}.question.json", q.id),
            "Dateiname = <id>.question.json"
        );
        seen += 1;
    }
    assert!(seen >= 5, "mindestens die fünf Fragen der 1.1-Etappe");
    let all = load_dir(&library_dir()).expect("Bibliothek lädt");
    assert_eq!(all.len(), seen);
}

// spec: AI-050 [M4]
// spec: AI-051 [M4]
// spec: AI-053 [M4]
// spec: AI-054 [M4]
// spec: AI-055 [M4]
// acceptance: independent
// Abschnitt C: Die Fragen der 1.1-Etappe liegen als Datei vor; `id` und `name` wie in der Spec; `name` ist unter den
// Bibliotheksfragen eindeutig (AI-030); `version` ist SemVer.
#[test]
fn the_five_questions_exist_with_spec_ids_and_names() {
    let expected = [
        ("page-type", "AI Page Type"),
        ("search-intent", "AI Search Intent"),
        ("soft-404", "AI Soft 404"),
        ("title-matches-content", "AI Title Matches Content"),
        (
            "meta-description-matches-content",
            "AI Meta Description Matches Content",
        ),
    ];
    for (id, name) in expected {
        assert!(file_of(id).is_file(), "{} fehlt", file_of(id).display());
        let q = def(id);
        assert_eq!(q.id, id);
        assert_eq!(q.name, name, "{id}: Spaltenname ergibt sich aus name");
        let v = raw(id)["version"].as_str().unwrap().to_string();
        let parts: Vec<_> = v.split('.').collect();
        assert!(
            parts.len() == 3 && parts.iter().all(|p| p.parse::<u64>().is_ok()),
            "{id}: version ist SemVer: {v}"
        );
    }
    let all = load_dir(&library_dir()).unwrap();
    let names: BTreeSet<_> = all.iter().map(|q| q.name.clone()).collect();
    assert_eq!(names.len(), all.len(), "Namen eindeutig");
    let ids: BTreeSet<_> = all.iter().map(|q| q.id.clone()).collect();
    for id in IDS_1_1 {
        assert!(ids.contains(id), "{id} in der Bibliothek");
    }
}

// spec: AI-030 [M4]
// acceptance: independent
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Die Bibliothek enthält genau eine Bildfrage, `alt-text-describes-image` (AI-056); nur sie nutzt Bildfelder, und Bild
// und Alt-Text sind Pflichtfelder (dekorative Bilder und Bilder ohne Alt-Attribut werden nicht bewertet).
#[test]
fn only_the_alt_text_question_is_an_image_question() {
    let mut images = Vec::new();
    for q in load_dir(&library_dir()).unwrap() {
        let fields: Vec<&str> = q.inputs.iter().map(|i| i.field.id()).collect();
        if q.subject == Subject::Image {
            assert_eq!(fields, ["image", "alt", "image_context"]);
            for i in &q.inputs {
                assert_eq!(q.is_required(i.field), i.field.id() != "image_context");
            }
            images.push(q.id);
            continue;
        }
        for f in ["image", "alt", "image_context"] {
            assert!(!fields.contains(&f), "{}: Bildfeld {f}", q.id);
        }
    }
    assert_eq!(images, ["alt-text-describes-image"]);
    assert!(file_of("alt-text-describes-image").exists());
}

// spec: AI-050 [M4]
// spec: AI-051 [M4]
// spec: AI-053 [M4]
// spec: AI-054 [M4]
// spec: AI-055 [M4]
// acceptance: independent
// Abschnitt C: „ihre `instructions` sind englisch und beschreiben beobachtbare Kriterien“; AI-030: 1–2.000 Zeichen.
#[test]
fn instructions_are_english_and_within_limits() {
    for id in IDS_1_1 {
        let q = def(id);
        let n = q.instructions.chars().count();
        assert!((1..=2000).contains(&n), "{id}: {n} Zeichen");
        assert_english(id, &q.instructions);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-050 Seitentyp

// spec: AI-050 [M4]
// acceptance: independent
// „Die Frage enthält genau die 14 Werte oben in dieser Reihenfolge (Schema-Test der Bibliotheksdatei).“
// Typ `choice`; jeder Wert hat eine Beschreibung.
#[test]
fn page_type_has_exactly_the_14_values_in_order() {
    let q = def("page-type");
    assert_eq!(q.kind, QuestionType::Choice);
    assert!(q.levels.is_none());
    assert_eq!(choice_values("page-type"), PAGE_TYPES.to_vec());
    for c in q.choices.as_ref().unwrap() {
        assert!(
            !c.description.trim().is_empty(),
            "{}: Beschreibung",
            c.value
        );
        assert!(
            !c.description.chars().any(|ch| "äöüÄÖÜß".contains(ch)),
            "{}: Beschreibung englisch",
            c.value
        );
    }
}

// spec: AI-050 [M4]
// acceptance: independent
// Eingaben `url`, `title`, `h1`, `h2`, `structured_data_types`, `page_text` (max. 3.000 Zeichen); Geltungsbereich
// Standard; Gegenstand Seite; Schwellwerte Standard (K4-45).
#[test]
fn page_type_inputs_scope_and_thresholds() {
    let q = def("page-type");
    assert_eq!(q.subject, Subject::Page);
    assert_eq!(
        field_set("page-type"),
        set(&[
            "url",
            "title",
            "h1",
            "h2",
            "structured_data_types",
            "page_text"
        ])
    );
    assert_eq!(inputs("page-type").len(), 6, "keine doppelten Felder");
    assert_eq!(max_chars("page-type"), Some(3000));
    assert_standard_scope(&q);
    assert_default_thresholds("page-type");
}

// ---------------------------------------------------------------------------------------------------------------
// AI-051 Suchintention

// spec: AI-051 [M4]
// acceptance: independent
// „Genau 5 Werte in obiger Reihenfolge; die ersten vier sind identisch mit der Wortliste der INTEG-168-Vorlage
// `search-intent`“. `prompt-library.json` (INTEG-168, 1.2) liegt im Baum nicht vor; verglichen wird mit der Wortliste
// aus 04 INTEG-168.
#[test]
fn search_intent_has_5_values_first_four_match_integ_168() {
    let q = def("search-intent");
    assert_eq!(q.kind, QuestionType::Choice);
    let values = choice_values("search-intent");
    assert_eq!(values, INTENTS.to_vec());
    assert_eq!(values[..4].to_vec(), INTEG_168_SEARCH_INTENT.to_vec());
    for c in q.choices.as_ref().unwrap() {
        assert!(
            !c.description.trim().is_empty(),
            "{}: Beschreibung",
            c.value
        );
    }
}

// spec: AI-051 [M4]
// acceptance: independent
// Konsistenztest gegen `prompt-library.json` (INTEG-168): läuft, sobald die Datei existiert (Paket P03, 1.2); bis dahin
// ist das Kriterium nur gegen die Spec-Wortliste prüfbar (Test oben).
#[test]
fn search_intent_matches_prompt_library_when_present() {
    let path = repo("resources/ai/prompt-library.json");
    if !path.exists() {
        return;
    }
    let lib: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let text = lib.to_string();
    for w in INTEG_168_SEARCH_INTENT {
        assert!(text.contains(w), "prompt-library.json nennt {w}");
    }
}

// spec: AI-051 [M4]
// acceptance: independent
// Eingaben `url`, `title`, `meta_description`, `h1`, `page_text` (max. 2.000 Zeichen); Geltungsbereich ohne Angabe
// in der Spec → Standard; Schwellwert `low_confidence_below` Standard 0,6 (Kriterium „Low Confidence“ bei 0,41).
#[test]
fn search_intent_inputs_scope_and_thresholds() {
    let q = def("search-intent");
    assert_eq!(q.subject, Subject::Page);
    assert_eq!(
        field_set("search-intent"),
        set(&["url", "title", "meta_description", "h1", "page_text"])
    );
    assert_eq!(inputs("search-intent").len(), 5);
    assert_eq!(max_chars("search-intent"), Some(2000));
    assert_standard_scope(&q);
    assert_default_thresholds("search-intent");
}

// ---------------------------------------------------------------------------------------------------------------
// AI-053 Soft-404

// spec: AI-053 [M4]
// acceptance: independent
// Typ `predicate` (ohne `choices`/`levels`); Eingaben `url`, `title`, `h1`, `word_count`, `page_text` (max. 3.000);
// Geltungsbereich: interne HTML-Seiten mit Status 200, auch nicht indexierbare (Abweichung vom Standard).
#[test]
fn soft_404_is_a_predicate_with_scope_including_non_indexable() {
    let q = def("soft-404");
    assert_eq!(q.kind, QuestionType::Predicate);
    assert!(q.choices.is_none() && q.levels.is_none());
    assert_eq!(q.subject, Subject::Page);
    assert_eq!(
        field_set("soft-404"),
        set(&["url", "title", "h1", "word_count", "page_text"])
    );
    assert_eq!(inputs("soft-404").len(), 5);
    assert_eq!(max_chars("soft-404"), Some(3000));
    let s = q.scope();
    assert_eq!(s.content_types, vec!["html".to_string()]);
    assert_eq!(s.status_codes, vec![200]);
    assert!(!s.indexable_only, "auch nicht indexierbare Seiten");
    assert_eq!(s.segment, None);
    assert_default_thresholds("soft-404");
}

// ---------------------------------------------------------------------------------------------------------------
// AI-054 / AI-055

// spec: AI-054 [M4]
// acceptance: independent
// Typ `predicate`; Eingaben `title`, `h1`, `page_text` (max. 3.000); Geltungsbereich Standard.
#[test]
fn title_matches_content_definition() {
    let q = def("title-matches-content");
    assert_eq!(q.kind, QuestionType::Predicate);
    assert!(q.choices.is_none() && q.levels.is_none());
    assert_eq!(q.subject, Subject::Page);
    assert_eq!(
        field_set("title-matches-content"),
        set(&["title", "h1", "page_text"])
    );
    assert_eq!(inputs("title-matches-content").len(), 3);
    assert_eq!(max_chars("title-matches-content"), Some(3000));
    assert_standard_scope(&q);
    assert_default_thresholds("title-matches-content");
}

// spec: AI-055 [M4]
// acceptance: independent
// Typ `predicate`; Eingaben `meta_description`, `title`, `h1`, `page_text` (max. 3.000); Geltungsbereich Standard.
#[test]
fn meta_description_matches_content_definition() {
    let q = def("meta-description-matches-content");
    assert_eq!(q.kind, QuestionType::Predicate);
    assert!(q.choices.is_none() && q.levels.is_none());
    assert_eq!(q.subject, Subject::Page);
    assert_eq!(
        field_set("meta-description-matches-content"),
        set(&["meta_description", "title", "h1", "page_text"])
    );
    assert_eq!(inputs("meta-description-matches-content").len(), 4);
    assert_eq!(max_chars("meta-description-matches-content"), Some(3000));
    assert_standard_scope(&q);
    assert_default_thresholds("meta-description-matches-content");
}

// ---------------------------------------------------------------------------------------------------------------
// Ersatzweg-Schema der Bibliotheksfragen (AI-034)

// spec: AI-034 [M4]
// acceptance: independent
// Für jede Bibliotheksfrage: strikt verträgliches Schema (alle Properties in `required`, `additionalProperties:
// false`), `abstain` ist Pflichtfeld; `choice` mit genau einer Pflicht-Property je `value`.
#[test]
fn fallback_schema_of_each_library_question_is_strict_with_abstain() {
    for id in IDS_1_1 {
        let q = def(id);
        let s = answer_schema(&q);
        assert_eq!(s["additionalProperties"], json!(false), "{id}");
        let required: BTreeSet<String> = s["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert!(required.contains("abstain"), "{id}: abstain ist Pflicht");
        match q.kind {
            QuestionType::Predicate => {
                assert_eq!(required, set(&["probability", "abstain"]), "{id}");
            }
            QuestionType::Choice => {
                assert_eq!(required, set(&["probabilities", "abstain"]), "{id}");
                let p = &s["properties"]["probabilities"];
                assert_eq!(p["additionalProperties"], json!(false), "{id}");
                let keys: BTreeSet<String> = p["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_string())
                    .collect();
                let values: BTreeSet<String> = choice_values(id).into_iter().collect();
                assert_eq!(keys, values, "{id}: genau eine Pflicht-Property je value");
            }
            QuestionType::Score => panic!("{id}: keine score-Frage in 1.1"),
        }
    }
}
