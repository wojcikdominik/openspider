//! Unabhängige Abnahme zu CRAWL-130, Nachtrag 28.12.2026 „Crawl wird abgeschlossen“ (dazu AGENT-020: Der Endzustand
//! erscheint erst, wenn er in der Datei steht). Erwartungen allein aus der Spec:
//! - `finishing` ist `true` vom Ende des letzten Abrufs bis zum Endzustand, auch nach Stopp oder erreichtem Limit.
//! - Beim Pausieren und im Endzustand ist es `false`; `state` bleibt solange `running`.
//! - Zusatzfeld mit Standard `false`; die Pflichtfelder bleiben unverändert.
//!
//! Die Tests halten den letzten Abruf und den letzten Schreibaufruf an. [`guard`] ist nur ein Wartepunkt gegen Hänger;
//! keine Erwartung hängt an einer gemessenen Dauer.

#[path = "lifecycle_support.rs"]
mod support;

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_engine::crawl::PROGRESS_INTERVAL;
use os_engine::progress::ProgressTracker;
use os_engine::testing::{SimFetcher, SimSite};
use os_engine::{
    resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, CrawlSummary, EngineDeps,
};
use os_fetch::{Fetch, FetchRequest, FetchResult};
use os_model::{CrawlConfig, CrawlState, EndReason, Progress, Timestamp, WriteBatch};
use os_store::{CrawlSink, SqliteSink, StorageProfile, StoreError};
use support::{crawl_file_in, deps, open_ro};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::{watch, Semaphore};

/// Wartet höchstens zwei Minuten (Schutz gegen Hänger, kein Zeitbudget).
async fn guard<T>(what: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(120), future)
        .await
        .unwrap_or_else(|_| panic!("vergeblich gewartet: {what}"))
}

/// Lässt der Engine Zeit für mehrere Fortschrittsmeldungen.
async fn some_reports() {
    tokio::time::sleep(PROGRESS_INTERVAL * 4).await;
}

fn page(path: &str) -> String {
    format!("https://site.test{path}")
}

/// Startseite mit Links auf `/a`, `/b` und `/c` (in dieser Reihenfolge), alle ohne weitere Links.
fn four_pages() -> SimSite {
    let leaf = |n: &str| format!("<html><head><title>{n}</title></head><body>{n}</body></html>");
    SimSite::new()
        .page(
            &page("/"),
            "<html><head><title>Start</title></head><body>\
             <a href=\"/a\">a</a> <a href=\"/b\">b</a> <a href=\"/c\">c</a></body></html>",
        )
        .page(&page("/a"), &leaf("a"))
        .page(&page("/b"), &leaf("b"))
        .page(&page("/c"), &leaf("c"))
}

/// Abrufer, der eine URL anhält, bis der Test sie freigibt.
struct GatedFetcher {
    inner: Arc<SimFetcher>,
    gate: String,
    reached: UnboundedSender<()>,
    release: Arc<Semaphore>,
}

impl Fetch for GatedFetcher {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            if req.url.as_str() == self.gate {
                let _ = self.reached.send(());
                let _permit = self.release.acquire().await;
            }
            self.inner.fetch(req).await
        })
    }
}

/// Angehaltener Abruf aus Sicht des Tests.
struct FetchGate {
    reached: UnboundedReceiver<()>,
    release: Arc<Semaphore>,
}

impl FetchGate {
    async fn wait(&mut self) {
        guard("der angehaltene Abruf", self.reached.recv())
            .await
            .expect("der angehaltene Abruf beginnt");
    }

    fn open(&self) {
        self.release.add_permits(1);
    }
}

fn gated(inner: Arc<SimFetcher>, path: &str) -> (Arc<GatedFetcher>, FetchGate) {
    let (tx, reached) = unbounded_channel();
    let release = Arc::new(Semaphore::new(0));
    let fetcher = Arc::new(GatedFetcher {
        inner,
        gate: page(path),
        reached: tx,
        release: release.clone(),
    });
    (fetcher, FetchGate { reached, release })
}

