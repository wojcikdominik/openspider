//! Crawl-Kern: Start eines Crawls, Steuerschleife und das Handle zur Steuerung (Datenfluss M1-Plan 3.7).
//!
//! **Ablauf:** `start_crawl` prüft die Eingaben, legt die Crawl-Datei an, startet den Writer-Thread und
//! plant die Start-URL (Spider) bzw. die Listen-URLs (Listenmodus, CRAWL-027/028) ein. Die Steuerschleife
//! (`run`) hält so viele Worker am Laufen, wie `speed.threads` (live über [`CrawlHandle::set_threads`]
//! änderbar) vorgibt, veröffentlicht den Fortschritt (alle 100 ms), schreibt den Heartbeat (alle 2 s) und
//! prüft alle 5 s den freien Speicher (`disk_guard`). Sie endet bei leerer Warteschlange, erreichtem
//! URL-Limit, Stopp oder Pause. Dann wartet sie auf die laufenden Worker, schreibt den Endzustand, führt den
//! abschließenden Checkpoint aus und ruft `EngineDeps::on_finished` (nicht bei Pause, CRAWL-141). Die
//! Weiterleitungs-Flags (`url_flags`) gehen schon während des Laufs mit den Seiten-Batches in den Writer
//! (M1.md 3.11).
//!
//! **Pause** (CRAWL-126): `pause` beendet den Lauf mit Zustand `Paused`. Es startet kein neuer Abruf mehr,
//! laufende werden zu Ende geführt und gespeichert; die Warteschlange liegt ohnehin in der Datei. Der Lauf
//! vermerkt `paused_at` und leert `owner_pid`. Das Fortsetzen (`resume_crawl`, Datei `lifecycle.rs`) baut den
//! Kernzustand aus der Datei wieder auf (Datei `resume.rs`) und startet über [`launch`] denselben Lauf.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_fetch::robots::{RobotsGate, RobotsGateConfig};
use os_fetch::{CookieJar, Fetch};
use os_model::{
    Clock, CrawlConfig, CrawlEvent, CrawlId, CrawlMode, CrawlState, DiscoveryKind, EndReason,
    Progress, RenderingMode, WriteBatch,
};
use os_parse::ParseConfig;
use os_store::{CrawlFile, CrawlInit, CrawlSink, SqliteSink};
use os_url::{NormUrl, RuleSet, Scope};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{interval, interval_at, Instant, MissedTickBehavior};
use url::Url;

use crate::diag;
use crate::error::EngineError;
use crate::frontier::{Cand, Core, CrawlScope, FoundVia, Pop, Purpose};
use crate::list_input::{self, ListOutcome};
use crate::position_rules::PositionRules;
use crate::progress::ProgressTracker;
use crate::sitemaps::{RejectedSitemap, SitemapSeed};
use crate::social::Next;
use crate::types::{CrawlRequest, CrawlSource, CrawlSummary, EngineDeps, FinishedHook};
use crate::worker::{self, Control, Shared, STOP_NONE, STOP_PAUSE, STOP_STOP};
use crate::writer_thread::WriterThread;

/// Höchstzahl paralleler Threads (OS-Grenze, CRAWL-112).
pub const MAX_THREADS: u32 = 200;
/// Abstand der Fortschrittsmeldungen.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// Abstand des Heartbeats in `crawl_meta` (M1-Plan 3.7).
pub const HEARTBEAT_INTERVAL: Duration = os_store::owner::HEARTBEAT_INTERVAL;

/// Steuerung eines laufenden Crawls.
pub struct CrawlHandle {
    network_waits: Arc<crate::host_pace::PaceCancellation>,
    network_notices: Arc<Mutex<Vec<crate::host_pace::NetworkNotice>>>,
    crawl_id: CrawlId,
    progress: watch::Receiver<Progress>,
    control: Arc<Control>,
    writer: crate::writer_thread::WeakWriterSender,
    task: JoinHandle<Result<CrawlSummary, EngineError>>,
    /// Zusammenfassung, sobald der Endzustand gemeldet ist und nur noch die KI-Warteschlange läuft (M4-D05).
    ended: watch::Receiver<Option<CrawlSummary>>,
}

impl CrawlHandle {
    /// Sendet ohne geborgten Handle; App-Sitzungssperren können vor dem Warten freigegeben werden.
    pub fn request_add_urls(
        &self,
        urls: Vec<String>,
    ) -> impl std::future::Future<Output = Result<crate::AddUrlsSummary, EngineError>> + Send + use<>
    {
        let sender = self.control.add_urls.clone();
        async move {
            let (tx, rx) = tokio::sync::oneshot::channel();
            sender
                .send((urls, tx))
                .map_err(|_| EngineError::Invalid("Crawl nicht mehr aktiv".into()))?;
            rx.await
                .map_err(|_| EngineError::Invalid("Crawl wurde beendet".into()))?
        }
    }

    /// Neue Meldungen der Host-Steuerung, einmalig für den nächsten UI-Tick.
    pub fn take_network_notices(&self) -> Vec<crate::host_pace::NetworkNotice> {
        std::mem::take(
            &mut *self
                .network_notices
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }
    /// Sendet zusätzliche Eingaben an die Steuerschleife (CRAWL-131).
    pub async fn add_urls(&self, urls: Vec<String>) -> Result<crate::AddUrlsSummary, EngineError> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.control
            .add_urls
            .send((urls, tx))
            .map_err(|_| EngineError::Invalid("Crawl nicht mehr aktiv".into()))?;
        rx.await
            .map_err(|_| EngineError::Invalid("Crawl wurde beendet".into()))?
    }

    #[cfg(test)]
    pub(crate) fn control(&self) -> Arc<Control> {
        Arc::clone(&self.control)
    }

    /// Kennung des Crawls.
    pub fn crawl_id(&self) -> CrawlId {
        self.crawl_id
    }

    /// Aktueller Fortschritt.
    pub fn progress(&self) -> Progress {
        self.progress.borrow().clone()
    }

    /// Beobachter des Fortschritts.
    pub fn watch(&self) -> watch::Receiver<Progress> {
        self.progress.clone()
    }

    /// Ob der Lauf ganz beendet ist (Checkpoint, Writer und Hook erledigt). Der Fortschritt meldet den Endzustand
    /// schon nach dem dauerhaften Commit; bis hierher kann die Datei noch zusammengeführt werden (AGENT-020).
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    /// Schreibt alle bereits gezählten URLs sofort (UI-018, B4-LAGFIX2). Worker senden ihre Seite vor dem
    /// Zählen; nach der Bestätigung enthält die Crawl-Datei also jede URL eines zuvor gelesenen
    /// [`progress`](Self::progress). `None` bei Rückstau des Writers (siehe `WriterSender::flush_if_idle`).
    pub fn flush_counted(&self) -> Option<impl std::future::Future<Output = bool> + Send + use<>> {
        self.writer.flush_if_idle()
    }

    /// Schreibseite für [`crate::testing::pace_clock`].
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn weak_writer(&self) -> crate::writer_thread::WeakWriterSender {
        self.writer.clone()
    }

    /// Pausiert den Crawl: keine neuen Abrufe, laufende werden gespeichert, Zustand `Paused`, die
    /// Warteschlange bleibt in der Datei. `wait()` liefert danach die Zusammenfassung (kein Abschluss-Hook).
    pub fn pause(&self) {
        self.control.stop.store(STOP_PAUSE, Ordering::SeqCst);
        self.network_waits.cancel();
        self.control.notify.notify_one();
    }

    /// Wie [`pause`](Self::pause), aber der Prozess bleibt Besitzer und wartet auf das Fortsetzen (OUT-286): `owner_pid`
    /// bleibt gesetzt; Heartbeat und Freigabe übernimmt danach [`crate::control::Listener`].
    pub fn pause_and_wait(&self) {
        self.control.hold.store(true, Ordering::SeqCst);
        self.pause();
    }

    /// „Fortsetzen“ aus einem anderen Prozess (OUT-286), solange die Engine noch arbeitet: Steht der Crawl nur wegen
    /// pausierter Hosts (CRAWL-149), enden alle Host-Pausen. `false`: Eine Pause oder ein Stopp ist schon angefordert,
    /// der Lauf endet gleich; fortsetzen muss dann, wer auf sein Ende wartet.
    pub fn resume_request(&self) -> bool {
        if self.control.stop.load(Ordering::SeqCst) != STOP_NONE {
            return false;
        }
        self.control.resume_hosts.store(true, Ordering::SeqCst);
        self.control.notify.notify_one();
        true
    }

    /// Beendet den Crawl; die Warteschlange bleibt erhalten. Laufende Abrufe werden noch gespeichert.
    pub fn stop(&self) {
        self.control.stop.store(STOP_STOP, Ordering::SeqCst);
        self.network_waits.cancel();
        self.control.notify.notify_one();
    }

    /// Ändert die Zahl paralleler Threads (1 bis 200); wirkt sofort auf neue Abrufe (CRAWL-112: ≤ 2 s).
    pub fn set_threads(&self, n: u32) {
        self.control
            .threads
            .store(n.clamp(1, MAX_THREADS), Ordering::SeqCst);
        self.control.notify.notify_one();
    }

    /// Eingriff bei einem pausierten Host (CRAWL-149); ohne Wirkung, wenn er nicht (mehr) pausiert.
    pub fn host_action(&self, host: &str, action: crate::host_pause::HostAction) {
        self.control
            .host_actions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((host.to_string(), action));
        self.control.notify.notify_one();
    }

    /// Zusammenfassung, sobald der Endzustand dauerhaft geschrieben und gemeldet ist und der Lauf nur noch auf die
    /// KI-Warteschlange wartet (08 AI-020 [M4], Nachtrag 28.11.2026: die Statusabfrage wartet nie auf die
    /// Warteschlange; Folgeschritte wie Abschluss-Hook bzw. Crawl-Analyse erst nach `wait()`). `None`, wenn der Lauf
    /// ohne diese Phase endet (ohne KI-Warteschlange, bei einem Fehler): dann ist `wait()` gleich fertig.
    pub fn ended(&self) -> impl std::future::Future<Output = Option<CrawlSummary>> + Send + use<> {
        let mut rx = self.ended.clone();
        async move {
            match rx.wait_for(Option::is_some).await {
                Ok(summary) => (*summary).clone(),
                Err(_) => None,
            }
        }
    }

