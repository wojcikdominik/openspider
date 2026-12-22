//! Schema v11 auf Ebene der Crawl-Datei: Belege von Musterdeckel und Fallenwächter (01 CRAWL-152/153) mit der Sicht
//! `q_trap_evidence`, die Zähler aus CRAWL-156/157 im Manifest, Migration, Absturz und Reparatur.

mod store_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use os_model::{
    DiscoveryKind, ExtKey, ExtWrite, NoResponseReason, NotCrawledReason, PageWrite, SitemapId,
    SitemapKind, SitemapWrite, Timestamp, TrapEvidenceWrite, TrapRejection, TrapSignal, UrlId,
    UrlState, UrlUpdate, Value, WriteBatch,
};
use os_store::restrictions::{KEYS, SKIP_KEYS};
use os_store::{files, read_api, CrawlFile, CrawlSink, OpenMode, StorageProfile, SCHEMA_VERSION};
use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use store_common::*;

fn archive(version: u32) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../tests/fixtures/migrations/schema-v{version}/crawl.ospider"
    ))
}

/// Ein Leser ohne OpenSpider-Code.
fn plain_reader(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    read_api::manifest(&plain_reader(path))
        .unwrap()
        .into_iter()
        .collect()
}

/// Die Schlüssel aus CRAWL-156/157 in der Reihenfolge von [`SKIP_KEYS`].
fn skips(path: &Path) -> Vec<Option<String>> {
    let m = manifest(path);
    SKIP_KEYS.iter().map(|k| m[*k].clone()).collect()
}

fn at(second: u32) -> Timestamp {
    Timestamp::from_db(&format!("2026-12-22T10:00:{second:02}.000Z")).unwrap()
}

fn evidence(signal: TrapSignal, pattern: &str, admitted: u64, second: u32) -> TrapEvidenceWrite {
    let detail = json!({"counter_name": "monat", "n": admitted});
    TrapEvidenceWrite {
        signal,
        pattern: pattern.into(),
        admitted,
        detail: detail.as_object().unwrap().clone(),
        examples: (1..=7)
            .map(|i| format!("https://site.test/ä?monat={i}"))
            .collect(),
        first_seen_at: at(second),
    }
}

fn rejection(url: i64, signal: TrapSignal, pattern: &str) -> TrapRejection {
    TrapRejection {
        url: UrlId(url),
        signal,
        pattern: pattern.into(),
    }
}

fn rejected_url(id: i64, internal: bool, reason: NotCrawledReason) -> os_model::NewUrl {
    let mut u = new_url(id, internal);
    u.state = UrlState::Discovered;
    u.not_crawled_reason = Some(reason);
    u
}

fn end_with(state: &str) -> WriteBatch {
    WriteBatch {
        meta: vec![("state".into(), state.into())],
        ..WriteBatch::default()
    }
}

type Row = (String, String, i64, i64, i64, String, String, String);

