//! Unabhängige Abnahme S1e, Desktop-App (06 OUT-275 Abschnitt „Fortsetzen“, Akzeptanzkriterium „Fortsetzen“,
//! Klärung 7 in der Fassung vom 14.12.2026 abends; dazu Klärungen 3, 5, 8 und 17).
//!
//! Regel nach Klärung 7: Die App führt einen mit `block` begonnenen Crawl **geschützt** weiter („Fortsetzen“, „URLs
//! hinzufügen“, „Neu crawlen“ mit demselben Schutz wie ein Crawl ihres MCP-Servers, ohne Positivliste; der Crawl bleibt
//! `block`). Hatte der Crawl eine Positivliste (`private_targets_exceptions = 1`), lehnt die App die drei Wege mit einem
//! Hinweis ab und ändert nichts. „Entfernen“ ruft nichts ab und bleibt für jeden Crawl erlaubt.
//!
//! Ausgangslagen:
//! * `block` ohne Positivliste: über den MCP-Dienst der App (`os_app::mcp::session::Access`, dieselbe Sitzungsschnittstelle,
//!   die der MCP-Server der App für `start_crawl` aufruft) mit der Regel einer MCP-Konfiguration ohne
//!   `allow_private_targets` – genau der Fall aus Klärung 7 („ein Crawl, den ein Agent über den MCP-Server der App
//!   gestartet hat“). Zusätzlich ein mit `--private-targets block` über die echte Kommandozeile im Prozess begonnener
//!   Crawl.
//! * `block` mit Positivliste: echte Kommandozeile im Prozess mit `--private-targets block --allow-private-host`.
//! * ohne Schutz: `crawl.start` der App; dazu eine Kommandozeile mit Positivliste, aber ohne `block` (Klärung 17).
//!
//! Netz: zwei eigene Fixture-Server mit Zählern. Der „erreichbare“ Server lauscht auf `127.0.0.1`, der „private“ unter
//! Schutz auf `[::1]`. Der Schutz der App bekommt die Testschnittstelle aus OUT-275 „Testfixture“
//! (`os_app::session::protection::attach_test_network`): eingespeiste Namensauflösung `www.site.test` → `127.0.0.1`,
//! `intern.site.test` → `::1`, und `127.0.0.1` gilt im Test als öffentlich; `::1` bleibt privat. Ohne Schutz liegen
//! beide Server auf `127.0.0.1` (Loopback ist ein privates Ziel) und die Namen kommen aus der Host-Auflösung der
//! Konfiguration (CRAWL-123). Kein Abruf verlässt den Rechner.
//!
//! Die Kommandozeile im Prozess liest die Prozessumgebung; alle Tests laufen deshalb seriell und entfernen vorher alle
//! `OPENSPIDER_*`- und Proxy-Variablen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use os_app::dto::{CmdError, StartRequest, StartScope, StartSource};
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_fetch::guard::TestNetwork;
use os_mcp::permissions::DomainPolicy;
use os_mcp::{SessionAccess, SessionSource, SessionStart};
use os_model::settings::AppSettings;
use os_model::{CrawlConfig, CrawlState};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const BLOCKED: &str = "Blocked (private target)";
const WAIT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------------
// Fixture-Server
// ---------------------------------------------------------------------------------------------------------------

struct Shared {
    hits: Mutex<Vec<String>>,
    connections: AtomicUsize,
    links: Mutex<Vec<String>>,
    gate: tokio::sync::watch::Sender<bool>,
}

/// Kleiner HTTP-Server mit Zählern: jede Verbindung und jeder Request-Pfad werden gezählt. `/` verlinkt die
/// eingestellten Links; `/hold` antwortet erst nach [`Fixture::release`]; `/robots.txt` ist 404.
struct Fixture {
    port: u16,
    shared: Arc<Shared>,
}

impl Fixture {
    async fn start(bind: &str, hold: bool) -> Fixture {
        let listener = tokio::net::TcpListener::bind(bind)
            .await
            .unwrap_or_else(|e| panic!("Fixture-Server auf {bind}: {e}"));
        let port = listener.local_addr().unwrap().port();
        let (gate, _) = tokio::sync::watch::channel(!hold);
        let shared = Arc::new(Shared {
            hits: Mutex::new(Vec::new()),
            connections: AtomicUsize::new(0),
            links: Mutex::new(vec!["/a".into()]),
            gate,
        });
        let s = shared.clone();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                s.connections.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(handle(sock, s.clone()));
            }
        });
        Fixture { port, shared }
    }

    fn set_links(&self, links: Vec<String>) {
        *self.shared.links.lock().unwrap() = links;
    }

    fn hits(&self, path: &str) -> usize {
        self.shared
            .hits
            .lock()
            .unwrap()
            .iter()
            .filter(|p| *p == path)
            .count()
    }

    fn requests(&self) -> usize {
        self.shared.hits.lock().unwrap().len()
    }

    fn connections(&self) -> usize {
        self.shared.connections.load(Ordering::SeqCst)
    }

    fn release(&self) {
        self.shared.gate.send_replace(true);
    }
}