    /// Pausiert den Crawl ohne geborgten Handle (z. B. während `wait()`); wirkt wie [`pause`](Self::pause), auch in
    /// der Phase, in der nur noch die KI-Warteschlange läuft (08 AI-020 [M4], Nachtrag 28.11.2026: SIGINT der CLI).
    pub fn pauser(&self) -> impl Fn() + Send + Sync + 'static {
        let control = Arc::clone(&self.control);
        let waits = Arc::clone(&self.network_waits);
        move || {
            control.stop.store(STOP_PAUSE, Ordering::SeqCst);
            waits.cancel();
            control.notify.notify_one();
        }
    }

    /// Wartet auf das Ende und liefert die Zusammenfassung.
    pub async fn wait(self) -> Result<CrawlSummary, EngineError> {
        self.task
            .await
            .map_err(|e| EngineError::Join(e.to_string()))?
    }
}

/// Baut das robots.txt-Gate ausschließlich über `RobotsGateConfig::from_crawl_config` (M1-N04: ohne Uhr,
/// Token aus `user_agents::resolve`, nie die Preset-Kennung; kein Struct-Literal).
/// robots-Gate des Laufs; Musterdeckel, Fallenwächter und Ressourcengrenzen fragen es bei der Aufnahme nach schon bekannten
/// Regeln. Ein fortgesetzter Crawl kennt die gespeicherten Dateien sofort.
fn build_gate(cfg: &CrawlConfig, core: &mut Core) -> Arc<RobotsGate> {
    let mut gate = RobotsGate::new(RobotsGateConfig::from_crawl_config(cfg));
    let files = std::mem::take(&mut core.known_robots);
    if core.pattern_guard.is_some() || core.resource_limits.active() {
        gate.remember(files);
    }
    let gate = Arc::new(gate);
    if let Some(guard) = &mut core.pattern_guard {
        guard.set_robots(Arc::clone(&gate));
    }
    core.resource_limits.set_robots(&gate);
    gate
}

/// Parse-Konfiguration: Pixelbreiten an, Token wie das robots-Gate.
fn parse_config(cfg: &CrawlConfig) -> ParseConfig {
    let mut p = ParseConfig::from_crawl_config(cfg);
    p.robots_token = os_fetch::user_agents::resolve(&cfg.user_agent).robots_token;
    p.pixel = true;
    p
}

/// Ausgangspunkte für Sitemaps beim Start: `sitemaps.urls` und eine Start-URL, die auf `.xml`/`.xml.gz` endet; dazu die
/// verworfenen Einträge (CRAWL-148).
pub(crate) fn initial_sitemap_seeds(
    cfg: &CrawlConfig,
    start: Option<&Url>,
) -> (Vec<SitemapSeed>, Vec<RejectedSitemap>) {
    let (mut seeds, rejected) = crate::sitemaps::configured_seeds(cfg, start);
    if let Some(start) = start {
        if list_input::is_sitemap_url(start) {
            seeds.push(SitemapSeed {
                url: start.clone(),
                found_via: "start".to_string(),
            });
        }
    }
    (seeds, rejected)
}

/// Rückfall `JavaScript-Rendering` → Fehler (CRAWL-077: kein stiller Rückfall auf den Textmodus).
pub(crate) fn check_rendering(cfg: &CrawlConfig) -> Result<(), EngineError> {
    if cfg.rendering.mode == RenderingMode::JavaScript {
        os_render::api::check_available(&os_render::LaunchOpts {
            chromium_path: cfg.rendering.chromium_path.as_ref().map(Into::into),
            ..Default::default()
        })
        .map_err(|e| EngineError::Invalid(format!("JavaScript-Rendering: {e}")))?;
    }
    Ok(())
}

/// Öffnet die Senke des Writers (Standard: `SqliteSink`).
pub(crate) fn open_sink(deps: &EngineDeps, file: &Path) -> Result<Box<dyn CrawlSink>, EngineError> {
    Ok(match &deps.sink_factory {
        Some(factory) => factory(file, deps.profile)?,
        None => Box::new(SqliteSink::open(file, deps.profile)?.with_clock(deps.clock.clone())),
    })
}

/// Startet einen neuen Crawl.
pub async fn start_crawl<F: Fetch>(
    fetcher: Arc<F>,
    req: CrawlRequest,
    deps: EngineDeps,
) -> Result<CrawlHandle, EngineError> {
    if !matches!(req.source, CrawlSource::Serp { .. }) && deps.renderer.is_none() {
        // Boxed: keeps the start future small (crawl_future_size).
        Box::pin(crate::render_glue::Session::preflight(
            &*fetcher,
            &req.config,
        ))
        .await?;
    }
    match &req.source {
        CrawlSource::Serp { rows, label } => {
            let (rows, label) = (rows.clone(), label.clone());
            crate::heap(|| start_serp(fetcher, req, deps, rows, label)).await
        }
        CrawlSource::Spider { start_url } => {
            // CRAWL-001: Alle Wege (App, CLI, MCP, Planer) legen den Crawl hier an; ab hier gibt es keine Zugangsdaten mehr.
            let mut start = os_url::parse_crawl_start(start_url)
                .map_err(|e| EngineError::Invalid(format!("Start-URL: {e}")))?
                .url;
            if req.config.advanced.crawl_fragments {
                if let Some((_, fragment)) = start_url.split_once('#') {
                    start.url.set_fragment(Some(fragment));
                    start = crate::fragments::normalize(&start.url, true);
                }
            }
            crate::heap(|| start_spider(fetcher, req, deps, start)).await
        }
        CrawlSource::List { items, label } => {
            let (items, label) = (items.clone(), label.clone());
            crate::heap(|| start_list(fetcher, req, deps, items, label)).await
        }
    }
}

/// Gemeinsame Teile eines neuen Crawls.
struct Fresh {
    cfg: Arc<CrawlConfig>,
    rules: RuleSet,
    crawl_id: CrawlId,
    now: os_model::Timestamp,
}

fn prepare_fresh(
    req: &CrawlRequest,
    deps: &EngineDeps,
    mode: CrawlMode,
) -> Result<Fresh, EngineError> {
    let mut cfg = req.config.clone();
    cfg.mode = mode;
    cfg.speed.threads = cfg.speed.threads.clamp(1, MAX_THREADS);
    if mode != CrawlMode::Serp && deps.renderer.is_none() {
        check_rendering(&cfg)?;
    }
    let rules = RuleSet::compile(
        &cfg.scope.include,
        &cfg.scope.exclude,
        cfg.scope.regex_partial_match,
    )
    .map_err(|e| EngineError::Invalid(e.to_string()))?;
    PositionRules::compile(&cfg)?;
    let now = deps.clock.now();
    Ok(Fresh {
        cfg: Arc::new(cfg),
        rules,
        crawl_id: deps.ids.new_crawl_id(now),
        now,
    })
}

/// Metadaten des ersten Batches.
fn start_meta(
    deps: &EngineDeps,
    cfg: &CrawlConfig,
    now: os_model::Timestamp,
) -> Vec<(String, String)> {
    vec![
        (
            "state".to_string(),
            CrawlState::Running.as_str().to_string(),
        ),
        ("started_at".to_string(), now.to_db()),
        ("heartbeat_at".to_string(), now.to_db()),
        ("owner_kind".to_string(), deps.owner_kind.to_string()),
        ("owner_pid".to_string(), std::process::id().to_string()),
        crate::social::captured_meta(cfg),
    ]
}

/// Ereignis „Wenig freier Speicherplatz“ beim Start (CRAWL-124).
fn start_disk_event(file: &Path, deps: &EngineDeps) -> Option<CrawlEvent> {
    crate::disk_guard::start_warning(file).map(|message| CrawlEvent {
        at: deps.clock.now(),
        kind: "warn".to_string(),
        code: "disk_space_low".to_string(),
        message,
    })
}

async fn start_spider<F: Fetch>(
    fetcher: Arc<F>,
    req: CrawlRequest,
    deps: EngineDeps,
    start: NormUrl,
) -> Result<CrawlHandle, EngineError> {
    let Fresh {
        cfg,
        rules,
        crawl_id,
        now,
    } = prepare_fresh(&req, &deps, CrawlMode::Spider)?;
    drop(CrawlFile::create_with_protection(
        &req.file,
        &CrawlInit {
            crawl_id,
            mode: CrawlMode::Spider,
            start_url: Some(start.encoded.clone()),
            list_source: None,
            project: req.project.clone(),
            name: req.name.clone(),
            config: (*cfg).clone(),
            created_at: now,
        },
        deps.profile,
        crate::lifecycle::run_protection(fetcher.target_protection()),
    )?);
    let writer = WriterThread::spawn(open_sink(&deps, &req.file)?);

    let mut core = Core::new(cfg.limits.max_urls, cfg.limits.max_depth);
    core.render_fragments = cfg.rendering.mode == RenderingMode::JavaScript;
    core.limits = cfg.limits.clone();
    if cfg.advanced.cookies == os_model::CookieMode::SessionOnly {
        core.sessions[0] = Some(Arc::new(CookieJar::new()));
    }
    crate::session_guard::initialize(&mut core, &cfg, &deps)?;
    crate::pattern_guard::initialize(&mut core, &cfg, deps.clock.clone())?;
    let scope = CrawlScope::new(Scope::new(&start, &cfg.scope).with_cdns(&cfg.cdns));

    // Start-URL und Metadaten. Ist die Start-URL eine Sitemap-Datei, holt sie ausschließlich der Sitemap-Ingest
    // (K-41a); ihre URL-Zeile entsteht mit dem Ergebnis des Abrufs, nicht als Crawl-URL.
    let (seeds, rejected_sitemaps) = initial_sitemap_seeds(&cfg, Some(&start.url));
    let start_is_sitemap = seeds.iter().any(|s| s.found_via == "start");
    let mut first = WriteBatch::default();
    if !start_is_sitemap {
        core.discover(
            &Cand {
                norm: &start,
                internal: true,
                kind: DiscoveryKind::Start,
                via: FoundVia::Start,
                resource: None,
                store: true,
                crawl: true,
                reason: None,
                resource_like: false,
                apply_rules: false,
                purpose: Purpose::Page,
                source: None,
            },
            Some(0),
            0,
            0,
            &rules,
            &mut first,
        );
    }
    first.meta = start_meta(&deps, &cfg, now);
    first.events.extend(start_disk_event(&req.file, &deps));
    first
        .events
        .extend(rejected_sitemaps.iter().map(|r| r.event(now)));
    if writer.sender().send(first).await.is_err() {
        return Err(writer_error(writer.finish().err()));
    }
    Ok(launch(Setup {
        fetcher,
        cfg,
        rules,
        deps,
        file: req.file,
        crawl_id,
        core,
        scope,
        start_encoded: start.encoded,
        writer,
        tracker_started_at: now,
        tracker_elapsed: Duration::ZERO,
        crawled: 0,
        paused_total: Duration::ZERO,
        primed_origins: HashSet::new(),
        seeds,
        rejected_sitemaps,
    }))
}

