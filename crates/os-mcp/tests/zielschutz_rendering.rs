//! S1c (OUT-275, AGENT-020): MCP-Crawls rendern über die Rendering-Sitzung der Engine. Der geschützte Abruf des
//! MCP-Servers (`os_mcp::target::ProtectedFetcher`) teilt seinen Schutz mit der Sitzung; der Browser läuft hinter dem
//! Gateway dieses Schutzes, ohne dass der Dienst einen eigenen Renderer einhängt. Fixture `s1c-rendering` auf
//! Loopback (`*.test=127.0.0.1`), kein Test verbindet nach außen.

use std::sync::Arc;

use os_engine::testing::test_deps;
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::{Fetch, FetchConfig};
use os_mcp::permissions::DomainPolicy;
use os_mcp::target::ProtectedFetcher;
use os_model::{CrawlConfig, ProxyMode, RenderingMode};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;

static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Testsite mit Request-Log (Zähler je Host und Pfad).
async fn logged(dir: std::path::PathBuf) -> TestSite {
    TestSite::start_dir_with(
        dir,
        os_testsite::SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

fn rows(file: &CrawlFile, sql: &str) -> Vec<String> {
    let mut stmt = file.conn().prepare(sql).unwrap();
    let mut out = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap();
    out.sort();
    out
}

// spec: OUT-275
// spec: AGENT-020
// Ein MCP-Crawl mit Domainliste (`eigen.test`, `gelistet.test`) und erlaubten privaten Zielen rendert Seiten, die
// Skript, Bild und `fetch` von einem nicht gelisteten Hostnamen (`fremd.test`) und einer Adresse (`127.0.0.1`) laden:
// Der Browser erreicht diese Ziele nicht (0 Requests), die Ablehnungen stehen mit dem Grund `private_target` in den
// blockierten Ressourcen. Ressourcen des gelisteten Hosts lädt der Browser.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_mcp_crawl_renders_behind_the_domain_list() {
    let _chromium = CHROMIUM.lock().await;
    let site = logged(os_testsite::fixtures_root().join("s1c-rendering")).await;
    let (port, port2) = (site.port(), site.port2());
    let mut cfg = CrawlConfig::default();
    cfg.network.resolve = vec!["*.test=127.0.0.1".into()];
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 1.5;
    cfg.rendering.screenshots.enabled = false;
    cfg.speed.threads = 1;
    let deps = test_deps();
    let mut fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    fetch_cfg.network.proxy.mode = ProxyMode::None;
    let policy = DomainPolicy::new(&["eigen.test".into(), "gelistet.test".into()], true);
    let fetcher = Arc::new(ProtectedFetcher::new(fetch_cfg, policy, true).unwrap());
    assert!(fetcher.target_guard().is_some());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: format!("http://eigen.test:{port}/"),
        },
        file: path.clone(),
        project: String::new(),
        name: "s1c mcp".into(),
    };
    start_crawl(fetcher, request, deps)
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();

    let refused: Vec<_> = site
        .requests()
        .into_iter()
        .filter(|r| {
            r.path_and_query.starts_with("/fremd/") || r.path_and_query.starts_with("/zweiter/")
        })
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
    assert!(
        site.count("gelistet.test", "/gelistet/daten.json") >= 1,
        "{:#?}",
        site.requests()
    );

    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(
        rows(
            &file,
            "SELECT u.url || ' ' || r.status FROM render_pages r JOIN urls u ON u.id = r.url_id \
             WHERE u.url LIKE '%/privat-%' OR u.url LIKE '%/gelistet'"
        ),
        [
            format!("http://eigen.test:{port}/gelistet ok"),
            format!("http://eigen.test:{port}/privat-ip ok"),
            format!("http://eigen.test:{port}/privat-name ok"),
        ]
    );
    let mut expected = Vec::new();
    for (host, dir) in [
        (format!("127.0.0.1:{port2}"), "zweiter"),
        (format!("fremd.test:{port2}"), "fremd"),
    ] {
        for f in ["bild.png", "daten.json", "skript.js"] {
            expected.push(format!("http://{host}/{dir}/{f} private_target"));
        }
    }
    expected.sort();
    assert_eq!(
        rows(&file, "SELECT url || ' ' || reason FROM render_blocked"),
        expected
    );
}
