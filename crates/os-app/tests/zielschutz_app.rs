//! S1d (06 OUT-275, Klärung 7): Die Desktop-App hat keinen Zielschutz. „Fortsetzen“, „URLs hinzufügen“ und „Neu crawlen“
//! lehnt sie für einen mit `block` begonnenen Crawl mit dem Hinweis `err-crawl-private-targets` ab, bevor etwas
//! abgerufen oder geschrieben wird. Der MCP-Server der App setzt einen solchen Crawl geschützt fort, auch mit
//! `allow_private_targets = true`.
//!
//! Die Crawls entstehen im Testprozess über die Engine mit dem geschützten Abruf (Testschnittstelle: Loopback gilt als
//! öffentlich) und enden nach 3 URLs mit „Limit erreicht“; danach ist das Limit angehoben, die Warteschlange ist nicht
//! leer. Alle Ziele liegen auf Loopback (`*.test` → Testsite); kein Test verbindet nach außen.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;
use common::*;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use os_app::{App, AppConfig, ErrorCode};
use os_engine::testing::test_deps;
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, CrawlState, EndReason};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const KEY: &str = "err-crawl-private-targets";
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const BLOCKED: &str = "Blocked (private target)";

async fn site() -> TestSite {
    TestSite::start_spec(
        "synthetic:n=20,links=4,seed=7",
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

/// Crawl von `http://site.test/` bis zum Limit von 3 URLs, mit `block` über den geschützten Abruf, sonst ungeschützt;
/// danach Limit 1000 in der Datei.
async fn limited_crawl(site: &TestSite, dir: &Path, block: bool) -> PathBuf {
    let mut cfg = CrawlConfig::default();
    cfg.analysis.auto_at_end = false;
    cfg.speed.threads = 1;
    cfg.limits.max_urls = 3;
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    let deps = test_deps();
    let fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let inner = HttpFetcher::new(fetch_cfg).unwrap();
    let path = dir.join(if block {
        "block.ospider"
    } else {
        "allow.ospider"
    });
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: "http://site.test/".into(),
        },
        file: path.clone(),
        project: "s1d".into(),
        name: "s1d".into(),
    };
    let handle = if block {
        let test = TestNetwork::new();
        test.treat_as_public(LOOPBACK);
        let guarded =
            ProtectedFetcher::with_test_network(inner, GuardRule::new(PrivateTargets::Block), test)
                .unwrap();
        start_crawl(Arc::new(guarded), request, deps).await.unwrap()
    } else {
        start_crawl(Arc::new(inner), request, deps).await.unwrap()
    };
    let summary = handle.wait().await.unwrap();
    assert_eq!(summary.end_reason, Some(EndReason::LimitReached));
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let mut cfg = file.config().unwrap();
    cfg.limits.max_urls = 1_000;
    file.set_config(&cfg).unwrap();
    assert_eq!(
        file.started_protected().unwrap(),
        block,
        "private_targets = {}",
        if block { "block" } else { "allow" }
    );
    path
}

/// Inhalt der Datei, der sich bei einer Ablehnung nicht ändern darf: Metadaten (ohne Besitzer und Heartbeat der App),
/// URLs und Warteschlange.
fn file_state(path: &Path) -> Vec<String> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut out = Vec::new();
    for sql in [
        "SELECT key || '=' || COALESCE(value, '') FROM crawl_meta \
         WHERE key NOT IN ('owner_pid', 'owner_kind', 'heartbeat_at', 'last_writer_version') ORDER BY key",
        "SELECT url || '|' || state || '|' || COALESCE(status_code, -1) FROM urls ORDER BY id",
        "SELECT CAST(COUNT(*) AS TEXT) FROM queue",
    ] {
        let mut stmt = file.conn().prepare(sql).unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        out.extend(rows);
    }
    out
}

fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.manifest().unwrap().into_iter().collect()
}

fn assert_rejected(err: &os_app::CmdError, what: &str) {
    assert_eq!(err.code, ErrorCode::Permission, "{what}: {err:?}");
    assert_eq!(err.message_key, KEY, "{what}: {err:?}");
}

/// Öffnet einen mit `block` begonnenen Crawl in der App.
async fn opened_block_crawl(site: &TestSite, dir: &Path) -> (App, PathBuf) {
    let path = limited_crawl(site, dir, true).await;
    let app = App::new(AppConfig::new(dir.join("home"))).unwrap();
    open(&app, &path).await;
    (app, path)
}

// spec: OUT-275
// „Fortsetzen“ in der App: abgelehnt mit Hinweis, kein Request, Datei unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_of_a_block_crawl_is_rejected_with_a_notice() {
    let site = site().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = opened_block_crawl(&site, dir.path()).await;
    let requests = site.total_requests();
    let before = file_state(&path);
    let err = app
        .dispatch(ctx(), "crawl.resume", Value::Null)
        .await
        .unwrap_err();
    assert_rejected(&err, "crawl.resume");
    assert_eq!(site.total_requests(), requests);
    assert_eq!(file_state(&path), before);
    assert_eq!(manifest(&path)["private_targets"].as_deref(), Some("block"));
}

// spec: OUT-275
// „URLs hinzufügen“ in der App: der Vorgang endet mit dem Hinweis, keine URL eingereiht.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_urls_to_a_block_crawl_is_rejected_with_a_notice() {
    let site = site().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = opened_block_crawl(&site, dir.path()).await;
    let requests = site.total_requests();
    let before = file_state(&path);
    // Der Befehl startet einen Vorgang; der meldet die Ablehnung (derselbe Weg wie `err-crawl-readonly`).
    let status = operation(
        &app,
        "crawl.addUrls",
        json!({"urls":["http://site.test/neu"]}),
    )
    .await;
    let err = status.error.expect("abgewiesen");
    assert_rejected(&err, "crawl.addUrls");
    assert_eq!(site.total_requests(), requests);
    assert_eq!(file_state(&path), before);
}

