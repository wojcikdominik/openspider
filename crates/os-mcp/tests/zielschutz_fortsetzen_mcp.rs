//! S1d (06 OUT-275, Klärung 7; AGENT-020): `resume_crawl` über MCP (STDIO) setzt einen mit `block` begonnenen Crawl
//! geschützt fort, auch wenn `mcp.toml` `allow_private_targets = true` setzt.
//!
//! Der Crawl entsteht im Testprozess mit dem geschützten Abruf im Modus `block` (Testschnittstelle: Loopback gilt als
//! öffentlich) und endet nach 3 URLs mit „Limit erreicht“; die Datei liegt im Crawl-Ordner des MCP-Servers, das Limit
//! ist danach angehoben. Alle Ziele liegen auf Loopback (`*.test` → Testsite). Der MCP-Server hat keine
//! Testschnittstelle: Geschützt fortgesetzt erreicht er die Testsite nicht (0 Requests, „Blocked (private target)“);
//! ungeschützt (Gegenprobe mit einem Crawl ohne Schutz) ruft er sie ab.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_engine::testing::test_deps;
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, EndReason};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const WAIT: Duration = Duration::from_secs(60);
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

/// Crawlt `http://site.test/` bis zum Limit von 3 URLs in eine Datei im Ordner `crawls` und hebt das Limit danach an.
/// Mit `block` über den geschützten Abruf (Loopback per Testschnittstelle öffentlich), sonst ungeschützt.
async fn limited_crawl(site: &TestSite, crawls: &Path, block: bool) -> (String, PathBuf) {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.limits.max_urls = 3;
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    let deps = test_deps();
    let fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let inner = HttpFetcher::new(fetch_cfg).unwrap();
    let path = crawls.join(if block {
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
    assert_eq!(summary.crawled, 3);
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let mut cfg = file.config().unwrap();
    cfg.limits.max_urls = 1_000;
    file.set_config(&cfg).unwrap();
    let id = file.meta().unwrap().crawl_id.to_string();
    (id, path)
}

fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.manifest().unwrap().into_iter().collect()
}

/// Anzahl der URLs mit Status „Blocked (private target)“ und Anzahl der abgerufenen URLs (Statuscode > 0).
fn counts(path: &Path) -> (i64, i64) {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let q = |sql: &str| -> i64 { file.conn().query_row(sql, [], |r| r.get(0)).unwrap() };
    (
        q(&format!(
            "SELECT COUNT(*) FROM urls WHERE status = '{BLOCKED}'"
        )),
        q("SELECT COUNT(*) FROM urls WHERE status_code > 0"),
    )
}

// ---------------------------------------------------------------------------------------------------------------------
// MCP-Client über STDIO

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    next_id: u64,
}

