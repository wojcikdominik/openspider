//! Unabhängige Abnahme M4-D01b (os-ai), Teil 2: eingebettete Systembibliothek und Auflösung der aktiven Fragen (08
//! AI-031, Nachtrag 29.11.2026, K4-63), Schema der Bibliothek und strikte Fallback-Schemas (AI-030, AI-021, K4-64).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`; der Code wurde nur gelesen, um die öffentliche Schnittstelle zu
//! finden. Fixtures: `tests/fixtures/ai/d01b-acceptance/profile/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use os_ai::decisions::fallback::{answer_schema, bundle_schema};
use os_ai::decisions::format::{self, QuestionDef};
use os_ai::decisions::library;
use os_ai::run::items::resolve_active_questions;
use os_model::CrawlConfig;
use serde_json::Value;

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn profile_entry(name: &str) -> Value {
    let p = repo(&format!("tests/fixtures/ai/d01b-acceptance/profile/{name}"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn library_dir() -> PathBuf {
    repo("resources/ai/questions/library")
}

/// Dateinamen `*.question.json` unter `resources/ai/questions/library/`, sortiert.
fn library_files() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(library_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".question.json"))
        .collect();
    names.sort();
    names
}

fn library_question(id: &str) -> QuestionDef {
    let p = library_dir().join(format!("{id}.question.json"));
    format::parse(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn cfg(questions: Vec<Value>, active: &[&str]) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.ai.enabled = true;
    c.ai.questions = questions;
    c.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    c
}

fn ids(questions: &[os_ai::decisions::exec::ActiveQuestion]) -> Vec<String> {
    questions.iter().map(|q| q.def.id.clone()).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// K4-63 / K4-64: eingebettete Liste = Dateien, Schema

// spec: AI-031 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// „Die Systemfragen werden mit der App ausgeliefert (eingebettet)“ (K4-63); die eingebettete Liste entspricht den
// Dateien unter `resources/ai/questions/library/` (Pfad K4-66): gleiche Dateien, gleiche Inhalte, gleiche Fragen.
#[test]
fn bundled_library_equals_the_library_files() {
    let files = library_files();
    assert!(!files.is_empty(), "Bibliothek leer");
    let embedded: Vec<String> = library::BUNDLED
        .iter()
        .map(|(n, _)| n.to_string())
        .collect();
    let mut embedded_sorted = embedded.clone();
    embedded_sorted.sort();
    assert_eq!(
        embedded_sorted, files,
        "eingebettete Dateien = Dateien im Ordner"
    );
    for (name, text) in library::BUNDLED.iter() {
        let disk = std::fs::read_to_string(library_dir().join(name)).unwrap();
        assert_eq!(*text, disk, "{name}: eingebetteter Inhalt = Datei");
    }
    let bundled = library::bundled().expect("bundled()");
    let loaded = library::load_dir(&library_dir()).expect("load_dir(library)");
    assert_eq!(bundled, loaded, "bundled() = load_dir(library)");
    let ids: BTreeSet<&str> = bundled.iter().map(|q| q.id.as_str()).collect();
    assert_eq!(ids.len(), bundled.len(), "ids eindeutig");
    // Dateiname = <id>.question.json (Abschnitt C, Nachtrag K4-66).
    for q in &bundled {
        assert!(
            files.contains(&format!("{}.question.json", q.id)),
            "{}: Datei <id>.question.json",
            q.id
        );
    }
    // Die fünf 1.1-Fragen aus Abschnitt C.
    for id in [
        "page-type",
        "search-intent",
        "soft-404",
        "title-matches-content",
        "meta-description-matches-content",
    ] {
        assert!(ids.contains(id), "{id} eingebettet");
    }
}

// spec: AI-030 [M4]
// spec: AI-021 [M4]
// acceptance: independent
// „Jede mitgelieferte … Frage validiert gegen das Schema (CI-Test für die Bibliothek)“ (AI-030), geprüft mit dem
// Schema aus der Datei (unabhängiger Validator) für jede eingebettete Systemfrage (K4-64).
#[test]
fn every_bundled_question_is_valid_against_the_schema_file() {
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("resources/ai/questions/schema/question.schema.json"))
            .unwrap(),
    )
    .unwrap();
    let validator = jsonschema::validator_for(&schema).expect("Schema kompiliert");
    for (name, text) in library::BUNDLED.iter() {
        let v: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let errors: Vec<String> = match validator.validate(&v) {
            Ok(()) => Vec::new(),
            Err(errs) => errs.map(|e| e.to_string()).collect(),
        };
        assert!(errors.is_empty(), "{name}: {errors:?}");
        format::parse(text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
}

/// Verstöße gegen den strikten Modus (AI-021): jedes Objekt mit `properties` führt alle Properties in `required` und
/// hat `additionalProperties: false`.
fn strict_violations(schema: &Value, path: &str, out: &mut Vec<String>) {
    match schema {
        Value::Object(map) => {
            if let Some(Value::Object(props)) = map.get("properties") {
                if map.get("additionalProperties") != Some(&Value::Bool(false)) {
                    out.push(format!("{path}: additionalProperties nicht false"));
                }
                let required: BTreeSet<&str> = map
                    .get("required")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                for k in props.keys() {
                    if !required.contains(k.as_str()) {
                        out.push(format!("{path}: {k} nicht in required"));
                    }
                }
            }
            for (k, v) in map {
                strict_violations(v, &format!("{path}/{k}"), out);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                strict_violations(v, &format!("{path}/{i}"), out);
            }
        }
        _ => {}
    }
}

// spec: AI-021 [M4]
// acceptance: independent
// „Ein CI-Test prüft das für … alle automatisch erzeugten Fallback-Schemas (AI-034) der Fragenbibliothek“ – hier für
// genau die eingebetteten Systemfragen (K4-64): Einzelschema je Frage und Bündelschema aller Fragen.
#[test]
fn fallback_schemas_of_the_bundled_library_are_strict() {
    let bundled = library::bundled().unwrap();
    assert!(!bundled.is_empty());
    for q in &bundled {
        let mut v = Vec::new();
        strict_violations(&answer_schema(q), "", &mut v);
        assert!(v.is_empty(), "{}: {v:?}", q.id);
    }
    let refs: Vec<&QuestionDef> = bundled.iter().collect();
    let mut v = Vec::new();
    strict_violations(&bundle_schema(&refs), "", &mut v);
    assert!(v.is_empty(), "Bündel: {v:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// K4-63: Auflösung der aktiven Fragen

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium: „Profil nur mit `ai.active_questions = ["page-type"]` (ohne Eintrag in `ai.questions`) → … Einträge der
// Systemfrage AI-050, kein Fehler ‚Frage nicht im Profil‘.“ Auf Ebene der Auflösung: die aktive Frage ist die
// Systemfrage (Definition wie in der Bibliotheksdatei), keine Fehlermeldung, kein Hinweis.
#[test]
fn system_question_by_id_only_resolves_to_the_library_definition() {
    let r = resolve_active_questions(&cfg(Vec::new(), &["page-type"]), &[]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.shadowed.is_empty(), "{:?}", r.shadowed);
    assert_eq!(ids(&r.questions), ["page-type"]);
    assert_eq!(r.questions[0].def, library_question("page-type"));

    // Alle Systemfragen nur über ihre id, in der Reihenfolge von `ai.active_questions`.
    let order = [
        "meta-description-matches-content",
        "soft-404",
        "page-type",
        "title-matches-content",
        "search-intent",
    ];
    let r = resolve_active_questions(&cfg(Vec::new(), &order), &[]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(ids(&r.questions), order);
    for q in &r.questions {
        assert_eq!(q.def, library_question(&q.def.id), "{}", q.def.id);
    }
}

// spec: AI-031 [M4]
// acceptance: independent
// „Bei gleicher `id` gewinnt die Systemfrage: Ein Profileintrag in `ai.questions` mit der `id` einer Systemfrage wird
// nicht verwendet, und der Lauf meldet ihn als Hinweis.“ Profileintrag mit abweichender Definition (andere Version,
// andere Anweisung, andere Werte, andere Eingaben) bzw. mit ungültiger Definition: Es läuft die Systemfrage; der Eintrag
// ist als nicht verwendet gemeldet und kein Fehler.
#[test]
fn profile_entry_with_system_id_is_not_used_and_reported() {
    for entry in ["page-type-deviating.json", "page-type-invalid.json"] {
        let r = resolve_active_questions(&cfg(vec![profile_entry(entry)], &["page-type"]), &[]);
        assert_eq!(ids(&r.questions), ["page-type"], "{entry}");
        assert_eq!(
            r.questions[0].def,
            library_question("page-type"),
            "{entry}: Systemfrage läuft"
        );
        assert!(
            !r.questions[0]
                .def
                .instructions
                .contains("D01B-PROFIL-MARKER"),
            "{entry}"
        );
        assert_eq!(r.shadowed, ["page-type"], "{entry}: Hinweis");
        assert!(
            r.errors.is_empty(),
            "{entry}: kein Fehler für einen nicht verwendeten Eintrag: {:?}",
            r.errors
        );
    }
}

// spec: AI-031 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Benutzerfragen mit eigener `id` laufen unverändert (aus `ai.questions`); eine unbekannte `id` bleibt ein
// Fehlerhinweis (AI-020, Nachtrag 28.11.2026 (d)); Systemfragen daneben laufen.
#[test]
fn user_questions_run_unchanged_and_unknown_ids_stay_errors() {
    let user = profile_entry("user-question.json");
    let r = resolve_active_questions(
        &cfg(
            vec![user.clone()],
            &[
                "d01b-user-question",
                "title-matches-content",
                "d01b-unknown",
            ],
        ),
        &[],
    );
    assert_eq!(
        ids(&r.questions),
        ["d01b-user-question", "title-matches-content"]
    );
    assert_eq!(r.questions[0].def, format::parse_value(&user).unwrap());
    assert!(r.shadowed.is_empty());
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert!(r.errors[0].contains("d01b-unknown"), "{:?}", r.errors);
}

// spec: AI-031 [M4]
// acceptance: independent
// Einschränkung auf eine Systemfrage (`only`, wie `tasks` von `ai.decisionsRun`): nur diese Frage ist aktiv, auch wenn
// sie nur über die `id` im Profil steht; mit nicht verwendetem Profileintrag wird dieser gemeldet.
#[test]
fn only_restricts_to_one_system_question() {
    let c = cfg(
        vec![
            profile_entry("user-question.json"),
            profile_entry("title-matches-content-deviating.json"),
        ],
        &["page-type", "d01b-user-question", "title-matches-content"],
    );
    let r = resolve_active_questions(&c, &["title-matches-content".to_string()]);
    assert_eq!(ids(&r.questions), ["title-matches-content"]);
    assert_eq!(
        r.questions[0].def,
        library_question("title-matches-content")
    );
    assert_eq!(r.shadowed, ["title-matches-content"]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);

    let r = resolve_active_questions(&c, &["page-type".to_string()]);
    assert_eq!(ids(&r.questions), ["page-type"]);
    assert_eq!(r.questions[0].def, library_question("page-type"));
}

// spec: AI-031 [M4]
// acceptance: independent
// `ai.enabled = false`: keine aktive Frage, auch keine Systemfrage, kein Hinweis.
#[test]
fn ai_disabled_resolves_nothing() {
    let mut c = cfg(
        vec![profile_entry("page-type-deviating.json")],
        &["page-type", "soft-404"],
    );
    c.ai.enabled = false;
    let r = resolve_active_questions(&c, &[]);
    assert!(r.questions.is_empty());
    assert!(r.errors.is_empty());
    assert!(r.shadowed.is_empty());
}
