//! Host-Pause bei Nichtantwort (CRAWL-149): Antwortet ein Host gar nicht mehr, warten seine URLs, statt als „keine
//! Antwort“ abgearbeitet zu werden.
//!
//! Der Zustand liegt im [`Core`] neben der Warteschlange, damit Erkennung, Zurückstellen und Einreihen unter einer
//! Sperre geschehen. Tempo und Parallelität bleiben Sache von [`crate::host_pace`], Wiederholungen von
//! [`crate::retry`]; die Zeit kommt als `Clock::monotonic` von außen.
//!
//! Ablauf je Host:
//! 1. **Verdacht.** Ein endgültiger Fehlschlag wird zurückgehalten statt gespeichert. Nach `min_failures` Fehlschlägen
//!    in Folge startet der Host bis zum Ende des Fensters nur noch einzelne Versuche mit wachsendem Abstand; so bleiben es
//!    höchstens `min_failures` + Threads zurückgehaltene Abrufe. Jede Antwort beendet den Verdacht, die Fehlschläge werden
//!    dann gespeichert.
//! 2. **Pause.** Sind Fenster und Mindestzahl erreicht, gehen die Fehlschläge zurück in die Warteschlange des Hosts. Es
//!    gibt nur noch Prüfabrufe.
//! 3. **Ende.** Eine Antwort oder „Fortsetzen“ reiht alles wieder ein; der Host beginnt langsam. Nach der Höchstdauer
//!    oder mit „Host aufgeben“ werden die wartenden URLs ohne Abruf als nicht beantwortet gespeichert.
//!
//! Gemessen wird je Hostname (mit ausdrücklich genanntem Port); http und https zählen zusammen.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use os_fetch::{Fetch, FetchOutcome, FetchResult};
use os_model::{
    CrawlConfig, CrawlEvent, CrawlState, NoResponseReason, PausedHost, Timestamp, WriteBatch,
};
use url::Url;

use crate::frontier::{Core, QueueItem};
use crate::retry::{self, RetryDecision};
use crate::worker::{Failure, Shared};
use crate::writer_thread::WriterThread;

/// Wert von `crawl_meta.pause_reason`, solange der ganze Crawl auf Hosts wartet.
pub const PAUSE_REASON: &str = "no_response";
/// Größter Abstand der Prüfabrufe.
const PROBE_MAX: Duration = Duration::from_secs(600);
/// Höchstdauer auf der Kommandozeile bei `max_pause_min = 0`.
const CLI_MAX_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Erster Abstand der einzelnen Versuche während des Verdachts.
const TRIAL_FIRST: Duration = Duration::from_secs(1);

/// Eingriff des Nutzers bei einem pausierten Host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostAction {
    /// „Jetzt prüfen“: sofort ein Prüfabruf.
    Check,
    /// „Fortsetzen“: Pause ohne Prüfabruf aufheben.
    Resume,
    /// „Host aufgeben“.
    GiveUp,
}

/// Was mit einem Host geschah.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEventKind {
    Paused,
    Resumed,
    Abandoned,
}

/// Beginn oder Ende einer Host-Pause (Crawl-Log, Kommandozeile, App).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEvent {
    pub kind: HostEventKind,
    pub host: String,
    /// `Paused`: Zeit ohne Antwort; sonst Dauer der Pause.
    pub duration: Duration,
    /// Zurückgestellte URLs.
    pub urls: u64,
}

