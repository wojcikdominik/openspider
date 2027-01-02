//! Unabhängige Abnahmetests OUT-286 für die App-Befehle: Anzeige fremder Besitzer in der Crawl-Verwaltung, `crawls.control`,
//! Fortsetzen nach dem Ende des Besitzers, Aufgabenliste. Erwartungen nur aus der Spec (OUT-286 mit Klarstellung vom
//! 29.12.2026, OUT-160, OUT-169, OUT-228, CRAWL-125). Der Besitzerprozess ist nach der Spec nachgebaut; Heartbeats laufen
//! über die `ManualClock` der App.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;

use common::*;
use os_app::dto::OpState;
use os_model::{Clock, ManualClock, Timestamp};
use os_sched::history::{HistoryStore, RunRecord, RunResult};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FOREIGN_PID: u32 = 4_294_967_294;

fn managed(app: &os_app::App, n: u32, state: &str, meta: &[(&str, &str)]) -> (String, PathBuf) {
    let id = format!("0199f000-0000-7000-8000-0000002860{n:02}");
    let dir = &app.config().paths.crawls;
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{id}.ospider"));
    let f = create(&path, cfg());
    f.set_meta("crawl_id", &id).unwrap();
    f.set_meta("state", state).unwrap();
    insert(&f, 1, 1);
    for (key, value) in meta {
        f.set_meta(key, value).unwrap();
    }
    (id, path)
}

fn ago(clock: &ManualClock, ms: i64) -> String {
    Timestamp::from_unix_millis(clock.now().unix_millis() - ms).to_db()
}

fn meta(path: &Path, key: &str) -> String {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .get_meta(key)
        .unwrap()
        .unwrap_or_default()
}

async fn row(app: &os_app::App, id: &str) -> Value {
    let list = call(app, "crawls.list", json!({"show":"all"})).await;
    list.as_array()
        .unwrap()
        .iter()
        .find(|i| i["crawl"]["crawlId"] == id)
        .unwrap_or_else(|| panic!("{id} fehlt in {list}"))
        .clone()
}

fn flag(row: &Value, name: &str) -> bool {
    row["crawl"]["owner"][name].as_bool().unwrap_or(false)
}

