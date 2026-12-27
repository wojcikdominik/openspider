//! KI-Lauf in der App (M4-D05): Command `ai.decisionsRun` (Katalog M4-F02, Besitzer M4-D05, lang laufend), die
//! KI-Warteschlange der App für die Engine (`EngineDeps::ai_queue`) und der Schätzer für `ai.costEstimate` (AI-012). Die
//! Feldmengen der aktiven Fragen für den Dialog „Datenfluss bestätigen“ (AI-018) liefert
//! `ai_consent::profile_question_fields`.
//!
//! Ablauf eines Laufs aus der Oberfläche (`startAiRun`, `features/ai/run`): `requestConsent()` → `requestCostConfirmation()`
//! (zeigt den Kostenvoranschlag nur, wenn die Bestätigung nötig ist) → `ai.decisionsRun` mit `confirmed`. Der Command
//!
//! * läuft nur mit Schalter „KI (Vorschau)“ und auf einer schreibbar geöffneten Crawl-Datei, nicht während der eigene Crawl
//!   läuft (dort gilt die automatische Ausführung, AI-039);
//! * lehnt einen unterbrochenen Crawl mit „Crawl ist unterbrochen – zuerst fortsetzen oder stoppen“ ab
//!   (`err-ai-run-interrupted`, Datei byte-gleich, kein Request) und einen fremd geführten mit `busy`
//!   (`err-ai-run-foreign`, „gestartet von <kind> (PID <n>) – Steuerung nur dort“, AGENT-020);
//! * startet den Lauf als Operation (`op-ai-decisions`) über den Laufrahmen `os_ai::run` mit eigener Laufzeile
//!   (`ai_runs`, bestätigt → `confirmed_at`), dem Besitz des Laufs (`RunOwner`), eigenen Adapter-Instanzen, der
//!   Einwilligung der App (`ai_consent::consent_gate`) und dem gemeinsamen Ledger der Datei. Abbruch der Operation,
//!   Schließen der Crawl-Datei und Beenden der App brechen ihn ab (08 AI-020, Nachtrag K4-13).
use std::sync::Arc;

use futures_util::future::BoxFuture;
use os_ai::catalog::{PriceTable, TaskDefaults};
use os_ai::decisions::exec::Selection;
use os_ai::run::lists::question_needs;
use os_ai::run::{DecisionQueue, DecisionsJob, JobConfirmation, JobError, ProviderSetup, RunEnv};
use os_model::ai::hook::{AiQueue, RunImages};
use os_model::CrawlConfig;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::dto::ai::{AiRunArgs, AiRunModel, AiRunSelection};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, Handler};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::{App, CallCtx};

/// Bezeichnung der Operation eines KI-Laufs (`ai.decisionsRun`).
pub const OP_LABEL: &str = "op-ai-decisions";

/// Meldung (de) bei einem unterbrochenen Crawl.
pub use os_ai::run::{INTERRUPTED_DE, INTERRUPTED_EN};

/// Technische Ursache (`detail`, englisch, OUT-243) bei einem unterbrochenen Crawl.
pub const INTERRUPTED_DETAIL: &str =
    "crawl is interrupted (stored state Running with a stale heartbeat); resume or stop it first";

/// Argumente von `ai.decisionsRun`: `AiRunArgs` (Vertrag aus dem Katalog) plus die erteilte Kostenbestätigung.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DecisionsRunArgs {
    #[serde(flatten)]
    pub run: AiRunArgs,
    /// „Starten“ im Kostenvoranschlag geklickt bzw. keine Bestätigung nötig (AI-012); `confirmed_at` der Laufzeile.
    pub confirmed: bool,
}

/// Handler der Commands dieses Moduls.
pub fn handler(name: &str) -> Option<Handler> {
    match name {
        "ai.decisionsRun" => Some(decisions_run),
        // M4-D02b (additiv, E3): Zustand der KI-Läufe der Crawl-Datei des Fensters.
        "ai.runStatus" => Some(run_status),
        _ => None,
    }
}