async fn start_list<F: Fetch>(
    fetcher: Arc<F>,
    req: CrawlRequest,
    deps: EngineDeps,
    items: Vec<String>,
    label: String,
) -> Result<CrawlHandle, EngineError> {
    let Fresh {
        cfg,
        rules,
        crawl_id,
        now,
    } = prepare_fresh(&req, &deps, CrawlMode::List)?;
    let mut plan = list_input::plan(&items, &cfg)?;
    if cfg.advanced.crawl_fragments {
        crate::fragments::restore_list_fragments(&mut plan, &cfg)?;
    }
    // Anker des Crawl-Bereichs: die erste gültige Listen-URL, sonst die erste Sitemap-Adresse
    let anchor = plan
        .entries
        .iter()
        .find(|e| {
            matches!(
                e.outcome,
                ListOutcome::Ok | ListOutcome::Excluded | ListOutcome::NotIncluded
            )
        })
        .or_else(|| {
            plan.entries
                .iter()
                .find(|e| e.outcome == ListOutcome::Sitemap)
        })
        .and_then(|e| e.url.clone())
        .ok_or_else(|| EngineError::Invalid("Die Liste enthält keine gültige URL".to_string()))?;

    let file_handle = CrawlFile::create_with_protection(
        &req.file,
        &CrawlInit {
            crawl_id,
            mode: CrawlMode::List,
            start_url: None,
            list_source: Some(label),
            project: req.project.clone(),
            name: req.name.clone(),
            config: (*cfg).clone(),
            created_at: now,
        },
        deps.profile,
        crate::lifecycle::run_protection(fetcher.target_protection()),
    )?;

    let max_depth = cfg.limits.max_depth.or(Some(0));
    let mut core = Core::new(cfg.limits.max_urls, max_depth);
    core.render_fragments = cfg.rendering.mode == RenderingMode::JavaScript;
    core.limits = cfg.limits.clone();
    core.list_mode = true;
    if cfg.advanced.cookies == os_model::CookieMode::SessionOnly {
        core.sessions[0] = Some(Arc::new(CookieJar::new()));
    }
    crate::session_guard::initialize(&mut core, &cfg, &deps)?;
    crate::pattern_guard::initialize(&mut core, &cfg, deps.clock.clone())?;
    let mut scope = CrawlScope::new(Scope::new(&anchor, &cfg.scope).with_cdns(&cfg.cdns));
    for e in &plan.entries {
        if let Some(u) = &e.url {
            if let Some(host) = u.url.host_str() {
                scope.add_host(host);
            }
        }
    }

    let mut first = WriteBatch::default();
    let (mut seeds, rejected_sitemaps) = initial_sitemap_seeds(&cfg, None);
    let mut rows: Vec<(u64, String, Option<i64>, &'static str)> = Vec::new();
    for e in &plan.entries {
        let id = match (&e.url, e.outcome) {
            (Some(norm), ListOutcome::Ok | ListOutcome::Excluded | ListOutcome::NotIncluded) => {
                // „Nur Sitzung“ (CRAWL-088): Jede Listen-URL ist ein eigener Seed mit eigenem Cookie-Speicher,
                // den ihre Weiterleitungsziele erben.
                let session = if e.outcome == ListOutcome::Ok
                    && cfg.advanced.cookies == os_model::CookieMode::SessionOnly
                {
                    core.new_session(if core.session_guard.is_some() {
                        core.session_jar(0)
                    } else {
                        Some(Arc::new(CookieJar::new()))
                    })
                } else {
                    0
                };
                Some(
                    core.discover(
                        &Cand {
                            norm,
                            internal: true,
                            kind: DiscoveryKind::ListInput,
                            via: FoundVia::List,
                            resource: None,
                            store: true,
                            crawl: true,
                            reason: None,
                            resource_like: false,
                            apply_rules: true,
                            purpose: Purpose::Page,
                            source: None,
                        },
                        Some(0),
                        0,
                        session,
                        &rules,
                        &mut first,
                    )
                    .0,
                )
            }
            (Some(norm), ListOutcome::Duplicate) => core.lookup(&norm.encoded).map(|s| s.id.0),
            (Some(norm), ListOutcome::Sitemap) => {
                seeds.push(SitemapSeed {
                    url: norm.url.clone(),
                    found_via: "list".to_string(),
                });
                None
            }
            _ => None,
        };
        rows.push((e.position, e.original.clone(), id, e.outcome.as_str()));
    }
    {
        let conn = file_handle.conn();
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(os_store::StoreError::from)?;
        for (position, original, id, outcome) in &rows {
            // Zahlen und Ergebnis stehen als Literale im SQL (nur Ganzzahlen bzw. feste Wörter), der Text
            // der Eingabe als Parameter.
            let url_id = id.map_or_else(|| "NULL".to_string(), |i| i.to_string());
            conn.execute(
                &format!(
                    "INSERT INTO list_input (position, original, url_id, outcome) \
                     VALUES ({position}, ?1, {url_id}, '{outcome}')"
                ),
                [original.as_str()],
            )
            .map_err(os_store::StoreError::from)?;
        }
        conn.execute_batch("COMMIT")
            .map_err(os_store::StoreError::from)?;
    }
    drop(file_handle);

    let c = &plan.counts;
    for (key, value) in [
        ("list_read", c.read),
        ("list_invalid", c.invalid),
        ("list_ignored_lines", c.ignored_lines),
        ("list_duplicates", c.duplicates),
        ("list_excluded", c.excluded),
        ("list_not_included", c.not_included),
        ("list_sitemaps", c.sitemaps),
        ("list_to_crawl", c.to_crawl),
    ] {
        first.counters.push((key.to_string(), value as i64));
    }
    first.meta = start_meta(&deps, &cfg, now);
    first.events.extend(start_disk_event(&req.file, &deps));
    first
        .events
        .extend(rejected_sitemaps.iter().map(|r| r.event(now)));
    let writer = WriterThread::spawn(open_sink(&deps, &req.file)?);
    if writer.sender().send(first).await.is_err() {
        return Err(writer_error(writer.finish().err()));
    }
    Ok(launch(Setup {
        fetcher,
        cfg,
        rules,
        deps,
        file: req.file,
        crawl_id,
        core,
        scope,
        start_encoded: String::new(),
        writer,
        tracker_started_at: now,
        tracker_elapsed: Duration::ZERO,
        crawled: 0,
        paused_total: Duration::ZERO,
        primed_origins: HashSet::new(),
        seeds,
        rejected_sitemaps,
    }))
}

async fn start_serp<F: Fetch>(
    fetcher: Arc<F>,
    req: CrawlRequest,
    deps: EngineDeps,
    rows: Vec<crate::serp_input::SerpRow>,
    label: String,
) -> Result<CrawlHandle, EngineError> {
    let Fresh {
        cfg,
        rules,
        crawl_id,
        now,
    } = prepare_fresh(&req, &deps, CrawlMode::Serp)?;
    let file = CrawlFile::create_with_protection(
        &req.file,
        &CrawlInit {
            crawl_id,
            mode: CrawlMode::Serp,
            start_url: None,
            list_source: Some(label),
            project: req.project.clone(),
            name: req.name.clone(),
            config: (*cfg).clone(),
            created_at: now,
        },
        deps.profile,
        crate::lifecycle::run_protection(fetcher.target_protection()),
    )?;
    crate::serp_input::seed(&file, &rows)?;
    let mut core = Core::new(0, None);
    for i in 0..rows.len() {
        core.register(
            &format!("urn:openspider:serp:{}", i + 1),
            os_model::UrlId((i + 1) as i64),
            None,
            crate::frontier::F_QUEUED | crate::frontier::F_IN_TABLES,
        );
    }
    core.next_url_id = rows.len() as i64 + 1;
    drop(file);
    let anchor = os_url::parse_start_url("https://serp.invalid/").expect("static URL");
    let scope = CrawlScope::new(Scope::new(&anchor, &cfg.scope));
    let writer = WriterThread::spawn(open_sink(&deps, &req.file)?);
    let first = WriteBatch {
        meta: start_meta(&deps, &cfg, now),
        ..Default::default()
    };
    if writer.sender().send(first).await.is_err() {
        return Err(writer_error(writer.finish().err()));
    }
    Ok(launch(Setup {
        fetcher,
        cfg,
        rules,
        deps,
        file: req.file,
        crawl_id,
        core,
        scope,
        start_encoded: String::new(),
        writer,
        tracker_started_at: now,
        tracker_elapsed: Duration::ZERO,
        crawled: 0,
        paused_total: Duration::ZERO,
        primed_origins: HashSet::new(),
        seeds: Vec::new(),
        rejected_sitemaps: Vec::new(),
    }))
}

pub(crate) fn writer_error(e: Option<os_store::StoreError>) -> EngineError {
    match e {
        Some(e) => EngineError::Store(e),
        None => EngineError::Join("Writer-Thread ist beendet".to_string()),
    }
}

/// Alles, was [`launch`] braucht, um den Lauf eines Crawls zu starten (neu oder fortgesetzt).
pub(crate) struct Setup<F: Fetch> {
    pub fetcher: Arc<F>,
    pub cfg: Arc<CrawlConfig>,
    pub rules: RuleSet,
    pub deps: EngineDeps,
    pub file: PathBuf,
    pub crawl_id: CrawlId,
    pub core: Core,
    pub scope: CrawlScope,
    pub start_encoded: String,
    pub writer: WriterThread,
    pub tracker_started_at: os_model::Timestamp,
    /// Bisherige Laufzeit des Crawls (Fortsetzen), Pausen eingeschlossen.
    pub tracker_elapsed: Duration,
    pub crawled: u64,
    pub paused_total: Duration,
    pub primed_origins: HashSet<String>,
    pub seeds: Vec<SitemapSeed>,
    /// Verworfene Einträge aus `sitemaps.urls`, einmalig für App und Kommandozeile gemeldet (CRAWL-148).
    pub rejected_sitemaps: Vec<RejectedSitemap>,
}

/// Bausteine für den gemeinsamen Zustand (auch für „Neu crawlen“ benutzt).
pub(crate) struct SharedInit<F: Fetch> {
    pub fetcher: Arc<F>,
    pub cfg: Arc<CrawlConfig>,
    pub clock: Arc<dyn Clock>,
    pub scope: CrawlScope,
    pub rules: RuleSet,
    pub core: Core,
    pub writer: crate::writer_thread::WriterSender,
    pub tracker: ProgressTracker,
    pub start_encoded: String,
    pub primed_origins: HashSet<String>,
}

/// Gemeinsamer Zustand aus den Bausteinen; liefert auch die Steuerung (`Control`).
pub(crate) fn make_shared<F: Fetch>(mut init: SharedInit<F>) -> (Arc<Shared<F>>, Arc<Control>) {
    crate::memory::set_system_probe(crate::render_glue::process_memory_sample);
    init.core.limits = init.cfg.limits.clone();
    init.core.external_budget.configure(&init.cfg.limits);
    init.core.resource_limits.configure(&init.cfg.limits);
    init.core.always_follow_redirects = init.cfg.advanced.always_follow_redirects;
    init.core.always_follow_canonicals = init.cfg.advanced.always_follow_canonicals;
    init.core.render_fragments = init.cfg.rendering.mode == RenderingMode::JavaScript;
    if init.cfg.scope.subfolder_only {
        if let Some(folder) = crate::external_checks::start_folder(&init.start_encoded) {
            init.core.folder_policy = Some((folder, init.cfg.scope.crawl_outside_start_folder));
        }
    }
    let (add_urls, add_rx) = tokio::sync::mpsc::unbounded_channel();
    let control = Arc::new(Control {
        add_urls,
        notify: tokio::sync::Notify::new(),
        threads: AtomicU32::new(init.cfg.speed.threads),
        memory_threads: AtomicU32::new(u32::MAX),
        stop: AtomicU8::new(STOP_NONE),
        reason: Mutex::new(None),
        host_actions: Mutex::default(),
        resume_hosts: Default::default(),
        hold: Default::default(),
    });
    let render_session = crate::render_glue::Session::new(
        &init.cfg,
        init.fetcher.render_config().as_ref(),
        init.fetcher.target_protection(),
        init.fetcher.target_guard(),
    );
    // Start, Fortsetzen, Übernehmen und „Neu crawlen“ weisen ungültige Regeln vorher ab; hier endet der Lauf sofort.
    let (position_rules, rule_error) = match PositionRules::compile(&init.cfg) {
        Ok(rules) => (rules, None),
        Err(e) => (PositionRules::default(), Some(e)),
    };
    let sh = Arc::new(Shared {
        render_session,
        sitemap_ingest_lock: Default::default(),
        add_rx: tokio::sync::Mutex::new(add_rx),
        fetcher: init.fetcher,
        gate: build_gate(&init.cfg, &mut init.core),
        pcfg: parse_config(&init.cfg),
        clock: init.clock,
        scope: init.scope,
        rules: init.rules,
        position_rules,
        core: Mutex::new(init.core),
        ctl: Arc::clone(&control),
        writer: init.writer,
        progress: Mutex::new(init.tracker),
        abort: AtomicBool::new(rule_error.is_some()),
        error: Mutex::new(rule_error),
        host_pacer: crate::host_pace::HostPacer::new(init.cfg.speed.max_per_host),
        start_url: init.start_encoded,
        cfg: init.cfg,
        primed_origins: init.primed_origins,
        ai: Default::default(),
        store_ai_inputs: AtomicBool::new(false),
        social: Default::default(),
    });
    sh.host_pacer.configure(&sh.cfg);
    (sh, control)
}

/// Fortschrittsrechner für einen (fortgesetzten) Lauf.
pub(crate) fn make_tracker(
    cfg: &CrawlConfig,
    clock: &dyn Clock,
    started_at: os_model::Timestamp,
    elapsed: Duration,
    crawled: u64,
    paused_total: Duration,
) -> ProgressTracker {
    let limit = (cfg.limits.max_urls > 0).then_some(cfg.limits.max_urls);
    let mut tracker = ProgressTracker::new(started_at, clock.monotonic(), limit);
    if crawled > 0 || !paused_total.is_zero() || !elapsed.is_zero() {
        tracker.resume_with_elapsed(crawled, paused_total, elapsed);
    }
    tracker
}

/// Startet den Lauf: Steuerschleife als Task, Handle zur Steuerung.
pub(crate) fn launch<F: Fetch>(setup: Setup<F>) -> CrawlHandle {
    let Setup {
        fetcher,
        cfg,
        rules,
        deps,
        file,
        crawl_id,
        mut core,
        scope,
        start_encoded,
        writer,
        tracker_started_at,
        tracker_elapsed,
        crawled,
        paused_total,
        primed_origins,
        seeds,
        rejected_sitemaps,
    } = setup;
    let deps = crate::memory::resource_deps(deps);
    // Nur Kennung und Betriebsparameter loggen: URLs und Konfiguration können Geheimnisse enthalten.
    tracing::info!(%crawl_id, threads = cfg.speed.threads, "Crawl gestartet");
    // OUT-240 (K2-61): additional, secret-free configuration summary at initialization.
    tracing::info!(%crawl_id, mode = ?cfg.mode, start_url = %os_fetch::redact::url(&start_encoded), limits = ?cfg.limits, rendering = ?cfg.rendering.mode, "Crawl-Konfiguration Start");
    crate::trap_guard::log_hints(&cfg);
    // RAM-Fenster der Warteschlange (K-78 b); beim Fortsetzen hat `resume::restore` es schon eingeschaltet
    if !core.frontier.spill_enabled() {
        core.frontier
            .enable_spill(crate::queue::queue_window(), file.clone());
    }
    core.host_pauses = crate::host_pause::HostPauses::new(&cfg, deps.owner_kind);
    let hidden_result = crate::frontier::restore_hidden(&file, &cfg, &mut core);
    let mut tracker = make_tracker(
        &cfg,
        &*deps.clock,
        tracker_started_at,
        tracker_elapsed,
        crawled,
        paused_total,
    );
    tracker.track_file(&file);
    let api_ctx = Box::new(os_integrations::ApiCtx {
        cfg: (*cfg).clone(),
        secrets: os_integrations::crawl_glue::environment_view_for(deps.secrets.clone(), &cfg),
        network: fetcher.network_settings().unwrap_or_default(),
        allow_api_override: false,
        quota_ledger: None,
    });
    let (sh, control) = make_shared(SharedInit {
        fetcher,
        cfg,
        clock: deps.clock.clone(),
        scope,
        rules,
        core,
        writer: writer.sender(),
        tracker,
        start_encoded,
        primed_origins,
    });
    // Fortgesetzter Crawl: Aus dem früheren Lauf können Social-Bilder offen sein.
    if crawled > 0 {
        sh.social.mark(&sh.cfg);
    }
    if let Some(renderer) = &deps.renderer {
        let _ = sh.render_session.injected.set(renderer.clone());
    }
    if let Err(error) = hidden_result {
        sh.fail(error);
    }
    let (queued, discovered) = {
        let c = sh.core.lock().unwrap_or_else(|p| p.into_inner());
        (c.frontier.len() as u64, c.discovered())
    };
    let initial = sh
        .progress
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .snapshot(deps.clock.monotonic(), queued, discovered, 0);
    crate::memory::guard_start(&sh);
    let (progress_tx, progress_rx) = watch::channel(initial);
    sh.host_pacer.report_rejected_sitemaps(rejected_sitemaps);
    let network_notices = sh.host_pacer.notices();
    let network_waits = sh.host_pacer.cancellation();
    let counted = writer.sender().downgrade();
    let (ended_tx, ended) = watch::channel(None);
    let parts = RunParts {
        sh,
        writer,
        progress_tx,
        crawl_id,
        file,
        api_ctx,
        hook: deps.on_finished.clone(),
        seeds,
        clock: deps.clock.clone(),
        ai_queue: deps.ai_queue.clone(),
        owner_kind: deps.owner_kind,
        ended: ended_tx,
    };
    // Spawn only a pointer: the runner future is too large to be copied through Tokio's spawn frames.
    let task = tokio::spawn(crate::heap(|| run(parts)));
    CrawlHandle {
        network_waits,
        network_notices,
        crawl_id,
        progress: progress_rx,
        control,
        writer: counted,
        task,
        ended,
    }
}

struct RunParts<F: Fetch> {
    /// Rund 5 KB; hier und in [`run`] nur ein Zeiger, sonst läge der Wert mehrfach in dessen Future (CRAWL-001).
    api_ctx: Box<os_integrations::ApiCtx>,
    sh: Arc<Shared<F>>,
    writer: WriterThread,
    progress_tx: watch::Sender<Progress>,
    crawl_id: CrawlId,
    file: PathBuf,
    hook: Option<FinishedHook>,
    seeds: Vec<SitemapSeed>,
    clock: Arc<dyn Clock>,
    /// KI-Warteschlange (M4-D05).
    ai_queue: Option<Arc<dyn os_model::ai::hook::AiQueue>>,
    owner_kind: &'static str,
    /// Frühe Zusammenfassung für [`CrawlHandle::ended`].
    ended: watch::Sender<Option<CrawlSummary>>,
}

/// Wie der Lauf endete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    QueueEmpty,
    LimitReached,
    Stopped,
    Paused,
    Failed,
}

