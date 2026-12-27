//! Redirect-Mapping für Relaunches (08 AI-080 bis AI-084); Ablauf in `os_ai::tasks::redirects`.
//!
//! * `ai.redirectsPlan`: Einstellungen prüfen und für den nächsten Lauf dieses Fensters vormerken; ändert die Datei nicht.
//! * `ai.redirectsRun`: Zuordnung berechnen (Operation [`OP_LABEL`]). Einwilligung, Voranschlag, Budget und Protokoll wie bei
//!   jedem KI-Lauf; mit `withoutAi` nur die Verfahren ohne Anfrage.
//! * `ai.redirectsList`: Zeilen der Ansicht mit Filter und Suche.
//! * `ai.redirectsSet`: Schwellen und Ersatzziele bzw. manuelles Ziel einer Zeile; nie eine Anfrage.
//! * `ai.redirectsCheck`, `ai.redirectsExport`: Prüfbericht und Datei (AI-084).
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use futures_util::future::BoxFuture;
use os_ai::catalog::TaskType;
use os_ai::policy::TaskDataFlow;
use os_ai::run::RunEnv;
use os_ai::tasks::redirects::export::{self, ExportOptions, Issue, Rendered};
use os_ai::tasks::redirects::files::Copies;
use os_ai::tasks::redirects::resolve::{MappingStatus, Row};
use os_ai::tasks::redirects::run::{
    change, check_files, config_of, embedding_flow, estimate as estimate_job, file_error,
    model_needs, run_blocking, stored_settings, view, Change, PageLoader, RedirectJob,
    VectorChooser, View,
};
use os_ai::tasks::redirects::{self, normalize, RedirectSettings, Thresholds};
use os_analyze::semantic;
use os_model::CrawlConfig;
use os_store::StoreError;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_run::{job_error, own_crawl_running, precheck, preview_required, run_env};
use crate::dto::ai::{AiRunArgs, AiRunSelection};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::runtime::sessions::SessionInfo;
use crate::{App, CallCtx, WindowId};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-redirects";
/// Aufgabe in `AiRunArgs::tasks`, mit der der Voranschlag das Mapping meint.
pub const TASK: &str = "redirect-confirm";

/// Handler im KI-Katalog.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.redirectsRun").then_some(redirects_run as Handler)
}

const COMMANDS: &[(&str, Handler)] = &[
    ("ai.redirectsPlan", redirects_plan),
    ("ai.redirectsList", redirects_list),
    ("ai.redirectsSet", redirects_set),
    ("ai.redirectsCheck", redirects_check),
    ("ai.redirectsExport", redirects_export),
];

/// Trägt die übrigen Commands ein.
pub fn register(r: &mut Registry) {
    for (name, handler) in COMMANDS {
        r.register(
            CommandMeta {
                name,
                args: "JsonValue",
                ret: "JsonValue",
                long_running: false,
            },
            *handler,
        );
    }
}

/// Vorgemerkte Einstellungen je Fenster und Crawl-Datei.
#[derive(Default)]
struct Planned(Mutex<HashMap<WindowId, (PathBuf, RedirectSettings)>>);

fn planned(app: &App, window: &WindowId, crawl: &Path) -> Option<RedirectSettings> {
    let plans = app.ext::<Planned>();
    let plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
    plans
        .get(window)
        .filter(|(path, _)| path == crawl)
        .map(|(_, s)| s.clone())
}

/// Kopien älterer Crawl-Dateien im Cache-Ordner, gemeinsam für alle Fenster.
#[derive(Default)]
struct SharedCopies(OnceLock<Arc<Copies>>);

fn copies(app: &App) -> Arc<Copies> {
    let dir = || app.config().paths.cache.join("ai-redirects");
    let shared = app.ext::<SharedCopies>();
    shared
        .0
        .get_or_init(|| Arc::new(Copies::new(dir())))
        .clone()
}