impl HostEvent {
    /// Code in `crawl_events`.
    pub fn code(&self) -> &'static str {
        match self.kind {
            HostEventKind::Paused => "host_paused",
            HostEventKind::Resumed => "host_resumed",
            HostEventKind::Abandoned => os_store::restrictions::HOST_ABANDONED,
        }
    }

    /// Text; der Anfang `Host <host>: ` ist fest, `os_store::restrictions` liest den Host daraus.
    pub fn message(&self) -> String {
        let (host, s, urls) = (&self.host, self.duration.as_secs(), self.urls);
        match self.kind {
            HostEventKind::Paused => {
                format!(
                    "Host {host}: antwortet seit {s} s nicht, pausiert; {urls} URLs zurückgestellt"
                )
            }
            HostEventKind::Resumed => {
                format!(
                    "Host {host}: nach {s} s Pause fortgesetzt; {urls} URLs waren zurückgestellt"
                )
            }
            HostEventKind::Abandoned => format!(
                "Host {host}: nach {s} s Pause aufgegeben; {urls} URLs ohne Antwort gespeichert"
            ),
        }
    }

    fn crawl_event(&self, at: Timestamp) -> CrawlEvent {
        let kind = match self.kind {
            HostEventKind::Resumed => "info",
            HostEventKind::Paused | HostEventKind::Abandoned => "warn",
        };
        CrawlEvent {
            at,
            kind: kind.to_string(),
            code: self.code().to_string(),
            message: self.message(),
        }
    }
}

/// Hostname einer gespeicherten Adresse, mit Port, wenn sie einen nennt.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    authority.rsplit_once('@').map_or(authority, |(_, h)| h)
}

/// Endete der Abruf ohne Antwort des Hosts? `Response Timeout` erscheint in Tabellen ebenfalls als `Connection Timeout`.
fn unanswered(result: &FetchResult) -> Option<u32> {
    use NoResponseReason as R;
    match &result.outcome {
        FetchOutcome::NoResponse {
            reason:
                R::ConnectionTimeout
                | R::ResponseTimeout
                | R::ConnectionRefused
                | R::ConnectionError
                | R::DnsLookupFailed,
            elapsed_ms,
            ..
        } => Some(*elapsed_ms),
        _ => None,
    }
}

/// Beginn des Abrufs; ohne Antwortzeit gilt jetzt.
fn started(result: &FetchResult, now: Duration) -> Duration {
    let ms = match &result.outcome {
        FetchOutcome::Response(r) => r.response_time_ms,
        FetchOutcome::NoResponse { elapsed_ms, .. } => *elapsed_ms,
    };
    now.saturating_sub(Duration::from_millis(u64::from(ms)))
}

struct Settings {
    after: Duration,
    min_failures: usize,
    /// Obergrenze zurückgehaltener Fehlschläge: `min_failures` + Threads.
    max_held: usize,
    auto_resume: bool,
    probe_first: Duration,
    max_pause: Option<Duration>,
}

struct Pause {
    since: Duration,
    next_probe: Option<Duration>,
    step: Duration,
    /// Letzter Fehler je erneut wartender URL.
    last: HashMap<i64, FetchResult>,
}

struct Watch {
    /// Beginn der Zeit ohne Antwort.
    since: Duration,
    /// Zurückgehaltene Fehlschläge; ihre Reservierung im URL-Limit bleibt bestehen.
    held: Vec<(QueueItem, FetchResult)>,
    /// Laufender einzelner Versuch bzw. Prüfabruf.
    probe: Option<i64>,
    next_trial: Duration,
    trial_step: Duration,
    pause: Option<Pause>,
}

/// Zustand der nicht antwortenden Hosts eines Laufs.
pub(crate) struct HostPauses {
    settings: Settings,
    watches: BTreeMap<String, Watch>,
    /// Aufgegebene Hosts mit den letzten Fehlern ihrer URLs. Sie gelten bis zum Ende des Laufs als aufgegeben, sonst
    /// hielte jede später gefundene URL den Crawl erneut auf.
    given_up: BTreeMap<String, HashMap<i64, FetchResult>>,
    /// Endgültige Fehlschläge, die noch gespeichert werden.
    settled: VecDeque<(QueueItem, FetchResult)>,
    /// Ergebnisse, die ein Worker gerade speichert.
    storing: HashMap<i64, FetchResult>,
    events: Vec<HostEvent>,
    /// Hosts, die langsam neu beginnen.
    restarted: Vec<String>,
    crawl_paused: bool,
}

