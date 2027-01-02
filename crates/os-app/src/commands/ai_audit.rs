//! Audit-Zusammenfassung als Maßnahmenplan (08 AI-106, AI-107); Ablauf in `os_ai::tasks::audit`, Zahlen und Ausgabe in
//! `os_export::ai_report`.
//!
//! * `ai.auditPlan`: Optionen prüfen und für den nächsten Lauf dieses Fensters vormerken; ändert die Datei nicht.
//! * `ai.auditRun`: Plan erstellen (Operation [`OP_LABEL`]); Einwilligung, Voranschlag, Budget und Protokoll wie bei jedem
//!   KI-Lauf.
//! * `ai.auditGet`: der gespeicherte Plan als Blöcke, dazu die Segmente des Crawls.
//! * `ai.auditExport`: Datei als HTML, PDF, DOCX oder Markdown, dazu die Fakten als JSON; nie eine Anfrage.
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_ai::catalog::TaskType;
use os_ai::run::job::JobConfirmation;
use os_ai::run::lists::task_need;
use os_ai::tasks::audit::run::{estimate_audit, load_plan, run_audit_blocking, AuditJob};
use os_ai::tasks::audit::{self, TASK};
use os_export::ai_report::{self, Logo, Style, StyleError, MAX_LOGO_BYTES};
use os_model::ai::audit::{ActionPlan, AuditInput, AuditOptions};
use os_model::{CancelToken, CrawlConfig};
use os_store::StoreError;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_run::{job_error, own_crawl_running, precheck, preview_required, run_env};
use crate::dto::ai::AiRunArgs;
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::runtime::sessions::SessionInfo;
use crate::{App, CallCtx, WindowId};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-audit";

/// Handler im KI-Katalog.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.auditRun").then_some(audit_run as Handler)
}

const COMMANDS: &[(&str, Handler)] = &[
    ("ai.auditPlan", audit_plan),
    ("ai.auditGet", audit_get),
    ("ai.auditExport", audit_export),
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

/// Vorgemerkte Optionen je Fenster und Crawl-Datei.
#[derive(Default)]
struct Planned(Mutex<HashMap<WindowId, (PathBuf, AuditOptions)>>);

fn planned(app: &App, window: &WindowId, crawl: &Path) -> Option<AuditOptions> {
    let plans = app.ext::<Planned>();
    let plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
    plans
        .get(window)
        .filter(|(path, _)| path == crawl)
        .map(|(_, o)| o.clone())
}

/// Meldet Voranschlag und Datenfluss an (einmal je App, `ai_run::ensure_registered`).
pub(crate) fn register_sources(app: &App) {
    super::ai_cost::register_estimator(app, Arc::new(estimate));
    super::ai_consent::register_window_flow_source(
        app,
        Arc::new(|app: &App, window: &WindowId, _: &CrawlConfig| {
            app.sessions()
                .current(window)
                .and_then(|s| planned(app, window, &s.path))
                .map(|options| super::ai_consent::TaskFields {
                    task: TaskType::AuditSummary,
                    fields: audit::fields(&options),
                    max_chars: None,
                })
                .into_iter()
                .collect()
        }),
    );
}

fn session(app: &App, ctx: &CallCtx) -> Result<SessionInfo, CmdError> {
    preview_required(app)?;
    super::ai_run::ensure_registered(app);
    app.sessions()
        .current(&ctx.window)
        .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))
}

/// Datei des Fensters für einen Lauf: nicht unterbrochen, nicht fremd geführt, kein eigener Crawl.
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
        .map_err(|e| internal("ai audit", e.to_string()))?
}

