//! Angepasste Issues (UI-151): Regeln der einzigen Quelle [`Issues`] ohne Crawl-Datei, auf festen Zählern.
use std::path::Path;

use os_analyze::issues::{
    catalog, issues_from_counts, normalize_overrides, override_warnings, IssueRow, IssueShow,
    Issues, UNKNOWN_ISSUE,
};
use os_analyze::views::FilterCount;
use os_model::{
    ConfigIssueKind, CrawlConfig, FilterState, IssueOverride, IssuePriority, IssueType,
    LoadedConfig,
};
const DUPLICATE: &str = "page-titles-duplicate";
const ALT_TEXT: &str = "images-missing-alt-text";
const OFF_BY_DEFAULT: &str = "images-missing-title-attribute";

fn profile(name: &str) -> LoadedConfig {
    CrawlConfig::load_file(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/ui/fx-ui-basic")
            .join(name),
    )
    .unwrap()
}

fn change(id: &str) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        ..IssueOverride::default()
    }
}

fn with(overrides: Vec<IssueOverride>) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.issues.overrides = overrides;
    cfg
}

fn count(id: &str, count: Option<u64>, state: FilterState) -> FilterCount {
    let entry = catalog().iter().find(|e| e.id == id).unwrap();
    FilterCount {
        tab: entry.tab.clone(),
        filter: entry.filter.clone(),
        label: entry.filter.clone(),
        count,
        pct: count.map(|n| n as f64),
        state,
        version: 1,
    }
}

fn counts() -> Vec<FilterCount> {
    vec![
        count("page-titles-missing", Some(1), FilterState::Ready),
        count(DUPLICATE, Some(4), FilterState::Ready),
        count("page-titles-multiple", Some(0), FilterState::Ready),
        count(ALT_TEXT, Some(9), FilterState::Ready),
        count(OFF_BY_DEFAULT, Some(7), FilterState::Ready),
        count(
            "images-background-images",
            None,
            FilterState::NeedsConfig("images.parse_inline_css_backgrounds".into()),
        ),
    ]
}

fn ids(rows: &[IssueRow]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

// spec: UI-151
#[test]
fn without_overrides_every_row_equals_the_catalog() {
    let cfg = profile("issues-default.osconfig").config;
    let issues = Issues::new(&cfg);
    assert!(!issues.has_overrides());
    assert_eq!(
        issues.from_counts(&counts()),
        issues_from_counts(&counts()),
        "ohne Einträge gilt der Katalog"
    );
    assert_eq!(
        ids(&issues.from_counts(&counts())),
        ["page-titles-missing", ALT_TEXT, DUPLICATE]
    );
    assert!(issues.iter().zip(issues.standard()).all(|(a, b)| a == b));
}

// spec: UI-151
#[test]
fn a_disabled_issue_moves_to_the_disabled_view_with_the_same_count() {
    let cfg = profile("issues-custom.osconfig").config;
    let issues = Issues::new(&cfg);
    let found = issues.from_counts(&counts());
    // Neue Priorität: Fehler/Hoch, darin mehr URLs zuerst.
    assert_eq!(ids(&found), [ALT_TEXT, "page-titles-missing"]);
    assert_eq!(found[0].priority, IssuePriority::High);
    let disabled = issues.rows(&counts(), IssueShow::Disabled);
    assert_eq!(ids(&disabled), [DUPLICATE, OFF_BY_DEFAULT]);
    assert_eq!(disabled[0].count, 4);
    // Filterkennzeichen fehlen; die Bedingung „hat Issue“ eines Segments findet den Eintrag weiter.
    assert!(issues.entry_for("Page Titles", "Duplicate").is_none());
    assert!(issues.by_id(DUPLICATE).is_some());
    assert!(issues.is_customised(ALT_TEXT) && !issues.is_customised(DUPLICATE));
    assert!(issues.has_overrides());
    assert!(issues.enabled().all(|e| e.id != DUPLICATE));
}

// spec: UI-151
#[test]
fn all_lists_zero_url_issues_but_none_with_a_missing_prerequisite() {
    let all = Issues::new(&CrawlConfig::default()).rows(&counts(), IssueShow::All);
    let ids = ids(&all);
    assert!(ids.contains(&"page-titles-multiple"));
    assert!(ids.contains(&OFF_BY_DEFAULT));
    assert!(!ids.contains(&"images-background-images"));
    assert_eq!(all.len(), 5);
}

// spec: UI-151, ONPAGE-182
#[test]
fn an_entry_off_by_default_appears_once_enabled() {
    let standard = Issues::new(&CrawlConfig::default());
    assert!(!ids(&standard.from_counts(&counts())).contains(&OFF_BY_DEFAULT));
    let cfg = with(vec![IssueOverride {
        enabled: Some(true),
        ..change(OFF_BY_DEFAULT)
    }]);
    let issues = Issues::new(&cfg);
    assert!(ids(&issues.from_counts(&counts())).contains(&OFF_BY_DEFAULT));
    assert!(issues.is_customised(OFF_BY_DEFAULT));
    assert!(issues.rows(&counts(), IssueShow::Disabled).is_empty());
}

// spec: UI-151, OUT-221
#[test]
fn unknown_ids_are_skipped_and_reported_with_their_field_path() {
    let loaded = profile("issues-custom.osconfig");
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let warnings = override_warnings(&loaded.config);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].path, "issues.overrides[2].id");
    assert_eq!(warnings[0].code, UNKNOWN_ISSUE);
    assert_eq!(warnings[0].kind, ConfigIssueKind::Warning);
    assert!(warnings[0].message.contains("not-a-known-issue"));
    assert!(override_warnings(&profile("issues-default.osconfig").config).is_empty());
}

