//! Unabhängige Abnahme „Eigene Header nie an fremde Hosts“ (01 CRAWL-115, CRAWL-116): was die Testsite je Host wirklich
//! empfängt, auf jedem Abrufweg des Crawls. Erwartungen ausschließlich aus der Spec.
//!
//! `Accept-Language` ist nach CRAWL-115 und CRAWL-116 eine Voreinstellung der eigenen Header; für ihn gilt dieselbe Regel.
// acceptance: independent

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use os_engine::testing::{site_fetcher, test_deps};
use os_engine::{list_input, resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource};
use os_model::{CrawlConfig, CrawlState, HeaderEntry, RobotsMode};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{RequestRecord, TestSite};

const HOME: &str = "http://site.test/";
/// Name und Wert jedes Headers, den [`config`] setzt.
const OWN: [(&str, &str); 3] = [
    ("X-Token", "geheim-4711"),
    ("Authorization", "Bearer geheim-0815"),
    ("Accept-Language", "de-DE,de;q=0.9"),
];

// ---------------------------------------------------------------------------------------------------
// Hilfen

/// Szenario aus Routen; jede Route gilt nur für ihren Host, alles andere antwortet mit 404.
#[derive(Default)]
struct Web(String);

impl Web {
    fn add(&mut self, host: &str, path: &str, rest: &str) -> &mut Self {
        self.0.push_str(&format!(
            "[[route]]\nhost = \"{host}\"\npath = \"{path}\"\n{rest}\n\n"
        ));
        self
    }

    fn text(&mut self, host: &str, path: &str, kind: &str, body: &str) -> &mut Self {
        assert!(!body.contains("'''"));
        self.add(
            host,
            path,
            &format!("content_type = \"{kind}\"\nbody = '''\n{body}'''"),
        )
    }

    fn page(&mut self, host: &str, path: &str, head: &str, body: &str) -> &mut Self {
        let html = format!(
            "<!doctype html><html><head><title>{host}{path}</title>{head}</head><body>{body}</body></html>"
        );
        self.text(host, path, "text/html; charset=utf-8", &html)
    }

    fn robots(&mut self, host: &str, body: &str) -> &mut Self {
        self.text(host, "/robots.txt", "text/plain", body)
    }

    fn sitemap(&mut self, host: &str, path: &str, before: &str, urls: &[&str]) -> &mut Self {
        let entries: String = urls
            .iter()
            .map(|u| format!("<url><loc>{u}</loc></url>"))
            .collect();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{before}{entries}</urlset>"
        );
        // Die Zeilenschaltung nach `'''` entfernt TOML, die XML-Deklaration steht also am Anfang.
        self.text(host, path, "application/xml", &xml)
    }

    fn redirect(&mut self, host: &str, path: &str, to: &str) -> &mut Self {
        self.add(host, path, &format!("status = 302\nlocation = \"{to}\""))
    }

    async fn start(&self) -> (tempfile::TempDir, TestSite) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("scenario.toml"), &self.0).unwrap();
        let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
        (dir, site)
    }
}

fn links(urls: &[&str]) -> String {
    urls.iter()
        .map(|u| format!("<a href=\"{u}\">Link</a>"))
        .collect()
}

fn entry(name: &str, value: &str, host: Option<&str>) -> HeaderEntry {
    HeaderEntry {
        name: name.into(),
        value: value.into(),
        host: host.map(Into::into),
    }
}

/// Standardkonfiguration mit allen Headern aus [`OWN`].
fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.http.headers = OWN[..2].iter().map(|(n, v)| entry(n, v, None)).collect();
    cfg.http.accept_language = Some(OWN[2].1.into());
    cfg
}

fn spider(start: &str) -> CrawlSource {
    CrawlSource::Spider {
        start_url: start.into(),
    }
}

async fn begin(
    site: &TestSite,
    cfg: &CrawlConfig,
    source: CrawlSource,
    file: &Path,
) -> CrawlHandle {
    let request = CrawlRequest {
        config: cfg.clone(),
        source,
        file: file.to_path_buf(),
        project: "header".into(),
        name: "header".into(),
    };
    let deps = test_deps();
    start_crawl(site_fetcher(site, cfg, &deps), request, deps)
        .await
        .unwrap()
}

