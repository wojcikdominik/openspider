//! Unabhängige Abnahme „Eigene Header an Lighthouse nur mit Erlaubnis“ über das Programm `openspider`
//! (04 INTEG-132, Nachtrag 28.12.2026; Host-Angabe nach 01 CRAWL-115). Lighthouse ist ein Ersatzprogramm
//! (`tests/fixtures/integ-psi-headers/fake-lighthouse.js`, von Node gestartet, ohne Netz und Chrome), das Parameter
//! und Header-Datei jedes Laufs festhält. Das Ersatzprogramm ist ein Node-Skript und läuft auf allen drei Systemen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use common::{resolve, Env, Run};
use os_model::{CrawlConfig, HeaderEntry, PsiDevice};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use serde_json::{json, Value};

const FAKE: &str = include_str!("../../../tests/fixtures/integ-psi-headers/fake-lighthouse.js");
/// Wortlaut aus Regel 4 des Nachtrags.
const HINT: &str =
    "Lighthouse läuft ohne die eigenen Header. Freigeben unter PageSpeed Insights, Quelle Lokal.";
/// Steckt in jedem Header-Wert dieser Tests.
const SECRET: &str = "geheim-4711";
const WAIT: Duration = Duration::from_secs(60);

const SCENARIO: &str = r#"
[[route]]
host = "site.test"
path = "/"
content_type = "text/html"
body = "<html><head><title>Start</title></head><body>x</body></html>"

[[route]]
host = "site.test"
path = "/zwei"
content_type = "text/html"
body = "<html><head><title>Zwei</title></head><body>x</body></html>"

[[route]]
host = "site.test"
path = "/keks"
content_type = "text/html"
set_cookie = "sitzung=geheim-4711; Path=/"
body = "<html><head><title>Keks</title></head><body>x</body></html>"

[[route]]
host = "site.test"
path = "/errored"
content_type = "text/html"
body = "<html><head><title>Fehler</title></head><body>x</body></html>"

[[route]]
host = "site.test"
path = "/absturz"
content_type = "text/html"
body = "<html><head><title>Absturz</title></head><body>x</body></html>"

[[route]]
host = "andere.test"
path = "/"
content_type = "text/html"
body = "<html><head><title>Andere</title></head><body>x</body></html>"
"#;

async fn site() -> (tempfile::TempDir, TestSite) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("scenario.toml"), SCENARIO).unwrap();
    let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
    (dir, site)
}

fn header(name: &str, value: &str, host: Option<&str>) -> HeaderEntry {
    HeaderEntry {
        name: name.into(),
        value: format!("{SECRET}-{value}"),
        host: host.map(String::from),
    }
}

/// Header für alle Hosts, nur für `site.test` und nur für `andere.test`.
fn all_headers() -> Vec<HeaderEntry> {
    vec![
        header("X-Allgemein", "alle", None),
        header("X-Nur-Site", "site", Some("site.test")),
        header("X-Nur-Andere", "andere", Some("andere.test")),
    ]
}

/// Ein Lauf des Ersatzprogramms.
#[derive(Debug)]
struct Call {
    url: String,
    args: Vec<String>,
    file: Option<PathBuf>,
    headers: BTreeMap<String, String>,
    leaks: Vec<String>,
}

/// Umgebung mit Ersatz-Lighthouse und eigenem Ordner für temporäre Dateien des Programms.
struct Lab {
    env: Env,
    script: PathBuf,
    tmp: PathBuf,
}

impl Lab {
    fn new() -> Lab {
        let env = Env::new();
        let dir = env.work.path().join("Light House");
        let tmp = env.work.path().join("tmp");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        let script = dir.join("index.js");
        std::fs::write(&script, FAKE).unwrap();
        std::fs::write(
            dir.join("scan.txt"),
            format!("{}\n{SECRET}", tmp.to_string_lossy()),
        )
        .unwrap();
        Lab { env, script, tmp }
    }

    fn config(&self, headers: Vec<HeaderEntry>) -> CrawlConfig {
        let mut cfg = CrawlConfig::default();
        cfg.http.accept_language = None;
        cfg.http.headers = headers;
        cfg.api.psi.enabled = true;
        cfg.api.psi.local = true;
        cfg.api.psi.lighthouse_path = Some(self.script.clone());
        cfg
    }

    fn command(&self) -> std::process::Command {
        let mut cmd = self.env.command();
        for var in ["TMPDIR", "TMP", "TEMP"] {
            cmd.env(var, &self.tmp);
        }
        cmd
    }

