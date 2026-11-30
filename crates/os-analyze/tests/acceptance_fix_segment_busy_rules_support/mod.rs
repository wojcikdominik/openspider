//! Gemeinsame Hilfen der Abnahme fix-segment-busy, zweite Runde (os-analyze): Fixture, Regeln, Schnappschuss-Prüfung
//! und die gesteuerte Schreibsperre einer zweiten Verbindung. Als Verzeichnismodul eingebunden (kein eigenes Testziel).
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use os_model::time::{IdSource, SeededIds};
use os_model::{
    CrawlConfig, CrawlMode, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp, Timestamp,
};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};

pub const SHOP: &str =
    include_str!("../../../../tests/fixtures/acceptance-fix-segment-busy/shop.sql");
/// Interne URLs der Fixture.
pub const INTERNAL: u64 = 62;

/// Crawl-Datei mit der Fixture.
pub fn shop(dir: &Path) -> (PathBuf, CrawlFile) {
    let path = dir.join("shop.ospider");
    let created = Timestamp::from_db("2026-11-30T07:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: SeededIds::new(3011).new_crawl_id(created),
        mode: CrawlMode::Spider,
        start_url: Some("https://shop.test/".into()),
        list_source: None,
        project: "Abnahme".into(),
        name: "fix-segment-busy Runde 2".into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    file.conn().execute_batch(SHOP).unwrap();
    (path, file)
}

/// Segment „Adresse enthält `value`“.
pub fn segment(name: &str, value: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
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

/// Setzt die Segmentliste in der Konfiguration der Datei (über `conn`, also auch innerhalb einer offenen Transaktion).
pub fn write_rules(file: &CrawlFile, list: Vec<SegmentConfig>) {
    let mut cfg = file.config().unwrap();
    cfg.segments.list = list;
    file.set_config(&cfg).unwrap();
}

/// Konfiguration der Datei mit der Segmentliste `list` (für Aufrufe mit übergebener Regel).
pub fn with_rules(file: &CrawlFile, list: Vec<SegmentConfig>) -> CrawlConfig {
    let mut cfg = file.config().unwrap();
    cfg.segments.list = list;
    cfg
}

fn pairs(list: &[SegmentConfig]) -> Vec<(String, String)> {
    list.iter()
        .flat_map(|s| {
            s.groups
                .iter()
                .flat_map(|g| g.conditions.iter())
                .map(|c| (s.name.clone(), c.value.clone()))
        })
        .collect()
}

pub fn rules(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

/// Ein Schnappschuss der Datei: Regeln der Konfiguration, gespeicherte Definitionen und Zuordnung (Name → Adressen),
/// in **einer** Lesetransaktion gelesen.
pub struct Snapshot {
    pub config: Vec<(String, String)>,
    pub definitions: Vec<(String, String)>,
    pub assignment: BTreeMap<String, BTreeSet<String>>,
    /// Erwartete Zuordnung nach den Regeln der Konfiguration (Operator „enthält“, erstes passendes Segment gewinnt).
    pub expected: BTreeMap<String, BTreeSet<String>>,
}

pub fn snapshot(path: &Path) -> Snapshot {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    f.conn().execute_batch("BEGIN DEFERRED").unwrap();
    let config = f.config().unwrap().segments.list;
    let saved = os_analyze::segments::saved_config(&f)
        .unwrap()
        .segments
        .list;
    let names: Vec<String> = saved.iter().map(|s| s.name.clone()).collect();
    let mut assignment: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    {
        let mut stmt = f
            .conn()
            .prepare("SELECT sg.segment_id, u.address FROM url_segments sg JOIN urls u ON u.id = sg.url_id")
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, String>(1)?)))
            .unwrap();
        for row in rows {
            let (id, address) = row.unwrap();
            let name = names
                .get(id)
                .unwrap_or_else(|| panic!("Segmentkennung {id} ohne Definition"))
                .clone();
            assignment.entry(name).or_default().insert(address);
        }
    }
    let mut internal: Vec<String> = {
        let mut stmt = f
            .conn()
            .prepare("SELECT address FROM urls WHERE is_internal = 1")
            .unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    };
    internal.sort();
    let mut expected: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for address in internal {
        if let Some(s) = config.iter().find(|s| {
            s.groups
                .iter()
                .any(|g| g.conditions.iter().all(|c| address.contains(&c.value)))
        }) {
            expected.entry(s.name.clone()).or_default().insert(address);
        }
    }
    f.conn().execute_batch("ROLLBACK").unwrap();
    Snapshot {
        config: pairs(&config),
        definitions: pairs(&saved),
        assignment,
        expected,
    }
}

/// CRAWL-134, Nachtrag 29.11.2026 (1) für einen Wartenden: Konfiguration = `want`, Definitionen = `want`, Zuordnung nach
/// `want` – alles aus einem Schnappschuss.
pub fn assert_rules(path: &Path, want: &[(&str, &str)], what: &str) {
    let s = snapshot(path);
    assert_eq!(s.config, rules(want), "{what}: Konfiguration der Datei");
    assert_eq!(
        s.definitions,
        rules(want),
        "{what}: Definitionen der Zuordnung"
    );
    assert_eq!(
        s.assignment, s.expected,
        "{what}: Zuordnung nach der Regel der Konfiguration"
    );
}

// --- Gesteuerte Schreibsperre ------------------------------------------------------------------------------------

