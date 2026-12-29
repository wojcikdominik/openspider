// acceptance: independent
//! Unabhängige Abnahme OUT-288 „Konfigurationsprofile auch als JSON“: Laden und Schreiben im Kern.
//!
//! Erwartungen allein aus 06 OUT-220, OUT-221, OUT-225, OUT-226, OUT-288 und dem JSON-Schema, dazu die Festlegung vom
//! 29.12.2026: `null` als Feldwert heißt „fehlt“, `null` in einer Liste ist ein Fehler.

#[path = "acceptance_out288_support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_model::config::CONFIG_SCHEMA_VERSION;
use os_model::config::{ConfigIssueKind, ConfigLoadError, LoadedConfig, ProfileFormat};
use os_model::CrawlConfig;
use proptest::prelude::*;
use serde_json::{json, Value};
use support::{schema, Gen, TEXTS};

fn load(text: &str) -> LoadedConfig {
    CrawlConfig::load_str(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

fn refuse(text: &str) -> ConfigLoadError {
    match CrawlConfig::load_str(text) {
        Err(e) => e,
        Ok(l) => panic!("geladen statt abgelehnt ({:?}):\n{text}", l.warnings),
    }
}

fn write(cfg: &CrawlConfig, format: ProfileFormat) -> String {
    cfg.to_profile_string(format).unwrap()
}

fn paths(l: &LoadedConfig) -> Vec<String> {
    let mut all: Vec<String> = l.warnings.iter().map(|w| w.path.clone()).collect();
    all.sort();
    all
}

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Rundreise in beide Richtungen; gibt die geschriebene JSON-Datei zurück.
fn assert_round_trip(cfg: &CrawlConfig) -> String {
    let toml = write(cfg, ProfileFormat::Toml);
    let json = write(cfg, ProfileFormat::Json);
    let (from_toml, from_json) = (load(&toml), load(&json));
    assert_eq!(from_toml.config, *cfg, "TOML verliert etwas:\n{toml}");
    assert_eq!(from_json.config, *cfg, "JSON verliert etwas:\n{json}");
    assert!(from_json.warnings.is_empty(), "{:?}", from_json.warnings);
    assert_eq!(write(&from_json.config, ProfileFormat::Toml), toml);
    assert_eq!(write(&from_toml.config, ProfileFormat::Json), json);
    json
}

// ---------------------------------------------------------------------------------------------------------
// Rundreise

/// Jeder Wert aus `input` steht in `output` am selben Ort.
fn assert_contained(input: &Value, output: &Value, at: &str) {
    match (input, output) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in a {
                let at = format!("{at}/{k}");
                assert_contained(v, b.get(k).unwrap_or_else(|| panic!("{at} fehlt")), &at);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                assert_contained(x, y, &format!("{at}/{i}"));
            }
        }
        _ => assert_eq!(input, output, "{at}"),
    }
}

// Jedes Feld des Schemas trägt einen Wert, der vom Standard abweicht: So fällt jedes verlorene Feld auf.
// spec: OUT-288
// spec: OUT-220
#[test]
fn every_field_of_the_schema_survives_both_formats() {
    let input = Gen::full().profile();
    let loaded = load(&serde_json::to_string_pretty(&input).unwrap());
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let json = assert_round_trip(&loaded.config);
    assert_contained(&input, &serde_json::from_str(&json).unwrap(), "");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    // spec: OUT-288
    // spec: OUT-220
    #[test]
    fn random_profiles_make_the_round_trip_byte_identically(seed in any::<u64>()) {
        let input = Gen::random(seed).profile();
        // Kompakt und eingerückt ergeben dieselbe Konfiguration.
        let loaded = load(&serde_json::to_string(&input).unwrap());
        let pretty = load(&serde_json::to_string_pretty(&input).unwrap());
        prop_assert_eq!(&loaded.config, &pretty.config);
        assert_round_trip(&loaded.config);
    }

    // Beliebiger Text darf abgelehnt werden, aber nie abstürzen.
    // spec: OUT-288
    #[test]
    fn mutilated_files_never_panic(seed in any::<u64>(), cut in any::<prop::sample::Index>(), other in any::<char>()) {
        let text = serde_json::to_string(&Gen::random(seed).profile()).unwrap();
        let chars: Vec<char> = text.chars().collect();
        let i = cut.index(chars.len());
        let head: String = chars[..i].iter().collect();
        let tail: String = chars[i + 1..].iter().collect();
        let _ = CrawlConfig::load_str(&head);
        let _ = CrawlConfig::load_str(&format!("{head}{tail}"));
        let _ = CrawlConfig::load_str(&format!("{head}{other}{tail}"));
    }
}

