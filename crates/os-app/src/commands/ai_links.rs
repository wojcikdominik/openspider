//! Interne Linkvorschläge (08 AI-090 bis AI-093); Ablauf in `os_ai::tasks::links`, Zeilen in
//! `os_store::ai::link_suggestions`.
//!
//! * `ai.linksPlan`: Einstellungen prüfen und für den nächsten Lauf dieses Fensters vormerken; ändert die Datei nicht.
//! * `ai.linksRun`: Kandidaten berechnen und Satz mit Ankertext vorschlagen lassen (Operation [`OP_LABEL`]). Einwilligung,
//!   Voranschlag, Budget und Protokoll wie bei jedem KI-Lauf.
//! * `ai.linksList`: Zeilen der Ansicht mit Filter, Gruppierung und Suche.
//! * `ai.linksSet`: Mindestpassung und Höchstzahlen; nie eine Anfrage.
//! * `ai.linksReview`: Vorschläge übernehmen, ablehnen, zurücksetzen.
//!
//! Der Export ist der Eintrag `AI Suggestions:AI Link Suggestions` von `export.bulk`.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_ai::catalog::TaskType;
use os_ai::run::lists::task_need;
use os_ai::tasks::links::run::{
    estimate as estimate_job, fields, has_vectors, run_blocking, segments, LinksError, LinksJob,
    PageLoader, SearchHooks, VectorChooser,
};
use os_ai::tasks::links::LinkSettings;
use os_analyze::semantic;
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::link_suggestions::{self as store, ViewRow};
use os_store::ai::suggestions::ReviewStatus;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_run::{job_error, own_crawl_running, precheck, preview_required, run_env};
use crate::dto::ai::{AiRunArgs, AiRunSelection};
use crate::dto::{CmdError, ErrorCode};
use crate::ops::ProgressSink;
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::runtime::sessions::SessionInfo;
use crate::{App, CallCtx, WindowId};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-links";
/// Bezeichnung der Paarsuche vor dem Voranschlag.
pub const SEARCH_OP_LABEL: &str = "op-ai-links-search";
/// Aufgabe in `AiRunArgs::tasks`, mit der der Voranschlag die Linkvorschläge meint.
pub const TASK: &str = "link-anchor";

/// Handler im KI-Katalog.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.linksRun").then_some(links_run as Handler)
}