fn rows(path: &Path) -> Vec<Row> {
    plain_reader(path)
        .prepare(
            "SELECT signal, pattern, braked, admitted, rejected, detail, examples, first_seen_at \
             FROM q_trap_evidence ORDER BY signal, pattern",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

// ---------------------------------------------------------------------------------------------------
// Migration

/// Definitionen aller Sichten und der Belegtabelle.
fn definitions(conn: &Connection) -> BTreeMap<String, String> {
    conn.prepare(
        "SELECT name, sql FROM sqlite_schema WHERE type = 'view' OR name = 'trap_evidence'",
    )
    .unwrap()
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

// spec: CRAWL-153, CRAWL-154, CRAWL-156, CRAWL-157, OUT-233, OUT-234
#[test]
fn every_older_schema_migrates_to_the_same_views_with_null_values() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = new_crawl(dir.path(), "neu.ospider", StorageProfile::Balanced);
    let expected = definitions(&plain_reader(&fresh));
    assert!(expected.contains_key("q_trap_evidence"));
    for version in 1..=10 {
        let path = dir.path().join(format!("v{version}.ospider"));
        std::fs::copy(archive(version), &path).unwrap();
        // Vor der Migration unverändert lesbar: Die Datei kennt weder Sicht noch Schlüssel.
        if version >= 3 {
            let conn = plain_reader(&path);
            assert!(!definitions(&conn).contains_key("q_trap_evidence"));
        }
        drop(CrawlFile::open(&path, OpenMode::ReadWrite).unwrap());

        let conn = plain_reader(&path);
        let user_version: u32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, SCHEMA_VERSION, "v{version}");
        assert_eq!(definitions(&conn), expected, "v{version}");
        read_api::check(&conn).unwrap();
        assert_eq!(read_api::describe_gaps(&conn).unwrap(), Vec::new());
        assert!(rows(&path).is_empty(), "v{version}: leere Belegsicht");
        let m = manifest(&path);
        assert_eq!(m["read_api_version"].as_deref(), Some("1"));
        assert_eq!(m["manifest_version"].as_deref(), Some("1"));
        for key in SKIP_KEYS.iter().chain(KEYS) {
            assert_eq!(m[*key], None, "v{version}: {key}");
        }
    }
}

// spec: CRAWL-154, CRAWL-156, OUT-233
#[test]
fn a_new_and_a_migrated_file_differ_only_in_null_values_until_the_next_end() {
    let dir = tempfile::tempdir().unwrap();
    // Dieselbe v10-Datei: einmal nur migriert, einmal danach beendet.
    let path = dir.path().join("v10.ospider");
    std::fs::copy(archive(10), &path).unwrap();
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let migrated: BTreeMap<_, _> = file.manifest().unwrap().into_iter().collect();
    file.set_meta("state", "Completed").unwrap();
    let ended: BTreeMap<_, _> = file.manifest().unwrap().into_iter().collect();
    assert_eq!(
        migrated.keys().collect::<Vec<_>>(),
        ended.keys().collect::<Vec<_>>()
    );
    for (key, value) in &ended {
        if migrated[key] != *value {
            assert_eq!(migrated[key], None, "{key}");
            assert!(
                KEYS.contains(&key.as_str()) || SKIP_KEYS.contains(&key.as_str()),
                "{key}"
            );
        }
    }
    assert!(SKIP_KEYS.iter().all(|k| ended[*k].as_deref() == Some("0")));
}

// spec: OUT-234
#[test]
fn the_new_view_is_described_without_gaps_and_locked_for_the_ai_query() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "neu.ospider", StorageProfile::Balanced);
    let conn = plain_reader(&path);
    assert_eq!(read_api::describe_gaps(&conn).unwrap(), Vec::new());
    let columns: Vec<(String, String)> = read_api::columns(&conn)
        .unwrap()
        .into_iter()
        .filter(|c| c.view == "q_trap_evidence")
        .map(|c| (c.column, c.sql_type))
        .collect();
    let expected = [
        ("signal", "TEXT"),
        ("pattern", "TEXT"),
        ("braked", "INTEGER"),
        ("admitted", "INTEGER"),
        ("rejected", "INTEGER"),
        ("detail", "TEXT"),
        ("examples", "TEXT"),
        ("first_seen_at", "TEXT"),
    ]
    .map(|(c, t)| (c.to_string(), t.to_string()));
    assert_eq!(columns, expected);
    assert!(rows(&path).is_empty());
    // Klärung 14 zu S4/S5: Adressen fremder Websites.
    assert!(read_api::VIEWS.contains(&"q_trap_evidence"));
    assert!(!read_api::AI_QUERY_VIEWS.contains(&"q_trap_evidence"));
}

// ---------------------------------------------------------------------------------------------------
// Belege

/// Zwei Muster mit Belegen: `cap` weist 3, 4 und 5 ab, `repeat` weist 6 ab, `level` hält nur fest.
fn write_evidence(path: &Path) {
    let mut sink = sink(path, StorageProfile::Balanced);
    let cap = "site.test/kalender?monat";
    let mut b = batch_with_urls([(1, true), (2, true)]);
    b.new_urls
        .extend([3, 4, 5].map(|id| rejected_url(id, true, NotCrawledReason::PatternCap)));
    b.new_urls
        .push(rejected_url(6, true, NotCrawledReason::TrapGuard));
    b.trap_evidence = vec![
        evidence(TrapSignal::Cap, cap, 2, 1),
        evidence(TrapSignal::Repeat, "site.test/a/b/", 3, 2),
        evidence(TrapSignal::Level, cap, 900, 3),
        // Dasselbe Muster unter einem zweiten Signal: ein eigener Beleg, in `trap_patterns` nur einmal gezählt.
        evidence(TrapSignal::Content, cap, 20, 4),
    ];
    b.trap_rejections = vec![
        rejection(3, TrapSignal::Cap, cap),
        rejection(4, TrapSignal::Cap, cap),
        rejection(5, TrapSignal::Cap, cap),
        rejection(6, TrapSignal::Repeat, "site.test/a/b/"),
    ];
    sink.write(b).unwrap();
    sink.finish().unwrap();
}

