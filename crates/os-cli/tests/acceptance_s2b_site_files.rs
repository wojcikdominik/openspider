// acceptance: independent
//! Unabhängige Abnahmetests zu OUT-277 (Lesesichten `q_robots_files` und `q_sitemaps`, neue Spalten von
//! `q_sitemap_urls`), nur aus der Spec geschrieben (OUT-277, OUT-233, OUT-234, OUT-276, CRAWL-058 bis 060, CRAWL-098 bis
//! 102, TECH-210).
//!
//! Jeder Test crawlt gegen `os-testsite` (Fixture `tests/fixtures/acc-s2b-site-files` bzw. ein im Test erzeugtes
//! Szenario) und liest die Datei danach wie ein fremder Leser: eigene SQLite-Verbindung (`file:<pfad>?mode=ro`, keine
//! Kollationen, keine Funktionen) bzw. Python `sqlite3`, und nur die `q_`-Sichten. Interne Tabellen benutzt allein der
//! Aufbau von Dateien älterer Schemata.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use common::{resolve, Env, Run};
use os_store::ai::suggestions::Connection;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const SCENARIO: &str = "acc-s2b-site-files";
const COOKIE_SECRET: &str = "acc-s2b-cookie-geheim-71c4";
/// 500 KiB (OUT-277, CRAWL-098).
const MAX_ROBOTS: usize = 500 * 1024;

const ROBOTS_COLUMNS: [&str; 7] = [
    "origin",
    "robots_url",
    "fetch_status",
    "status_code",
    "attempts",
    "body",
    "fetched_at",
];
const SITEMAP_COLUMNS: [&str; 12] = [
    "sitemap_id",
    "sitemap_url",
    "final_url",
    "kind",
    "parent_sitemap_id",
    "depth",
    "found_via",
    "status_code",
    "error",
    "entries",
    "invalid_entries",
    "size_bytes",
];
const SITEMAP_URL_COLUMNS: [&str; 8] = [
    "sitemap_url",
    "url_id",
    "address",
    "lastmod",
    "sitemap_id",
    "loc_raw",
    "changefreq",
    "priority",
];

// ---------------------------------------------------------------------------------------------------------------
// Fixture und Crawl

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn fixture_dir() -> PathBuf {
    repo().join("tests").join("fixtures").join(SCENARIO)
}