/// Fehler einer Quell- oder Zieldatei.
fn source_error(e: &StoreError) -> CmdError {
    match e {
        StoreError::Io { source, .. } if source.kind() == std::io::ErrorKind::StorageFull => {
            CmdError::new(ErrorCode::Io, "err-ai-redirects-disk-full")
        }
        _ => store_error(e),
    }
}

/// Prüft Quelle und Ziel vor dem Lauf, damit die Ansicht die Datei und den Grund nennen kann.
async fn check(settings: &RedirectSettings, copies: &Arc<Copies>) -> Result<(), CmdError> {
    let (settings, copies) = (settings.clone(), copies.clone());
    blocking(move || check_files(&settings, &copies).map_err(|e| source_error(&e))).await
}

/// Meldet Voranschlag und Datenfluss an (einmal je App, `ai_run::ensure_registered`).
pub(crate) fn register_sources(app: &App) {
    super::ai_cost::register_estimator(app, Arc::new(estimate));
    super::ai_consent::register_window_flow_source(
        app,
        Arc::new(|app: &App, window: &WindowId, _: &CrawlConfig| {
            let Some(s) = app.sessions().current(window) else {
                return Vec::new();
            };
            let Some(settings) = planned(app, window, &s.path) else {
                return Vec::new();
            };
            vec![super::ai_consent::TaskFields {
                task: TaskType::RedirectConfirm,
                fields: redirects::question().field_set(),
                max_chars: Some(settings.excerpt_chars),
            }]
        }),
    );
    super::ai_consent::register_window_recipient_source(app, Arc::new(embedding_recipient));
}

/// Empfänger der Vektoren alter Adressen im geplanten Mapping des Fensters.
fn embedding_recipient(app: &App, window: &WindowId) -> Vec<TaskDataFlow> {
    let Some(s) = app.sessions().current(window) else {
        return Vec::new();
    };
    let Some(settings) = planned(app, window, &s.path) else {
        return Vec::new();
    };
    let choice = Choice {
        confirmed: false,
        retry_refusals: false,
        without_ai: false,
    };
    let job = job(&s, settings, copies(app), &choice);
    embedding_flow(&job, &app.settings_snapshot().ai_app)
        .unwrap_or_else(|e| {
            // Ohne lesbare Datei startet auch kein Lauf.
            tracing::warn!(error = %e, "Datenfluss des Redirect-Mappings nicht ermittelt");
            None
        })
        .into_iter()
        .collect()
}

fn session(app: &App, ctx: &CallCtx) -> Result<SessionInfo, CmdError> {
    preview_required(app)?;
    super::ai_run::ensure_registered(app);
    app.sessions()
        .current(&ctx.window)
        .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))
}

/// Datei des Fensters für schreibende Aktionen: nicht unterbrochen, nicht fremd geführt, kein eigener Crawl.
async fn writable_session(app: &App, ctx: &CallCtx) -> Result<SessionInfo, CmdError> {
    let s = session(app, ctx)?;
    precheck(app, &s).await?;
    if !s.writable {
        return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
    }
    if own_crawl_running(&s) {
        return Err(CmdError::new(
            ErrorCode::CrawlRunning,
            "err-ai-run-crawl-running",
        ));
    }
    Ok(s)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CmdError> + Send + 'static,
) -> Result<T, CmdError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| internal("ai redirects", e.to_string()))?
}

fn page_loader() -> PageLoader {
    Arc::new(|path: &Path| {
        let config = config_of(path).map_err(|e| e.to_string())?;
        os_engine::ai_input::load_pages(path, &config).map_err(|e| e.to_string())
    })
}

struct Choice {
    confirmed: bool,
    retry_refusals: bool,
    without_ai: bool,
}

