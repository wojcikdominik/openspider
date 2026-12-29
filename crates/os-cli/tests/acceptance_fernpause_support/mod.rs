//! Hilfen der unabhängigen Abnahmetests zu OUT-286 (Fernpause). Die Gegenseite des Steuerkanals ist hier bewusst von Hand
//! nach der Spec nachgebaut (Steuerdatei `<crawl-id>.control`, JSON, atomar umbenannt) und nutzt die Funktionen des Produkts nicht.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use os_model::{Clock, SystemClock, Timestamp};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{fixtures_root, SiteOptions, TestSite};

/// Wartepunkt („wartet bis zu n, sonst Abbruch“), kein gemessenes Budget.
pub const WAIT: Duration = Duration::from_secs(90);

pub async fn start_site(spec: &str) -> TestSite {
    TestSite::start_spec(
        spec,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn html_paths(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            html_paths(root, &path, out);
        } else if path.extension().is_some_and(|e| e == "html") {
            let relative: Vec<String> = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let url = format!("/{}", relative.join("/"));
            if let Some(folder) = url.strip_suffix("index.html") {
                out.push(folder.to_owned());
            }
            out.push(url);
        }
    }
}

/// `out-basic-site`, je HTML-Seite um `delay_ms` verlangsamt (Testfixture von OUT-286).
pub async fn slow_basic_site(delay_ms: u64) -> (TestSite, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    copy_tree(&fixtures_root().join("out-basic-site"), dir.path());
    let mut pages = Vec::new();
    html_paths(dir.path(), dir.path(), &mut pages);
    pages.sort();
    let scenario = dir.path().join("scenario.toml");
    let mut text = std::fs::read_to_string(&scenario).unwrap();
    for page in pages {
        text.push_str(&format!(
            "\n[[route]]\npath = \"{page}\"\ndelay_ms = {delay_ms}\n"
        ));
    }
    std::fs::write(&scenario, text).unwrap();
    let site = TestSite::start_dir_with(
        dir.path(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar");
    (site, dir)
}

/// Abgerufene Seiten (ohne robots.txt und Sitemaps), in der Reihenfolge des Request-Logs.
pub fn page_requests(site: &TestSite) -> Vec<String> {
    site.requests()
        .into_iter()
        .filter(|r| r.method == "GET")
        .map(|r| r.path_and_query)
        .filter(|p| p != "/robots.txt" && !p.starts_with("/__testsite") && !p.contains("sitemap"))
        .collect()
}

/// Kein Abruf doppelt, auch nicht die robots.txt: Beim Fortsetzen gilt die gespeicherte Datei bekannter Hosts (CRAWL-126,
/// OS-Festlegung vom 07.11.2026). Setzt voraus, dass sie vor der Pause gespeichert war ([`robots_stored`]).
pub fn assert_nothing_twice(site: &TestSite) {
    let mut fetched = BTreeMap::<String, usize>::new();
    for r in site.requests().into_iter().filter(|r| r.method == "GET") {
        *fetched.entry(r.path_and_query).or_default() += 1;
    }
    fetched.retain(|path, count| *count > 1 && !path.starts_with("/__testsite"));
    assert!(fetched.is_empty(), "mehrfach abgerufen: {fetched:?}");
}

/// Die robots.txt des Hosts steht in der Crawl-Datei.
pub fn robots_stored(crawl: &Path, site: &TestSite) -> bool {
    let origin = site.url("/").trim_end_matches('/').to_owned();
    CrawlFile::open(crawl, OpenMode::ReadOnly).is_ok_and(|file| {
        file.conn()
            .query_row(
                "SELECT COUNT(*) FROM q_robots_files WHERE origin = ?1",
                [origin],
                |r| r.get::<_, i64>(0),
            )
            .is_ok_and(|n| n > 0)
    })
}

pub fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "Zeitüberschreitung: {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Alle Einträge der Crawl-Metadaten; `None`, solange die Datei noch entsteht.
pub fn try_meta(path: &Path) -> Option<BTreeMap<String, String>> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).ok()?;
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM crawl_meta")
        .ok()?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            ))
        })
        .ok()?;
    rows.collect::<Result<_, _>>().ok()
}

pub fn meta(path: &Path) -> BTreeMap<String, String> {
    let start = Instant::now();
    loop {
        if let Some(m) = try_meta(path) {
            return m;
        }
        assert!(
            start.elapsed() < WAIT,
            "Crawl-Datei nicht lesbar: {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}

pub fn value(path: &Path, key: &str) -> String {
    meta(path).remove(key).unwrap_or_default()
}

/// Gecrawlte interne URLs als (Pfad, Statuscode, Tiefe).
pub type UrlSet = BTreeSet<(String, i64, i64)>;

pub fn crawled_set(path: &Path) -> UrlSet {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT address, status_code, crawl_depth FROM q_urls WHERE crawled = 1 AND is_internal = 1")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?.unwrap_or(-1),
                r.get::<_, Option<i64>>(2)?.unwrap_or(-1),
            ))
        })
        .unwrap();
    rows.map(Result::unwrap)
        .map(|(a, s, d)| (path_of(&a), s, d))
        .filter(|(p, _, _)| p != "/robots.txt")
        .collect()
}