/// Ein vollständiger Crawl; danach steht alles im Request-Log der Testsite.
async fn crawl(site: &TestSite, cfg: &CrawlConfig, source: CrawlSource) {
    let work = tempfile::tempdir().unwrap();
    let handle = begin(site, cfg, source, &work.path().join("crawl.ospider")).await;
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Completed);
}

/// `host/pfad` aller Anfragen.
fn asked(site: &TestSite) -> BTreeSet<String> {
    site.requests()
        .iter()
        .map(|r| format!("{}{}", r.host, r.path_and_query))
        .collect()
}

fn assert_asked(site: &TestSite, wanted: &[&str]) {
    let all = asked(site);
    for w in wanted {
        assert!(all.contains(*w), "{w} wurde nicht abgerufen: {all:?}");
    }
}

fn assert_not_asked(site: &TestSite, unwanted: &[&str]) {
    let all = asked(site);
    for w in unwanted {
        assert!(!all.contains(*w), "{w} wurde abgerufen: {all:?}");
    }
}

fn violations(requests: &[RequestRecord], internal: &[&str]) -> Vec<String> {
    let mut wrong = Vec::new();
    for r in requests {
        for (name, value) in OWN {
            let got = r.header_values(name);
            let want: &[&str] = if internal.contains(&r.host.as_str()) {
                &[value]
            } else {
                &[]
            };
            if got != want {
                wrong.push(format!(
                    "{}{}: {name} = {got:?}, erwartet {want:?}",
                    r.host, r.path_and_query
                ));
            }
        }
    }
    wrong
}

