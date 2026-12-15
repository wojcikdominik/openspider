// acceptance: independent
//! Unabhängige Abnahmetests Paket S3: Abweisungszähler und Einschränkungen im Manifest (01 CRAWL-154).
//!
//! Erwartungswerte stammen ausschließlich aus der Spezifikation (CRAWL-154, OUT-233, OUT-234, CRAWL-028, CRAWL-030,
//! CRAWL-067, CRAWL-069, CRAWL-070, CRAWL-072 – CRAWL-075, CRAWL-100, CRAWL-101, OUT-275) und aus den Fixtures dieser
//! Datei; jede erwartete Zahl ist am Test aus der Fixture vorgerechnet. Geprüft wird von außen: das Binary
//! `openspider` gegen `os-testsite` und die Leseschnittstelle `q_manifest` bzw. `q_urls` der Crawl-Datei.
//!
//! Festlegungen des Orchestrators (14.12.2026): `discarded_pattern_cap`, `discarded_trap_guard` und `trap_patterns`
//! sind bis S4 für einen beendeten oder pausierten Crawl `0`; `hosts_given_up` ist `NULL`; `blocked_private_target`
//! ist ein echter Zähler.
//!
//! Die Fixtures entstehen zur Laufzeit als `scenario.toml` in einem Temp-Ordner. Alle Hosts liegen unter `.test` und
//! werden per `--resolve` auf den Fixture-Server auf Loopback gelenkt. Jeder Kindprozess bekommt einen eigenen
//! Datenordner und eine Umgebung ohne geerbte `OPENSPIDER_*`- und Proxy-Variablen.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{resolve, Env, Run};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};

/// Neue Manifest-Schlüssel aus CRAWL-154.
const KEYS: [&str; 17] = [
    "queue_remaining",
    "discarded_depth_limit",
    "discarded_folder_depth",
    "discarded_query_params",
    "discarded_url_length",
    "discarded_redirect_limit",
    "discarded_pattern_cap",
    "discarded_trap_guard",
    "discarded_session_guard",
    "blocked_robots_unreachable",
    "pages_truncated",
    "pages_links_capped",
    "hosts_given_up",
    "blocked_robots",
    "blocked_private_target",
    "trap_patterns",
    "restricted",
];

/// Schlüssel mit „setzt restricted = ja“ (Tabelle in CRAWL-154).
const RESTRICTING: [&str; 13] = [
    "queue_remaining",
    "discarded_depth_limit",
    "discarded_folder_depth",
    "discarded_query_params",
    "discarded_url_length",
    "discarded_redirect_limit",
    "discarded_pattern_cap",
    "discarded_trap_guard",
    "discarded_session_guard",
    "blocked_robots_unreachable",
    "pages_truncated",
    "pages_links_capped",
    "hosts_given_up",
];

const WAIT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------
// Fixture: Routen als scenario.toml im Temp-Ordner
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Route {
    host: String,
    path: String,
    status: Option<u16>,
    location: Option<String>,
    body: Option<String>,
    content_type: Option<String>,
    delay_ms: Option<u64>,
}

fn html_escape_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn html_with_links(title: &str, links: &[&str]) -> String {
    let mut body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head><body><h1>{title}</h1>"
    );
    for (i, l) in links.iter().enumerate() {
        body.push_str(&format!(
            "<p><a href=\"{}\">Link {i}</a></p>",
            html_escape_attr(l)
        ));
    }
    body.push_str("</body></html>");
    body
}

/// HTML-Seite mit genau diesen Hyperlinks (keine Ressourcen, keine `<link>`-Elemente).
fn page(host: &str, path: &str, links: &[&str]) -> Route {
    Route {
        host: host.into(),
        path: path.into(),
        body: Some(html_with_links(path, links)),
        content_type: Some("text/html; charset=utf-8".into()),
        ..Route::default()
    }
}