async fn start_dir(dir: &Path) -> TestSite {
    TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

/// `body` einer Route der Fixture.
fn route_body(host: &str, path: &str) -> String {
    let text = std::fs::read_to_string(fixture_dir().join(os_testsite::SCENARIO_FILE)).unwrap();
    os_testsite::Scenario::parse(&text)
        .unwrap()
        .routes
        .into_iter()
        .find(|r| r.host.as_deref() == Some(host) && r.path == path)
        .and_then(|r| r.body)
        .unwrap_or_else(|| panic!("Route {host}{path} ohne body"))
}

/// Ein Port ohne Server: Verbindung abgelehnt, keine Verbindung nach außen.
fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Crawled {
    env: Env,
    site: TestSite,
    file: PathBuf,
    _run: Run,
}

impl Crawled {
    fn conn(&self) -> Connection {
        open_ro(&self.file)
    }

    /// Abrufe von `path` auf `host` (Host ohne Port).
    fn fetched(&self, host: &str, path: &str) -> usize {
        self.site
            .requests()
            .iter()
            .filter(|r| host_name(&r.host) == host && r.path_and_query == path)
            .count()
    }
}

fn host_name(host: &str) -> &str {
    host.split(':').next().unwrap_or(host)
}

fn crawl_args(site: &TestSite, source: &[&str], extra: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = source.iter().map(|s| (*s).to_string()).collect();
    for rule in [
        resolve(site),
        format!("tot.test=127.0.0.1:{}", closed_port()),
    ] {
        args.extend(["--resolve".to_string(), rule]);
    }
    for set in [
        "threads=1",
        "robots.retries=1",
        "robots.retry_delay_s=0",
        "sitemaps.crawl_linked=true",
    ] {
        args.extend(["--set".to_string(), set.to_string()]);
    }
    args.extend(extra.iter().map(|s| (*s).to_string()));
    args
}

async fn crawl_with(env: Env, source: &[&str], extra: &[&str]) -> Crawled {
    let site = start_dir(&fixture_dir()).await;
    let run = env.run_async(crawl_args(&site, source, extra)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "genau eine Crawl-Datei\n{}", run.dump());
    Crawled {
        file: files[0].clone(),
        env,
        site,
        _run: run,
    }
}

async fn crawl_robots() -> Crawled {
    crawl_with(Env::new(), &["--crawl", "http://robots.test/"], &[]).await
}

async fn crawl_sitemaps() -> Crawled {
    crawl_with(Env::new(), &["--crawl", "http://site.test/"], &[]).await
}

// ---------------------------------------------------------------------------------------------------------------
// Fremder Leser: Standard-SQLite, nur lesend

fn file_uri(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap();
    reqwest::Url::from_file_path(&path)
        .expect("absoluter Pfad")
        .to_string()
}

fn open_ro(path: &Path) -> Connection {
    let uri = format!("{}?mode=ro", file_uri(path));
    let conn = Connection::open(&uri).unwrap_or_else(|e| panic!("{uri}: {e}"));
    conn.busy_timeout(Duration::from_secs(10)).unwrap();
    conn
}

fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Manifest als Schlüssel → Wert.
type Manifest = BTreeMap<String, Option<String>>;

/// Eine Zeile als Spaltenname → Text (`None` = `NULL`).
type Row = BTreeMap<String, Option<String>>;

/// Zeilen einer Abfrage auf `source` mit den genannten Spalten, jeder Wert als Text.
fn try_rows(
    conn: &Connection,
    columns: &[&str],
    source: &str,
    tail: &str,
) -> Result<Vec<Row>, String> {
    let list: Vec<String> = columns
        .iter()
        .map(|c| format!("CAST({} AS TEXT)", ident(c)))
        .collect();
    let sql = format!("SELECT {} FROM {source} {tail}", list.join(", "));
    let mut stmt = conn.prepare(&sql).map_err(|e| format!("{sql}: {e}"))?;
    let mut found = stmt.query([]).map_err(|e| format!("{sql}: {e}"))?;
    let mut out = Vec::new();
    while let Some(r) = found.next().map_err(|e| format!("{sql}: {e}"))? {
        let mut row = Row::new();
        for (i, c) in columns.iter().enumerate() {
            let value: Option<String> = r.get(i).map_err(|e| format!("{sql}: {c}: {e}"))?;
            row.insert((*c).to_string(), value);
        }
        out.push(row);
    }
    Ok(out)
}

fn rows(conn: &Connection, columns: &[&str], source: &str, tail: &str) -> Vec<Row> {
    try_rows(conn, columns, source, tail).unwrap_or_else(|e| panic!("{e}"))
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn get<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row[column].as_deref()
}

fn robots_rows(conn: &Connection) -> Vec<Row> {
    rows(conn, &ROBOTS_COLUMNS, "q_robots_files", "ORDER BY origin")
}

fn robots_row(conn: &Connection, origin: &str) -> Row {
    let tail = format!("WHERE origin = {}", lit(origin));
    let mut found = rows(conn, &ROBOTS_COLUMNS, "q_robots_files", &tail);
    assert_eq!(
        found.len(),
        1,
        "genau eine Zeile für {origin}; vorhanden: {:?}",
        robots_rows(conn)
            .iter()
            .map(|r| r["origin"].clone())
            .collect::<Vec<_>>()
    );
    found.remove(0)
}

fn sitemap_rows(conn: &Connection) -> Vec<Row> {
    rows(conn, &SITEMAP_COLUMNS, "q_sitemaps", "ORDER BY sitemap_id")
}

fn sitemap_row(conn: &Connection, url: &str) -> Row {
    let all = sitemap_rows(conn);
    let mut found: Vec<Row> = all
        .iter()
        .filter(|r| get(r, "sitemap_url") == Some(url))
        .cloned()
        .collect();
    assert_eq!(found.len(), 1, "genau eine Zeile für {url}: {all:#?}");
    found.remove(0)
}

fn entry_rows(conn: &Connection, sitemap_url: &str) -> Vec<Row> {
    let tail = format!("WHERE sitemap_url = {} ORDER BY address", lit(sitemap_url));
    rows(conn, &SITEMAP_URL_COLUMNS, "q_sitemap_urls", &tail)
}

fn entry(conn: &Connection, address: &str) -> Row {
    let tail = format!("WHERE address = {}", lit(address));
    let mut found = rows(conn, &SITEMAP_URL_COLUMNS, "q_sitemap_urls", &tail);
    assert_eq!(found.len(), 1, "genau ein Eintrag mit address = {address}");
    found.remove(0)
}

fn manifest(conn: &Connection) -> Manifest {
    rows(conn, &["key", "value"], "q_manifest", "")
        .into_iter()
        .map(|r| (r["key"].clone().unwrap(), r["value"].clone()))
        .collect()
}

fn view_columns(conn: &Connection, view: &str) -> Vec<String> {
    rows(
        conn,
        &["name"],
        &format!("pragma_table_info({})", lit(view)),
        "ORDER BY cid",
    )
    .into_iter()
    .map(|r| r["name"].clone().unwrap())
    .collect()
}

fn q_views(conn: &Connection) -> Vec<String> {
    rows(
        conn,
        &["name"],
        "sqlite_master",
        "WHERE type = 'view' AND substr(name, 1, 2) = 'q_' ORDER BY name",
    )
    .into_iter()
    .map(|r| r["name"].clone().unwrap())
    .collect()
}

/// Treffer einer Zeichenkette in allen Textspalten aller `q_`-Sichten.
fn text_hits(conn: &Connection, needle: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for view in q_views(conn) {
        for column in view_columns(conn, &view) {
            let sql = format!(
                "SELECT COUNT(*) FROM {v} WHERE typeof({c}) = 'text' AND instr({c}, {n}) > 0",
                v = ident(&view),
                c = ident(&column),
                n = lit(needle)
            );
            if count(conn, &sql) > 0 {
                hits.push(format!("{view}.{column}"));
            }
        }
    }
    hits
}

// ---------------------------------------------------------------------------------------------------------------
// q_robots_files

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_checked_origin_has_one_robots_row_with_its_status_and_code() {
    let c = crawl_robots().await;
    let conn = c.conn();
    // Erwartung je Host: (fetch_status, status_code, Versuche); robots.retries = 1, wiederholt wird nur „nicht
    // erreichbar“ (CRAWL-100: 5xx, 429, Verbindungsfehler).
    for (host, status, code, attempts) in [
        ("robots.test", "ok", Some("200"), "1"),
        ("r404.test", "not_found", Some("404"), "1"),
        ("r403.test", "not_found", Some("403"), "1"),
        ("r503.test", "unreachable", Some("503"), "2"),
        ("r429.test", "unreachable", Some("429"), "2"),
        ("tot.test", "unreachable", None, "2"),
        ("rleer.test", "ok", Some("200"), "1"),
        ("rgross.test", "ok", Some("200"), "1"),
        ("rweiter.test", "ok", Some("200"), "1"),
    ] {
        let row = robots_row(&conn, &format!("http://{host}"));
        assert_eq!(get(&row, "fetch_status"), Some(status), "{host}: {row:?}");
        assert_eq!(get(&row, "status_code"), code, "{host}: {row:?}");
        assert_eq!(get(&row, "attempts"), Some(attempts), "{host}: {row:?}");
        assert_eq!(
            get(&row, "robots_url"),
            Some(format!("http://{host}/robots.txt").as_str()),
            "{host}"
        );
        if host != "tot.test" {
            assert_eq!(
                c.fetched(host, "/robots.txt").to_string(),
                if host == "robots.test" { "2" } else { attempts },
                "{host}: Abrufe laut Request-Log (robots.test auf zwei Ports)"
            );
        }
    }
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_port_is_an_origin_of_its_own_and_origins_are_unique() {
    let c = crawl_robots().await;
    let conn = c.conn();
    let all = robots_rows(&conn);
    let origins: BTreeSet<_> = all.iter().map(|r| r["origin"].clone()).collect();
    assert_eq!(origins.len(), all.len(), "eine Zeile je Origin");
    let ported: Vec<&Row> = all
        .iter()
        .filter(|r| get(r, "origin").is_some_and(|o| o.starts_with("http://robots.test:")))
        .collect();
    assert_eq!(ported.len(), 1, "{all:?}");
    let origin = get(ported[0], "origin").unwrap();
    assert_eq!(
        get(ported[0], "robots_url"),
        Some(format!("{origin}/robots.txt").as_str())
    );
    // Hosts, die der Crawl nicht geprüft hat, stehen nicht in der Sicht.
    assert_eq!(all.len(), 10, "{origins:?}");
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_body_is_the_delivered_text_capped_at_500_kib() {
    let c = crawl_robots().await;
    let conn = c.conn();
    let body = |host: &str| robots_row(&conn, &format!("http://{host}"))["body"].clone();
    // Gemischte Zeilenenden, Umlaute, unbekannte Zeile und Leerzeichen am Ende bleiben erhalten.
    let delivered = route_body("robots.test", "/robots.txt");
    assert!(delivered.contains("\r\n") && delivered.contains("你好"));
    assert_eq!(body("robots.test"), Some(delivered));
    // Weiterleitung: der Text der letzten Antwort.
    assert_eq!(
        body("rweiter.test"),
        Some(route_body("rweiter.test", "/robots-neu.txt"))
    );
    // Leere Datei: es liegt ein (leerer) Text vor.
    assert_eq!(body("rleer.test"), Some(String::new()));
    let big = body("rgross.test").expect("body der großen Datei");
    assert!(big.len() <= MAX_ROBOTS, "{} Bytes", big.len());
    assert!(big.starts_with(&route_body("rgross.test", "/robots.txt")));
    // Ohne HTTP-Antwort liegt kein Text vor.
    assert_eq!(body("tot.test"), None);
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_fetched_at_is_iso_8601_with_offset_within_the_crawl() {
    let c = crawl_robots().await;
    let conn = c.conn();
    // OUT-234: Zeitpunkte ISO 8601 mit Offset; julianday() lehnt alles andere ab.
    let bad = rows(
        &conn,
        &["origin", "fetched_at"],
        "q_robots_files",
        "WHERE fetched_at IS NULL OR julianday(fetched_at) IS NULL \
         OR NOT (fetched_at GLOB '????-??-??T*Z' OR fetched_at GLOB '????-??-??T*[+-]??:??') \
         OR julianday(fetched_at) < julianday((SELECT value FROM q_manifest WHERE key = 'started_at')) - 0.001 \
         OR julianday(fetched_at) > julianday((SELECT value FROM q_manifest WHERE key = 'ended_at')) + 0.001",
    );
    assert_eq!(bad, Vec::<Row>::new());
}

const CUSTOM_MAIN: &str =
    "# eigene Datei: für diesen Crawl\nUser-agent: *\nDisallow: /eigene/\nAllow: /\n";
const CUSTOM_503: &str = "User-agent: *\nAllow: /\n";

async fn crawl_custom() -> Crawled {
    let env = Env::new();
    let mut cfg = os_model::CrawlConfig::default();
    for (host, text) in [("robots.test", CUSTOM_MAIN), ("r503.test", CUSTOM_503)] {
        cfg.robots
            .custom_files
            .insert(host.to_string(), text.to_string());
    }
    let profile = env.work.path().join("eigene.osconfig");
    std::fs::write(&profile, cfg.to_osconfig_string().unwrap()).unwrap();
    let profile = profile.to_string_lossy().into_owned();
    crawl_with(
        env,
        &["--crawl", "http://robots.test/"],
        &["--config", &profile],
    )
    .await
}

// spec: OUT-277
// spec: CRAWL-102
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_custom_robots_file_is_marked_custom_with_the_configured_text() {
    let c = crawl_custom().await;
    let conn = c.conn();
    for (host, text) in [("robots.test", CUSTOM_MAIN), ("r503.test", CUSTOM_503)] {
        let row = robots_row(&conn, &format!("http://{host}"));
        assert_eq!(get(&row, "fetch_status"), Some("custom"), "{row:?}");
        assert_eq!(get(&row, "body"), Some(text), "{host}");
        assert_eq!(c.fetched(host, "/robots.txt"), 0, "{host}: Live-Datei");
    }
    // Hosts ohne eigene Datei benutzen weiter die Live-Datei.
    let other = robots_row(&conn, "http://r404.test");
    assert_eq!(get(&other, "fetch_status"), Some("not_found"));
    assert_eq!(
        get(&robots_row(&conn, "http://rweiter.test"), "fetch_status"),
        Some("ok")
    );
}

// „status_code (NULL ohne HTTP-Antwort)“: Eine hinterlegte Datei wird nicht abgerufen.
// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_custom_robots_file_has_no_status_code_because_nothing_was_fetched() {
    let c = crawl_custom().await;
    let row = robots_row(&c.conn(), "http://robots.test");
    assert_eq!(c.fetched("robots.test", "/robots.txt"), 0);
    assert_eq!(get(&row, "status_code"), None, "{row:?}");
}

// Ein Zeitpunkt vor dem Crawl wäre eine falsche Angabe.
// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_custom_robots_file_does_not_claim_a_fetch_before_the_crawl() {
    let c = crawl_custom().await;
    assert_eq!(
        count(
            &c.conn(),
            "SELECT COUNT(*) FROM q_robots_files WHERE fetch_status = 'custom' AND fetched_at IS NOT NULL \
             AND julianday(fetched_at) < \
             julianday((SELECT value FROM q_manifest WHERE key = 'started_at')) - 0.001"
        ),
        0
    );
}

// OUT-277, Nachtrag 22.12.2026: kein Abruf, also keine Zeile; `ignored` bleibt reserviert.
// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_mode_ignore_there_is_no_robots_row() {
    let c = crawl_with(
        Env::new(),
        &["--crawl", "http://robots.test/"],
        &["--set", "robots.mode=ignore"],
    )
    .await;
    assert_eq!(c.fetched("robots.test", "/robots.txt"), 0);
    assert_eq!(robots_rows(&c.conn()), Vec::<Row>::new());
}

// spec: OUT-277
// spec: CRAWL-099
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_mode_ignore_but_report_the_file_is_fetched_and_listed() {
    let c = crawl_with(
        Env::new(),
        &["--crawl", "http://robots.test/"],
        &["--set", "robots.mode=ignore_but_report"],
    )
    .await;
    let row = robots_row(&c.conn(), "http://robots.test");
    assert_eq!(get(&row, "fetch_status"), Some("ok"));
    assert_eq!(get(&row, "status_code"), Some("200"));
    assert_eq!(row["body"], Some(route_body("robots.test", "/robots.txt")));
}

// ---------------------------------------------------------------------------------------------------------------
// q_sitemaps

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_index_and_its_two_children_are_three_rows_linked_by_parent() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let index = sitemap_row(&conn, "http://site.test/index.xml");
    let id = index["sitemap_id"].clone();
    assert!(id.is_some());
    let family: BTreeSet<Option<String>> = sitemap_rows(&conn)
        .into_iter()
        .filter(|r| r["sitemap_id"] == id || r["parent_sitemap_id"] == id)
        .map(|r| r["sitemap_url"].clone())
        .collect();
    let wanted: BTreeSet<Option<String>> = ["index.xml", "kind-1.xml", "kind-fehlt.xml"]
        .iter()
        .map(|p| Some(format!("http://site.test/{p}")))
        .collect();
    assert_eq!(family, wanted);

    assert_eq!(get(&index, "parent_sitemap_id"), None);
    assert_eq!(get(&index, "depth"), Some("0"));
    assert_eq!(get(&index, "status_code"), Some("200"));
    assert_eq!(get(&index, "entries"), Some("2"));
    let child = sitemap_row(&conn, "http://site.test/kind-1.xml");
    assert_eq!(get(&child, "depth"), Some("1"));
    assert_eq!(get(&child, "status_code"), Some("200"));
    assert_eq!(get(&child, "kind"), Some("urlset"));
    assert_ne!(child["kind"], index["kind"]);
    let missing = sitemap_row(&conn, "http://site.test/kind-fehlt.xml");
    assert_eq!(get(&missing, "depth"), Some("1"));
    assert_eq!(get(&missing, "status_code"), Some("404"));
    assert_eq!(get(&missing, "entries"), Some("0"));
    // Ein Index hat keine Seiten-URLs.
    assert!(entry_rows(&conn, "http://site.test/index.xml").is_empty());
    assert!(entry_rows(&conn, "http://site.test/kind-fehlt.xml").is_empty());
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirected_sitemap_is_one_row_with_the_requested_and_the_final_address() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let row = sitemap_row(&conn, "http://site.test/sitemap.xml");
    assert_eq!(
        get(&row, "final_url"),
        Some("http://site.test/sitemap-1.xml")
    );
    // Nicht als defekt erkennbar: der Grund für diesen Eintrag der Spec.
    assert_eq!(get(&row, "status_code"), Some("200"), "{row:?}");
    assert_eq!(get(&row, "error"), None, "{row:?}");
    assert_eq!(get(&row, "entries"), Some("1"));
    let entries = entry_rows(&conn, "http://site.test/sitemap.xml");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        get(&entries[0], "address"),
        Some("http://site.test/s-1.html")
    );
    // Keine zweite Zeile für ein Weiterleitungsziel oder einen Zwischenschritt.
    let urls: BTreeSet<_> = sitemap_rows(&conn)
        .into_iter()
        .map(|r| r["sitemap_url"].clone().unwrap())
        .collect();
    for step in [
        "http://site.test/sitemap-1.xml",
        "http://site.test/weiter-2.xml",
        "http://zwischen.test/weiter-3.xml",
        "http://andere.test/ziel.xml?v=1",
    ] {
        assert!(!urls.contains(step), "{step} in {urls:?}");
    }
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn final_url_is_the_end_of_a_chain_over_several_steps_and_hosts() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let row = sitemap_row(&conn, "http://site.test/weiter.xml");
    assert_eq!(
        get(&row, "final_url"),
        Some("http://andere.test/ziel.xml?v=1")
    );
    assert_eq!(get(&row, "status_code"), Some("200"), "{row:?}");
    let entries = entry_rows(&conn, "http://site.test/weiter.xml");
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(
        get(&entries[0], "loc_raw"),
        Some("http://site.test/z-1.html")
    );
    assert_eq!(entries[0]["sitemap_id"], row["sitemap_id"]);
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn final_url_equals_sitemap_url_without_a_redirect() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let all = sitemap_rows(&conn);
    // zehn Angaben der robots.txt und zwei Kinder des Index
    assert_eq!(all.len(), 12, "{all:#?}");
    for row in all {
        let url = get(&row, "sitemap_url").unwrap();
        if ![
            "http://site.test/sitemap.xml",
            "http://site.test/weiter.xml",
        ]
        .contains(&url)
        {
            assert_eq!(row["final_url"], row["sitemap_url"], "{row:?}");
        }
    }
}

