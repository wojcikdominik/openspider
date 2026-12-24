//! Vorbereitete Schlüssel von M4-R0a (docs/plan/M4.md 4.7.1): Standards, Bereiche, Rundweg und Sichtbarkeit.

use std::path::Path;

use os_model::config::{is_prepared_key, offered_keys, PREPARED_KEYS};
use os_model::*;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

fn accepted(key: &str, value: &str) -> bool {
    let mut c = CrawlConfig::default();
    c.set_value(key, value).is_ok() && c.validate().is_ok()
}

fn prepared() -> Vec<&'static String> {
    settable_keys()
        .iter()
        .filter(|k| is_prepared_key(k))
        .collect()
}

// spec: TECH-320, TECH-323, AI-026, D4S-003, D4S-007, D4S-008, D4S-010, D4S-015, D4S-016, D4S-017, D4S-022, D4S-023
// spec: D4S-024, D4S-025, D4S-030, D4S-031, D4S-032, D4S-033, D4S-041, D4S-043, D4S-044, D4S-045, D4S-047, D4S-048
// spec: D4S-050, D4S-051, D4S-052, D4S-053, D4S-054
#[test]
fn a_profile_without_the_new_keys_gets_the_planned_defaults_and_keeps_its_values() {
    let old = CrawlConfig::load_str(&fixture("v1.1/default.osconfig")).unwrap();
    let c = serde_json::to_value(&old.config).unwrap();
    assert_eq!(c["extraction"]["social"], true);
    assert_eq!(c["extraction"]["social_images"], true);
    assert_eq!(
        c["social"],
        json!({"image_min_px": 200, "image_recommended_width": 1200, "image_recommended_height": 630,
               "image_max_bytes": 5_242_880})
    );
    assert_eq!(c["ai"]["images"], json!({"include_external": false}));
    assert_eq!(c["link_metrics"], json!({"primary_provider": null}));
    let scope = json!({"include_non_indexable": false, "include_non_200": false, "segment": null, "max_urls": 10_000});
    assert_eq!(
        c["dataforseo"],
        json!({
            "sandbox": false,
            "market": {"location_code": null, "language_code": null},
            "send": {"query_strings": "skip", "allowed_params": [], "allow_operators": false},
            "tasks": {"max_wait_minutes": 60},
            "cache": {"labs_max_age_days": 30, "backlinks_max_age_days": 7, "serp_max_age_days": 1,
                      "llm_max_age_days": 30, "reuse_from": "previous"},
            "labs": {"enabled": false, "scope": scope, "strategy": "auto", "domain_max_keywords": 100_000,
                     "limit": 100, "max_position": null, "min_search_volume": null, "ignore_synonyms": false,
                     "ai_overview_references": false, "lost_keywords": false, "clickstream": false,
                     "bulk_prefilter": true, "relevant_pages": false, "relevant_pages_max": 1_000,
                     "crawl_new_urls": false},
            "backlinks": {"enabled": false, "scope": scope, "levels": ["url"], "rank_scale": "one_hundred",
                          "exclude_internal": true, "include_indirect": true, "new_lost": false,
                          "new_lost_days": 30, "lost_min": 5, "lost_more_than_gained": true},
            "serp": {"enabled": false, "scope": scope, "device": "desktop", "depth": 20,
                     "async_ai_overview": true, "mode": "auto", "location_override": null, "coordinate": null,
                     "os": null, "se_domain": null, "keywords_per_page": 1, "ai_mode": false},
            "llm": {"enabled": false, "scope": scope, "domain_metrics": true, "sources_only": false,
                    "page_mentions": false, "max_pages": 1_000, "co_cited_pages": false,
                    "keyword_analysis": false, "keyword_source": "labs", "top_n": 20,
                    "results_per_keyword": 10, "competitors": [], "topic": null, "history": false},
        })
    );
    // Laden und Speichern ändert die vorhandenen Werte nicht.
    let saved: toml::Table = old.config.to_osconfig_string().unwrap().parse().unwrap();
    let before: toml::Table = fixture("v1.1/default.osconfig").parse().unwrap();
    fn same(before: &toml::Table, after: &toml::Table, path: &str) {
        for (key, value) in before {
            let path = format!("{path}.{key}");
            if path == ".generator" {
                continue;
            }
            match (value, &after[key]) {
                (toml::Value::Table(b), toml::Value::Table(a)) => same(b, a, &path),
                (b, a) => assert_eq!(a, b, "{path}"),
            }
        }
    }
    same(&before, &saved, "");
}

// spec: OUT-186, OUT-221
#[test]
fn the_fixture_sets_every_prepared_key_and_survives_a_round_trip() {
    let loaded = CrawlConfig::load_str(&fixture("r0a-werte.osconfig")).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let report = loaded.validate();
    assert!(report.is_ok(), "{:?}", report.errors);
    let new = serde_json::to_value(&loaded.config).unwrap();
    let default = serde_json::to_value(CrawlConfig::default()).unwrap();
    for key in prepared() {
        let ptr = format!("/{}", key.replace('.', "/"));
        assert_ne!(new.pointer(&ptr), default.pointer(&ptr), "{key}");
    }
    let again = CrawlConfig::load_str(&loaded.config.to_osconfig_string().unwrap()).unwrap();
    assert_eq!(again.config, loaded.config);
}