/// Erhebt die Fakten. Eine veraltete Segmentzuordnung (CRAWL-134) wird vorher neu berechnet, damit Voranschlag, Lauf und
/// Ansicht dieselben Zahlen nennen. Dazu die Segmente, deren Zahlen noch ausstehen (Crawl-Analyse, API-Abruf); ist eines
/// davon gewählt, endet die Erhebung mit `err-ai-audit-segment-pending`.
async fn collect(
    app: &App,
    s: &SessionInfo,
    options: AuditOptions,
    cancel: CancelToken,
) -> Result<(AuditInput, Vec<String>), CmdError> {
    if !s.config.segments.list.is_empty() {
        let cancel = cancel.clone();
        app.write_queue()
            .submit_file(&s.key, move |f| {
                os_analyze::segments::refresh_current(f, &cancel)
                    .map_err(super::ai_run::segment_error)
            })
            .await?;
    }
    let config = s.config.clone();
    let switch = super::ai_preview::switch(app);
    let stopped = cancel.clone();
    app.read_pool()
        .run(s.key.clone(), move |file, _| {
            let pending = match ai_report::pending_segments(file, &config) {
                Ok(pending) => pending,
                Err(e) => return Ok(Err(e)),
            };
            if options
                .segment
                .as_ref()
                .is_some_and(|s| pending.contains(s))
            {
                return Ok(Ok(None));
            }
            let visible = |tabs| super::ai_preview::visible_tabs(switch, tabs);
            let input = ai_report::collect(file, &config, &options, &visible, &cancel);
            Ok(input.map(|input| Some((input, pending))))
        })
        .await?
        .map_err(|e| {
            let code = match stopped.is_cancelled() {
                true => ErrorCode::Cancelled,
                false => ErrorCode::Store,
            };
            CmdError::new(code, "err-ai-audit-facts").with_detail(e.to_string())
        })?
        .ok_or_else(|| CmdError::invalid_input("err-ai-audit-segment-pending", "segment"))
}

fn job(s: &SessionInfo, input: AuditInput, confirmed: bool) -> AuditJob {
    AuditJob {
        crawl_path: s.path.clone(),
        config: (*s.config).clone(),
        input,
        confirmation: match confirmed {
            true => JobConfirmation::Confirmed,
            false => JobConfirmation::Unconfirmed,
        },
    }
}

/// Zeile „Audit-Zusammenfassung“ des Kostenvoranschlags; nur für Aufträge, die sie nennen.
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
        let options = planned(&app, &ctx.window, &s.path).unwrap_or_default();
        let env = super::ai_models::estimate_env(&app, &s.config, |env| {
            vec![task_need(env, TaskType::AuditSummary)]
        })
        .map_err(|e| internal("ai run env", e))?;
        let (input, _) = collect(&app, &s, options, CancelToken::new()).await?;
        let row = blocking(move || estimate_audit(&env, &job(&s, input, false)).map_err(job_error))
            .await?;
        Ok(vec![(row.estimate, row.reasoning, Some(row.requests))])
    })
}

/// `ai.auditPlan` ([`AuditOptions`]) → `null`.
fn audit_plan<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let options: AuditOptions = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        if let Some(name) = &options.segment {
            if !s.config.segments.list.iter().any(|d| d.name == *name) {
                return Err(CmdError::invalid_input("err-ai-audit-segment", "segment"));
            }
        }
        app.ext::<Planned>()
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(ctx.window.clone(), (s.path, options));
        Ok(Value::Null)
    })
}

/// Argumente von `ai.auditRun`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RunArgs {
    confirmed: bool,
}

/// `ai.auditRun` → Operation; Ergebnis `{runId, end, requests, statuses, removedNumbers, created, commitErrors,
/// pendingSegments}`.
fn audit_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: RunArgs = if args.is_null() {
            RunArgs::default()
        } else {
            parse_args(args)?
        };
        let s = writable_session(app, &ctx).await?;
        let options = planned(app, &ctx.window, &s.path).unwrap_or_default();
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let owned = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let (input, pending) = collect(&owned, &s, options, token.clone()).await?;
                let abort_path = s.path.clone();
                let cancel = token.on_cancel(move || os_ai::run::controls().abort(&abort_path));
                // Ohne Befund gibt es nichts zusammenzufassen und nichts zu senden.
                let needs: Vec<_> = (!input.issues.is_empty())
                    .then(|| task_need(&env, TaskType::AuditSummary))
                    .into_iter()
                    .collect();
                let prepared = super::ai_models::prepare(&owned, env, &needs, &s.path).await?;
                let (env, confirmed) = (prepared.env, args.confirmed && !prepared.new_prices);
                let outcome = blocking(move || {
                    run_audit_blocking(env, job(&s, input, confirmed)).map_err(job_error)
                })
                .await?;
                drop(cancel);
                Ok(json!({
                    "runId": outcome.run_id,
                    "end": format!("{:?}", outcome.end),
                    "requests": outcome.requests,
                    "statuses": outcome.statuses,
                    "removedNumbers": outcome.removed_numbers,
                    "created": outcome.plan.is_some(),
                    "commitErrors": outcome.commit_errors,
                    "pendingSegments": pending,
                }))
            })
        });
        to_json(&handle)
    })
}

/// Der gespeicherte Plan der Datei des Fensters.
async fn load(app: &App, ctx: &CallCtx) -> Result<Option<ActionPlan>, CmdError> {
    let s = session(app, ctx)?;
    app.read_pool().run(s.key, |file, _| load_plan(file)).await
}

