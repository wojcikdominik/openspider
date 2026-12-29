//! Unabhängige Abnahme „Fehler erneut prüfen“ (Testagent; Grundlage allein die Spec: 01 CRAWL-131 und 05 UI-114, je Nachtrag
//! 27.12.2026, dazu CRAWL-141 für die Veraltung). Klärungen des Orchestrators: Der Link einer Fehlerseite auf sich selbst zählt
//! nicht als „verlinkt“; mit „keine“ verlinkenden Seiten gilt der Stand der Links in der Datei nach
//! der Prüfung (Nr. 4).
//!
//! Fixture: ein kleiner Webserver dieser Datei auf Loopback. Seiten lassen sich zwischen Crawl und Prüfung ändern, jede
//! Anfrage wird gezählt, und Antworten lassen sich ab der n-ten Anfrage anhalten. `localhost` ist für einen Crawl von
//! `127.0.0.1` ein externer Host. Kein Test verbindet nach außen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_app::dto::{OpHandle, OpState, OpStatus};
use os_app::App;
use os_model::{CrawlConfig, CrawlState};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

// ---------------------------------------------------------------------------------------------- Test-Website

#[derive(Clone)]
enum Page {
    /// Status und HTML.
    Html(u16, String),
    /// Weiterleitung (301).
    Redirect(String),
    /// Verbindung ohne Antwort schließen.
    Drop,
    /// Nie antworten (Zeitüberschreitung).
    Hang,
}

#[derive(Default)]
struct State {
    pages: BTreeMap<String, Page>,
    /// (Host ohne Port, Pfad) je Anfrage, ohne `/robots.txt`.
    log: Vec<(String, String)>,
    /// So viele Anfragen werden noch beantwortet, die folgenden warten; `None` = keine Grenze.
    left: Option<usize>,
    /// Anfragen, die gerade warten.
    held: usize,
}

struct Site {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    gate: watch::Sender<bool>,
}

fn page(title: &str, links: &[&str]) -> Page {
    error(200, title, links)
}

fn error(status: u16, title: &str, links: &[&str]) -> Page {
    let links: String = links
        .iter()
        .map(|l| format!("<p><a href=\"{l}\">Link</a></p>"))
        .collect();
    Page::Html(
        status,
        format!("<!doctype html><html><head><title>{title}</title></head><body><h1>{title}</h1>{links}</body></html>"),
    )
}

impl Site {
    async fn start(pages: Vec<(&str, Page)>) -> Site {
        let v4 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = v4.local_addr().unwrap();
        // `localhost` kann zuerst auf ::1 auflösen; ohne IPv6 genügt IPv4.
        let v6 = TcpListener::bind(("::1", addr.port())).await.ok();
        let state = Arc::new(Mutex::new(State {
            pages: pages.into_iter().map(|(p, b)| (p.to_owned(), b)).collect(),
            ..State::default()
        }));
        let (gate, open) = watch::channel(true);
        for listener in [Some(v4), v6].into_iter().flatten() {
            let (state, open) = (state.clone(), open.clone());
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(answer(stream, state.clone(), open.clone()));
                }
            });
        }
        Site { addr, state, gate }
    }
    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    fn set(&self, path: &str, page: Page) {
        self.state.lock().unwrap().pages.insert(path.into(), page);
    }
    /// Beantwortet noch `n` Anfragen und hält die folgenden an.
    fn hold_after(&self, n: usize) {
        self.gate.send_replace(false);
        self.state.lock().unwrap().left = Some(n);
    }
    fn release(&self) {
        self.state.lock().unwrap().left = None;
        self.gate.send_replace(true);
    }
    async fn until_held(&self) {
        wait_until("eine Anfrage wartet", || {
            self.state.lock().unwrap().held > 0
        })
        .await;
    }
    fn clear_log(&self) {
        self.state.lock().unwrap().log.clear();
    }
    /// Angefragte Pfade mit Zahl der Anfragen; externe tragen den Host davor.
    fn requested(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for (host, path) in &self.state.lock().unwrap().log {
            let name = if host == "127.0.0.1" {
                path.clone()
            } else {
                format!("{host}{path}")
            };
            *out.entry(name).or_default() += 1;
        }
        out
    }
    fn paths(&self) -> BTreeSet<String> {
        self.requested().into_keys().collect()
    }
}

async fn answer(mut stream: TcpStream, state: Arc<Mutex<State>>, mut open: watch::Receiver<bool>) {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut first = head.lines().next().unwrap_or_default().split(' ');
    let method = first.next().unwrap_or_default().to_owned();
    let path = first.next().unwrap_or("/").to_owned();
    let host = head
        .lines()
        .find_map(|l| {
            let (name, value) = l.split_once(':')?;
            name.eq_ignore_ascii_case("host").then(|| {
                let v = value.trim();
                v.rsplit_once(':').map_or(v, |(h, _)| h).to_owned()
            })
        })
        .unwrap_or_default();
    let (status, extra, body, kind) = if path == "/robots.txt" {
        let text = "User-agent: *\nDisallow: /gesperrt\n".to_owned();
        (200, String::new(), text, "text/plain")
    } else {
        let wait = {
            let mut s = state.lock().unwrap();
            s.log.push((host, path.clone()));
            match s.left {
                Some(0) => {
                    s.held += 1;
                    true
                }
                Some(n) => {
                    s.left = Some(n - 1);
                    false
                }
                None => false,
            }
        };
        if wait {
            let _ = open.wait_for(|o| *o).await;
            state.lock().unwrap().held -= 1;
        }
        let found = state.lock().unwrap().pages.get(&path).cloned();
        match found {
            Some(Page::Html(status, body)) => {
                (status, String::new(), body, "text/html; charset=utf-8")
            }
            Some(Page::Redirect(to)) => {
                let extra = format!("Location: {to}\r\n");
                (301, extra, String::new(), "text/html")
            }
            Some(Page::Drop) => return,
            Some(Page::Hang) => {
                tokio::time::sleep(Duration::from_secs(60)).await;
                return;
            }
            None => (404, String::new(), "weg".into(), "text/html"),
        }
    };
    let mut out = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
        body.len()
    );
    if method != "HEAD" {
        out.push_str(&body);
    }
    let _ = stream.write_all(out.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("nicht eingetreten: {what}"));
}

