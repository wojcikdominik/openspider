//! Musterdeckel (01 CRAWL-152) in echten Crawls gegen die Fixture `crawl-trap`: Obergrenze je Muster, Ausnahmen je Fundweg,
//! Beleg `cap` (CRAWL-153), Zähler im Manifest (CRAWL-154), Fortsetzen und Absturz.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use os_engine::lifecycle::add_urls_to_file;
use os_engine::testing::{crawl_fixture_from, test_deps, FixtureCrawl, SimFetcher, SimSite};
use os_engine::{list_input, start_crawl, CrawlRequest, CrawlSource};
use os_model::{CrawlConfig, CrawlState, EndReason};
use os_store::CrawlFile;
use os_testsite::TestSite;
use support::*;

fn capped(cap: u64) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.limits.max_urls_per_pattern = cap;
    cfg
}

async fn crawl(area: &str, cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from("crawl-trap", &url(&format!("/start/{area}")), cfg).await
}

/// Abgerufene Adressen von `site.test` mit diesem Anfang; keine kommt zweimal vor.
fn fetched(site: &TestSite, prefix: &str) -> BTreeSet<String> {
    let all: Vec<String> = site
        .requests()
        .iter()
        .filter(|r| r.host == HOST && r.path_and_query.starts_with(prefix))
        .map(|r| r.path_and_query.clone())
        .collect();
    let distinct: BTreeSet<String> = all.iter().cloned().collect();
    assert_eq!(all.len(), distinct.len(), "doppelte Abrufe unter {prefix}");
    distinct
}

/// Belege: Signal, Muster, aufgenommen, abgewiesen, `detail`, Beispiele.
type Evidence = (String, String, i64, i64, String, Vec<String>);

