//! Hostbezogene Parallelität, Crawl-delay, adaptive Drosselung und AIMD.
use os_fetch::{FetchOutcome, FetchResult};
use os_model::{Clock, CrawlConfig, NoResponseReason};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;
use url::Url;

use crate::frontier::QueueItem;

struct State {
    auto_mode: bool,
    responses: u64,
    last_overload: Option<(Duration, u64)>,
    adapter_pause: Option<tokio::time::Instant>,
    active: usize,
    limit: usize,
    last_start: Option<Duration>,
    paused_until: Duration,
    spacing: Duration,
    throttle_until: Duration,
    successes: u32,
    fast: u32,
    samples: VecDeque<u32>,
    delay_cap_reported: bool,
    timer_anchor: Option<(Duration, tokio::time::Instant)>,
    /// Neustart nach einer Host-Pause (CRAWL-149): ein Abruf zur Zeit, bis der Mindestabstand wieder entfällt. Der Wert ist
    /// der Mindestabstand davor.
    restarting: Option<Duration>,
    /// Bis zu [`ANSWERED_MAX`] verschiedene zuletzt beantwortete URLs des Crawls, die jüngste am Ende (CRAWL-149); die
    /// robots.txt zählt nicht.
    answered: Vec<Answered>,
}
/// Mindestabstand nach einer Host-Pause (CRAWL-149).
const RESTART_SPACING: Duration = Duration::from_secs(1);
/// Beantwortete URLs je Host, die für Prüfabrufe gemerkt werden (CRAWL-149).
pub(crate) const ANSWERED_MAX: usize = 3;
/// Das Nötige für einen erneuten Abruf; bei Tausenden externen Hosts zählt jedes Feld.
struct Answered {
    at: Duration,
    id: os_model::UrlId,
    url: Box<str>,
    purpose: crate::frontier::Purpose,
    session: u32,
    priority: u8,
}
impl Answered {
    fn item(&self) -> QueueItem {
        QueueItem {
            session: self.session,
            priority: self.priority,
            ..QueueItem::probe(self.id, self.url.clone(), self.purpose)
        }
    }
}
impl Default for State {
    fn default() -> Self {
        Self {
            auto_mode: false,
            responses: 0,
            last_overload: None,
            adapter_pause: None,
            active: 0,
            limit: 1,
            last_start: None,
            paused_until: Duration::ZERO,
            spacing: Duration::ZERO,
            throttle_until: Duration::ZERO,
            successes: 0,
            fast: 0,
            samples: VecDeque::new(),
            delay_cap_reported: false,
            timer_anchor: None,
            restarting: None,
            answered: Vec::new(),
        }
    }
}
impl State {
    /// Merkt die gerade beantwortete URL.
    fn note_answer(&mut self, item: &QueueItem, now: Duration) {
        if let Some(i) = self.answered.iter().position(|a| a.id == item.id) {
            self.answered[i..].rotate_left(1);
            if let Some(last) = self.answered.last_mut() {
                last.at = now;
            }
            return;
        }
        if self.answered.len() == ANSWERED_MAX {
            self.answered.remove(0);
        }
        self.answered.reserve_exact(1);
        self.answered.push(Answered {
            at: now,
            id: item.id,
            url: item.url.clone(),
            purpose: item.purpose,
            session: item.session,
            priority: item.priority,
        });
    }
    // Review decision: an isolated 503 without Retry-After is handled by retry.
    // A burst needs two overload responses within BOTH 10 s and 20 responses.
    fn overload(&mut self, status: u16, retry: Option<Duration>, now: Duration) -> bool {
        self.responses = self.responses.saturating_add(1);
        if !matches!(status, 429 | 503) {
            return false;
        }
        let repeated = self.last_overload.is_some_and(|(at, response)| {
            now.saturating_sub(at) <= Duration::from_secs(10)
                && self.responses.saturating_sub(response) <= 20
        });
        self.last_overload = Some((now, self.responses));
        status == 429 || retry.is_some() || repeated
    }
    fn increase_spacing(&mut self) {
        self.spacing = if self.spacing.is_zero() {
            Duration::from_secs(1)
        } else {
            (self.spacing * 2).min(Duration::from_secs(60))
        };
        self.successes = 0;
    }
    // Timer waits also count when a deterministic clock advances only on queries.
    // Tokio time remains virtual under start_paused.
    fn now(&mut self, clock: &dyn Clock) -> Duration {
        let clock_now = clock.monotonic();
        let timer_now = self
            .timer_anchor
            .map(|(base, start)| base.saturating_add(start.elapsed()));
        if timer_now.is_none_or(|t| clock_now > t) {
            self.timer_anchor = Some((clock_now, tokio::time::Instant::now()));
            clock_now
        } else {
            timer_now.unwrap()
        }
    }
}
impl State {
    /// CRAWL-146 (Nachtrag 11.12.2026): gedrosselt, solange ein Mindestabstand gilt oder eine Pause nach
    /// `Retry-After` bzw. die 60-s-Drosselung nach CRAWL-097 läuft.
    fn throttled(&mut self, clock: &dyn Clock) -> bool {
        let now = self.now(clock);
        !self.spacing.is_zero()
            || self.paused_until.max(self.throttle_until) > now
            || self
                .adapter_pause
                .is_some_and(|t| t > tokio::time::Instant::now())
    }
}
#[derive(Default)]
struct Host {
    /// Hostname ohne Port; http und https desselben Hosts werden gemeinsam gemeldet.
    name: String,
    state: Mutex<State>,
    changed: Notify,
}
/// Meldung der Host-Steuerung für den nächsten UI-Tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkNotice {
    /// Crawl-delay der robots.txt auf 60 s gekappt (CRAWL-145).
    CrawlDelayCapped { host: String },
    /// Beginn der Drosselung eines Hosts (CRAWL-146, CRAWL-097).
    Throttled { host: String },
    /// Ende der Drosselung eines Hosts (CRAWL-146, Nachtrag 11.12.2026).
    ThrottleCleared { host: String },
    /// Beginn oder Ende einer Host-Pause (CRAWL-149).
    HostPause(crate::host_pause::HostEvent),
    /// Verworfener Eintrag aus „Diese Sitemaps crawlen“ (CRAWL-148).
    SitemapEntryRejected(crate::sitemaps::RejectedSitemap),
}
/// Höchstzahl vorgemerkter Meldungen zwischen zwei Ticks.
const NOTICE_CAP: usize = 256;
pub struct HostPermit {
    host: Option<Arc<Host>>,
}
impl Drop for HostPermit {
    fn drop(&mut self) {
        let Some(host) = &self.host else {
            return;
        };
        host.state.lock().unwrap_or_else(|p| p.into_inner()).active -= 1;
        host.changed.notify_waiters();
    }
}
#[derive(Default)]
pub struct PaceCancellation {
    cancelled: std::sync::atomic::AtomicBool,
    changed: Notify,
}
impl PaceCancellation {
    pub fn cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.changed.notify_waiters();
    }
    async fn cancelled(&self) {
        let wait = self.changed.notified();
        tokio::pin!(wait);
        wait.as_mut().enable();
        if !self.cancelled.load(std::sync::atomic::Ordering::SeqCst) {
            wait.await;
        }
    }
}
pub struct HostPacer {
    cancellation: Arc<PaceCancellation>,
    notices: Arc<Mutex<Vec<NetworkNotice>>>,
    /// Hosts, deren Drosselung zuletzt als begonnen gemeldet wurde.
    reported: Mutex<std::collections::BTreeSet<String>>,
    auto_start: std::sync::atomic::AtomicBool,
    cap: Option<u32>,
    hosts: Mutex<HashMap<String, Arc<Host>>>,
}
impl HostPacer {
    pub fn cancellation(&self) -> Arc<PaceCancellation> {
        self.cancellation.clone()
    }
    /// Sleeps unless pause or stop cancels the crawl's network waits first.
    pub async fn sleep_unless_cancelled(&self, wait: Duration) {
        tokio::select! { _ = tokio::time::sleep(wait) => {}, _ = self.cancellation.cancelled() => {} }
    }
    pub fn notices(&self) -> Arc<Mutex<Vec<NetworkNotice>>> {
        self.notices.clone()
    }
    pub(crate) fn report_rejected_sitemaps(&self, entries: Vec<crate::sitemaps::RejectedSitemap>) {
        self.notices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .extend(entries.into_iter().map(NetworkNotice::SitemapEntryRejected));
    }
    pub(crate) fn report_host_event(&self, event: crate::host_pause::HostEvent) {
        self.notices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(NetworkNotice::HostPause(event));
    }
    /// CRAWL-149: Nach einer Pause beginnt der Host mit einem Abruf zur Zeit und 1 s Abstand; danach regeln Auto-Tempo
    /// und adaptive Drosselung. `host` ist der Hostname, mit Port, wenn die Adressen einen nennen.
    pub(crate) fn restart_slowly(&self, host: &str) {
        let hosts = self.hosts.lock().unwrap_or_else(|p| p.into_inner());
        for (key, pace) in hosts.iter() {
            if pace.name != host && key != host {
                continue;
            }
            let mut s = pace.state.lock().unwrap_or_else(|p| p.into_inner());
            s.limit = 1;
            s.restarting = s.restarting.or(Some(s.spacing));
            s.spacing = s.spacing.max(RESTART_SPACING);
            s.successes = 0;
            s.fast = 0;
        }
    }
    /// CRAWL-149: Der Host ist nachweislich da. Der Neustart ist zu Ende und mit ihm sein Mindestabstand; ein größerer aus
    /// CRAWL-146 bleibt.
    pub(crate) fn end_slow_restart(&self, host: &str) {
        let hosts = self.hosts.lock().unwrap_or_else(|p| p.into_inner());
        for (key, pace) in hosts.iter() {
            if pace.name != host && key != host {
                continue;
            }
            let mut s = pace.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(before) = s.restarting.take() else {
                continue;
            };
            if s.spacing <= RESTART_SPACING {
                s.spacing = before.min(s.spacing);
            }
            if !s.auto_mode {
                s.limit = self.cap.map_or(usize::MAX, |n| n as usize);
            }
            drop(s);
            pace.changed.notify_waiters();
        }
    }
    /// CRAWL-149: Hat `host` in diesem Lauf nie geantwortet, ein anderer Host aber nach `since`? Geht alle Hosts durch und
    /// wird nur gefragt, wenn ein nicht antwortender Host erkannt ist; die Merker liegen im ohnehin geführten Zustand.
    pub(crate) fn only_this_host_is_silent(&self, host: &str, since: Duration) -> bool {
        let hosts = self.hosts.lock().unwrap_or_else(|p| p.into_inner());
        let mut others_answer = false;
        for (key, pace) in hosts.iter() {
            let s = pace.state.lock().unwrap_or_else(|p| p.into_inner());
            if pace.name == host || key == host {
                if !s.answered.is_empty() {
                    return false;
                }
            } else {
                others_answer |= s.answered.last().is_some_and(|a| a.at > since);
            }
        }
        others_answer
    }
    /// CRAWL-149: Einträge der URLs, die `host` in diesem Lauf zuletzt beantwortet hat, die jüngste zuerst.
    pub(crate) fn last_answered(&self, host: &str) -> Vec<QueueItem> {
        let hosts = self.hosts.lock().unwrap_or_else(|p| p.into_inner());
        let of_host = hosts
            .iter()
            .filter(|(key, pace)| pace.name == host || *key == host);
        // http und https führen getrennte Zustände.
        let mut all = Vec::new();
        for (_, pace) in of_host {
            let s = pace.state.lock().unwrap_or_else(|p| p.into_inner());
            all.extend(s.answered.iter().map(|a| (a.at, a.item())));
        }
        all.sort_by_key(|(at, item)| std::cmp::Reverse((*at, item.id.0)));
        all.truncate(ANSWERED_MAX);
        all.into_iter().map(|(_, item)| item).collect()
    }
    pub fn new(cap: Option<u32>) -> Self {
        Self {
            notices: Arc::default(),
            reported: Mutex::default(),
            cancellation: Arc::default(),
            auto_start: std::sync::atomic::AtomicBool::new(false),
            cap: cap.filter(|n| *n > 0),
            hosts: Mutex::new(HashMap::new()),
        }
    }
    /// Configure the initial concurrency before workers (including robots) start.
    pub fn configure(&self, cfg: &CrawlConfig) {
        self.auto_start
            .store(auto(cfg), std::sync::atomic::Ordering::SeqCst);
    }
    fn host(&self, url: &Url) -> Arc<Host> {
        let key = format!(
            "{}:{}",
            url.host_str().unwrap_or(""),
            url.port_or_known_default().unwrap_or(0)
        );
        self.hosts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry(key)
            .or_insert_with(|| {
                let auto_mode = self.auto_start.load(std::sync::atomic::Ordering::SeqCst);
                Arc::new(Host {
                    name: url.host_str().unwrap_or("").to_string(),
                    state: Mutex::new(State {
                        auto_mode,
                        limit: if auto_mode {
                            1
                        } else {
                            self.cap.map_or(usize::MAX, |n| n as usize)
                        },
                        ..State::default()
                    }),
                    changed: Notify::new(),
                })
            })
            .clone()
    }
    pub async fn acquire(&self, url: &Url) -> HostPermit {
        let host = self.host(url);
        loop {
            let notified = host.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut s = host.state.lock().unwrap_or_else(|p| p.into_inner());
                if s.active < s.limit {
                    s.active += 1;
                    return HostPermit {
                        host: Some(host.clone()),
                    };
                }
            }
            tokio::select! { _ = notified => {}, _ = self.cancellation.cancelled() => return HostPermit { host: None } }
        }
    }
    pub async fn before_fetch(
        &self,
        url: &Url,
        crawl_delay: Option<f64>,
        cfg: &CrawlConfig,
        clock: &dyn Clock,
    ) {
        self.before_fetch_unless(url, crawl_delay, cfg, clock, || false)
            .await;
    }
    /// Wie [`before_fetch`](Self::before_fetch). `held` wird nach jedem Warten gefragt, bevor ein Startplatz belegt ist:
    /// Bei `true` endet das Warten ohne Abruf und ohne Startplatz, und das Ergebnis ist `false` (CRAWL-149).
    pub(crate) async fn before_fetch_unless(
        &self,
        url: &Url,
        crawl_delay: Option<f64>,
        cfg: &CrawlConfig,
        clock: &dyn Clock,
        held: impl Fn() -> bool,
    ) -> bool {
        let host = self.host(url);
        let capped = cfg.robots.respect_crawl_delay && crawl_delay.is_some_and(|n| n > 60.0);
        let crawl_delay = if cfg.robots.respect_crawl_delay {
            crawl_delay
                .filter(|n| !n.is_nan())
                .unwrap_or(0.0)
                .clamp(0.0, 60.0)
        } else {
            0.0
        };
        loop {
            let wait = {
                let mut s = host.state.lock().unwrap_or_else(|p| p.into_inner());
                if capped && !s.delay_cap_reported {
                    s.delay_cap_reported = true;
                    tracing::info!(host = url.host_str(), "Crawl-delay auf 60 s begrenzt");
                    let mut notices = self.notices.lock().unwrap_or_else(|p| p.into_inner());
                    if notices.len() < NOTICE_CAP {
                        notices.push(NetworkNotice::CrawlDelayCapped {
                            host: url.host_str().unwrap_or("").to_string(),
                        });
                    }
                }
                if auto(cfg) && !s.auto_mode {
                    s.limit = 1;
                }
                s.auto_mode = auto(cfg);
                if s.restarting.is_some() && s.spacing.is_zero() {
                    s.restarting = None;
                }
                if !auto(cfg) && s.restarting.is_none() {
                    s.limit = self.cap.map_or(usize::MAX, |n| n as usize);
                    host.changed.notify_waiters();
                }
                let rate = cfg
                    .speed
                    .max_urls_per_sec
                    .and_then(|r| Duration::try_from_secs_f64(1.0 / r).ok())
                    .unwrap_or_default();
                let now = s.now(clock);
                let rate = if s.throttle_until > now {
                    (rate * 2).max(Duration::from_secs(1))
                } else {
                    rate
                };
                let spacing = Duration::from_secs_f64(crawl_delay)
                    .max(s.spacing)
                    .max(rate);
                let due = s
                    .last_start
                    .map_or(Duration::ZERO, |t| t.saturating_add(spacing))
                    .max(s.paused_until);
                let adapter_wait = s
                    .adapter_pause
                    .map(|t| t.saturating_duration_since(tokio::time::Instant::now()))
                    .unwrap_or_default();
                if due <= now && adapter_wait.is_zero() {
                    s.last_start = Some(now);
                    Duration::ZERO
                } else {
                    due.saturating_sub(now).max(adapter_wait)
                }
            };
            if wait.is_zero() {
                return true;
            }
            tokio::select! { _ = tokio::time::sleep(wait) => {}, _ = self.cancellation.cancelled() => return true }
            if held() {
                return false;
            }
        }
    }
    pub fn on_result(&self, url: &Url, result: &FetchResult, cfg: &CrawlConfig, clock: &dyn Clock) {
        self.on_item_result(url, None, result, cfg, clock);
    }
    /// Wie [`on_result`](Self::on_result) für einen Eintrag der Warteschlange.
    pub(crate) fn on_item_result(
        &self,
        url: &Url,
        item: Option<&QueueItem>,
        result: &FetchResult,
        cfg: &CrawlConfig,
        clock: &dyn Clock,
    ) {
        let host = self.host(url);
        let mut s = host.state.lock().unwrap_or_else(|p| p.into_inner());
        let now = s.now(clock);
        if crate::host_pause::unanswered(result).is_none() {
            if let Some(item) = item {
                s.note_answer(item, now);
            }
        }
        let (status, elapsed, timeout, retry) = match &result.outcome {
            FetchOutcome::Response(r) => (
                r.status,
                r.response_time_ms,
                false,
                r.header("retry-after")
                    .and_then(|v| crate::retry::retry_after(v, clock.now(), 300)),
            ),
            FetchOutcome::NoResponse {
                reason, elapsed_ms, ..
            } => (
                0,
                *elapsed_ms,
                matches!(
                    reason,
                    NoResponseReason::ConnectionTimeout | NoResponseReason::ResponseTimeout
                ),
                None,
            ),
        };
        if status == 429 && cfg.http.throttle_on_429 {
            s.throttle_until = now.saturating_add(Duration::from_secs(60));
            if let Some(delay) = retry {
                s.paused_until = s.paused_until.max(now.saturating_add(delay));
            }
        }
        let overload_status = if status == 429 && !cfg.http.throttle_on_429 {
            0
        } else {
            status
        };
        let overloaded = s.overload(overload_status, retry, now);
        if cfg.speed.adaptive_throttle && overloaded {
            if let Some(delay) = retry {
                s.paused_until = s.paused_until.max(now.saturating_add(delay));
            } else {
                s.increase_spacing();
            }
            s.successes = 0;
            tracing::info!(host = url.host_str(), "Gedrosselt");
        } else if (200..400).contains(&status) {
            s.successes += 1;
            if s.successes >= 20 {
                s.spacing = if s.spacing <= Duration::from_secs(1) {
                    Duration::ZERO
                } else {
                    s.spacing / 2
                };
                s.successes = 0;
            }
        }
        if auto(cfg) {
            let mut sorted: Vec<_> = s.samples.iter().copied().collect();
            sorted.sort_unstable();
            let median = sorted
                .get(sorted.len() / 2)
                .copied()
                .unwrap_or(elapsed)
                .max(1);
            if matches!(status, 429 | 503) || timeout || u64::from(elapsed) > u64::from(median) * 3
            {
                s.limit = (s.limit / 2).max(1);
                s.fast = 0;
            } else if (200..400).contains(&status) && u64::from(elapsed) * 2 < u64::from(median) * 3
            {
                s.fast += 1;
                if s.fast >= 10 {
                    s.limit = (s.limit + 1).min(
                        self.cap
                            .unwrap_or(cfg.speed.threads)
                            .min(cfg.speed.threads)
                            .max(1) as usize,
                    );
                    s.fast = 0;
                }
            } else {
                s.fast = 0;
            }
            if status != 0 {
                if s.samples.len() == 31 {
                    s.samples.pop_front();
                }
                s.samples.push_back(elapsed);
            }
        }
        drop(s);
        host.changed.notify_waiters();
        self.report(Some(&host.name), clock);
    }
    /// CRAWL-146 (Nachtrag 11.12.2026): meldet Beginn und Ende der Drosselung je Host, auch wenn eine Pause oder
    /// die 60-s-Drosselung nur durch Zeitablauf endet. Wird mit jedem Fortschritts-Tick des Kerns aufgerufen.
    pub fn report_throttle_changes(&self, clock: &dyn Clock) {
        self.report(None, clock);
    }
    /// Meldet zum Laufende das Ende jeder noch gemeldeten Drosselung; ein fortgesetzter Lauf beginnt ungedrosselt.
    pub fn report_run_end(&self) {
        let mut reported = self.reported.lock().unwrap_or_else(|p| p.into_inner());
        let mut notices = self.notices.lock().unwrap_or_else(|p| p.into_inner());
        while let Some(host) = reported.pop_first() {
            notices.push(NetworkNotice::ThrottleCleared { host });
        }
    }
    fn report(&self, only: Option<&str>, clock: &dyn Clock) {
        // Die Sperre gilt für die ganze Auswertung: Tick und Antwort melden nie einen überholten Zustand.
        let mut reported = self.reported.lock().unwrap_or_else(|p| p.into_inner());
        let hosts: Vec<Arc<Host>> = self
            .hosts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|h| only.is_none_or(|name| h.name == name))
            .cloned()
            .collect();
        // http und https desselben Hosts: gedrosselt, solange einer der beiden gedrosselt ist.
        let mut states = std::collections::BTreeMap::<String, bool>::new();
        for host in &hosts {
            let throttled = host
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .throttled(clock);
            *states.entry(host.name.clone()).or_default() |= throttled;
        }
        let mut notices = self.notices.lock().unwrap_or_else(|p| p.into_inner());
        for (name, now) in states {
            if now == reported.contains(&name) {
                continue;
            }
            // Bei voller Warteschlange bleibt der gemeldete Zustand stehen; der nächste Tick holt die Meldung nach.
            if notices.len() >= NOTICE_CAP {
                break;
            }
            if now {
                tracing::info!(host = name.as_str(), "Drosselung beginnt");
                reported.insert(name.clone());
                notices.push(NetworkNotice::Throttled { host: name });
            } else {
                tracing::info!(host = name.as_str(), "Drosselung endet");
                reported.remove(&name);
                notices.push(NetworkNotice::ThrottleCleared { host: name });
            }
        }
    }
    /// Clockless adapter for overload responses. Retry-After is a one-shot Tokio
    /// pause (capped at 300 s), never permanent spacing. Without Retry-After only
    /// 429 doubles spacing; 503 burst detection and recovery require on_result's
    /// complete response stream and configuration.
    pub fn on_response(&self, url: &Url, status: u16, retry_after: Option<Duration>) {
        if !matches!(status, 429 | 503) {
            return;
        }
        let host = self.host(url);
        let mut s = host.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(delay) = retry_after {
            let until = tokio::time::Instant::now() + delay.min(Duration::from_secs(300));
            s.adapter_pause = Some(s.adapter_pause.map_or(until, |old| old.max(until)));
        } else if status == 429 {
            s.increase_spacing();
        }
        host.changed.notify_waiters();
    }
    #[cfg(test)]
    pub(crate) fn spacing_and_limit(&self, url: &Url) -> (Duration, usize) {
        let host = self.host(url);
        let s = host.state.lock().unwrap_or_else(|p| p.into_inner());
        (s.spacing, s.limit)
    }
    /// Momentaufnahme für Fortschrittsanzeigen und deterministische Tests.
    pub fn status(&self, url: &Url, clock: &dyn Clock) -> (usize, bool) {
        let host = self.host(url);
        let mut s = host.state.lock().unwrap_or_else(|p| p.into_inner());
        let throttled = s.throttled(clock);
        (s.limit, throttled)
    }
}
fn auto(cfg: &CrawlConfig) -> bool {
    cfg.speed.auto && cfg.speed.max_urls_per_sec.is_none()
}