fn publish<F: Fetch>(sh: &Shared<F>, tx: &watch::Sender<Progress>) {
    let now = sh.clock.monotonic();
    let (queued, paused_hosts, discovered, active, memory) = {
        let core = sh.core.lock().unwrap_or_else(|p| p.into_inner());
        (
            core.waiting(),
            core.paused_hosts(now),
            core.discovered(),
            core.active as u32,
            core.memory(),
        )
    };
    diag::record_core_memory(&memory);
    let mut snapshot = sh
        .progress
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .snapshot(now, queued, discovered, active);
    snapshot.paused_hosts = paused_hosts;
    tx.send_replace(snapshot);
}

/// Ende ohne Eingriff: Kein Abruf läuft mehr und es ist keiner mehr zu starten.
fn natural_end(core: &Core) -> Option<End> {
    if core.active != 0 || core.holds_failures() {
        None
    } else if core.frontier.is_empty() && core.deferred.is_empty() {
        Some(End::QueueEmpty)
    } else if core.started >= core.max_urls {
        Some(End::LimitReached)
    } else {
        None
    }
}

/// Das Ende, das vor einem Pause- oder Stoppwunsch schon feststand; `None`, wenn der Wunsch noch etwas anhält (auch eine
/// unterbrochene Sitemap-Aufnahme vor dem ersten Abruf).
fn end_before_request(core: &Core) -> Option<End> {
    natural_end(core).filter(|_| core.finished_undisturbed)
}