fn evidence(file: &CrawlFile) -> Vec<Evidence> {
    file.conn()
        .prepare(
            "SELECT signal, pattern, admitted, rejected, detail, examples FROM q_trap_evidence \
             ORDER BY pattern",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                serde_json::from_str(&r.get::<_, String>(5)?).unwrap(),
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn manifest(file: &CrawlFile, key: &str) -> Option<String> {
    let all = file.manifest().unwrap();
    all.into_iter().find(|(k, _)| k == key).unwrap().1
}

fn list_urls(range: std::ops::RangeInclusive<u32>) -> Vec<String> {
    range.map(|n| url(&format!("/liste/{n}"))).collect()
}

// spec: CRAWL-152, CRAWL-153, CRAWL-154
#[tokio::test]
async fn a_pattern_gets_exactly_the_cap_and_one_evidence() {
    let fx = crawl("liste", capped(50)).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(fetched(&fx.site, "/liste/").len(), 50);
    assert_eq!(fetched(&fx.site, "/seite-").len(), 20);
    // Seite 50 verlinkt bis 55.
    assert_eq!(
        evidence(&fx.file),
        [(
            "cap".to_string(),
            "site.test/liste/{n}".to_string(),
            50,
            5,
            "{}".to_string(),
            list_urls(51..=55)
        )]
    );
    assert_eq!(
        manifest(&fx.file, "discarded_pattern_cap").as_deref(),
        Some("5")
    );
    assert_eq!(manifest(&fx.file, "trap_patterns").as_deref(), Some("1"));
    assert_eq!(manifest(&fx.file, "restricted").as_deref(), Some("1"));
    assert_eq!(
        manifest(&fx.file, "completeness").as_deref(),
        Some("complete")
    );
    // Die Zeile bleibt mit ihrem Grund, erscheint aber nicht in den Tabellen; der Link bleibt.
    let rows = scalar(
        &fx.file,
        "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'pattern_cap' AND in_tables = 0 AND state = 'discovered'",
    );
    let links = scalar(
        &fx.file,
        "SELECT COUNT(*) FROM links l JOIN urls u ON u.id = l.target_id WHERE u.url = 'http://site.test/liste/51'",
    );
    assert_eq!((rows, links), (5, 5));
}

// spec: CRAWL-152
#[tokio::test]
async fn with_ten_threads_the_cap_is_never_exceeded() {
    let mut cfg = capped(50);
    cfg.speed.threads = 10;
    let fx = crawl("liste", cfg).await;
    assert!(fetched(&fx.site, "/liste/").len() <= 50);
    assert_eq!(evidence(&fx.file).len(), 1);
}

// spec: CRAWL-152
#[tokio::test]
async fn cap_zero_crawls_everything_with_the_same_request_log() {
    let log = |fx: &FixtureCrawl| -> Vec<String> {
        let all = fx.site.requests();
        all.iter()
            .map(|r| format!("{} {}", r.method, r.path_and_query))
            .collect()
    };
    let mut plain = CrawlConfig::default();
    plain.speed.threads = 1;
    let (a, b) = (crawl("liste", plain).await, crawl("liste", capped(0)).await);
    assert_eq!(fetched(&b.site, "/liste/").len(), 500);
    assert!(evidence(&b.file).is_empty());
    assert_eq!(log(&a), log(&b));
}

// spec: CRAWL-152
#[tokio::test]
async fn static_pages_and_resources_are_not_capped() {
    let fx = crawl("static", capped(50)).await;
    assert_eq!(fetched(&fx.site, "/a/").len(), 300);
    assert!(evidence(&fx.file).is_empty());
    let fx = crawl("resources", capped(3)).await;
    assert_eq!(fetched(&fx.site, "/bild/").len(), 120);
    assert_eq!(fetched(&fx.site, "/img/").len(), 120);
    assert!(evidence(&fx.file).is_empty());
}

// spec: CRAWL-152
#[tokio::test]
async fn a_rule_turns_a_family_into_one_pattern() {
    let rule = r"https?://site\.test/filter/.*";
    let mut cfg = capped(5);
    cfg.limits.pattern_rules = vec![rule.to_string()];
    let fx = crawl("filter", cfg).await;
    assert_eq!(fetched(&fx.site, "/filter/").len(), 5);
    let e = evidence(&fx.file);
    assert_eq!((e.len(), e[0].1.as_str(), e[0].2), (1, rule, 5));
    let fx = crawl("filter", capped(5)).await;
    assert_eq!(fetched(&fx.site, "/filter/").len(), 120);
}

// spec: CRAWL-152
#[tokio::test]
async fn http_redirects_are_exempt_and_meta_refresh_is_not() {
    let fx = crawl("redirects", capped(3)).await;
    assert_eq!(fetched(&fx.site, "/weiter/").len(), 9);
    assert!(evidence(&fx.file).is_empty());
    let fx = crawl("refresh", capped(3)).await;
    assert_eq!(fetched(&fx.site, "/frisch/").len(), 3);
    assert_eq!(evidence(&fx.file)[0].5, [url("/frisch/4")]);
}

// spec: CRAWL-152
#[tokio::test]
async fn endless_counters_end_and_the_evidence_names_them() {
    let fx = crawl("calendar", capped(50)).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    let got: Vec<_> = evidence(&fx.file)
        .into_iter()
        .map(|e| (e.1, e.2, e.4))
        .collect();
    let row = |p: &str, d: &str| (p.to_string(), 50, d.to_string());
    assert_eq!(
        got,
        [
            row("site.test/archiv/{n}/{n}", r#"{"numeric_pair":true}"#),
            row("site.test/kalender?monat", r#"{"counter_name":"monat"}"#),
            row("site.test/termine?ansicht", "{}"),
        ]
    );
    assert_eq!(fetched(&fx.site, "/seite-").len(), 20);
}

// spec: CRAWL-152
#[tokio::test]
async fn sitemap_urls_are_capped_unless_exempt() {
    for (exempt, expected) in [(false, 50), (true, 200)] {
        let mut cfg = capped(50);
        cfg.limits.pattern_exempt_sitemap_urls = exempt;
        cfg.sitemaps.urls = vec![url("/sitemap-karten.xml")];
        let fx = crawl("redirects", cfg).await;
        assert_eq!(fetched(&fx.site, "/karte/").len(), expected, "{exempt}");
        assert_eq!(scalar(&fx.file, "SELECT COUNT(*) FROM q_sitemap_urls"), 200);
    }
}

// spec: CRAWL-152, CRAWL-028
#[tokio::test]
async fn a_list_is_crawled_completely() {
    let site = TestSite::start("crawl-trap").await.unwrap();
    let mut cfg = list_input::list_config(capped(50));
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    let dir = tempfile::tempdir().unwrap();
    let deps = deps();
    let request = CrawlRequest {
        config: cfg.clone(),
        source: CrawlSource::List {
            items: (1..=200).map(|n| url(&format!("/karte/{n}"))).collect(),
            label: "liste".to_string(),
        },
        file: crawl_file_in(&dir, "liste.ospider"),
        project: "liste".to_string(),
        name: "liste".to_string(),
    };
    let handle = start_crawl(http_fetcher(&cfg, &deps), request, deps)
        .await
        .unwrap();
    run_to_end(handle).await;
    assert_eq!(fetched(&site, "/karte/").len(), 200);
}

/// Crawlt den Bereich `liste` bis zur URL-Grenze und danach mit der Anpassung `f` zu Ende.
async fn in_two_runs(
    first: CrawlConfig,
    between: impl FnOnce(&FixtureCrawl),
    f: impl FnOnce(&mut CrawlConfig),
) -> FixtureCrawl {
    let fx = crawl("liste", first).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::LimitReached));
    between(&fx);
    let path = fx.file.path().to_path_buf();
    let cfg = resume_config(&path, &fx.site, |c| {
        c.limits.max_urls = 0;
        f(c);
    });
    let done = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(done.state, CrawlState::Completed);
    assert_eq!(done.end_reason, Some(EndReason::QueueEmpty));
    fx
}

// spec: CRAWL-152, CRAWL-126
#[tokio::test]
async fn resuming_continues_the_count() {
    let mut cfg = capped(50);
    cfg.limits.max_urls = 21 + 30;
    let fx = in_two_runs(cfg, |_| {}, |_| {}).await;
    let expected = crawl("liste", capped(50)).await;
    assert_eq!(
        fetched(&fx.site, "/liste/"),
        fetched(&expected.site, "/liste/")
    );
    assert_eq!(evidence(&fx.file), evidence(&expected.file));
}

// spec: CRAWL-152, CRAWL-125
#[tokio::test]
async fn after_a_crash_the_count_comes_from_the_file() {
    let mut cfg = capped(50);
    cfg.limits.max_urls = 21 + 46;
    let crash = |fx: &FixtureCrawl| {
        // Wie ein beendeter Prozess: „Running“ mit altem Lebenszeichen, ohne Endgrund.
        for (key, value) in [
            ("state", "Running"),
            ("end_reason", ""),
            ("heartbeat_at", "2025-12-31T00:00:00.000Z"),
        ] {
            fx.file.set_meta(key, value).unwrap();
        }
    };
    let fx = in_two_runs(cfg, crash, |_| {}).await;
    assert_eq!(fetched(&fx.site, "/liste/").len(), 50);
    let e = evidence(&fx.file);
    assert_eq!((e.len(), e[0].2, e[0].3), (1, 50, 5));
    assert_eq!(e[0].5, list_urls(51..=55));
}

// spec: CRAWL-152, CRAWL-126
#[tokio::test]
async fn a_higher_cap_admits_new_urls_but_not_the_rejected_ones() {
    // Nach 46 Listenseiten ist 51 abgewiesen, 47 bis 50 warten noch.
    let mut cfg = capped(50);
    cfg.limits.max_urls = 21 + 46;
    let rejected = |fx: &FixtureCrawl| assert_eq!(evidence(&fx.file)[0].5, list_urls(51..=51));
    let fx = in_two_runs(cfg.clone(), rejected, |c| {
        c.limits.max_urls_per_pattern = 80
    })
    .await;
    let got = fetched(&fx.site, "/liste/");
    assert_eq!(got.len(), 80);
    assert!(!got.contains("/liste/51"));
    let e = evidence(&fx.file);
    assert_eq!((e.len(), e[0].2), (1, 80));
    assert_eq!(e[0].5[..2], [url("/liste/51"), url("/liste/82")]);

    // Deckel aus: alles Neue wird aufgenommen, das Abgewiesene bleibt es.
    let fx = in_two_runs(cfg, rejected, |c| c.limits.max_urls_per_pattern = 0).await;
    let got = fetched(&fx.site, "/liste/");
    assert_eq!(got.len(), 499);
    assert!(!got.contains("/liste/51"));
}

// spec: CRAWL-152, CRAWL-131
#[tokio::test]
async fn urls_added_by_hand_ignore_the_cap() {
    let mut fx = crawl("liste", capped(50)).await;
    let path = fx.file.path().to_path_buf();
    let cfg = resume_config(&path, &fx.site, |_| {});
    let added = [url("/liste/51"), url("/liste/400")];
    let summary = add_urls_to_file(&mut fx.file, &added, &cfg).unwrap();
    assert_eq!((summary.added, summary.duplicates), (2, 0));
    run_to_end(resume(cfg, &path, deps()).await).await;
    let got = fetched(&fx.site, "/liste/");
    assert_eq!(got.len(), 52);
    assert!(got.contains("/liste/51") && got.contains("/liste/400"));
    // Sie belegen keinen Platz; ihre Links unterliegen dem Deckel (56 und 401 bis 405 kommen dazu).
    let e = evidence(&fx.file);
    assert_eq!((e[0].2, e[0].3), (50, 10));
}

// spec: CRAWL-152, CRAWL-125
#[tokio::test]
async fn resources_take_no_slot_after_resuming_either() {
    let start_page = "<img src=\"/m/1\"><img src=\"/m/2\"><img src=\"/bild\">\
                      <a href=\"/m/11\">a</a><a href=\"/m/12\">b</a><a href=\"/eins\">c</a>";
    let site = SimSite::new()
        .page("http://site.test/", start_page)
        .redirect("http://site.test/bild", 302, "/m/5")
        .page("http://site.test/eins", "<a href=\"/zwei\">zwei</a>")
        .page(
            "http://site.test/zwei",
            "<a href=\"/m/13\">d</a><a href=\"/m/14\">e</a>",
        );
    let fetcher = SimFetcher::new(site);
    let dir = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&dir, "ressourcen.ospider");
    let mut cfg = capped(3);
    // Startseite und Tiefe 1: `/m/5` (Ziel des umgeleiteten Bildes) und `/zwei` warten noch.
    cfg.limits.max_urls = 7;
    let request = CrawlRequest {
        config: cfg.clone(),
        source: CrawlSource::Spider {
            start_url: start_url(),
        },
        file: path.clone(),
        project: "ressourcen".to_string(),
        name: "ressourcen".to_string(),
    };
    run_to_end(start_crawl(fetcher.clone(), request, deps()).await.unwrap()).await;
    assert_eq!(fetcher.count(&url("/zwei")), 0);
    cfg.limits.max_urls = 0;
    let handle = os_engine::resume_crawl(fetcher.clone(), path.clone(), Some(cfg), deps())
        .await
        .unwrap();
    run_to_end(handle).await;
    let counts = [1, 2, 5, 11, 12, 13, 14].map(|n| fetcher.count(&url(&format!("/m/{n}"))));
    assert_eq!(counts, [1, 1, 1, 1, 1, 1, 0]);
    let e = evidence(&open_ro(&path));
    assert_eq!((e.len(), e[0].2, e[0].3), (1, 3, 1));
}

/// Browser, der jeder Adresse (ohne Fragment) ihr Dokument gibt.
struct Browser(Vec<(String, String)>);

impl os_engine::Renderer for Browser {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _: &'a os_render::RenderOpts,
    ) -> futures_util::future::BoxFuture<'a, Result<os_render::RenderedPage, os_render::RenderError>>
    {
        Box::pin(async move {
            let base = url.split('#').next().unwrap();
            let page = self.0.iter().find(|(address, _)| address == base);
            Ok(os_render::RenderedPage {
                dom_html: page.map_or_else(String::new, |(_, html)| html.clone()),
                navigation_url: Some(url.into()),
                ..Default::default()
            })
        })
    }
}

