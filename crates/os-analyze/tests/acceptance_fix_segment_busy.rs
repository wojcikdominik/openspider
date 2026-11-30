//! Unabhängige Abnahme fix-segment-busy (os-analyze): CRAWL-134, Nachtrag 29.11.2026 – gültige Regel zum Aufruf und
//! Zuordnung unter der Schreibsperre einer zweiten Verbindung.
//!
//! Erwartungen ausschließlich aus `docs/spec/01-crawl.md` (CRAWL-134 samt Nachtrag 29.11.2026); gelesen wurde nur die
//! öffentliche Schnittstelle des Moduls `os_analyze::segments`. Fixture: `tests/fixtures/acceptance-fix-segment-busy/`
//! (Nachbildung von `crawl-shop`: 62 interne URLs, davon 40 `/produkt/`, 10 `/blog/`; 2 externe URLs).
//!
//! Die Schreibsperre hält eine zweite Verbindung mit `BEGIN IMMEDIATE`. Freigegeben wird deterministisch: Ein Busy-Handler
//! der zuordnenden Verbindung meldet, dass die Zuordnung auf die Sperre wartet; erst dann gibt die zweite Verbindung frei.
//! Scheitert die Zuordnung sofort (ohne zu warten), wird der Handler nie aufgerufen – die zweite Verbindung gibt dann erst
//! nach dem Ende des Aufrufs frei. Keine Schlafzeit dient als Beweis.
// acceptance: independent
#[path = "framework_common.rs"]
mod fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use os_analyze::segments::{self, SegmentError};
use os_model::{
    CancelToken, CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp,
};
use os_store::{CrawlFile, OpenMode};

const SHOP: &str = include_str!("../../../tests/fixtures/acceptance-fix-segment-busy/shop.sql");
/// Interne URLs der Fixture.
const INTERNAL: u64 = 62;

// ---------------------------------------------------------------------------------------------------------------
// Hilfen

fn shop(dir: &Path) -> (PathBuf, CrawlFile) {
    let (path, file) = fixture::create(dir, "shop.ospider", 2911);
    file.conn().execute_batch(SHOP).unwrap();
    (path, file)
}

fn segment(name: &str, field: &str, value: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: field.into(),
                op: SegmentOp::Contains,
                value: value.into(),
            }],
        }],
    }
}

/// Konfiguration der Datei mit der Segmentliste `list`.
fn with_rules(file: &CrawlFile, list: Vec<SegmentConfig>) -> CrawlConfig {
    let mut cfg = file.config().unwrap();
    cfg.segments.list = list;
    cfg
}

/// Gespeicherte Zuordnung: Segmentname → Adressen (nur über `url_segments` und die gespeicherten Definitionen).
fn stored(file: &CrawlFile) -> BTreeMap<String, BTreeSet<String>> {
    let names: Vec<String> = segments::saved_config(file)
        .unwrap()
        .segments
        .list
        .into_iter()
        .map(|s| s.name)
        .collect();
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT sg.segment_id, u.address FROM url_segments sg JOIN urls u ON u.id = sg.url_id",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, String>(1)?)))
        .unwrap();
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in rows {
        let (id, address) = row.unwrap();
        let name = names
            .get(id)
            .unwrap_or_else(|| panic!("Segmentkennung {id} ohne Definition"))
            .clone();
        out.entry(name).or_default().insert(address);
    }
    out
}