/// Meldet den Fortschritt weiter im üblichen Takt, während nur noch der Abschluss geschrieben wird (CRAWL-130): Die Zeit läuft
/// weiter, die Rate fällt auf 0. Eine eigene Aufgabe, damit der Takt nicht am Schreiben hängt. Sie endet mit
/// [`stop`](Self::stop), spätestens beim Fallenlassen.
struct ClosingTicker(JoinHandle<()>);

impl ClosingTicker {
    fn start<F: Fetch>(sh: &Arc<Shared<F>>, tx: &Arc<watch::Sender<Progress>>) -> Self {
        // Nur schwach: Der gemeinsame Zustand hält den Writer offen und darf nicht am Takt hängen.
        let (sh, tx) = (Arc::downgrade(sh), Arc::downgrade(tx));
        ClosingTicker(tokio::spawn(async move {
            let mut tick = interval_at(Instant::now() + PROGRESS_INTERVAL, PROGRESS_INTERVAL);
            tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let (Some(sh), Some(tx)) = (sh.upgrade(), tx.upgrade()) else {
                    return;
                };
                publish(&sh, &tx);
            }
        }))
    }

    /// Beendet den Takt und wartet darauf: Danach kommt keine Meldung mehr von hier.
    async fn stop(mut self) {
        self.0.abort();
        let _ = (&mut self.0).await;
    }
}