async fn handle(mut sock: tokio::net::TcpStream, s: Arc<Shared>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match sock.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
        if buf.len() > 65_536 {
            return;
        }
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let mut first = head.lines().next().unwrap_or_default().split_whitespace();
    let method = first.next().unwrap_or_default().to_string();
    let path = first.next().unwrap_or_default().to_string();
    s.hits.lock().unwrap().push(path.clone());
    if path == "/hold" {
        let mut rx = s.gate.subscribe();
        let _ = rx.wait_for(|open| *open).await;
    }
    let (status, body) = if path == "/robots.txt" {
        ("404 Not Found", String::new())
    } else {
        let links = if path == "/" {
            s.links.lock().unwrap().clone()
        } else {
            Vec::new()
        };
        let anchors: String = links
            .iter()
            .map(|l| format!("<a href=\"{l}\">{l}</a>\n"))
            .collect();
        (
            "200 OK",
            format!(
                "<!DOCTYPE html><html><head><title>Seite {path}</title></head><body><h1>{path}</h1>\n{anchors}</body></html>"
            ),
        )
    };
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if method != "HEAD" {
        response.push_str(&body);
    }
    let _ = sock.write_all(response.as_bytes()).await;
    let _ = sock.shutdown().await;
}

// ---------------------------------------------------------------------------------------------------------------
// Umgebung, App, Kommandozeile
// ---------------------------------------------------------------------------------------------------------------

fn clean_process_env() {
    for (k, _) in std::env::vars_os() {
        let s = k.to_string_lossy().to_ascii_uppercase();
        if s.starts_with("OPENSPIDER_") || s.ends_with("_PROXY") {
            std::env::remove_var(&k);
        }
    }
}

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

fn main_window() -> WindowId {
    WindowId("main".into())
}

/// Crawl-Profil für die Fixtures: ein Thread, keine automatische Analyse, keine robots.txt-Wiederholungen,
/// Subdomains intern (damit `intern.site.test` zum Crawl von `www.site.test` gehört).
fn profile(resolve: Vec<String>) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.analysis.auto_at_end = false;
    c.speed.threads = 1;
    c.robots.retries = 0;
    c.scope.all_subdomains = true;
    c.network.resolve = resolve;
    c
}

/// App mit eigenem Verzeichnis; optional mit manuell eingestelltem Proxy (Klärung 5).
fn new_app(dir: &Path, proxy_port: Option<u16>) -> App {
    let config = AppConfig::new(dir);
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = false;
    if let Some(port) = proxy_port {
        s.network.proxy.mode = os_model::ProxyMode::Manual;
        s.network.proxy.kind = os_model::ProxyKind::Http;
        s.network.proxy.host = "127.0.0.1".into();
        s.network.proxy.port = port;
    }
    s.save(&config.paths.settings).unwrap();
    App::new(config).expect("App startet")
}