// ---------------------------------------------------------------------------------------------- App

struct Rig {
    app: App,
    site: Site,
    _dir: tempfile::TempDir,
}

fn config() -> CrawlConfig {
    let mut c = cfg();
    // Jede Anfrage zählt: keine stillen Wiederholungen.
    c.http.retries_network = 0;
    c
}

async fn start(site: Site, config: CrawlConfig) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    config.save_default(&app.config().paths.settings).unwrap();
    call(
        &app,
        "crawl.start",
        serde_json::to_value(request(site.url("/"))).unwrap(),
    )
    .await;
    Rig {
        app,
        site,
        _dir: dir,
    }
}

/// Fertiger Crawl der Seiten; das Protokoll der Website ist danach leer.
async fn crawled_with(pages: Vec<(&str, Page)>, config: CrawlConfig) -> Rig {
    let rig = start(Site::start(pages).await, config).await;
    completed(&rig.app).await;
    rig.site.clear_log();
    rig
}
async fn crawled(pages: Vec<(&str, Page)>) -> Rig {
    crawled_with(pages, config()).await
}

#[derive(Clone, Copy)]
struct Groups(bool, bool, bool);
const EVERY: Groups = Groups(true, true, true);

impl Rig {
    fn args(&self, groups: Groups, linking: &str) -> Value {
        json!({
            "crawlId": key(&self.app).0, "clientErrors": groups.0, "serverErrors": groups.1,
            "noResponse": groups.2, "linkingPages": linking,
        })
    }
    async fn preview(&self, groups: Groups, linking: &str) -> Value {
        call(
            &self.app,
            "crawl.errorRecheckPreview",
            self.args(groups, linking),
        )
        .await
    }
    async fn begin(&self, groups: Groups, linking: &str) -> String {
        let v = call(&self.app, "crawl.errorRecheck", self.args(groups, linking)).await;
        serde_json::from_value::<OpHandle>(v).unwrap().op_id
    }
    async fn end(&self, op: &str) -> OpStatus {
        tokio::time::timeout(Duration::from_secs(60), self.app.ops().wait(op))
            .await
            .expect("die Prüfung endet")
            .expect("Ergebnis des Vorgangs")
    }
    async fn recheck_groups(&self, groups: Groups, linking: &str) -> Value {
        let op = self.begin(groups, linking).await;
        let status = self.end(&op).await;
        assert_eq!(status.state, OpState::Done, "{:?}", status.error);
        status.result.unwrap()
    }
    async fn recheck(&self, linking: &str) -> Value {
        self.recheck_groups(EVERY, linking).await
    }
    async fn sql<T: Send + 'static>(
        &self,
        read: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> T {
        self.app
            .read_pool()
            .run(key(&self.app), move |f, _| Ok(read(f.conn())?))
            .await
            .unwrap()
    }
    /// Statuscode je URL (Pfad; externe mit Host).
    async fn statuses(&self) -> BTreeMap<String, i64> {
        let base = self.site.url("");
        self.sql(move |c| {
            c.prepare("SELECT url, COALESCE(status_code, 0) FROM urls")?
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?
                .map(|row| row.map(|(u, s)| (u.strip_prefix(&base).unwrap_or(&u).to_owned(), s)))
                .collect()
        })
        .await
    }
    /// Alles Gespeicherte je URL: Spalten der Seite (ohne die laufende Änderungsnummer) und ihre ausgehenden Links.
    async fn rows(&self) -> BTreeMap<String, Vec<String>> {
        let base = self.site.url("");
        self.sql(move |c| {
            let mut out = BTreeMap::new();
            let mut stmt = c.prepare("SELECT * FROM urls")?;
            let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
            let rows: Vec<(i64, String, Vec<String>)> = stmt
                .query_map([], |r| {
                    let mut cells = Vec::new();
                    for (i, name) in names.iter().enumerate() {
                        if name != "change_seq" {
                            cells.push(format!("{name}={:?}", r.get::<_, rusqlite::types::Value>(i)?));
                        }
                    }
                    Ok((r.get("id")?, r.get("url")?, cells))
                })?
                .collect::<Result<_, _>>()?;
            let mut links = c.prepare(
                "SELECT COALESCE(target_id, -1), target_raw, link_type, position, COALESCE(anchor, '') \
                 FROM links WHERE source_id = ?1 ORDER BY position, link_type",
            )?;
            for (id, url, mut cells) in rows {
                for link in links.query_map([id], |r| {
                    Ok(format!(
                        "link {} {} {} {} {}",
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?
                    ))
                })? {
                    cells.push(link?);
                }
                out.insert(url.strip_prefix(&base).unwrap_or(&url).to_owned(), cells);
            }
            Ok(out)
        })
        .await
    }
    /// `path` steht wartend in der Datei und wurde nicht angefragt; erst „Fortsetzen“ ruft es ab (Status `status`).
    async fn waits_until_resume(&self, path: &str, status: i64) {
        assert!(
            !self.site.paths().contains(path),
            "{path} noch nicht abgerufen"
        );
        let url = self.site.url(path);
        let (state, code, queued): (String, Option<i64>, i64) = self
            .sql(move |c| {
                c.query_row(
                    "SELECT state, status_code, (SELECT COUNT(*) FROM queue WHERE url_id = urls.id) FROM urls WHERE url = ?1",
                    [url],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
            })
            .await;
        assert_eq!(
            (state.as_str(), code, queued),
            ("queued", None, 1),
            "{path} wartet"
        );
        call(&self.app, "crawl.resume", json!(null)).await;
        wait_until("die wartende URL wird abgerufen", || {
            self.site.paths().contains(path)
        })
        .await;
        completed(&self.app).await;
        assert_eq!(self.statuses().await[path], status, "{path}");
        assert_eq!(self.site.requested()[path], 1, "{path} einmal abgerufen");
    }
    /// Pfade aller Seiten, deren Pfad mit `prefix` beginnt, in der Reihenfolge der Speicherung.
    async fn stored_order(&self, prefix: &str) -> Vec<String> {
        let (base, like) = (self.site.url(""), format!("{}%", self.site.url(prefix)));
        self.sql(move |c| {
            c.prepare("SELECT url FROM urls WHERE url LIKE ?1 ORDER BY id")?
                .query_map([like], |r| r.get::<_, String>(0))?
                .map(|u| u.map(|u| u.strip_prefix(&base).unwrap_or(&u).to_owned()))
                .collect()
        })
        .await
    }
}

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}
/// Die drei Ergebnisse als (behoben, nicht mehr verlinkt, weiterhin Fehler); sie ergeben zusammen die geprüften Seiten.
fn outcome(r: &Value) -> (u64, u64, u64) {
    let n = |k: &str| r[k].as_u64().unwrap_or_else(|| panic!("{k} fehlt: {r}"));
    let out = (n("fixed"), n("unlinked"), n("failing"));
    assert_eq!(
        out.0 + out.1 + out.2,
        n("checked"),
        "genau ein Ergebnis je Seite: {r}"
    );
    out
}