const COMMANDS: &[(&str, Handler)] = &[
    ("ai.linksPlan", links_plan),
    ("ai.linksList", links_list),
    ("ai.linksSet", links_set),
    ("ai.linksReview", links_review),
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
struct Planned(Mutex<HashMap<WindowId, (PathBuf, LinkSettings)>>);

fn planned(app: &App, window: &WindowId, crawl: &Path) -> Option<LinkSettings> {
    let plans = app.ext::<Planned>();
    let plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
    plans
        .get(window)
        .filter(|(path, _)| path == crawl)
        .map(|(_, s)| s.clone())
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
                .map(|settings| super::ai_consent::TaskFields {
                    task: TaskType::LinkAnchor,
                    fields: fields(),
                    max_chars: u32::try_from(settings.max_source_chars).ok(),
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
        .map_err(|e| internal("ai links", e.to_string()))?
}

fn links_error(e: LinksError) -> CmdError {
    match e {
        LinksError::NoEmbeddings => {
            CmdError::new(ErrorCode::InvalidInput, "err-ai-links-no-embeddings")
        }
        LinksError::Settings(detail) => {
            CmdError::new(ErrorCode::InvalidInput, "err-ai-links-settings").with_detail(detail)
        }
        LinksError::Job(e) => job_error(e),
        LinksError::Cancelled => CmdError::new(ErrorCode::Cancelled, "err-cancelled"),
    }
}

fn setting_error(field: &str) -> CmdError {
    CmdError::invalid_input("err-ai-links-setting", field)
}

/// Verbindet die Paarsuche mit einer Operation. Danach ist der Umfang wieder unbekannt.
fn hooks(token: CancelToken, progress: ProgressSink) -> SearchHooks {
    SearchHooks {
        cancelled: Arc::new(move || token.is_cancelled()),
        progress: Arc::new(move |done, total| {
            if done < total {
                progress.report(done, Some(total));
            } else {
                progress.report(0, None);
            }
        }),
    }
}

/// Bricht die Operation ab, wenn niemand mehr auf sie wartet.
struct CancelOnDrop(App, String);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.ops().cancel(&self.1);
    }
}

fn job(s: &SessionInfo, settings: LinkSettings, confirmed: bool, retry_refusals: bool) -> LinksJob {
    let (config, linked) = (s.config.clone(), s.config.clone());
    LinksJob {
        crawl_path: s.path.clone(),
        config: (*s.config).clone(),
        vectors: s
            .config
            .embeddings
            .enabled
            .then(|| Arc::new(semantic::active_set) as VectorChooser),
        settings,
        loader: Arc::new(move |path: &Path| {
            os_engine::ai_input::load_pages(path, &config).map_err(|e| e.to_string())
        }) as PageLoader,
        linked_text: Arc::new(move |path: &Path, id| {
            os_engine::ai_input::linked_text(path, &linked, id).map_err(|e| e.to_string())
        }),
        confirmed,
        retry_refusals,
        search: SearchHooks::default(),
    }
}

/// Eine neuere Version kann Werte schreiben, die diese nicht kennt; dann gilt die Vorgabe.
fn parse_settings(json: Option<String>) -> Option<LinkSettings> {
    json.and_then(|json| serde_json::from_str(&json).ok())
}

/// Einstellungen des nächsten Laufs: die vorgemerkten, sonst die gespeicherten, sonst die Vorgaben.
async fn settings_for(
    app: &App,
    window: &WindowId,
    s: &SessionInfo,
) -> Result<LinkSettings, CmdError> {
    if let Some(settings) = planned(app, window, &s.path) {
        return Ok(settings);
    }
    Ok(app
        .read_pool()
        .run(s.key.clone(), |file, _| {
            Ok(parse_settings(store::settings(file.conn())?))
        })
        .await?
        .unwrap_or_default())
}

/// Zeile „Link-Ankertext“ des Kostenvoranschlags; nur für Aufträge, die die Linkvorschläge nennen.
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
        let settings = settings_for(&app, &ctx.window, &s).await?;
        let env = super::ai_models::estimate_env(&app, &s.config, |env| {
            vec![task_need(env, TaskType::LinkAnchor)]
        })
        .map_err(|e| internal("ai run env", e))?;
        let retry = args.selection == Some(AiRunSelection::Refusals);
        // Die Paarsuche dauert bei großen Crawls Minuten: eigene Operation mit Fortschritt und Abbruch.
        let (send, rows) = tokio::sync::oneshot::channel();
        let op = app
            .ops()
            .spawn(SEARCH_OP_LABEL, true, move |token, progress| {
                Box::pin(async move {
                    let rows = blocking(move || {
                        let mut job = job(&s, settings, false, retry);
                        job.search = hooks(token, progress);
                        estimate_job(&env, &job).map_err(links_error)
                    })
                    .await;
                    let end = rows.as_ref().map(|_| Value::Null).map_err(Clone::clone);
                    let _ = send.send(rows);
                    end
                })
            });
        let _cancel = CancelOnDrop(app.clone(), op.op_id);
        let rows = rows
            .await
            .map_err(|e| internal("ai.costEstimate", e.to_string()))??;
        Ok(rows
            .into_iter()
            .map(|r| (r.estimate, r.reasoning, Some(r.requests)))
            .collect())
    })
}

/// `ai.linksPlan` ([`LinkSettings`]) → `null`.
fn links_plan<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let settings: LinkSettings = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        if let Some(field) = settings.invalid_field() {
            return Err(setting_error(field));
        }
        app.ext::<Planned>()
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(ctx.window.clone(), (s.path, settings));
        Ok(Value::Null)
    })
}