/// Testnetz des Schutzes: `www.site.test` → 127.0.0.1 (gilt als öffentlich), `intern.site.test` → ::1 (privat).
fn attach_net(app: &App) -> TestNetwork {
    let net = TestNetwork::new();
    net.answer("www.site.test", [IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    net.answer("intern.site.test", [IpAddr::V6(Ipv6Addr::LOCALHOST)]);
    net.treat_as_public(IpAddr::V4(Ipv4Addr::LOCALHOST));
    os_app::session::protection::attach_test_network(app, net.clone());
    net
}

fn www(p: &Fixture, path: &str) -> String {
    format!("http://www.site.test:{}{path}", p.port)
}

fn intern(i: &Fixture, path: &str) -> String {
    format!("http://intern.site.test:{}{path}", i.port)
}

/// Startet über den MCP-Dienst der App einen Spider-Crawl mit der Regel einer MCP-Konfiguration ohne
/// `allow_private_targets` (AGENT-020: Zielschutz an).
async fn mcp_start(app: &App, url: String, cfg: CrawlConfig) {
    let access = os_app::mcp::session::Access(app.downgrade());
    tokio::task::spawn_blocking(move || {
        access.start_configured(
            SessionStart {
                source: SessionSource::Spider { url },
                profile: None,
            },
            cfg,
            DomainPolicy::new(&[], false),
        )
    })
    .await
    .unwrap()
    .unwrap_or_else(|e| panic!("MCP start_crawl: {e:?}"));
}

/// Startet einen Spider-Crawl über die Oberfläche (`crawl.start`) mit `cfg` als Standardprofil.
async fn ui_start(app: &App, url: String, cfg: &CrawlConfig) {
    cfg.save_default(&app.config().paths.settings).unwrap();
    let req = StartRequest {
        source: StartSource::Spider { url },
        scope: StartScope::Subdomains,
        profile: None,
    };
    app.dispatch(ctx(), "crawl.start", serde_json::to_value(req).unwrap())
        .await
        .unwrap_or_else(|e| panic!("crawl.start: {e:?}"));
}

fn state(app: &App) -> Option<CrawlState> {
    app.sessions().current(&main_window()).map(|s| s.state)
}

async fn wait_state(app: &App, want: CrawlState) {
    let start = Instant::now();
    loop {
        let _ = os_app::session::poll(app).await;
        if state(app) == Some(want) {
            return;
        }
        assert!(
            start.elapsed() < WAIT,
            "Zustand {want:?} nicht erreicht (ist {:?})",
            state(app)
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < WAIT, "{what}: nicht eingetreten");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn current_file(app: &App) -> PathBuf {
    app.sessions()
        .current(&main_window())
        .expect("Crawl geöffnet")
        .path
}

/// Ergebnis eines Kommandos: direkter Fehler oder Fehler der Operation.
async fn outcome(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let value = app.dispatch(ctx(), name, args).await?;
    let Some(op) = value.get("opId").and_then(Value::as_str) else {
        return Ok(value);
    };
    let status = tokio::time::timeout(WAIT, app.ops().wait(op))
        .await
        .expect("Operation endet")
        .expect("Ergebnis der Operation");
    match status.error {
        Some(e) => Err(e),
        None => Ok(status.result.unwrap_or(Value::Null)),
    }
}

/// Führt `openspider <args>` im Prozess aus (eigenes `OPENSPIDER_HOME`); Rückgabe Exit-Code.
async fn cli(home: &Path, args: Vec<String>) -> i32 {
    let mut settings = AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = false;
    settings.save(home).unwrap();
    clean_process_env();
    std::env::set_var("OPENSPIDER_HOME", home);
    std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");
    let mut argv = vec!["openspider".to_string()];
    argv.extend(args);
    let code = tokio::task::spawn_blocking(move || {
        std::thread::spawn(move || os_cli::main_entry(argv))
            .join()
            .expect("CLI-Thread")
    })
    .await
    .unwrap();
    clean_process_env();
    code
}

/// CLI-Crawl ab `start`; Rückgabe die einzige Crawl-Datei unter `home/crawls`.
async fn cli_crawl(home: &Path, start: String, resolve: Vec<String>, extra: &[String]) -> PathBuf {
    let cfg = profile(resolve);
    let cfg_path = home.join("acc-s1e.osconfig");
    cfg.save_file(&cfg_path).unwrap();
    let mut args = vec![
        "--crawl".to_string(),
        start,
        "--config".into(),
        cfg_path.display().to_string(),
    ];
    args.extend(extra.iter().cloned());
    let code = cli(home, args.clone()).await;
    assert_eq!(code, 0, "Voraussetzung: CLI-Crawl {args:?}");
    let files: Vec<PathBuf> = std::fs::read_dir(home.join("crawls"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ospider"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// Crawl mit `block` und Positivliste `eigen.test:<port>` (Host-Auflösung `eigen.test=127.0.0.1`).
async fn cli_crawl_with_exceptions(home: &Path, p: &Fixture) -> PathBuf {
    let file = cli_crawl(
        home,
        format!("http://eigen.test:{}/", p.port),
        vec!["eigen.test=127.0.0.1".into()],
        &[
            "--private-targets".into(),
            "block".into(),
            "--allow-private-host".into(),
            format!("eigen.test:{}", p.port),
        ],
    )
    .await;
    assert!(p.hits("/a") > 0, "Voraussetzung: gelisteter Host abgerufen");
    assert_eq!(
        manifest(&file),
        (Some("block".into()), Some("1".into())),
        "Voraussetzung: Manifest des Crawls mit Positivliste"
    );
    file
}

async fn open_file(app: &App, path: &Path) {
    app.dispatch(ctx(), "crawl.open", json!({"kind": "path", "path": path}))
        .await
        .unwrap_or_else(|e| panic!("crawl.open: {e:?}"));
}

// ---------------------------------------------------------------------------------------------------------------
// Crawl-Datei
// ---------------------------------------------------------------------------------------------------------------

/// (`private_targets`, `private_targets_exceptions`) aus `q_manifest`.
fn manifest(path: &Path) -> (Option<String>, Option<String>) {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let get = |key: &str| {
        f.conn()
            .query_row("SELECT value FROM q_manifest WHERE key = ?1", [key], |r| {
                r.get::<_, Option<String>>(0)
            })
            .unwrap()
    };
    (get("private_targets"), get("private_targets_exceptions"))
}

fn block_without_list() -> (Option<String>, Option<String>) {
    (Some("block".into()), Some("0".into()))
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    url_id: i64,
    crawled: i64,
    status_code: Option<i64>,
    status: Option<String>,
}

fn row(path: &Path, address: &str) -> Option<Row> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    f.conn()
        .query_row(
            "SELECT url_id, crawled, status_code, status FROM q_urls WHERE address = ?1",
            [address],
            |r| {
                Ok(Row {
                    url_id: r.get(0)?,
                    crawled: r.get(1)?,
                    status_code: r.get(2)?,
                    status: r.get(3)?,
                })
            },
        )
        .ok()
}

fn all_rows(path: &Path) -> Vec<(String, Option<i64>, Option<String>, i64)> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT address, status_code, status, crawled FROM q_urls ORDER BY address")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn id_of(path: &Path, address: &str) -> i64 {
    row(path, address)
        .unwrap_or_else(|| panic!("Zeile {address} fehlt: {:?}", all_rows(path)))
        .url_id
}

/// Die URL ist bearbeitet und als blockiert wegen privaten Ziels eingetragen (Statuscode 0).
fn assert_blocked(path: &Path, address: &str) {
    let r =
        row(path, address).unwrap_or_else(|| panic!("Zeile {address} fehlt: {:?}", all_rows(path)));
    assert_eq!(
        (r.crawled, r.status_code, r.status.as_deref()),
        (1, Some(0), Some(BLOCKED)),
        "{address}"
    );
}

fn assert_fetched(path: &Path, address: &str) {
    let r =
        row(path, address).unwrap_or_else(|| panic!("Zeile {address} fehlt: {:?}", all_rows(path)));
    assert_eq!(
        (r.crawled, r.status_code),
        (1, Some(200)),
        "{address}: {r:?}"
    );
}

fn ids(ids: &[i64]) -> Value {
    json!({"selection": {"kind": "ids", "ids": ids}})
}

// ---------------------------------------------------------------------------------------------------------------
// Ausgangslage „block ohne Positivliste“ über den MCP-Dienst der App
// ---------------------------------------------------------------------------------------------------------------

struct Protected {
    _dir: tempfile::TempDir,
    app: App,
    p: Fixture,
    i: Fixture,
    file: PathBuf,
}

/// MCP-Crawl mit Schutz von `www.site.test/`; `/` verlinkt `/a` und `intern.site.test/geheim`. Nach dem Lauf:
/// `/a` abgerufen, `intern…/geheim` blockiert, privater Server 0 Verbindungen, Manifest `block`/`0`.
async fn protected_crawl(proxy: Option<&Fixture>) -> Protected {
    let p = Fixture::start("127.0.0.1:0", false).await;
    let i = Fixture::start("[::1]:0", false).await;
    p.set_links(vec!["/a".into(), intern(&i, "/geheim")]);
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), proxy.map(|x| x.port));
    attach_net(&app);
    mcp_start(&app, www(&p, "/"), profile(vec![])).await;
    wait_state(&app, CrawlState::Completed).await;
    let file = current_file(&app);
    assert_fetched(&file, &www(&p, "/a"));
    assert_blocked(&file, &intern(&i, "/geheim"));
    assert_eq!(i.connections(), 0, "Voraussetzung: privater Server");
    assert_eq!(manifest(&file), block_without_list(), "Voraussetzung");
    Protected {
        _dir: dir,
        app,
        p,
        i,
        file,
    }
}

// ===============================================================================================================
// block ohne Positivliste: die App führt geschützt weiter
// ===============================================================================================================

// spec: OUT-275
// Klärung 7: „Die Desktop-App führt einen mit block begonnenen Crawl geschützt weiter – Fortsetzen … mit demselben
// Schutz wie ein Crawl ihres MCP-Servers und ohne Positivliste; der Crawl bleibt block.“ Akzeptanz „Fortsetzen“: „private
// Ziele werden weiter abgelehnt … (Fixture-Server zählt 0 Requests an private Ziele)“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resume_of_a_block_crawl_runs_protected_and_stays_block() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let p = Fixture::start("127.0.0.1:0", true).await;
    let i = Fixture::start("[::1]:0", false).await;
    p.set_links(vec!["/hold".into(), "/p2".into(), intern(&i, "/geheim")]);
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    attach_net(&app);
    mcp_start(&app, www(&p, "/"), profile(vec![])).await;
    // Pausieren, während `/hold` in Arbeit ist; danach `/hold` freigeben.
    wait_until("Abruf von /hold", || p.hits("/hold") > 0).await;
    let a = app.clone();
    let pause = tokio::spawn(async move { a.dispatch(ctx(), "crawl.pause", Value::Null).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    p.release();
    pause.await.unwrap().expect("crawl.pause");
    wait_state(&app, CrawlState::Paused).await;
    let file = current_file(&app);
    assert_eq!(p.hits("/p2"), 0, "Voraussetzung: /p2 noch offen");
    assert!(
        row(&file, &intern(&i, "/geheim")).is_none_or(|r| r.crawled == 0),
        "Voraussetzung: privates Ziel noch offen: {:?}",
        all_rows(&file)
    );
    assert_eq!(manifest(&file), block_without_list(), "Voraussetzung");

    let r = outcome(&app, "crawl.resume", Value::Null).await;
    assert!(
        r.is_ok(),
        "crawl.resume für block-Crawl ohne Positivliste: {r:?}"
    );
    wait_until("Abruf von /p2 nach Fortsetzen", || p.hits("/p2") > 0).await;
    wait_state(&app, CrawlState::Completed).await;

    assert_fetched(&file, &www(&p, "/p2"));
    assert_blocked(&file, &intern(&i, "/geheim"));
    assert_eq!(i.connections(), 0, "Verbindung zum privaten Ziel");
    assert_eq!(manifest(&file), block_without_list());
}

// spec: OUT-275
// Klärung 7: „URLs hinzufügen“ läuft für einen block-Crawl ohne Positivliste geschützt; der Crawl bleibt block.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn add_urls_on_a_block_crawl_runs_protected_and_stays_block() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let c = protected_crawl(None).await;
    let (public, private) = (www(&c.p, "/neu"), intern(&c.i, "/neu"));
    let r = outcome(&c.app, "crawl.addUrls", json!({"urls": [public, private]})).await;
    assert!(
        r.is_ok(),
        "crawl.addUrls für block-Crawl ohne Positivliste: {r:?}"
    );
    wait_until("Abruf der hinzugefügten URL", || c.p.hits("/neu") > 0).await;
    wait_state(&c.app, CrawlState::Completed).await;

    assert_fetched(&c.file, &public);
    assert_blocked(&c.file, &private);
    assert_eq!(c.i.connections(), 0, "Verbindung zum privaten Ziel");
    assert_eq!(manifest(&c.file), block_without_list());
}

// spec: OUT-275
// Klärung 7: „Neu crawlen“ läuft für einen block-Crawl ohne Positivliste geschützt; der Crawl bleibt block.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn recrawl_on_a_block_crawl_runs_protected_and_stays_block() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let c = protected_crawl(None).await;
    let (public, private) = (www(&c.p, "/a"), intern(&c.i, "/geheim"));
    let before = c.p.hits("/a");
    let r = outcome(
        &c.app,
        "crawl.recrawl",
        ids(&[id_of(&c.file, &public), id_of(&c.file, &private)]),
    )
    .await;
    assert!(
        r.is_ok(),
        "crawl.recrawl für block-Crawl ohne Positivliste: {r:?}"
    );
    wait_until("erneuter Abruf von /a", || c.p.hits("/a") > before).await;
    wait_state(&c.app, CrawlState::Completed).await;

    assert_fetched(&c.file, &public);
    assert_blocked(&c.file, &private);
    assert_eq!(c.i.connections(), 0, "Verbindung zum privaten Ziel");
    assert_eq!(manifest(&c.file), block_without_list());
}

// spec: OUT-275
// Abschnitt „Fortsetzen“: „Ein mit block begonnener Crawl wird in jeder Oberfläche nur mit Zielschutz fortgesetzt“;
// Klärung 7 gilt für jeden mit block begonnenen Crawl ohne Positivliste, auch einen der Kommandozeile. Die CLI crawlt
// `http://www.site.test:<port>/` mit eigener Host-Auflösung `www.site.test=127.0.0.1` (CRAWL-123): nicht gelistet, also
// „Blocked (private target)“ und 0 Verbindungen (Klärung 6). In der App gilt 127.0.0.1 per Testschnittstelle als
// öffentlich: „Neu crawlen“ ruft die Start-URL ab, „URLs hinzufügen“ blockiert `intern.site.test` (→ ::1), der Crawl
// bleibt block. (Eine Start-URL mit wörtlicher IP-Adresse taugt dafür nicht: Die Einstufung der Testschnittstelle gilt
// für Adressen, die der Schutz prüft; eine wörtliche private Adresse in der URL weist schon die Vorprüfung der
// MCP-Regel nach AGENT-020 ab.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cli_block_crawl_is_continued_protected_in_the_app() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let p = Fixture::start("127.0.0.1:0", false).await;
    let i = Fixture::start("[::1]:0", false).await;
    let home = tempfile::tempdir().unwrap();
    let start = www(&p, "/");
    let file = cli_crawl(
        home.path(),
        start.clone(),
        vec!["www.site.test=127.0.0.1".into()],
        &["--private-targets".into(), "block".into()],
    )
    .await;
    assert_eq!(p.connections(), 0, "Voraussetzung: CLI blockiert Loopback");
    assert_blocked(&file, &start);
    assert_eq!(manifest(&file), block_without_list(), "Voraussetzung");

    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    attach_net(&app);
    open_file(&app, &file).await;
    let r = outcome(&app, "crawl.recrawl", ids(&[id_of(&file, &start)])).await;
    assert!(r.is_ok(), "crawl.recrawl für CLI-Crawl mit block: {r:?}");
    wait_until("Abruf der Start-URL", || p.hits("/") > 0).await;
    wait_state(&app, CrawlState::Completed).await;
    assert_fetched(&file, &start);
    assert_eq!(manifest(&file), block_without_list());

    let (public, private) = (www(&p, "/neu"), intern(&i, "/neu"));
    let r = outcome(&app, "crawl.addUrls", json!({"urls": [public, private]})).await;
    assert!(r.is_ok(), "crawl.addUrls für CLI-Crawl mit block: {r:?}");
    wait_until("Abruf der hinzugefügten URL", || p.hits("/neu") > 0).await;
    wait_state(&app, CrawlState::Completed).await;
    assert_fetched(&file, &public);
    assert_blocked(&file, &private);
    assert_eq!(i.connections(), 0, "Verbindung zum privaten Ziel");
    assert_eq!(manifest(&file), block_without_list());
}

// spec: OUT-275
// Klärung 5: Für Crawls, die über MCP gestartet oder fortgesetzt werden, verbindet der Schutz direkt, ein eingestellter
// Proxy wird nicht benutzt; die Ablehnung vor dem Crawl gilt nur für das CLI. Klärung 7: Die App führt mit demselben
// Schutz wie ein Crawl ihres MCP-Servers weiter – also auch mit manuellem Proxy keine Ablehnung und 0 Verbindungen zum
// Proxy.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn protected_continuation_connects_directly_despite_a_manual_proxy() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let proxy = Fixture::start("127.0.0.1:0", false).await;
    let c = protected_crawl(Some(&proxy)).await;
    let (public, private) = (www(&c.p, "/neu"), intern(&c.i, "/neu"));
    let r = outcome(&c.app, "crawl.addUrls", json!({"urls": [public, private]})).await;
    assert!(r.is_ok(), "crawl.addUrls mit manuellem Proxy: {r:?}");
    wait_until("Abruf der hinzugefügten URL", || c.p.hits("/neu") > 0).await;
    wait_state(&c.app, CrawlState::Completed).await;

    assert_fetched(&c.file, &public);
    assert_blocked(&c.file, &private);
    assert_eq!(proxy.connections(), 0, "Verbindungen zum Proxy");
    assert_eq!(c.i.connections(), 0, "Verbindung zum privaten Ziel");
    assert_eq!(manifest(&c.file), block_without_list());
}