// spec: OUT-277
// spec: TECH-210
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gzip_sitemaps_are_read_and_size_bytes_is_the_unpacked_size() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let encoded = sitemap_row(&conn, "http://site.test/kodiert.xml");
    assert_eq!(
        encoded["size_bytes"],
        Some(route_body("site.test", "/kodiert.xml").len().to_string())
    );
    assert_eq!(get(&encoded, "entries"), Some("1"));
    // gepackt.xml.gz enthält 261 Bytes XML mit zwei Einträgen.
    let packed = sitemap_row(&conn, "http://site.test/gepackt.xml.gz");
    assert_eq!(get(&packed, "kind"), Some("urlset"));
    assert_eq!(get(&packed, "status_code"), Some("200"));
    assert_eq!(get(&packed, "size_bytes"), Some("261"));
    assert_eq!(get(&packed, "entries"), Some("2"));
    let first = entry(&conn, "http://site.test/g-1.html");
    assert_eq!(get(&first, "changefreq"), Some("hourly"));
    assert_eq!(get(&first, "priority"), Some("0.6"));
    assert_eq!(first["sitemap_id"], packed["sitemap_id"]);
    // Dieselbe Regel für eine Datei ohne Kompression.
    assert_eq!(
        sitemap_row(&conn, "http://site.test/werte.xml")["size_bytes"],
        Some(route_body("site.test", "/werte.xml").len().to_string())
    );
}