pub(crate) fn preview_required(app: &App) -> Result<(), CmdError> {
    if super::ai_preview::switch(app).is_on() {
        Ok(())
    } else {
        Err(CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"))
    }
}

/// Umgebung eines KI-Laufs der App für die Konfiguration `cfg`.
pub fn run_env(app: &App, cfg: &CrawlConfig) -> Result<RunEnv, String> {
    let settings = app.settings_snapshot().ai_app;
    // M4-U03-N1 (freigegeben 01.12.2026): eine Schlüsselverwaltung je App (Sitzungsschlüssel, AI-009) und die Preise mit den
    // Überschreibungen der Oberfläche (AI-010, K4-99).
    let keys_store = super::ai_accounts::key_store(app);
    let providers = ProviderSetup::from_store(&keys_store, &settings);
    let pricing = PriceTable::load(&|k| std::env::var(k).ok()).map_err(|e| e.to_string())?;
    let lists = super::ai_settings::ModelLists::build(
        &pricing,
        &super::ai_settings::live_models(app).current(&providers),
    )
    .with_custom(&settings);
    let keys = os_ai::run::env::PROVIDERS
        .iter()
        .map(|p| p.to_string())
        .chain(settings.custom_endpoints.iter().map(|e| e.provider_id()))
        .map(|p| {
            let has = providers.has_key(&p);
            (p, has)
        })
        .collect();
    let consent = super::ai_consent::consent_gate(app).map_err(|e| e.message_key.clone())?;
    let base = RunEnv::from_settings(
        &settings,
        cfg,
        &keys_store,
        consent,
        app.config().clock.clone(),
        "app",
    )?;
    Ok(RunEnv {
        provider_states: lists.provider_states(&keys),
        providers,
        prices: os_ai::run::env::with_custom_prices(
            super::ai_accounts::price_lookup(app).map_err(|e| e.message_key)?,
            &settings,
        ),
        defaults: TaskDefaults::bundled().map_err(|e| e.to_string())?,
        ..base
    }
    .with_policy())
}

/// KI-Warteschlange der App für `EngineDeps::ai_queue`; `None` mit Schalter „KI (Vorschau)“ aus (Verhalten von 1.0).
pub fn app_queue(app: &App) -> Option<Arc<dyn AiQueue>> {
    ensure_registered(app);
    if !super::ai_preview::switch(app).is_on() {
        return None;
    }
    let owned = app.clone();
    let queue = DecisionQueue::new(Arc::new(move |cfg: &CrawlConfig, _kind: &'static str| {
        run_env(&owned, cfg)
    }));
    Some(Arc::new(queue.with_lists(super::ai_models::loader(app))))
}

#[derive(Default)]
struct Registered(std::sync::OnceLock<()>);

/// Meldet einmal je App den Schätzer der Decision-Fragen (`ai.costEstimate`) an. Die Feldmengen der aktiven Fragen
/// (Dialog „Datenfluss bestätigen“, AI-018) liest `ai_consent::profile_question_fields` selbst, aus derselben Auflösung
/// wie der Lauf (`os_ai::run::items::resolve_active_questions`, Systemfragen eingeschlossen; Befund A4-07).
pub fn ensure_registered(app: &App) {
    let once = app.ext::<Registered>();
    once.0.get_or_init(|| {
        super::ai_cost::register_estimator(app, Arc::new(estimate));
        super::ai_semantic::register_sources(app);
        super::ai_redirects::register_sources(app);
        super::ai_audit::register_sources(app);
        super::ai_prompts::register_sources(app);
        super::ai_ask::register_sources(app);
        super::ai_links::register_sources(app);
        // 08 AI-020, Nachtrag 28.11.2026 (N01 E19): Leser der ausstehenden Segmentbedingungen für den Laufrahmen.
        // Namen der Segmente mit ausstehenden Bedingungen (CRAWL-134, `os_analyze::segments::pending_conditions`,
        // Pfade `segments.<s>.groups.<g>.conditions.<c>`). Der Leser läuft im Laufrahmen auf dessen Datei (Lint 2.3:
        // die Parameter werden hier nicht benannt).
        let gate: os_ai::run::job::SegmentGateFn = Arc::new(|file, cfg| {
            let pending =
                os_analyze::segments::pending_conditions(file, cfg).map_err(|e| e.to_string())?;
            let mut names: Vec<String> = pending
                .iter()
                .filter_map(|p| {
                    let index: usize = p
                        .strip_prefix("segments.")?
                        .split('.')
                        .next()?
                        .parse()
                        .ok()?;
                    cfg.segments.list.get(index).map(|s| s.name.clone())
                })
                .collect();
            names.dedup();
            Ok(names)
        });
        os_ai::run::job::set_segment_gate(Some(gate));
    });
}

