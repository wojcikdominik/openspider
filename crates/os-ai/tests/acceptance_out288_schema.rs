// acceptance: independent
//! Unabhängige Abnahme OUT-288: Jede geschriebene JSON-Datei ist gültig gegen `docs/spec/schemas/osconfig.schema.json`,
//! ebenso die JSON-Gegenstücke der Fixture-Konfigurationen. Die Datei steht in `os-ai`, weil nur diese Crate einen
//! vollständigen Schema-Prüfer (`jsonschema`) als Abhängigkeit hat.

#[path = "../../os-model/tests/acceptance_out288_support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_model::config::ProfileFormat;
use os_model::CrawlConfig;
use serde_json::Value;
use support::{schema, Gen};

fn errors(document: &Value) -> Vec<String> {
    let validator = jsonschema::validator_for(schema()).expect("Schema kompiliert");
    let mut found = Vec::new();
    if let Err(all) = validator.validate(document) {
        found.extend(all.map(|e| format!("{}: {e}", e.instance_path)));
    }
    found
}

fn written(cfg: &CrawlConfig) -> Value {
    serde_json::from_str(&cfg.to_profile_string(ProfileFormat::Json).unwrap()).unwrap()
}

// spec: OUT-288
#[test]
fn written_profiles_are_valid_against_the_published_schema() {
    assert_eq!(
        errors(&written(&CrawlConfig::default())),
        Vec::<String>::new()
    );
    let generators = std::iter::once(Gen::full()).chain((0..40).map(Gen::random));
    for (i, mut generator) in generators.enumerate() {
        let input = generator.profile();
        assert_eq!(
            errors(&input),
            Vec::<String>::new(),
            "Voraussetzung, Profil {i}"
        );
        let cfg = CrawlConfig::load_str(&input.to_string())
            .unwrap_or_else(|e| panic!("Profil {i}: {e}"))
            .config;
        assert_eq!(errors(&written(&cfg)), Vec::<String>::new(), "Profil {i}");
    }
}

// spec: OUT-288
// spec: OUT-221
#[test]
fn the_json_fixtures_are_valid_against_the_published_schema() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/config");
    let mut dirs = vec![root];
    let mut files: Vec<PathBuf> = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                // `invalid` enthält absichtlich fehlerhafte Dateien.
                if !path.ends_with("invalid") {
                    dirs.push(path);
                }
            } else if path.to_string_lossy().ends_with(".osconfig.json") {
                files.push(path);
            }
        }
    }
    assert!(files.len() > 5, "Voraussetzung: {files:?}");
    for file in files {
        // Dateien mit `null` meinen fehlende Felder; geprüft wird das Dokument ohne sie.
        let document =
            without_nulls(serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap());
        assert_eq!(
            errors(&document),
            Vec::<String>::new(),
            "{}",
            file.display()
        );
    }
}

fn without_nulls(v: Value) -> Value {
    match v {
        Value::Object(o) => o
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k, without_nulls(v)))
            .collect(),
        other => other,
    }
}
