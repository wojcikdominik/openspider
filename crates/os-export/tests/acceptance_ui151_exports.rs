//! Unabhängige Abnahme UI-151 (Exporte): Ordner „Issues“ mit `issues_overview` (OUT-063), Panel-Export (OUT-025) und „Crawl
//! Overview“ mit Anpassungen im Profil; Byte-Gleichheit ohne wirksame Anpassung; Tab-Exporte abgeschalteter Issues.
//!
//! Fixture: `tests/fixtures/ui/fx-issues-acceptance`.
// acceptance: independent

#[path = "reports_common.rs"]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{base_config, Table};
use os_analyze::analysis::{run_after_crawl, CancelToken};
use os_analyze::views::ViewQuery;
use os_engine::testing::{crawl_fixture, FixtureCrawl};
use os_export::catalog::bulk_issues;
use os_export::{export_tab, save_report, Format};
use os_model::{CrawlConfig, IssueOverride, IssuePriority, IssueType};

const TWINS: &str = "page-titles-duplicate";
const ALT: &str = "images-missing-alt-text";
const IMAGE_TITLE: &str = "images-missing-title-attribute";

type Files = BTreeMap<String, Vec<u8>>;

async fn crawled() -> FixtureCrawl {
    let fx = crawl_fixture("ui/fx-issues-acceptance", base_config()).await;
    run_after_crawl(fx.file.path(), &CancelToken::new()).unwrap();
    fx
}

fn with(overrides: Vec<IssueOverride>) -> CrawlConfig {
    let mut cfg = base_config();
    cfg.issues.overrides = overrides;
    cfg
}

fn enabled(id: &str, enabled: bool) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        enabled: Some(enabled),
        ..IssueOverride::default()
    }
}

fn rated(id: &str, issue_type: IssueType, priority: IssuePriority) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        issue_type: Some(issue_type),
        priority: Some(priority),
        ..IssueOverride::default()
    }
}

fn read_all(dir: &Path, prefix: &str, out: &mut Files) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = format!("{prefix}{}", path.file_name().unwrap().to_string_lossy());
        if path.is_dir() {
            read_all(&path, &format!("{name}/"), out);
        } else {
            out.insert(name, std::fs::read(&path).unwrap());
        }
    }
}

/// Alle Ausgaben mit Issue-Einstufung als CSV: Ordner „Issues“, Panel-Export „Issues“ und „Crawl Overview“.
fn everything(fx: &FixtureCrawl, cfg: &CrawlConfig) -> (tempfile::TempDir, Files) {
    let tmp = tempfile::tempdir().unwrap();
    bulk_issues::export(&fx.file, cfg, tmp.path(), Format::Csv).unwrap();
    for name in ["Sidebar:Issues", "Crawl Overview"] {
        save_report(&fx.file, cfg, name, tmp.path(), Format::Csv).unwrap();
    }
    let mut files = Files::new();
    read_all(tmp.path(), "", &mut files);
    (tmp, files)
}

fn overview(tmp: &tempfile::TempDir) -> Table {
    Table::read(&tmp.path().join("issues").join("issues_overview.csv"))
}

/// Der Panel-Export: die einzige Datei außerhalb von `issues/` mit der Spalte `Issue Name`.
fn panel(tmp: &tempfile::TempDir) -> Table {
    let mut hits: Vec<Table> = std::fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| Table::read(&p))
        .filter(|t| t.header.iter().any(|h| h == "Issue Name"))
        .collect();
    assert_eq!(hits.len(), 1);
    hits.remove(0)
}

fn names(t: &Table) -> BTreeSet<String> {
    t.column("Issue Name")
        .into_iter()
        .map(str::to_string)
        .collect()
}

