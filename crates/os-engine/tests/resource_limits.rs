//! Grenzen je Ressourcentyp (01 CRAWL-157, Klärungen 2, 4, 8 und 13 zu S4/S5) in echten Crawls gegen die Fixtures
//! `crawl-limits/bilder`, `ressourcen`, `ressourcenkette` und `skripte`, auch über Pause und Absturz hinweg.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::Path;

use os_engine::testing::{crawl_fixture_from, crawl_fixture_with, test_deps, FixtureCrawl};
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_model::{CrawlConfig, EndReason, RenderingMode};
use os_testsite::TestSite;
use support::*;

const START: &str = "http://site.test/";

fn config(threads: u32, f: impl FnOnce(&mut CrawlConfig)) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = threads;
    f(&mut cfg);
    cfg
}

async fn crawl(name: &str, cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from(&format!("crawl-limits/{name}"), START, cfg).await
}

/// Anfragen, deren Adresse so beginnt.
fn under(site: &TestSite, host: &str, prefix: &str) -> usize {
    site.requests()
        .iter()
        .filter(|r| r.host == host && r.path_and_query.starts_with(prefix))
        .count()
}

fn manifest(file: &os_store::CrawlFile, key: &str) -> String {
    let all: BTreeMap<_, _> = file.manifest().unwrap().into_iter().collect();
    all[key].clone().unwrap_or_else(|| "NULL".to_string())
}

/// `skipped_images`, `skipped_css`, `skipped_javascript`, `skipped_media`.
fn skipped(file: &os_store::CrawlFile) -> [String; 4] {
    [
        "skipped_images",
        "skipped_css",
        "skipped_javascript",
        "skipped_media",
    ]
    .map(|k| manifest(file, k))
}

// spec: CRAWL-157, CRAWL-154
#[tokio::test]
async fn the_image_limit_leaves_pages_and_other_kinds_alone() {
    let fx = crawl("bilder", config(1, |c| c.limits.max_image_urls = 100)).await;
    assert_eq!(under(&fx.site, HOST, "/b/"), 100);
    assert_eq!(under(&fx.site, HOST, "/s/"), 49);
    assert_eq!(fx.site.count(HOST, "/css/a.css"), 1);
    assert_eq!(fx.site.count(HOST, "/js/a.js"), 1);
    assert_eq!(skipped(&fx.file), ["400", "0", "0", "0"]);
    assert_eq!(manifest(&fx.file, "restricted"), "0");
    assert_eq!(manifest(&fx.file, "completeness"), "complete");
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    // Zeilen ohne Statuscode mit eigenem Grund; die Verweise bleiben.
    let rows = "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'resource_limit' \
                  AND state = 'discovered' AND status_code IS NULL AND in_tables = 1";
    assert_eq!(scalar(&fx.file, rows), 400);
    let links = "SELECT COUNT(*) FROM links WHERE link_type = 'Image'";
    assert_eq!(scalar(&fx.file, links), 500);

    let fx = crawl("bilder", config(10, |c| c.limits.max_image_urls = 100)).await;
    assert!(under(&fx.site, HOST, "/b/") <= 100);
    assert_eq!(under(&fx.site, HOST, "/s/"), 49);
}

// spec: CRAWL-157
#[tokio::test]
async fn every_kind_has_its_own_limit() {
    let fx = crawl(
        "ressourcen",
        config(1, |c| {
            c.limits.max_image_urls = 2;
            c.limits.max_css_urls = 2;
            c.limits.max_javascript_urls = 1;
            c.limits.max_media_urls = 1;
        }),
    )
    .await;
    // Bilder: /b/4.png ist später als Seite verlinkt, wird abgerufen und zählt nicht mehr als übersprungen.
    assert_eq!(under(&fx.site, HOST, "/b/"), 3);
    assert_eq!(fx.site.count(HOST, "/b/4.png"), 1);
    assert_eq!(fx.site.count(HOST, "/b/3.png"), 0);
    // CSS: Schrift und <embed> ohne erkennbaren Typ zählen mit.
    let css = under(&fx.site, HOST, "/css/")
        + under(&fx.site, HOST, "/schrift")
        + under(&fx.site, HOST, "/einbettung");
    assert_eq!(css, 2);
    assert_eq!(under(&fx.site, HOST, "/js/"), 1);
    assert_eq!(under(&fx.site, HOST, "/m/"), 1);
    assert_eq!(skipped(&fx.file), ["1", "3", "3", "2"]);
    // Rahmen und externe Bilder haben keinen Typ bzw. kein Kontingent.
    assert_eq!(fx.site.count(HOST, "/rahmen"), 1);
    assert_eq!(under(&fx.site, "fremd1.test", "/"), 3, "mit robots.txt");
    assert_eq!(manifest(&fx.file, "restricted"), "0");
}