// spec: OUT-277
// spec: CRAWL-060
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_invalid_file_names_its_error_and_keeps_the_entries_read_before_it() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let broken = sitemap_row(&conn, "http://site.test/kaputt.xml");
    assert_eq!(get(&broken, "status_code"), Some("200"));
    assert!(
        get(&broken, "error").is_some_and(|e| !e.trim().is_empty()),
        "{broken:?}"
    );
    let addresses: BTreeSet<_> = entry_rows(&conn, "http://site.test/kaputt.xml")
        .into_iter()
        .map(|r| r["address"].clone().unwrap())
        .collect();
    for page in ["d-1", "d-2"] {
        assert!(
            addresses.contains(&format!("http://site.test/{page}.html")),
            "{addresses:?}"
        );
    }
    // Fehlerfreie Dateien nennen keinen Fehler.
    for name in ["index.xml", "kind-1.xml", "werte.xml", "gepackt.xml.gz"] {
        let row = sitemap_row(&conn, &format!("http://site.test/{name}"));
        assert_eq!(get(&row, "error"), None, "{row:?}");
    }
    // Eine HTML-Seite ist eine verarbeitete Datei ohne Einträge.
    let html = sitemap_row(&conn, "http://site.test/keine-karte.xml");
    assert_eq!(get(&html, "entries"), Some("0"), "{html:?}");
    assert!(entry_rows(&conn, "http://site.test/keine-karte.xml").is_empty());
}

// spec: OUT-277
// spec: TECH-210
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_entries_are_counted_but_not_listed() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let row = sitemap_row(&conn, "http://site.test/kind-1.xml");
    assert_eq!(get(&row, "invalid_entries"), Some("1"), "{row:?}");
    // `entries` zählt alle Einträge der Datei, auch ungültige (Nachtrag 22.12.2026).
    assert_eq!(get(&row, "entries"), Some("3"), "{row:?}");
    assert_eq!(entry_rows(&conn, "http://site.test/kind-1.xml").len(), 2);
    let clean = sitemap_row(&conn, "http://site.test/werte.xml");
    assert_eq!(get(&clean, "invalid_entries"), Some("0"), "{clean:?}");
    assert_eq!(get(&clean, "entries"), Some("10"), "{clean:?}");
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sitemap_on_an_unreachable_host_has_a_row_without_a_status_code() {
    let c = crawl_sitemaps().await;
    let row = sitemap_row(&c.conn(), "http://tot.test/karte.xml");
    assert_eq!(get(&row, "status_code"), None, "{row:?}");
    assert_eq!(get(&row, "entries"), Some("0"));
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn found_via_tells_robots_txt_configuration_and_start_apart() {
    let c = crawl_sitemaps().await;
    let robots = sitemap_row(&c.conn(), "http://site.test/index.xml");
    let robots_child = sitemap_row(&c.conn(), "http://site.test/kind-fehlt.xml");
    // Als Start-URL: eine Sitemap ohne crawl_linked-Umweg (TECH-210), Tiefe 0, ohne Eltern.
    let c = crawl_with(
        Env::new(),
        &["--crawl", "http://site.test/kind-1.xml"],
        &["--set", "sitemaps.crawl_linked=false"],
    )
    .await;
    let conn = c.conn();
    let all = sitemap_rows(&conn);
    assert_eq!(all.len(), 1, "{all:?}");
    let start = sitemap_row(&conn, "http://site.test/kind-1.xml");
    assert_eq!(get(&start, "depth"), Some("0"));
    assert_eq!(get(&start, "parent_sitemap_id"), None);
    assert_eq!(get(&start, "status_code"), Some("200"));
    assert_eq!(start["final_url"], start["sitemap_url"]);
    assert_eq!(entry_rows(&conn, "http://site.test/kind-1.xml").len(), 2);
    // Aus der Konfiguration (absolute Angabe, CRAWL-059): Herkunft `config` (Name aus CRAWL-148).
    let c = crawl_with(
        Env::new(),
        &["--crawl", "http://site.test/"],
        &[
            "--set",
            "sitemaps.auto_discover_robots=false",
            "--set",
            "sitemaps.urls=http://site.test/werte.xml",
        ],
    )
    .await;
    let all = sitemap_rows(&c.conn());
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        get(&all[0], "sitemap_url"),
        Some("http://site.test/werte.xml")
    );
    assert_eq!(get(&all[0], "found_via"), Some("config"));
    assert_eq!(get(&start, "found_via"), Some("start"));
    // Kinder eines Index tragen den Wert des Index.
    assert_eq!(get(&robots, "found_via"), Some("robots"));
    assert_eq!(get(&robots_child, "found_via"), Some("robots"));
    let kinds: BTreeSet<_> = [&robots, &start, &all[0]]
        .iter()
        .map(|r| r["found_via"].clone().expect("found_via gesetzt"))
        .collect();
    assert_eq!(kinds.len(), 3, "{kinds:?}");
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sitemap_as_list_source_fills_both_views() {
    let c = crawl_with(
        Env::new(),
        &["--crawl-sitemap", "http://site.test/index.xml"],
        &[],
    )
    .await;
    let conn = c.conn();
    let index = sitemap_row(&conn, "http://site.test/index.xml");
    let child = sitemap_row(&conn, "http://site.test/kind-1.xml");
    assert_eq!(child["parent_sitemap_id"], index["sitemap_id"]);
    assert_eq!(get(&index, "found_via"), Some("list"));
    assert_eq!(get(&child, "found_via"), Some("list"));
    let entries = entry_rows(&conn, "http://site.test/kind-1.xml");
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(entries
        .iter()
        .all(|e| e["sitemap_id"] == child["sitemap_id"]));
}

// ---------------------------------------------------------------------------------------------------------------
// q_sitemap_urls

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn entries_name_loc_raw_changefreq_and_priority_as_in_the_file() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    // (Adresse, loc_raw, lastmod, changefreq, priority)
    for (address, loc_raw, lastmod, changefreq, priority) in [
        (
            "w-1.html",
            "http://site.test/w-1.html",
            Some("2026-12-01T10:00:00+01:00"),
            Some("weekly"),
            Some(0.8),
        ),
        // `address` ist normalisiert, `loc_raw` steht wie in der Datei.
        (
            "w-2.html",
            "HTTP://SITE.test:80/x/../w-2.html",
            None,
            Some("never"),
            Some(0.0),
        ),
        (
            "größe-w-3.html",
            "http://site.test/größe-w-3.html",
            None,
            Some("always"),
            Some(1.0),
        ),
        ("w-4.html", "http://site.test/w-4.html", None, None, None),
    ] {
        let row = entry(&conn, &format!("http://site.test/{address}"));
        assert_eq!(get(&row, "loc_raw"), Some(loc_raw));
        assert_eq!(get(&row, "lastmod"), lastmod, "{address}");
        assert_eq!(get(&row, "changefreq"), changefreq, "{address}");
        assert_eq!(number(&row, "priority"), priority, "{address}");
    }
}

