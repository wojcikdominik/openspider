// acceptance: independent
//! Hilfen der unabhängigen Abnahmetests zu CRAWL-156 (Budget und Body-Grenze externer Prüfungen, `limits.*`).
//!
//! Routen entstehen zur Laufzeit als `scenario.toml` in einem Temp-Ordner. Alle Hosts liegen unter `.test` und werden
//! per `--resolve` auf den Fixture-Server auf Loopback gelenkt, gleich welcher Port in der URL steht.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};

#[path = "../common/mod.rs"]
pub mod common;

pub use common::{resolve, Env, Run};

/// Host der gecrawlten Website.
pub const S: &str = "site.test";
/// Fremder Host.
pub const E: &str = "ext.test";
/// Wartepunkt („wartet bis zu n, sonst Abbruch“), kein Budget.
pub const WAIT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------
// Routen
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct Route {
    pub host: String,
    pub path: String,
    pub status: Option<u16>,
    pub location: Option<String>,
    pub body: Option<String>,
    pub content_type: Option<String>,
    pub delay_ms: Option<u64>,
    pub body_size: Option<usize>,
    pub chunked: bool,
    pub encoding: Option<&'static str>,
}

impl Route {
    pub fn delayed(mut self, ms: u64) -> Route {
        self.delay_ms = Some(ms);
        self
    }
    pub fn sized(mut self, bytes: usize) -> Route {
        self.body_size = Some(bytes);
        self
    }
    pub fn chunked(mut self) -> Route {
        self.chunked = true;
        self
    }
    pub fn encoded(mut self, e: &'static str) -> Route {
        self.encoding = Some(e);
        self
    }
}

pub fn a(href: &str) -> String {
    format!("<p><a href=\"{href}\">Link</a></p>")
}

pub fn img(src: &str) -> String {
    format!("<p><img src=\"{src}\" alt=\"Bild\"></p>")
}

/// HTML-Seite mit Titel = `Titel <Pfad>` und diesem Body-Inhalt.
pub fn html(host: &str, path: &str, inner: &str) -> Route {
    Route {
        host: host.into(),
        path: path.into(),
        body: Some(format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>Titel {path}</title></head>\
             <body><h1>Kopf {path}</h1>{inner}</body></html>"
        )),
        content_type: Some("text/html; charset=utf-8".into()),
        ..Route::default()
    }
}

/// HTML-Seite mit genau diesen Hyperlinks, in dieser Reihenfolge.
pub fn page<L: AsRef<str>>(host: &str, path: &str, links: &[L]) -> Route {
    let inner: String = links.iter().map(|l| a(l.as_ref())).collect();
    html(host, path, &inner)
}

pub fn leaf(host: &str, path: &str) -> Route {
    html(host, path, "")
}

pub fn redirect(host: &str, path: &str, to: &str) -> Route {
    Route {
        host: host.into(),
        path: path.into(),
        status: Some(301),
        location: Some(to.into()),
        body: Some(String::new()),
        content_type: Some("text/plain".into()),
        ..Route::default()
    }
}

pub fn text(host: &str, path: &str, status: u16, body: &str) -> Route {
    Route {
        host: host.into(),
        path: path.into(),
        status: Some(status),
        body: Some(body.into()),
        content_type: Some("text/plain".into()),
        ..Route::default()
    }
}

fn toml_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn scenario_toml(routes: &[Route]) -> String {
    let mut t = String::new();
    for r in routes {
        t.push_str(&format!(
            "\n[[route]]\npath = {}\nhost = {}\n",
            toml_str(&r.path),
            toml_str(&r.host)
        ));
        if let Some(s) = r.status {
            t.push_str(&format!("status = {s}\n"));
        }
        if let Some(l) = &r.location {
            t.push_str(&format!("location = {}\n", toml_str(l)));
        }
        if let Some(b) = &r.body {
            t.push_str(&format!("body = {}\n", toml_str(b)));
        }
        if let Some(c) = &r.content_type {
            t.push_str(&format!("content_type = {}\n", toml_str(c)));
        }
        if let Some(d) = r.delay_ms {
            t.push_str(&format!("delay_ms = {d}\n"));
        }
        if let Some(n) = r.body_size {
            t.push_str(&format!("body_size = {n}\n"));
        }
        if r.chunked {
            t.push_str("chunked = true\n");
        }
        if let Some(e) = r.encoding {
            t.push_str(&format!("encoding = \"{e}\"\n"));
        }
    }
    t
}

