//! Unabhängige Abnahmetests OUT-286 für `pause_crawl`/`resume_crawl` auf fremden Crawls: wer als erreichbar gilt, was in der
//! Steuerdatei steht und was bei fehlender Antwort geschieht. Erwartungen nur aus der Spec (OUT-286, AGENT-020, CRAWL-125).
//! Die Gegenseite (Besitzer) ist nach der Spec nachgebaut; Zeit läuft über eine `ManualClock`. Die Freigabe der
//! Werkzeugklasse prüft `os-cli/tests/acceptance_fernpause_cli.rs` am echten Server.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_mcp::tools::crawl::CrawlTool;
use os_mcp::{Tool, ToolContext, ToolError};
use os_model::time::{IdSource, SeededIds};
use os_model::{Clock, CrawlConfig, CrawlMode, ManualClock, Timestamp};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

const FOREIGN_PID: &str = "4294967294";
const NOW: &str = "2026-12-29T12:00:00.000Z";

fn now() -> Timestamp {
    Timestamp::from_db(NOW).unwrap()
}

fn ago(ms: i64) -> String {
    Timestamp::from_unix_millis(now().unix_millis() - ms).to_db()
}

fn crawl(dir: &Path, seed: u64, meta: &[(&str, &str)]) -> (String, PathBuf) {
    let created = Timestamp::from_db("2026-12-28T12:00:00.000Z").unwrap();
    let id = SeededIds::new(seed).new_crawl_id(created);
    let path = dir.join(format!("{id}.ospider"));
    let file = CrawlFile::create(
        &path,
        &CrawlInit {
            crawl_id: id,
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: String::new(),
            name: "fremd".into(),
            config: CrawlConfig::default(),
            created_at: created,
        },
        StorageProfile::Balanced,
    )
    .unwrap();
    file.set_meta("started_at", &created.to_db()).unwrap();
    file.set_meta("owner_kind", "cli").unwrap();
    for (key, value) in meta {
        file.set_meta(key, value).unwrap();
    }
    (id.to_string(), path)
}

fn meta(path: &Path, key: &str) -> String {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .get_meta(key)
        .unwrap()
        .unwrap_or_default()
}

