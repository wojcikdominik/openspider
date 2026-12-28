//! Unabhängige Abnahme UI-151 (Profil): `[[issues.overrides]]` in `.osconfig` – Rundreise (OUT-220), Weglassen ohne Abweichung,
//! Laden mit unbekannter Kennung, Typfehler mit Position (OUT-221), JSON-Fassung (OUT-288).
// acceptance: independent

use os_model::{CrawlConfig, IssueOverride, IssuePriority, IssueType};

const PROFILE: &str = r#"# Profil von Hand
schema_version = 2

[issues]
ignore_non_indexable = false

[[issues.overrides]]
id = "page-titles-duplicate"
enabled = false

[[issues.overrides]]
id = "images-missing-alt-text"
type = "Issue"
priority = "High"

[[issues.overrides]]
id = "from-a-newer-version"
enabled = false
"#;

fn change(
    id: &str,
    enabled: Option<bool>,
    issue_type: Option<IssueType>,
    priority: Option<IssuePriority>,
) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        enabled,
        issue_type,
        priority,
    }
}

// spec: UI-151
// spec: OUT-220
// spec: OUT-221
// acceptance: independent
#[test]
fn the_documented_form_loads_and_an_unknown_id_does_not_stop_it() {
    let loaded = CrawlConfig::load_str(PROFILE).unwrap();
    let list = &loaded.config.issues.overrides;
    assert_eq!(
        list[..2],
        [
            change("page-titles-duplicate", Some(false), None, None),
            change(
                "images-missing-alt-text",
                None,
                Some(IssueType::Issue),
                Some(IssuePriority::High)
            ),
        ]
    );
    assert!(
        !loaded.config.issues.ignore_non_indexable,
        "übrige Werte des Abschnitts"
    );
    assert!(loaded.validate().errors.is_empty());
}

// spec: UI-151
// spec: OUT-220
// spec: OUT-288
// acceptance: independent
// Schreiben, Laden und erneutes Schreiben ist byte-gleich, in TOML und JSON; geschrieben werden nur die gesetzten Werte.
#[test]
fn overrides_survive_the_round_trip_in_both_formats() {
    let mut cfg = CrawlConfig::default();
    cfg.issues.overrides = vec![
        change("page-titles-duplicate", Some(false), None, None),
        change("images-missing-title-attribute", Some(true), None, None),
        change(
            "images-missing-alt-text",
            None,
            Some(IssueType::Warning),
            None,
        ),
        change("h1-missing", None, None, Some(IssuePriority::Medium)),
    ];
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("acceptance-ui151-{}", std::process::id()));
    for name in ["a.osconfig", "a.osconfig.json"] {
        let (first, second) = (dir.join(name), dir.join(format!("b-{name}")));
        cfg.save_file(&first).unwrap();
        let loaded = CrawlConfig::load_file(&first).unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config.issues, cfg.issues, "{name}");
        loaded.config.save_file(&second).unwrap();
        assert_eq!(
            std::fs::read(&first).unwrap(),
            std::fs::read(&second).unwrap(),
            "{name}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let text = cfg.to_osconfig_string().unwrap();
    assert_eq!(text.matches("[[issues.overrides]]").count(), 4);
    let block = |id: &str| {
        let start = text.find(&format!("id = \"{id}\"")).unwrap();
        let rest = &text[start..];
        rest[..rest.find("\n[").unwrap_or(rest.len())]
            .trim()
            .to_string()
    };
    assert_eq!(
        block("h1-missing"),
        "id = \"h1-missing\"\npriority = \"Medium\""
    );
    assert_eq!(
        block("page-titles-duplicate"),
        "id = \"page-titles-duplicate\"\nenabled = false"
    );
}

// spec: UI-151
// acceptance: independent
// Kriterium 4: „Ein Profil ohne Abweichungen enthält keinen Abschnitt `issues.overrides`.“ Wer die Liste leert, erhält die Datei
// von vorher.
#[test]
fn a_profile_without_overrides_has_no_section() {
    let plain = CrawlConfig::default();
    let text = plain.to_osconfig_string().unwrap();
    assert!(!text.contains("overrides"), "{text}");
    let json = plain
        .to_profile_string(os_model::config::ProfileFormat::Json)
        .unwrap();
    assert!(!json.contains("\"overrides\""));

    let mut cfg = plain.clone();
    cfg.issues.overrides = vec![change("h1-missing", Some(false), None, None)];
    assert_ne!(cfg.to_osconfig_string().unwrap(), text);
    cfg.issues.overrides.clear();
    assert_eq!(cfg.to_osconfig_string().unwrap(), text);
}

// spec: UI-151
// spec: OUT-221
// acceptance: independent
// Andere Werte als Issue/Warning/Opportunity bzw. High/Medium/Low sind Typfehler mit Zeile und Spalte.
#[test]
fn a_wrong_type_or_priority_is_an_error_with_its_position() {
    for (key, value) in [("type", "Error"), ("priority", "Urgent"), ("type", "issue")] {
        let src = format!(
            "schema_version = 2\n\n[[issues.overrides]]\nid = \"h1-missing\"\n{key} = \"{value}\"\n"
        );
        let err = CrawlConfig::load_str(&src).unwrap_err();
        assert_eq!(err.line, Some(5), "{err}");
        assert!(err.column.is_some(), "{err}");
    }
}
