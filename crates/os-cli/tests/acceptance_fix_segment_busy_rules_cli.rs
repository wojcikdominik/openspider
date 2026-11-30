//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-cli): CRAWL-134, Nachtrag 29.11.2026, Regel (1) und (2) für
//! `--load-crawl` mit Export auf ein Segment: Hält ein anderer Schreiber die Crawl-Datei gesperrt und schreibt darin eine
//! neue Segmentregel fest, verwendet die Zuordnung der Kommandozeile diese Regel, und die Konfiguration enthält danach
//! die neue Regel; der Export auf das Segment enthält die URLs nach der neuen Regel.
//!
//! Die Kommandozeile ist ein eigener Prozess; ihr kann der Test keinen Busy-Handler setzen. Die zweite Verbindung hält
//! die Sperre deshalb 1,5 s (Wartezeit des Prozesses 5 s) – **zeitgesteuert**, die Haltezeit ist kein Beweis; geprüft
//! wird das Ergebnis. Fixture: `tests/fixtures/acceptance-fix-segment-busy/shop.sql`.
// acceptance: independent
mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use os_model::time::{IdSource, SeededIds};
use os_model::{
    CrawlConfig, CrawlMode, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp, Timestamp,
};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};

const SHOP: &str = include_str!("../../../tests/fixtures/acceptance-fix-segment-busy/shop.sql");

fn segment(value: &str) -> SegmentConfig {
    SegmentConfig {
        name: "Shop".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: value.into(),
            }],
        }],
    }
}

fn write_rule(file: &CrawlFile, value: &str) {
    let mut cfg = file.config().unwrap();
    cfg.segments.list = vec![segment(value)];
    file.set_config(&cfg).unwrap();
}

fn values(list: &[SegmentConfig]) -> Vec<String> {
    list.iter()
        .flat_map(|s| s.groups.iter().flat_map(|g| g.conditions.iter()))
        .map(|c| c.value.clone())
        .collect()
}

/// Konfiguration, Definitionen und Adressen des Segments „Shop“ in einer Lesetransaktion.
fn snapshot(path: &Path) -> (Vec<String>, Vec<String>, BTreeSet<String>) {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    f.conn().execute_batch("BEGIN DEFERRED").unwrap();
    let config = values(&f.config().unwrap().segments.list);
    let definitions = values(
        &os_analyze::segments::saved_config(&f)
            .unwrap()
            .segments
            .list,
    );
    let assigned = {
        let mut stmt = f
            .conn()
            .prepare("SELECT u.address FROM url_segments sg JOIN urls u ON u.id = sg.url_id WHERE sg.segment_id = 0")
            .unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<Result<BTreeSet<_>, _>>()
            .unwrap();
        rows
    };
    f.conn().execute_batch("ROLLBACK").unwrap();
    (config, definitions, assigned)
}

fn internal_containing(path: &Path, needle: &str) -> BTreeSet<String> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT address FROM urls WHERE is_internal = 1 AND instr(address, ?1) > 0")
        .unwrap();
    let rows = stmt
        .query_map([needle], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<BTreeSet<_>, _>>()
        .unwrap();
    rows
}

// spec: CRAWL-134
#[test]
fn load_crawl_assigns_with_the_rule_committed_while_it_waited() {
    let env = common::Env::new();
    let path = env.work.path().join("shop.ospider");
    {
        let created = Timestamp::from_db("2026-11-30T07:00:00.000Z").unwrap();
        let init = CrawlInit {
            crawl_id: SeededIds::new(3012).new_crawl_id(created),
            mode: CrawlMode::Spider,
            start_url: Some("https://shop.test/".into()),
            list_source: None,
            project: "Abnahme".into(),
            name: "fix-segment-busy CLI".into(),
            config: CrawlConfig::default(),
            created_at: created,
        };
        let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
        file.conn().execute_batch(SHOP).unwrap();
        file.set_meta("state", "Completed").unwrap();
        let mut cfg = file.config().unwrap();
        cfg.analysis.auto_at_end = false;
        cfg.segments.list = vec![segment("/produkt/")];
        file.set_config(&cfg).unwrap();
        os_analyze::segments::refresh_current(&file, &Default::default()).unwrap();
        file.checkpoint_and_truncate().unwrap();
    }

    // Zweite Verbindung: Sperre, darin die neue Regel „/blog/“, Freigabe nach 1,5 s.
    let (locked, is_locked) = mpsc::channel();
    let holder_path = path.clone();
    let holder = std::thread::spawn(move || {
        let other = CrawlFile::open(&holder_path, OpenMode::ReadWrite).unwrap();
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        write_rule(&other, "/blog/");
        locked.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        other.conn().execute_batch("COMMIT").unwrap();
        Instant::now()
    });
    is_locked.recv().unwrap();
    let run = env.run(&[
        "--load-crawl",
        path.to_str().unwrap(),
        "--export-tabs",
        "Internal:All",
        "--segment",
        "Shop",
        "--output-folder",
        "out",
        "--overwrite",
    ]);
    let ended = Instant::now();
    let released = holder.join().unwrap();
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        ended >= released,
        "die Kommandozeile endete erst nach der Freigabe"
    );

    let blog = internal_containing(&path, "/blog/");
    let (config, definitions, assigned) = snapshot(&path);
    assert_eq!(config, ["/blog/"], "Konfiguration enthält die neue Regel");
    assert_eq!(definitions, ["/blog/"], "Definitionen der Zuordnung");
    assert_eq!(assigned, blog, "Zuordnung nach der neuen Regel");
    let rows = common::read_csv(&env.out().join("internal_all_segment_shop.csv"));
    let exported: BTreeSet<String> = common::column(&rows, "Address").into_iter().collect();
    assert_eq!(exported, blog, "Export auf das Segment");
}
