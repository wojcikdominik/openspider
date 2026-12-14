//! S1d/S1e (06 OUT-275, Klärung 7 in der Fassung vom 14.12.2026): Die Desktop-App führt einen mit `block` begonnenen
//! Crawl **geschützt** weiter. „Fortsetzen“, „URLs hinzufügen“ und „Neu crawlen“ laufen mit demselben Schutz wie ein
//! Crawl des MCP-Servers der App und ohne Positivliste; der Crawl bleibt `block`, private Ziele enden als „Blocked
//! (private target)“. Hatte der Crawl eine Positivliste (`private_targets_exceptions = 1`), lehnt die App die drei Wege
//! mit dem Hinweis `err-crawl-private-targets` ab und ändert nichts. „Entfernen“ bleibt erlaubt. Ein Crawl ohne Schutz
//! verhält sich wie bisher. Der MCP-Server der App setzt einen `block`-Crawl geschützt fort, auch mit
//! `allow_private_targets = true`.
//!
//! Fixture: ein Fixture-Server (os-testsite) auf Loopback, erreichbar über IPv4 (`127.0.0.1`) und IPv6 (`::1`) am
//! selben Port. `site.test` löst per Host-Auflösung (CRAWL-123) auf `127.0.0.1` auf, `intern.site.test` auf `::1`. Die
//! Testschnittstelle des Schutzes (S1a, nur per Rust erreichbar) stuft `127.0.0.1` als öffentlich ein; `::1` bleibt
//! privat. Der Request-Log des Fixture-Servers zählt je Host: Requests mit Host `intern.site.test` beweisen, dass ein
//! privates Ziel abgerufen wurde (ohne Schutz kommen sie an, siehe Gegenprobe). Kein Test verbindet nach außen.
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
use os_fetch::guard::{AllowList, GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, CrawlState, EndReason};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const KEY: &str = "err-crawl-private-targets";
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const BLOCKED: &str = "Blocked (private target)";
const PUBLIC: &str = "site.test";
const PRIVATE: &str = "intern.site.test";
const PRIVATE_LINK: &str = "http://intern.site.test/geheim";

/// Wie der erste Lauf des Crawls abrief.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum First {
    /// Ohne Zielschutz (`allow`).
    Plain,
    /// Zielschutz `block` ohne Positivliste.
    Block,
    /// Zielschutz `block` mit Positivliste (`private_targets_exceptions = 1`).
    BlockListed,
}

fn html(body: &str) -> String {
    format!("<!doctype html><html><head><title>S1e</title></head><body>{body}</body></html>")
}