fn job(
    s: &SessionInfo,
    settings: RedirectSettings,
    copies: Arc<Copies>,
    choice: &Choice,
) -> RedirectJob {
    RedirectJob {
        crawl_path: s.path.clone(),
        config: (*s.config).clone(),
        vectors: s
            .config
            .embeddings
            .enabled
            .then(|| Arc::new(semantic::active_set) as VectorChooser),
        settings,
        loader: page_loader(),
        copies,
        confirmed: choice.confirmed,
        retry_refusals: choice.retry_refusals,
        without_ai: choice.without_ai,
    }
}

/// Einstellungen des nächsten Laufs: die vorgemerkten, sonst die gespeicherten.
async fn settings_for(
    app: &App,
    window: &WindowId,
    s: &SessionInfo,
) -> Result<Option<RedirectSettings>, CmdError> {
    if let Some(settings) = planned(app, window, &s.path) {
        return Ok(Some(settings));
    }
    app.read_pool()
        .run(s.key.clone(), |file, _| stored_settings(file))
        .await
}

/// Zeilen „Embeddings“ und „Redirect-Bestätigung“ des Kostenvoranschlags; nur für Aufträge, die das Mapping nennen.
fn estimate(
    app: App,
    ctx: CallCtx,
    args: AiRunArgs,
) -> BoxFuture<'static, Result<Vec<super::ai_cost::EstimateEntry>, CmdError>> {
    Box::pin(async move {
        if !args.tasks.iter().any(|t| t == TASK) || !super::ai_preview::switch(&app).is_on() {
            return Ok(Vec::new());
        }
        let Some(s) = app.sessions().current(&ctx.window).filter(|s| s.writable) else {
            return Ok(Vec::new());
        };
        let Some(settings) = settings_for(&app, &ctx.window, &s).await? else {
            return Ok(Vec::new());
        };
        let copies = copies(&app);
        check(&settings, &copies).await?;
        let rows = blocking(move || {
            let choice = Choice {
                confirmed: false,
                retry_refusals: args.selection == Some(AiRunSelection::Refusals),
                without_ai: false,
            };
            let job = job(&s, settings, copies, &choice);
            // Einen Dateifehler meldet der Voranschlag selbst.
            let needs = |env: &RunEnv| model_needs(env, &job).unwrap_or_default();
            let env = super::ai_models::estimate_env(&app, &s.config, needs)
                .map_err(|e| internal("ai run env", e))?;
            estimate_job(&env, &job).map_err(job_error)
        })
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.estimate, r.reasoning, Some(r.requests)))
            .collect())
    })
}

/// `ai.redirectsPlan` ([`RedirectSettings`]) → `null`.
fn redirects_plan<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let mut settings: RedirectSettings = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        // Dieselbe Datei als Ziel ist die Vorgabe.
        settings.target = settings.target.filter(|t| *t != s.path);
        if let Some(field) = settings.invalid_field() {
            return Err(CmdError::invalid_input("err-ai-redirects-setting", field));
        }
        check(&settings, &copies(app)).await?;
        app.ext::<Planned>()
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(ctx.window.clone(), (s.path, settings));
        Ok(Value::Null)
    })
}

/// Argumente von `ai.redirectsRun`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RunArgs {
    #[serde(flatten)]
    run: AiRunArgs,
    confirmed: bool,
    without_ai: bool,
}

