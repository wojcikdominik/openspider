// acceptance: independent
//! Unabhängige Abnahmetests zu Journal und Verlauf der Uploads (EV-00), nur aus `docs/spec/12-evnxt.md`
//! (CLOUD-012 „Journal“, CLOUD-013 „Ablage“, CLOUD-014 mit der Zählung aus Abschnitt F).
mod store_common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use os_model::evnxt::{
    Account, FailReason, IdempotencyKey, UploadManifest, UploadRequest, UploadState, Website,
};
use os_model::{CrawlId, CrawlState, Timestamp};
use os_store::registry::evnxt::{EvnxtJournal, JournalEntry};
use os_store::registry::{self, Manager};
use os_store::{CrawlFile, StorageProfile};
use store_common::init;

fn at(minute: u32) -> Timestamp {
    Timestamp::from_db(&format!("2026-12-22T10:{minute:02}:00.000Z")).unwrap()
}

fn account(id: &str) -> Account {
    Account {
        id: id.into(),
        name: format!("Konto {id}"),
    }
}

fn website(id: &str) -> Website {
    Website {
        id: id.into(),
        name: Some(id.into()),
        domain: format!("{id}.test"),
        uploads_allowed: true,
        quota: None,
    }
}

fn request(crawl: CrawlId, content: char) -> UploadRequest {
    UploadRequest {
        encoding: "zstd".into(),
        unpacked_bytes: 40,
        size_bytes: 20_000_000,
        sha256: "a".repeat(64),
        content_sha256: content.to_string().repeat(64),
        scope: "evnxt".into(),
        manifest: UploadManifest {
            format: "ospider".into(),
            read_api_version: 1,
            schema_version: 9,
            app_version: "1.2.0".into(),
            crawl_id: crawl,
            start_url: "https://site.test/".into(),
            final_url: None,
            started_at: at(0),
            finished_at: at(1),
            url_count: 5,
            state: "Completed".into(),
        },
    }
}

fn entry(acc: &str, site: &str, crawl: CrawlId, content: char, minute: u32) -> JournalEntry {
    JournalEntry::new(
        IdempotencyKey::new(),
        &account(acc),
        &website(site),
        request(crawl, content),
        PathBuf::from("/tmp/kopie.zst"),
        at(minute),
    )
}

/// Abgeschlossener Upload ohne lokale Kopie.
fn done(mut e: JournalEntry, id: &str, state: UploadState, counted: bool) -> JournalEntry {
    e.upload_id = Some(id.into());
    e.state = Some(state);
    e.counted = counted;
    e.package = None;
    e
}

fn crawl(dir: &Path, seed: u64) -> (CrawlId, PathBuf) {
    let init = init(seed);
    let path = registry::path_for(dir, &init.crawl_id);
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    file.set_meta("state", CrawlState::Completed.as_str())
        .unwrap();
    (init.crawl_id, path)
}

// spec: CLOUD-012
// acceptance: independent
#[test]
fn everything_needed_to_resume_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let id = init(1).crawl_id;
    let mut e = entry("acc-1", "w1", id, 'c', 2);
    {
        // Vor der Anmeldung.
        let mut j = EvnxtJournal::open(dir.path()).unwrap();
        j.put(&e).unwrap();
    }
    {
        let j = EvnxtJournal::open(dir.path()).unwrap();
        let read = j.get(&e.key).unwrap().unwrap();
        assert_eq!(read, e);
        assert_eq!(read.crawl_id(), id);
        assert_eq!(read.request.size_bytes, 20_000_000);
        assert_eq!(read.request.sha256, "a".repeat(64));
        assert_eq!(read.request.content_sha256, "c".repeat(64));
        assert_eq!(j.unfinished().unwrap().len(), 1);
    }
    // Nach der Anmeldung und bestätigten Teilen in beliebiger Reihenfolge, einer davon doppelt.
    e.upload_id = Some("upl_1".into());
    e.part_bytes = Some(8_000_000);
    e.expires_at = Some(at(59));
    e.state = Some(UploadState::Announced);
    {
        let mut j = EvnxtJournal::open(dir.path()).unwrap();
        j.put(&e).unwrap();
        for part in [3, 1, 3] {
            j.confirm_part(&e.key, part, at(5)).unwrap();
        }
    }
    let j = EvnxtJournal::open(dir.path()).unwrap();
    let read = j.get(&e.key).unwrap().unwrap();
    assert_eq!(read.confirmed_parts, BTreeSet::from([1, 3]));
    assert_eq!(read.upload_id.as_deref(), Some("upl_1"));
    assert_eq!(read.expires_at, Some(at(59)));
    assert_eq!(
        read.created_at,
        at(2),
        "Beginn bleibt für die 24-Stunden-Regel"
    );
    // Die Anmeldung muss sich unverändert wiederholen lassen (F2: gleicher Schlüssel, gleicher Inhalt).
    assert_eq!(
        serde_json::to_string(&read.request).unwrap(),
        serde_json::to_string(&e.request).unwrap()
    );
}

