//! Unabhängige Abnahme INTEG-085 (Exporte): Spalte `Position Rule` in allen Bulk-Exporten im Standard-Linkformat, Zähler im Report
//! „Crawl Overview“, nichts davon in Vergleichsexporten und byte-gleiche Ausgaben ohne Regeln.
//!
//! Die Vergleichsdateien unter `tests/fixtures/acceptance-link-positions/ohne-regeln` hat das veröffentlichte Programm OpenSpider 1.1.1
//! (vor INTEG-085) aus `integ-link-positions/page.html` und `breadcrumb.html` geschrieben; nur die Basis-URL ist durch `{BASE}` ersetzt.
// acceptance: independent

#[path = "reports_common.rs"]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{base_config, Table};
use os_analyze::analysis::run_after_crawl;
use os_analyze::compare::{ChangeFilter, Comparison, CrawlSide, LinkDirection, LinkSource, Side};
use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_export::catalog::{list_with, ExportKind};
use os_export::compare::{write_links, LinkSelection};
use os_export::types::ExportCtx;
use os_export::{export_bulk, open_writer, save_report, ExportError, Format, WriterOptions};
use os_model::{CancelToken, CrawlConfig, LinkPositionExclude, LinkPositionScope};
use os_store::position_rules::COUNTER;

const SHOP: &str = "acceptance-link-positions/shop";
const START: &str = "http://shop.test/";
const RULE: &str = "Position Rule";
/// Standard-Linkformat (06 OUT-031).
const LINK_FORMAT: [&str; 15] = [
    "Type",
    "Source",
    "Destination",
    "Size (Bytes)",
    "Alt Text",
    "Anchor",
    "Status Code",
    "Status",
    "Follow",
    "Target",
    "Rel",
    "Path Type",
    "Link Path",
    "Link Position",
    "Link Origin",
];

fn rule(name: &str, position: &str, scope: LinkPositionScope) -> LinkPositionExclude {
    LinkPositionExclude {
        name: name.into(),
        positions: vec![position.into()],
        scope,
        ..Default::default()
    }
}

/// Shop ohne die Filter-URLs, damit der Crawl klein bleibt; alle Bulk-Exporte sind eingeschaltet.
fn config(rules: Vec<LinkPositionExclude>) -> CrawlConfig {
    let mut cfg = base_config();
    cfg.speed.threads = 1;
    cfg.scope.exclude = vec![r".*/(schuhe|hosen)\?.*".into()];
    cfg.export.inlinks_for_all_filters = true;
    cfg.link_positions.exclude = rules;
    cfg
}

async fn crawled(cfg: CrawlConfig) -> FixtureCrawl {
    let fx = crawl_fixture_from(SHOP, START, cfg).await;
    run_after_crawl(fx.file.path(), &CancelToken::new()).unwrap();
    fx
}

fn bulk(fx: &FixtureCrawl, name: &str, dir: &Path) -> Table {
    let cfg = fx.file.config().unwrap();
    let files = export_bulk(&fx.file, &cfg, name, dir, Format::Csv).unwrap();
    assert_eq!(files.len(), 1, "{name}");
    Table::read(&files[0].path)
}

/// Alle Bulk-Exporte mit genau einer CSV-Datei, deren Kopfzeile mit dem Standard-Linkformat beginnt.
fn link_exports(fx: &FixtureCrawl) -> BTreeMap<String, Table> {
    let cfg = fx.file.config().unwrap();
    let mut out = BTreeMap::new();
    for (i, name) in list_with(ExportKind::Bulk, &cfg).iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let files = match export_bulk(
            &fx.file,
            &cfg,
            name,
            &dir.path().join(i.to_string()),
            Format::Csv,
        ) {
            Ok(files) => files,
            Err(ExportError::Unsupported(_)) => continue,
            Err(e) => panic!("{name}: {e}"),
        };
        let [file] = files.as_slice() else { continue };
        if file.path.extension().is_none_or(|e| e != "csv") {
            continue;
        }
        let table = Table::read(&file.path);
        if table.header.len() >= LINK_FORMAT.len()
            && table.header[..LINK_FORMAT.len()] == LINK_FORMAT
        {
            out.insert(name.clone(), table);
        }
    }
    out
}

fn overview(fx: &FixtureCrawl) -> Vec<Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    let cfg = fx.file.config().unwrap();
    save_report(&fx.file, &cfg, "Crawl Overview", dir.path(), Format::Csv).unwrap();
    Table::read(&dir.path().join("crawl_overview.csv")).rows
}