/// Fehler der Segmentzuordnung als Command-Fehler.
pub(crate) fn segment_error(e: os_analyze::segments::SegmentError) -> CmdError {
    let code = match e {
        os_analyze::segments::SegmentError::Cancelled => ErrorCode::Cancelled,
        os_analyze::segments::SegmentError::Invalid(_) => ErrorCode::InvalidInput,
        _ => ErrorCode::Store,
    };
    CmdError::new(code, "err-segment").with_detail(e.to_string())
}

/// Seiten der Grundmenge G der Crawl-Datei mit ihren Eingabefeldern (AI-032, Nachtrag „Quelle der Eingabefelder“).
fn pages(
    path: &std::path::Path,
    cfg: &CrawlConfig,
) -> Result<Vec<os_model::ai::hook::PageAiFields>, CmdError> {
    os_engine::ai_input::load_pages(path, cfg).map_err(|e| store_error(&e))
}

/// Bilder eines Laufs mit mindestens einer aktiven Bildfrage (AI-026); ohne Bildfrage wird nichts gelesen.
fn images(job: &DecisionsJob) -> Result<Option<RunImages>, CmdError> {
    let needed = os_ai::run::items::active_questions(&job.config, &job.questions)
        .0
        .iter()
        .any(|q| q.def.subject == os_ai::decisions::format::Subject::Image);
    needed
        .then(|| os_engine::ai_images::run_images(&job.crawl_path, &job.config, &job.pages))
        .transpose()
        .map_err(|e| store_error(&e))
}

/// Zeile „Bilder werden neu geladen“ des letzten Voranschlags je Fenster (AI-012, Nachtrag 22.12.2026): Der Schätzer legt
/// sie ab, `ai.costEstimate` holt sie im selben Aufruf ab.
#[derive(Default)]
struct ImageReloads(
    std::sync::Mutex<
        std::collections::HashMap<crate::WindowId, os_ai::decisions::exec::ImageReload>,
    >,
);

/// Legt die Bildzeile eines Schätzers ab ([`ImageReloads`]).
pub(super) fn put_image_reload(
    app: &App,
    window: &crate::WindowId,
    reload: os_ai::decisions::exec::ImageReload,
) {
    app.ext::<ImageReloads>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(window.clone(), reload);
}

/// Nimmt die Bildzeile des Fensters ([`ImageReloads`]).
pub fn take_image_reload(
    app: &App,
    window: &crate::WindowId,
) -> Option<os_ai::decisions::exec::ImageReload> {
    app.ext::<ImageReloads>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(window)
}

