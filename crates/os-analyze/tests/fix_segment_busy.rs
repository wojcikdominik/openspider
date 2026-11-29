//! Segmentzuordnung neben einer gehaltenen Schreibsperre (CRAWL-134; 08 AI-020 [M4], Voranschlag und Lauf ordnen eine
//! veraltete Zuordnung vorher neu zu). Nach dem Crawl schreiben die Analyse-Arbeiter (CRAWL-141) und die WAL-Rückführung
//! (CRAWL-126) auf eigenen Verbindungen. Die Zuordnung las früher in einer verzögerten Transaktion (äußerster
//! `SAVEPOINT`) und stufte erst beim ersten `DELETE` auf Schreiben hoch – das scheitert sofort mit `SQLITE_BUSY`
//! („database is locked“), ohne den Busy-Handler der Verbindung zu fragen. Jetzt beginnt sie mit `BEGIN IMMEDIATE` und
//! wartet.
//!
//! Deterministisch ohne Schlafen: Eine zweite Verbindung hält die Schreibsperre, bis der Busy-Handler der prüfenden
//! Verbindung zum ersten Mal gerufen wird; der Handler gibt die Sperre dann frei und lässt SQLite es erneut versuchen.
//! Ohne Warten (alter Stand) wird der Handler nie gerufen und die Zuordnung scheitert, solange die Sperre gehalten wird.
#[path = "framework_common.rs"]
mod fixture;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::thread::JoinHandle;

use os_analyze::search::FilterSource;
use os_analyze::segments::{self, SegmentFilter};
use os_model::{CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp, UrlId};
use os_store::{CrawlFile, OpenMode};

/// Die Tests teilen den Busy-Handler (eine `fn` ohne Umgebung) und laufen deshalb nacheinander.
static SERIAL: Mutex<()> = Mutex::new(());
/// Freigabe der gehaltenen Sperre: Sender an den Halter und Empfänger seiner Bestätigung.
static RELEASE: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>> = Mutex::new(None);
/// Wie oft der Busy-Handler gerufen wurde (= die Schreibstelle hat gewartet).
static WAITED: AtomicUsize = AtomicUsize::new(0);

/// Busy-Handler der prüfenden Verbindung (C-Rückruf; `CrawlFile` gibt die Verbindung nur geteilt heraus, rusqlite setzt
/// einen eigenen Handler nur über `&mut`). Kein `unwrap`: eine Panik darf die FFI-Grenze nicht überqueren.
extern "C" fn busy_handler(
    _data: *mut std::ffi::c_void,
    _attempt: std::ffi::c_int,
) -> std::ffi::c_int {
    WAITED.fetch_add(1, Ordering::SeqCst);
    let release = RELEASE.lock().unwrap_or_else(|p| p.into_inner()).take();
    match release {
        Some((release, released)) => {
            let _ = release.send(());
            let _ = released.recv();
            1
        }
        // Niemand hält die Sperre mehr: nicht endlos wiederholen.
        None => 0,
    }
}

/// Zweite Verbindung (wie ein Analyse-Arbeiter): nimmt die Schreibsperre, schreibt und veröffentlicht erst auf
/// Freigabe. Kehrt zurück, sobald die Sperre gehalten wird.
struct Holder {
    release: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}
fn hold_write_lock(path: &Path) -> Holder {
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (released_tx, released_rx) = mpsc::channel();
    let path: PathBuf = path.to_path_buf();
    let thread = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        other
            .conn()
            .execute_batch(
                "BEGIN IMMEDIATE; INSERT INTO crawl_meta(key,value) VALUES('test.holder','1') \
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            )
            .unwrap();
        held_tx.send(()).unwrap();
        let _ = release_rx.recv();
        other.conn().execute_batch("COMMIT").unwrap();
        let _ = released_tx.send(());
    });
    held_rx.recv().unwrap();
    *RELEASE.lock().unwrap_or_else(|p| p.into_inner()) = Some((release_tx.clone(), released_rx));
    WAITED.store(0, Ordering::SeqCst);
    Holder {
        release: release_tx,
        thread,
    }
}
impl Holder {
    /// Gibt die Sperre frei, falls der Busy-Handler es nicht getan hat (alter Stand), und wartet auf den Halter.
    fn finish(self) {
        if RELEASE
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .is_some()
        {
            self.release.send(()).unwrap();
        }
        self.thread.join().unwrap();
    }
}

fn segment(name: &str, contains: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: contains.into(),
            }],
        }],
    }
}
fn rules(contains: &str) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.segments.list = vec![segment("Wechsel", contains)];
    cfg
}

