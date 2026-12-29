//! Zweck „extern“ für URLs des eigenen Hosts außerhalb des Startordners (01 CRAWL-010, Klärung 1 zu S4/S5): Im
//! Unterordner-Modus wird eine solche URL einmal geprüft und nie ausgewertet – auch wenn sie in der ausgelagerten
//! Warteschlange stand (K-78 b), der Crawl zwischendurch pausierte (CRAWL-126) oder die Datei aus einer älteren Version
//! stammt.
//!
//! Die Fenstergröße der Warteschlange gilt prozessweit; die Tests dieser Datei laufen deshalb nacheinander.

#[path = "lifecycle_support.rs"]
mod support;

use std::path::Path;

use os_engine::queue::set_window_override;
use os_engine::{start_crawl, CrawlHandle, CrawlRequest, CrawlSource};
use os_model::{CrawlConfig, CrawlState, EndReason, UrlId};
use os_testsite::TestSite;
use support::*;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const FIXTURE: &str = "crawl-external/ordner";

/// Alles, was der Crawl abrufen darf (ohne robots.txt), sortiert: die Links der geprüften Shop-Seiten fehlen.
const EXPECTED: &[&str] = &[
    "/bilder/logo.png",
    "/blog/",
    "/blog/a",
    "/blog/b",
    "/blog/c",
    "/shop/1",
    "/shop/2",
    "/shop/3",
    "/shop/4",
    "/shop/5",
    "/shop/6",
    "/shop/7",
    "/shop/8",
    "/shop/weiter",
    "/shop/ziel",
];

fn folder_config(site: &TestSite) -> CrawlConfig {
    let mut cfg = config_for(site, 1);
    cfg.scope.subfolder_only = true;
    cfg.scope.crawl_outside_start_folder = true;
    // gedrosselt, damit Pause und Auslagerung greifen, bevor die kleine Fixture fertig ist
    cfg.speed.max_urls_per_sec = Some(20.0);
    cfg
}

async fn start_blog(cfg: CrawlConfig, path: &Path) -> CrawlHandle {
    let deps = deps();
    let fetcher = http_fetcher(&cfg, &deps);
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: url("/blog/"),
        },
        file: path.to_path_buf(),
        project: "extern".to_string(),
        name: "extern".to_string(),
    };
    start_crawl(fetcher, request, deps).await.unwrap()
}

/// Abgerufene Pfade (ohne robots.txt), sortiert, Wiederholungen eingeschlossen.
fn fetched(site: &TestSite) -> Vec<String> {
    let mut out: Vec<String> = site
        .requests()
        .into_iter()
        .map(|r| r.path_and_query)
        .filter(|p| p != "/robots.txt")
        .collect();
    out.sort();
    out
}

/// Verweise, die von URLs außerhalb des Ordners ausgehen, ohne die Weiterleitung selbst.
fn outlinks_outside(path: &Path) -> i64 {
    scalar(
        &open_ro(path),
        "SELECT COUNT(*) FROM links l JOIN urls u ON u.id = l.source_id \
         WHERE u.url LIKE '%/shop/%' AND l.link_type <> 'HTTP Redirect'",
    )
}

fn sql(path: &Path, text: &str) {
    let file = os_store::CrawlFile::open(path, os_store::OpenMode::ReadWrite).unwrap();
    file.conn().execute_batch(text).unwrap();
}

/// Crawlt bis kurz nach der Startseite und pausiert; die Shop-URLs warten dann noch.
async fn paused_after_start(site: &TestSite, path: &Path, f: impl FnOnce(&mut CrawlConfig)) {
    let mut cfg = folder_config(site);
    f(&mut cfg);
    let handle = start_blog(cfg, path).await;
    until_crawled(&handle, 1).await;
    handle.pause();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);
    let waiting = scalar(
        &open_ro(path),
        "SELECT COUNT(*) FROM queue q JOIN urls u ON u.id = q.url_id WHERE u.url LIKE '%/shop/%'",
    );
    assert!(waiting >= 5, "nur {waiting} wartende Shop-URLs");
}

async fn finish(site: &TestSite, path: &Path) {
    let cfg = resume_config(path, site, |c| c.speed.max_urls_per_sec = None);
    let end = run_to_end(resume(cfg, path, deps()).await).await;
    assert_eq!(end.end_reason, Some(EndReason::QueueEmpty));
}

// spec: CRAWL-010, CRAWL-156
#[tokio::test]
async fn a_spilled_url_outside_the_folder_is_still_only_checked() {
    let _serial = SERIAL.lock().await;
    let loaded = || {
        let c: std::collections::BTreeMap<_, _> = os_engine::diag::snapshot().into_iter().collect();
        c["q_loaded"]
    };
    set_window_override(Some(2));
    let before = loaded();
    let site = TestSite::start(FIXTURE).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let end = run_to_end(start_blog(folder_config(&site), &path).await).await;
    set_window_override(None);
    assert_eq!(end.end_reason, Some(EndReason::QueueEmpty));
    assert!(loaded() > before, "nichts kam aus der Datei zurück");
    assert_eq!(fetched(&site), EXPECTED);
    assert_eq!(outlinks_outside(&path), 0);
}