// spec: OUT-288
#[test]
fn awkward_texts_and_numbers_come_back_exactly() {
    let mut cfg = CrawlConfig {
        cdns: TEXTS.iter().map(|t| (*t).to_string()).collect(),
        ..CrawlConfig::default()
    };
    for t in TEXTS {
        cfg.robots.custom_files.insert(t.to_string(), t.to_string());
    }
    // Über 2^53 hinaus: ein Umweg über Gleitkomma fiele auf.
    cfg.limits.max_urls = 9_007_199_254_740_993;
    for speed in [f64::MIN_POSITIVE, 1e-9, 0.1 + 0.2, 1.0, 1e21, f64::MAX] {
        cfg.speed.max_urls_per_sec = Some(speed);
        assert_round_trip(&cfg);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Geschriebene Form

fn has_null(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(a) => a.iter().any(has_null),
        Value::Object(o) => o.values().any(has_null),
        _ => false,
    }
}

// spec: OUT-288
// spec: OUT-221
#[test]
fn written_json_follows_the_agreed_form() {
    let mut full = load(&serde_json::to_string(&Gen::full().profile()).unwrap()).config;
    full.cdns = vec!["zeile1\r\nzeile2".into()];
    for cfg in [CrawlConfig::default(), full] {
        let text = write(&cfg, ProfileFormat::Json);
        assert!(
            text.starts_with("{\n  \""),
            "ohne BOM, zwei Leerzeichen: {text:.40}"
        );
        assert!(!text.contains('\r'), "nur LF");
        assert!(!text.contains('\t'), "keine Tabulatoren");
        let mut before = 0;
        for line in text.lines() {
            let depth = line.len() - line.trim_start_matches(' ').len();
            assert!(
                depth % 2 == 0 && depth <= before + 2,
                "Einrückung: {line:?}"
            );
            before = depth;
        }
        let value: Value = serde_json::from_str(&text).unwrap();
        assert!(!has_null(&value), "null geschrieben");
        assert!(value["$schema"].is_string(), "$schema fehlt");
        assert_eq!(value["schema_version"], json!(CONFIG_SCHEMA_VERSION));
        assert_eq!(value["generator"], json!(CrawlConfig::default().generator));
    }
}

// spec: OUT-288
#[test]
fn whole_numbers_have_no_decimal_point_and_fractions_always_do() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_urls = 9_007_199_254_740_993;
    cfg.speed.max_urls_per_sec = Some(5.0);
    let value_of = |cfg: &CrawlConfig, key: &str| -> String {
        let text = write(cfg, ProfileFormat::Json);
        let needle = format!("\"{key}\": ");
        let line = text.lines().find(|l| l.trim_start().starts_with(&needle));
        let line = line.unwrap_or_else(|| panic!("{key} fehlt")).trim();
        line[needle.len()..].trim_end_matches(',').to_string()
    };
    assert_eq!(value_of(&cfg, "max_urls"), "9007199254740993");
    assert_eq!(value_of(&cfg, "max_urls_per_sec"), "5.0");
    for speed in [1e-9, 1e21, 1e300] {
        cfg.speed.max_urls_per_sec = Some(speed);
        let written = value_of(&cfg, "max_urls_per_sec");
        assert!(written.contains('.'), "{speed:?} geschrieben als {written}");
    }
}

