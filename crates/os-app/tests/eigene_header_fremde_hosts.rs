//! CRAWL-115: Abrufe der App außerhalb des Crawls (llms.txt, robots.txt laden, Live-Bild) senden eigene Header und
//! `Accept-Language` nur an die Hosts des Crawls.

// Test support reads the crawl file directly to find the row of an image.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{assets, App, AppConfig, CallCtx, WindowId};
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::{FetchConfig, HttpFetcher, MemorySecretStore};
use os_model::{CrawlConfig, CrawlState, HeaderEntry};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use serde_json::{json, Value};

const ROUTES: &str = r##"
[[route]]
path = "/llms.txt"
host = "site.test"
status = 302
location = "http://extern.test/llms-ziel.txt"

[[route]]
path = "/llms-ziel.txt"
content_type = "text/plain"
body = "# Extern\n"

[[route]]
path = "/robots.txt"
body = "User-agent: *\nDisallow: /geheim\n"

[[route]]
path = "/bild.png"
png_size = 200
"##;

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

struct Fixture {
    site: TestSite,
    app: App,
    key: CrawlKey,
    path: PathBuf,
    _dir: tempfile::TempDir,
}

async fn crawl(site: &TestSite, file: &Path) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    cfg.http.accept_language = Some("de-DE".into());
    cfg.http.headers = vec![HeaderEntry {
        name: "X-Fixture".into(),
        value: "intern".into(),
        host: None,
    }];
    let deps = os_engine::testing::test_deps();
    let fetch = FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    start_crawl(
        Arc::new(HttpFetcher::new(fetch).unwrap()),
        CrawlRequest {
            config: cfg.clone(),
            source: CrawlSource::Spider {
                start_url: "http://site.test/".into(),
            },
            file: file.to_path_buf(),
            project: "test".into(),
            name: "test".into(),
        },
        deps,
    )
    .await
    .unwrap()
    .wait()
    .await
    .unwrap();
    cfg
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("site");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(
        files.join("index.html"),
        "<title>Start</title><img src=\"/bild.png\"><img src=\"http://extern.test/bild.png\">",
    )
    .unwrap();
    std::fs::write(files.join("scenario.toml"), ROUTES).unwrap();
    let site = TestSite::start_dir(&files, 0).await.unwrap();
    let path = dir.path().join("crawl.ospider");
    let cfg = crawl(&site, &path).await;

    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut settings = os_model::settings::AppSettings::load(&home).unwrap_or_default();
    settings.ai_app.preview_enabled = true;
    settings.save(&home).unwrap();
    let app =
        App::new(AppConfig::new(&home).with_secrets(Arc::new(MemorySecretStore::new()))).unwrap();
    let key = CrawlKey("eigene-header".into());
    app.register_crawl(key.clone(), path.clone());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key: key.clone(),
            path: path.clone(),
            config: Arc::new(cfg),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
    Fixture {
        site,
        app,
        key,
        path,
        _dir: dir,
    }
}

/// Die eine Anfrage an `host` und `path` seit der Anfrage Nummer `from`: trägt sie die eigenen Header?
fn sent(site: &TestSite, from: usize, host: &str, path: &str) -> bool {
    let requests = site.requests();
    let found: Vec<_> = requests[from..]
        .iter()
        .filter(|r| r.host == host && r.path() == path)
        .collect();
    assert_eq!(found.len(), 1, "{host}{path}");
    match (
        found[0].header("x-fixture"),
        found[0].header("accept-language"),
    ) {
        (Some("intern"), Some("de-DE")) => true,
        (None, None) => false,
        other => panic!("{host}{path}: {other:?}"),
    }
}

// spec: CRAWL-115
// spec: AI-123
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirected_llms_file_on_a_foreign_host_gets_no_own_headers() {
    let fx = fixture().await;
    let from = fx.site.requests().len();
    let handle = fx
        .app
        .dispatch(ctx(), "ai.searchRun", json!({"tasks": ["llms"]}))
        .await
        .unwrap();
    let id = handle["opId"].as_str().unwrap().to_string();
    fx.app.ops().wait(&id).await.unwrap();
    assert!(sent(&fx.site, from, "site.test", "/llms.txt"));
    assert!(!sent(&fx.site, from, "extern.test", "/llms-ziel.txt"));
}

// spec: CRAWL-115
// spec: CRAWL-102
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_loaded_robots_file_of_a_foreign_host_gets_no_own_headers() {
    let fx = fixture().await;
    for (host, own) in [("site.test", true), ("extern.test", false)] {
        let from = fx.site.requests().len();
        let text = fx
            .app
            .dispatch(
                ctx(),
                "config.loadRobots",
                json!({"host": format!("http://{host}/")}),
            )
            .await
            .unwrap();
        assert!(matches!(&text, Value::String(t) if t.contains("/geheim")));
        assert_eq!(sent(&fx.site, from, host, "/robots.txt"), own, "{host}");
    }
}

// spec: CRAWL-115
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_image_of_a_foreign_host_gets_no_own_headers() {
    let fx = fixture().await;
    for (host, own) in [("site.test", true), ("extern.test", false)] {
        let id: i64 = CrawlFile::open(&fx.path, OpenMode::ReadOnly)
            .unwrap()
            .conn()
            .query_row(
                "SELECT id FROM urls WHERE url = ?1 AND content_class = 'Images'",
                [format!("http://{host}/bild.png")],
                |r| r.get(0),
            )
            .unwrap();
        let from = fx.site.requests().len();
        let token = assets::confirm_live(&fx.app, fx.path.clone(), id);
        let uri = format!("{}/{token}", assets::uri("img", &fx.key, id));
        assert_eq!(assets::resolve(&fx.app, &uri).await.status, 200, "{host}");
        assert_eq!(sent(&fx.site, from, host, "/bild.png"), own, "{host}");
    }
}