pub struct Fixture {
    pub site: TestSite,
    _dir: Option<tempfile::TempDir>,
}

async fn start(dir: &Path) -> TestSite {
    TestSite::start_dir_with(
        dir.to_path_buf(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

pub async fn serve(routes: &[Route]) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("scenario.toml"), scenario_toml(routes)).unwrap();
    let site = start(dir.path()).await;
    Fixture {
        site,
        _dir: Some(dir),
    }
}

/// Fixture mit `scenario.toml` aus dem Repository.
pub async fn serve_dir(dir: &Path) -> Fixture {
    Fixture {
        site: start(dir).await,
        _dir: None,
    }
}

// ---------------------------------------------------------------------------------------------------------
// Request-Log
// ---------------------------------------------------------------------------------------------------------

/// Anfragen an einen Host außer robots.txt, in Eingangsreihenfolge.
pub fn requests(site: &TestSite, host: &str) -> Vec<String> {
    site.requests()
        .into_iter()
        .filter(|r| r.host == host && r.path() != "/robots.txt")
        .map(|r| r.path_and_query)
        .collect()
}

/// Alle Anfragen außer robots.txt an Hosts außer `site.test`, als `host/pfad`.
pub fn foreign_requests(site: &TestSite) -> Vec<String> {
    site.requests()
        .into_iter()
        .filter(|r| r.host != S && r.path() != "/robots.txt")
        .map(|r| format!("{}{}", r.host, r.path_and_query))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// Aufrufe des Binaries
// ---------------------------------------------------------------------------------------------------------

fn scrubbed(env: &Env) -> Command {
    let mut cmd = env.command();
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy().into_owned();
        let ours = k == "OPENSPIDER_HOME" || k == "OPENSPIDER_SECRET_STORE";
        let proxy = matches!(
            k.to_ascii_uppercase().as_str(),
            "HTTP_PROXY" | "HTTPS_PROXY" | "ALL_PROXY" | "NO_PROXY"
        );
        if (k.starts_with("OPENSPIDER_") && !ours) || proxy {
            cmd.env_remove(&k);
        }
    }
    cmd
}

pub async fn run(env: &Env, args: Vec<String>) -> Run {
    let mut cmd = scrubbed(env);
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

pub fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// Crawl ab `start` mit einem Thread; `sets` sind `--set`-Werte (spätere gewinnen), `extra` weitere Argumente.
pub fn crawl_args(start: &str, resolve: &str, sets: &[&str], extra: &[&str]) -> Vec<String> {
    let mut v = strings(&["--crawl", start, "--resolve", resolve]);
    for s in ["speed.threads=1", "robots.retries=0"].iter().chain(sets) {
        v.push("--set".into());
        v.push((*s).to_owned());
    }
    v.extend(strings(extra));
    v
}

pub fn resume_args(file: &Path, resolve: &str, sets: &[&str]) -> Vec<String> {
    let id = file.file_stem().unwrap().to_string_lossy().into_owned();
    let mut v = strings(&["--load-crawl", &id, "--resume", "--resolve", resolve]);
    for s in ["robots.retries=0"].iter().chain(sets) {
        v.push("--set".into());
        v.push((*s).to_owned());
    }
    v
}

pub fn only_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// Ein beendeter Crawl mit seiner Umgebung.
pub struct Done {
    pub env: Env,
    pub file: PathBuf,
}

/// Crawlt `http://site.test/` bis zum Ende.
pub async fn crawl(fx: &Fixture, sets: &[&str]) -> Done {
    crawl_from(fx, "http://site.test/", sets).await
}

pub async fn crawl_from(fx: &Fixture, start: &str, sets: &[&str]) -> Done {
    let env = Env::new();
    let r = run(&env, crawl_args(start, &resolve(&fx.site), sets, &[])).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let file = only_file(&env);
    Done { env, file }
}

pub fn spawn(env: &Env, args: Vec<String>) -> Child {
    let mut cmd = scrubbed(env);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().expect("openspider startbar")
}

pub fn send_sigint(child: &Child) {
    #[cfg(unix)]
    {
        let pid = i32::try_from(child.id()).unwrap();
        // SAFETY: `kill` mit der PID eines eigenen Kindprozesses.
        let rc = unsafe { libc::kill(pid, libc::SIGINT) };
        assert_eq!(rc, 0, "kill(SIGINT) fehlgeschlagen");
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{GenerateConsoleCtrlEvent, CTRL_BREAK_EVENT};
        // SAFETY: Prozessgruppe eines eigenen Kindprozesses (CREATE_NEW_PROCESS_GROUP in `spawn`).
        let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) };
        assert_ne!(sent, 0, "Strg+Untbr nicht zustellbar");
    }
}

