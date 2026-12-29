//! Gemeinsame Hilfen der unabhängigen Abnahme CRAWL-149 („Host-Pause bei Nichtantwort“): Websites im Speicher, deren Hosts auf
//! Ansage ausfallen, Request-Log in simulierter Zeit und Lesehilfen für die Crawl-Datei.
//!
//! Die Zeit läuft nur über `#[tokio::test(start_paused = true)]`. Auf den Writer (eigener Betriebssystem-Thread) wartet
//! [`wait_file`], ohne die simulierte Zeit weiterlaufen zu lassen; im Übrigen hält [`pace_clock`] die Uhr am Schreiben fest.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use os_engine::testing::{pace_clock, test_deps, SimFetcher, SimPage, SimSite};
use os_engine::{
    resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, CrawlSummary, EngineDeps,
};
use os_fetch::{Fetch, FetchOutcome, FetchPurpose, FetchRequest, FetchResult};
use os_model::{Clock, CrawlConfig, NoResponseReason, Progress, Timestamp};
use os_store::{CrawlFile, OpenMode};

pub const UP: &str = "site.test";
pub const DOWN: &str = "down.site.test";
/// Unterseiten der Startseite von [`DOWN`]; genug, dass ein Prüfabruf im Regelfall eine noch nicht versuchte URL findet.
pub const DOWN_CHILDREN: usize = 40;
/// Alle Seiten von [`DOWN`]: Startseite, Unterseiten, unter jeder zweiten eine tiefere.
pub const DOWN_PAGES: usize = 1 + DOWN_CHILDREN + DOWN_CHILDREN / 2;
/// Wartepunkt auf den Writer (Wanduhr, sonst Abbruch), kein Budget.
const WRITER_WAIT: Duration = Duration::from_secs(60);

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

pub fn minutes(n: u64) -> Duration {
    Duration::from_secs(60 * n)
}

// ---------------------------------------------------------------------------------------------------
// Website

/// `https://site.test/` mit einer Kette (`chain` Seiten, je eine Ebene tiefer) und `wide` Seiten direkt unter der
/// Startseite; die Startseite verlinkt `https://down.site.test/` und `links`.
pub struct Site {
    pub chain: usize,
    pub wide: usize,
    pub links: Vec<String>,
    /// Antwortzeit von `site.test`; bestimmt, wie lange die Kette den Crawl beschäftigt.
    pub up_delay: Duration,
    pub down_delay: Duration,
}

impl Site {
    /// Eine Kette, die mit 2 s je Seite `lasts` lang läuft: der andere Host, der weiter antwortet.
    pub fn busy_for(lasts: Duration) -> Site {
        Site {
            chain: (lasts.as_secs() / 2) as usize,
            wide: 0,
            links: Vec::new(),
            up_delay: secs(2),
            down_delay: Duration::from_millis(100),
        }
    }

    /// Wie [`busy_for`](Self::busy_for) mit 30 s je Seite, für lange Pausen.
    pub fn slowly_busy_for(lasts: Duration) -> Site {
        Site {
            chain: (lasts.as_secs() / 30) as usize,
            up_delay: secs(30),
            ..Site::busy_for(Duration::ZERO)
        }
    }

    /// Alle Seiten beider Hosts liegen früh in der Warteschlange.
    pub fn wide() -> Site {
        Site {
            wide: 30,
            up_delay: Duration::from_millis(100),
            ..Site::busy_for(Duration::ZERO)
        }
    }

    pub fn build(&self) -> SimSite {
        let mut root = vec![format!("https://{DOWN}/")];
        root.extend(self.links.iter().cloned());
        root.extend((1..=self.wide).map(|n| format!("/w{n}.html")));
        if self.chain > 0 {
            root.push("/c1.html".into());
        }
        let mut site = SimSite::new().with(&up("/"), page("Start", &root, self.up_delay));
        for n in 1..=self.wide {
            site = site.with(
                &up(&format!("/w{n}.html")),
                page(&format!("Breite {n}"), &[], self.up_delay),
            );
        }
        for n in 1..=self.chain {
            let next: Vec<String> = (n < self.chain)
                .then(|| format!("/c{}.html", n + 1))
                .into_iter()
                .collect();
            site = site.with(
                &up(&format!("/c{n}.html")),
                page(&format!("Kette {n}"), &next, self.up_delay),
            );
        }
        let children: Vec<String> = (1..=DOWN_CHILDREN).map(|n| format!("/d{n}.html")).collect();
        site = site.with(&down("/"), page("Unten", &children, self.down_delay));
        for n in 1..=DOWN_CHILDREN {
            let deeper: Vec<String> = (n % 2 == 1)
                .then(|| format!("/t{n}.html"))
                .into_iter()
                .collect();
            site = site.with(
                &down(&format!("/d{n}.html")),
                page(&format!("Unterseite {n}"), &deeper, self.down_delay),
            );
            if n % 2 == 1 {
                site = site.with(
                    &down(&format!("/t{n}.html")),
                    page(&format!("Tiefe {n}"), &[], self.down_delay),
                );
            }
        }
        for link in &self.links {
            if !link.contains(DOWN) {
                site = site.with(link, page(&format!("Fremd {link}"), &[], self.down_delay));
            }
        }
        site
    }
}

