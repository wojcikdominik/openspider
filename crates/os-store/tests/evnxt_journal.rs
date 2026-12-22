//! EV-00: Verlauf und Journal der Uploads an evnxt in den dauerhaften Verwaltungsdaten.
mod store_common;
use std::path::Path;

use os_model::evnxt::{
    Account, FailReason, IdempotencyKey, UploadManifest, UploadRequest, UploadState, Website,
};
use os_model::{CrawlId, CrawlState, Timestamp};
use os_store::registry::evnxt::{EvnxtJournal, JournalEntry, SendWish};
use os_store::registry::{self, Manager};
use os_store::{CrawlFile, StorageProfile, StoreError};
use store_common::*;

fn at(minute: u32) -> Timestamp {
    Timestamp::from_db(&format!("2026-12-22T10:{minute:02}:00.000Z")).unwrap()
}

fn crawl(dir: &Path, seed: u64) -> CrawlId {
    let init = init(seed);
    let file = CrawlFile::create(
        &registry::path_for(dir, &init.crawl_id),
        &init,
        StorageProfile::Balanced,
    )
    .unwrap();
    file.set_meta("state", CrawlState::Completed.as_str())
        .unwrap();
    init.crawl_id
}

fn entry(crawl_id: CrawlId, account: &str, content: &str, minute: u32) -> JournalEntry {
    JournalEntry::new(
        IdempotencyKey::new(),
        &Account {
            id: account.into(),
            name: format!("Konto {account}"),
        },
        &Website {
            id: "w1".into(),
            name: None,
            domain: "example.org".into(),
            uploads_allowed: true,
            quota: None,
        },
        UploadRequest {
            encoding: "zstd".into(),
            unpacked_bytes: 100,
            size_bytes: 10,
            sha256: "aa".into(),
            content_sha256: content.into(),
            scope: "evnxt".into(),
            manifest: UploadManifest {
                format: "ospider".into(),
                read_api_version: 1,
                schema_version: 9,
                app_version: "1.2.0".into(),
                crawl_id,
                start_url: "https://example.org/".into(),
                final_url: None,
                started_at: at(0),
                finished_at: at(1),
                url_count: 3,
                state: "Completed".into(),
            },
        },
        std::env::temp_dir().join("kopie.ospider.zst"),
        at(minute),
    )
}

// spec: CLOUD-012
// spec: CLOUD-013
#[test]
fn journal_survives_restart_and_loss_of_the_metadata_index() {
    let dir = tempfile::tempdir().unwrap();
    let id = crawl(dir.path(), 1);
    drop(Manager::open(dir.path()).unwrap());
    let mut e = entry(id, "a", "c1", 1);
    {
        let mut j = EvnxtJournal::open(dir.path()).unwrap();
        j.put(&e).unwrap();
        e.upload_id = Some("u1".into());
        e.part_bytes = Some(8_000_000);
        e.expires_at = Some(at(59));
        e.state = Some(UploadState::Announced);
        e.confirmed_parts.insert(1);
        j.put(&e).unwrap();
        j.confirm_part(&e.key, 3, at(2)).unwrap();
        j.confirm_part(&e.key, 3, at(2)).unwrap();
        assert!(j.confirm_part(&IdempotencyKey::new(), 1, at(2)).is_err());
    }
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(dir.path().join(format!(".index.sqlite{suffix}")));
    }
    assert_eq!(
        Manager::open(dir.path())
            .unwrap()
            .list()
            .unwrap()
            .crawls
            .len(),
        1
    );
    let j = EvnxtJournal::open(dir.path()).unwrap();
    e.confirmed_parts.insert(3);
    e.updated_at = at(2);
    assert_eq!(j.get(&e.key).unwrap(), Some(e.clone()));
    assert_eq!(j.unfinished().unwrap(), vec![e]);
}

// Eine Verwaltungsdatei von 1.1 (Stand 0) wird ergänzt; Projekte und Speicherorte bleiben.
// spec: CLOUD-013
#[test]
fn an_existing_registry_is_migrated_once_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".registry.sqlite");
    let version_0 = |path: &Path| {
        let old = rusqlite::Connection::open(path).unwrap();
        old.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE projects(id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, locked INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE locations(path TEXT PRIMARY KEY);
             INSERT INTO projects VALUES ('p','Kunde',1);",
        )
        .unwrap();
    };
    version_0(&path);
    for _ in 0..2 {
        let projects = Manager::open(dir.path()).unwrap().projects().unwrap();
        assert_eq!(projects.len(), 1);
        assert!(projects[0].locked);
        let conn = rusqlite::Connection::open(&path).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
    }
    // Gleichzeitiges erstes Öffnen: Jede Verbindung kommt durch, die Tabelle entsteht einmal.
    let fresh = tempfile::tempdir().unwrap();
    version_0(&fresh.path().join(".registry.sqlite"));
    std::thread::scope(|s| {
        let opened: Vec<_> = (0..4)
            .map(|_| s.spawn(|| EvnxtJournal::open(fresh.path()).map(|_| ())))
            .collect();
        for o in opened {
            o.join().unwrap().unwrap();
        }
    });
}

