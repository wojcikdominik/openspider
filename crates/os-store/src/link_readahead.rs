//! Vorauslesen von `links` für den Aufbau des Index `links_target` (PERF-003, K-80).
//!
//! `CREATE INDEX` liest die ganze Tabelle `links` Blatt für Blatt mit einzelnen, wartenden Lesezugriffen: bei 1 Mio.
//! Seiten x 30 Links rund 5 GB, auf einer USB-SSD rund 60 % der Bauzeit nur Warten. Mehrere Leser auf eigenen
//! Leseverbindungen holen dieselben Blätter knapp vor dem Aufbau in den Dateicache des Betriebssystems. Am Aufbau selbst,
//! an seinen Einstellungen und am Inhalt der Datei ändert das nichts; fehlt ein Leser, liest der Aufbau selbst.
//!
//! * **Fenster:** Die Leser bleiben höchstens [`WINDOW_LINKS`] Zeilen vor dem Aufbau, damit das Betriebssystem auf einem
//!   Rechner mit wenig Speicher die Seiten nicht wieder verwirft, bevor der Aufbau sie braucht. Den Stand des Aufbaus
//!   liefert der Fortschritts-Aufruf von SQLite (`sqlite3_progress_handler`) auf der schreibenden Verbindung.
//! * **Speicher:** je Leser ein Seitencache von 256 KiB; der Dateicache gehört nicht zum Prozess.
//! * **WAL:** Die Leser enden vor dem `COMMIT`, damit sie weder den Checkpoint noch das Zurücksetzen des WAL aufhalten.

use std::os::raw::{c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use rusqlite::{ffi, Connection, OpenFlags};

/// Leser-Threads.
const READERS: usize = 4;
/// Unterhalb dieser Zahl von Links lohnt es nicht: der Aufbau dauert dann rund eine Sekunde.
const MIN_LINKS: i64 = 1_000_000;
/// Zeilen je Abschnitt eines Lesers (rund 3,5 MB).
const CHUNK_LINKS: i64 = 20_000;
/// Größter Vorsprung vor dem Aufbau in Zeilen (rund 350 MB).
const WINDOW_LINKS: i64 = 2_000_000;
/// Anweisungen der virtuellen Maschine je gelesener Zeile in `CREATE INDEX … ON links(target_id, link_type)`
/// (`Column`, `Column`, `Rowid`, `MakeRecord`, `SorterInsert`, `Next`). Ein falscher Wert kostet nur Vorsprung.
const OPS_PER_LINK: i64 = 6;
/// Anweisungen zwischen zwei Fortschritts-Aufrufen (alle 10 000 Zeilen).
const PROGRESS_OPS: c_int = 60_000;
/// Seitencache eines Lesers in KiB: Er braucht jede Seite nur einmal, die Blätter sollen im Dateicache liegen.
const READER_CACHE_KIB: i64 = 256;
/// Pause eines Lesers am Ende des Fensters.
const WAIT: Duration = Duration::from_millis(2);

/// Stand, den Aufbau und Leser teilen.
struct Shared {
    /// Kennung, bis zu der der Aufbau gelesen hat (Schätzung aus den Anweisungen; Lücken in den Kennungen verkleinern den
    /// Vorsprung).
    built: AtomicI64,
    /// Nächster Abschnitt, den ein Leser nimmt.
    next: AtomicI64,
    stop: AtomicBool,
}

/// Laufendes Vorauslesen; `Drop` nimmt den Fortschritts-Aufruf zurück und beendet die Leser.
pub(crate) struct Readahead<'c> {
    conn: &'c Connection,
    shared: Arc<Shared>,
    readers: Vec<JoinHandle<()>>,
}

unsafe extern "C" fn on_progress(shared: *mut c_void) -> c_int {
    // SAFETY: `shared` zeigt auf den `Shared` des `Readahead`, das den Aufruf in `Drop` vor der Freigabe zurücknimmt.
    let shared = unsafe { &*shared.cast::<Shared>() };
    shared
        .built
        .fetch_add(i64::from(PROGRESS_OPS) / OPS_PER_LINK, Ordering::Relaxed);
    0
}

impl<'c> Readahead<'c> {
    /// Startet die Leser für den Aufbau auf `conn`; `None` bei wenigen Links, einer Datenbank ohne Datei oder wenn sich keine
    /// Leseverbindung öffnen lässt.
    pub(crate) fn start(conn: &'c Connection) -> Option<Self> {
        Self::start_with(conn, MIN_LINKS, CHUNK_LINKS, WINDOW_LINKS)
    }

