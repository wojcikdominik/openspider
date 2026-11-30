//! Segmentzuordnung, während eine zweite Verbindung die Schreibsperre hält und **in ihrer Transaktion** die Regel der
//! Konfiguration ändert (CRAWL-134, Nachtrag 29.11.2026 (1): es gilt die zum Aufruf gespeicherte Regel, eine ältere wird
//! nie in die Konfiguration zurückgeschrieben). Nacharbeit 2 zu `fix-segment-busy`: Wer Regeln oder „veraltet“ vor der
//! Sperre las, ordnete nach dem Warten mit der alten Regel zu und schrieb sie über die neue.
//!
//! Deterministisch ohne Schlafen wie `fix_segment_busy.rs`: Der Halter ändert die Regel, hält die Sperre und schreibt erst
//! fest, wenn der Busy-Handler der prüfenden Verbindung zum ersten Mal gerufen wird.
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

/// Zweite Verbindung: nimmt die Schreibsperre, schreibt **darin** `new` in die Konfiguration der Datei und schreibt erst
/// auf Freigabe fest. Kehrt zurück, sobald die Sperre gehalten wird.
struct Holder {
    release: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}
fn change_rule_under_lock(path: &Path, new: CrawlConfig) -> Holder {
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (released_tx, released_rx) = mpsc::channel();
    let path: PathBuf = path.to_path_buf();
    let thread = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        other.set_config(&new).unwrap();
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

/// Fixture `onpage-m2-images` (zwei HTML-Seiten, vierzehn Bilder), zugeordnet nach „.html“. Mit `stale` gilt die
/// Zuordnung vor dem Aufruf als veraltet (wie nach dem Ende der Crawl-Analyse).
fn images_fixture(dir: &Path, stale: bool) -> CrawlFile {
    let (_, file) = fixture::create(dir, "rules.ospider", 37);
    file.conn()
        .execute_batch(include_str!(
            "../../../tests/fixtures/onpage-m2-images/analysis/facts.sql"
        ))
        .unwrap();
    let cfg = rules(".html");
    file.set_config(&cfg).unwrap();
    segments::reassign(&file, &cfg, &Default::default()).unwrap();
    if stale {
        file.set_meta("segments.assignment_seq", "stale").unwrap();
    }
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

/// `.png`-Bilder der Fixture.
const PNG: [u32; 12] = [11, 12, 13, 14, 15, 16, 17, 19, 20, 21, 22, 23];

/// In einem Lese-Schnappschuss: Konfiguration, Definitionen der Zuordnung und Zuordnung gehören zur Regel `contains`.
fn assert_consistent(file: &CrawlFile, contains: &str) {
    let reader = CrawlFile::open(file.path(), OpenMode::ReadOnly).unwrap();
    reader.conn().execute_batch("BEGIN DEFERRED").unwrap();
    let cfg = reader.config().unwrap();
    let definitions = segments::saved_config(&reader).unwrap().segments;
    let stored = members(&reader);
    let expected: Vec<u32> = segments::preview(&reader, &cfg, &Default::default())
        .unwrap()
        .segments[0]
        .iter()
        .collect();
    reader.conn().execute_batch("ROLLBACK").unwrap();
    assert_eq!(cfg.segments, rules(contains).segments, "Konfiguration");
    assert_eq!(definitions, cfg.segments, "Definitionen = Konfiguration");
    assert_eq!(stored, expected, "Zuordnung = Regel der Konfiguration");
}

// spec: CRAWL-134
// spec: AI-020 [M4]
// Voranschlag/Lauf (`plan_new_run` → `refresh_current`): Die Zuordnung war frisch; eine zweite Verbindung ändert unter
// ihrer Sperre die Regel auf „.png“, der Aufruf wartet. Danach ist nach der neuen Regel zugeordnet, und Konfiguration,
// Definitionen und Zuordnung sind stimmig. Vorher: „frisch“ wurde vor der Sperre festgestellt, nichts zugeordnet.
#[test]
fn refresh_current_waiting_for_a_lock_uses_the_rule_committed_meanwhile() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path(), false);

    let holder = change_rule_under_lock(file.path(), rules(".png"));
    let result = segments::refresh_current(&file, &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        members(&file),
        PNG,
        "Zuordnung nach der neuen Regel (Busy-Handler {waited}-mal)"
    );
    assert!(waited >= 1, "die Prüfung hat nicht auf die Sperre gewartet");
    assert_consistent(&file, ".png");
}

// spec: CRAWL-134
// spec: AI-020 [M4]
// Wie oben, die Zuordnung war aber schon veraltet (Crawl-Analyse beendet): Vorher ordnete der Wartende mit der vor der
// Sperre gelesenen alten Regel zu und schrieb sie über die neue in die Konfiguration – die Nutzeränderung ging verloren.
#[test]
fn refresh_current_waiting_for_a_lock_never_writes_the_older_rule_back() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path(), true);

    let holder = change_rule_under_lock(file.path(), rules(".png"));
    let result = segments::refresh_current(&file, &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(result.is_ok(), "{result:?}");
    assert!(
        waited >= 1,
        "die Zuordnung hat nicht auf die Sperre gewartet"
    );
    assert_eq!(
        file.config().unwrap().segments,
        rules(".png").segments,
        "die neue Regel bleibt in der Konfiguration"
    );
    assert_eq!(members(&file), PNG);
    assert_consistent(&file, ".png");
}

// spec: CRAWL-134
// `segment.reassign` (`reassign_current_if_stale`) über denselben Weg.
#[test]
fn reassign_current_if_stale_waiting_for_a_lock_uses_the_rule_committed_meanwhile() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path(), true);

    let holder = change_rule_under_lock(file.path(), rules(".svg"));
    let result = segments::reassign_current_if_stale(&file, &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert_eq!(result.ok(), Some(16), "Busy-Handler {waited}-mal");
    assert!(waited >= 1);
    assert_eq!(members(&file), [18]);
    assert_consistent(&file, ".svg");
}

// spec: CRAWL-134
// Live-Zuordnung (App- und CLI-Beobachter): volle und inkrementelle Zuordnung mit der unter der Sperre gelesenen Regel.
#[test]
fn live_assignment_waiting_for_a_lock_uses_the_rule_committed_meanwhile() {
    let _s = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let file = images_fixture(dir.path(), true);
    let holder = change_rule_under_lock(file.path(), rules(".svg"));
    let result = segments::reassign_current(&file, &Default::default());
    holder.finish();
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(members(&file), [18]);
    assert_consistent(&file, ".svg");

    // Inkrementell: Regel unter der Sperre geändert → volle Neuzuordnung nach der neuen Regel statt nur der Charge.
    let holder = change_rule_under_lock(file.path(), rules(".html"));
    let result = segments::reassign_urls_current(&file, &[UrlId(18)], &Default::default());
    let waited = WAITED.load(Ordering::SeqCst);
    holder.finish();
    assert!(result.is_ok(), "{result:?}");
    assert!(waited >= 1);
    assert_eq!(members(&file), [1, 2]);
    assert_consistent(&file, ".html");
}