impl Drop for ClosingTicker {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Meldet den Endzustand als letzte Meldung des Laufs. Eine Pause steht im Tracker schon fest.
async fn publish_end<F: Fetch>(
    sh: &Shared<F>,
    tx: &watch::Sender<Progress>,
    ticker: Option<ClosingTicker>,
    state: CrawlState,
    reason: Option<EndReason>,
) {
    if let Some(ticker) = ticker {
        ticker.stop().await;
        sh.progress
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .finish(sh.clock.monotonic(), state, reason);
    }
    publish(sh, tx);
}

/// Der Fortschritt als Metadatum der Crawl-Datei (CRAWL-130).
pub(crate) fn snapshot_batch(progress: &Progress) -> Result<WriteBatch, EngineError> {
    let text = serde_json::to_string(progress).map_err(|e| EngineError::Invalid(e.to_string()))?;
    let mut batch = WriteBatch::default();
    batch.meta.push(("progress_snapshot".into(), text));
    Ok(batch)
}

fn rule_events<F: Fetch>(sh: &Shared<F>, batch: &mut WriteBatch) {
    let pattern_rules = {
        let core = sh.lock_core();
        core.pattern_guard
            .as_ref()
            .map_or_else(Vec::new, |g| g.take_warnings())
    };
    let rules = sh.rules.take_warnings().into_iter().map(|w| {
        let list = match w.kind {
            os_url::RuleKind::Include => "Include",
            os_url::RuleKind::Exclude => "Exclude",
        };
        (list, w)
    });
    for (list, w) in rules.chain(pattern_rules.into_iter().map(|w| ("Vorrangregel", w))) {
        batch
            .counters
            .push((format!("regex_too_complex:{}", w.pattern), 1));
        batch.events.push(CrawlEvent {
            at: sh.clock.now(),
            kind: "warn".to_string(),
            code: "regex_too_complex".to_string(),
            message: format!("{list}-Zeile {}: {} ({})", w.line + 1, w.message, w.pattern),
        });
    }
}

async fn run<F: Fetch>(parts: RunParts<F>) -> Result<CrawlSummary, EngineError> {
    let RunParts {
        api_ctx,
        sh,
        writer,
        progress_tx,
        crawl_id,
        file,
        hook,
        seeds,
        clock,
        ai_queue,
        owner_kind,
        ended,
    } = parts;
    let ctl = Arc::clone(&sh.ctl);
    let progress_tx = Arc::new(progress_tx);

    // Sitemaps aus Konfiguration bzw. Start-URL bzw. Liste
    if !seeds.is_empty() {
        if let Err(worker::Failure::Engine(e)) =
            crate::heap(|| crate::sitemap_ingest::ingest_sitemaps(&sh, seeds)).await
        {
            sh.fail(e);
        }
    }

    // INTEG-015/017: sitemap seeds are known; workers still use the regular frontier/robots gate.
    let api_run =
        crate::heap(|| initialize_apis(&file, api_ctx, clock.clone(), &writer, &sh)).await?;

    // M4-D05 (08 AI-020 [M4], AI-039, E-6 a): Sitzung der KI-Warteschlange dieses Laufs, analog zu den API-Quellen.
    let ai_session = crate::ai_queue::begin(ai_queue.as_ref(), &file, &sh.cfg, owner_kind);
    if let Some(session) = &ai_session {
        let _ = sh.ai.set(session.clone());
    }
    let ai_end = crate::ai_queue::EndGuard::new(ai_session);

    let mut set: JoinSet<()> = JoinSet::new();
    let mut progress_tick = interval(PROGRESS_INTERVAL);
    progress_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heartbeat = interval_at(Instant::now() + HEARTBEAT_INTERVAL, HEARTBEAT_INTERVAL);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut disk_tick = interval_at(
        Instant::now() + crate::disk_guard::CHECK_INTERVAL,
        crate::disk_guard::CHECK_INTERVAL,
    );
    disk_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    // Hintergrundarbeit für das RAM-Fenster der Warteschlange (Auslagern, Nachladen), höchstens eine zugleich
    let mut maint: JoinSet<()> = JoinSet::new();
    let queue_failures = Arc::new(AtomicU32::new(0));

    let mut last_snapshot = clock.monotonic();
    let mut snapshot_stored = false;
    let mut added = sh.add_rx.lock().await;
    let end = loop {
        diag::inc(&diag::STATS.run_loops);
        if sh.abort.load(Ordering::SeqCst) || sh.writer.failed() {
            break End::Failed;
        }
        let requested = ctl.stop.load(Ordering::SeqCst);
        // CRAWL-130: Eine Pause oder ein Stopp nach dem letzten Abruf ändert das Ende des Crawls nicht.
        // Offene Social-Bilder (TECH-323) sind noch Abrufe.
        if requested != STOP_NONE && !sh.social.open() {
            if let Some(end) = end_before_request(&sh.lock_core()) {
                break end;
            }
        }
        match requested {
            STOP_STOP => break End::Stopped,
            STOP_PAUSE => break End::Paused,
            _ => {}
        }
        sh.lock_core().wake_deferred(clock.monotonic());
        // freie Plätze mit Arbeit füllen
        let target = ctl
            .threads
            .load(Ordering::SeqCst)
            .min(ctl.memory_threads.load(Ordering::SeqCst)) as usize;
        // CRAWL-149: Prüfabrufe und entschiedene Fehlschläge vor den regulären Abrufen, sonst fänden sie keinen Platz.
        start_host_step(&sh, &file, target, &mut set, &mut maint);
        loop {
            let popped = {
                let mut core = sh.core.lock().unwrap_or_else(|p| p.into_inner());
                if core.active >= target {
                    None
                } else {
                    match core.try_pop() {
                        Pop::Item(item) => Some(item),
                        Pop::Empty | Pop::LimitBlocked | Pop::NeedRefill => None,
                    }
                }
            };
            match popped {
                Some(item) => {
                    diag::inc(&diag::STATS.run_pops);
                    set.spawn(worker::process(Arc::clone(&sh), item));
                }
                None => break,
            }
        }
        // Erst jetzt sind die URLs pausierter Hosts zurückgestellt und offene Fehlschläge entscheidbar.
        let hosts_due = start_host_step(&sh, &file, target, &mut set, &mut maint);
        if !crate::heap(|| crate::host_pause::report(&sh, &writer)).await {
            sh.abort.store(true, Ordering::SeqCst);
            continue;
        }
        // Ende? Außerdem: ist Auslagern oder Nachladen der Warteschlange fällig?
        {
            let mut core = sh.core.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(plan) = core.next_queue_job() {
                maint.spawn(crate::queue_maint::run(
                    Arc::clone(&sh),
                    plan,
                    Arc::clone(&queue_failures),
                ));
            }
            if let Some(end) = natural_end(&core) {
                match sh.social.next() {
                    Next::Done => break end,
                    Next::Start => {
                        let (sh, file) = (Arc::clone(&sh), file.clone());
                        set.spawn(crate::heap(move || crate::social::run(sh, file)));
                    }
                    Next::Running => {}
                }
            }
        }
        let due = sh
            .lock_core()
            .next_due()
            .into_iter()
            .chain(hosts_due)
            .min()
            .map(|due| due.saturating_sub(clock.monotonic()));
        tokio::select! {
            _ = tokio::time::sleep(due.unwrap_or(Duration::from_secs(3600))), if due.is_some() => {},
            Some((urls, reply)) = added.recv() => {
                let result = crate::lifecycle::admit_added(&mut sh.lock_core(), &urls, &sh);
                let _ = reply.send(result);
            }
            _ = ctl.notify.notified() => {}
            Some(joined) = set.join_next(), if !set.is_empty() => {
                if let Err(e) = joined {
                    if e.is_panic() {
                        sh.fail(EngineError::Join(format!("Worker abgestürzt: {e}")));
                    }
                }
            }
            _ = progress_tick.tick() => {
                publish(&sh, &progress_tx);
                // CRAWL-146 (Nachtrag 11.12.2026): Beginn und Ende der Drosselung je Host, auch nach Zeitablauf.
                sh.host_pacer.report_throttle_changes(&*sh.clock);
                let now = clock.monotonic();
                if now.saturating_sub(last_snapshot) >= Duration::from_secs(1) {
                    last_snapshot = now;
                    let snapshot = progress_tx.borrow().clone();
                    match crate::memory::tick_live(&crate::memory::MemoryInputs { progress: &snapshot, config: &sh.cfg }, ctl.threads.load(Ordering::SeqCst)) {
                        crate::memory::MemoryAction::None => {},
                        crate::memory::MemoryAction::Throttle(n) => { ctl.memory_threads.store(n.max(1), Ordering::SeqCst); },
                        crate::memory::MemoryAction::Pause(reason) => {
                            *ctl.reason.lock().unwrap_or_else(|p| p.into_inner()) = Some(("memory", reason));
                            ctl.stop.store(STOP_PAUSE, Ordering::SeqCst);
                        }
                    }
                    snapshot_stored = true;
                    if sh.writer.send(snapshot_batch(&snapshot)?).await.is_err() { sh.abort.store(true, Ordering::SeqCst); }
                }
            },
            _ = heartbeat.tick() => {
                let mut b = WriteBatch::default();
                b.meta.push(("heartbeat_at".to_string(), clock.now().to_db()));
                rule_events(&sh, &mut b);
                if sh.writer.send(b).await.is_err() {
                    sh.abort.store(true, Ordering::SeqCst);
                }
            }
            _ = disk_tick.tick() => {
                let check = crate::disk_guard::check(&file);
                if check.level == os_store::files::DiskLevel::Critical {
                    *ctl.reason.lock().unwrap_or_else(|p| p.into_inner()) = Some((
                        crate::disk_guard::PAUSE_REASON,
                        crate::disk_guard::pause_message(check.free_gib),
                    ));
                    ctl.stop.store(STOP_PAUSE, Ordering::SeqCst);
                }
            }
        }
    };
    drop(added);

    // laufende Worker zu Ende bringen
    while let Some(joined) = set.join_next().await {
        if let Err(e) = joined {
            if e.is_panic() {
                sh.fail(EngineError::Join(format!("Worker abgestürzt: {e}")));
            }
        }
    }
    // Auch ein beim Pausieren noch laufender Abruf kann eine Wiederholung zurückstellen.
    sh.lock_core().restore_deferred();
    // PERF-003, CRAWL-130: Alle Abrufe sind fertig; ihre Zahl wird jetzt gemeldet, noch als `Running`. Der Endzustand folgt
    // erst nach dem letzten Schreibaufruf (unten), und der baut bei großen Crawls rund eine Minute lang den Linkindex auf.
    // Ohne diese Meldung blieben die Abrufe seit dem letzten Takt so lange ungemeldet. Die Meldung trägt `finishing`,
    // außer beim Pausieren (CRAWL-130, Nachtrag 28.12.2026).
    if end != End::Paused {
        sh.progress
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin_finishing();
    }
    publish(&sh, &progress_tx);
    // Wer den Crawl aus einem anderen Prozess ansieht, liest den Fortschritt aus der Datei. Ein Schreibfehler zeigt sich
    // unten beim Endzustand. Nur wenn dieser Lauf ihn schon im Takt geschrieben hat: Mit stehender Uhr bleibt die Datei
    // wiederholbar (CRAWL-124), denn der Fortschritt enthält Messwerte.
    let closing = (end != End::Paused && snapshot_stored).then(|| progress_tx.borrow().clone());
    if let Some(progress) = &closing {
        let _ = sh.writer.send(snapshot_batch(progress)?).await;
    }
    let ticker = (end != End::Paused).then(|| ClosingTicker::start(&sh, &progress_tx));
    // CRAWL-146 (Nachtrag 11.12.2026): Mit dem Lauf endet jede Drosselung; ein fortgesetzter Lauf beginnt ungedrosselt.
    sh.host_pacer.report_run_end();

    // Die Hintergrundarbeit hält einen Verweis auf den gemeinsamen Zustand und damit den Writer offen: abwarten.
    while maint.join_next().await.is_some() {}

    // M4-D05 (08 AI-032 Punkt 1, AI-020 Nachtrag 28.11.2026): Die gespeicherten KI-Eingaben aller abgerufenen Seiten
    // stehen in der Datei, bevor der Endzustand geschrieben und gemeldet wird; die KI-Requests laufen danach weiter.
    ai_end.inputs_stored().await;

    // CRAWL-128: Die Start-URL war nicht erreichbar, weiter wurde nichts abgerufen. OUT-182: Das bleibt ein gültiges Ergebnis
    // mit einer Zeile (kein Fehler des Laufs), der Crawl gilt aber als fehlgeschlagen.
    let only_one_page = sh
        .progress
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .crawled()
        == 1;
    let start_unreachable = end == End::QueueEmpty
        && only_one_page
        && !sh.start_url.is_empty()
        && start_url_unreachable(&writer, &file, &sh.start_url).await;

    // Endzustand
    let (state, reason) = match end {
        End::QueueEmpty if start_unreachable => (CrawlState::Failed, None),
        End::QueueEmpty => (CrawlState::Completed, Some(EndReason::QueueEmpty)),
        End::LimitReached => (CrawlState::Completed, Some(EndReason::LimitReached)),
        End::Stopped => (CrawlState::Completed, Some(EndReason::Stopped)),
        End::Paused => (CrawlState::Paused, None),
        End::Failed => (CrawlState::Failed, None),
    };
    let crawled = {
        let mut tracker = sh.progress.lock().unwrap_or_else(|p| p.into_inner());
        if ticker.is_none() {
            tracker.finish(clock.monotonic(), state, reason);
        }
        tracker.crawled()
    };
    // Der Endzustand wird erst veröffentlicht, wenn er samt freigegebenem `owner_pid` dauerhaft in der Datei steht
    // (unten); wer den Zustand aus dem Fortschritt liest, findet die Datei dann schon im selben Stand.
    tracing::info!(%crawl_id, state = state.as_str(), crawled, "Crawl beendet");
    // OUT-240 (K2-61): repeat the summary for independently useful end records.
    tracing::info!(%crawl_id, mode = ?sh.cfg.mode, start_url = %os_fetch::redact::url(&sh.start_url), limits = ?sh.cfg.limits, rendering = ?sh.cfg.rendering.mode, "Crawl-Konfiguration Ende");

    if sh.cfg.advanced.crawl_fragments
        && sh.cfg.rendering.mode == RenderingMode::Text
        && end != End::Failed
    {
        let materialized = match sh.writer.flush().await {
            Ok(()) => crate::heap(|| crate::fragments::materialize(&file, &sh.writer)).await,
            Err(_) => Err(EngineError::Join("Fragment-Basis nicht geschrieben".into())),
        };
        if let Err(e) = materialized {
            // Beobachter des Fortschritts erfahren das Ende auch auf diesem Fehlerweg.
            publish_end(&sh, &progress_tx, ticker, state, reason).await;
            return Err(e);
        }
    }

    // Mit dem Endzustand gilt `finishing` auch in der Datei nicht mehr; ein fortgesetzter Lauf beginnt ohne.
    let mut last = match closing {
        Some(progress) => snapshot_batch(&Progress {
            finishing: false,
            ..progress
        })?,
        None => WriteBatch::default(),
    };
    // CRAWL-153: Das Signal `level` entsteht bei jedem Ende durch die Engine, nicht bei Pause oder Fehler.
    if state == CrawlState::Completed && crate::trap_guard::wants_level(&sh.cfg) {
        let written = sh.writer.flush().await.is_ok();
        let evidence =
            || crate::trap_guard::level_evidence(file.clone(), Arc::clone(&sh.cfg), clock.clone());
        if written {
            last.trap_evidence = crate::heap(evidence).await;
        }
    }
    last.meta
        .push(("state".to_string(), state.as_str().to_string()));
    last.meta.push((
        "end_reason".to_string(),
        reason.map(|r| r.as_str().to_string()).unwrap_or_default(),
    ));
    let at = clock.now().to_db();
    last.meta.push(("heartbeat_at".to_string(), at.clone()));
    let reason_code = (state == CrawlState::Paused)
        .then(|| ctl.reason.lock().unwrap_or_else(|p| p.into_inner()).take())
        .flatten();
    // OUT-286: Eine angeforderte Pause mit wartendem Prozess behält den Besitzer; eine Pause, die die Engine selbst auslöst
    // (Speicherplatz, Arbeitsspeicher), nicht.
    let held =
        state == CrawlState::Paused && reason_code.is_none() && ctl.hold.load(Ordering::SeqCst);
    if !held {
        // Der Prozess besitzt den Crawl nicht mehr (F-14 des M2-Konzepts); der Determinismus-Test bleibt gültig.
        last.meta.push(("owner_pid".to_string(), String::new()));
    }
    if state == CrawlState::Paused {
        last.meta.push(("paused_at".to_string(), at));
        last.meta.push((
            "pause_reason".to_string(),
            reason_code
                .as_ref()
                .map(|(code, _)| (*code).to_string())
                .unwrap_or_default(),
        ));
        if let Some((code, message)) = reason_code {
            last.events.push(CrawlEvent {
                at: clock.now(),
                kind: "warn".to_string(),
                code: code.to_string(),
                message,
            });
        }
    } else {
        last.meta.push(("ended_at".to_string(), at));
    }
    for hit in sh.rules.include_hits() {
        last.counters
            .push((format!("include_hits:{}", hit.line + 1), hit.hits as i64));
    }
    rule_events(&sh, &mut last);
    // CRAWL-126 (OS-Festlegung vom 01.11.2026): Warteschlange und Endzustand sind dauerhaft geschrieben, bevor der
    // Status gemeldet wird; der abschließende Checkpoint wartet danach nur kurz auf Leser.
    let mut write_ok = writer.durable().await.is_ok();
    write_ok = write_ok && sh.writer.send(last).await.is_ok();
    write_ok = write_ok && writer.flush().await.is_ok();
    // AGENT-020, CRAWL-126: Zustand, Endgrund und die Freigabe der Besitzer-Metadaten (`owner_pid`) sind jetzt
    // dauerhaft; erst danach meldet der Fortschritt den Endzustand (auch bei einem Schreibfehler, damit Beobachter
    // nicht auf „Running“ stehen bleiben).
    publish_end(&sh, &progress_tx, ticker, state, reason).await;
    write_ok = write_ok && writer.checkpoint().await.is_ok();

    let shared_error = sh.error.lock().unwrap_or_else(|p| p.into_inner()).take();
    // Reap the crawl's Chromium tree before wait() completes or a follow-up
    // crawl samples memory; async Drop cleanup can outlive the crawl runtime.
    crate::heap(|| sh.render_session.close()).await;
    drop(sh); // gibt den letzten Absender frei, damit der Writer-Thread enden kann
    let finished = writer.finish();

    if let Some(e) = shared_error {
        return Err(e);
    }
    if let Err(e) = finished {
        return Err(EngineError::Store(e));
    }
    if !write_ok || end == End::Failed {
        return Err(EngineError::Join(
            "Crawl wegen eines Fehlers beim Schreiben abgebrochen".to_string(),
        ));
    }

    let mut summary = CrawlSummary {
        crawl_id,
        file,
        state,
        end_reason: reason,
        crawled,
        lighthouse_headers_withheld: false,
    };
    if state == CrawlState::Completed {
        if let Some(api_run) = api_run {
            let path = summary.file.clone();
            let runtime = tokio::runtime::Handle::current();
            let collected = tokio::task::spawn_blocking(move || {
                let file = CrawlFile::open(&path, os_store::OpenMode::ReadWrite)?;
                runtime
                    .block_on(api_run.collect(&file))
                    .map_err(|e| EngineError::Invalid(e.public_message()))
            })
            .await
            .map_err(|e| EngineError::Join(e.to_string()))??;
            summary.lighthouse_headers_withheld = collected.lighthouse_headers_withheld;
        }
    }
    // M4-D05 (08 AI-020 [M4], Nachträge K4-13 und 28.11.2026): Der Endzustand steht in der Datei und ist gemeldet;
    // `ended()` liefert ihn jetzt, ohne auf die KI-Warteschlange zu warten. Pause/Stopp → kein neuer KI-Request,
    // laufende werden übernommen; Ende ohne Stoppen → KI-Warteschlange bis leer (Pause bzw. Stopp in dieser Phase wie
    // oben), erst danach `on_finished` und `wait()`.
    if ai_end.active() {
        let _ = ended.send(Some(summary.clone()));
    }
    crate::heap(|| ai_end.finish(state, reason, &ctl)).await;
    // CRAWL-141: Hook nach regulärem Ende, Limit oder Stopp – nach dem Checkpoint, vor der Auflösung von
    // `wait()`; nie bei Pause oder Fehler. Die nicht erreichbare Start-URL endet regulär (OUT-182) und liefert Exporte.
    if state == CrawlState::Completed || start_unreachable {
        if let Some(hook) = hook {
            let s = summary.clone();
            tokio::task::spawn_blocking(move || hook(&s))
                .await
                .map_err(|e| EngineError::Join(e.to_string()))?;
        }
    }
    Ok(summary)
}

/// Netzfehler ohne Antwort des Hosts (CRAWL-128): DNS, Verbindung verweigert, Timeout, Verbindungsfehler oder TLS. `malformed` hat
/// geantwortet; Sperre per robots.txt, zu viele Weiterleitungen und der Zielschutz sind keine Nichterreichbarkeit.
fn is_network_failure(reason: Option<&str>) -> bool {
    use os_model::NoResponseReason as R;
    matches!(
        reason.and_then(|r| r.parse::<R>().ok()),
        Some(
            R::DnsLookupFailed
                | R::ConnectionRefused
                | R::ConnectionTimeout
                | R::ResponseTimeout
                | R::ConnectionError
                | R::TlsError
        )
    )
}

/// Ursache einer nicht erreichbaren Start-URL (CRAWL-128, UI-019): die Fehlerklasse der Zeile, an der der Abruf am Netz scheiterte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartFailure {
    /// Fehlerklasse (`dns_lookup_failed`, `connection_refused`, `connection_timeout`, `response_timeout`, `connection_error`,
    /// `tls_error`).
    pub reason: os_model::NoResponseReason,
    /// Die gescheiterte URL: die Start-URL selbst oder ihre robots.txt.
    pub url: String,
    /// Ob die robots.txt-Hilfszeile scheiterte (die Start-URL wurde dann nach der Regel „robots.txt nicht erreichbar“ gesperrt).
    pub robots: bool,
}

