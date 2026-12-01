//! Unabhängige Abnahme fix-segment-busy (os-app): CRAWL-134, Nachtrag 29.11.2026 – „Segmente neu zuordnen“
//! (`segment.reassign`) und Segment-Bereich der Seitenleiste (`sidebar.segments`) verwenden die zum Aufruf in der
//! Crawl-Datei gespeicherte Regel, warten auf die Schreibsperre eines anderen Schreibers und zeigen bei nur lesend
//! geöffneter Datei die gespeicherte Zuordnung.
//!
//! Erwartungen ausschließlich aus `docs/spec/01-crawl.md` (CRAWL-134 samt Nachtrag 29.11.2026); gelesen wurde nur die
//! öffentliche Schnittstelle (Commands, DTOs, Tabellen der Crawl-Datei). Fixture:
//! `tests/fixtures/acceptance-fix-segment-busy/shop.sql` (Nachbildung von `crawl-shop`: 62 interne URLs, davon 40
//! `/produkt/`, 10 `/blog/`; 2 externe URLs).
//!
//! Schreibsperre: eine zweite Verbindung hält `BEGIN IMMEDIATE`. Damit die Freigabe nachweislich erst erfolgt, wenn die
//! App auf die Sperre wartet, bekommt die Verbindung der Schreibwarteschlange (über `WriteQueue::submit_file`) einen
//! Busy-Handler, der das Warten meldet; scheitert die App sofort, wird er nie aufgerufen und die zweite Verbindung gibt
//! erst nach dem Ende des Commands frei. Keine Schlafzeit dient als Beweis.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "runtime_common.rs"]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use os_app::dto::config::CrawlConfigDto;
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, CallCtx, CmdError, WindowId};
use os_model::{
    CancelToken, CrawlConfig, CrawlState, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp,
};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

const SHOP: &str = include_str!("../../../tests/fixtures/acceptance-fix-segment-busy/shop.sql");
const INTERNAL: u64 = 62;
const KEY: &str = "fix-segment-busy";

// ---------------------------------------------------------------------------------------------------------------
// Hilfen

fn key() -> CrawlKey {
    CrawlKey(KEY.into())
}

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

/// App mit geöffneter Fixture (Zustand „Fertig“, schreibbar) und gespeichertem Segment „Shop“ (Adresse enthält
/// `/produkt/`).
async fn setup(dir: &Path) -> (App, PathBuf) {
    let app = common::new_app(dir);
    let path = common::make_crawl(dir, "shop.ospider");
    {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        file.conn().execute_batch(SHOP).unwrap();
        file.checkpoint_and_truncate().unwrap();
    }
    app.register_crawl(key(), &path);
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key: key(),
            path: path.clone(),
            config: Arc::new(CrawlConfig::default()),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
    call(
        &app,
        "segment.save",
        json!({ "segments": [definition("shop", "Shop", "Address", "/produkt/", 0)] }),
    )
    .await
    .unwrap();
    assert_eq!(
        stored(&path)["Shop"],
        internal_containing(&path, "/produkt/")
    );
    (app, path)
}

/// Segment in der Form der Commands (`segment.save`, UI-068).
fn definition(id: &str, name: &str, column: &str, value: &str, order: u32) -> Value {
    json!({
        "id": id, "name": name, "color": "#336699", "order": order,
        "rules": { "kind": "cond", "column": column, "op": "contains", "value": value }
    })
}

/// Segment in der Form der Konfiguration (CRAWL-134).
fn rule(name: &str, field: &str, value: &str) -> SegmentConfig {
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

async fn call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(ctx(), name, args).await
}

/// Command; eine Operation wird abgewartet (Fehler der Operation als `Err`).
async fn outcome(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let v = call(app, name, args).await?;
    let Some(op) = v.get("opId").and_then(Value::as_str) else {
        return Ok(v);
    };
    let status = tokio::time::timeout(Duration::from_secs(60), app.ops().wait(op))
        .await
        .expect("Operation endet")
        .expect("Operation bekannt");
    match status.error {
        Some(e) => Err(e),
        None => {
            assert_eq!(status.state, OpState::Done);
            Ok(status.result.unwrap_or(Value::Null))
        }
    }
}