/// Wert der Zählerzeile (Spalte 3), falls vorhanden.
fn counter(rows: &[Vec<String>]) -> Option<String> {
    let hits: Vec<_> = rows.iter().filter(|r| r[1] == COUNTER).collect();
    assert!(hits.len() <= 1);
    hits.first().map(|r| r[2].clone())
}

// spec: INTEG-085
// spec: OUT-031
// spec: OUT-032
// acceptance: independent
// „Die Spalte steht in allen Bulk-Exporten im Standard-Linkformat“, und jede Zeile nennt dort dieselbe Regel wie in „All Outlinks“.
#[tokio::test]
async fn every_bulk_export_in_the_link_format_names_the_rule() {
    let without = crawled(config(vec![])).await;
    let with = crawled(config(vec![
        rule("Kein Footer", "Footer", LinkPositionScope::Internal),
        rule("Fuß, \"extern\"", "Footer", LinkPositionScope::All),
    ]))
    .await;
    let plain = link_exports(&without);
    let ruled = link_exports(&with);
    let names = |m: &BTreeMap<String, Table>| m.keys().cloned().collect::<BTreeSet<_>>();
    assert_eq!(names(&plain), names(&ruled));
    for must in [
        "Links:All Inlinks",
        "Links:All Outlinks",
        "Links:External Links",
    ] {
        assert!(plain.contains_key(must), "{must}: {:?}", names(&plain));
    }

    let dir = tempfile::tempdir().unwrap();
    let all = bulk(&with, "Links:All Outlinks", dir.path());
    let key = |t: &Table, r: &[String]| {
        ["Type", "Source", "Destination", "Link Path"].map(|c| t.get(r, c).to_string())
    };
    let rules: BTreeMap<[String; 4], String> = all
        .rows
        .iter()
        .map(|r| (key(&all, r), all.get(r, RULE).to_string()))
        .collect();
    let (mut missing, mut rows, mut named) = (Vec::new(), 0, 0);
    for (name, table) in &ruled {
        assert!(!plain[name].header.iter().any(|h| h == RULE), "{name}");
        let rest: Vec<&String> = table.header.iter().filter(|h| *h != RULE).collect();
        assert_eq!(
            rest,
            plain[name].header.iter().collect::<Vec<_>>(),
            "{name}"
        );
        if rest.len() == table.header.len() {
            missing.push(name.clone());
            continue;
        }
        for r in &table.rows {
            assert_eq!(r.len(), table.header.len(), "{name}: {r:?}");
            let got = table.get(r, RULE);
            if let Some(want) = rules.get(&key(table, r)) {
                assert_eq!(got, want, "{name}: {r:?}");
                rows += 1;
                named += usize::from(!want.is_empty());
            } else {
                assert_eq!(got, "", "{name}: {r:?}");
            }
        }
    }
    assert!(
        missing.is_empty(),
        "ohne Spalte `Position Rule`: {missing:?}"
    );
    assert!(
        rows > named && named > 0,
        "{rows} Zeilen, {named} mit Regel"
    );

    // Inhalt: Footer-Links nennen je nach Ziel ihre Regel, alle anderen keine; `Follow` bleibt True.
    for r in &all.rows {
        let footer = all.get(r, "Type") == "Hyperlink" && all.get(r, "Link Position") == "Footer";
        let want = match (footer, all.get(r, "Destination").starts_with(START)) {
            (true, true) => "Kein Footer",
            (true, false) => "Fuß, \"extern\"",
            _ => "",
        };
        assert_eq!(all.get(r, RULE), want, "{r:?}");
        assert_eq!(all.get(r, "Follow"), "True", "{r:?}");
    }
}