/// Hält den Schreibaufruf an, der den Zustand `hold` in die Datei bringt.
struct HeldSink {
    inner: SqliteSink,
    hold: CrawlState,
    reached: UnboundedSender<()>,
    release: Arc<Mutex<std::sync::mpsc::Receiver<()>>>,
}

impl CrawlSink for HeldSink {
    fn write(&mut self, batch: WriteBatch) -> Result<(), StoreError> {
        let held = batch
            .meta
            .iter()
            .any(|(key, value)| key == "state" && value == self.hold.as_str());
        if held {
            let _ = self.reached.send(());
            // Endet auch, wenn der Test vorher scheitert und den Absender freigibt.
            let _ = self.release.lock().unwrap().recv();
        }
        self.inner.write(batch)
    }

    fn checkpoint(&mut self) -> Result<(), StoreError> {
        self.inner.checkpoint()
    }

    fn durable(&mut self) -> Result<(), StoreError> {
        self.inner.durable()
    }
}

/// Angehaltener Schreibaufruf aus Sicht des Tests.
struct WriteGate {
    reached: UnboundedReceiver<()>,
    release: std::sync::mpsc::Sender<()>,
}

impl WriteGate {
    async fn wait(&mut self) {
        guard("der angehaltene Schreibaufruf", self.reached.recv())
            .await
            .expect("der angehaltene Schreibaufruf beginnt");
    }

    fn open(&self) {
        self.release.send(()).unwrap();
    }
}

fn held_deps(hold: CrawlState) -> (EngineDeps, WriteGate) {
    let (tx, reached) = unbounded_channel();
    let (release, rx) = std::sync::mpsc::channel();
    let rx = Arc::new(Mutex::new(rx));
    let mut d = deps();
    d.sink_factory = Some(Arc::new(move |path: &Path, profile: StorageProfile| {
        Ok(Box::new(HeldSink {
            inner: SqliteSink::open(path, profile)?,
            hold,
            reached: tx.clone(),
            release: rx.clone(),
        }) as Box<dyn CrawlSink>)
    }));
    (d, WriteGate { reached, release })
}

fn one_thread() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg
}

async fn start<F: Fetch>(
    fetcher: Arc<F>,
    cfg: CrawlConfig,
    file: &Path,
    d: EngineDeps,
) -> CrawlHandle {
    start_crawl(
        fetcher,
        CrawlRequest {
            config: cfg,
            source: CrawlSource::Spider {
                start_url: page("/"),
            },
            file: file.to_path_buf(),
            project: "finishing".to_string(),
            name: "finishing".to_string(),
        },
        d,
    )
    .await
    .unwrap()
}

/// Zeichnet alle beobachteten Fortschrittsstände auf, bis der Lauf endet.
struct Recorder(tokio::task::JoinHandle<Vec<Progress>>);

impl Recorder {
    fn new(handle: &CrawlHandle) -> Self {
        let mut rx = handle.watch();
        Recorder(tokio::spawn(async move {
            let mut seen = vec![rx.borrow_and_update().clone()];
            while rx.changed().await.is_ok() {
                seen.push(rx.borrow_and_update().clone());
            }
            seen
        }))
    }

    async fn seen(self) -> Vec<Progress> {
        guard("das Ende der Fortschrittsmeldungen", self.0)
            .await
            .unwrap()
    }
}

async fn until(
    rx: &mut watch::Receiver<Progress>,
    what: &str,
    test: impl FnMut(&Progress) -> bool,
) -> Progress {
    guard(what, rx.wait_for(test))
        .await
        .unwrap_or_else(|_| panic!("der Lauf endet vorher: {what}"))
        .clone()
}

/// Regeln, die für jeden beobachteten Stand eines beendeten Laufs gelten.
fn assert_sequence(seen: &[Progress], summary: &CrawlSummary) {
    let mut finishing = false;
    for p in seen {
        if p.finishing {
            assert_eq!(p.state, CrawlState::Running, "{p:?}");
            assert_eq!(p.end_reason, None, "{p:?}");
            assert_eq!(p.crawled, summary.crawled, "erst nach allen Abrufen: {p:?}");
        } else if p.state == CrawlState::Running {
            assert!(!finishing, "`finishing` gilt bis zum Endzustand: {p:?}");
        }
        finishing |= p.finishing;
    }
    assert!(finishing, "`finishing` wurde gemeldet");
    let last = seen.last().unwrap();
    assert_eq!(last.state, summary.state);
    assert_eq!(last.end_reason, summary.end_reason);
    assert!(!last.finishing, "im Endzustand `false`: {last:?}");
}