/// Interne Adressen, die `needle` enthalten (Erwartung nach dem Operator „enthält“, CRAWL-134).
fn internal_containing(file: &CrawlFile, needle: &str) -> BTreeSet<String> {
    let mut stmt = file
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

fn internal_count(file: &CrawlFile) -> u64 {
    file.conn()
        .query_row("SELECT COUNT(*) FROM urls WHERE is_internal = 1", [], |r| {
            r.get(0)
        })
        .unwrap()
}

/// CRAWL-134: jede URL höchstens ein Segment, keine externe URL in einem Segment, Summe aller Segmentzähler + „Kein
/// Segment“ = Anzahl interner URLs (Segment-Bereich, `statistics` über die gespeicherte Zuordnung).
fn assert_consistent(file: &CrawlFile) {
    let (rows, distinct, external): (u64, u64, u64) = file
        .conn()
        .query_row(
            "SELECT COUNT(*), COUNT(DISTINCT sg.url_id), COALESCE(SUM(u.is_internal = 0), 0) \
             FROM url_segments sg JOIN urls u ON u.id = sg.url_id",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(rows, distinct, "jede URL erhält höchstens ein Segment");
    assert_eq!(external, 0, "externe URLs tragen kein Segment");
    let cfg = segments::saved_config(file).unwrap();
    let stats = segments::statistics(file, &cfg, &CancelToken::new()).unwrap();
    if cfg.segments.list.is_empty() {
        return;
    }
    let sum: u64 = stats.iter().map(|s| s.urls).sum();
    assert_eq!(
        sum,
        internal_count(file),
        "Summe der Segmentzähler + „Kein Segment“ = interne URLs: {:?}",
        stats.iter().map(|s| (&s.name, s.urls)).collect::<Vec<_>>()
    );
}

/// Regeln der Konfiguration der Datei (Feld `value` aller Bedingungen) – für „die Konfiguration enthält weiter …“.
fn config_values(file: &CrawlFile) -> Vec<String> {
    file.config()
        .unwrap()
        .segments
        .list
        .iter()
        .flat_map(|s| s.groups.iter())
        .flat_map(|g| g.conditions.iter())
        .map(|c| c.value.clone())
        .collect()
}

// --- Schreibsperre einer zweiten Verbindung -----------------------------------------------------------------------

#[derive(Default)]
struct GateState {
    /// Die zuordnende Verbindung hat auf die Sperre gewartet (Busy-Handler aufgerufen).
    waiting: bool,
    /// Der Aufruf unter der Sperre ist zurückgekehrt (Erfolg oder Fehler).
    done: bool,
}

#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
    cv: Condvar,
}

impl Gate {
    fn mark_waiting(&self) {
        self.state.lock().unwrap().waiting = true;
        self.cv.notify_all();
    }
    fn finish(&self) {
        self.state.lock().unwrap().done = true;
        self.cv.notify_all();
    }
    /// Blockiert, bis die Zuordnung wartet oder der Aufruf beendet ist; `true`, wenn sie gewartet hat.
    fn wait_for_waiter_or_end(&self) -> bool {
        let guard = self
            .cv
            .wait_while(self.state.lock().unwrap(), |s| !s.waiting && !s.done)
            .unwrap();
        guard.waiting
    }
    fn waited(&self) -> bool {
        self.state.lock().unwrap().waiting
    }
}

/// Busy-Handler der zuordnenden Verbindung: meldet das Warten, wartet je Versuch 1 ms und gibt nach 20 000 Versuchen auf
/// (nur Hängeschutz; im Erfolgsfall gibt die zweite Verbindung sofort nach der Meldung frei).
unsafe extern "C" fn on_busy(data: *mut c_void, attempts: c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `data` ist der Zeiger aus `Arc::into_raw` in `install_gate`, der nie freigegeben wird.
        let gate = unsafe { &*(data as *const Gate) };
        gate.mark_waiting();
        if attempts >= 20_000 {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(1));
        1
    }))
    .unwrap_or(0)
}

/// Setzt [`on_busy`] als Busy-Handler der Verbindung von `file` (ersetzt deren Busy-Timeout).
fn install_gate(file: &CrawlFile) -> Arc<Gate> {
    let gate = Arc::new(Gate::default());
    // Bewusst nicht freigegeben: der Handler kann bis zum Ende des Testprozesses aufgerufen werden.
    let data = Arc::into_raw(gate.clone()) as *mut c_void;
    // SAFETY: `handle()` ist der gültige Zeiger der offenen Verbindung; Rückruf ohne Panik über die C-Grenze.
    let rc =
        unsafe { rusqlite::ffi::sqlite3_busy_handler(file.conn().handle(), Some(on_busy), data) };
    assert_eq!(rc, rusqlite::ffi::SQLITE_OK);
    gate
}

/// Zweite Verbindung: `BEGIN IMMEDIATE` (Schreibsperre), `sql` in dieser Transaktion, dann Freigabe (COMMIT), sobald
/// die Zuordnung wartet bzw. der Aufruf beendet ist. Kehrt zurück, wenn die Sperre gehalten wird; das Ergebnis des
/// Threads sagt, ob die Freigabe durch das Warten der Zuordnung ausgelöst wurde.
fn hold_write_lock(path: &Path, sql: &'static str, gate: Arc<Gate>) -> JoinHandle<bool> {
    hold_write_lock_with(path, move |f| f.conn().execute_batch(sql).unwrap(), gate)
}

