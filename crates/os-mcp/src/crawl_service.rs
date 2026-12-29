//! Headless crawl handles; the existing engine owns lifecycle, persistence and heartbeat.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use os_analyze::analysis::{run_after_crawl, CancelToken};
use os_engine::control::{Accepted, Listener};
use os_engine::{CrawlHandle, CrawlRequest, CrawlSource, EngineDeps};
use os_fetch::FetchConfig;
use os_model::{CrawlConfig, CrawlId, IdSource, RandomIds};
use os_store::control::Request;
use os_store::{registry, StorageProfile};
use serde_json::{json, Value};

use crate::target::ProtectedFetcher;
use crate::{ToolContext, ToolError};

#[derive(Default)]
pub(crate) struct CrawlService {
    handles: Mutex<HashMap<String, CrawlHandle>>,
    finished: Mutex<HashSet<String>>,
    /// Angeforderte, noch nicht abgeschlossene Pause bzw. Stopp je Crawl (`busy`, AGENT-020).
    settling: Mutex<HashMap<String, &'static str>>,
    /// Crawls, an denen dieser Prozess gerade arbeitet: KI-Werkzeug bzw. Fortsetzen (`busy`, AGENT-020, AGENT-030).
    work: Mutex<HashMap<String, &'static str>>,
    /// Annahme von Anforderungen anderer Prozesse je Crawl (OUT-286).
    listeners: Mutex<HashMap<String, Listener>>,
}

/// Belegt einen Crawl in [`CrawlService::work`], bis der Wert fällt.
pub(crate) struct Reservation<'a>(&'a CrawlService, String);

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        let mut work = self.0.work.lock().unwrap_or_else(|p| p.into_inner());
        work.remove(&self.1);
    }
}

/// Was ein Steuerbefehl über einen Crawl dieses Prozesses wissen muss.
enum Live {
    /// Kein Engine-Handle dieses Prozesses (oder ein ganz beendeter Lauf).
    None,
    /// Die Engine arbeitet; `Some` = Pause/Stopp schon angefordert.
    Running(Option<&'static str>),
    /// Endzustand gemeldet und dauerhaft, der Lauf schließt die Datei aber noch ab (Checkpoint, Writer, Hook).
    Closing(os_model::CrawlState),
}

fn busy_text(id: &str, what: &str) -> ToolError {
    ToolError::Busy(format!(
        "Crawl {id} is {what}; retry when crawl_status no longer reports Running"
    ))
}

fn work_text(id: &str, what: &str) -> ToolError {
    ToolError::Busy(format!(
        "Crawl {id} is {what}; retry when that has finished"
    ))
}
impl std::fmt::Debug for CrawlService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CrawlService")
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidArguments(e.to_string())
}

impl CrawlService {
    /// Rendering of MCP crawls runs in the engine's session behind the fetcher's guard (AGENT-020, OUT-275);
    /// before the crawl only the availability of Chromium is checked.
    fn check_browser(cfg: &CrawlConfig) -> Result<(), ToolError> {
        crate::render_guard::check_browser(cfg).map_err(invalid)
    }

    fn deps(&self, ctx: &ToolContext, id: Option<CrawlId>) -> EngineDeps {
        struct Fixed(CrawlId);
        impl IdSource for Fixed {
            fn new_crawl_id(&self, _: os_model::Timestamp) -> CrawlId {
                self.0
            }
        }
        EngineDeps {
            clock: ctx.clock.clone(),
            ids: id.map_or_else(
                || Arc::new(RandomIds) as Arc<dyn IdSource>,
                |id| Arc::new(Fixed(id)),
            ),
            profile: StorageProfile::Balanced,
            secrets: os_fetch::secrets::secret_store_from_env(),
            sink_factory: None,
            owner_kind: "mcp-stdio",
            renderer: None,
            // M4-D05 (08 AI-020 [M4], AI-039): KI-Warteschlange (automatische Ausführung, Pause/Fortsetzen über die
            // Engine); ohne Schalter „KI (Vorschau)“ keine.
            ai_queue: os_ai::run::standalone_queue(
                &os_store::paths::app_paths().settings,
                "mcp-stdio",
                ctx.clock.clone(),
            ),
            on_finished: Some(Arc::new(|summary| {
                if summary.lighthouse_headers_withheld {
                    tracing::info!("{}", os_integrations::psi::local::HEADERS_WITHHELD);
                }
                if let Err(e) = run_after_crawl(&summary.file, &CancelToken::new()) {
                    tracing::error!(error=%e,"crawl analysis failed");
                }
            })),
        }
    }