    /// Wie [`start`](Self::start) mit eigener Schwelle, Abschnitts- und Fenstergröße (Tests).
    pub(crate) fn start_with(
        conn: &'c Connection,
        min_links: i64,
        chunk: i64,
        window: i64,
    ) -> Option<Self> {
        let path = Path::new(conn.path().filter(|p| !p.is_empty())?);
        let id = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).ok();
        let first = id("SELECT COALESCE(MIN(id), 0) FROM links")?;
        let last = id("SELECT COALESCE(MAX(id), 0) FROM links")?;
        if last - first + 1 < min_links.max(1) {
            return None;
        }
        // Geänderte Seiten der Transaktion jetzt ins WAL: Der erste Eintrag entscheidet, ob das WAL von vorn beginnt, und
        // das ginge nicht mehr, sobald ein Leser einen Stand hält. Der kleine Cache des Aufbaus schriebe sie ohnehin gleich.
        conn.cache_flush().ok()?;
        let shared = Arc::new(Shared {
            built: AtomicI64::new(first - 1),
            next: AtomicI64::new(first - 1),
            stop: AtomicBool::new(false),
        });
        let mut readers = Vec::new();
        for _ in 0..READERS {
            let Some(reader) = open_reader(path) else {
                break;
            };
            let shared = Arc::clone(&shared);
            let spawned = std::thread::Builder::new()
                .name("os-store-readahead".to_string())
                .spawn(move || read(&reader, &shared, last, chunk, window));
            match spawned {
                Ok(handle) => readers.push(handle),
                Err(_) => break,
            }
        }
        if readers.is_empty() {
            return None;
        }
        // SAFETY: Die Verbindung lebt länger als `Self`; der Zeiger bleibt gültig, bis `Drop` den Aufruf zurücknimmt.
        unsafe {
            ffi::sqlite3_progress_handler(
                conn.handle(),
                PROGRESS_OPS,
                Some(on_progress),
                Arc::as_ptr(&shared).cast_mut().cast::<c_void>(),
            );
        }
        Some(Readahead {
            conn,
            shared,
            readers,
        })
    }
}

impl Drop for Readahead<'_> {
    fn drop(&mut self) {
        // SAFETY: gültige Verbindung; `None` nimmt den Aufruf zurück.
        unsafe {
            ffi::sqlite3_progress_handler(self.conn.handle(), 0, None, std::ptr::null_mut());
        }
        self.shared.stop.store(true, Ordering::Relaxed);
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
    }
}