// ===============================================================================================================
// block mit Positivliste: die App lehnt ab
// ===============================================================================================================

fn catalog(lang: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("apps")
        .join("desktop")
        .join("src")
        .join("i18n")
        .join("errors")
        .join("i18n")
        .join(format!("{lang}.ftl"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn catalog_text(lang: &str, key: &str) -> Option<String> {
    catalog(lang).lines().find_map(|line| {
        line.strip_prefix(key)
            .and_then(|rest| rest.trim_start().strip_prefix('='))
            .map(|v| v.trim().to_owned())
    })
}

/// Ablehnung mit Hinweis: Fehler, dessen Schlüssel in beiden Sprachkatalogen einen Text hat, der den Fall „Liste
/// erlaubter interner Hosts“ nennt; kein Request; Datei und Manifest unverändert.
async fn assert_refused(app: &App, p: &Fixture, file: &Path, name: &str, args: Value) {
    let rows = all_rows(file);
    let requests = p.requests();
    let err = outcome(app, name, args).await.expect_err(&format!(
        "{name}: für block-Crawl mit Positivliste nicht abgelehnt"
    ));
    // Ein fälschlich gestarteter Abruf hätte Zeit, die Fixture zu erreichen.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(p.requests(), requests, "{name}: Request trotz Ablehnung");
    assert_eq!(all_rows(file), rows, "{name}: Crawl-Datei verändert");
    assert_eq!(manifest(file), (Some("block".into()), Some("1".into())));
    assert!(!err.message_key.is_empty(), "{name}: kein Hinweis: {err:?}");
    for (lang, host, list) in [("de", "host", "liste"), ("en", "host", "list")] {
        let text = catalog_text(lang, &err.message_key)
            .unwrap_or_else(|| panic!("{name}: Hinweis {} fehlt in {lang}.ftl", err.message_key));
        let lower = text.to_lowercase();
        assert!(
            lower.contains(host) && lower.contains(list),
            "{name}: Hinweis {} ({lang}) nennt die Liste erlaubter interner Hosts nicht: {text}",
            err.message_key
        );
    }
    eprintln!("{name}: {} ({:?})", err.message_key, err.code);
}

// spec: OUT-275
// Klärung 7: „Hatte der Crawl eine Positivliste (private_targets_exceptions = 1), lehnt die App die drei Wege wie bisher
// mit einem Hinweis ab und ändert nichts.“ Hier: Fortsetzen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resume_of_a_block_crawl_with_allow_list_is_refused() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let p = Fixture::start("127.0.0.1:0", false).await;
    let home = tempfile::tempdir().unwrap();
    let file = cli_crawl_with_exceptions(home.path(), &p).await;
    // Wie ein unterbrochener Crawl: Zustand „Pausiert“.
    CrawlFile::open(&file, OpenMode::ReadWrite)
        .unwrap()
        .set_meta("state", "Paused")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    attach_net(&app);
    open_file(&app, &file).await;
    assert_refused(&app, &p, &file, "crawl.resume", Value::Null).await;
}

// spec: OUT-275
// Klärung 7, Positivliste: URLs hinzufügen wird abgelehnt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn add_urls_on_a_block_crawl_with_allow_list_is_refused() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let p = Fixture::start("127.0.0.1:0", false).await;
    let home = tempfile::tempdir().unwrap();
    let file = cli_crawl_with_exceptions(home.path(), &p).await;
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    attach_net(&app);
    open_file(&app, &file).await;
    let added = format!("http://eigen.test:{}/neu", p.port);
    assert_refused(&app, &p, &file, "crawl.addUrls", json!({"urls": [added]})).await;
}

// spec: OUT-275
// Klärung 7, Positivliste: Neu crawlen wird abgelehnt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn recrawl_on_a_block_crawl_with_allow_list_is_refused() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let p = Fixture::start("127.0.0.1:0", false).await;
    let home = tempfile::tempdir().unwrap();
    let file = cli_crawl_with_exceptions(home.path(), &p).await;
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    attach_net(&app);
    open_file(&app, &file).await;
    let id = id_of(&file, &format!("http://eigen.test:{}/a", p.port));
    assert_refused(&app, &p, &file, "crawl.recrawl", ids(&[id])).await;
}

