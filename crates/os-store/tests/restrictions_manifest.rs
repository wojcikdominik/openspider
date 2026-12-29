//! Abweisungszähler und Einschränkungen im Manifest (01 CRAWL-154, Schema v9) auf Ebene der Crawl-Datei: welche Zeilen
//! unter welchem Schlüssel zählen, wann die Werte entstehen und verschwinden, migrierte Dateien und das Nachtragen der
//! Flags. Die Crawls gegen die Testsite stehen in `os-engine/tests/abweisungszaehler.rs`.

mod store_common;

use std::collections::BTreeMap;
use std::path::Path;

use os_model::{
    ContentClass, CrawlConfig, DiscoveryKind, ExtKey, ExtWrite, NewUrl, NoResponseReason,
    NotCrawledReason, PageWrite, QueueOp, UrlId, UrlState, Value, WriteBatch,
};
use os_store::restrictions::{self, Restrictions, KEYS};
use os_store::{CrawlFile, CrawlSink, OpenMode, StorageProfile};
use store_common::*;

fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.manifest().unwrap().into_iter().collect()
}

/// Die CRAWL-154-Schlüssel des Manifests.
fn values(path: &Path) -> BTreeMap<String, Option<String>> {
    manifest(path)
        .into_iter()
        .filter(|(k, _)| KEYS.contains(&k.as_str()))
        .collect()
}

fn v(m: &BTreeMap<String, Option<String>>, key: &str) -> Option<String> {
    m.get(key)
        .unwrap_or_else(|| panic!("Schlüssel {key} fehlt"))
        .clone()
}

fn url(
    id: i64,
    path: &str,
    internal: bool,
    state: UrlState,
    reason: Option<NotCrawledReason>,
    depth: u32,
) -> NewUrl {
    let host = if internal { "site.test" } else { "other.test" };
    let url = format!("https://{host}{path}");
    NewUrl {
        id: UrlId(id),
        address: url.clone(),
        origin: format!("https://{host}"),
        url_length: u32::try_from(url.len()).unwrap(),
        url,
        is_internal: internal,
        in_tables: reason.is_none(),
        discovered_via: DiscoveryKind::Link,
        crawl_depth: Some(depth),
        folder_depth: u32::try_from(path.matches('/').count().saturating_sub(1)).unwrap(),
        state,
        not_crawled_reason: reason,
    }
}

fn rejected(id: i64, path: &str, internal: bool, reason: NotCrawledReason, depth: u32) -> NewUrl {
    url(
        id,
        path,
        internal,
        UrlState::Discovered,
        Some(reason),
        depth,
    )
}

fn blocked_page(id: i64, reason: NoResponseReason) -> PageWrite {
    let mut p = page(id, vec![]);
    p.fetch.status_code = 0;
    p.fetch.status = reason.status_text().to_string();
    p.fetch.no_response_reason = Some(reason);
    p.fetch.content_type = None;
    p.fetch.content_class = ContentClass::Unknown;
    p.fetch.robots_blocked = matches!(
        reason,
        NoResponseReason::BlockedByRobots | NoResponseReason::BlockedByRobotsUnreachable
    );
    p
}

fn fact(id: i64, key: &'static str, value: Value) -> ExtWrite {
    ExtWrite {
        url: UrlId(id),
        key: ExtKey::from_static(key),
        value,
    }
}

fn flag(id: i64, kind: &str) -> (UrlId, String, Option<String>) {
    (
        UrlId(id),
        os_model::ext::FLAG_URL_LIMIT.to_string(),
        Some(kind.to_string()),
    )
}