// spec: OUT-186, D4S-041, D4S-032, D4S-051, D4S-053
#[test]
fn the_invalid_fixture_names_each_field_with_its_line() {
    let report = CrawlConfig::load_str(&fixture("invalid/r0a-bereiche.osconfig"))
        .unwrap()
        .validate();
    let mut paths: Vec<&str> = report.errors.iter().map(|e| e.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "dataforseo.backlinks.new_lost_days",
            "dataforseo.cache.reuse_from",
            "dataforseo.labs.limit",
            "dataforseo.llm.competitors[1]",
            "dataforseo.llm.max_pages",
            "dataforseo.market.language_code",
            "dataforseo.serp.coordinate",
            "dataforseo.serp.depth",
            "dataforseo.serp.keywords_per_page",
            "dataforseo.serp.os",
            "dataforseo.tasks.max_wait_minutes",
            "social.image_min_px",
        ]
    );
    assert!(report.errors.iter().all(|e| e.line.is_some()));
}

// spec: OUT-186, D4S-008, D4S-022, D4S-032, D4S-041, D4S-047, D4S-051, D4S-052
#[test]
fn values_at_the_bounds_are_accepted_and_beyond_rejected() {
    for (key, min, max) in [
        ("dataforseo.tasks.max_wait_minutes", 5, 1_440),
        ("dataforseo.labs.limit", 1, 1_000),
        ("dataforseo.backlinks.new_lost_days", 7, 365),
        ("dataforseo.serp.keywords_per_page", 1, 20),
        ("dataforseo.llm.max_pages", 100, 10_000),
        ("dataforseo.llm.top_n", 1, 500),
        ("dataforseo.llm.results_per_keyword", 1, 100),
    ] {
        for (value, ok) in [(min - 1, false), (min, true), (max, true), (max + 1, false)] {
            assert_eq!(accepted(key, &value.to_string()), ok, "{key} = {value}");
        }
    }
    for (value, ok) in [
        ("10", true),
        ("200", true),
        ("0", false),
        ("15", false),
        ("210", false),
    ] {
        assert_eq!(
            accepted("dataforseo.serp.depth", value),
            ok,
            "depth {value}"
        );
    }
    assert!(accepted(
        "dataforseo.cache.reuse_from",
        "0199aaaa-0000-7000-8000-000000000001"
    ));
    for bad in ["100,13.4,10", "52.5,13.4", "52.5,13.4,0", "52.5,13.4,nan"] {
        assert!(!accepted("dataforseo.serp.coordinate", bad), "{bad}");
    }
    let nine: Vec<String> = (1..=9).map(|i| format!("c{i}.test")).collect();
    let ten: Vec<String> = (1..=10).map(|i| format!("c{i}.test")).collect();
    let list = |v: &[String]| serde_json::to_string(v).unwrap();
    assert!(accepted("dataforseo.llm.competitors", &list(&nine)));
    assert!(!accepted("dataforseo.llm.competitors", &list(&ten)));
}

// spec: UI-004 [M4], OUT-186
#[test]
fn prepared_keys_are_in_no_list_suggestion_or_section() {
    let keys = prepared();
    assert!(keys.len() > 60, "{}", keys.len());
    for section in PREPARED_KEYS {
        assert!(
            keys.iter()
                .any(|k| k.as_str() == *section || k.starts_with(&format!("{section}."))),
            "{section} ohne Schlüssel"
        );
    }
    assert!(offered_keys().all(|k| !is_prepared_key(k)));
    assert_eq!(offered_keys().count() + keys.len(), settable_keys().len());
    assert!(!is_prepared_key("social_other"));
    // AI-026 ist seit 1.2 gebaut: Hilfe und Vorschläge nennen die Option.
    assert!(offered_keys().any(|k| k == "ai.images.include_external"));
    assert_eq!(
        suggest_key("ai.images.include_externl").as_deref(),
        Some("ai.images.include_external")
    );
    // Ein Tippfehler verrät keinen vorbereiteten Schlüssel, ein übergeordneter Abschnitt auch nicht.
    for typo in [
        "dataforseo.sandbx",
        "extraction.socia",
        "social.image_min_pxx",
    ] {
        let suggestion = suggest_key(typo);
        assert!(
            suggestion.as_deref().is_none_or(|k| !is_prepared_key(k)),
            "{typo}: {suggestion:?}"
        );
    }
    let mut c = CrawlConfig::default();
    let Err(SetError::Section { children, .. }) = c.set_value("extraction", "x") else {
        panic!("Abschnitt erwartet");
    };
    assert!(children.contains(&"extraction.page_titles".to_string()));
    assert!(children.iter().all(|k| !is_prepared_key(k)), "{children:?}");
    assert_ne!(json_schema()["properties"]["dataforseo"], Value::Null);
}
