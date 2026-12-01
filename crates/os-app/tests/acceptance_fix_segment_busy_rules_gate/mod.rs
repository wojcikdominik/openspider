//! Tor auf der Verbindung der Schreibwarteschlange der App für die Abnahme fix-segment-busy (zweite Runde, os-app).
//!
//! Der Busy-Handler des Tors meldet, dass ein Auftrag der Schreibwarteschlange an der fremden Sperre wartet, und lässt
//! ihn erst wieder versuchen, wenn die zweite Verbindung alle Schreibschritte festgeschrieben hat.
//!
//! **Warum ein Versuch ungültig werden kann:** Die App speichert View-Fakten in eigenen, asynchron eingereihten
//! Aufträgen derselben Schreibwarteschlange (`os_app::views::persist_facts` → `os_store::view_cache::save`). Dieses liest
//! `PRAGMA busy_timeout` (bei einem eigenen Busy-Handler 0), setzt 0 und stellt den gelesenen Wert wieder her – das Tor
//! ist danach entfernt, und die nächste Sperre endet sofort mit „database is locked“ (GitHub-CI macOS, 30.11.2026).
//! Wann ein solcher Auftrag eingereiht wird, bestimmt die App, nicht der Test. Darum prüft [`gated`] nach einem Fehler,
//! ob das Tor noch auf der Verbindung sitzt: nur wenn es nachweislich entfernt wurde, ist der Versuch ungültig und wird
//! wiederholt; ein Fehler bei sitzendem Tor ist ein echter Fehler.
#![allow(dead_code)]

use std::ffi::{c_int, c_void};
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use os_app::pool::CrawlKey;
use os_app::{App, CmdError};
use os_store::{CrawlFile, OpenMode};

use super::support::Writer;

#[derive(Default)]
struct State {
    /// Aufrufe des Busy-Handlers.
    calls: u32,
    /// Die zweite Verbindung hat alle Schreibschritte festgeschrieben.
    go: bool,
    /// Der Aufruf des Wartenden ist zurückgekehrt.
    done: bool,
    /// Prüfmodus: der Handler meldet sich und lässt den Versuch sofort scheitern.
    probe: bool,
}

#[derive(Default)]
pub struct WqGate {
    state: Mutex<State>,
    cv: Condvar,
}

impl WqGate {
    pub fn calls(&self) -> u32 {
        self.state.lock().unwrap().calls
    }
    pub fn waited(&self) -> bool {
        self.calls() > 0
    }
    pub fn finish(&self) {
        self.state.lock().unwrap().done = true;
        self.cv.notify_all();
    }
    fn go(&self) {
        self.state.lock().unwrap().go = true;
        self.cv.notify_all();
    }
    fn on_busy(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        s.calls += 1;
        self.cv.notify_all();
        if s.probe {
            return false;
        }
        let (s, timeout) = self
            .cv
            .wait_timeout_while(s, Duration::from_secs(60), |s| !s.go && !s.probe)
            .unwrap();
        !timeout.timed_out() && !s.probe
    }
}

unsafe extern "C" fn on_busy(data: *mut c_void, attempts: c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Zeiger aus `Arc::into_raw` in `install`, nie freigegeben.
        let gate = unsafe { &*(data as *const WqGate) };
        if attempts >= 20_000 || !gate.on_busy() {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(1));
        1
    }))
    .unwrap_or(0)
}

/// Setzt ein neues Tor auf die Verbindung der Schreibwarteschlange (ersetzt ein früheres).
pub async fn install(app: &App, key: &CrawlKey) -> Arc<WqGate> {
    app.write_queue()
        .submit_file(key, |f| {
            let gate = Arc::new(WqGate::default());
            let data = Arc::into_raw(gate.clone()) as *mut c_void;
            // SAFETY: gültige Verbindung der Schreibwarteschlange; der Zeiger bleibt gültig (nie freigegeben).
            let rc = unsafe {
                rusqlite::ffi::sqlite3_busy_handler(f.conn().handle(), Some(on_busy), data)
            };
            assert_eq!(rc, rusqlite::ffi::SQLITE_OK);
            Ok(gate)
        })
        .await
        .unwrap()
}

