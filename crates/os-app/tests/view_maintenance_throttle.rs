//! K4-107 (UI-018, UI-011; Absturzbericht RIFCV7GG): Scheitert die automatische Aktualisierung einer offenen Ansicht
//! (Suche reißt die Frist, Regex erreicht ihre Schrittgrenze, anderer Fehler), wird die Pflege dieser Ansicht gedrosselt
//! wiederholt – nächster Versuch frühestens nach
//! max(2 s, 3 × Dauer des letzten Versuchs); nach der letzten Änderung genau ein weiterer Versuch, danach Ruhe bis zur
//! nächsten Änderung. Das Protokoll vermerkt Eintritt und Ende des Aussetzens je einmal.
//!
//! Der Fehler kommt über den Testhaken `views::set_maintenance_hook_for_tests` (`err-search-timeout` wie die echte
//! Suchfrist bzw. `err-view-query` wie die Schrittgrenze einer Regex, ohne die Suche laufen zu lassen); der Haken zählt
//! die Pflegeläufe. Die Drosselpausen sind echt (2 s); die
//! Tests prüfen Zählungen und Reihenfolgen, Wartepunkte haben großzügige Fristen, keine feste Wanduhr-Obergrenze.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;
use common::*;
use os_app::{
    dto::{CmdError, ErrorCode, UiEvent},
    events::CollectingSink,
    views::{set_maintenance_hook_for_tests, throttle_pause},
    App,
};
use serde_json::json;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Ereignisse des Protokolls (Meldung, Feld `view`) aus allen Tests dieses Ziels; jeder Test filtert nach seiner View.
type Lines = Arc<Mutex<Vec<(String, String, String)>>>;
static LOG: OnceLock<Lines> = OnceLock::new();

struct Capture(Lines);
#[derive(Default)]
struct Fields {
    message: String,
    view: String,
    code: String,
}
impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "view" => self.view = format!("{value:?}"),
            "code" => self.code = format!("{value:?}"),
            _ => {}
        }
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "message" => self.message = value.to_string(),
            "view" => self.view = value.to_string(),
            _ => {}
        }
    }
}
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if !fields.view.is_empty() {
            self.0
                .lock()
                .unwrap()
                .push((fields.message, fields.view, fields.code));
        }
    }
}
fn log() -> Lines {
    LOG.get_or_init(|| {
        let log = Arc::new(Mutex::new(Vec::new()));
        tracing_subscriber::registry()
            .with(Capture(log.clone()))
            .try_init()
            .expect("subscriber");
        log
    })
    .clone()
}
/// Zeilen des Protokolls zu `view` mit genau dieser Meldung.
fn lines(view: &str, message: &str) -> usize {
    log()
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, v, _)| m == message && v == view)
        .count()
}
/// Fehlercodes der Zeilen zu `view` mit dieser Meldung.
fn codes(view: &str, message: &str) -> Vec<String> {
    log()
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, v, _)| m == message && v == view)
        .map(|(_, _, c)| c.clone())
        .collect()
}

const SUSPENDED: &str = "Aktualisierung der Ansicht ausgesetzt";
const RESUMED: &str = "Aktualisierung der Ansicht fortgesetzt";
const FAILED: &str = "View maintenance failed";

