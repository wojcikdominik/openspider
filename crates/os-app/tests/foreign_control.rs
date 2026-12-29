//! Crawls anderer Prozesse aus der App pausieren und fortsetzen (OUT-286): Verwaltung, geöffnete Sitzung und Übernahme
//! nach dem Ende des Besitzers. Der Besitzer ist simuliert (`tests/hilfen/fremder_besitzer.rs`).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "../../../tests/hilfen/fremder_besitzer.rs"]
mod besitzer;
#[path = "session_common.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use besitzer::{occupy, Owner, FOREIGN_PID};
use common::*;
use os_app::App;
use os_model::{Clock, SystemClock};
use os_sched::history::{HistoryStore, RunRecord, RunResult};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

const ID: &str = "0199f000-0000-7000-8000-0000000d0001";

fn managed(app: &App) -> PathBuf {
    let dir = &app.config().paths.crawls;
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{ID}.ospider"));
    let file = create(&path, cfg());
    file.set_meta("crawl_id", ID).unwrap();
    insert(&file, 1, 1);
    path
}

fn meta(path: &Path, key: &str) -> Option<String> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.get_meta(key).unwrap().filter(|v| !v.is_empty())
}

async fn listed(app: &App) -> Value {
    call(app, "crawls.list", json!({"show":"all"})).await[0].clone()
}

async fn refused(app: &App, request: &str) -> os_app::CmdError {
    app.dispatch(ctx(), "crawls.control", json!({"id":ID,"request":request}))
        .await
        .unwrap_err()
}

fn control_files(path: &Path) -> usize {
    std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().ends_with(".control")
        })
        .count()
}

async fn until(what: &str, mut ready: impl AsyncFnMut() -> bool) {
    let began = std::time::Instant::now();
    while !ready().await {
        assert!(began.elapsed() < Duration::from_secs(30), "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// spec: OUT-286
// spec: OUT-228
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_management_pauses_and_resumes_a_crawl_in_its_own_process() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let path = managed(&app);
    let owner = Owner::start(&path, clock.clone());
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["owner"]["reachable"], true, "{row}");
    assert_eq!(row["crawl"]["owner"]["waiting"], Value::Null);

    call(&app, "crawls.control", json!({"id":ID,"request":"pause"})).await;
    until("wartet", async || {
        listed(&app).await["crawl"]["owner"]["waiting"] == true
    })
    .await;
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["phase"], "paused");
    assert_eq!(row["crawl"]["owner"]["kind"], "cli");
    assert_eq!(row["crawl"]["owner"]["pid"], FOREIGN_PID);
    assert_eq!(row["crawl"]["owner"]["controllable"], false);
    assert_eq!(row["canResume"], false, "nur sein Besitzer setzt ihn fort");
    // Wer führt, bestimmt weiter der Besitz: Löschen bleibt gesperrt.
    let status = operation(&app, "crawls.delete", json!({"ids":[ID]})).await;
    assert_eq!(status.error.unwrap().code, os_app::ErrorCode::Busy);
    let twice = refused(&app, "pause").await;
    assert_eq!(twice.message_key, "err-crawl-control-state");

    call(&app, "crawls.control", json!({"id":ID,"request":"resume"})).await;
    until("läuft", async || {
        listed(&app).await["crawl"]["phase"] == "running"
    })
    .await;
    assert_eq!(meta(&path, "owner_pid"), Some(FOREIGN_PID.to_string()));

    // Der Prozess verschwindet in der Pause: nach Ablauf des Heartbeats ein gewöhnlicher pausierter Crawl.
    call(&app, "crawls.control", json!({"id":ID,"request":"pause"})).await;
    until("pausiert", async || {
        meta(&path, "state").as_deref() == Some("Paused")
    })
    .await;
    drop(owner);
    clock.advance(Duration::from_secs(11));
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["phase"], "paused");
    assert_eq!(row["crawl"]["owner"]["live"], false);
    assert_eq!(row["crawl"]["owner"]["waiting"], Value::Null);
    assert_eq!(row["crawl"]["owner"]["reachable"], Value::Null);
}

// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreachable_owner_gets_no_control_file_and_a_silent_one_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let path = managed(&app);
    // Ältere Version ohne `control`.
    occupy(&path, "Running", false, clock.as_ref());
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["owner"]["live"], true);
    assert_eq!(row["crawl"]["owner"]["reachable"], Value::Null);
    let key = "err-crawl-owner-unreachable";
    assert_eq!(refused(&app, "pause").await.message_key, key);
    // Heartbeat älter als 5 s.
    occupy(&path, "Running", true, clock.as_ref());
    clock.advance(Duration::from_secs(6));
    assert_eq!(
        listed(&app).await["crawl"]["owner"]["reachable"],
        Value::Null
    );
    assert_eq!(refused(&app, "pause").await.message_key, key);
    assert_eq!(control_files(&path), 0);
    // Erreichbar nach den Metadaten, aber niemand antwortet.
    occupy(&path, "Running", true, clock.as_ref());
    let silent = refused(&app, "pause").await;
    assert_eq!(silent.message_key, "err-crawl-owner-no-answer");
    assert!(silent.retryable);
    assert_eq!(control_files(&path), 0);
}