fn anchors(paths: &[&str]) -> String {
    let links = paths.iter().map(|p| format!("<a href=\"{p}\">Link</a>"));
    links.collect()
}

/// Crawlt simulierte Seiten, mit `cut` in zwei Läufen; liefert die Datei samt Verzeichnis und die abgerufenen Pfade.
async fn crawl_pages(
    pages: &[(&str, String)],
    cfg: &CrawlConfig,
    cut: Option<u64>,
) -> (tempfile::TempDir, CrawlFile, Vec<String>) {
    let absolute = |p: &str| match p.starts_with("http") {
        true => p.to_string(),
        false => url(p),
    };
    let pages: Vec<(String, String)> = pages
        .iter()
        .map(|(p, h)| (absolute(p), h.clone()))
        .collect();
    let site = pages.iter().fold(SimSite::new(), |s, (address, text)| {
        match address.ends_with("/robots.txt") {
            true => s.asset(address, "text/plain", text),
            false => s.page(address, text),
        }
    });
    let fetcher = SimFetcher::new(site);
    let dir = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&dir, "seiten.ospider");
    let deps = || {
        let mut deps = deps();
        deps.renderer = Some(Arc::new(Browser(pages.clone())));
        deps
    };
    let mut first = cfg.clone();
    first.limits.max_urls = cut.unwrap_or(0);
    let request = CrawlRequest {
        config: first,
        source: CrawlSource::Spider {
            start_url: start_url(),
        },
        file: path.clone(),
        project: "seiten".to_string(),
        name: "seiten".to_string(),
    };
    run_to_end(start_crawl(fetcher.clone(), request, deps()).await.unwrap()).await;
    if cut.is_some() {
        let next =
            os_engine::resume_crawl(fetcher.clone(), path.clone(), Some(cfg.clone()), deps());
        run_to_end(next.await.unwrap()).await;
    }
    let host = url("");
    let got = fetcher.page_requests().into_iter();
    let got = got
        .map(|r| r.url.strip_prefix(&host).unwrap_or(&r.url).to_string())
        .collect();
    (dir, open_ro(&path), got)
}

