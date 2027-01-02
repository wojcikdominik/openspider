//! Embeddings in der App (04 INTEG-180 bis INTEG-185, INTEG-188; UI-044, UI-072).
//!
//! * `ai.semanticRun`: Seitenvektoren anfordern (Operation [`OP_LABEL`]) und danach den Teilschritt „Embeddings“ der Crawl-Analyse
//!   starten. Einwilligung, Voranschlag, Budget und Protokoll wie bei jedem KI-Lauf; Ablauf in `os_ai::embeddings::run`.
//! * `ai.semanticStatus`: Sätze der Datei, gewählter Satz, was fehlt.
//! * `ai.semanticSelect`: anderen Satz wählen; die Analyse rechnet neu, ohne Anfrage.
//! * `ai.semanticSearch`: Suche (genau eine Anfrage) bzw. Sicht „Zentroid“ (keine Anfrage).
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_ai::catalog::TaskType;
use os_ai::custom::EndpointExt;
use os_ai::embeddings::run::{
    address_changed, embed_query_blocking, estimate_embeddings, model_need,
    run_embeddings_blocking, sent_fields, source_need, EmbeddingJob, EmbeddingJobError,
    EmbeddingOutcome, InputContext, QueryError, Source,
};
use os_ai::run::JobConfirmation;
use os_analyze::defs::ColumnKind;
use os_analyze::semantic::{self, search};
use os_export::{ExportError, Format, TableWriter};
use os_model::ai::prompts::embedding_prompt;
use os_model::ai::AiStatus;
use os_model::config::{CUSTOM_PREFIX, PAGE_EMBEDDING_MAX_CHARS, PAGE_EMBEDDING_PROMPT};
use os_model::{AnalysisStep, CrawlConfig, FilterState, Value as Cell};
use os_store::ai::embeddings::{self as store, EmbeddingSource};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::ai_run::{job_error, own_crawl_running, precheck, preview_required, run_env};
use super::catalog::view_error;
use crate::dto::ai::AiRunArgs;
use crate::dto::{CmdError, DupPartner, DuplicatesArgs, DuplicatesResult, ErrorCode};
use crate::pool::CrawlKey;
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::runtime::sessions::SessionInfo;
use crate::{App, CallCtx, WindowId};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-embeddings";
/// Aufgabe in `AiRunArgs::tasks`, mit der Voranschlag und Lauf die Embeddings meinen.
pub const TASK: &str = os_ai::embeddings::TASK;

/// Handler im KI-Katalog.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.semanticRun").then_some(semantic_run as Handler)
}

const COMMANDS: &[(&str, &str, &str)] = &[
    ("ai.semanticStatus", "void", "JsonValue"),
    ("ai.semanticSelect", "JsonValue", "JsonValue"),
    ("ai.semanticSearch", "JsonValue", "JsonValue"),
];

/// Trägt die übrigen Commands ein.
pub fn register(r: &mut Registry) {
    for (name, args, ret) in COMMANDS {
        let handler: Handler = match *name {
            "ai.semanticStatus" => semantic_status,
            "ai.semanticSelect" => semantic_select,
            _ => semantic_search,
        };
        r.register(
            CommandMeta {
                name,
                args,
                ret,
                long_running: false,
            },
            handler,
        );
    }
}

/// Meldet Voranschlag und Datenfluss der Aufgabe `embedding` an (einmal je App, `ai_run::ensure_registered`).
pub(crate) fn register_sources(app: &App) {
    super::ai_cost::register_estimator(app, Arc::new(estimate));
    super::ai_consent::register_flow_source(
        app,
        Arc::new(|cfg: &CrawlConfig| {
            // Den Datenfluss eines eigenen Prompts nennt `ai_prompts::flows` mit dessen Anbieter und Modell.
            let own = cfg.embeddings.prompt_id() != PAGE_EMBEDDING_PROMPT;
            if !cfg.embeddings.enabled || own {
                return Vec::new();
            }
            vec![super::ai_consent::TaskFields {
                task: TaskType::Embedding,
                fields: sent_fields(),
                max_chars: u32::try_from(PAGE_EMBEDDING_MAX_CHARS).ok(),
            }]
        }),
    );
}

fn session(app: &App, ctx: &CallCtx) -> Result<SessionInfo, CmdError> {
    app.sessions()
        .current(&ctx.window)
        .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))
}