// spec: CRAWL-010, CRAWL-126, CRAWL-156
#[tokio::test]
async fn a_resumed_crawl_still_only_checks_urls_outside_the_folder() {
    let _serial = SERIAL.lock().await;
    let reference = TestSite::start(FIXTURE).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let ref_path = crawl_file_in(&work, "ref.ospider");
    run_to_end(start_blog(folder_config(&reference), &ref_path).await).await;
    assert_eq!(fetched(&reference), EXPECTED);

    // Ohne Auslagerung und mit einem kleinen Fenster (dann bleibt der Rest der Warteschlange in der Datei).
    for (window, name) in [(None, "ram.ospider"), (Some(2), "fenster.ospider")] {
        let site = TestSite::start(FIXTURE).await.unwrap();
        let path = crawl_file_in(&work, name);
        paused_after_start(&site, &path, |_| {}).await;
        set_window_override(window);
        finish(&site, &path).await;
        set_window_override(None);
        assert_eq!(fetched(&site), EXPECTED, "{name}");
        assert_eq!(outlinks_outside(&path), 0, "{name}");
        assert_eq!(snapshot(&path), snapshot(&ref_path), "{name}");
    }
}

/// Eine Datei, die eine ältere Version in dieser Lage pausiert hat, kennt die Markierung der externen Prüfungen nicht; eine
/// noch ältere (vor Schema 4) auch keinen gespeicherten Fundweg.
// spec: CRAWL-010, CRAWL-126, CRAWL-156
#[tokio::test]
async fn a_crawl_paused_by_an_older_version_continues_correctly() {
    let _serial = SERIAL.lock().await;
    let work = tempfile::tempdir().unwrap();
    for (name, strip) in [
        ("alt", "DELETE FROM url_flags;"),
        (
            "sehr-alt",
            "DELETE FROM url_flags; DELETE FROM discovery_edges;",
        ),
    ] {
        let site = TestSite::start(FIXTURE).await.unwrap();
        let path = crawl_file_in(&work, &format!("{name}.ospider"));
        paused_after_start(&site, &path, |_| {}).await;
        sql(&path, strip);
        finish(&site, &path).await;
        assert_eq!(fetched(&site), EXPECTED, "{name}");
        assert_eq!(outlinks_outside(&path), 0, "{name}");
        // Das Bild außerhalb des Ordners ist keine externe Prüfung, jede Shop-URL ist eine.
        let mut marked: Vec<String> = open_ro(&path)
            .conn()
            .prepare(
                "SELECT u.url FROM url_flags f JOIN urls u ON u.id = f.url_id \
                 WHERE f.flag = 'external_check'",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        marked.sort();
        let shop: Vec<String> = EXPECTED
            .iter()
            .filter(|p| p.starts_with("/shop/"))
            .map(|p| url(p))
            .collect();
        assert_eq!(marked, shop, "{name}");
    }
}

// spec: CRAWL-010, CRAWL-030, CRAWL-126
#[tokio::test]
async fn follow_mode_keeps_the_purpose_of_a_redirect_target_outside_the_folder() {
    let _serial = SERIAL.lock().await;
    let site = TestSite::start(FIXTURE).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = folder_config(&site);
    cfg.advanced.always_follow_redirects = true;
    let handle = start_blog(cfg, &path).await;
    // Pausieren, sobald /shop/weiter abgerufen ist: Das Ziel /shop/ziel wartet dann als Teil einer Kette.
    for _ in 0..4_000 {
        if site.count(HOST, "/shop/weiter") > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    handle.pause();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);
    assert_eq!(
        scalar(
            &open_ro(&path),
            "SELECT COUNT(*) FROM queue q JOIN urls u ON u.id = q.url_id WHERE u.url LIKE '%/shop/ziel'"
        ),
        1
    );
    finish(&site, &path).await;
    assert_eq!(fetched(&site), EXPECTED);
}

// spec: CRAWL-010, CRAWL-131
#[tokio::test]
async fn recrawling_a_checked_url_does_not_evaluate_it() {
    let _serial = SERIAL.lock().await;
    let site = TestSite::start(FIXTURE).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = folder_config(&site);
    cfg.speed.max_urls_per_sec = None;
    run_to_end(start_blog(cfg.clone(), &path).await).await;
    let id = scalar(
        &open_ro(&path),
        "SELECT id FROM urls WHERE url LIKE '%/shop/1'",
    );
    let deps = deps();
    let fetcher = http_fetcher(&cfg, &deps);
    os_engine::recrawl_urls(fetcher, &path, &[UrlId(id)], deps)
        .await
        .unwrap();
    assert_eq!(site.count(HOST, "/shop/1"), 2);
    assert_eq!(outlinks_outside(&path), 0);
    let deep = "SELECT COUNT(*) FROM urls WHERE url LIKE '%/shop/tief-%'";
    assert_eq!(scalar(&open_ro(&path), deep), 0);
}

// spec: CRAWL-156, CRAWL-131
#[tokio::test]
async fn recrawling_a_url_skipped_by_the_budget_only_checks_it() {
    let _serial = SERIAL.lock().await;
    let site = TestSite::start(FIXTURE).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = folder_config(&site);
    cfg.speed.max_urls_per_sec = None;
    cfg.limits.max_external_urls = 2;
    run_to_end(start_blog(cfg.clone(), &path).await).await;
    assert_eq!(site.count(HOST, "/shop/5"), 0);
    // Zweimal: Auch beim zweiten Mal, dann als abgerufene URL, bleibt sie eine Prüfung.
    for round in 1..=2 {
        let id = scalar(
            &open_ro(&path),
            "SELECT id FROM urls WHERE url LIKE '%/shop/5'",
        );
        let deps = deps();
        let fetcher = http_fetcher(&cfg, &deps);
        os_engine::recrawl_urls(fetcher, &path, &[UrlId(id)], deps)
            .await
            .unwrap();
        assert_eq!(site.count(HOST, "/shop/5"), round);
        let file = open_ro(&path);
        let status = "SELECT status_code FROM urls WHERE url LIKE '%/shop/5'";
        assert_eq!(scalar(&file, status), 200);
        let deep = "SELECT COUNT(*) FROM urls WHERE url LIKE '%/shop/tief-%'";
        assert_eq!(scalar(&file, deep), 0);
        assert_eq!(outlinks_outside(&path), 0);
    }
}

async fn frames(path: &Path, f: impl FnOnce(&mut CrawlConfig)) -> TestSite {
    let site = TestSite::start("crawl-external/rahmen").await.unwrap();
    let mut cfg = folder_config(&site);
    cfg.speed.max_urls_per_sec = None;
    f(&mut cfg);
    run_to_end(start_blog(cfg, path).await).await;
    site
}

/// Im Unterordner-Modus: `/shop/rahmen` abgerufen, sein Link `/shop/tief` nicht; der Rahmen im Ordner wie eine Seite.
const FRAMES: &[&str] = &[
    "/blog/",
    "/blog/rahmen",
    "/blog/seite",
    "/blog/tief",
    "/shop/rahmen",
];

fn assert_frames(site: &TestSite, path: &Path, name: &str) {
    assert_eq!(fetched(site), FRAMES, "{name}");
    assert_eq!(outlinks_outside(path), 0, "{name}");
    let file = open_ro(path);
    let manifest: std::collections::BTreeMap<_, _> = file.manifest().unwrap().into_iter().collect();
    assert_eq!(
        manifest["external_urls_checked"].as_deref(),
        Some("1"),
        "{name}"
    );
}

// spec: CRAWL-156, CRAWL-050, CRAWL-010, CRAWL-126
#[tokio::test]
async fn a_frame_outside_the_folder_is_only_checked() {
    let _serial = SERIAL.lock().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "ganz.ospider");
    let site = frames(&path, |_| {}).await;
    assert_frames(&site, &path, "ohne Pause");
    // Fortsetzen, auch mit Dateien älterer Versionen ohne Flagge bzw. ohne gespeicherte Fundwege.
    for (name, strip) in [
        ("neu", ""),
        ("alt", "DELETE FROM url_flags;"),
        (
            "sehr-alt",
            "DELETE FROM url_flags; DELETE FROM discovery_edges;",
        ),
    ] {
        let path = crawl_file_in(&work, &format!("{name}.ospider"));
        let site = frames(&path, |c| c.limits.max_urls = 1).await;
        assert_eq!(fetched(&site), ["/blog/"]);
        sql(&path, strip);
        let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 0);
        run_to_end(resume(cfg, &path, deps()).await).await;
        assert_frames(&site, &path, name);
    }
}