// spec: CLOUD-014
#[test]
fn history_has_one_entry_per_crawl_and_keeps_the_previous_report_until_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (crawl(dir.path(), 1), crawl(dir.path(), 2));
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let mut old = entry(a, "a", "c1", 1);
    old.state = Some(UploadState::Ready);
    old.counted = true;
    old.package = None;
    j.put(&old).unwrap();
    j.put(&entry(b, "a", "c9", 2)).unwrap();
    let mut new = entry(a, "a", "c2", 3);
    new.state = Some(UploadState::Failed);
    new.reason = Some(FailReason::Unknown("neuer_grund".into()));
    new.detail = Some("Meldung".into());
    new.package = None;
    j.put(&new).unwrap();

    let h = j.history().unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].current, new);
    assert_eq!(
        h[0].previous_ready.as_ref().map(|e| e.key),
        Some(old.key),
        "gescheiterte neue Fassung: vorige Auswertung bleibt erreichbar"
    );
    assert!(h[1].previous_ready.is_none());
    assert!(j.is_counted("a", "w1", &a).unwrap());
    assert!(!j.is_counted("a", "w1", &b).unwrap());
    assert!(!j.is_counted("a", "w2", &a).unwrap());
    assert!(!j.is_counted("anderes", "w1", &a).unwrap());

    new.state = Some(UploadState::Ready);
    j.put(&new).unwrap();
    old.gone = true;
    j.put(&old).unwrap();
    let h = j.history().unwrap();
    assert!(h[0].previous_ready.is_none());
    assert!(j.for_crawl(&a).unwrap()[1].gone);
}

// spec: CLOUD-014
#[test]
fn unchanged_content_is_found_only_for_the_same_account_and_website() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let mut e = entry(init(1).crawl_id, "a", "c1", 1);
    j.put(&e).unwrap();
    assert!(j.find_content("a", "w1", "c1").unwrap().is_none());
    for (state, found) in [
        (UploadState::Announced, false),
        (UploadState::Received, true),
        (UploadState::Failed, false),
        (UploadState::Ready, true),
    ] {
        e.state = Some(state);
        j.put(&e).unwrap();
        assert_eq!(j.find_content("a", "w1", "c1").unwrap().is_some(), found);
    }
    assert!(j.find_content("b", "w1", "c1").unwrap().is_none());
    assert!(j.find_content("a", "w2", "c1").unwrap().is_none());
    assert!(j.find_content("a", "w1", "c2").unwrap().is_none());
    e.gone = true;
    j.put(&e).unwrap();
    assert!(j.find_content("a", "w1", "c1").unwrap().is_none());
}

// spec: CLOUD-013
// spec: CLOUD-012
#[test]
fn deleting_a_crawl_removes_its_history_but_not_a_running_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (crawl(dir.path(), 1), crawl(dir.path(), 2));
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let mut done = entry(a, "a", "c1", 1);
    done.state = Some(UploadState::Ready);
    done.package = None;
    j.put(&done).unwrap();
    let mut other = done.clone();
    other.key = IdempotencyKey::new();
    other.request.manifest.crawl_id = b;
    j.put(&other).unwrap();
    let mut running = entry(a, "a", "c2", 2);
    running.state = Some(UploadState::Announced);
    j.put(&running).unwrap();

    Manager::open(dir.path())
        .unwrap()
        .delete(&a, at(5))
        .unwrap();
    assert!(j.get(&done.key).unwrap().is_none());
    assert_eq!(j.unfinished().unwrap(), vec![running.clone()]);
    let h = j.history().unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].current.key, other.key);

    running.state = Some(UploadState::Received);
    running.package = None;
    running.confirmed_parts.insert(1);
    j.put(&running).unwrap();
    assert!(j.get(&running.key).unwrap().is_none());
    j.remove(&other.key).unwrap();
    j.remove(&other.key).unwrap();
    assert!(j.history().unwrap().is_empty());
}

// spec: CLOUD-012
#[test]
fn ids_that_would_leave_the_path_are_not_stored() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let good = entry(init(1).crawl_id, "a", "c1", 1);
    j.put(&good).unwrap();
    for bad in [".\t.", "..", "a/b", ""] {
        let mut e = good.clone();
        e.upload_id = Some(bad.into());
        assert!(matches!(j.put(&e), Err(StoreError::InvalidInput(_))));
        let mut e = good.clone();
        e.website_id = bad.into();
        assert!(matches!(j.put(&e), Err(StoreError::InvalidInput(_))));
    }
    assert_eq!(j.get(&good.key).unwrap(), Some(good));
}