fn embedding_error(e: EmbeddingJobError) -> CmdError {
    let detail = e.to_string();
    let invalid = |key: &'static str| CmdError::new(ErrorCode::InvalidInput, key);
    match e {
        EmbeddingJobError::Disabled => invalid("err-embeddings-disabled"),
        EmbeddingJobError::UnknownPrompt(id) => {
            invalid("err-embeddings-prompt").with_arg("prompt", id)
        }
        EmbeddingJobError::UnusablePrompt { name, issue } => {
            invalid("err-embeddings-prompt-unusable")
                .with_arg("prompt", name)
                .with_arg("de", issue.message_de())
                .with_arg("en", issue.message_en())
        }
        EmbeddingJobError::MissingText(keys) => {
            invalid("err-embeddings-text").with_arg("settings", keys)
        }
        EmbeddingJobError::InvalidRule { key, .. } => {
            invalid("err-embeddings-rule").with_arg("key", key)
        }
        EmbeddingJobError::Job(e) => return job_error(e),
    }
    .with_detail(detail)
}

fn job(s: &SessionInfo, args: &AiRunArgs, confirmation: JobConfirmation) -> EmbeddingJob {
    EmbeddingJob {
        crawl_path: s.path.clone(),
        config: (*s.config).clone(),
        texts: os_engine::ai_input::page_text_reader(),
        pages: Some(os_engine::prompt_input::reader()),
        confirmation,
        selection: super::ai_run::selection_of(args),
    }
}

/// Zeile „Embeddings“ des Kostenvoranschlags; nur für Aufträge, die `embedding` nennen. „KI-Analyse starten“ sendet die Fragen und
/// Vorschläge und rechnet deshalb keine Embeddings ein.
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
        let env = super::ai_models::estimate_env(&app, &s.config, |env| {
            model_need(env, &s.config).into_iter().collect()
        })
        .map_err(|e| internal("ai run env", e))?;
        let job = job(&s, &args, JobConfirmation::Unconfirmed);
        let row = tokio::task::spawn_blocking(move || estimate_embeddings(&env, &job))
            .await
            .map_err(|e| internal("ai embeddings", e.to_string()))?
            .map_err(embedding_error)?;
        Ok(vec![(row.estimate, row.reasoning, Some(row.requests))])
    })
}

/// Argumente von `ai.semanticRun`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RunArgs {
    #[serde(flatten)]
    run: AiRunArgs,
    confirmed: bool,
}

