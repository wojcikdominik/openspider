//! CRAWL-149: Host-Pause bei Nichtantwort, in simulierter Zeit gegen die Fixture `crawl-retries` (Hosts `site.test` und
//! `down.site.test`). Den Ausfall steuert der Abrufer des Tests: annehmen, ablehnen, Verbindung hängen lassen.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_engine::control::{waits, Listener};
use os_engine::host_pause::HostAction;
use os_engine::testing::{pace_clock, SimFetcher, SimPage, SimSite, TokioClock};
use os_engine::{resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, CrawlSummary};
use os_fetch::{Fetch, FetchOutcome, FetchPurpose, FetchRequest, FetchResult};
use os_model::{CrawlConfig, CrawlState, EndReason, NoResponseReason, Progress, Timestamp};
use support::*;
use tokio::time::Instant;

const DOWN: &str = "down.site.test";
/// Adressen von `down.site.test`: Startseite, 20 Teile, 10 tiefere Seiten und eine fehlende.
const DOWN_URLS: usize = 32;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Refuse,
    Hang,
    /// Der Host antwortet, aber mit 503.
    Unavailable,
}

/// Ausfall der genannten Hosts nach `after` Antworten.
#[derive(Clone)]
struct Outage {
    hosts: &'static [&'static str],
    after: usize,
    lasts: Option<Duration>,
    mode: Mode,
}

impl Outage {
    fn of_down(lasts: Option<Duration>) -> Self {
        Outage {
            hosts: &[DOWN],
            after: 10,
            lasts,
            mode: Mode::Refuse,
        }
    }
}

struct Net {
    sim: Arc<SimFetcher>,
    outage: Option<Outage>,
    start: Instant,
    state: Mutex<NetState>,
}

#[derive(Default)]
struct NetState {
    answers: usize,
    began: Option<Instant>,
    /// Adressen, die inzwischen tot sind.
    dead: BTreeSet<String>,
    /// Alles ist ausgefallen.
    down: bool,
    /// Seitenabrufe: Host, URL, Zeit, beantwortet.
    log: Vec<(String, String, Duration, bool)>,
}

impl Net {
    fn requests(&self, host: &str) -> Vec<(String, Duration, bool)> {
        let state = self.state.lock().unwrap();
        let of_host = state.log.iter().filter(|(h, ..)| h == host);
        of_host
            .map(|(_, u, at, ok)| (u.clone(), *at, *ok))
            .collect()
    }

    fn since(&self, host: &str, at: Duration) -> Vec<Duration> {
        let times = self.requests(host).into_iter().map(|(_, t, _)| t);
        times.filter(|t| *t >= at).collect()
    }

    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    /// Verbucht einen Abruf; liefert die Störung, wenn der Host gerade ausfällt.
    fn begin(&self, req: &FetchRequest) -> Option<Mode> {
        let host = req.url.host_str().unwrap().to_string();
        let mut state = self.state.lock().unwrap();
        // Einzelne tote Adressen eines sonst gesunden Hosts.
        let mut mode = req.url.path().starts_with("/tot-").then_some(Mode::Refuse);
        if state.down || state.dead.contains(req.url.path()) {
            mode = Some(Mode::Refuse);
        }
        if let Some(o) = self.outage.as_ref().filter(|o| o.hosts.contains(&&*host)) {
            if state.answers >= o.after {
                let began = *state.began.get_or_insert_with(Instant::now);
                if o.lasts.is_none_or(|l| began.elapsed() < l) {
                    mode = Some(o.mode);
                }
            }
            if mode.is_none() && req.purpose != FetchPurpose::RobotsTxt {
                state.answers += 1;
            }
        }
        if req.purpose != FetchPurpose::RobotsTxt {
            let at = self.start.elapsed();
            state
                .log
                .push((host, req.url.to_string(), at, mode.is_none()));
        }
        mode
    }
}

impl Fetch for Net {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            let failed = |ms: u64, reason| async move {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                (reason, ms as u32)
            };
            let (reason, elapsed_ms) = match self.begin(&req) {
                None => return self.sim.fetch(req).await,
                Some(Mode::Unavailable) => {
                    let mut result = self.sim.fetch(req).await;
                    if let FetchOutcome::Response(r) = &mut result.outcome {
                        r.status = 503;
                        r.status_text = "Service Unavailable".into();
                    }
                    return result;
                }
                Some(Mode::Refuse) => failed(20, NoResponseReason::ConnectionRefused).await,
                Some(Mode::Hang) => failed(20_000, NoResponseReason::ConnectionTimeout).await,
            };
            FetchResult {
                url: req.url,
                started_at: Timestamp::now_utc(),
                outcome: FetchOutcome::NoResponse {
                    reason,
                    detail: "Ausfall im Test".into(),
                    elapsed_ms,
                },
            }
        })
    }
}

/// Tote Adressen auf `/tote-hunderte.html`.
const HUNDREDS: i64 = 300;