// spec: CRAWL-153, CRAWL-154
#[test]
fn the_view_shows_one_row_per_signal_and_pattern() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    write_evidence(&path);
    let rows = rows(&path);
    let short: Vec<_> = rows
        .iter()
        .map(|r| (r.0.as_str(), r.1.as_str(), r.2, r.3, r.4))
        .collect();
    let cap = "site.test/kalender?monat";
    assert_eq!(
        short,
        [
            ("cap", cap, 1, 2, 3),
            ("content", cap, 1, 20, 0),
            ("level", cap, 0, 900, 0),
            ("repeat", "site.test/a/b/", 1, 3, 1),
        ]
    );
    let detail: serde_json::Value = serde_json::from_str(&rows[0].5).unwrap();
    assert_eq!(detail, json!({"counter_name": "monat", "n": 2}));
    let examples: Vec<String> = serde_json::from_str(&rows[0].6).unwrap();
    assert_eq!(examples.len(), 5, "höchstens fünf Beispiele");
    assert_eq!(examples[0], "https://site.test/ä?monat=1");
    assert_eq!(rows[0].7, "2026-12-22T10:00:01+00:00");

    // Während `Running` NULL, am Ende aus der Datei gebildet.
    assert!(skips(&path).iter().all(Option::is_none));
    assert_eq!(manifest(&path)["trap_patterns"], None);
    let mut s = sink(&path, StorageProfile::Balanced);
    s.write(end_with("Completed")).unwrap();
    s.finish().unwrap();
    let m = manifest(&path);
    let get = |k: &str| m[k].as_deref();
    assert_eq!(get("discarded_pattern_cap"), Some("3"));
    assert_eq!(get("discarded_trap_guard"), Some("1"));
    assert_eq!(get("restricted"), Some("1"));
    let distinct: i64 = plain_reader(&path)
        .query_row(
            "SELECT count(DISTINCT pattern) FROM q_trap_evidence WHERE braked = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(get("trap_patterns"), Some(distinct.to_string().as_str()));
    assert_eq!(distinct, 2);
}

// spec: CRAWL-153, CRAWL-154
#[test]
fn a_url_that_is_crawled_later_or_rejected_elsewhere_leaves_the_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    write_evidence(&path);
    let mut s = sink(&path, StorageProfile::Balanced);
    s.write(WriteBatch {
        url_updates: vec![
            // 3 kommt doch in die Warteschlange, 4 wird später vom Wächter abgewiesen: Der neue Grund gilt.
            UrlUpdate::State {
                id: UrlId(3),
                state: UrlState::Queued,
                reason: None,
            },
            UrlUpdate::State {
                id: UrlId(4),
                state: UrlState::Discovered,
                reason: Some(NotCrawledReason::TrapGuard),
            },
        ],
        trap_rejections: vec![rejection(4, TrapSignal::Repeat, "site.test/a/b/")],
        ..end_with("Paused")
    })
    .unwrap();
    s.finish().unwrap();
    let rejected: Vec<_> = rows(&path).into_iter().map(|r| (r.0, r.4)).collect();
    let expected =
        [("cap", 1), ("content", 0), ("level", 0), ("repeat", 2)].map(|(s, n)| (s.to_string(), n));
    assert_eq!(rejected, expected);
    let m = manifest(&path);
    assert_eq!(m["discarded_pattern_cap"].as_deref(), Some("1"));
    assert_eq!(m["discarded_trap_guard"].as_deref(), Some("2"));
}

// spec: CRAWL-153
#[test]
fn a_second_evidence_updates_the_first_and_only_level_moves_the_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    let mut s = sink(&path, StorageProfile::Balanced);
    for (admitted, second) in [(10, 1), (50, 30)] {
        s.write(WriteBatch {
            trap_evidence: vec![
                evidence(TrapSignal::Cap, "site.test/liste/{n}", admitted, second),
                evidence(TrapSignal::Level, "site.test/liste/{n}", admitted, second),
            ],
            ..WriteBatch::default()
        })
        .unwrap();
    }
    s.finish().unwrap();
    let got: Vec<_> = rows(&path).into_iter().map(|r| (r.0, r.3, r.7)).collect();
    let expected = [
        ("cap", 50, "2026-12-22T10:00:01+00:00"),
        ("level", 50, "2026-12-22T10:00:30+00:00"),
    ]
    .map(|(s, n, t)| (s.to_string(), n, t.to_string()));
    assert_eq!(got, expected);
}

// ---------------------------------------------------------------------------------------------------
// Transaktion, Absturz, Reparatur

