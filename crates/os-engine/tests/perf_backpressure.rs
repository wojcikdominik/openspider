//! Gegendruck mit verlangsamtem Store (PERF-003, M1-P28): Ein `SlowSink` (100 ms je Batch, Wrapper um die echte
//! `SqliteSink`) wird über `EngineDeps.sink_factory` eingesteckt. Der Crawl läuft weiter, endet mit demselben
//! Ergebnis wie ohne Verlangsamung und verliert nichts; der Speicher des Kindprozesses unter 500 MB misst
//! `os-loadtest` (Szenario `perf-003`, Spitzen-RSS von außen).

#[path = "lifecycle_support.rs"]
mod support;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_engine::SinkFactory;
use os_model::{Clock, CrawlState, EndReason, WriteBatch};
use os_store::{CrawlSink, SqliteSink, StorageProfile, StoreError};
use os_testsite::{SiteOptions, SyntheticConfig, TestSite};
use support::*;

const DELAY: Duration = Duration::from_millis(100);
const THREADS: u32 = 8;

struct SlowSink {
    inner: SqliteSink,
    batches: Arc<AtomicU64>,
}

impl CrawlSink for SlowSink {
    fn write(&mut self, batch: WriteBatch) -> Result<(), StoreError> {
        std::thread::sleep(DELAY);
        self.batches.fetch_add(1, Ordering::Relaxed);
        self.inner.write(batch)
    }

    fn checkpoint(&mut self) -> Result<(), StoreError> {
        self.inner.checkpoint()
    }
}

fn slow_factory(batches: Arc<AtomicU64>) -> SinkFactory {
    Arc::new(move |path: &Path, profile: StorageProfile| {
        Ok(Box::new(SlowSink {
            inner: SqliteSink::open(path, profile)?,
            batches: batches.clone(),
        }) as Box<dyn CrawlSink>)
    })
}

fn synthetic() -> SyntheticConfig {
    SyntheticConfig {
        pages: 1_500,
        links_per_page: 10,
        seed: 7,
        status_404_share: 0.02,
        ..SyntheticConfig::default()
    }
}

async fn site() -> TestSite {
    TestSite::start_synthetic(synthetic(), SiteOptions::default())
        .await
        .unwrap()
}

/// Hält den letzten Schreibaufruf (Zustand `Completed` oder `Paused`) an, bis der Test ihn freigibt: so verhält sich ein großer Crawl,
/// dessen letzter Schreibaufruf den Linkindex aufbaut.
struct HeldEndSink {
    inner: SqliteSink,
    reached: tokio::sync::mpsc::UnboundedSender<()>,
    release: Arc<std::sync::Mutex<std::sync::mpsc::Receiver<()>>>,
}

impl CrawlSink for HeldEndSink {
    fn write(&mut self, batch: WriteBatch) -> Result<(), StoreError> {
        let ends = batch
            .meta
            .iter()
            .any(|(key, value)| key == "state" && (value == "Completed" || value == "Paused"));
        if ends {
            let _ = self.reached.send(());
            // Endet auch, wenn der Test vorher scheitert und den Absender freigibt.
            let _ = self.release.lock().unwrap().recv();
        }
        self.inner.write(batch)
    }

    fn checkpoint(&mut self) -> Result<(), StoreError> {
        self.inner.checkpoint()
    }
}

// spec: PERF-003, CRAWL-130
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_fetched_url_is_reported_before_the_last_write_of_a_crawl() {
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "ende.ospider");
    let (reached, mut at_end) = tokio::sync::mpsc::unbounded_channel();
    let (go, release) = std::sync::mpsc::channel();
    let release = Arc::new(std::sync::Mutex::new(release));
    let mut d = deps();
    d.sink_factory = Some(Arc::new(move |path: &Path, profile: StorageProfile| {
        Ok(Box::new(HeldEndSink {
            inner: SqliteSink::open(path, profile)?,
            reached: reached.clone(),
            release: release.clone(),
        }) as Box<dyn CrawlSink>)
    }));
    let handle = start(config_for(&site, THREADS), &path, d).await;

    at_end.recv().await.expect("der letzte Schreibaufruf");
    let during = handle.progress();
    go.send(()).unwrap();
    let summary = run_to_end(handle).await;

    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(
        during.crawled, summary.crawled,
        "während des letzten Schreibaufrufs sind alle Abrufe gemeldet"
    );
    // AGENT-020: Der Endzustand erscheint erst, wenn er in der Datei steht.
    assert_eq!(during.state, CrawlState::Running);
    assert_eq!(during.end_reason, None);
}

