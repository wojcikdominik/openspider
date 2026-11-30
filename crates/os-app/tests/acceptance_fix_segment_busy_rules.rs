//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-app): CRAWL-134, Nachtrag 29.11.2026, Regel (1) und (2) über die
//! Commands `segment.reassign`, `sidebar.segments`, `segment.save` und die Live-Zuordnung der App: Schreibt eine zweite
//! Verbindung, während die Zuordnung an der Schreibsperre wartet, eine neue Regel fest, verwendet die Zuordnung diese
//! Regel, und die Konfiguration enthält danach die neue Regel (Auslegung des Orchestrators, 30.11.2026); Zuordnung,
//! Definitionen und Konfiguration sind in einem Schnappschuss stimmig.
//!
//! Fixture `tests/fixtures/acceptance-fix-segment-busy/shop.sql`. Der Busy-Handler sitzt auf der Verbindung der
//! Schreibwarteschlange der App (über `WriteQueue::submit_file`) und lässt den Wartenden erst wieder versuchen, wenn die
//! zweite Verbindung alle Schreibschritte festgeschrieben hat.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "runtime_common.rs"]
mod common;
#[path = "../../os-analyze/tests/acceptance_fix_segment_busy_rules_support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, CallCtx, CmdError, WindowId};
use os_model::{CrawlConfig, CrawlState};
use serde_json::{json, Value};
use support::*;

const KEY: &str = "fix-segment-busy-rules";

fn key() -> CrawlKey {
    CrawlKey(KEY.into())
}

async fn call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(CallCtx::for_window("main"), name, args).await
}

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

fn definition(name: &str, value: &str) -> Value {
    json!({
        "id": name.to_lowercase(), "name": name, "color": "#336699", "order": 0,
        "rules": { "kind": "cond", "column": "Address", "op": "contains", "value": value }
    })
}

/// App mit der Fixture (Zustand „Fertig“, schreibbar); Segment „Shop“ = `/produkt/`, aktuell zugeordnet.
async fn setup(dir: &Path) -> (App, PathBuf) {
    let app = common::new_app(dir);
    let (path, file) = shop(dir);
    drop(file);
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
        json!({ "segments": [definition("Shop", "/produkt/")] }),
    )
    .await
    .unwrap();
    assert_rules(&path, &[("Shop", "/produkt/")], "Ausgangslage");
    (app, path)
}

/// Busy-Handler auf der Verbindung der Schreibwarteschlange.
async fn gate_on_write_queue(app: &App) -> Arc<Gate> {
    app.write_queue()
        .submit_file(&key(), |f| Ok(install_gate(f.conn())))
        .await
        .unwrap()
}