/// Schätzer für `ai.costEstimate`: Voranschlag der aktiven Decision-Fragen über die offenen Einträge der Crawl-Datei des
/// Fensters (AI-012, Abschnitt „KI“); sendet nichts.
fn estimate(
    app: App,
    ctx: CallCtx,
    args: AiRunArgs,
) -> BoxFuture<'static, Result<Vec<super::ai_cost::EstimateEntry>, CmdError>> {
    Box::pin(async move {
        let Some(s) = app.sessions().current(&ctx.window) else {
            return Ok(Vec::new());
        };
        if !super::ai_preview::switch(&app).is_on() || !s.writable {
            return Ok(Vec::new());
        }
        let cfg = config_for_run(&s.config, args.model.as_ref());
        let selection = selection_of(&args);
        let (active, _) = os_ai::run::items::active_questions(&cfg, &args.tasks);
        let tasks = if own_crawl_running(&s) {
            // Während des eigenen Crawls (automatische Ausführung, AI-039) haben Fragen mit Segment-Bereich keine
            // Einträge (08 AI-020, Nachtrag 28.11.2026, N01 E19); der Voranschlag zählt sie nicht und schreibt für sie
            // nichts.
            let plain: Vec<String> = active
                .iter()
                .filter(|q| q.def.scope().segment.is_none())
                // AI-026: Bildfragen laufen nie während des Crawls.
                .filter(|q| q.def.subject == os_ai::decisions::format::Subject::Page)
                .map(|q| q.def.id.clone())
                .collect();
            if plain.is_empty() {
                return Ok(Vec::new());
            }
            plain
        } else if active.is_empty() {
            return Ok(Vec::new());
        } else {
            args.tasks.clone()
        };
        let env = super::ai_models::estimate_env(&app, &cfg, |env| question_needs(env, &active))
            .map_err(|e| internal("ai run env", e))?;
        // Derselbe Auftrag wie `ai.decisionsRun` (Neuzuordnung einer veralteten Segmentzuordnung eingeschlossen).
        let job = plan_new_run(
            &app,
            &s,
            cfg,
            tasks,
            JobConfirmation::Unconfirmed,
            selection,
            os_model::CancelToken::default(),
        )
        .await?;
        let estimate = tokio::task::spawn_blocking(move || {
            let images = images(&job)?;
            os_ai::run::estimate_decisions_with(&env, &job, images.as_ref()).map_err(job_error)
        })
        .await
        .map_err(|e| internal("ai estimate", e.to_string()))??;
        if let Some(reload) = estimate.images.filter(|r| r.images > 0) {
            put_image_reload(&app, &ctx.window, reload);
        }
        Ok(estimate
            .tasks
            .iter()
            .map(|t| (t.estimate.clone(), t.reasoning, Some(t.requests)))
            .collect())
    })
}

/// Fehler des Laufrahmens als Command-Fehler.
pub fn job_error(e: JobError) -> CmdError {
    match e {
        // OUT-243: `detail` ist die technische, englische Ursache; die Meldung zeigt die Oberfläche über den Schlüssel
        // (de/en). `args.en` bleibt für Aufrufer ohne Übersetzung.
        JobError::Interrupted => CmdError::new(ErrorCode::InvalidInput, "err-ai-run-interrupted")
            .with_detail(INTERRUPTED_DETAIL)
            .with_arg("en", INTERRUPTED_EN),
        JobError::Occupied { kind, pid } => CmdError::new(ErrorCode::Busy, "err-ai-run-foreign")
            .with_arg("kind", kind.clone())
            .with_arg("pid", pid.clone())
            .with_detail(format!(
                "crawl is led by another process ({kind}, PID {pid}) with a current heartbeat"
            )),
        JobError::NoQuestions(errors) => {
            CmdError::new(ErrorCode::InvalidInput, "err-ai-run-no-questions")
                .with_detail(errors.join("; "))
        }
        JobError::Store(detail) => {
            CmdError::new(ErrorCode::Store, "err-ai-run").with_detail(detail)
        }
    }
}

/// Auswahl der Einträge eines Laufs aus den Argumenten (M4-D02b): offene (Standard, K4-100 im Kern), fehlgeschlagene
/// (AI-020), nur `Budget exceeded` (AI-013) bzw. nur `Refusal` (AI-015, AI-038).
pub fn selection_of(args: &AiRunArgs) -> Selection {
    match args.selection.unwrap_or_default() {
        AiRunSelection::Open => Selection::Open,
        AiRunSelection::Failed => Selection::Failed,
        AiRunSelection::BudgetExceeded => Selection::BudgetExceeded,
        AiRunSelection::Refusals => Selection::Refusals,
    }
}