pub fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "Wartepunkt nicht erreicht: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Startet den Crawl, wartet auf die Anfrage `host` + `path` und pausiert ihn dann per Signal (Exit 130).
pub async fn pause_at(env: &Env, fx: &Fixture, args: Vec<String>, host: &str, path: &str) {
    let child = spawn(env, args);
    wait_until(path, || fx.site.count(host, path) >= 1);
    send_sigint(&child);
    let out =
        tokio::task::spawn_blocking(move || Run::from_output(child.wait_with_output().unwrap()))
            .await
            .unwrap();
    assert_eq!(out.code, 130, "{}", out.dump());
}

/// Wie [`pause_at`], beendet den Prozess aber hart, sobald `ready` für die Crawl-Datei gilt.
pub async fn kill_at(
    env: &Env,
    fx: &Fixture,
    args: Vec<String>,
    host: &str,
    path: &str,
    ready: impl Fn(&Path) -> bool,
) {
    let mut child = spawn(env, args);
    wait_until(path, || fx.site.count(host, path) >= 1);
    wait_until("Stand in der Crawl-Datei", || {
        env.crawl_files().first().is_some_and(|p| ready(p))
    });
    child.kill().unwrap();
    child.wait().unwrap();
    // Ein Crawl gilt nach 10 s ohne Heartbeat als unterbrochen (CRAWL-125/128); vorher lehnt `--resume` ab.
    let file = only_file(env);
    wait_until("Zustand Incomplete", || {
        manifest(&file)
            .get("state")
            .is_some_and(|s| s.as_deref() == Some("Incomplete"))
    });
}

// ---------------------------------------------------------------------------------------------------------
// Leseschnittstelle
// ---------------------------------------------------------------------------------------------------------

pub type Manifest = BTreeMap<String, Option<String>>;

pub fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn manifest(path: &Path) -> Manifest {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM q_manifest")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Ganzzahliger Manifest-Schlüssel; der Schlüssel muss vorhanden und gesetzt sein.
pub fn key(path: &Path, name: &str) -> u64 {
    let m = manifest(path);
    m.get(name)
        .unwrap_or_else(|| panic!("Schlüssel {name} fehlt"))
        .as_deref()
        .unwrap_or_else(|| panic!("Schlüssel {name} ist NULL"))
        .parse()
        .unwrap()
}

/// Eine Zeile aus `q_urls`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub internal: bool,
    pub crawled: bool,
    pub code: Option<i64>,
    pub status: Option<String>,
    pub title: Option<String>,
    pub h1: Option<String>,
    pub size: Option<i64>,
    pub outlinks: i64,
}

pub fn rows(path: &Path) -> BTreeMap<String, Row> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT address, is_internal, crawled, status_code, status, title_1, h1_1, size_bytes, \
             (SELECT count(*) FROM links l WHERE l.source_id = url_id) FROM q_urls",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Row {
                    internal: r.get::<_, i64>(1)? == 1,
                    crawled: r.get::<_, i64>(2)? == 1,
                    code: r.get(3)?,
                    status: r.get(4)?,
                    title: r.get(5)?,
                    h1: r.get(6)?,
                    size: r.get(7)?,
                    outlinks: r.get(8)?,
                },
            ))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

pub fn row(path: &Path, address: &str) -> Row {
    let all = rows(path);
    all.get(address)
        .unwrap_or_else(|| panic!("{address} fehlt in q_urls: {:?}", all.keys()))
        .clone()
}

