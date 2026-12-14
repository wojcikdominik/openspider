//! Paket F1: strengere Adressprüfung des Zielschutzes für MCP-Crawls (AGENT-020, Menge nach OUT-275).
//! Ein Crawl über den geschützten Abrufpfad auf IPv6-Schreibweisen, die die Loopback-Adresse des
//! Fixture-Servers einbetten, endet als „Blocked (private target)“; der Fixture-Server zählt 0 Requests.

use std::path::Path;
use std::sync::Arc;

use os_fetch::secrets::MemorySecretStore;
use os_fetch::FetchConfig;
use os_mcp::permissions::DomainPolicy;
use os_mcp::target::ProtectedFetcher;
use os_model::{CrawlConfig, SystemClock};

fn fixture_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("agent-m2-crawl")
}

fn protected(cfg: &CrawlConfig) -> ProtectedFetcher {
    let config =
        FetchConfig::from_crawl_config(cfg, &MemorySecretStore::new(), Arc::new(SystemClock))
            .unwrap();
    ProtectedFetcher::new(config, DomainPolicy::new(&[], false), false).unwrap()
}

/// Crawlt `start_url` über den geschützten Pfad und liefert (Grund, Status) aller URL-Zeilen.
async fn crawl_rows(cfg: CrawlConfig, start_url: String) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let fetcher = Arc::new(protected(&cfg));
    let file = dir.path().join("crawl.ospider");
    let req = os_engine::CrawlRequest {
        config: cfg,
        source: os_engine::CrawlSource::Spider { start_url },
        file: file.clone(),
        project: String::new(),
        name: "f1 address forms".into(),
    };
    os_engine::start_crawl(fetcher, req, os_engine::testing::test_deps())
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();
    let crawl = os_store::CrawlFile::open(&file, os_store::OpenMode::ReadOnly).unwrap();
    let mut stmt = crawl
        .conn()
        .prepare("SELECT COALESCE(no_response_reason, ''), COALESCE(status, '') FROM urls")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<(String, String)>, _>>()
        .unwrap();
    rows
}

fn assert_all_blocked(rows: &[(String, String)], what: &str) {
    assert!(!rows.is_empty(), "{what}: keine URL-Zeile");
    for (reason, status) in rows {
        assert_eq!(reason, "blocked_private_target", "{what}");
        assert_eq!(status, "Blocked (private target)", "{what}");
    }
}

// spec: AGENT-020
// spec: OUT-275
#[tokio::test]
async fn embedded_loopback_in_ipv6_start_url_is_blocked_without_request() {
    let site = os_testsite::TestSite::start_dir(fixture_dir(), 0)
        .await
        .unwrap();
    let port = site.addr().port();
    for start_url in [
        // IPv4-kompatibel (::/96) mit 127.0.0.1
        format!("http://[::127.0.0.1]:{port}/"),
        // NAT64 (64:ff9b::/96) mit 127.0.0.1
        format!("http://[64:ff9b::7f00:1]:{port}/"),
        // 6to4 (2002::/16) mit 127.0.0.1
        format!("http://[2002:7f00:1::]:{port}/"),
    ] {
        let rows = crawl_rows(CrawlConfig::default(), start_url.clone()).await;
        assert_all_blocked(&rows, &start_url);
    }
    assert!(
        site.requests().is_empty(),
        "Fixture-Server muss 0 Requests zählen"
    );
}

// spec: AGENT-020
// spec: OUT-275
#[tokio::test]
async fn name_resolving_to_nat64_form_of_the_fixture_is_blocked_without_request() {
    let site = os_testsite::TestSite::start_dir(fixture_dir(), 0)
        .await
        .unwrap();
    let port = site.addr().port();
    let mut cfg = CrawlConfig::default();
    // Die Namensauflösung liefert eine NAT64-Adresse, die die Loopback-Adresse des Fixture-Servers trägt.
    cfg.network.resolve = vec![format!("nat64.test=[64:ff9b::7f00:1]:{port}")];
    let rows = crawl_rows(cfg, format!("http://nat64.test:{port}/")).await;
    assert_all_blocked(&rows, "nat64.test");
    assert!(
        site.requests().is_empty(),
        "Fixture-Server muss 0 Requests zählen"
    );
}