#[derive(Default)]
struct GateState {
    /// Die wartende Verbindung hat ihren Busy-Handler aufgerufen.
    waiting: bool,
    /// Die zweite Verbindung ist fertig (alle Schreibschritte festgeschrieben): der Wartende darf es erneut versuchen.
    go: bool,
    /// Der Aufruf des Wartenden ist zurückgekehrt.
    done: bool,
}

/// Steuert einen Wartenden: Sein Busy-Handler meldet das Warten und versucht die Sperre erst wieder, wenn die zweite
/// Verbindung alle Schreibschritte festgeschrieben hat (`go`). So bleibt er auch zwischen zwei Festschreibungen der
/// zweiten Verbindung sicher wartend.
#[derive(Default)]
pub struct Gate {
    state: Mutex<GateState>,
    cv: Condvar,
}

impl Gate {
    fn mark_waiting_and_wait_for_go(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        s.waiting = true;
        self.cv.notify_all();
        let (s, timeout) = self
            .cv
            .wait_timeout_while(s, Duration::from_secs(60), |s| !s.go)
            .unwrap();
        drop(s);
        !timeout.timed_out()
    }
    fn wait_for_waiter_or_end(&self) -> bool {
        let s = self
            .cv
            .wait_while(self.state.lock().unwrap(), |s| !s.waiting && !s.done)
            .unwrap();
        s.waiting
    }
    fn go(&self) {
        self.state.lock().unwrap().go = true;
        self.cv.notify_all();
    }
    /// Der Aufruf des Wartenden ist zurückgekehrt.
    pub fn finish(&self) {
        self.state.lock().unwrap().done = true;
        self.cv.notify_all();
    }
    pub fn waited(&self) -> bool {
        self.state.lock().unwrap().waiting
    }
}

unsafe extern "C" fn on_busy(data: *mut c_void, attempts: c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `data` ist der Zeiger aus `Arc::into_raw` in `install_gate`, der nie freigegeben wird.
        let gate = unsafe { &*(data as *const Gate) };
        if attempts >= 20_000 || !gate.mark_waiting_and_wait_for_go() {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(1));
        1
    }))
    .unwrap_or(0)
}

/// Setzt [`on_busy`] als Busy-Handler der Verbindung `conn` (ersetzt ihren Busy-Timeout).
pub fn install_gate(conn: &rusqlite::Connection) -> Arc<Gate> {
    let gate = Arc::new(Gate::default());
    let data = Arc::into_raw(gate.clone()) as *mut c_void;
    // SAFETY: gültige Verbindung; der Zeiger bleibt bis zum Ende des Prozesses gültig.
    let rc = unsafe { rusqlite::ffi::sqlite3_busy_handler(conn.handle(), Some(on_busy), data) };
    assert_eq!(rc, rusqlite::ffi::SQLITE_OK);
    gate
}

type Step = Box<dyn FnOnce(&CrawlFile) + Send>;

/// Was die zweite Verbindung tut.
pub struct Writer {
    /// Unmittelbar vor `BEGIN IMMEDIATE` festgeschrieben.
    pub before: Step,
    /// Innerhalb der gehaltenen Schreibsperre (festgeschrieben, sobald der Wartende wartet bzw. sein Aufruf endet).
    pub in_lock: Step,
    /// Danach als weitere eigene Transaktion(en), während der Wartende noch nicht wieder versucht (z. B. B → C).
    pub after: Step,
}

impl Writer {
    pub fn in_lock(f: impl FnOnce(&CrawlFile) + Send + 'static) -> Writer {
        Writer {
            before: Box::new(|_| {}),
            in_lock: Box::new(f),
            after: Box::new(|_| {}),
        }
    }
}

/// Startet die zweite Verbindung; kehrt zurück, sobald sie die Schreibsperre hält. Ergebnis des Threads: `true`, wenn
/// der Wartende auf die Sperre gewartet hat (Busy-Handler aufgerufen).
pub fn hold(path: &Path, writer: Writer, gate: Arc<Gate>) -> JoinHandle<bool> {
    let (locked, is_locked) = mpsc::channel();
    let path = path.to_path_buf();
    let handle = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        (writer.before)(&other);
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        (writer.in_lock)(&other);
        locked.send(()).unwrap();
        let waited = gate.wait_for_waiter_or_end();
        other.conn().execute_batch("COMMIT").unwrap();
        (writer.after)(&other);
        gate.go();
        waited
    });
    is_locked
        .recv()
        .expect("zweite Verbindung hält die Schreibsperre");
    handle
}

/// Wie [`hold`], aber für einen Wartenden mit eigener Verbindung, auf die der Test keinen Busy-Handler setzen kann
/// (headless Live-Zuordnung, anderer Prozess): Freigabe nach `hold_for` (innerhalb der Wartezeit von 5 s) oder, falls
/// früher, bei `gate.finish()`. Die Haltezeit ist kein Beweis; sie gibt dem Wartenden Zeit, an der Sperre anzustehen.
pub fn hold_timed(
    path: &Path,
    writer: Writer,
    hold_for: Duration,
    gate: Arc<Gate>,
) -> JoinHandle<()> {
    let (locked, is_locked) = mpsc::channel();
    let path = path.to_path_buf();
    let handle = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        (writer.before)(&other);
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        (writer.in_lock)(&other);
        locked.send(()).unwrap();
        let _ = gate
            .cv
            .wait_timeout_while(gate.state.lock().unwrap(), hold_for, |s| !s.done)
            .unwrap();
        other.conn().execute_batch("COMMIT").unwrap();
        (writer.after)(&other);
        gate.go();
    });
    is_locked
        .recv()
        .expect("zweite Verbindung hält die Schreibsperre");
    handle
}