// spec: CRAWL-152, CRAWL-154, CRAWL-004
#[tokio::test]
async fn an_address_takes_one_slot_with_all_its_fragments() {
    let start = [
        "/l/1#x", "/l/1", "/l/1#y", "/l/2#x", "/l/3#x", "/l/3#y", "/l/3", "/weiter",
    ];
    let pages = [
        ("/", anchors(&start)),
        (
            "/weiter",
            anchors(&["/l/1#z", "/l/2", "/l/3#z", "/l/4#x", "/l/4"]),
        ),
        ("/l/1", String::new()),
        ("/l/2", String::new()),
    ];
    for rendering in [false, true] {
        let mut cfg = capped(2);
        cfg.advanced.crawl_fragments = true;
        if rendering {
            cfg.rendering.mode = os_model::RenderingMode::JavaScript;
            cfg.rendering.screenshots.enabled = false;
        }
        for cut in [None, Some(2)] {
            let (_dir, file, got) = crawl_pages(&pages, &cfg, cut).await;
            let addresses: BTreeSet<&str> = got
                .iter()
                .filter(|p| p.starts_with("/l/"))
                .map(|p| p.split('#').next().unwrap())
                .collect();
            assert_eq!(addresses, BTreeSet::from(["/l/1", "/l/2"]));
            let e = evidence(&file);
            assert_eq!(
                (e.len(), e[0].2, e[0].3),
                (1, 2, 2),
                "{rendering} {cut:?} {e:?}"
            );
            assert_eq!(
                manifest(&file, "discarded_pattern_cap").as_deref(),
                Some("2"),
                "{rendering} {cut:?}"
            );
        }
    }
}