pub fn up(path: &str) -> String {
    format!("https://{UP}{path}")
}

pub fn down(path: &str) -> String {
    format!("https://{DOWN}{path}")
}

fn page(title: &str, links: &[String], delay: Duration) -> SimPage {
    let links: String = links
        .iter()
        .map(|l| format!("<a href=\"{l}\">Weiter zu {l}</a>\n"))
        .collect();
    SimPage {
        status: 200,
        headers: vec![("content-type".into(), "text/html; charset=utf-8".into())],
        body: format!(
            "<html><head><title>{title}</title></head><body><h1>{title}</h1><p>Eigener Text der Seite {title}.</p>{links}</body></html>"
        ),
        delay: Some(delay),
        ..SimPage::default()
    }
}

// ---------------------------------------------------------------------------------------------------
// Netz mit Ausfällen

/// Was ein gestörter Host statt einer Antwort liefert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Keine Antwort mit diesem Grund, nach dieser Zeit.
    Silent(NoResponseReason, Duration),
    /// Antwortet, aber mit diesem Statuscode.
    Status(u16),
}

pub const REFUSED: Mode = Mode::Silent(
    NoResponseReason::ConnectionRefused,
    Duration::from_millis(1),
);

/// Ausfall eines Hosts.
#[derive(Debug, Clone)]
pub struct Fault {
    /// So viele Seiten beantwortet der Host vorher.
    pub after: usize,
    pub mode: Mode,
    /// Dauer ab dem ersten Fehlschlag; `None` = bis [`Net::heal`].
    pub lasts: Option<Duration>,
    /// Nur diese Adressen; leer = alle.
    pub only: Vec<String>,
}

impl Fault {
    pub fn after(after: usize, mode: Mode) -> Fault {
        Fault {
            after,
            mode,
            lasts: None,
            only: Vec::new(),
        }
    }

    pub fn lasting(mut self, lasts: Duration) -> Fault {
        self.lasts = Some(lasts);
        self
    }
}

/// Ein Abruf ohne robots.txt.
#[derive(Debug, Clone)]
pub struct Req {
    pub url: String,
    pub host: String,
    pub start: Duration,
    pub end: Duration,
    /// Der Host war nicht gestört.
    pub ok: bool,
}

#[derive(Default)]
struct State {
    faults: HashMap<String, Fault>,
    served: HashMap<String, usize>,
    first_failure: HashMap<String, Duration>,
    log: Vec<Req>,
    robots: Vec<(String, Duration)>,
}

pub struct Net {
    inner: Arc<SimFetcher>,
    start: tokio::time::Instant,
    state: Mutex<State>,
}

impl Net {
    pub fn new(site: SimSite) -> Arc<Net> {
        Arc::new(Net {
            inner: SimFetcher::new(site),
            start: tokio::time::Instant::now(),
            state: Mutex::default(),
        })
    }