/// Ab dem angehaltenen letzten Schreibaufruf: prüft die Abschlussphase, gibt frei und prüft den Endzustand.
async fn check_held_end(
    handle: CrawlHandle,
    recorder: Recorder,
    mut write: WriteGate,
    file: &Path,
    reason: EndReason,
) -> CrawlSummary {
    write.wait().await;
    let mut rx = handle.watch();
    let during = until(&mut rx, "`finishing` in der Abschlussphase", |p| {
        p.finishing
    })
    .await;
    assert_eq!(during.state, CrawlState::Running);
    assert_eq!(during.end_reason, None);
    // Solange der Schreibaufruf hängt, ändert sich daran nichts (AGENT-020: auch nicht in der Datei).
    some_reports().await;
    let later = handle.progress();
    assert!(later.finishing, "{later:?}");
    assert_eq!(later.state, CrawlState::Running);
    assert_eq!(open_ro(file).meta().unwrap().state, CrawlState::Running);

    write.open();
    let end = until(&mut rx, "der Endzustand", |p| {
        p.state != CrawlState::Running
    })
    .await;
    assert_eq!(end.state, CrawlState::Completed);
    assert_eq!(end.end_reason, Some(reason));
    assert!(!end.finishing, "{end:?}");
    let meta = open_ro(file).meta().unwrap();
    assert_eq!(meta.state, CrawlState::Completed);
    assert_eq!(meta.end_reason, Some(reason));

    let summary = guard("das Ende des Laufs", handle.wait()).await.unwrap();
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(summary.end_reason, Some(reason));
    assert_eq!(during.crawled, summary.crawled, "alle Abrufe sind gemeldet");
    assert_sequence(&recorder.seen().await, &summary);
    summary
}

// spec: CRAWL-130
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finishing_lasts_from_the_last_fetch_to_the_stored_end_state() {
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "ende.ospider");
    // `/c` ist die letzte URL.
    let (fetcher, mut last_fetch) = gated(SimFetcher::new(four_pages()), "/c");
    let (d, write) = held_deps(CrawlState::Completed);
    let handle = start(fetcher, one_thread(), &path, d).await;
    let recorder = Recorder::new(&handle);

    // Die Warteschlange ist leer, der letzte Abruf läuft aber noch: kein Abschluss.
    last_fetch.wait().await;
    until(&mut handle.watch(), "die ersten drei Abrufe", |p| {
        p.crawled == 3
    })
    .await;
    some_reports().await;
    let before = handle.progress();
    assert_eq!(before.state, CrawlState::Running);
    assert!(!before.finishing, "{before:?}");
    last_fetch.open();

    let summary = check_held_end(handle, recorder, write, &path, EndReason::QueueEmpty).await;
    assert_eq!(summary.crawled, 4);
}

// spec: CRAWL-130
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finishing_is_reported_after_a_stop_once_the_running_fetch_has_ended() {
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "stopp.ospider");
    let sim = SimFetcher::new(four_pages());
    let (fetcher, mut running) = gated(sim.clone(), "/a");
    let (d, write) = held_deps(CrawlState::Completed);
    let handle = start(fetcher, one_thread(), &path, d).await;
    let recorder = Recorder::new(&handle);

    running.wait().await;
    handle.stop();
    // Der laufende Abruf wird noch zu Ende geführt; bis dahin ist nicht der letzte Abruf fertig.
    some_reports().await;
    let before = handle.progress();
    assert_eq!(before.state, CrawlState::Running);
    assert!(!before.finishing, "{before:?}");
    running.open();

    let summary = check_held_end(handle, recorder, write, &path, EndReason::Stopped).await;
    assert_eq!(summary.crawled, 2, "Startseite und der laufende Abruf");
    assert_eq!(sim.count(&page("/b")), 0, "gestoppt vor dem Ende");
}

