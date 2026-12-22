// acceptance: independent
//! Unabhängiger Abnahmetest Paket S4a: Muster ohne Platzhalter, Parameter und Vorrangregel werden nicht verfolgt
//! (01 CRAWL-152). Eigenes Testprogramm mit genau einem Test, weil die Diagnosezahl `mem_pattern_entries` prozessweit
//! gilt.

use os_engine::testing::{test_deps, SimFetcher, SimSite};
use os_engine::{diag, start_crawl, CrawlRequest, CrawlSource};
use os_model::CrawlConfig;

async fn crawl(paths: &[String]) -> (usize, u64) {
    let links: String = paths
        .iter()
        .map(|p| format!("<a href=\"{p}\">x</a> "))
        .collect();
    let site = SimSite::new().page(
        "https://site.test/",
        &format!("<html><head><title>t</title></head><body>{links}</body></html>"),
    );
    let mut config = CrawlConfig::default();
    config.speed.threads = 1;
    config.limits.max_urls_per_pattern = 50;
    let dir = tempfile::tempdir().unwrap();
    let fetcher = SimFetcher::new(site);
    diag::reset();
    start_crawl(
        fetcher.clone(),
        CrawlRequest {
            config,
            source: CrawlSource::Spider {
                start_url: "https://site.test/".into(),
            },
            file: dir.path().join("crawl.ospider"),
            project: "s4a".into(),
            name: "s4a".into(),
        },
        test_deps(),
    )
    .await
    .unwrap()
    .wait()
    .await
    .unwrap();
    let entries = diag::snapshot()
        .into_iter()
        .find(|(k, _)| *k == "mem_pattern_entries")
        .expect("Diagnosezahl der verfolgten Muster")
        .1;
    (fetcher.page_requests().len(), entries)
}

// spec: CRAWL-152
#[tokio::test]
async fn static_pages_are_neither_counted_nor_capped() {
    // 300 verschiedene Namen aus Buchstaben (kein Hexwort mit 20 Zeichen), Deckel 50: alle werden abgerufen.
    let statics: Vec<String> = (0..300u32)
        .map(|i| {
            let c = |n: u32| char::from(b'a' + (n % 26) as u8);
            format!("/a/name-{}{}", c(i / 26), c(i))
        })
        .collect();
    assert_eq!(crawl(&statics).await, (301, 0));

    // Gegenprobe: zwei verfolgte Muster unter statischen Seiten.
    let mut mixed = statics[..10].to_vec();
    mixed.extend(["/n/1".into(), "/n/2".into(), "/q?x=1".into()]);
    assert_eq!(crawl(&mixed).await, (14, 2));
}