    /// Simulierte Zeit seit dem Anlegen.
    pub fn now(&self) -> Duration {
        self.start.elapsed()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn fail(&self, host: &str, fault: Fault) {
        self.state().faults.insert(host.into(), fault);
    }

    /// Der Host antwortet wieder.
    pub fn heal(&self, host: &str) {
        self.state().faults.remove(host);
    }

    /// Alle Abrufe dieses Hosts ohne robots.txt, in Startreihenfolge.
    pub fn requests(&self, host: &str) -> Vec<Req> {
        self.state()
            .log
            .iter()
            .filter(|r| r.host == host)
            .cloned()
            .collect()
    }

    pub fn since(&self, host: &str, from: Duration) -> Vec<Req> {
        self.requests(host)
            .into_iter()
            .filter(|r| r.start > from)
            .collect()
    }

    /// Abrufe der robots.txt dieses Hosts nach `from`.
    pub fn robots_since(&self, host: &str, from: Duration) -> usize {
        let state = self.state();
        let hits = state.robots.iter().filter(|r| r.0 == host && r.1 > from);
        hits.count()
    }

    /// Die `n` zuletzt beantworteten URLs des Hosts bis jetzt; bei gleichzeitigen Antworten an der Grenze alle davon.
    pub fn latest(&self, host: &str, n: usize) -> BTreeSet<String> {
        let mut last = BTreeMap::<String, Duration>::new();
        for r in self.requests(host).into_iter().filter(|r| r.ok) {
            let end = last.entry(r.url).or_default();
            *end = r.end.max(*end);
        }
        let mut ends: Vec<_> = last.values().copied().collect();
        ends.sort_unstable_by(|a, b| b.cmp(a));
        let limit = ends[n - 1];
        last.into_iter()
            .filter(|(_, end)| *end >= limit)
            .map(|(url, _)| url)
            .collect()
    }

    pub fn failures(&self, host: &str) -> Vec<Req> {
        self.requests(host).into_iter().filter(|r| !r.ok).collect()
    }

    /// URLs von [`DOWN`], die der Crawl bei der Website [`Site`] bis jetzt kennt und die noch keine Antwort haben.
    pub fn waiting_down(&self) -> BTreeSet<String> {
        let answered: BTreeSet<_> = self
            .requests(DOWN)
            .into_iter()
            .filter(|r| r.ok)
            .map(|r| r.url)
            .collect();
        let mut known: BTreeSet<_> = (1..=DOWN_CHILDREN)
            .map(|n| down(&format!("/d{n}.html")))
            .collect();
        for n in (1..=DOWN_CHILDREN).step_by(2) {
            if answered.contains(&down(&format!("/d{n}.html"))) {
                known.insert(down(&format!("/t{n}.html")));
            }
        }
        known.difference(&answered).cloned().collect()
    }

    /// Adressen, die mehr als einmal beantwortet wurden.
    pub fn answered_twice(&self) -> Vec<String> {
        let mut n = BTreeMap::<String, usize>::new();
        for r in self.state().log.iter().filter(|r| r.ok) {
            *n.entry(r.url.clone()).or_default() += 1;
        }
        n.into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(u, _)| u)
            .collect()
    }
}

impl Fetch for Net {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            // robots.txt antwortet immer (404): Eine nicht erreichbare robots.txt sperrt den Host schon nach CRAWL-100.
            if req.purpose == FetchPurpose::RobotsTxt {
                let host = req.url.host_str().unwrap_or_default().to_string();
                let now = self.now();
                self.state().robots.push((host, now));
                return self.inner.fetch(req).await;
            }
            let url = req.url.to_string();
            let host = req.url.host_str().unwrap_or_default().to_string();
            let start = self.now();
            let (fault, seq) = {
                let mut state = self.state();
                let served = state.served.get(&host).copied().unwrap_or(0);
                let mut mode = None;
                if let Some(f) = state.faults.get(&host).cloned() {
                    if served >= f.after && (f.only.is_empty() || f.only.contains(&url)) {
                        let first = *state.first_failure.entry(host.clone()).or_insert(start);
                        if f.lasts.is_none_or(|d| start < first + d) {
                            mode = Some(f.mode);
                        }
                    }
                }
                if mode.is_none() {
                    *state.served.entry(host.clone()).or_default() += 1;
                }
                state.log.push(Req {
                    url,
                    host,
                    start,
                    end: start,
                    ok: mode.is_none(),
                });
                (mode, state.log.len() - 1)
            };
            let result = match fault {
                Some(Mode::Silent(reason, takes)) => {
                    tokio::time::sleep(takes).await;
                    FetchResult {
                        url: req.url,
                        started_at: Timestamp::UNIX_EPOCH,
                        outcome: FetchOutcome::NoResponse {
                            reason,
                            detail: "Abnahme: Host gestört".into(),
                            elapsed_ms: takes.as_millis() as u32,
                        },
                    }
                }
                Some(Mode::Status(status)) => {
                    let mut result = self.inner.fetch(req).await;
                    if let FetchOutcome::Response(r) = &mut result.outcome {
                        r.status = status;
                        r.status_text = os_fetch::http::status_text(status, None);
                        r.body = Default::default();
                        r.size_bytes = 0;
                    }
                    result
                }
                None => self.inner.fetch(req).await,
            };
            let end = self.now();
            self.state().log[seq].end = end;
            result
        })
    }
}

