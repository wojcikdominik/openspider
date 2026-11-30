//! Schreibstellen der KI-Suche neben einer gehaltenen Schreibsperre (M4-S02b, Nacharbeit 3). Nach dem Crawl schreiben
//! die WAL-Rückführung (CRAWL-126) und die Arbeiter der Crawl-Analyse (CRAWL-141, seit K4-80 auch der Teilschritt
//! „AI Search“) auf eigenen Verbindungen. `llms_txt::save` (AI-123) las früher in einer verzögerten Transaktion und
//! stufte erst beim Schreiben hoch – das scheitert sofort mit `SQLITE_BUSY` („database is locked“), ohne den
//! Busy-Handler der Verbindung zu fragen. Jetzt beginnen beide Speicherstellen (`llms_txt::save`, `access::save`) mit
//! `BEGIN IMMEDIATE` und warten.
//!
//! Deterministisch ohne Schlafen (Muster `fix_segment_busy`): Eine zweite Verbindung hält die Schreibsperre, bis der
//! Busy-Handler der prüfenden Verbindung zum ersten Mal gerufen wird; der Handler gibt die Sperre frei und lässt SQLite
//! es erneut versuchen. Ohne Warten wird der Handler nie gerufen, und das Speichern scheitert.
#[path = "framework_common.rs"]
mod fixture;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::thread::JoinHandle;

use os_analyze::ai_search::access::{self, StoredAccess};
use os_analyze::ai_search::llms_txt::{
    self, FetchState, FileKind, LlmsFile, LlmsOptions, StoredLlms, FLAG_MISSING,
};
use os_store::{CrawlFile, OpenMode};

/// Die Tests teilen den Busy-Handler (eine `fn` ohne Umgebung) und laufen deshalb nacheinander.
static SERIAL: Mutex<()> = Mutex::new(());
/// Freigabe der gehaltenen Sperre: Sender an den Halter und Empfänger seiner Bestätigung.
static RELEASE: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>> = Mutex::new(None);
/// Wie oft der Busy-Handler gerufen wurde (= die Schreibstelle hat gewartet).
static WAITED: AtomicUsize = AtomicUsize::new(0);

/// Busy-Handler der prüfenden Verbindung (C-Rückruf). Kein `unwrap`: eine Panik darf die FFI-Grenze nicht überqueren.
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
        None => 0,
    }
}

/// Zweite Verbindung (wie die WAL-Rückführung oder ein Analyse-Arbeiter): nimmt die Schreibsperre, schreibt und
/// veröffentlicht erst auf Freigabe. Kehrt zurück, sobald die Sperre gehalten wird.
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

/// Crawl-Datei mit einer internen HTML-Startseite; die prüfende Verbindung wartet über [`busy_handler`].
fn crawl_file(dir: &Path) -> (PathBuf, CrawlFile) {
    let (path, file) = fixture::create(dir, "busy.ospider", 47);
    fixture::insert(
        &file,
        &[fixture::row(1, "")
            .text("content_class", "HTML")
            .int("status_code", 200)],
    );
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
    (path, file)
}

fn holder_kept(file: &CrawlFile) -> bool {
    file.get_meta("test.holder").unwrap().as_deref() == Some("1")
}

// spec: AI-123 [M4]
// „llms.txt prüfen“ speichert auch dann, wenn ein anderer Schreiber gerade die Sperre hält: `llms_txt::save` wartet im
// Busy-Timeout (Handler gerufen), statt mit „database is locked“ abzubrechen; Marke und Ergebnis stehen danach in der
// Datei, der Schreibvorgang des anderen bleibt erhalten.
#[test]
fn llms_save_waits_for_a_held_write_lock_instead_of_failing_busy() {
    let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = crawl_file(dir.path());
    let stored = StoredLlms {
        schema: llms_txt::SCHEMA,
        checked_at: "2026-11-30T00:00:00Z".into(),
        options: LlmsOptions::default(),
        files: vec![LlmsFile::without_content(
            "https://site.test",
            FileKind::Llms,
            "https://site.test/llms.txt",
            FetchState::Missing,
            Some(404),
            "text/html",
        )],
    };
    let holder = hold_write_lock(&path);
    let result = llms_txt::save(file.conn(), &stored);
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(
        result.is_ok(),
        "{result:?} (Busy-Handler {waited}-mal gerufen)"
    );
    assert!(waited >= 1, "Busy-Handler nie gerufen");
    assert_eq!(llms_txt::load(file.conn()).unwrap(), Some(stored));
    let marked: i64 = file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM url_flags WHERE url_id = 1 AND flag = ?1",
            [FLAG_MISSING],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(marked, 1);
    assert!(holder_kept(&file));
}

// spec: AI-121 [M4]
// „Zugriff auswerten“ und der Teilschritt „AI Search“ der Crawl-Analyse speichern über `access::save` (auch die
// Token-Auswahl); es wartet ebenso auf eine gehaltene Sperre.
#[test]
fn access_save_waits_for_a_held_write_lock_instead_of_failing_busy() {
    let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = crawl_file(dir.path());
    let stored = StoredAccess {
        schema: access::SCHEMA,
        evaluated_at: "2026-11-30T00:00:00Z".into(),
        default_selection: false,
        tokens: vec!["GPTBot".into()],
        unreachable_policy: "block_host".into(),
        rows: Vec::new(),
    };
    let blocks = [os_analyze::ai_search::robots::UrlBlocks {
        url_id: 1,
        training: vec!["GPTBot".into()],
        ..Default::default()
    }];
    let holder = hold_write_lock(&path);
    let result = access::save(file.conn(), &stored, &blocks);
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(
        result.is_ok(),
        "{result:?} (Busy-Handler {waited}-mal gerufen)"
    );
    assert!(waited >= 1, "Busy-Handler nie gerufen");
    assert_eq!(access::load(file.conn()).unwrap(), Some(stored));
    assert_eq!(
        access::url_blocks(file.conn(), 1).unwrap().training,
        ["GPTBot"]
    );
    assert!(holder_kept(&file));
}