    pub fn start(
        &self,
        ctx: &ToolContext,
        source: CrawlSource,
        cfg: CrawlConfig,
    ) -> Result<Value, ToolError> {
        let id = RandomIds.new_crawl_id(ctx.clock.now());
        std::fs::create_dir_all(&ctx.crawl_dir).map_err(invalid)?;
        let deps = self.deps(ctx, Some(id));
        Self::check_browser(&cfg)?;
        let fetch_cfg = FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone())
            .map_err(invalid)?;
        let fetcher = ProtectedFetcher::new(
            fetch_cfg,
            ctx.target_policy.clone(),
            ctx.target_policy.allows_private_targets(),
        )
        .map_err(invalid)?;
        let req = CrawlRequest {
            config: cfg,
            source,
            file: registry::path_for(&ctx.crawl_dir, &id),
            project: String::new(),
            name: format!("MCP {id}"),
        };
        let handle = tokio::runtime::Handle::current()
            .block_on(os_engine::start_crawl(Arc::new(fetcher), req, deps))
            .map_err(invalid)?;
        let mut handles = self.handles.lock().map_err(invalid)?;
        let mut finished = self.finished.lock().map_err(invalid)?;
        handles.retain(|id, h| {
            let running = h.progress().state == os_model::CrawlState::Running;
            if !running {
                finished.insert(id.clone());
            }
            running
        });
        handles.insert(id.to_string(), handle);
        drop(handles);
        drop(finished);
        self.listen(ctx, id, &registry::path_for(&ctx.crawl_dir, &id));
        Ok(json!({"crawl_id":id.to_string(),"state":"Running"}))
    }

    /// Nimmt ab jetzt „Pausieren“ und „Fortsetzen“ anderer Prozesse für diesen Crawl an (OUT-286). Ohne diese Annahme
    /// bleibt der Crawl dort nur lesbar.
    fn listen(&self, ctx: &ToolContext, id: CrawlId, path: &std::path::Path) {
        let service: Weak<CrawlService> = Arc::downgrade(&ctx.crawls);
        // Ohne eigenen Verweis auf den Dienst: Er hält diese Annahme.
        let ctx = ToolContext {
            crawls: Arc::default(),
            ..ctx.clone()
        };
        let clock = ctx.clock.clone();
        let runtime = tokio::runtime::Handle::current();
        let on_request = move |accepted: Accepted| {
            let (service, ctx, runtime) = (service.clone(), ctx.clone(), runtime.clone());
            match accepted.request {
                Request::Pause => {
                    if let Some(service) = service.upgrade() {
                        service.hold(&id.to_string());
                    }
                }
                // Eigener Thread: Bis die Engine läuft, hält die Annahme den Heartbeat.
                Request::Resume => drop(std::thread::spawn(move || {
                    let id = id.to_string();
                    if service.upgrade().is_some_and(|s| s.resume_live(&id)) {
                        return;
                    }
                    let _runtime = runtime.enter();
                    continue_held(&service, &ctx, &id);
                })),
            }
        };
        match Listener::start(path, id, clock, on_request) {
            Ok(listener) => {
                let mut listeners = self.listeners.lock().unwrap_or_else(|p| p.into_inner());
                listeners.retain(|_, l| !l.is_finished());
                listeners.insert(id.to_string(), listener);
            }
            Err(e) => tracing::warn!("crawl {id} cannot be paused by other processes: {e}"),
        }
    }

    /// „Fortsetzen“ für einen Lauf, dessen Engine noch arbeitet; `false`, wenn er angehalten ist oder gerade anhält.
    fn resume_live(&self, id: &str) -> bool {
        let handles = self.handles.lock().unwrap_or_else(|p| p.into_inner());
        handles.get(id).is_some_and(|h| {
            h.progress().state == os_model::CrawlState::Running && h.resume_request()
        })
    }

    /// Hält den Crawl an und bleibt sein Besitzer; ein schon anhaltender oder beendeter Lauf bleibt, wie er ist.
    fn hold(&self, id: &str) {
        let handles = self.handles.lock().unwrap_or_else(|p| p.into_inner());
        let mut settling = self.settling.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(handle) = handles
            .get(id)
            .filter(|h| h.progress().state == os_model::CrawlState::Running)
        {
            if !settling.contains_key(id) {
                handle.pause_and_wait();
                settling.insert(id.to_owned(), "pausing");
            }
        }
    }

    pub fn status(&self, id: &str) -> Option<Value> {
        let handles = self.handles.lock().ok()?;
        handles
            .get(id)
            .map(|h| json!({"crawl_id":id,"progress":h.progress()}))
    }

    /// Zustand des Laufs, solange ihn dieser Prozess führt. Ist der Lauf beendet, gilt die Datei: Ein anderer Prozess kann den
    /// Crawl inzwischen fortgesetzt und beendet haben.
    pub fn state(&self, id: &str) -> Option<os_model::CrawlState> {
        let handles = self.handles.lock().ok()?;
        handles
            .get(id)
            .filter(|h| !h.is_finished())
            .map(|h| h.progress().state)
    }

    /// Zustand des Engine-Handles dieses Prozesses; räumt erledigte Anforderungen auf.
    fn live(&self, id: &str) -> Result<Live, ToolError> {
        let handles = self.handles.lock().map_err(invalid)?;
        let mut settling = self.settling.lock().map_err(invalid)?;
        let Some(handle) = handles.get(id) else {
            settling.remove(id);
            return Ok(Live::None);
        };
        if handle.progress().state == os_model::CrawlState::Running {
            return Ok(Live::Running(settling.get(id).copied()));
        }
        settling.remove(id);
        Ok(if handle.is_finished() {
            Live::None
        } else {
            Live::Closing(handle.progress().state)
        })
    }

    /// Arbeitet dieser Prozess gerade selbst an dem Crawl (KI-Werkzeug, Fortsetzen)?
    fn unreserved(&self, id: &str) -> Result<(), ToolError> {
        let work = self.work.lock().unwrap_or_else(|p| p.into_inner());
        work.get(id).map_or(Ok(()), |what| Err(work_text(id, what)))
    }

    fn reserve(&self, id: &str, what: &'static str) -> Result<Reservation<'_>, ToolError> {
        let mut work = self.work.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(current) = work.get(id) {
            return Err(work_text(id, current));
        }
        work.insert(id.to_owned(), what);
        Ok(Reservation(self, id.to_owned()))
    }

    /// Kein laufender, anhaltender oder noch speichernder Crawl dieses Prozesses, kein anderes KI-Werkzeug (AGENT-030).
    pub(crate) fn ai_check(&self, id: &str) -> Result<(), ToolError> {
        self.unreserved(id)?;
        self.engine_idle(id)
    }

    /// Wie [`Self::ai_check`] und belegt den Crawl für die Dauer des Laufs.
    pub(crate) fn ai_begin(&self, id: &str) -> Result<Reservation<'_>, ToolError> {
        let held = self.reserve(id, "used by an AI task")?;
        self.engine_idle(id)?;
        Ok(held)
    }

    fn engine_idle(&self, id: &str) -> Result<(), ToolError> {
        match self.live(id)? {
            Live::None => Ok(()),
            Live::Running(pending) => Err(busy_text(id, pending.unwrap_or("running"))),
            Live::Closing(_) => Err(busy_text(id, "still saving its final state")),
        }
    }

    /// Sendet Pause bzw. Stopp an die laufende Engine; eine zweite Anforderung während des Anhaltens ist `busy`.
    fn signal(&self, id: &str, what: &'static str) -> Result<bool, ToolError> {
        let handles = self.handles.lock().map_err(invalid)?;
        let mut settling = self.settling.lock().map_err(invalid)?;
        let Some(handle) = handles
            .get(id)
            .filter(|h| h.progress().state == os_model::CrawlState::Running)
        else {
            return Ok(false);
        };
        if let Some(pending) = settling.get(id) {
            return Err(busy_text(id, pending));
        }
        if what == "stopping" {
            handle.stop();
        } else {
            handle.pause();
        }
        settling.insert(id.to_owned(), what);
        Ok(true)
    }

    /// Fehler für einen Crawl ohne laufende Engine dieses Prozesses, nach dem Zustand seiner Datei.
    fn not_live(ctx: &ToolContext, id: &str, verb: &str) -> Result<ToolError, ToolError> {
        let crawl = super::tools::common::open_crawl(ctx, &json!({"crawl_id":id}))?;
        let state = crawl
            .file
            .effective_state(ctx.clock.as_ref())
            .map_err(invalid)?;
        // 08 AI-020 [M4] (Wirkung b): ein anderer Prozess führt den Crawl als aktiver Besitzer (z. B. KI-Lauf auf einem
        // pausierten oder abgeschlossenen Crawl) – derselbe Fehler wie bei einem dort laufenden Crawl, ohne `busy`.
        let foreign = state == os_model::CrawlState::Running
            || crawl
                .file
                .occupancy(ctx.clock.as_ref())
                .map_err(invalid)?
                .foreign_active_owner(std::process::id());
        Ok(match state {
            _ if foreign => {
                let kind = crawl
                    .file
                    .get_meta("owner_kind")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let pid = crawl
                    .file
                    .get_meta("owner_pid")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                ToolError::InvalidArguments(format!(
                    "Crawl {id} runs in another process ({kind}, PID {pid}); it can only be controlled there"
                ))
            }
            os_model::CrawlState::Paused => {
                ToolError::InvalidArguments(format!("Crawl {id} is already paused; cannot {verb}"))
            }
            other => ToolError::InvalidArguments(format!(
                "Crawl {id} already finished ({})",
                other.as_str()
            )),
        })
    }

    /// `pause_crawl` (AGENT-020, CRAWL-126): hält einen Crawl dieses Prozesses fortsetzbar an.
    pub fn pause(&self, ctx: &ToolContext, id: &str) -> Result<(), ToolError> {
        match self.live(id)? {
            Live::Running(Some(pending)) => return Err(busy_text(id, pending)),
            Live::Running(None) => {
                if self.signal(id, "pausing")? {
                    return Ok(());
                }
            }
            Live::Closing(_) | Live::None => {}
        }
        Err(Self::not_live(ctx, id, "pause")?)
    }

    /// `stop_crawl` (AGENT-020, UI-003): beendet einen laufenden Crawl dieses Prozesses oder einen pausierten bzw.
    /// unterbrochenen Crawl ohne Engine endgültig (Endgrund `stopped`).
    pub fn stop(&self, ctx: &ToolContext, id: &str) -> Result<Value, ToolError> {
        match self.live(id)? {
            Live::Running(Some(pending)) => return Err(busy_text(id, pending)),
            Live::Running(None) => {
                if self.signal(id, "stopping")? {
                    return Ok(json!({"crawl_id":id,"stopping":true}));
                }
            }
            Live::Closing(os_model::CrawlState::Paused) => {
                return Err(busy_text(id, "still saving its paused state"))
            }
            Live::Closing(_) | Live::None => {}
        }
        // Ein Stopp leert die Besitzerangaben, die der KI-Lauf dieses Prozesses gerade hält.
        self.unreserved(id)?;
        let crawl = super::tools::common::open_crawl(ctx, &json!({"crawl_id":id}))?;
        let state = crawl
            .file
            .effective_state(ctx.clock.as_ref())
            .map_err(invalid)?;
        // 08 AI-020 [M4] (Wirkung b): fremder aktiver Besitzer wie ein fremd laufender Crawl (Fehler ohne `busy`).
        let foreign = crawl
            .file
            .occupancy(ctx.clock.as_ref())
            .map_err(invalid)?
            .foreign_active_owner(std::process::id());
        if foreign
            || !matches!(
                state,
                os_model::CrawlState::Paused | os_model::CrawlState::Incomplete
            )
        {
            return Err(Self::not_live(ctx, id, "stop")?);
        }
        let path = crawl.file.path().to_path_buf();
        drop(crawl);
        // Die Crawl-Analyse startet wie nach einem regulären Ende (UI-003, CRAWL-141), ohne die Antwort aufzuhalten.
        let mut deps = self.deps(ctx, None);
        deps.on_finished = Some(Arc::new(|summary| {
            let file = summary.file.clone();
            std::thread::spawn(move || {
                if let Err(e) = run_after_crawl(&file, &CancelToken::new()) {
                    tracing::error!(error=%e,"crawl analysis failed");
                }
            });
        }));
        os_engine::lifecycle::stop_unowned(&path, &deps).map_err(invalid)?;
        self.handles.lock().map_err(invalid)?.remove(id);
        self.finished.lock().map_err(invalid)?.insert(id.to_owned());
        Ok(json!({"crawl_id":id,"state":"Completed","end_reason":"stopped"}))
    }

    pub fn resume(&self, ctx: &ToolContext, id: &str) -> Result<Value, ToolError> {
        self.resume_as(ctx, id, false)
    }

    /// `held`: Der Crawl wartet in diesem Prozess auf eine Anforderung; seine Annahme läuft weiter.
    fn resume_as(&self, ctx: &ToolContext, id: &str, held: bool) -> Result<Value, ToolError> {
        let live = self.live(id)?;
        match live {
            Live::Running(Some(pending)) => return Err(busy_text(id, pending)),
            Live::Running(None) => {
                return Err(ToolError::InvalidArguments(format!(
                    "Crawl {id} is running; only a paused, interrupted or limit-ended crawl can be resumed"
                )))
            }
            Live::Closing(_) | Live::None => {}
        }
        let crawl = super::tools::common::open_crawl(ctx, &json!({"crawl_id":id}))?;
        // CRAWL-128: „Gestoppt ist endgültig“ – derselbe Hinweis wie in CLI und Engine, vor jedem Abruferaufbau. Der gemeldete
        // Endzustand ist dauerhaft, deshalb gilt das auch, solange der Lauf noch abschließt: Warten hülfe hier nicht.
        if crawl.meta.end_reason == Some(os_model::EndReason::Stopped) {
            return Err(ToolError::InvalidArguments(format!(
                "Crawl {id} cannot be resumed: {} (stopped crawls are final; start a new crawl)",
                os_engine::lifecycle::STOPPED_IS_FINAL
            )));
        }
        if matches!(live, Live::Closing(_)) {
            return Err(busy_text(id, "still saving its final state"));
        }
        let _resuming = self.reserve(id, "being resumed")?;
        let deps = self.deps(ctx, None);
        Self::check_browser(&crawl.cfg)?;
        let fetch_cfg =
            FetchConfig::from_crawl_config(&crawl.cfg, &*deps.secrets, deps.clock.clone())
                .map_err(invalid)?;
        // OUT-275 (Klärung 7): Ein mit `block` begonnener Crawl läuft über MCP geschützt weiter, unabhängig von
        // `allow_private_targets`.
        let policy = if crawl.file.started_protected().map_err(invalid)? {
            ctx.target_policy.protecting_private_targets()
        } else {
            ctx.target_policy.clone()
        };
        let fetcher =
            ProtectedFetcher::new(fetch_cfg, policy.clone(), policy.allows_private_targets())
                .map_err(invalid)?;
        let path = crawl.file.path().to_path_buf();
        let crawl_id = crawl.meta.crawl_id;
        drop(crawl);
        if !held {
            let old = self
                .listeners
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(id);
            drop(old);
        }
        let handle = tokio::runtime::Handle::current()
            .block_on(os_engine::resume_crawl(
                Arc::new(fetcher),
                path.clone(),
                None,
                deps,
            ))
            .map_err(invalid)?;
        self.finished.lock().map_err(invalid)?.remove(id);
        self.handles
            .lock()
            .map_err(invalid)?
            .insert(id.to_owned(), handle);
        if !held {
            self.listen(ctx, crawl_id, &path);
        }
        Ok(json!({"crawl_id":id,"state":"Running"}))
    }
}

/// Setzt einen in diesem Prozess wartenden Crawl fort. Schreibt der angehaltene Lauf noch seinen Endzustand, wartet es
/// darauf; lässt sich der Crawl nicht fortsetzen, gibt der Prozess ihn frei.
fn continue_held(service: &Weak<CrawlService>, ctx: &ToolContext, id: &str) {
    for _ in 0..300 {
        let Some(service) = service.upgrade() else {
            return;
        };
        match service.resume_as(ctx, id, true) {
            Err(ToolError::Busy(_)) => std::thread::sleep(Duration::from_millis(100)),
            Ok(_) => return,
            Err(e) => {
                tracing::error!(error = %e, "held crawl {id} could not be resumed");
                break;
            }
        }
    }
    if let Some(service) = service.upgrade() {
        let mut listeners = service.listeners.lock().unwrap_or_else(|p| p.into_inner());
        let listener = listeners.remove(id);
        drop(listeners);
        drop(listener);
    }
}