/// Langsamer Wiederanlauf nach einer Pause: Parallelität 1 und Mindestabstand 1 s.
pub fn assert_slow_start(requests: &[Req]) {
    assert!(requests.len() >= 6, "zu wenige Abrufe: {requests:?}");
    for pair in requests[..6].windows(2) {
        let gap = pair[1].start - pair[0].start;
        assert!(
            gap + Duration::from_millis(5) >= secs(1),
            "{gap:?}: {pair:?}"
        );
        assert!(pair[1].start >= pair[0].end, "gleichzeitig: {pair:?}");
    }
}

// ---------------------------------------------------------------------------------------------------
// Crawl

/// Uhr auf der simulierten tokio-Zeit, auch für Zeitstempel.
pub struct SimClock {
    base: Timestamp,
    start: tokio::time::Instant,
}

impl SimClock {
    pub fn from(base: Timestamp) -> Arc<SimClock> {
        Arc::new(SimClock {
            base,
            start: tokio::time::Instant::now(),
        })
    }
}

impl Clock for SimClock {
    fn now(&self) -> Timestamp {
        self.base.plus(self.start.elapsed())
    }

    fn monotonic(&self) -> Duration {
        self.start.elapsed()
    }
}

pub fn day(n: u32) -> Timestamp {
    Timestamp::from_db(&format!("2026-12-{n:02}T08:00:00.000Z")).unwrap()
}

/// Abhängigkeiten mit simulierter Uhr und echter Crawl-Datei. Das Ergebnis hängt nicht vom freien Speicher des Rechners ab.
pub fn deps(owner: &'static str, at: Timestamp) -> EngineDeps {
    os_engine::memory::set_probe(Some(Arc::new(|| os_engine::memory::Sample {
        physical_bytes: 16 << 30,
        available_bytes: 8 << 30,
        ..Default::default()
    })));
    EngineDeps {
        clock: SimClock::from(at),
        owner_kind: owner,
        ..test_deps()
    }
}

/// Standardkonfiguration; die Subdomain gehört zum Crawl.
pub fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg
}

pub struct Run {
    pub net: Arc<Net>,
    pub handle: CrawlHandle,
    pub path: PathBuf,
    pub dir: tempfile::TempDir,
}

pub struct Done {
    pub net: Arc<Net>,
    pub summary: CrawlSummary,
    pub path: PathBuf,
    pub dir: tempfile::TempDir,
}

pub async fn start(net: &Arc<Net>, cfg: CrawlConfig, owner: &'static str) -> Run {
    let source = CrawlSource::Spider { start_url: up("/") };
    start_from(net, cfg, owner, source).await
}

pub async fn start_from(
    net: &Arc<Net>,
    config: CrawlConfig,
    owner: &'static str,
    source: CrawlSource,
) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let handle = start_crawl(
        Arc::clone(net),
        CrawlRequest {
            config,
            source,
            file: path.clone(),
            project: "abnahme".into(),
            name: "host-pause".into(),
        },
        deps(owner, day(1)),
    )
    .await
    .expect("Crawl startet");
    pace_clock(&handle);
    Run {
        net: Arc::clone(net),
        handle,
        path,
        dir,
    }
}

/// Setzt den Crawl am nächsten Tag fort.
pub async fn resume(net: &Arc<Net>, path: &Path, cfg: Option<CrawlConfig>) -> CrawlHandle {
    let handle = resume_crawl(
        Arc::clone(net),
        path.to_path_buf(),
        cfg,
        deps("cli", day(2)),
    )
    .await
    .expect("Crawl lässt sich fortsetzen");
    pace_clock(&handle);
    handle
}