/// Fixture-Server: Startseite mit Links auf drei öffentliche Seiten und auf die private Seite `PRIVATE_LINK`.
async fn site(dir: &Path) -> TestSite {
    let mut toml = String::from(
        "[[route]]\npath = \"/robots.txt\"\ncontent_type = \"text/plain\"\nbody = \"User-agent: *\\nAllow: /\\n\"\n",
    );
    let pages = [
        (
            "/",
            html(&format!(
                "<a href='/a'>a</a> <a href='/b'>b</a> <a href='/c'>c</a> <a href='{PRIVATE_LINK}'>intern</a>"
            )),
        ),
        ("/a", html("a")),
        ("/b", html("b")),
        ("/c", html("c")),
        ("/neu", html("neu")),
        ("/geheim", html("geheim")),
        ("/intern-neu", html("intern-neu")),
    ];
    for (path, body) in pages {
        toml.push_str(&format!(
            "\n[[route]]\npath = \"{path}\"\ncontent_type = \"text/html; charset=utf-8\"\nbody = \"{}\"\n",
            body.replace('"', "\\\"")
        ));
    }
    let site_dir = dir.join("site");
    std::fs::create_dir_all(&site_dir).unwrap();
    std::fs::write(site_dir.join("scenario.toml"), toml).unwrap();
    TestSite::start_dir_with(
        &site_dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

/// Requests am Fixture-Server mit dem Host `host`.
fn requests_for(site: &TestSite, host: &str) -> usize {
    site.requests().iter().filter(|r| r.host == host).count()
}

/// Testnetz des Schutzes: `127.0.0.1` gilt als öffentlich, `::1` bleibt privat.
fn test_network() -> TestNetwork {
    let test = TestNetwork::new();
    test.treat_as_public(LOOPBACK);
    test
}

/// Crawl von `http://site.test/` im Testprozess über die Engine (mit `block` über den geschützten Abruf, sonst
/// ungeschützt). `limit` begrenzt die URLs des ersten Laufs; danach steht das Limit auf 1000, die Warteschlange ist
/// bei einem Limit nicht leer.
async fn first_crawl(site: &TestSite, dir: &Path, first: First, limit: Option<u64>) -> PathBuf {
    let ipv6 = site.addr6().expect("Fixture-Server auch auf ::1");
    let mut cfg = CrawlConfig::default();
    cfg.analysis.auto_at_end = false;
    cfg.speed.threads = 1;
    cfg.scope.all_subdomains = true;
    if let Some(limit) = limit {
        cfg.limits.max_urls = limit;
    }
    cfg.network.resolve = vec![
        format!("{PUBLIC}={}", site.addr()),
        format!("{PRIVATE}={ipv6}"),
    ];
    let deps = test_deps();
    let fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let inner = HttpFetcher::new(fetch_cfg).unwrap();
    let path = dir.join(format!("{first:?}.ospider"));
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: format!("http://{PUBLIC}/"),
        },
        file: path.clone(),
        project: "s1e".into(),
        name: "s1e".into(),
    };
    let rule = |listed: bool| {
        let rule = GuardRule::new(PrivateTargets::Block);
        if listed {
            rule.with_allow_list(AllowList::parse([PRIVATE]).unwrap())
        } else {
            rule
        }
    };
    let handle = match first {
        First::Plain => start_crawl(Arc::new(inner), request, deps).await.unwrap(),
        First::Block | First::BlockListed => {
            let guarded = ProtectedFetcher::with_test_network(
                inner,
                rule(first == First::BlockListed),
                test_network(),
            )
            .unwrap();
            start_crawl(Arc::new(guarded), request, deps).await.unwrap()
        }
    };
    let summary = handle.wait().await.unwrap();
    let expected = if limit.is_some() {
        EndReason::LimitReached
    } else {
        EndReason::QueueEmpty
    };
    assert_eq!(summary.end_reason, Some(expected), "{first:?}");
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let mut cfg = file.config().unwrap();
    cfg.limits.max_urls = 1_000;
    file.set_config(&cfg).unwrap();
    assert_eq!(protection(&path), expected_protection(first));
    path
}

/// (`private_targets`, `private_targets_exceptions`) aus dem Manifest.
fn protection(path: &Path) -> (Option<String>, Option<String>) {
    let m: BTreeMap<String, Option<String>> = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .manifest()
        .unwrap()
        .into_iter()
        .collect();
    (
        m["private_targets"].clone(),
        m["private_targets_exceptions"].clone(),
    )
}

fn expected_protection(first: First) -> (Option<String>, Option<String>) {
    let (block, exceptions) = match first {
        First::Plain => ("allow", "0"),
        First::Block => ("block", "0"),
        First::BlockListed => ("block", "1"),
    };
    (Some(block.into()), Some(exceptions.into()))
}