/// Jede Anfrage an einen Host aus `internal` trägt jeden eigenen Header genau einmal, jede andere keinen.
fn assert_rule(site: &TestSite, internal: &[&str]) {
    let wrong = violations(&site.requests(), internal);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------------------------------------------
// Abrufwege des Spider-Modus

// spec: CRAWL-115
// spec: CRAWL-116
// spec: CRAWL-045
// spec: CRAWL-046
// spec: CRAWL-058
// spec: CRAWL-098
// acceptance: independent
#[tokio::test]
async fn every_kind_of_request_carries_own_headers_only_to_the_crawled_host() {
    let mut web = Web::default();
    web.robots(
        "site.test",
        "User-agent: *\nDisallow:\nSitemap: http://site.test/innen.xml\nSitemap: http://karte.test/aussen.xml\n",
    )
    .page(
        "site.test",
        "/",
        "<link rel=\"stylesheet\" href=\"http://stil.test/a.css\"><script src=\"http://skript.test/a.js\"></script>",
        &(links(&["/a", "http://link.test/seite"])
            + "<img src=\"/innen.png\" alt=\"\"><img src=\"http://bild.test/aussen.png\" alt=\"\">"),
    )
    .page(
        "site.test",
        "/a",
        "<link rel=\"canonical\" href=\"http://kanon.test/ziel\">",
        "",
    )
    .page("site.test", "/nur-innen", "", "")
    .page("site.test", "/nur-aussen", "", "")
    .page("link.test", "/seite", "", "")
    .page("kanon.test", "/ziel", "", "")
    .add("site.test", "/innen.png", "png_size = 200")
    .add("bild.test", "/aussen.png", "png_size = 200")
    .text("stil.test", "/a.css", "text/css", "p{}")
    .text("skript.test", "/a.js", "text/javascript", "1;")
    .sitemap("site.test", "/innen.xml", "", &["http://site.test/nur-innen"])
    .sitemap("karte.test", "/aussen.xml", "", &["http://site.test/nur-aussen"]);
    let (_dir, site) = web.start().await;
    let mut cfg = config();
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.auto_discover_robots = true;
    crawl(&site, &cfg, spider(HOME)).await;
    assert_asked(
        &site,
        &[
            "site.test/robots.txt",
            "site.test/",
            "site.test/a",
            "site.test/innen.png",
            "site.test/innen.xml",
            "site.test/nur-innen",
            "site.test/nur-aussen",
            "karte.test/aussen.xml",
            "link.test/robots.txt",
            "link.test/seite",
            "bild.test/robots.txt",
            "bild.test/aussen.png",
            "stil.test/a.css",
            "skript.test/a.js",
            "kanon.test/robots.txt",
            "kanon.test/ziel",
        ],
    );
    assert_rule(&site, &["site.test"]);
}

// spec: CRAWL-116
// acceptance: independent
#[tokio::test]
async fn without_configuration_no_accept_language_is_sent_anywhere() {
    let mut web = Web::default();
    web.page("site.test", "/", "", &links(&["http://link.test/seite"]))
        .page("link.test", "/seite", "", "");
    let (_dir, site) = web.start().await;
    crawl(&site, &CrawlConfig::default(), spider(HOME)).await;
    assert_asked(&site, &["site.test/", "link.test/seite"]);
    assert_rule(&site, &[]);
}

// spec: CRAWL-115
// spec: CRAWL-007
// acceptance: independent
#[tokio::test]
async fn another_subdomain_gets_the_headers_only_when_it_is_in_scope() {
    let mut web = Web::default();
    web.page(
        "www.site.test",
        "/",
        "",
        &links(&["http://blog.site.test/seite"]),
    )
    .page("blog.site.test", "/seite", "", "");
    let (_dir, site) = web.start().await;
    for all_subdomains in [false, true] {
        site.reset_request_log();
        let mut cfg = config();
        cfg.scope.all_subdomains = all_subdomains;
        crawl(&site, &cfg, spider("http://www.site.test/")).await;
        assert_asked(
            &site,
            &[
                "www.site.test/robots.txt",
                "www.site.test/",
                "blog.site.test/robots.txt",
                "blog.site.test/seite",
            ],
        );
        if all_subdomains {
            assert_rule(&site, &["www.site.test", "blog.site.test"]);
        } else {
            assert_rule(&site, &["www.site.test"]);
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// Weiterleitungen

// spec: CRAWL-115
// spec: CRAWL-014
// spec: CRAWL-030
// acceptance: independent
#[tokio::test]
async fn page_redirects_and_canonical_chains_are_judged_hop_by_hop() {
    let mut web = Web::default();
    web.page("site.test", "/", "", &links(&["/raus", "/kanonisch"]))
        // intern → extern → extern → intern
        .redirect("site.test", "/raus", "http://eins.test/x")
        .redirect("eins.test", "/x", "http://zwei.test/y")
        .redirect("zwei.test", "/y", "http://site.test/zurueck")
        .page("site.test", "/zurueck", "", "")
        .page(
            "site.test",
            "/kanonisch",
            "<link rel=\"canonical\" href=\"http://kanon.test/mitte\">",
            "",
        )
        .page(
            "kanon.test",
            "/mitte",
            "<link rel=\"canonical\" href=\"http://kanon.test/ende\">",
            "",
        )
        .page("kanon.test", "/ende", "", "");
    let (_dir, site) = web.start().await;
    let mut cfg = config();
    cfg.advanced.always_follow_redirects = true;
    cfg.advanced.always_follow_canonicals = true;
    crawl(&site, &cfg, spider(HOME)).await;
    assert_asked(
        &site,
        &[
            "site.test/raus",
            "eins.test/x",
            "zwei.test/y",
            "site.test/zurueck",
            "kanon.test/mitte",
            "kanon.test/ende",
        ],
    );
    assert_rule(&site, &["site.test"]);
}

// spec: CRAWL-115
// spec: CRAWL-098
// acceptance: independent
#[tokio::test]
async fn redirected_robots_files_are_judged_hop_by_hop_and_their_rules_apply() {
    let mut web = Web::default();
    web.page(
        "site.test",
        "/",
        "",
        &links(&[
            "/frei",
            "/gesperrt",
            "http://link.test/frei",
            "http://link.test/geheim",
        ]),
    )
    .page("site.test", "/frei", "", "")
    .page("site.test", "/gesperrt", "", "")
    .page("link.test", "/frei", "", "")
    .page("link.test", "/geheim", "", "")
    // intern → extern
    .redirect("site.test", "/robots.txt", "http://regeln.test/innen.txt")
    .text(
        "regeln.test",
        "/innen.txt",
        "text/plain",
        "User-agent: *\nDisallow: /gesperrt\n",
    )
    // extern → intern
    .redirect("link.test", "/robots.txt", "http://site.test/aussen.txt")
    .text(
        "site.test",
        "/aussen.txt",
        "text/plain",
        "User-agent: *\nDisallow: /geheim\n",
    );
    let (_dir, site) = web.start().await;
    crawl(&site, &config(), spider(HOME)).await;
    assert_asked(
        &site,
        &[
            "site.test/robots.txt",
            "regeln.test/innen.txt",
            "link.test/robots.txt",
            "site.test/aussen.txt",
            "site.test/frei",
            "link.test/frei",
        ],
    );
    assert_not_asked(&site, &["site.test/gesperrt", "link.test/geheim"]);
    assert_rule(&site, &["site.test"]);
}

// spec: CRAWL-115
// spec: CRAWL-059
// spec: CRAWL-014
// acceptance: independent
#[tokio::test]
async fn redirected_sitemaps_are_judged_hop_by_hop() {
    let mut web = Web::default();
    web.page("site.test", "/", "", "")
        .redirect("site.test", "/raus.xml", "http://karte.test/ziel.xml")
        .sitemap("karte.test", "/ziel.xml", "", &[])
        .redirect("karte.test", "/rein.xml", "http://site.test/ziel.xml")
        .sitemap("site.test", "/ziel.xml", "", &[]);
    let (_dir, site) = web.start().await;
    let mut cfg = config();
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.urls = vec![
        "http://site.test/raus.xml".into(),
        "http://karte.test/rein.xml".into(),
    ];
    crawl(&site, &cfg, spider(HOME)).await;
    assert_asked(
        &site,
        &[
            "site.test/raus.xml",
            "karte.test/ziel.xml",
            "karte.test/rein.xml",
            "site.test/ziel.xml",
        ],
    );
    assert_rule(&site, &["site.test"]);
}

// ---------------------------------------------------------------------------------------------------
// Einschränkung auf einen Host

// Nur interne Hosts: Was für einen angegebenen externen Host gilt, sagt CRAWL-115 nicht eindeutig.
// spec: CRAWL-115
// acceptance: independent
#[tokio::test]
async fn a_header_with_a_host_goes_to_that_host_only() {
    let mut web = Web::default();
    web.page(
        "www.site.test",
        "/",
        "",
        &links(&[
            "/a",
            "http://blog.site.test/b",
            "http://shop.site.test/c",
            "http://link.test/d",
        ]),
    )
    .page("www.site.test", "/a", "", "")
    .redirect("blog.site.test", "/b", "http://www.site.test/von-blog")
    .page("www.site.test", "/von-blog", "", "")
    .redirect(
        "www.site.test",
        "/robots.txt",
        "http://blog.site.test/r.txt",
    )
    .text(
        "blog.site.test",
        "/r.txt",
        "text/plain",
        "User-agent: *\nDisallow:\n",
    )
    .page("shop.site.test", "/c", "", "")
    .page("link.test", "/d", "", "");
    let (_dir, site) = web.start().await;
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg.http.headers = vec![
        entry("X-Nur-Blog", "b", Some("blog.site.test")),
        entry("X-Alle", "a", None),
    ];
    crawl(&site, &cfg, spider("http://www.site.test/")).await;
    assert_asked(
        &site,
        &[
            "www.site.test/robots.txt",
            "blog.site.test/r.txt",
            "blog.site.test/robots.txt",
            "blog.site.test/b",
            "www.site.test/von-blog",
            "shop.site.test/c",
            "link.test/d",
        ],
    );
    for r in site.requests() {
        let at = format!("{}{}", r.host, r.path_and_query);
        let blog: &[&str] = if r.host == "blog.site.test" {
            &["b"]
        } else {
            &[]
        };
        let all: &[&str] = if r.host == "link.test" { &[] } else { &["a"] };
        assert_eq!(r.header_values("X-Nur-Blog"), blog, "{at}");
        assert_eq!(r.header_values("X-Alle"), all, "{at}");
    }
}

// ---------------------------------------------------------------------------------------------------
// Pausieren und Fortsetzen

const PAGES: usize = 12;

/// Zwölf langsame Seiten; jede verlinkt einen eigenen fremden Host mit einer erlaubten und einer gesperrten Adresse sowie
/// eine gesperrte interne. In der Breitensuche kommen alle fremden Hosts nach den Seiten.
fn resume_web() -> Web {
    let mut web = Web::default();
    let pages: Vec<String> = (0..PAGES).map(|n| format!("/p{n}")).collect();
    let refs: Vec<&str> = pages.iter().map(String::as_str).collect();
    web.robots("site.test", "User-agent: *\nDisallow: /gesperrt/\n")
        .page("site.test", "/", "", &links(&refs));
    for n in 0..PAGES {
        let host = format!("fremd{n}.test");
        let body = links(&[
            &format!("http://{host}/offen"),
            &format!("http://{host}/geheim"),
            &format!("/gesperrt/{n}"),
        ]);
        web.add(
            "site.test",
            &format!("/p{n}"),
            &format!(
                "delay_ms = 40\ncontent_type = \"text/html\"\nbody = '''<html><head><title>p{n}</title></head><body>{body}</body></html>'''"
            ),
        )
        .robots(&host, "User-agent: *\nDisallow: /geheim\n")
        .page(&host, "/offen", "", "")
        .page(&host, "/geheim", "", "");
    }
    web
}

/// Adresse, Statuscode und Status jeder URL.
fn outcome(path: &Path) -> BTreeSet<(String, Option<i64>, Option<String>)> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut query = file
        .conn()
        .prepare("SELECT url, status_code, status FROM urls")
        .unwrap();
    let rows = query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

// spec: CRAWL-115
// spec: CRAWL-126
// spec: CRAWL-098
// acceptance: independent
#[tokio::test]
async fn a_resumed_crawl_keeps_headers_from_foreign_hosts_and_robots_decisions() {
    let (_dir, site) = resume_web().start().await;
    let work = tempfile::tempdir().unwrap();
    let mut cfg = config();
    cfg.speed.threads = 1;
    cfg.robots.show_blocked_external = true;

    let reference: PathBuf = work.path().join("am-stueck.ospider");
    let handle = begin(&site, &cfg, spider(HOME), &reference).await;
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Completed);
    let all = asked(&site);
    let expected = outcome(&reference);
    for n in 0..PAGES {
        for blocked in [
            format!("http://site.test/gesperrt/{n}"),
            format!("http://fremd{n}.test/geheim"),
        ] {
            assert!(
                expected
                    .iter()
                    .any(|(url, code, _)| *url == blocked && *code == Some(0)),
                "{blocked} ist gesperrt: {expected:?}"
            );
        }
        assert!(all.contains(&format!("fremd{n}.test/offen")));
    }

    site.reset_request_log();
    let path = work.path().join("pausiert.ospider");
    let handle = begin(&site, &cfg, spider(HOME), &path).await;
    for _ in 0..4_000 {
        if handle.progress().crawled >= 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    handle.pause();
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Paused);
    let mut both = asked(&site);
    assert!(both.len() < all.len(), "die Pause liegt mitten im Crawl");
    assert_rule(&site, &["site.test"]);

    site.reset_request_log();
    let deps = test_deps();
    let handle = resume_crawl(site_fetcher(&site, &cfg, &deps), path.clone(), None, deps)
        .await
        .unwrap();
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Completed);
    let after = asked(&site);
    assert!(
        after.iter().any(|a| a.starts_with("site.test/p"))
            && after.iter().any(|a| a.starts_with("fremd")),
        "nach der Pause sind interne und fremde Hosts an der Reihe: {after:?}"
    );
    assert_rule(&site, &["site.test"]);

    both.extend(after);
    assert_eq!(both, all, "dieselben Abrufe wie ohne Pause");
    assert_eq!(outcome(&path), expected, "dieselben Entscheidungen");
}

// ---------------------------------------------------------------------------------------------------
// Listenmodus

fn list(items: &[&str]) -> CrawlSource {
    CrawlSource::List {
        items: items.iter().map(|s| (*s).to_string()).collect(),
        label: "liste".into(),
    }
}

// spec: CRAWL-115
// spec: CRAWL-028
// acceptance: independent
#[tokio::test]
async fn in_list_mode_every_listed_host_is_internal_and_no_other() {
    let mut web = Web::default();
    web.page(
        "eins.test",
        "/a",
        "",
        &links(&["/kind", "http://fremd.test/x", "http://zwei.test/kind"]),
    )
    .page("eins.test", "/kind", "", "")
    .redirect("eins.test", "/raus", "http://fremd.test/ziel")
    .page(
        "zwei.test",
        "/b",
        "",
        "<img src=\"http://bild.test/x.png\" alt=\"\">",
    )
    .page("zwei.test", "/kind", "", "")
    .page("fremd.test", "/x", "", "")
    .page("fremd.test", "/ziel", "", "")
    .add("bild.test", "/x.png", "png_size = 200")
    .robots("zwei.test", "User-agent: *\nDisallow: /kind\n");
    let (_dir, site) = web.start().await;
    let items = [
        "http://eins.test/a",
        "http://eins.test/raus",
        "http://zwei.test/b",
    ];

    // Standard: genau die Liste, keine robots.txt.
    let mut cfg = list_input::list_config(config());
    crawl(&site, &cfg, list(&items)).await;
    let listed: BTreeSet<String> = ["eins.test/a", "eins.test/raus", "zwei.test/b"]
        .map(String::from)
        .into();
    assert_eq!(asked(&site), listed);
    assert_rule(&site, &["eins.test", "zwei.test"]);

    // Tiefe 1 mit robots.txt: Links, Bilder und Weiterleitungsziele auf fremden Hosts kommen dazu.
    site.reset_request_log();
    cfg.limits.max_depth = Some(1);
    cfg.robots.mode = RobotsMode::Respect;
    crawl(&site, &cfg, list(&items)).await;
    assert_asked(
        &site,
        &[
            "eins.test/robots.txt",
            "eins.test/a",
            "eins.test/kind",
            "zwei.test/robots.txt",
            "zwei.test/b",
            "fremd.test/robots.txt",
            "fremd.test/x",
            "fremd.test/ziel",
            "bild.test/x.png",
        ],
    );
    assert_not_asked(&site, &["zwei.test/kind"]);
    assert_rule(&site, &["eins.test", "zwei.test"]);
}

// ---------------------------------------------------------------------------------------------------
// Gegenprobe: robots.txt und Sitemaps fremder Hosts wirken weiter

// Die entscheidende Zeile steht hinter 200 KiB: Eine gekürzt gelesene Datei fiele auf (CRAWL-098: 500 KiB gelten).
// spec: CRAWL-098
// spec: CRAWL-101
// spec: CRAWL-058
// spec: CRAWL-060
// acceptance: independent
#[tokio::test]
async fn foreign_robots_files_and_sitemaps_are_read_completely() {
    let filler = "# Fuellzeile ohne Bedeutung, nur Laenge\n".repeat(5_200);
    assert!((200 * 1024..500 * 1024).contains(&filler.len()));
    let mut web = Web::default();
    web.robots(
        "site.test",
        "User-agent: *\nDisallow:\nSitemap: http://karte.test/gross.xml\n",
    )
    .page(
        "site.test",
        "/",
        "",
        &links(&["http://link.test/frei", "http://link.test/geheim"]),
    )
    .robots(
        "link.test",
        &format!("User-agent: *\n{filler}Disallow: /geheim\n"),
    )
    .page("link.test", "/frei", "", "")
    .page("link.test", "/geheim", "", "")
    .sitemap(
        "karte.test",
        "/gross.xml",
        &format!("<!-- {filler} -->"),
        &[
            "http://site.test/verwaist",
            "http://karte.test/fremde-seite",
        ],
    )
    .page("site.test", "/verwaist", "", "")
    .page("karte.test", "/fremde-seite", "", "");
    let (_dir, site) = web.start().await;
    let mut cfg = config();
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.auto_discover_robots = true;
    crawl(&site, &cfg, spider(HOME)).await;
    assert_asked(
        &site,
        &[
            "link.test/robots.txt",
            "link.test/frei",
            "karte.test/gross.xml",
            "site.test/verwaist",
        ],
    );
    // CRAWL-058: Einträge außerhalb des Bereichs werden nicht übernommen.
    assert_not_asked(&site, &["link.test/geheim", "karte.test/fremde-seite"]);
    assert_rule(&site, &["site.test"]);
}