/// Startet einen Crawl, dessen letzter Schreibaufruf angehalten wird: Handle, Meldung „angehalten“, Freigabe.
async fn start_held(
    site: &TestSite,
    threads: u32,
    path: &Path,
    limit: Option<u64>,
    clock: Arc<dyn Clock>,
) -> (
    os_engine::CrawlHandle,
    tokio::sync::mpsc::UnboundedReceiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (reached, at_end) = tokio::sync::mpsc::unbounded_channel();
    let (go, release) = std::sync::mpsc::channel();
    let release = Arc::new(std::sync::Mutex::new(release));
    let mut d = deps();
    d.clock = clock;
    d.sink_factory = Some(Arc::new(move |path: &Path, profile: StorageProfile| {
        Ok(Box::new(HeldEndSink {
            inner: SqliteSink::open(path, profile)?,
            reached: reached.clone(),
            release: release.clone(),
        }) as Box<dyn CrawlSink>)
    }));
    let mut cfg = config_for(site, threads);
    if let Some(limit) = limit {
        cfg.limits.max_urls = limit;
    }
    (start(cfg, path, d).await, at_end, go)
}

/// Uhr, die der Test vorstellt; sonst läuft sie wie die eingebettete.
struct ShiftedClock {
    inner: Arc<dyn Clock>,
    ahead_s: AtomicU64,
}

impl Clock for ShiftedClock {
    fn now(&self) -> os_model::Timestamp {
        self.inner.now()
    }

    fn monotonic(&self) -> Duration {
        self.inner.monotonic() + Duration::from_secs(self.ahead_s.load(Ordering::SeqCst))
    }
}

impl ShiftedClock {
    fn new() -> Arc<Self> {
        Arc::new(ShiftedClock {
            inner: deps().clock,
            ahead_s: AtomicU64::new(0),
        })
    }

    /// Stellt die Uhr um 2 s vor und wartet, bis der laufende Crawl den Fortschritt im Takt gespeichert hat.
    async fn until_stored(&self, handle: &os_engine::CrawlHandle, path: &Path) {
        until_crawled(handle, 1).await;
        self.ahead_s.fetch_add(2, Ordering::SeqCst);
        for _ in 0..4_000 {
            let stored = open_ro(path).get_meta("progress_snapshot").unwrap();
            if stored.is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("der Takt speichert den Fortschritt nicht");
    }
}

/// Fortschritt, wie ihn ein anderer Prozess aus der Crawl-Datei liest.
fn stored_progress(path: &Path) -> os_model::Progress {
    let text = open_ro(path).get_meta("progress_snapshot").unwrap();
    serde_json::from_str(&text.expect("progress_snapshot")).unwrap()
}

// spec: CRAWL-130
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finishing_is_reported_from_the_last_fetch_until_the_end_state_is_stored() {
    // Stopp und Limit mit einem Thread: Der Crawl ist dann sicher noch nicht fertig, wenn der Test eingreift.
    for (threads, limit, stop, reason) in [
        (THREADS, None, false, EndReason::QueueEmpty),
        (1, Some(200), false, EndReason::LimitReached),
        (1, None, true, EndReason::Stopped),
    ] {
        let site = site().await;
        let work = tempfile::tempdir().unwrap();
        let path = crawl_file_in(&work, "abschluss.ospider");
        let clock = ShiftedClock::new();
        let (handle, mut at_end, go) =
            start_held(&site, threads, &path, limit, clock.clone()).await;
        let watch = handle.watch();
        clock.until_stored(&handle, &path).await;
        if stop {
            handle.stop();
        }
        at_end.recv().await.expect("der letzte Schreibaufruf");

        let during = handle.progress();
        assert_eq!(during.state, CrawlState::Running, "{reason:?}");
        assert!(during.finishing, "{reason:?}");
        assert_eq!((during.end_reason, during.eta_s), (None, None));
        assert_eq!(during.active_threads, 0, "kein Abruf läuft mehr");
        // Auch in der Datei (ohne die Raten: JSON rundet deren letzte Stelle).
        let stored = stored_progress(&path);
        assert_eq!(
            (
                stored.state,
                stored.finishing,
                stored.crawled,
                stored.queued
            ),
            (during.state, true, during.crawled, during.queued),
            "{reason:?}"
        );

        go.send(()).unwrap();
        let summary = run_to_end(handle).await;
        assert_eq!(summary.end_reason, Some(reason));
        assert_eq!(during.crawled, summary.crawled, "alle Abrufe gemeldet");
        let after = watch.borrow().clone();
        assert_eq!(after.state, CrawlState::Completed);
        assert!(!after.finishing, "{reason:?}");
        assert!(!stored_progress(&path).finishing, "{reason:?}");
    }
}

// spec: CRAWL-130
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pausing_never_reports_finishing() {
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "pause.ospider");
    let (handle, mut at_end, go) = start_held(&site, THREADS, &path, None, deps().clock).await;
    // Jeder gemeldete Stand zählt, nicht nur der letzte.
    let mut watch = handle.watch();
    let seen = tokio::spawn(async move {
        let mut finishing = watch.borrow().finishing;
        while watch.changed().await.is_ok() {
            finishing |= watch.borrow_and_update().finishing;
        }
        finishing
    });
    until_crawled(&handle, 20).await;
    handle.pause();
    at_end.recv().await.expect("der letzte Schreibaufruf");
    // Der angehaltene Schreibaufruf hält auch die letzte Meldung davor fest.
    let during = handle.progress();
    assert_eq!(during.state, CrawlState::Running);
    assert!(!during.finishing);
    go.send(()).unwrap();
    let summary = run_to_end(handle).await;
    assert_eq!(summary.state, CrawlState::Paused);
    assert!(!seen.await.unwrap(), "zu keiner Zeit `finishing`");
}