/// Eine Datei mit je einer bekannten Zahl von Zeilen je Grund, dazu Zeilen, die nicht zählen dürfen. Der letzte Batch setzt
/// `state` (ohne Zustand bleibt der Crawl `Running`).
fn write_mixed(path: &Path, state: Option<&str>) {
    CrawlFile::create(path, &init(11), StorageProfile::Balanced).unwrap();
    let mut sink = sink(path, StorageProfile::Balanced);
    use NotCrawledReason as R;
    let mut b = WriteBatch {
        new_urls: vec![
            url(1, "/", true, UrlState::Queued, None, 0),
            rejected(2, "/tief/", true, R::DepthLimit, 3),
            rejected(3, "/extern-tief", false, R::DepthLimit, 3),
            rejected(4, "/liste-kind", true, R::ListModeDepth, 1),
            rejected(5, "/liste-enkel", true, R::ListModeDepth, 2),
            rejected(6, "/kette-ende", true, R::RedirectLimit, 1),
            rejected(7, "/abmelden", true, R::SessionGuard, 1),
            rejected(8, "/a/b/c/", true, R::UrlLimit, 1),
            rejected(9, "/q?a=1&b=2&c=3", true, R::UrlLimit, 1),
            rejected(10, "/lang", true, R::UrlLimit, 1),
            rejected(11, "/nofollow", true, R::Nofollow, 1),
            rejected(12, "/ausgeschlossen", true, R::Excluded, 1),
            url(13, "/robots", true, UrlState::Queued, None, 1),
            url(14, "/robots-503", true, UrlState::Queued, None, 1),
            url(15, "/privat", true, UrlState::Queued, None, 1),
            url(16, "/robots-extern", false, UrlState::Queued, None, 1),
            url(17, "/gross", true, UrlState::Queued, None, 1),
            url(18, "/viele", true, UrlState::Queued, None, 1),
            url(19, "/wartet", true, UrlState::Queued, None, 1),
            url(20, "/wartet-extern", false, UrlState::Queued, None, 1),
            rejected(21, "/tief/#teil", true, R::DepthLimit, 3),
            url(22, "/bild.png", true, UrlState::Queued, None, 1),
            rejected(23, "/extern-lang", false, R::UrlLimit, 1),
        ],
        ..WriteBatch::default()
    };
    b.url_flags = vec![
        flag(8, os_model::ext::URL_LIMIT_FOLDER_DEPTH),
        flag(9, os_model::ext::URL_LIMIT_QUERY_PARAMS),
        flag(10, os_model::ext::URL_LIMIT_URL_LENGTH),
        flag(23, os_model::ext::URL_LIMIT_URL_LENGTH),
    ];
    b.pages = vec![
        page(1, vec![]),
        blocked_page(13, NoResponseReason::BlockedByRobots),
        blocked_page(14, NoResponseReason::BlockedByRobotsUnreachable),
        blocked_page(15, NoResponseReason::BlockedPrivateTarget),
        blocked_page(16, NoResponseReason::BlockedByRobots),
        page(17, vec![]),
        page(18, vec![]),
        {
            let mut img = page(22, vec![]);
            img.fetch.content_type = Some("image/png".into());
            img.fetch.content_class = ContentClass::Images;
            img
        },
    ];
    b.ext = vec![
        fact(1, "crawl.truncated", Value::Bool(false)),
        fact(1, "crawl.links_truncated", Value::Bool(false)),
        fact(17, "crawl.truncated", Value::Bool(true)),
        fact(18, "crawl.links_truncated", Value::Bool(true)),
        fact(
            21,
            "crawl.fragment_base",
            Value::Text("https://site.test/tief/".into()),
        ),
        fact(22, "crawl.truncated", Value::Bool(true)),
    ];
    for id in [19, 20] {
        b.queue.push(QueueOp::Push {
            id: UrlId(id),
            seq: u64::try_from(id).unwrap(),
            depth: Some(1),
            priority: 0,
        });
    }
    sink.write(b).unwrap();
    if let Some(state) = state {
        sink.write(WriteBatch {
            meta: vec![
                ("state".into(), state.into()),
                ("end_reason".into(), "queue_empty".into()),
            ],
            ..WriteBatch::default()
        })
        .unwrap();
    }
    sink.finish().unwrap();
}

fn expected_mixed() -> Restrictions {
    Restrictions {
        queue_remaining: 1,
        discarded_depth_limit: 2,
        discarded_folder_depth: 1,
        discarded_query_params: 1,
        discarded_url_length: 1,
        discarded_redirect_limit: 1,
        discarded_pattern_cap: 0,
        discarded_trap_guard: 0,
        discarded_session_guard: 1,
        blocked_robots_unreachable: 1,
        pages_truncated: 1,
        pages_links_capped: 1,
        hosts_given_up: Some(0),
        blocked_robots: 1,
        blocked_private_target: 1,
        trap_patterns: 0,
    }
}

fn as_manifest(r: &Restrictions) -> BTreeMap<String, Option<String>> {
    r.entries()
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
}