// spec: CRAWL-152, CRAWL-126
#[tokio::test]
async fn a_lower_cap_keeps_waiting_urls_and_rejects_new_ones() {
    // Nach 30 Listenseiten warten 31 bis 35.
    let mut cfg = capped(50);
    cfg.limits.max_urls = 21 + 30;
    let fx = in_two_runs(cfg, |_| {}, |c| c.limits.max_urls_per_pattern = 20).await;
    assert_eq!(fetched(&fx.site, "/liste/").len(), 35);
    let e = evidence(&fx.file);
    assert_eq!((e.len(), e[0].2, e[0].3), (1, 35, 5));
    assert_eq!(e[0].5, list_urls(36..=40));
}

// spec: CRAWL-152, CRAWL-126
#[tokio::test]
async fn new_rules_recount_what_is_already_admitted() {
    let rule = r"https?://site\.test/liste/.*";
    let mut cfg = capped(50);
    cfg.limits.max_urls = 21 + 30;
    let fx = in_two_runs(
        cfg,
        |_| {},
        |c| {
            c.limits.pattern_rules = vec![rule.to_string()];
            c.limits.max_urls_per_pattern = 40;
        },
    )
    .await;
    assert_eq!(fetched(&fx.site, "/liste/").len(), 40);
    let e = evidence(&fx.file);
    assert_eq!((e.len(), e[0].1.as_str(), e[0].2), (1, rule, 40));
}