// spec: CRAWL-130
// spec: UI-013
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn progress_keeps_ticking_while_the_end_is_written_and_stops_with_the_end_state() {
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "takt.ospider");
    let clock = ShiftedClock::new();
    let (handle, mut at_end, go) = start_held(&site, THREADS, &path, None, clock.clone()).await;
    clock.until_stored(&handle, &path).await;
    at_end.recv().await.expect("der letzte Schreibaufruf");
    let before = handle.progress();
    let stored = stored_progress(&path);
    assert!(before.finishing);

    // Eine Minute später ist das Ratenfenster leer; der Schreibaufruf ist weiter angehalten.
    clock.ahead_s.fetch_add(60, Ordering::SeqCst);
    let mut watch = handle.watch();
    let during = watch
        .wait_for(|p| p.elapsed_s >= before.elapsed_s + 60)
        .await
        .expect("der Takt läuft weiter")
        .clone();
    assert_eq!((during.rate, during.eta_s), (0.0, None));
    assert_eq!(during.state, CrawlState::Running);
    assert!(during.finishing);
    assert_eq!(during.crawled, before.crawled);
    assert_eq!(
        stored_progress(&path).elapsed_s,
        stored.elapsed_s,
        "der Takt schreibt nichts in die Crawl-Datei"
    );

    // Alle Meldungen bis zum Ende des Laufs: Nach dem Endzustand folgt keine mit `finishing`.
    let seen = tokio::spawn(async move {
        let mut seen = Vec::new();
        while watch.changed().await.is_ok() {
            let p = watch.borrow_and_update();
            seen.push((p.state, p.finishing));
        }
        seen
    });
    let last = handle.watch();
    go.send(()).unwrap();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Completed);
    let seen = seen.await.unwrap();
    let end = seen
        .iter()
        .position(|(state, _)| *state == CrawlState::Completed)
        .expect("der Endzustand ist gemeldet");
    assert!(seen[..end]
        .iter()
        .all(|p| *p == (CrawlState::Running, true)));
    assert_eq!(seen[end..], [(CrawlState::Completed, false)]);
    let last = last.borrow().clone();
    assert!(
        last.elapsed_s >= during.elapsed_s,
        "die Zeit springt nicht zurück"
    );
}

// spec: CRAWL-130
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_and_stop_after_the_last_fetch_do_not_change_the_end() {
    for (limit, stop, reason) in [
        (None, false, EndReason::QueueEmpty),
        (None, true, EndReason::QueueEmpty),
        (Some(200), false, EndReason::LimitReached),
        (Some(200), true, EndReason::LimitReached),
    ] {
        let site = site().await;
        let work = tempfile::tempdir().unwrap();
        let path = crawl_file_in(&work, "zu-spaet.ospider");
        let (handle, mut at_end, go) = start_held(&site, THREADS, &path, limit, deps().clock).await;
        at_end.recv().await.expect("der letzte Schreibaufruf");
        if stop {
            handle.stop();
        } else {
            handle.pause();
        }
        assert!(handle.progress().finishing);
        go.send(()).unwrap();
        let summary = run_to_end(handle).await;
        let expected = (CrawlState::Completed, Some(reason));
        assert_eq!(
            (summary.state, summary.end_reason),
            expected,
            "Stopp: {stop}"
        );
        let meta = open_ro(&path).meta().unwrap();
        assert_eq!((meta.state, meta.end_reason), expected, "Stopp: {stop}");
    }
}

/// Stehende Uhr: Der Crawl erreicht nie die Sekunde, nach der er den Fortschritt im Takt speichert.
fn stopped_clock() -> Arc<dyn Clock> {
    Arc::new(os_model::FixedClock::new(
        deps().clock.now(),
        Duration::ZERO,
    ))
}

// spec: CRAWL-130
// spec: CRAWL-124
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_periodic_snapshot_the_end_stores_no_progress() {
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "ohne-takt.ospider");
    let (handle, mut at_end, go) =
        start_held(&site, THREADS, &path, Some(200), stopped_clock()).await;
    let stored = || open_ro(&path).get_meta("progress_snapshot").unwrap();
    at_end.recv().await.expect("der letzte Schreibaufruf");
    assert!(handle.progress().finishing, "gemeldet wird trotzdem");
    assert_eq!(stored(), None);
    go.send(()).unwrap();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Completed);
    assert_eq!(stored(), None);
}