/// Schreibende KI-Aktion auf der Datei des Fensters: Schalter an, nicht unterbrochen, nicht fremd geführt, kein eigener Crawl.
pub(super) async fn writable_session(app: &App, ctx: &CallCtx) -> Result<SessionInfo, CmdError> {
    preview_required(app)?;
    super::ai_run::ensure_registered(app);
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

/// Startet den Teilschritt „Embeddings“ der Crawl-Analyse im Fenster des Aufrufs.
async fn analyse(app: &App, ctx: CallCtx) -> CmdResult {
    app.dispatch(
        ctx,
        "analysis.start",
        json!({ "steps": [AnalysisStep::Embeddings.as_str()] }),
    )
    .await
}

/// Ein beendeter Lauf, nach dem keine Seite einen Vektor hat und keine Anfrage hinausging, sagt warum.
fn nothing_sent(outcome: &EmbeddingOutcome) -> Option<Value> {
    let done = outcome.requests > 0
        || outcome.vectors > 0
        || !outcome.commit_errors.is_empty()
        || outcome.end != os_ai::decisions::exec::RunEnd::Completed
        || outcome.statuses.keys().any(|s| s.starts_with("Success"));
    if done {
        return None;
    }
    let most = outcome.statuses.iter().max_by_key(|(_, n)| **n);
    Some(match most {
        Some((status, n)) => json!({
            "de": format!("Es ging keine Anfrage hinaus. Häufigster Status der Seiten: {status} ({n})."),
            "en": format!("No request was sent. Most frequent status of the pages: {status} ({n})."),
        }),
        None => json!({
            "de": "Es ging keine Anfrage hinaus: Der Crawl enthält keine HTML-Seite, für die es einen Vektor geben kann.",
            "en": "No request was sent: the crawl has no HTML page that can have a vector.",
        }),
    })
}

/// `ai.semanticRun` → Operation; Ergebnis `{runId, end, requests, vectors, statuses, notices, commitErrors, analysis}`.
fn semantic_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: RunArgs = if args.is_null() {
            RunArgs::default()
        } else {
            parse_args(args)?
        };
        let s = writable_session(app, &ctx).await?;
        os_ai::embeddings::run::check(&s.config).map_err(embedding_error)?;
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let confirmation = if args.confirmed {
            JobConfirmation::Confirmed
        } else {
            JobConfirmation::Unconfirmed
        };
        let mut job = job(&s, &args.run, confirmation);
        let app2 = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let abort_path = s.path.clone();
                let cancel = token.on_cancel(move || os_ai::run::controls().abort(&abort_path));
                let needs: Vec<_> = model_need(&env, &job.config).into_iter().collect();
                let prepared = super::ai_models::prepare(&app2, env, &needs, &s.path).await?;
                if prepared.new_prices {
                    job.confirmation = JobConfirmation::Unconfirmed;
                }
                let env = prepared.env;
                let outcome =
                    tokio::task::spawn_blocking(move || run_embeddings_blocking(env, job))
                        .await
                        .map_err(|e| internal("ai embeddings", e.to_string()))?
                        .map_err(embedding_error)?;
                drop(cancel);
                // Auch ohne neue Vektoren: Ein Modellwechsel zurück braucht nur die Rechnung.
                let completed = outcome.end == os_ai::decisions::exec::RunEnd::Completed;
                let analysis = if completed
                    && app2
                        .sessions()
                        .current(&ctx.window)
                        .is_some_and(|now| now.key == s.key)
                {
                    analyse(&app2, ctx).await.ok()
                } else {
                    None
                };
                let mut notices: Vec<Value> = outcome
                    .notices
                    .iter()
                    .map(|n| json!({ "de": n.message_de(), "en": n.message_en() }))
                    .collect();
                notices.extend(nothing_sent(&outcome));
                Ok(json!({
                    "runId": outcome.run_id,
                    "end": format!("{:?}", outcome.end),
                    "requests": outcome.requests,
                    "vectors": outcome.vectors,
                    "statuses": outcome.statuses,
                    "notices": notices,
                    "commitErrors": outcome
                        .commit_errors
                        .iter()
                        .map(super::ai_prompts::loss_json)
                        .collect::<Vec<_>>(),
                    "analysis": analysis,
                }))
            })
        });
        to_json(&handle)
    })
}

/// Ein Embedding-Satz der Datei.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetView {
    pub prompt_id: String,
    pub prompt_version: String,
    /// Name eines eigenen Prompts; `null` beim mitgelieferten.
    #[serde(default)]
    pub prompt_name: Option<String>,
    pub provider: String,
    pub model: String,
    pub dimensions: u32,
    #[serde(default)]
    pub vectors: u64,
    #[serde(default)]
    pub selected: bool,
}

impl SetView {
    fn of(set: &store::StoredSet, cfg: &CrawlConfig, active: Option<&EmbeddingSource>) -> Self {
        let s = &set.source;
        Self {
            prompt_id: s.prompt_id.clone(),
            prompt_version: s.prompt_version.clone(),
            prompt_name: embedding_prompt(cfg, &s.prompt_id).map(|p| p.display_name),
            provider: s.provider.clone(),
            model: s.model.clone(),
            dimensions: s.dimensions,
            vectors: set.vectors,
            selected: active == Some(s),
        }
    }
    /// Wählbare Sätze der Datei: der mitgelieferte Prompt und die eigenen in ihrem heutigen Stand (INTEG-188).
    pub(super) fn all(
        conn: &store::Connection,
        cfg: &CrawlConfig,
        active: Option<&EmbeddingSource>,
    ) -> Result<Vec<Self>, os_store::StoreError> {
        let sets = store::current_sets(conn, cfg)?;
        Ok(sets.iter().map(|s| Self::of(s, cfg, active)).collect())
    }
    pub(super) fn source(&self) -> EmbeddingSource {
        EmbeddingSource {
            prompt_id: self.prompt_id.clone(),
            prompt_version: self.prompt_version.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            dimensions: self.dimensions,
        }
    }
}