impl StartFailure {
    /// Fehlerklasse in Worten (Deutsch, wie der übrige Text der Abschlussmail und der Kommandozeile).
    pub fn class_label(&self) -> &'static str {
        use os_model::NoResponseReason as R;
        match self.reason {
            R::DnsLookupFailed => "DNS-Auflösung fehlgeschlagen",
            R::ConnectionRefused => "Verbindung abgelehnt",
            R::ConnectionTimeout => "Zeitüberschreitung beim Verbindungsaufbau",
            R::ResponseTimeout => "Zeitüberschreitung bei der Antwort",
            R::TlsError => "TLS-Fehler",
            _ => "Verbindungsfehler",
        }
    }

    /// Fehlermeldung zur nicht erreichbaren Start-URL für Mail, Kommandozeile und Planer-Historie (OUT-281, OS-Festlegung
    /// 09.11.2026): Fehlerklasse in Worten und als Schlüssel, betroffene Adresse und Ursache (Start-URL selbst bzw. ihre robots.txt).
    /// Adressen ohne Zugangsdaten.
    pub fn describe(&self, start_url: &str) -> String {
        let start = os_fetch::redact::url(start_url);
        let class = format!("{} ({})", self.class_label(), self.reason.as_str());
        if self.robots {
            format!(
                "Start-URL {start} nicht erreichbar: {class} bei {}; die robots.txt war nicht abrufbar, deshalb wurde die \
                 Start-URL nicht gecrawlt",
                os_fetch::redact::url(&self.url)
            )
        } else {
            format!(
                "Start-URL {start} nicht erreichbar: {class} bei {}",
                os_fetch::redact::url(&self.url)
            )
        }
    }
}

/// Sperre der Start-URL nach der Regel „robots.txt nicht erreichbar“, obwohl die robots.txt antwortete (5xx, 429): kein
/// Fehlschlag (CRAWL-128). robots.txt-URL und ihr HTTP-Status bzw. Grund ohne Antwort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRobotsUnavailable {
    /// Die robots.txt der Start-URL.
    pub robots_url: String,
    /// HTTP-Status der robots.txt (z. B. 503), wenn sie geantwortet hat.
    pub status_code: Option<u16>,
    /// Grund ohne Antwort (`no_response_reason` der robots.txt-Zeile), sonst `None`.
    pub reason: Option<String>,
}

