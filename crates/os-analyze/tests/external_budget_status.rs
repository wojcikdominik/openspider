//! Wegen des Budgets nicht geprüfte URLs in den Tabellen (01 CRAWL-156, Klärung 13 zu S4/S5): Zeilen ohne Statuscode mit
//! eigenem Statustext, für fremde Hosts im Tab „External“, für den eigenen Host außerhalb des Startordners in „Internal“.

use os_analyze::views::{self, ColumnSelection, ViewQuery};
use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_model::{CrawlConfig, Value};

/// Zeilen des Tabs mit dem Statustext, alle ohne Statuscode.
fn skipped(fx: &FixtureCrawl, cfg: &CrawlConfig, tab: &str) -> usize {
    with_status(fx, cfg, tab, "Not Checked (Budget)")
}

fn with_status(fx: &FixtureCrawl, cfg: &CrawlConfig, tab: &str, text: &str) -> usize {
    let mut q = ViewQuery::new(tab, "All");
    q.columns = ColumnSelection::Named(vec!["Status Code".into(), "Status".into()]);
    q.limit = 500;
    let page = views::query_view(&fx.file, cfg, &q).expect("Ansicht");
    let col = |name: &str| page.columns.iter().position(|c| c == name).unwrap();
    let (code, status) = (col("Status Code"), col("Status"));
    let rows: Vec<_> = page
        .rows
        .iter()
        .filter(|r| r[status] == Value::Text(text.into()))
        .collect();
    assert!(rows.iter().all(|r| r[code] == Value::Null));
    rows.len()
}

// spec: CRAWL-156, ONPAGE-025
#[tokio::test]
async fn skipped_urls_are_rows_with_their_own_status_text() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_external_urls = 100;
    let fx = crawl_fixture_from("crawl-external/budget", "http://site.test/", cfg.clone()).await;
    assert_eq!(skipped(&fx, &cfg, "External"), 200);
    assert_eq!(skipped(&fx, &cfg, "Internal"), 0);

    cfg.limits.max_external_urls = 4;
    cfg.scope.subfolder_only = true;
    cfg.scope.crawl_outside_start_folder = true;
    let fx = crawl_fixture_from(
        "crawl-external/ordner",
        "http://site.test/blog/",
        cfg.clone(),
    )
    .await;
    assert_eq!(skipped(&fx, &cfg, "Internal"), 5);
}

// spec: CRAWL-157
#[tokio::test]
async fn resources_over_their_limit_are_rows_with_their_own_status_text() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_javascript_urls = 1;
    let fx = crawl_fixture_from("crawl-limits/ressourcen", "http://site.test/", cfg.clone()).await;
    let text = "Not Crawled (Resource Limit)";
    assert_eq!(with_status(&fx, &cfg, "Internal", text), 3);
}