/// Beobachtet den Crawl-Ordner; mit `answers` antwortet er wie ein Besitzerprozess nach der Spec, sonst lässt er die Uhr
/// laufen, bis der Absender aufgibt.
struct Owner {
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Vec<Value>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Owner {
    fn run(crawl: PathBuf, answers: bool, clock: Arc<ManualClock>) -> Owner {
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
                } else {
                    clock.advance(Duration::from_millis(100));
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        });
        Owner {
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

async fn control(
    app: &os_app::App,
    id: &str,
    request: &str,
) -> Result<Value, os_app::dto::CmdError> {
    // Wartepunkt, kein Budget.
    tokio::time::timeout(
        Duration::from_secs(60),
        app.dispatch(ctx(), "crawls.control", json!({"id":id,"request":request})),
    )
    .await
    .expect("crawls.control antwortet nie")
}

/// Verwaltung: erreichbar nur mit `control = 1` und Heartbeat bis 5 s; der Zusatz „wartet auf Fortsetzen“ nur bei pausiertem
/// Crawl mit aktuellem Besitzer. Nicht erreichbar: Fehler und nie eine Steuerdatei.
// spec: OUT-286
// spec: OUT-228
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_crawl_management_offers_control_only_for_reachable_owners() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let pid = FOREIGN_PID.to_string();
    let own = std::process::id().to_string();
    // (Fall, Zustand, PID, Heartbeat-Alter, control, erreichbar, wartet)
    let cases = [
        (
            "läuft, frisch",
            "Running",
            pid.as_str(),
            0,
            Some("1"),
            true,
            false,
        ),
        (
            "läuft, 5000 ms",
            "Running",
            &pid,
            5_000,
            Some("1"),
            true,
            false,
        ),
        (
            "läuft, 5001 ms",
            "Running",
            &pid,
            5_001,
            Some("1"),
            false,
            false,
        ),
        ("ältere Version", "Running", &pid, 0, None, false, false),
        ("wartet", "Paused", &pid, 0, Some("1"), true, true),
        (
            "getötet in der Pause",
            "Paused",
            &pid,
            60_000,
            Some("1"),
            false,
            false,
        ),
        (
            "pausiert ohne Besitzer",
            "Paused",
            "",
            0,
            Some("1"),
            false,
            false,
        ),
        ("beendet", "Completed", "", 0, None, false, false),
        (
            "eigener Prozess",
            "Running",
            &own,
            0,
            Some("1"),
            false,
            false,
        ),
    ];
    for (n, (what, state, owner, age, capability, reachable, waiting)) in (1u32..).zip(cases) {
        let heartbeat = ago(&clock, age);
        let mut values = vec![
            ("owner_kind", "cli"),
            ("owner_pid", owner),
            ("heartbeat_at", heartbeat.as_str()),
        ];
        if let Some(c) = capability {
            values.push(("control", c));
        }
        let (id, path) = managed(&app, n, state, &values);
        let r = row(&app, &id).await;
        assert_eq!(flag(&r, "reachable"), reachable, "{what}: {r}");
        assert_eq!(flag(&r, "waiting"), waiting, "{what}: {r}");
        if state == "Paused" {
            assert_eq!(r["crawl"]["phase"], "paused", "{what}");
        }
        if waiting {
            assert_eq!(r["crawl"]["owner"]["pid"], FOREIGN_PID, "Zusatz nennt PID");
            assert_eq!(r["crawl"]["owner"]["kind"], "cli", "Zusatz nennt die Art");
            assert_eq!(
                r["canResume"], false,
                "nicht als zweiter Prozess fortsetzen"
            );
        }
        if !reachable {
            for request in ["pause", "resume"] {
                let watcher = Owner::run(path.clone(), false, clock.clone());
                let result = control(&app, &id, request).await;
                let orders = watcher.finish();
                assert!(result.is_err(), "{what}: {request}");
                assert!(orders.is_empty(), "{what}: {request} schrieb {orders:?}");
                assert_eq!(meta(&path, "state"), state, "{what}");
            }
        }
    }
    let unknown = "0199f000-0000-7000-8000-000000286099";
    assert!(control(&app, unknown, "pause").await.is_err());
}

/// „Pausieren“ und „Fortsetzen“ aus der Verwaltung und bei geöffnetem Crawl; Form der Steuerdatei nach der Spec.
// spec: OUT-286
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_and_resume_reach_the_owner_and_everything_else_stays_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let heartbeat = ago(&clock, 0);
    let pid = FOREIGN_PID.to_string();
    let (id, path) = managed(
        &app,
        1,
        "Running",
        &[
            ("owner_kind", "mcp-stdio"),
            ("owner_pid", &pid),
            ("heartbeat_at", &heartbeat),
            ("control", "1"),
        ],
    );
    let owner = Owner::run(path.clone(), true, clock.clone());
    control(&app, &id, "pause").await.unwrap();
    let r = row(&app, &id).await;
    assert_eq!(r["crawl"]["phase"], "paused", "{r}");
    assert!(flag(&r, "waiting"), "{r}");

    open(&app, &path).await;
    control(&app, &id, "resume").await.unwrap();
    assert_eq!(row(&app, &id).await["crawl"]["phase"], "running");
    // Weiterhin nicht steuerbar: Stoppen; auch die eigene Pause der App gilt nicht für fremde Crawls.
    for command in ["crawl.stop", "crawl.pause", "crawl.resume"] {
        assert!(
            app.dispatch(ctx(), command, Value::Null).await.is_err(),
            "{command}"
        );
    }
    let orders = owner.finish();
    let requests: Vec<&str> = orders
        .iter()
        .map(|o| o["request"].as_str().unwrap())
        .collect();
    assert_eq!(requests, ["pause", "resume"]);
    assert_ne!(orders[0]["request_id"], orders[1]["request_id"]);
    for order in &orders {
        assert!(order["request_id"].as_str().is_some_and(|i| !i.is_empty()));
        let until = Timestamp::from_db(order["valid_until"].as_str().unwrap()).unwrap();
        assert_eq!(until.unix_millis() - clock.now().unix_millis(), 10_000);
    }
    assert_eq!(meta(&path, "owner_pid"), pid);
}