    /// Crawlt die Adressen als Liste mit PageSpeed; `text` ist der Inhalt der `.osconfig`.
    async fn crawl(&self, site: &TestSite, text: &str, urls: &[&str]) -> Run {
        let config = self.env.work.path().join("lauf.osconfig");
        std::fs::write(&config, text).unwrap();
        let list = self.env.work.path().join("liste.txt");
        std::fs::write(&list, urls.join("\n") + "\n").unwrap();
        let mut cmd = self.command();
        cmd.arg("--crawl-list")
            .arg(&list)
            .arg("--config")
            .arg(&config)
            .arg("--resolve")
            .arg(resolve(site))
            .arg("--use-pagespeed")
            .env("OPENSPIDER_PSI_KEY", "key-ok");
        let run = tokio::task::spawn_blocking(move || {
            Run::from_output(cmd.output().expect("Binary startbar"))
        })
        .await
        .unwrap();
        assert_eq!(run.code, 0, "{}", run.dump());
        run
    }

    fn calls(&self) -> Vec<Call> {
        std::fs::read_to_string(self.script.with_file_name("runs.log"))
            .unwrap_or_default()
            .lines()
            .map(|l| {
                let v: Value = serde_json::from_str(l).unwrap();
                Call {
                    url: v["url"].as_str().unwrap().into(),
                    args: serde_json::from_value(v["args"].clone()).unwrap(),
                    file: v["file"].as_str().map(PathBuf::from),
                    headers: serde_json::from_value::<Option<_>>(v["headers"].clone())
                        .unwrap()
                        .unwrap_or_default(),
                    leaks: serde_json::from_value(v["leaks"].clone()).unwrap(),
                }
            })
            .collect()
    }

    /// Läufe je Adresse; jede der Adressen muss mindestens einmal geprüft worden sein.
    fn calls_for(&self, urls: &[&str], run: &Run) -> Vec<Call> {
        let calls = self.calls();
        for url in urls {
            assert!(
                calls.iter().any(|c| c.url == *url),
                "{url}: kein Lauf, {calls:#?}\n{}",
                run.dump()
            );
        }
        calls
    }
}

/// Zeilen, die genau „Hinweis: …“ lauten (Regel 7). Das mitgeschriebene Protokoll zählt nicht als zweiter Hinweis.
fn hints(run: &Run) -> usize {
    let line = format!("Hinweis: {HINT}");
    run.stdout
        .lines()
        .chain(run.stderr.lines())
        .filter(|l| l.trim_end() == line)
        .count()
}

/// Kein Hinweis, weder als Zeile noch im Protokoll.
fn assert_no_hint(run: &Run) {
    assert!(
        !run.stdout.contains(HINT) && !run.stderr.contains(HINT),
        "{}",
        run.dump()
    );
}

/// Weder Namen noch Werte der eigenen Header stehen in der Ausgabe.
fn assert_no_header_in_output(run: &Run) {
    let text = format!("{}\n{}", run.stdout, run.stderr).to_lowercase();
    for word in [SECRET, "x-allgemein", "x-nur-site", "x-nur-andere"] {
        assert!(
            !text.contains(word),
            "{word} in der Ausgabe: {}",
            run.dump()
        );
    }
}

fn assert_without_headers(call: &Call) {
    assert!(
        !call.args.iter().any(|a| a.starts_with("--extra-headers")),
        "{call:#?}"
    );
    assert!(!call.args.iter().any(|a| a.contains(SECRET)), "{call:#?}");
    assert!(call.leaks.is_empty(), "Header-Datei angelegt: {call:#?}");
}

fn files_with_secret(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_with_secret(&path));
        } else if std::fs::read(&path).is_ok_and(|bytes| {
            bytes
                .windows(SECRET.len())
                .any(|part| part == SECRET.as_bytes())
        }) {
            found.push(path);
        }
    }
    found
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(n, v)| (n.to_string(), format!("{SECRET}-{v}")))
        .collect()
}

/// Header, die nach CRAWL-115 für die Adresse gelten (Namen klein).
fn expected(url: &str) -> BTreeMap<String, String> {
    if url.starts_with("http://andere.test/") {
        map(&[("x-allgemein", "alle"), ("x-nur-andere", "andere")])
    } else {
        map(&[("x-allgemein", "alle"), ("x-nur-site", "site")])
    }
}

const PAGES: [&str; 3] = [
    "http://site.test/",
    "http://site.test/zwei",
    "http://andere.test/",
];

