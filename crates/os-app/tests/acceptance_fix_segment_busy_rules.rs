//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-app): CRAWL-134, Nachtrag 29.11.2026, Regel (1) und (2) über die
//! Commands `segment.reassign`, `sidebar.segments`, `segment.save` und die Live-Zuordnung der App: Schreibt eine zweite
//! Verbindung, während die Zuordnung an der Schreibsperre wartet, eine neue Regel fest, verwendet die Zuordnung diese
//! Regel, und die Konfiguration enthält danach die neue Regel (Auslegung des Orchestrators, 30.11.2026); Zuordnung,
//! Definitionen und Konfiguration sind in einem Schnappschuss stimmig.
//!
//! Fixture `tests/fixtures/acceptance-fix-segment-busy/shop.sql`. Der Busy-Handler (Tor) sitzt auf der Verbindung der
//! Schreibwarteschlange der App und lässt den Wartenden erst wieder versuchen, wenn die zweite Verbindung alle
//! Schreibschritte festgeschrieben hat (`acceptance_fix_segment_busy_rules_gate`). Entfernt die App das Tor vor dem
//! Aufruf (Speichern von View-Fakten), ist das nachgewiesen und der Versuch wird frisch wiederholt (höchstens drei).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_fix_segment_busy_rules_gate;
#[path = "runtime_common.rs"]
mod common;
#[path = "../../os-analyze/tests/acceptance_fix_segment_busy_rules_support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_fix_segment_busy_rules_gate as wq;
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, CallCtx, CmdError, WindowId};
use os_model::{CrawlConfig, CrawlState};
use serde_json::{json, Value};
use support::*;
use wq::{gated, Attempt};

/// Höchstzahl der Versuche, falls die App das Tor vor dem Aufruf entfernt.
const ATTEMPTS: usize = 3;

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

/// `segment.reassign`, während die zweite Verbindung `writer()` ausführt; danach gilt `want`.
async fn reassign_under(writer: impl Fn() -> Writer, want: &[(&str, &str)], what: &str) {
    for attempt in 1..=ATTEMPTS {
        let dir = tempfile::tempdir().unwrap();
        let (app, path) = setup(dir.path()).await;
        let call = outcome(&app, "segment.reassign", Value::Null);
        match gated(&app, &key(), &path, writer(), call).await {
            Attempt::GateLost => {
                println!(
                    "{what}, Versuch {attempt}: Tor vor dem Aufruf entfernt, Versuch ungültig"
                );
                continue;
            }
            Attempt::Valid(result, _) => {
                result.unwrap_or_else(|e| panic!("{what}: segment.reassign: {e:?}"));
            }
        }
        assert_rules(&path, want, what);
        return;
    }
    panic!("{what}: in {ATTEMPTS} Versuchen wurde das Tor jedes Mal vor dem Aufruf entfernt");
}

// ---------------------------------------------------------------------------------------------------------------

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_uses_the_rule_committed_while_it_waited() {
    reassign_under(
        || Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        &[("Shop", "/blog/")],
        "segment.reassign",
    )
    .await;
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_after_the_rule_was_removed_while_it_waited() {
    reassign_under(
        || Writer::in_lock(|f| write_rules(f, Vec::new())),
        &[],
        "Regel entfernt",
    )
    .await;
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reassign_after_two_changes_while_it_waited_uses_the_last() {
    reassign_under(
        || Writer {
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
    for attempt in 1..=ATTEMPTS {
        let dir = tempfile::tempdir().unwrap();
        let (app, path) = setup(dir.path()).await;
        // B festgeschrieben (Zuordnung veraltet), unmittelbar danach hält die zweite Verbindung die Sperre und schreibt C.
        let writer = Writer {
            before: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
            after: Box::new(|_| {}),
        };
        let call = call(&app, "sidebar.segments", json!({ "view": "indexability" }));
        let rows = match gated(&app, &key(), &path, writer, call).await {
            Attempt::GateLost => {
                println!("Versuch {attempt}: Tor vor dem Aufruf entfernt, Versuch ungültig");
                continue;
            }
            Attempt::Valid(result, waited) => {
                let rows = result.unwrap_or_else(|e| panic!("sidebar.segments: {e:?}"));
                // Die Live-Zuordnung (Takt 250 ms) kann B genau zwischen dem Festschreiben und der Sperre zuordnen; dann
                // ist beim Aufruf nichts veraltet, er wartet nicht, und C folgt erst danach (Windows-CI 25.12.2026).
                // Die Lage ist dann nicht nachgestellt: frischer Versuch, mindestens einer muss gewartet haben.
                if !waited {
                    println!(
                        "Versuch {attempt}: nicht gewartet (B schon vor der Sperre zugeordnet)"
                    );
                    continue;
                }
                rows
            }
        };
        let side: std::collections::BTreeMap<Option<String>, u64> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["name"].as_str().map(String::from),
                    r["urls"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            side,
            counts(&[(Some("Shop"), 10), (None, 52)]),
            "Zähler nach C"
        );
        assert_rules(&path, &[("Shop", "/blog/")], "Seitenleiste nach dem Warten");
        return;
    }
    panic!("in {ATTEMPTS} Versuchen hat die Seitenleiste nie an der Sperre gewartet");
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segment_save_while_another_rule_is_committed_is_consistent() {
    // Zwei Speicherungen treffen zusammen; die Spec regelt nicht, welche gilt (Bericht, Unklarheit). Geprüft: die
    // Speicherung des Nutzers gelingt nach dem Warten und ist danach in Konfiguration, Definitionen und Zuordnung stimmig.
    for attempt in 1..=ATTEMPTS {
        let dir = tempfile::tempdir().unwrap();
        let (app, path) = setup(dir.path()).await;
        let writer = Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")]));
        let save = call(
            &app,
            "segment.save",
            json!({ "segments": [definition("Shop", "/kategorie/")] }),
        );
        match gated(&app, &key(), &path, writer, save).await {
            Attempt::GateLost => {
                println!("Versuch {attempt}: Tor vor dem Aufruf entfernt, Versuch ungültig");
                continue;
            }
            Attempt::Valid(result, waited) => {
                result.unwrap_or_else(|e| panic!("segment.save: {e:?}"));
                assert!(waited, "die Speicherung hat gewartet");
            }
        }
        assert_rules(&path, &[("Shop", "/kategorie/")], "Speicherung des Nutzers");
        return;
    }
    panic!("in {ATTEMPTS} Versuchen wurde das Tor jedes Mal vor dem Aufruf entfernt");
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
    let gate = wq::install(&app, &key()).await;
    let holder = wq::hold(
        &path,
        Writer {
            before: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
            after: Box::new(|_| {}),
        },
        gate.clone(),
    );
    // Wartet die Live-Zuordnung nicht binnen 5 s an der Sperre (Auftrag vor der Sperre oder Tor von der App entfernt),
    // gibt die zweite Verbindung frei; der Versuch zählt dann nicht.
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