/// Ohne Quittung meldet die App „Keine Antwort vom Besitzerprozess“ (deutscher Text zum Schlüssel des Fehlers).
// spec: OUT-286
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_silent_owner_is_reported_as_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let heartbeat = ago(&clock, 0);
    let pid = FOREIGN_PID.to_string();
    let (id, path) = managed(
        &app,
        1,
        "Running",
        &[
            ("owner_kind", "cli"),
            ("owner_pid", &pid),
            ("heartbeat_at", &heartbeat),
            ("control", "1"),
        ],
    );
    let texts = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/ui/i18n/de.ftl"),
    )
    .unwrap();
    let text_of = |key: &str| {
        texts
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key} = ")))
            .unwrap_or_else(|| panic!("{key} ohne Text"))
            .to_owned()
    };
    let owner = Owner::run(path.clone(), false, clock.clone());
    let err = control(&app, &id, "pause").await.unwrap_err();
    assert_eq!(owner.finish().len(), 1);
    assert_eq!(
        text_of(&err.message_key),
        "Keine Antwort vom Besitzerprozess"
    );
    assert_eq!(meta(&path, "state"), "Running");

    // Danach ist der Heartbeat veraltet: nicht erreichbar.
    clock.advance(Duration::from_secs(6));
    let err = control(&app, &id, "pause").await.unwrap_err();
    assert_eq!(
        text_of(&err.message_key),
        "Besitzerprozess nicht erreichbar – Steuerung nicht möglich"
    );
}

/// Solange der Besitzer wartet, lässt sich der Crawl in der App nicht löschen, verschieben (OUT-287) oder umbenennen
/// (Klarstellung 29.12.2026). Nach dem Ablauf des Heartbeats ist es ein gewöhnlicher pausierter Crawl.
// spec: OUT-286
// spec: OUT-228
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_crawl_is_protected_in_the_app_until_its_owner_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let heartbeat = ago(&clock, 0);
    let pid = FOREIGN_PID.to_string();
    let (id, path) = managed(
        &app,
        1,
        "Paused",
        &[
            ("owner_kind", "cli"),
            ("owner_pid", &pid),
            ("heartbeat_at", &heartbeat),
            ("control", "1"),
        ],
    );
    let before = std::fs::read(&path).unwrap();
    for (name, args) in [
        ("crawls.delete", json!({"ids":[id]})),
        ("crawls.move", json!({"ids":[id],"project":null})),
        ("crawls.rename", json!({"crawlId":id,"name":"Neu"})),
    ] {
        let code = match app.dispatch(ctx(), name, args).await {
            Err(e) => e.code,
            Ok(handle) => {
                let status = app
                    .ops()
                    .wait(
                        handle["opId"]
                            .as_str()
                            .unwrap_or_else(|| panic!("{name} lief")),
                    )
                    .await
                    .unwrap();
                status
                    .error
                    .unwrap_or_else(|| panic!("{name} wurde nicht abgewiesen"))
                    .code
            }
        };
        assert_eq!(code, os_app::ErrorCode::Busy, "{name}");
    }
    assert!(std::fs::read(&path).unwrap() == before);

    clock.advance(Duration::from_secs(11));
    let r = row(&app, &id).await;
    assert_eq!(r["crawl"]["phase"], "paused", "nicht „Unterbrochen“: {r}");
    assert!(!flag(&r, "waiting") && !flag(&r, "reachable"), "{r}");
    assert_eq!(r["canResume"], true);
    call(&app, "crawls.rename", json!({"crawlId":id,"name":"Neu"})).await;
    let status = operation(&app, "crawls.delete", json!({"ids":[id]})).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    assert!(!path.exists());
}