/// Die Fixture als simulierte Website: `site.test` antwortet nach 5 s, `down.site.test` nach 50 ms.
fn site() -> SimSite {
    let root = os_testsite::fixtures_root().join("crawl-retries");
    let mut site = SimSite::new();
    for (dir, host, ms) in [
        (root.clone(), HOST, 5_000),
        (root.join("hosts").join(DOWN), DOWN, 50),
    ] {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "html") {
                continue;
            }
            let name = path.file_name().unwrap().to_str().unwrap();
            let name = if name == "index.html" { "" } else { name };
            site = site.with(
                &format!("http://{host}/{name}"),
                SimPage {
                    status: 200,
                    headers: vec![("content-type".into(), "text/html".into())],
                    body: std::fs::read_to_string(&path).unwrap(),
                    delay: Some(Duration::from_millis(ms)),
                    ..SimPage::default()
                },
            );
        }
    }
    // Eine Seite mit Hunderten toter Adressen.
    let links = (100..100 + HUNDREDS).map(|n| format!("<a href=\"/tot-{n}\">{n}</a>"));
    site = site.with(
        &format!("http://{HOST}/tote-hunderte.html"),
        SimPage {
            status: 200,
            headers: vec![("content-type".into(), "text/html".into())],
            body: format!("<html><body>{}</body></html>", links.collect::<String>()),
            delay: Some(Duration::from_secs(1)),
            ..SimPage::default()
        },
    );
    site
}

struct Run {
    net: Arc<Net>,
    handle: CrawlHandle,
    file: PathBuf,
    _dir: tempfile::TempDir,
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg.speed.threads = 4;
    cfg
}

async fn launch(cfg: CrawlConfig, outage: Option<Outage>) -> Run {
    launch_at(cfg, outage, "/").await
}

async fn launch_at(cfg: CrawlConfig, outage: Option<Outage>, start: &str) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl_file_in(&dir, "a.ospider");
    let mut deps = deps();
    deps.clock = TokioClock::new();
    let net = Arc::new(Net {
        sim: SimFetcher::new(site()),
        outage,
        start: Instant::now(),
        state: Mutex::default(),
    });
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: url(start),
        },
        file: file.clone(),
        project: "host-pause".into(),
        name: "host-pause".into(),
    };
    let handle = start_crawl(Arc::clone(&net), request, deps).await.unwrap();
    pace_clock(&handle);
    Run {
        net,
        handle,
        file,
        _dir: dir,
    }
}

impl Run {
    async fn until(&self, what: &str, test: impl Fn(&Progress) -> bool) -> Progress {
        let mut rx = self.handle.watch();
        let found = tokio::time::timeout(Duration::from_secs(7200), rx.wait_for(|p| test(p))).await;
        let progress = found
            .unwrap_or_else(|_| panic!("nicht erreicht: {what}"))
            .unwrap_or_else(|_| panic!("der Lauf endet vorher: {what}"))
            .clone();
        progress
    }

    async fn paused(&self) -> Progress {
        self.until("Host pausiert", |p| !p.paused_hosts.is_empty())
            .await
    }

    async fn finish(self) -> (Arc<Net>, CrawlSummary, PathBuf, tempfile::TempDir) {
        let done = tokio::time::timeout(Duration::from_secs(6 * 3600), self.handle.wait());
        let summary = done.await.expect("der Crawl endet").unwrap();
        (self.net, summary, self.file, self._dir)
    }
}

