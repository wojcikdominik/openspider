//! CRAWL-115: Eigene Header und `Accept-Language` gehen im Crawl nur an die Crawl-Domain, auf keinem Abrufweg an fremde
//! Hosts, auch nicht nach einer Weiterleitung von innen nach außen.
#[path = "lifecycle_support.rs"]
mod support;

use std::time::Duration;

use os_model::{CrawlConfig, CrawlState, HeaderEntry};
use os_testsite::TestSite;
use support::*;

fn site_dir(index: &str, routes: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        format!("<html><head><title>Start</title></head><body>{index}</body></html>"),
    )
    .unwrap();
    std::fs::write(dir.path().join("scenario.toml"), routes).unwrap();
    dir
}

fn with_headers(site: &TestSite) -> CrawlConfig {
    let mut cfg = config_for(site, 1);
    cfg.http.accept_language = Some("de-DE".into());
    cfg.http.headers = vec![HeaderEntry {
        name: "X-Fixture".into(),
        value: "intern".into(),
        host: None,
    }];
    cfg
}

/// Jede Anfrage an `site.test` trägt die eigenen Header, keine Anfrage an einen anderen Host.
fn assert_only_internal(site: &TestSite) {
    for r in site.requests() {
        let own = (r.header("x-fixture"), r.header("accept-language"));
        let expected = if r.host == HOST {
            (Some("intern"), Some("de-DE"))
        } else {
            (None, None)
        };
        assert_eq!(own, expected, "{} {}", r.host, r.path_and_query);
    }
}

// spec: CRAWL-115
#[tokio::test]
async fn robots_files_of_foreign_hosts_get_no_own_headers() {
    let dir = site_dir(
        "<a href=\"/a\">a</a><a href=\"http://extern.test/x\">x</a>\
         <a href=\"http://extern.test/geheim\">g</a>",
        r#"
[[route]]
path = "/robots.txt"
host = "site.test"
status = 302
location = "http://ziel.test/regeln.txt"

[[route]]
path = "/regeln.txt"
body = "User-agent: *\nDisallow: /gesperrt\n"

[[route]]
path = "/robots.txt"
host = "extern.test"
body = "User-agent: *\nDisallow: /geheim\n"

[[route]]
path = "/a"
content_type = "text/html"
body = "<title>A</title><a href='/gesperrt'>g</a>"

[[route]]
path = "/x"
body = "x"
"#,
    );
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let done = run_to_end(start(with_headers(&site), &path, deps()).await).await;
    assert_eq!(done.state, CrawlState::Completed);
    for (host, path) in [
        (HOST, "/robots.txt"),
        ("ziel.test", "/regeln.txt"),
        ("extern.test", "/robots.txt"),
        ("extern.test", "/x"),
        (HOST, "/a"),
    ] {
        assert_eq!(site.count(host, path), 1, "{host}{path}");
    }
    // Beide Dateien sind vollständig gelesen und gelten.
    assert_eq!(site.count(HOST, "/gesperrt"), 0);
    assert_eq!(site.count("extern.test", "/geheim"), 0);
    assert_only_internal(&site);
}