/// Liest aus der Crawl-Datei, ob die Start-URL nach der Regel „robots.txt nicht erreichbar“ gesperrt wurde, und den Zustand der
/// robots.txt dazu. Ob das ein Fehlschlag ist, entscheidet [`start_failure`] (nur Netzfehler).
pub fn start_robots_unavailable(
    crawl: &CrawlFile,
    start_url: &str,
) -> Option<StartRobotsUnavailable> {
    let robots_url: Option<String> = crawl
        .conn()
        .query_row(
            "SELECT robots_txt_url FROM urls \
             WHERE url = ?1 AND state = 'done' AND status_code = 0 AND no_response_reason = ?2",
            [
                start_url,
                os_model::NoResponseReason::BlockedByRobotsUnreachable.as_str(),
            ],
            |r| r.get(0),
        )
        .ok()?;
    let robots_url = robots_url?;
    let (status_code, reason): (Option<i64>, Option<String>) = crawl
        .conn()
        .query_row(
            "SELECT status_code, no_response_reason FROM urls WHERE url = ?1 AND discovered_via = 'robots_txt'",
            [&robots_url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((None, None));
    Some(StartRobotsUnavailable {
        robots_url,
        status_code: status_code
            .filter(|c| *c > 0)
            .and_then(|c| u16::try_from(c).ok()),
        reason,
    })
}

/// Liest aus der Crawl-Datei, ob und warum die Start-URL nicht erreichbar war: Grund der Start-URL-Zeile, bzw. – sperrt die Regel
/// „robots.txt nicht erreichbar“ die Start-URL – Grund der robots.txt-Hilfszeile. Antwortete der Host dort mit 5xx oder 429, ist er
/// erreichbar (`None`). Prüft nicht, ob die Start-URL die einzige abgerufene Seite ist; das entscheidet der Lauf (CRAWL-128).
pub fn start_failure(crawl: &CrawlFile, start_url: &str) -> Option<StartFailure> {
    let (reason, robots_url): (Option<String>, Option<String>) = crawl
        .conn()
        .query_row(
            "SELECT no_response_reason, robots_txt_url FROM urls \
             WHERE url = ?1 AND state = 'done' AND status_code = 0",
            [start_url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()?;
    if reason.as_deref() != Some(os_model::NoResponseReason::BlockedByRobotsUnreachable.as_str()) {
        return network_failure(reason.as_deref()).map(|reason| StartFailure {
            reason,
            url: start_url.to_owned(),
            robots: false,
        });
    }
    let robots_url = robots_url?;
    let robots_reason: Option<String> = crawl
        .conn()
        .query_row(
            "SELECT no_response_reason FROM urls WHERE url = ?1 AND discovered_via = 'robots_txt'",
            [&robots_url],
            |r| r.get(0),
        )
        .ok()?;
    network_failure(robots_reason.as_deref()).map(|reason| StartFailure {
        reason,
        url: robots_url,
        robots: true,
    })
}

/// Sperre der Start-URL per robots.txt `Disallow` (UI-019): robots.txt-URL und treffende Zeile aus der Start-URL-Zeile. Das ist
/// kein Fehlschlag (CRAWL-128, der Lauf endet als „Abgeschlossen“); die Sperre wegen nicht erreichbarer robots.txt
/// (`blocked_by_robots_unreachable`) meldet [`start_failure`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRobotsBlock {
    /// Die robots.txt, deren Regel die Start-URL sperrt.
    pub robots_url: String,
    /// Zeilennummer der sperrenden Regel (1-basiert).
    pub line_number: Option<u32>,
    /// Regeltext der sperrenden Zeile ohne Präfix (z. B. `Disallow: /`); die Formulierung übernimmt die Oberfläche (i18n).
    pub rule: Option<String>,
}

/// Liest aus der Crawl-Datei, ob die Start-URL per robots.txt gesperrt wurde (Grund `blocked_by_robots` der Start-URL-Zeile).
pub fn start_robots_block(crawl: &CrawlFile, start_url: &str) -> Option<StartRobotsBlock> {
    let (robots_url, matched_line): (Option<String>, Option<String>) = crawl
        .conn()
        .query_row(
            "SELECT robots_txt_url, robots_matched_line FROM urls \
             WHERE url = ?1 AND state = 'done' AND status_code = 0 AND no_response_reason = ?2",
            [
                start_url,
                os_model::NoResponseReason::BlockedByRobots.as_str(),
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()?;
    let (line_number, rule) = match matched_line.as_deref() {
        Some(text) => match os_fetch::robots::RobotsMatch::split_matched_line(text) {
            Some((number, rule)) => (Some(number), Some(rule.to_owned())),
            None => (None, Some(text.to_owned())),
        },
        None => (None, None),
    };
    Some(StartRobotsBlock {
        robots_url: robots_url?,
        line_number,
        rule,
    })
}

fn network_failure(reason: Option<&str>) -> Option<os_model::NoResponseReason> {
    is_network_failure(reason)
        .then(|| reason.and_then(|r| r.parse().ok()))
        .flatten()
}

/// Führt die fälligen Schritte der Host-Pause aus (CRAWL-149) und liefert die Zeit des nächsten. Eigene Funktion, damit ihre
/// Zwischenwerte nicht in der Zukunft der Steuerschleife liegen.
fn start_host_step<F: Fetch>(
    sh: &Arc<Shared<F>>,
    file: &Path,
    target: usize,
    set: &mut JoinSet<()>,
    maint: &mut JoinSet<()>,
) -> Option<Duration> {
    let step = crate::host_pause::step(sh, target);
    for item in step.start {
        set.spawn(worker::process(Arc::clone(sh), item));
    }
    for lookup in step.lookups {
        let (sh, file) = (Arc::clone(sh), file.to_path_buf());
        maint.spawn(crate::host_pause::look_up(sh, file, lookup));
    }
    step.due
}

/// Ob die einzige abgerufene Seite die Start-URL ohne Antwort ist, weil sie oder ihre robots.txt am Netz scheiterte ([`start_failure`]).
async fn start_url_unreachable(writer: &WriterThread, file: &Path, start_url: &str) -> bool {
    if writer.flush().await.is_err() {
        return false;
    }
    let (file, start_url) = (file.to_path_buf(), start_url.to_owned());
    tokio::task::spawn_blocking(move || {
        let crawl = CrawlFile::open(&file, os_store::OpenMode::ReadOnly).ok()?;
        start_failure(&crawl, &start_url)
    })
    .await
    .ok()
    .flatten()
    .is_some()
}

// K2-61: API work runs off the asynchronous worker threads; SQLite connections stay on that thread.
async fn initialize_apis<F: Fetch>(
    path: &Path,
    ctx: Box<os_integrations::ApiCtx>,
    clock: Arc<dyn Clock>,
    writer: &WriterThread,
    sh: &Arc<Shared<F>>,
) -> Result<Option<Box<os_integrations::crawl_glue::ApiRun>>, EngineError> {
    if os_integrations::crawl_glue::enabled(&ctx.cfg).is_empty() {
        return Ok(None);
    }
    writer
        .flush()
        .await
        .map_err(|_| EngineError::Join("API writer flush failed".into()))?;
    let path = path.to_path_buf();
    let runtime = tokio::runtime::Handle::current();
    let (run, candidates) = tokio::task::spawn_blocking(move || {
        let mut run = Box::new(os_integrations::crawl_glue::ApiRun::new(
            *ctx,
            clock,
            path.with_extension("api-quotas.json"),
        ));
        for warning in run
            .validate(false)
            .map_err(|e| EngineError::Invalid(e.to_string()))?
        {
            tracing::warn!("{warning}");
        }
        let file = CrawlFile::open(&path, os_store::OpenMode::ReadWrite)?;
        let candidates = match runtime.block_on(run.discover(&file)) {
            Ok(urls) => urls,
            Err(error) => {
                tracing::warn!(message = %error.public_message(), "API discovery failed");
                Vec::new()
            }
        };
        Ok::<_, EngineError>((run, candidates))
    })
    .await
    .map_err(|e| EngineError::Join(e.to_string()))??;
    let mut batch = WriteBatch::default();
    {
        let mut core = sh.lock_core();
        for address in candidates {
            let Ok(url) = Url::parse(&address) else {
                continue;
            };
            let norm = os_url::normalize(&url);
            core.discover(
                &Cand {
                    norm: &norm,
                    internal: true,
                    kind: DiscoveryKind::Link,
                    via: FoundVia::Api,
                    resource: None,
                    store: true,
                    crawl: true,
                    reason: None,
                    resource_like: false,
                    apply_rules: true,
                    purpose: Purpose::Page,
                    source: None,
                },
                Some(0),
                0,
                0,
                &sh.rules,
                &mut batch,
            );
        }
    }
    sh.writer
        .send(batch)
        .await
        .map_err(|_| EngineError::Join("API frontier write failed".into()))?;
    Ok(Some(run))
}

#[cfg(test)]
mod unreachable_tests {
    // spec: CRAWL-128
    #[test]
    fn only_network_failures_count_as_unreachable() {
        for reason in [
            "dns_lookup_failed",
            "connection_refused",
            "connection_timeout",
            "response_timeout",
            "connection_error",
            "tls_error",
        ] {
            assert!(super::is_network_failure(Some(reason)), "{reason}");
        }
        for reason in [
            "malformed",
            "blocked_by_robots",
            "blocked_by_robots_unreachable",
            "too_many_redirects",
            "blocked_private_target",
            "unbekannt",
        ] {
            assert!(!super::is_network_failure(Some(reason)), "{reason}");
        }
        assert!(!super::is_network_failure(None));
    }
}

#[cfg(test)]
mod future_size_tests {
    use super::*;
    use std::{future::Future, mem::size_of};

    fn future_size<A, F: Future>(_: impl FnOnce(A) -> F) -> usize {
        size_of::<F>()
    }

    // spec: AGENT-020 [M2]
    // spec: CRAWL-001
    #[test]
    fn crawl_runner_future_has_bounded_size() {
        let bytes = future_size(run::<os_fetch::HttpFetcher>);
        eprintln!("Crawl runner future: {bytes} bytes");
        // Sitemap ingest, API setup and fragment materialisation stay behind heap pointers
        // (20.7 KiB inline before, x86_64 debug); the runner itself is spawned boxed.
        assert!(
            bytes <= 16 * 1024,
            "Crawl runner future: {bytes} bytes exceeds 16 KiB"
        );
    }
}

#[cfg(test)]
mod late_request_tests {
    use super::*;

    // spec: CRAWL-130
    #[test]
    fn a_late_request_keeps_the_end_and_an_earlier_one_does_not() {
        // Noch kein Abruf fertig (z. B. Pause während der Sitemap-Aufnahme): Der Wunsch gilt.
        let mut core = Core::new(5, None);
        assert_eq!(end_before_request(&core), None);

        // Der letzte Abruf endete vor dem Wunsch: Das Ende steht fest.
        core.finished_undisturbed = true;
        assert_eq!(end_before_request(&core), Some(End::QueueEmpty));

        // Es läuft noch ein Abruf, oder er lief beim Wunsch noch: Der Wunsch gilt.
        core.start_worker(true);
        assert_eq!(end_before_request(&core), None);
        core.finish_worker(true);
        core.finished_undisturbed = false;
        assert_eq!(end_before_request(&core), None);
    }
}