impl HostPauses {
    /// `None`, wenn die Host-Pause ausgeschaltet ist.
    pub fn new(cfg: &CrawlConfig, owner_kind: &str) -> Option<Box<Self>> {
        let c = &cfg.speed.unresponsive;
        if !c.enabled {
            return None;
        }
        let max_pause = match c.max_pause_min {
            0 => (owner_kind == "cli").then_some(CLI_MAX_PAUSE),
            min => Some(Duration::from_secs(u64::from(min) * 60)),
        };
        let min_failures = c.min_failures.max(1) as usize;
        Some(Box::new(HostPauses {
            settings: Settings {
                after: Duration::from_secs(u64::from(c.after_s)),
                min_failures,
                max_held: min_failures + cfg.speed.threads.max(1) as usize,
                auto_resume: c.auto_resume,
                probe_first: Duration::from_secs(u64::from(c.probe_interval_s.max(1)))
                    .min(PROBE_MAX),
                max_pause,
            },
            watches: BTreeMap::new(),
            given_up: BTreeMap::new(),
            settled: VecDeque::new(),
            storing: HashMap::new(),
            events: Vec::new(),
            restarted: Vec::new(),
            crawl_paused: false,
        }))
    }

    fn blocks(&self, watch: &Watch) -> bool {
        watch.pause.is_some() || watch.held.len() >= self.settings.min_failures
    }

    /// Host der Adresse, wenn für ihn keine regulären Abrufe starten.
    fn blocked<'a>(&self, item: &'a QueueItem) -> Option<&'a str> {
        if self.watches.is_empty() {
            return None;
        }
        let host = host_of(&item.url);
        let watch = self.watches.get(host)?;
        (watch.probe != Some(item.id.0) && self.blocks(watch)).then_some(host)
    }

    fn held(&self) -> usize {
        self.watches.values().map(|w| w.held.len()).sum::<usize>() + self.settled.len()
    }
}

/// Nächste Schritte der Steuerschleife.
#[derive(Default)]
pub(crate) struct Step {
    /// Sofort zu startende Abrufe (Prüfabrufe) und zu speichernde Fehlschläge; Worker und Limit sind schon gebucht.
    pub start: Vec<QueueItem>,
    /// Wann der nächste Schritt fällig ist.
    pub due: Option<Duration>,
}