// spec: CRAWL-152
#[tokio::test]
async fn rules_ignore_the_partial_match_of_the_scope() {
    let mut cfg = capped(1);
    cfg.scope.regex_partial_match = true;
    cfg.limits.pattern_rules = vec!["/filter/".to_string()];
    let fx = crawl("filter", cfg).await;
    assert_eq!(fetched(&fx.site, "/filter/").len(), 120);
    assert!(evidence(&fx.file).is_empty());
}

// spec: CRAWL-152
#[tokio::test]
async fn a_resource_takes_its_slot_when_it_is_queued_as_a_page() {
    let body = format!(
        "<img src=\"/m/1\" alt=\"\">{}",
        anchors(&["/m/1", "/m/2", "/m/3", "/weiter"])
    );
    let pages = [("/", body), ("/weiter", anchors(&["/m/4"]))];
    for cut in [None, Some(2)] {
        // Bilder werden nicht abgerufen: Erst der Link reiht `/m/1` ein und belegt den Platz.
        let mut cfg = capped(2);
        cfg.spider.images.crawl = false;
        let (_dir, file, got) = crawl_pages(&pages, &cfg, cut).await;
        assert_eq!(got.iter().filter(|p| p.starts_with("/m/")).count(), 2);
        let e = evidence(&file);
        assert_eq!((e[0].2, e[0].3), (2, 2), "{cut:?}");
        // Als Bild schon eingereiht: Der Link reiht nichts mehr ein und belegt keinen Platz.
        let (_dir, file, got) = crawl_pages(&pages, &capped(2), cut).await;
        assert_eq!(got.iter().filter(|p| p.starts_with("/m/")).count(), 3);
        let e = evidence(&file);
        assert_eq!((e[0].2, e[0].3), (2, 1), "{cut:?}");
    }
}