// spec: CRAWL-154
#[test]
fn every_reason_counts_distinct_internal_urls_that_were_not_fetched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gemischt.ospider");
    write_mixed(&path, Some("Completed"));
    let expected = expected_mixed();
    assert!(expected.restricted());
    let m = values(&path);
    assert_eq!(m, as_manifest(&expected));
    assert_eq!(v(&m, "restricted").as_deref(), Some("1"));
    // Kein Host wurde aufgegeben (CRAWL-149), die S4-Werte sind gesetzt und 0.
    for key in [
        "hosts_given_up",
        "discarded_pattern_cap",
        "discarded_trap_guard",
        "trap_patterns",
    ] {
        assert_eq!(v(&m, key).as_deref(), Some("0"), "{key}");
    }
    // Zustand, Endgrund und Vollständigkeit bleiben, wie OUT-233 sie bildet.
    let all = manifest(&path);
    assert_eq!(v(&all, "completeness").as_deref(), Some("complete"));
    assert_eq!(v(&all, "manifest_version").as_deref(), Some("1"));
    assert_eq!(v(&all, "read_api_version").as_deref(), Some("1"));
    // Dieselben Werte direkt aus der Datei.
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(restrictions::compute(file.conn()).unwrap(), expected);
}

// spec: CRAWL-154
#[test]
fn the_values_are_null_while_running_and_formed_at_pause_and_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lauf.ospider");
    write_mixed(&path, None);
    let running = values(&path);
    assert_eq!(running.len(), KEYS.len());
    assert!(running.values().all(Option::is_none), "{running:?}");

    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    file.set_meta("state", "Paused").unwrap();
    drop(file);
    assert_eq!(values(&path), as_manifest(&expected_mixed()));

    // Ein neuer Lauf entfernt die Werte aus der Datei, nicht nur aus der Sicht.
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    file.set_meta("state", "Running").unwrap();
    let stored: i64 = file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM crawl_meta WHERE key IN ('queue_remaining', 'restricted', 'blocked_robots')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, 0);
    drop(file);
    assert!(values(&path).values().all(Option::is_none));

    // Stoppen ohne Engine (Engine und App setzen den Zustand über `set_meta`) bildet sie wieder.
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    file.set_meta("state", "Completed").unwrap();
    file.set_meta("end_reason", "stopped").unwrap();
    drop(file);
    assert_eq!(values(&path), as_manifest(&expected_mixed()));
    assert_eq!(
        v(&manifest(&path), "completeness").as_deref(),
        Some("stopped")
    );
}

// spec: CRAWL-154
#[test]
fn a_crawl_without_any_restriction_has_zeros_and_restricted_0() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("frei.ospider");
    CrawlFile::create(&path, &init(12), StorageProfile::Balanced).unwrap();
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([(1, true), (2, true), (3, false)]);
    b.pages = vec![
        page(1, vec![hyperlink(2, 0)]),
        page(2, vec![hyperlink(3, 0)]),
        page(3, vec![]),
    ];
    b.meta = vec![
        ("state".into(), "Completed".into()),
        ("end_reason".into(), "queue_empty".into()),
    ];
    sink.write(b).unwrap();
    sink.finish().unwrap();
    let m = values(&path);
    for key in KEYS {
        assert_eq!(v(&m, key).as_deref(), Some("0"), "{key}");
    }
}

// spec: CRAWL-154
#[test]
fn only_the_gap_keys_set_restricted() {
    let gap_free = Restrictions {
        blocked_robots: 5,
        blocked_private_target: 3,
        trap_patterns: 0,
        ..Restrictions::default()
    };
    assert!(!gap_free.restricted());
    for setter in [
        |r: &mut Restrictions| r.queue_remaining = 1,
        |r: &mut Restrictions| r.discarded_depth_limit = 1,
        |r: &mut Restrictions| r.discarded_folder_depth = 1,
        |r: &mut Restrictions| r.discarded_query_params = 1,
        |r: &mut Restrictions| r.discarded_url_length = 1,
        |r: &mut Restrictions| r.discarded_redirect_limit = 1,
        |r: &mut Restrictions| r.discarded_pattern_cap = 1,
        |r: &mut Restrictions| r.discarded_trap_guard = 1,
        |r: &mut Restrictions| r.discarded_session_guard = 1,
        |r: &mut Restrictions| r.blocked_robots_unreachable = 1,
        |r: &mut Restrictions| r.pages_truncated = 1,
        |r: &mut Restrictions| r.pages_links_capped = 1,
        |r: &mut Restrictions| r.hosts_given_up = Some(1),
    ] {
        let mut r = gap_free.clone();
        setter(&mut r);
        assert!(r.restricted(), "{r:?}");
    }
}