/// Konfiguration eines Laufs: mit `model` gilt das Modell nur für diesen Lauf als Modell der Decision-Fragen (ohne
/// Ersatzliste; „Refusals mit anderem Modell erneut versuchen“, AI-038). Es geht auch einer festen Ausführung der Frage vor
/// (AI-035), sonst liefe sie wieder mit dem Modell, das verweigert hat; Bildfragen (`decision-vision`) behalten ihre.
/// Profil und Crawl-Datei bleiben unverändert.
pub fn config_for_run(cfg: &CrawlConfig, model: Option<&AiRunModel>) -> CrawlConfig {
    let mut cfg = cfg.clone();
    if let Some(m) = model {
        let fixed: Vec<String> = os_ai::run::items::active_questions(&cfg, &[])
            .0
            .into_iter()
            .filter(|q| q.def.subject == os_ai::decisions::format::Subject::Page)
            .map(|q| q.def.id)
            .collect();
        cfg.ai.routing.retain(|id, _| !fixed.contains(id));
        let task = cfg
            .ai
            .tasks
            .entry(os_ai::catalog::TaskType::Decision.as_str().to_string())
            .or_default();
        task.model = Some(os_model::config::ModelChoice {
            provider: m.provider.clone(),
            model: m.model.clone(),
            endpoint: m.endpoint.clone(),
        });
        task.fallback = Vec::new();
    }
    cfg
}

/// Läuft der eigene Crawl der Sitzung (Engine-Handle gesetzt bzw. gespeicherter Zustand `Running`)? Eine Crawl-Pause
/// zählt nicht (08 AI-020, Nachtrag 28.11.2026, Ergänzung (a)).
pub(crate) fn own_crawl_running(s: &crate::runtime::sessions::SessionInfo) -> bool {
    let engine_running = s
        .engine
        .as_ref()
        .is_some_and(|e| e.handle.lock().unwrap_or_else(|p| p.into_inner()).is_some());
    engine_running || s.state == os_model::CrawlState::Running
}

/// Gemeinsame Planung eines neuen Laufs und seines Voranschlags (AI-012; 08 AI-020, Nachtrag 28.11.2026, (b) „Voranschlag
/// und Lauf verwenden dieselbe Zuordnung“, (c) 5): Verwendet eine der Fragen einen Segment-Bereich, wird eine veraltete
/// Segmentzuordnung (CRAWL-134) zuerst neu berechnet (`os_analyze::segments::refresh_current`: mit den Regeln der
/// Konfiguration der Datei zum Aufrufzeitpunkt); danach der Auftrag über die Seiten der Grundmenge G. Ausnahme „Analyse nicht
/// abgeschlossen, ausstehende Bedingungen“, Zuordnung beim Start und Neubewertung von `Skipped (segment)` macht für
/// Lauf (`run_decisions`) und Voranschlag (`estimate_decisions`) dieselbe Funktion im Laufrahmen
/// (`os_ai::run::job`, Schritt 4).
async fn plan_new_run(
    app: &App,
    s: &crate::runtime::sessions::SessionInfo,
    cfg: CrawlConfig,
    tasks: Vec<String>,
    confirmation: JobConfirmation,
    selection: Selection,
    cancel: os_model::CancelToken,
) -> Result<DecisionsJob, CmdError> {
    let uses_segments = os_ai::run::items::active_questions(&cfg, &tasks)
        .0
        .iter()
        .any(|q| q.def.scope().segment.is_some());
    if uses_segments {
        // Entscheidung 28.11.2026: Eine veraltete Segmentzuordnung wird vor dem Lauf (und dem Voranschlag) neu
        // zugeordnet; der Lauf liest sie beim Start (08 AI-020, Nachtrag 28.11.2026, N01 E19).
        app.write_queue()
            .submit_file(&s.key, move |f| {
                // Die Regeln der Konfiguration der Datei zum Aufrufzeitpunkt (nach `config.set` sofort gültig), nicht
                // die Definitionen der letzten Zuordnung (`saved_config`): sonst ordnet ein Lauf direkt nach einer
                // Regeländerung – vor der Live-Zuordnung (`segment::on_startup`) – mit der alten Regel zu und schreibt
                // sie in die Konfiguration zurück (M4-N01 Teil 5b).
                os_analyze::segments::refresh_current(f, &cancel).map_err(segment_error)
            })
            .await?;
    }
    let path = s.path.clone();
    tokio::task::spawn_blocking(move || {
        let pages = pages(&path, &cfg)?;
        Ok(DecisionsJob {
            crawl_path: path,
            config: cfg,
            questions: tasks,
            pages,
            confirmation,
            selection,
        })
    })
    .await
    .map_err(|e| internal("ai plan", e.to_string()))?
}

