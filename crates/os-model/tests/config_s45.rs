//! Konfiguration von Musterdeckel, Fallenwächter und getrennten Grenzen (01 CRAWL-152, 153, 156, 157): Standards, Bereiche,
//! Regex, Signalnamen, `--set` und Fixtures.

use std::path::{Path, PathBuf};

use os_model::*;

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config")
        .join(rel)
}

fn load(rel: &str) -> LoadedConfig {
    CrawlConfig::load_str(&std::fs::read_to_string(fixture(rel)).unwrap()).unwrap()
}

fn set(key: &str, value: &str) -> Result<CrawlConfig, SetError> {
    let mut c = CrawlConfig::default();
    c.set_value(key, value)?;
    Ok(c)
}

/// `--set` samt anschließender Prüfung, wie die CLI es tut.
fn accepted(key: &str, value: &str) -> bool {
    set(key, value).is_ok_and(|c| c.validate().is_ok())
}

// spec: CRAWL-152, CRAWL-153, CRAWL-156, CRAWL-157
#[test]
fn everything_is_off_by_default() {
    let c = CrawlConfig::default();
    let l = &c.limits;
    assert_eq!(l.max_urls_per_pattern, 0);
    assert!(l.pattern_rules.is_empty());
    assert_eq!(l.pattern_id_min_length, 20);
    assert!(!l.pattern_exempt_sitemap_urls);
    assert_eq!(
        l.pattern_counter_names,
        [
            "page", "seite", "offset", "start", "date", "datum", "day", "month", "monat", "year",
            "jahr", "week", "woche", "calendar", "kalender"
        ]
    );
    for off in [
        l.max_external_urls,
        l.max_external_urls_per_host,
        l.external_body_kb,
        l.max_image_urls,
        l.max_css_urls,
        l.max_javascript_urls,
        l.max_media_urls,
    ] {
        assert_eq!(off, 0);
    }
    let t = &c.trap_guard;
    assert!(!t.enabled);
    assert_eq!(t.signals, TrapGuardSignal::ALL);
    assert_eq!(
        (t.evidence_pages, t.max_path_segments, t.param_sets),
        (3, 10, 10)
    );
    assert_eq!((t.param_extra_urls, t.content_min_pages), (50, 20));
    assert_eq!((t.content_share, t.level_share), (80, 80));
    assert_eq!((t.level_factor, t.level_min_urls), (8.0, 1_000));
}

// spec: CRAWL-152, CRAWL-153, CRAWL-156, CRAWL-157
#[test]
fn the_fixture_sets_every_key_and_survives_a_round_trip() {
    let loaded = load("s45-grenzen.osconfig");
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let report = loaded.validate();
    assert!(report.is_ok(), "{:?}", report.errors);

    // Jeder neue Schlüssel weicht in der Fixture vom Standard ab und ist einzeln setzbar.
    let json = |c: &CrawlConfig| serde_json::to_value(c).unwrap();
    let (new, default) = (json(&loaded.config), json(&CrawlConfig::default()));
    let keys: Vec<&String> = settable_keys()
        .iter()
        .filter(|k| {
            k.starts_with("trap_guard.")
                || k.starts_with("limits.pattern_")
                || [
                    "limits.max_urls_per_pattern",
                    "limits.max_external_urls",
                    "limits.max_external_urls_per_host",
                    "limits.external_body_kb",
                    "limits.max_image_urls",
                    "limits.max_css_urls",
                    "limits.max_javascript_urls",
                    "limits.max_media_urls",
                ]
                .contains(&k.as_str())
        })
        .collect();
    assert_eq!(keys.len(), 11 + 4 + 8, "{keys:?}");
    for key in keys {
        let ptr = format!("/{}", key.replace('.', "/"));
        assert_ne!(new.pointer(&ptr), default.pointer(&ptr), "{key}");
    }

    let text = loaded.config.to_osconfig_string().unwrap();
    let again = CrawlConfig::load_str(&text).unwrap();
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    assert_eq!(json(&again.config), new);
}

// spec: CRAWL-152, CRAWL-153, OUT-186
#[test]
fn the_invalid_fixture_names_each_field() {
    let report = load("invalid/s45-grenzen.osconfig").validate();
    let mut paths: Vec<&str> = report.errors.iter().map(|e| e.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "limits.pattern_id_min_length",
            "limits.pattern_rules[1]",
            "trap_guard.content_share",
            "trap_guard.evidence_pages",
            "trap_guard.level_factor",
        ]
    );
    assert!(report.errors.iter().all(|e| e.line.is_some()));
}