/// Wie [`hold_write_lock`] mit beliebigem Schreibschritt `in_lock` innerhalb der gehaltenen Sperre.
fn hold_write_lock_with(
    path: &Path,
    in_lock: impl FnOnce(&CrawlFile) + Send + 'static,
    gate: Arc<Gate>,
) -> JoinHandle<bool> {
    let (locked, is_locked) = mpsc::channel();
    let path = path.to_path_buf();
    let holder = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        in_lock(&other);
        locked.send(()).unwrap();
        let released_for_waiter = gate.wait_for_waiter_or_end();
        other.conn().execute_batch("COMMIT").unwrap();
        released_for_waiter
    });
    is_locked
        .recv()
        .expect("zweite Verbindung hält die Schreibsperre");
    holder
}

/// Schreibvorgang der zweiten Verbindung, der die URL-Fakten nicht ändert.
const META_WRITE: &str =
    "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES ('acceptance.fix_segment_busy', 'gehalten')";

// --- Abbruch nach dem ersten Schreibschritt -------------------------------------------------------------------------

/// Wo der Autorisierer abbricht.
struct CancelPoint {
    token: CancelToken,
    /// Erst beim Vorbereiten eines `INSERT` in diese Tabelle abbrechen …
    table: &'static [u8],
    /// … und erst, nachdem die Zuordnung ihr `INSERT INTO url_segments` vorbereitet hat (sonst `true` vorbelegt).
    after_segments: std::sync::atomic::AtomicBool,
}

/// Autorisierer: bricht `token` ab, sobald die Zuordnung ein `INSERT` in `table` vorbereitet (bei `url_segments`: die
/// bisherige Zuordnung ist in ihrer Transaktion schon gelöscht; bei `crawl_meta`: die neue Zuordnung ist geschrieben, die
/// Definitionen `segments.definitions` werden gerade geschrieben).
unsafe extern "C" fn cancel_on_insert(
    data: *mut c_void,
    action: c_int,
    table: *const c_char,
    _a2: *const c_char,
    _a3: *const c_char,
    _a4: *const c_char,
) -> c_int {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if action == rusqlite::ffi::SQLITE_INSERT && !table.is_null() {
            use std::sync::atomic::Ordering;
            // SAFETY: SQLite übergibt bei SQLITE_INSERT den Tabellennamen als C-Zeichenkette.
            let table = unsafe { CStr::from_ptr(table) }.to_bytes();
            // SAFETY: `data` ist der Zeiger aus `Box::into_raw` in `cancel_on_insert_into`.
            let point = unsafe { &*(data as *const CancelPoint) };
            if table == b"url_segments" {
                point.after_segments.store(true, Ordering::SeqCst);
            }
            if table == point.table && point.after_segments.load(Ordering::SeqCst) {
                point.token.cancel();
            }
        }
    }));
    rusqlite::ffi::SQLITE_OK
}

fn cancel_on_insert_into(file: &CrawlFile, table: &'static [u8]) -> CancelToken {
    let token = CancelToken::new();
    let point = CancelPoint {
        token: token.clone(),
        table,
        after_segments: std::sync::atomic::AtomicBool::new(table == b"url_segments"),
    };
    let data = Box::into_raw(Box::new(point)) as *mut c_void;
    // SAFETY: gültige Verbindung; der Zeiger bleibt bis zum Ende des Prozesses gültig.
    let rc = unsafe {
        rusqlite::ffi::sqlite3_set_authorizer(file.conn().handle(), Some(cancel_on_insert), data)
    };
    assert_eq!(rc, rusqlite::ffi::SQLITE_OK);
    token
}

fn cancel_after_first_write(file: &CrawlFile) -> CancelToken {
    cancel_on_insert_into(file, b"url_segments")
}

fn clear_authorizer(file: &CrawlFile) {
    // SAFETY: gültige Verbindung; `None` entfernt den Autorisierer.
    unsafe {
        rusqlite::ffi::sqlite3_set_authorizer(file.conn().handle(), None, std::ptr::null_mut());
    }
}

// ---------------------------------------------------------------------------------------------------------------
// (1) Gültige Regel zum Aufruf

