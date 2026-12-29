//! Unabhängige Abnahme CRAWL-149 für die App-Schicht: pausierte Hosts im Tick, `crawl.hostAction` und fremde Crawls, die nur auf Hosts
//! warten, in der Crawl-Verwaltung. Erwartungen nur aus der Spec (CRAWL-149 mit Klarstellungen vom 29.12.2026, OUT-286).
//! Netz im Speicher, simulierte Uhr.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use os_app::dto::CrawlStatus;
use os_app::runtime::sessions::{EngineControl, SessionInfo};
use os_engine::testing::{test_deps, SimFetcher, SimSite, TokioClock};
use os_engine::{CrawlRequest, CrawlSource, EngineDeps};
use os_fetch::{Fetch, FetchOutcome, FetchPurpose, FetchRequest, FetchResult};
use os_model::{Clock, CrawlConfig, CrawlState, NoResponseReason, Timestamp};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

/// Website, die auf Ansage nicht mehr antwortet.
struct Switch {
    site: Arc<SimFetcher>,
    down: AtomicBool,
    asked: Mutex<usize>,
}

impl Switch {
    fn asked(&self) -> usize {
        *self.asked.lock().unwrap()
    }
}

impl Fetch for Switch {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            *self.asked.lock().unwrap() += 1;
            if req.purpose == FetchPurpose::RobotsTxt || !self.down.load(Ordering::SeqCst) {
                return self.site.fetch(req).await;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
            FetchResult {
                url: req.url,
                started_at: Timestamp::UNIX_EPOCH,
                outcome: FetchOutcome::NoResponse {
                    reason: NoResponseReason::ConnectionRefused,
                    detail: String::new(),
                    elapsed_ms: 1,
                },
            }
        })
    }
}

struct Session {
    app: os_app::App,
    net: Arc<Switch>,
    engine: Arc<EngineControl>,
    _dir: tempfile::TempDir,
}

impl Session {
    /// Ein laufender Crawl im Hauptfenster; nach 2 s simulierter Zeit fällt das Netz aus.
    async fn with_outage(cfg: CrawlConfig) -> Session {
        let dir = tempfile::tempdir().unwrap();
        let app = app(dir.path());
        let net = Arc::new(Switch {
            site: SimFetcher::new(
                SimSite::tree("site.test", 100).delay(Duration::from_millis(200)),
            ),
            down: AtomicBool::new(false),
            asked: Mutex::new(0),
        });
        let path = dir.path().join("crawl.ospider");
        os_engine::memory::set_probe(Some(Arc::new(|| os_engine::memory::Sample {
            physical_bytes: 16 << 30,
            available_bytes: 8 << 30,
            ..Default::default()
        })));
        let deps = EngineDeps {
            clock: TokioClock::new(),
            owner_kind: "app",
            ..test_deps()
        };
        let handle = os_engine::start_crawl(
            Arc::clone(&net),
            CrawlRequest {
                config: cfg.clone(),
                source: CrawlSource::Spider {
                    start_url: "https://site.test/".into(),
                },
                file: path.clone(),
                project: String::new(),
                name: String::new(),
            },
            deps,
        )
        .await
        .unwrap();
        os_engine::testing::pace_clock(&handle);
        let engine = Arc::new(EngineControl {
            handle: Mutex::new(Some(handle)),
        });
        let key = os_app::pool::CrawlKey("abnahme-host-pause".into());
        app.register_crawl(key.clone(), path.clone());
        app.sessions().set_current(
            window(),
            SessionInfo {
                key,
                path,
                config: Arc::new(cfg),
                state: CrawlState::Running,
                writable: true,
                engine: Some(Arc::clone(&engine)),
            },
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        net.down.store(true, Ordering::SeqCst);
        Session {
            app,
            net,
            engine,
            _dir: dir,
        }
    }

    /// Lässt die Ticks (100 ms) laufen, bis der Crawl-Status passt.
    async fn until(&self, what: &str, cond: impl Fn(&CrawlStatus) -> bool) -> CrawlStatus {
        let mut last = None;
        for _ in 0..6_000 {
            os_app::session::poll(&self.app).await.unwrap();
            if let Some(status) = self.app.assemble_tick().and_then(|t| t.crawl) {
                if cond(&status) {
                    return status;
                }
                last = Some(status);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{what}: {last:?}");
    }

    async fn until_waiting(&self) -> CrawlStatus {
        self.until("Pausiert – keine Antwort", |s| {
            s.waiting_for_hosts == Some(true)
        })
        .await
    }

    async fn act(&self, action: &str) {
        let args = json!({"host": "site.test", "action": action});
        call(&self.app, "crawl.hostAction", args).await;
    }

    async fn end(self) -> CrawlState {
        let handle = self.engine.handle.lock().unwrap().take().unwrap();
        handle.wait().await.unwrap().state
    }
}

fn by_hand() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 0;
    cfg
}

// spec: CRAWL-149
// acceptance: independent
#[tokio::test(start_paused = true)]
async fn the_tick_names_the_paused_host_and_the_waiting_crawl_until_it_ends() {
    let s = Session::with_outage(CrawlConfig::default()).await;
    let status = s.until_waiting().await;
    let hosts = status.paused_hosts.expect("pausierte Hosts");
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].host, "site.test");
    assert!(hosts[0].since_s >= 59, "{hosts:?}");
    assert!(hosts[0].waiting >= 5, "{hosts:?}");
    assert!(
        hosts[0].checking || hosts[0].next_check_s.is_some(),
        "{hosts:?}"
    );
    s.net.down.store(false, Ordering::SeqCst);
    s.until("Pause vorbei", |s| {
        s.paused_hosts.is_none() && s.waiting_for_hosts.is_none()
    })
    .await;
    assert_eq!(s.end().await, CrawlState::Completed);
}