/// Sperren einer KI-Aktion auf der Crawl-Datei der Sitzung ohne Schreibzugriff (M4-D02b-N1, B3): unterbrochen →
/// „Crawl ist unterbrochen – zuerst fortsetzen oder stoppen“, fremd geführt → `busy` mit „gestartet von … (PID …)“,
/// laufender eigener Crawl → `err-ai-run-crawl-running` (08 AI-020). Auch für „Budget erhöhen“ (`ai.settingsSet`).
pub(crate) async fn guard_ai_action(
    app: &App,
    s: &crate::runtime::sessions::SessionInfo,
) -> Result<(), CmdError> {
    precheck(app, s).await?;
    if own_crawl_running(s) {
        return Err(CmdError::new(
            ErrorCode::CrawlRunning,
            "err-ai-run-crawl-running",
        ));
    }
    Ok(())
}

/// Vorprüfung ohne Schreibzugriff: unterbrochen → Meldung, fremd geführt → `busy` (die Datei bleibt byte-gleich).
pub(crate) async fn precheck(
    app: &App,
    s: &crate::runtime::sessions::SessionInfo,
) -> Result<(), CmdError> {
    let clock = app.config().clock.clone();
    let checked = app
        .read_pool()
        .run(s.key.clone(), move |file, _| {
            let state = file.effective_state(&*clock)?;
            let occupancy = file.occupancy(&*clock)?;
            Ok((state, occupancy))
        })
        .await?;
    let (state, occupancy) = checked;
    if state == os_model::CrawlState::Incomplete {
        return Err(job_error(JobError::Interrupted));
    }
    if occupancy.foreign_led(std::process::id()) {
        return Err(job_error(JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        }));
    }
    Ok(())
}

/// `ai.decisionsRun` (AiRunArgs + `confirmed`) → Operation; Ergebnis `{runId, end, requests, statuses, unavailable,
/// notices, commitErrors, estimate}` (`notices`: je Meldung des Laufs `question`, `de`, `en`, z. B. Bildfrage oder
/// zurückgehaltene Segment-Frage; `commitErrors`: Antworten, die die Crawl-Datei nicht annahm, je `de`, `en`, `detail`).
fn decisions_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        ensure_registered(app);
        let args: DecisionsRunArgs = if args.is_null() {
            DecisionsRunArgs::default()
        } else {
            parse_args(args)?
        };
        let s = app
            .sessions()
            .current(&ctx.window)
            .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))?;
        precheck(app, &s).await?;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
        }
        if own_crawl_running(&s) {
            // 08 AI-020, Nachtrag 28.11.2026 („Start während des eigenen laufenden Crawls“): abgewiesen – kein Request,
            // keine Laufzeile, Zustand unverändert. Einzige Ausnahme: Der KI-Teil dieses Crawls wartet auf die
            // Kostenbestätigung (AI-012, Einträge `Pending (confirmation)`); dann ist der bestätigte Auftrag die Antwort
            // auf den Voranschlag (`confirmed_at` in die Laufzeile dieses Crawls, die wartenden Einträge gehen hinaus).
            // M4-D02b-N1 (Befund B2): nur der Auftrag „KI-Analyse starten“ selbst (offene Auswahl, ohne Modell) ist die
            // Kostenbestätigung; „Fehlgeschlagene“, „Budget erhöhen“, „Refusals“ werden abgewiesen wie jede Aktion.
            let is_confirmation =
                selection_of(&args.run) == Selection::Open && args.run.model.is_none();
            if args.confirmed && is_confirmation && os_ai::run::confirm_running(&s.path) {
                return Ok(json!({ "end": "Confirmed" }));
            }
            return Err(CmdError::new(
                ErrorCode::CrawlRunning,
                "err-ai-run-crawl-running",
            ));
        }
        let cfg = config_for_run(&s.config, args.run.model.as_ref());
        let selection = selection_of(&args.run);
        let (questions, errors) = os_ai::run::items::active_questions(&cfg, &args.run.tasks);
        if questions.is_empty() {
            // Der Hinweis bleibt erhalten (z. B. Profil nur mit Bildfragen, 08 AI-030, Nachtrag 28.11.2026).
            return Err(job_error(JobError::NoQuestions(errors)));
        }
        let env = run_env(app, &cfg).map_err(|e| internal("ai run env", e))?;
        let path = s.path.clone();
        let app2 = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let confirmation = if args.confirmed {
                    JobConfirmation::Confirmed
                } else {
                    JobConfirmation::Unconfirmed
                };
                // Dieselbe Planung wie der Voranschlag (`estimate`).
                let mut job = plan_new_run(
                    &app2,
                    &s,
                    cfg,
                    args.run.tasks,
                    confirmation,
                    selection,
                    token.clone(),
                )
                .await?;
                let abort_path = path.clone();
                let _cancel = token.on_cancel(move || os_ai::run::controls().abort(&abort_path));
                let needs = question_needs(&env, &questions);
                let prepared = super::ai_models::prepare(&app2, env, &needs, &path).await?;
                if prepared.new_prices {
                    job.confirmation = JobConfirmation::Unconfirmed;
                }
                let env = prepared.env;
                let outcome = tokio::task::spawn_blocking(move || {
                    let mut images = images(&job)?;
                    if let Some(images) = &mut images {
                        images.loader = Some(crate::session::protection::shared_images(
                            &app2,
                            &job.crawl_path,
                            &job.config,
                        )?);
                    }
                    os_ai::run::run_decisions_blocking_with(env, job, images).map_err(job_error)
                })
                .await
                .map_err(|e| internal("ai run", e.to_string()))??;
                Ok(json!({
                    "runId": outcome.run_id,
                    "end": format!("{:?}", outcome.end),
                    "requests": outcome.requests,
                    "statuses": outcome.statuses,
                    "unavailable": outcome.unavailable,
                    "images": {
                        "loaded": outcome.images.loaded,
                        "bytes": outcome.images.bytes,
                        "unavailable": outcome.images.unavailable,
                        "skipped": outcome.images.skipped,
                    },
                    "notices": outcome.notices.iter().map(|n| json!({
                        "question": n.question(),
                        "de": n.message_de(),
                        "en": n.message_en(),
                    })).collect::<Vec<_>>(),
                    "commitErrors": super::ai_prompts::not_saved(&outcome.commit_errors),
                    "estimate": outcome.estimate.map(|e| json!({
                        "expectedMicroUsd": e.totals.expected.0,
                        "tasks": e.tasks.len(),
                    })),
                }))
            })
        });
        to_json(&handle)
    })
}