// spec: CRAWL-134
#[test]
fn current_rules_are_used_after_a_change_in_the_crawl_file_and_stay_in_the_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let (_path, file) = shop(dir.path());
    let produkt = with_rules(&file, vec![segment("Shop", "Address", "/produkt/")]);
    segments::reassign(&file, &produkt, &CancelToken::new()).unwrap();
    assert_eq!(
        stored(&file).get("Shop"),
        Some(&internal_containing(&file, "/produkt/"))
    );
    assert_eq!(stored(&file)["Shop"].len(), 40, "Fixture: 40 Produktseiten");

    // Regel in der Konfiguration der Crawl-Datei geändert („/produkt/“ → „/blog/“), danach sofort neu zugeordnet.
    file.set_config(&with_rules(
        &file,
        vec![segment("Shop", "Address", "/blog/")],
    ))
    .unwrap();
    segments::refresh_current(&file, &CancelToken::new()).unwrap();
    assert_eq!(
        stored(&file),
        BTreeMap::from([("Shop".to_string(), internal_containing(&file, "/blog/"))]),
        "Zuordnung nach der neuen Regel"
    );
    assert_eq!(
        config_values(&file),
        ["/blog/"],
        "Konfiguration enthält weiter die neue Regel"
    );
    assert_consistent(&file);

    // Ein zweiter Aufruf ändert nichts (kein Flattern, schreibt keine alte Regel zurück).
    let before = stored(&file);
    segments::refresh_current(&file, &CancelToken::new()).unwrap();
    let count =
        segments::reassign_if_stale(&file, &file.config().unwrap(), &CancelToken::new()).unwrap();
    assert_eq!(count, INTERNAL, "ausgewertete (interne) URLs");
    assert_eq!(stored(&file), before);
    assert_eq!(config_values(&file), ["/blog/"]);
}

// spec: CRAWL-134
#[test]
fn removed_rules_and_swapped_order_are_used_at_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let (_path, file) = shop(dir.path());
    let shop_first = vec![
        segment("Shop", "Address", "/produkt/"),
        segment("Alle Seiten", "Content Type", "html"),
    ];
    segments::reassign(
        &file,
        &with_rules(&file, shop_first.clone()),
        &CancelToken::new(),
    )
    .unwrap();
    let all_html = internal_containing(&file, "https://shop.test/");
    let products = internal_containing(&file, "/produkt/");
    assert_eq!(stored(&file)["Shop"], products);
    assert_eq!(
        stored(&file)["Alle Seiten"],
        all_html
            .difference(&products)
            .cloned()
            .collect::<BTreeSet<_>>()
    );

    // Reihenfolge getauscht (CRAWL-134: das erste passende Segment gewinnt) → alle Seiten in „Alle Seiten“.
    let mut swapped = shop_first.clone();
    swapped.swap(0, 1);
    file.set_config(&with_rules(&file, swapped)).unwrap();
    segments::refresh_current(&file, &CancelToken::new()).unwrap();
    assert_eq!(
        stored(&file),
        BTreeMap::from([("Alle Seiten".to_string(), all_html)]),
        "nach dem Tausch erhalten die Produktseiten „Alle Seiten“"
    );
    let names: Vec<String> = file
        .config()
        .unwrap()
        .segments
        .list
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(
        names,
        ["Alle Seiten", "Shop"],
        "getauschte Reihenfolge bleibt in der Konfiguration"
    );
    assert_consistent(&file);

    // Regel entfernt (leere Segmentliste) → keine Zuordnung mehr, die Konfiguration bleibt leer.
    file.set_config(&with_rules(&file, Vec::new())).unwrap();
    segments::refresh_current(&file, &CancelToken::new()).unwrap();
    assert!(
        stored(&file).is_empty(),
        "keine URL trägt ein entferntes Segment"
    );
    assert!(file.config().unwrap().segments.list.is_empty());
    segments::refresh_current(&file, &CancelToken::new()).unwrap();
    assert!(
        file.config().unwrap().segments.list.is_empty(),
        "zweiter Aufruf stellt nichts wieder her"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// (2) Schreibsperre

// spec: CRAWL-134
#[test]
fn assignment_waits_for_a_foreign_write_lock_released_within_the_wait_time() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    let produkt = with_rules(&file, vec![segment("Shop", "Address", "/produkt/")]);
    segments::reassign(&file, &produkt, &CancelToken::new()).unwrap();

    // Zweite Verbindung hält die Schreibsperre und ändert darin die Regel („/produkt/“ → „/blog/“); die Zuordnung mit
    // den Regeln der Datei beginnt, solange die Sperre gehalten wird, und verwendet die mit der Freigabe festgeschriebene
    // Regel (Regel (1), Auslegung des Orchestrators vom 30.11.2026). Bis 30.11. legte die zweite Verbindung hier eine URL
    // ohne Änderungsfeed an – kein Produktfall (Entscheidung 30.11.2026).
    let gate = install_gate(&file);
    let holder = hold_write_lock_with(
        &path,
        |f| {
            f.set_config(&with_rules(f, vec![segment("Shop", "Address", "/blog/")]))
                .unwrap()
        },
        gate.clone(),
    );
    let result = segments::refresh_current(&file, &CancelToken::new());
    gate.finish();
    let released_for_waiter = holder.join().unwrap();

    result.unwrap_or_else(|e| {
        panic!("Zuordnung unter fremder Schreibsperre scheitert statt zu warten: {e}")
    });
    assert!(
        gate.waited() && released_for_waiter,
        "die Zuordnung hat auf die Sperre gewartet"
    );
    // Zuordnung, Definitionen und Konfiguration in einem Schnappschuss.
    let reader = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    reader.conn().execute_batch("BEGIN DEFERRED").unwrap();
    assert_eq!(config_values(&reader), ["/blog/"], "Konfiguration");
    assert_eq!(
        segments::saved_config(&reader).unwrap().segments.list,
        vec![segment("Shop", "Address", "/blog/")],
        "Definitionen der Zuordnung"
    );
    assert_eq!(
        stored(&reader),
        BTreeMap::from([("Shop".to_string(), internal_containing(&reader, "/blog/"))]),
        "Zuordnung nach der neuen Regel"
    );
    reader.conn().execute_batch("ROLLBACK").unwrap();
    assert_eq!(internal_count(&reader), INTERNAL);
    assert_consistent(&reader);
}