/// Statuscode und Status einer URL.
fn status(path: &Path, url: &str) -> Option<(Option<i64>, Option<String>)> {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(
            "SELECT status_code, status FROM urls WHERE url = ?1",
            [url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
}

fn assert_blocked(path: &Path, url: &str) {
    assert_eq!(
        status(path, url),
        Some((Some(0), Some(BLOCKED.to_string()))),
        "{url}"
    );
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

fn url_id(path: &Path, url: &str) -> i64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row("SELECT id FROM urls WHERE url = ?1", [url], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{url}: {e}"))
}

fn assert_rejected(err: &os_app::CmdError, what: &str) {
    assert_eq!(err.code, ErrorCode::Permission, "{what}: {err:?}");
    assert_eq!(err.message_key, KEY, "{what}: {err:?}");
}

/// App mit der Testschnittstelle des Schutzes (wie ein Fixture-Test des MCP-Servers der App) und dem geöffneten Crawl.
async fn app_with(dir: &Path, path: &Path, test: Option<TestNetwork>) -> App {
    let app = App::new(AppConfig::new(dir.join("home"))).unwrap();
    if let Some(test) = test {
        os_app::session::protection::attach_test_network(&app, test);
    }
    open(&app, path).await;
    app
}

/// Wartet, bis der Lauf der Sitzung beendet ist und die Datei „Abgeschlossen“ meldet.
async fn finished(app: &App, path: &Path) {
    completed(app).await;
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            os_app::session::poll(app).await.unwrap();
            let state = CrawlFile::open(path, OpenMode::ReadOnly)
                .and_then(|f| f.meta())
                .map(|m| m.state);
            if matches!(state, Ok(CrawlState::Completed)) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Lauf endet");
}

/// Nach einem geschützten Weg: kein Request an das private Ziel, es steht als „Blocked (private target)“, der Crawl
/// bleibt `block`/`0`, die Testschnittstelle hat Verbindungen gezählt (der Lauf ging durch den Schutz).
fn assert_protected_run(site: &TestSite, path: &Path, test: &TestNetwork, private_urls: &[&str]) {
    assert_eq!(
        requests_for(site, PRIVATE),
        0,
        "kein Request an das private Ziel"
    );
    for url in private_urls {
        assert_blocked(path, url);
    }
    assert_eq!(protection(path), expected_protection(First::Block));
    assert!(
        test.connection_attempts() > 0,
        "Lauf ging durch den Schutz der App"
    );
}

// spec: OUT-275
// „Fortsetzen“ in der App: Ein mit `block` begonnener Crawl läuft geschützt weiter – öffentliche Ziele werden abgerufen,
// das private Ziel bekommt 0 Requests und steht als „Blocked (private target)“, das Manifest bleibt `block`/`0`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_of_a_block_crawl_runs_protected() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let path = first_crawl(&site, dir.path(), First::Block, Some(1)).await;
    let test = test_network();
    let app = app_with(dir.path(), &path, Some(test.clone())).await;
    let before = requests_for(&site, PUBLIC);
    app.dispatch(ctx(), "crawl.resume", Value::Null)
        .await
        .expect("geschützt fortgesetzt");
    finished(&app, &path).await;
    for page in ["/a", "/b", "/c"] {
        assert!(site.count(PUBLIC, page) >= 1, "{page} abgerufen");
    }
    assert!(requests_for(&site, PUBLIC) > before);
    assert_protected_run(&site, &path, &test, &[PRIVATE_LINK]);
}

// spec: OUT-275
// „URLs hinzufügen“ in der App: Der Vorgang reiht die URLs ein und führt den Crawl geschützt weiter; die öffentliche
// neue URL wird abgerufen, die private nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_urls_to_a_block_crawl_runs_protected() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let path = first_crawl(&site, dir.path(), First::Block, Some(1)).await;
    let test = test_network();
    let app = app_with(dir.path(), &path, Some(test.clone())).await;
    let status_op = operation(
        &app,
        "crawl.addUrls",
        json!({"urls":["http://site.test/neu", "http://intern.site.test/intern-neu"]}),
    )
    .await;
    assert!(status_op.error.is_none(), "{:?}", status_op.error);
    finished(&app, &path).await;
    assert!(
        site.count(PUBLIC, "/neu") >= 1,
        "öffentliche neue URL abgerufen"
    );
    assert_protected_run(
        &site,
        &path,
        &test,
        &[PRIVATE_LINK, "http://intern.site.test/intern-neu"],
    );
}

// spec: OUT-275
// „Neu crawlen“ in der App: Die Startseite wird geschützt neu abgerufen, das private Ziel bleibt ohne Request und
// „Blocked (private target)“. „Entfernen“ ruft nichts ab und bleibt möglich.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawl_of_a_block_crawl_runs_protected() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let path = first_crawl(&site, dir.path(), First::Block, None).await;
    assert_blocked(&path, PRIVATE_LINK);
    let test = test_network();
    let app = app_with(dir.path(), &path, Some(test.clone())).await;
    let start = site.count(PUBLIC, "/");
    let ids = [
        url_id(&path, "http://site.test/"),
        url_id(&path, PRIVATE_LINK),
    ];
    let recrawl = operation(
        &app,
        "crawl.recrawl",
        json!({"selection":{"kind":"ids","ids":ids}}),
    )
    .await;
    assert!(recrawl.error.is_none(), "{:?}", recrawl.error);
    assert!(site.count(PUBLIC, "/") > start, "Startseite neu abgerufen");
    assert_protected_run(&site, &path, &test, &[PRIVATE_LINK]);

    let requests = site.requests().len();
    let removed = operation(
        &app,
        "crawl.remove",
        json!({"selection":{"kind":"ids","ids":[url_id(&path, "http://site.test/a")]}}),
    )
    .await;
    assert!(removed.error.is_none(), "{:?}", removed.error);
    assert_eq!(site.requests().len(), requests, "Entfernen ruft nichts ab");
}