// ===============================================================================================================
// ohne Schutz: wie bisher
// ===============================================================================================================

struct Unprotected {
    _dir: tempfile::TempDir,
    app: App,
    i: Fixture,
    file: PathBuf,
}

/// Crawl der Oberfläche ohne Schutz von `www.site.test/`; beide Server auf Loopback (private Ziele), Namen über die
/// Host-Auflösung der Konfiguration. `/` verlinkt `links` (Platzhalter `{intern}` = Adresse des zweiten Servers).
async fn unprotected_crawl(hold: bool, links: &[&str]) -> (Unprotected, Fixture) {
    let p = Fixture::start("127.0.0.1:0", hold).await;
    let i = Fixture::start("127.0.0.1:0", false).await;
    p.set_links(
        links
            .iter()
            .map(|l| l.replace("{intern}", &intern(&i, "")))
            .collect(),
    );
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    ui_start(
        &app,
        www(&p, "/"),
        &profile(vec!["*.site.test=127.0.0.1".into()]),
    )
    .await;
    let file = current_file(&app);
    (
        Unprotected {
            _dir: dir,
            app,
            i,
            file,
        },
        p,
    )
}

// spec: OUT-275
// „Ohne Schalter ändert sich nichts: App und CLI verhalten sich wie bisher.“ Ein ohne Schutz begonnener Crawl wird
// fortgesetzt, und das private Ziel (Loopback) wird abgerufen; Manifest `allow`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resume_of_an_unprotected_crawl_fetches_private_targets_as_before() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let (c, p) = unprotected_crawl(true, &["/hold", "/p2", "{intern}/geheim"]).await;
    wait_until("Abruf von /hold", || p.hits("/hold") > 0).await;
    let a = c.app.clone();
    let pause = tokio::spawn(async move { a.dispatch(ctx(), "crawl.pause", Value::Null).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    p.release();
    pause.await.unwrap().expect("crawl.pause");
    wait_state(&c.app, CrawlState::Paused).await;
    assert_eq!(
        c.i.hits("/geheim"),
        0,
        "Voraussetzung: privates Ziel noch offen"
    );

    let r = outcome(&c.app, "crawl.resume", Value::Null).await;
    assert!(r.is_ok(), "crawl.resume ohne Schutz: {r:?}");
    wait_until("Abruf des privaten Ziels", || c.i.hits("/geheim") > 0).await;
    wait_state(&c.app, CrawlState::Completed).await;
    assert_fetched(&c.file, &intern(&c.i, "/geheim"));
    assert_eq!(manifest(&c.file), (Some("allow".into()), Some("0".into())));
}

// spec: OUT-275
// Ohne Schutz wie bisher: URLs hinzufügen ruft ein privates Ziel ab.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn add_urls_on_an_unprotected_crawl_fetches_private_targets_as_before() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let (c, _p) = unprotected_crawl(false, &["/a"]).await;
    wait_state(&c.app, CrawlState::Completed).await;
    let added = intern(&c.i, "/neu");
    let r = outcome(&c.app, "crawl.addUrls", json!({"urls": [added]})).await;
    assert!(r.is_ok(), "crawl.addUrls ohne Schutz: {r:?}");
    wait_until("Abruf des privaten Ziels", || c.i.hits("/neu") > 0).await;
    wait_state(&c.app, CrawlState::Completed).await;
    assert_fetched(&c.file, &added);
    assert_eq!(manifest(&c.file), (Some("allow".into()), Some("0".into())));
}