fn number(row: &Row, column: &str) -> Option<f64> {
    get(row, column).map(|v| v.parse().unwrap_or_else(|_| panic!("{column} = {v:?}")))
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unusual_changefreq_and_priority_values_are_never_replaced_by_other_values() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let page = |n: &str| entry(&conn, &format!("http://site.test/{n}"));
    // Außerhalb des Protokolls, aber eine Zahl bzw. ein Text: wie in der Datei.
    let w5 = page("w-5.html?b=2&a=1");
    assert_eq!(get(&w5, "changefreq"), Some("vierzehntägig"));
    assert_eq!(number(&w5, "priority"), Some(1.5));
    assert_eq!(number(&page("w-7.html"), "priority"), Some(-1.0));
    assert_eq!(
        get(&w5, "loc_raw"),
        Some("http://site.test/w-5.html?b=2&a=1")
    );
    // Nicht lesbar (`hoch`, `0,5`, `NaN`): NULL.
    for n in ["w-6.html", "w-8.html", "w-9.html"] {
        let row = page(n);
        assert_eq!(get(&row, "priority"), None, "{n}: {row:?}");
    }
    assert!(matches!(
        get(&page("w-6.html"), "changefreq"),
        None | Some("")
    ));
    // Ohne Leerraum am Rand.
    let w10 = page("w-10.html");
    assert_eq!(get(&w10, "loc_raw"), Some("http://site.test/w-10.html"));
    assert_eq!(get(&w10, "changefreq"), Some("monthly"));
    assert_eq!(number(&w10, "priority"), Some(0.25));
}