impl Core {
    /// Host des genommenen Eintrags, wenn er pausiert.
    pub(crate) fn paused_host_of<'a>(&self, item: &'a QueueItem) -> Option<&'a str> {
        self.host_pauses.as_ref()?.blocked(item)
    }

    /// Ob Fehlschläge zurückgehalten sind, über die noch nicht entschieden ist.
    pub(crate) fn holds_failures(&self) -> bool {
        self.host_pauses.as_ref().is_some_and(|p| p.held() > 0)
    }

    /// Wartende URLs einschließlich der zurückgehaltenen Fehlschläge.
    pub(crate) fn waiting(&self) -> u64 {
        (self.frontier.len() + self.host_pauses.as_ref().map_or(0, |p| p.held())) as u64
    }

    /// Laufende Prüfung vor dem Abruf: Der Host wurde inzwischen pausiert, die URL geht zurück.
    fn hold_back(&mut self, item: &QueueItem) -> bool {
        let Some(host) = self.paused_host_of(item).map(str::to_string) else {
            return false;
        };
        self.refund();
        self.frontier.park(&host, item.clone());
        true
    }

    /// Verbucht das Ergebnis eines Abrufs; `true`, wenn die URL weiter wartet und nichts zu speichern ist.
    fn judge(
        &mut self,
        item: &QueueItem,
        result: &FetchResult,
        cfg: &CrawlConfig,
        now: Duration,
    ) -> bool {
        let Some(mut pauses) = self.host_pauses.take() else {
            return false;
        };
        let host = host_of(&item.url);
        let kept = match unanswered(result) {
            None => {
                // Auch ein TLS-Fehler oder eine unlesbare Antwort kommt vom Host: Warten ändert daran nichts. Lief der
                // Abruf schon vor dem ersten Fehlschlag, sagt seine Antwort nichts über die Zeit danach.
                let since = pauses.watches.get(host).map(|w| w.since);
                if since.is_some_and(|since| since < started(result, now)) {
                    self.answered(&mut pauses, host, now);
                }
                false
            }
            Some(elapsed_ms) => {
                self.unanswered(&mut pauses, host, item, result, elapsed_ms, cfg, now)
            }
        };
        self.host_pauses = Some(pauses);
        kept
    }

    #[allow(clippy::too_many_arguments)]
    fn unanswered(
        &mut self,
        pauses: &mut HostPauses,
        host: &str,
        item: &QueueItem,
        result: &FetchResult,
        elapsed_ms: u32,
        cfg: &CrawlConfig,
        now: Duration,
    ) -> bool {
        if pauses.given_up.contains_key(host) {
            return false;
        }
        if let Some(watch) = pauses.watches.get_mut(host) {
            if let Some(pause) = &mut watch.pause {
                if watch.probe.take_if(|id| *id == item.id.0).is_some() {
                    pause.step = (pause.step * 2).min(PROBE_MAX);
                    pause.next_probe = pauses.settings.auto_resume.then(|| now + pause.step);
                }
                pause.last.insert(item.id.0, result.clone());
                self.refund();
                self.frontier.park(host, fresh(item));
                return true;
            }
        }
        if retry::decide(result, item.attempt, cfg) != RetryDecision::Done {
            return false;
        }
        let watch = pauses
            .watches
            .entry(host.to_string())
            .or_insert_with(|| Watch {
                since: now.saturating_sub(Duration::from_millis(u64::from(elapsed_ms))),
                held: Vec::new(),
                probe: None,
                next_trial: Duration::ZERO,
                trial_step: TRIAL_FIRST,
                pause: None,
            });
        watch.held.push((item.clone(), result.clone()));
        if watch.held.len() == pauses.settings.min_failures {
            watch.next_trial = now + watch.trial_step;
        }
        true
    }

    /// Der Host hat geantwortet: zurückgehaltene Fehlschläge gelten, eine Pause endet.
    fn answered(&mut self, pauses: &mut HostPauses, host: &str, now: Duration) {
        if let Some(watch) = pauses.watches.remove(host) {
            pauses.settled.extend(watch.held);
            self.end_pause(pauses, host, watch.pause, now);
        }
    }

    fn end_pause(
        &mut self,
        pauses: &mut HostPauses,
        host: &str,
        pause: Option<Pause>,
        now: Duration,
    ) {
        if let Some(pause) = pause {
            pauses.events.push(HostEvent {
                kind: HostEventKind::Resumed,
                host: host.to_string(),
                duration: now.saturating_sub(pause.since),
                urls: self.frontier.parked_len(host) as u64,
            });
            pauses.restarted.push(host.to_string());
            // War es ein Ausfall der eigenen Verbindung, haben auch die wenigen URLs anderer Hosts einen neuen Versuch.
            let (min, mut again) = (pauses.settings.min_failures, Vec::new());
            pauses.watches.retain(|_, w| {
                let few = w.pause.is_none() && w.held.len() < min;
                if few {
                    again.append(&mut w.held);
                }
                !few
            });
            for (item, _) in again {
                self.requeue(fresh(&item));
            }
        }
        self.frontier.unpark(host);
    }

    fn give_up(&mut self, pauses: &mut HostPauses, host: &str, now: Duration) {
        let Some(pause) = pauses.watches.remove(host).and_then(|w| w.pause) else {
            return;
        };
        pauses.events.push(HostEvent {
            kind: HostEventKind::Abandoned,
            host: host.to_string(),
            duration: now.saturating_sub(pause.since),
            urls: self.frontier.parked_len(host) as u64,
        });
        pauses.given_up.insert(host.to_string(), pause.last);
        self.frontier.unpark(host);
    }

    /// Eingriff des Nutzers; `false`, wenn der Host nicht pausiert.
    fn host_action(&mut self, host: &str, action: HostAction, now: Duration) -> bool {
        let Some(mut pauses) = self.host_pauses.take() else {
            return false;
        };
        let paused = match pauses.watches.get_mut(host) {
            Some(Watch {
                pause: Some(pause),
                probe,
                ..
            }) => {
                if action == HostAction::Check && probe.is_none() {
                    pause.next_probe = Some(now);
                }
                true
            }
            _ => false,
        };
        if paused {
            match action {
                HostAction::Check => {}
                HostAction::Resume => self.answered(&mut pauses, host, now),
                HostAction::GiveUp => self.give_up(&mut pauses, host, now),
            }
        }
        self.host_pauses = Some(pauses);
        paused
    }

    /// Ein Worker ist fertig. Endete ein Prüfabruf ohne Ergebnis (etwa durch robots.txt gesperrt), folgt gleich der nächste.
    pub(crate) fn finish_probe(&mut self, id: i64) {
        let Some(pauses) = &mut self.host_pauses else {
            return;
        };
        for watch in pauses.watches.values_mut() {
            if watch.probe.take_if(|probe| *probe == id).is_some() {
                if let Some(pause) = &mut watch.pause {
                    pause.next_probe = Some(Duration::ZERO);
                }
            }
        }
    }

    /// Erkennung, Prüfabrufe, Höchstdauer und das Speichern entschiedener Fehlschläge; höchstens `free` neue Worker.
    pub(crate) fn host_step(&mut self, now: Duration, free: usize) -> Step {
        let mut step = Step::default();
        let Some(mut pauses) = self.host_pauses.take() else {
            return step;
        };
        if !pauses.watches.is_empty() {
            self.advance_hosts(&mut pauses, now, free, &mut step);
        }
        while step.start.len() < free {
            let Some((item, result)) = pauses.settled.pop_front() else {
                break;
            };
            pauses.storing.insert(item.id.0, result);
            self.start_worker(item.priority == 0);
            step.start.push(item);
        }
        self.host_pauses = Some(pauses);
        step
    }

    fn advance_hosts(
        &mut self,
        pauses: &mut HostPauses,
        now: Duration,
        free: usize,
        step: &mut Step,
    ) {
        // Läuft und wartet sonst nichts mehr, erreicht ein Host mit weniger Fehlschlägen die Schwelle nicht mehr.
        let idle = self.active == 0
            && self.deferred.is_empty()
            && (self.frontier.ready_len() == 0 || self.started >= self.max_urls);
        let any_blocked = pauses.watches.values().any(|w| pauses.blocks(w));
        let hosts: Vec<String> = pauses.watches.keys().cloned().collect();
        for host in hosts {
            let s = &pauses.settings;
            let (after, min, max_held, max_pause) =
                (s.after, s.min_failures, s.max_held, s.max_pause);
            let first = s.auto_resume.then(|| now + s.probe_first);
            let first_step = s.probe_first;
            let Some(watch) = pauses.watches.get_mut(&host) else {
                continue;
            };
            if watch.pause.is_none() {
                if watch.held.len() < min {
                    // Schweigt auch ein anderer Host, entscheidet dessen Ende mit (siehe `end_pause`).
                    if idle && !any_blocked {
                        self.answered(pauses, &host, now);
                    }
                    continue;
                }
                let detected = watch.since + after;
                if now < detected {
                    step.due = earliest(step.due, detected);
                    if watch.probe.is_none() && watch.held.len() < max_held {
                        let open = self.frontier.parked_len(&host) > 0;
                        if open && watch.next_trial <= now {
                            if self.start_probe(&host, watch, now, free, step) {
                                watch.next_trial = now + watch.trial_step;
                                watch.trial_step *= 2;
                            }
                        } else if open {
                            step.due = earliest(step.due, watch.next_trial);
                        }
                    }
                    continue;
                }
                let mut last = HashMap::new();
                for (item, result) in std::mem::take(&mut watch.held) {
                    last.insert(item.id.0, result);
                    self.refund();
                    self.frontier.park(&host, fresh(&item));
                }
                watch.pause = Some(Pause {
                    since: now,
                    next_probe: first,
                    step: first_step,
                    last,
                });
                pauses.events.push(HostEvent {
                    kind: HostEventKind::Paused,
                    host: host.clone(),
                    duration: now.saturating_sub(watch.since),
                    urls: self.frontier.parked_len(&host) as u64,
                });
            }
            let Some(pause) = &mut watch.pause else {
                continue;
            };
            if let Some(end) = max_pause.map(|max| pause.since + max) {
                if end <= now {
                    self.give_up(pauses, &host, now);
                    continue;
                }
                step.due = earliest(step.due, end);
            }
            if let Some(at) = pause.next_probe.filter(|_| watch.probe.is_none()) {
                if at > now {
                    step.due = earliest(step.due, at);
                } else {
                    self.start_probe(&host, watch, now, free, step);
                }
            }
        }
    }

    /// Startet den Abruf der nächsten wartenden URL des Hosts, wenn Threads und URL-Limit es zulassen.
    fn start_probe(
        &mut self,
        host: &str,
        watch: &mut Watch,
        now: Duration,
        free: usize,
        step: &mut Step,
    ) -> bool {
        if step.start.len() >= free || self.started >= self.max_urls {
            return false;
        }
        let Some(item) = self.frontier.pop_parked(host) else {
            // Alle Einträge im RAM sind verbraucht: neu einreihen, beim nächsten Durchlauf stehen wieder welche bereit.
            self.frontier.unpark(host);
            step.due = earliest(step.due, now + TRIAL_FIRST);
            return false;
        };
        if let Some(pause) = &mut watch.pause {
            pause.next_probe = None;
        }
        watch.probe = Some(item.id.0);
        self.started += 1;
        self.start_worker(item.priority == 0);
        step.start.push(item);
        true
    }

    /// Wartet der ganze Crawl nur noch auf pausierte Hosts?
    fn all_hosts_paused(&self) -> bool {
        let Some(pauses) = &self.host_pauses else {
            return false;
        };
        let probes = pauses
            .watches
            .values()
            .filter(|w| w.probe.is_some())
            .count();
        let min = pauses.settings.min_failures;
        let mut watches = pauses.watches.values();
        watches.clone().any(|w| w.pause.is_some())
            && watches.all(|w| w.pause.is_some() || w.held.len() < min)
            && pauses.settled.is_empty()
            && self.active == probes
            && self.deferred.is_empty()
            && self.frontier.ready_len() == 0
    }

    /// Pausierte Hosts für die Fortschrittsanzeige.
    pub(crate) fn paused_hosts(&self, now: Duration) -> Vec<PausedHost> {
        let Some(pauses) = &self.host_pauses else {
            return Vec::new();
        };
        let paused = pauses.watches.iter().filter_map(|(host, watch)| {
            let pause = watch.pause.as_ref()?;
            Some(PausedHost {
                host: host.clone(),
                since_s: now.saturating_sub(watch.since).as_secs(),
                next_check_s: pause
                    .next_probe
                    .map(|at| at.saturating_sub(now).as_millis().div_ceil(1000) as u64),
                checking: watch.probe.is_some(),
                waiting: self.frontier.parked_len(host) as u64,
            })
        });
        paused.collect()
    }

    /// Ende des Laufs: Was zurückgehalten ist, bleibt Teil der Warteschlange.
    pub(crate) fn restore_held(&mut self) {
        let Some(pauses) = &mut self.host_pauses else {
            return;
        };
        let watched = std::mem::take(&mut pauses.watches);
        let held = watched.into_values().flat_map(|w| w.held);
        let items: Vec<_> = held.chain(pauses.settled.drain(..)).collect();
        for (item, _) in items {
            self.requeue(fresh(&item));
        }
    }

    /// Ergebnis einer URL, die ohne Abruf gespeichert wird: ein entschiedener Fehlschlag oder ein aufgegebener Host.
    fn stored_failure(&mut self, item: &QueueItem) -> Option<Stored> {
        let pauses = self.host_pauses.as_mut()?;
        if let Some(result) = pauses.storing.remove(&item.id.0) {
            return Some(Stored::Settled(result));
        }
        if pauses.given_up.is_empty() {
            return None;
        }
        let last = pauses.given_up.get_mut(host_of(&item.url))?;
        Some(Stored::GivenUp(last.remove(&item.id.0)))
    }
}

