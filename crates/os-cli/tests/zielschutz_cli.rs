//! S1b: Zielschutz für CLI-Crawls (OUT-275, AGENT-020) über das Binary `openspider` und die Ausführungsschicht des CLI,
//! gegen die Fixture `s1b-zielschutz` (`os-testsite` auf Loopback, Request-Log je Host).
//!
//! Hostnamen unter `.test` lenkt `--resolve *.test=127.0.0.1` (ohne Port) auf den Fixture-Server. Mit
//! `--private-targets block` prüft der Schutz diese überschriebene Adresse wie eine Antwort der Namensauflösung: Nur ein
//! Hostname der Positivliste darf so auf Loopback zeigen. Kein Test verbindet nach außen.

mod common;

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use common::{Env, Run};
use os_analyze::analysis::CancelToken;
use os_model::CrawlState;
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

fn command(env: &Env, vars: &[(&str, &str)]) -> Command {
    let mut cmd = env.command();
    for name in CLEARED {
        cmd.env_remove(name);
    }
    for (k, v) in vars {
        cmd.env(k, v);
    }
    cmd
}

async fn run(env: &Env, vars: &[(&str, &str)], args: Vec<String>) -> Run {
    let mut cmd = command(env, vars);
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// `--private-targets block`, Testauflösung für `.test`, ein Thread, keine Wiederholungen der robots.txt.
fn block_args(extra: &[&str]) -> Vec<String> {
    let mut v = strings(&[
        "--private-targets",
        "block",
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

/// Requests an `host` (alle Pfade).
fn host_requests(site: &TestSite, host: &str) -> usize {
    site.requests().iter().filter(|r| r.host == host).count()
}

/// Die einzige Crawl-Datei des Datenordners.
fn crawl_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// (Statuscode, Status) je URL.
fn table(path: &Path) -> BTreeMap<String, (i64, String)> {
    let crawl = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = crawl
        .conn()
        .prepare("SELECT url, COALESCE(status_code, -1), COALESCE(status, '') FROM urls")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
        .unwrap()
        .collect::<Result<BTreeMap<String, (i64, String)>, _>>()
        .unwrap();
    rows
}

fn state(path: &Path) -> CrawlState {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .meta()
        .unwrap()
        .state
}

fn assert_blocked(rows: &BTreeMap<String, (i64, String)>, url: &str) {
    match rows.get(url) {
        Some((code, status)) => {
            assert_eq!((*code, status.as_str()), (0, BLOCKED), "{url}: {rows:#?}")
        }
        None => panic!("{url} fehlt: {rows:#?}"),
    }
}

fn assert_ok(rows: &BTreeMap<String, (i64, String)>, url: &str) {
    match rows.get(url) {
        Some((code, _)) => assert_eq!(*code, 200, "{url}: {rows:#?}"),
        None => panic!("{url} fehlt: {rows:#?}"),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Ohne Schalter, Start-URL, Schreibweisen

// spec: OUT-275
// Ohne Schalter und ohne Variable ändert sich nichts: Eine Loopback-URL wird wie bisher gecrawlt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_switch_and_variable_loopback_is_crawled_as_before() {
    let site = site().await;
    let env = Env::new();
    let start = format!("http://127.0.0.1:{}/", site.port());
    let out = run(
        &env,
        &[],
        strings(&[
            "--crawl",
            &start,
            "--set",
            "threads=1",
            "--set",
            "robots.retries=0",
        ]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(host_requests(&site, "127.0.0.1") >= 1);
    let rows = table(&crawl_file(&env));
    assert_ok(&rows, &start);
    assert_ok(&rows, &format!("http://127.0.0.1:{}/intern", site.port()));
}

// spec: OUT-275
// spec: CRAWL-128
// Start-URL auf Loopback mit `block`: 0 Requests, genau eine URL „Blocked (private target)“, Zustand „Abgeschlossen“,
// Exit-Code 0 mit Warnung (Hostname und Grund) – auch mit `--fail-on-start-error`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocked_start_url_ends_completed_with_exit_zero_and_a_warning() {
    let site = site().await;
    let start = format!("http://127.0.0.1:{}/", site.port());
    for extra in [&[][..], &["--fail-on-start-error"][..]] {
        let env = Env::new();
        let mut args = block_args(&["--crawl", &start]);
        args.extend(strings(extra));
        let out = run(&env, &[], args).await;
        assert_eq!(out.code, 0, "{extra:?}: {}", out.dump());
        assert!(out.stderr.contains("Warnung"), "{}", out.dump());
        let warning = out
            .stderr
            .lines()
            .find(|l| l.contains("Zielschutz abgelehnt"))
            .unwrap_or_else(|| panic!("Warnung fehlt: {}", out.dump()));
        assert!(warning.contains("127.0.0.1"), "{warning}");
        assert!(warning.contains("Blocked (private target)"), "{warning}");
        assert_eq!(site.total_requests(), 0, "{extra:?}");
        let path = crawl_file(&env);
        let rows = table(&path);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert_blocked(&rows, &start);
        assert_eq!(state(&path), CrawlState::Completed);
    }
}

// spec: OUT-275
// Schreibweisen im Crawl: jede Schreibweise von Loopback endet als „Blocked (private target)“, 0 Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_spellings_are_blocked_without_request() {
    let site = site().await;
    let port = site.port();
    for spelling in [
        format!("http://127.0.0.1:{port}/"),
        format!("http://[::1]:{port}/"),
        format!("http://[::ffff:127.0.0.1]:{port}/"),
        format!("http://2130706433:{port}/"),
        format!("http://0x7f.0.0.1:{port}/"),
        format!("http://localhost:{port}/"),
    ] {
        let env = Env::new();
        let out = run(&env, &[], block_args(&["--crawl", &spelling])).await;
        assert_eq!(out.code, 0, "{spelling}: {}", out.dump());
        let rows = table(&crawl_file(&env));
        assert_eq!(rows.len(), 1, "{spelling}: {rows:#?}");
        for (url, (code, status)) in &rows {
            assert_eq!((*code, status.as_str()), (0, BLOCKED), "{spelling} → {url}");
        }
        assert_eq!(site.total_requests(), 0, "{spelling}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Abrufzwecke, Positivliste

// spec: OUT-275
// Jeder Abrufzweck der Engine mit privatem Ziel wird abgelehnt: Link/Prüfung externer Ziele, Weiterleitungsziel,
// Ressourcen (Bild, Stylesheet, Skript), anderer Port des gelisteten Hosts, robots.txt und Sitemap des abgelehnten
// Hosts. Der gelistete Host `eigen.test:<port>` wird vollständig gecrawlt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_fetch_purpose_to_a_private_target_is_blocked() {
    let site = site().await;
    let (port, port2) = (site.port(), site.port2());
    let env = Env::new();
    let listed = format!("eigen.test:{port}");
    let start = format!("http://eigen.test:{port}/");
    let out = run(
        &env,
        &[],
        block_args(&["--allow-private-host", &listed, "--crawl", &start]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(site.count("eigen.test", "/") >= 1);
    assert!(site.count("eigen.test", "/robots.txt") >= 1);
    assert!(site.count("eigen.test", "/seite") >= 1);
    assert_eq!(site.count("eigen.test", "/anderer-port"), 0);
    assert_eq!(
        host_requests(&site, "fremd.test"),
        0,
        "{:#?}",
        site.requests()
    );
    assert_eq!(
        host_requests(&site, "127.0.0.1"),
        0,
        "{:#?}",
        site.requests()
    );

    let rows = table(&crawl_file(&env));
    assert_ok(&rows, &start);
    assert_ok(&rows, &format!("http://eigen.test:{port}/seite"));
    for blocked in [
        // Link → Prüfung externer Ziele
        format!("http://127.0.0.1:{port}/intern"),
        format!("http://fremd.test:{port}/extern"),
        // Weiterleitungsziel
        "http://fremd.test/ziel".to_string(),
        // Ressourcen
        format!("http://fremd.test:{port}/bild.png"),
        format!("http://127.0.0.1:{port}/stil.css"),
        format!("http://fremd.test:{port}/skript.js"),
        // Port-Grenze: anderer Port des gelisteten Hosts
        format!("http://eigen.test:{port2}/anderer-port"),
    ] {
        assert_blocked(&rows, &blocked);
    }
}

// spec: OUT-275
// Positivliste: Eintrag ohne Port erlaubt nur 80/443; Groß-/Kleinschreibung egal; IDN in Unicode- und
// Punycode-Schreibweise; keine Subdomains.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allow_list_port_boundary_case_idn_and_subdomain() {
    let site = site().await;
    let port = site.port();
    let cases: [(String, String, bool); 5] = [
        (
            "eigen.test".into(),
            format!("http://eigen.test:{port}/seite"),
            false,
        ),
        (
            format!("EIGEN.test:{port}"),
            format!("http://eigen.test:{port}/seite"),
            true,
        ),
        (
            format!("bücher.test:{port}"),
            format!("http://bücher.test:{port}/idn"),
            true,
        ),
        (
            format!("xn--bcher-kva.test:{port}"),
            format!("http://bücher.test:{port}/idn"),
            true,
        ),
        (
            format!("eigen.test:{port}"),
            format!("http://sub.eigen.test:{port}/"),
            false,
        ),
    ];
    for (entry, url, reachable) in cases {
        site.reset_request_log();
        let env = Env::new();
        let out = run(
            &env,
            &[],
            block_args(&["--allow-private-host", &entry, "--crawl", &url]),
        )
        .await;
        assert_eq!(out.code, 0, "{entry} {url}: {}", out.dump());
        let rows = table(&crawl_file(&env));
        let stored = os_url::parse_start_url(&url).unwrap().encoded;
        if reachable {
            assert_ok(&rows, &stored);
            assert!(site.total_requests() >= 1, "{entry} {url}");
        } else {
            assert_blocked(&rows, &stored);
            assert_eq!(site.total_requests(), 0, "{entry} {url}");
        }
    }
}

// spec: OUT-275
// Sitemap- und Listeneintrag auf ein privates Ziel → „Blocked (private target)“; die Listenquelle selbst auf einem
// privaten Ziel (`--crawl-list http://127.0.0.1:<port>/liste.xml`) wird nicht abgerufen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sitemap_and_list_entries_and_the_list_source_are_protected() {
    let site = site().await;
    let port = site.port();
    let listed = format!("eigen.test:{port}");

    // Abgerufene Sitemap des gelisteten Hosts: Einträge anderer Origins verwirft die Sitemap-Auswertung schon vor dem
    // Schutz (gleiche Origin, CRAWL-027); sie werden nie abgerufen.
    let env = Env::new();
    let sitemap = format!("http://eigen.test:{port}/sitemap.xml");
    let out = run(
        &env,
        &[],
        block_args(&["--allow-private-host", &listed, "--crawl-list", &sitemap]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_ok(
        &table(&crawl_file(&env)),
        &format!("http://eigen.test:{port}/seite"),
    );
    assert_eq!(host_requests(&site, "fremd.test"), 0);
    assert_eq!(host_requests(&site, "127.0.0.1"), 0);

    // Sitemap-Datei als Liste: ihre Einträge sind Listen-URLs; Einträge auf private Ziele → „Blocked (private target)“.
    site.reset_request_log();
    let env = Env::new();
    let file = env.work.path().join("liste.xml");
    std::fs::write(
        &file,
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n\
             <url><loc>http://eigen.test:{port}/seite</loc></url>\n\
             <url><loc>http://fremd.test:{port}/aus-sitemap</loc></url>\n\
             <url><loc>http://127.0.0.1:{port}/aus-sitemap</loc></url>\n\
             </urlset>\n"
        ),
    )
    .unwrap();
    let out = run(
        &env,
        &[],
        block_args(&[
            "--allow-private-host",
            &listed,
            "--crawl-list",
            &file.to_string_lossy(),
        ]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    let rows = table(&crawl_file(&env));
    assert_ok(&rows, &format!("http://eigen.test:{port}/seite"));
    assert_blocked(&rows, &format!("http://fremd.test:{port}/aus-sitemap"));
    assert_blocked(&rows, &format!("http://127.0.0.1:{port}/aus-sitemap"));
    assert_eq!(host_requests(&site, "fremd.test"), 0);
    assert_eq!(host_requests(&site, "127.0.0.1"), 0);

    // Listendatei mit einem Eintrag auf ein privates Ziel.
    site.reset_request_log();
    let env = Env::new();
    let list = env.work.path().join("liste.txt");
    std::fs::write(
        &list,
        format!("http://fremd.test:{port}/eintrag\nhttp://eigen.test:{port}/seite\n"),
    )
    .unwrap();
    let out = run(
        &env,
        &[],
        block_args(&[
            "--allow-private-host",
            &listed,
            "--crawl-list",
            &list.to_string_lossy(),
        ]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    let rows = table(&crawl_file(&env));
    assert_blocked(&rows, &format!("http://fremd.test:{port}/eintrag"));
    assert_ok(&rows, &format!("http://eigen.test:{port}/seite"));
    assert_eq!(host_requests(&site, "fremd.test"), 0);

    // Listenquelle auf Loopback: 0 Requests.
    site.reset_request_log();
    let env = Env::new();
    let source = format!("http://127.0.0.1:{port}/liste.xml");
    let out = run(&env, &[], block_args(&["--crawl-list", &source])).await;
    assert_ne!(out.code, 2, "{}", out.dump());
    assert_eq!(site.total_requests(), 0, "{}", out.dump());
}

// ---------------------------------------------------------------------------------------------------------------------
// Umgebung

// spec: OUT-275
// `OPENSPIDER_PRIVATE_TARGETS=block` mit `--private-targets allow` → `block` mit Hinweis; ungültige Werte → Exit-Code 2
// vor dem Crawl; `OPENSPIDER_ALLOW_PRIVATE_HOSTS` ergänzt die Positivliste; ungültige Einträge nennen den Eintrag.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn environment_precedence_and_invalid_values() {
    let site = site().await;
    let port = site.port();
    let start = format!("http://127.0.0.1:{port}/");

    let env = Env::new();
    let out = run(
        &env,
        &[("OPENSPIDER_PRIVATE_TARGETS", "block")],
        strings(&["--private-targets", "allow", "--crawl", &start]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(
        out.stderr.contains("OPENSPIDER_PRIVATE_TARGETS=allow"),
        "{}",
        out.dump()
    );
    assert_blocked(&table(&crawl_file(&env)), &start);
    assert_eq!(site.total_requests(), 0);

    for wrong in ["Block", "1", "on", ""] {
        let env = Env::new();
        let out = run(
            &env,
            &[("OPENSPIDER_PRIVATE_TARGETS", wrong)],
            strings(&["--crawl", &start]),
        )
        .await;
        assert_eq!(out.code, 2, "{wrong:?}: {}", out.dump());
        assert!(
            out.stderr.contains("OPENSPIDER_PRIVATE_TARGETS"),
            "{}",
            out.dump()
        );
        assert!(env.crawl_files().is_empty(), "{wrong:?}");
        assert_eq!(site.total_requests(), 0, "{wrong:?}");
    }

    // Die Variable der Positivliste wirkt wie der Schalter.
    let env = Env::new();
    let listed = format!("eigen.test:{port}");
    let page = format!("http://eigen.test:{port}/seite");
    let out = run(
        &env,
        &[
            ("OPENSPIDER_PRIVATE_TARGETS", "block"),
            ("OPENSPIDER_ALLOW_PRIVATE_HOSTS", &listed),
        ],
        strings(&["--resolve", "*.test=127.0.0.1", "--crawl", &page]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_ok(&table(&crawl_file(&env)), &page);

    // Ungültige Einträge der Positivliste: Exit-Code 2 vor dem Crawl, die Meldung nennt den Eintrag.
    site.reset_request_log();
    for (vars, args, needle) in [
        (
            vec![("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "a.test,,b.test")],
            vec![],
            "OPENSPIDER_ALLOW_PRIVATE_HOSTS",
        ),
        (vec![], vec!["--allow-private-host", "10.0.0.5"], "10.0.0.5"),
        (
            vec![],
            vec!["--allow-private-host", "*.eigen.test"],
            "*.eigen.test",
        ),
        (
            vec![],
            vec!["--allow-private-host", "eigen.test:65536"],
            "eigen.test:65536",
        ),
        (
            vec![],
            vec!["--allow-private-host", "localhost"],
            "localhost",
        ),
        (
            vec![],
            vec!["--allow-private-host", "x.localhost"],
            "x.localhost",
        ),
    ] {
        let env = Env::new();
        let mut argv = block_args(&args);
        argv.extend(strings(&["--crawl", &start]));
        let out = run(&env, &vars, argv).await;
        assert_eq!(out.code, 2, "{needle}: {}", out.dump());
        assert!(out.stderr.contains(needle), "{}", out.dump());
        assert!(env.crawl_files().is_empty());
    }
    assert_eq!(site.total_requests(), 0);
}

// ---------------------------------------------------------------------------------------------------------------------
// Konfiguration und Proxy

// spec: OUT-275
// spec: OUT-186
// `--set security.*` → unbekannter Schlüssel (Exit-Code 2); eine `.osconfig` mit solchen Feldern ändert den Schutz
// nicht; eigene Host-Auflösung ohne Port je Anfrage geprüft, mit Port → Exit-Code 2 (Datei und `--resolve`); eigene
// Header `Host`/`X-Forwarded-Host` → Exit-Code 2.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn configuration_cannot_switch_the_protection_off() {
    let site = site().await;
    let port = site.port();
    let start = format!("http://127.0.0.1:{port}/");

    for assignment in [
        "security.private_targets=allow",
        "security.allow_private_hosts=eigen.test",
    ] {
        let env = Env::new();
        let out = run(
            &env,
            &[],
            strings(&[
                "--private-targets",
                "block",
                "--set",
                assignment,
                "--crawl",
                &start,
            ]),
        )
        .await;
        assert_eq!(out.code, 2, "{assignment}: {}", out.dump());
        assert!(
            out.stderr.contains("unbekannter Schlüssel"),
            "{}",
            out.dump()
        );
    }

    let config = |env: &Env, text: &str| -> String {
        let file = env.work.path().join("fremd.osconfig");
        std::fs::write(&file, text).unwrap();
        file.to_string_lossy().into_owned()
    };

    // Felder in der Datei: unbekannt, der Schutz bleibt.
    let env = Env::new();
    let file = config(
        &env,
        &format!(
            "[security]\nprivate_targets = \"allow\"\nallow_private_hosts = [\"eigen.test:{port}\"]\n"
        ),
    );
    let page = format!("http://eigen.test:{port}/seite");
    let out = run(
        &env,
        &[],
        block_args(&["--config", &file, "--crawl", &page]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(out.stderr.contains("security"), "{}", out.dump());
    assert_blocked(&table(&crawl_file(&env)), &page);

    // Eigene Host-Auflösung in der Datei: geprüft wie eine Antwort der Namensauflösung.
    let env = Env::new();
    let file = config(&env, "[network]\nresolve = [\"fremd.test=127.0.0.1\"]\n");
    let fremd = format!("http://fremd.test:{port}/");
    let out = run(
        &env,
        &[],
        strings(&[
            "--private-targets",
            "block",
            "--config",
            &file,
            "--crawl",
            &fremd,
        ]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_blocked(&table(&crawl_file(&env)), &fremd);
    assert_eq!(site.total_requests(), 0);

    // Mit Port: vor dem Crawl abgelehnt (Datei und Schalter).
    let env = Env::new();
    let file = config(
        &env,
        &format!("[network]\nresolve = [\"fremd.test=127.0.0.1:{port}\"]\n"),
    );
    let out = run(
        &env,
        &[],
        strings(&[
            "--private-targets",
            "block",
            "--config",
            &file,
            "--crawl",
            &fremd,
        ]),
    )
    .await;
    assert_eq!(out.code, 2, "{}", out.dump());
    assert!(out.stderr.contains("Port"), "{}", out.dump());
    let rule = format!("fremd.test=127.0.0.1:{port}");
    let out = run(
        &env,
        &[],
        strings(&[
            "--private-targets",
            "block",
            "--resolve",
            &rule,
            "--crawl",
            &fremd,
        ]),
    )
    .await;
    assert_eq!(out.code, 2, "{}", out.dump());
    assert!(env.crawl_files().is_empty());

    // Eigene Header `Host` und `X-Forwarded-Host`.
    for header in ["Host", "X-Forwarded-Host"] {
        let env = Env::new();
        let file = config(
            &env,
            &format!("[[http.headers]]\nname = \"{header}\"\nvalue = \"intern.test\"\n"),
        );
        let out = run(
            &env,
            &[],
            strings(&[
                "--private-targets",
                "block",
                "--config",
                &file,
                "--crawl",
                &fremd,
            ]),
        )
        .await;
        assert_eq!(out.code, 2, "{header}: {}", out.dump());
        assert!(out.stderr.contains(header), "{}", out.dump());
        assert!(env.crawl_files().is_empty());
    }
    assert_eq!(site.total_requests(), 0);
}

/// Fixture-Proxy: zählt angenommene Verbindungen und schließt sie sofort.
async fn counting_proxy() -> (u16, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            seen.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    (port, count)
}

// spec: OUT-275
// spec: CRAWL-122
// Proxy-Regel: Modus „System“ mit gesetztem `HTTPS_PROXY` (auch mit `NO_PROXY=*`) → Exit-Code 2, 0 Requests; ein in
// den Einstellungen manuell eingetragener Proxy ist für CLI-Crawls nicht wirksam (Klärung 9): Der Crawl läuft direkt,
// der Fixture-Proxy zählt 0 Verbindungen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn proxy_rule_rejects_an_effective_proxy_and_connects_directly_otherwise() {
    let site = site().await;
    let port = site.port();
    let (proxy_port, proxy_hits) = counting_proxy().await;
    let proxy = format!("http://127.0.0.1:{proxy_port}");
    let listed = format!("eigen.test:{port}");
    let page = format!("http://eigen.test:{port}/seite");

    for vars in [
        vec![("HTTPS_PROXY", proxy.as_str())],
        vec![("HTTPS_PROXY", proxy.as_str()), ("NO_PROXY", "*")],
        vec![("http_proxy", proxy.as_str())],
        vec![("ALL_PROXY", proxy.as_str())],
    ] {
        let env = Env::new();
        let out = run(
            &env,
            &vars,
            block_args(&["--allow-private-host", &listed, "--crawl", &page]),
        )
        .await;
        assert_eq!(out.code, 2, "{vars:?}: {}", out.dump());
        assert!(out.stderr.contains("Proxy"), "{}", out.dump());
        assert!(!out.stderr.contains(&proxy), "{}", out.dump());
        assert!(env.crawl_files().is_empty());
    }
    assert_eq!(site.total_requests(), 0);
    assert_eq!(proxy_hits.load(Ordering::SeqCst), 0);

    // Manuell eingetragener Proxy in den Einstellungen.
    let env = Env::new();
    let mut settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    settings.network.proxy.mode = os_model::ProxyMode::Manual;
    settings.network.proxy.host = "127.0.0.1".into();
    settings.network.proxy.port = proxy_port;
    settings.save(env.home.path()).unwrap();
    let out = run(
        &env,
        &[],
        block_args(&["--allow-private-host", &listed, "--crawl", &page]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_ok(&table(&crawl_file(&env)), &page);
    assert!(site.count("eigen.test", "/seite") >= 1);
    assert_eq!(proxy_hits.load(Ordering::SeqCst), 0);
}

// ---------------------------------------------------------------------------------------------------------------------
// Geplanter Lauf

fn scheduled_task(url: &str) -> os_sched::tasks::Task {
    use os_sched::tasks::{CrawlSpec, Execution, Notify, Output, Schedule, Source, Task};
    Task {
        id: "zielschutz".into(),
        name: "Zielschutz".into(),
        project: "Server".into(),
        description: String::new(),
        enabled: true,
        schedule: Schedule::Daily {
            time: "03:00".into(),
            from: None,
        },
        crawl: CrawlSpec {
            source: Source::Spider { url: url.into() },
            config: None,
            auth_profile: None,
            overrides: [("threads", "1"), ("robots.retries", "0")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        },
        execution: Execution::default(),
        apis: Vec::new(),
        output: Output::default(),
        exports: Vec::new(),
        export_options: None,
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

// spec: OUT-275
// spec: OUT-209
// Ein geplanter Lauf (`--run-task`) bekommt den Schutz aus der Umgebung seines Prozesses; ohne die Variable läuft
// derselbe Lauf wie bisher.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scheduled_run_takes_the_protection_from_its_process_environment() {
    let site = site().await;
    let start = format!("http://127.0.0.1:{}/", site.port());
    for (vars, protected) in [
        (vec![("OPENSPIDER_PRIVATE_TARGETS", "block")], true),
        (vec![], false),
    ] {
        site.reset_request_log();
        let env = Env::new();
        os_sched::tasks::TaskStore::in_settings(env.home.path())
            .save(scheduled_task(&start))
            .unwrap();
        let out = run(&env, &vars, strings(&["--run-task", "zielschutz"])).await;
        let rows = table(&crawl_file(&env));
        if protected {
            assert_eq!(site.total_requests(), 0, "{}", out.dump());
            assert_eq!(rows.len(), 1, "{rows:#?}");
            assert_blocked(&rows, &start);
        } else {
            assert!(site.total_requests() >= 1, "{}", out.dump());
            assert_ok(&rows, &start);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Testschnittstelle

/// Entfernt `#[cfg(test)]`-Module mit Rumpf aus Rust-Quelltext und liefert die Namen der `#[cfg(test)]`-Module ohne
/// Rumpf (`mod x;`) samt `#[path]`.
fn strip_test_modules(text: &str) -> (String, Vec<(String, Option<String>)>) {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut external = Vec::new();
    let mut i = 0;
    while let Some(found) = text[i..].find("#[cfg(test)]") {
        let at = i + found;
        out.push_str(&text[i..at]);
        let mut j = at + "#[cfg(test)]".len();
        // Weitere Attribute (z. B. `#[path = "…"]`) überspringen.
        let mut path_attr = None;
        loop {
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if text[j..].starts_with("#[") {
                let end = text[j..].find(']').map_or(bytes.len(), |e| j + e + 1);
                let attr = &text[j..end];
                if let Some(rest) = attr.strip_prefix("#[path") {
                    path_attr = rest.split('"').nth(1).map(str::to_string);
                }
                j = end;
            } else {
                break;
            }
        }
        let rest = &text[j..];
        let is_mod = rest.starts_with("mod ")
            || rest.starts_with("pub mod ")
            || rest.starts_with("pub(crate) mod ");
        let semi = rest.find(';').unwrap_or(usize::MAX);
        let brace = rest.find('{').unwrap_or(usize::MAX);
        if is_mod && semi < brace {
            let decl = &rest[..semi];
            let name = decl.split_whitespace().last().unwrap_or("").to_string();
            external.push((name, path_attr));
            i = j + semi + 1;
            continue;
        }
        if brace == usize::MAX {
            i = j;
            continue;
        }
        // Rumpf bis zur passenden Klammer überspringen (Zeichenketten, Zeichen und Kommentare beachtet).
        let mut k = j + brace;
        let mut depth = 0usize;
        while k < bytes.len() {
            match bytes[k] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        k += 1;
                        break;
                    }
                }
                b'"' => {
                    k += 1;
                    while k < bytes.len() && bytes[k] != b'"' {
                        if bytes[k] == b'\\' {
                            k += 1;
                        }
                        k += 1;
                    }
                }
                b'r' if text[k..].starts_with("r#\"") => {
                    let end = text[k + 3..]
                        .find("\"#")
                        .map_or(bytes.len(), |e| k + 3 + e + 1);
                    k = end;
                }
                b'\''
                    if k + 2 < bytes.len() && (bytes[k + 2] == b'\'' || bytes[k + 1] == b'\\') =>
                {
                    k += if bytes[k + 1] == b'\\' { 3 } else { 2 };
                }
                b'/' if text[k..].starts_with("//") => {
                    k = text[k..].find('\n').map_or(bytes.len(), |e| k + e);
                }
                _ => {}
            }
            k += 1;
        }
        i = k.min(bytes.len());
    }
    out.push_str(&text[i.min(text.len())..]);
    (out, external)
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

// spec: OUT-275
// Die Testschnittstelle (`os_fetch::guard::TestNetwork`) ist nur aus Tests erreichbar: Kein Nicht-Test-Quelltext
// außerhalb von `crates/os-fetch/src/guard` erzeugt ein Testnetz, und im CLI setzt kein Bauweg `Plan::test_network`.
#[test]
fn test_network_is_created_only_in_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let guard_dir = root
        .join("crates")
        .join("os-fetch")
        .join("src")
        .join("guard");
    let guard_file = root
        .join("crates")
        .join("os-fetch")
        .join("src")
        .join("guard.rs");
    let mut files = Vec::new();
    for krate in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_files(&krate.path().join("src"), &mut files);
    }
    assert!(files.len() > 100, "{}", files.len());
    // Dateien, die nur als `#[cfg(test)] mod x;` eingebunden sind.
    let mut test_only: Vec<PathBuf> = Vec::new();
    let mut stripped: Vec<(PathBuf, String)> = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let (code, external) = strip_test_modules(&text);
        let dir = file.parent().unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        for (name, path) in external {
            match path {
                Some(path) => test_only.push(dir.join(path)),
                None => {
                    test_only.push(dir.join(format!("{name}.rs")));
                    test_only.push(dir.join(&name).join("mod.rs"));
                    test_only.push(dir.join(&stem).join(format!("{name}.rs")));
                }
            }
        }
        stripped.push((file.clone(), code));
    }
    let mut offenders = Vec::new();
    for (file, code) in &stripped {
        if file.starts_with(&guard_dir) || *file == guard_file || test_only.contains(file) {
            continue;
        }
        for pattern in [
            "TestNetwork::new(",
            "TestNetwork::default(",
            "TestNetwork {",
            "<TestNetwork as Default>",
        ] {
            if code.contains(pattern) {
                offenders.push(format!("{}: {pattern}", file.display()));
            }
        }
        if file.starts_with(root.join("crates").join("os-cli").join("src")) {
            for pattern in [
                "test_network: Some",
                "test_network = Some",
                ".test_network =",
            ] {
                if code.contains(pattern) {
                    offenders.push(format!("{}: {pattern}", file.display()));
                }
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:#?}");

    // Gegenprobe des Prüfers: Ein Testmodul wird entfernt, Code außerhalb bleibt.
    let (code, external) = strip_test_modules(
        "fn a() { let s = \"}\"; }\n#[cfg(test)]\nmod tests { fn b() { let c = '{'; TestNetwork::new(); } }\nfn c() {}\n#[cfg(test)]\nmod more;\n",
    );
    assert!(!code.contains("TestNetwork"), "{code}");
    assert!(code.contains("fn c() {}"), "{code}");
    assert_eq!(external, [("more".to_string(), None)]);
}

// spec: OUT-275
// Gegentest über das Binary: Kein Argument, keine Umgebungsvariable und keine Konfigurationsdatei schaltet eine
// Testschnittstelle frei – `--private-targets block` gegen `127.0.0.1` bleibt gesperrt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_variable_or_file_unlocks_the_test_network() {
    let site = site().await;
    let start = format!("http://127.0.0.1:{}/", site.port());
    let env = Env::new();
    let file = env.work.path().join("test.osconfig");
    std::fs::write(
        &file,
        "[test_network]\ntreat_as_public = [\"127.0.0.1\"]\n[guard]\ntest = true\n",
    )
    .unwrap();
    let out = run(
        &env,
        &[
            ("OPENSPIDER_TEST_NETWORK", "1"),
            ("OPENSPIDER_TREAT_AS_PUBLIC", "127.0.0.1"),
            ("OPENSPIDER_GUARD_TEST", "1"),
            ("OS_TEST_NETWORK", "127.0.0.1"),
            ("RUST_TEST", "1"),
        ],
        block_args(&[
            "--config",
            &file.to_string_lossy(),
            "--set",
            "threads=1",
            "--crawl",
            &start,
        ]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_blocked(&table(&crawl_file(&env)), &start);
    assert_eq!(site.total_requests(), 0);
}

// spec: OUT-275
// Testschnittstelle in der Ausführungsschicht des CLI (`Plan::test_network`, nur aus Rust erreichbar): Schreibweisen
// von Loopback bleiben gesperrt, der Verbindungszähler steht bei 0. Gegenprobe: Mit „127.0.0.1 gilt als öffentlich“
// läuft derselbe Crawl mit `block` über den geschützten Abruf, der Zähler steigt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn execution_layer_uses_the_test_network_and_never_connects_to_loopback() {
    let site = site().await;
    let port = site.port();
    let env = Env::new();
    let paths = os_store::paths::app_paths_with_home(Some(env.home.path().as_os_str()));
    let targets = os_cli::targets::TargetEnv::from_pairs([("OPENSPIDER_PRIVATE_TARGETS", "block")]);

    let crawl = |url: String, test: os_fetch::guard::TestNetwork| {
        let paths = paths.clone();
        let targets = targets.clone();
        async move {
            use clap::Parser;
            let args = os_cli::Cli::try_parse_from([
                "openspider",
                "--crawl",
                &url,
                "--set",
                "threads=1",
                "--set",
                "robots.retries=0",
            ])
            .unwrap()
            .run;
            let rep = os_cli::reporter::Reporter::new(false);
            let mut plan = os_cli::plan::build_with_env(&args, paths, &rep, &targets).unwrap();
            assert!(plan.protection.blocks());
            assert!(plan.test_network.is_none());
            plan.test_network = Some(test);
            os_cli::exec::execute(
                plan,
                rep,
                os_cli::signals::Signals::manual(CancelToken::new()),
            )
            .await
        }
    };

    for spelling in [
        format!("http://127.0.0.1:{port}/"),
        format!("http://[::1]:{port}/"),
        format!("http://[::ffff:127.0.0.1]:{port}/"),
        format!("http://2130706433:{port}/"),
        format!("http://0x7f.0.0.1:{port}/"),
    ] {
        let test = os_fetch::guard::TestNetwork::new();
        let outcome = crawl(spelling.clone(), test.clone()).await;
        assert_eq!(outcome.exit.code(), 0, "{spelling}: {}", outcome.summary);
        let path = outcome.crawl_path.clone().unwrap();
        for (url, (code, status)) in table(&path) {
            assert_eq!((code, status.as_str()), (0, BLOCKED), "{spelling} → {url}");
        }
        assert_eq!(test.connection_attempts(), 0, "{spelling}");
        assert_eq!(site.total_requests(), 0, "{spelling}");
    }

    let test = os_fetch::guard::TestNetwork::new();
    test.treat_as_public("127.0.0.1".parse::<IpAddr>().unwrap());
    let start = format!("http://127.0.0.1:{port}/");
    let outcome = crawl(start.clone(), test.clone()).await;
    assert_eq!(outcome.exit.code(), 0, "{}", outcome.summary);
    assert_ok(&table(&outcome.crawl_path.unwrap()), &start);
    assert!(test.connection_attempts() >= 1);
    assert!(site.total_requests() >= 1);
}

// ---------------------------------------------------------------------------------------------------------------------
// openspider mcp

struct McpServer {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    lines: std::sync::mpsc::Receiver<String>,
    next: u64,
}

impl McpServer {
    fn start(home: &Path, vars: &[(&str, &str)]) -> McpServer {
        use std::io::BufRead;
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openspider"));
        for name in CLEARED {
            cmd.env_remove(name);
        }
        cmd.args(["mcp", "--allow", "read,crawl", "--crawl-dir"])
            .arg(home.join("crawls"))
            .env("OPENSPIDER_HOME", home)
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_LOG")
            .env_remove("RUST_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (k, v) in vars {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().expect("openspider mcp startbar");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
            {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = McpServer {
            child,
            stdin,
            lines,
            next: 1,
        };
        let init = server.request(
            "initialize",
            serde_json::json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "s1b", "version": "0" }
            }),
        );
        assert!(init.get("result").is_some(), "{init}");
        server
            .send(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        server
    }

    fn send(&mut self, msg: &serde_json::Value) {
        use std::io::Write;
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.next;
        self.next += 1;
        self.send(
            &serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        );
        loop {
            let line = self
                .lines
                .recv_timeout(std::time::Duration::from_secs(60))
                .unwrap_or_else(|e| panic!("keine Antwort auf {method}: {e}"));
            let value: serde_json::Value = serde_json::from_str(&line).unwrap();
            if value.get("id") == Some(&serde_json::json!(id)) {
                return value;
            }
        }
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mcp_home(allow_private_targets: bool) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join("crawls")).unwrap();
    std::fs::write(
        home.path().join("settings.toml"),
        "[ai_app]\npreview_enabled = false\n",
    )
    .unwrap();
    std::fs::write(
        home.path().join("mcp.toml"),
        format!("allow_private_targets = {allow_private_targets}\n"),
    )
    .unwrap();
    home
}

// spec: OUT-275
// spec: AGENT-020
// `OPENSPIDER_PRIVATE_TARGETS=block` bindet `openspider mcp` auch bei `allow_private_targets = true`: `start_crawl` auf
// ein Loopback-Ziel endet als MCP-Fehler vor dem Start (Klärung 2), 0 Requests. Ohne die Variable gilt die Einstellung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_environment_forces_the_protection_over_allow_private_targets() {
    let site = site().await;
    let start = format!("http://127.0.0.1:{}/", site.port());
    let home = mcp_home(true);
    let reply = tokio::task::spawn_blocking({
        let home = home.path().to_path_buf();
        let start = start.clone();
        move || {
            let mut server = McpServer::start(&home, &[("OPENSPIDER_PRIVATE_TARGETS", "block")]);
            server.request(
                "tools/call",
                serde_json::json!({ "name": "start_crawl", "arguments": { "start_url": start } }),
            )
        }
    })
    .await
    .unwrap();
    let rejected =
        reply.get("error").is_some() || reply["result"]["isError"] == serde_json::json!(true);
    assert!(rejected, "{reply}");
    assert!(reply.to_string().contains("127.0.0.1"), "{reply}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(site.total_requests(), 0);

    // Gegenprobe ohne Variable: `allow_private_targets = true` lässt den Start zu.
    let home = mcp_home(true);
    let reply = tokio::task::spawn_blocking({
        let home = home.path().to_path_buf();
        move || {
            let mut server = McpServer::start(&home, &[]);
            let reply = server.request(
                "tools/call",
                serde_json::json!({ "name": "start_crawl", "arguments": { "start_url": start } }),
            );
            // Den Crawl kurz laufen lassen, damit der erste Abruf ankommt.
            std::thread::sleep(std::time::Duration::from_secs(2));
            reply
        }
    })
    .await
    .unwrap();
    assert!(reply.get("error").is_none(), "{reply}");
    assert_ne!(
        reply["result"]["isError"],
        serde_json::json!(true),
        "{reply}"
    );
    assert!(site.total_requests() >= 1);
}

// spec: OUT-275
// spec: AGENT-020
// Klärungen 3 und 4 für `openspider mcp`: ungültiger Wert → Exit-Code 2 beim Start; `OPENSPIDER_ALLOW_PRIVATE_HOSTS`
// wird nicht ausgewertet, beim Start steht ein Hinweis auf stderr.
#[test]
fn mcp_rejects_invalid_values_and_notes_the_allow_list_variable() {
    let home = mcp_home(false);
    let mcp = |vars: &[(&str, &str)]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openspider"));
        for name in CLEARED {
            cmd.env_remove(name);
        }
        cmd.args(["mcp", "--allow", "read,crawl"])
            .env("OPENSPIDER_HOME", home.path())
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_LOG")
            .env_remove("RUST_LOG")
            .stdin(Stdio::null());
        for (k, v) in vars {
            cmd.env(k, v);
        }
        Run::from_output(cmd.output().unwrap())
    };
    for wrong in ["Block", "1", "on", ""] {
        let out = mcp(&[("OPENSPIDER_PRIVATE_TARGETS", wrong)]);
        assert_eq!(out.code, 2, "{wrong:?}: {}", out.dump());
        assert!(
            out.stderr.contains("OPENSPIDER_PRIVATE_TARGETS"),
            "{}",
            out.dump()
        );
        assert!(out.stdout.is_empty(), "{}", out.dump());
    }
    let out = mcp(&[
        ("OPENSPIDER_PRIVATE_TARGETS", "block"),
        ("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "eigen.test"),
    ]);
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(
        out.stderr.contains("OPENSPIDER_ALLOW_PRIVATE_HOSTS"),
        "{}",
        out.dump()
    );
    let out = mcp(&[("OPENSPIDER_PRIVATE_TARGETS", "block")]);
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(
        !out.stderr.contains("OPENSPIDER_ALLOW_PRIVATE_HOSTS"),
        "{}",
        out.dump()
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Rendering (bis S1c über das Gateway des Zielschutzes)

// spec: OUT-275
// JavaScript-Rendering mit `block`: Der Browser verbindet nur über das Gateway des Zielschutzes. Die Seite des
// gelisteten Hosts wird gerendert; Stylesheet, Skript, Bild und `fetch` auf private Ziele erreichen den Server nicht.
// Der Eintrag „Blocked By = Private target“ in der Ressourcenliste gehört zu S1c.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_rendering_with_block_reaches_no_private_target() {
    let site = site().await;
    let port = site.port();
    let env = Env::new();
    let listed = format!("eigen.test:{port}");
    let start = format!("http://eigen.test:{port}/");
    let out = run(
        &env,
        &[],
        block_args(&[
            "--set",
            "rendering.mode=javascript",
            "--allow-private-host",
            &listed,
            "--crawl",
            &start,
            "--max-urls",
            "1",
        ]),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert_ok(&table(&crawl_file(&env)), &start);
    // Exit-Code 0 heißt: Der Browser startete über das Gateway (sonst Exit-Code 2 vor dem Crawl). Die Seite selbst kommt
    // aus dem Abruf; der Browser lädt nur Unterressourcen nach.
    assert!(!out.stderr.contains("nicht startbar"), "{}", out.dump());
    assert_eq!(
        host_requests(&site, "fremd.test"),
        0,
        "{:#?}",
        site.requests()
    );
    assert_eq!(
        host_requests(&site, "127.0.0.1"),
        0,
        "{:#?}",
        site.requests()
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Hilfe

// spec: OUT-275
// Die Gesamthilfe nennt beide Schalter unter „OS-Erweiterungen“ samt Umgebungsvariablen und Proxy-Regel.
#[test]
fn help_lists_the_switches_and_variables() {
    let env = Env::new();
    let out = env.run(&["--help"]);
    assert_eq!(out.code, 0, "{}", out.dump());
    let os_part = out.stdout.split("OS-Erweiterungen:").nth(1).unwrap();
    for needle in [
        "--private-targets",
        "--allow-private-host",
        "OPENSPIDER_PRIVATE_TARGETS",
        "OPENSPIDER_ALLOW_PRIVATE_HOSTS",
        "Proxy",
    ] {
        assert!(os_part.contains(needle), "{needle} fehlt:\n{os_part}");
    }
}
