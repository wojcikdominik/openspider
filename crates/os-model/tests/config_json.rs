//! Konfigurationsprofile als JSON (OUT-288): Erkennung am Inhalt, gleiche Regeln wie bei TOML, Schreibform, Kommentare.

use std::fs;
use std::path::{Path, PathBuf};

use os_model::config::{
    has_comments, is_profile_file_name, migrate_toml, profile_file_stem, ProfileFormat,
};
use os_model::*;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/config")
}

fn load(rel: &str) -> LoadedConfig {
    CrawlConfig::load_file(&fixtures().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn warnings(l: &LoadedConfig) -> Vec<(ConfigIssueKind, String, String)> {
    let mut all: Vec<_> = l
        .warnings
        .iter()
        .map(|w| (w.kind, w.path.clone(), w.message.clone()))
        .collect();
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}

/// Alle TOML-Fixtures, rekursiv.
fn toml_fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            toml_fixtures(&path, out);
        } else if path.extension().is_some_and(|e| e == "osconfig") {
            out.push(path);
        }
    }
}

// spec: OUT-288
#[test]
fn every_fixture_has_a_json_counterpart_with_the_same_result() {
    let mut files = Vec::new();
    toml_fixtures(&fixtures(), &mut files);
    assert!(files.len() >= 15, "{files:?}");
    for toml in files {
        let json = PathBuf::from(format!("{}.json", toml.display()));
        assert!(json.is_file(), "{} fehlt", json.display());
        match (CrawlConfig::load_file(&toml), CrawlConfig::load_file(&json)) {
            (Ok(t), Ok(j)) => {
                assert_eq!(t.config, j.config, "{}", toml.display());
                assert_eq!(warnings(&t), warnings(&j), "{}", toml.display());
                assert_eq!(t.migrated_from, j.migrated_from, "{}", toml.display());
                let paths = |l: &LoadedConfig| -> Vec<String> {
                    let mut p: Vec<_> = l.validate().errors.into_iter().map(|e| e.path).collect();
                    p.sort();
                    p
                };
                assert_eq!(paths(&t), paths(&j), "{}", toml.display());
            }
            (Err(t), Err(j)) => {
                assert!(j.line.is_some() && j.column.is_some(), "{j}");
                if t.field.is_some() {
                    assert_eq!((t.field, t.message), (j.field, j.message));
                }
            }
            (t, j) => panic!("{}: TOML {t:?}, JSON {j:?}", toml.display()),
        }
    }
}

// spec: OUT-288
#[test]
fn the_written_form_is_stable_and_matches_the_golden_file() {
    let toml = fs::read_to_string(fixtures().join("default.osconfig")).unwrap();
    let golden = fs::read_to_string(fixtures().join("default.osconfig.json")).unwrap();
    let mut written = CrawlConfig::load_str(&toml)
        .unwrap()
        .config
        .to_profile_string(ProfileFormat::Json)
        .unwrap();
    // Der Erzeuger ist beim Schreiben immer die aktuelle Version.
    let current = CrawlConfig::default().generator;
    written = written.replacen(&current, "openspider 0.1.0", 1);
    assert_eq!(written, golden.replace("\r\n", "\n"));

    assert!(written.starts_with("{\n  \"$schema\": \"https://"));
    assert!(written.contains("\n  \"schema_version\": 2,\n  \"generator\": \"openspider "));
    assert!(written.ends_with("}\n") && !written.contains('\r'));
    assert!(!written.contains("null"), "null wird nie geschrieben");
    // Ganzzahlen ohne, Gleitkommazahlen mit Dezimalpunkt
    assert!(written.contains("\"threads\": 5,"));
    let mut cfg = CrawlConfig::default();
    cfg.speed.max_urls_per_sec = Some(2.0);
    let text = cfg.to_profile_string(ProfileFormat::Json).unwrap();
    assert!(text.contains("\"max_urls_per_sec\": 2.0"), "{text}");
}