/// Beobachtet den Crawl-Ordner; mit `answers` beantwortet er Anforderungen wie ein Besitzerprozess nach der Spec.
struct Folder {
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Vec<Value>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Folder {
    fn watch(crawl: PathBuf, answers: bool, clock: Option<Arc<ManualClock>>) -> Folder {
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (done, orders) = (Arc::clone(&stop), Arc::clone(&seen));
        let thread = std::thread::spawn(move || {
            let id = crawl.file_stem().unwrap().to_string_lossy().into_owned();
            let control = crawl.with_file_name(format!("{id}.control"));
            while !done.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(3));
                let Ok(text) = std::fs::read_to_string(&control) else {
                    continue;
                };
                // Atomar geschrieben: Jeder Lesezugriff sieht ein vollständiges JSON.
                let order: Value = serde_json::from_str(&text)
                    .unwrap_or_else(|e| panic!("halb geschriebene Steuerdatei ({e}): {text:?}"));
                if orders.lock().unwrap().last() != Some(&order) {
                    orders.lock().unwrap().push(order.clone());
                }
                if answers {
                    let file = CrawlFile::open(&crawl, OpenMode::ReadWrite).unwrap();
                    let state = if order["request"] == "pause" {
                        "Paused"
                    } else {
                        "Running"
                    };
                    file.set_meta("state", state).unwrap();
                    file.set_meta("control_ack", order["request_id"].as_str().unwrap())
                        .unwrap();
                    std::fs::remove_file(&control).unwrap();
                } else if let Some(clock) = &clock {
                    // Die Zeit vergeht, ohne dass jemand antwortet (auf beiden möglichen Uhren).
                    clock.advance(Duration::from_millis(100));
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        });
        Folder {
            stop,
            seen,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> Vec<Value> {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.take().unwrap().join().unwrap();
        let seen = self.seen.lock().unwrap().clone();
        seen
    }
}

async fn call(
    dir: &Path,
    clock: Arc<ManualClock>,
    tool: &'static str,
    id: &str,
) -> Result<(), ToolError> {
    let (dir, id) = (dir.to_path_buf(), id.to_owned());
    let run = tokio::task::spawn_blocking(move || {
        let mut ctx = ToolContext::new(dir);
        ctx.clock = clock;
        CrawlTool(tool)
            .call(&ctx, json!({"crawl_id": id}))
            .map(|_| ())
    });
    // Wartepunkt, kein Budget.
    tokio::time::timeout(Duration::from_secs(60), run)
        .await
        .expect("das Werkzeug antwortet nie")
        .unwrap()
}

/// Nicht erreichbar, älter, eigener Prozess, schon beendet oder im falschen Zustand: Fehler, nie eine Steuerdatei, die
/// Crawl-Datei bleibt gleich.
// spec: OUT-286
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_control_file_is_written_for_owners_that_cannot_take_requests() {
    let own = std::process::id().to_string();
    let fresh = ago(0);
    let stale = ago(5_001);
    let gone = ago(60_000);
    let owner = |state: &'static str, pid: &str, heartbeat: &str, control: Option<&'static str>| {
        let mut m = vec![
            ("state", state.to_owned()),
            ("owner_pid", pid.to_owned()),
            ("heartbeat_at", heartbeat.to_owned()),
        ];
        if let Some(c) = control {
            m.push(("control", c.to_owned()));
        }
        m
    };
    let cases = [
        (
            "ältere Version",
            owner("Running", FOREIGN_PID, &fresh, None),
            &["pause_crawl", "resume_crawl"][..],
        ),
        (
            "Fähigkeit aus",
            owner("Running", FOREIGN_PID, &fresh, Some("0")),
            &["pause_crawl", "resume_crawl"][..],
        ),
        (
            "Heartbeat 5001 ms",
            owner("Running", FOREIGN_PID, &stale, Some("1")),
            &["pause_crawl", "resume_crawl"][..],
        ),
        (
            "wartet, Heartbeat 5001 ms",
            owner("Paused", FOREIGN_PID, &stale, Some("1")),
            &["pause_crawl", "resume_crawl"][..],
        ),
        (
            "abgestürzt",
            owner("Running", FOREIGN_PID, &gone, Some("1")),
            &["pause_crawl"][..],
        ),
        (
            "beendet",
            owner("Completed", "", &fresh, Some("1")),
            &["pause_crawl", "resume_crawl"][..],
        ),
        (
            "pausiert ohne Besitzer",
            owner("Paused", "", &fresh, Some("1")),
            &["pause_crawl"][..],
        ),
        (
            "eigener Prozess",
            owner("Running", &own, &fresh, Some("1")),
            &["pause_crawl", "resume_crawl"][..],
        ),
        (
            "schon pausiert",
            owner("Paused", FOREIGN_PID, &fresh, Some("1")),
            &["pause_crawl"][..],
        ),
        (
            "läuft schon",
            owner("Running", FOREIGN_PID, &fresh, Some("1")),
            &["resume_crawl"][..],
        ),
    ];
    for (seed, (what, owner, tools)) in (1u64..).zip(cases) {
        let dir = tempfile::tempdir().unwrap();
        let borrowed: Vec<(&str, &str)> = owner.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (id, path) = crawl(dir.path(), seed, &borrowed);
        for &tool in tools {
            let folder = Folder::watch(path.clone(), false, None);
            let result = call(dir.path(), Arc::new(ManualClock::new(now())), tool, &id).await;
            let orders = folder.finish();
            assert!(result.is_err(), "{what}: {tool} muss scheitern");
            assert!(orders.is_empty(), "{what}: {tool} schrieb {orders:?}");
            for (key, value) in &owner {
                assert_eq!(meta(&path, key), *value, "{what}: {tool} änderte {key}");
            }
        }
        let left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.contains(".ospider") && !n.starts_with(".registry"))
            .collect();
        assert!(left.is_empty(), "{what}: übrig {left:?}");
    }
}

/// Grenze: Ein Heartbeat, der genau 5 s alt ist, gilt als erreichbar. Die Steuerdatei hat Form und Gültigkeit der Spec.
// spec: OUT-286
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reachable_owner_receives_a_well_formed_request() {
    let dir = tempfile::tempdir().unwrap();
    let (id, path) = crawl(
        dir.path(),
        1,
        &[
            ("state", "Running"),
            ("owner_pid", FOREIGN_PID),
            ("heartbeat_at", &ago(5_000)),
            ("control", "1"),
        ],
    );
    let clock = Arc::new(ManualClock::new(now()));
    let folder = Folder::watch(path.clone(), true, None);
    for tool in ["pause_crawl", "resume_crawl", "pause_crawl"] {
        call(dir.path(), clock.clone(), tool, &id)
            .await
            .unwrap_or_else(|e| panic!("{tool}: {e}"));
    }
    let orders = folder.finish();
    let requests: Vec<&str> = orders
        .iter()
        .map(|o| o["request"].as_str().unwrap())
        .collect();
    assert_eq!(requests, ["pause", "resume", "pause"]);
    let ids: std::collections::BTreeSet<&str> = orders
        .iter()
        .map(|o| o["request_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 3, "jede Anforderung hat ihre eigene Kennung");
    assert!(!ids.contains(""));
    for order in &orders {
        let until = Timestamp::from_db(order["valid_until"].as_str().unwrap()).unwrap();
        assert_eq!(
            until.unix_millis() - now().unix_millis(),
            10_000,
            "gültig 10 s ab der Anforderung: {order}"
        );
    }
    // Der Absender ändert weder Besitzer noch Heartbeat.
    assert_eq!(meta(&path, "owner_pid"), FOREIGN_PID);
    assert_eq!(meta(&path, "heartbeat_at"), ago(5_000));
}

/// Der Besitzer nimmt die Anforderung nie an: Das Werkzeug meldet einen Fehler und behauptet keine Pause.
// spec: OUT-286
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_owner_that_never_answers_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let (id, path) = crawl(
        dir.path(),
        1,
        &[
            ("state", "Running"),
            ("owner_pid", FOREIGN_PID),
            ("heartbeat_at", NOW),
            ("control", "1"),
        ],
    );
    let clock = Arc::new(ManualClock::new(now()));
    let folder = Folder::watch(path.clone(), false, Some(clock.clone()));
    let result = call(dir.path(), clock.clone(), "pause_crawl", &id).await;
    let orders = folder.finish();
    assert!(result.is_err());
    assert_eq!(orders.len(), 1, "{orders:?}");
    assert_eq!(meta(&path, "state"), "Running");
    assert!(clock.now() > now(), "die Uhr lief");
}