// spec: CRAWL-115
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resumed_crawl_keeps_using_the_stored_robots_file_of_a_foreign_host() {
    let dir = site_dir(
        "<a href=\"http://extern.test/1\">1</a><a href=\"http://extern.test/2\">2</a>",
        r#"
[[route]]
path = "/1"
body = "x"
delay_ms = 500

[[route]]
path = "/2"
body = "x"
delay_ms = 500

[[route]]
path = "/robots.txt"
host = "extern.test"
body = "User-agent: *\nDisallow: /geheim\n"
"#,
    );
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let handle = start(with_headers(&site), &path, deps()).await;
    // Die Pause trifft die erste externe Prüfung; die zweite folgt erst nach dem Fortsetzen.
    tokio::time::timeout(Duration::from_secs(60), async {
        while site.count("extern.test", "/1") + site.count("extern.test", "/2") == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("ein externer Link wird geprüft");
    handle.pause();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);

    let cfg = resume_config(&path, &site, |c| c.http = with_headers(&site).http);
    let resumed = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(resumed.state, CrawlState::Completed);
    assert_eq!(site.count("extern.test", "/2"), 1);
    assert_eq!(site.count("extern.test", "/robots.txt"), 1);
    assert_only_internal(&site);
}

const SITEMAPS: &str = r#"
[[route]]
path = "/sitemap.xml"
host = "site.test"
status = 302
location = "http://ziel.test/umgezogen.xml"

[[route]]
path = "/umgezogen.xml"
content_type = "application/xml"
body = "<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'><url><loc>http://site.test/a</loc></url></urlset>"

[[route]]
path = "/eigene.xml"
host = "site.test"
content_type = "application/xml"
body = "<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'><url><loc>http://site.test/b</loc></url></urlset>"

[[route]]
path = "/karte.xml"
host = "extern.test"
content_type = "application/xml"
body = "<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'><url><loc>http://extern.test/c</loc></url></urlset>"
"#;

// spec: CRAWL-115
#[tokio::test]
async fn sitemaps_on_foreign_hosts_get_no_own_headers() {
    let dir = site_dir("x", SITEMAPS);
    let site = start_site(dir.path()).await;
    let mut cfg = with_headers(&site);
    cfg.sitemaps.urls = vec![
        "http://site.test/sitemap.xml".into(),
        "http://site.test/eigene.xml".into(),
        "http://extern.test/karte.xml".into(),
    ];
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    run_to_end(start(cfg, &path, deps()).await).await;
    for (host, path) in [
        (HOST, "/sitemap.xml"),
        ("ziel.test", "/umgezogen.xml"),
        (HOST, "/eigene.xml"),
        ("extern.test", "/karte.xml"),
        (HOST, "/b"),
    ] {
        assert_eq!(site.count(host, path), 1, "{host}{path}");
    }
    assert_only_internal(&site);
}

// spec: CRAWL-115
// spec: CRAWL-028
#[tokio::test]
async fn the_api_list_sends_own_headers_only_to_the_hosts_of_the_list() {
    let dir = site_dir("x", SITEMAPS);
    let site = start_site(dir.path()).await;
    let cfg = with_headers(&site);
    let fetcher = http_fetcher(&cfg, &deps());
    os_engine::list_input::api_items(
        &["http://site.test/sitemap.xml".to_string()],
        &cfg,
        fetcher.as_ref(),
    )
    .await
    .unwrap();
    assert_eq!(site.count(HOST, "/sitemap.xml"), 1);
    assert_eq!(site.count("ziel.test", "/umgezogen.xml"), 1);
    assert_only_internal(&site);
}

// spec: CRAWL-115
#[tokio::test]
async fn followed_canonicals_on_foreign_hosts_get_no_own_headers() {
    let dir = site_dir(
        "<a href=\"/a\">a</a>",
        r#"
[[route]]
path = "/a"
content_type = "text/html"
body = "<html><head><title>A</title><link rel='canonical' href='http://extern.test/ziel'></head><body>a</body></html>"

[[route]]
path = "/ziel"
content_type = "text/html"
body = "<html><head><title>Ziel</title></head><body>z</body></html>"
"#,
    );
    let site = start_site(dir.path()).await;
    let mut cfg = with_headers(&site);
    cfg.advanced.always_follow_canonicals = true;
    // Ohne externe Prüfung bleibt nur der Weg als verfolgtes Canonical (Zweck „Seite“).
    cfg.spider.external.crawl = false;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    run_to_end(start(cfg, &path, deps()).await).await;
    assert_eq!(site.count(HOST, "/a"), 1);
    assert_eq!(site.count("extern.test", "/ziel"), 1);
    assert_only_internal(&site);
}