/// `ai.redirectsRun` → Operation; Ergebnis `{runId, end, requests, counts, commitErrors}`.
fn redirects_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: RunArgs = if args.is_null() {
            RunArgs::default()
        } else {
            parse_args(args)?
        };
        let s = writable_session(app, &ctx).await?;
        let settings = settings_for(app, &ctx.window, &s)
            .await?
            .ok_or_else(|| CmdError::new(ErrorCode::InvalidInput, "err-ai-redirects-no-source"))?;
        let copies = copies(app);
        check(&settings, &copies).await?;
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let mut choice = Choice {
            confirmed: args.confirmed,
            retry_refusals: args.run.selection == Some(AiRunSelection::Refusals),
            without_ai: args.without_ai,
        };
        let app2 = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let abort_path = s.path.clone();
                let cancel = token.on_cancel(move || os_ai::run::controls().abort(&abort_path));
                let probe = job(&s, settings.clone(), copies.clone(), &choice);
                let (env, needs) = blocking(move || {
                    let needs = model_needs(&env, &probe).map_err(job_error)?;
                    Ok((env, needs))
                })
                .await?;
                let prepared = super::ai_models::prepare(&app2, env, &needs, &s.path).await?;
                choice.confirmed &= !prepared.new_prices;
                let env = prepared.env;
                let outcome = blocking(move || {
                    let job = job(&s, settings, copies, &choice);
                    run_blocking(env, job).map_err(job_error)
                })
                .await?;
                drop(cancel);
                Ok(json!({
                    "runId": outcome.run_id,
                    "end": format!("{:?}", outcome.end),
                    "requests": outcome.requests,
                    "counts": outcome.counts,
                    "commitErrors": outcome.commit_errors,
                }))
            })
        });
        to_json(&handle)
    })
}

/// Liest die Zuordnung der Datei des Fensters.
async fn load(app: &App, ctx: &CallCtx) -> Result<Option<View>, CmdError> {
    let s = session(app, ctx)?;
    let copies = copies(app);
    // Der Fehler einer gesonderten Zieldatei behält Pfad und Grund.
    app.read_pool()
        .run(s.key, move |file, _| Ok(view(file, &copies)))
        .await?
        .map_err(|e| source_error(&e))
}

async fn required(app: &App, ctx: &CallCtx) -> Result<View, CmdError> {
    load(app, ctx)
        .await?
        .ok_or_else(|| CmdError::new(ErrorCode::InvalidInput, "err-ai-redirects-no-mapping"))
}

/// Argumente von `ai.redirectsList`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ListArgs {
    status: Option<MappingStatus>,
    search: String,
    offset: usize,
    limit: Option<usize>,
}

/// `ai.redirectsList` → `{settings, notes, counts, total, rows}`; vor dem ersten Mapping `settings = null`.
fn redirects_list<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ListArgs = if args.is_null() {
            ListArgs::default()
        } else {
            parse_args(args)?
        };
        let Some(view) = load(app, &ctx).await? else {
            return Ok(json!({
                "settings": null, "notes": null, "counts": {}, "total": 0, "rows": [],
            }));
        };
        let mut counts: BTreeMap<&str, usize> = MappingStatus::ALL
            .into_iter()
            .map(|s| (s.as_str(), 0))
            .collect();
        for r in &view.rows {
            *counts.entry(r.mapping_status.as_str()).or_default() += 1;
        }
        let search = args.search.trim().to_lowercase();
        let hit = |r: &&Row| {
            let contains = |t: &Option<String>| {
                t.as_ref()
                    .is_some_and(|t| t.to_lowercase().contains(&search))
            };
            args.status.is_none_or(|s| s == r.mapping_status)
                && (search.is_empty()
                    || r.old_address.to_lowercase().contains(&search)
                    || contains(&r.new_address)
                    || contains(&r.old_title)
                    || contains(&r.new_title))
        };
        let rows: Vec<&Row> = view.rows.iter().filter(hit).collect();
        let limit = args.limit.unwrap_or(100).clamp(1, 1000);
        Ok(json!({
            "settings": view.settings,
            "notes": view.notes,
            "counts": counts,
            "total": rows.len(),
            "rows": rows.into_iter().skip(args.offset).take(limit).collect::<Vec<_>>(),
        }))
    })
}

/// Argumente von `ai.redirectsSet`: genau eine der beiden Änderungen.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SetArgs {
    Thresholds(Thresholds),
    /// `target = null` nimmt die manuelle Zuordnung zurück.
    Manual {
        source: String,
        target: Option<String>,
    },
}

