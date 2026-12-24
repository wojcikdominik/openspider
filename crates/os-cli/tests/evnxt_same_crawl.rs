//! Woran evnxt denselben Crawl erkennt (12-evnxt.md, Abschnitt F „Zählung im Einzelnen“): `crawl_id`, `start_url` und
//! `started_at` bleiben bei jeder Fassung gleich.
//!
//! Der Test liegt hier, weil nur `os-cli` Engine, Analyse und Kopie zusammen kennt.
#[path = "../../os-engine/tests/lifecycle_support.rs"]
mod support;

use std::path::Path;

use os_analyze::analysis::run_after_crawl;
use os_model::{CancelToken, CrawlState, SystemClock};
use os_store::share::{build_copy, CopyRequest, PreparedCopy};
use support::*;

const IDENTITY: [&str; 3] = ["crawl_id", "start_url", "started_at"];

fn identity(manifest: &[(String, Option<String>)]) -> Vec<String> {
    IDENTITY
        .iter()
        .map(|key| {
            let (_, value) = manifest.iter().find(|(k, _)| k == key).unwrap();
            value.clone().unwrap_or_else(|| panic!("{key} fehlt"))
        })
        .collect()
}

fn copy(source: &Path, dest: &Path) -> PreparedCopy {
    build_copy(&CopyRequest {
        source,
        dest,
        secrets: &[],
        cancel: &CancelToken::new(),
        clock: &SystemClock,
        progress: &|_| {},
    })
    .unwrap()
}

// spec: CLOUD-014
#[tokio::test]
async fn pause_resume_and_a_new_analysis_keep_the_identity_of_the_crawl() {
    let dir = slow_site_dir(2);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.extraction.store_html = true;
    cfg.extraction.http_headers = true;

    let handle = start(cfg, &path, deps()).await;
    until_crawled(&handle, 30).await;
    handle.pause();
    let paused = run_to_end(handle).await;
    assert_eq!(paused.state, CrawlState::Paused);
    let first = identity(&open_ro(&path).manifest().unwrap());

    // Die Uhr des zweiten Laufs beginnt einen Tag später: Ein neu gesetzter Beginn fiele auch in ganzen Sekunden auf.
    let started = open_ro(&path).meta().unwrap().started_at.unwrap();
    let later = started.plus(std::time::Duration::from_secs(86_400));
    let cfg = resume_config(&path, &site, |_| {});
    let resumed = run_to_end(resume(cfg, &path, deps_from(later)).await).await;
    assert_eq!(resumed.state, CrawlState::Completed);
    assert_eq!(identity(&open_ro(&path).manifest().unwrap()), first);

    for round in ["eins.zst", "zwei.zst"] {
        run_after_crawl(&path, &CancelToken::new())
            .unwrap()
            .expect("Analyse gelaufen");
        assert_eq!(identity(&open_ro(&path).manifest().unwrap()), first);
        let prepared = copy(&path, &work.path().join(round));
        assert_eq!(identity(&prepared.manifest), first, "Kopie {round}");
    }
}
