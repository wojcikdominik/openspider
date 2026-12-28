//! CRAWL-148: relative Angaben in „Diese Sitemaps crawlen“ (Fixtures `crawl-sitemaps` und `out-list-order`).

#[path = "lifecycle_support.rs"]
mod support;

use std::path::Path;

use os_engine::host_pace::NetworkNotice;
use os_engine::{start_crawl, CrawlHandle, CrawlRequest, CrawlSource};
use os_model::CrawlConfig;
use os_testsite::TestSite;
use support::*;

fn entries(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

async fn launch(cfg: CrawlConfig, source: CrawlSource, file: &Path) -> CrawlHandle {
    let deps = deps();
    start_crawl(
        http_fetcher(&cfg, &deps),
        CrawlRequest {
            config: cfg,
            source,
            file: file.to_path_buf(),
            project: "sitemaps".into(),
            name: "sitemaps".into(),
        },
        deps,
    )
    .await
    .unwrap()
}

fn spider(start: &str) -> CrawlSource {
    CrawlSource::Spider {
        start_url: start.to_string(),
    }
}

fn fetched(site: &TestSite) -> Vec<String> {
    let mut urls: Vec<_> = site
        .requests()
        .iter()
        .filter(|r| r.path().ends_with(".xml"))
        .map(|r| format!("{}{}", r.host.split(':').next().unwrap(), r.path()))
        .collect();
    urls.sort();
    urls
}

fn warnings(file: &Path) -> Vec<String> {
    let file = open_ro(file);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT message FROM crawl_events WHERE kind = 'warn' AND code = 'sitemap_entry_rejected' ORDER BY id",
        )
        .unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn notices(handle: &CrawlHandle) -> Vec<String> {
    handle
        .take_network_notices()
        .into_iter()
        .filter_map(|n| match n {
            NetworkNotice::SitemapEntryRejected(r) => Some(r.message()),
            _ => None,
        })
        .collect()
}

// spec: CRAWL-148
// spec: CRAWL-059
#[tokio::test]
async fn relative_entries_are_fetched_once_and_behave_like_absolute_ones() {
    let site = TestSite::start("crawl-sitemaps").await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "a.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.sitemaps.urls = entries(&[
        "/sitemap.xml",
        "extra.xml",
        "http://site.test/sitemap.xml",
        "ftp://site.test/x.xml",
    ]);
    cfg.scope.exclude = vec![".*/news-1".into()];
    let saved = cfg.sitemaps.urls.clone();
    let handle = launch(cfg, spider("http://site.test/shop/"), &path).await;
    assert_eq!(
        notices(&handle),
        ["ungültige Sitemap-Angabe: ftp://site.test/x.xml"]
    );
    run_to_end(handle).await;
    assert_eq!(
        fetched(&site),
        ["site.test/shop/extra.xml", "site.test/sitemap.xml"]
    );
    assert_eq!(
        warnings(&path),
        ["ungültige Sitemap-Angabe: ftp://site.test/x.xml"]
    );
    let status = statuses(&path);
    assert_eq!(status.get("http://site.test/nur-in-sitemap"), Some(&200));
    assert_eq!(status.get("http://site.test/extra-1"), Some(&200));
    assert_eq!(status.get("http://site.test/news-1"), None, "Exclude gilt");
    let file = open_ro(&path);
    assert_eq!(
        scalar(
            &file,
            "SELECT COUNT(*) FROM sitemaps WHERE found_via = 'config'"
        ),
        2
    );
    // OUT-221: gespeichert bleibt die Eingabe
    assert_eq!(file.config().unwrap().sitemaps.urls, saved);
}

// spec: CRAWL-148
#[tokio::test]
async fn the_same_profile_resolves_against_each_start_url() {
    let site = TestSite::start("crawl-sitemaps").await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let mut cfg = config_for(&site, 1);
    cfg.sitemaps.urls = entries(&["/sitemap.xml"]);
    for (i, host) in ["site.test", "andere.test"].into_iter().enumerate() {
        site.reset_request_log();
        let path = crawl_file_in(&work, &format!("{i}.ospider"));
        let start = format!("http://{host}/shop/");
        run_to_end(launch(cfg.clone(), spider(&start), &path).await).await;
        assert_eq!(fetched(&site), [format!("{host}/sitemap.xml")]);
        assert!(warnings(&path).is_empty());
    }
}

// spec: CRAWL-148
#[tokio::test]
async fn list_mode_reports_relative_entries_and_still_crawls() {
    let site = TestSite::start("out-list-order").await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "liste.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.sitemaps.urls = entries(&["/sitemap.xml", "news.xml"]);
    let source = CrawlSource::List {
        items: vec![url("/p1.html"), url("/p2.html")],
        label: "liste".into(),
    };
    let handle = launch(cfg, source, &path).await;
    let expected = [
        "relative Sitemap-Angabe ohne Start-URL: /sitemap.xml",
        "relative Sitemap-Angabe ohne Start-URL: news.xml",
    ];
    assert_eq!(notices(&handle), expected);
    assert_eq!(run_to_end(handle).await.crawled, 2);
    assert_eq!(warnings(&path), expected);
    assert!(fetched(&site).is_empty());
}

// spec: CRAWL-148
// spec: CRAWL-126
#[tokio::test]
async fn resuming_names_only_entries_added_during_the_pause() {
    let dir = slow_site_dir(5);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "pause.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.sitemaps.urls = entries(&["ftp://site.test/alt.xml"]);
    let handle = start(cfg, &path, deps()).await;
    until_crawled(&handle, 2).await;
    handle.pause();
    run_to_end(handle).await;
    let cfg = resume_config(&path, &site, |c| {
        c.sitemaps.urls.push("ftp://site.test/neu.xml".into());
    });
    let handle = resume(cfg, &path, deps()).await;
    assert_eq!(
        notices(&handle),
        ["ungültige Sitemap-Angabe: ftp://site.test/neu.xml"]
    );
    run_to_end(handle).await;
    assert_eq!(
        warnings(&path),
        [
            "ungültige Sitemap-Angabe: ftp://site.test/alt.xml",
            "ungültige Sitemap-Angabe: ftp://site.test/neu.xml"
        ]
    );
}