// spec: OUT-288
#[test]
fn the_content_decides_about_the_format_not_the_extension() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("config_json-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let json_as_toml = dir.join("a.osconfig");
    fs::write(
        &json_as_toml,
        "\u{feff}\r\n\t {\"speed\": {\"threads\": 7}}",
    )
    .unwrap();
    let toml_as_json = dir.join("b.json");
    fs::write(&toml_as_json, "\u{feff}[speed]\nthreads = 8\n").unwrap();
    assert_eq!(
        CrawlConfig::load_file(&json_as_toml)
            .unwrap()
            .config
            .speed
            .threads,
        7
    );
    assert_eq!(
        CrawlConfig::load_file(&toml_as_json)
            .unwrap()
            .config
            .speed
            .threads,
        8
    );

    // Beim Schreiben entscheidet die Endung.
    let cfg = CrawlConfig::default();
    let (json, toml) = (dir.join("c.osconfig.json"), dir.join("c.osconfig"));
    cfg.save_file(&json).unwrap();
    cfg.save_file(&toml).unwrap();
    assert!(fs::read_to_string(&json).unwrap().starts_with('{'));
    assert_eq!(
        fs::read_to_string(&toml).unwrap(),
        cfg.to_osconfig_string().unwrap()
    );
    assert_eq!(CrawlConfig::load_file(&json).unwrap().config, cfg);
    let _ = fs::remove_dir_all(&dir);
}

// spec: OUT-288
#[test]
fn null_and_the_schema_reference_are_silent() {
    let l = load("null-values.osconfig.json");
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    let mut expected = CrawlConfig::default();
    expected.limits.max_urls = 250;
    expected.scope.exclude = vec![".*/privat/.*".into()];
    assert_eq!(l.config, expected);

    // In einer Liste gibt es kein „fehlendes Feld“; dort ist null ein Fehler.
    let err =
        CrawlConfig::load_str("{\n  \"scope\": {\n    \"include\": [null]\n  }\n}").unwrap_err();
    assert_eq!((err.line, err.column), (Some(3), Some(17)));
}

// spec: OUT-288
#[test]
fn errors_and_warnings_carry_line_column_and_field() {
    let err =
        CrawlConfig::load_file(&fixtures().join("invalid/type-error.osconfig.json")).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("limits.max_depth"));
    assert_eq!((err.line, err.column), (Some(6), Some(18)), "{err}");

    let l = load("unknown-fields.osconfig.json");
    let turbo = l.warnings.iter().find(|w| w.path == "speed.turbo").unwrap();
    assert_eq!((turbo.line, turbo.column), (Some(7), Some(5)));

    // Ohne `schema_version` gelten die Regeln der Version 1, eine neuere lädt mit Warnung.
    assert!(CrawlConfig::load_str("{}").unwrap().warnings.is_empty());
    let newer = CrawlConfig::load_str("{\"schema_version\": 99, \"zukunft\": 1}").unwrap();
    assert_eq!(newer.warnings[0].kind, ConfigIssueKind::NewerSchemaVersion);
    assert_eq!(newer.warnings[0].line, Some(1));
    assert_eq!(newer.warnings[1].path, "zukunft");
}

// spec: OUT-288
#[test]
fn invalid_json_is_rejected_with_a_position() {
    for (text, line, column) in [
        ("{", 1, 2),
        ("{\"mode\": \"spider\",}", 1, 19),
        ("{\n  mode: \"spider\"\n}", 2, 3),
        ("{\"mode\" \"spider\"}", 1, 9),
        ("{\"mode\": spider}", 1, 10),
        ("{\"mode\": 'spider'}", 1, 10),
        ("{\"mode\": \"spider\"} x", 1, 20),
        ("{\"speed\": {\"threads\": 05}}", 1, 23),
        ("{\"speed\": {\"threads\": -}}", 1, 23),
        ("{\"speed\": {\"threads\": 1.}}", 1, 23),
        ("{\"speed\": {\"threads\": 1e}}", 1, 23),
        ("{\"speed\": {\"threads\": 1-2}}", 1, 23),
        ("{\"speed\": {\"max_urls_per_sec\": 1e999}}", 1, 32),
        ("{\"speed\": {\"max_urls_per_sec\": -1e999}}", 1, 32),
        ("{\"speed\": {\"max_urls_per_sec\": NaN}}", 1, 32),
        ("{\"generator\": \"\\x\"}", 1, 15),
        ("{\"generator\": \"offen", 1, 15),
        ("{\"generator\": \"a\nb\"}", 1, 17),
        ("{\"mode\": \"spider\", \"mode\": \"list\"}", 1, 20),
        ("{\"mode\": null, \"mode\": \"list\"}", 1, 16),
        ("{\"cdns\": [\"a\" \"b\"]}", 1, 15),
        ("{\"mode\": \"spider\" // nein\n}", 1, 19),
    ] {
        let err = CrawlConfig::load_str(text).expect_err(text);
        assert_eq!(
            (err.line, err.column),
            (Some(line), Some(column)),
            "{text}: {err}"
        );
    }
    let deep = format!("{{\"x\": {}1{}}}", "[".repeat(5000), "]".repeat(5000));
    assert!(CrawlConfig::load_str(&deep).is_err());
}