// spec: CRAWL-152, CRAWL-153, OUT-186
#[test]
fn values_at_the_bounds_are_accepted_and_beyond_rejected() {
    for (key, min, max) in [
        ("limits.pattern_id_min_length", 8, Some(64)),
        ("trap_guard.evidence_pages", 0, Some(1_000)),
        ("trap_guard.max_path_segments", 2, Some(100)),
        ("trap_guard.param_sets", 2, Some(1_000)),
        ("trap_guard.param_extra_urls", 0, Some(100_000)),
        ("trap_guard.content_min_pages", 2, Some(100_000)),
        ("trap_guard.content_share", 1, Some(100)),
        ("trap_guard.level_min_urls", 1, None),
        ("trap_guard.level_share", 1, Some(100)),
        ("limits.max_urls_per_pattern", 0, None),
        ("limits.max_external_urls", 0, None),
        ("limits.max_external_urls_per_host", 0, None),
        ("limits.external_body_kb", 0, None),
        ("limits.max_image_urls", 0, None),
        ("limits.max_css_urls", 0, None),
        ("limits.max_javascript_urls", 0, None),
        ("limits.max_media_urls", 0, None),
    ] {
        assert!(accepted(key, &min.to_string()), "{key} = {min}");
        assert!(!accepted(key, &(min - 1).to_string()), "{key} = {min} - 1");
        let (section, name) = key.split_once('.').unwrap();
        let from_file = |value: i64| {
            CrawlConfig::load_str(&format!("[{section}]\n{name} = {value}\n"))
                .is_ok_and(|l| l.validate().is_ok())
        };
        assert!(from_file(min));
        assert!(!from_file(min - 1), "{key} aus der Datei");
        match max {
            Some(max) => {
                assert!(accepted(key, &max.to_string()) && from_file(max), "{key}");
                assert!(!accepted(key, &(max + 1).to_string()), "{key} = {max} + 1");
                assert!(!from_file(max + 1), "{key} aus der Datei");
            }
            None => assert!(accepted(key, "4000000000"), "{key} ohne Obergrenze"),
        }
    }
    assert!(accepted("trap_guard.level_factor", "1.01"));
    for bad in ["1", "0", "-3", "nan", "viel"] {
        assert!(!accepted("trap_guard.level_factor", bad), "{bad}");
    }
    assert_eq!(
        set("trap_guard.level_factor", "1").unwrap_err().to_string(),
        "ungültiger Wert für trap_guard.level_factor: Dezimalzahl > 1 erwartet"
    );
}

// spec: CRAWL-152, OUT-186
#[test]
fn pattern_rules_must_be_valid_regular_expressions() {
    assert!(accepted(
        "limits.pattern_rules",
        r#"["https?://site\\.test/filter/.*"]"#
    ));
    let c = set("limits.pattern_rules", "/(offen").unwrap();
    let report = c.validate();
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].path, "limits.pattern_rules[0]");
    assert!(report.errors[0].message.contains("regulärer Ausdruck"));
}

// spec: CRAWL-153, OUT-186
#[test]
fn only_the_five_signal_names_are_accepted() {
    let c = set("trap_guard.signals", r#"["level", "repeat"]"#).unwrap();
    assert_eq!(
        c.trap_guard.signals,
        [TrapGuardSignal::Level, TrapGuardSignal::Repeat]
    );
    assert!(set("trap_guard.signals", "[]")
        .unwrap()
        .trap_guard
        .signals
        .is_empty());
    // `cap` ist das Signal des Musterdeckels und lässt sich hier nicht einschalten.
    for bad in ["cap", "[\"repeat\", \"tiefe\"]", "Repeat"] {
        assert_eq!(
            set("trap_guard.signals", bad).unwrap_err().to_string(),
            "ungültiger Wert für trap_guard.signals: Liste aus repeat, depth, params, content, level erwartet"
        );
    }
    let err = CrawlConfig::load_str("[trap_guard]\nsignals = [\"repeat\", \"tiefe\"]\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("tiefe") && err.contains("Zeile 2"), "{err}");
}

// spec: CRAWL-153
#[test]
fn every_configurable_signal_is_an_evidence_signal_and_only_level_does_not_brake() {
    for s in TrapGuardSignal::ALL {
        assert_eq!(TrapSignal::from(*s).as_str(), s.as_str());
    }
    let not_braking: Vec<_> = TrapSignal::ALL.iter().filter(|s| !s.braked()).collect();
    assert_eq!(not_braking, [&TrapSignal::Level]);
}

// spec: CRAWL-157
#[test]
fn resource_kinds_follow_the_spider_switches() {
    use LinkType as L;
    for (link, kind) in [
        (L::Image, Some(ResourceKind::Images)),
        (L::Css, Some(ResourceKind::Css)),
        // Schriften kommen als `Other` und gehören zum Schalter CSS.
        (L::Other, Some(ResourceKind::Css)),
        (L::JavaScript, Some(ResourceKind::JavaScript)),
        (L::Media, Some(ResourceKind::Media)),
        (L::Iframe, None),
        (L::Hyperlink, None),
        (L::HttpRedirect, None),
    ] {
        assert_eq!(ResourceKind::of_link(link), kind, "{link}");
    }
}