fn crawled(path: &Path) -> Vec<(String, Option<i64>, Option<i64>)> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT url,status_code,crawl_depth FROM urls WHERE in_tables = 1 ORDER BY url")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

/// Der Besitzer wurde in der Pause hart beendet: „Fortsetzen“ führt den Crawl im App-Prozess zu Ende, ohne eine URL doppelt
/// abzurufen. Gehörte er zu einem geplanten Lauf, sagt die App, dass dessen Exporte nicht mehr entstehen.
// spec: OUT-286
// spec: CRAWL-126
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_the_owner_died_the_app_resumes_the_crawl_itself() {
    let site = os_testsite::TestSite::start_dir(fixture(), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let first = app(dir.path());
    cfg().save_default(&first.config().paths.settings).unwrap();
    let started = call(
        &first,
        "crawl.start",
        serde_json::to_value(request(site.url("/"))).unwrap(),
    )
    .await;
    let id = started["crawlId"].as_str().unwrap().to_owned();
    let path = dir.path().join("crawls").join(format!("{id}.ospider"));
    let origin = site.url("/").trim_end_matches('/').to_owned();
    // Die robots.txt muss vor der Pause in der Datei stehen, sonst wäre ein zweiter Abruf erlaubt.
    let robots_stored = || {
        CrawlFile::open(&path, OpenMode::ReadOnly).is_ok_and(|f| {
            f.conn()
                .query_row(
                    "SELECT COUNT(*) FROM q_robots_files WHERE origin = ?1",
                    [&origin],
                    |r| r.get::<_, i64>(0),
                )
                .is_ok_and(|n| n > 0)
        })
    };
    tokio::time::timeout(Duration::from_secs(30), async {
        while site.requests().len() < 6 || !robots_stored() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    call(&first, "crawl.pause", Value::Null).await;
    call(&first, "crawl.clear", Value::Null).await;
    drop(first);
    {
        // So hinterlässt ihn ein wartender Prozess nach SIGKILL: Besitzer und Fähigkeit stehen noch da.
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        for (key, value) in [
            ("owner_kind", "cli"),
            ("owner_pid", "4294967294"),
            ("control", "1"),
            ("heartbeat_at", "2020-01-01T00:00:00.000Z"),
        ] {
            f.set_meta(key, value).unwrap();
        }
    }
    let now = Timestamp::now_utc();
    let mut run = RunRecord::start("run-1", "nightly", "Nachtlauf", now);
    run.crawl_id = Some(id.clone());
    run.finish(RunResult::Aborted, Some(130), now);
    HistoryStore::in_settings(dir.path()).write(&run).unwrap();

    let second = app(dir.path());
    let r = row(&second, &id).await;
    assert_eq!(r["crawl"]["phase"], "paused");
    assert_eq!(r["canResume"], true);
    let summary = open(&second, &path).await;
    assert!(summary.owner.controllable, "kein fremder Besitzer mehr");
    while second.assemble_tick().is_some() {}
    call(&second, "crawl.resume", Value::Null).await;
    let mut noted = false;
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            os_app::session::poll(&second).await.unwrap();
            while let Some(tick) = second.assemble_tick() {
                noted |= tick
                    .notices
                    .iter()
                    .any(|n| n.args.values().any(|v| v == "Nachtlauf"));
            }
            let done = second
                .sessions()
                .current(&window())
                .is_some_and(|s| s.state == os_model::CrawlState::Completed);
            if done && noted {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Crawl beendet und Hinweis auf die fehlenden Exporte der Aufgabe");
    assert_eq!(meta(&path, "owner_kind"), "app");
    assert_eq!(meta(&path, "owner_pid"), "");
    let actual = crawled(&path);
    let mut fetched = std::collections::BTreeMap::<String, usize>::new();
    for r in site.requests().into_iter().filter(|r| r.method == "GET") {
        *fetched
            .entry(format!("{}{}", r.host, r.path_and_query))
            .or_default() += 1;
    }
    // Jede Adresse genau einmal, auch die robots.txt jedes Hosts (die Seite verlinkt auch auf `localhost`): Beim Fortsetzen gilt die gespeicherte (CRAWL-126, 07.11.2026).
    fetched.retain(|_, count| *count > 1);
    assert!(fetched.is_empty(), "mehrfach abgerufen: {fetched:?}");

    let reference_dir = tempfile::tempdir().unwrap();
    let reference = app(reference_dir.path());
    cfg()
        .save_default(&reference.config().paths.settings)
        .unwrap();
    let started = call(
        &reference,
        "crawl.start",
        serde_json::to_value(request(site.url("/"))).unwrap(),
    )
    .await;
    completed(&reference).await;
    let full = reference_dir
        .path()
        .join("crawls")
        .join(format!("{}.ospider", started["crawlId"].as_str().unwrap()));
    assert_eq!(actual, crawled(&full));
}

/// Aufgabenliste und Historie zeigen den wartenden Lauf als `Paused` mit seinem Crawl (Ziel von „Pausieren“/„Fortsetzen“);
/// „Abbrechen“ bleibt möglich. Bricht der Lauf in der Pause weg, gilt er wie jeder abgestürzte als `Failed`.
// spec: OUT-286
// spec: OUT-160
// spec: OUT-169
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_task_list_shows_a_paused_run_and_can_still_cancel_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let text = include_str!("../../../tests/fixtures/out-m2-tasks/task-def-basic.json").replace(
        "{OUT}",
        &dir.path()
            .join("exports")
            .to_string_lossy()
            .replace('\\', "\\\\"),
    );
    let mut definition: Value = serde_json::from_str(&text).unwrap();
    definition["enabled"] = json!(false);
    definition["execution"]["maxPauseH"] = json!(6);
    app.ext::<os_app::commands::tasks::TasksState>()
        .set_planner(os_sched::planner::dry_run(
            os_sched::planner::Backend::Launchd,
            &dir.path().join("planner"),
        ));
    let task = call(&app, "tasks.save", json!({ "task": definition })).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let list = call(&app, "tasks.list", Value::Null).await;
    assert!(
        list[0]["lastRun"].is_null(),
        "Voraussetzung: noch kein Lauf"
    );
    let history = HistoryStore::in_settings(dir.path());
    // „Pausierte Läufe beenden nach (h)“ bleibt in der Aufgabe gespeichert.
    let stored = os_sched::tasks::TaskStore::in_settings(dir.path());
    assert_eq!(stored.get(&task).unwrap().execution.max_pause_h, Some(6));

    let crawl = "0199f000-0000-7000-8000-000000286010";
    let mut run = RunRecord::start("run-1", &task, "Nightly", Timestamp::now_utc());
    run.result = RunResult::Paused;
    run.crawl_id = Some(crawl.into());
    history.write(&run).unwrap();
    let list = call(&app, "tasks.list", Value::Null).await;
    let last = &list[0]["lastRun"];
    assert_eq!(last["state"], "paused", "{list}");
    assert_eq!(last["operation"]["cancellable"], true, "{list}");
    let rows = call(
        &app,
        "tasks.history",
        json!({"id": task, "offset": 0, "limit": 10}),
    )
    .await;
    assert_eq!(rows[0]["state"], "paused", "{rows}");
    assert!(rows[0].to_string().contains(crawl), "{rows}");
    call(
        &app,
        "op.cancel",
        json!({"opId": last["operation"]["opId"]}),
    )
    .await;
    tokio::time::timeout(Duration::from_secs(30), async {
        while !history.cancel_requested(&task, "run-1") {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Abbruchmarke für den pausierten Lauf");

    let mut dead = RunRecord::start("run-2", &task, "Nightly", Timestamp::now_utc());
    dead.result = RunResult::Paused;
    dead.heartbeat_at = "2020-01-01T00:00:00.000Z".into();
    history.write(&dead).unwrap();
    history.reconcile(Timestamp::now_utc());
    let dead = history.get(&task, "run-2").unwrap();
    assert_eq!(dead.result, RunResult::Failed);
    assert_eq!(dead.message.as_deref(), Some("unexpected termination"));
}