/// Grund, mit dem eine nicht abgerufene URL in der Datei steht.
pub fn reason(path: &Path, address: &str) -> Option<String> {
    open(path)
        .conn()
        .query_row(
            "SELECT not_crawled_reason FROM urls WHERE address = ?1",
            [address],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("{address}: {e}"))
}

/// Verschiedene Linkziele (aufgelöst) einer Quellseite.
pub fn link_targets(path: &Path, source: &str) -> BTreeSet<String> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT DISTINCT t.address FROM links l JOIN urls s ON s.id = l.source_id \
             JOIN urls t ON t.id = l.target_id WHERE s.address = ?1",
        )
        .unwrap();
    let rows = stmt.query_map([source], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Prüft die beiden Schlüssel aus CRAWL-156.
#[track_caller]
pub fn assert_external(path: &Path, checked: u64, skipped: u64) {
    let got = (
        key(path, "external_urls_checked"),
        key(path, "external_urls_skipped"),
    );
    assert_eq!(
        got,
        (checked, skipped),
        "external_urls_checked, external_urls_skipped; Zeilen:\n{:#?}",
        rows(path)
    );
}

/// Ein Budget macht den Crawl nicht unvollständig (CRAWL-154/156).
#[track_caller]
pub fn assert_unrestricted(path: &Path) {
    let m = manifest(path);
    let get = |k: &str| m.get(k).cloned().flatten();
    assert_eq!(get("state").as_deref(), Some("Completed"), "{m:?}");
    assert_eq!(get("end_reason").as_deref(), Some("queue_empty"), "{m:?}");
    assert_eq!(get("completeness").as_deref(), Some("complete"), "{m:?}");
    assert_eq!(get("restricted").as_deref(), Some("0"), "{m:?}");
    assert_eq!(get("queue_remaining").as_deref(), Some("0"), "{m:?}");
}

/// Spalten „Address“ → („Status Code“, „Status“) eines Tabs („Internal“, „External“) aus dem CSV-Export.
pub async fn exported(d: &Done, tab: &str) -> BTreeMap<String, (String, String)> {
    let out = format!("out-{}", tab.to_lowercase());
    let args = strings(&[
        "--load-crawl",
        &d.file.to_string_lossy(),
        "--export-tabs",
        &format!("{tab}:All"),
        "--output-folder",
        &out,
        "--overwrite",
    ]);
    let r = run(&d.env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let csv = d
        .env
        .work
        .path()
        .join(&out)
        .join(format!("{}_all.csv", tab.to_lowercase()));
    let rows = common::read_csv(&csv);
    let (addr, code, status) = (
        common::column(&rows, "Address"),
        common::column(&rows, "Status Code"),
        common::column(&rows, "Status"),
    );
    addr.into_iter().zip(code.into_iter().zip(status)).collect()
}

// ---------------------------------------------------------------------------------------------------------
// Server, der nie zu Ende antwortet
// ---------------------------------------------------------------------------------------------------------

/// Was der Server nach dem Kopf sendet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Endless {
    /// Leerzeichen, `Transfer-Encoding: chunked`.
    Chunked,
    /// Leerzeichen ohne Längenangabe (Ende = Verbindungsende).
    UntilClose,
    /// `Content-Length` von 10 MB, 200 KB davon werden gesendet, dann schweigt der Server.
    Stalls,
    /// Endloser gzip-Strom aus ungepackten Blöcken, `Transfer-Encoding: chunked`.
    Gzip,
}

/// Kleiner HTTP-Server auf Loopback: robots.txt = 404, jeder andere Pfad antwortet nach [`Endless`]. Gesendet wird in
/// Stücken zu 16 KB mit 50 ms Abstand, damit die Puffer des Betriebssystems die Zählung nicht verfälschen.
pub struct EndlessServer {
    pub port: u16,
    sent: Arc<AtomicU64>,
    open: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl EndlessServer {
    pub fn start(kind: Endless) -> EndlessServer {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let sent = Arc::new(AtomicU64::new(0));
        let open = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, o, st) = (sent.clone(), open.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if st.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(conn) = conn else { continue };
                let (s, o, st) = (s.clone(), o.clone(), st.clone());
                std::thread::spawn(move || {
                    let _ = answer(conn, kind, &s, &o, &st);
                });
            }
        });
        EndlessServer {
            port,
            sent,
            open,
            stop,
        }
    }

    /// Gesendete Body-Bytes ohne Rahmen; wartet, bis die Gegenseite die Verbindungen beendet hat.
    pub fn sent_after_close(&self) -> u64 {
        wait_until("Verbindung beendet", || {
            self.open.load(Ordering::SeqCst) == 0
        });
        self.sent.load(Ordering::SeqCst)
    }
}

