//! CRAWL-149 in der App: Status der Host-Pause und `crawl.hostAction`. Ablauf und Zeiten der Pause prüft
//! `os-engine/tests/host_pause.rs` in simulierter Zeit.
#[path = "session_common.rs"]
mod common;

use common::*;
use os_app::{dto::*, session::feed::from_progress};
use os_model::{CrawlMode, CrawlState, PausedHost};
use serde_json::json;

fn running() -> os_model::Progress {
    let start = os_model::Timestamp::UNIX_EPOCH;
    let second = std::time::Duration::from_secs(1);
    os_engine::progress::ProgressTracker::new(start, second, None).snapshot(second * 2, 9, 12, 1)
}

fn status(p: &os_model::Progress) -> serde_json::Value {
    let mode = os_app::session::feed::mode(CrawlMode::Spider);
    let owner = CrawlOwner {
        reachable: None,
        waiting: None,
        kind: OwnerKind::App,
        pid: None,
        live: true,
        controllable: true,
    };
    serde_json::to_value(from_progress("c".into(), mode, owner, p)).unwrap()
}

// spec: CRAWL-149
// spec: UI-013
#[test]
fn the_status_names_paused_hosts_only_while_the_crawl_runs() {
    let mut p = running();
    let plain = status(&p);
    assert!(plain.get("pausedHosts").is_none() && plain.get("waitingForHosts").is_none());
    p.paused_hosts = vec![PausedHost {
        host: "down.site.test".into(),
        since_s: 65,
        next_check_s: Some(30),
        checking: false,
        waiting: 9,
    }];
    p.waiting_for_hosts = true;
    let paused = status(&p);
    assert_eq!(
        paused["pausedHosts"],
        json!([{"host": "down.site.test", "sinceS": 65, "nextCheckS": 30, "checking": false, "waiting": 9}])
    );
    assert_eq!(paused["waitingForHosts"], true);
    assert_eq!(paused["phase"], "running", "der Prozess prüft weiter");
    p.state = CrawlState::Paused;
    let ended = status(&p);
    assert!(ended.get("pausedHosts").is_none() && ended.get("waitingForHosts").is_none());
}

// spec: CRAWL-149
#[tokio::test(flavor = "multi_thread")]
async fn host_actions_need_a_running_crawl() {
    let home = tempfile::tempdir().unwrap();
    let app = app(home.path());
    let args = json!({"host": "down.site.test", "action": "giveUp"});
    let error = app
        .dispatch(ctx(), "crawl.hostAction", args.clone())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NoCrawl);

    let path = home.path().join("fertig.ospider");
    // Eine neue Datei steht auf `Running` und gälte als fremder laufender Crawl.
    let file = create(&path, cfg());
    file.set_meta("state", "Paused").unwrap();
    drop(file);
    open(&app, &path).await;
    let error = app
        .dispatch(ctx(), "crawl.hostAction", args)
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-crawl-not-running");
}