/// Argumente von `ai.linksRun`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RunArgs {
    #[serde(flatten)]
    run: AiRunArgs,
    confirmed: bool,
}

/// `ai.linksRun` → Operation; Ergebnis `{runId, end, requests, pairs, statuses, commitErrors}`.
fn links_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: RunArgs = if args.is_null() {
            RunArgs::default()
        } else {
            parse_args(args)?
        };
        let s = writable_session(app, &ctx).await?;
        let settings = settings_for(app, &ctx.window, &s).await?;
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let retry = args.run.selection == Some(AiRunSelection::Refusals);
        let app2 = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, progress| {
            Box::pin(async move {
                let abort_path = s.path.clone();
                let cancel = token.on_cancel(move || os_ai::run::controls().abort(&abort_path));
                let search = hooks(token.clone(), progress);
                // Ohne Seitenvektoren gibt es keine Paare und nichts zu senden (AI-090).
                let probe = job(&s, LinkSettings::default(), false, false);
                let (env, ready) = blocking(move || {
                    let ready = has_vectors(&env, &probe).map_err(|e| store_error(&e))?;
                    Ok((env, ready))
                })
                .await?;
                let needs: Vec<_> = ready
                    .then(|| task_need(&env, TaskType::LinkAnchor))
                    .into_iter()
                    .collect();
                let prepared = super::ai_models::prepare(&app2, env, &needs, &s.path).await?;
                let (env, confirmed) = (prepared.env, args.confirmed && !prepared.new_prices);
                let outcome = blocking(move || {
                    let mut job = job(&s, settings, confirmed, retry);
                    job.search = search;
                    run_blocking(env, job).map_err(links_error)
                })
                .await?;
                drop(cancel);
                Ok(json!({
                    "runId": outcome.run_id,
                    "end": format!("{:?}", outcome.end),
                    "requests": outcome.requests,
                    "pairs": outcome.pairs,
                    "statuses": outcome.statuses,
                    "commitErrors": outcome.commit_errors,
                }))
            })
        });
        to_json(&handle)
    })
}

/// Filter der Ansicht (AI-092). Ohne Filter erscheinen alle Zeilen außer denen unter der Mindestpassung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Filter {
    Open,
    Accepted,
    Rejected,
    LowFit,
}