enum Stored {
    /// Der Abruf fand statt, sein Ergebnis wurde zurückgehalten.
    Settled(FetchResult),
    /// Der Host ist aufgegeben; letzter Fehler der URL, wenn es einen gab.
    GivenUp(Option<FetchResult>),
}

fn fresh(item: &QueueItem) -> QueueItem {
    QueueItem {
        attempt: 0,
        ..item.clone()
    }
}

fn earliest(a: Option<Duration>, b: Duration) -> Option<Duration> {
    Some(a.map_or(b, |a| a.min(b)))
}

// ---------------------------------------------------------------------------------------------------
// Einhängestellen des Workers

/// Speichert eine URL ohne Abruf, wenn ihr Fehlschlag schon feststeht oder ihr Host aufgegeben ist.
pub(crate) async fn record_without_fetch<F: Fetch>(
    sh: &Arc<Shared<F>>,
    item: &QueueItem,
    url: &Url,
) -> Result<bool, Failure> {
    let stored = sh.lock_core().stored_failure(item);
    let (result, robots) = match stored {
        None => return Ok(false),
        // Die robots.txt ist seit dem Abruf bekannt; „Ignorieren, aber melden“ braucht ihre Entscheidung.
        Some(Stored::Settled(result)) => {
            let check = crate::heap(|| crate::robots_glue::check_robots(sh, url)).await;
            (result, Some(check.decision))
        }
        Some(Stored::GivenUp(last)) => {
            let result = last.unwrap_or_else(|| FetchResult {
                url: url.clone(),
                started_at: sh.clock.now(),
                outcome: FetchOutcome::NoResponse {
                    reason: NoResponseReason::ConnectionError,
                    detail: "Host aufgegeben, kein Abruf".to_string(),
                    elapsed_ms: 0,
                },
            });
            (result, None)
        }
    };
    crate::worker::record_result(sh, item, url, &result, robots.as_ref()).await?;
    Ok(true)
}