impl Drop for EndlessServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn answer(
    mut conn: std::net::TcpStream,
    kind: Endless,
    sent: &AtomicU64,
    open: &AtomicU64,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    conn.set_nodelay(true)?;
    loop {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if conn.read(&mut byte)? == 0 {
                return Ok(());
            }
            head.push(byte[0]);
        }
        if head.starts_with(b"GET /robots.txt") {
            conn.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
            continue;
        }
        open.fetch_add(1, Ordering::SeqCst);
        let r = endless(&mut conn, kind, sent, stop);
        open.fetch_sub(1, Ordering::SeqCst);
        return r;
    }
}

fn endless(
    conn: &mut std::net::TcpStream,
    kind: Endless,
    sent: &AtomicU64,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    const PIECE: usize = 16 * 1024;
    let mut head =
        String::from("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n");
    match kind {
        Endless::Chunked => head.push_str("Transfer-Encoding: chunked\r\n"),
        Endless::Gzip => {
            head.push_str("Transfer-Encoding: chunked\r\nContent-Encoding: gzip\r\n");
        }
        Endless::Stalls => head.push_str("Content-Length: 10000000\r\n"),
        Endless::UntilClose => {}
    }
    head.push_str("\r\n");
    conn.write_all(head.as_bytes())?;
    if kind == Endless::Gzip {
        // gzip-Kopf (RFC 1952), als eigener Chunk.
        conn.write_all(b"a\r\n\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\xff\r\n")?;
    }
    let spaces = vec![b' '; PIECE];
    // Ungepackter deflate-Block (RFC 1951, 3.2.4): Kopfbyte 0, Länge, Einerkomplement der Länge, Daten.
    let mut stored = vec![0u8];
    stored.extend((PIECE as u16).to_le_bytes());
    stored.extend((!(PIECE as u16)).to_le_bytes());
    stored.extend(&spaces);
    let mut total = 0usize;
    while !stop.load(Ordering::SeqCst) {
        if kind == Endless::Stalls && total >= 200 * 1024 {
            // Schweigen, bis die Gegenseite schließt.
            let mut b = [0u8; 1];
            let _ = conn.read(&mut b)?;
            return Ok(());
        }
        match kind {
            Endless::Chunked | Endless::Gzip => {
                let data = if kind == Endless::Gzip {
                    &stored
                } else {
                    &spaces
                };
                let mut frame = format!("{:x}\r\n", data.len()).into_bytes();
                frame.extend(data);
                frame.extend(b"\r\n");
                conn.write_all(&frame)?;
            }
            Endless::UntilClose | Endless::Stalls => conn.write_all(&spaces)?,
        }
        total += PIECE;
        sent.fetch_add(PIECE as u64, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Steht die Adresse schon in der (vielleicht noch entstehenden) Crawl-Datei?
pub fn stored(path: &Path, address: &str) -> bool {
    CrawlFile::open(path, OpenMode::ReadOnly).is_ok_and(|f| {
        f.conn()
            .query_row(
                "SELECT count(*) FROM urls WHERE address = ?1",
                [address],
                |r| r.get::<_, i64>(0),
            )
            .is_ok_and(|n| n > 0)
    })
}

// ---------------------------------------------------------------------------------------------------------
// Website mit Startordner `/blog/` (CRAWL-009/010)
// ---------------------------------------------------------------------------------------------------------

pub const FOLDER_START: &str = "http://site.test/blog/";
pub const FOLDER_SET: &str = "scope.subfolder_only=true";

/// `/blog/langsam` antwortet nach `slow_ms`; währenddessen warten bei einem Thread alle späteren URLs. Außerhalb des
/// Ordners liegen Seiten, die über Link, Weiterleitung (`ziel`) und Canonical (`kanon`) gefunden
/// werden; jede verlinkt auf eine Adresse, die nie angefragt werden darf. `/shop/back` leitet in den Ordner zurück
/// (CRAWL-017: wird normal gecrawlt).
///
/// `tests/fixtures/crawl-files/s5a-ordner-v1.1.1.ospider` ist mit diesen Routen und [`frame_route`] entstanden (dort
/// bindet `/blog/vor` zusätzlich `<iframe src="/shop/rahmen">` ein): Quellstand `v1.1.1`, ein Thread,
/// `scope.subfolder_only=true`, `robots.retries=0`, SIGINT während `/blog/langsam`. Abgerufen sind darin `/blog/`,
/// `/blog/weiter`, `/blog/vor` und `/blog/langsam`, alles andere wartet.
pub fn folder_routes(slow_ms: u64) -> Vec<Route> {
    let mut vor = leaf(S, "/blog/vor");
    vor.body = vor.body.map(|b| {
        b.replace(
            "</head>",
            "<link rel=\"canonical\" href=\"http://site.test/shop/kanon\"></head>",
        )
    });
    let start: String = [
        "/blog/weiter",
        "/blog/vor",
        "/blog/langsam",
        "/shop/",
        "/shop/back",
        "/hilfe",
        "/blog/a",
        "http://ext.test/e",
    ]
    .iter()
    .map(|l| a(l))
    .chain([img("/assets/logo.png")])
    .collect();
    let mut logo = text(S, "/assets/logo.png", 200, "kein echtes Bild");
    logo.content_type = Some("image/png".into());
    vec![
        html(S, "/blog/", &start),
        redirect(S, "/blog/weiter", "/shop/ziel"),
        vor,
        page(S, "/blog/langsam", &["/shop/spaet"]).delayed(slow_ms),
        page(S, "/blog/a", &["/shop/", "/blog/b", "/hilfe/spaet"]),
        leaf(S, "/blog/b"),
        page(S, "/blog/neu", &["/blog/neu2"]),
        leaf(S, "/blog/neu2"),
        page(S, "/shop/", &["/shop/nie-1", "/blog/nie-2"]),
        redirect(S, "/shop/back", "/blog/neu"),
        page(S, "/shop/ziel", &["/shop/nie-3"]),
        page(S, "/shop/kanon", &["/shop/nie-4"]),
        page(S, "/shop/spaet", &["/blog/nie-6"]),
        page(S, "/hilfe", &["/hilfe/nie-7"]),
        page(S, "/hilfe/spaet", &["/blog/nie-8"]),
        logo,
        page(
            E,
            "/e",
            &["http://ext.test/nie-9", "http://site.test/blog/nie-10"],
        ),
    ]
}

/// Rahmen außerhalb des Ordners; sein Link darf nie angefragt werden.
pub fn frame_route() -> Route {
    page(S, "/shop/rahmen", &["/shop/nie-5"])
}

/// Ausgewertete Seiten des Ordners aus [`folder_routes`].
pub const INSIDE: [&str; 7] = [
    "/blog/",
    "/blog/vor",
    "/blog/langsam",
    "/blog/a",
    "/blog/b",
    "/blog/neu",
    "/blog/neu2",
];
/// Externe Prüfungen auf dem eigenen Host mit HTML-Antwort aus [`folder_routes`].
pub const OUTSIDE: [&str; 6] = [
    "/shop/",
    "/shop/ziel",
    "/shop/kanon",
    "/shop/spaet",
    "/hilfe",
    "/hilfe/spaet",
];
/// Alle Anfragen an den eigenen Host: [`INSIDE`], [`OUTSIDE`], zwei Weiterleitungen, ein Bild.
pub const FOLDER_REQUESTS: usize = 7 + 6 + 3;
/// Geprüfte externe URLs: [`OUTSIDE`], `/shop/back` und `ext.test/e`; das Bild ist eine interne Ressource
/// (Klärung 2 vor dem Bau von S4 und S5).
pub const FOLDER_CHECKED: u64 = 6 + 2;

pub fn site_url(path: &str) -> String {
    format!("http://site.test{path}")
}

/// Externe Prüfungen auf dem eigenen Host sind abgerufen, stehen als intern in der Datei (CRAWL-010) und sind nicht
/// ausgewertet; die Seiten des Ordners sind es.
#[track_caller]
pub fn assert_folder_evaluation(file: &Path) {
    let all = rows(file);
    for p in OUTSIDE {
        let r = all
            .get(&site_url(p))
            .unwrap_or_else(|| panic!("{p} fehlt: {:?}", all.keys()));
        assert!(r.internal && r.crawled, "{p}: {r:?}");
        assert_eq!(r.code, Some(200), "{p}: {r:?}");
        assert_eq!(
            (&r.title, &r.h1, r.outlinks),
            (&None, &None, 0),
            "{p} wurde ausgewertet"
        );
    }
    for p in INSIDE {
        let r = &all[&site_url(p)];
        assert_eq!(
            r.title.as_deref(),
            Some(format!("Titel {p}").as_str()),
            "{p} wurde nicht ausgewertet: {r:?}"
        );
    }
    let never: Vec<_> = all.keys().filter(|k| k.contains("/nie-")).collect();
    assert!(never.is_empty(), "Links externer Prüfungen: {never:?}");
}

/// Genau die erwarteten Anfragen, keine doppelt.
#[track_caller]
pub fn assert_folder_requests(site: &TestSite) {
    let mut got = requests(site, S);
    got.sort();
    let mut want: Vec<String> = INSIDE
        .iter()
        .chain(&OUTSIDE)
        .chain(&["/blog/weiter", "/shop/back", "/assets/logo.png"])
        .map(|s| (*s).to_owned())
        .collect();
    want.sort();
    assert_eq!(want.len(), FOLDER_REQUESTS);
    assert_eq!(got, want, "Anfragen an den eigenen Host");
    assert_eq!(foreign_requests(site), ["ext.test/e"]);
}

// ---------------------------------------------------------------------------------------------------------
// Website für den Vergleich mit Standardwerten
// ---------------------------------------------------------------------------------------------------------

/// Vom Quellstand `v1.1.1` (ohne CRAWL-156) stammt `tests/fixtures/crawl-files/s5a-standard-v1.1.1.txt`: das
/// Request-Log und die Zeilen dieser Website bei Standardwerten und einem Thread, Format wie [`standard_golden`].
pub fn standard_routes() -> Vec<Route> {
    let mut logo = text(E, "/bild.png", 200, "kein echtes Bild");
    logo.content_type = Some("image/png".into());
    vec![
        html(
            S,
            "/",
            &[
                a("/a"),
                a("http://ext.test/1"),
                a("http://ext.test/2"),
                img("http://ext.test/bild.png"),
                a("/r-extern"),
                a("http://zu.test/x"),
                a("http://weg.test/x"),
                a("http://ext.test/zurueck"),
            ]
            .concat(),
        ),
        page(S, "/a", &["/b", "http://ext.test/1", "http://ext.test/3"]),
        page(S, "/b", &["http://sub.ext.test/4"]),
        redirect(S, "/r-extern", "http://ext.test/5"),
        leaf(S, "/neu"),
        page(E, "/1", &["http://ext.test/nie"]),
        leaf(E, "/2"),
        leaf(E, "/3").sized(300_000).chunked(),
        leaf("sub.ext.test", "/4"),
        redirect(E, "/5", "http://ext.test/6"),
        leaf(E, "/6"),
        redirect(E, "/zurueck", "http://site.test/neu"),
        logo,
        text(
            "zu.test",
            "/robots.txt",
            200,
            "User-agent: *\nDisallow: /\n",
        ),
        text("weg.test", "/robots.txt", 503, ""),
    ]
}

/// Request-Log (samt robots.txt) in Reihenfolge und Zeilen der Datei als Text.
pub fn standard_golden(site: &TestSite, file: &Path) -> String {
    let mut t = String::from("[Anfragen]\n");
    for r in site.requests() {
        t.push_str(&format!("{} {}{}\n", r.method, r.host, r.path_and_query));
    }
    t.push_str("[Zeilen]\n");
    for (address, r) in rows(file) {
        t.push_str(&format!("{address} {r:?}\n"));
    }
    t
}

pub fn crawl_files_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/crawl-files")
}