pub fn path_of(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, r)| r);
    rest.find('/')
        .map_or_else(|| "/".to_owned(), |i| rest[i..].to_owned())
}

pub fn id_of(crawl: &Path) -> String {
    crawl.file_stem().unwrap().to_string_lossy().into_owned()
}

/// Spec: `<crawl-id>.control` im Ordner der Crawl-Datei.
pub fn control_path(crawl: &Path) -> PathBuf {
    crawl.with_file_name(format!("{}.control", id_of(crawl)))
}

/// Legt `body` atomar als Steuerdatei ab (temporäre Datei, dann Umbenennen).
pub fn place(crawl: &Path, body: &[u8]) {
    static N: AtomicU64 = AtomicU64::new(0);
    let temporary = crawl.with_file_name(format!(
        "abnahme-{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::write(&temporary, body).unwrap();
    let target = control_path(crawl);
    let start = Instant::now();
    // Unter Windows scheitert das Ersetzen, solange der Besitzer die Datei gerade liest.
    while let Err(e) = std::fs::rename(&temporary, &target) {
        assert!(start.elapsed() < WAIT, "Umbenennen: {e}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn order(request: &str, id: &str, valid_until: Timestamp) -> Vec<u8> {
    serde_json::json!({
        "request": request,
        "request_id": id,
        "valid_until": valid_until.to_db(),
    })
    .to_string()
    .into_bytes()
}

/// Stellt eine gültige Anforderung („Zeitpunkt + 10 s“ nach `clock`) und liefert ihre Kennung.
pub fn ask_at(crawl: &Path, request: &str, clock: &dyn Clock) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let id = format!("abnahme-{request}-{}", N.fetch_add(1, Ordering::SeqCst));
    place(
        crawl,
        &order(request, &id, clock.now().plus(Duration::from_secs(10))),
    );
    id
}

pub fn ask(crawl: &Path, request: &str) -> String {
    ask_at(crawl, request, &SystemClock)
}

/// Wartet, bis die Anforderung quittiert, die Steuerdatei gelöscht und der Zustand gespeichert ist.
pub fn await_ack(crawl: &Path, id: &str, state: &str) {
    wait_until(&format!("Quittung {id} und Zustand {state}"), || {
        try_meta(crawl).is_some_and(|m| {
            m.get("control_ack").map(String::as_str) == Some(id)
                && m.get("state").map(String::as_str) == Some(state)
        }) && !control_path(crawl).exists()
    });
}

pub fn pause(crawl: &Path) {
    let id = ask(crawl, "pause");
    await_ack(crawl, &id, "Paused");
}

/// Fordert das Fortsetzen an; der Crawl kann danach sofort enden, geprüft wird daher nur die Quittung.
pub fn resume_at(crawl: &Path, clock: &dyn Clock) {
    let id = ask_at(crawl, "resume", clock);
    wait_until("Quittung des Fortsetzens", || {
        try_meta(crawl)
            .is_some_and(|m| m.get("control_ack").map(String::as_str) == Some(id.as_str()))
    });
}

pub fn resume(crawl: &Path) {
    resume_at(crawl, &SystemClock);
}

/// Der Heartbeat läuft weiter: zwei neue Werte.
pub fn await_two_heartbeats(crawl: &Path) {
    for _ in 0..2 {
        let before = value(crawl, "heartbeat_at");
        wait_until("neuer Heartbeat", || {
            try_meta(crawl).is_some_and(|m| {
                m.get("heartbeat_at")
                    .is_some_and(|h| !h.is_empty() && *h != before)
            })
        });
    }
}

/// Nach dem Ende des Besitzers: gewöhnlicher Zustand ohne Besitzer und ohne Steuerdatei.
pub fn assert_released(crawl: &Path, state: &str) {
    let m = meta(crawl);
    assert_eq!(m["state"], state, "{m:?}");
    assert_eq!(
        m.get("owner_pid").map(String::as_str).unwrap_or_default(),
        "",
        "{m:?}"
    );
    assert_ne!(
        m.get("control").map(String::as_str),
        Some("1"),
        "ein beendeter Besitzer nimmt nichts mehr an: {m:?}"
    );
    assert!(!control_path(crawl).exists(), "Steuerdatei liegt noch da");
}
