//! Host-Pause bei Nichtantwort (CRAWL-149): Antwortet ein Host gar nicht mehr, warten seine URLs, statt als „keine
//! Antwort“ abgearbeitet zu werden.
//!
//! Der Zustand liegt im [`Core`] neben der Warteschlange, damit Erkennung, Zurückstellen und Einreihen unter einer
//! Sperre geschehen. Tempo und Parallelität bleiben Sache von [`crate::host_pace`], Wiederholungen von
//! [`crate::retry`]; die Zeit kommt als `Clock::monotonic` von außen.
//!
//! Ablauf je Host:
//! 1. **Verdacht.** Ein endgültiger Fehlschlag wird zurückgehalten statt gespeichert. Bleibt es im Fenster bei weniger als
//!    `min_failures`, werden die Fehlschläge gespeichert; nur Beginn und Anzahl zählen weiter, damit auch ein langsam
//!    ausfallender Host auffällt. Schweigt gleichzeitig ein anderer Host, warten sie auf dessen Ausgang (es kann die eigene
//!    Verbindung sein), insgesamt höchstens [`MAX_FEW_HELD`]. Ab `min_failures` in Folge startet der Host bis zum Ende des
//!    Fensters nur noch einzelne Versuche mit wachsendem Abstand; so bleiben es höchstens `min_failures` + Threads
//!    zurückgehaltene Abrufe. Eine Antwort beendet den Verdacht, die Fehlschläge werden dann gespeichert.
//! 2. **Pause.** Sind Fenster und Mindestzahl erreicht, gehen die Fehlschläge zurück in die Warteschlange des Hosts. Es
//!    gibt nur noch Prüfabrufe.
//!    Ist der Host nachweislich da und hat nur tote URLs, entscheidet beim nächsten Verdacht sofort eine Gegenprobe an einer
//!    schon beantworteten URL; nur wenn sie scheitert, folgt die gewöhnliche Erkennung.
//! 3. **Ende.** Eine Antwort oder „Fortsetzen“ reiht alles wieder ein; der Host beginnt langsam. Nach der Höchstdauer
//!    oder mit „Host aufgeben“ werden die wartenden URLs ohne Abruf als nicht beantwortet gespeichert.
//!
//! Ein Durchlauf betrachtet nur Hosts mit fälligem Schritt: `agenda` (Verdacht und Pause) und `few` (wenige Fehlschläge) sind
//! nach Fälligkeit geordnet.
//!
//! Gemessen wird je Hostname (mit ausdrücklich genanntem Port); http und https zählen zusammen.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use os_fetch::robots::RobotsDecision;
use os_fetch::{Fetch, FetchOutcome, FetchResult};
use os_model::{
    CrawlConfig, CrawlEvent, CrawlState, NoResponseReason, PausedHost, Timestamp, UrlId, WriteBatch,
};
use url::Url;

use crate::frontier::{Core, Purpose, QueueItem};
use crate::retry::{self, RetryDecision};
use crate::worker::{Failure, Shared, STOP_NONE};
use crate::writer_thread::WriterThread;

/// Wert von `crawl_meta.pause_reason`, solange der ganze Crawl auf Hosts wartet.
pub use os_store::control::NO_RESPONSE as PAUSE_REASON;
/// Größter Abstand der Prüfabrufe.
const PROBE_MAX: Duration = Duration::from_secs(600);
/// Höchstdauer auf der Kommandozeile bei `max_pause_min = 0`.
const CLI_MAX_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Erster Abstand der einzelnen Versuche während des Verdachts.
const TRIAL_FIRST: Duration = Duration::from_secs(1);

/// So viele Fehlschläge von Hosts unterhalb von `min_failures` werden insgesamt höchstens zurückgehalten.
const MAX_FEW_HELD: usize = 1_000;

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
    /// Bei der Erkennung ohne Pause aufgegeben: ein toter externer Host.
    Dead,
}

/// Beginn oder Ende einer Host-Pause (Crawl-Log, Kommandozeile, App).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEvent {
    pub kind: HostEventKind,
    pub host: String,
    /// `Paused`, `Dead`: Zeit ohne Antwort; sonst Dauer der Pause.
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
            HostEventKind::Abandoned | HostEventKind::Dead => {
                os_store::restrictions::HOST_ABANDONED
            }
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
            HostEventKind::Dead => format!(
                "Host {host}: antwortet seit {s} s nicht, aufgegeben; {urls} URLs ohne Antwort gespeichert"
            ),
        }
    }

    fn crawl_event(&self, at: Timestamp) -> CrawlEvent {
        let kind = match self.kind {
            HostEventKind::Resumed => "info",
            HostEventKind::Paused | HostEventKind::Abandoned | HostEventKind::Dead => "warn",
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
pub(crate) fn unanswered(result: &FetchResult) -> Option<u32> {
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
    auto_resume: bool,
    probe_first: Duration,
    max_pause: Option<Duration>,
}

/// Letzter Fehler je URL, in der Reihenfolge der Versuche nummeriert (ab 1).
type Failures = HashMap<i64, (u64, FetchResult)>;

/// Nach dem Ende einer Pause durch eine Antwort: URLs, die davor gescheitert sind, haben noch einen Versuch.
struct Resumed {
    last: Failures,
    /// Ist der Host nachweislich da? Dann gilt das Scheitern des zweiten Versuchs der URL und nicht dem Host.
    alive: bool,
}

/// Wodurch eine Pause endet.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// Antwort auf eine wartende URL.
    Answer,
    /// Antwort auf den erneuten Abruf einer schon beantworteten URL.
    Repeated,
    User,
}

struct Pause {
    since: Duration,
    next_probe: Option<Duration>,
    step: Duration,
    /// Gescheiterte, erneut wartende URLs.
    last: Failures,
    /// Ist als Nächstes eine schon beantwortete URL an der Reihe? Nach jedem gescheiterten Prüfabruf wechselt es.
    known_next: bool,
    /// Gescheiterte Prüfabrufe schon beantworteter URLs; die Reihe beginnt je Pause vorn.
    turn: usize,
    /// Beantwortete URLs aus der Crawl-Datei, wenn der Host in diesem Lauf noch keine beantwortet hat.
    stored: Vec<QueueItem>,
}

struct Watch {
    /// Beginn der Zeit ohne Antwort.
    since: Duration,
    /// Fehlschläge in Folge, auch schon gespeicherte.
    failures: usize,
    /// Zurückgehaltene Fehlschläge; ihre Reservierung im URL-Limit bleibt bestehen.
    held: Vec<(QueueItem, FetchResult)>,
    /// Laufender einzelner Versuch bzw. Prüfabruf.
    probe: Option<i64>,
    next_trial: Duration,
    trial_step: Duration,
    recheck: Recheck,
    pause: Option<Pause>,
}

/// Gegenprobe eines Hosts, der nachweislich da ist und tote URLs hat: einmal je Verdacht statt der vollen Erkennungszeit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recheck {
    /// Keine vorgesehen oder schon gescheitert: Es gilt die gewöhnliche Erkennung.
    None,
    Due,
    /// Bis zu ihrem Ergebnis ruht die Erkennung.
    Running,
}

impl Watch {
    fn new(since: Duration, failures: usize) -> Self {
        Watch {
            since,
            failures,
            held: Vec::new(),
            probe: None,
            next_trial: Duration::ZERO,
            trial_step: TRIAL_FIRST,
            recheck: Recheck::None,
            pause: None,
        }
    }
}