// spec: OUT-286
// spec: CRAWL-149
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_waiting_only_for_hosts_is_named_so_and_accepts_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let path = managed(&app);
    occupy(&path, "Paused", true, clock.as_ref());
    let reason = |value: &str| {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        file.set_meta("pause_reason", value).unwrap();
    };
    reason("no_response");
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["phase"], "paused");
    assert_eq!(row["crawl"]["waitingForHosts"], true, "{row}");
    assert_eq!(row["crawl"]["owner"]["waiting"], Value::Null);
    assert_eq!(row["crawl"]["owner"]["reachable"], true);
    let summary = open(&app, &path).await;
    assert_eq!(summary.waiting_for_hosts, Some(true));
    // Die Anforderung geht hinaus; hier antwortet nur niemand.
    let silent = refused(&app, "pause").await;
    assert_eq!(silent.message_key, "err-crawl-owner-no-answer");

    // Eine angeforderte Pause ist eine gewöhnliche.
    reason("");
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["waitingForHosts"], Value::Null);
    assert_eq!(row["crawl"]["owner"]["waiting"], true);
    let twice = refused(&app, "pause").await;
    assert_eq!(twice.message_key, "err-crawl-control-state");

    // Ohne lebenden Besitzer prüft niemand mehr.
    reason("no_response");
    clock.advance(Duration::from_secs(11));
    let row = listed(&app).await;
    assert_eq!(row["crawl"]["waitingForHosts"], Value::Null);
}

// spec: OUT-286
// spec: UI-003
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_opened_foreign_crawl_reports_its_owner_and_refuses_the_own_commands() {
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let path = managed(&app);
    let _owner = Owner::start(&path, clock);
    let summary = open(&app, &path).await;
    assert_eq!(summary.owner.reachable, Some(true));
    for command in ["crawl.pause", "crawl.stop", "crawl.resume"] {
        let result = app.dispatch(ctx(), command, Value::Null).await;
        assert!(result.is_err(), "{command}");
    }
    assert_eq!(meta(&path, "state").as_deref(), Some("Running"));
    call(&app, "crawls.control", json!({"id":ID,"request":"pause"})).await;
    until("wartet", async || {
        open(&app, &path).await.owner.waiting == Some(true)
    })
    .await;
}

// spec: OUT-286
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_the_owner_was_killed_the_app_resumes_the_read_only_crawl_itself() {
    let site = os_testsite::TestSite::start_dir(fixture(), 0)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    cfg().save_default(&app.config().paths.settings).unwrap();
    call(
        &app,
        "crawl.start",
        serde_json::to_value(request(site.url("/"))).unwrap(),
    )
    .await;
    until("Crawl läuft", async || site.requests().len() >= 6).await;
    call(&app, "crawl.pause", Value::Null).await;
    let session = app.sessions().current(&window()).unwrap();
    call(&app, "crawl.clear", Value::Null).await;

    // Derselbe Crawl, jetzt pausiert von einem geplanten Lauf geführt.
    occupy(&session.path, "Paused", true, &SystemClock);
    let mut run = RunRecord::start("run-1", "nightly", "Nightly", SystemClock.now());
    run.crawl_id = Some(session.key.0.clone());
    run.result = RunResult::Failed;
    HistoryStore::in_settings(&app.config().paths.settings)
        .write(&run)
        .unwrap();
    let summary = open(&app, &session.path).await;
    assert!(!summary.owner.controllable);
    assert_eq!(summary.owner.waiting, Some(true));
    assert!(app
        .dispatch(ctx(), "crawl.resume", Value::Null)
        .await
        .is_err());

    // Der Prozess ist weg, sein Heartbeat veraltet.
    CrawlFile::open(&session.path, OpenMode::ReadWrite)
        .unwrap()
        .set_meta("heartbeat_at", "2026-01-01T00:00:00.000Z")
        .unwrap();
    call(&app, "crawl.resume", Value::Null).await;
    let mut notices = Vec::new();
    until("Hinweis auf fehlende Exporte", async || {
        notices.extend(app.assemble_tick().into_iter().flat_map(|t| t.notices));
        notices
            .iter()
            .any(|n| n.code == "crawl-resumed-without-task" && n.args["task"] == "Nightly")
    })
    .await;
    completed(&app).await;
    assert_eq!(meta(&session.path, "owner_pid"), None);
    assert_eq!(meta(&session.path, "control"), None);
}