// spec: OUT-275
// Ohne Schutz wie bisher: Neu crawlen ruft ein privates Ziel erneut ab.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn recrawl_on_an_unprotected_crawl_fetches_private_targets_as_before() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let (c, _p) = unprotected_crawl(false, &["/a", "{intern}/geheim"]).await;
    wait_state(&c.app, CrawlState::Completed).await;
    let target = intern(&c.i, "/geheim");
    assert_eq!(
        c.i.hits("/geheim"),
        1,
        "Voraussetzung: privates Ziel abgerufen"
    );
    let r = outcome(&c.app, "crawl.recrawl", ids(&[id_of(&c.file, &target)])).await;
    assert!(r.is_ok(), "crawl.recrawl ohne Schutz: {r:?}");
    wait_until("erneuter Abruf des privaten Ziels", || {
        c.i.hits("/geheim") > 1
    })
    .await;
    wait_state(&c.app, CrawlState::Completed).await;
    assert_fetched(&c.file, &target);
    assert_eq!(manifest(&c.file), (Some("allow".into()), Some("0".into())));
}

// spec: OUT-275
// Klärung 3: `OPENSPIDER_PRIVATE_TARGETS` bindet das CLI und `openspider mcp`, nicht die Desktop-App („Ohne Schalter
// ändert sich nichts: App … wie bisher“). Mit der Variable `block` in der Prozessumgebung führt die App einen Crawl ohne
// Schutz weiter wie bisher.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_environment_variable_does_not_bind_the_app_continuation() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    std::env::set_var("OPENSPIDER_PRIVATE_TARGETS", "block");
    let (c, _p) = unprotected_crawl(false, &["/a"]).await;
    wait_state(&c.app, CrawlState::Completed).await;
    let added = intern(&c.i, "/neu");
    let r = outcome(&c.app, "crawl.addUrls", json!({"urls": [added]})).await;
    clean_process_env();
    assert!(
        r.is_ok(),
        "crawl.addUrls mit Variable in der Umgebung: {r:?}"
    );
    wait_until("Abruf des privaten Ziels", || c.i.hits("/neu") > 0).await;
    wait_state(&c.app, CrawlState::Completed).await;
    assert_fetched(&c.file, &added);
    assert_eq!(manifest(&c.file), (Some("allow".into()), Some("0".into())));
}