/// `/` verlinkt je eine Seite mit 404, 500, ohne Antwort, extern 404 und eine durch robots.txt gesperrte.
async fn mixed() -> Rig {
    let site = Site::start(vec![
        ("/gut", page("Gut", &[])),
        ("/r", Page::Redirect("/gut".into())),
        ("/500", error(500, "Kaputt", &[])),
        ("/stumm", Page::Drop),
        ("/gesperrt", page("Gesperrt", &[])),
    ])
    .await;
    let external = format!("http://localhost:{}/extern", site.addr.port());
    site.set(
        "/",
        page(
            "Start",
            &[
                "/gut",
                "/r",
                "/404",
                "/500",
                "/stumm",
                &external,
                "/gesperrt",
            ],
        ),
    );
    let rig = start(site, config()).await;
    completed(&rig.app).await;
    assert!(
        rig.site.paths().contains("localhost/extern"),
        "externe Seite wurde geprüft"
    );
    assert!(!rig.site.paths().contains("/gesperrt"));
    rig.site.clear_log();
    rig
}

// ---------------------------------------------------------------------------------------------- Welche Seiten zählen

// spec: CRAWL-131
// spec: UI-114
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exactly_the_four_error_pages_are_checked_and_the_blocked_one_is_not_requested() {
    let rig = mixed().await;
    let p = rig.preview(EVERY, "none").await;
    assert_eq!(
        (
            &p["clientErrors"],
            &p["serverErrors"],
            &p["noResponse"],
            &p["urls"]
        ),
        (&json!(2), &json!(1), &json!(1), &json!(4)),
        "{p}"
    );
    // Mit verlinkenden Seiten kommt die Startseite dazu, einmal.
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 5);
    assert!(
        rig.site.requested().is_empty(),
        "die Vorschau ruft nichts ab"
    );

    let r = rig.recheck("none").await;
    assert_eq!(
        rig.site.paths(),
        set(&["/404", "/500", "/stumm", "localhost/extern"])
    );
    assert_eq!(r["checked"], 4);
    assert_eq!(outcome(&r), (0, 0, 4));
    assert_eq!(
        (&r["cancelled"], &r["unchecked"]),
        (&json!(false), &json!(0))
    );
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_external_error_page_can_be_fixed_too() {
    let rig = mixed().await;
    rig.site.set("/extern", page("Extern", &[]));
    let r = rig.recheck("ten").await;
    assert_eq!(outcome(&r), (1, 0, 3), "{r}");
    assert_eq!(
        rig.site.paths(),
        set(&["/", "/404", "/500", "/stumm", "localhost/extern"]),
        "gesperrte und fehlerfreie Seiten bleiben unberührt"
    );
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_timeout_is_an_error_page_but_excluded_and_too_deep_urls_are_not() {
    let mut c = config();
    c.advanced.response_timeout_s = 1;
    c.limits.max_depth = Some(1);
    c.scope.exclude = vec![".*/ausgenommen.*".into()];
    let rig = crawled_with(
        vec![
            ("/", page("Start", &["/haengt", "/a", "/ausgenommen"])),
            ("/haengt", Page::Hang),
            ("/a", page("A", &["/tief"])),
        ],
        c,
    )
    .await;
    let p = rig.preview(EVERY, "none").await;
    assert_eq!(
        (
            &p["clientErrors"],
            &p["serverErrors"],
            &p["noResponse"],
            &p["urls"]
        ),
        (&json!(0), &json!(0), &json!(1), &json!(1)),
        "{p}"
    );
    rig.site.set("/haengt", page("Wieder da", &[]));
    assert_eq!(outcome(&rig.recheck("none").await), (1, 0, 0));
    assert_eq!(rig.site.paths(), set(&["/haengt"]));
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_target_refused_by_the_target_protection_is_no_error_page() {
    let rig = crawled(vec![
        ("/", page("Start", &["/stumm", "/privat"])),
        ("/stumm", Page::Drop),
        ("/privat", Page::Drop),
    ])
    .await;
    // Der Zielschutz lässt sich in der App nicht einschalten; die Zeile bekommt den Grund, den er speichert.
    let path = rig.app.sessions().current(&window()).unwrap().path.clone();
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.busy_timeout(Duration::from_secs(10)).unwrap();
    let changed = conn
        .execute(
            "UPDATE urls SET no_response_reason = 'blocked_private_target', status = 'Blocked (private target)' WHERE url = ?1",
            [rig.site.url("/privat")],
        )
        .unwrap();
    assert_eq!(changed, 1);
    drop(conn);
    let p = rig.preview(EVERY, "none").await;
    assert_eq!(
        (&p["noResponse"], &p["urls"]),
        (&json!(1), &json!(1)),
        "{p}"
    );
    assert_eq!(rig.recheck("none").await["checked"], 1);
    assert_eq!(rig.site.paths(), set(&["/stumm"]));
}

// spec: UI-114
// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_4xx_only_the_other_groups_and_their_linking_pages_are_requested() {
    let rig = crawled(vec![
        ("/", page("Start", &["/a", "/b", "/c"])),
        ("/a", page("A", &["/404"])),
        ("/b", page("B", &["/500"])),
        ("/c", page("C", &["/stumm"])),
        ("/500", error(500, "Kaputt", &[])),
        ("/stumm", Page::Drop),
    ])
    .await;
    let without = Groups(false, true, true);
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 6);
    let p = rig.preview(without, "ten").await;
    assert_eq!(p["urls"], 4);
    assert_eq!(
        p["clientErrors"], 1,
        "die Anzahl der Gruppe bleibt sichtbar: {p}"
    );
    let r = rig.recheck_groups(without, "ten").await;
    assert_eq!(r["checked"], 2);
    assert_eq!(rig.site.paths(), set(&["/500", "/b", "/stumm", "/c"]));
}