/// `ai.semanticStatus` → `{enabled, missing, sets, statuses, similarState, relevanceState, addressChanged,
/// approximateAbove, minScore}`. `missing`: fehlende
/// Voraussetzung (`embeddings.enabled`, Speicher-Einstellungen, `embeddings.vectors`) oder `null`.
fn semantic_status<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let Some(s) = app.sessions().current(&ctx.window) else {
            return to_json(
                &json!({ "enabled": false, "missing": null, "sets": [], "statuses": {}, "similarState": null, "relevanceState": null, "addressChanged": false, "approximateAbove": null, "minScore": search::DEFAULT_MIN_SCORE }),
            );
        };
        let cfg = s.config.clone();
        let endpoints = app.settings_snapshot().ai_app.custom_endpoints.clone();
        let view = app
            .read_pool()
            .run_snapshot(s.key.clone(), move |file, _| {
                let active = semantic::active_set(file.conn(), &cfg)?;
                let sets = SetView::all(file.conn(), &cfg, active.as_ref())?;
                let missing = if cfg.embeddings.enabled {
                    semantic::missing_prerequisite(file, &cfg)?
                } else {
                    Some("embeddings.enabled".to_string())
                };
                let state = |filter: &str| {
                    os_analyze::views::state_of(file, &cfg, "Content", filter)
                        .map(|s| s.as_str().to_string())
                        .ok()
                };
                let address_changed = match &active {
                    Some(source) => {
                        let origin = endpoints
                            .iter()
                            .find(|e| e.provider_id() == source.provider)
                            .map(EndpointExt::origin);
                        // Ein gelöschter Endpunkt hat keine Adresse, die sich geändert haben könnte.
                        (origin.is_some() || !source.provider.starts_with(CUSTOM_PREFIX))
                            && !InputContext::new(
                                &source.provider,
                                &source.model,
                                origin.as_deref(),
                            )
                            .matches(file.conn(), source)?
                    }
                    None => false,
                };
                let approximate =
                    semantic::stored_is_approximate(file, &semantic::result_prompt(file, &cfg)?)?;
                Ok(json!({
                    "enabled": cfg.embeddings.enabled,
                    "addressChanged": address_changed,
                    "approximateAbove": approximate.then_some(semantic::EXACT_LIMIT),
                    "missing": missing,
                    "sets": sets,
                    "statuses": store::status_counts(file.conn())?,
                    "similarState": state(os_analyze::tabs::content::SIMILAR_FILTER),
                    "relevanceState": state(os_analyze::tabs::content::LOW_RELEVANCE_FILTER),
                    "minScore": search::DEFAULT_MIN_SCORE,
                }))
            })
            .await?;
        to_json(&view)
    })
}

/// `ai.semanticSelect` (ein Satz aus `ai.semanticStatus`) → Operation der Analyse. Keine Anfrage an einen Anbieter (INTEG-188).
fn semantic_select<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let set: SetView = parse_args(args)?;
        let s = writable_session(app, &ctx).await?;
        let choice = s.config.embedding_choice();
        let source = set.source();
        let cfg = s.config.clone();
        let known = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                if !store::current_sets(conn, &cfg)?
                    .iter()
                    .any(|s| s.source == source)
                {
                    return Ok(false);
                }
                store::select(conn, &choice, &source)?;
                store::mark_analysis_stale(conn)?;
                Ok(true)
            })
            .await?;
        if !known {
            return Err(CmdError::invalid_input("err-embeddings-set", "model"));
        }
        analyse(app, ctx).await
    })
}

/// Argumente von `ai.semanticSearch`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SearchArgs {
    /// `query` (Standard), `nearest` oder `farthest` (Sicht „Zentroid“).
    view: Option<String>,
    query: String,
    min_score: Option<f64>,
    limit: Option<usize>,
    confirmed: bool,
}

/// Zuletzt gezeigte Trefferliste eines Fensters, Grundlage des Exports (OUT-025).
#[derive(Debug, Clone)]
pub(crate) struct LastSearch {
    crawl: CrawlKey,
    /// `None` in der Sicht „Zentroid“.
    query: Option<String>,
    model: String,
    hits: Vec<search::Hit>,
}

#[derive(Default)]
struct LastSearches(Mutex<HashMap<WindowId, LastSearch>>);