/// `ai.runStatus` (M4-D02b) → `{running, awaitingConfirmation, pauses}` für die Crawl-Datei des Fensters: läuft ein KI-Lauf
/// dieses Prozesses auf ihr (auch die KI-Warteschlange nach dem Crawl-Ende; „Stoppen“, E14 (2)), wartet die
/// KI-Warteschlange des laufenden Crawls auf die Kostenbestätigung (E14 (1)), und welche Anbieter pausieren
/// (`pauses`: `provider`, `reason` `rateLimit`/`circuitBreaker`, `untilUnixMillis`; 08 AI-017, INTEG-007). Nur mit
/// Schalter „KI (Vorschau)“; ohne Crawl läuft nichts.
fn run_status<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let Some(s) = app.sessions().current(&ctx.window) else {
            return to_json(
                &json!({ "running": false, "awaitingConfirmation": false, "pauses": [] }),
            );
        };
        let running = os_ai::run::controls().running(&s.path) > 0;
        let awaiting = os_ai::run::queue::awaiting_confirmation(&s.path);
        to_json(&json!({
            "running": running,
            "awaitingConfirmation": awaiting,
            "pauses": pauses_json(&s.path),
        }))
    })
}

/// Laufende Pausen der Anbieter auf der Crawl-Datei (Rate-Limit, Schutzschalter; 08 AI-017).
fn pauses_json(path: &std::path::Path) -> Vec<Value> {
    os_ai::run::controls()
        .pauses(path)
        .into_iter()
        .map(|p| {
            json!({
                "provider": p.provider,
                "reason": match p.reason {
                    os_ai::limits::PauseReason::RateLimit => "rateLimit",
                    os_ai::limits::PauseReason::CircuitBreaker => "circuitBreaker",
                },
                "untilUnixMillis": p.until_unix_millis,
            })
        })
        .collect()
}