// Regel 1 und 4, erstes Kriterium: Standard aus, auch bei einer Konfiguration ohne die Angabe; ein Hinweis je Lauf
// trotz mehrerer Seiten und Hosts.
// spec: INTEG-132
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn by_default_lighthouse_runs_without_own_headers_and_says_so_once() {
    let (_dir, site) = site().await;
    for old in [false, true] {
        let lab = Lab::new();
        let cfg = lab.config(all_headers());
        assert!(!cfg.api.psi.send_headers, "Standard aus");
        let mut text = cfg.to_osconfig_string().unwrap();
        if old {
            text = text
                .lines()
                .filter(|l| !l.trim_start().starts_with("send_headers"))
                .map(|l| format!("{l}\n"))
                .collect();
            assert!(!text.contains("send_headers"), "{text}");
        }
        let run = lab.crawl(&site, &text, &PAGES).await;
        for call in lab.calls_for(&PAGES, &run) {
            assert_without_headers(&call);
        }
        assert_eq!(hints(&run), 1, "alte Datei {old}: {}", run.dump());
        assert_no_header_in_output(&run);
        assert_eq!(files_with_secret(&lab.tmp), Vec::<PathBuf>::new());
    }
}

// Regel 3, zweites Kriterium: genau die für den Host der Seite geltenden Header; Datei danach gelöscht, auch wenn
// Lighthouse einen Seitenfehler meldet oder abstürzt.
// spec: INTEG-132
// spec: CRAWL-115
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allowed_headers_reach_lighthouse_by_page_host_and_the_file_is_deleted() {
    let (_dir, site) = site().await;
    let lab = Lab::new();
    let mut cfg = lab.config(all_headers());
    cfg.api.psi.send_headers = true;
    let urls = [
        "http://site.test/",
        "http://site.test/errored",
        "http://site.test/absturz",
        "http://andere.test/",
    ];
    let run = lab
        .crawl(&site, &cfg.to_osconfig_string().unwrap(), &urls)
        .await;
    for call in lab.calls_for(&urls, &run) {
        assert_eq!(call.headers, expected(&call.url), "{call:#?}");
        let file = call.file.as_ref().expect("Header als Datei übergeben");
        assert!(!file.exists(), "nicht gelöscht: {call:#?}");
        assert!(
            !call.args.iter().any(|a| a.contains(SECRET)),
            "Wert in den Aufrufparametern: {call:#?}"
        );
    }
    assert_eq!(files_with_secret(&lab.tmp), Vec::<PathBuf>::new());
    assert_no_hint(&run);
    assert_no_header_in_output(&run);
}

// Mobile-Prüfung (INTEG-140) bei Gerät Desktop: Alle Läufe folgen derselben Regel.
// spec: INTEG-132
// spec: INTEG-140
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mobile_check_follows_the_same_rule() {
    let (_dir, site) = site().await;
    for device in [PsiDevice::Mobile, PsiDevice::Desktop] {
        for send in [false, true] {
            let lab = Lab::new();
            let mut cfg = lab.config(all_headers());
            cfg.api.psi.device = device;
            cfg.api.psi.metric_groups = vec!["overview".into(), "mobile".into()];
            cfg.api.psi.send_headers = send;
            let run = lab
                .crawl(&site, &cfg.to_osconfig_string().unwrap(), &PAGES)
                .await;
            for call in lab.calls_for(&PAGES, &run) {
                if send {
                    assert_eq!(call.headers, expected(&call.url), "{call:#?}");
                    assert!(!call.file.as_ref().unwrap().exists(), "{call:#?}");
                } else {
                    assert_without_headers(&call);
                }
            }
            if send {
                assert_no_hint(&run);
            } else {
                assert_eq!(hints(&run), 1, "{}", run.dump());
            }
            assert_eq!(files_with_secret(&lab.tmp), Vec::<PathBuf>::new());
        }
    }
}

// Regel 4, drittes Kriterium: Ohne eigene Header, die für eine geprüfte Seite gelten, kein Hinweis – gleich wie die
// Einstellung steht. Ein Header nur für einen anderen Host geht nie an Lighthouse.
// spec: INTEG-132
// spec: CRAWL-115
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_hint_and_no_headers_when_none_apply_to_the_page() {
    let (_dir, site) = site().await;
    let foreign = vec![header("X-Nur-Andere", "andere", Some("andere.test"))];
    let urls = ["http://site.test/", "http://site.test/zwei"];
    for headers in [Vec::new(), foreign] {
        for send in [false, true] {
            let lab = Lab::new();
            let mut cfg = lab.config(headers.clone());
            cfg.api.psi.send_headers = send;
            let run = lab
                .crawl(&site, &cfg.to_osconfig_string().unwrap(), &urls)
                .await;
            for call in lab.calls_for(&urls, &run) {
                assert_eq!(call.headers, BTreeMap::new(), "{call:#?}");
                assert!(call.leaks.is_empty(), "{call:#?}");
            }
            assert_no_hint(&run);
        }
    }
}