// spec: CRAWL-156, CRAWL-131
#[tokio::test]
async fn recrawling_a_frame_outside_the_folder_only_checks_it() {
    let _serial = SERIAL.lock().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let site = frames(&path, |_| {}).await;
    let id = scalar(
        &open_ro(&path),
        "SELECT id FROM urls WHERE url LIKE '%/shop/rahmen'",
    );
    let deps = deps();
    let cfg = open_ro(&path).config().unwrap();
    os_engine::recrawl_urls(http_fetcher(&cfg, &deps), &path, &[UrlId(id)], deps)
        .await
        .unwrap();
    assert_eq!(site.count(HOST, "/shop/rahmen"), 2);
    assert_eq!(site.count(HOST, "/shop/tief"), 0);
    assert_eq!(outlinks_outside(&path), 0);
    let deep = "SELECT COUNT(*) FROM urls WHERE url LIKE '%/shop/tief'";
    assert_eq!(scalar(&open_ro(&path), deep), 0);
}

// spec: CRAWL-156, CRAWL-050
#[tokio::test]
async fn without_a_folder_limit_every_frame_is_evaluated() {
    let _serial = SERIAL.lock().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let site = frames(&path, |c| c.scope.subfolder_only = false).await;
    let mut expected = FRAMES.to_vec();
    expected.push("/shop/tief");
    expected.sort_unstable();
    assert_eq!(fetched(&site), expected);
    let flags = "SELECT COUNT(*) FROM url_flags WHERE flag = 'external_check'";
    assert_eq!(scalar(&open_ro(&path), flags), 0);
}