impl Mcp {
    fn spawn(home: &Path, crawls: &Path) -> Mcp {
        let mut cmd = Command::new(BIN);
        cmd.env("OPENSPIDER_HOME", home)
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_PRIVATE_TARGETS")
            .env_remove("OPENSPIDER_ALLOW_PRIVATE_HOSTS")
            .env_remove("OPENSPIDER_LOG")
            .env_remove("RUST_LOG")
            .arg("--crawl-dir")
            .arg(crawls)
            .args(["--allow", "crawl"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().expect("openspider-mcp startbar");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut mcp = Mcp {
            child,
            stdin: Some(stdin),
            rx,
            next_id: 1,
        };
        let init = mcp.request(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {},
                   "clientInfo": {"name": "s1d", "version": "0"}}),
        );
        assert!(init.get("result").is_some(), "initialize: {init}");
        mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn send(&mut self, v: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .rx
                .recv_timeout(WAIT)
                .unwrap_or_else(|_| panic!("keine Antwort auf {method}"));
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    /// (Fehler?, Text) eines Werkzeugaufrufs.
    fn call(&mut self, tool: &str, args: Value) -> (bool, String) {
        let v = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let result = v
            .get("result")
            .unwrap_or_else(|| panic!("JSON-RPC-Fehler: {v}"));
        let text = result["content"]
            .as_array()
            .map(|b| {
                b.iter()
                    .filter_map(|x| x["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        (result["isError"] == json!(true), text)
    }

    fn state(&mut self, id: &str) -> String {
        let (err, text) = self.call("crawl_status", json!({"crawl_id": id}));
        assert!(!err, "{text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        v["summary"]["state"].as_str().unwrap().to_owned()
    }

    fn resume_to_end(&mut self, id: &str) {
        let (err, text) = self.call("resume_crawl", json!({"crawl_id": id}));
        assert!(!err, "resume_crawl: {text}");
        let start = Instant::now();
        loop {
            if self.state(id) == "Completed" {
                break;
            }
            assert!(start.elapsed() < WAIT, "Crawl {id} endet nicht");
            std::thread::sleep(Duration::from_millis(60));
        }
        // Die Datei liest der Test erst nach dem Ende des Servers (`close`).
    }

    fn close(mut self) {
        drop(self.stdin.take());
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(20) {
                let _ = self.child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.wait();
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn home(allow_private_targets: bool) -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("mcp.toml"),
        format!("allow_private_targets = {allow_private_targets}\n"),
    )
    .unwrap();
    std::fs::write(
        home.path().join("settings.toml"),
        "[ai_app]\npreview_enabled = false\n",
    )
    .unwrap();
    let crawls = home.path().join("crawls");
    std::fs::create_dir_all(&crawls).unwrap();
    (home, crawls)
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_resumes_a_block_crawl_protected_despite_allow_private_targets() {
    let site = site().await;
    let (home, crawls) = home(true);
    let (id, path) = limited_crawl(&site, &crawls, true).await;
    assert_eq!(manifest(&path)["private_targets"].as_deref(), Some("block"));
    let requests = site.total_requests();
    let (blocked_before, fetched_before) = counts(&path);
    assert_eq!(blocked_before, 0);

    let mcp = {
        let (home, crawls) = (home.path().to_path_buf(), crawls.clone());
        let id = id.clone();
        tokio::task::spawn_blocking(move || {
            let mut mcp = Mcp::spawn(&home, &crawls);
            mcp.resume_to_end(&id);
            mcp
        })
        .await
        .unwrap()
    };
    mcp.close();

    assert_eq!(
        site.total_requests(),
        requests,
        "geschützt: kein Request an Loopback"
    );
    let (blocked, fetched) = counts(&path);
    assert_eq!(fetched, fetched_before, "keine weitere abgerufene URL");
    assert!(blocked > 0, "eingereihte URLs enden als {BLOCKED}");
    let m = manifest(&path);
    assert_eq!(m["private_targets"].as_deref(), Some("block"));
    assert_eq!(m["private_targets_exceptions"].as_deref(), Some("0"));
}

// spec: OUT-275
// spec: AGENT-020
// Gegenprobe: Ein ohne Schutz begonnener Crawl wird mit `allow_private_targets = true` wie bisher ungeschützt fortgesetzt
// (Klärung 8: zählt als `allow`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_resumes_an_allow_crawl_with_allow_private_targets_as_before() {
    let site = site().await;
    let (home, crawls) = home(true);
    let (id, path) = limited_crawl(&site, &crawls, false).await;
    let requests = site.total_requests();

    let mcp = {
        let (home, crawls) = (home.path().to_path_buf(), crawls.clone());
        let id = id.clone();
        tokio::task::spawn_blocking(move || {
            let mut mcp = Mcp::spawn(&home, &crawls);
            mcp.resume_to_end(&id);
            mcp
        })
        .await
        .unwrap()
    };
    mcp.close();

    assert!(site.total_requests() > requests, "ungeschützt fortgesetzt");
    let (blocked, fetched) = counts(&path);
    assert_eq!(blocked, 0);
    assert!(fetched > 3);
    let m = manifest(&path);
    assert_eq!(m["private_targets"].as_deref(), Some("allow"));
    assert_eq!(m["private_targets_exceptions"].as_deref(), Some("0"));
}