// spec: CRAWL-130
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resuming_after_a_crash_while_finishing_clears_the_stored_flag() {
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "absturz.ospider");
    let clock = ShiftedClock::new();
    let (handle, mut at_end, go) = start_held(&site, 1, &path, None, clock.clone()).await;
    clock.until_stored(&handle, &path).await;
    handle.pause();
    at_end.recv().await.expect("der letzte Schreibaufruf");
    go.send(()).unwrap();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);

    // Die Datei, wie sie ein Absturz während des Abschlusses hinterlässt.
    let mut progress = stored_progress(&path);
    progress.finishing = true;
    let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
    for (key, value) in [
        ("state", "Running"),
        ("heartbeat_at", "2025-12-31T00:00:00.000Z"),
        ("paused_at", ""),
        ("owner_pid", ""),
        (
            "progress_snapshot",
            &serde_json::to_string(&progress).unwrap(),
        ),
    ] {
        file.set_meta(key, value).unwrap();
    }
    drop(file);

    // Mit stehender Uhr speichert der neue Lauf selbst keinen Fortschritt: Es zählt, was das Fortsetzen schreibt.
    let mut d = deps();
    d.clock = stopped_clock();
    let handle = resume(resume_config(&path, &site, |_| {}), &path, d).await;
    assert_eq!(run_to_end(handle).await.state, CrawlState::Completed);
    let after = stored_progress(&path);
    assert!(!after.finishing);
    assert_eq!(
        after.crawled, progress.crawled,
        "vom Fortsetzen, nicht aus dem Lauf"
    );
}

/// Zeitbudget-Spur: Wanduhr-Budgets laufen getrennt und ohne parallele Last
/// (`cargo test -- zeitbudget:: --test-threads=1`); der Hauptlauf überspringt sie mit `--skip zeitbudget::`.
mod zeitbudget {
    use super::*;

    // spec: PERF-003
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_slow_store_throttles_the_crawl_but_it_continues_loses_nothing_and_ends() {
        // Referenz ohne Verlangsamung
        let ref_site = site().await;
        let ref_work = tempfile::tempdir().unwrap();
        let ref_path = crawl_file_in(&ref_work, "ref.ospider");
        let reference =
            run_to_end(start(config_for(&ref_site, THREADS), &ref_path, deps()).await).await;
        assert_eq!(reference.end_reason, Some(EndReason::QueueEmpty));
        assert!(reference.crawled >= 1_400, "{}", reference.crawled);

        // Mit SlowSink (100 ms je Batch)
        let site = site().await;
        let work = tempfile::tempdir().unwrap();
        let path = crawl_file_in(&work, "slow.ospider");
        let batches = Arc::new(AtomicU64::new(0));
        let mut d = deps();
        d.sink_factory = Some(slow_factory(batches.clone()));
        let started = Instant::now();
        let handle = start(config_for(&site, THREADS), &path, d).await;

        // Der Crawl kommt laufend voran (kein Stillstand, kein Rückgang), solange der Store langsam ist.
        let mut last = 0;
        let mut stalled_since = Instant::now();
        let mut max_stall = Duration::ZERO;
        while !matches!(
            handle.progress().state,
            CrawlState::Completed | CrawlState::Failed | CrawlState::Paused
        ) {
            let crawled = handle.progress().crawled;
            assert!(crawled >= last, "crawled sinkt: {last} -> {crawled}");
            if crawled > last {
                max_stall = max_stall.max(stalled_since.elapsed());
                stalled_since = Instant::now();
                last = crawled;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let summary = run_to_end(handle).await;
        let elapsed = started.elapsed();

        assert_eq!(summary.state, CrawlState::Completed);
        assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
        assert_eq!(summary.crawled, reference.crawled, "nichts geht verloren");
        assert_eq!(
            statuses(&path),
            statuses(&ref_path),
            "URL-Menge und Status je URL wie ohne Verlangsamung"
        );
        let n = batches.load(Ordering::Relaxed);
        assert!(n >= 2, "{n} Batches");
        assert!(
            elapsed >= DELAY * u32::try_from(n).unwrap().saturating_sub(1),
            "der Store war langsam: {n} Batches in {elapsed:?}"
        );
        assert!(
            max_stall < Duration::from_secs(5),
            "der Crawl stand {max_stall:?} still"
        );
        eprintln!(
            "perf_backpressure: {} URLs in {elapsed:?}, {n} Batches à 100 ms, längster Stillstand {max_stall:?}",
            summary.crawled
        );
    }
}