// OUT-277, Nachtrag 22.12.2026: Kleinschreibung ohne Leerraum am Rand, auch bei unbekannten Werten; fehlend = NULL.
// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changefreq_is_lowercase_trimmed_and_null_when_missing() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    for (page, wanted) in [
        ("c-1", Some("weekly")),
        ("c-2", Some("ab-und-zu")),
        ("c-3", Some("daily")),
        ("c-4", None),
    ] {
        let row = entry(&conn, &format!("http://site.test/{page}.html"));
        assert_eq!(get(&row, "changefreq"), wanted, "{page}");
    }
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sitemap_id_joins_every_entry_with_its_file() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let entries = count(&conn, "SELECT COUNT(*) FROM q_sitemap_urls");
    assert!(entries >= 18, "{entries}");
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_sitemap_urls e JOIN q_sitemaps s ON s.sitemap_id = e.sitemap_id \
             AND s.sitemap_url = e.sitemap_url"
        ),
        entries
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_sitemaps c WHERE c.parent_sitemap_id IS NOT NULL AND NOT EXISTS \
             (SELECT 1 FROM q_sitemaps p WHERE p.sitemap_id = c.parent_sitemap_id AND p.depth = c.depth - 1)"
        ),
        0
    );
    assert_eq!(
        count(&conn, "SELECT COUNT(DISTINCT sitemap_id) FROM q_sitemaps"),
        count(&conn, "SELECT COUNT(*) FROM q_sitemaps")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Festlegungen aus OUT-277, Nachtrag 22.12.2026 (Startpunkt http://grenz.test/)

async fn crawl_limits() -> Crawled {
    crawl_with(Env::new(), &["--crawl", "http://grenz.test/"], &[]).await
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loc_raw_is_the_xml_text_without_outer_whitespace_and_otherwise_unchanged() {
    let c = crawl_limits().await;
    let raw: BTreeSet<_> = entry_rows(&c.conn(), "http://grenz.test/roh.xml")
        .into_iter()
        .map(|r| r["loc_raw"].clone().unwrap())
        .collect();
    let wanted: BTreeSet<String> = [
        "http://grenz.test/r-1.html?b=2&a=1",
        "http://grenz.test/r-2.html?b=2&a=1&c=%c3%BC",
        "http://GRENZ.test/./r-3.html",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    assert_eq!(raw, wanted);
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn five_redirects_are_followed_to_the_sitemap() {
    let c = crawl_limits().await;
    let row = sitemap_row(&c.conn(), "http://grenz.test/fuenf-0.xml");
    assert_eq!(
        get(&row, "final_url"),
        Some("http://grenz.test/fuenf-5.xml")
    );
    assert_eq!(get(&row, "status_code"), Some("200"), "{row:?}");
    assert_eq!(get(&row, "entries"), Some("1"), "{row:?}");
}

// Mehr als fünf Weiterleitungen: Abbruch, `final_url` = letzte angefragte Adresse, `status_code` = deren 3xx-Status.
// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn more_than_five_redirects_stop_at_the_last_requested_address() {
    let c = crawl_limits().await;
    let conn = c.conn();
    let row = sitemap_row(&conn, "http://grenz.test/sieben-0.xml");
    // Abgerufen sind die Datei und fünf Weiterleitungsziele, das sechste nicht mehr.
    assert_eq!(c.fetched("grenz.test", "/sieben-5.xml"), 1);
    assert_eq!(c.fetched("grenz.test", "/sieben-6.xml"), 0);
    assert_eq!(
        get(&row, "final_url"),
        Some("http://grenz.test/sieben-5.xml")
    );
    assert_eq!(get(&row, "status_code"), Some("301"), "{row:?}");
    assert_eq!(get(&row, "entries"), Some("0"), "{row:?}");
    assert!(entry_rows(&conn, "http://grenz.test/sieben-0.xml").is_empty());
}

// CRAWL-100: mehr als fünf Weiterleitungen der robots.txt = wie 404.
// spec: OUT-277
// spec: CRAWL-100
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn robots_txt_with_more_than_five_redirects_counts_as_not_found() {
    let c = crawl_limits().await;
    let row = robots_row(&c.conn(), "http://rlang.test");
    assert_eq!(get(&row, "fetch_status"), Some("not_found"), "{row:?}");
    assert_eq!(
        get(&row, "robots_url"),
        Some("http://rlang.test/robots.txt")
    );
    assert_eq!(c.fetched("rlang.test", "/s.html"), 1, "alles erlaubt");
}

// Eine Zeile je URL und Sitemap-Datei, nicht je Eintrag; `entries` zählt trotzdem alle Einträge der Datei.
// spec: OUT-277
// spec: OUT-234
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repeated_address_is_one_row_per_file_and_entries_counts_every_entry() {
    let c = crawl_limits().await;
    let conn = c.conn();
    let row = sitemap_row(&conn, "http://grenz.test/doppelt.xml");
    assert_eq!(get(&row, "entries"), Some("5"), "{row:?}");
    assert_eq!(get(&row, "invalid_entries"), Some("1"), "{row:?}");
    let addresses: Vec<_> = entry_rows(&conn, "http://grenz.test/doppelt.xml")
        .into_iter()
        .map(|r| r["address"].clone().unwrap())
        .collect();
    assert_eq!(
        addresses,
        [
            "http://grenz.test/andere.html",
            "http://grenz.test/gleich.html"
        ]
    );
    // In einer zweiten Datei ist dieselbe Adresse eine eigene Zeile.
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_sitemap_urls WHERE address = 'http://grenz.test/gleich.html'"
        ),
        2
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Selbstbeschreibung und Bestand

fn archive(schema: u32) -> PathBuf {
    repo()
        .join("tests")
        .join("fixtures")
        .join("migrations")
        .join(format!("schema-v{schema}"))
        .join("crawl.ospider")
}

fn copy_to(src: &Path, dir: &Path, name: &str) -> PathBuf {
    let dst = dir.join(name);
    std::fs::copy(src, &dst).unwrap();
    dst
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_views_have_the_columns_of_the_spec_and_q_columns_has_no_gap() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    for (view, wanted) in [
        ("q_robots_files", &ROBOTS_COLUMNS[..]),
        ("q_sitemaps", &SITEMAP_COLUMNS[..]),
        ("q_sitemap_urls", &SITEMAP_URL_COLUMNS[..]),
    ] {
        assert_eq!(view_columns(&conn, view), wanted, "{view}");
    }
    for view in q_views(&conn) {
        let tail = format!("WHERE \"view\" = {}", lit(&view));
        let described = rows(
            &conn,
            &["column", "type", "description"],
            "q_columns",
            &tail,
        );
        let mut names: Vec<String> = described
            .iter()
            .map(|r| r["column"].clone().unwrap())
            .collect();
        names.sort();
        let mut actual = view_columns(&conn, &view);
        actual.sort();
        assert_eq!(names, actual, "q_columns für {view}");
        for d in &described {
            assert!(
                get(d, "description").is_some_and(|t| !t.trim().is_empty()),
                "{view}: {d:?}"
            );
            let ty = get(d, "type").unwrap_or_default().to_string();
            let column = get(d, "column").unwrap();
            let blob = view == "q_page_html" && column == "body";
            assert!(
                if blob {
                    ty == "BLOB"
                } else {
                    ["INTEGER", "REAL", "TEXT"].contains(&ty.as_str())
                },
                "{view}.{column}: {ty}"
            );
        }
    }
    let m = manifest(&conn);
    assert_eq!(m["read_api_version"].as_deref(), Some("1"));
    assert_eq!(m["format"].as_deref(), Some("ospider"));
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stored_values_have_the_type_named_in_q_columns() {
    for c in [crawl_robots().await, crawl_sitemaps().await] {
        let conn = c.conn();
        for view in ["q_robots_files", "q_sitemaps", "q_sitemap_urls"] {
            let tail = format!("WHERE \"view\" = {}", lit(view));
            for d in rows(&conn, &["column", "type"], "q_columns", &tail) {
                let column = ident(get(&d, "column").unwrap());
                let ty = get(&d, "type").unwrap().to_lowercase();
                let sql = format!(
                    "SELECT COUNT(*) FROM {view} WHERE typeof({column}) NOT IN ('null', {})",
                    lit(&ty)
                );
                assert_eq!(count(&conn, &sql), 0, "{view}.{column} ist nicht {ty}");
            }
        }
    }
}

// spec: OUT-277
// spec: OUT-234
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_old_columns_of_q_sitemap_urls_and_their_descriptions_are_unchanged() {
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let dir = tempfile::tempdir().unwrap();
    let old = open_ro(&copy_to(&archive(9), dir.path(), "v9.ospider"));
    // Die Sicht aus Schema 9 über dieselbe Datei liefert dieselben Zeilen in den bisherigen Spalten.
    let sql = rows(
        &old,
        &["sql"],
        "sqlite_master",
        "WHERE type = 'view' AND name = 'q_sitemap_urls'",
    )[0]["sql"]
        .clone()
        .unwrap();
    let select = sql[sql.find("SELECT").expect("SELECT der Sicht")..]
        .trim_end()
        .trim_end_matches(';')
        .to_string();
    let columns = &SITEMAP_URL_COLUMNS[..4];
    assert_eq!(view_columns(&old, "q_sitemap_urls"), columns);
    let order = "ORDER BY 1, 2";
    let before = rows(&conn, columns, &format!("({select})"), order);
    assert!(before.len() >= 18);
    assert_eq!(rows(&conn, columns, "q_sitemap_urls", order), before);
    // Alle bisherigen Zeilen von q_columns stehen unverändert in der neuen Datei.
    let described = |conn: &Connection| -> BTreeSet<Vec<Option<String>>> {
        rows(
            conn,
            &["view", "column", "type", "description"],
            "q_columns",
            "",
        )
        .into_iter()
        .map(|r| r.into_values().collect())
        .collect()
    };
    let (old_rows, new_rows) = (described(&old), described(&conn));
    let changed: Vec<_> = old_rows.difference(&new_rows).collect();
    assert!(changed.is_empty(), "{changed:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Dateien älterer Schemata

/// Datei mit Schema `schema` (Kompatibilitätsarchiv) und den Zeilen, die `source` zu URLs, robots.txt und Sitemaps
/// gespeichert hat: So hätte eine ältere Version denselben Crawl abgelegt (OUT-277: neu gespeichert wird nur
/// `final_url`). Übernommen werden die Spalten, die beide Schemata kennen.
fn old_file_with_rows_of(source: &Path, schema: u32, dir: &Path) -> PathBuf {
    let path = copy_to(&archive(schema), dir, &format!("alt-v{schema}.ospider"));
    let conn = Connection::open(format!("{}?mode=rw", file_uri(&path))).unwrap();
    conn.execute_batch(&format!(
        "ATTACH DATABASE {} AS neu",
        lit(&format!("{}?mode=ro", file_uri(source)))
    ))
    .unwrap();
    let columns = |db: &str, table: &str| -> Vec<String> {
        rows(
            &conn,
            &["name"],
            &format!("pragma_table_info({}, {})", lit(table), lit(db)),
            "ORDER BY cid",
        )
        .into_iter()
        .map(|r| r["name"].clone().unwrap())
        .collect()
    };
    for table in ["urls", "robots_files", "sitemaps", "sitemap_entries"] {
        let new = columns("neu", table);
        let common: Vec<String> = columns("main", table)
            .into_iter()
            .filter(|c| new.contains(c))
            .map(|c| ident(&c))
            .collect();
        assert!(!common.is_empty(), "{table}");
        let list = common.join(", ");
        conn.execute_batch(&format!(
            "DELETE FROM main.{table}; INSERT INTO main.{table} ({list}) SELECT {list} FROM neu.{table};"
        ))
        .unwrap_or_else(|e| panic!("Schema {schema}, {table}: {e}"));
    }
    assert_eq!(
        count(&conn, "SELECT user_version FROM pragma_user_version"),
        i64::from(schema)
    );
    conn.execute_batch("DETACH DATABASE neu").unwrap();
    path
}

type Dump = (Vec<Row>, Vec<Row>, Vec<Row>);

fn dump(conn: &Connection) -> Dump {
    (
        robots_rows(conn),
        sitemap_rows(conn),
        rows(
            conn,
            &SITEMAP_URL_COLUMNS,
            "q_sitemap_urls",
            "ORDER BY sitemap_id, address",
        ),
    )
}

/// Migriert `path` durch Öffnen mit der aktuellen CLI (`--load-crawl` mit Export).
async fn load_with_cli(env: &Env, path: &Path) {
    let run = env
        .run_async(vec![
            "--load-crawl".to_string(),
            path.to_string_lossy().into_owned(),
            "--export-tabs".to_string(),
            "Internal:All".to_string(),
            "--output-folder".to_string(),
            "out".to_string(),
            "--overwrite".to_string(),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
}

async fn assert_migrated_like_new(c: &Crawled) {
    let new = dump(&c.conn());
    for schema in 5..=9 {
        let old = old_file_with_rows_of(&c.file, schema, c.env.work.path());
        // Vor der Migration gibt es die Sichten nicht.
        let views = q_views(&open_ro(&old));
        assert!(!views.iter().any(|v| v == "q_sitemaps"), "{views:?}");
        load_with_cli(&c.env, &old).await;
        let conn = open_ro(&old);
        let mut migrated = dump(&conn);
        for row in &mut migrated.1 {
            assert_eq!(row["final_url"], None, "Schema {schema}: {row:?}");
            row.remove("final_url");
        }
        let mut wanted = new.clone();
        for row in &mut wanted.1 {
            row.remove("final_url");
        }
        assert_eq!(migrated.0, wanted.0, "q_robots_files, Schema {schema}");
        assert_eq!(migrated.1, wanted.1, "q_sitemaps, Schema {schema}");
        assert_eq!(migrated.2, wanted.2, "q_sitemap_urls, Schema {schema}");
        assert_eq!(
            view_columns(&conn, "q_sitemaps"),
            SITEMAP_COLUMNS,
            "Schema {schema}"
        );
        assert_eq!(
            count(
                &conn,
                "SELECT COUNT(*) FROM q_columns WHERE \"view\" IN ('q_robots_files', 'q_sitemaps')"
            ),
            (ROBOTS_COLUMNS.len() + SITEMAP_COLUMNS.len()) as i64,
            "Schema {schema}"
        );
        assert_eq!(manifest(&conn)["read_api_version"].as_deref(), Some("1"));
    }
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_migrated_from_schema_5_to_9_give_the_same_sitemap_rows_without_final_url() {
    let c = crawl_sitemaps().await;
    assert_migrated_like_new(&c).await;
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_migrated_from_schema_5_to_9_give_the_same_robots_rows() {
    let c = crawl_robots().await;
    assert_migrated_like_new(&c).await;
}

// ---------------------------------------------------------------------------------------------------------------
// Laufender Crawl, Pause, Fortsetzen

const SLOW_PAGES: usize = 60;

/// Site mit weitergeleiteter Sitemap (`/sitemap.xml` → `/karte.xml`) und langsamen Seiten, die nur dort stehen: Der
/// Crawl läuft nach dem Lesen der Sitemap mindestens `SLOW_PAGES` × 250 ms.
fn slow_scenario(dir: &Path) {
    let mut toml = String::from(
        "[[route]]\npath = \"/\"\nbody = \"<!doctype html><title>Start</title>\"\n\
         [[route]]\npath = \"/robots.txt\"\ncontent_type = \"text/plain\"\n\
         body = \"User-agent: *\\nDisallow: /nie/\\nSitemap: http://lang.test/sitemap.xml\\n\"\n\
         [[route]]\npath = \"/sitemap.xml\"\nstatus = 301\nlocation = \"/karte.xml\"\n",
    );
    let mut map = String::from("<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'>");
    for i in 0..SLOW_PAGES {
        toml.push_str(&format!(
            "[[route]]\npath = \"/p-{i}.html\"\ndelay_ms = 250\nbody = \"<!doctype html><title>{i}</title>\"\n"
        ));
        map.push_str(&format!(
            "<url><loc>http://lang.test/p-{i}.html</loc><changefreq>daily</changefreq><priority>0.4</priority></url>"
        ));
    }
    map.push_str("</urlset>");
    toml.push_str(&format!(
        "[[route]]\npath = \"/karte.xml\"\ncontent_type = \"application/xml\"\nbody = \"{map}\"\n"
    ));
    std::fs::write(dir.join(os_testsite::SCENARIO_FILE), toml).unwrap();
}

fn spawn(env: &Env, args: Vec<String>) -> Child {
    let mut cmd = env.command();
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().expect("openspider startbar")
}

fn interrupt(child: &Child) {
    #[cfg(unix)]
    {
        let pid = i32::try_from(child.id()).unwrap();
        // SAFETY: `kill` mit der PID eines eigenen Kindprozesses.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{GenerateConsoleCtrlEvent, CTRL_BREAK_EVENT};
        // SAFETY: eigene Prozessgruppe des Kindes (CREATE_NEW_PROCESS_GROUP in `spawn`).
        assert_ne!(
            unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) },
            0
        );
    }
}

/// Sichten einer Datei, die gerade geschrieben wird; `None`, solange noch keine Sitemap gespeichert ist.
fn live_dump(env: &Env) -> Option<(PathBuf, Dump, Manifest)> {
    let file = env.crawl_files().into_iter().next()?;
    let conn = Connection::open(format!("{}?mode=ro", file_uri(&file))).ok()?;
    conn.busy_timeout(Duration::from_secs(5)).ok()?;
    let sitemaps = try_rows(&conn, &["sitemap_id"], "q_sitemaps", "").ok()?;
    if sitemaps.is_empty() {
        return None;
    }
    let state = (dump(&conn), manifest(&conn));
    Some((file, state.0, state.1))
}

// spec: OUT-277
// spec: OUT-234
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_views_are_readable_while_running_and_stay_the_same_over_pause_and_resume() {
    let dir = tempfile::tempdir().unwrap();
    slow_scenario(dir.path());
    let site = start_dir(dir.path()).await;
    let env = Env::new();
    let mut child = spawn(
        &env,
        crawl_args(&site, &["--crawl", "http://lang.test/"], &[]),
    );
    let begin = Instant::now();
    let (file, running, m) = loop {
        if let Some(found) = live_dump(&env) {
            break found;
        }
        assert!(
            child.try_wait().unwrap().is_none() && begin.elapsed() < Duration::from_secs(60),
            "keine Sitemap-Zeile, solange der Crawl läuft"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(m["state"].as_deref(), Some("Running"), "{m:?}");
    assert_eq!(running.0.len(), 1, "{:?}", running.0);
    assert_eq!(get(&running.0[0], "origin"), Some("http://lang.test"));
    assert_eq!(get(&running.0[0], "fetch_status"), Some("ok"));
    assert_eq!(running.1.len(), 1, "{:?}", running.1);
    assert_eq!(
        get(&running.1[0], "sitemap_url"),
        Some("http://lang.test/sitemap.xml")
    );
    assert_eq!(
        get(&running.1[0], "final_url"),
        Some("http://lang.test/karte.xml")
    );
    assert_eq!(running.2.len(), SLOW_PAGES);
    // Python liest neben dem Schreiber, der Crawl läuft weiter.
    if let Some(python) = python() {
        let out = read_with_python(&python, &file, false);
        assert_eq!(out["q_sitemaps"], json!(1));
        assert_eq!(out["q_robots_files"], json!(1));
        assert_eq!(out["q_sitemap_urls"], json!(SLOW_PAGES));
    }
    assert!(
        child.try_wait().unwrap().is_none(),
        "Voraussetzung: der Crawl läuft beim Lesen noch"
    );

    interrupt(&child);
    let run =
        tokio::task::spawn_blocking(move || Run::from_output(child.wait_with_output().unwrap()))
            .await
            .unwrap();
    assert_eq!(run.code, 130, "{}", run.dump());
    let conn = open_ro(&file);
    assert_eq!(manifest(&conn)["state"].as_deref(), Some("Paused"));
    let paused = dump(&conn);
    drop(conn);
    assert_eq!(paused, running, "Pause ändert keine Zeile");

    let id = file.file_stem().unwrap().to_string_lossy().into_owned();
    let run = env
        .run_async(vec!["--load-crawl".to_string(), id, "--resume".to_string()])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let conn = open_ro(&file);
    let m = manifest(&conn);
    assert_eq!(m["state"].as_deref(), Some("Completed"));
    assert_eq!(m["end_reason"].as_deref(), Some("queue_empty"));
    let resumed = dump(&conn);
    assert_eq!(resumed.1, paused.1, "q_sitemaps nach dem Fortsetzen");
    assert_eq!(resumed.2, paused.2, "q_sitemap_urls nach dem Fortsetzen");
    // Der Zeitpunkt darf sich ändern, falls die robots.txt nach dem Fortsetzen neu geprüft wird.
    let without_time = |rows: &[Row]| -> Vec<Row> {
        rows.iter()
            .cloned()
            .map(|mut r| {
                r.remove("fetched_at");
                r
            })
            .collect()
    };
    assert_eq!(without_time(&resumed.0), without_time(&paused.0));
}

// ---------------------------------------------------------------------------------------------------------------
// Lesen ohne OpenSpider-Code: Python sqlite3 und der mitgelieferte Beispielleser

fn python() -> Option<String> {
    for name in ["python3", "python"] {
        let ok = Command::new(name)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            return Some(name.to_string());
        }
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "Python 3 fehlt in der CI: der fremde Leser ist nicht prüfbar"
    );
    eprintln!("SKIP: Python 3 nicht gefunden");
    None
}

/// Eigener Leser: nur `sqlite3`; liest jede Spalte jeder `q_`-Sicht, filtert und sortiert auf ihr.
const READER: &str = r#"
import json, sqlite3, sys
db = sqlite3.connect(sys.argv[1], uri=True, timeout=10)
out = {}
views = [r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='view' AND substr(name,1,2)='q_'")]
for v in views:
    cur = db.execute(f'SELECT * FROM "{v}"')
    cols = [d[0] for d in cur.description]
    rows = cur.fetchall()
    out[v] = len(rows)
    for c in cols:
        n = len(db.execute(f'SELECT "{c}" FROM "{v}" ORDER BY "{c}" DESC').fetchall())
        assert n >= 0
        db.execute(f'SELECT COUNT(*) FROM "{v}" WHERE "{c}" LIKE ? OR "{c}" > ?', ("%a%", "m")).fetchone()
        db.execute(f'SELECT "{c}", COUNT(*) FROM "{v}" GROUP BY "{c}"').fetchall()
print(json.dumps(out))
"#;

fn read_with_python(python: &str, file: &Path, immutable: bool) -> Value {
    let uri = format!(
        "{}?mode=ro{}",
        file_uri(file),
        if immutable { "&immutable=1" } else { "" }
    );
    let out = Command::new(python)
        .args(["-I", "-c", READER, &uri])
        .output()
        .expect("Python startbar");
    let run = Run::from_output(out);
    assert_eq!(run.code, 0, "{}", run.dump());
    serde_json::from_str(&run.stdout).unwrap()
}

// spec: OUT-277
// spec: OUT-234
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plain_python_sqlite3_reads_filters_and_sorts_all_views() {
    let Some(python) = python() else { return };
    let c = crawl_sitemaps().await;
    let conn = c.conn();
    let copy = copy_to(&c.file, c.env.work.path(), "kopie.ospider");
    for (file, immutable) in [(&c.file, false), (&copy, true)] {
        let out = read_with_python(&python, file, immutable);
        for view in ["q_robots_files", "q_sitemaps", "q_sitemap_urls"] {
            let n = count(&conn, &format!("SELECT COUNT(*) FROM {view}"));
            assert!(n > 0, "{view}");
            assert_eq!(out[view], json!(n), "{view}");
        }
    }
}

fn smoke_reader(python: &str, file: &Path) -> Run {
    Run::from_output(
        Command::new(python)
            .arg("-I")
            .arg(repo().join("scripts").join("ci").join("read_api_smoke.py"))
            .arg(file)
            .arg("--json")
            .output()
            .expect("Python startbar"),
    )
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_example_reader_reads_both_views_and_survives_an_older_file() {
    let Some(python) = python() else { return };
    for c in [
        crawl_robots().await,
        crawl_sitemaps().await,
        crawl_custom().await,
    ] {
        let run = smoke_reader(&python, &c.file);
        assert_eq!(run.code, 0, "{}", run.dump());
        let out: Value = serde_json::from_str(&run.stdout).unwrap();
        for view in ["q_robots_files", "q_sitemaps"] {
            assert_eq!(
                out["rows"][view],
                json!(count(&c.conn(), &format!("SELECT COUNT(*) FROM {view}"))),
                "{view}"
            );
        }
    }
    // Eine nicht migrierte Datei der vorigen Version hat die Sichten nicht; der Leser stürzt nicht ab.
    let dir = tempfile::tempdir().unwrap();
    let old = copy_to(&archive(9), dir.path(), "v9.ospider");
    // Die Archivdatei ist künstlich erzeugt und kennt `config_sha256` nicht (OUT-233); echte Dateien führen ihn.
    let conn = Connection::open(&old).unwrap();
    let config = rows(&conn, &["osconfig"], "q_config", "")[0]["osconfig"]
        .clone()
        .unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES ('config_sha256', ?1)",
        [os_store::meta::sha256_hex(&config)],
    )
    .unwrap();
    drop(conn);
    let run = smoke_reader(&python, &old);
    assert_eq!(run.code, 0, "{}", run.dump());
}

// ---------------------------------------------------------------------------------------------------------------
// Geheimnisse, KI-Abfrage, sql_query

// spec: OUT-277
// spec: OUT-234
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_and_cookies_of_the_crawl_never_appear_in_any_view() {
    const USER: &str = "acc-s2b-nutzer";
    const PASSWORD: &str = "acc-s2b-passwort-90ad";
    for start in ["http://robots.test/", "http://site.test/"] {
        let secrets = Arc::new(os_fetch::MemorySecretStore::new());
        secrets.set("acc-s2b/basic", PASSWORD);
        let mut deps = os_engine::testing::test_deps();
        deps.secrets = secrets;
        let mut cfg = os_model::CrawlConfig::default();
        cfg.sitemaps.crawl_linked = true;
        cfg.robots.retries = 0;
        cfg.auth.basic.push(os_model::BasicAuth {
            prefix: start.to_string(),
            username: USER.to_string(),
            secret_ref: "acc-s2b/basic".to_string(),
        });
        let fx = os_engine::testing::crawl_dir_with(&fixture_dir(), start, cfg, deps).await;
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{USER}:{PASSWORD}"));
        // Voraussetzung: Die Anmeldung wurde wirklich gesendet.
        assert!(
            fx.site.requests().iter().any(|r| r
                .headers
                .iter()
                .any(|(n, v)| n.eq_ignore_ascii_case("authorization") && v.contains(&token))),
            "{start}: kein Abruf mit Basic-Anmeldung"
        );
        let conn = open_ro(&fx.dir.path().join("crawl.ospider"));
        assert!(count(&conn, "SELECT COUNT(*) FROM q_robots_files") > 0);
        if start == "http://site.test/" {
            assert!(count(&conn, "SELECT COUNT(*) FROM q_sitemaps") > 0);
        }
        for needle in [PASSWORD, token.as_str(), COOKIE_SECRET] {
            assert_eq!(text_hits(&conn, needle), Vec::<String>::new(), "{start}");
        }
    }
}

// spec: OUT-277
#[test]
fn the_ai_query_does_not_offer_the_robots_view() {
    let offered = os_store::read_api::AI_QUERY_VIEWS;
    assert!(offered.contains(&"q_urls"));
    assert!(!offered.contains(&"q_robots_files"));
    assert!(!offered.contains(&"q_page_html"));
}

// spec: OUT-277
// spec: AGENT-014
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mcp_tool_sql_query_sees_both_views() {
    let c = crawl_sitemaps().await;
    let id = manifest(&c.conn())["crawl_id"].clone().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_openspider"))
        .arg("mcp")
        .arg("--crawl-dir")
        .arg(c.env.crawls_dir())
        .env("OPENSPIDER_HOME", c.env.home.path())
        .env("OPENSPIDER_SECRET_STORE", "memory")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("openspider mcp startbar");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let query = |n: u64, sql: &str| {
        json!({"jsonrpc": "2.0", "id": n, "method": "tools/call",
               "params": {"name": "sql_query", "arguments": {"crawl_id": id, "sql": sql}}})
    };
    let messages = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params":
               {"protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "abnahme-s2b", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        query(
            2,
            "SELECT body FROM q_robots_files WHERE origin = 'http://site.test'",
        ),
        query(
            3,
            "SELECT final_url FROM q_sitemaps WHERE final_url <> sitemap_url",
        ),
    ];
    let answers = tokio::task::spawn_blocking(move || {
        let mut lines = BufReader::new(stdout).lines();
        let mut answers = BTreeMap::new();
        for message in messages {
            writeln!(stdin, "{message}").unwrap();
            stdin.flush().unwrap();
            let Some(wanted) = message["id"].as_u64() else {
                continue;
            };
            loop {
                let line = lines.next().expect("Antwort des MCP-Servers").unwrap();
                let v: Value = serde_json::from_str(&line).unwrap();
                if v["id"].as_u64() == Some(wanted) {
                    answers.insert(wanted, v);
                    break;
                }
            }
        }
        answers
    })
    .await
    .unwrap();
    let _ = child.wait();
    for (n, text) in [
        (2, "Disallow: /gesperrt/"),
        (3, "http://andere.test/ziel.xml?v=1"),
    ] {
        let answer = &answers[&n];
        assert_ne!(answer["result"]["isError"], json!(true), "{answer}");
        assert!(answer.to_string().contains(text), "{answer}");
    }
}
