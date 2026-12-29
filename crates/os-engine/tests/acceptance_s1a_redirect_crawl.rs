// acceptance: independent
//! Unabhängiger Abnahmetest S1a (OUT-275, AGENT-020): Weiterleitung einer erlaubten Fixture-URL auf
//! `http://169.254.169.254/latest/` in einem Crawl über die Engine mit dem geschützten Abruf.
//!
//! Erwartung aus OUT-275 (Kriterium „Weiterleitung einer erlaubten Fixture-URL auf
//! http://169.254.169.254/latest/ → Ziel „Blocked (private target)“, kein Request“, Abschnitt „Ausgabe“:
//! Statuscode 0, Status „Blocked (private target)“, keine Verbindung) und AGENT-020 (gleiches Kriterium).
//! Die Fixture-Adresse (Loopback) gilt über die Testschnittstelle als öffentlich; der Start-Host wird nur
//! über die Testschnittstelle aufgelöst.

use std::sync::Arc;

use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, ProxyMode};

fn scenario() -> &'static str {
    r#"
[[route]]
path = "/robots.txt"
content_type = "text/plain"
body = "User-agent: *\nAllow: /\n"

[[route]]
path = "/"
content_type = "text/html; charset=utf-8"
body = '<!doctype html><html><head><title>S1a Start</title></head><body><a href="/weiter">weiter</a></body></html>'

[[route]]
path = "/weiter"
status = 302
location = "http://169.254.169.254/latest/"
"#
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn redirect_to_metadata_address_ends_blocked_without_connection() {
    let dir = tempfile::tempdir().unwrap();
    let site_dir = dir.path().join("acc-s1a-site");
    std::fs::create_dir(&site_dir).unwrap();
    std::fs::write(site_dir.join("scenario.toml"), scenario()).unwrap();
    let site = os_testsite::TestSite::start_dir(&site_dir, 0)
        .await
        .unwrap();
    let fixture_ip = site.addr().ip();

    let cfg = CrawlConfig::default();
    let deps = os_engine::testing::test_deps();
    let mut fetch_cfg = FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone())
        .expect("Abrufkonfiguration");
    fetch_cfg.network.proxy.mode = ProxyMode::None;

    let net = TestNetwork::new();
    net.treat_as_public(fixture_ip);
    net.answer("start.s1a.test", [fixture_ip]);
    let fetcher = Arc::new(
        ProtectedFetcher::with_test_network(
            HttpFetcher::new(fetch_cfg).unwrap(),
            GuardRule::new(PrivateTargets::Block),
            net.clone(),
        )
        .unwrap(),
    );

    let file = dir.path().join("crawl.ospider");
    let start_url = format!("http://start.s1a.test:{}/", site.port());
    let req = os_engine::CrawlRequest {
        config: cfg,
        source: os_engine::CrawlSource::Spider {
            start_url: start_url.clone(),
        },
        file: file.clone(),
        project: String::new(),
        name: "acc s1a redirect".into(),
    };
    os_engine::start_crawl(fetcher, req, deps)
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();

    let crawl = os_store::CrawlFile::open(&file, os_store::OpenMode::ReadOnly).unwrap();
    let row = |url: &str| -> Option<(i64, Option<String>, Option<String>)> {
        crawl
            .conn()
            .query_row(
                "SELECT status_code, status, no_response_reason FROM urls WHERE url = ?1",
                [url],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok()
    };

    // Vorbedingung: Die erlaubte Fixture-Seite und die Weiterleitung wurden abgerufen.
    let start = row(&start_url);
    assert_eq!(
        start.as_ref().map(|r| r.0),
        Some(200),
        "Startseite: {start:?}"
    );
    let redirect_url = format!("http://start.s1a.test:{}/weiter", site.port());
    let redirect = row(&redirect_url);
    assert_eq!(
        redirect.as_ref().map(|r| r.0),
        Some(302),
        "Weiterleitung: {redirect:?}"
    );

    // Ziel der Weiterleitung: Statuscode 0, Status „Blocked (private target)“.
    let target = row("http://169.254.169.254/latest/");
    assert_eq!(
        target,
        Some((
            0,
            Some("Blocked (private target)".to_string()),
            Some("blocked_private_target".to_string())
        )),
        "Weiterleitungsziel"
    );

    // Kein Verbindungsversuch zum Ziel: Jeder Verbindungsversuch des Schutzes kam am Fixture-Server an.
    assert!(
        net.connection_attempts() >= 1,
        "kein Verbindungsversuch gezählt"
    );
    assert_eq!(
        net.connection_attempts(),
        site.connections(),
        "Verbindungsversuche des Schutzes und Verbindungen am Fixture-Server weichen ab"
    );
    assert!(
        site.requests().iter().all(|r| r.host == "start.s1a.test"),
        "Request mit fremdem Host am Fixture-Server"
    );
}