// spec: OUT-275
// Klärung 17 (mit Klärung 14): Eine Positivliste ohne `block` zählt nicht (`private_targets_exceptions = 0`, Crawl
// `allow`). Die App führt einen solchen Crawl wie jeden Crawl ohne Schutz weiter; das private Ziel wird abgerufen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_allow_list_without_block_does_not_count_and_the_app_continues_as_before() {
    let _g = SERIAL.lock().await;
    clean_process_env();
    let p = Fixture::start("127.0.0.1:0", false).await;
    let home = tempfile::tempdir().unwrap();
    let file = cli_crawl(
        home.path(),
        format!("http://eigen.test:{}/", p.port),
        vec!["eigen.test=127.0.0.1".into()],
        &[
            "--allow-private-host".into(),
            format!("eigen.test:{}", p.port),
        ],
    )
    .await;
    assert_eq!(
        manifest(&file),
        (Some("allow".into()), Some("0".into())),
        "Klärung 17: Positivliste ohne block zählt nicht"
    );
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    open_file(&app, &file).await;
    let added = format!("http://eigen.test:{}/neu", p.port);
    let r = outcome(&app, "crawl.addUrls", json!({"urls": [added]})).await;
    assert!(r.is_ok(), "crawl.addUrls (Positivliste ohne block): {r:?}");
    wait_until("Abruf des privaten Ziels", || p.hits("/neu") > 0).await;
    wait_state(&app, CrawlState::Completed).await;
    assert_fetched(&file, &added);
    assert_eq!(manifest(&file), (Some("allow".into()), Some("0".into())));
}