// spec: OUT-288, OUT-225
#[test]
fn secrets_never_reach_a_json_profile_or_a_message() {
    let secret = "nicht-im-profil-speichern";
    let l = load("unknown-fields.osconfig.json");
    let text = l.config.to_profile_string(ProfileFormat::Json).unwrap();
    assert!(text.contains("\"secret_ref\": \"staging\""));
    assert!(!text.contains(secret) && !text.contains("password"));
    let warning = l
        .warnings
        .iter()
        .find(|w| w.path == "auth.basic[0].password")
        .unwrap();
    assert!(warning.message.contains("Passwörter gehören nicht"));
    assert!(!l.warnings.iter().any(|w| w.to_string().contains(secret)));
    // Auch ein Syntaxfehler gibt den Inhalt der Datei nicht wieder.
    let err = CrawlConfig::load_str(&format!("{{\"password\": \"{secret}\" x}}")).unwrap_err();
    assert!(!err.to_string().contains(secret), "{err}");
}

// spec: OUT-288
// spec: OUT-221
// spec: OUT-225
#[test]
fn type_errors_name_found_and_expected_type_but_never_the_value() {
    let secret = "geheim-288";
    for (json, toml, field, message) in [
        (
            format!("{{\"auth\": {{\"basic\": \"u:{secret}\"}}}}"),
            format!("[auth]\nbasic = \"u:{secret}\"\n"),
            "auth.basic",
            "Text gefunden, erwartet: Liste",
        ),
        (
            format!(
                "{{\"auth\": {{\"basic\": [{{\"prefix\": \"p\", \"username\": \"{secret}\"}}]}}}}"
            ),
            format!("[[auth.basic]]\nprefix = \"p\"\nusername = \"{secret}\"\n"),
            "auth.basic[0]",
            "Pflichtfeld fehlt: secret_ref",
        ),
        (
            format!("{{\"speed\": {{\"threads\": \"{secret}, expected {secret}\"}}}}"),
            format!("[speed]\nthreads = \"{secret}, expected {secret}\"\n"),
            "speed.threads",
            "Text gefunden, erwartet: Ganzzahl 1–200",
        ),
        (
            format!("{{\"mode\": \"{secret}\"}}"),
            format!("mode = \"{secret}\"\n"),
            "mode",
            "Text gefunden, erwartet: einer von spider, list, serp",
        ),
        (
            format!("{{\"robots\": {{\"custom_files\": {{\"example.com\": [\"{secret}\"]}}}}}}"),
            format!("[robots.custom_files]\n\"example.com\" = [\"{secret}\"]\n"),
            "robots.custom_files.example.com",
            "Liste gefunden, erwartet: Text",
        ),
    ] {
        for text in [json, toml] {
            let err = CrawlConfig::load_str(&text).expect_err(&text);
            assert_eq!(
                (err.field.as_deref(), err.message.as_str()),
                (Some(field), message),
                "{text}"
            );
            assert!(err.line.is_some() && err.column.is_some(), "{text}");
            // Der kurze Weg (eingebettete Konfiguration) meldet dasselbe, ohne Quellzeile.
            let short = CrawlConfig::from_toml_str(&text).unwrap_err().to_string();
            assert!(
                short.contains(message) && !short.contains(secret),
                "{short}"
            );
        }
    }
    for assignment in [
        format!("auth.basic={secret}"),
        format!("threads={secret}"),
        format!("mode={secret}"),
        secret.to_string(),
    ] {
        let err = CrawlConfig::default().apply_set(&assignment).unwrap_err();
        assert!(!err.to_string().contains(secret), "{err}");
    }
}