/// Fixture `onpage-m2-images` (zwei HTML-Seiten, vierzehn Bilder), zugeordnet nach „.html“.
fn images_fixture(dir: &Path) -> CrawlFile {
    let (_, file) = fixture::create(dir, "busy.ospider", 31);
    file.conn()
        .execute_batch(include_str!(
            "../../../tests/fixtures/onpage-m2-images/analysis/facts.sql"
        ))
        .unwrap();
    let cfg = rules(".html");
    file.set_config(&cfg).unwrap();
    segments::reassign(&file, &cfg, &Default::default()).unwrap();
    // SAFETY: der Handler nutzt keine Nutzerdaten (Zeiger null) und lebt als `fn` so lange wie das Programm; die
    // Verbindung gehört `file`. Er ersetzt den Busy-Timeout der Verbindung.
    let rc = unsafe {
        rusqlite::ffi::sqlite3_busy_handler(
            file.conn().handle(),
            Some(busy_handler),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(rc, rusqlite::ffi::SQLITE_OK);
    file
}

fn members(file: &CrawlFile) -> Vec<u32> {
    SegmentFilter::new("Wechsel")
        .bitmap(file)
        .unwrap()
        .iter()
        .collect()
}

// spec: CRAWL-134
// spec: AI-020 [M4]
// `ai.costEstimate`/`ai.decisionsRun` (`plan_new_run`) nach `config.set`: `refresh_current` ordnet mit der neuen Regel
// zu, während eine andere Verbindung schreibt – und wartet, statt mit „database is locked“ zu scheitern.
#[test]
fn refresh_current_waits_for_a_held_write_lock_instead_of_failing_busy() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path());
    assert_eq!(members(&file), [1, 2]);
    file.set_config(&rules(".png")).unwrap();

    let holder = hold_write_lock(file.path());
    let result = segments::refresh_current(&file, &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(result.is_ok(), "{result:?} (Busy-Handler {waited}-mal)");
    assert!(
        waited >= 1,
        "die Zuordnung hat nicht auf die Sperre gewartet"
    );
    assert_eq!(
        members(&file),
        [11, 12, 13, 14, 15, 16, 17, 19, 20, 21, 22, 23]
    );
    assert_eq!(
        file.get_meta("test.holder").unwrap().as_deref(),
        Some("1"),
        "der Schreiber der anderen Verbindung bleibt erhalten"
    );
}

// spec: CRAWL-134
// `segment.reassign` (`reassign_if_stale`) über dieselbe Schreibstelle.
#[test]
fn reassign_if_stale_waits_for_a_held_write_lock_instead_of_failing_busy() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path());
    let cfg = rules(".svg");
    // Wie nach `config.set`: die Regeln der Datei sind neu, die Zuordnung ist damit veraltet.
    file.set_config(&cfg).unwrap();

    let holder = hold_write_lock(file.path());
    let result = segments::reassign_if_stale(&file, &cfg, &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert_eq!(result.ok(), Some(16), "Busy-Handler {waited}-mal");
    assert!(
        waited >= 1,
        "die Zuordnung hat nicht auf die Sperre gewartet"
    );
    assert_eq!(members(&file), [18]);
}

// spec: CRAWL-134
// Live-Zuordnung (`reassign_urls`, Beobachter der App und der CLI) über dieselbe Schreibstelle.
#[test]
fn incremental_live_assignment_waits_for_a_held_write_lock_instead_of_failing_busy() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path());
    file.conn()
        .execute(
            "UPDATE urls SET address='https://site.test/moved.png' WHERE id=2",
            [],
        )
        .unwrap();

    let holder = hold_write_lock(file.path());
    let result = segments::reassign_urls(&file, &rules(".html"), &[UrlId(2)], &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(result.is_ok(), "{result:?} (Busy-Handler {waited}-mal)");
    assert!(
        waited >= 1,
        "die Zuordnung hat nicht auf die Sperre gewartet"
    );
    assert_eq!(members(&file), [1]);
}

// spec: CRAWL-134
// `segment.save` besitzt die äußere Transaktion; auch sie wartet, und die innere Zuordnung bleibt ein Savepoint darin.
#[test]
fn save_waits_for_a_held_write_lock_instead_of_failing_busy() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path());
    let cfg = rules("/page");

    let holder = hold_write_lock(file.path());
    let result = segments::save(&file, &cfg, "{}", &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(result.is_ok(), "{result:?} (Busy-Handler {waited}-mal)");
    assert!(
        waited >= 1,
        "das Speichern hat nicht auf die Sperre gewartet"
    );
    assert_eq!(members(&file), [1]);
    assert!(
        file.conn().is_autocommit(),
        "keine Transaktion bleibt offen"
    );
}