// spec: CRAWL-134
#[test]
fn refresh_with_the_current_rules_waits_for_a_foreign_write_lock() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    segments::reassign(
        &file,
        &with_rules(&file, vec![segment("Shop", "Address", "/produkt/")]),
        &CancelToken::new(),
    )
    .unwrap();
    file.set_config(&with_rules(
        &file,
        vec![segment("Shop", "Address", "/blog/")],
    ))
    .unwrap();

    // Ein anderer Schreiber (wie die Crawl-Analyse) hält die Datei, während der Verbraucher die Zuordnung auffrischt.
    let gate = install_gate(&file);
    let holder = hold_write_lock(&path, META_WRITE, gate.clone());
    let result = segments::refresh_current(&file, &CancelToken::new());
    gate.finish();
    let released_for_waiter = holder.join().unwrap();

    result.unwrap_or_else(|e| panic!("Auffrischen unter fremder Schreibsperre scheitert: {e}"));
    assert!(
        released_for_waiter,
        "die Zuordnung hat auf die Sperre gewartet"
    );
    assert_eq!(
        stored(&file),
        BTreeMap::from([("Shop".to_string(), internal_containing(&file, "/blog/"))])
    );
    assert_eq!(config_values(&file), ["/blog/"]);
    assert_consistent(&file);
}

