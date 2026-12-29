//! Exportspalte `Position Rule` und Zähler der Crawl-Übersicht (INTEG-085) an echten Crawls der Shop-Fixture.
#[path = "links_support.rs"]
mod support;

use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_export::pipeline::{export_bulk, export_report};
use os_export::{detail::export_detail, DetailKind, Format};
use os_model::{CrawlConfig, LinkPositionExclude, UrlId};
use support::*;

const COUNTER: &str = "Not Followed By Position Rule (Links)";

async fn shop(rule: bool, store: bool) -> FixtureCrawl {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.link_positions.store = store;
    if rule {
        cfg.link_positions.exclude = vec![LinkPositionExclude {
            name: "Fußbereich".into(),
            positions: vec!["Footer".into()],
            ..Default::default()
        }];
    }
    crawl_fixture_from("integ-link-positions/shop", "http://shop.test/", cfg).await
}

fn bulk(fx: &FixtureCrawl, name: &str) -> (Vec<Vec<String>>, String) {
    let out = tempfile::tempdir().unwrap();
    let files = export_bulk(
        &fx.file,
        &fx.file.config().unwrap(),
        name,
        out.path(),
        Format::Csv,
    )
    .unwrap();
    let text = read_csv(&files[0].path);
    (parse_csv(&text), text)
}

fn overview(fx: &FixtureCrawl) -> String {
    let out = tempfile::tempdir().unwrap();
    let report = export_report(
        &fx.file,
        &fx.file.config().unwrap(),
        "Crawl Overview",
        out.path(),
        Format::Csv,
    )
    .unwrap();
    read_csv(&report.files[0].path)
}

// spec: INTEG-085
#[tokio::test]
async fn link_exports_name_the_rule_of_every_unfollowed_link() {
    for store in [true, false] {
        let fx = shop(true, store).await;
        for name in ["Links:All Inlinks", "Links:All Outlinks"] {
            let (rows, _) = bulk(&fx, name);
            let col = |n: &str| rows[0].iter().position(|h| h == n).unwrap();
            assert_eq!(rows[0].last().unwrap(), "Position Rule", "{name}");
            let (to, follow, rule, path) = (
                col("Destination"),
                col("Follow"),
                col("Position Rule"),
                col("Link Path"),
            );
            assert!(rows.iter().all(|r| r.len() == rows[0].len()));
            let land: Vec<_> = rows[1..]
                .iter()
                .filter(|r| r[to].ends_with("/land/at.html"))
                .collect();
            assert!(!land.is_empty(), "{name}: Zeile bleibt erhalten");
            assert!(land
                .iter()
                .all(|r| r[rule] == "Fußbereich" && r[follow].eq_ignore_ascii_case("true")));
            assert!(land.iter().all(|r| r[path].is_empty() != store));
            assert!(rows[1..]
                .iter()
                .filter(|r| r[to].ends_with("/hosen.html"))
                .all(|r| r[rule].is_empty()));
        }
    }
}

// spec: INTEG-085
#[tokio::test]
async fn detail_export_and_overview_carry_rule_and_link_count() {
    let fx = shop(true, true).await;
    let id: i64 = fx
        .file
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE url = 'http://shop.test/'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let out = fx.dir.path().join("outlinks.csv");
    export_detail(
        &fx.file,
        DetailKind::Outlinks,
        &[UrlId(id)],
        &out,
        Format::Csv,
    )
    .unwrap();
    let rows = parse_csv(&read_csv(&out));
    assert_eq!(rows[0].last().unwrap(), "Position Rule");
    let hits = rows[1..]
        .iter()
        .filter(|r| r.last().unwrap() == "Fußbereich")
        .count();
    assert_eq!(hits, 5);

    let total = os_store::position_rules::total(fx.file.conn()).unwrap();
    let text = overview(&fx);
    let line = text.lines().find(|l| l.contains(COUNTER)).unwrap();
    assert!(line.contains(&total.to_string()), "{line} / {total}");
}

// spec: INTEG-085, OUT-040
#[tokio::test]
async fn without_rules_exports_have_neither_column_nor_counter() {
    let fx = shop(false, true).await;
    let (rows, text) = bulk(&fx, "Links:All Outlinks");
    assert_eq!(rows[0], os_export::links_export::link_header());
    assert!(!text.contains("Position Rule"));
    assert!(!overview(&fx).contains(COUNTER));
}
