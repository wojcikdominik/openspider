//! S1d (06 OUT-275, Klärung 7 und 8): Fortsetzen eines Crawls über das CLI (`--load-crawl <datei> --resume`) gegen die
//! Fixture `s1b-zielschutz` (`os-testsite` auf Loopback, Request-Log je Host).
//!
//! * Ein mit `block` begonnener Crawl wird nur mit `block` fortgesetzt; sonst Exit-Code 2 vor jedem Request und ohne
//!   Änderung der Datei. Die Positivliste gilt aus dem aktuellen Aufruf, die Proxy-Regel wie beim Start.
//! * Ein ohne Schutz begonnener Crawl wird mit und ohne `block` fortgesetzt; das Manifest steht danach auf `allow`.
//!
//! Hostnamen unter `.test` lenkt `--resolve *.test=127.0.0.1` (ohne Port) auf den Fixture-Server. Kein Test verbindet
//! nach außen.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::{Env, Run};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{fixtures_root, SiteOptions, TestSite};

const BLOCKED: &str = "Blocked (private target)";

/// Variablen, die das Verhalten des Zielschutzes ändern; aus der Umgebung des Testprozesses nie erben.
const CLEARED: [&str; 10] = [
    "OPENSPIDER_PRIVATE_TARGETS",
    "OPENSPIDER_ALLOW_PRIVATE_HOSTS",
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
];