// spec: CRAWL-134
#[test]
fn lock_held_beyond_the_wait_time_fails_and_keeps_the_previous_assignment() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    let produkt = with_rules(&file, vec![segment("Shop", "Address", "/produkt/")]);
    segments::reassign(&file, &produkt, &CancelToken::new()).unwrap();
    let before = stored(&file);
    let definitions = file.get_meta("segments.definitions").unwrap();

    // Wartezeit der Verbindung kurz (150 ms); die zweite Verbindung gibt erst nach dem Ende des Aufrufs frei.
    file.conn()
        .busy_timeout(Duration::from_millis(150))
        .unwrap();
    let gate = Arc::new(Gate::default());
    let holder = hold_write_lock(&path, META_WRITE, gate.clone());
    let blog = with_rules(&file, vec![segment("Shop", "Address", "/blog/")]);
    let result = segments::reassign(&file, &blog, &CancelToken::new());
    gate.finish();
    holder.join().unwrap();

    match result {
        Err(SegmentError::Sql(_)) | Err(SegmentError::Store(_)) => {}
        other => panic!("Fehler nach Ablauf der Wartezeit erwartet, erhalten: {other:?}"),
    }
    assert_eq!(stored(&file), before, "keine halbe Zuordnung");
    assert_eq!(file.get_meta("segments.definitions").unwrap(), definitions);
    assert_eq!(
        config_values(&file),
        ["/produkt/"],
        "Konfiguration unverändert"
    );
    assert_consistent(&file);

    // Nach der Freigabe gelingt dieselbe Zuordnung.
    segments::reassign(&file, &blog, &CancelToken::new()).unwrap();
    assert_eq!(stored(&file)["Shop"], internal_containing(&file, "/blog/"));
    assert_consistent(&file);
}

// ---------------------------------------------------------------------------------------------------------------
// (4) Abbruch

// spec: CRAWL-134
#[test]
fn cancellation_after_the_first_write_keeps_the_previous_assignment_complete() {
    let dir = tempfile::tempdir().unwrap();
    let (_path, file) = shop(dir.path());
    let produkt = with_rules(&file, vec![segment("Shop", "Address", "/produkt/")]);
    segments::reassign(&file, &produkt, &CancelToken::new()).unwrap();
    let before = stored(&file);

    file.set_config(&with_rules(
        &file,
        vec![segment("Shop", "Address", "/blog/")],
    ))
    .unwrap();
    let token = cancel_after_first_write(&file);
    let result = segments::refresh_if_stale(&file, &file.config().unwrap(), &token);
    clear_authorizer(&file);
    assert!(
        token.is_cancelled(),
        "Abbruch erst nach dem Beginn des Schreibens"
    );
    assert!(
        matches!(result, Err(SegmentError::Cancelled)),
        "abgebrochen: {result:?}"
    );
    assert_eq!(stored(&file), before, "alte Zuordnung vollständig erhalten");
    assert_consistent(&file);
    assert_eq!(
        config_values(&file),
        ["/blog/"],
        "die neue Regel bleibt in der Konfiguration"
    );

    // Der nächste Aufruf ordnet nach der neuen Regel zu.
    segments::refresh_current(&file, &CancelToken::new()).unwrap();
    assert_eq!(stored(&file)["Shop"], internal_containing(&file, "/blog/"));
    assert_consistent(&file);
}

// spec: CRAWL-134
#[test]
fn cancellation_between_assignment_and_definitions_keeps_both_old_in_one_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    let produkt = with_rules(&file, vec![segment("Shop", "Address", "/produkt/")]);
    segments::reassign(&file, &produkt, &CancelToken::new()).unwrap();
    let before = stored(&file);
    let definitions = file.get_meta("segments.definitions").unwrap();
    file.set_config(&with_rules(
        &file,
        vec![segment("Shop", "Address", "/blog/")],
    ))
    .unwrap();
    drop(file);

    // Frische Verbindung (keine zwischengespeicherten Anweisungen, der Autorisierer sieht jedes Vorbereiten). Abbruch
    // genau zwischen den beiden Schreibschritten: neue Zuordnung in `url_segments` geschrieben, Definitionen noch nicht.
    let writer = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let token = cancel_on_insert_into(&writer, b"crawl_meta");
    let result = segments::refresh_if_stale(&writer, &writer.config().unwrap(), &token);
    clear_authorizer(&writer);
    assert!(
        token.is_cancelled(),
        "Abbruch nach dem Schreiben der Zuordnung"
    );
    assert!(
        matches!(result, Err(SegmentError::Cancelled)),
        "abgebrochen: {result:?}"
    );

    // Eine Lesetransaktion: Zuordnung und Definitionen gehören zum selben (alten) Stand.
    let reader = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    reader.conn().execute_batch("BEGIN DEFERRED").unwrap();
    assert_eq!(stored(&reader), before, "alte Zuordnung vollständig");
    assert_eq!(
        reader.get_meta("segments.definitions").unwrap(),
        definitions,
        "alte Definitionen"
    );
    reader.conn().execute_batch("ROLLBACK").unwrap();
    assert_consistent(&reader);
    assert_eq!(config_values(&reader), ["/blog/"]);
}