// Regel 6: `Accept-Language` und Cookies des Crawls gehen nie an Lighthouse und lösen keinen Hinweis aus.
// spec: INTEG-132
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn language_and_crawl_cookies_never_reach_lighthouse() {
    let (_dir, site) = site().await;
    let urls = ["http://site.test/keks", "http://site.test/zwei"];
    for send in [false, true] {
        let lab = Lab::new();
        let mut cfg = lab.config(Vec::new());
        cfg.http.accept_language = Some(format!("de-DE,{SECRET}"));
        cfg.api.psi.send_headers = send;
        let run = lab
            .crawl(&site, &cfg.to_osconfig_string().unwrap(), &urls)
            .await;
        for call in lab.calls_for(&urls, &run) {
            assert_eq!(call.headers, BTreeMap::new(), "{call:#?}");
            assert!(!call.args.iter().any(|a| a.contains(SECRET)), "{call:#?}");
            assert!(call.leaks.is_empty(), "{call:#?}");
        }
        assert_no_hint(&run);
    }
}

// Drittes Kriterium: Quelle Remote schickt nie eigene Header an Google, auch nicht mit eingeschalteter Einstellung.
// spec: INTEG-132
// spec: INTEG-130
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_remote_source_never_sends_own_headers_to_the_api() {
    let (_dir, site) = site().await;
    for send in [false, true] {
        // Steht für die PSI-API; geprüft werden nur die Anfragen, nicht die Antwort.
        let api_dir = tempfile::tempdir().unwrap();
        std::fs::write(api_dir.path().join("index.html"), "<p>x</p>").unwrap();
        let api = TestSite::start_dir(api_dir.path(), 0).await.unwrap();
        let lab = Lab::new();
        let mut cfg = lab.config(vec![
            header("X-Allgemein", "alle", None),
            header("X-Nur-Site", "site", Some("site.test")),
            header("X-Nur-Andere", "api", Some("127.0.0.1")),
        ]);
        cfg.api.psi.local = false;
        cfg.api.psi.send_headers = send;
        cfg.api.psi.base_url = Some(format!("http://127.0.0.1:{}", api.port()));
        let run = lab
            .crawl(
                &site,
                &cfg.to_osconfig_string().unwrap(),
                &["http://site.test/"],
            )
            .await;
        let requests = api.requests();
        assert!(!requests.is_empty(), "keine API-Anfrage: {}", run.dump());
        for r in requests {
            let text = format!("{:?} {}", r.headers, r.path_and_query).to_lowercase();
            for word in [SECRET, "x-allgemein", "x-nur-site", "x-nur-andere"] {
                assert!(!text.contains(word), "{word} an die API: {text}");
            }
        }
        assert!(lab.calls().is_empty(), "Lighthouse lokal gestartet");
        // Regel 7: Der Hinweis erscheint nur bei Quelle Lokal.
        assert_no_hint(&run);
        assert_no_header_in_output(&run);
    }
}