impl Run {
    /// Lässt die simulierte Zeit laufen, bis `cond` gilt; scheitert nach `max`.
    pub async fn until(
        &self,
        what: &str,
        max: Duration,
        cond: impl Fn(&Progress) -> bool,
    ) -> Progress {
        let end = self.net.now() + max;
        loop {
            let p = self.handle.progress();
            if cond(&p) {
                return p;
            }
            assert!(
                self.net.now() < end && !self.handle.is_finished(),
                "{what}: nicht erreicht, Stand {p:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub async fn until_paused(&self, host: &str) -> Progress {
        self.until(&format!("Pause von {host}"), minutes(30), |p| {
            paused(p, host)
        })
        .await
    }

    pub async fn until_waiting(&self) -> Progress {
        let p = self
            .until("Pausiert – keine Antwort", minutes(30), |p| {
                p.waiting_for_hosts
            })
            .await;
        wait_file(&self.path, "Zustand Paused", |f| {
            meta(f, "state") == "Paused"
        });
        p
    }

    pub async fn finish(self) -> Done {
        let summary = self.handle.wait().await.expect("Crawl endet regulär");
        Done {
            net: self.net,
            summary,
            path: self.path,
            dir: self.dir,
        }
    }
}

pub fn paused(p: &Progress, host: &str) -> bool {
    p.paused_hosts.iter().any(|h| h.host == host)
}

/// Derselbe Crawl ohne Ausfall.
pub async fn undisturbed(site: &Site, cfg: CrawlConfig) -> BTreeSet<Fact> {
    let done = start(&Net::new(site.build()), cfg, "cli")
        .await
        .finish()
        .await;
    facts(&done.path)
}

// ---------------------------------------------------------------------------------------------------
// Crawl-Datei

pub fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap()
}

/// Wartet auf den Writer-Thread, ohne die simulierte Zeit weiterlaufen zu lassen.
pub fn wait_file(path: &Path, what: &str, cond: impl Fn(&CrawlFile) -> bool) {
    let begin = std::time::Instant::now();
    while !cond(&open(path)) {
        assert!(begin.elapsed() < WRITER_WAIT, "Crawl-Datei: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn meta(file: &CrawlFile, key: &str) -> String {
    file.get_meta(key).unwrap().unwrap_or_default()
}

pub fn number(file: &CrawlFile, sql: &str) -> i64 {
    file.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn strings(file: &CrawlFile, sql: &str) -> Vec<String> {
    let mut stmt = file.conn().prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Abgerufene URL: Adresse, Statuscode, Tiefe, Statustext.
pub type Fact = (String, i64, i64, String);

pub fn facts(path: &Path) -> BTreeSet<Fact> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT url, COALESCE(status_code, -1), COALESCE(crawl_depth, -1), COALESCE(status, '') FROM urls \
              WHERE state = 'done' AND discovered_via <> 'robots_txt'",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// Als „keine Antwort“ gespeicherte URLs mit Statustext.
pub fn unanswered(path: &Path) -> BTreeMap<String, String> {
    facts(path)
        .into_iter()
        .filter(|f| f.1 == 0)
        .map(|f| (f.0, f.3))
        .collect()
}

pub fn queued(path: &Path) -> BTreeSet<String> {
    strings(
        &open(path),
        "SELECT u.url FROM queue q JOIN urls u ON u.id = q.url_id",
    )
    .into_iter()
    .collect()
}

/// Host-Ereignisse als (Code, Meldung), in Schreibreihenfolge.
pub fn events(path: &Path) -> Vec<(String, String)> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT code, message, at FROM crawl_events \
              WHERE code IN ('host_paused', 'host_resumed', 'host_abandoned') ORDER BY id",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .unwrap();
    rows.map(Result::unwrap)
        .map(|(code, message, at)| {
            assert!(
                Timestamp::from_db(&at).is_ok(),
                "Zeitpunkt {at:?}: {message}"
            );
            (code, message)
        })
        .collect()
}

pub fn codes(path: &Path) -> Vec<String> {
    events(path).into_iter().map(|e| e.0).collect()
}

/// Die Meldung nennt den Host und eine Dauer (Sekunden) in diesem Bereich.
pub fn assert_event(event: &(String, String), code: &str, host: &str, seconds: (u64, u64)) {
    assert_eq!(event.0, code, "{event:?}");
    assert!(event.1.contains(host), "{event:?}");
    let numbers = event
        .1
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse::<u64>().ok())
        .collect::<Vec<_>>();
    assert!(
        numbers.iter().any(|n| (seconds.0..=seconds.1).contains(n)),
        "Dauer {seconds:?} fehlt: {event:?}"
    );
}

/// Wert aus dem Manifest der Crawl-Datei (OUT-233, CRAWL-154); `None` = NULL.
pub fn manifest(path: &Path, key: &str) -> Option<String> {
    open(path)
        .conn()
        .query_row(
            "SELECT CAST(value AS TEXT) FROM q_manifest WHERE key = ?1",
            [key],
            |r| r.get(0),
        )
        .unwrap()
}

/// Eigenständige Kopie der Crawl-Datei im jetzigen Stand, wie sie nach einem Absturz oder auf einem anderen Rechner vorliegt.
pub fn copy_of(path: &Path, name: &str) -> PathBuf {
    let target = path.with_file_name(name);
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    file.conn()
        .execute("VACUUM INTO ?1", [target.to_str().unwrap()])
        .unwrap();
    target
}