// spec: CLOUD-012
// acceptance: independent
#[test]
fn unknown_states_and_reasons_survive_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let mut e = entry("acc-1", "w1", init(1).crawl_id, 'c', 2);
    e.state = Some(UploadState::Unknown("umsortiert".into()));
    e.reason = Some(FailReason::Unknown("mondphase".into()));
    e.detail = Some("Meldung mit 'Anführungszeichen' und ü".into());
    e.report_url = Some("https://evnxt.de/a?b=c".into());
    e.abort_pending = true;
    j.put(&e).unwrap();
    assert_eq!(j.get(&e.key).unwrap().unwrap(), e);
}

// spec: CLOUD-012
// acceptance: independent
#[test]
fn a_pending_abort_stays_on_the_list_until_it_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let mut e = done(
        entry("acc-1", "w1", init(1).crawl_id, 'c', 2),
        "upl_1",
        UploadState::Announced,
        false,
    );
    e.abort_pending = true;
    j.put(&e).unwrap();
    assert_eq!(j.unfinished().unwrap().len(), 1);
    e.abort_pending = false;
    e.state = Some(UploadState::Aborted);
    j.put(&e).unwrap();
    assert!(j.unfinished().unwrap().is_empty());
}

// spec: CLOUD-013
// acceptance: independent
#[test]
fn the_history_survives_the_index_and_leaves_the_crawl_file_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let (id, path) = crawl(dir.path(), 1);
    let mut m = Manager::open(dir.path()).unwrap();
    assert_eq!(m.list().unwrap().crawls.len(), 1);
    let before = std::fs::read(&path).unwrap();
    let e = done(
        entry("acc-1", "w1", id, 'c', 2),
        "upl_1",
        UploadState::Ready,
        true,
    );
    EvnxtJournal::open(dir.path()).unwrap().put(&e).unwrap();
    drop(m);
    assert!(
        std::fs::read(&path).unwrap() == before,
        "Crawl-Datei geändert"
    );
    let mut removed = 0;
    for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
        if file
            .file_name()
            .to_string_lossy()
            .starts_with(".index.sqlite")
        {
            std::fs::remove_file(file.path()).unwrap();
            removed += 1;
        }
    }
    assert!(removed > 0, "Metadaten-Index gefunden und verworfen");
    let mut m = Manager::open(dir.path()).unwrap();
    m.list().unwrap();
    let history = EvnxtJournal::open(dir.path()).unwrap().history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].current, e);
}

// spec: CLOUD-013, CLOUD-012
// acceptance: independent
#[test]
fn deleting_the_crawl_removes_its_history_but_not_a_running_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, _) = crawl(dir.path(), 1);
    let (kept, _) = crawl(dir.path(), 2);
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    j.put(&done(
        entry("acc-1", "w1", gone, 'c', 1),
        "upl_1",
        UploadState::Ready,
        true,
    ))
    .unwrap();
    // „Original gelöscht: ohne Einfluss; gesendet wird der Schnappschuss.“
    let mut running = entry("acc-1", "w1", gone, 'd', 2);
    j.put(&running).unwrap();
    j.put(&done(
        entry("acc-1", "w1", kept, 'e', 3),
        "upl_3",
        UploadState::Ready,
        true,
    ))
    .unwrap();

    let mut m = Manager::open(dir.path()).unwrap();
    m.delete(&gone, at(9)).unwrap();
    let ids: Vec<_> = j
        .history()
        .unwrap()
        .iter()
        .map(|h| h.current.crawl_id())
        .collect();
    assert_eq!(ids, [kept]);
    j.confirm_part(&running.key, 1, at(10)).unwrap();
    assert_eq!(j.unfinished().unwrap().len(), 1);
    // Nach dem Ende der Übertragung bleibt nichts zurück.
    running.package = None;
    running.state = Some(UploadState::Received);
    j.put(&running).unwrap();
    assert!(j.for_crawl(&gone).unwrap().is_empty());
    assert_eq!(j.for_crawl(&kept).unwrap().len(), 1);
}