async fn sidebar(app: &App) -> std::collections::BTreeMap<Option<String>, u64> {
    let rows = call(app, "sidebar.segments", json!({ "view": "indexability" }))
        .await
        .unwrap_or_else(|e| panic!("sidebar.segments: {e:?}"));
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["name"].as_str().map(String::from),
                r["urls"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn counts(pairs: &[(Option<&str>, u64)]) -> std::collections::BTreeMap<Option<String>, u64> {
    pairs
        .iter()
        .map(|(n, c)| (n.map(String::from), *c))
        .collect()
}

async fn join<T: Send + 'static>(h: std::thread::JoinHandle<T>) -> T {
    tokio::task::spawn_blocking(move || h.join().unwrap())
        .await
        .unwrap()
}

/// `segment.reassign`, während die zweite Verbindung `writer` ausführt; danach gilt `want`.
async fn reassign_under(writer: Writer, want: &[(&str, &str)], what: &str) {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    let gate = gate_on_write_queue(&app).await;
    let holder = hold(&path, writer, gate.clone());
    let result = outcome(&app, "segment.reassign", Value::Null).await;
    gate.finish();
    join(holder).await;
    result.unwrap_or_else(|e| panic!("{what}: segment.reassign: {e:?}"));
    assert_rules(&path, want, what);
}

// ---------------------------------------------------------------------------------------------------------------

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_uses_the_rule_committed_while_it_waited() {
    reassign_under(
        Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        &[("Shop", "/blog/")],
        "segment.reassign",
    )
    .await;
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_after_the_rule_was_removed_while_it_waited() {
    reassign_under(
        Writer::in_lock(|f| write_rules(f, Vec::new())),
        &[],
        "Regel entfernt",
    )
    .await;
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_after_two_changes_while_it_waited_uses_the_last() {
    reassign_under(
        Writer {
            before: Box::new(|_| {}),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            after: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        },
        &[("Shop", "/blog/")],
        "A → B → C",
    )
    .await;
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sidebar_stale_at_call_uses_the_rule_committed_while_it_waited() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    // B festgeschrieben (Zuordnung veraltet), unmittelbar danach hält die zweite Verbindung die Sperre und schreibt C.
    let gate = gate_on_write_queue(&app).await;
    let holder = hold(
        &path,
        Writer {
            before: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
            after: Box::new(|_| {}),
        },
        gate.clone(),
    );
    let side = sidebar(&app).await;
    gate.finish();
    join(holder).await;
    assert_eq!(
        side,
        counts(&[(Some("Shop"), 10), (None, 52)]),
        "Zähler nach C"
    );
    assert_rules(&path, &[("Shop", "/blog/")], "Seitenleiste nach dem Warten");
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segment_save_while_another_rule_is_committed_is_consistent() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    // Zwei Speicherungen treffen zusammen; die Spec regelt nicht, welche gilt (Bericht, Unklarheit). Geprüft: die
    // Speicherung des Nutzers gelingt nach dem Warten und ist danach in Konfiguration, Definitionen und Zuordnung stimmig.
    let gate = gate_on_write_queue(&app).await;
    let holder = hold(
        &path,
        Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        gate.clone(),
    );
    let result = call(
        &app,
        "segment.save",
        json!({ "segments": [definition("Shop", "/kategorie/")] }),
    )
    .await;
    gate.finish();
    let waited = join(holder).await;
    result.unwrap_or_else(|e| panic!("segment.save: {e:?}"));
    assert!(waited, "die Speicherung hat gewartet");
    assert_rules(&path, &[("Shop", "/kategorie/")], "Speicherung des Nutzers");
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_assignment_uses_the_rule_committed_while_it_waited() {
    // Der Auftrag der Live-Zuordnung beginnt in seinem eigenen Takt (250 ms). Beginnt er genau zwischen dem Festschreiben
    // von B und der Sperre, ordnet er B vor der Sperre zu und wartet nicht – dann ist die Lage nicht nachgestellt
    // (Linux-/Mini-Lauf 30.11.: 1 von 20). Bis zu drei frische Versuche; mindestens einer muss gewartet haben, und jeder
    // muss mit C enden.
    for attempt in 1..=3 {
        if live_assignment_attempt().await {
            return;
        }
        println!(
            "Live-Zuordnung hat in Versuch {attempt} nicht gewartet (vor der Sperre zugeordnet)"
        );
    }
    panic!("die Live-Zuordnung hat in drei Versuchen nie an der Sperre gewartet");
}

/// Ein Versuch; Ergebnis: hat die Live-Zuordnung an der Sperre gewartet?
async fn live_assignment_attempt() -> bool {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    // B festgeschrieben (die Live-Zuordnung der App wird damit tätig), unmittelbar danach hält die zweite Verbindung die
    // Sperre mit C. Kein Command: der Wartende ist der Auftrag der Live-Zuordnung in der Schreibwarteschlange.
    let gate = gate_on_write_queue(&app).await;
    let holder = hold(
        &path,
        Writer {
            before: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
            after: Box::new(|_| {}),
        },
        gate.clone(),
    );
    // Wartet die Live-Zuordnung nicht binnen 5 s an der Sperre, gibt die zweite Verbindung frei.
    let guard = gate.clone();
    let watchdog = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        guard.finish();
    });
    let waited = join(holder).await;
    watchdog.abort();

    let start = Instant::now();
    loop {
        let s = snapshot(&path);
        if s.definitions == s.config && s.assignment == s.expected {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "Live-Zuordnung kommt nicht zur Ruhe"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_rules(
        &path,
        &[("Shop", "/blog/")],
        "Live-Zuordnung nach dem Warten",
    );
    drop(app);
    waited
}

// spec: CRAWL-134
/// Messung zu Punkt 4 des Auftrags (keine Spec-Erwartung, daher `#[ignore]`): Seitenleiste mit aktueller Zuordnung,
/// während eine fremde Verbindung die Sperre 8 s hält (länger als die Wartezeit von 5 s).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Benchmark: Messung der Wartezeit unter fremder Schreibsperre, keine Spec-Erwartung"]
async fn probe_sidebar_with_nothing_to_do_under_a_long_foreign_lock() {
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = setup(dir.path()).await;
    let gate = Arc::new(Gate::default());
    let holder = hold_timed(
        &path,
        Writer::in_lock(|f| {
            f.set_meta("acceptance.fix_segment_busy", "gehalten")
                .unwrap()
        }),
        Duration::from_secs(8),
        gate.clone(),
    );
    let started = Instant::now();
    let result = call(&app, "sidebar.segments", json!({ "view": "indexability" })).await;
    let elapsed = started.elapsed();
    gate.finish();
    join(holder).await;
    println!(
        "PROBE sidebar.segments (aktuell, fremde Sperre 8 s): {} nach {elapsed:?}",
        match &result {
            Ok(_) => "Ok".to_string(),
            Err(e) => format!("Err {:?}", e.detail),
        }
    );
}