/// Regel über den Konfigurationsdialog (`config.get` → `config.set`) geändert.
async fn set_rules(app: &App, list: Vec<SegmentConfig>) {
    let got = call(app, "config.get", Value::Null).await.unwrap();
    let mut cfg: CrawlConfig = serde_json::from_value(got["config"].clone()).unwrap();
    cfg.segments.list = list;
    let dto = CrawlConfigDto {
        schema_version: cfg.schema_version,
        generator: cfg.generator.clone(),
        config: serde_json::to_value(&cfg).unwrap(),
    };
    call(app, "config.set", serde_json::to_value(dto).unwrap())
        .await
        .expect("config.set");
    assert_eq!(
        rule_values(&path_of(app)),
        rule_list_values(&cfg.segments.list)
    );
}

/// Regel direkt in der Konfiguration der Crawl-Datei geändert (zweite Verbindung).
fn set_rules_in_file(path: &Path, list: Vec<SegmentConfig>) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let mut cfg = f.config().unwrap();
    cfg.segments.list = list;
    f.set_config(&cfg).unwrap();
}

fn path_of(app: &App) -> PathBuf {
    app.sessions()
        .current(&WindowId("main".into()))
        .unwrap()
        .path
}

fn ro(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap()
}

/// Liest mit `read` in **einer** Lesetransaktion (ein Schnappschuss der Datei). Die Live-Zuordnung der App kann jederzeit
/// eine stimmige neue Zuordnung festschreiben; getrennte Lesezugriffe könnten sonst Zuordnung und Definitionen aus zwei
/// verschiedenen, je für sich stimmigen Ständen mischen (Linux-CI, siehe Bericht „Nachtrag Linux-CI“).
fn snapshot<T>(path: &Path, read: impl FnOnce(&CrawlFile) -> T) -> T {
    let f = ro(path);
    f.conn().execute_batch("BEGIN DEFERRED").unwrap();
    let value = read(&f);
    f.conn().execute_batch("ROLLBACK").unwrap();
    value
}

fn rule_list_values(list: &[SegmentConfig]) -> Vec<(String, String)> {
    list.iter()
        .flat_map(|s| {
            s.groups
                .iter()
                .flat_map(|g| g.conditions.iter())
                .map(|c| (s.name.clone(), c.value.clone()))
        })
        .collect()
}

/// (Segment, Wert) aller Bedingungen der Konfiguration der Crawl-Datei.
fn rule_values(path: &Path) -> Vec<(String, String)> {
    rule_list_values(&ro(path).config().unwrap().segments.list)
}

