// acceptance: independent
//! Unabhängige Abnahmetests: „Neu crawlen“ (CRAWL-131) und externe Prüfungen (CRAWL-156, Nachtrag 22.12.2026
//! Punkte 1 und 3): Eine externe Prüfung bleibt eine, und am Budget übersprungene URLs werden nachgeholt.

#[path = "acceptance_s5a_support.rs"]
mod support;

use std::path::Path;

use os_engine::recrawl_urls;
use os_model::{CrawlConfig, UrlId};
use os_testsite::TestSite;
use support::lifecycle::{crawl_file_in, deps, http_fetcher, open_ro, run_to_end, url};
use support::*;

async fn recrawl(site: &TestSite, cfg: &CrawlConfig, file: &Path, addresses: &[String]) {
    let ids: Vec<UrlId> = {
        let f = open_ro(file);
        addresses
            .iter()
            .map(|a| {
                f.conn()
                    .query_row("SELECT id FROM urls WHERE address = ?1", [a], |r| r.get(0))
                    .map(UrlId)
                    .unwrap_or_else(|e| panic!("{a}: {e}"))
            })
            .collect()
    };
    site.reset_request_log();
    let deps = deps();
    recrawl_urls(http_fetcher(cfg, &deps), file, &ids, deps)
        .await
        .unwrap();
}

// spec: CRAWL-156
// spec: CRAWL-131
#[tokio::test]
async fn recrawling_a_check_on_the_own_host_does_not_evaluate_it() {
    let (site, _dir) = folder_site().await;
    let work = tempfile::tempdir().unwrap();
    let file = crawl_file_in(&work, "crawl.ospider");
    let cfg = folder_config(&site, 1);
    run_to_end(start_folder(cfg.clone(), &file).await).await;
    assert_evaluation(&file);

    recrawl(&site, &cfg, &file, &[url("/shop/3"), url("/blog/3")]).await;
    assert_eq!(asked(&site, "site.test"), ["/blog/3", "/shop/3"]);
    assert_evaluation(&file);
}

/// Crawlt mit Budget 2 (`/shop/0` und `ext.test/0`) und holt dann eine übersprungene URL per „Neu crawlen“ nach.
async fn recrawl_skipped(address: &str, host: &str, path: &str) {
    let (site, _dir) = folder_site().await;
    let work = tempfile::tempdir().unwrap();
    let file = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = folder_config(&site, 1);
    cfg.limits.max_external_urls = 2;
    run_to_end(start_folder(cfg.clone(), &file).await).await;
    assert_eq!(
        manifest_key(&file, "external_urls_checked").as_deref(),
        Some("2")
    );
    assert!(!facts(&file, address).0, "Voraussetzung: übersprungen");

    recrawl(&site, &cfg, &file, &[address.to_string()]).await;
    assert_eq!(asked(&site, host), [path]);
    assert_eq!(facts(&file, address), (true, None, 0), "{address}");
}

// spec: CRAWL-156
// spec: CRAWL-131
#[tokio::test]
async fn recrawling_fetches_a_skipped_url_of_a_foreign_host_without_evaluating_it() {
    recrawl_skipped("http://ext.test/5", "ext.test", "/5").await;
}

// spec: CRAWL-156
// spec: CRAWL-131
#[tokio::test]
async fn recrawling_fetches_a_skipped_check_on_the_own_host_without_evaluating_it() {
    recrawl_skipped(&url("/shop/5"), "site.test", "/shop/5").await;
}