impl LastSearches {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<WindowId, LastSearch>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn remember(app: &App, window: &WindowId, search: LastSearch) {
    app.ext::<LastSearches>()
        .lock()
        .insert(window.clone(), search);
}

/// Die letzte Trefferliste dieses Fensters zu diesem Crawl.
pub(crate) fn last_search(app: &App, window: &WindowId, crawl: &CrawlKey) -> Option<LastSearch> {
    let all = app.ext::<LastSearches>();
    let found = all.lock().get(window).cloned();
    found.filter(|s| &s.crawl == crawl)
}

impl LastSearch {
    /// Spalten nach OUT-025; die Werte so genau wie in den übrigen Exporten.
    pub(crate) fn write(&self, out: &mut dyn TableWriter) -> Result<(), ExportError> {
        const SCORE: ColumnKind = ColumnKind::Float { decimals: 9 };
        let score = |h: &search::Hit| Cell::Float(h.score);
        let Some(query) = &self.query else {
            out.header(&["Address".into(), "Semantic Relevance Score".into()])?;
            for h in &self.hits {
                out.row(
                    &[ColumnKind::Url, SCORE],
                    &[Cell::Text(h.address.clone()), score(h)],
                )?;
            }
            return Ok(());
        };
        out.header(&["Query", "Rank", "Address", "Score", "Embedding Model"].map(String::from))?;
        // Eine Anfrage kann mit einem Zeichen beginnen, das eine Tabellenkalkulation als Formel läse (OUT-016).
        let formula = query.starts_with(['=', '+', '-', '@', '\t', '\r']);
        let query = if formula && out.format() == Some(Format::Csv) {
            format!("'{query}")
        } else {
            query.clone()
        };
        for (rank, h) in (1..).zip(&self.hits) {
            out.row(
                &[
                    ColumnKind::Text,
                    ColumnKind::Int,
                    ColumnKind::Url,
                    SCORE,
                    ColumnKind::Text,
                ],
                &[
                    Cell::Text(query.clone()),
                    Cell::Int(rank),
                    Cell::Text(h.address.clone()),
                    score(h),
                    Cell::Text(self.model.clone()),
                ],
            )?;
        }
        Ok(())
    }
}

fn hits_json(hits: &search::Hits, source: Option<&EmbeddingSource>, cost: u64) -> Value {
    json!({
        "hits": hits.hits.iter().map(|h| json!({
            "urlId": h.url_id, "address": h.address, "title": h.title, "score": h.score,
        })).collect::<Vec<_>>(),
        "total": hits.total,
        "searched": hits.searched,
        "model": source.map(|s| format!("{}/{}", s.provider, s.model)),
        "costMicroUsd": cost,
    })
}

/// `ai.semanticSearch` → `{hits, total, searched, model, costMicroUsd}`.
fn semantic_search<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        super::ai_run::ensure_registered(app);
        let args: SearchArgs = parse_args(args)?;
        let s = session(app, &ctx)?;
        let limit = args.limit.unwrap_or(search::DEFAULT_LIMIT).clamp(1, 1000);
        let min_score = args.min_score.unwrap_or(search::DEFAULT_MIN_SCORE);
        if !(0.0..=1.0).contains(&min_score) {
            return Err(CmdError::invalid_input(
                "err-embeddings-min-score",
                "minScore",
            ));
        }
        let cfg = s.config.clone();
        if let Some(view @ ("nearest" | "farthest")) = args.view.as_deref() {
            let farthest = view == "farthest";
            let hits = app
                .read_pool()
                .run_snapshot(s.key.clone(), move |file, _| {
                    let filter = os_analyze::tabs::content::LOW_RELEVANCE_FILTER;
                    let ready = matches!(
                        os_analyze::views::state_of(file, &cfg, "Content", filter),
                        Ok(FilterState::Ready)
                    );
                    if !ready {
                        return Ok(None);
                    }
                    let prompt = semantic::result_prompt(file, &cfg)?;
                    search::by_centroid(file.conn(), &prompt, farthest, limit)
                        .map(Some)
                        .map_err(|e| os_store::StoreError::InvalidInput(e.to_string()))
                })
                .await?
                .ok_or_else(|| {
                    CmdError::new(ErrorCode::Unsupported, "err-embeddings-no-relevance")
                })?;
            let view = hits_json(&hits, None, 0);
            let last = LastSearch {
                crawl: s.key,
                query: None,
                model: String::new(),
                hits: hits.hits,
            };
            remember(app, &ctx.window, last);
            return to_json(&view);
        }
        if args.query.trim().is_empty() {
            return Err(CmdError::invalid_input("err-embeddings-query", "query"));
        }
        let s = writable_session(app, &ctx).await?;
        // Maßgeblich sind die Regeln zum Zeitpunkt der Abfrage (INTEG-184, Klarstellung 23.12.2026).
        let cfg = s.config.clone();
        let found = app
            .read_pool()
            .run_snapshot(s.key.clone(), move |file, cancel| {
                let Some(source) = semantic::active_set(file.conn(), &cfg)? else {
                    return Ok(None);
                };
                let scope = match search::Scope::of(file, &cfg, cancel) {
                    Ok(scope) => scope,
                    Err(e) => return Ok(Some((source, Err(e)))),
                };
                let ready = scope.is_searchable(file.conn(), &source);
                Ok(Some((source, ready.map(|ready| (scope, ready)))))
            })
            .await?;
        let (source, scope) = found
            .ok_or_else(|| CmdError::new(ErrorCode::Unsupported, "err-embeddings-no-vectors"))?;
        let (scope, searchable) = scope.map_err(scope_error)?;
        let mut env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let mut confirmed = args.confirmed;
        // Ohne aktuellen Vektor geht keine Anfrage hinaus, also auch kein Abruf der Modellliste (08 AI-011).
        if searchable {
            let prepared = super::ai_models::loader(app)
                .prepare(env, &[source_need(&source)])
                .await;
            confirmed &= !prepared.new_prices;
            env = prepared.env;
        }
        let (path, config, set) = (s.path.clone(), (*s.config).clone(), source.clone());
        let query = args.query;
        let asked = query.trim().to_string();
        let found = tokio::task::spawn_blocking(move || {
            // Zuerst die Adresse: Sie ist der genauere Grund, warum kein Vektor aktuell ist.
            if !searchable {
                return Err(match address_changed(&env, &path, &set) {
                    Ok(true) => query_error(QueryError::Outdated),
                    Ok(false) => CmdError::new(ErrorCode::Stale, "err-embeddings-no-current"),
                    Err(e) => query_error(e),
                });
            }
            embed_query_blocking(env, path, config, set, query, confirmed).map_err(query_error)
        })
        .await
        .map_err(|e| internal("ai embeddings", e.to_string()))??;
        let set = source.clone();
        let cost = found.cost.0;
        let hits = app
            .read_pool()
            .run(s.key.clone(), move |file, cancel| {
                let query = &found.vector;
                search::search_in(file.conn(), &scope, &set, query, min_score, limit, cancel)
                    .map_err(|e| os_store::StoreError::InvalidInput(e.to_string()))
            })
            .await?;
        let view = hits_json(&hits, Some(&source), cost);
        let last = LastSearch {
            crawl: s.key,
            query: Some(asked),
            model: format!("{}/{}", source.provider, source.model),
            hits: hits.hits,
        };
        remember(app, &ctx.window, last);
        to_json(&view)
    })
}

