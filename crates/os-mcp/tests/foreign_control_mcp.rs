//! `pause_crawl` und `resume_crawl` über den Steuerkanal (OUT-286, Entscheidung 09.11.2026): fremde Crawls steuern und
//! als STDIO-Server selbst steuerbar sein.
#[path = "../../../tests/hilfen/fremder_besitzer.rs"]
mod besitzer;
#[path = "tools_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use besitzer::Owner;
use os_mcp::settings::{self, McpSettings};
use os_mcp::tools::crawl::CrawlTool;
use os_mcp::{Tool, ToolContext};
use os_model::{Clock, CrawlConfig, CrawlMode, CrawlState, IdSource, RandomIds, SystemClock};
use os_store::control::{self, Request};
use os_store::{registry, CrawlFile, CrawlInit, OpenMode, StorageProfile};
use rmcp::model::CallToolRequestParams;
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::ServiceExt;
use serde_json::{json, Value};
use support::Reply;

type Client = rmcp::service::RunningService<rmcp::RoleClient, ()>;

fn meta(path: &Path, key: &str) -> Option<String> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.get_meta(key).unwrap().filter(|v| !v.is_empty())
}

async fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let began = Instant::now();
    while !ready() {
        assert!(began.elapsed() < Duration::from_secs(60), "{what}");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

// spec: OUT-286
// spec: AGENT-020
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_tools_control_a_reachable_foreign_crawl() {
    let dir = tempfile::tempdir().unwrap();
    let now = SystemClock.now();
    let id = RandomIds.new_crawl_id(now);
    let path = registry::path_for(dir.path(), &id);
    let init = CrawlInit {
        crawl_id: id,
        mode: CrawlMode::Spider,
        start_url: Some("https://site.test/".into()),
        list_source: None,
        project: String::new(),
        name: "foreign".into(),
        config: CrawlConfig::default(),
        created_at: now,
    };
    drop(CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap());
    let owner = Owner::start(&path, Arc::new(SystemClock));
    let ctx = ToolContext::new(dir.path().into());
    let tool = |name: &'static str| {
        let (ctx, id) = (ctx.clone(), id.to_string());
        tokio::task::spawn_blocking(move || {
            CrawlTool(name).call(&ctx, json!({"crawl_id":id})).map(drop)
        })
    };
    tool("pause_crawl").await.unwrap().unwrap();
    until("pausiert", || {
        meta(&path, "state").as_deref() == Some("Paused")
    })
    .await;
    let twice = tool("pause_crawl").await.unwrap().unwrap_err();
    assert!(twice.to_string().contains("already paused"), "{twice}");
    tool("resume_crawl").await.unwrap().unwrap();
    until("läuft", || {
        meta(&path, "state").as_deref() == Some("Running")
    })
    .await;
    // Stoppen bleibt beim Besitzer.
    let stop = tool("stop_crawl").await.unwrap().unwrap_err();
    assert!(stop.to_string().contains("another process"), "{stop}");
    // Ohne Antwort meldet das Werkzeug das, statt den Crawl zu übernehmen.
    drop(owner);
    let silent = tool("pause_crawl").await.unwrap().unwrap_err();
    assert_eq!(silent.code(), "busy", "{silent}");
    assert_eq!(meta(&path, "state").as_deref(), Some("Running"));
}

async fn call(client: &Client, name: &str, args: Value) -> Reply {
    let params = CallToolRequestParams::new(name.to_owned())
        .with_arguments(args.as_object().unwrap().clone());
    Reply::from_result(&client.call_tool(params).await.unwrap())
}

async fn ask(path: &Path, request: Request) {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || control::send_and_wait(&path, request, &SystemClock))
        .await
        .unwrap()
        .unwrap();
}

fn waits(crawls: &Path) -> bool {
    registry::list_crawls(crawls).unwrap()[0].waits_for_resume(SystemClock.now())
}