/// URL, Statuscode und Tiefe aller Zeilen.
fn result(file: &Path) -> BTreeSet<(String, Option<i64>, Option<i64>)> {
    let file = open_ro(file);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT url, status_code, crawl_depth FROM urls WHERE discovered_via <> 'robots_txt'",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn count(file: &Path, sql: &str) -> i64 {
    open_ro(file)
        .conn()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

/// Ohne Antwort gespeicherte URLs des Ausfallhosts.
fn unanswered(file: &Path) -> i64 {
    count(
        file,
        "SELECT COUNT(*) FROM urls WHERE state = 'done' AND status_code = 0 AND url LIKE 'http://down.site.test/%'",
    )
}

fn meta(file: &Path, key: &str) -> String {
    open_ro(file).get_meta(key).unwrap().unwrap_or_default()
}

fn events(file: &Path) -> Vec<(String, String)> {
    let file = open_ro(file);
    let mut stmt = file
        .conn()
        .prepare("SELECT code, message FROM crawl_events WHERE code LIKE 'host\\_%' ESCAPE '\\' ORDER BY id")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

fn codes(file: &Path) -> Vec<String> {
    events(file).into_iter().map(|(code, _)| code).collect()
}

async fn undisturbed() -> BTreeSet<(String, Option<i64>, Option<i64>)> {
    let (_, summary, file, _dir) = launch(config(), None).await.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert!(codes(&file).is_empty());
    let all = result(&file);
    let down = all.iter().filter(|(u, ..)| u.contains(DOWN));
    assert_eq!(down.count(), DOWN_URLS);
    all
}

/// Abstand mit Spielraum für den echten Writer-Thread.
#[track_caller]
fn assert_gap(from: Duration, to: Duration, expected_s: u64) {
    let gap = (to - from).as_secs_f64();
    let expected = expected_s as f64;
    assert!(
        (expected - 0.5..expected + 10.0).contains(&gap),
        "{gap} s statt {expected} s"
    );
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_silent_host_is_paused_without_error_rows_while_the_other_host_goes_on() {
    for mode in [Mode::Refuse, Mode::Hang] {
        let outage = Outage {
            mode,
            ..Outage::of_down(None)
        };
        let run = launch(config(), Some(outage)).await;
        let p = run.paused().await;
        let at = run.net.now();
        let host = &p.paused_hosts[0];
        assert_eq!(host.host, DOWN);
        assert!(host.since_s >= 60, "{host:?}");
        assert!(host.next_check_s.is_some_and(|s| s <= 30), "{host:?}");
        assert!(!p.waiting_for_hosts, "site.test läuft noch");

        // Eine hängende Verbindung wird wiederholt (CRAWL-097); als Fehlschlag zählt die URL. Höchstens `min_failures` +
        // Threads, dazu in 60 s sechs einzelne Nachfragen unter Verdacht (Einzelheit 10).
        let failed = run.net.requests(DOWN).into_iter().filter(|r| !r.2);
        let failed = failed.map(|(url, ..)| url).collect::<BTreeSet<_>>().len();
        assert!((5..=15).contains(&failed), "{failed} Fehlschläge");

        // Erst Prüfabrufe, sonst nichts; der andere Host wird weiter abgerufen.
        run.until("nur noch wartende Hosts", |p| p.waiting_for_hosts)
            .await;
        let elapsed = (run.net.now() - at).as_secs();
        let probes = run.net.since(DOWN, at).len();
        assert!(probes <= 1 + (elapsed / 30) as usize, "{probes} Prüfabrufe");
        assert!(run.net.since(HOST, at).len() >= 5);
        // Hängende Verbindungen schlagen so langsam fehl, dass die ersten vor der Mindestzahl aus dem Fenster fallen.
        let early = if mode == Mode::Hang { 0..5 } else { 0..1 };
        assert!(early.contains(&unanswered(&run.file)));

        run.handle.stop();
        let (_, _, file, _dir) = run.finish().await;
        assert!(early.contains(&unanswered(&file)), "auch nach dem Stoppen");
        assert_eq!(codes(&file), ["host_paused"]);
        // 10 beantwortete von den bis dahin bekannten Adressen; alle übrigen stehen noch in der Warteschlange.
        let open = "SELECT COUNT(*) FROM urls u WHERE u.state = 'queued' AND url LIKE 'http://down.site.test/%'";
        let queued = count(&file, open);
        assert!(queued > 9, "{queued}");
        assert_eq!(
            count(&file, "SELECT COUNT(DISTINCT url_id) FROM queue"),
            queued
        );
    }
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn probes_after_30_60_and_120_seconds_end_the_pause_and_the_result_is_complete() {
    let expected = undisturbed().await;
    let outage = Outage::of_down(Some(Duration::from_secs(180)));
    let run = launch(config(), Some(outage)).await;
    run.paused().await;
    let at = run.net.now();
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    let after = net.since(DOWN, at);
    assert_gap(at, after[0], 30);
    assert_gap(after[0], after[1], 60);
    assert_gap(after[1], after[2], 120);
    // Danach beginnt der Host langsam: ein Abruf nach dem anderen mit mindestens 1 s Abstand.
    for pair in after[2..6].windows(2) {
        assert!(pair[1] - pair[0] >= Duration::from_millis(990), "{after:?}");
    }
    assert_eq!(result(&file), expected);
    let events = events(&file);
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
    for (_, message) in &events {
        assert!(message.starts_with("Host down.site.test: "), "{message}");
        assert!(message.contains(" s"), "Dauer: {message}");
    }
    assert_eq!(meta(&file, "hosts_given_up"), "0");
}

// spec: CRAWL-149
// spec: CRAWL-096
#[tokio::test(start_paused = true)]
async fn a_host_that_answers_503_is_not_paused() {
    let outage = Outage {
        mode: Mode::Unavailable,
        ..Outage::of_down(None)
    };
    let run = launch(config(), Some(outage)).await;
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert!(codes(&file).is_empty());
    let sql = "SELECT COUNT(*) FROM urls WHERE status_code = 503";
    assert!(count(&file, sql) >= 10);
}

// spec: CRAWL-149
// spec: CRAWL-126
#[tokio::test(start_paused = true)]
async fn without_any_answering_host_the_crawl_waits_saved_and_continues_by_itself() {
    let expected = undisturbed().await;
    let outage = Outage {
        hosts: &[DOWN, HOST],
        after: 14,
        ..Outage::of_down(Some(Duration::from_secs(200)))
    };
    let run = launch(config(), Some(outage)).await;
    let p = run.until("Crawl-Pause", |p| p.waiting_for_hosts).await;
    assert_eq!(p.state, CrawlState::Running, "der Prozess prüft weiter");
    // `site.test` hat nur eine offene URL und erreicht die Mindestzahl nicht; sie wartet trotzdem mit.
    let waiting = p.paused_hosts.iter().map(|h| h.waiting).sum::<u64>();
    assert_eq!((p.paused_hosts.len(), waiting + 1), (1, p.queued));
    // Zwischen zwei Prüfabrufen steht die Datei wie nach einer Pause.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(meta(&run.file, "state"), "Paused");
    assert_eq!(meta(&run.file, "pause_reason"), "no_response");
    assert!(!meta(&run.file, "paused_at").is_empty());
    let queued = "SELECT COUNT(DISTINCT url_id) FROM queue";
    assert_eq!(count(&run.file, queued), p.queued as i64);
    assert_eq!(unanswered(&run.file), 0);

    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(result(&file), expected);
    assert_eq!(meta(&file, "state"), "Completed");
    assert_eq!(meta(&file, "pause_reason"), "");
    assert!(meta(&file, "paused_total_ms").parse::<u64>().unwrap() > 60_000);
}

/// Alle Hosts fallen für `lasts` aus; schon der erste Fehlschlag zählt, damit beide pausieren.
fn total_outage(lasts: u64) -> (CrawlConfig, Outage) {
    let mut cfg = config();
    cfg.speed.unresponsive.min_failures = 1;
    let outage = Outage {
        hosts: &[DOWN, HOST],
        after: 14,
        ..Outage::of_down(Some(Duration::from_secs(lasts)))
    };
    (cfg, outage)
}

/// Annahme von Anforderungen für den Lauf; kehrt zurück, sobald sie in der Datei gemeldet ist. Ihr Thread rechnet in
/// echter Zeit, die simulierte Uhr steht so lange.
fn listen(run: &Run) -> (Listener, os_model::CrawlId) {
    let id = open_ro(&run.file).meta().unwrap().crawl_id;
    let clock = Arc::new(os_model::SystemClock);
    let listener = Listener::start(&run.file, id, clock, |_| {}).unwrap();
    let reported = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        meta(&run.file, "control") == "1"
    });
    assert!(reported, "Steuerkanal nicht gemeldet");
    (listener, id)
}

// Ohne „Fortsetzen“: Der Host erholt sich, der Lauf geht von selbst weiter und gibt den Crawl am Ende frei.
// spec: OUT-286
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_controllable_crawl_waiting_for_hosts_recovers_without_a_request() {
    let expected = undisturbed().await;
    let (cfg, outage) = total_outage(200);
    let run = launch(cfg, Some(outage)).await;
    run.until("erste Seiten", |p| p.crawled >= 3).await;
    let (listener, id) = listen(&run);
    run.until("Crawl-Pause", |p| p.waiting_for_hosts).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(meta(&run.file, "state"), "Paused");
    assert!(
        waits(&run.file, &id).unwrap(),
        "für andere Prozesse wartend"
    );
    // Die Engine läuft: Im selben Prozess fasst niemand sonst den Crawl an.
    let refused = os_engine::lifecycle::stop_unowned(&run.file, &deps()).unwrap_err();
    assert!(refused.to_string().contains("läuft noch"), "{refused}");
    // Mindestens ein Durchgang der Annahme fällt in die Pause: Er lässt Zustand und Besitzer stehen.
    std::thread::sleep(Duration::from_millis(1_200));
    assert_eq!(meta(&run.file, "state"), "Paused");
    assert_eq!(meta(&run.file, "owner_pid"), std::process::id().to_string());

    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(result(&file), expected);
    assert!(!waits(&file, &id).unwrap());
    drop(listener);
    for key in ["owner_pid", "control", "pause_reason"] {
        assert_eq!(meta(&file, key), "", "{key}");
    }
}

// spec: OUT-286
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_resume_request_lifts_the_pause_of_every_host() {
    let expected = undisturbed().await;
    let (mut cfg, outage) = total_outage(300);
    cfg.speed.unresponsive.auto_resume = false;
    let run = launch(cfg, Some(outage)).await;
    let p = run.until("Crawl-Pause", |p| p.waiting_for_hosts).await;
    assert_eq!(p.paused_hosts.len(), 2);
    let at = run.net.now();
    tokio::time::sleep(Duration::from_secs(600)).await;
    for host in [DOWN, HOST] {
        assert!(run.net.since(host, at).is_empty(), "{host}: kein Abruf");
    }
    assert!(run.handle.resume_request());
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(result(&file), expected);
    let codes = codes(&file);
    let resumed = codes.iter().filter(|c| *c == "host_resumed").count();
    assert_eq!((codes.len(), resumed), (4, 2), "{codes:?}");
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn without_auto_resume_only_the_user_ends_the_pause() {
    let expected = undisturbed().await;
    let mut cfg = config();
    cfg.speed.unresponsive.auto_resume = false;
    let outage = Outage::of_down(Some(Duration::from_secs(180)));
    let run = launch(cfg, Some(outage)).await;
    let p = run.paused().await;
    assert_eq!(p.paused_hosts[0].next_check_s, None);
    let at = run.net.now();
    tokio::time::sleep(Duration::from_secs(1200)).await;
    assert!(run.net.since(DOWN, at).is_empty(), "keine Prüfabrufe");
    run.handle.host_action(DOWN, HostAction::Resume);
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(result(&file), expected);
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn check_now_probes_at_once() {
    let mut cfg = config();
    cfg.speed.unresponsive.auto_resume = false;
    let run = launch(cfg, Some(Outage::of_down(None))).await;
    run.paused().await;
    let at = run.net.now();
    run.handle.host_action(DOWN, HostAction::Check);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(run.net.since(DOWN, at).len(), 1, "genau ein Prüfabruf");
    assert_eq!(run.handle.progress().paused_hosts.len(), 1);
    run.handle.stop();
    run.finish().await;
}

// spec: CRAWL-149
// spec: CRAWL-154
#[tokio::test(start_paused = true)]
async fn a_host_is_given_up_after_the_maximum_pause_or_on_request() {
    for by_user in [false, true] {
        let mut cfg = config();
        cfg.speed.unresponsive.max_pause_min = if by_user { 0 } else { 5 };
        let run = launch(cfg, Some(Outage::of_down(None))).await;
        run.paused().await;
        let at = run.net.now();
        if by_user {
            run.handle.host_action(DOWN, HostAction::GiveUp);
        }
        let (net, summary, file, _dir) = run.finish().await;
        assert_eq!(summary.state, CrawlState::Completed);
        assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
        let probes = net.since(DOWN, at);
        assert_eq!(
            probes.len(),
            if by_user { 0 } else { 3 },
            "nach 30, 90, 210 s"
        );
        assert_eq!(codes(&file), ["host_paused", "host_abandoned"]);

        // Alle bekannten Adressen des Hosts sind abgeschlossen; was nicht antwortete, hat einen Statustext.
        let down =
            "FROM urls WHERE url LIKE 'http://down.site.test/%' AND discovered_via <> 'robots_txt'";
        assert_eq!(
            count(
                &file,
                &format!("SELECT COUNT(*) {down} AND state <> 'done'")
            ),
            0
        );
        let texts = "AND status IN ('Connection Refused', 'Connection Error')";
        let lost = count(&file, &format!("SELECT COUNT(*) {down} {texts}"));
        assert_eq!(lost, unanswered(&file));
        assert_eq!(lost, count(&file, &format!("SELECT COUNT(*) {down}")) - 10);
        assert_eq!(meta(&file, "hosts_given_up"), "1");
        assert_eq!(count(&file, "SELECT COUNT(*) FROM queue"), 0);
    }
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn switched_off_every_request_ends_as_no_response() {
    let mut cfg = config();
    cfg.speed.unresponsive.enabled = false;
    let run = launch(cfg, Some(Outage::of_down(None))).await;
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert!(codes(&file).is_empty());
    let failed = net.requests(DOWN).iter().filter(|r| !r.2).count();
    assert!(failed > 9);
    assert_eq!(unanswered(&file), failed as i64);
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn too_few_failures_are_stored_without_waiting() {
    let outage = Outage {
        after: DOWN_URLS - 3,
        ..Outage::of_down(None)
    };
    let run = launch(config(), Some(outage)).await;
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert!(codes(&file).is_empty());
    assert_eq!(unanswered(&file), 3);
}

/// Statuscodes der vier fremden Einzelhosts.
fn singles(file: &Path) -> Vec<i64> {
    let file = open_ro(file);
    let mut stmt = file
        .conn()
        .prepare("SELECT status_code FROM urls WHERE url LIKE 'http://tot-%' AND state = 'done'")
        .unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

const SINGLES: &[&str] = &["tot-1.test", "tot-2.test", "tot-3.test", "tot-4.test"];

/// Ohne robots.txt: Sonst endeten tote fremde Hosts schon als „robots.txt nicht erreichbar“.
fn config_ignoring_robots() -> CrawlConfig {
    let mut cfg = config();
    cfg.robots.mode = os_model::RobotsMode::Ignore;
    cfg
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn dead_single_hosts_are_stored_after_the_window_while_the_crawl_runs() {
    let outage = Outage {
        hosts: SINGLES,
        after: 0,
        ..Outage::of_down(None)
    };
    let run = launch_at(config_ignoring_robots(), Some(outage), "/tot.html").await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(singles(&run.file).is_empty(), "noch im Fenster");
    tokio::time::sleep(Duration::from_secs(50)).await;
    // Der Writer sammelt nach echter Zeit; die simulierte Uhr steht hier so lange.
    let written = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        singles(&run.file) == [0, 0, 0, 0]
    });
    assert!(written, "{:?}", singles(&run.file));
    assert!(!run.handle.is_finished(), "site.test läuft noch");
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    assert!(codes(&file).is_empty());
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn single_hosts_wait_for_the_end_of_an_outage_and_are_tried_again() {
    let outage = Outage {
        hosts: &[DOWN, "tot-1.test", "tot-2.test", "tot-3.test", "tot-4.test"],
        after: 1,
        ..Outage::of_down(Some(Duration::from_secs(150)))
    };
    let run = launch_at(config_ignoring_robots(), Some(outage), "/tot.html").await;
    run.paused().await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(singles(&run.file).is_empty(), "warten auf den anderen Host");
    let (net, _, file, _dir) = run.finish().await;
    assert_eq!(singles(&file), [404; 4], "neu versucht und beantwortet");
    for host in SINGLES {
        assert_eq!(net.requests(host).len(), 2, "{host}");
    }
    assert_eq!(unanswered(&file), 0);
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_slowly_failing_host_is_paused_although_its_first_failures_are_stored() {
    let mut cfg = config();
    cfg.speed.threads = 1;
    let outage = Outage {
        mode: Mode::Hang,
        ..Outage::of_down(None)
    };
    let run = launch(cfg, Some(outage)).await;
    run.paused().await;
    let failed = run.net.requests(DOWN).into_iter().filter(|r| !r.2);
    let urls: Vec<_> = failed.map(|(_, at, _)| at).collect();
    // Fünf Fehlschläge brauchten länger als das Fenster von 60 s.
    assert!(urls[urls.len() - 1] - urls[0] > Duration::from_secs(60));
    run.handle.stop();
    let (_, _, file, _dir) = run.finish().await;
    let stored = unanswered(&file);
    assert!((1..5).contains(&stored), "{stored} gespeichert");
    assert_eq!(codes(&file), ["host_paused"]);
}

/// Erster und letzter Abruf eines Hosts.
fn span(net: &Net, host: &str) -> (Duration, Duration) {
    let times = net.since(host, Duration::ZERO);
    (times[0], times[times.len() - 1])
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_dead_external_host_is_given_up_at_detection() {
    // Hängende Verbindungen zählen erst nach ihren Wiederholungen: Dort ist die Mindestzahl später erreicht als das Fenster.
    for (mode, last_at, at_most) in [(Mode::Refuse, 61, 75), (Mode::Hang, 180, 240)] {
        let outage = Outage {
            hosts: &["tot-1.test"],
            after: 0,
            lasts: None,
            mode,
        };
        let run = launch_at(config_ignoring_robots(), Some(outage), "/fremd.html").await;
        run.until("alle URLs fertig", |p| p.crawled > 10 && p.queued == 0)
            .await;
        // Vor dem Abschluss gemessen: Auf den echten Writer-Thread wartet die simulierte Uhr nicht.
        let done = run.net.now();
        let (net, summary, file, _dir) = run.finish().await;
        let (first, last) = span(&net, "tot-1.test");
        // Zehn Seiten zu 5 s: `site.test` ist fertig, bevor der tote Host erkannt ist; der Crawl endet mit der Erkennung.
        assert!(
            last - first < Duration::from_secs(last_at),
            "{first:?} {last:?}"
        );
        assert!(done - first < Duration::from_secs(at_most), "{done:?}");
        assert_eq!(summary.state, CrawlState::Completed);
        assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
        assert_eq!(codes(&file), ["host_abandoned"]);
        let message = &events(&file)[0].1;
        let begin = "Host tot-1.test: antwortet seit ";
        assert!(message.starts_with(begin), "{message}");
        assert!(!message.contains("Pause"), "{message}");
        assert_eq!(singles(&file), [0; 8]);
        // Nur interne Hosts zählen als aufgegeben (CRAWL-154).
        assert_eq!(meta(&file, "hosts_given_up"), "0");
        assert_eq!(count(&file, "SELECT COUNT(*) FROM queue"), 0);
    }
}

// Der fremde Host war nie erreichbar, aber seit seinem ersten Fehlschlag antwortet auch sonst niemand.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn an_outage_of_every_host_pauses_a_never_reached_external_host() {
    let outage = Outage {
        hosts: &[HOST, "tot-1.test"],
        after: 1,
        lasts: Some(Duration::from_secs(200)),
        mode: Mode::Refuse,
    };
    let mut cfg = config_ignoring_robots();
    cfg.speed.unresponsive.min_failures = 1;
    let run = launch_at(cfg, Some(outage), "/fremd.html").await;
    let p = run.until("Crawl-Pause", |p| p.waiting_for_hosts).await;
    let hosts: Vec<_> = p.paused_hosts.iter().map(|h| h.host.as_str()).collect();
    assert_eq!(hosts, [HOST, "tot-1.test"]);
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Completed);
    let codes = codes(&file);
    assert!(!codes.contains(&"host_abandoned".to_string()), "{codes:?}");
    assert_eq!(singles(&file), [404; 8], "neu versucht und beantwortet");
}

// Ein externer Host mit früherer Antwort und ein interner ohne jede Antwort pausieren.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn an_answered_external_and_a_never_reached_internal_host_are_paused() {
    let external = |after| Outage {
        hosts: &["tot-1.test"],
        after,
        ..Outage::of_down(None)
    };
    let internal = Outage {
        after: 0,
        ..Outage::of_down(None)
    };
    let mut few = config_ignoring_robots();
    few.speed.unresponsive.min_failures = 1;
    for (cfg, outage, start) in [
        (config_ignoring_robots(), external(1), "/fremd.html"),
        (few, internal, "/"),
    ] {
        let host = outage.hosts[0];
        let run = launch_at(cfg, Some(outage), start).await;
        let p = run.paused().await;
        assert_eq!(p.paused_hosts[0].host, host);
        run.handle.stop();
        let (_, _, file, _dir) = run.finish().await;
        assert_eq!(codes(&file), ["host_paused"], "{host}");
    }
}

/// Adressen `/tot-*` ohne Antwort in der Datei.
fn dead_rows(file: &Path) -> i64 {
    count(
        file,
        "SELECT COUNT(*) FROM urls WHERE state = 'done' AND status_code = 0 AND url LIKE 'http://site.test/tot-%'",
    )
}

fn without_retries() -> CrawlConfig {
    let mut cfg = config();
    cfg.http.retries_network = 0;
    cfg
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn five_dead_urls_at_the_end_of_a_healthy_host_cost_one_probe() {
    let run = launch_at(without_retries(), None, "/tote-am-ende.html").await;
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
    assert_eq!(dead_rows(&file), 5);
    let requests = net.requests(HOST);
    let of = |path: &str| requests.iter().filter(|r| r.0.ends_with(path)).count();
    assert_eq!(of("/tote-am-ende.html"), 2, "einmal zum Prüfen");
    for n in 1..=5 {
        assert_eq!(of(&format!("/tot-{n:02}")), 2, "genau ein weiterer Versuch");
    }
    assert_eq!(requests.len(), 12);
    // 5 s Startseite, 60 s Erkennung, 30 s bis zum Prüfabruf (5 s), dann je 1 s Abstand.
    let last = requests[11].1;
    assert!(last < Duration::from_secs(115), "{last:?}");
    // Der Prüfabruf hinterlässt keine zweite Zeile und zählt nicht.
    assert_eq!(result(&file).len(), 6);
    assert_eq!(count(&file, "SELECT COUNT(*) FROM queue"), 0);
}

// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_probe_finds_the_living_urls_behind_dead_ones() {
    let run = launch_at(without_retries(), None, "/tote-vorn.html").await;
    let p = run.paused().await;
    assert_eq!(p.paused_hosts[0].host, HOST);
    let at = run.net.now();
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert!(!codes(&file).contains(&"host_abandoned".to_string()));
    assert_eq!(dead_rows(&file), 14);
    let living = "SELECT COUNT(*) FROM urls WHERE status_code = 200 AND url LIKE '%/seite-%'";
    // Nur `seite-26` ist verlinkt; über die Startseite findet sie alle anderen.
    assert_eq!(count(&file, living), 30);
    let requests = net.requests(HOST);
    let of = |path: &str| requests.iter().filter(|r| r.0.contains(path)).count();
    assert_eq!(of("/seite-26"), 1, "die lebende URL hinter den toten");
    let found = requests.iter().find(|r| r.0.contains("/seite-")).unwrap().1;
    assert!(found - at < Duration::from_secs(100), "{found:?}");
}

/// Pfade der Abrufe an [`HOST`] nach `at`, mit Abstand zu `at` in Sekunden.
fn asked_after(net: &Net, at: Duration) -> Vec<(String, u64)> {
    let requests = net.requests(HOST).into_iter().filter(|r| r.1 > at);
    requests
        .map(|(u, t, _)| {
            let path = u.trim_start_matches("http://site.test").to_string();
            (path, (t - at + Duration::from_millis(500)).as_secs())
        })
        .collect()
}

// Punkt 4: Der zweite Prüfabruf trifft eine beantwortete URL; keine Pause dauert bis zur Höchstdauer.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn thirty_dead_untried_urls_do_not_give_up_a_healthy_host() {
    let run = launch_at(without_retries(), None, "/tote-viele.html").await;
    run.paused().await;
    let at = run.net.now();
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    let codes = codes(&file);
    assert!(!codes.contains(&"host_abandoned".to_string()), "{codes:?}");
    assert_eq!(dead_rows(&file), 30);
    assert_eq!(result(&file).len(), 32);
    let asked = asked_after(&net, at);
    assert!(asked[0].0.starts_with("/tot-"), "{asked:?}");
    assert_eq!(asked[1].0, "/blatt.html", "{asked:?}");
    assert!((89..=92).contains(&asked[1].1), "{asked:?}");
    let last = net.requests(HOST).last().unwrap().1;
    assert!(last < Duration::from_secs(12 * 60), "{last:?} {codes:?}");
}

// Punkt 5: Ist die zuletzt beantwortete URL inzwischen tot, ist beim nächsten Mal die davor an der Reihe.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_dead_answered_url_gives_way_to_the_next_one() {
    let run = launch_at(without_retries(), None, "/tote-viele.html").await;
    run.paused().await;
    let at = run.net.now();
    let dead = "/blatt.html".to_string();
    run.net.state.lock().unwrap().dead.insert(dead);
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert!(!codes(&file).contains(&"host_abandoned".to_string()));
    let asked = asked_after(&net, at);
    assert!(asked[0].0.starts_with("/tot-") && asked[2].0.starts_with("/tot-"));
    assert_eq!(asked[1].0, "/blatt.html", "{asked:?}");
    assert_eq!(asked[3].0, "/tote-viele.html", "{asked:?}");
    assert_eq!(dead_rows(&file), 30);
    // Die gespeicherte Antwort der inzwischen toten Seite bleibt.
    let kept = "SELECT status_code FROM urls WHERE url LIKE '%/blatt.html'";
    assert_eq!(count(&file, kept), 200);
}

// Punkt 5: Nach dem Fortsetzen in einem neuen Prozess kennt nur die Crawl-Datei beantwortete URLs.
// spec: CRAWL-149
// spec: CRAWL-126
#[tokio::test(start_paused = true)]
async fn a_resumed_crawl_with_only_dead_urls_probes_an_answered_url_of_the_file() {
    let run = launch_at(without_retries(), None, "/tote-am-ende.html").await;
    run.paused().await;
    run.handle.pause();
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.state, CrawlState::Paused);
    let at = net.now();
    let mut deps = deps();
    deps.clock = TokioClock::new();
    let handle = resume_crawl(Arc::clone(&net), file.clone(), None, deps)
        .await
        .unwrap();
    pace_clock(&handle);
    let summary = handle.wait().await.unwrap();
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(dead_rows(&file), 5);
    let codes = codes(&file);
    assert!(!codes.contains(&"host_abandoned".to_string()), "{codes:?}");
    let asked = asked_after(&net, at);
    let known: Vec<_> = asked.iter().filter(|a| !a.0.starts_with("/tot-")).collect();
    assert_eq!(known.len(), 1, "{asked:?}");
    assert_eq!(known[0].0, "/tote-am-ende.html");
    // 60 s Erkennung, 30 s bis zum Prüfabruf, dann je 1 s Abstand.
    assert!(asked.last().unwrap().1 < 115, "{asked:?}");
    assert_eq!(result(&file).len(), 6);
}

// Punkt 7: Nach der ersten Pause entscheidet je Verdacht eine Gegenprobe; Hunderte tote URLs kosten genau eine Pause.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn hundreds_of_dead_urls_cost_a_single_pause() {
    let run = launch_at(without_retries(), None, "/tote-hunderte.html").await;
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
    assert_eq!(dead_rows(&file), HUNDREDS);
    // Die Gegenproben hinterlassen keine Zeile und zählen nicht.
    assert_eq!(result(&file).len() as i64, HUNDREDS + 1);
    assert_eq!(summary.crawled as i64, HUNDREDS + 1);
    let requests = net.requests(HOST);
    let known = requests.iter().filter(|r| r.0.contains("/tote-")).count();
    assert!((20..=62).contains(&known), "{known} Gegenproben");
    // Punkt 9: Nach der ersten beantworteten Gegenprobe (Startseite, Prüfabruf, Gegenprobe) kein Abstand von 1 s mehr.
    let page = |r: &(String, Duration, bool)| r.0.contains("/tote-");
    let (first, _) = requests
        .iter()
        .enumerate()
        .filter(|(_, r)| page(r))
        .nth(2)
        .unwrap();
    let after = &requests[first + 1..];
    let slow = after
        .windows(2)
        .filter(|p| !page(&p[0]) && !page(&p[1]) && p[1].1 - p[0].1 >= Duration::from_millis(900));
    assert_eq!(slow.count(), 0);
    // Die erste Gegenprobe folgt dem fünften neuen Fehlschlag sofort; davor gilt höchstens zweimal der Abstand von 1 s.
    let wait = requests[first].1 - requests[first - 1].1;
    assert!(wait <= Duration::from_millis(2_100), "{wait:?}");
    assert!(after.len() > 250, "{}", after.len());
    // Erkennung und Prüfabrufe 150 s, Neustart mit 1 s Abstand unter 30 s, dann rund 60 Gegenproben zu 1 s.
    let last = requests.last().unwrap().1;
    assert!(last < Duration::from_secs(5 * 60), "{last:?}");
}

// Punkt 7: Bleibt die Gegenprobe ohne Antwort, folgen Erkennung über das Fenster und Pause.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn a_real_outage_after_dead_urls_is_still_detected() {
    let run = launch_at(without_retries(), None, "/tote-hunderte.html").await;
    run.paused().await;
    run.until("Pause vorbei", |p| p.paused_hosts.is_empty())
        .await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    run.net.state.lock().unwrap().down = true;
    let at = run.net.now();
    let p = run.paused().await;
    let waited = run.net.now() - at;
    assert!(p.paused_hosts[0].since_s >= 60);
    assert!((50..=75).contains(&waited.as_secs()), "{waited:?}");
    let known = asked_after(&run.net, at);
    let known = known.iter().filter(|r| r.0.contains("/tote-")).count();
    assert_eq!(known, 1, "eine Gegenprobe bis zur Pause");
    run.net.state.lock().unwrap().down = false;
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    let twice = ["host_paused", "host_resumed", "host_paused", "host_resumed"];
    assert_eq!(codes(&file), twice);
    assert_eq!(dead_rows(&file), HUNDREDS);
}

// Punkte 6 und 7: Ohne automatische Wiederaufnahme gilt die Gegenprobe, sobald „Jetzt prüfen“ eine Pause so beendet hat.
// spec: CRAWL-149
#[tokio::test(start_paused = true)]
async fn check_now_by_hand_also_leaves_only_one_pause() {
    let mut cfg = without_retries();
    cfg.speed.unresponsive.auto_resume = false;
    let run = launch_at(cfg, None, "/tote-hunderte.html").await;
    run.paused().await;
    let at = run.net.now();
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert!(asked_after(&run.net, at).is_empty(), "keine Prüfabrufe");
    run.handle.host_action(HOST, HostAction::Check);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let asked = asked_after(&run.net, at);
    assert!(
        asked.len() == 1 && asked[0].0.starts_with("/tot-"),
        "{asked:?}"
    );
    assert!(!run.handle.progress().paused_hosts.is_empty());
    run.handle.host_action(HOST, HostAction::Check);
    let (_, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
    assert_eq!(dead_rows(&file), HUNDREDS);
}

// Punkte 7 und 9: Wer auf den Abstand wartet und zurückgestellt wird, belegt keinen Startplatz; es bremst nur die URL-Rate.
// spec: CRAWL-149
// spec: CRAWL-113
#[tokio::test(start_paused = true)]
async fn urls_held_back_for_a_counter_probe_take_no_start_slot() {
    let mut cfg = without_retries();
    cfg.speed.threads = 8;
    cfg.speed.max_urls_per_sec = Some(0.5);
    let run = launch_at(cfg, None, "/tote-hunderte.html").await;
    let (net, summary, file, _dir) = run.finish().await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(codes(&file), ["host_paused", "host_resumed"]);
    assert_eq!(dead_rows(&file), HUNDREDS);
    let requests = net.requests(HOST);
    let known = requests.iter().enumerate();
    let mut known = known.filter(|(_, r)| r.0.contains("/tote-"));
    // Startseite, Prüfabruf, erste Gegenprobe.
    let (first, _) = known.nth(2).unwrap();
    let after = &requests[first..];
    assert!(after.len() > 250, "{}", after.len());
    for pair in after.windows(2) {
        let gap = (pair[1].1 - pair[0].1).as_millis();
        assert!((1_990..=2_200).contains(&gap), "{gap} ms: {pair:?}");
    }
}