// Der Hinweis gilt „je Lauf“, Fehler und Absturz einer Seite ändern daran nichts; die Seite bekommt ihren Fehler.
// spec: INTEG-132
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_hint_stays_single_when_pages_fail() {
    let (_dir, site) = site().await;
    let lab = Lab::new();
    let cfg = lab.config(all_headers());
    let urls = [
        "http://site.test/errored",
        "http://site.test/absturz",
        "http://site.test/",
    ];
    let run = lab
        .crawl(&site, &cfg.to_osconfig_string().unwrap(), &urls)
        .await;
    for call in lab.calls_for(&urls, &run) {
        assert_without_headers(&call);
    }
    assert_eq!(hints(&run), 1, "{}", run.dump());
    let files = lab.env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    let file = CrawlFile::open(&files[0], OpenMode::ReadOnly).unwrap();
    let status = |url: &str| -> String {
        file.conn()
            .query_row(
                "SELECT v.v_text FROM api_values v JOIN urls u ON u.id = v.url_id \
                 WHERE v.source = 'psi' AND v.metric = 'PSI Status' AND u.url = ?1",
                [url],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(status(urls[0]), "Error");
    assert_eq!(status(urls[1]), "Error");
    assert_eq!(status(urls[2]), "Success");
}

/// Minimaler Klient für `openspider mcp` über STDIO.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    next: u64,
}

impl Mcp {
    fn start(lab: &Lab) -> Mcp {
        std::fs::write(
            lab.env.home.path().join("mcp.toml"),
            "classes = [\"read\", \"crawl\"]\nallow_private_targets = true\n",
        )
        .unwrap();
        let mut child = lab
            .command()
            .args(["mcp", "--allow", "read,crawl", "--crawl-dir"])
            .arg(lab.env.crawls_dir())
            .env_remove("OPENSPIDER_PRIVATE_TARGETS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openspider mcp startbar");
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
            stdin,
            rx,
            next: 1,
        };
        let init = mcp.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": "abnahme-integ-132", "version": "0"}}),
        );
        assert!(init.get("result").is_some(), "initialize: {init}");
        mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn send(&mut self, v: &Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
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

    fn start_crawl(&mut self, args: Value) -> Value {
        self.request(
            "tools/call",
            json!({"name": "start_crawl", "arguments": args}),
        )
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn is_error(reply: &Value) -> bool {
    reply.get("error").is_some() || reply["result"]["isError"] == json!(true)
}

fn save_profile(lab: &Lab, name: &str, send: bool) {
    let dir = lab.env.home.path().join("profiles");
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = lab.config(vec![header("X-Allgemein", "alle", None)]);
    cfg.api.psi.send_headers = send;
    std::fs::write(
        dir.join(format!("{name}.osconfig")),
        cfg.to_osconfig_string().unwrap(),
    )
    .unwrap();
}

async fn plain_site() -> (tempfile::TempDir, TestSite) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><html><head><title>Start</title></head><body>x</body></html>",
    )
    .unwrap();
    let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
    (dir, site)
}

// Regel 5: Über MCP lässt sich die Einstellung nicht überschreiben, weder ein- noch ausschalten.
// spec: INTEG-132
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_cannot_override_the_setting() {
    let (_dir, site) = plain_site().await;
    let lab = Lab::new();
    save_profile(&lab, "aus", false);
    save_profile(&lab, "an", true);
    let url = format!("http://localhost:{}/", site.port());
    tokio::task::block_in_place(|| {
        let mut mcp = Mcp::start(&lab);
        for (args, case) in [
            (
                json!({"url": url, "overrides": {"api.psi.send_headers": true}}),
                "ohne Profil",
            ),
            (
                json!({"url": url, "config_profile": "aus", "overrides": {"api.psi.send_headers": true}}),
                "Profil aus",
            ),
            (
                json!({"url": url, "config_profile": "an", "overrides": {"api.psi.send_headers": false}}),
                "Profil an",
            ),
        ] {
            let reply = mcp.start_crawl(args);
            assert!(is_error(&reply), "{case}: {reply}");
        }
    });
    assert_eq!(site.total_requests(), 0, "abgelehnt, also kein Crawl");
    assert!(lab.calls().is_empty());
}

// Regel 5: Ein Agent bekommt die Header nur über ein Profil, in dem die Einstellung eingeschaltet ist.
// spec: INTEG-132
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_gets_the_headers_only_through_a_profile_that_allows_them() {
    let (_dir, site) = plain_site().await;
    let url = format!("http://localhost:{}/", site.port());
    for send in [false, true] {
        let lab = Lab::new();
        save_profile(&lab, "header", send);
        tokio::task::block_in_place(|| {
            let mut mcp = Mcp::start(&lab);
            let reply = mcp.start_crawl(json!({"url": url, "config_profile": "header"}));
            assert!(!is_error(&reply), "{reply}");
            let start = Instant::now();
            while lab.calls().is_empty() {
                assert!(start.elapsed() < WAIT, "kein Lighthouse-Lauf: {reply}");
                std::thread::sleep(Duration::from_millis(100));
            }
            for call in lab.calls() {
                if send {
                    assert_eq!(call.headers, map(&[("x-allgemein", "alle")]), "{call:#?}");
                    let file = call.file.as_ref().unwrap();
                    while file.exists() {
                        assert!(start.elapsed() < WAIT, "nicht gelöscht: {call:#?}");
                        std::thread::sleep(Duration::from_millis(100));
                    }
                } else {
                    assert_without_headers(&call);
                }
            }
        });
    }
}