// spec: UI-151
// spec: OUT-025
// spec: OUT-063
// acceptance: independent
// Kriterium 2: Umgestuftes Issue mit neuer Einstufung und `Customised` = `Yes`, alle anderen `No`; Ordner „Issues“ und Panel-Export
// sagen dasselbe; der Dateiname folgt dem wirksamen Typ.
#[tokio::test]
async fn a_new_rating_shows_in_every_issue_export() {
    let fx = crawled().await;
    let (_plain, before) = everything(&fx, &base_config());
    assert!(before.contains_key("issues/issue_images_missing_alt_text.csv"));
    let cfg = with(vec![rated(ALT, IssueType::Warning, IssuePriority::High)]);
    let (tmp, files) = everything(&fx, &cfg);
    let table = overview(&tmp);
    for t in [&table, &panel(&tmp)] {
        let row = t.row("Issue Name", "Images: Missing Alt Text");
        assert_eq!(t.get(row, "Issue Type"), "Warning");
        assert_eq!(t.get(row, "Issue Priority"), "High");
        assert_eq!(t.get(row, "URLs"), "1");
        for row in &t.rows {
            let want = if t.get(row, "Issue Name") == "Images: Missing Alt Text" {
                "Yes"
            } else {
                "No"
            };
            assert_eq!(t.get(row, "Customised"), want, "{row:?}");
        }
    }
    assert_eq!(table.header, panel(&tmp).header);
    assert_eq!(table.rows, panel(&tmp).rows);
    assert!(!files.contains_key("issues/issue_images_missing_alt_text.csv"));
    assert_eq!(
        files.get("issues/warning_images_missing_alt_text.csv"),
        before.get("issues/issue_images_missing_alt_text.csv"),
        "die URL-Liste selbst bleibt gleich"
    );
}

// spec: UI-151
// spec: OUT-063
// acceptance: independent
// Kriterium 1: Ein abgeschaltetes Issue fehlt im Issues-Export (Zeile und Datei), seine Tab-Liste und die übrigen Dateien bleiben
// byte-gleich. Abschalten allein macht keine Zeile zu `Yes`.
#[tokio::test]
async fn a_disabled_issue_leaves_the_issue_exports_but_not_its_tab() {
    let fx = crawled().await;
    let plain = base_config();
    let cfg = with(vec![enabled(TWINS, false)]);
    let (old, before) = everything(&fx, &plain);
    let (new, after) = everything(&fx, &cfg);
    let twins = "Page Titles: Duplicate";
    for (a, b) in [(overview(&old), overview(&new)), (panel(&old), panel(&new))] {
        let mut want = names(&a);
        assert!(want.remove(twins));
        assert_eq!(names(&b), want);
        assert!(b.column("Customised").iter().all(|v| *v == "No"));
    }
    let gone: Vec<&String> = before.keys().filter(|k| !after.contains_key(*k)).collect();
    assert_eq!(gone, ["issues/opportunity_page_titles_duplicate.csv"]);
    for (name, bytes) in &after {
        if name.starts_with("issues/") && name != "issues/issues_overview.csv" {
            assert_eq!(before.get(name), Some(bytes), "{name}");
        }
    }
    let tab = |cfg: &CrawlConfig| {
        let dir = tempfile::tempdir().unwrap();
        let query = ViewQuery::new("Page Titles", "Duplicate");
        let info = export_tab(&fx.file, cfg, &query, dir.path(), Format::Csv).unwrap();
        (
            Table::read(&info.path).rows.len(),
            std::fs::read(&info.path).unwrap(),
        )
    };
    assert_eq!(tab(&plain).0, 2);
    assert_eq!(tab(&cfg), tab(&plain));
}