fn redirect(host: &str, path: &str, to: &str) -> Route {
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

fn text(host: &str, path: &str, status: u16, body: &str) -> Route {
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
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04X}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn scenario_toml(routes: &[Route]) -> String {
    let mut t = String::from("# Laufzeit-Fixture acceptance_s3 (CRAWL-154)\n");
    for r in routes {
        t.push_str("\n[[route]]\n");
        t.push_str(&format!("path = {}\n", toml_str(&r.path)));
        t.push_str(&format!("host = {}\n", toml_str(&r.host)));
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
    }
    t
}

struct Fixture {
    site: TestSite,
    _dir: tempfile::TempDir,
}

async fn serve(routes: &[Route]) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("scenario.toml"), scenario_toml(routes)).unwrap();
    let site = TestSite::start_dir_with(
        dir.path().to_path_buf(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar");
    Fixture { site, _dir: dir }
}

/// Zahl der Anfragen an `host` + Pfad (ohne Query), ohne robots.txt.
fn requested(site: &TestSite, host: &str, path: &str) -> usize {
    site.count(host, path)
}

/// Alle Anfragen an `host` außer `/robots.txt`, in Eingangsreihenfolge (Pfad mit Query).
fn page_requests(site: &TestSite, host: &str) -> Vec<String> {
    site.requests()
        .into_iter()
        .filter(|r| r.host == host && r.path() != "/robots.txt")
        .map(|r| r.path_and_query)
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// CLI-Aufrufe mit bereinigter Umgebung
// ---------------------------------------------------------------------------------------------------------

fn scrubbed(env: &Env) -> Command {
    let mut cmd = env.command();
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy().into_owned();
        let upper = k.to_ascii_uppercase();
        let ours = k == "OPENSPIDER_HOME" || k == "OPENSPIDER_SECRET_STORE";
        let proxy = matches!(
            upper.as_str(),
            "HTTP_PROXY" | "HTTPS_PROXY" | "ALL_PROXY" | "NO_PROXY"
        );
        if (k.starts_with("OPENSPIDER_") && !ours) || proxy {
            cmd.env_remove(&k);
        }
    }
    cmd
}

async fn run(env: &Env, args: Vec<String>) -> Run {
    let mut cmd = scrubbed(env);
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// Spider-Crawl ab `http://site.test/`, ein Thread, robots.txt ohne Wiederholungen; `sets` sind `--set`-Werte.
fn spider_args(site: &TestSite, sets: &[&str], extra: &[&str]) -> Vec<String> {
    let mut v = strings(&["--crawl", "http://site.test/", "--resolve"]);
    v.push(resolve(site));
    for s in ["speed.threads=1", "robots.retries=0"]
        .iter()
        .chain(sets.iter())
    {
        v.push("--set".into());
        v.push((*s).to_owned());
    }
    v.extend(strings(extra));
    v
}

fn only_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

// ---------------------------------------------------------------------------------------------------------
// Leseschnittstelle
// ---------------------------------------------------------------------------------------------------------

type Manifest = BTreeMap<String, Option<String>>;

fn manifest(path: &Path) -> Manifest {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM q_manifest")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn count(path: &Path, sql: &str) -> i64 {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn url_rows(path: &Path) -> String {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT address, is_internal, crawled, status_code, status FROM q_urls ORDER BY address",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok(format!(
                "{} int={} crawled={} code={:?} status={:?}",
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?.unwrap_or(-1),
                r.get::<_, Option<i64>>(2)?.unwrap_or(-1),
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .unwrap();
    rows.map(Result::unwrap).collect::<Vec<_>>().join("\n")
}

fn get<'a>(m: &'a Manifest, key: &str) -> Option<&'a str> {
    m.get(key)
        .unwrap_or_else(|| panic!("Schlüssel {key} fehlt in q_manifest: {m:?}"))
        .as_deref()
}

fn counters(m: &Manifest) -> BTreeMap<String, Option<String>> {
    KEYS.iter()
        .map(|k| ((*k).to_owned(), get(m, k).map(str::to_owned)))
        .collect()
}

/// Prüft alle Zähler eines beendeten oder pausierten Crawls: die genannten Werte, alle anderen `0`,
/// `hosts_given_up = NULL` und `restricted` nach der Regel aus CRAWL-154.
fn assert_counters(path: &Path, m: &Manifest, expected: &[(&str, u64)]) {
    let mut bad = Vec::new();
    for k in KEYS {
        let got = get(m, k);
        let want: Option<String> = match k {
            "hosts_given_up" => None,
            "restricted" => {
                let any = expected
                    .iter()
                    .any(|(ek, ev)| RESTRICTING.contains(ek) && *ev > 0);
                Some(if any { "1" } else { "0" }.to_owned())
            }
            _ => Some(
                expected
                    .iter()
                    .find(|(ek, _)| *ek == k)
                    .map_or(0, |(_, v)| *v)
                    .to_string(),
            ),
        };
        if got != want.as_deref() {
            bad.push(format!("{k}: erwartet {want:?}, gelesen {got:?}"));
        }
    }
    assert!(
        bad.is_empty(),
        "Abweichungen:\n{}\n\nZähler: {:?}\n\nq_urls:\n{}",
        bad.join("\n"),
        counters(m),
        url_rows(path)
    );
}

/// OUT-233: Versionen und Zustandsfelder unverändert.
fn assert_frame(m: &Manifest, state: &str, end_reason: Option<&str>, completeness: &str) {
    assert_eq!(get(m, "manifest_version"), Some("1"), "{m:?}");
    assert_eq!(get(m, "read_api_version"), Some("1"), "{m:?}");
    assert_eq!(get(m, "state"), Some(state), "{m:?}");
    assert_eq!(get(m, "end_reason"), end_reason, "{m:?}");
    assert_eq!(get(m, "completeness"), Some(completeness), "{m:?}");
}

fn assert_complete(m: &Manifest) {
    assert_frame(m, "Completed", Some("queue_empty"), "complete");
}

async fn crawl_ok(env: &Env, args: Vec<String>) -> (PathBuf, Manifest) {
    let r = run(env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let path = only_file(env);
    let m = manifest(&path);
    (path, m)
}

const S: &str = "site.test";

// ---------------------------------------------------------------------------------------------------------
// 1 Ohne Grenze
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
// spec: OUT-233
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_any_limit_all_counters_are_zero_and_restricted_is_zero() {
    // `/` → `/a`, `/b`, extern `ext.test/e`; `/a` → `/b`; `/b` → `/`. Keine Grenze greift, die Warteschlange
    // leert sich: alle Zähler 0, `hosts_given_up` NULL, `restricted = 0`.
    let fx = serve(&[
        page(S, "/", &["/a", "/b", "http://ext.test/e"]),
        page(S, "/a", &["/b"]),
        page(S, "/b", &["/"]),
        page("ext.test", "/e", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(&env, spider_args(&fx.site, &[], &[])).await;
    assert_complete(&m);
    assert_counters(&path, &m, &[]);
}

// ---------------------------------------------------------------------------------------------------------
// 2 Je Grund mit „setzt restricted = ja“
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
// spec: CRAWL-067
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn depth_limit_counts_distinct_internal_urls_beyond_the_depth() {
    // Tiefe 1: `/` (0) → `/d1a`, `/d1b` (1). `/d1a` → `/d2a`, `/d2b`, `/d2c`; `/d1b` → `/d2a`, `/d2c`, `/d2d`, `/`.
    // Verschiedene interne URLs der Tiefe 2: d2a, d2b, d2c, d2d = 4.
    let fx = serve(&[
        page(S, "/", &["/d1a", "/d1b"]),
        page(S, "/d1a", &["/d2a", "/d2b", "/d2c"]),
        page(S, "/d1b", &["/d2a", "/d2c", "/d2d", "/"]),
        page(S, "/d2a", &[]),
        page(S, "/d2b", &[]),
        page(S, "/d2c", &[]),
        page(S, "/d2d", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(&env, spider_args(&fx.site, &["limits.max_depth=1"], &[])).await;
    for p in ["/d2a", "/d2b", "/d2c", "/d2d"] {
        assert_eq!(requested(&fx.site, S, p), 0, "Voraussetzung CRAWL-067: {p}");
    }
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_depth_limit", 4)]);
}

// spec: CRAWL-154
// spec: CRAWL-069
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn folder_depth_limit_counts_the_rejected_internal_urls() {
    // Ordnertiefe 1: `/a/x.html` (1) wird abgerufen; `/a/b/` (2), `/a/b/c/index.html` (3), `/a/b/y.html` (2) und
    // `/q/r/` (2) nicht → 4.
    let fx = serve(&[
        page(
            S,
            "/",
            &[
                "/a/x.html",
                "/a/b/",
                "/a/b/c/index.html",
                "/a/b/y.html",
                "/q/r/",
            ],
        ),
        page(S, "/a/x.html", &["/a/b/y.html"]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(&fx.site, &["limits.max_folder_depth=1"], &[]),
    )
    .await;
    assert_eq!(requested(&fx.site, S, "/a/x.html"), 1);
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_folder_depth", 4)]);
}

// spec: CRAWL-154
// spec: CRAWL-070
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn query_parameter_limit_counts_the_rejected_internal_urls() {
    // Höchstens 2 Parameter: `?a=1` und `?a=1&b=2` werden abgerufen; `?a=1&b=2&c=3`, `?a=1&b=2&c=3&d=4` und
    // `?x=1&y=2&z=3` nicht → 3.
    let fx = serve(&[
        page(
            S,
            "/",
            &[
                "/k?a=1",
                "/k?a=1&b=2",
                "/k?a=1&b=2&c=3",
                "/k?a=1&b=2&c=3&d=4",
                "/k?x=1&y=2&z=3",
            ],
        ),
        page(S, "/k", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(&fx.site, &["limits.max_query_params=2"], &[]),
    )
    .await;
    assert_eq!(requested(&fx.site, S, "/k"), 2, "Voraussetzung CRAWL-070");
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_query_params", 3)]);
}

/// URL `http://site.test/len<n>-aaa…` mit genau `n` Zeichen.
fn url_of_len(n: usize) -> String {
    let mut u = format!("http://site.test/len{n}-");
    while u.len() < n {
        u.push('a');
    }
    assert_eq!(u.len(), n);
    u
}

// spec: CRAWL-154
// spec: CRAWL-073
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn url_length_limit_counts_the_rejected_internal_urls() {
    // Grenze 60 Zeichen: URL mit 60 Zeichen wird abgerufen, die mit 61 und 75 nicht → 2. Alle übrigen URLs der
    // Fixture (`http://site.test/` = 17, robots.txt = 27) liegen darunter.
    let ok = url_of_len(60);
    let long1 = url_of_len(61);
    let long2 = url_of_len(75);
    let base = "http://site.test";
    let fx = serve(&[
        page(S, "/", &[&ok, &long1, &long2]),
        page(S, &ok[base.len()..], &[]),
        page(S, &long1[base.len()..], &[]),
        page(S, &long2[base.len()..], &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(&fx.site, &["limits.max_url_length=60"], &[]),
    )
    .await;
    assert_eq!(requested(&fx.site, S, &ok[base.len()..]), 1);
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_url_length", 2)]);
}

// spec: CRAWL-154
// spec: CRAWL-072
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redirect_limit_counts_the_unfollowed_internal_targets() {
    // Höchstens 2 Weiterleitungen (CRAWL-072: Start-URL und n Ziele werden angefragt, das (n+1)-te nicht).
    // Kette h: /h1 → /h2 → /h3 → /h4 → /h5; angefragt /h1, /h2, /h3; /h4 nicht.
    // Kette g: /g1 → /g2 → /g3 → /g4; angefragt /g1, /g2, /g3; /g4 nicht. Zusammen 2.
    let fx = serve(&[
        page(S, "/", &["/h1", "/g1"]),
        redirect(S, "/h1", "/h2"),
        redirect(S, "/h2", "/h3"),
        redirect(S, "/h3", "/h4"),
        redirect(S, "/h4", "/h5"),
        page(S, "/h5", &[]),
        redirect(S, "/g1", "/g2"),
        redirect(S, "/g2", "/g3"),
        redirect(S, "/g3", "/g4"),
        page(S, "/g4", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(&fx.site, &["limits.max_redirects=2"], &[]),
    )
    .await;
    assert_eq!(requested(&fx.site, S, "/h3"), 1, "Voraussetzung CRAWL-072");
    assert_eq!(requested(&fx.site, S, "/h4"), 0, "Voraussetzung CRAWL-072");
    assert_eq!(requested(&fx.site, S, "/g4"), 0, "Voraussetzung CRAWL-072");
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_redirect_limit", 2)]);
}

fn big_page(path: &str, first: &str, last: &str) -> Route {
    let mut body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{path}</title></head><body><p><a href=\"{first}\">vorn</a></p>"
    );
    while body.len() < 200_000 {
        body.push_str("<p>Fülltext Fülltext Fülltext Fülltext Fülltext Fülltext Fülltext</p>\n");
    }
    body.push_str(&format!(
        "<p><a href=\"{last}\">hinten</a></p></body></html>"
    ));
    Route {
        host: S.into(),
        path: path.into(),
        body: Some(body),
        content_type: Some("text/html; charset=utf-8".into()),
        ..Route::default()
    }
}

// spec: CRAWL-154
// spec: CRAWL-075
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn truncated_pages_are_counted() {
    // Max. Seitengröße 2 KB: `/big1` und `/big2` haben je rund 200 KB (weit über Grenze plus 64 KB Puffer) und werden
    // abgeschnitten → 2. Die Startseite und `/s1`, `/s2` sind klein. Die Links hinten (`/lost1`, `/lost2`) fehlen.
    let fx = serve(&[
        page(S, "/", &["/big1", "/big2"]),
        big_page("/big1", "/s1", "/lost1"),
        big_page("/big2", "/s2", "/lost2"),
        page(S, "/s1", &[]),
        page(S, "/s2", &[]),
        page(S, "/lost1", &[]),
        page(S, "/lost2", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(&env, spider_args(&fx.site, &["limits.max_page_kb=2"], &[])).await;
    assert_complete(&m);
    assert_counters(&path, &m, &[("pages_truncated", 2)]);
}

// spec: CRAWL-154
// spec: CRAWL-074
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pages_with_capped_links_are_counted() {
    // Max. 3 Links je URL: `/` hat 2 Links (nicht gekappt), `/a` hat 5, `/b` hat 4 → 2 Seiten gekappt.
    let fx = serve(&[
        page(S, "/", &["/a", "/b"]),
        page(S, "/a", &["/a1", "/a2", "/a3", "/a4", "/a5"]),
        page(S, "/b", &["/b1", "/b2", "/b3", "/b4"]),
        page(S, "/a1", &[]),
        page(S, "/a2", &[]),
        page(S, "/a3", &[]),
        page(S, "/a4", &[]),
        page(S, "/a5", &[]),
        page(S, "/b1", &[]),
        page(S, "/b2", &[]),
        page(S, "/b3", &[]),
        page(S, "/b4", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(&fx.site, &["limits.max_links_per_url=3"], &[]),
    )
    .await;
    assert_eq!(requested(&fx.site, S, "/a4"), 0, "Voraussetzung CRAWL-074");
    assert_complete(&m);
    assert_counters(&path, &m, &[("pages_links_capped", 2)]);
}

// spec: CRAWL-154
// spec: CRAWL-100
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_txt_with_503_counts_blocked_unreachable_and_sets_restricted() {
    // Listenmodus (alle Listen-Hosts intern, CRAWL-028) mit robots.txt „Respektieren“: `ok.test` hat keine robots.txt
    // (404, alles erlaubt), `bad.test/robots.txt` liefert 503 → Host gesperrt (Policy-Standard). Gesperrte interne
    // URLs: `bad.test/a`, `bad.test/b` → `blocked_robots_unreachable = 2`.
    let fx = serve(&[
        page("ok.test", "/", &[]),
        text("bad.test", "/robots.txt", 503, "Service Unavailable"),
        page("bad.test", "/a", &[]),
        page("bad.test", "/b", &[]),
    ])
    .await;
    let env = Env::new();
    let list = env.work.path().join("liste.txt");
    std::fs::write(
        &list,
        "http://ok.test/\nhttp://bad.test/a\nhttp://bad.test/b\n",
    )
    .unwrap();
    let mut args = strings(&["--crawl-list", &list.to_string_lossy(), "--resolve"]);
    args.push(resolve(&fx.site));
    for s in ["speed.threads=1", "robots.retries=0", "robots.mode=respect"] {
        args.extend(strings(&["--set", s]));
    }
    let (path, m) = crawl_ok(&env, args).await;
    assert_eq!(
        requested(&fx.site, "bad.test", "/a"),
        0,
        "Voraussetzung CRAWL-100"
    );
    assert_complete(&m);
    assert_counters(&path, &m, &[("blocked_robots_unreachable", 2)]);
}

// ---------------------------------------------------------------------------------------------------------
// 3 Einmal zählen; später doch abgerufen zählt nicht
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejected_url_linked_from_100_pages_counts_once() {
    // Tiefe 1: `/` → `/p1` … `/p100` (Tiefe 1); jede verlinkt `/deep` (Tiefe 2) → genau eine verschiedene URL.
    let mut routes = Vec::new();
    let links: Vec<String> = (1..=100).map(|i| format!("/p{i}")).collect();
    let link_refs: Vec<&str> = links.iter().map(String::as_str).collect();
    routes.push(page(S, "/", &link_refs));
    for l in &links {
        routes.push(page(S, l, &["/deep"]));
    }
    routes.push(page(S, "/deep", &[]));
    let fx = serve(&routes).await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(&fx.site, &["limits.max_depth=1", "speed.threads=4"], &[]),
    )
    .await;
    assert_eq!(page_requests(&fx.site, S).len(), 101, "Voraussetzung");
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_depth_limit", 1)]);
}

// spec: CRAWL-154
// spec: CRAWL-030
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_url_first_rejected_at_the_depth_limit_and_fetched_later_does_not_count() {
    // Tiefe 1, „Weiterleitungen immer folgen“ an, ein Thread. `/` → `/d1`, `/r` (beide Tiefe 1, in dieser
    // Reihenfolge). `/d1` → `/x`, `/y` (Tiefe 2: abgewiesen). `/r` → 301 → `/x`: nach CRAWL-030 trotz Tiefengrenze
    // verfolgt und abgerufen. Am Ende ist nur `/y` nicht abgerufen → `discarded_depth_limit = 1`.
    // Hinweis: Mit einem Thread arbeitet der Crawl in Breitensuche; ein „kürzerer Weg“ über reine Links kommt darin
    // nie nach dem längeren an. Der Weg über die Weiterleitung erzeugt genau den Fall „erst abgewiesen, später doch
    // abgerufen“.
    let fx = serve(&[
        page(S, "/", &["/d1", "/r"]),
        page(S, "/d1", &["/x", "/y"]),
        redirect(S, "/r", "/x"),
        page(S, "/x", &[]),
        page(S, "/y", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(
            &fx.site,
            &[
                "limits.max_depth=1",
                "advanced.always_follow_redirects=true",
            ],
            &[],
        ),
    )
    .await;
    // Voraussetzungen: `/d1` (Abweisung von `/x`) kam vor `/r`, und `/x` wurde danach abgerufen.
    let order = page_requests(&fx.site, S);
    let pos = |p: &str| order.iter().position(|q| q == p);
    assert!(
        pos("/d1").is_some() && pos("/r").is_some() && pos("/d1") < pos("/r"),
        "Reihenfolge: {order:?}"
    );
    assert_eq!(requested(&fx.site, S, "/x"), 1, "CRAWL-030: {order:?}");
    assert_eq!(requested(&fx.site, S, "/y"), 0, "CRAWL-067: {order:?}");
    assert_complete(&m);
    assert_counters(&path, &m, &[("discarded_depth_limit", 1)]);
}

// ---------------------------------------------------------------------------------------------------------
// 4 Externe URLs an Grenzen
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_urls_failing_at_limits_change_no_counter() {
    // Grenzen: Tiefe 1, Ordnertiefe 1, 1 Query-Parameter, URL-Länge 60, 1 Weiterleitung. Interne URLs (`/`, `/ok`)
    // liegen innerhalb aller Grenzen. Externe Ziele verletzen je eine Grenze: Ordnertiefe 3, 3 Parameter, 75 Zeichen,
    // Kette mit 3 Weiterleitungen, Tiefe 2 (von `/ok`), robots.txt 503 auf `ext2.test`. Erwartung: alle Zähler 0.
    let mut long = String::from("http://ext.test/lang-");
    while long.len() < 75 {
        long.push('a');
    }
    let fx = serve(&[
        page(
            S,
            "/",
            &[
                "/ok",
                "http://ext.test/a/b/c/",
                "http://ext.test/q?a=1&b=2&c=3",
                &long,
                "http://ext.test/r1",
                "http://ext2.test/z",
            ],
        ),
        page(S, "/ok", &["http://ext.test/tiefer"]),
        redirect("ext.test", "/r1", "/r2"),
        redirect("ext.test", "/r2", "/r3"),
        redirect("ext.test", "/r3", "/r4"),
        page("ext.test", "/r4", &[]),
        text("ext2.test", "/robots.txt", 503, "Service Unavailable"),
        page("ext2.test", "/z", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(
        &env,
        spider_args(
            &fx.site,
            &[
                "limits.max_depth=1",
                "limits.max_folder_depth=1",
                "limits.max_query_params=1",
                "limits.max_url_length=60",
                "limits.max_redirects=1",
            ],
            &[],
        ),
    )
    .await;
    assert_eq!(requested(&fx.site, S, "/ok"), 1, "Voraussetzung");
    assert_complete(&m);
    assert_counters(&path, &m, &[]);
}

// ---------------------------------------------------------------------------------------------------------
// 5 Listenmodus mit Standardtiefe 0
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
// spec: CRAWL-028
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_mode_depth_zero_does_not_count_as_depth_limit() {
    // Liste `/a`, `/b`; `/a` → `/c`, `/d`; `/b` → `/c`, `/e`. Standardtiefe 0 im Listenmodus: Links werden nicht
    // angefragt, zählen aber nicht als `discarded_depth_limit`.
    let fx = serve(&[
        page(S, "/a", &["/c", "/d"]),
        page(S, "/b", &["/c", "/e"]),
        page(S, "/c", &[]),
        page(S, "/d", &[]),
        page(S, "/e", &[]),
    ])
    .await;
    let env = Env::new();
    let list = env.work.path().join("liste.txt");
    std::fs::write(&list, "http://site.test/a\nhttp://site.test/b\n").unwrap();
    let mut args = strings(&["--crawl-list", &list.to_string_lossy(), "--resolve"]);
    args.push(resolve(&fx.site));
    args.extend(strings(&["--set", "speed.threads=1"]));
    let (path, m) = crawl_ok(&env, args).await;
    assert_eq!(requested(&fx.site, S, "/c"), 0, "Voraussetzung CRAWL-028");
    assert_eq!(get(&m, "mode"), Some("list"));
    assert_complete(&m);
    assert_counters(&path, &m, &[]);
}

// ---------------------------------------------------------------------------------------------------------
// 6 Ende an der URL-Grenze
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
// spec: OUT-233
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ending_at_the_url_limit_reports_the_waiting_internal_urls() {
    // `/` → `/p1` … `/p5`: 6 interne Seiten, alle nach dem Abruf von `/` bekannt. `--max-urls 3`, ein Thread.
    // Wartend beim Ende = 6 − (laut Request-Log abgerufene Seiten). Ob robots.txt in die Grenze zählt, legt die
    // Spec nicht fest; deshalb aus dem Log gezählt statt fest vorgegeben.
    let fx = serve(&[
        page(S, "/", &["/p1", "/p2", "/p3", "/p4", "/p5"]),
        page(S, "/p1", &[]),
        page(S, "/p2", &[]),
        page(S, "/p3", &[]),
        page(S, "/p4", &[]),
        page(S, "/p5", &[]),
    ])
    .await;
    let env = Env::new();
    let (path, m) = crawl_ok(&env, spider_args(&fx.site, &[], &["--max-urls", "3"])).await;
    let fetched = page_requests(&fx.site, S);
    assert!(
        !fetched.is_empty() && fetched.len() < 6,
        "Voraussetzung: Grenze greift vor dem Ende: {fetched:?}"
    );
    let waiting = 6 - fetched.len() as u64;
    assert_frame(&m, "Completed", Some("limit_reached"), "limited");
    assert_counters(&path, &m, &[("queue_remaining", waiting)]);
}

// ---------------------------------------------------------------------------------------------------------
// 7 Pause, Fortsetzen und Lesen während des Crawls
// ---------------------------------------------------------------------------------------------------------

fn send_sigint(child: &Child) {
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

fn spawn(env: &Env, args: Vec<String>) -> Child {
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

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "Wartepunkt nicht erreicht: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Fixture der Pause: Tiefe 1, `/` → `/slow`, `/p1`, `/p2`, `/p3`; `/slow` antwortet nach 8 s und verlinkt
/// `/deep/s`; `/pN` verlinkt `/deep/N`. Endwerte ohne Pause: `discarded_depth_limit = 4` (deep/s, deep/1–3).
fn pause_routes() -> Vec<Route> {
    let mut slow = page(S, "/slow", &["/deep/s"]);
    slow.delay_ms = Some(8000);
    vec![
        page(S, "/", &["/slow", "/p1", "/p2", "/p3"]),
        slow,
        page(S, "/p1", &["/deep/1"]),
        page(S, "/p2", &["/deep/2"]),
        page(S, "/p3", &["/deep/3"]),
        page(S, "/deep/s", &[]),
        page(S, "/deep/1", &[]),
        page(S, "/deep/2", &[]),
        page(S, "/deep/3", &[]),
    ]
}

// spec: CRAWL-154
// spec: OUT-233
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_carries_the_state_of_the_pause_running_reads_null_and_resume_matches_an_uninterrupted_run(
) {
    // Referenz ohne Pause.
    let reference = {
        let fx = serve(&pause_routes()).await;
        let env = Env::new();
        let (path, m) = crawl_ok(&env, spider_args(&fx.site, &["limits.max_depth=1"], &[])).await;
        assert_complete(&m);
        assert_counters(&path, &m, &[("discarded_depth_limit", 4)]);
        counters(&m)
    };

    let fx = serve(&pause_routes()).await;
    let env = Env::new();
    let child = spawn(&env, spider_args(&fx.site, &["limits.max_depth=1"], &[]));
    // Wartepunkt: `/slow` ist angefragt und hängt 8 s. Ein Thread: Die Warteschlange hält jetzt `/p1`–`/p3`.
    wait_until("Anfrage /slow", || requested(&fx.site, S, "/slow") >= 1);
    wait_until("Crawl-Datei mit Zustand", || {
        env.crawl_files().first().is_some_and(|p| {
            CrawlFile::open(p, OpenMode::ReadOnly)
                .ok()
                .and_then(|f| f.manifest().ok())
                .is_some_and(|m| m.iter().any(|(k, v)| k == "state" && v.is_some()))
        })
    });
    let path = only_file(&env);
    // Ein zweiter Prozess (dieser Test) liest während `Running` NULL für alle neuen Schlüssel.
    let running = manifest(&path);
    assert_eq!(get(&running, "state"), Some("Running"), "{running:?}");
    let not_null: Vec<&str> = KEYS
        .iter()
        .copied()
        .filter(|k| get(&running, k).is_some())
        .collect();
    assert!(
        not_null.is_empty(),
        "während Running gesetzt: {not_null:?} – {:?}",
        counters(&running)
    );

    send_sigint(&child);
    let out =
        tokio::task::spawn_blocking(move || Run::from_output(child.wait_with_output().unwrap()))
            .await
            .unwrap();
    assert_eq!(out.code, 130, "{}", out.dump());
    assert_eq!(
        requested(&fx.site, S, "/p1"),
        0,
        "Voraussetzung: pausiert vor /p1"
    );
    // Stand der Pause: `/slow` wird zu Ende geführt (CRAWL-126), sein Link `/deep/s` (Tiefe 2) ist abgewiesen;
    // wartend sind `/p1`, `/p2`, `/p3`.
    let paused = manifest(&path);
    assert_frame(&paused, "Paused", None, "paused");
    assert_counters(
        &path,
        &paused,
        &[("queue_remaining", 3), ("discarded_depth_limit", 1)],
    );

    let id = path.file_stem().unwrap().to_string_lossy().into_owned();
    let mut resume = strings(&["--load-crawl", &id, "--resume", "--resolve"]);
    resume.push(resolve(&fx.site));
    resume.extend(strings(&["--set", "robots.retries=0"]));
    let r = run(&env, resume).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let end = manifest(&path);
    assert_complete(&end);
    assert_counters(&path, &end, &[("discarded_depth_limit", 4)]);
    assert_eq!(
        counters(&end),
        reference,
        "Endwerte nach Pause und Fortsetzen"
    );
}

// ---------------------------------------------------------------------------------------------------------
// 8 blocked_robots
// ---------------------------------------------------------------------------------------------------------

fn robots_routes() -> Vec<Route> {
    // robots.txt sperrt `/private/`; `/` → `/private/1`, `/private/2`, `/private/3`, `/ok`, `/ex/1`, `/ex/2`;
    // `/ok` → `/private/1` (zum zweiten Mal). Ausschlussmuster `.*/ex/.*`. Gesperrt: 3 verschiedene interne URLs.
    vec![
        text(
            S,
            "/robots.txt",
            200,
            "User-agent: *\nDisallow: /private/\n",
        ),
        page(
            S,
            "/",
            &[
                "/private/1",
                "/private/2",
                "/private/3",
                "/ok",
                "/ex/1",
                "/ex/2",
            ],
        ),
        page(S, "/ok", &["/private/1"]),
        page(S, "/private/1", &[]),
        page(S, "/private/2", &[]),
        page(S, "/private/3", &[]),
        page(S, "/ex/1", &[]),
        page(S, "/ex/2", &[]),
    ]
}

const BLOCKED_ROWS: &str = "SELECT count(*) FROM q_urls WHERE is_internal = 1 \
                            AND status LIKE 'Blocked by Robots.txt%'";

// spec: CRAWL-154
// spec: CRAWL-101
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocked_robots_matches_the_rows_when_shown_and_keeps_its_value_when_hidden() {
    for (show, rows) in [(true, 3), (false, 0)] {
        let fx = serve(&robots_routes()).await;
        let env = Env::new();
        let show_set = format!("robots.show_blocked_internal={show}");
        let (path, m) = crawl_ok(
            &env,
            spider_args(&fx.site, &[&show_set, "scope.exclude=.*/ex/.*"], &[]),
        )
        .await;
        for p in ["/private/1", "/private/2", "/private/3", "/ex/1"] {
            assert_eq!(requested(&fx.site, S, p), 0, "Voraussetzung: {p}");
        }
        assert_eq!(
            count(&path, BLOCKED_ROWS),
            rows,
            "Zeilen „Blocked by Robots.txt“ (Anzeige {show}):\n{}",
            url_rows(&path)
        );
        assert_complete(&m);
        // Nur robots.txt-Regel und Ausschlussmuster halten URLs fern: `blocked_robots > 0`, `restricted = 0`.
        assert_counters(&path, &m, &[("blocked_robots", 3)]);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 9 blocked_private_target
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-154
// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_target_rejections_count_internal_urls_only() {
    // Zielschutz `block`, Positivliste `site.test:<P>`, `*.test` per `--resolve` (ohne Port, OUT-275 Klärung 6) auf
    // 127.0.0.1. Start `http://site.test:<P>/`. Ein anderer Port desselben Hosts ist intern (CRAWL-006, Q3): die
    // drei URLs `site.test:<P2>/a`, `/b`, `/c` sind interne, nicht gelistete Loopback-Ziele → abgelehnt; `/a` ist
    // zusätzlich von `/ok` verlinkt (zählt einmal). Extern und ebenfalls abgelehnt, aber nicht gezählt:
    // `other.test:<P>/x`, `127.0.0.1:<P>/y`. Erwartung `blocked_private_target = 3`, `restricted = 0`.
    // `{{PORT}}`/`{{PORT2}}` ersetzt der Fixture-Server im Body durch seine beiden Ports.
    let a = "http://site.test:{{PORT2}}/a";
    let fx = serve(&[
        page(
            S,
            "/",
            &[
                "http://site.test:{{PORT}}/ok",
                a,
                "http://site.test:{{PORT2}}/b",
                "http://site.test:{{PORT2}}/c",
                "http://other.test:{{PORT}}/x",
                "http://127.0.0.1:{{PORT}}/y",
            ],
        ),
        page(S, "/ok", &[a]),
        page(S, "/a", &[]),
        page(S, "/b", &[]),
        page(S, "/c", &[]),
        page("other.test", "/x", &[]),
        page("127.0.0.1", "/y", &[]),
    ])
    .await;
    let p = fx.site.port();
    let env = Env::new();
    let args = vec![
        "--crawl".to_string(),
        format!("http://site.test:{p}/"),
        "--resolve".into(),
        "*.test=127.0.0.1".into(),
        "--private-targets".into(),
        "block".into(),
        "--allow-private-host".into(),
        format!("site.test:{p}"),
        "--set".into(),
        "speed.threads=1".into(),
        "--set".into(),
        "robots.retries=0".into(),
    ];
    let (path, m) = crawl_ok(&env, args).await;
    assert_eq!(
        requested(&fx.site, S, "/ok"),
        1,
        "Voraussetzung: erlaubter Host läuft"
    );
    for (host, p) in [
        (S, "/a"),
        (S, "/b"),
        (S, "/c"),
        ("other.test", "/x"),
        ("127.0.0.1", "/y"),
    ] {
        assert_eq!(requested(&fx.site, host, p), 0, "OUT-275: {host}{p}");
    }
    assert_eq!(
        count(
            &path,
            "SELECT count(*) FROM q_urls WHERE is_internal = 1 AND status = 'Blocked (private target)'"
        ),
        3,
        "interne Zeilen „Blocked (private target)“:\n{}",
        url_rows(&path)
    );
    assert_complete(&m);
    assert_counters(&path, &m, &[("blocked_private_target", 3)]);
}

// ---------------------------------------------------------------------------------------------------------
// 10 Migrierte ältere Dateien
// ---------------------------------------------------------------------------------------------------------

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// spec: CRAWL-154
// spec: OUT-233
#[test]
fn migrated_older_files_have_all_new_keys_null() {
    let fixtures = repo().join("tests/fixtures");
    let mut sources: Vec<PathBuf> = vec![
        fixtures.join("crawl-files/schema-v1.ospider"),
        fixtures.join("crawl-files/schema-v2.ospider"),
        fixtures.join("crawl-files/schema-v5-html.ospider"),
        fixtures.join("crawl-files/schema-v6-html.ospider"),
    ];
    for v in 1..=8 {
        sources.push(fixtures.join(format!("migrations/schema-v{v}/crawl.ospider")));
    }
    let releases = fixtures.join("migrations/releases");
    let mut rel: Vec<PathBuf> = std::fs::read_dir(&releases)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("crawl.ospider"))
        .filter(|p| p.is_file())
        .collect();
    rel.sort();
    assert!(
        !rel.is_empty(),
        "keine Release-Dateien unter {}",
        releases.display()
    );
    sources.extend(rel);

    let mut completed = 0;
    let mut bad = Vec::new();
    for src in &sources {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("crawl.ospider");
        std::fs::copy(src, &dst).unwrap_or_else(|e| panic!("{}: {e}", src.display()));
        // Öffnen zum Schreiben migriert die Kopie auf das aktuelle Schema.
        drop(
            CrawlFile::open(&dst, OpenMode::ReadWrite)
                .unwrap_or_else(|e| panic!("{}: {e}", src.display())),
        );
        let m = manifest(&dst);
        if get(&m, "state") == Some("Completed") {
            completed += 1;
        }
        if get(&m, "manifest_version") != Some("1") || get(&m, "read_api_version") != Some("1") {
            bad.push(format!("{}: Versionen {m:?}", src.display()));
        }
        let set: Vec<String> = KEYS
            .iter()
            .filter_map(|k| get(&m, k).map(|v| format!("{k}={v}")))
            .collect();
        if !set.is_empty() {
            bad.push(format!(
                "{} (state {:?}): gesetzt {set:?}",
                src.display(),
                get(&m, "state")
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(
        completed > 0,
        "Voraussetzung: mindestens eine abgeschlossene ältere Datei"
    );
}