fn scope_error(e: semantic::SemanticError) -> CmdError {
    let detail = e.to_string();
    match e {
        semantic::SemanticError::Store(e) => store_error(&e),
        semantic::SemanticError::InvalidRule { key, .. } => {
            CmdError::new(ErrorCode::InvalidInput, "err-embeddings-rule")
                .with_arg("key", key)
                .with_detail(detail)
        }
        _ => internal("ai embeddings", detail),
    }
}

fn query_error(e: QueryError) -> CmdError {
    match e {
        QueryError::Job(e) => job_error(e),
        QueryError::NeedsConfirmation(cost) => {
            CmdError::new(ErrorCode::InvalidInput, "err-embeddings-confirm")
                .with_arg("costMicroUsd", cost.map(|c| c.0))
        }
        QueryError::Outdated => CmdError::new(ErrorCode::Stale, "err-embeddings-address"),
        QueryError::Status(AiStatus::PendingConsent) => {
            CmdError::new(ErrorCode::Permission, "err-embeddings-consent")
        }
        QueryError::Status(AiStatus::MissingApiKey) => {
            CmdError::new(ErrorCode::Unsupported, "err-embeddings-no-provider")
        }
        QueryError::Status(status) => {
            CmdError::new(ErrorCode::Unsupported, "err-embeddings-status")
                .with_arg("status", status.to_string())
                .with_detail(status.to_string())
        }
    }
}