// spec: UI-151, OUT-220
#[test]
fn only_deviations_are_written_and_the_file_survives_a_round_trip() {
    let mut cfg = profile("issues-custom.osconfig").config;
    // Der Typ „Issue“ ist schon der Katalogwert und fällt weg, die unbekannte Kennung bleibt.
    normalize_overrides(&mut cfg);
    assert_eq!(cfg.issues.overrides.len(), 3);
    assert_eq!(
        cfg.issues.overrides[1],
        IssueOverride {
            priority: Some(IssuePriority::High),
            ..change(ALT_TEXT)
        }
    );
    assert_eq!(cfg.issues.overrides[2].id, "not-a-known-issue");
    let text = cfg.to_osconfig_string().unwrap();
    // Beim Schreiben trägt der Kern sich selbst als `generator` ein; alles andere bleibt.
    cfg.generator = CrawlConfig::default().generator;
    assert_eq!(CrawlConfig::load_str(&text).unwrap().config, cfg);

    // Zurück auf den Katalog: Der Eintrag und mit dem letzten der ganze Abschnitt verschwinden.
    let mut same = with(vec![
        IssueOverride {
            enabled: Some(true),
            issue_type: Some(IssueType::Opportunity),
            priority: Some(IssuePriority::Medium),
            ..change(DUPLICATE)
        },
        change(ALT_TEXT),
    ]);
    assert!(!Issues::new(&same).has_overrides());
    normalize_overrides(&mut same);
    assert_eq!(same, CrawlConfig::default());
    assert!(!same
        .to_osconfig_string()
        .unwrap()
        .contains("issues.overrides"));
}

// spec: UI-151
#[test]
fn the_last_entry_of_a_repeated_id_applies() {
    let off = |v| IssueOverride {
        enabled: Some(v),
        ..change(DUPLICATE)
    };
    assert!(Issues::new(&with(vec![off(false), off(true)]))
        .entry_for("Page Titles", "Duplicate")
        .is_some());
    assert!(Issues::new(&with(vec![off(true), off(false)]))
        .entry_for("Page Titles", "Duplicate")
        .is_none());
}