async fn site() -> TestSite {
    TestSite::start_dir_with(
        fixtures_root().join("s1b-zielschutz"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

async fn run(env: &Env, vars: &[(&str, &str)], args: Vec<String>) -> Run {
    let mut cmd = env.command();
    for name in CLEARED {
        cmd.env_remove(name);
    }
    for (k, v) in vars {
        cmd.env(k, v);
    }
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Testauflösung für `.test`, ein Thread, keine Wiederholungen der robots.txt, dazu `extra`.
fn args(extra: &[&str]) -> Vec<String> {
    let mut v = strings(&[
        "--resolve",
        "*.test=127.0.0.1",
        "--set",
        "threads=1",
        "--set",
        "robots.retries=0",
    ]);
    v.extend(strings(extra));
    v
}

/// Die einzige Crawl-Datei des Datenordners.
fn crawl_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// (`private_targets`, `private_targets_exceptions`) aus dem Manifest.
fn protection(path: &Path) -> (String, String) {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let m: BTreeMap<String, Option<String>> = file.manifest().unwrap().into_iter().collect();
    (
        m["private_targets"].clone().unwrap_or_default(),
        m["private_targets_exceptions"].clone().unwrap_or_default(),
    )
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

/// Inhalt der Datei, der sich bei einem abgewiesenen Fortsetzen nicht ändern darf: `crawl_meta`, URLs, Warteschlange.
fn file_state(path: &Path) -> Vec<String> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut out = Vec::new();
    for sql in [
        "SELECT key || '=' || COALESCE(value, '') FROM crawl_meta ORDER BY key",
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

/// (Statuscode, Status) einer URL.
fn status(path: &Path, url: &str) -> Option<(i64, String)> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.conn()
        .query_row(
            "SELECT COALESCE(status_code, -1), COALESCE(status, '') FROM urls WHERE url = ?1",
            [url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
}

/// Startet einen Crawl von `http://eigen.test:<port>/`, der nach einer URL mit „Limit erreicht“ endet; mit `block`
/// steht `eigen.test:<port>` auf der Positivliste.
async fn limited(site: &TestSite, env: &Env, block: bool) -> PathBuf {
    let port = site.port();
    let listed = format!("eigen.test:{port}");
    let start = format!("http://eigen.test:{port}/");
    let mut extra = vec!["--crawl", &start, "--max-urls", "1"];
    if block {
        extra.extend([
            "--private-targets",
            "block",
            "--allow-private-host",
            &listed,
        ]);
    }
    let out = run(env, &[], args(&extra)).await;
    assert_eq!(out.code, 0, "{}", out.dump());
    let path = crawl_file(env);
    assert_eq!(
        status(&path, &start).map(|s| s.0),
        Some(200),
        "{}",
        out.dump()
    );
    path
}

fn resume_args(path: &Path, extra: &[&str]) -> Vec<String> {
    let mut v = strings(&[
        "--load-crawl",
        path.to_str().unwrap(),
        "--resume",
        "--max-urls",
        "1000",
    ]);
    v.extend(args(extra));
    v
}

// spec: OUT-275
// Ein mit `block` begonnener Crawl: Fortsetzen ohne `block` (kein Schalter, `--private-targets allow`, Variable
// `allow`) endet mit Exit-Code 2 vor jedem Request, die Datei bleibt unverändert, der Hinweis nennt den Weg.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_block_crawl_does_not_resume_without_block_exit_2_and_no_request() {
    let site = site().await;
    let env = Env::new();
    let path = limited(&site, &env, true).await;
    assert_eq!(protection(&path), pair("block", "1"));
    let requests = site.total_requests();
    let before = file_state(&path);

    for (vars, extra) in [
        (vec![], vec![]),
        (vec![], vec!["--private-targets", "allow"]),
        (vec![("OPENSPIDER_PRIVATE_TARGETS", "allow")], vec![]),
        (
            vec![("OPENSPIDER_PRIVATE_TARGETS", "allow")],
            vec!["--private-targets", "allow"],
        ),
    ] {
        let out = run(&env, &vars, resume_args(&path, &extra)).await;
        assert_eq!(out.code, 2, "{vars:?} {extra:?}: {}", out.dump());
        assert!(
            out.stderr.contains("--private-targets block"),
            "{}",
            out.dump()
        );
        assert!(out.stderr.contains("Zielschutz"), "{}", out.dump());
        assert_eq!(
            site.total_requests(),
            requests,
            "{vars:?} {extra:?}: kein Request"
        );
        assert_eq!(
            file_state(&path),
            before,
            "{vars:?} {extra:?}: Datei unverändert"
        );
    }
}

// spec: OUT-275
// Fortsetzen mit `block`: Die Positivliste gilt aus dem aktuellen Aufruf; ohne sie wird `eigen.test` jetzt abgelehnt.
// Das Manifest bleibt `block`, die Ausnahme aus dem ersten Lauf bleibt `1`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_with_block_takes_the_allow_list_from_the_current_call() {
    let site = site().await;
    let port = site.port();
    let page = format!("http://eigen.test:{port}/seite");

    // Ohne Positivliste: die eingereihte Seite endet als „Blocked (private target)“, kein Request an sie.
    let env = Env::new();
    let path = limited(&site, &env, true).await;
    let out = run(
        &env,
        &[("OPENSPIDER_PRIVATE_TARGETS", "block")],
        resume_args(&path, &[]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_eq!(status(&path, &page), Some((0, BLOCKED.to_string())));
    assert_eq!(site.count("eigen.test", "/seite"), 0);
    assert_eq!(protection(&path), pair("block", "1"));

    // Mit Positivliste im Aufruf: die Seite wird abgerufen.
    let env = Env::new();
    let path = limited(&site, &env, true).await;
    let listed = format!("eigen.test:{port}");
    let out = run(
        &env,
        &[],
        resume_args(
            &path,
            &[
                "--private-targets",
                "block",
                "--allow-private-host",
                &listed,
            ],
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_eq!(status(&path, &page).map(|s| s.0), Some(200));
    assert!(site.count("eigen.test", "/seite") >= 1);
    assert_eq!(protection(&path), pair("block", "1"));
}

// spec: OUT-275
// Die Proxy-Regel gilt beim Fortsetzen wie beim Start: `block` mit wirksamem Proxy → Exit-Code 2, kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_with_block_keeps_the_proxy_rule() {
    let site = site().await;
    let env = Env::new();
    let path = limited(&site, &env, true).await;
    let requests = site.total_requests();
    let before = file_state(&path);
    let listed = format!("eigen.test:{}", site.port());
    let out = run(
        &env,
        &[("HTTPS_PROXY", "http://127.0.0.1:9")],
        resume_args(
            &path,
            &[
                "--private-targets",
                "block",
                "--allow-private-host",
                &listed,
            ],
        ),
    )
    .await;
    assert_eq!(out.code, 2, "{}", out.dump());
    assert!(out.stderr.contains("Proxy"), "{}", out.dump());
    assert_eq!(site.total_requests(), requests);
    assert_eq!(file_state(&path), before);
}

// spec: OUT-275
// Ein ohne Schutz begonnener Crawl: Fortsetzen mit `block` ist erlaubt, das Manifest bleibt `allow` (Klärung 8);
// eine Positivliste setzt die Ausnahme. Fortsetzen ohne Schutz geht wie bisher.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_allow_crawl_resumes_with_or_without_block_and_stays_allow() {
    let site = site().await;
    let port = site.port();
    let listed = format!("eigen.test:{port}");

    let env = Env::new();
    let path = limited(&site, &env, false).await;
    assert_eq!(protection(&path), pair("allow", "0"));
    let out = run(
        &env,
        &[],
        resume_args(
            &path,
            &[
                "--private-targets",
                "block",
                "--allow-private-host",
                &listed,
            ],
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_eq!(protection(&path), pair("allow", "1"));

    let env = Env::new();
    let path = limited(&site, &env, false).await;
    let out = run(&env, &[], resume_args(&path, &[])).await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_eq!(
        status(&path, &format!("http://eigen.test:{port}/seite")).map(|s| s.0),
        Some(200)
    );
    assert_eq!(protection(&path), pair("allow", "0"));
}