/// Pflegeläufe einer View (Zeitpunkt, Ergebnis des Hakens) und Schalter für den Fristriss.
#[derive(Clone)]
struct Runs {
    at: Arc<Mutex<Vec<Instant>>>,
    failing: Arc<AtomicBool>,
    error: fn() -> CmdError,
}
impl Default for Runs {
    fn default() -> Self {
        Runs {
            at: Arc::default(),
            failing: Arc::default(),
            error: || CmdError::new(ErrorCode::Timeout, "err-search-timeout"),
        }
    }
}
impl Runs {
    fn install(&self, app: &App, view: &str) {
        let (runs, view) = (self.clone(), view.to_string());
        set_maintenance_hook_for_tests(
            app,
            Some(Arc::new(move |id: &str| {
                if id != view {
                    return None;
                }
                runs.at.lock().unwrap().push(Instant::now());
                runs.failing.load(Ordering::SeqCst).then(runs.error)
            })),
        );
    }
    fn count(&self) -> usize {
        self.at.lock().unwrap().len()
    }
    async fn until(&self, n: usize, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.count() < n {
            assert!(Instant::now() < deadline, "{what}: {} runs", self.count());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

struct Fixture {
    app: App,
    clock: Arc<os_model::ManualClock>,
    file: os_store::CrawlFile,
    view: String,
    sink: Arc<CollectingSink>,
    next: i64,
    _dir: tempfile::TempDir,
}

/// Offener Crawl mit drei URLs, View „Internal“ mit Suche `Address contains fixture.test` (aufgebaut, Pflege ruhig).
async fn fixture(name: &str) -> Fixture {
    log();
    let dir = tempfile::tempdir().unwrap();
    let (app, clock) = manual_app(dir.path());
    let file = create(&dir.path().join(format!("{name}.ospider")), cfg());
    file.set_meta("state", "Paused").unwrap();
    for id in 1..=3 {
        insert(&file, id, id as u64);
    }
    open(&app, file.path()).await;
    let sink = Arc::new(CollectingSink::new());
    app.subscribe(window(), sink.clone());
    let search = json!({"kind":"rules","tree":{"kind":"cond","column":"Address","op":"contains","value":"fixture.test"},"caseSensitive":false});
    let handle = call(
        &app,
        "view.open",
        json!({"spec":{"kind":"tab","tab":"Internal","filter":"All","search":search,"sort":[],"segment":null,"compare":null},"columns":["Address"]}),
    )
    .await;
    let view = handle["viewId"].as_str().unwrap().to_string();
    app.flush_tick();
    // Was der Feed vom Öffnen noch hält, kommt jetzt an – vor dem Testhaken, der die Läufe zählt.
    for _ in 0..4 {
        clock.advance(Duration::from_millis(500));
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    os_app::views::settle(&app, Duration::from_secs(10)).await;
    Fixture {
        app,
        clock,
        file,
        view,
        sink,
        next: 4,
        _dir: dir,
    }
}
impl Fixture {
    /// Eine neue URL; der nächste fällige Poll der Sitzung meldet sie der View (eine Änderung).
    fn change(&mut self) {
        // In einer Transaktion: Zeile und `change_seq` erscheinen im selben Poll (sonst zwei Änderungen je URL).
        let tx = self.file.conn().unchecked_transaction().unwrap();
        insert(&self.file, self.next, self.next as u64);
        tx.commit().unwrap();
        self.next += 1;
        self.clock.advance(Duration::from_millis(500));
    }
    /// Wartet (großzügige Frist) auf `n` Pflegeläufe und stellt dabei die Uhr weiter, damit ein fälliger Poll die
    /// Änderung der View meldet (der Feed gibt Zeilen nur in einem Poll weiter, dessen Tick fällig ist).
    async fn until_runs(&self, runs: &Runs, n: usize, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while runs.count() < n {
            assert!(Instant::now() < deadline, "{what}: {} runs", runs.count());
            self.clock.advance(Duration::from_millis(500));
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
    /// Wartet (großzügige Frist), bis ein Tick der View den Gesamtwert `total` meldet.
    async fn until_total(&self, total: u64) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let seen = self.sink.take().into_iter().any(|e| match e {
                UiEvent::Tick { tick } => tick
                    .views
                    .iter()
                    .any(|v| v.view_id == self.view && v.total == Some(total)),
                _ => false,
            });
            if seen {
                return;
            }
            assert!(Instant::now() < deadline, "view total {total} not shown");
            self.clock.advance(Duration::from_millis(500));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

// spec: UI-018
// spec: UI-011
// Drosselrechnung: max(2 s, 3 × Dauer des letzten Versuchs).
#[test]
fn throttle_pause_is_the_larger_of_two_seconds_and_three_times_the_last_run() {
    assert_eq!(throttle_pause(Duration::ZERO), Duration::from_secs(2));
    assert_eq!(
        throttle_pause(Duration::from_millis(500)),
        Duration::from_secs(2)
    );
    assert_eq!(
        throttle_pause(Duration::from_millis(700)),
        Duration::from_millis(2100)
    );
    assert_eq!(
        throttle_pause(Duration::from_secs(4)),
        Duration::from_secs(12)
    );
}

// spec: UI-018
// spec: UI-011
// Änderungen treffen laufend ein, die Suche reißt die Frist: höchstens ein Lauf je Drosselfenster (≥ 2 s Abstand),
// die Warnung genau einmal je Aussetzen, keine Zeile „View maintenance failed“ je Versuch. Bleibt die Suche wieder in
// der Frist, zeigt die Ansicht den aktuellen Stand, das Protokoll vermerkt das Ende des Aussetzens einmal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_search_missing_its_deadline_is_retried_throttled_with_one_warning() {
    let mut fx = fixture("throttled").await;
    let runs = Runs::default();
    runs.failing.store(true, Ordering::SeqCst);
    runs.install(&fx.app, &fx.view);
    // Etwa 6 s lang alle 250 ms eine Änderung.
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(6) {
        fx.change();
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let at = runs.at.lock().unwrap().clone();
    assert!(!at.is_empty(), "no maintenance run");
    for pair in at.windows(2) {
        assert!(
            pair[1] - pair[0] >= Duration::from_secs(2),
            "two runs within one throttle window: {:?}",
            pair[1] - pair[0]
        );
    }
    assert_eq!(lines(&fx.view, SUSPENDED), 1, "one warning per suspension");
    assert_eq!(codes(&fx.view, SUSPENDED), vec!["Timeout".to_string()]);
    assert_eq!(lines(&fx.view, FAILED), 0, "no warning per attempt");
    assert_eq!(lines(&fx.view, RESUMED), 0);
    // Die Suche bleibt wieder in der Frist: nächster Versuch gelingt, aktueller Stand, Ende vermerkt.
    runs.failing.store(false, Ordering::SeqCst);
    let rows = (fx.next - 1) as u64;
    fx.until_total(rows).await;
    assert_eq!(lines(&fx.view, RESUMED), 1);
    assert_eq!(lines(&fx.view, SUSPENDED), 1);
    set_maintenance_hook_for_tests(&fx.app, None);
}

// spec: UI-018
// spec: UI-011
// Änderungen hören auf, die Suche reißt weiter: nach der letzten Änderung genau ein weiterer Lauf, danach Ruhe. Eine
// neue Änderung bringt wieder einen Lauf (und nach ihm genau einen weiteren), danach wieder Ruhe.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn after_the_last_change_exactly_one_more_attempt_then_rest() {
    let mut fx = fixture("rest").await;
    let runs = Runs::default();
    runs.failing.store(true, Ordering::SeqCst);
    runs.install(&fx.app, &fx.view);
    fx.change();
    runs.until(1, "run for the change").await;
    runs.until(2, "one more attempt after the last change")
        .await;
    // Ruhe: drei Drosselfenster lang kein weiterer Lauf.
    tokio::time::sleep(Duration::from_secs(7)).await;
    assert_eq!(runs.count(), 2, "rest after the further attempt");
    assert_eq!(lines(&fx.view, SUSPENDED), 1);
    fx.change();
    runs.until(3, "run for a new change").await;
    runs.until(4, "one more attempt after the new change").await;
    tokio::time::sleep(Duration::from_secs(7)).await;
    assert_eq!(runs.count(), 4, "rest again");
    assert_eq!(lines(&fx.view, SUSPENDED), 1, "still the same suspension");
    // Erfolg nach der Ruhe: der liegen gebliebene Stapel wird mit angewandt.
    runs.failing.store(false, Ordering::SeqCst);
    fx.change();
    let rows = (fx.next - 1) as u64;
    fx.until_total(rows).await;
    assert_eq!(lines(&fx.view, RESUMED), 1);
    set_maintenance_hook_for_tests(&fx.app, None);
}

// spec: UI-018
// Schließen der Ansicht beendet die Drosselpause sofort: der weitere Versuch nach der letzten Änderung entfällt, und
// `settle` wartet nicht auf die Pause.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_the_view_ends_the_throttle_pause() {
    let mut fx = fixture("close").await;
    let runs = Runs::default();
    runs.failing.store(true, Ordering::SeqCst);
    runs.install(&fx.app, &fx.view);
    fx.change();
    runs.until(1, "run for the change").await;
    // Während der Pause zählt die Pflege nicht als laufend: `settle` kehrt zurück, bevor die Pause endet.
    let before = Instant::now();
    os_app::views::settle(&fx.app, Duration::from_secs(10)).await;
    assert!(
        before.elapsed() < Duration::from_secs(10),
        "settle waited for the throttle pause"
    );
    call(&fx.app, "view.close", json!({"viewId": fx.view})).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(runs.count(), 1, "no attempt after closing the view");
    set_maintenance_hook_for_tests(&fx.app, None);
}

// spec: UI-018
// Ansichten, deren Pflege gelingt (ohne Suche bzw. Suche in der Frist): jede Änderung bringt ihren Lauf ohne Pause,
// kein Eintrag „ausgesetzt“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn successful_maintenance_is_not_throttled() {
    let mut fx = fixture("unthrottled").await;
    let runs = Runs::default();
    runs.install(&fx.app, &fx.view);
    for n in 1..=4 {
        fx.change();
        fx.until_runs(&runs, n, "run for each change").await;
    }
    let at = runs.at.lock().unwrap().clone();
    assert!(
        at.windows(2).any(|p| p[1] - p[0] < Duration::from_secs(2)),
        "runs follow their changes without a throttle pause: {at:?}"
    );
    fx.until_total((fx.next - 1) as u64).await;
    assert_eq!(lines(&fx.view, SUSPENDED), 0);
    assert_eq!(lines(&fx.view, RESUMED), 0);
    set_maintenance_hook_for_tests(&fx.app, None);
}

// spec: UI-018
// spec: UI-011
// Schrittgrenze einer Regex (`err-view-query`) bzw. jeder andere Fehler der Pflege: derselbe gedrosselte Weg –
// höchstens ein Lauf je Drosselfenster, die Warnung einmal mit dem Fehlercode, danach der aktuelle Stand.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_regex_step_limit_is_throttled_the_same_way() {
    let mut fx = fixture("step-limit").await;
    let runs = Runs {
        error: || CmdError::invalid_input("err-view-query", "spec"),
        ..Runs::default()
    };
    runs.failing.store(true, Ordering::SeqCst);
    runs.install(&fx.app, &fx.view);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(4500) {
        fx.change();
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let at = runs.at.lock().unwrap().clone();
    assert!(!at.is_empty(), "no maintenance run");
    for pair in at.windows(2) {
        assert!(
            pair[1] - pair[0] >= Duration::from_secs(2),
            "two runs within one throttle window: {:?}",
            pair[1] - pair[0]
        );
    }
    assert_eq!(codes(&fx.view, SUSPENDED), vec!["InvalidInput".to_string()]);
    assert_eq!(lines(&fx.view, FAILED), 0);
    runs.failing.store(false, Ordering::SeqCst);
    let rows = (fx.next - 1) as u64;
    fx.until_total(rows).await;
    assert_eq!(lines(&fx.view, RESUMED), 1);
    set_maintenance_hook_for_tests(&fx.app, None);
}