// „Stabil sortiert“: Die Reihenfolge der Eingabe spielt keine Rolle.
// spec: OUT-288
// spec: OUT-221
#[test]
fn the_order_of_the_input_does_not_matter() {
    let forward = r#"{"speed":{"threads":7,"auto":true},"limits":{"max_urls":9,"max_depth":2},"mode":"list"}"#;
    let backward = r#"{"mode":"list","limits":{"max_depth":2,"max_urls":9},"speed":{"auto":true,"threads":7}}"#;
    let toml = "mode = \"list\"\n[limits]\nmax_depth = 2\nmax_urls = 9\n[speed]\nauto = true\nthreads = 7\n";
    let expected = write(&load(forward).config, ProfileFormat::Json);
    for other in [backward, toml] {
        assert_eq!(write(&load(other).config, ProfileFormat::Json), expected);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Erkennung am Inhalt

// spec: OUT-288
#[test]
fn the_content_decides_about_the_format_not_the_extension() {
    let toml = read(&repo("tests/fixtures/acceptance-out288/profil.osconfig"));
    let json = read(&repo(
        "tests/fixtures/acceptance-out288/profil.osconfig.json",
    ));
    let expected = load(&toml).config;
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("acceptance-out288-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in [
        ("a.osconfig", json.clone()),
        ("b.osconfig.json", toml.clone()),
        ("c.json", toml.clone()),
        ("d", json.clone()),
        ("e.osconfig", format!("\u{feff}{json}")),
        ("f.osconfig", format!("\u{feff} \r\n\t\n {json}")),
        ("g.osconfig", json.replace('\n', "\r\n")),
        ("h.json", format!("\u{feff}{toml}")),
        ("i.json", format!("\n  # {{ kein JSON\n{toml}")),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let loaded = CrawlConfig::load_file(&path).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(loaded.config, expected, "{name}");
        assert!(loaded.warnings.is_empty(), "{name}: {:?}", loaded.warnings);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// spec: OUT-288
#[test]
fn every_fixture_configuration_exists_as_json_with_the_same_result() {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, out);
            } else if path.extension().is_some_and(|e| e == "osconfig") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    collect(&repo("tests/fixtures/config"), &mut files);
    assert!(files.len() > 10, "Voraussetzung: {files:?}");
    for toml in files {
        let twin = PathBuf::from(format!("{}.json", toml.display()));
        let text = read(&twin);
        assert!(text.trim_start().starts_with('{'), "{}", twin.display());
        match (CrawlConfig::load_file(&toml), CrawlConfig::load_file(&twin)) {
            (Ok(a), Ok(b)) => {
                assert_eq!(a.config, b.config, "{}", twin.display());
                assert_eq!(paths(&a), paths(&b), "{}", twin.display());
                let errors = |l: &LoadedConfig| -> Vec<String> {
                    l.validate().errors.iter().map(|e| e.path.clone()).collect()
                };
                assert_eq!(errors(&a), errors(&b), "{}", twin.display());
            }
            (Err(a), Err(b)) => assert_eq!(a.field, b.field, "{}", twin.display()),
            (a, b) => panic!("{}: {:?} gegen {:?}", twin.display(), a.err(), b.err()),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Fehlende Felder, `null`, `$schema`

// spec: OUT-288
// spec: OUT-221
#[test]
fn missing_fields_and_a_missing_version_mean_defaults_without_warning() {
    for text in [
        "{}",
        " { } ",
        r#"{"speed":{}}"#,
        r#"{"schema_version":null}"#,
        r#"{"$schema":"https://example.com/x.json"}"#,
        r#"{"$schema":null}"#,
    ] {
        let l = load(text);
        assert_eq!(l.config, load("").config, "{text}");
        assert!(l.warnings.is_empty(), "{text}: {:?}", l.warnings);
    }
}

/// Alle Pfade von Abschnitten und Feldern des Schemas (ohne Listeninhalte).
fn field_paths(node: &Value, prefix: &[String], out: &mut Vec<Vec<String>>) {
    let mut s = node;
    while let Some(target) = s.get("$ref").and_then(Value::as_str) {
        s = schema().pointer(target.trim_start_matches('#')).unwrap();
    }
    for (key, child) in s
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let mut path = prefix.to_vec();
        path.push(key.clone());
        out.push(path.clone());
        field_paths(child, &path, out);
    }
}

// spec: OUT-288
#[test]
fn null_means_missing_for_every_field_and_section() {
    let mut fields = Vec::new();
    field_paths(schema(), &[], &mut fields);
    assert!(fields.len() > 300, "Voraussetzung: {}", fields.len());
    let expected = load("").config;
    for path in fields {
        let value = path
            .iter()
            .rev()
            .fold(Value::Null, |inner, key| json!({ key.as_str(): inner }));
        let l = load(&value.to_string());
        assert_eq!(l.config, expected, "{path:?}");
        assert!(l.warnings.is_empty(), "{path:?}: {:?}", l.warnings);
    }
}

// spec: OUT-288
#[test]
fn null_inside_list_entries_means_missing_too() {
    let with = r#"{"http":{"headers":[{"name":"X","value":"1","host":null}]},"robots":{"custom_files":{"a.example.com":null}}}"#;
    let without = r#"{"http":{"headers":[{"name":"X","value":"1"}]},"robots":{"custom_files":{}}}"#;
    assert_eq!(load(with).config, load(without).config);
    // Fehlt dadurch ein Pflichtfeld, gilt dieselbe Regel wie bei TOML: Datei wird nicht geladen.
    refuse(
        r#"{"auth":{"basic":[{"prefix":"https://example.com/","username":"u","secret_ref":null}]}}"#,
    );
}

// spec: OUT-288
#[test]
fn null_as_a_list_item_is_an_error_with_its_place() {
    for text in [
        "{\n  \"scope\": {\n    \"include\": [\"a\",\n      null]\n  }\n}",
        "{\n  \"http\": {\n    \"headers\": [\n      null]\n  }\n}",
        "{\n  \"ai\": {\n    \"questions\": [{\"id\": [1,\n      null]}]\n  }\n}",
    ] {
        let e = refuse(text);
        assert_eq!((e.line, e.column), (Some(4), Some(7)), "{e}\n{text}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Unbekannte Felder und Versionen

// spec: OUT-288
// spec: OUT-221
#[test]
fn unknown_fields_are_reported_with_path_and_place_like_in_toml() {
    let toml = load("[speed]\nthreads = 3\nturbo = true\n\n[neu]\nx = 1\n\n[[auth.basic]]\nprefix = \"p\"\nusername = \"u\"\nsecret_ref = \"s\"\nalt = 1\n");
    let json = load("{\n  \"speed\": {\n    \"threads\": 3,\n    \"turbo\": true\n  },\n  \"neu\": {\"x\": 1},\n  \"auth\": {\"basic\": [{\"prefix\": \"p\", \"username\": \"u\", \"secret_ref\": \"s\",\n    \"alt\": 1}]}\n}");
    assert_eq!(json.config, toml.config);
    assert_eq!(json.config.speed.threads, 3);
    assert_eq!(paths(&json), paths(&toml));
    let line = |path: &str| {
        let w = json.warnings.iter().find(|w| w.path == path);
        w.and_then(|w| w.line)
    };
    assert_eq!(line("speed.turbo"), Some(4), "{:?}", json.warnings);
    assert_eq!(line("neu"), Some(6), "{:?}", json.warnings);
    // Unbekanntes wird nicht mitgeschrieben.
    for format in [ProfileFormat::Json, ProfileFormat::Toml] {
        assert!(!write(&json.config, format).contains("turbo"));
    }
}

// spec: OUT-288
// spec: OUT-226
#[test]
fn a_newer_version_loads_with_a_warning_and_an_older_one_without() {
    let next = CONFIG_SCHEMA_VERSION + 1;
    let l = load(&format!(
        r#"{{"schema_version":{next},"speed":{{"threads":9,"warp":[{{"a":1}}]}}}}"#
    ));
    assert_eq!(l.config.speed.threads, 9);
    let newer = |l: &LoadedConfig| {
        l.warnings
            .iter()
            .filter(|w| matches!(w.kind, ConfigIssueKind::NewerSchemaVersion))
            .count()
    };
    assert_eq!(newer(&l), 1, "{:?}", l.warnings);
    assert_eq!(paths(&l), ["schema_version", "speed.warp"]);
    let written: Value = serde_json::from_str(&write(&l.config, ProfileFormat::Json)).unwrap();
    assert_eq!(written["schema_version"], json!(CONFIG_SCHEMA_VERSION));

    let old = load(r#"{"schema_version":1,"speed":{"threads":9}}"#);
    let old_toml = load("schema_version = 1\n[speed]\nthreads = 9\n");
    assert_eq!(old.config, old_toml.config);
    assert_eq!(old.migrated_from, old_toml.migrated_from);
    assert!(old.warnings.is_empty(), "{:?}", old.warnings);
}

// ---------------------------------------------------------------------------------------------------------
// Fehler

/// Zeile und Spalte (1-basiert, in Zeichen) der ersten Stelle von `needle`.
fn place(text: &str, needle: &str) -> (u32, u32) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let head = &text[..text.find(needle).unwrap()];
    let line = head.matches('\n').count() + 1;
    let column = head.rsplit('\n').next().unwrap().chars().count() + 1;
    (line.try_into().unwrap(), column.try_into().unwrap())
}

// spec: OUT-288
// spec: OUT-221
#[test]
fn type_errors_name_field_line_and_column() {
    let nice = "{\n  \"schema_version\": 2,\n  \"limits\": {\n    \"max_depth\": \"abc\"\n  }\n}";
    for text in [
        nice.to_string(),
        nice.replace('\n', "\r\n"),
        format!("\u{feff}{nice}"),
        r#"{"limits":{"max_depth":"abc"}}"#.to_string(),
        format!("\u{feff}{}", r#"{"limits":{"max_depth":"abc"}}"#),
    ] {
        let e = refuse(&text);
        assert_eq!(e.field.as_deref(), Some("limits.max_depth"), "{e}");
        let got = (e.line.unwrap(), e.column.unwrap());
        let allowed = [place(&text, "\"max_depth\""), place(&text, "\"abc\"")];
        assert!(allowed.contains(&got), "{got:?} statt {allowed:?}: {e}");
        let shown = e.to_string();
        assert!(
            shown.contains(&format!("Zeile {}, Spalte {}", got.0, got.1)),
            "{shown}"
        );
    }
}

// spec: OUT-288
// spec: OUT-221
#[test]
fn both_formats_reject_the_same_values_at_the_same_field() {
    for (toml, json) in [
        ("[speed]\nthreads = -1", r#"{"speed":{"threads":-1}}"#),
        ("[speed]\nthreads = 2.5", r#"{"speed":{"threads":2.5}}"#),
        ("[speed]\nthreads = 5.0", r#"{"speed":{"threads":5.0}}"#),
        ("[speed]\nthreads = true", r#"{"speed":{"threads":true}}"#),
        (
            "[speed]\nthreads = 99999999999",
            r#"{"speed":{"threads":99999999999}}"#,
        ),
        ("mode = \"turbo\"", r#"{"mode":"turbo"}"#),
        ("[scope]\ninclude = \"x\"", r#"{"scope":{"include":"x"}}"#),
        ("[scope]\ninclude = [1]", r#"{"scope":{"include":[1]}}"#),
        ("speed = 5", r#"{"speed":5}"#),
        (
            "[[http.headers]]\nname = 1",
            r#"{"http":{"headers":[{"name":1}]}}"#,
        ),
        ("schema_version = \"2\"", r#"{"schema_version":"2"}"#),
        ("schema_version = -1", r#"{"schema_version":-1}"#),
    ] {
        let (a, b) = (refuse(toml), refuse(json));
        assert_eq!(a.field, b.field, "{json}: {a} / {b}");
        assert!(b.line.is_some() && b.column.is_some(), "{json}: {b}");
    }
    // Eine ganze Zahl in einem Gleitkommafeld gilt in beiden Formaten gleich.
    let toml = CrawlConfig::load_str("[speed]\nmax_urls_per_sec = 5").map(|l| l.config);
    let json = CrawlConfig::load_str(r#"{"speed":{"max_urls_per_sec":5}}"#).map(|l| l.config);
    assert_eq!(toml.is_ok(), json.is_ok());
    assert_eq!(toml.ok(), json.ok());
}

// Fachlich ungültige Werte (Prüfung nach dem Laden) nennen ihre Stelle in der JSON-Datei.
// spec: OUT-288
// spec: OUT-186
#[test]
fn validation_errors_point_into_the_json_file() {
    let text = "{\n  \"speed\": {\n    \"threads\": 0\n  },\n  \"scope\": {\n    \"exclude\": [\"(offen\"]\n  }\n}";
    let report = load(text).validate();
    let line = |prefix: &str| {
        let e = report.errors.iter().find(|e| e.path.starts_with(prefix));
        e.unwrap_or_else(|| panic!("{prefix}: {:?}", report.errors))
            .line
    };
    assert_eq!(line("speed.threads"), Some(3));
    assert_eq!(line("scope.exclude"), Some(6));
}

// Klarstellung vom 28.12.2026: Ein doppelter Schlüssel im selben Objekt ist ein Fehler mit Zeile und Spalte.
// spec: OUT-288
#[test]
fn duplicate_keys_are_refused_with_line_and_column() {
    let deep = format!(
        "{{\"ai\":{{\"questions\":[{}{{\n\"x\":1,\n\"x\":1}}{}]}}}}",
        "{\"a\":[".repeat(20),
        "]}".repeat(20)
    );
    for (text, line) in [
        // verschiedene Werte, gleicher Wert, `null`
        ("{\"speed\":{\n\"threads\":5,\n\"threads\":6}}", 3),
        ("{\"speed\":{\n\"threads\":5,\n\"threads\":5}}", 3),
        ("{\"speed\":{\n\"threads\":5,\n\"threads\":null}}", 3),
        ("{\"speed\":{\n\"threads\":null,\n\"threads\":5}}", 3),
        // ganze Abschnitte, auch mit einem anderen Feld dazwischen
        (
            "{\n\"speed\":{\"threads\":5},\n\"mode\":\"spider\",\n\"speed\":{\"threads\":5}}",
            4,
        ),
        ("{\n\"schema_version\":2,\n\"schema_version\":2}", 3),
        ("{\n\"$schema\":\"a\",\n\"$schema\":\"a\"}", 3),
        // derselbe Schlüssel in anderer Schreibweise
        ("{\"speed\":{\n\"threads\":5,\n\"\\u0074hreads\":5}}", 3),
        // in Listeneinträgen, freien Dokumenten und unbekannten Feldern
        (
            "{\"http\":{\"headers\":[{\n\"name\":\"a\",\n\"name\":\"a\"}]}}",
            3,
        ),
        (
            "{\"ai\":{\"questions\":[{\"a\":{\n\"x\":1,\n\"x\":1}}]}}",
            3,
        ),
        ("{\"neu\":{\"a\":[{\n\"x\":1,\n\"x\":1}]}}", 3),
        (deep.as_str(), 3),
    ] {
        let e = refuse(text);
        assert_eq!(e.line, Some(line), "{text}: {e}");
        let column = e.column.unwrap_or_else(|| panic!("{text}: {e}"));
        assert!(column >= 1, "{text}: {e}");
        let shown = e.to_string();
        assert!(
            shown.contains(&format!("Zeile {line}, Spalte {column}")),
            "{shown}"
        );
    }
}

// Nur dasselbe Objekt zählt.
// spec: OUT-288
#[test]
fn the_same_key_in_different_objects_is_no_duplicate() {
    let l = load(r#"{"ai":{"questions":[{"x":{"x":1}},{"x":{"x":1}}]}}"#);
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    assert_eq!(
        l.config.ai.questions,
        [json!({"x":{"x":1}}), json!({"x":{"x":1}})]
    );
}

// Klarstellung vom 28.12.2026: Datumswerte aus TOML stehen in JSON als Text.
// spec: OUT-288
#[test]
fn toml_dates_in_free_documents_become_text_in_json() {
    let toml = "[[ai.questions]]\nid = \"q\"\nzeitpunkt = 2026-12-28T10:15:00Z\nversatz = 2026-12-28T10:15:00+01:00\nlokal = 2026-12-28T10:15:00\ntag = 2026-12-28\nuhrzeit = 10:15:00\nliste = [2026-12-28, 2026-12-29]\n[ai.questions.tief.innen]\ntag = 2026-12-30\n";
    let expected = json!({
        "id": "q",
        "zeitpunkt": "2026-12-28T10:15:00Z",
        "versatz": "2026-12-28T10:15:00+01:00",
        "lokal": "2026-12-28T10:15:00",
        "tag": "2026-12-28",
        "uhrzeit": "10:15:00",
        "liste": ["2026-12-28", "2026-12-29"],
        "tief": {"innen": {"tag": "2026-12-30"}},
    });
    let loaded = load(toml);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let written = write(&loaded.config, ProfileFormat::Json);
    let value: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(value["ai"]["questions"], json!([expected]));
    // Ab hier bleibt der Text Text, und die Rundreise ist wieder byte-identisch.
    assert_eq!(assert_round_trip(&load(&written).config), written);
}

// spec: OUT-288
#[test]
fn broken_json_is_refused_with_line_and_column() {
    for text in [
        "{",
        "{\"speed\"",
        "{\"speed\":",
        "{\"speed\":{\"threads\":5}",
        "{\"speed\":{\"threads\":5}}}",
        "{\"speed\":{\"threads\":5}} rest",
        "{\"speed\":{\"threads\":5}}\n{}",
        "{\"speed\":{\"threads\":5,}}",
        "{\"speed\":{\"threads\":05}}",
        "{\"speed\":{\"threads\":+5}}",
        "{\"speed\":{\"threads\":NaN}}",
        "{\"limits\":{\"max_urls\":184467440737095516160000}}",
        "{'speed':{}}",
        "{speed:{}}",
        "{// Kommentar\n}",
        "{\"generator\":\"\\ud800\"}",
        "{\"generator\":\"\\x\"}",
        "{\"generator\":\"a\nb\"}",
        "{\"generator\":\"offen}",
    ] {
        let e = refuse(text);
        assert!(e.line.is_some() && e.column.is_some(), "{text:?}: {e}");
    }
    let e = refuse("{\n  \"speed\": {\n    \"threads\": 5,\n  }\n}");
    assert!(matches!(e.line, Some(3 | 4)), "{e}");
}

// spec: OUT-288
#[test]
fn deep_nesting_is_answered_not_crashed() {
    const DEEP: usize = 200_000;
    for (open, close) in [("[", "]"), ("{\"a\":", "}")] {
        for closed in [true, false] {
            for head in [
                "{\"neu\":",
                "{\"ai\":{\"questions\":[",
                "{\"speed\":{\"threads\":",
            ] {
                let mut text = format!("{head}{}", open.repeat(DEEP));
                if closed {
                    text.push('1');
                    text.push_str(&close.repeat(DEEP));
                    text.push_str(match head {
                        "{\"neu\":" => "}",
                        "{\"ai\":{\"questions\":[" => "]}}",
                        _ => "}}",
                    });
                }
                let result = CrawlConfig::load_str(&text);
                if !closed || head.contains("threads") {
                    assert!(result.is_err(), "{head} {open}");
                }
            }
        }
    }
    // Eine gewöhnliche Tiefe in den freien Dokumenten bleibt erhalten.
    let mut inner = json!("unten");
    for i in 0..20 {
        inner = if i % 2 == 0 {
            json!({ "t": inner })
        } else {
            json!([inner])
        };
    }
    let text = json!({ "ai": { "questions": [{ "id": "q", "tief": inner }] } }).to_string();
    let mut cfg = load(&text).config;
    cfg.schema_version = CONFIG_SCHEMA_VERSION;
    assert_round_trip(&cfg);
}

// ---------------------------------------------------------------------------------------------------------
// Geheimnisse

const SECRET: &str = "sk-geheim-288-acc";

// spec: OUT-288
// spec: OUT-225
#[test]
fn secrets_in_unknown_fields_are_neither_kept_nor_shown() {
    let json = format!(
        r#"{{"auth":{{"password":"{SECRET}","basic":[{{"prefix":"https://example.com/","username":"u","secret_ref":"s","password":"{SECRET}"}}]}},"api":{{"psi":{{"api_key":"{SECRET}"}}}},"token":"{SECRET}"}}"#
    );
    let toml = format!(
        "token = \"{SECRET}\"\n[auth]\npassword = \"{SECRET}\"\n[[auth.basic]]\nprefix = \"https://example.com/\"\nusername = \"u\"\nsecret_ref = \"s\"\npassword = \"{SECRET}\"\n[api.psi]\napi_key = \"{SECRET}\"\n"
    );
    for text in [json, toml] {
        let l = load(&text);
        assert!(l.warnings.len() >= 4, "{:?}", l.warnings);
        assert!(!format!("{:?}", l.warnings).contains(SECRET));
        for format in [ProfileFormat::Json, ProfileFormat::Toml] {
            assert!(!write(&l.config, format).contains(SECRET), "{format:?}");
        }
    }
}

// spec: OUT-288
// spec: OUT-225
#[test]
fn error_messages_do_not_repeat_a_misplaced_secret() {
    for text in [
        format!(r#"{{"auth":{{"basic":"u:{SECRET}"}}}}"#),
        format!(r#"{{"api":{{"psi":"{SECRET}"}}}}"#),
        format!(r#"{{"api":{{"psi":{{"enabled":"{SECRET}"}}}}}}"#),
        format!(r#"{{"auth":{{"basic":["{SECRET}"]}}}}"#),
        format!(r#"{{"mode":"{SECRET}"}}"#),
        format!(r#"{{"token":"{SECRET}",}}"#),
        format!(r#"{{"token":"{SECRET}" "x":1}}"#),
        format!("{{\"token\":\"{SECRET}\n\"}}"),
        format!("[api]\npsi = \"{SECRET}\"\n"),
        format!("token = \"{SECRET}\" x\n"),
    ] {
        let e = refuse(&text);
        assert!(!format!("{e} {e:?}").contains(SECRET), "{e}");
    }
}