// spec: UI-114
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_without_error_pages_has_nothing_to_request() {
    let rig = crawled(vec![
        ("/", page("Start", &["/a", "/gesperrt"])),
        ("/a", page("A", &[])),
    ])
    .await;
    let p = rig.preview(EVERY, "all").await;
    for k in ["clientErrors", "serverErrors", "noResponse", "urls"] {
        assert_eq!(p[k], 0, "{k}: {p}");
    }
}

// ---------------------------------------------------------------------------------------------- Drei Ergebnisse

fn link_removed() -> Vec<(&'static str, Page)> {
    vec![("/", page("Start", &["/a"])), ("/a", page("A", &["/weg"]))]
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_link_counts_as_no_longer_linked_only_when_linking_pages_are_checked() {
    let rig = crawled(link_removed()).await;
    rig.site.set("/a", page("A", &[]));
    let r = rig.recheck("none").await;
    assert_eq!(outcome(&r), (0, 0, 1), "mit „keine“: weiterhin Fehler");
    assert_eq!(rig.site.paths(), set(&["/weg"]));

    rig.site.clear_log();
    let r = rig.recheck("ten").await;
    assert_eq!(
        outcome(&r),
        (0, 1, 0),
        "mit verlinkenden Seiten: nicht mehr verlinkt"
    );
    assert_eq!(rig.site.paths(), set(&["/weg", "/a"]));
    assert_eq!(
        rig.statuses().await["/weg"],
        404,
        "die alte Adresse bleibt ein 404"
    );

    // Vorher verlinkte sie schon niemand mehr: weiterhin Fehler.
    let r = rig.recheck("ten").await;
    assert_eq!(
        outcome(&r),
        (0, 0, 1),
        "ohne Link vor der Prüfung: weiterhin Fehler"
    );
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fixed_means_2xx_or_3xx_and_everything_else_still_fails() {
    let rig = crawled(vec![
        (
            "/",
            page(
                "Start",
                &[
                    "/wechsel",
                    "/umgezogen",
                    "/schlimmer",
                    "/stumm",
                    "/bleibt",
                    "/a",
                ],
            ),
        ),
        ("/wechsel", error(404, "Weg", &[])),
        ("/umgezogen", error(410, "Weg", &[])),
        ("/schlimmer", error(503, "Weg", &[])),
        ("/stumm", Page::Drop),
        ("/bleibt", error(404, "Weg", &[])),
        ("/a", page("A", &["/link-weg"])),
        ("/link-weg", error(404, "Weg", &[])),
    ])
    .await;
    rig.site.set("/wechsel", page("Wieder da", &[]));
    rig.site.set("/umgezogen", Page::Redirect("/a".into()));
    // Ein anderer Fehler als vorher bleibt ein Fehler.
    rig.site.set("/schlimmer", error(404, "Weg", &[]));
    rig.site.set("/stumm", error(500, "Kaputt", &[]));
    rig.site.set("/a", page("A", &[]));
    let r = rig.recheck("ten").await;
    assert_eq!(r["checked"], 6);
    assert_eq!(outcome(&r), (2, 1, 3), "{r}");
    assert_eq!(r["incompleteLinks"], 0);
    let now = rig.statuses().await;
    for (path, status) in [
        ("/wechsel", 200),
        ("/umgezogen", 301),
        ("/schlimmer", 404),
        ("/stumm", 500),
        ("/bleibt", 404),
        ("/link-weg", 404),
    ] {
        assert_eq!(now[path], status, "{path}");
    }
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fixed_page_without_links_is_fixed_not_unlinked() {
    let rig = crawled(link_removed()).await;
    rig.site.set("/a", page("A", &[]));
    rig.site.set("/weg", page("Wieder da", &[]));
    assert_eq!(outcome(&rig.recheck("ten").await), (1, 0, 0));
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_self_link_of_an_error_page_does_not_count_as_a_link() {
    // `/weg` verlinkt sich selbst (etwa über das Menü der Fehlerseite) und wird von A verlinkt.
    let rig = crawled(vec![
        ("/", page("Start", &["/a"])),
        ("/a", page("A", &["/weg"])),
        ("/weg", error(404, "Weg", &["/weg"])),
    ])
    .await;
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 2);
    rig.site.set("/a", page("A", &[]));
    let r = rig.recheck("ten").await;
    assert_eq!(
        outcome(&r),
        (0, 1, 0),
        "nur noch der Selbstlink: nicht mehr verlinkt: {r}"
    );
    assert_eq!(r["incompleteLinks"], 0);

    // Die Startseite selbst ist ein Fehler und nur von sich verlinkt: vorher verlinkte sie niemand.
    let rig = crawled(vec![("/", error(404, "Weg", &["/"]))]).await;
    rig.site.set("/", error(404, "Weg", &[]));
    let r = rig.recheck("ten").await;
    assert_eq!(
        outcome(&r),
        (0, 0, 1),
        "nie von anderen verlinkt: weiterhin Fehler: {r}"
    );
    assert_eq!(rig.site.requested(), BTreeMap::from([("/".to_owned(), 1)]));
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_page_that_embeds_a_missing_image_is_a_linking_page() {
    let with = |src: &str| {
        Page::Html(
            200,
            format!("<!doctype html><html><head><title>A</title></head><body><img src=\"{src}\" alt=\"x\"></body></html>"),
        )
    };
    let rig = crawled(vec![
        ("/", page("Start", &["/a"])),
        ("/a", with("/bild.png")),
        ("/gut.png", Page::Html(200, "x".into())),
    ])
    .await;
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 2);
    rig.site.set("/a", with("/gut.png"));
    assert_eq!(outcome(&rig.recheck("ten").await), (0, 1, 0));
    assert!(rig.site.paths().is_superset(&set(&["/a", "/bild.png"])));
}

// ---------------------------------------------------------------------------------------------- Höchstzahl

/// `/` verlinkt `/s01` … `/s<n>`, jede verlinkt `/weg`.
fn many(n: usize) -> Vec<(String, Page)> {
    let names: Vec<String> = (1..=n).map(|i| format!("/s{i:02}")).collect();
    let mut pages = vec![(
        "/".to_owned(),
        page(
            "Start",
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        ),
    )];
    pages.extend(names.into_iter().map(|p| (p.clone(), page(&p, &["/weg"]))));
    pages
}
async fn crawled_many(n: usize) -> Rig {
    let pages = many(n);
    crawled(pages.iter().map(|(p, b)| (p.as_str(), b.clone())).collect()).await
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn of_25_linking_pages_ten_are_requested_by_default_and_all_on_demand() {
    let rig = crawled_many(25).await;
    let order = rig.stored_order("/s").await;
    assert_eq!(order.len(), 25);
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 11);
    assert_eq!(rig.preview(EVERY, "fifty").await["urls"], 26);
    assert_eq!(rig.preview(EVERY, "all").await["urls"], 26);

    // Alle Links sind berichtigt; die übrigen 15 Seiten sind aber noch mit Link gespeichert.
    for p in &order {
        rig.site.set(p, page(p, &[]));
    }
    let r = rig.recheck("ten").await;
    let mut expected: BTreeSet<String> = order[..10].iter().cloned().collect();
    expected.insert("/weg".into());
    assert_eq!(
        rig.site.paths(),
        expected,
        "die ersten zehn in der Reihenfolge der Speicherung"
    );
    assert_eq!(
        outcome(&r),
        (0, 0, 1),
        "die Links der übrigen zählen weiter"
    );
    assert_eq!(r["incompleteLinks"], 1);

    rig.site.clear_log();
    let r = rig.recheck("all").await;
    assert_eq!(
        rig.site.paths().len(),
        16,
        "nur noch 15 Seiten verlinken auf /weg"
    );
    assert_eq!(outcome(&r), (0, 1, 0));
    assert_eq!(r["incompleteLinks"], 0);
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn all_requests_every_one_of_25_linking_pages_once() {
    let rig = crawled_many(25).await;
    let r = rig.recheck("all").await;
    let requested = rig.site.requested();
    assert_eq!(requested.len(), 26);
    assert!(requested.values().all(|n| *n == 1), "{requested:?}");
    assert_eq!(outcome(&r), (0, 0, 1));
    assert_eq!(r["incompleteLinks"], 0);
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fifty_is_a_limit_of_fifty_and_none_names_no_incomplete_pages() {
    let rig = crawled_many(55).await;
    let r = rig.recheck("fifty").await;
    assert_eq!(rig.site.paths().len(), 51);
    assert_eq!(r["incompleteLinks"], 1);
    rig.site.clear_log();
    let r = rig.recheck("none").await;
    assert_eq!(rig.site.paths(), set(&["/weg"]));
    assert_eq!(outcome(&r), (0, 0, 1));
    assert_eq!(
        r["incompleteLinks"], 0,
        "bei „keine“ entfällt die Zahl, die Zusammenfassung sagt es mit einem Satz"
    );
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exactly_ten_linking_pages_are_completely_checked() {
    let rig = crawled_many(10).await;
    for p in rig.stored_order("/s").await {
        rig.site.set(&p, page(&p, &[]));
    }
    let r = rig.recheck("ten").await;
    assert_eq!(outcome(&r), (0, 1, 0));
    assert_eq!(r["incompleteLinks"], 0);
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_linking_page_requested_for_another_error_counts_as_checked() {
    // Elf Seiten verlinken /weg; die elfte ist die einzige, die /anders verlinkt, und wird deshalb ohnehin abgerufen.
    let mut pages = many(11);
    for (_, p) in pages.iter_mut().skip(1) {
        *p = page("S", &["/weg"]);
    }
    let rig = crawled(pages.iter().map(|(p, b)| (p.as_str(), b.clone())).collect()).await;
    let last = rig.stored_order("/s").await.pop().unwrap();
    // Der zweite Fehler kommt über „Neu crawlen“ der elften Seite hinzu.
    rig.site.set(&last, page("S", &["/weg", "/anders"]));
    let id: i64 = {
        let url = rig.site.url(&last);
        rig.sql(move |c| c.query_row("SELECT id FROM urls WHERE url = ?1", [url], |r| r.get(0)))
            .await
    };
    let s = operation(
        &rig.app,
        "crawl.recrawl",
        json!({"selection": {"kind": "ids", "ids": [id]}, "crawlId": key(&rig.app).0}),
    )
    .await;
    assert_eq!(s.state, OpState::Done, "{:?}", s.error);
    rig.waits_until_resume("/anders", 404).await;
    for p in rig.stored_order("/s").await {
        rig.site.set(&p, page("S", &[]));
    }
    rig.site.clear_log();
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 13);
    let r = rig.recheck("ten").await;
    assert_eq!(rig.site.paths().len(), 13);
    assert_eq!(outcome(&r), (0, 2, 0), "{r}");
    assert_eq!(
        r["incompleteLinks"], 0,
        "alle elf verlinkenden Seiten sind geprüft"
    );
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_linking_to_three_errors_is_requested_once_also_if_it_is_an_error_itself() {
    let rig = crawled(vec![
        ("/", page("Start", &["/f1", "/f2", "/f3"])),
        // Selbst ein Fehler und verlinkt einen anderen.
        ("/f1", error(404, "F1", &["/f2"])),
    ])
    .await;
    assert_eq!(rig.preview(EVERY, "ten").await["urls"], 4);
    let r = rig.recheck("ten").await;
    assert_eq!(r["checked"], 3);
    let once: BTreeMap<String, usize> = ["/", "/f1", "/f2", "/f3"]
        .into_iter()
        .map(|p| (p.to_owned(), 1))
        .collect();
    assert_eq!(rig.site.requested(), once);
}

// ---------------------------------------------------------------------------------------------- Übrige Crawl-Daten

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pages_that_are_not_requested_keep_their_data() {
    let rig = crawled(vec![
        ("/", page("Start", &["/a", "/b", "/c"])),
        ("/a", page("A", &["/weg", "/b"])),
        ("/b", page("B", &["/c"])),
        ("/c", page("C", &["/"])),
    ])
    .await;
    let before = rig.rows().await;
    // Auch die übrigen Seiten haben sich geändert; das darf der Crawl nicht erfahren.
    rig.site.set("/", page("Neuer Start", &[]));
    rig.site.set("/b", error(500, "Neu", &[]));
    rig.site.set("/c", page("Neues C", &["/neu"]));
    let r = rig.recheck("ten").await;
    assert_eq!(rig.site.paths(), set(&["/a", "/weg"]));
    assert_eq!(outcome(&r), (0, 0, 1));
    let after = rig.rows().await;
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>(),
        "keine URL kommt dazu oder verschwindet"
    );
    for path in ["/", "/b", "/c"] {
        assert_eq!(after[path], before[path], "{path}");
    }
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requested_pages_are_replaced_and_their_new_links_wait_for_resume() {
    let rig = crawled(link_removed()).await;
    rig.site.set("/a", page("A neu", &["/neu"]));
    rig.site.set("/neu", page("Neu", &[]));
    let r = rig.recheck("ten").await;
    assert_eq!(
        outcome(&r),
        (0, 1, 0),
        "die neue Seite ist keine geprüfte Fehlerseite: {r}"
    );
    assert_eq!(
        rig.site.paths(),
        set(&["/a", "/weg"]),
        "genau die URLs, die der Dialog nennt"
    );
    let (title, inlinks): (String, i64) = {
        let (a, weg) = (rig.site.url("/a"), rig.site.url("/weg"));
        rig.sql(move |c| {
            Ok((
                c.query_row("SELECT title_1 FROM urls WHERE url = ?1", [a], |r| r.get(0))?,
                c.query_row("SELECT inlinks FROM urls WHERE url = ?1", [weg], |r| {
                    r.get(0)
                })?,
            ))
        })
        .await
    };
    assert_eq!((title.as_str(), inlinks), ("A neu", 0));

    // Ein zweiter Durchlauf verliert die wartende URL nicht und prüft sie auch nicht mit.
    assert_eq!(rig.recheck("ten").await["checked"], 1);
    rig.waits_until_resume("/neu", 200).await;
}

// spec: CRAWL-131
// spec: CRAWL-141
// spec: UI-114
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_crawl_analysis_is_outdated_afterwards_and_does_not_restart_by_itself() {
    let mut c = config();
    c.analysis.auto_at_end = true;
    let rig = crawled_with(link_removed(), c).await;
    let status = || call(&rig.app, "analysis.status", json!(null));
    let finished = |s: &Value| {
        s["running"] == false
            && s["steps"].as_array().is_some_and(|x| !x.is_empty())
            && s["steps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["state"] == "done")
    };
    tokio::time::timeout(Duration::from_secs(30), async {
        while !finished(&status().await) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("die automatische Analyse endet");
    let stale = |s: &Value| {
        s["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["stale"] == true)
            .count()
    };
    assert_eq!(stale(&status().await), 0);
    rig.recheck("ten").await;
    // Eine automatisch gestartete Analyse hätte innerhalb von 1 s begonnen (CRAWL-141).
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let s = status().await;
    assert_eq!(s["running"], false);
    assert!(stale(&s) > 0, "veraltet: {s}");
}

// ---------------------------------------------------------------------------------------------- Laufender Crawl, Pause, Abbruch

// spec: CRAWL-131
// spec: UI-114
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_crawl_is_refused_and_a_paused_one_keeps_its_queue() {
    let names: Vec<String> = (1..=8).map(|i| format!("/p{i}")).collect();
    let mut links = vec!["/weg"];
    links.extend(names.iter().map(String::as_str));
    let mut pages = vec![("/", page("Start", &links))];
    pages.extend(names.iter().map(|p| (p.as_str(), page(p, &[]))));
    let site = Site::start(pages).await;
    site.hold_after(4);
    let mut c = config();
    c.speed.threads = 1;
    let rig = start(site, c).await;
    rig.site.until_held().await;

    let requests = rig.site.requested();
    let refused = match rig
        .app
        .dispatch(ctx(), "crawl.errorRecheck", rig.args(EVERY, "none"))
        .await
    {
        Err(_) => true,
        Ok(v) => {
            let op = serde_json::from_value::<OpHandle>(v).unwrap().op_id;
            rig.end(&op).await.state == OpState::Failed
        }
    };
    assert!(
        refused,
        "während der Crawl läuft, ist die Prüfung nicht möglich"
    );
    assert_eq!(
        rig.site.requested(),
        requests,
        "nichts zusätzlich angefragt"
    );

    let pause = {
        let app = rig.app.clone();
        tokio::spawn(async move { call(&app, "crawl.pause", json!(null)).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    rig.site.release();
    pause.await.unwrap();
    let state = || rig.app.sessions().current(&window()).unwrap().state;
    assert_eq!(state(), CrawlState::Paused);
    let open = names.len()
        - names
            .iter()
            .filter(|p| rig.site.paths().contains(*p))
            .count();
    assert!(open > 0, "es sind noch Seiten offen");
    assert!(
        rig.site.paths().contains("/weg"),
        "die Fehlerseite ist schon bekannt"
    );

    rig.site.clear_log();
    let p = rig.preview(EVERY, "none").await;
    assert_eq!(
        (
            &p["clientErrors"],
            &p["serverErrors"],
            &p["noResponse"],
            &p["urls"]
        ),
        (&json!(1), &json!(0), &json!(0), &json!(1)),
        "noch nicht abgerufene Seiten sind keine Fehler: {p}"
    );
    rig.site.set("/weg", page("Wieder da", &[]));
    assert_eq!(outcome(&rig.recheck("none").await), (1, 0, 0));
    assert_eq!(
        rig.site.paths(),
        set(&["/weg"]),
        "die Warteschlange bleibt liegen"
    );
    assert_eq!(state(), CrawlState::Paused);

    call(&rig.app, "crawl.resume", json!(null)).await;
    completed(&rig.app).await;
    let now = rig.statuses().await;
    for p in names.iter().map(String::as_str).chain(["/", "/weg"]) {
        assert_eq!(now[p], 200, "{p}");
    }
}

// spec: CRAWL-131
// spec: UI-114
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_keeps_replaced_pages_and_leaves_the_rest_as_it_was() {
    let names: Vec<String> = (1..=9).map(|i| format!("/f{i}")).collect();
    let links: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut c = config();
    c.speed.threads = 1;
    let rig = crawled_with(vec![("/", page("Start", &links))], c).await;
    let before = rig.rows().await;
    // Jede abgerufene Seite ist behoben: In der Datei ist danach zu sehen, welche abgerufen wurden.
    for p in &names {
        rig.site.set(p, page("Wieder da", &[]));
    }
    rig.site.hold_after(3);
    let op = rig.begin(EVERY, "none").await;
    rig.site.until_held().await;
    let started = rig.site.requested();
    call(&rig.app, "op.cancel", json!({ "opId": op })).await;
    rig.site.release();
    let status = rig.end(&op).await;
    assert_eq!(
        rig.site.requested(),
        started,
        "nach dem Abbruch beginnt kein neuer Abruf"
    );
    let r = status
        .result
        .unwrap_or_else(|| panic!("Zusammenfassung trotz Abbruch ({:?})", status.state));

    let now = rig.statuses().await;
    let replaced: Vec<&String> = names.iter().filter(|p| now[*p] == 200).collect();
    // Drei Antworten kamen vor dem Abbruch an; die vierte Anfrage war unterwegs.
    assert!(
        (3..=4).contains(&replaced.len()),
        "ersetzt: {replaced:?}, {r}"
    );
    assert_eq!(r["cancelled"], true);
    assert_eq!(
        r["checked"],
        replaced.len() as u64,
        "zählt nur die abgerufenen"
    );
    assert_eq!(r["unchecked"], (names.len() - replaced.len()) as u64);
    assert_eq!(outcome(&r), (replaced.len() as u64, 0, 0));
    assert!(
        rig.site.paths().len() <= 4,
        "nach dem Abbruch keine neuen Anfragen"
    );
    let after = rig.rows().await;
    for p in names.iter().filter(|p| now[*p] != 200) {
        assert_eq!(after[p], before[p], "{p} behält die alten Daten");
    }

    // Eine zweite Prüfung holt genau die übrigen nach.
    rig.site.clear_log();
    let r = rig.recheck("none").await;
    assert_eq!(r["checked"], (names.len() - replaced.len()) as u64);
    assert_eq!(
        (&r["cancelled"], &r["unchecked"]),
        (&json!(false), &json!(0))
    );
    assert!(rig.statuses().await.values().all(|s| *s == 200));
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_a_large_check_counts_the_requested_pages_and_names_the_rest() {
    // Viele Seiten: Der Abbruch wartet auch nicht auf das Ende eines Blocks.
    let names: Vec<String> = (1..=600).map(|i| format!("/f{i}")).collect();
    let links: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut c = config();
    c.speed.threads = 1;
    let rig = crawled_with(vec![("/", page("Start", &links))], c).await;
    let before = rig.rows().await;
    for p in &names {
        rig.site.set(p, page("Wieder da", &[]));
    }
    rig.site.hold_after(3);
    let op = rig.begin(EVERY, "none").await;
    rig.site.until_held().await;
    let started = rig.site.requested();
    call(&rig.app, "op.cancel", json!({ "opId": op })).await;
    rig.site.release();
    let status = rig.end(&op).await;
    assert_eq!(
        rig.site.requested(),
        started,
        "nach dem Abbruch beginnt kein neuer Abruf"
    );
    let r = status
        .result
        .unwrap_or_else(|| panic!("Zusammenfassung trotz Abbruch ({:?})", status.state));
    let now = rig.statuses().await;
    let replaced = names.iter().filter(|p| now[*p] == 200).count();
    eprintln!("nach dem Abbruch ersetzt: {replaced} von 600, {r}");
    assert_eq!(r["cancelled"], true, "{r}");
    assert!((3..=4).contains(&replaced), "{replaced}");
    assert_eq!(r["checked"], replaced as u64);
    assert_eq!(r["unchecked"], (names.len() - replaced) as u64);
    assert_eq!(outcome(&r), (replaced as u64, 0, 0));
    let after = rig.rows().await;
    for p in names.iter().filter(|p| now[*p] != 200) {
        assert_eq!(after[p], before[p], "{p} behält die alten Daten");
    }
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_cancelling_not_even_a_newly_found_link_is_requested() {
    let mut c = config();
    c.speed.threads = 1;
    let rig = crawled_with(vec![("/", page("Start", &["/f1", "/f2", "/f3"]))], c).await;
    let before = rig.rows().await;
    // Welche Seite auch zuerst abgerufen wird: Sie verlinkt jetzt auf eine neue.
    rig.site
        .set("/", page("Start", &["/f1", "/f2", "/f3", "/neu"]));
    for p in ["/f1", "/f2", "/f3"] {
        rig.site.set(p, page("Wieder da", &["/neu"]));
    }
    rig.site.set("/neu", page("Neu", &[]));
    rig.site.hold_after(0);
    let op = rig.begin(EVERY, "ten").await;
    rig.site.until_held().await;
    let started = rig.site.paths();
    assert_eq!(started.len(), 1);
    call(&rig.app, "op.cancel", json!({ "opId": op })).await;
    rig.site.release();
    let status = rig.end(&op).await;
    // Falls doch noch etwas nachkommt, soll es hier auffallen.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        rig.site.paths(),
        started,
        "kein neuer Abruf, auch nicht /neu"
    );
    let r = status.result.expect("Zusammenfassung trotz Abbruch");
    assert_eq!(r["cancelled"], true);
    assert_eq!(
        r["checked"].as_u64().unwrap() + r["unchecked"].as_u64().unwrap(),
        3,
        "{r}"
    );
    let after = rig.rows().await;
    for p in ["/", "/f1", "/f2", "/f3"] {
        if !started.contains(p) {
            assert_eq!(after[p], before[p], "{p} behält die alten Daten");
        }
    }
}

// ---------------------------------------------------------------------------------------------- Klarstellungen Nr. 1, 2, 4

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chain_with_too_many_redirects_is_no_error_page() {
    let mut c = config();
    c.limits.max_redirects = 2;
    let rig = crawled_with(
        vec![
            ("/", page("Start", &["/k1", "/weg"])),
            ("/k1", Page::Redirect("/k2".into())),
            ("/k2", Page::Redirect("/k3".into())),
            ("/k3", Page::Redirect("/k4".into())),
            ("/k4", Page::Redirect("/k5".into())),
            ("/k5", page("Ziel", &[])),
        ],
        c,
    )
    .await;
    let p = rig.preview(EVERY, "none").await;
    assert_eq!(
        (
            &p["clientErrors"],
            &p["serverErrors"],
            &p["noResponse"],
            &p["urls"]
        ),
        (&json!(1), &json!(0), &json!(0), &json!(1)),
        "{p}"
    );
    assert_eq!(rig.recheck("none").await["checked"], 1);
    assert_eq!(rig.site.paths(), set(&["/weg"]));
}

/// Gibt einer Seite ohne Antwort den gespeicherten Grund `reason`.
fn set_reason(rig: &Rig, path: &str, reason: &str) {
    let file = rig.app.sessions().current(&window()).unwrap().path.clone();
    let conn = rusqlite::Connection::open(file).unwrap();
    conn.busy_timeout(Duration::from_secs(10)).unwrap();
    let changed = conn
        .execute(
            "UPDATE urls SET no_response_reason = ?1 WHERE url = ?2",
            [reason, &rig.site.url(path)],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_missing_answer_counts_but_not_the_redirect_limit() {
    // Gründe, die sich mit dem Testserver nicht auslösen lassen, bekommen die Zeilen direkt.
    let reasons = [
        ("/dns", "dns_lookup_failed"),
        ("/tls", "tls_error"),
        ("/ungueltig", "malformed"),
        ("/abgelehnt", "connection_refused"),
        ("/kette", "too_many_redirects"),
    ];
    let links: Vec<&str> = reasons.iter().map(|(p, _)| *p).collect();
    let mut pages = vec![("/", page("Start", &links))];
    pages.extend(links.iter().map(|p| (*p, Page::Drop)));
    // Fünf Fehlschläge ohne Antwort dazwischen lösen sonst die Host-Pause aus (CRAWL-149).
    let mut c = config();
    c.speed.unresponsive.enabled = false;
    let rig = crawled_with(pages, c).await;
    for (path, reason) in reasons {
        set_reason(&rig, path, reason);
    }
    let p = rig.preview(EVERY, "none").await;
    assert_eq!(
        (&p["noResponse"], &p["urls"]),
        (&json!(4), &json!(4)),
        "{p}"
    );
    assert_eq!(rig.recheck("none").await["checked"], 4);
    assert_eq!(
        rig.site.paths(),
        set(&["/dns", "/tls", "/ungueltig", "/abgelehnt"])
    );
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_alone_is_no_link() {
    let site = || {
        vec![
            ("/", page("Start", &["/a"])),
            ("/a", page("A", &["/r"])),
            ("/r", Page::Redirect("/weg".into())),
        ]
    };
    let rig = crawled(site()).await;
    assert_eq!(
        rig.preview(EVERY, "ten").await["urls"],
        1,
        "weder /r noch /a verlinken /weg direkt"
    );
    let r = rig.recheck("ten").await;
    assert_eq!(rig.site.paths(), set(&["/weg"]));
    assert_eq!(
        outcome(&r),
        (0, 0, 1),
        "vorher schon von niemandem verlinkt"
    );

    // Der direkte Link entfällt, die Weiterleitung führt weiter dorthin: nicht mehr verlinkt.
    let mut pages = site();
    pages[1] = ("/a", page("A", &["/r", "/weg"]));
    let rig = crawled(pages).await;
    rig.site.set("/a", page("A", &["/r"]));
    let r = rig.recheck("ten").await;
    assert_eq!(rig.site.paths(), set(&["/a", "/weg"]));
    assert_eq!(outcome(&r), (0, 1, 0), "{r}");
}

// spec: CRAWL-131
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_none_the_links_of_error_pages_checked_along_are_current() {
    // /f2 ist nur von der Fehlerseite /f1 verlinkt; deren Link entfällt.
    let rig = crawled(vec![
        ("/", page("Start", &["/f1"])),
        ("/f1", error(404, "F1", &["/f2"])),
    ])
    .await;
    if !rig.statuses().await.contains_key("/f2") {
        panic!("Voraussetzung: Links auf Fehlerseiten werden gespeichert");
    }
    rig.site.set("/f1", error(404, "F1", &[]));
    let r = rig.recheck("none").await;
    assert_eq!(rig.site.paths(), set(&["/f1", "/f2"]));
    assert_eq!(outcome(&r), (0, 1, 1), "{r}");
}