/// Zustand der nicht antwortenden Hosts eines Laufs. `watches` ändert sich nur über [`attach`](Self::attach) und
/// [`detach`](Self::detach), die alle Ordnungen und Zähler mitführen.
pub(crate) struct HostPauses {
    settings: Settings,
    /// Hosts mit zurückgehaltenen Fehlschlägen oder Pause.
    watches: HashMap<String, Watch>,
    /// Hosts, deren wenige Fehlschläge gespeichert sind: Beginn der Zeit ohne Antwort und Fehlschläge in Folge.
    quiet: HashMap<String, (Duration, usize)>,
    /// Hosts unterhalb von `min_failures`, nach Beginn (und damit nach Fälligkeit) geordnet.
    few: BTreeSet<(Duration, String)>,
    few_held: usize,
    /// Hosts ohne reguläre Abrufe: Verdacht mit erreichter Mindestzahl oder Pause.
    blocked: BTreeSet<String>,
    paused: usize,
    /// Nächster Schritt der Hosts in `blocked`.
    agenda: BTreeSet<(Duration, String)>,
    /// Laufende einzelne Versuche und Prüfabrufe.
    probing: HashMap<i64, String>,
    held: usize,
    /// Aufgegebene Hosts mit den letzten Fehlern ihrer URLs. Sie gelten bis zum Ende des Laufs als aufgegeben, sonst
    /// hielte jede später gefundene URL den Crawl erneut auf.
    given_up: BTreeMap<String, Failures>,
    resumed: HashMap<String, Resumed>,
    /// Hosts, deren Pause eine schon beantwortete URL beendet hat: Sie antworten, haben aber tote URLs. Dazu die Zahl der
    /// seit der letzten Antwort gescheiterten Gegenproben.
    alive: HashMap<String, usize>,
    /// Zahl der Fehlschläge, für die Reihenfolge in [`Failures`].
    tries: u64,
    /// Prüfabrufe schon beantworteter URLs: Ihr Ergebnis wird weder gespeichert noch gezählt.
    repeated: HashSet<i64>,
    /// Endgültige Fehlschläge, die noch gespeichert werden.
    settled: VecDeque<(QueueItem, FetchResult)>,
    /// Letzter Fehler von URLs, deren Wiederholung (CRAWL-097) noch aussteht: Wird ihr Host vorher aufgegeben, ist er ihr
    /// Fehlerstatus. Höchstens so viele wie zurückgestellte Wiederholungen.
    retrying: HashMap<i64, FetchResult>,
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
                auto_resume: c.auto_resume,
                probe_first: Duration::from_secs(u64::from(c.probe_interval_s.max(1)))
                    .min(PROBE_MAX),
                max_pause,
            },
            watches: HashMap::new(),
            quiet: HashMap::new(),
            few: BTreeSet::new(),
            few_held: 0,
            blocked: BTreeSet::new(),
            paused: 0,
            agenda: BTreeSet::new(),
            probing: HashMap::new(),
            held: 0,
            given_up: BTreeMap::new(),
            resumed: HashMap::new(),
            alive: HashMap::new(),
            tries: 0,
            repeated: HashSet::new(),
            settled: VecDeque::new(),
            retrying: HashMap::new(),
            storing: HashMap::new(),
            events: Vec::new(),
            restarted: Vec::new(),
            crawl_paused: false,
        }))
    }

    fn blocks(&self, watch: &Watch) -> bool {
        watch.pause.is_some() || watch.failures >= self.settings.min_failures
    }

    /// Fälligkeit des nächsten Schritts eines Hosts in `blocked`; `None`, wenn nur ein Ereignis weiterführt.
    fn due(&self, watch: &Watch) -> Option<Duration> {
        let idle = watch.probe.is_none();
        match &watch.pause {
            Some(pause) => {
                let end = self.settings.max_pause.map(|max| pause.since + max);
                end.into_iter()
                    .chain(pause.next_probe.filter(|_| idle))
                    .min()
            }
            None if watch.recheck == Recheck::Due && idle => Some(Duration::ZERO),
            None if watch.recheck == Recheck::Running => None,
            None => {
                let detected = watch.since + self.settings.after;
                Some(if idle {
                    detected.min(watch.next_trial)
                } else {
                    detected
                })
            }
        }
    }

    fn attach(&mut self, host: String, watch: Watch) {
        if self.blocks(&watch) {
            self.blocked.insert(host.clone());
            self.paused += usize::from(watch.pause.is_some());
            if let Some(due) = self.due(&watch) {
                self.agenda.insert((due, host.clone()));
            }
            if let Some(id) = watch.probe {
                self.probing.insert(id, host.clone());
            }
        } else if watch.held.is_empty() {
            self.quiet.insert(host, (watch.since, watch.failures));
            return;
        } else {
            self.few.insert((watch.since, host.clone()));
            self.few_held += watch.held.len();
        }
        self.held += watch.held.len();
        self.watches.insert(host, watch);
    }

    fn detach(&mut self, host: &str) -> Option<Watch> {
        let watch = self.watches.remove(host)?;
        self.held -= watch.held.len();
        if self.blocks(&watch) {
            self.blocked.remove(host);
            self.paused -= usize::from(watch.pause.is_some());
            if let Some(due) = self.due(&watch) {
                self.agenda.remove(&(due, host.to_string()));
            }
            if let Some(id) = watch.probe {
                self.probing.remove(&id);
            }
        } else {
            self.few.remove(&(watch.since, host.to_string()));
            self.few_held -= watch.held.len();
        }
        Some(watch)
    }

    /// Host der Adresse, wenn für ihn keine regulären Abrufe starten.
    fn blocked<'a>(&self, item: &'a QueueItem) -> Option<&'a str> {
        if self.blocked.is_empty() {
            return None;
        }
        let host = host_of(&item.url);
        let watch = self.watches.get(host)?;
        (watch.probe != Some(item.id.0) && self.blocks(watch)).then_some(host)
    }

    /// Entnimmt die URL den zweiten Versuchen nach einer Pause; `true`, wenn ihr Scheitern gespeichert wird, ohne für die
    /// Erkennung zu zählen.
    fn second_try(&mut self, host: &str, id: i64) -> bool {
        let Some(resumed) = self.resumed.get_mut(host) else {
            return false;
        };
        let found = resumed.last.remove(&id).is_some();
        let alive = resumed.alive;
        if resumed.last.is_empty() {
            self.resumed.remove(host);
        }
        found && alive
    }

    fn held(&self) -> usize {
        self.held + self.settled.len()
    }

    /// Speichert die Fehlschläge des Hosts, der am längsten wartet; Beginn und Anzahl zählen weiter.
    fn settle_oldest(&mut self) {
        let Some((_, host)) = self.few.first().cloned() else {
            return;
        };
        if let Some(mut watch) = self.detach(&host) {
            self.settled.extend(watch.held.drain(..));
            self.attach(host, watch);
        }
    }
}

/// Was der Lauf über seine Hosts weiß.
pub(crate) trait Hosts {
    /// Ist der Host dieser URL, der seit `since` nicht antwortet, ein toter externer Host?
    fn is_dead(&self, url: &str, since: Duration) -> bool;
    /// Einträge der URLs, die der Host in diesem Lauf zuletzt beantwortet hat, die jüngste zuerst.
    fn last_answered(&self, host: &str) -> Vec<QueueItem>;
}

/// Auftrag für [`look_up`]: einmal je Pause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lookup {
    host: String,
    /// Eine gescheiterte URL des Hosts. Gesucht wird unter ihrem Schema, denn dessen robots.txt ist schon geladen.
    url: Box<str>,
}

