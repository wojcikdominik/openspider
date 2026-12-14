// acceptance: independent
//! Hilfen der unabhängigen Abnahmetests S1b (Zielschutz im CLI, OUT-275). Eingebunden über `mod acceptance_s1b_support;`.
//!
//! Alles läuft über das Binary `openspider` als Kindprozess: eigener Datenordner je Aufruf, bereinigte Umgebung (keine
//! geerbten `OPENSPIDER_*`- und Proxy-Variablen), Fixture-Server `os-testsite` auf Loopback mit Request-Log, die
//! Crawl-Datei wird danach über die `q_`-Sichten gelesen. Fixtures entstehen je Test in einem Temp-Ordner, weil die
//! Seiten die Ports eines zweiten Servers enthalten.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};

use crate::common::{Env, Run};

/// Statustext einer abgelehnten URL (OUT-275 „Ausgabe“, derselbe Wert wie AGENT-020).
pub const BLOCKED: &str = "Blocked (private target)";

/// Proxy-Variablen, die im Kindprozess nie aus der Umgebung des Build-Rechners stammen dürfen.
pub const PROXY_VARS: [&str; 8] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
];

/// Laufender Fixture-Server samt Ordner (der Ordner muss so lange leben wie der Server).
pub struct Site {
    pub site: TestSite,
    _dir: tempfile::TempDir,
}

impl Site {
    pub fn port(&self) -> u16 {
        self.site.port()
    }

    /// Alle Requests an diesen Server (gleich welcher Host, welcher Pfad).
    pub fn total(&self) -> usize {
        self.site.requests().len()
    }

    /// Angenommene TCP-Verbindungen.
    pub fn connections(&self) -> usize {
        self.site.connections()
    }

    /// Requests mit diesem Host (ohne Port).
    pub fn for_host(&self, host: &str) -> usize {
        let host = host.to_ascii_lowercase();
        self.site
            .requests()
            .iter()
            .filter(|r| r.host == host)
            .count()
    }

    /// Hosts aller Requests (zur Fehlermeldung).
    pub fn log(&self) -> Vec<String> {
        self.site
            .requests()
            .iter()
            .map(|r| format!("{} {}{}", r.method, r.host, r.path_and_query))
            .collect()
    }
}

/// Startet einen Fixture-Server über einen neuen Ordner mit den angegebenen Dateien.
pub async fn site_with(files: &[(&str, String)]) -> Site {
    let dir = tempfile::tempdir().unwrap();
    for (name, body) in files {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }
    let site = TestSite::start_dir_with(
        dir.path(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar");
    Site { site, _dir: dir }
}

/// Eine schlichte Site: Startseite mit Link auf `/seite.html`, beide 200.
pub async fn plain_site() -> Site {
    site_with(&[
        (
            "index.html",
            "<!doctype html><html><head><title>Start</title></head><body>\
             <a href=\"/seite.html\">Seite</a></body></html>"
                .to_string(),
        ),
        (
            "seite.html",
            "<!doctype html><html><head><title>Seite</title></head><body><p>Text</p></body></html>"
                .to_string(),
        ),
    ])
    .await
}

/// Kommando mit eigenem Datenordner und bereinigter Umgebung.
pub fn command(env: &Env) -> Command {
    let mut cmd = env.command();
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy().into_owned();
        if k.starts_with("OPENSPIDER_") && k != "OPENSPIDER_HOME" && k != "OPENSPIDER_SECRET_STORE"
        {
            cmd.env_remove(&key);
        }
    }
    // Sicherheitshalber auch die beiden Variablen dieses Eintrags, falls sie nicht in der Umgebung stehen.
    cmd.env_remove("OPENSPIDER_PRIVATE_TARGETS");
    cmd.env_remove("OPENSPIDER_ALLOW_PRIVATE_HOSTS");
    for v in PROXY_VARS {
        cmd.env_remove(v);
    }
    cmd
}

/// Führt das Binary mit Argumenten und zusätzlichen Umgebungsvariablen aus, ohne die Laufzeit zu blockieren.
pub async fn run(env: &Env, args: &[String], envs: &[(&str, &str)]) -> Run {
    let mut cmd = command(env);
    cmd.args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

/// `Vec<String>` aus Literalen.
pub fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

/// Eine Zeile aus `q_urls`.
#[derive(Debug, Clone)]
pub struct UrlRow {
    pub address: String,
    pub status_code: Option<i64>,
    pub status: Option<String>,
}

/// Die einzige Crawl-Datei des Datenordners.
pub fn only_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "genau eine Crawl-Datei erwartet: {files:?}");
    files[0].clone()
}

/// Alle Zeilen von `q_urls`.
pub fn q_urls(path: &Path) -> Vec<UrlRow> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT address, status_code, status FROM q_urls ORDER BY url_id")
        .unwrap();
    stmt.query_map([], |r| {
        Ok(UrlRow {
            address: r.get(0)?,
            status_code: r.get(1)?,
            status: r.get(2)?,
        })
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

/// `q_manifest` als Schlüssel → Wert.
pub fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT key, CAST(value AS TEXT) FROM q_manifest")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Zeile zu einer Adresse.
pub fn row<'a>(rows: &'a [UrlRow], address: &str) -> &'a UrlRow {
    rows.iter()
        .find(|r| r.address == address)
        .unwrap_or_else(|| panic!("{address} fehlt in q_urls: {rows:#?}"))
}

/// Prüft „Statuscode 0, Status Blocked (private target)“.
pub fn assert_blocked(r: &UrlRow) {
    assert_eq!(r.status_code, Some(0), "{r:?}");
    assert_eq!(r.status.as_deref(), Some(BLOCKED), "{r:?}");
}

/// Prüft „abgerufen mit 200“.
pub fn assert_ok(r: &UrlRow) {
    assert_eq!(r.status_code, Some(200), "{r:?}");
}

/// Eigener kleiner TCP-Zähler (als „Proxy“): zählt angenommene Verbindungen und schließt sie sofort.
pub struct ConnCounter {
    pub port: u16,
    count: Arc<AtomicUsize>,
}

impl ConnCounter {
    pub fn start() -> ConnCounter {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stream.is_ok() {
                    c.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        ConnCounter { port, count }
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}