/// Unmittelbar vor dem Abruf: Pausiert der Host inzwischen, geht die URL zurück.
pub(crate) fn hold_back<F: Fetch>(sh: &Shared<F>, item: &QueueItem) -> bool {
    sh.lock_core().hold_back(item)
}

/// Nach dem Abruf: `true`, wenn das Ergebnis nicht gespeichert wird, weil der Host vielleicht nicht mehr antwortet.
pub(crate) fn withhold<F: Fetch>(sh: &Shared<F>, item: &QueueItem, result: &FetchResult) -> bool {
    let mut core = sh.lock_core();
    let quiet = core
        .host_pauses
        .as_ref()
        .is_none_or(|p| p.watches.is_empty());
    if quiet && unanswered(result).is_none() {
        return false;
    }
    let now = sh.clock_mono();
    let kept = core.judge(item, result, &sh.cfg, now);
    let restarted = core
        .host_pauses
        .as_mut()
        .map(|p| std::mem::take(&mut p.restarted))
        .unwrap_or_default();
    drop(core);
    // Vor dem nächsten Abruf dieses Hosts, nicht erst in der Steuerschleife.
    restart(sh, restarted);
    kept
}

fn restart<F: Fetch>(sh: &Shared<F>, hosts: Vec<String>) {
    for host in hosts {
        sh.host_pacer.restart_slowly(&host);
    }
}