// spec: CRAWL-149
// acceptance: independent
// „Jetzt prüfen“, „Fortsetzen“, „Host aufgeben“ wirken auf den laufenden Crawl.
#[tokio::test(start_paused = true)]
async fn host_action_checks_resumes_and_gives_up() {
    let s = Session::with_outage(by_hand()).await;
    let status = s.until_waiting().await;
    assert_eq!(status.paused_hosts.unwrap()[0].next_check_s, None);
    let before = s.net.asked();
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(s.net.asked(), before, "ohne automatische Wiederaufnahme");
    s.act("check").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(s.net.asked(), before + 1, "genau ein Prüfabruf");
    s.until_waiting().await;
    s.net.down.store(false, Ordering::SeqCst);
    s.act("resume").await;
    s.until("fortgesetzt", |s| s.paused_hosts.is_none()).await;
    assert_eq!(s.end().await, CrawlState::Completed);

    let s = Session::with_outage(by_hand()).await;
    s.until_waiting().await;
    let before = s.net.asked();
    s.act("giveUp").await;
    let net = Arc::clone(&s.net);
    assert_eq!(s.end().await, CrawlState::Completed);
    assert_eq!(net.asked(), before, "aufgeben ohne Abruf");
}

// spec: CRAWL-149
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_action_without_a_running_crawl_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let args = json!({"host": "site.test", "action": "check"});
    let result = app.dispatch(ctx(), "crawl.hostAction", args).await;
    assert!(result.is_err(), "{result:?}");
}

/// Crawl eines anderen Prozesses, der nur auf Hosts wartet.
fn foreign_waiting(app: &os_app::App, now: Timestamp) -> (String, PathBuf) {
    let id = "0199f000-0000-7000-8000-000000014901".to_string();
    let dir = &app.config().paths.crawls;
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{id}.ospider"));
    let file = create(&path, cfg());
    insert(&file, 1, 1);
    let heartbeat = now.to_db();
    for (key, value) in [
        ("crawl_id", id.as_str()),
        ("state", "Paused"),
        ("pause_reason", os_engine::host_pause::PAUSE_REASON),
        ("owner_kind", "cli"),
        ("owner_pid", "4294967294"),
        ("heartbeat_at", heartbeat.as_str()),
        ("control", "1"),
    ] {
        file.set_meta(key, value).unwrap();
    }
    (id, path)
}

// spec: CRAWL-149
// spec: OUT-286
// acceptance: independent
// Klarstellung „Crawl-Pause von außen“: „Pausiert – keine Antwort“ statt „wartet auf Fortsetzen“. Geprüft wird das Feld, mit dem die App
// denselben Zustand des eigenen Crawls meldet (`waitingForHosts`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_crawl_management_tells_waiting_for_hosts_from_waiting_to_resume() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let (id, _path) = foreign_waiting(&app, clock.now());
    let list = call(&app, "crawls.list", json!({"show": "all"})).await;
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["crawl"]["crawlId"] == id.as_str())
        .unwrap();
    assert_eq!(row["crawl"]["waitingForHosts"], true, "{row}");
    assert_ne!(row["crawl"]["owner"]["waiting"], true, "{row}");
    assert_eq!(row["crawl"]["owner"]["reachable"], true, "{row}");
    assert_eq!(row["canResume"], false, "nicht als zweiter Prozess: {row}");
}

// spec: CRAWL-149
// spec: OUT-286
// acceptance: independent
// „Pausieren“ und „Fortsetzen“ aus der App gehen an den Besitzerprozess, obwohl der Zustand schon `Paused` ist.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_that_waits_for_hosts_accepts_pause_and_resume_from_the_app() {
    for request in ["pause", "resume"] {
        let dir = tempfile::tempdir().unwrap();
        let (app, clock) = manual_app(dir.path());
        let (id, path) = foreign_waiting(&app, clock.now());
        let control = path.with_file_name(format!("{id}.control"));
        let done = Arc::new(AtomicBool::new(false));
        let orders = Arc::new(Mutex::new(Vec::<Value>::new()));
        // Besitzerprozess nach der Spec (OUT-286): ausführen, quittieren, Datei löschen.
        let owner = {
            let (done, orders) = (Arc::clone(&done), Arc::clone(&orders));
            std::thread::spawn(move || {
                while !done.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(3));
                    let Ok(text) = std::fs::read_to_string(&control) else {
                        continue;
                    };
                    let order: Value = serde_json::from_str(&text).unwrap();
                    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
                    let state = if order["request"] == "pause" {
                        "Paused"
                    } else {
                        "Running"
                    };
                    file.set_meta("pause_reason", "").unwrap();
                    file.set_meta("state", state).unwrap();
                    file.set_meta("control_ack", order["request_id"].as_str().unwrap())
                        .unwrap();
                    orders.lock().unwrap().push(order);
                    std::fs::remove_file(&control).unwrap();
                }
            })
        };
        // Wartepunkt, kein Budget.
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            app.dispatch(
                ctx(),
                "crawls.control",
                json!({"id": id, "request": request}),
            ),
        )
        .await
        .expect("crawls.control antwortet nie");
        done.store(true, Ordering::SeqCst);
        owner.join().unwrap();
        assert!(result.is_ok(), "{request}: {result:?}");
        let orders = orders.lock().unwrap();
        assert_eq!(orders.len(), 1, "{orders:?}");
        assert_eq!(orders[0]["request"], request);
    }
}