// spec: CRAWL-157
#[tokio::test]
async fn without_limits_everything_is_fetched() {
    let fx = crawl("ressourcen", config(1, |_| {})).await;
    let counts = ["/b/", "/css/", "/schrift", "/einbettung", "/js/", "/m/"]
        .map(|p| under(&fx.site, HOST, p));
    assert_eq!(counts, [4, 3, 1, 1, 4, 3]);
    assert_eq!(skipped(&fx.file), ["0", "0", "0", "0"]);
}

/// Die Kette `ressourcenkette` mit fünf Bildern und einem Platz für externe Prüfungen.
fn chain_config(site: &TestSite, max_urls: u64) -> CrawlConfig {
    let mut cfg = config_for(site, 1);
    cfg.scope.subfolder_only = true;
    cfg.scope.crawl_outside_start_folder = true;
    cfg.limits.max_image_urls = 5;
    cfg.limits.max_external_urls = 1;
    cfg.limits.max_urls = max_urls;
    cfg
}

async fn run_chain(cfg: CrawlConfig, path: &Path) {
    let request = CrawlRequest {
        config: cfg.clone(),
        source: CrawlSource::Spider {
            start_url: url("/blog/"),
        },
        file: path.to_path_buf(),
        project: "kette".to_string(),
        name: "kette".to_string(),
    };
    let handle = start_crawl(http_fetcher(&cfg, &deps()), request, deps())
        .await
        .unwrap();
    run_to_end(handle).await;
}

/// Kette dreifach gezählt, `/bilder/a.png` und `/bilder/b.png`: Für `/bilder/c.png` ist kein Platz mehr. Das Budget gehört
/// allein `/shop/1`.
fn assert_chain(site: &TestSite, path: &Path, name: &str) {
    for image in ["kette", "kette2", "kette3.png", "a.png", "b.png"] {
        assert_eq!(
            site.count(HOST, &format!("/bilder/{image}")),
            1,
            "{name}: {image}"
        );
    }
    assert_eq!(site.count(HOST, "/bilder/c.png"), 0, "{name}");
    assert_eq!(site.count(HOST, "/shop/1"), 1, "{name}");
    let file = open_ro(path);
    assert_eq!(skipped(&file), ["1", "0", "0", "0"], "{name}");
    assert_eq!(manifest(&file, "external_urls_checked"), "1", "{name}");
    assert_eq!(manifest(&file, "external_urls_skipped"), "0", "{name}");
    assert_eq!(manifest(&file, "restricted"), "0", "{name}");
}

// spec: CRAWL-157, CRAWL-156, CRAWL-010, CRAWL-125, CRAWL-126
#[tokio::test]
async fn a_redirected_image_counts_once_per_hop_wherever_the_crawl_is_interrupted() {
    let work = tempfile::tempdir().unwrap();
    let site = TestSite::start("crawl-limits/ressourcenkette")
        .await
        .unwrap();
    let path = crawl_file_in(&work, "ganz.ospider");
    run_chain(chain_config(&site, 0), &path).await;
    assert_chain(&site, &path, "ohne Unterbrechung");

    // Nach jeder Zahl von Abrufen unterbrochen; auch ohne die Flaggen, also allein aus Fundwegen und Weiterleitungen.
    for (strip, crash) in [(false, false), (false, true), (true, false)] {
        for stop in 1..=8 {
            let name = format!("nach {stop} Abrufen, ohne Flaggen: {strip}, Absturz: {crash}");
            let site = TestSite::start("crawl-limits/ressourcenkette")
                .await
                .unwrap();
            let path = crawl_file_in(&work, &format!("{stop}-{strip}-{crash}.ospider"));
            run_chain(chain_config(&site, stop), &path).await;
            let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
            if strip {
                file.conn()
                    .execute_batch("DELETE FROM url_flags WHERE flag <> 'resource_limit'")
                    .unwrap();
            }
            if crash {
                file.conn()
                    .execute_batch(
                        "UPDATE crawl_meta SET value = 'Running' WHERE key = 'state';
                         UPDATE crawl_meta SET value = '' WHERE key = 'end_reason';
                         UPDATE crawl_meta SET value = '2025-01-01T00:00:00.000Z' WHERE key = 'heartbeat_at';",
                    )
                    .unwrap();
            }
            drop(file);
            let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 0);
            run_to_end(resume(cfg, &path, deps()).await).await;
            assert_chain(&site, &path, &name);
        }
    }
}