// spec: CRAWL-153, CRAWL-127
#[test]
fn a_rejection_without_evidence_rolls_the_whole_batch_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    let mut s = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([(1, true)]);
    b.trap_evidence = vec![evidence(TrapSignal::Cap, "site.test/a/{n}", 1, 1)];
    b.trap_rejections = vec![rejection(1, TrapSignal::Cap, "site.test/b/{n}")];
    let error = s.write(b).unwrap_err().to_string();
    assert!(error.contains("site.test/b/{n}"), "{error}");
    drop(s);
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(count(&file, "SELECT COUNT(*) FROM urls"), 0);
    assert_eq!(count(&file, "SELECT COUNT(*) FROM trap_evidence"), 0);
}

// spec: CRAWL-153, CRAWL-127
#[test]
fn after_a_crash_urls_and_their_evidence_are_both_there_or_both_missing() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    let mut s = sink(&path, StorageProfile::Balanced);
    s.write(batch_with_urls([(1, true)])).unwrap();
    let mut b = batch_with_urls([]);
    b.new_urls = vec![rejected_url(2, true, NotCrawledReason::PatternCap)];
    b.trap_evidence = vec![evidence(TrapSignal::Cap, "site.test/a/{n}", 1, 1)];
    b.trap_rejections = vec![rejection(2, TrapSignal::Cap, "site.test/a/{n}")];
    s.write(b).unwrap();

    // Absturz ohne Schließen: Datei und WAL, wie sie liegen, das WAL an jeder Seitengrenze abgeschnitten.
    let wal_of = |p: &Path| PathBuf::from(format!("{}-wal", p.display()));
    let main = std::fs::read(&path).unwrap();
    let wal = std::fs::read(wal_of(&path)).unwrap();
    let page_size = usize::try_from(u32::from_be_bytes(wal[8..12].try_into().unwrap())).unwrap();
    let frame = page_size + 24;
    let mut seen = [0; 2];
    for cut in (32..=wal.len()).step_by(frame) {
        let crashed = dir.path().join(format!("absturz-{cut}.ospider"));
        std::fs::write(&crashed, &main).unwrap();
        std::fs::write(wal_of(&crashed), &wal[..cut]).unwrap();
        let conn = Connection::open(&crashed).unwrap();
        let n = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        let urls = n("SELECT COUNT(*) FROM urls WHERE id = 2");
        assert_eq!(n("SELECT COUNT(*) FROM trap_evidence"), urls, "{cut}");
        let rejected = n("SELECT COALESCE(SUM(rejected), 0) FROM q_trap_evidence");
        assert_eq!(rejected, urls, "{cut}");
        seen[usize::try_from(urls).unwrap()] += 1;
    }
    assert!(
        seen[0] > 0 && seen[1] > 0,
        "beide Fälle kommen vor: {seen:?}"
    );
}

// spec: CRAWL-153, OUT-230
#[test]
fn a_repair_copy_keeps_the_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    write_evidence(&path);
    let report = files::repair_copy(&path).unwrap();
    assert_eq!(report.lost_rows(), 0);
    assert_eq!(rows(&report.repaired), rows(&path));
    assert_eq!(rows(&path).len(), 4);
}

// ---------------------------------------------------------------------------------------------------
// Externe Prüfungen und Ressourcengrenzen

fn without_response(id: i64, reason: NoResponseReason) -> PageWrite {
    let mut p = page(id, vec![]);
    p.fetch.status_code = 0;
    p.fetch.no_response_reason = Some(reason);
    p
}

