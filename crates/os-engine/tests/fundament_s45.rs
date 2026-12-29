//! Fundament für Musterdeckel, Fallenwächter und getrennte Grenzen (01 CRAWL-152, 153, 156, 157) in echten Crawls: Die
//! neuen Schlüssel ändern in diesem Stand weder Anfragen noch Zeilen; das Manifest nennt die externen Prüfungen.

use std::collections::BTreeMap;

use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_model::CrawlConfig;
use os_store::restrictions::SKIP_KEYS;

const START: &str = "http://site.test/";

async fn crawl(cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from("crawl-limits/ohne-grenzen", START, cfg).await
}

fn skips(fx: &FixtureCrawl) -> Vec<Option<String>> {
    let m: BTreeMap<_, _> = fx.file.manifest().unwrap().into_iter().collect();
    SKIP_KEYS.iter().map(|k| m[*k].clone()).collect()
}

/// URL, Zustand, Grund, Statuscode, in den Tabellen.
type UrlRow = (String, String, Option<String>, Option<i64>, i64);

fn urls(fx: &FixtureCrawl) -> Vec<UrlRow> {
    fx.file
        .conn()
        .prepare(
            "SELECT url, state, not_crawled_reason, status_code, in_tables FROM urls ORDER BY id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn requests(fx: &FixtureCrawl) -> Vec<String> {
    fx.site
        .requests()
        .iter()
        .map(|r| format!("{} {}{}", r.method, r.host, r.path_and_query))
        .collect()
}

// spec: CRAWL-156, CRAWL-157, CRAWL-154
#[tokio::test]
async fn a_finished_crawl_names_the_checked_external_urls() {
    let fx = crawl(CrawlConfig::default()).await;
    // `http://other.test/x`; die robots.txt des fremden Hosts zählt nicht.
    let expected = ["1", "0", "0", "0", "0", "0"].map(|v| Some(v.to_string()));
    assert_eq!(skips(&fx), expected);

    let mut cfg = CrawlConfig::default();
    cfg.spider.external.crawl = false;
    let fx = crawl(cfg).await;
    assert_eq!(skips(&fx)[0].as_deref(), Some("0"));
    assert_eq!(
        skips(&fx)[1].as_deref(),
        Some("0"),
        "„Crawlen: aus“ ist kein Budget"
    );
}

// spec: CRAWL-152, CRAWL-153, CRAWL-156, CRAWL-157
#[tokio::test]
async fn the_sections_at_their_defaults_change_neither_requests_nor_rows() {
    let mut plain = CrawlConfig::default();
    plain.speed.threads = 1;
    // Dieselben Standardwerte, ausdrücklich in der Konfiguration genannt.
    let mut explicit = CrawlConfig::from_toml_str(
        "[limits]\nmax_urls_per_pattern = 0\nmax_external_urls = 0\nexternal_body_kb = 0\n\
         max_image_urls = 0\n[trap_guard]\nenabled = false\n",
    )
    .unwrap();
    explicit.speed.threads = 1;
    let (a, b) = (crawl(plain).await, crawl(explicit).await);
    assert!(requests(&a).len() > 5);
    assert_eq!(requests(&a), requests(&b));
    assert_eq!(urls(&a), urls(&b));
    let evidence: i64 = a
        .file
        .conn()
        .query_row("SELECT COUNT(*) FROM q_trap_evidence", [], |r| r.get(0))
        .unwrap();
    assert_eq!(evidence, 0);
}
