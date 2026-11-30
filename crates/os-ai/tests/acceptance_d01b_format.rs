//! Unabhängige Abnahme M4-D01b (os-ai), Teil 1: Pflichtfelder in `inputs` (08 AI-030, AI-032, Nachträge 29.11.2026,
//! Klärung K4-62) – Dateiform, Schema, Prüfung beim Speichern, Rundlauf, Versionierung (AI-031) und die Regel
//! „Pflichtfeld leer → `Skipped (empty input)`“ beim Aufbau der Eingabe.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`; der Code wurde nur gelesen, um die öffentliche Schnittstelle zu
//! finden. Fixtures: `tests/fixtures/ai/d01b-acceptance/questions/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use os_ai::decisions::format::{self, QuestionDef, Version};
use os_ai::decisions::input::{build_values, SubjectData};
use os_ai::decisions::library::{self, ChangeKind, Import, Library};
use os_ai::policy::InputField;
use os_ai::AiStatus;
use serde_json::{json, Value};

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn fixture_text(rel: &str) -> String {
    let p = repo(&format!(
        "tests/fixtures/ai/d01b-acceptance/questions/{rel}"
    ));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn fixture(rel: &str) -> Value {
    serde_json::from_str(&fixture_text(rel)).unwrap()
}

fn parse(rel: &str) -> QuestionDef {
    format::parse(&fixture_text(rel)).unwrap_or_else(|e| panic!("{rel}: {e:?}"))
}

/// Seite ohne Title, mit H1, Text und Meta Description.
fn page_without_title() -> SubjectData {
    SubjectData {
        url: "http://ai.test/no-title".into(),
        title: None,
        meta_description: Some("Zelte für zwei Personen.".into()),
        h1: vec!["Zelte für zwei Personen".into()],
        page_text: Some("Das Zelt wiegt zwei Kilogramm und ist schnell aufgebaut.".into()),
        word_count: Some(9),
        ..SubjectData::default()
    }
}

fn full_page() -> SubjectData {
    SubjectData {
        title: Some("Zelte".into()),
        ..page_without_title()
    }
}

fn values(q: &QuestionDef, data: &SubjectData) -> Result<os_ai::policy::FieldValues, AiStatus> {
    build_values(q, data, None, None, None)
}

// ---------------------------------------------------------------------------------------------------------------
// Dateiform und Prüfung

// spec: AI-030 [M4]
// acceptance: independent
// Nachtrag 29.11.2026 (K4-62): „Ein Element von `inputs` darf als Objekt `{"field": "<feld>", "required": true}`
// angegeben werden; `required` ist für jedes Feld zulässig, `max_chars` weiter nur für `page_text` …, beide zusammen
// sind erlaubt.“ Alle Fixtures unter `valid/` sind gültig, die Pflichtfelder stehen in der gelesenen Frage.
#[test]
fn required_object_form_is_accepted_for_any_field_and_with_max_chars() {
    let q = parse("valid/required-title.question.json");
    assert!(q.is_required(InputField::Title), "title ist Pflichtfeld");
    assert!(!q.is_required(InputField::H1));
    assert!(!q.is_required(InputField::PageText));

    let q = parse("valid/required-page-text-max.question.json");
    assert!(q.is_required(InputField::PageText), "required + max_chars");
    assert_eq!(q.page_text_max_chars(), Some(40));
    assert!(!q.is_required(InputField::Title));

    let q = parse("valid/required-two.question.json");
    assert!(q.is_required(InputField::Title));
    assert!(q.is_required(InputField::MetaDescription));
    assert!(!q.is_required(InputField::H1));

    // `required: false` ist ein zulässiger Wert („anderer Wert als true/false“ wäre ein Fehler) und kein Pflichtfeld.
    let q = parse("valid/required-false.question.json");
    assert!(!q.is_required(InputField::Title));

    // Jedes gewählte Feld aus AI-032 darf Pflichtfeld sein (Seitenfelder; Bildfelder gehören zu Bildfragen).
    for field in [
        "url",
        "title",
        "meta_description",
        "h1",
        "h2",
        "page_text",
        "word_count",
        "html_lang",
        "hreflang_self",
        "structured_data_types",
    ] {
        let v = json!({
            "id": "d01b-any-field",
            "version": "1.0.0",
            "name": "D01b any field",
            "type": "predicate",
            "instructions": "Acceptance question: does the statement apply?",
            "subject": "page",
            "inputs": [{ "field": field, "required": true }]
        });
        let q = format::parse_value(&v).unwrap_or_else(|e| panic!("{field}: {e:?}"));
        assert_eq!(q.inputs.len(), 1, "{field}");
        assert!(q.is_required(q.inputs[0].field), "{field} ist Pflichtfeld");
    }
}

// spec: AI-030 [M4]
// acceptance: independent
// Kriterium (K4-62): „`required` mit einem anderen Wert als `true`/`false` oder ein unbekanntes Feld im Objekt →
// Speicherfehler mit Feldangabe.“ Dazu „`max_chars` weiter nur für `page_text`“. Feldangabe: der Fehler nennt das
// betroffene Element von `inputs` (JSON-Pointer unter `/inputs`).
#[test]
fn invalid_required_values_and_unknown_keys_are_rejected_with_field() {
    for (file, index) in [
        ("invalid/required-string.question.json", 0),
        ("invalid/required-number.question.json", 1),
        ("invalid/required-null.question.json", 0),
        ("invalid/unknown-key.question.json", 0),
        ("invalid/max-chars-on-title.question.json", 0),
    ] {
        let errors = format::parse(&fixture_text(file))
            .err()
            .unwrap_or_else(|| panic!("{file}: muss abgelehnt werden"));
        assert!(!errors.is_empty(), "{file}");
        let prefix = format!("/inputs/{index}");
        assert!(
            errors
                .iter()
                .any(|e| e.field == prefix || e.field.starts_with(&format!("{prefix}/"))),
            "{file}: Feldangabe unter {prefix} erwartet, erhalten {errors:?}"
        );
    }
}

// spec: AI-030 [M4]
// acceptance: independent
// Grenzfall „Feld zweimal / als Name und als Objekt mit `required`“: Die Spec regelt doppelte Felder nicht ausdrücklich
// (Bericht, Unklarheit). Zulässig ist nur eines von beiden: (a) Abweisung beim Speichern mit Feldangabe unter `/inputs`
// oder (b) Annahme – dann gilt das Feld als Pflichtfeld (ein Element markiert es) und eine Seite ohne Title wird nicht
// gesendet. Unzulässig wäre eine Annahme, bei der die Markierung verloren geht.
#[test]
fn duplicate_field_with_required_is_rejected_or_stays_required() {
    match format::parse(&fixture_text("duplicate-required.question.json")) {
        Err(errors) => assert!(
            errors.iter().any(|e| e.field.starts_with("/inputs")),
            "Feldangabe unter /inputs: {errors:?}"
        ),
        Ok(q) => {
            assert!(q.is_required(InputField::Title), "Markierung bleibt");
            assert_eq!(
                values(&q, &page_without_title()).err(),
                Some(AiStatus::SkippedEmptyInput)
            );
        }
    }
}

// spec: AI-030 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// Rundlauf: Lesen → Schreiben → Lesen ist verlustfrei, auch für `required` (AI-031: „Export → Import einer Nutzerfrage
// ergibt eine identische Definition“). Das geschriebene Element trägt `required: true` am Objekt des Feldes.
#[test]
fn required_survives_write_and_read() {
    for file in [
        "valid/required-title.question.json",
        "valid/required-page-text-max.question.json",
        "valid/required-two.question.json",
        "valid/required-false.question.json",
        "valid/no-required.question.json",
    ] {
        let q = parse(file);
        let written = serde_json::to_value(&q).unwrap();
        let again = format::parse_value(&written).unwrap_or_else(|e| panic!("{file}: {e:?}"));
        assert_eq!(again, q, "{file}: Rundlauf über serde");
        for field in InputField::ALL {
            assert_eq!(again.is_required(field), q.is_required(field), "{file}");
        }
        let exported = library::export(&q);
        let imported = format::parse(&exported).unwrap_or_else(|e| panic!("{file}: {e:?}"));
        assert_eq!(imported, q, "{file}: Export → Import");
        // Das Geschriebene ist selbst gegen das Schema gültig.
        format::schema_errors(&written).unwrap_or_else(|e| panic!("{file}: {e:?}"));
    }

    let q = parse("valid/required-title.question.json");
    let written = serde_json::to_value(&q).unwrap();
    let title = written["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i == &&json!("title") || i["field"] == "title")
        .cloned()
        .expect("title in inputs");
    assert_eq!(title["field"], "title", "Objektform: {title}");
    assert_eq!(title["required"], true, "required am Element: {title}");
    let pt = written["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["field"] == "page_text")
        .cloned()
        .expect("page_text als Objekt");
    assert_eq!(pt["max_chars"], 3000);

    let q = parse("valid/required-page-text-max.question.json");
    let written = serde_json::to_value(&q).unwrap();
    let pt = written["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["field"] == "page_text")
        .cloned()
        .expect("page_text als Objekt");
    assert_eq!(pt["required"], true, "{pt}");
    assert_eq!(pt["max_chars"], 40, "{pt}");
}

// spec: AI-030 [M4]
// acceptance: independent
// Das JSON-Schema `resources/ai/questions/schema/question.schema.json` kennt `required` (K4-62): unabhängig vom Kern mit
// dem JSON-Schema-Validator geprüft. Gültig: `true`/`false`; ungültig: andere Werte, unbekanntes Feld im Objekt. Die
// eingebettete Schemafassung ist die Datei.
#[test]
fn question_schema_file_knows_required() {
    let path = repo("resources/ai/questions/schema/question.schema.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(format::SCHEMA_JSON, text, "eingebettetes Schema = Datei");
    let schema: Value = serde_json::from_str(&text).unwrap();
    let validator = jsonschema::validator_for(&schema).expect("Schema kompiliert");
    for file in [
        "valid/required-title.question.json",
        "valid/required-false.question.json",
        "valid/required-page-text-max.question.json",
        "valid/required-two.question.json",
    ] {
        assert!(validator.is_valid(&fixture(file)), "{file} gültig");
    }
    for file in [
        "invalid/required-string.question.json",
        "invalid/required-number.question.json",
        "invalid/required-null.question.json",
        "invalid/unknown-key.question.json",
    ] {
        assert!(!validator.is_valid(&fixture(file)), "{file} ungültig");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Versionierung (AI-031)

// spec: AI-031 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// „Hinzufügen oder Entfernen von `required` ist eine Änderung von `inputs` (AI-031, Minor-Erhöhung).“ Eine Änderung nur
// der Schwellwerte erhöht die Version nicht (Gegenprobe).
#[test]
fn adding_or_removing_required_is_a_minor_change() {
    let without = parse("valid/no-required.question.json");
    let mut v = serde_json::to_value(&without).unwrap();
    v["inputs"][0] = json!({ "field": "title", "required": true });
    let with = format::parse_value(&v).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(with.is_required(InputField::Title));

    assert_eq!(library::change_kind(&without, &with), ChangeKind::Content);
    assert_eq!(
        library::next_version(&without, &with),
        Version::new(1, 1, 0)
    );
    assert_eq!(library::change_kind(&with, &without), ChangeKind::Content);
    assert_eq!(
        library::next_version(&with, &without),
        Version::new(1, 1, 0)
    );

    // `required` an `page_text` zusätzlich zu `max_chars`.
    let mut v2 = serde_json::to_value(&without).unwrap();
    v2["inputs"][2] = json!({ "field": "page_text", "max_chars": 3000, "required": true });
    let with_pt = format::parse_value(&v2).unwrap();
    assert_eq!(
        library::change_kind(&without, &with_pt),
        ChangeKind::Content
    );

    // Gegenprobe: nur Schwellwerte.
    let mut v3 = serde_json::to_value(&without).unwrap();
    v3["thresholds"] = json!({ "true_at": 0.7 });
    let thresholds_only = format::parse_value(&v3).unwrap();
    assert_eq!(
        library::change_kind(&without, &thresholds_only),
        ChangeKind::None
    );
}

// spec: AI-031 [M4]
// acceptance: independent
// Import derselben Nutzerfrage, die sich nur durch `required` unterscheidet → „Import einer Frage mit gleicher `id`,
// aber anderer Definition fragt ‚Ersetzen / als Kopie speichern‘“; dieselbe Definition → kein Konflikt.
#[test]
fn import_with_changed_required_is_a_different_definition() {
    let without = parse("valid/no-required.question.json");
    let mut lib = Library::new(Vec::new(), vec![without.clone()]).unwrap();
    assert!(matches!(
        lib.import(&library::export(&without)).unwrap(),
        Import::Identical
    ));
    let mut v = serde_json::to_value(&without).unwrap();
    v["inputs"][0] = json!({ "field": "title", "required": true });
    assert!(
        matches!(lib.import(&v.to_string()).unwrap(), Import::Conflict { .. }),
        "andere Definition → Rückfrage"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Eingabeaufbereitung (AI-032)

// spec: AI-030 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// Kriterium (K4-62) auf Ebene der Eingabe: „Frage mit Eingaben `title` (Pflicht), `h1`, `page_text` auf einer Seite ohne
// Title mit H1 und Text → `Skipped (empty input)` …; dieselbe Frage ohne `required` → [gesendet]“. Ebenso
// `required: false` (kein Pflichtfeld). Grenzfall: Title nur aus Leerraum ist leer.
#[test]
fn required_title_empty_skips_even_if_other_fields_have_values() {
    let req = parse("valid/required-title.question.json");
    let no_req = parse("valid/no-required.question.json");
    let req_false = parse("valid/required-false.question.json");

    let page = page_without_title();
    assert_eq!(values(&req, &page).err(), Some(AiStatus::SkippedEmptyInput));
    let sent = values(&no_req, &page).expect("ohne Pflichtfeld wird gesendet");
    assert!(sent.text(InputField::H1).is_some());
    assert!(sent.text(InputField::Title).is_none());
    assert!(values(&req_false, &page).is_ok(), "required: false");

    for blank in ["", "   ", " \t\n "] {
        let page = SubjectData {
            title: Some(blank.into()),
            ..page_without_title()
        };
        assert_eq!(
            values(&req, &page).err(),
            Some(AiStatus::SkippedEmptyInput),
            "Title {blank:?}"
        );
        assert!(values(&no_req, &page).is_ok(), "Title {blank:?}");
    }

    let ok = values(&req, &full_page()).expect("Title vorhanden → gesendet");
    assert_eq!(ok.text(InputField::Title), Some("Zelte"));
}

// spec: AI-032 [M4]
// acceptance: independent
// „Ohne Pflichtfeld gilt AI-032 unverändert“: alle gewählten Felder leer → `Skipped (empty input)`; eines mit Wert →
// gesendet („bei mehreren gewählten Feldern ohne Pflichtfeld wird gesendet, solange eines einen Wert hat“).
#[test]
fn without_required_the_all_empty_rule_is_unchanged() {
    let no_req = parse("valid/no-required.question.json");
    let empty = SubjectData {
        url: "http://ai.test/nothing".into(),
        ..SubjectData::default()
    };
    assert_eq!(
        values(&no_req, &empty).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
    let only_h1 = SubjectData {
        h1: vec!["Nur H1".into()],
        ..empty.clone()
    };
    assert!(values(&no_req, &only_h1).is_ok());
    // Mit Pflichtfeld: alles leer bleibt ebenfalls übersprungen.
    let req = parse("valid/required-title.question.json");
    assert_eq!(
        values(&req, &empty).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
}

// spec: AI-030 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// Pflichtfeld `page_text` mit `max_chars` (beide zusammen erlaubt): leerer Text → übersprungen, auch wenn der Title
// einen Wert hat; vorhandener Text → gesendet und auf `max_chars` gekürzt (AI-032 unverändert).
#[test]
fn required_page_text_with_max_chars() {
    let q = parse("valid/required-page-text-max.question.json");
    for text in [None, Some(""), Some("    ")] {
        let page = SubjectData {
            url: "http://ai.test/title-only".into(),
            title: Some("Nur Titel D01b".into()),
            page_text: text.map(str::to_string),
            ..SubjectData::default()
        };
        assert_eq!(
            values(&q, &page).err(),
            Some(AiStatus::SkippedEmptyInput),
            "page_text {text:?}"
        );
    }
    let long = "Wort ".repeat(40);
    let page = SubjectData {
        url: "http://ai.test/long".into(),
        page_text: Some(long),
        ..SubjectData::default()
    };
    let v = values(&q, &page).expect("Text vorhanden → gesendet (Title kein Pflichtfeld)");
    let sent = v.text(InputField::PageText).unwrap();
    assert!(sent.chars().count() <= 40, "max_chars 40: {sent:?}");
    assert!(!sent.is_empty());
}

// spec: AI-030 [M4]
// acceptance: independent
// Mehrere Pflichtfelder: Ist eines leer, wird nichts gesendet („Ist ein Pflichtfeld … leer“).
#[test]
fn any_empty_required_field_skips() {
    let q = parse("valid/required-two.question.json");
    let both = SubjectData {
        title: Some("T".into()),
        meta_description: Some("M".into()),
        h1: vec!["H".into()],
        ..SubjectData::default()
    };
    assert!(values(&q, &both).is_ok());
    let no_meta = SubjectData {
        meta_description: None,
        ..both.clone()
    };
    assert_eq!(
        values(&q, &no_meta).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
    let no_title = SubjectData {
        title: Some(" ".into()),
        ..both
    };
    assert_eq!(
        values(&q, &no_title).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
}

// spec: AI-054 [M4]
// spec: AI-055 [M4]
// acceptance: independent
// Systemfragen (Nachträge 29.11.2026 zu AI-054/AI-055): `title-matches-content` hat Title als Pflichtfeld, `meta-
// description-matches-content` Meta Description; „Seite ohne Title → `Skipped (empty input)` … auch, wenn die Seite H1
// oder Text hat“ bzw. „Seite ohne Meta Description → `Skipped (empty input)` auch, wenn die Seite Title, H1 oder Text
// hat“. Title ist bei der Meta-Description-Frage kein Pflichtfeld.
#[test]
fn bundled_title_and_meta_description_questions_have_their_required_field() {
    let bundled = library::bundled().expect("eingebettete Bibliothek");
    let get = |id: &str| {
        bundled
            .iter()
            .find(|q| q.id == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} fehlt in bundled()"))
    };
    let title_q = get("title-matches-content");
    let meta_q = get("meta-description-matches-content");
    assert_eq!(
        title_q.version,
        Version::new(1, 0, 0),
        "Version bleibt 1.0.0"
    );
    assert_eq!(
        meta_q.version,
        Version::new(1, 0, 0),
        "Version bleibt 1.0.0"
    );

    let required = |q: &QuestionDef| -> Vec<InputField> {
        InputField::ALL
            .into_iter()
            .filter(|f| q.is_required(*f))
            .collect()
    };
    assert_eq!(required(&title_q), vec![InputField::Title]);
    assert_eq!(required(&meta_q), vec![InputField::MetaDescription]);

    // Title-Frage: Seite ohne Title mit H1 und Text.
    assert_eq!(
        values(&title_q, &page_without_title()).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
    assert!(values(&title_q, &full_page()).is_ok());

    // Meta-Description-Frage: ohne Meta Description, mit Title, H1, Text → übersprungen; ohne Title → gesendet.
    let no_meta = SubjectData {
        meta_description: None,
        ..full_page()
    };
    assert_eq!(
        values(&meta_q, &no_meta).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
    let blank_meta = SubjectData {
        meta_description: Some("   ".into()),
        ..full_page()
    };
    assert_eq!(
        values(&meta_q, &blank_meta).err(),
        Some(AiStatus::SkippedEmptyInput)
    );
    assert!(
        values(&meta_q, &page_without_title()).is_ok(),
        "Title ist bei AI-055 kein Pflichtfeld"
    );
}