// spec: OUT-275
// Ein mit `block` und Positivliste begonnener Crawl: Die App kennt die Liste nicht und lehnt „Fortsetzen“, „URLs
// hinzufügen“ und „Neu crawlen“ mit dem Hinweis ab – kein Request, Datei unverändert. „Entfernen“ bleibt möglich.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_block_crawl_with_an_allow_list_is_rejected_with_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let path = first_crawl(&site, dir.path(), First::BlockListed, Some(1)).await;
    let test = test_network();
    let app = app_with(dir.path(), &path, Some(test.clone())).await;
    let requests = site.requests().len();
    let before = file_state(&path);

    let err = app
        .dispatch(ctx(), "crawl.resume", Value::Null)
        .await
        .unwrap_err();
    assert_rejected(&err, "crawl.resume");
    assert_eq!(file_state(&path), before, "crawl.resume");

    // Der Befehl startet einen Vorgang; der meldet die Ablehnung (derselbe Weg wie `err-crawl-readonly`).
    let added = operation(
        &app,
        "crawl.addUrls",
        json!({"urls":["http://site.test/neu"]}),
    )
    .await;
    assert_rejected(&added.error.expect("abgewiesen"), "crawl.addUrls");
    assert_eq!(file_state(&path), before, "crawl.addUrls");

    let err = app
        .dispatch(
            ctx(),
            "crawl.recrawl",
            json!({"selection":{"kind":"ids","ids":[1]}}),
        )
        .await
        .unwrap_err();
    assert_rejected(&err, "crawl.recrawl");
    assert_eq!(file_state(&path), before, "crawl.recrawl");

    assert_eq!(site.requests().len(), requests, "kein Request");
    assert_eq!(test.connection_attempts(), 0, "kein Verbindungsversuch");
    assert_eq!(protection(&path), expected_protection(First::BlockListed));

    let removed = operation(
        &app,
        "crawl.remove",
        json!({"selection":{"kind":"ids","ids":[1]}}),
    )
    .await;
    assert!(removed.error.is_none(), "{:?}", removed.error);
    assert_eq!(site.requests().len(), requests);
}

