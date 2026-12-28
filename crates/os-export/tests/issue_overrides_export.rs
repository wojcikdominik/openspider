//! Angepasste Issues in den Exporten (UI-151): Ordner `issues/`, `issues_overview` und Bericht „Issues Overview“.
#[path = "reports_common.rs"]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{base_config, issue_tabs, Table};
use os_analyze::views::{query_view_in, ViewQuery};
use os_engine::testing::crawl_fixture;
use os_export::catalog::bulk_issues::export_in;
use os_export::Format;
use os_model::{CrawlConfig, IssueOverride, IssuePriority, IssueType};

fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let path = e.unwrap().path();
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&path).unwrap(),
            )
        })
        .collect()
}

fn overridden(cfg: &CrawlConfig) -> CrawlConfig {
    let mut cfg = cfg.clone();
    cfg.issues.overrides = vec![
        IssueOverride {
            id: "page-titles-duplicate".into(),
            enabled: Some(false),
            ..IssueOverride::default()
        },
        IssueOverride {
            id: "page-titles-over-max-chars".into(),
            issue_type: Some(IssueType::Issue),
            priority: Some(IssuePriority::High),
            ..IssueOverride::default()
        },
        IssueOverride {
            id: "not-a-known-issue".into(),
            enabled: Some(false),
            ..IssueOverride::default()
        },
    ];
    cfg
}

// spec: UI-151, OUT-063
#[tokio::test]
async fn disabled_issues_are_missing_and_adjusted_ones_are_marked() {
    let cfg = base_config();
    let fx = crawl_fixture("out-issues", cfg.clone()).await;
    let tabs = issue_tabs();
    let export = |cfg: &CrawlConfig| {
        let tmp = tempfile::tempdir().unwrap();
        export_in(&tabs, &fx.file, cfg, tmp.path(), Format::Csv).unwrap();
        tmp
    };
    let before = export(&cfg);
    let custom = overridden(&cfg);
    let after = export(&custom);

    let was = files(&before.path().join("issues"));
    let now = files(&after.path().join("issues"));
    assert!(was.contains_key("opportunity_page_titles_duplicate.csv"));
    assert!(!now.contains_key("opportunity_page_titles_duplicate.csv"));
    // Der Dateiname nennt den wirksamen Typ, der Inhalt bleibt gleich.
    assert_eq!(
        now["issue_page_titles_over_60_characters.csv"],
        was["opportunity_page_titles_over_60_characters.csv"]
    );

    let old = Table::read(&before.path().join("issues/issues_overview.csv"));
    assert!(!old.header.iter().any(|h| h == "Customised"));
    let new = Table::read(&after.path().join("issues/issues_overview.csv"));
    assert_eq!(new.header.last().map(String::as_str), Some("Customised"));
    assert!(new.find("Issue Name", "Page Titles: Duplicate").is_none());
    for row in &new.rows {
        let adjusted = new.get(row, "Issue Name") == "Page Titles: Over 60 Characters";
        assert_eq!(
            new.get(row, "Customised"),
            if adjusted { "Yes" } else { "No" }
        );
        if adjusted {
            assert_eq!(new.get(row, "Issue Type"), "Issue");
            assert_eq!(new.get(row, "Issue Priority"), "High");
        }
    }
    // Sortierung nach wirksamem Typ und wirksamer Priorität.
    let names = new.column("Issue Name");
    let position = |name: &str| names.iter().position(|n| *n == name).unwrap();
    assert!(position("Page Titles: Over 60 Characters") < position("H1: Missing"));

    // Der Filter eines abgeschalteten Issues liefert weiter dieselben URLs.
    let query = ViewQuery::new("Page Titles", "Duplicate");
    let rows = |cfg| query_view_in(&tabs, &fx.file, cfg, &query).unwrap();
    assert_eq!(rows(&cfg).total, 2);
    assert_eq!(rows(&cfg).rows, rows(&custom).rows);
}

// spec: UI-151
// Unbekannte Kennungen und Einträge ohne Abweichung ändern kein Byte.
#[tokio::test]
async fn entries_without_effect_leave_every_file_byte_identical() {
    let cfg = base_config();
    let fx = crawl_fixture("out-issues", cfg.clone()).await;
    let tabs = issue_tabs();
    let mut same = cfg.clone();
    same.issues.overrides = vec![
        IssueOverride {
            id: "not-a-known-issue".into(),
            enabled: Some(false),
            ..IssueOverride::default()
        },
        IssueOverride {
            id: "page-titles-duplicate".into(),
            enabled: Some(true),
            issue_type: Some(IssueType::Opportunity),
            priority: Some(IssuePriority::Medium),
        },
    ];
    let export = |cfg: &CrawlConfig| {
        let tmp = tempfile::tempdir().unwrap();
        export_in(&tabs, &fx.file, cfg, tmp.path(), Format::Csv).unwrap();
        files(&tmp.path().join("issues"))
    };
    assert_eq!(export(&cfg), export(&same));
}