// ---------------------------------------------------------------------------------------------------
// Einhängestellen der Steuerschleife

/// Ein Durchlauf der Steuerschleife: Eingriffe des Nutzers, dann die fälligen Schritte.
pub(crate) fn step<F: Fetch>(sh: &Shared<F>, threads: usize) -> Step {
    let actions = std::mem::take(
        &mut *sh
            .ctl
            .host_actions
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
    );
    let mut core = sh.lock_core();
    // Der Normalfall fragt die Uhr nicht: Mit fester Uhr bleibt die Crawl-Datei so wiederholbar (CRAWL-124).
    if core
        .host_pauses
        .as_ref()
        .is_none_or(|p| p.watches.is_empty() && p.settled.is_empty())
    {
        return Step::default();
    }
    let now = sh.clock_mono();
    for (host, action) in actions {
        core.host_action(&host, action, now);
    }
    let free = threads.saturating_sub(core.active);
    let step = core.host_step(now, free);
    let restarted = core
        .host_pauses
        .as_mut()
        .map(|p| std::mem::take(&mut p.restarted))
        .unwrap_or_default();
    drop(core);
    restart(sh, restarted);
    step
}

/// Schreibt Ereignisse und den Wechsel in die Crawl-Pause bzw. zurück. `false`, wenn der Writer ausgefallen ist.
pub(crate) async fn report<F: Fetch>(sh: &Shared<F>, writer: &WriterThread) -> bool {
    let (events, change) = {
        let mut core = sh.lock_core();
        let paused = core.all_hosts_paused();
        let Some(pauses) = &mut core.host_pauses else {
            return true;
        };
        let change = (paused != pauses.crawl_paused).then_some(paused);
        pauses.crawl_paused = paused;
        (std::mem::take(&mut pauses.events), change)
    };
    if events.is_empty() && change.is_none() {
        return true;
    }
    let at = sh.clock.now();
    let mut batch = WriteBatch::default();
    for event in events {
        tracing::info!(
            host = event.host.as_str(),
            code = event.code(),
            "Host-Pause"
        );
        batch.events.push(event.crawl_event(at));
        sh.host_pacer.report_host_event(event);
    }
    if let Some(paused) = change {
        let now = sh.clock_mono();
        let mut tracker = sh.progress.lock().unwrap_or_else(|p| p.into_inner());
        if paused {
            tracker.wait_for_hosts(now);
        } else {
            tracker.hosts_answer(now);
            // Ein später fortgesetzter Lauf zählt diese Wartezeit wie jede andere Pause (CRAWL-126).
            batch.meta.push((
                "paused_total_ms".to_string(),
                tracker.paused_total(now).as_millis().to_string(),
            ));
        }
        let (state, since, reason) = if paused {
            (CrawlState::Paused, at.to_db(), PAUSE_REASON)
        } else {
            (CrawlState::Running, String::new(), "")
        };
        batch.meta.extend([
            ("state".to_string(), state.as_str().to_string()),
            ("heartbeat_at".to_string(), at.to_db()),
            ("paused_at".to_string(), since),
            ("pause_reason".to_string(), reason.to_string()),
        ]);
    }
    if sh.writer.send(batch).await.is_err() {
        return false;
    }
    // Wie beim Pausieren (CRAWL-126): Zustand und Warteschlange stehen dauerhaft in der Datei.
    change != Some(true) || writer.checkpoint().await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CRAWL-149
    #[test]
    fn hosts_come_from_stored_addresses() {
        for (url, host) in [
            ("https://site.test/a?b=http://x.test/", "site.test"),
            ("http://site.test:8080", "site.test:8080"),
            ("http://nutzer:wort@site.test?q", "site.test"),
            ("http://[::1]:80/x", "[::1]:80"),
        ] {
            assert_eq!(host_of(url), host, "{url}");
        }
    }

    // spec: CRAWL-149
    #[test]
    fn unlimited_pauses_end_after_an_hour_on_the_command_line() {
        let mut cfg = CrawlConfig::default();
        let max = |cfg: &CrawlConfig, kind| HostPauses::new(cfg, kind).unwrap().settings.max_pause;
        assert_eq!(max(&cfg, "app"), Some(Duration::from_secs(30 * 60)));
        cfg.speed.unresponsive.max_pause_min = 0;
        assert_eq!(max(&cfg, "app"), None);
        assert_eq!(max(&cfg, "cli"), Some(Duration::from_secs(60 * 60)));
        cfg.speed.unresponsive.enabled = false;
        assert!(HostPauses::new(&cfg, "app").is_none());
    }

    // spec: CRAWL-149
    #[test]
    fn events_name_host_duration_and_urls() {
        let event = |kind| HostEvent {
            kind,
            host: "down.site.test".into(),
            duration: Duration::from_secs(61),
            urls: 12,
        };
        for (kind, code) in [
            (HostEventKind::Paused, "host_paused"),
            (HostEventKind::Resumed, "host_resumed"),
            (HostEventKind::Abandoned, "host_abandoned"),
        ] {
            let e = event(kind);
            assert_eq!(e.code(), code);
            let text = e.message();
            assert!(text.starts_with("Host down.site.test: "), "{text}");
            assert!(text.contains("61 s") && text.contains("12 URLs"), "{text}");
        }
    }
}
