//! CRAWL-115: `Fetch::fetch_foreign` und die robots.txt-Prüfung senden an fremde Hosts keine eigenen Header.
//! Der Aufrufer entscheidet, welcher Host fremd ist; Zweck und `Accept` bleiben dabei gleich.
#[path = "http_support.rs"]
mod support;

use std::sync::Arc;

use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::robots::{RobotsDecision, RobotsGate, RobotsGateConfig};
use os_fetch::{Fetch, FetchConfig, FetchPurpose, HttpFetcher};
use os_model::{CrawlConfig, HeaderEntry, ProxyMode, SystemClock};
use os_testsite::{RequestRecord, TestSite};
use support::*;
use url::Url;

fn with_headers(site: &TestSite) -> FetchConfig {
    let mut cfg = config(Arc::new(SystemClock));
    cfg.network.proxy.mode = ProxyMode::None;
    cfg.resolve = vec![format!("*.test={}", site.addr())];
    cfg.http.accept_language = Some("de-DE".into());
    cfg.http.headers = vec![HeaderEntry {
        name: "X-Fixture".into(),
        value: "intern".into(),
        host: None,
    }];
    cfg
}

fn url(site: &TestSite, host: &str, path: &str) -> Url {
    Url::parse(&format!("http://{host}:{}{path}", site.port())).unwrap()
}

/// (`X-Fixture`, `Accept-Language`) der Anfrage.
fn own(r: &RequestRecord) -> (Option<&str>, Option<&str>) {
    (r.header("x-fixture"), r.header("accept-language"))
}

const SENT: (Option<&str>, Option<&str>) = (Some("intern"), Some("de-DE"));
const NOT_SENT: (Option<&str>, Option<&str>) = (None, None);

async fn both_ways(fetcher: &dyn Fetch, site: &TestSite) {
    for purpose in [
        FetchPurpose::Page,
        FetchPurpose::Resource,
        FetchPurpose::RobotsTxt,
        FetchPurpose::Sitemap,
    ] {
        let mut seen = Vec::new();
        for foreign in [false, true] {
            let mut req = page_request(url(site, "extern.test", "/echo"));
            req.purpose = purpose;
            let response = expect_response(fetcher.fetch_scoped(req, foreign).await);
            assert_eq!(response.status, 200);
            seen.push(site.requests().pop().unwrap());
        }
        assert_eq!(own(&seen[0]), SENT, "{purpose:?}");
        assert_eq!(own(&seen[1]), NOT_SENT, "{purpose:?}");
        for same in ["accept", "user-agent"] {
            assert!(seen[0].header(same).is_some(), "{purpose:?} {same}");
            assert_eq!(
                seen[0].header(same),
                seen[1].header(same),
                "{purpose:?} {same}"
            );
        }
    }
}

// spec: CRAWL-115
#[tokio::test]
async fn a_foreign_fetch_sends_no_own_headers_and_keeps_its_purpose() {
    let site = TestSite::start("crawl-m2-http").await.unwrap();
    let fetcher = HttpFetcher::new(with_headers(&site)).unwrap();
    both_ways(&fetcher, &site).await;
}

// spec: CRAWL-115
#[tokio::test]
async fn the_protected_fetcher_passes_the_decision_on() {
    let site = TestSite::start("crawl-m2-http").await.unwrap();
    // Ohne Adressprüfung und mit geprüften, festgelegten Adressen: zwei verschiedene Wege im Schutz.
    let open = ProtectedFetcher::from_fetcher(
        HttpFetcher::new(with_headers(&site)).unwrap(),
        GuardRule::new(PrivateTargets::Allow),
    )
    .unwrap();
    both_ways(&open, &site).await;

    let network = TestNetwork::new();
    network.answer("extern.test", [site.addr().ip()]);
    network.treat_as_public(site.addr().ip());
    let mut cfg = with_headers(&site);
    cfg.resolve.clear();
    let blocking = ProtectedFetcher::with_test_network(
        HttpFetcher::new(cfg).unwrap(),
        GuardRule::new(PrivateTargets::Block),
        network,
    )
    .unwrap();
    both_ways(&blocking, &site).await;
}

// spec: CRAWL-115
#[tokio::test]
async fn robots_files_are_decided_per_redirect_hop() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        r#"
[[route]]
path = "/robots.txt"
host = "site.test"
status = 302
location = "http://extern.test/ziel.txt"

[[route]]
path = "/ziel.txt"
body = "User-agent: *\nDisallow: /geheim/\n"

[[route]]
path = "/robots.txt"
host = "zurueck.test"
status = 302
location = "http://site.test/eigene.txt"

[[route]]
path = "/eigene.txt"
body = "User-agent: *\nDisallow: /geheim/\n"
"#,
    )
    .unwrap();
    let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
    let fetcher = HttpFetcher::new(with_headers(&site)).unwrap();
    let gate = RobotsGate::new(RobotsGateConfig::from_crawl_config(&CrawlConfig::default()));
    let foreign = |url: &Url| url.host_str() != Some("site.test");
    for host in ["site.test", "zurueck.test"] {
        let target = Url::parse(&format!("http://{host}/geheim/a")).unwrap();
        let check = gate.check_scoped(&fetcher, &target, &foreign).await;
        assert!(
            matches!(
                check.decision,
                RobotsDecision::Blocked {
                    unreachable: false,
                    ..
                }
            ),
            "{host}: die Datei wird gelesen"
        );
    }
    let requests = site.requests();
    let sent: Vec<_> = requests
        .iter()
        .map(|r| (r.host.as_str(), r.path(), own(r)))
        .collect();
    assert_eq!(
        sent,
        [
            ("site.test", "/robots.txt", SENT),
            ("extern.test", "/ziel.txt", NOT_SENT),
            ("zurueck.test", "/robots.txt", NOT_SENT),
            ("site.test", "/eigene.txt", SENT),
        ]
    );
}