// spec: OUT-275
// „Neu crawlen“ in der App: abgelehnt mit Hinweis, kein Request, Datei unverändert. „Entfernen“ ruft nichts ab und
// bleibt möglich.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawl_of_a_block_crawl_is_rejected_with_a_notice() {
    let site = site().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = opened_block_crawl(&site, dir.path()).await;
    let requests = site.total_requests();
    let before = file_state(&path);
    let err = app
        .dispatch(
            ctx(),
            "crawl.recrawl",
            json!({"selection":{"kind":"ids","ids":[1]}}),
        )
        .await
        .unwrap_err();
    assert_rejected(&err, "crawl.recrawl");
    assert_eq!(site.total_requests(), requests);
    assert_eq!(file_state(&path), before);

    let removed = operation(
        &app,
        "crawl.remove",
        json!({"selection":{"kind":"ids","ids":[2]}}),
    )
    .await;
    assert!(removed.error.is_none(), "{:?}", removed.error);
    assert_eq!(site.total_requests(), requests);
}

// spec: OUT-275
// Gegenprobe: Ein ohne Schutz begonnener Crawl wird in der App wie bisher neu gecrawlt und um URLs erweitert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_without_protection_is_not_affected() {
    let site = site().await;
    let dir = tempfile::tempdir().unwrap();
    let path = limited_crawl(&site, dir.path(), false).await;
    let app = App::new(AppConfig::new(dir.path().join("home"))).unwrap();
    open(&app, &path).await;
    let requests = site.total_requests();
    let recrawl = operation(
        &app,
        "crawl.recrawl",
        json!({"selection":{"kind":"ids","ids":[1]}}),
    )
    .await;
    assert!(recrawl.error.is_none(), "{:?}", recrawl.error);
    assert!(site.total_requests() > requests, "neu abgerufen");
    let added = operation(
        &app,
        "crawl.addUrls",
        json!({"urls":["http://site.test/neu"]}),
    )
    .await;
    if let Some(err) = &added.error {
        assert_ne!(err.message_key, KEY, "{err:?}");
    }
    assert_eq!(manifest(&path)["private_targets"].as_deref(), Some("allow"));
}

// spec: OUT-275
// spec: AGENT-020
// MCP-Server der App: `resume_crawl` setzt einen mit `block` begonnenen Crawl geschützt fort, obwohl
// `allow_private_targets = true` gilt – kein Request an Loopback, die eingereihten URLs enden als „Blocked (private
// target)“, das Manifest bleibt `block`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_mcp_server_resumes_a_block_crawl_protected() {
    use os_mcp::SessionAccess;
    let site = site().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, path) = opened_block_crawl(&site, dir.path()).await;
    let id = CrawlFile::open(&path, OpenMode::ReadOnly)
        .unwrap()
        .meta()
        .unwrap()
        .crawl_id
        .to_string();
    let requests = site.total_requests();
    let settings = os_mcp::McpSettings {
        classes: vec![os_mcp::ToolClass::Crawl],
        allow_private_targets: true,
        ..Default::default()
    };
    os_mcp::settings::save(&dir.path().join("home").join("mcp.toml"), &settings).unwrap();
    let server = os_app::mcp::server(&app, settings).unwrap();
    let resumed = server
        .call("resume_crawl", json!({"crawl_id": id}).as_object().cloned())
        .await;
    let text = resumed
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(resumed.is_error, Some(false), "{text}");
    let access = os_app::mcp::session::Access(app.downgrade());
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            os_app::session::poll(&app).await.unwrap();
            let stored = CrawlFile::open(&path, OpenMode::ReadOnly)
                .and_then(|f| f.meta())
                .map(|m| (m.state, m.end_reason));
            if access
                .status(&id)
                .is_some_and(|s| s.state == CrawlState::Completed)
                && matches!(
                    stored,
                    Ok((CrawlState::Completed, Some(EndReason::QueueEmpty)))
                )
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("Crawl endet");
    assert_eq!(
        site.total_requests(),
        requests,
        "geschützt: kein Request an Loopback"
    );
    let blocked: i64 = CrawlFile::open(&path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(
            &format!("SELECT COUNT(*) FROM urls WHERE status = '{BLOCKED}'"),
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(blocked > 0, "eingereihte URLs enden als {BLOCKED}");
    assert_eq!(manifest(&path)["private_targets"].as_deref(), Some("block"));
}

// spec: OUT-275
// Der Hinweis steht in beiden Sprachdateien des Fehlerkatalogs (derselbe Weg wie alle Laufzeitfehler).
#[test]
fn the_notice_exists_in_both_language_files() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/i18n/errors/i18n");
    for lang in ["de", "en"] {
        let text = std::fs::read_to_string(root.join(format!("{lang}.ftl"))).unwrap();
        let line = text
            .lines()
            .find(|l| l.starts_with(&format!("{KEY} = ")))
            .unwrap_or_else(|| panic!("{lang}.ftl: {KEY} fehlt"));
        let message = line.split_once(" = ").unwrap().1;
        assert!(message.len() > 40, "{lang}: {message}");
        assert!(
            message.contains("--private-targets block"),
            "{lang}: {message}"
        );
    }
}