// spec: CRAWL-157, CRAWL-126
#[tokio::test]
async fn a_higher_limit_admits_new_resources_but_not_the_skipped_ones() {
    let work = tempfile::tempdir().unwrap();
    let site = TestSite::start("crawl-limits/ressourcenkette")
        .await
        .unwrap();
    let path = crawl_file_in(&work, "hoeher.ospider");
    let mut cfg = chain_config(&site, 1);
    cfg.limits.max_image_urls = 1;
    run_chain(cfg, &path).await;
    let cfg = resume_config(&path, &site, |c| {
        c.limits.max_urls = 0;
        c.limits.max_image_urls = 0;
    });
    run_to_end(resume(cfg, &path, deps()).await).await;
    // /bilder/a.png war schon übersprungen; /bilder/b.png und c.png findet erst der zweite Lauf.
    assert_eq!(site.count(HOST, "/bilder/a.png"), 0);
    assert_eq!(under(&site, HOST, "/bilder/"), 5);
    assert_eq!(skipped(&open_ro(&path))[0], "1");
}

// spec: CRAWL-157, CRAWL-041
#[tokio::test]
async fn the_browser_loads_its_scripts_regardless_of_the_limit() {
    let mut loaded: Vec<Vec<String>> = Vec::new();
    for limit in [0, 1] {
        let cfg = config(1, |c| {
            c.rendering.mode = RenderingMode::JavaScript;
            c.rendering.ajax_timeout_s = 1.5;
            c.rendering.screenshots.enabled = false;
            c.limits.max_javascript_urls = limit;
        });
        let fx = crawl_fixture_with("crawl-limits/skripte", START, cfg, test_deps()).await;
        assert_eq!(skipped(&fx.file)[2], if limit == 0 { "0" } else { "2" });
        let mut stmt = fx
            .file
            .conn()
            .prepare("SELECT url FROM render_network WHERE url LIKE '%/js/%' ORDER BY url")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        let browser: Vec<String> = rows.collect::<Result<_, _>>().unwrap();
        // Was über die Abrufe des Browsers hinausgeht, hat der Crawler selbst geholt.
        let own = under(&fx.site, HOST, "/js/") - browser.len();
        assert_eq!(own, if limit == 0 { 3 } else { 1 });
        loaded.push(browser);
    }
    assert_eq!(loaded[0].len(), 3);
    assert_eq!(loaded[0], loaded[1]);
}

// spec: CRAWL-157, CRAWL-131
#[tokio::test]
async fn recrawling_fetches_a_skipped_image_as_an_image() {
    let work = tempfile::tempdir().unwrap();
    let site = TestSite::start("crawl-limits/ressourcenkette")
        .await
        .unwrap();
    let path = crawl_file_in(&work, "neu.ospider");
    let cfg = chain_config(&site, 0);
    run_chain(cfg.clone(), &path).await;
    let id = scalar(
        &open_ro(&path),
        "SELECT id FROM urls WHERE url LIKE '%/bilder/c.png'",
    );
    let deps = deps();
    let fetcher = http_fetcher(&cfg, &deps);
    os_engine::recrawl_urls(fetcher, &path, &[os_model::UrlId(id)], deps)
        .await
        .unwrap();
    assert_eq!(skipped(&open_ro(&path))[0], "0", "nachgeholt");
    // Derselbe `Accept`-Wert wie bei einem Bild des Crawls.
    let accept = |path: &str| {
        let all = site.requests();
        let request = all.iter().find(|r| r.path_and_query == path).unwrap();
        request.header("accept").map(str::to_string)
    };
    assert_eq!(accept("/bilder/c.png"), accept("/bilder/a.png"));
    assert_ne!(accept("/bilder/c.png"), accept("/blog/"));
}