// spec: INTEG-085
// spec: OUT-080
// acceptance: independent
// Der Zähler im Report entspricht den Zeilen mit Regel; er und die Spalte erscheinen nur bei Crawls mit mindestens einer Regel, dann auch
// ohne Treffer.
#[tokio::test]
async fn the_overview_counts_the_links_only_when_there_are_rules() {
    let with = crawled(config(vec![rule(
        "Kein Footer",
        "Footer",
        LinkPositionScope::Internal,
    )]))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let all = bulk(&with, "Links:All Inlinks", dir.path());
    let named = all.column(RULE).iter().filter(|r| !r.is_empty()).count();
    assert!(named > 0);
    assert_eq!(counter(&overview(&with)), Some(named.to_string()));

    // Regel ohne Treffer: Es gibt keinen Link im Header.
    let idle = crawled(config(vec![rule(
        "Header",
        "Header",
        LinkPositionScope::Internal,
    )]))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let table = bulk(&idle, "Links:All Inlinks", dir.path());
    assert!(table.column(RULE).iter().all(|r| r.is_empty()));
    assert_eq!(counter(&overview(&idle)), Some("0".into()));

    let without = crawled(config(vec![])).await;
    assert_eq!(counter(&overview(&without)), None);
    // Die Regel ohne Treffer ändert sonst nichts am Bericht.
    let rest = |fx: &FixtureCrawl| -> Vec<Vec<String>> {
        let volatile = [
            COUNTER,
            "Crawl Start",
            "Crawl End",
            "Elapsed Time",
            "Average Response Time (ms)",
            "Average URLs/s",
        ];
        let rows = overview(fx).into_iter();
        rows.filter(|r| !volatile.contains(&r[1].as_str()))
            .collect()
    };
    assert_eq!(rest(&idle), rest(&without));
}

// spec: INTEG-085
// acceptance: independent
// Klarstellung: „nicht in Vergleichsexporten“.
#[tokio::test]
async fn comparison_exports_have_no_rule_column() {
    let rules = || vec![rule("Kein Footer", "Footer", LinkPositionScope::Internal)];
    let (old, new) = (
        crawled(config(rules())).await,
        crawled(config(rules())).await,
    );
    let cancel = CancelToken::new();
    let work = tempfile::tempdir().unwrap();
    let side = |fx: &FixtureCrawl| CrawlSide::open(fx.file.path(), work.path()).unwrap();
    let comparison = Comparison::open(side(&old), side(&new), &[], &cancel).unwrap();
    let id: i64 = new
        .file
        .conn()
        .query_row("SELECT id FROM urls WHERE url = ?1", [START], |r| r.get(0))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (i, direction) in [LinkDirection::Inlinks, LinkDirection::Outlinks]
        .into_iter()
        .enumerate()
    {
        let path = dir.path().join(format!("{i}.csv"));
        let mut writer =
            open_writer(&path, Format::Csv, "Links", &WriterOptions::default()).unwrap();
        let mut ctx = ExportCtx {
            cancel: &cancel,
            progress: &|_| {},
            skip_empty: false,
            workbook: None,
            skipped: Vec::new(),
        };
        let selection = LinkSelection {
            side: Side::Current,
            url_id: id,
            direction,
            source: LinkSource::Auto,
            change: ChangeFilter::All,
        };
        let n = write_links(&comparison, &selection, writer.as_mut(), &mut ctx).unwrap();
        writer.finish().unwrap();
        assert!(n > 0);
        let header = Table::read(&path).header;
        assert_eq!(header[..15], LINK_FORMAT);
        assert!(!header.iter().any(|h| h == RULE), "{header:?}");
    }
}

// spec: INTEG-085
// acceptance: independent
// Kriterium 9: ohne Regeln byte-gleich zur Ausgabe des Programms vor diesem Eintrag.
#[tokio::test]
async fn without_rules_the_link_exports_match_the_previous_release_byte_for_byte() {
    let golden = os_testsite::fixtures_root().join("acceptance-link-positions/ohne-regeln");
    for page in ["page", "breadcrumb"] {
        let fx = crawl_fixture_from(
            "integ-link-positions",
            &format!("/{page}.html"),
            CrawlConfig::default(),
        )
        .await;
        for direction in ["Inlinks", "Outlinks"] {
            let dir = tempfile::tempdir().unwrap();
            let files = export_bulk(
                &fx.file,
                &fx.file.config().unwrap(),
                &format!("Links:All {direction}"),
                dir.path(),
                Format::Csv,
            )
            .unwrap();
            let base = fx.site.base_url();
            let got = std::fs::read_to_string(&files[0].path)
                .unwrap()
                .replace(&base, "{BASE}");
            let name = format!("{page}_all_{}.csv", direction.to_lowercase());
            // Git hält die Datei mit LF; geschrieben hat das Programm CRLF.
            let want = std::fs::read_to_string(golden.join(&name))
                .unwrap()
                .replace("\r\n", "\n")
                .replace('\n', "\r\n");
            assert_eq!(got, want, "{name}");
        }
    }
    // Auch die gespeicherte Konfiguration bleibt ohne Regeln, wie sie war.
    let text = CrawlConfig::default().to_osconfig_string().unwrap();
    let at = text.find("[link_positions").unwrap_or(0);
    assert!(!text[at..].contains("link_positions.exclude"), "{text}");
}