/// `detail.duplicates` mit `kind = semantic` (INTEG-183, UI-044): gespeicherte Partner und der gesendete Text der URL.
pub(crate) async fn duplicates(app: &App, s: SessionInfo, a: DuplicatesArgs) -> CmdResult {
    let offset = a.offset.unwrap_or(0);
    let limit = u64::from(a.limit.unwrap_or(100).clamp(1, 500));
    let redaction =
        os_ai::policy::RedactionSettings::from_app_settings(&app.settings_snapshot().ai_app)
            .map_err(|e| internal("ai redaction", e.to_string()))?;
    let (cfg, path) = (s.config.clone(), s.path.clone());
    app.read_pool()
        .run_snapshot(s.key.clone(), move |file, _| {
            Ok((|| {
                crate::source::ensure_url(
                    os_store::queries::url_by_id(file.conn(), os_model::UrlId(a.url_id))
                        .map_err(|e| store_error(&e))?
                        .is_some(),
                )?;
                match os_analyze::views::state_of(
                    file,
                    &cfg,
                    "Content",
                    os_analyze::tabs::content::SIMILAR_FILTER,
                )
                .map_err(view_error)?
                {
                    FilterState::Ready => {}
                    FilterState::NeedsConfig(key) => {
                        return Err(crate::source::unavailable(&key));
                    }
                    _ => {
                        return Err(CmdError::new(
                            ErrorCode::Unsupported,
                            "err-detail-unavailable",
                        )
                        .with_arg("state", json!({"code": "NEEDS_CRAWL_ANALYSIS"})));
                    }
                }
                let params = json!({"filter": "Semantic"});
                let ids = [os_model::UrlId(a.url_id)];
                let rows = os_analyze::tabs::duplicates::detail_rows(
                    file,
                    &cfg,
                    &os_analyze::details::DetailReq {
                        url_ids: &ids,
                        params: &params,
                        sort: &[],
                        offset,
                        limit,
                    },
                )
                .map_err(view_error)?;
                let mut partners = Vec::with_capacity(rows.rows.len());
                for row in &rows.rows {
                    let (os_model::Value::Text(address), os_model::Value::Float(score)) =
                        (&row[0], &row[1])
                    else {
                        continue;
                    };
                    let url_id =
                        os_store::queries::detail_ext::url_id_by_address(file.conn(), address)
                            .map_err(|e| store_error(&e))?
                            .ok_or_else(|| {
                                CmdError::new(ErrorCode::NotFound, "err-url-not-found")
                            })?;
                    partners.push(DupPartner {
                        url_id,
                        address: address.clone(),
                        similarity: Some(*score),
                        match_type: Some("Semantic".into()),
                        text: None,
                        diff: None,
                    });
                }
                let similar = os_analyze::tabs::duplicates::similar_count(file, &cfg, a.url_id)
                    .map_err(view_error)?;
                let source =
                    semantic::active_set(file.conn(), &cfg).map_err(|e| store_error(&e))?;
                let stored = match &source {
                    Some(source) => store::sent_text(file.conn(), source, a.url_id)
                        .map_err(|e| store_error(&e))?,
                    None => None,
                };
                // Der Text wird nicht gespeichert, sondern wie beim Senden aufbereitet und am Hash geprüft: Gezeigt wird nur,
                // was byte-gleich gesendet wurde.
                let redactor = os_ai::policy::Redactor::new(redaction);
                let today = source.as_ref().and_then(|source| {
                    let origin = Source::find(&cfg, &source.prompt_id).ok()?;
                    let job = EmbeddingJob {
                        crawl_path: path,
                        config: (*cfg).clone(),
                        texts: os_engine::ai_input::page_text_reader(),
                        pages: Some(os_engine::prompt_input::reader()),
                        confirmation: JobConfirmation::Unconfirmed,
                        selection: Default::default(),
                    };
                    let texts = origin.texts(&job, &redactor, &[a.url_id]).ok()?;
                    texts.into_iter().find_map(|(_, text)| text.ok())
                });
                let matching = stored
                    .as_ref()
                    .zip(today)
                    .filter(|((hash, _), today)| store::text_hash(hash) == today.hash)
                    .map(|(_, today)| today);
                let end = offset.saturating_add(partners.len() as u64);
                to_json(&DuplicatesResult {
                    total: Some(rows.total),
                    next_offset: (end < rows.total && !partners.is_empty()).then_some(end),
                    partners,
                    truncated_chars: matching
                        .as_ref()
                        .filter(|t| t.sent.truncated)
                        .map(|t| t.sent.chars),
                    text_outdated: (stored.is_some() && matching.is_none()).then_some(true),
                    text: matching.map(|t| t.text),
                    similar_total: Some(similar),
                })
            })())
        })
        .await?
}