fn values(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

/// Gespeicherte Zuordnung der Datei: Segmentname → Adressen.
fn stored(path: &Path) -> BTreeMap<String, BTreeSet<String>> {
    snapshot(path, stored_in)
}

fn stored_in(f: &CrawlFile) -> BTreeMap<String, BTreeSet<String>> {
    let names: Vec<String> = os_analyze::segments::saved_config(f)
        .unwrap()
        .segments
        .list
        .into_iter()
        .map(|s| s.name)
        .collect();
    let mut stmt = f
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

fn internal_containing(path: &Path, needle: &str) -> BTreeSet<String> {
    internal_containing_in(&ro(path), needle)
}

fn internal_containing_in(f: &CrawlFile, needle: &str) -> BTreeSet<String> {
    let mut stmt = f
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

fn internal_count(path: &Path) -> u64 {
    ro(path)
        .conn()
        .query_row("SELECT COUNT(*) FROM urls WHERE is_internal = 1", [], |r| {
            r.get(0)
        })
        .unwrap()
}

fn meta(path: &Path, key: &str) -> Option<String> {
    ro(path).get_meta(key).unwrap()
}

/// Segment-Bereich der Seitenleiste: Name (`None` = „Kein Segment“) → URLs.
async fn sidebar(app: &App) -> Result<BTreeMap<Option<String>, u64>, CmdError> {
    sidebar_in(app, ctx()).await
}

async fn sidebar_in(app: &App, ctx: CallCtx) -> Result<BTreeMap<Option<String>, u64>, CmdError> {
    let rows = app
        .dispatch(ctx, "sidebar.segments", json!({ "view": "indexability" }))
        .await?;
    Ok(rows
        .as_array()
        .expect("Zeilen")
        .iter()
        .map(|r| {
            (
                r["name"].as_str().map(String::from),
                r["urls"].as_u64().expect("urls"),
            )
        })
        .collect())
}

fn counts(pairs: &[(Option<&str>, u64)]) -> BTreeMap<Option<String>, u64> {
    pairs
        .iter()
        .map(|(n, c)| (n.map(String::from), *c))
        .collect()
}

/// CRAWL-134: jede URL höchstens ein Segment, keine externe URL, und die Segmentzähler der Seitenleiste ergeben mit
/// „Kein Segment“ die Anzahl interner URLs.
async fn assert_consistent(app: &App, path: &Path) {
    let f = ro(path);
    let (rows, distinct, external): (u64, u64, u64) = f
        .conn()
        .query_row(
            "SELECT COUNT(*), COUNT(DISTINCT sg.url_id), COALESCE(SUM(u.is_internal = 0), 0) \
             FROM url_segments sg JOIN urls u ON u.id = sg.url_id",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(rows, distinct, "höchstens ein Segment je URL");
    assert_eq!(external, 0, "keine externe URL in einem Segment");
    let side = sidebar(app).await.unwrap();
    if !side.is_empty() {
        assert_eq!(
            side.values().sum::<u64>(),
            internal_count(path),
            "Summe der Segmentzähler + „Kein Segment“ = interne URLs: {side:?}"
        );
    }
}

// --- Schreibsperre ---------------------------------------------------------------------------------------------------

#[derive(Default)]
struct GateState {
    waiting: bool,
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
    fn wait_for_waiter_or_end(&self) -> bool {
        let guard = self
            .cv
            .wait_while(self.state.lock().unwrap(), |s| !s.waiting && !s.done)
            .unwrap();
        guard.waiting
    }
}

unsafe extern "C" fn on_busy(data: *mut c_void, attempts: c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Zeiger aus `Arc::into_raw` in `install_gate`, nie freigegeben.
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

/// Busy-Handler [`on_busy`] auf der Verbindung der Schreibwarteschlange der App.
async fn install_gate(app: &App) -> Arc<Gate> {
    app.write_queue()
        .submit_file(&key(), |f| {
            let gate = Arc::new(Gate::default());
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

/// Wartezeit der Verbindung der Schreibwarteschlange.
async fn set_wait_time(app: &App, wait: Duration) {
    app.write_queue()
        .submit_file(&key(), move |f| {
            f.conn().busy_timeout(wait).unwrap();
            Ok(())
        })
        .await
        .unwrap();
}

fn hold_write_lock(path: &Path, sql: &'static str, gate: Arc<Gate>) -> JoinHandle<bool> {
    hold_write_lock_with(path, move |f| f.conn().execute_batch(sql).unwrap(), gate)
}

/// Wie [`hold_write_lock`]; `in_lock` läuft auf der zweiten Verbindung innerhalb der gehaltenen Sperre (z. B. eine
/// Regeländerung, die erst mit der Freigabe festgeschrieben wird).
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

const META_WRITE: &str =
    "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES ('acceptance.fix_segment_busy', 'gehalten')";

// ---------------------------------------------------------------------------------------------------------------
// (1) Gültige Regel zum Aufruf

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_right_after_a_rule_change_uses_the_new_rule_and_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;

    // Kriterium 1 des Nachtrags: „/produkt/“ → „/blog/“, danach sofort „Segmente neu zuordnen“.
    set_rules(&app, vec![rule("Shop", "Address", "/blog/")]).await;
    let result = outcome(&app, "segment.reassign", Value::Null)
        .await
        .unwrap();
    assert_eq!(result, json!({ "count": INTERNAL }));
    assert_eq!(
        stored(&path),
        BTreeMap::from([("Shop".to_string(), internal_containing(&path, "/blog/"))]),
        "Zuordnung nach „/blog/“"
    );
    assert_eq!(
        rule_values(&path),
        values(&[("Shop", "/blog/")]),
        "Konfiguration enthält weiter „/blog/“"
    );
    assert_consistent(&app, &path).await;

    // Mehrere Aufrufe hintereinander: kein Flattern, keine alte Regel.
    for _ in 0..3 {
        outcome(&app, "segment.reassign", Value::Null)
            .await
            .unwrap();
        assert_eq!(stored(&path)["Shop"], internal_containing(&path, "/blog/"));
        assert_eq!(rule_values(&path), values(&[("Shop", "/blog/")]));
    }
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_right_after_a_change_in_the_crawl_file_uses_the_new_rule() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    set_rules_in_file(&path, vec![rule("Shop", "Address", "/blog/")]);
    outcome(&app, "segment.reassign", Value::Null)
        .await
        .unwrap();
    assert_eq!(stored(&path)["Shop"], internal_containing(&path, "/blog/"));
    assert_eq!(stored(&path).len(), 1);
    assert_eq!(rule_values(&path), values(&[("Shop", "/blog/")]));
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sidebar_right_after_a_rule_change_counts_the_new_rule() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    assert_eq!(
        sidebar(&app).await.unwrap(),
        counts(&[(Some("Shop"), 40), (None, 22)])
    );

    // Kriterium 2 des Nachtrags: dieselbe Änderung, danach sofort der Segment-Bereich. Das Segment heißt danach „Blog“:
    // so fällt auch eine Statistik auf, die die Namen der alten Definitionen mit einer inzwischen von der Live-Zuordnung
    // erneuerten Zuordnung mischt.
    set_rules(&app, vec![rule("Blog", "Address", "/blog/")]).await;
    let first = sidebar(&app).await.unwrap();
    assert_eq!(
        first,
        counts(&[(Some("Blog"), 10), (None, 52)]),
        "Zähler der Regel „/blog/“"
    );
    for _ in 0..3 {
        assert_eq!(sidebar(&app).await.unwrap(), first, "kein Flattern");
    }
    assert_eq!(rule_values(&path), values(&[("Blog", "/blog/")]));
    assert_eq!(stored(&path)["Blog"], internal_containing(&path, "/blog/"));

    // Und zurück: die Seitenleiste folgt wieder sofort der gespeicherten Regel.
    set_rules(&app, vec![rule("Shop", "Address", "/produkt/")]).await;
    assert_eq!(
        sidebar(&app).await.unwrap(),
        counts(&[(Some("Shop"), 40), (None, 22)])
    );
    assert_eq!(rule_values(&path), values(&[("Shop", "/produkt/")]));
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sidebar_right_after_a_change_in_the_crawl_file_counts_the_new_rule() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    set_rules_in_file(&path, vec![rule("Blog", "Address", "/blog/")]);
    assert_eq!(
        sidebar(&app).await.unwrap(),
        counts(&[(Some("Blog"), 10), (None, 52)]),
        "Zähler der Regel „/blog/“"
    );
    assert_eq!(rule_values(&path), values(&[("Blog", "/blog/")]));
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn swapped_order_and_removed_rules_are_used_at_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    let shop = rule("Shop", "Address", "/produkt/");
    let all = rule("Alle Seiten", "Content Type", "html");
    set_rules(&app, vec![shop.clone(), all.clone()]).await;
    assert_eq!(
        sidebar(&app).await.unwrap(),
        counts(&[(Some("Shop"), 40), (Some("Alle Seiten"), 22), (None, 0)])
    );

    // Reihenfolge getauscht → die Produktseiten erhalten „Alle Seiten“ (CRAWL-134, Kriterium 2).
    set_rules(&app, vec![all.clone(), shop.clone()]).await;
    assert_eq!(
        sidebar(&app).await.unwrap(),
        counts(&[
            (Some("Alle Seiten"), INTERNAL),
            (Some("Shop"), 0),
            (None, 0)
        ])
    );
    outcome(&app, "segment.reassign", Value::Null)
        .await
        .unwrap();
    assert_eq!(
        stored(&path),
        BTreeMap::from([(
            "Alle Seiten".to_string(),
            internal_containing(&path, "https://shop.test/")
        )])
    );
    assert_eq!(
        rule_values(&path),
        values(&[("Alle Seiten", "html"), ("Shop", "/produkt/")])
    );

    // Regel entfernt (leere Segmentliste): kein Segmentzähler mehr, keine Zuordnung, Liste bleibt leer.
    set_rules(&app, Vec::new()).await;
    let side = sidebar(&app).await.unwrap();
    assert!(
        side.keys().all(Option::is_none),
        "kein Zähler eines entfernten Segments: {side:?}"
    );
    if let Some(n) = side.get(&None) {
        assert_eq!(*n, INTERNAL, "„Kein Segment“ = alle internen URLs");
    }
    outcome(&app, "segment.reassign", Value::Null)
        .await
        .unwrap();
    assert!(
        stored(&path).is_empty(),
        "keine URL trägt ein entferntes Segment"
    );
    assert!(rule_values(&path).is_empty(), "leere Liste bleibt leer");
}

// ---------------------------------------------------------------------------------------------------------------
// (2) Schreibsperre

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_waits_for_a_foreign_write_lock_released_within_the_wait_time() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;

    // Kriterium 3 des Nachtrags: eine zweite Verbindung hält die Schreibsperre, ändert darin die Regel
    // („/produkt/“ → „/blog/“) und gibt sie frei, sobald die Zuordnung wartet. Die wartende Neuzuordnung verwendet die
    // mit der Freigabe festgeschriebene Regel (Regel (1), Auslegung des Orchestrators vom 30.11.2026). Bis 30.11. legte
    // die zweite Verbindung hier eine URL ohne Änderungsfeed an – kein Produktfall (Entscheidung 30.11.2026).
    let gate = install_gate(&app).await;
    let holder = hold_write_lock_with(
        &path,
        |f| {
            let mut cfg = f.config().unwrap();
            cfg.segments.list = vec![rule("Shop", "Address", "/blog/")];
            f.set_config(&cfg).unwrap();
        },
        gate.clone(),
    );
    let result = outcome(&app, "segment.reassign", Value::Null).await;
    gate.finish();
    // Gewartet hat der Command oder die Live-Zuordnung (dieselbe Schreibwarteschlange, nicht unterscheidbar); den
    // eindeutigen Nachweis führt `segment_save_waits_for_a_foreign_write_lock_released_within_the_wait_time`.
    let _released_for_waiter = holder.join().unwrap();

    let result =
        result.unwrap_or_else(|e| panic!("Zuordnung meldet einen Fehler statt zu warten: {e:?}"));
    assert!(result["count"].as_u64().is_some(), "{result}");
    assert_new_rule_in_one_snapshot(&path);
    assert_consistent(&app, &path).await;
}

/// Zuordnung, Definitionen und Konfiguration in einem Schnappschuss: alle nach der Regel „Shop“ = `/blog/`.
fn assert_new_rule_in_one_snapshot(path: &Path) {
    snapshot(path, |f| {
        assert_eq!(
            rule_list_values(&f.config().unwrap().segments.list),
            values(&[("Shop", "/blog/")]),
            "Konfiguration"
        );
        assert_eq!(
            rule_list_values(&os_analyze::segments::saved_config(f).unwrap().segments.list),
            values(&[("Shop", "/blog/")]),
            "Definitionen der Zuordnung"
        );
        assert_eq!(
            stored_in(f),
            BTreeMap::from([("Shop".to_string(), internal_containing_in(f, "/blog/"))]),
            "Zuordnung nach der neuen Regel"
        );
    });
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segment_save_waits_for_a_foreign_write_lock_released_within_the_wait_time() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;

    // Speichern ordnet zu (CRAWL-134); ohne vorherige Regeländerung hat die Live-Zuordnung nichts zu tun, die
    // Schreibstelle unter der Sperre ist also allein die des Commands.
    let gate = install_gate(&app).await;
    let holder = hold_write_lock(&path, META_WRITE, gate.clone());
    let result = call(
        &app,
        "segment.save",
        json!({ "segments": [definition("shop", "Shop", "Address", "/blog/", 0)] }),
    )
    .await;
    gate.finish();
    let released_for_waiter = holder.join().unwrap();

    result.unwrap_or_else(|e| {
        panic!("Speichern unter fremder Schreibsperre meldet einen Fehler: {e:?}")
    });
    assert!(
        released_for_waiter,
        "die Zuordnung hat auf die Sperre gewartet"
    );
    assert_new_rule_in_one_snapshot(&path);
    assert_consistent(&app, &path).await;
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sidebar_waits_for_a_foreign_write_lock_and_counts_the_new_rule() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    set_rules(&app, vec![rule("Shop", "Address", "/blog/")]).await;

    let gate = install_gate(&app).await;
    let holder = hold_write_lock(&path, META_WRITE, gate.clone());
    let result = sidebar(&app).await;
    gate.finish();
    holder.join().unwrap();

    let side = result.unwrap_or_else(|e| panic!("Seitenleiste unter fremder Schreibsperre: {e:?}"));
    assert_eq!(side, counts(&[(Some("Shop"), 10), (None, 52)]));
    assert_eq!(rule_values(&path), values(&[("Shop", "/blog/")]));
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lock_held_beyond_the_wait_time_reports_an_error_and_keeps_the_previous_assignment() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    let before = stored(&path);
    let definitions = meta(&path, "segments.definitions");
    let representation = meta(&path, "segments.dto");
    let blog = json!({ "segments": [definition("shop", "Shop", "Address", "/blog/", 0)] });

    // Kurze Wartezeit der Verbindung (150 ms); die zweite Verbindung gibt erst nach dem Ende des Commands frei.
    // (`segment.save` statt einer Regeländerung mit `segment.reassign`: so kann die Live-Zuordnung nicht vorher
    // zuordnen und den Command zu einem Aufruf ohne Schreibzugriff machen.)
    set_wait_time(&app, Duration::from_millis(150)).await;
    let gate = Arc::new(Gate::default());
    let holder = hold_write_lock(&path, META_WRITE, gate.clone());
    let result = call(&app, "segment.save", blog.clone()).await;
    gate.finish();
    holder.join().unwrap();

    assert!(
        result.is_err(),
        "Fehler nach Ablauf der Wartezeit erwartet: {result:?}"
    );
    assert_eq!(stored(&path), before, "keine halbe Zuordnung");
    assert_eq!(meta(&path, "segments.definitions"), definitions);
    assert_eq!(meta(&path, "segments.dto"), representation);
    assert_eq!(
        rule_values(&path),
        values(&[("Shop", "/produkt/")]),
        "Konfiguration unverändert"
    );
    assert_consistent(&app, &path).await;

    // Nach der Freigabe gelingt dasselbe Speichern.
    set_wait_time(&app, os_app::write_queue::BUSY_TIMEOUT).await;
    call(&app, "segment.save", blog).await.unwrap();
    assert_eq!(stored(&path)["Shop"], internal_containing(&path, "/blog/"));
    assert_consistent(&app, &path).await;
}

// ---------------------------------------------------------------------------------------------------------------
// (3) Nur lesend geöffnete Crawl-Datei

/// Inhalt der Crawl-Datei samt `-wal`.
fn bytes(path: &Path) -> Vec<Vec<u8>> {
    ["", "-wal"]
        .iter()
        .map(|suffix| {
            let mut p = path.as_os_str().to_owned();
            p.push(suffix);
            std::fs::read(PathBuf::from(p)).unwrap_or_default()
        })
        .collect()
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_only_crawl_file_shows_the_stored_assignment_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    // Nur lesend geöffnet, so wie die App eine Sitzung ohne Schreibrecht führt (`session::control::open`: `writable =
    // false` und die Crawl-Datei in der Schreibwarteschlange abgemeldet). Danach die Regel in der Datei geändert (von
    // außen), Zuordnung noch nach „/produkt/“.
    //
    // Bis 01.12.2026 stellte der Test nur `writable` um: Ein Takt der Live-Zuordnung, der die Sitzung noch als schreibbar
    // gesehen hatte, konnte danach die von außen geänderte Regel zuordnen (Linux-CI, 01.12.2026). Abmelden und die
    // Sperrmarke unten schließen das aus: Danach nimmt die Schreibwarteschlange für diese Datei keinen Auftrag mehr an,
    // und alle vorher eingereihten sind abgeschlossen, bevor die Regel geändert wird.
    let mut session = app.sessions().current(&WindowId("main".into())).unwrap();
    session.writable = false;
    let key = session.key.clone();
    app.sessions().set_current(WindowId("main".into()), session);
    app.write_queue().unregister(&key);
    // Sperrmarke: Aufträge laufen strikt in der Reihenfolge des Einreihens; dieser scheitert (Datei abgemeldet), aber erst,
    // nachdem alle früher eingereihten Aufträge (auch das Schließen der Verbindung) gelaufen sind.
    let barrier = app.write_queue().submit_file(&key, |_| Ok(())).await;
    assert!(
        barrier.is_err(),
        "Schreibwarteschlange nimmt für die nur lesende Sitzung nichts mehr an"
    );
    set_rules_in_file(&path, vec![rule("Shop", "Address", "/blog/")]);
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.checkpoint_and_truncate().unwrap();
    }
    let before = bytes(&path);
    let assigned = stored(&path);

    for _ in 0..3 {
        let side = sidebar(&app)
            .await
            .unwrap_or_else(|e| panic!("Seitenleiste einer nur lesend geöffneten Datei: {e:?}"));
        assert_eq!(
            side,
            counts(&[(Some("Shop"), 40), (None, 22)]),
            "gespeicherte Zuordnung"
        );
    }
    assert_eq!(
        bytes(&path),
        before,
        "keine Schreibversuche (Datei und WAL unverändert)"
    );
    assert_eq!(stored(&path), assigned);
}

// ---------------------------------------------------------------------------------------------------------------
// (4) Abbruch

/// Die Datei ist stimmig: die gespeicherte Zuordnung ist vollständig die der alten oder der neuen Regel, passend zu
/// den gespeicherten Definitionen; die Konfiguration enthält weiter die neue Regel.
fn assert_old_or_new(path: &Path) {
    snapshot(path, |f| {
        let assigned = stored_in(f);
        let saved = os_analyze::segments::saved_config(f).unwrap();
        let rule = rule_list_values(&saved.segments.list);
        let expected = if rule == values(&[("Shop", "/produkt/")]) {
            internal_containing_in(f, "/produkt/")
        } else {
            assert_eq!(
                rule,
                values(&[("Shop", "/blog/")]),
                "Definitionen der Zuordnung"
            );
            internal_containing_in(f, "/blog/")
        };
        assert_eq!(
            assigned,
            BTreeMap::from([("Shop".to_string(), expected)]),
            "Zuordnung passt zu den Definitionen desselben Schnappschusses"
        );
        assert_eq!(
            rule_list_values(&f.config().unwrap().segments.list),
            values(&[("Shop", "/blog/")])
        );
    });
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_sidebar_and_reassign_leave_a_complete_assignment() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    set_rules_in_file(&path, vec![rule("Shop", "Address", "/blog/")]);

    // Seitenleiste mit bereits abgebrochener Marke.
    let cancel = CancelToken::new();
    cancel.cancel();
    let cancelled = CallCtx {
        window: WindowId("main".into()),
        cancel,
    };
    let _ = sidebar_in(&app, cancelled).await;
    assert_old_or_new(&path);

    // „Segmente neu zuordnen“ sofort nach dem Start abgebrochen.
    let op = call(&app, "segment.reassign", Value::Null).await.unwrap();
    let id = op["opId"].as_str().unwrap().to_string();
    app.ops().cancel(&id);
    let _ = tokio::time::timeout(Duration::from_secs(60), app.ops().wait(&id))
        .await
        .expect("Operation endet");
    assert_old_or_new(&path);

    // Danach gilt die neue Regel vollständig.
    assert_eq!(
        sidebar(&app).await.unwrap(),
        counts(&[(Some("Shop"), 10), (None, 52)])
    );
    outcome(&app, "segment.reassign", Value::Null)
        .await
        .unwrap();
    assert_eq!(stored(&path)["Shop"], internal_containing(&path, "/blog/"));
    assert_consistent(&app, &path).await;
}