// spec: CRAWL-154
#[test]
fn a_rejected_url_fetched_later_or_requeued_no_longer_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spaeter.ospider");
    write_mixed(&path, None);
    let mut sink = sink(&path, StorageProfile::Balanced);
    // /tief/ (2) wird über einen kürzeren Weg doch abgerufen, /kette-ende (6) wieder eingereiht.
    let mut b = WriteBatch {
        pages: vec![page(2, vec![])],
        url_updates: vec![os_model::UrlUpdate::State {
            id: UrlId(6),
            state: UrlState::Queued,
            reason: None,
        }],
        queue: vec![QueueOp::Push {
            id: UrlId(6),
            seq: 99,
            depth: Some(1),
            priority: 0,
        }],
        ..WriteBatch::default()
    };
    b.meta = vec![("state".into(), "Paused".into())];
    sink.write(b).unwrap();
    sink.finish().unwrap();
    let mut expected = expected_mixed();
    expected.discarded_depth_limit -= 1;
    expected.discarded_redirect_limit -= 1;
    expected.queue_remaining += 1;
    assert_eq!(values(&path), as_manifest(&expected));
}

// spec: CRAWL-154
#[test]
fn a_new_fetch_without_truncation_removes_the_flag() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("neu.ospider");
    write_mixed(&path, Some("Completed"));
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut again = page(17, vec![]);
    again.replace = true;
    let mut capped = page(18, vec![]);
    capped.replace = true;
    sink.write(WriteBatch {
        pages: vec![again, capped],
        // 17 liefert den Zusatzfakt jetzt falsch, 18 gar nicht mehr (Neuabruf ohne Antwortfakten).
        ext: vec![fact(17, "crawl.truncated", Value::Bool(false))],
        meta: vec![("state".into(), "Completed".into())],
        ..WriteBatch::default()
    })
    .unwrap();
    sink.finish().unwrap();
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let flags: i64 = file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM url_flags WHERE url_id IN (17, 18) AND flag IN ('body_truncated', 'links_capped')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(flags, 0);
    drop(file);
    let m = values(&path);
    assert_eq!(v(&m, "pages_truncated").as_deref(), Some("0"));
    assert_eq!(v(&m, "pages_links_capped").as_deref(), Some("0"));
}

// spec: CRAWL-154
#[test]
fn url_limit_rows_without_flag_take_their_limit_from_the_url_and_the_configuration() {
    let mut limits = CrawlConfig::default().limits;
    limits.max_folder_depth = Some(1);
    limits.max_query_params = Some(1);
    limits.max_url_length = 40;
    let kind = |url: &str, depth: i64| restrictions::legacy_url_limit_kind(&limits, url, depth);
    assert_eq!(kind("https://site.test/a/b/", 2), Some("folder_depth"));
    // Reihenfolge der Prüfung: Ordnertiefe vor Parameterzahl vor Länge.
    assert_eq!(
        kind("https://site.test/a/b/?x=1&y=2", 2),
        Some("folder_depth")
    );
    assert_eq!(
        kind("https://site.test/q?a=1&&b=2", 0),
        Some("query_params")
    );
    assert_eq!(kind("https://site.test/q?a=1#x&y", 0), None);
    assert_eq!(
        kind("https://site.test/xxxxxxxxxxxxxxxxxxxxxxxxxxx", 0),
        Some("url_length")
    );
    assert_eq!(kind("https://site.test/kurz", 0), None);

    // In einer Datei: Zeilen ohne Flag (wie aus einem vor Schema 9 begonnenen Crawl) zählen nach der Konfiguration.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alt.ospider");
    let mut init = init(13);
    init.config.limits = limits.clone();
    CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    let mut sink = sink(&path, StorageProfile::Balanced);
    use NotCrawledReason as R;
    let b = WriteBatch {
        new_urls: vec![
            url(1, "/", true, UrlState::Queued, None, 0),
            rejected(2, "/a/b/", true, R::UrlLimit, 1),
            rejected(3, "/q?a=1&b=2", true, R::UrlLimit, 1),
            rejected(4, "/xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", true, R::UrlLimit, 1),
            rejected(5, "/kurz", true, R::UrlLimit, 1),
        ],
        pages: vec![page(1, vec![])],
        meta: vec![("state".into(), "Completed".into())],
        ..WriteBatch::default()
    };
    sink.write(b).unwrap();
    sink.finish().unwrap();
    let m = values(&path);
    assert_eq!(v(&m, "discarded_folder_depth").as_deref(), Some("1"));
    assert_eq!(v(&m, "discarded_query_params").as_deref(), Some("1"));
    assert_eq!(v(&m, "discarded_url_length").as_deref(), Some("1"));
}