/// `ai.redirectsSet` → `null`.
fn redirects_set<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: SetArgs = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        let wanted = match args {
            SetArgs::Thresholds(t) => {
                let current = required(app, &ctx).await?.settings;
                let checked = RedirectSettings {
                    thresholds: t.clone(),
                    ..current
                };
                if let Some(field) = checked.invalid_field() {
                    return Err(CmdError::invalid_input("err-ai-redirects-setting", field));
                }
                Change::Thresholds(t)
            }
            SetArgs::Manual { source, target } => {
                if target
                    .as_deref()
                    .is_some_and(|t| normalize::parse(t).is_none())
                {
                    return Err(CmdError::invalid_input(
                        "err-ai-redirects-address",
                        "target",
                    ));
                }
                Change::Manual { source, target }
            }
        };
        let path = s.path.clone();
        let applied = wanted.clone();
        let copies = copies(app);
        let found =
            blocking(move || change(&path, &applied, &copies).map_err(|e| source_error(&e)))
                .await?;
        if !found {
            return Err(CmdError::new(
                ErrorCode::NotFound,
                "err-ai-redirects-no-mapping",
            ));
        }
        // Ein vorgemerkter Lauf übernimmt die neuen Schwellen; sonst setzte er sie zurück.
        if let Change::Thresholds(t) = wanted {
            let plans = app.ext::<Planned>();
            let mut plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((_, settings)) = plans.get_mut(&ctx.window) {
                settings.thresholds = t;
            }
        }
        Ok(Value::Null)
    })
}

/// Prüft und schreibt die gewählten Zeilen (nur im Speicher).
fn rendered(view: &View, options: &ExportOptions) -> (Vec<Issue>, Rendered) {
    let entries = export::selected(&view.rows, options);
    let checked = export::check(
        &entries,
        &view.settings.host_rewrites,
        |address| view.targets.page(address).is_some(),
        options.resolve_chains,
    );
    // Keine Regel darf eine erreichbare Seite oder eine andere alte Adresse mitnehmen.
    let known = view
        .targets
        .live()
        .chain(view.rows.iter().map(|r| &*r.old_address));
    let out = export::render(&checked.entries, options, known);
    let mut issues = checked.issues;
    issues.extend(out.issues.iter().cloned());
    (issues, out)
}

fn options_ok(options: &ExportOptions) -> Result<(), CmdError> {
    if matches!(options.status_code, 301 | 308) {
        Ok(())
    } else {
        Err(CmdError::invalid_input(
            "err-ai-redirects-setting",
            "statusCode",
        ))
    }
}

/// `ai.redirectsCheck` ([`ExportOptions`]) → `{issues, written}`.
fn redirects_check<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let options: ExportOptions = parse_args(args)?;
        options_ok(&options)?;
        let view = required(app, &ctx).await?;
        let (issues, out) = rendered(&view, &options);
        Ok(json!({ "issues": issues, "written": out.written }))
    })
}

/// Argumente von `ai.redirectsExport`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportArgs {
    #[serde(flatten)]
    options: ExportOptions,
    path: PathBuf,
    /// Prüfbericht als CSV, zusätzlich zur Datei.
    #[serde(default)]
    report_path: Option<PathBuf>,
}

/// `ai.redirectsExport` → `{path, reportPath, issues, written}`.
fn redirects_export<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ExportArgs = parse_args(args)?;
        options_ok(&args.options)?;
        let view = required(app, &ctx).await?;
        blocking(move || {
            let (issues, out) = rendered(&view, &args.options);
            let write = |path: &Path, text: &str| {
                crate::crash::shared::write_atomic(path, text.as_bytes())
                    .map_err(|e| store_error(&file_error(path, e)))
            };
            write(&args.path, &out.text)?;
            if let Some(path) = &args.report_path {
                write(path, &export::issues_csv(&issues))?;
            }
            Ok(json!({
                "path": args.path,
                "reportPath": args.report_path,
                "issues": issues,
                "written": out.written,
            }))
        })
        .await
    })
}