// spec: OUT-288
// spec: OUT-221
// spec: OUT-225
#[test]
fn a_mistyped_choice_is_named_only_if_it_looks_like_a_name() {
    let long = "a".repeat(25);
    for (text, quoted) in [
        ("mode = \"turbo\"".to_string(), Some("turbo")),
        ("{\"mode\": \"turbo\"}".to_string(), Some("turbo")),
        (
            "[trap_guard]\nsignals = [\"tiefe\"]".to_string(),
            Some("tiefe"),
        ),
        (
            "[speed]\nconnections_per_host = \"viele\"".to_string(),
            Some("viele"),
        ),
        // Ziffern, Bindestriche und Überlänge sehen nicht nach einem Namen aus.
        ("mode = \"hunter2\"".to_string(), None),
        ("mode = \"sk-geheim\"".to_string(), None),
        (format!("mode = \"{long}\""), None),
        // Kein Auswahlfeld, Zugangsdaten, Header.
        ("[speed]\nthreads = \"viele\"".to_string(), None),
        ("[auth]\nbasic = \"geheim\"".to_string(), None),
        ("[http]\nheaders = [\"geheim\"]".to_string(), None),
    ] {
        let message = CrawlConfig::load_str(&text).expect_err(&text).message;
        match quoted {
            Some(name) => assert!(
                message.starts_with(&format!("\"{name}\" gefunden, erwartet: ")),
                "{text}: {message}"
            ),
            None => assert!(
                message.starts_with("Text gefunden, erwartet: "),
                "{text}: {message}"
            ),
        }
    }
}

// spec: OUT-288
#[test]
fn comments_are_detected_only_outside_of_text() {
    let read = |rel: &str| fs::read_to_string(fixtures().join(rel)).unwrap();
    assert!(has_comments(&read("commented.osconfig")));
    assert!(!has_comments(&read("commented.osconfig.json")));
    assert!(!has_comments(&read("default.osconfig")));
    assert!(!has_comments(
        "generator = \"a # b\"\ncdns = ['#x']\n\"#k\" = 1\n"
    ));
    assert!(has_comments("cdns = [\n  \"a\", # hier\n]\n"));
    assert!(has_comments("generator = \"a # b\" # hier\n"));
}

// spec: OUT-288, OUT-226
#[test]
fn migrating_a_json_profile_keeps_the_format() {
    let src = fs::read_to_string(fixtures().join("v1/default.osconfig.json")).unwrap();
    let (text, report) = migrate_toml(&src).unwrap();
    assert_eq!((report.from_version, report.to_version), (1, 2));
    assert_eq!(ProfileFormat::of_text(&text), ProfileFormat::Json);
    let toml = fs::read_to_string(fixtures().join("v1/default.osconfig")).unwrap();
    let (from_toml, toml_report) = migrate_toml(&toml).unwrap();
    assert_eq!(report.added_sections, toml_report.added_sections);
    assert_eq!(
        CrawlConfig::load_str(&text).unwrap().config,
        CrawlConfig::load_str(&from_toml).unwrap().config
    );
}

// spec: OUT-288
#[test]
fn profile_names_drop_both_extensions() {
    for (file, stem, is_file) in [
        ("kunde.osconfig", Some("kunde"), true),
        ("kunde.osconfig.json", Some("kunde"), true),
        ("Kunde.2027.OSCONFIG.JSON", Some("Kunde.2027"), true),
        ("kunde.json", Some("kunde"), false),
        ("kunde", Some("kunde"), false),
        ("ä.osconfig.json", Some("ä"), true),
        (".osconfig.json", Some(".osconfig"), false),
    ] {
        let path = Path::new(file);
        assert_eq!(profile_file_stem(path), stem, "{file}");
        assert_eq!(is_profile_file_name(path), is_file, "{file}");
    }
}