// spec: CLOUD-014
// acceptance: independent
#[test]
fn one_entry_per_crawl_and_the_previous_report_until_the_new_one_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let id = init(1).crawl_id;
    let mut old = done(
        entry("acc-1", "w1", id, 'c', 1),
        "upl_1",
        UploadState::Ready,
        true,
    );
    old.report_url = Some("https://evnxt.de/audits/1".into());
    j.put(&old).unwrap();
    let mut new = done(
        entry("acc-1", "w1", id, 'd', 2),
        "upl_2",
        UploadState::Failed,
        false,
    );
    j.put(&new).unwrap();
    let h = j.history().unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].current, new);
    assert_eq!(
        h[0].previous_ready.as_ref(),
        Some(&old),
        "Verarbeitung gescheitert: vorige Auswertung bleibt erreichbar"
    );
    new.state = Some(UploadState::Ready);
    j.put(&new).unwrap();
    old.gone = true;
    j.put(&old).unwrap();
    let h = j.history().unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].current, new);
    assert_eq!(h[0].previous_ready, None);
    assert!(j.get(&old.key).unwrap().unwrap().gone);
}

// spec: CLOUD-014
// acceptance: independent
#[test]
fn known_content_is_found_only_for_the_same_account_and_website() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let id = init(1).crawl_id;
    let content = "c".repeat(64);
    let mut e = done(
        entry("acc-1", "w1", id, 'c', 1),
        "upl_1",
        UploadState::Announced,
        false,
    );
    // Nicht übertragen, gescheitert oder beim Dienst entfernt zählt nicht als „liegt schon vor“.
    for (state, gone, found) in [
        (UploadState::Announced, false, false),
        (UploadState::Aborted, false, false),
        (UploadState::Expired, false, false),
        (UploadState::Failed, false, false),
        (UploadState::Received, false, true),
        (UploadState::Processing, false, true),
        (UploadState::Ready, false, true),
        (UploadState::Ready, true, false),
    ] {
        e.state = Some(state.clone());
        e.gone = gone;
        j.put(&e).unwrap();
        assert_eq!(
            j.find_content("acc-1", "w1", &content).unwrap().is_some(),
            found,
            "{state:?}, entfernt: {gone}"
        );
    }
    e.gone = false;
    j.put(&e).unwrap();
    assert!(j.find_content("acc-2", "w1", &content).unwrap().is_none());
    assert!(j.find_content("acc-1", "w2", &content).unwrap().is_none());
    assert!(j
        .find_content("acc-1", "w1", &"d".repeat(64))
        .unwrap()
        .is_none());
}

// spec: CLOUD-014
// acceptance: independent
#[test]
fn counting_is_per_website_and_crawl() {
    let dir = tempfile::tempdir().unwrap();
    let mut j = EvnxtJournal::open(dir.path()).unwrap();
    let (a, b) = (init(1).crawl_id, init(2).crawl_id);
    assert_ne!(a, b);
    j.put(&done(
        entry("acc-1", "w1", a, 'c', 1),
        "upl_1",
        UploadState::Received,
        true,
    ))
    .unwrap();
    assert!(j.is_counted("acc-1", "w1", &a).unwrap());
    // „Derselbe Crawl an zwei Websites zählt an jeder“; ein zweiter Crawl derselben Website zählt.
    assert!(!j.is_counted("acc-1", "w2", &a).unwrap());
    assert!(!j.is_counted("acc-1", "w1", &b).unwrap());
    assert!(!j.is_counted("acc-2", "w1", &a).unwrap());
}