// spec: OUT-275
// Gegenprobe: Ein ohne Schutz begonnener Crawl wird in der App wie bisher ohne Schutz fortgesetzt, neu gecrawlt und um
// URLs erweitert – dort erreicht der Abruf auch das private Ziel (der Zähler des Fixture-Servers sieht es), der Crawl
// bleibt `allow`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_without_protection_is_not_affected() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let path = first_crawl(&site, dir.path(), First::Plain, Some(1)).await;
    let test = test_network();
    let app = app_with(dir.path(), &path, Some(test.clone())).await;
    app.dispatch(ctx(), "crawl.resume", Value::Null)
        .await
        .expect("fortgesetzt");
    finished(&app, &path).await;
    assert!(site.count(PRIVATE, "/geheim") >= 1, "ohne Schutz abgerufen");
    assert_eq!(status(&path, PRIVATE_LINK).and_then(|s| s.0), Some(200));

    let requests = site.requests().len();
    let recrawl = operation(
        &app,
        "crawl.recrawl",
        json!({"selection":{"kind":"ids","ids":[1]}}),
    )
    .await;
    assert!(recrawl.error.is_none(), "{:?}", recrawl.error);
    assert!(site.requests().len() > requests, "neu abgerufen");

    let added = operation(
        &app,
        "crawl.addUrls",
        json!({"urls":["http://intern.site.test/intern-neu"]}),
    )
    .await;
    assert!(added.error.is_none(), "{:?}", added.error);
    finished(&app, &path).await;
    assert!(
        site.count(PRIVATE, "/intern-neu") >= 1,
        "ohne Schutz abgerufen"
    );
    assert_eq!(test.connection_attempts(), 0, "kein Lauf durch den Schutz");
    assert_eq!(protection(&path), expected_protection(First::Plain));
}

// spec: OUT-275
// spec: AGENT-020
// MCP-Server der App: `resume_crawl` setzt einen mit `block` begonnenen Crawl geschützt fort, obwohl
// `allow_private_targets = true` gilt – kein Request an Loopback (ohne Testschnittstelle ist auch `127.0.0.1` privat),
// die eingereihten URLs enden als „Blocked (private target)“, das Manifest bleibt `block`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_mcp_server_resumes_a_block_crawl_protected() {
    use os_mcp::SessionAccess;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let path = first_crawl(&site, dir.path(), First::Block, Some(1)).await;
    let app = app_with(dir.path(), &path, None).await;
    let id = CrawlFile::open(&path, OpenMode::ReadOnly)
        .unwrap()
        .meta()
        .unwrap()
        .crawl_id
        .to_string();
    let requests = site.requests().len();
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
        site.requests().len(),
        requests,
        "geschützt: kein Request an Loopback"
    );
    for url in ["http://site.test/a", PRIVATE_LINK] {
        assert_blocked(&path, url);
    }
    assert_eq!(protection(&path), expected_protection(First::Block));
}

// spec: OUT-275
// Der Hinweis steht in beiden Sprachdateien des Fehlerkatalogs (derselbe Weg wie alle Laufzeitfehler) und trifft den
// Fall „Zielschutz mit Positivliste“: Er nennt die Liste erlaubter Hosts und den Weg über die Kommandozeile.
#[test]
fn the_notice_exists_in_both_language_files() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/i18n/errors/i18n");
    for (lang, list) in [
        ("de", "Liste erlaubter interner Hosts"),
        ("en", "list of allowed internal hosts"),
    ] {
        let text = std::fs::read_to_string(root.join(format!("{lang}.ftl"))).unwrap();
        let line = text
            .lines()
            .find(|l| l.starts_with(&format!("{KEY} = ")))
            .unwrap_or_else(|| panic!("{lang}.ftl: {KEY} fehlt"));
        let message = line.split_once(" = ").unwrap().1;
        for needle in [list, "--private-targets block", "--allow-private-host"] {
            assert!(message.contains(needle), "{lang}: {needle}: {message}");
        }
    }
}