// spec: CRAWL-154
#[test]
fn migrated_files_of_every_older_schema_have_all_keys_null() {
    let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/migrations");
    let dir = tempfile::tempdir().unwrap();
    let mut sources: Vec<_> = (1..=8)
        .map(|n| archive.join(format!("schema-v{n}/crawl.ospider")))
        .collect();
    // Echte Dateien: ein pausierter M1-Crawl (Schema 2) und ein abgeschlossener Crawl von 1.1.1 (Schema 6).
    sources.push(fixture_dir().join("schema-v2.ospider"));
    sources.push(fixture_dir().join("schema-v6-html.ospider"));
    for (i, source) in sources.iter().enumerate() {
        let path = dir.path().join(format!("alt-{i}.ospider"));
        std::fs::copy(source, &path).unwrap();
        drop(CrawlFile::open(&path, OpenMode::ReadWrite).unwrap());
        let m = values(&path);
        assert_eq!(m.len(), KEYS.len(), "{}", source.display());
        assert!(
            m.values().all(Option::is_none),
            "{}: {m:?}",
            source.display()
        );
    }
}

// spec: CRAWL-154
#[test]
fn the_migration_carries_truncation_facts_over_into_flags() {
    let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/migrations");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v8.ospider");
    std::fs::copy(archive.join("schema-v8/crawl.ospider"), &path).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO url_ext (url_id, key, v_int, change_seq) VALUES (1, 'crawl.truncated', 1, 1);
             INSERT INTO url_ext (url_id, key, v_int, change_seq) VALUES (2, 'crawl.truncated', 0, 1);
             INSERT INTO url_ext (url_id, key, v_int, change_seq) VALUES (2, 'crawl.links_truncated', 1, 1);",
        )
        .unwrap();
    }
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT url_id, flag FROM url_flags WHERE flag IN ('body_truncated', 'links_capped') ORDER BY 1, 2")
        .unwrap();
    let flags: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        flags,
        vec![
            (1, "body_truncated".to_string()),
            (2, "links_capped".to_string())
        ]
    );
}

// spec: CRAWL-149
// spec: CRAWL-154
#[test]
fn given_up_hosts_count_while_their_urls_have_no_response() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("aufgegeben.ospider");
    CrawlFile::create(&path, &init(14), StorageProfile::Balanced).unwrap();
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut answered = url(2, "/", true, UrlState::Queued, None, 1);
    answered.url = "http://wieder.test/".into();
    answered.address = answered.url.clone();
    answered.origin = "http://wieder.test".into();
    let event = |host: &str, code: &str| os_model::CrawlEvent {
        at: os_model::Timestamp::UNIX_EPOCH,
        kind: "warn".into(),
        code: code.into(),
        message: format!(
            "Host {host}: nach 300 s Pause aufgegeben; 1 URLs ohne Antwort gespeichert"
        ),
    };
    let b = WriteBatch {
        new_urls: vec![
            url(1, "/", true, UrlState::Queued, None, 0),
            answered,
            url(3, "/", false, UrlState::Queued, None, 1),
        ],
        pages: vec![
            blocked_page(1, NoResponseReason::ConnectionRefused),
            page(2, vec![]),
            blocked_page(3, NoResponseReason::ConnectionRefused),
        ],
        events: vec![
            event("site.test", restrictions::HOST_ABANDONED),
            event("site.test", restrictions::HOST_ABANDONED),
            event("wieder.test", restrictions::HOST_ABANDONED),
            event("other.test", restrictions::HOST_ABANDONED),
        ],
        meta: vec![("state".into(), "Completed".into())],
        ..WriteBatch::default()
    };
    sink.write(b).unwrap();
    sink.finish().unwrap();
    let m = values(&path);
    // Doppelte Ereignisse, ein inzwischen antwortender und ein externer Host zählen nicht.
    assert_eq!(v(&m, "hosts_given_up").as_deref(), Some("1"));
    assert_eq!(v(&m, "restricted").as_deref(), Some("1"));
}