// spec: CRAWL-130
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finishing_is_reported_after_the_url_limit() {
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "limit.ospider");
    let mut cfg = one_thread();
    cfg.limits.max_urls = 2;
    let (d, write) = held_deps(CrawlState::Completed);
    let handle = start(SimFetcher::new(four_pages()), cfg, &path, d).await;
    let recorder = Recorder::new(&handle);

    let summary = check_held_end(handle, recorder, write, &path, EndReason::LimitReached).await;
    assert_eq!(summary.crawled, 2);
}

// spec: CRAWL-130
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pausing_never_reports_finishing_and_the_resumed_crawl_does_at_its_end() {
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "pause.ospider");
    let sim = SimFetcher::new(four_pages());
    let (fetcher, mut running) = gated(sim.clone(), "/a");
    let (d, mut write) = held_deps(CrawlState::Paused);
    let handle = start(fetcher, one_thread(), &path, d).await;
    let recorder = Recorder::new(&handle);

    running.wait().await;
    handle.pause();
    some_reports().await;
    assert!(!handle.progress().finishing, "{:?}", handle.progress());
    running.open();
    // Auch während der Pausenstand geschrieben wird, ist der Crawl nicht „wird abgeschlossen“.
    write.wait().await;
    some_reports().await;
    assert!(!handle.progress().finishing, "{:?}", handle.progress());
    write.open();

    let summary = guard("das Ende der Pause", handle.wait()).await.unwrap();
    assert_eq!(summary.state, CrawlState::Paused);
    let seen = recorder.seen().await;
    assert!(
        seen.iter().all(|p| !p.finishing),
        "zu keiner Zeit `finishing`: {seen:?}"
    );
    assert_eq!(seen.last().unwrap().state, CrawlState::Paused);

    // Fortgesetzt endet der Crawl wie jeder andere.
    let (d, write) = held_deps(CrawlState::Completed);
    let handle = resume_crawl(sim, path.clone(), None, d).await.unwrap();
    let recorder = Recorder::new(&handle);
    let summary = check_held_end(handle, recorder, write, &path, EndReason::QueueEmpty).await;
    assert_eq!(summary.crawled, 4);
}

fn running_progress() -> Progress {
    let start = Timestamp::from_db("2026-12-28T08:00:00.000Z").unwrap();
    let mut tracker = ProgressTracker::new(start, Duration::ZERO, None);
    tracker.record_completion(Duration::from_secs(1), Some(120));
    tracker.snapshot(Duration::from_secs(2), 3, 4, 1)
}

/// Pflichtfelder nach CRAWL-130.
const REQUIRED: [&str; 8] = [
    "crawled",
    "queued",
    "percent",
    "rate",
    "avg_response_time",
    "elapsed_s",
    "eta_s",
    "state",
];

// spec: CRAWL-130
// acceptance: independent
#[test]
fn finishing_is_an_extra_field_beside_the_unchanged_required_fields() {
    let normal = running_progress();
    assert!(!normal.finishing, "Standard `false`");
    let ending = Progress {
        finishing: true,
        ..normal.clone()
    };
    let normal = serde_json::to_value(&normal).unwrap();
    let ending = serde_json::to_value(&ending).unwrap();
    assert_eq!(normal["finishing"], serde_json::json!(false));
    assert_eq!(ending["finishing"], serde_json::json!(true));
    for field in REQUIRED {
        assert!(normal.get(field).is_some(), "{field} fehlt: {normal}");
        assert_eq!(normal[field], ending[field], "{field}");
    }
    assert_eq!(ending["state"], CrawlState::Running.as_str());
}

// spec: CRAWL-130
// acceptance: independent
#[test]
fn an_older_progress_without_the_field_reads_as_not_finishing() {
    let progress = running_progress();
    let mut old = serde_json::to_value(&progress).unwrap();
    assert!(old.as_object_mut().unwrap().remove("finishing").is_some());
    let read: Progress = serde_json::from_value(old).unwrap();
    assert!(!read.finishing);
    assert_eq!(read, progress);
}