impl Filter {
    fn shows(filter: Option<Self>, row: &ViewRow) -> bool {
        match filter {
            None => !row.low_fit,
            Some(Self::Open) => row.review == ReviewStatus::Open && !row.low_fit,
            Some(Self::Accepted) => row.review == ReviewStatus::Accepted,
            Some(Self::Rejected) => row.review == ReviewStatus::Rejected,
            Some(Self::LowFit) => row.low_fit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Group {
    #[default]
    Target,
    Source,
}

/// Argumente von `ai.linksList`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ListArgs {
    filter: Option<Filter>,
    group: Group,
    search: String,
    offset: usize,
    limit: Option<usize>,
}

/// Ordnet nach Gruppen: die Gruppe mit dem besten Vorschlag zuerst, innerhalb bleibt die Reihenfolge nach Passung × Rang.
fn grouped(rows: Vec<ViewRow>, group: Group) -> Vec<ViewRow> {
    let mut order: HashMap<String, usize> = HashMap::new();
    let mut keyed: Vec<(usize, ViewRow)> = rows
        .into_iter()
        .map(|r| {
            let key = match group {
                Group::Target => &r.target_address,
                Group::Source => &r.source_address,
            };
            let next = order.len();
            (*order.entry(key.clone()).or_insert(next), r)
        })
        .collect();
    keyed.sort_by_key(|(n, _)| *n);
    keyed.into_iter().map(|(_, r)| r).collect()
}

fn row_json(r: &ViewRow) -> Value {
    json!({
        "id": r.id,
        "sourceAddress": r.source_address,
        "targetAddress": r.target_address,
        "anchor": r.anchor,
        "sentence": r.sentence,
        "similarity": r.similarity,
        "fit": r.fit,
        "sourceLinkScore": r.source_link_score,
        "targetLinkScore": r.target_link_score,
        "targetUniqueInlinks": r.target_unique_inlinks,
        "review": r.review.label(),
        "lowFit": r.low_fit,
        "model": r.model,
    })
}

/// `ai.linksList` → `{settings, available, segments, counts, statuses, total, rows}`; vor dem ersten Lauf `settings = null`.
/// `available = false`: Es gibt keine Embeddings, die Funktion steht nicht zur Verfügung (AI-090).
fn links_list<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ListArgs = if args.is_null() {
            ListArgs::default()
        } else {
            parse_args(args)?
        };
        let s = session(app, &ctx)?;
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let probe = job(&s, LinkSettings::default(), false, false);
        let available =
            blocking(move || has_vectors(&env, &probe).map_err(|e| store_error(&e))).await?;
        let config = s.config.clone();
        let (settings, segments, statuses, all) = app
            .read_pool()
            .run(s.key, move |file, _| {
                Ok((
                    parse_settings(store::settings(file.conn())?),
                    segments(file, &config)?,
                    store::status_counts(file.conn())?,
                    store::view(file.conn())?,
                ))
            })
            .await?;
        let count = |f| all.iter().filter(|r| Filter::shows(f, r)).count();
        let counts = json!({
            "all": count(None),
            "open": count(Some(Filter::Open)),
            "accepted": count(Some(Filter::Accepted)),
            "rejected": count(Some(Filter::Rejected)),
            "lowFit": count(Some(Filter::LowFit)),
        });
        let search = args.search.trim().to_lowercase();
        let rows: Vec<ViewRow> = all
            .into_iter()
            .filter(|r| Filter::shows(args.filter, r))
            .filter(|r| {
                [&r.source_address, &r.target_address, &r.anchor, &r.sentence]
                    .iter()
                    .any(|t| t.to_lowercase().contains(&search))
            })
            .collect();
        let total = rows.len();
        let limit = args.limit.unwrap_or(100).clamp(1, 1000);
        Ok(json!({
            "settings": settings,
            "available": available,
            "segments": segments,
            "counts": counts,
            "statuses": statuses,
            "total": total,
            "rows": grouped(rows, args.group)
                .iter()
                .skip(args.offset)
                .take(limit)
                .map(row_json)
                .collect::<Vec<_>>(),
        }))
    })
}

/// Argumente von `ai.linksSet`: Werte, die ohne neuen Lauf wirken.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetArgs {
    min_fit: f64,
    max_per_target: usize,
    max_per_source: usize,
}

/// `ai.linksSet` → `null`.
fn links_set<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: SetArgs = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        let invalid = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                let settings = LinkSettings {
                    min_fit: args.min_fit,
                    max_per_target: args.max_per_target,
                    max_per_source: args.max_per_source,
                    ..parse_settings(store::settings(conn)?).unwrap_or_default()
                };
                let invalid = settings.invalid_field();
                if invalid.is_none() {
                    store::set_settings(conn, &json!(settings).to_string())?;
                }
                Ok(invalid)
            })
            .await?;
        if let Some(field) = invalid {
            return Err(setting_error(field));
        }
        Ok(Value::Null)
    })
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Decision {
    Accept,
    Reject,
    Reset,
}

/// Argumente von `ai.linksReview`.
#[derive(Debug, Clone, Deserialize)]
struct ReviewArgs {
    ids: Vec<i64>,
    decision: Decision,
}

/// `ai.linksReview` → `{changed, overLimit}`.
fn links_review<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ReviewArgs = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        let to = match args.decision {
            Decision::Accept => ReviewStatus::Accepted,
            Decision::Reject => ReviewStatus::Rejected,
            Decision::Reset => ReviewStatus::Open,
        };
        let r = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                store::review(conn, &args.ids, to)
            })
            .await?;
        Ok(json!({ "changed": r.changed, "overLimit": r.over_limit }))
    })
}