// ===============================================================================================================
// Entfernen
// ===============================================================================================================

/// „Entfernen“ wird angenommen, löscht die Zeile, ruft nichts ab und ändert das Manifest nicht.
async fn assert_remove_allowed(app: &App, servers: &[&Fixture], file: &Path, address: &str) {
    let manifest_before = manifest(file);
    let requests: Vec<usize> = servers.iter().map(|s| s.connections()).collect();
    let id = id_of(file, address);
    let r = outcome(app, "crawl.remove", ids(&[id])).await;
    let value = r.unwrap_or_else(|e| panic!("crawl.remove {address}: {e:?}"));
    assert_eq!(value["count"], json!(1), "crawl.remove {address}: {value}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(row(file, address).is_none(), "{address}: Zeile noch da");
    assert_eq!(
        servers.iter().map(|s| s.connections()).collect::<Vec<_>>(),
        requests,
        "crawl.remove {address}: Verbindung zu einem Fixture-Server"
    );
    assert_eq!(manifest(file), manifest_before, "{address}: Manifest");
}

// spec: OUT-275
// Klärung 7: „Entfernen ruft nichts ab und bleibt für jeden Crawl erlaubt.“ Geprüft für block ohne Positivliste,
// block mit Positivliste und ohne Schutz.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remove_is_allowed_for_every_crawl_and_fetches_nothing() {
    let _g = SERIAL.lock().await;
    clean_process_env();

    // block ohne Positivliste (MCP-Crawl der App): das blockierte und ein abgerufenes Ziel entfernen.
    let c = protected_crawl(None).await;
    assert_remove_allowed(&c.app, &[&c.p, &c.i], &c.file, &intern(&c.i, "/geheim")).await;
    assert_remove_allowed(&c.app, &[&c.p, &c.i], &c.file, &www(&c.p, "/a")).await;

    // block mit Positivliste (CLI).
    let p = Fixture::start("127.0.0.1:0", false).await;
    let home = tempfile::tempdir().unwrap();
    let file = cli_crawl_with_exceptions(home.path(), &p).await;
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path(), None);
    attach_net(&app);
    open_file(&app, &file).await;
    assert_remove_allowed(
        &app,
        &[&p],
        &file,
        &format!("http://eigen.test:{}/a", p.port),
    )
    .await;

    // ohne Schutz (Crawl der Oberfläche).
    let (u, up) = unprotected_crawl(false, &["/a", "{intern}/geheim"]).await;
    wait_state(&u.app, CrawlState::Completed).await;
    assert_remove_allowed(&u.app, &[&up, &u.i], &u.file, &intern(&u.i, "/geheim")).await;
}