// spec: OUT-286
// spec: AGENT-020
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_of_the_stdio_server_is_paused_and_resumed_by_another_process() {
    let home = tempfile::tempdir().unwrap();
    let crawls: PathBuf = home.path().join("crawls");
    let site = os_testsite::TestSite::start("out-basic-site")
        .await
        .unwrap();
    let settings = McpSettings {
        allow_private_targets: true,
        allowed_domains: vec!["127.0.0.1".into()],
        ..McpSettings::default()
    };
    settings::save(&home.path().join("mcp.toml"), &settings).unwrap();
    let command = tokio::process::Command::new(env!("CARGO_BIN_EXE_openspider-mcp"));
    let transport = TokioChildProcess::new(command.configure(|cmd| {
        cmd.env("OPENSPIDER_HOME", home.path())
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .arg("--crawl-dir")
            .arg(&crawls)
            .args(["--allow", "crawl"]);
    }))
    .unwrap();
    let client: Client = ().serve(transport).await.unwrap();
    let overrides = json!({"speed.threads":1,"speed.max_urls_per_sec":3.0});
    let started = call(
        &client,
        "start_crawl",
        json!({"url":site.url("/"),"overrides":overrides}),
    )
    .await;
    let id = started.summary()["crawl_id"].as_str().unwrap().to_string();
    let path = registry::path_for(&crawls, &id.parse().unwrap());
    let reachable = || registry::list_crawls(&crawls).unwrap()[0].controllable(SystemClock.now());
    until("Besitzer erreichbar", || {
        site.requests().len() >= 3 && reachable()
    })
    .await;
    let owner = meta(&path, "owner_pid").unwrap();

    ask(&path, Request::Pause).await;
    until("wartet", || waits(&crawls)).await;
    assert_eq!(meta(&path, "owner_kind").as_deref(), Some("mcp-stdio"));
    assert_eq!(meta(&path, "owner_pid"), Some(owner.clone()));
    let before = site.requests().len();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(site.requests().len(), before);

    ask(&path, Request::Resume).await;
    until("läuft wieder", || site.requests().len() > before).await;
    assert_eq!(meta(&path, "owner_pid"), Some(owner));

    // Ein zweites Mal pausiert; jetzt setzt ihn das Werkzeug des Servers selbst fort.
    until("erneut erreichbar", || {
        meta(&path, "state").as_deref() == Some("Running") && reachable()
    })
    .await;
    ask(&path, Request::Pause).await;
    until("wartet erneut", || waits(&crawls)).await;
    let began = Instant::now();
    loop {
        let reply = call(&client, "resume_crawl", json!({"crawl_id":id})).await;
        if !reply.is_error {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{:?}",
            reply.blocks
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    until("fertig", || {
        let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
        file.meta().unwrap().state == CrawlState::Completed
    })
    .await;
    assert_eq!(meta(&path, "owner_pid"), None);
    client.cancel().await.unwrap();
}

// spec: CRAWL-001
// spec: AGENT-020
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_in_the_start_url_are_removed_with_a_notice() {
    let home = tempfile::tempdir().unwrap();
    let crawls: PathBuf = home.path().join("crawls");
    let site = os_testsite::TestSite::start("out-basic-site")
        .await
        .unwrap();
    let settings = McpSettings {
        allow_private_targets: true,
        ..McpSettings::default()
    };
    settings::save(&home.path().join("mcp.toml"), &settings).unwrap();
    let command = tokio::process::Command::new(env!("CARGO_BIN_EXE_openspider-mcp"));
    let transport = TokioChildProcess::new(command.configure(|cmd| {
        cmd.env("OPENSPIDER_HOME", home.path())
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .arg("--crawl-dir")
            .arg(&crawls)
            .args(["--allow", "crawl"]);
    }))
    .unwrap();
    let client: Client = ().serve(transport).await.unwrap();
    let url = site.url("/").replace("://", "://nutzer:geheim-001@");
    let started = call(&client, "start_crawl", json!({ "url": url })).await;
    let notice = started.summary()["notice"].as_str().unwrap().to_string();
    assert!(notice.contains("removed") && !notice.contains("geheim"));
    let id = started.summary()["crawl_id"].as_str().unwrap().to_string();
    let path = registry::path_for(&crawls, &id.parse().unwrap());
    assert_eq!(meta(&path, "start_url"), Some(site.url("/")));
    client.cancel().await.unwrap();
}
