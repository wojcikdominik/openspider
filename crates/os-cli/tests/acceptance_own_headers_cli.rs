//! Unabhängige Abnahme „Eigene Header nie an fremde Hosts“ über das Programm `openspider` (01 CRAWL-115, CRAWL-116,
//! CRAWL-028; 06 OUT-186): Die Header stehen in einer `.osconfig`, geprüft wird das Request-Log der Testsite.
// acceptance: independent

mod common;

use std::collections::BTreeSet;

use common::{resolve, Env};
use os_model::{CrawlConfig, HeaderEntry};
use os_testsite::TestSite;

const TOKEN: &str = "geheim-4711";
const LANGUAGE: &str = "de-DE,de;q=0.9";

const SCENARIO: &str = r#"
[[route]]
host = "site.test"
path = "/robots.txt"
content_type = "text/plain"
body = "User-agent: *\nDisallow: /gesperrt\nSitemap: http://karte.test/s.xml\n"

[[route]]
host = "site.test"
path = "/"
content_type = "text/html"
body = '<html><head><title>Start</title></head><body><a href="/raus">1</a><a href="/gesperrt">2</a><a href="http://link.test/frei">3</a><a href="http://link.test/geheim">4</a><img src="http://bild.test/x.png" alt=""></body></html>'

[[route]]
host = "site.test"
path = "/raus"
status = 302
location = "http://ziel.test/neu"

[[route]]
host = "site.test"
path = "/verwaist"
content_type = "text/html"
body = "<html><head><title>Verwaist</title></head><body>x</body></html>"

[[route]]
host = "ziel.test"
path = "/neu"
content_type = "text/html"
body = "<html><head><title>Neu</title></head><body>x</body></html>"

[[route]]
host = "link.test"
path = "/robots.txt"
content_type = "text/plain"
body = "User-agent: *\nDisallow: /geheim\n"

[[route]]
host = "link.test"
path = "/frei"
content_type = "text/html"
body = "<html><head><title>Frei</title></head><body>x</body></html>"

[[route]]
host = "bild.test"
path = "/x.png"
png_size = 200

[[route]]
host = "karte.test"
path = "/s.xml"
content_type = "application/xml"
body = '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>http://site.test/verwaist</loc></url></urlset>'
"#;

async fn site() -> (tempfile::TempDir, TestSite) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("scenario.toml"), SCENARIO).unwrap();
    let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
    (dir, site)
}

/// Ruft das Programm mit den eigenen Headern auf und liefert `host/pfad` aller Anfragen.
async fn run(site: &TestSite, source: [&str; 2]) -> BTreeSet<String> {
    let env = Env::new();
    let mut cfg = CrawlConfig::default();
    cfg.http.headers = vec![HeaderEntry {
        name: "X-Token".into(),
        value: TOKEN.into(),
        host: None,
    }];
    cfg.http.accept_language = Some(LANGUAGE.into());
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.auto_discover_robots = true;
    let text = cfg.to_osconfig_string().unwrap();
    assert!(text.contains(TOKEN), "der Header steht in der Datei");
    let path = env.work.path().join("header.osconfig");
    std::fs::write(&path, text).unwrap();
    let args: Vec<String> = [
        source[0],
        source[1],
        "--config",
        &path.to_string_lossy(),
        "--resolve",
        &resolve(site),
    ]
    .map(String::from)
    .into();
    let run = env.run_async(args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    site.requests()
        .iter()
        .map(|r| format!("{}{}", r.host, r.path_and_query))
        .collect()
}

fn assert_rule(site: &TestSite, internal: &[&str]) {
    for r in site.requests() {
        let at = format!("{}{}", r.host, r.path_and_query);
        let inside = internal.contains(&r.host.as_str());
        for (name, value) in [("X-Token", TOKEN), ("Accept-Language", LANGUAGE)] {
            let want: &[&str] = if inside { &[value] } else { &[] };
            assert_eq!(r.header_values(name), want, "{name} an {at}");
        }
    }
}

// spec: CRAWL-115
// spec: CRAWL-116
// spec: OUT-186
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cli_crawl_sends_own_headers_to_the_crawled_host_only() {
    let (_dir, site) = site().await;
    let asked = run(&site, ["--crawl", "http://site.test/"]).await;
    for wanted in [
        "site.test/robots.txt",
        "site.test/",
        "site.test/raus",
        "site.test/verwaist",
        "ziel.test/neu",
        "link.test/robots.txt",
        "link.test/frei",
        "bild.test/x.png",
        "karte.test/s.xml",
    ] {
        assert!(asked.contains(wanted), "{wanted} fehlt: {asked:?}");
    }
    for blocked in ["site.test/gesperrt", "link.test/geheim"] {
        assert!(!asked.contains(blocked), "{blocked}: {asked:?}");
    }
    assert_rule(&site, &["site.test"]);
}

// spec: CRAWL-115
// spec: CRAWL-028
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cli_list_crawl_sends_own_headers_to_every_listed_host() {
    let (dir, site) = site().await;
    let list = dir.path().join("liste.txt");
    std::fs::write(&list, "http://site.test/\nhttp://link.test/frei\n").unwrap();
    let asked = run(&site, ["--crawl-list", &list.to_string_lossy()]).await;
    for wanted in ["site.test/", "link.test/frei"] {
        assert!(asked.contains(wanted), "{wanted} fehlt: {asked:?}");
    }
    assert_rule(&site, &["site.test", "link.test"]);
}