fn open_reader(path: &Path) -> Option<Connection> {
    let conn = crate::open::open_sqlite(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(Duration::from_secs(5)).ok()?;
    conn.pragma_update(None, "cache_size", -READER_CACHE_KIB)
        .ok()?;
    Some(conn)
}

/// Ein Leser: nimmt Abschnitte bis zur Kennung `last` und liest ihre Blätter. Ein Fehler beendet nur diesen Leser.
fn read(conn: &Connection, shared: &Shared, last: i64, chunk: i64, window: i64) {
    let Ok(mut leaves) =
        conn.prepare("SELECT COUNT(*) FROM links NOT INDEXED WHERE id > ?1 AND id <= ?2")
    else {
        return;
    };
    loop {
        let from = shared.next.fetch_add(chunk, Ordering::Relaxed);
        if from >= last {
            return;
        }
        while from > shared.built.load(Ordering::Relaxed) + window {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(WAIT);
        }
        if shared.stop.load(Ordering::Relaxed)
            || leaves
                .query_row([from, from + chunk], |r| r.get::<_, i64>(0))
                .is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKS: i64 = 300_000;
    const CREATE: &str = "CREATE INDEX links_target ON links(target_id, link_type)";

    /// WAL-Datei mit [`LINKS`] Zeilen in `links` ab der Kennung `first`, ohne `links_target`.
    fn links_file(path: &Path, first: i64) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE links (id INTEGER PRIMARY KEY, source_id INTEGER NOT NULL, target_id INTEGER,
               target_raw TEXT NOT NULL, link_type TEXT NOT NULL);
             CREATE TABLE crawl_meta (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO crawl_meta VALUES ('state', 'Running');
             WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i + 1 < {LINKS})
             INSERT INTO links SELECT i + {first}, i / 30, (i * 7919) % 10007, 'https://example.com/seite-' || i,
               CASE i % 5 WHEN 0 THEN 'image' ELSE 'hyperlink' END FROM n;
             PRAGMA wal_checkpoint(TRUNCATE);"
        ))
        .unwrap();
    }

    /// Endbatch im Kleinen: Zustand und Index in einer Transaktion, danach das WAL zurückführen.
    fn finish(conn: &Connection, readahead: bool) {
        conn.pragma_update(None, "cache_size", -4096).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; UPDATE crawl_meta SET value = 'Completed'")
            .unwrap();
        {
            let ahead = readahead.then(|| {
                Readahead::start_with(conn, 1, 1_000, 5_000).expect("das Vorauslesen startet")
            });
            conn.execute_batch(CREATE).unwrap();
            if let Some(ahead) = &ahead {
                assert!(ahead.shared.built.load(Ordering::Relaxed) > 0);
            }
        }
        conn.execute_batch("COMMIT").unwrap();
        let busy: i64 = conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(busy, 0, "kein Leser hält einen Stand");
    }

    fn one<T: rusqlite::types::FromSql>(conn: &Connection, sql: &str) -> T {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    // spec: CRAWL-124
    // spec: PERF-003
    #[test]
    fn the_file_is_byte_identical_with_and_without_readahead() {
        let dir = tempfile::tempdir().unwrap();
        for first in [1, 5_000_000] {
            let (a, b) = (dir.path().join("a.db"), dir.path().join("b.db"));
            links_file(&a, first);
            std::fs::copy(&a, &b).unwrap();
            for (path, readahead) in [(&a, false), (&b, true)] {
                finish(&Connection::open(path).unwrap(), readahead);
            }
            assert!(
                std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap(),
                "erste Kennung {first}: die Dateien unterscheiden sich"
            );
            std::fs::remove_file(&a).unwrap();
            std::fs::remove_file(&b).unwrap();
        }
    }

    // spec: CRAWL-125
    // spec: PERF-003
    #[test]
    fn an_interrupted_build_ends_the_readers_and_can_be_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let (path, straight) = (dir.path().join("a.db"), dir.path().join("b.db"));
        links_file(&path, 1);
        std::fs::copy(&path, &straight).unwrap();
        finish(&Connection::open(&straight).unwrap(), true);

        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; UPDATE crawl_meta SET value = 'Completed'")
            .unwrap();
        let ahead = Readahead::start_with(&conn, 1, 1_000, 5_000).unwrap();
        // Abbruch, sobald der Aufbau nachweislich liest (nach dem ersten Fortschritts-Aufruf von rund dreißig).
        let (shared, handle) = (Arc::clone(&ahead.shared), conn.get_interrupt_handle());
        let (done, over) = std::sync::mpsc::channel::<()>();
        let breaker = std::thread::spawn(move || {
            while shared.built.load(Ordering::Relaxed) == 0 {
                std::thread::yield_now();
            }
            // wiederholt, bis der Aufbau zurück ist
            while over.recv_timeout(Duration::from_millis(1)).is_err() {
                handle.interrupt();
            }
        });
        let error = conn.execute_batch(CREATE).unwrap_err();
        done.send(()).unwrap();
        breaker.join().unwrap();
        assert_eq!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::OperationInterrupted)
        );
        drop(ahead);
        if !conn.is_autocommit() {
            conn.execute_batch("ROLLBACK").unwrap();
        }

        assert_eq!(
            one::<String>(&conn, "SELECT value FROM crawl_meta"),
            "Running"
        );
        assert_eq!(one::<i64>(&conn, "SELECT COUNT(*) FROM links"), LINKS);
        assert_eq!(one::<String>(&conn, "PRAGMA integrity_check"), "ok");
        assert_eq!(
            one::<i64>(
                &conn,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'links_target'"
            ),
            0
        );
        finish(&conn, true);
        drop(conn);
        assert!(
            std::fs::read(&path).unwrap() == std::fs::read(&straight).unwrap(),
            "nach der Wiederholung dieselbe Datei wie ohne Abbruch"
        );
    }

    // spec: PERF-003
    #[test]
    fn few_links_and_databases_without_a_file_build_without_readers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        links_file(&path, 1);
        let conn = Connection::open(&path).unwrap();
        assert!(Readahead::start(&conn).is_none());
        let memory = Connection::open_in_memory().unwrap();
        memory
            .execute_batch(
                "CREATE TABLE links (id INTEGER PRIMARY KEY); INSERT INTO links VALUES (1);",
            )
            .unwrap();
        assert!(Readahead::start_with(&memory, 1, 1, 1).is_none());
    }
}