/// Nächste Schritte der Steuerschleife.
#[derive(Default)]
pub(crate) struct Step {
    /// Sofort zu startende Abrufe (Prüfabrufe) und zu speichernde Fehlschläge; Worker und Limit sind schon gebucht.
    pub start: Vec<QueueItem>,
    /// Neu pausierte Hosts, deren beantwortete URLs nur die Crawl-Datei kennt.
    pub lookups: Vec<Lookup>,
    /// Wann der nächste Schritt fällig ist.
    pub due: Option<Duration>,
    /// Betrachtete Hosts.
    pub examined: usize,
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
        pauses.retrying.remove(&item.id.0);
        let kept = match unanswered(result) {
            None => {
                // Auch ein TLS-Fehler oder eine unlesbare Antwort kommt vom Host: Warten ändert daran nichts. Lief der
                // Abruf schon vor dem ersten Fehlschlag, sagt seine Antwort nichts über die Zeit danach.
                let watched = pauses.watches.get(host).map(|w| w.since);
                let since = watched.or_else(|| pauses.quiet.get(host).map(|q| q.0));
                if let Some(resumed) = pauses.resumed.get_mut(host) {
                    resumed.alive = true;
                }
                if since.is_some_and(|since| since < started(result, now)) {
                    self.answered(&mut pauses, host, End::Answer, now);
                }
                pauses.second_try(host, item.id.0);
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
        let paused = pauses.watches.get(host).is_some_and(|w| w.pause.is_some());
        if !paused && retry::decide(result, item.attempt, cfg) != RetryDecision::Done {
            pauses.retrying.insert(item.id.0, result.clone());
            return false;
        }
        if !paused && pauses.second_try(host, item.id.0) {
            return false;
        }
        let mut watch = pauses.detach(host).unwrap_or_else(|| {
            let begin = now.saturating_sub(Duration::from_millis(u64::from(elapsed_ms)));
            let (since, failures) = pauses.quiet.remove(host).unwrap_or((begin, 0));
            Watch::new(since, failures)
        });
        let probed = watch.probe.take_if(|id| *id == item.id.0).is_some();
        if let Some(pause) = &mut watch.pause {
            if probed {
                pause.step = (pause.step * 2).min(PROBE_MAX);
                pause.next_probe = pauses.settings.auto_resume.then(|| now + pause.step);
                pause.known_next = true;
            }
            pauses.tries += 1;
            pause.last.insert(item.id.0, (pauses.tries, result.clone()));
            self.refund();
            self.frontier.park(host, fresh(item));
        } else {
            watch.held.push((item.clone(), result.clone()));
            watch.failures += 1;
            if watch.failures == pauses.settings.min_failures {
                watch.next_trial = now + watch.trial_step;
                if pauses.alive.contains_key(host) {
                    watch.recheck = Recheck::Due;
                }
            }
        }
        pauses.attach(host.to_string(), watch);
        true
    }

    /// Der Host hat geantwortet: zurückgehaltene Fehlschläge gelten, eine Pause endet.
    fn answered(&mut self, pauses: &mut HostPauses, host: &str, end: End, now: Duration) {
        pauses.quiet.remove(host);
        if let Some(watch) = pauses.detach(host) {
            pauses.settled.extend(watch.held);
            self.end_pause(pauses, host, watch.pause, end, now);
        }
    }

    fn end_pause(
        &mut self,
        pauses: &mut HostPauses,
        host: &str,
        pause: Option<Pause>,
        end: End,
        now: Duration,
    ) {
        if let Some(pause) = pause {
            if end == End::Repeated {
                pauses.alive.insert(host.to_string(), 0);
            }
            if end != End::User && !pause.last.is_empty() {
                let resumed = Resumed {
                    last: pause.last,
                    alive: end == End::Repeated,
                };
                pauses.resumed.insert(host.to_string(), resumed);
            }
            pauses.events.push(HostEvent {
                kind: HostEventKind::Resumed,
                host: host.to_string(),
                duration: now.saturating_sub(pause.since),
                urls: self.frontier.parked_len(host) as u64,
            });
            pauses.restarted.push(host.to_string());
            // War es ein Ausfall der eigenen Verbindung, haben auch die wenigen URLs anderer Hosts einen neuen Versuch.
            let few: Vec<String> = pauses.few.iter().map(|(_, h)| h.clone()).collect();
            for watch in few.iter().filter_map(|h| pauses.detach(h)) {
                for (item, _) in watch.held {
                    self.requeue(fresh(&item));
                }
            }
        }
        self.frontier.unpark(host);
    }

    fn give_up(&mut self, pauses: &mut HostPauses, host: &str, now: Duration) {
        let Some(pause) = pauses.detach(host).and_then(|w| w.pause) else {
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
        let paused = pauses.watches.get(host).is_some_and(|w| w.pause.is_some());
        if paused {
            match action {
                HostAction::Check => {
                    if let Some(mut watch) = pauses.detach(host) {
                        if let Some(pause) = watch.pause.as_mut().filter(|_| watch.probe.is_none())
                        {
                            pause.next_probe = Some(now);
                        }
                        pauses.attach(host.to_string(), watch);
                    }
                }
                HostAction::Resume => self.answered(&mut pauses, host, End::User, now),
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
        let Some(host) = pauses.probing.get(&id).cloned() else {
            return;
        };
        if let Some(mut watch) = pauses.detach(&host) {
            watch.probe = None;
            watch.recheck = Recheck::None;
            if let Some(pause) = &mut watch.pause {
                pause.next_probe = Some(Duration::ZERO);
            }
            pauses.attach(host, watch);
        }
    }

    /// Erkennung, Prüfabrufe, Höchstdauer und das Speichern entschiedener Fehlschläge; höchstens `free` neue Worker.
    pub(crate) fn host_step(&mut self, now: Duration, free: usize, hosts: &dyn Hosts) -> Step {
        let mut step = Step::default();
        let Some(mut pauses) = self.host_pauses.take() else {
            return step;
        };
        if !pauses.watches.is_empty() {
            self.advance_hosts(&mut pauses, now, free, hosts, &mut step);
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
        hosts: &dyn Hosts,
        step: &mut Step,
    ) {
        while let Some((_, host)) = pauses
            .agenda
            .first()
            .filter(|(due, _)| *due <= now)
            .cloned()
        {
            step.examined += 1;
            // Ohne freien Worker geht es weiter, sobald einer fertig ist.
            if !self.advance_host(pauses, host, now, free, hosts, step) {
                break;
            }
        }
        // Läuft und wartet sonst nichts mehr, erreicht ein Host mit weniger Fehlschlägen die Schwelle nicht mehr.
        let idle = self.active == 0
            && self.deferred.is_empty()
            && (self.frontier.ready_len() == 0 || self.started >= self.max_urls);
        let after = pauses.settings.after;
        while let Some(since) = pauses.few.first().map(|(since, _)| *since) {
            // Schweigt auch ein anderer Host, entscheidet dessen Ende mit (siehe `end_pause`).
            let over = pauses.blocked.is_empty() && (idle || since + after <= now);
            if !over && pauses.few_held <= MAX_FEW_HELD {
                break;
            }
            step.examined += 1;
            pauses.settle_oldest();
        }
        let agenda = pauses.agenda.first().map(|(due, _)| *due);
        let few = pauses.few.first().map(|(since, _)| *since + after);
        step.due = agenda
            .into_iter()
            .chain(few.filter(|_| pauses.blocked.is_empty()))
            .filter(|due| *due > now)
            .min();
    }

    /// Fälliger Schritt eines Hosts in `blocked`; `false`, wenn dafür ein Worker fehlt.
    #[allow(clippy::too_many_arguments)]
    fn advance_host(
        &mut self,
        pauses: &mut HostPauses,
        host: String,
        now: Duration,
        free: usize,
        hosts: &dyn Hosts,
        step: &mut Step,
    ) -> bool {
        let Some(mut watch) = pauses.detach(&host) else {
            return false;
        };
        if watch.pause.is_none() && watch.recheck == Recheck::Due {
            if step.start.len() >= free {
                pauses.attach(host, watch);
                return false;
            }
            let turn = pauses.alive.get(&host).copied().unwrap_or(0);
            let started =
                self.start_repeat(pauses, &mut watch, hosts.last_answered(&host), turn, step);
            watch.recheck = if started {
                Recheck::Running
            } else {
                Recheck::None
            };
            pauses.attach(host, watch);
            return true;
        }
        let s = &pauses.settings;
        if watch.pause.is_none() && watch.since + s.after <= now {
            let given_up = watch
                .held
                .last()
                .is_some_and(|(item, _)| hosts.is_dead(&item.url, watch.since));
            let mut last = pauses
                .resumed
                .remove(&host)
                .map_or_else(HashMap::new, |r| r.last);
            let failed = watch.held.last().map(|(item, _)| item.url.clone());
            for (item, result) in std::mem::take(&mut watch.held) {
                pauses.tries += 1;
                last.insert(item.id.0, (pauses.tries, result));
                self.refund();
                self.frontier.park(&host, fresh(&item));
            }
            if given_up {
                pauses.events.push(HostEvent {
                    kind: HostEventKind::Dead,
                    host: host.clone(),
                    duration: now.saturating_sub(watch.since),
                    urls: self.frontier.parked_len(&host) as u64,
                });
                self.frontier.unpark(&host);
                pauses.given_up.insert(host, last);
                return true;
            }
            if let Some(url) = failed.filter(|_| hosts.last_answered(&host).is_empty()) {
                step.lookups.push(Lookup {
                    host: host.clone(),
                    url,
                });
            }
            watch.pause = Some(Pause {
                since: now,
                next_probe: s.auto_resume.then(|| now + s.probe_first),
                step: s.probe_first,
                last,
                known_next: false,
                turn: 0,
                stored: Vec::new(),
            });
            pauses.events.push(HostEvent {
                kind: HostEventKind::Paused,
                host: host.clone(),
                duration: now.saturating_sub(watch.since),
                urls: self.frontier.parked_len(&host) as u64,
            });
            pauses.attach(host, watch);
            return true;
        }
        let max = s.max_pause;
        if watch
            .pause
            .as_ref()
            .is_some_and(|p| max.is_some_and(|max| p.since + max <= now))
        {
            pauses.attach(host.clone(), watch);
            self.give_up(pauses, &host, now);
            return true;
        }
        if step.start.len() >= free {
            pauses.attach(host, watch);
            return false;
        }
        let started = self.start_probe(pauses, &host, &mut watch, hosts, step);
        match &mut watch.pause {
            Some(pause) => pause.next_probe = (!started).then(|| now + TRIAL_FIRST),
            None => {
                watch.next_trial = now + watch.trial_step;
                if started {
                    watch.trial_step *= 2;
                }
            }
        }
        pauses.attach(host, watch);
        true
    }

    /// Startet den Abruf einer noch nicht versuchten URL des Hosts, wenn das URL-Limit es zulässt. In der Pause wechselt er
    /// nach einem Fehlschlag mit den zuletzt beantworteten URLs ab: An lauter toten URLs wäre nie zu erkennen, dass der
    /// Host da ist.
    fn start_probe(
        &mut self,
        pauses: &mut HostPauses,
        host: &str,
        watch: &mut Watch,
        hosts: &dyn Hosts,
        step: &mut Step,
    ) -> bool {
        if self.started >= self.max_urls {
            return false;
        }
        let tried = watch.pause.as_ref().map(|p| &p.last);
        let next = self.frontier.next_parked(host, |item| {
            let failed = tried.and_then(|t| t.get(&item.id.0)).map(|(n, _)| *n);
            failed.unwrap_or(u64::from(item.attempt > 0))
        });
        let exhausted = next.is_none_or(|(tried, _)| tried > 0);
        if let Some(pause) = watch.pause.as_mut().filter(|p| p.known_next || exhausted) {
            let mut known = hosts.last_answered(host);
            if known.is_empty() {
                known.clone_from(&pause.stored);
            }
            let turn = pause.turn;
            if self.start_repeat(pauses, watch, known, turn, step) {
                return true;
            }
        }
        let popped = next.and_then(|(_, id)| self.frontier.pop_parked(host, id));
        let Some(item) = popped else {
            // Alle Einträge im RAM sind verbraucht: neu einreihen, beim nächsten Durchlauf stehen wieder welche bereit.
            self.frontier.unpark(host);
            return false;
        };
        watch.probe = Some(item.id.0);
        self.started += 1;
        self.start_worker(item.priority == 0);
        step.start.push(item);
        true
    }

    /// Ruft eine der schon beantworteten URLs `known` erneut ab, die `turn`-te reihum; `false`, wenn es keine gibt.
    fn start_repeat(
        &mut self,
        pauses: &mut HostPauses,
        watch: &mut Watch,
        mut known: Vec<QueueItem>,
        turn: usize,
        step: &mut Step,
    ) -> bool {
        if known.is_empty() {
            return false;
        }
        let item = known.swap_remove(turn % known.len());
        watch.probe = Some(item.id.0);
        pauses.repeated.insert(item.id.0);
        self.start_worker(item.priority == 0);
        step.start.push(item);
        true
    }

    /// Ergebnis des Abrufs einer schon beantworteten URL: Prüfabruf einer Pause oder Gegenprobe. `true`, wenn der Host eine
    /// Gegenprobe beantwortet hat.
    fn judge_repeated(&mut self, id: i64, host: &str, answered: bool, now: Duration) -> bool {
        let Some(mut pauses) = self.host_pauses.take() else {
            return false;
        };
        let mut rechecked = false;
        // Hat der Nutzer die Pause inzwischen beendet, hat das Ergebnis keine Bedeutung mehr.
        if pauses
            .watches
            .get(host)
            .is_some_and(|w| w.probe == Some(id))
        {
            if answered {
                rechecked = pauses.watches[host].recheck == Recheck::Running;
                // Die beantwortete URL ist jetzt die jüngste, die Reihe beginnt bei ihr.
                if let Some(turn) = pauses.alive.get_mut(host) {
                    *turn = 0;
                }
                self.answered(&mut pauses, host, End::Repeated, now);
            } else if let Some(mut watch) = pauses.detach(host) {
                watch.probe = None;
                if std::mem::replace(&mut watch.recheck, Recheck::None) == Recheck::Running {
                    watch.next_trial = now + watch.trial_step;
                    if let Some(turn) = pauses.alive.get_mut(host) {
                        *turn += 1;
                    }
                }
                if let Some(pause) = &mut watch.pause {
                    pause.step = (pause.step * 2).min(PROBE_MAX);
                    pause.next_probe = pauses.settings.auto_resume.then(|| now + pause.step);
                    pause.known_next = false;
                    pause.turn += 1;
                }
                pauses.attach(host.to_string(), watch);
            }
        }
        self.host_pauses = Some(pauses);
        rechecked
    }

    /// Beantwortete URLs aus der Crawl-Datei für die laufende Pause.
    fn know_stored(&mut self, host: &str, items: Vec<QueueItem>) {
        let watch = self
            .host_pauses
            .as_mut()
            .and_then(|p| p.watches.get_mut(host));
        if let Some(pause) = watch.and_then(|w| w.pause.as_mut()) {
            pause.stored = items;
        }
    }

    /// Wartet der ganze Crawl nur noch auf pausierte Hosts?
    fn all_hosts_paused(&self) -> bool {
        let Some(pauses) = &self.host_pauses else {
            return false;
        };
        !pauses.blocked.is_empty()
            && pauses.paused == pauses.blocked.len()
            && pauses.settled.is_empty()
            && self.active == pauses.probing.len()
            && self.deferred.is_empty()
            && self.frontier.ready_len() == 0
    }

    /// Hosts, die seit dem letzten Aufruf langsam neu beginnen.
    fn take_restarted(&mut self) -> Vec<String> {
        let pauses = self.host_pauses.as_mut();
        pauses.map_or_else(Vec::new, |p| std::mem::take(&mut p.restarted))
    }

    /// Pausierte Hosts für die Fortschrittsanzeige.
    pub(crate) fn paused_hosts(&self, now: Duration) -> Vec<PausedHost> {
        let Some(pauses) = &self.host_pauses else {
            return Vec::new();
        };
        let paused = pauses.blocked.iter().filter_map(|host| {
            let watch = pauses.watches.get(host)?;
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
        let hosts: Vec<String> = pauses.watches.keys().cloned().collect();
        let watched = hosts.iter().filter_map(|h| pauses.detach(h));
        let held: Vec<_> = watched.flat_map(|w| w.held).collect();
        let items: Vec<_> = held.into_iter().chain(pauses.settled.drain(..)).collect();
        for (item, _) in items {
            self.requeue(fresh(&item));
        }
    }

    /// Ergebnis einer URL, die ohne Abruf gespeichert wird: ein entschiedener Fehlschlag oder ein aufgegebener Host.
    fn stored_failure(&mut self, item: &QueueItem) -> Option<Stored> {
        let pauses = self.host_pauses.as_mut()?;
        if pauses.repeated.remove(&item.id.0) {
            return Some(Stored::Repeat);
        }
        if let Some(result) = pauses.storing.remove(&item.id.0) {
            return Some(Stored::Settled(result));
        }
        if pauses.given_up.is_empty() {
            return None;
        }
        let last = pauses.given_up.get_mut(host_of(&item.url))?;
        let last = last.remove(&item.id.0).map(|(_, r)| r);
        let retrying = pauses.retrying.remove(&item.id.0);
        Some(Stored::GivenUp(last.or(retrying)))
    }
}

enum Stored {
    /// Nichts zu speichern: Prüfabruf einer schon beantworteten URL.
    Repeat,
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

// ---------------------------------------------------------------------------------------------------
// Einhängestellen des Workers

/// Speichert eine URL ohne Abruf, wenn ihr Fehlschlag schon feststeht oder ihr Host aufgegeben ist, oder führt einen
/// Prüfabruf aus, dessen Antwort nicht gespeichert wird. `None`: Die URL wird regulär abgerufen, sonst wie `run_item`.
pub(crate) async fn without_regular_fetch<F: Fetch>(
    sh: &Arc<Shared<F>>,
    item: &QueueItem,
    url: &Url,
) -> Result<Option<bool>, Failure> {
    let stored = sh.lock_core().stored_failure(item);
    let (result, robots) = match stored {
        None => return Ok(None),
        Some(Stored::Repeat) => {
            repeat(sh, item, url).await;
            return Ok(Some(false));
        }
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
    Ok(Some(true))
}

/// Ruft eine schon beantwortete URL erneut ab, nur um zu erfahren, ob ihr Host da ist.
async fn repeat<F: Fetch>(sh: &Shared<F>, item: &QueueItem, url: &Url) {
    // Eine URL aus der Crawl-Datei kann inzwischen gesperrt sein (geänderte Einstellungen); dann ist die nächste dran.
    let check = crate::heap(|| crate::robots_glue::check_robots(sh, url)).await;
    if matches!(check.decision, RobotsDecision::Blocked { .. }) {
        let now = sh.clock_mono();
        sh.lock_core()
            .judge_repeated(item.id.0, host_of(&item.url), false, now);
        return;
    }
    let stopped = || sh.ctl.stop.load(Ordering::SeqCst) != STOP_NONE;
    let _host = sh.host_pacer.acquire(url).await;
    let delay = sh.gate.crawl_delay(&url.origin().ascii_serialization());
    if stopped() {
        return;
    }
    sh.host_pacer
        .before_fetch(url, delay, &sh.cfg, &*sh.clock)
        .await;
    if stopped() {
        return;
    }
    let start_delay = sh.fetcher.start_delay();
    if !start_delay.is_zero() {
        sh.host_pacer.sleep_unless_cancelled(start_delay).await;
        if stopped() {
            return;
        }
    }
    let result = crate::worker::send(sh, item, url).await;
    sh.host_pacer
        .on_item_result(url, Some(item), &result, &sh.cfg, &*sh.clock);
    let answered = unanswered(&result).is_none();
    let now = sh.clock_mono();
    let mut core = sh.lock_core();
    let host = host_of(&item.url);
    let rechecked = core.judge_repeated(item.id.0, host, answered, now);
    let restarted = core.take_restarted();
    drop(core);
    if rechecked {
        sh.host_pacer.end_slow_restart(host);
    }
    restart(sh, restarted);
}

/// Unmittelbar vor dem Abruf: Pausiert der Host inzwischen, geht die URL zurück.
pub(crate) fn hold_back<F: Fetch>(sh: &Shared<F>, item: &QueueItem) -> bool {
    sh.lock_core().hold_back(item)
}

/// Nach dem Abruf: `true`, wenn das Ergebnis nicht gespeichert wird, weil der Host vielleicht nicht mehr antwortet.
pub(crate) fn withhold<F: Fetch>(sh: &Shared<F>, item: &QueueItem, result: &FetchResult) -> bool {
    let mut core = sh.lock_core();
    if unanswered(result).is_none() {
        // Der Normalfall fragt die Uhr nicht (CRAWL-124).
        let Some(p) = &mut core.host_pauses else {
            return false;
        };
        if p.watches.is_empty() && p.quiet.is_empty() && p.resumed.is_empty() {
            p.retrying.remove(&item.id.0);
            return false;
        }
    }
    let now = sh.clock_mono();
    let kept = core.judge(item, result, &sh.cfg, now);
    let restarted = core.take_restarted();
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

impl<F: Fetch> Hosts for Shared<F> {
    /// Externer Host, der in diesem Lauf nie geantwortet hat, während seit `since` ein anderer Host antwortete.
    fn is_dead(&self, url: &str, since: Duration) -> bool {
        Url::parse(url).is_ok_and(|u| crate::robots_glue::foreign(self, &u))
            && self
                .host_pacer
                .only_this_host_is_silent(host_of(url), since)
    }

    fn last_answered(&self, host: &str) -> Vec<QueueItem> {
        self.host_pacer.last_answered(host)
    }
}

/// Sucht beantwortete URLs eines neu pausierten Hosts in der Crawl-Datei (Fortsetzen in einem neuen Prozess): eigene
/// Leseverbindung außerhalb der Laufzeit, ohne Core-Sperre und ohne den Writer. Misslingt es, bleiben die gescheiterten
/// URLs zum Prüfen.
pub(crate) async fn look_up<F: Fetch>(sh: Arc<Shared<F>>, file: PathBuf, lookup: Lookup) {
    let Lookup { host, url } = lookup;
    let read = tokio::task::spawn_blocking(move || stored_answers(&file, &url));
    let rows = match read.await {
        Ok(Ok(rows)) => rows,
        Ok(Err(e)) => {
            tracing::warn!("Host-Pause: {e}");
            return;
        }
        Err(e) => {
            tracing::warn!("Host-Pause: {e}");
            return;
        }
    };
    let known = rows.into_iter().filter_map(|(id, url)| {
        let parsed = Url::parse(&url).ok()?;
        let purpose = if crate::robots_glue::foreign(&sh, &parsed) {
            Purpose::External
        } else {
            Purpose::Page
        };
        Some(QueueItem::probe(UrlId(id), url.into(), purpose))
    });
    let known = known.collect();
    sh.lock_core().know_stored(&host, known);
}

/// Bis zu drei gespeicherte URLs mit Antwort unter Schema und Host von `url`, über den Index der Adressen.
fn stored_answers(file: &Path, url: &str) -> Result<Vec<(i64, String)>, String> {
    let Some((scheme, _)) = url.split_once("://") else {
        return Ok(Vec::new());
    };
    // Alle Adressen mit diesem Anfang: `0` folgt im Zeichensatz auf `/`.
    let origin = format!("{scheme}://{}", host_of(url));
    let (from, to) = (format!("{origin}/"), format!("{origin}0"));
    let limit = crate::host_pace::ANSWERED_MAX as i64;
    let file = crate::queue_disk::open_ro(file)?;
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT id, url FROM urls WHERE url >= ?1 AND url < ?2 AND state = 'done' AND status_code > 0 \
             AND discovered_via <> 'robots_txt' ORDER BY url LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map((from, to, limit), |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Ein Durchlauf der Steuerschleife: Eingriffe des Nutzers, dann die fälligen Schritte.
pub(crate) fn step<F: Fetch>(sh: &Shared<F>, threads: usize) -> Step {
    let actions = std::mem::take(
        &mut *sh
            .ctl
            .host_actions
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
    );
    let resume_all = sh.ctl.resume_hosts.swap(false, Ordering::SeqCst);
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
    if resume_all {
        for paused in core.paused_hosts(now) {
            core.host_action(&paused.host, HostAction::Resume, now);
        }
    }
    let free = threads.saturating_sub(core.active);
    let step = core.host_step(now, free, sh);
    let restarted = core.take_restarted();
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
    use crate::frontier::Pop;

    struct Unknown;
    impl Hosts for Unknown {
        fn is_dead(&self, _: &str, _: Duration) -> bool {
            false
        }
        fn last_answered(&self, _: &str) -> Vec<QueueItem> {
            Vec::new()
        }
    }

    fn item(id: i64, url: &str) -> QueueItem {
        QueueItem {
            attempt: 0,
            id: UrlId(id),
            url: url.into(),
            depth: Some(1),
            priority: 0,
            seq: id as u64,
            purpose: Purpose::Page,
            hops: 0,
            session: 0,
            replace: false,
        }
    }

    fn refused(url: &str) -> FetchResult {
        FetchResult {
            url: Url::parse(url).unwrap(),
            started_at: Timestamp::UNIX_EPOCH,
            outcome: FetchOutcome::NoResponse {
                reason: NoResponseReason::ConnectionRefused,
                detail: String::new(),
                elapsed_ms: 0,
            },
        }
    }

    /// `Core` mit laufendem Abruf, dem je Host eine unbeantwortete URL gemeldet wird.
    fn core_with_dead_hosts(hosts: i64, cfg: &CrawlConfig) -> Core {
        let mut core = Core::new(0, None);
        core.host_pauses = HostPauses::new(cfg, "app");
        core.start_worker(true);
        for id in 1..=hosts {
            fail(
                &mut core,
                id,
                &format!("http://tot-{id}.test/"),
                id as u64,
                cfg,
            );
        }
        core
    }

    fn fail(core: &mut Core, id: i64, url: &str, ms: u64, cfg: &CrawlConfig) {
        core.started += 1;
        let now = Duration::from_millis(ms);
        assert!(core.judge(&item(id, url), &refused(url), cfg, now));
    }

    // spec: CRAWL-149
    #[test]
    fn dead_hosts_cost_nothing_in_steps_that_are_not_theirs() {
        let cfg = CrawlConfig::default();
        for hosts in [10, 900] {
            let mut core = core_with_dead_hosts(hosts, &cfg);
            let at = |s: u64, ms: u64| Duration::from_millis(s * 1_000 + ms);
            let step = core.host_step(at(30, 0), 4, &Unknown);
            assert_eq!((step.examined, step.start.len()), (0, 0), "{hosts}");
            assert_eq!(step.due, Some(at(60, 1)), "der erste Host");
            // Genau die zwei fälligen Hosts, unabhängig von der Gesamtzahl.
            let step = core.host_step(at(60, 2), 4, &Unknown);
            assert_eq!((step.examined, step.start.len()), (2, 2), "{hosts}");
            // Nach dem Speichern bleibt je Host nur der Zähler.
            core.host_step(at(120, 0), usize::MAX, &Unknown);
            let pauses = core.host_pauses.as_ref().unwrap();
            assert_eq!((pauses.watches.len(), pauses.held()), (0, 0));
            assert_eq!(pauses.quiet.len() as i64, hosts);
            assert_eq!(core.host_step(at(200, 0), 4, &Unknown).examined, 0);
        }
    }

    // spec: CRAWL-149
    #[test]
    fn at_most_a_thousand_single_failures_wait_for_another_host() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(1_100, &cfg);
        for n in 0..5 {
            fail(
                &mut core,
                5_000 + n,
                &format!("http://down.test/{n}"),
                2_000,
                &cfg,
            );
        }
        let step = core.host_step(Duration::from_secs(3), usize::MAX, &Unknown);
        let ids: Vec<i64> = step.start.iter().map(|i| i.id.0).collect();
        assert_eq!(ids, (1..=100).collect::<Vec<_>>(), "die ältesten");
        // Die übrigen warten auch über ihr Fenster hinaus auf den anderen Host.
        let step = core.host_step(Duration::from_secs(61), usize::MAX, &Unknown);
        assert!(step.start.is_empty());
        let step = core.host_step(Duration::from_secs(62), usize::MAX, &Unknown);
        assert!(step.start.is_empty());
        assert_eq!(core.paused_hosts(Duration::from_secs(62)).len(), 1);
        assert_eq!(core.waiting(), 1_005);
        // Mit seinem Ende bekommen sie einen neuen Versuch.
        assert!(core.host_action("down.test", HostAction::Resume, Duration::from_secs(70)));
        assert!(!core.holds_failures());
        assert_eq!(core.frontier.ready_len(), 1_005);
        assert!(matches!(core.try_pop(), Pop::Item(_)));
    }

    // spec: CRAWL-149
    #[test]
    fn a_host_is_dead_only_without_any_answer_while_others_answer() {
        let (cfg, clock) = (CrawlConfig::default(), os_model::SystemClock);
        let pacer = crate::host_pace::HostPacer::new(None);
        let url = |s: &str| Url::parse(s).unwrap();
        let result = |s: &str| {
            let u = url(s);
            pacer.on_result(&u, &refused(s), &cfg, &clock);
        };
        let answer = |s: &str| {
            // Auch ein TLS-Fehler ist ein Lebenszeichen.
            let mut tls = refused(s);
            if let FetchOutcome::NoResponse { reason, .. } = &mut tls.outcome {
                *reason = NoResponseReason::TlsError;
            }
            pacer.on_item_result(&url(s), Some(&item(1, s)), &tls, &cfg, &clock);
        };
        result("http://tot.test/");
        assert!(!pacer.only_this_host_is_silent("tot.test", Duration::ZERO));
        answer("http://site.test/");
        assert!(pacer.only_this_host_is_silent("tot.test", Duration::ZERO));
        assert!(
            !pacer.only_this_host_is_silent("tot.test", Duration::MAX),
            "vorher"
        );
        // Die Antwort zählt für beide Schemata.
        answer("https://tot.test/");
        assert!(!pacer.only_this_host_is_silent("tot.test", Duration::ZERO));
    }

    // Steht die Wiederholung (CRAWL-097) noch aus, gilt beim Aufgeben der Fehler des ersten Versuchs.
    // spec: CRAWL-149
    #[test]
    fn giving_up_a_host_keeps_the_error_of_a_url_awaiting_its_retry() {
        let cfg = CrawlConfig::default();
        assert!(cfg.http.retries_network > 0);
        let mut core = core_with_dead_hosts(0, &cfg);
        for n in 1..=5 {
            fail(&mut core, n, &format!("http://down.test/{n}"), 0, &cfg);
        }
        let mut first = refused("http://down.test/6");
        if let FetchOutcome::NoResponse { reason, .. } = &mut first.outcome {
            *reason = NoResponseReason::ConnectionTimeout;
        }
        let waiting = item(6, "http://down.test/6");
        assert!(!core.judge(&waiting, &first, &cfg, Duration::from_secs(1)));
        core.host_step(Duration::from_secs(61), 4, &Unknown);
        assert!(core.host_action("down.test", HostAction::GiveUp, Duration::from_secs(62)));
        let Some(Stored::GivenUp(Some(last))) = core.stored_failure(&waiting) else {
            panic!("ohne den Fehler des ersten Versuchs");
        };
        assert!(unanswered(&last).is_some());
        let never = core.stored_failure(&item(7, "http://down.test/7"));
        assert!(matches!(never, Some(Stored::GivenUp(None))));
    }

    // spec: CRAWL-149
    #[test]
    fn stored_failures_still_count_towards_the_threshold() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(0, &cfg);
        for n in 0..5 {
            let ms = n as u64 * 100_000;
            fail(&mut core, n + 1, &format!("http://down.test/{n}"), ms, &cfg);
            core.host_step(Duration::from_millis(ms + 90_000), usize::MAX, &Unknown);
        }
        let paused = core.paused_hosts(Duration::from_secs(500));
        assert_eq!(
            (paused[0].since_s, paused[0].waiting),
            (500, 1),
            "{paused:?}"
        );
        assert!(core
            .host_pauses
            .as_ref()
            .unwrap()
            .blocked
            .contains("down.test"));
    }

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

    /// `Hosts` eines Laufs, in dem `host.test` zuletzt `/da` beantwortet hat.
    struct Answered;
    impl Hosts for Answered {
        fn is_dead(&self, _: &str, _: Duration) -> bool {
            false
        }
        fn last_answered(&self, _: &str) -> Vec<QueueItem> {
            vec![item(99, "http://host.test/da")]
        }
    }

    fn answer(core: &mut Core, id: i64, url: &str, s: u64, cfg: &CrawlConfig) {
        let mut tls = refused(url);
        if let FetchOutcome::NoResponse { reason, .. } = &mut tls.outcome {
            *reason = NoResponseReason::TlsError;
        }
        assert!(!core.judge(&item(id, url), &tls, cfg, Duration::from_secs(s)));
    }

    /// Fünf gescheiterte URLs von `host`, die erste zu Sekunde `s`.
    fn five_failures(core: &mut Core, host: &str, first: i64, s: u64, cfg: &CrawlConfig) {
        for id in first..first + 5 {
            fail(core, id, &format!("http://{host}/{id}"), s * 1_000, cfg);
        }
    }

    // Einzelheit 11.
    // spec: CRAWL-149
    #[test]
    fn a_suspected_host_is_untouched_by_the_end_of_another_pause() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(0, &cfg);
        five_failures(&mut core, "pause.test", 1, 0, &cfg);
        five_failures(&mut core, "verdacht.test", 11, 40, &cfg);
        core.host_step(Duration::from_secs(60), usize::MAX, &Unknown);
        assert_eq!(core.paused_hosts(Duration::from_secs(60)).len(), 1);
        answer(&mut core, 1, "http://pause.test/1", 70, &cfg);
        assert!(core.paused_hosts(Duration::from_secs(70)).is_empty());
        let held = |core: &Core| {
            core.host_pauses.as_ref().unwrap().watches["verdacht.test"]
                .held
                .len()
        };
        assert_eq!(held(&core), 5, "weder gespeichert noch neu eingereiht");
        assert!(core
            .host_pauses
            .as_ref()
            .unwrap()
            .blocked
            .contains("verdacht.test"));
        // Antwortet er vor Ablauf des Fensters, gelten seine Fehlschläge.
        answer(&mut core, 20, "http://verdacht.test/20", 80, &cfg);
        let pauses = core.host_pauses.as_ref().unwrap();
        let ids: Vec<_> = pauses.settled.iter().map(|(i, _)| i.id.0).collect();
        assert_eq!(ids, [11, 12, 13, 14, 15]);
        assert!(pauses.blocked.is_empty());
    }

    // spec: CRAWL-149
    #[test]
    fn probes_of_a_host_that_never_answered_take_turns() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(0, &cfg);
        five_failures(&mut core, "host.test", 1, 0, &cfg);
        core.host_step(Duration::from_secs(60), usize::MAX, &Unknown);
        let mut asked = Vec::new();
        for s in (0..8).map(|n| 100 + n * 700) {
            let step = core.host_step(Duration::from_secs(s), usize::MAX, &Unknown);
            let [probe] = &step.start[..] else {
                panic!("ein Prüfabruf: {}", step.start.len());
            };
            asked.push(probe.id.0);
            assert!(core.judge(probe, &refused(&probe.url), &cfg, Duration::from_secs(s)));
            core.finish_worker(probe.priority == 0);
            // Die Höchstdauer ist hier nicht das Thema.
            core.host_pauses.as_mut().unwrap().settings.max_pause = None;
        }
        assert_eq!(asked, [1, 2, 3, 4, 5, 1, 2, 3]);
    }

    // spec: CRAWL-149
    #[test]
    fn a_repeated_answer_lets_every_dead_url_fail_once_more_without_a_new_pause() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(0, &cfg);
        five_failures(&mut core, "host.test", 1, 0, &cfg);
        core.host_step(Duration::from_secs(60), usize::MAX, &Answered);
        let started = core.started;
        let step = core.host_step(Duration::from_secs(90), usize::MAX, &Answered);
        assert_eq!(step.start[0].id.0, 99);
        assert_eq!(core.started, started, "zählt nicht zum URL-Limit");
        assert!(matches!(
            core.stored_failure(&step.start[0]),
            Some(Stored::Repeat)
        ));
        core.judge_repeated(99, "host.test", true, Duration::from_secs(91));
        core.finish_probe(99);
        assert_eq!(core.frontier.ready_len(), 5);
        for id in 1..=5 {
            let url = format!("http://host.test/{id}");
            let now = Duration::from_secs(91 + id as u64);
            assert!(
                !core.judge(&item(id, &url), &refused(&url), &cfg, now),
                "gespeichert"
            );
        }
        let pauses = core.host_pauses.as_ref().unwrap();
        assert!(pauses.watches.is_empty() && pauses.quiet.is_empty() && pauses.resumed.is_empty());
    }

    /// `Hosts` eines Laufs, in dem `host.test` drei URLs beantwortet hat.
    struct Three;
    impl Hosts for Three {
        fn is_dead(&self, _: &str, _: Duration) -> bool {
            false
        }
        fn last_answered(&self, _: &str) -> Vec<QueueItem> {
            [91, 92, 93]
                .map(|id| item(id, &format!("http://host.test/{id}")))
                .into()
        }
    }

    // Klarstellung „einzelne tote URLs“, Punkte 4 und 5.
    // spec: CRAWL-149
    #[test]
    fn failed_probes_alternate_between_untried_and_answered_urls() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(0, &cfg);
        five_failures(&mut core, "host.test", 1, 0, &cfg);
        for id in 6..=8 {
            let url = format!("http://host.test/{id}");
            core.frontier.park("host.test", item(id, &url));
        }
        let step = core.host_step(Duration::from_secs(60), usize::MAX, &Three);
        assert!(step.lookups.is_empty(), "der Lauf kennt beantwortete URLs");
        core.host_pauses.as_mut().unwrap().settings.max_pause = None;
        let mut asked = Vec::new();
        for s in (0..9).map(|n| 100 + n * 700) {
            let now = Duration::from_secs(s);
            let step = core.host_step(now, usize::MAX, &Three);
            let [probe] = &step.start[..] else {
                panic!("ein Prüfabruf: {}", step.start.len());
            };
            let id = probe.id.0;
            asked.push(id);
            if core.stored_failure(probe).is_some() {
                core.judge_repeated(id, "host.test", false, now);
            } else {
                assert!(core.judge(probe, &refused(&probe.url), &cfg, now));
            }
            core.finish_worker(probe.priority == 0);
        }
        // Sind alle versucht, bleiben die beantworteten reihum.
        assert_eq!(asked, [6, 91, 7, 92, 8, 93, 91, 92, 93]);
    }

    // Punkt 5: Kennt der Lauf keine beantwortete URL, wird die Crawl-Datei einmal je Pause gefragt.
    // spec: CRAWL-149
    #[test]
    fn a_pause_without_known_answers_asks_the_crawl_file_once() {
        let cfg = CrawlConfig::default();
        let mut core = core_with_dead_hosts(0, &cfg);
        five_failures(&mut core, "host.test", 1, 0, &cfg);
        let step = core.host_step(Duration::from_secs(60), usize::MAX, &Unknown);
        let asked: Vec<_> = step.lookups.iter().map(|l| l.host.as_str()).collect();
        assert_eq!(asked, ["host.test"]);
        core.know_stored("host.test", vec![item(50, "http://host.test/alt")]);
        let step = core.host_step(Duration::from_secs(90), usize::MAX, &Unknown);
        assert_eq!(step.start[0].id.0, 50);
        assert!(step.lookups.is_empty());
        core.judge_repeated(50, "host.test", true, Duration::from_secs(91));
        assert!(core.paused_hosts(Duration::from_secs(91)).is_empty());
        // Eine späte Antwort der Datei für eine beendete Pause bleibt ohne Folge.
        core.know_stored("host.test", vec![item(50, "http://host.test/alt")]);
    }

    // spec: CRAWL-149
    #[test]
    fn a_host_remembers_its_three_latest_answered_urls() {
        let (cfg, clock) = (CrawlConfig::default(), os_model::SystemClock);
        let pacer = crate::host_pace::HostPacer::new(None);
        for id in [1, 2, 3, 4, 3, 3] {
            let url = format!("http://host.test/{id}");
            let mut tls = refused(&url);
            if let FetchOutcome::NoResponse { reason, .. } = &mut tls.outcome {
                *reason = NoResponseReason::TlsError;
            }
            let parsed = Url::parse(&url).unwrap();
            pacer.on_item_result(&parsed, Some(&item(id, &url)), &tls, &cfg, &clock);
            // robots.txt
            pacer.on_result(&parsed, &tls, &cfg, &clock);
        }
        let known = pacer.last_answered("host.test");
        let mut ids: Vec<_> = known.iter().map(|i| i.id.0).collect();
        assert_eq!(ids[0], 3, "die jüngste zuerst");
        ids.sort_unstable();
        assert_eq!(ids, [2, 3, 4]);
    }

    /// Fünf Fehlschläge von `host.test`, eine Pause, die eine schon beantwortete URL beendet; danach fünf neue Fehlschläge
    /// zu Sekunde 200.
    fn suspected_again(cfg: &CrawlConfig) -> Core {
        let mut core = core_with_dead_hosts(0, cfg);
        core.finish_worker(true);
        five_failures(&mut core, "host.test", 1, 0, cfg);
        let step = core.host_step(Duration::from_secs(60), 4, &Three);
        assert!(step.start.is_empty());
        let step = core.host_step(Duration::from_secs(90), 4, &Three);
        assert!(matches!(
            core.stored_failure(&step.start[0]),
            Some(Stored::Repeat)
        ));
        core.judge_repeated(91, "host.test", true, Duration::from_secs(91));
        core.finish_probe(91);
        core.finish_worker(true);
        while let Pop::Item(item) = core.try_pop() {
            core.finish_worker(item.priority == 0);
        }
        for id in 1..=5 {
            let url = format!("http://host.test/{id}");
            let now = Duration::from_secs(92);
            assert!(!core.judge(&item(id, &url), &refused(&url), cfg, now));
        }
        core.host_pauses.as_mut().unwrap().events.clear();
        core.take_restarted();
        five_failures(&mut core, "host.test", 11, 200, cfg);
        core
    }

    // Klarstellung „einzelne tote URLs“, Punkt 7.
    // spec: CRAWL-149
    #[test]
    fn an_answered_recheck_stores_the_failures_without_a_pause() {
        let cfg = CrawlConfig::default();
        let mut core = suspected_again(&cfg);
        let started = core.started;
        let step = core.host_step(Duration::from_secs(200), 4, &Three);
        let ids: Vec<_> = step.start.iter().map(|i| i.id.0).collect();
        assert_eq!(ids, [91], "sofort, die jüngste");
        assert_eq!(core.started, started, "zählt nicht zum URL-Limit");
        assert!(matches!(
            core.stored_failure(&step.start[0]),
            Some(Stored::Repeat)
        ));
        // Auch eine langsame Gegenprobe wird abgewartet.
        let step = core.host_step(Duration::from_secs(270), 4, &Three);
        assert!(step.start.is_empty() && step.due.is_none());
        assert!(core.paused_hosts(Duration::from_secs(270)).is_empty());
        core.judge_repeated(91, "host.test", true, Duration::from_secs(271));
        core.finish_probe(91);
        assert!(core.take_restarted().is_empty(), "kein langsamer Beginn");
        let pauses = core.host_pauses.as_ref().unwrap();
        let ids: Vec<_> = pauses.settled.iter().map(|(i, _)| i.id.0).collect();
        assert_eq!(ids, [11, 12, 13, 14, 15]);
        assert!(pauses.watches.is_empty() && pauses.quiet.is_empty());
        assert!(pauses.events.is_empty(), "keine Pause");
        // Die Zählung beginnt neu, danach folgt die nächste Gegenprobe.
        core.host_step(Duration::from_secs(272), 4, &Three);
        for id in 21..=24 {
            let url = format!("http://host.test/{id}");
            fail(&mut core, id, &url, 280_000, &cfg);
        }
        let step = core.host_step(Duration::from_secs(281), 0, &Three);
        assert_eq!(step.examined, 0, "erst vier");
        fail(&mut core, 25, "http://host.test/25", 282_000, &cfg);
        let step = core.host_step(Duration::from_secs(282), 4, &Three);
        assert!(step.start.iter().any(|i| i.id.0 == 91));
    }

    // Punkt 7: Scheitert die Gegenprobe, gilt die gewöhnliche Erkennung ab dem ersten Fehlschlag, ohne weitere Gegenprobe.
    // spec: CRAWL-149
    #[test]
    fn a_failed_recheck_leads_to_the_ordinary_detection() {
        let cfg = CrawlConfig::default();
        let mut core = suspected_again(&cfg);
        let step = core.host_step(Duration::from_secs(200), 4, &Three);
        assert!(core.stored_failure(&step.start[0]).is_some());
        core.judge_repeated(91, "host.test", false, Duration::from_secs(201));
        core.finish_probe(91);
        core.finish_worker(true);
        assert_eq!(core.waiting(), 5, "weiter zurückgehalten");
        for s in 201..260 {
            let step = core.host_step(Duration::from_secs(s), 4, &Three);
            assert!(step.start.is_empty(), "{s}: keine weitere Gegenprobe");
            assert!(core.paused_hosts(Duration::from_secs(s)).is_empty());
        }
        core.host_step(Duration::from_secs(260), 4, &Three);
        assert_eq!(core.paused_hosts(Duration::from_secs(260)).len(), 1);
        // Reihum: Die nächste Gegenprobe nähme die nächste beantwortete URL.
        assert_eq!(core.host_pauses.as_ref().unwrap().alive["host.test"], 1);
    }

    // Punkt 9: Nur der Mindestabstand aus dem Neustart entfällt, ein größerer durch 429 bleibt.
    // spec: CRAWL-149
    // spec: CRAWL-146
    #[test]
    fn ending_the_slow_restart_keeps_a_larger_throttle() {
        for overloads in [0, 1, 2] {
            let pacer = crate::host_pace::HostPacer::new(Some(4));
            let url = Url::parse("http://host.test/").unwrap();
            for _ in 0..overloads {
                pacer.on_response(&url, 429, None);
            }
            let before = pacer.spacing_and_limit(&url);
            pacer.restart_slowly("host.test");
            let restarted = pacer.spacing_and_limit(&url);
            assert_eq!(restarted.0, before.0.max(Duration::from_secs(1)));
            assert_eq!(restarted.1, 1);
            pacer.end_slow_restart("host.test");
            assert_eq!(pacer.spacing_and_limit(&url), (before.0, 4));
            // Ohne Neustart ändert sich nichts.
            pacer.end_slow_restart("host.test");
            assert_eq!(pacer.spacing_and_limit(&url), (before.0, 4));
        }
    }
}