// spec: CRAWL-156, CRAWL-157, CRAWL-154
#[test]
fn external_checks_and_skipped_resources_have_their_own_keys_and_do_not_restrict() {
    use NotCrawledReason as R;
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    let mut s = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([
        (1, true),
        (2, false), // geprüft
        (3, false), // keine Antwort: versucht, zählt
        (4, false), // per robots.txt gesperrt
        (5, false), // robots.txt nicht erreichbar
        (6, false), // robots.txt selbst
        (7, false), // Sitemap-Datei
        (8, false), // hreflang-Ziel aus einer Sitemap: eine gewöhnliche externe Prüfung
    ]);
    b.new_urls[5].discovered_via = DiscoveryKind::RobotsTxt;
    b.new_urls[6].discovered_via = DiscoveryKind::Sitemap;
    b.new_urls[7].discovered_via = DiscoveryKind::Sitemap;
    b.pages = vec![
        page(1, vec![]),
        page(2, vec![]),
        without_response(3, NoResponseReason::DnsLookupFailed),
        without_response(4, NoResponseReason::BlockedByRobots),
        without_response(5, NoResponseReason::BlockedByRobotsUnreachable),
        page(6, vec![]),
        page(7, vec![]),
        page(8, vec![]),
    ];
    b.sitemaps = vec![SitemapWrite {
        id: SitemapId(1),
        url: url_of(7, false),
        final_url: None,
        url_id: Some(UrlId(7)),
        parent: None,
        kind: SitemapKind::Urlset,
        entries: 0,
        invalid_entries: 0,
        size_bytes: 1,
        status_code: Some(200),
        depth: 0,
        found_via: "robots".into(),
        error: None,
        entry_urls: vec![],
        entry_meta: vec![],
        hreflang: vec![],
    }];
    b.new_urls.extend([
        rejected_url(20, false, R::ExternalBudget),
        // Eigener Host außerhalb des Startordners: intern gespeichert, im Budget (Klärung 1).
        rejected_url(21, true, R::ExternalBudget),
        // Dieselbe Adresse mit Fragment zählt nicht ein zweites Mal.
        rejected_url(22, false, R::ExternalBudget),
        rejected_url(23, false, R::ExternalNotChecked),
    ]);
    b.ext.push(ExtWrite {
        url: UrlId(22),
        key: ExtKey::from_static("crawl.fragment_base"),
        value: Value::Text(url_of(20, false)),
    });
    let kinds = ["images", "images", "images", "css", "css", "javascript"];
    for (id, kind) in (30..).zip(kinds) {
        b.new_urls.push(rejected_url(id, true, R::ResourceLimit));
        b.url_flags.push((
            UrlId(id),
            os_model::ext::FLAG_RESOURCE_LIMIT.to_string(),
            Some(kind.to_string()),
        ));
    }
    s.write(b).unwrap();
    s.finish().unwrap();
    assert!(skips(&path).iter().all(Option::is_none), "Running: NULL");

    let mut s = sink(&path, StorageProfile::Balanced);
    s.write(end_with("Completed")).unwrap();
    s.finish().unwrap();
    let expected = ["3", "2", "3", "2", "1", "0"].map(|v| Some(v.to_string()));
    assert_eq!(skips(&path), expected);
    let m = manifest(&path);
    // Keiner dieser Gründe gerät unter die Abweisungszähler (auch nicht als alte `url_limit`-Zeile).
    for key in KEYS.iter().filter(|k| k.starts_with("discarded_")) {
        assert_eq!(m[*key].as_deref(), Some("0"), "{key}");
    }
    assert_eq!(m["restricted"].as_deref(), Some("0"));

    // Eine übersprungene Ressource, die später doch abgerufen wird, zählt nicht mehr; ein neuer Lauf entfernt die Werte.
    let mut s = sink(&path, StorageProfile::Balanced);
    s.write(end_with("Running")).unwrap();
    s.finish().unwrap();
    assert!(skips(&path).iter().all(Option::is_none));
    let mut s = sink(&path, StorageProfile::Balanced);
    s.write(WriteBatch {
        pages: vec![page(30, vec![])],
        ..end_with("Paused")
    })
    .unwrap();
    s.finish().unwrap();
    assert_eq!(skips(&path)[2].as_deref(), Some("2"));
}

// spec: CRAWL-156, CRAWL-154, CRAWL-010, OUT-275
#[test]
fn checks_on_the_own_host_count_as_external_and_denied_targets_do_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "c.ospider", StorageProfile::Balanced);
    let mut s = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([
        (1, true),
        (2, true),  // eigener Host außerhalb des Startordners, geprüft und abgeschnitten
        (3, true),  // ebenso, per robots.txt gesperrt
        (4, false), // vom Zielschutz abgelehnt
        (5, false), // geprüft
    ]);
    for id in [2, 3] {
        b.url_flags.push((
            UrlId(id),
            os_model::ext::FLAG_EXTERNAL_CHECK.to_string(),
            None,
        ));
    }
    let mut html = page(2, vec![]);
    html.fetch.content_class = os_model::ContentClass::Html;
    b.pages = vec![
        page(1, vec![]),
        html,
        without_response(3, NoResponseReason::BlockedByRobots),
        without_response(4, NoResponseReason::BlockedPrivateTarget),
        page(5, vec![]),
    ];
    b.ext.push(ExtWrite {
        url: UrlId(2),
        key: ExtKey::from_static("crawl.truncated"),
        value: Value::Bool(true),
    });
    s.write(b).unwrap();
    s.write(end_with("Completed")).unwrap();
    s.finish().unwrap();
    assert_eq!(skips(&path)[0].as_deref(), Some("2"));
    let m = manifest(&path);
    assert_eq!(m["pages_truncated"].as_deref(), Some("0"));
    assert_eq!(m["restricted"].as_deref(), Some("0"));
}