// spec: UI-151
// spec: ONPAGE-182
// acceptance: independent
// Kriterium 6 und Klarstellung: „Missing Title Attribute“ fehlt ab Werk im Export und steht nach dem Einschalten als
// Opportunity/Low mit `Customised` = `Yes` darin.
#[tokio::test]
async fn an_issue_turned_on_by_the_profile_is_exported_as_customised() {
    let fx = crawled().await;
    let name = "Images: Missing Title Attribute";
    let (old, _) = everything(&fx, &base_config());
    assert!(!names(&overview(&old)).contains(name));
    assert!(!names(&panel(&old)).contains(name));
    let (new, _) = everything(&fx, &with(vec![enabled(IMAGE_TITLE, true)]));
    for t in [overview(&new), panel(&new)] {
        let row = t.row("Issue Name", name);
        let cell = |c: &str| t.get(row, c).to_string();
        assert_eq!(
            [
                cell("Issue Type"),
                cell("Issue Priority"),
                cell("URLs"),
                cell("Customised")
            ],
            ["Opportunity", "Low", "1", "Yes"]
        );
    }
}

// spec: UI-151
// acceptance: independent
// Klarstellung: „Die Spalte `Customised` steht nur in Exporten eines Profils mit wirksamen Anpassungen; ohne sie bleibt jede Datei
// byte-gleich.“ Nicht wirksam sind: leere Liste, unbekannte Kennungen und Werte, die dem Katalog entsprechen.
#[tokio::test]
async fn without_an_effective_override_every_file_stays_byte_identical() {
    let fx = crawled().await;
    let (tmp, plain) = everything(&fx, &base_config());
    assert_eq!(
        overview(&tmp).header,
        [
            "Issue Name",
            "Issue Type",
            "Issue Priority",
            "URLs",
            "% of Total",
            "Description",
            "How To Fix",
            "Why It Matters"
        ]
    );
    assert!(plain.len() > 4, "{:?}", plain.keys());
    let same = IssueOverride {
        enabled: Some(true),
        ..rated(ALT, IssueType::Issue, IssuePriority::Low)
    };
    for overrides in [
        vec![enabled("from-a-newer-version", false)],
        vec![same],
        vec![enabled(IMAGE_TITLE, false)],
        vec![IssueOverride {
            id: TWINS.into(),
            ..IssueOverride::default()
        }],
    ] {
        let label = format!("{overrides:?}");
        let (_tmp, files) = everything(&fx, &with(overrides));
        assert!(files == plain, "Dateien unterscheiden sich mit {label}");
    }
}

// spec: UI-151
// spec: OUT-080
// acceptance: independent
// „Wirksam ist überall dieselbe Einstufung“: Der Abschnitt „Issues“ der Crawl Overview zählt nach wirksamer Einstufung und ohne
// abgeschaltete Issues; alle übrigen Zeilen bleiben gleich.
#[tokio::test]
async fn the_crawl_overview_counts_the_effective_ratings() {
    let fx = crawled().await;
    let read = |cfg: &CrawlConfig| {
        let tmp = tempfile::tempdir().unwrap();
        save_report(&fx.file, cfg, "Crawl Overview", tmp.path(), Format::Csv).unwrap();
        Table::read(&tmp.path().join("crawl_overview.csv"))
    };
    let split = |t: &Table| -> (BTreeMap<String, i64>, Vec<Vec<String>>) {
        let (issues, rest): (Vec<_>, Vec<_>) = t
            .rows
            .iter()
            .cloned()
            .partition(|r| t.get(r, "Section") == "Issues");
        let issues = issues
            .iter()
            .map(|r| {
                (
                    t.get(r, "Item").to_string(),
                    t.get(r, "URLs").parse().unwrap(),
                )
            })
            .collect();
        (issues, rest)
    };
    let (mut want, rest) = split(&read(&base_config()));
    let cfg = with(vec![
        enabled(TWINS, false),
        rated(ALT, IssueType::Warning, IssuePriority::High),
    ]);
    let (got, same) = split(&read(&cfg));
    *want.get_mut("Opportunities (Medium)").unwrap() -= 1;
    *want.get_mut("Issues (Low)").unwrap() -= 1;
    *want.get_mut("Warnings (High)").unwrap() += 1;
    assert_eq!(got, want);
    assert_eq!(same, rest);
}
