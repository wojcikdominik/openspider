//! Anhalten mit wartendem Besitzer (OUT-286): Die Engine behält `owner_pid`, ein Ende des Crawls geht der Pause vor,
//! und „Fortsetzen“ ist während des Anhaltens als solches erkennbar.

#[path = "lifecycle_support.rs"]
mod support;

use std::time::Duration;

use os_engine::control::{waits, Listener};
use os_model::CrawlState;
use support::*;

// spec: OUT-286
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_crawl_keeps_its_owner_until_the_listener_ends() {
    let dir = slow_site_dir(5);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let cfg = config_for(&site, 1);
    let handle = start(cfg.clone(), &path, deps()).await;
    let id = open_ro(&path).meta().unwrap().crawl_id;
    let listener = Listener::start(&path, id, deps().clock, |_| {}).unwrap();
    until_crawled(&handle, 20).await;
    let reported = || open_ro(&path).get_meta("control").unwrap();
    while reported().is_none() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!waits(&path, &id).unwrap(), "die Engine crawlt noch");
    assert!(handle.resume_request(), "nichts hält an");
    handle.pause_and_wait();
    assert!(!handle.resume_request(), "fortsetzen muss der Wartende");
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);

    let own = std::process::id().to_string();
    assert_eq!(
        open_ro(&path).meta().unwrap().owner_pid.as_deref(),
        Some(own.as_str())
    );
    assert!(waits(&path, &id).unwrap());

    let handle = resume(cfg, &path, deps()).await;
    assert_eq!(run_to_end(handle).await.state, CrawlState::Completed);
    assert!(!waits(&path, &id).unwrap());
    // Mit dem gemeldeten Ende steht die Datei fest; die Annahme schreibt danach nichts mehr.
    let owner = open_ro(&path).get_meta("owner_pid").unwrap();
    assert_eq!(owner.as_deref().unwrap_or(""), "");
    assert_eq!(reported(), None);
    let ended = std::fs::read(&path).unwrap();
    drop(listener);
    assert_eq!(std::fs::read(&path).unwrap(), ended);
}

// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_end_of_the_crawl_wins_over_a_pause_that_comes_too_late() {
    let dir = slow_site_dir(0);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let handle = start(config_for(&site, 5), &path, deps()).await;
    let id = open_ro(&path).meta().unwrap().crawl_id;
    let mut progress = handle.watch();
    while progress.borrow().state == CrawlState::Running {
        progress.changed().await.unwrap();
    }
    handle.pause_and_wait();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Completed);
    assert_eq!(open_ro(&path).meta().unwrap().state, CrawlState::Completed);
    assert!(!waits(&path, &id).unwrap());
}
