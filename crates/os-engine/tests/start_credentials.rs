//! Zugangsdaten in der Start-URL werden vor dem Anlegen des Crawls entfernt (CRAWL-001, Klarstellung 29.12.2026).

use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_model::{CrawlConfig, CrawlState};

const SECRET: &str = "geheim-001";

/// Alle Texte der Crawl-Datei, die eine Adresse tragen können.
fn stored(fx: &FixtureCrawl) -> Vec<String> {
    let mut all = Vec::new();
    for sql in [
        "SELECT value FROM crawl_meta",
        "SELECT url FROM urls",
        "SELECT address FROM urls",
        "SELECT message FROM crawl_events",
        "SELECT sitemap_url FROM q_sitemaps",
    ] {
        let mut stmt = fx.file.conn().prepare(sql).unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, Option<String>>(0))
            .unwrap();
        all.extend(rows.filter_map(Result::unwrap));
    }
    all
}

// spec: CRAWL-001
// spec: OUT-225
#[tokio::test]
async fn a_crawl_starts_without_the_credentials_of_its_start_url() {
    for (path, start) in [
        ("/", "http://site.test/"),
        ("/sitemap.xml", "http://site.test/sitemap.xml"),
    ] {
        let fx = crawl_fixture_from(
            "crawl-sitemaps",
            &format!("http://nutzer:{SECRET}@site.test{path}"),
            CrawlConfig::default(),
        )
        .await;
        assert_eq!(fx.summary.state, CrawlState::Completed);
        assert_eq!(fx.file.meta().unwrap().start_url.as_deref(), Some(start));
        let texts = stored(&fx);
        assert!(texts.len() > 5, "{path}: {texts:?}");
        for text in texts {
            assert!(!text.contains(SECRET), "{path}: {text}");
        }
    }
}