/// `ai.auditGet` → `{segments, plan}`; `plan` ist vor dem ersten Lauf `null`, sonst `{options, title, blocks, fileName}`.
fn audit_get<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let s = session(app, &ctx)?;
        let segments: Vec<&str> = s
            .config
            .segments
            .list
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        let plan = load(app, &ctx).await?.map(|plan| {
            let doc = ai_report::doc::build(&plan);
            json!({
                "options": plan.input.options,
                "language": doc.language,
                "title": doc.title,
                "blocks": doc.blocks,
                "fileName": ai_report::file_name(&plan, "html").trim_end_matches(".html"),
            })
        });
        Ok(json!({ "segments": segments, "plan": plan }))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Format {
    Html,
    Pdf,
    Docx,
    Markdown,
    /// `audit-facts.json`: jede Zahl des Berichts mit ihrem Schlüssel.
    Facts,
}

/// Argumente von `ai.auditExport`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExportArgs {
    format: Format,
    path: PathBuf,
    #[serde(default)]
    logo_path: Option<PathBuf>,
    /// `#RRGGBB`.
    #[serde(default)]
    heading_color: Option<String>,
}

fn file_error(path: &Path, source: std::io::Error) -> CmdError {
    store_error(&StoreError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn style(logo: Option<&Path>, color: Option<&str>) -> Result<Style, CmdError> {
    let logo_error = |e: StyleError| {
        let key = match e {
            StyleError::LogoSize => "err-ai-audit-logo-size",
            _ => "err-ai-audit-logo",
        };
        CmdError::invalid_input(key, "logoPath")
    };
    let logo = logo
        .map(|path| {
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .and_then(|f| f.take(MAX_LOGO_BYTES as u64 + 1).read_to_end(&mut bytes))
                .map_err(|e| file_error(path, e))?;
            Logo::parse(bytes).map_err(logo_error)
        })
        .transpose()?;
    Style::new(logo, color)
        .map_err(|_| CmdError::invalid_input("err-ai-audit-color", "headingColor"))
}

fn docx(plan: &ActionPlan, style: &Style) -> std::io::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in ai_report::to_docx_parts(plan, style) {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

async fn pdf(html: &str, cfg: &CrawlConfig) -> Result<Vec<u8>, CmdError> {
    let opts = os_render::LaunchOpts {
        chromium_path: cfg.rendering.chromium_path.clone().map(Into::into),
        ..Default::default()
    };
    os_render::print::html_to_pdf(html, opts)
        .await
        .map_err(|e| {
            let (code, key) = match e {
                os_render::RenderError::ChromiumMissing { .. } => {
                    (ErrorCode::Unsupported, "err-ai-audit-pdf-chromium")
                }
                os_render::RenderError::Timeout(_) => (ErrorCode::Timeout, "err-ai-audit-pdf"),
                _ => (ErrorCode::Engine, "err-ai-audit-pdf"),
            };
            CmdError::new(code, key).with_detail(e.to_string())
        })
}

/// `ai.auditExport` → `{path}`.
fn audit_export<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ExportArgs = parse_args(args)?;
        let s = session(app, &ctx)?;
        let plan = load(app, &ctx)
            .await?
            .ok_or_else(|| CmdError::new(ErrorCode::NotFound, "err-ai-audit-no-plan"))?;
        let (logo, color) = (args.logo_path.clone(), args.heading_color.clone());
        let format = args.format;
        let bytes = blocking(move || {
            let style = || style(logo.as_deref(), color.as_deref());
            Ok(match format {
                Format::Html | Format::Pdf => ai_report::to_html(&plan, &style()?).into_bytes(),
                Format::Markdown => ai_report::to_markdown(&plan).into_bytes(),
                Format::Docx => {
                    docx(&plan, &style()?).map_err(|e| internal("ai audit docx", e.to_string()))?
                }
                Format::Facts => plan.input.facts.to_json().into_bytes(),
            })
        })
        .await?;
        let bytes = match (format, String::from_utf8(bytes)) {
            (Format::Pdf, Ok(html)) => pdf(&html, &s.config).await?,
            (_, Ok(text)) => text.into_bytes(),
            (_, Err(e)) => e.into_bytes(),
        };
        let path = args.path.clone();
        blocking(move || {
            crate::crash::shared::write_atomic(&path, &bytes).map_err(|e| file_error(&path, e))
        })
        .await?;
        Ok(json!({ "path": args.path }))
    })
}