// spec: CLOUD-012
#[test]
fn part_checksums_are_computed_from_a_range_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x");
    std::fs::write(&path, b"--hello").unwrap();
    assert_eq!(
        os_store::meta::sha256_range(&path, 2, 5).unwrap(),
        os_store::meta::sha256_hex("hello")
    );
    assert!(os_store::meta::sha256_range(&path, 2, 6).is_err());
}

fn wish(crawl_id: CrawlId, minute: u32, error: Option<&str>) -> SendWish {
    SendWish {
        crawl_id,
        website_id: "w1".into(),
        requested_at: at(minute),
        error_code: error.map(Into::into),
    }
}

// spec: CLOUD-015
#[test]
fn a_wish_to_send_needs_no_journal_entry_and_ends_with_the_crawl() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (crawl(dir.path(), 1), crawl(dir.path(), 2));
    let j = EvnxtJournal::open(dir.path()).unwrap();
    j.put_wish(&wish(a, 1, None)).unwrap();
    j.put_wish(&wish(b, 2, Some("quota_exhausted"))).unwrap();
    j.put_wish(&wish(a, 3, Some("connection_failed"))).unwrap();
    assert!(j.history().unwrap().is_empty());
    let reopened = EvnxtJournal::open(dir.path()).unwrap();
    assert_eq!(
        reopened.wishes().unwrap(),
        [
            wish(a, 3, Some("connection_failed")),
            wish(b, 2, Some("quota_exhausted"))
        ]
    );
    Manager::open(dir.path())
        .unwrap()
        .delete(&a, at(5))
        .unwrap();
    assert_eq!(j.wishes().unwrap().len(), 1);
    let other = SendWish {
        website_id: "w2".into(),
        ..wish(b, 2, None)
    };
    j.put_wish(&other).unwrap();
    assert_eq!(j.wishes().unwrap().len(), 2, "je Website einer");
    j.remove_wish(&b, "w1").unwrap();
    j.remove_wish(&b, "w1").unwrap();
    assert_eq!(j.wishes().unwrap(), [other]);
    j.remove_wish(&b, "w2").unwrap();
    assert!(j.wishes().unwrap().is_empty());
}

// spec: CLOUD-015
#[test]
fn a_transferred_upload_fulfils_the_wish_but_not_a_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let a = crawl(dir.path(), 1);
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let elsewhere = SendWish {
        website_id: "w2".into(),
        ..wish(a, 1, None)
    };
    j.put_wish(&elsewhere).unwrap();
    j.put_wish(&wish(a, 1, None)).unwrap();
    // Vor der ersten Antwort des Dienstes steht die Domain im Vermerk.
    let by_domain = SendWish {
        website_id: "example.org".into(),
        ..wish(a, 1, None)
    };
    j.put_wish(&by_domain).unwrap();
    let mut e = entry(a, "a", "c1", 2);
    e.state = Some(UploadState::Announced);
    j.put(&e).unwrap();
    assert_eq!(j.wishes().unwrap().len(), 3, "noch nicht übertragen");
    e.state = Some(UploadState::Received);
    j.put(&e).unwrap();
    assert_eq!(j.wishes().unwrap(), [elsewhere]);
    j.put_wish(&wish(a, 3, Some("connection_failed"))).unwrap();
    e.state = Some(UploadState::Ready);
    j.put(&e).unwrap();
    assert_eq!(j.wishes().unwrap().len(), 2, "Wunsch nach diesem Upload");
}

// spec: CLOUD-013
#[test]
fn the_same_crawl_has_its_own_entry_and_count_per_website() {
    let dir = tempfile::tempdir().unwrap();
    let id = crawl(dir.path(), 1);
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let mut sent = |website: &str, content: &str, minute, state| {
        let mut e = entry(id, "a", content, minute);
        e.website_id = website.into();
        e.package = None;
        e.state = Some(state);
        e.counted = true;
        j.put(&e).unwrap();
        e
    };
    let a = sent("w1", "c1", 1, UploadState::Ready);
    let b = sent("w2", "c1", 2, UploadState::Ready);
    let a2 = sent("w1", "c2", 3, UploadState::Failed);
    let history = j.history().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!((&history[0].current, &history[1].current), (&a2, &b));
    assert_eq!(history[0].previous_ready.as_ref(), Some(&a));
    assert_eq!(history[1].previous_ready, None);
    assert_eq!(j.for_website("a", "w1", &id).unwrap(), [a2, a.clone()]);
    assert!(j.for_website("b", "w1", &id).unwrap().is_empty());

    // Scheitern alle Fassungen einer Website, ist der Crawl nur dort nicht mehr gezählt.
    assert!(j.is_counted("a", "w1", &id).unwrap());
    let mut failed = a;
    failed.state = Some(UploadState::Failed);
    j.put(&failed).unwrap();
    assert!(!j.is_counted("a", "w1", &id).unwrap());
    assert!(j.is_counted("a", "w2", &id).unwrap());
}