// spec: CRAWL-152
#[tokio::test]
async fn the_evidence_names_the_first_counter_of_the_url() {
    let pages = [
        (
            "/",
            anchors(&["/k?x=1&month=1&day=1", "/k?x=1&month=2&day=1", "/weiter"]),
        ),
        ("/weiter", anchors(&["/k?day=2&month=1&x=1"])),
    ];
    for cut in [None, Some(2)] {
        let (_dir, file, _) = crawl_pages(&pages, &capped(1), cut).await;
        let e = evidence(&file);
        assert_eq!((e.len(), e[0].1.as_str()), (1, "site.test/k?day&month&x"));
        assert_eq!(
            (e[0].3, e[0].4.as_str()),
            (2, r#"{"counter_name":"month"}"#)
        );
    }
}

fn numbered(prefix: &str, range: std::ops::RangeInclusive<u32>) -> String {
    let links: Vec<String> = range.map(|n| format!("{prefix}{n}")).collect();
    anchors(&links.iter().map(String::as_str).collect::<Vec<_>>())
}

fn robots(rules: &str) -> String {
    format!("User-agent: *\n{rules}\n")
}

fn numbers(file: &CrawlFile) -> [i64; 4] {
    let blocked = "SELECT COUNT(*) FROM urls WHERE status = 'Blocked by Robots.txt'";
    let of = |key: &str| manifest(file, key).unwrap().parse().unwrap();
    [
        scalar(file, blocked),
        of("blocked_robots"),
        of("discarded_pattern_cap"),
        of("restricted"),
    ]
}

// spec: CRAWL-152, CRAWL-154, CRAWL-098
#[tokio::test]
async fn urls_blocked_by_a_known_robots_txt_take_no_slot() {
    let pages = [
        ("/robots.txt", robots("Disallow: /suche")),
        (
            "/",
            format!(
                "{}{}",
                numbered("/suche?q=", 1..=250),
                anchors(&["/weiter"])
            ),
        ),
        ("/weiter", numbered("/suche?q=", 251..=500)),
    ];
    for guard in [false, true] {
        for cut in [None, Some(1)] {
            let mut cfg = capped(50);
            cfg.trap_guard.enabled = guard;
            let (_dir, file, got) = crawl_pages(&pages, &cfg, cut).await;
            assert_eq!(numbers(&file), [500, 500, 0, 0], "{guard} {cut:?}");
            assert_eq!(got, ["/", "/weiter"]);
            assert!(evidence(&file).is_empty());
        }
    }
}

// spec: CRAWL-152, CRAWL-153
#[tokio::test]
async fn blocked_urls_leave_the_slots_to_the_others() {
    let pages = [
        (
            "/robots.txt",
            robots("Disallow: /p/1\nDisallow: /p/2\nDisallow: /x"),
        ),
        (
            "/",
            format!(
                "{}{}",
                numbered("/p/", 1..=6),
                anchors(&["/x/x/x", "/weiter"])
            ),
        ),
        ("/weiter", anchors(&["/p/7", "/p/20", "/x/x/x/x"])),
    ];
    for cut in [None, Some(2)] {
        let mut cfg = capped(3);
        cfg.trap_guard.enabled = true;
        cfg.trap_guard.evidence_pages = 0;
        let (_dir, file, got) = crawl_pages(&pages, &cfg, cut).await;
        let got: BTreeSet<&str> = got.iter().map(String::as_str).collect();
        assert_eq!(
            got,
            BTreeSet::from(["/", "/p/3", "/p/4", "/p/5", "/weiter"])
        );
        let e = evidence(&file);
        assert_eq!((e.len(), e[0].2, e[0].3), (1, 3, 2), "{cut:?} {e:?}");
        assert_eq!(numbers(&file)[..3], [5, 5, 2]);
    }
}

// spec: CRAWL-152, CRAWL-126
#[tokio::test]
async fn an_unknown_robots_txt_takes_slots_unless_the_user_gave_one() {
    let other = "http://a.site.test";
    let links = numbered(&format!("{other}/suche?q="), 1..=60);
    let far = format!("{other}/robots.txt");
    let rules = robots("Disallow: /suche");
    let pages = [("/", links), (far.as_str(), rules.clone())];
    let mut cfg = capped(50);
    cfg.scope.all_subdomains = true;
    let (_dir, file, _) = crawl_pages(&pages, &cfg, None).await;
    assert_eq!(numbers(&file), [50, 50, 10, 1]);

    cfg.robots.custom_files = [("a.site.test".to_string(), rules.clone())].into();
    let (_dir, file, _) = crawl_pages(&pages, &cfg, None).await;
    assert_eq!(numbers(&file), [60, 60, 0, 0]);
    cfg.robots.custom_files.clear();

    // Nach dem Fortsetzen ist die gespeicherte Datei bekannt, bevor der Host wieder an der Reihe ist.
    let seite = format!("{other}/seite");
    let pages = [
        ("/robots.txt", rules),
        ("/", anchors(&[seite.as_str()])),
        (seite.as_str(), numbered(&url("/suche?q="), 1..=60)),
    ];
    for cut in [None, Some(1)] {
        let (_dir, file, _) = crawl_pages(&pages, &cfg, cut).await;
        assert_eq!(numbers(&file), [60, 60, 0, 0], "{cut:?}");
    }
}

// spec: CRAWL-152, CRAWL-099
#[tokio::test]
async fn ignored_robots_rules_do_not_free_slots() {
    let pages = [
        ("/robots.txt", robots("Disallow: /suche")),
        ("/", numbered("/suche?q=", 1..=60)),
    ];
    for mode in [
        os_model::RobotsMode::Ignore,
        os_model::RobotsMode::IgnoreButReport,
    ] {
        let mut cfg = capped(50);
        cfg.robots.mode = mode;
        let (_dir, file, got) = crawl_pages(&pages, &cfg, None).await;
        assert_eq!(got.len(), 1 + 50);
        assert_eq!(numbers(&file), [0, 0, 10, 1], "{mode:?}");
    }
}

// spec: CRAWL-157, CRAWL-098
#[tokio::test]
async fn resources_blocked_by_a_known_robots_txt_take_no_place_of_their_limit() {
    let images = |range: std::ops::RangeInclusive<u32>, path: &str| -> String {
        let tags = range.map(|n| format!("<img src=\"{path}{n}.png\" alt=\"\">"));
        tags.collect()
    };
    let pages = [
        ("/robots.txt", robots("Disallow: /geheim/")),
        (
            "/",
            images(1..=10, "/geheim/") + &images(1..=3, "/bild/") + &anchors(&["/weiter"]),
        ),
        (
            "/weiter",
            images(11..=20, "/geheim/") + &images(4..=8, "/bild/"),
        ),
    ];
    for cut in [None, Some(2)] {
        let mut cfg = capped(0);
        cfg.limits.max_image_urls = 5;
        let (_dir, file, got) = crawl_pages(&pages, &cfg, cut).await;
        let fetched = got.iter().filter(|p| p.starts_with("/bild/")).count();
        assert_eq!(fetched, 5, "{cut:?}");
        assert!(!got.iter().any(|p| p.starts_with("/geheim/")));
        assert_eq!(numbers(&file)[..2], [20, 20]);
        assert_eq!(manifest(&file, "skipped_images").as_deref(), Some("3"));
    }
}

/// Durchsatz ganzer Crawls mit vielen Mustern `/<slug>/<n>`, mit und ohne Musterdeckel.
// spec: CRAWL-152, CRAWL-124
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Benchmark: 20 000 Seiten in 20 000 Mustern, je dreimal mit und ohne Musterdeckel"]
async fn crawl_throughput_with_many_patterns() {
    const OVERVIEWS: usize = 200;
    const PER_OVERVIEW: usize = 100;
    let mut site = SimSite::new();
    let overviews: String = (0..OVERVIEWS)
        .map(|o| format!("<a href=\"/uebersicht-{o}\">o</a>"))
        .collect();
    site = site.page("https://site.test/", &overviews);
    for o in 0..OVERVIEWS {
        let mut links = String::new();
        for p in 0..PER_OVERVIEW {
            let path = format!("/artikel-{}/{p}", o * PER_OVERVIEW + p);
            links.push_str(&format!("<a href=\"{path}\">p</a>"));
            site = site.page(&format!("https://site.test{path}"), "<h1>Artikel</h1>");
        }
        site = site.page(&format!("https://site.test/uebersicht-{o}"), &links);
    }
    for round in 1..=3 {
        for cap in [0, 50] {
            let dir = tempfile::tempdir().unwrap();
            let mut cfg = capped(cap);
            cfg.speed.threads = 8;
            let request = CrawlRequest {
                config: cfg,
                source: CrawlSource::Spider {
                    start_url: "https://site.test/".to_string(),
                },
                file: crawl_file_in(&dir, "bench.ospider"),
                project: "bench".to_string(),
                name: "bench".to_string(),
            };
            let fetcher: Arc<SimFetcher> = SimFetcher::new(site.clone());
            let started = Instant::now();
            let done = run_to_end(start_crawl(fetcher, request, test_deps()).await.unwrap()).await;
            let seconds = started.elapsed().as_secs_f64();
            println!(
                "Runde {round}, Deckel {cap:>2}: {} Seiten in {seconds:.2} s = {:.0} Seiten/s",
                done.crawled,
                done.crawled as f64 / seconds
            );
        }
    }
}