/// Zweite Verbindung: `before` festgeschrieben, dann `BEGIN IMMEDIATE`, darin `in_lock`; Freigabe, sobald der Wartende
/// am Tor ansteht oder sein Aufruf beendet ist; danach `after` als eigene Transaktion(en), dann darf der Wartende
/// erneut versuchen. Ergebnis: hat der Wartende angestanden?
pub fn hold(path: &Path, writer: Writer, gate: Arc<WqGate>) -> JoinHandle<bool> {
    let (locked, is_locked) = mpsc::channel();
    let path = path.to_path_buf();
    let handle = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        (writer.before)(&other);
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        (writer.in_lock)(&other);
        locked.send(()).unwrap();
        let waited = {
            let s = gate
                .cv
                .wait_while(gate.state.lock().unwrap(), |s| s.calls == 0 && !s.done)
                .unwrap();
            s.calls > 0
        };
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

/// Sitzt `gate` noch auf der Verbindung der Schreibwarteschlange? Eine dritte Verbindung hält kurz die Sperre, ein
/// Auftrag der Schreibwarteschlange versucht `BEGIN IMMEDIATE`: mit Tor ruft SQLite den Handler (der im Prüfmodus sofort
/// aufgibt), ohne Tor scheitert der Versuch, ohne dass der Handler aufgerufen wird.
pub async fn still_installed(app: &App, key: &CrawlKey, path: &Path, gate: &Arc<WqGate>) -> bool {
    {
        let mut s = gate.state.lock().unwrap();
        s.probe = true;
    }
    gate.cv.notify_all();
    let before = gate.calls();
    let (locked, is_locked) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let path = path.to_path_buf();
    let other = std::thread::spawn(move || {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        locked.send(()).unwrap();
        let _ = released.recv();
        f.conn().execute_batch("ROLLBACK").unwrap();
    });
    is_locked.recv().unwrap();
    let attempt = app
        .write_queue()
        .submit_file(key, |f| {
            let r = f.conn().execute_batch("BEGIN IMMEDIATE");
            if r.is_ok() {
                f.conn().execute_batch("ROLLBACK").unwrap();
            }
            Ok(r.is_ok())
        })
        .await
        .unwrap();
    release.send(()).unwrap();
    tokio::task::spawn_blocking(move || other.join().unwrap())
        .await
        .unwrap();
    assert!(
        !attempt,
        "die Sperre der Prüfverbindung wurde nicht gehalten"
    );
    gate.calls() > before
}

/// Ergebnis eines gesteuerten Versuchs.
pub enum Attempt<T> {
    /// Gültiger Versuch: Ergebnis des Aufrufs und ob der Wartende am Tor anstand.
    Valid(Result<T, CmdError>, bool),
    /// Das Tor wurde vor dem Aufruf von der App entfernt (siehe Modulkommentar); der Versuch zählt nicht.
    GateLost,
}

/// Setzt das Tor, startet die zweite Verbindung mit `writer` und führt `call` aus. Scheitert `call`, wird geprüft, ob
/// das Tor noch sitzt; nur ein nachweislich entferntes Tor macht den Versuch ungültig.
pub async fn gated<T, F>(
    app: &App,
    key: &CrawlKey,
    path: &Path,
    writer: Writer,
    call: F,
) -> Attempt<T>
where
    F: Future<Output = Result<T, CmdError>>,
{
    let gate = install(app, key).await;
    let holder = hold(path, writer, gate.clone());
    let result = call.await;
    gate.finish();
    let waited = tokio::task::spawn_blocking(move || holder.join().unwrap())
        .await
        .unwrap();
    if result.is_err() && !waited && !still_installed(app, key, path, &gate).await {
        return Attempt::GateLost;
    }
    Attempt::Valid(result, waited)
}
