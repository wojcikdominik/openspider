//! Eigene KI-Prompts in der App (04 INTEG-162, -163, -164, -166, -172, -173).
//!
//! * `ai.promptsList` (void → [`PromptsView`]): Prompts der Konfiguration des Fensters mit Befunden, Stand und Statuszahlen, dazu die
//!   Auswahllisten des Editors.
//! * `ai.promptsCheck` (`{"prompts": [..], "config": {..}}` → [`DraftView`]): prüft einen Entwurf, ohne zu speichern. `config` ist
//!   die Konfiguration im Entwurf (Extraktoren, „HTML speichern“); ohne sie gilt die des Fensters. Gespeichert wird wie jede
//!   Einstellung über `config.set` (`ai.prompts`).
//! * `ai.promptsRun` (`AiRunArgs` und `confirmed`, Operation [`OP_LABEL`]): `tasks` leer oder `prompt` = alle eingeschalteten Prompts,
//!   `prompt:<id>` = dieser. Wartet der KI-Teil des laufenden Crawls auf die Kostenbestätigung, ist ein bestätigter Auftrag die
//!   Antwort darauf (wie bei `ai.decisionsRun`).
//!
//! Kostenvoranschlag: `ai.costEstimate` mit denselben `tasks`; ohne eine Angabe `prompt…` enthält er keine Prompts, weil „KI-Analyse
//! starten“ sie nicht sendet. Während eines Crawls laufen Prompts über die KI-Warteschlange (`os_ai::run::queue`).
use std::collections::BTreeMap;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::Selection;
use os_ai::policy::{FieldSet, InputField, TaskDataFlow};
use os_ai::run::dataflow::with_recipient;
use os_ai::run::job::RunNotice;
use os_ai::run::loss::RunLoss;
use os_ai::run::JobConfirmation;
use os_ai::tasks::prompts::run::{
    estimate_prompts_with, run_prompts_blocking, PromptsError, PromptsJob, PromptsOutcome,
};
use os_ai::tasks::prompts::{
    active_prompts, endpoint_of, input, task_of, PromptNotice, SELECT_PREFIX, TASK_CHAT,
};
use os_model::ai::hook::RunImages;
use os_model::ai::prompts::{
    embedding_prompt, extractor_names, prompt_categories, provider_label, read_prompts, PromptDef,
    PromptEntry, PromptIssue, UrlDetail, DEFAULT_CONTENT_CHARS, MAX_PROMPTS, PLACEHOLDERS,
};
use os_model::config::AiAppSettings;
use os_model::CrawlConfig;
use os_store::ai::prompt_results as store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::ai_run::{job_error, own_crawl_running, precheck, preview_required, run_env};
use crate::dto::ai::AiRunArgs;
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, to_json};
use crate::runtime::sessions::SessionInfo;
use crate::{App, CallCtx};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-prompts";

/// Handler im KI-Katalog.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.promptsList").then_some(prompts_list as Handler)
}

/// Trägt die übrigen Commands ein.
pub fn register(r: &mut Registry) {
    let mut add = |name, args, long_running, handler: Handler| {
        r.register(
            CommandMeta {
                name,
                args,
                ret: "JsonValue",
                long_running,
            },
            handler,
        );
    };
    add("ai.promptsCheck", "JsonValue", false, prompts_check);
    add("ai.promptsRun", "AiRunArgs", true, prompts_run);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueView {
    pub code: &'static str,
    /// Feld des Prompts; leer = der ganze Eintrag.
    pub field: &'static str,
    pub value: String,
    /// Der Prompt läuft nicht, solange der Befund besteht.
    pub blocking: bool,
    pub de: String,
    pub en: String,
}

impl From<&PromptIssue> for IssueView {
    fn from(i: &PromptIssue) -> Self {
        Self {
            code: i.code(),
            field: i.field(),
            value: i.value(),
            blocking: i.blocks(),
            de: i.message_de(),
            en: i.message_en(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptView {
    pub id: String,
    pub display_name: String,
    pub enabled: bool,
    pub runnable: bool,
    /// Name der Ergebnisspalte und des Filters im Tab „AI“ (INTEG-174); `null` = der Prompt hat keine.
    pub column: Option<&'static str>,
    /// Stand der Ergebnisse (`ai_prompt_results.prompt_version`).
    pub version: Option<String>,
    /// Wirksame Inhaltsbegrenzung; `null` = ungekürzt.
    pub content_limit: Option<usize>,
    pub issues: Vec<IssueView>,
    /// Einträge der geöffneten Crawl-Datei je Status.
    pub statuses: BTreeMap<String, u64>,
}

impl PromptView {
    fn of(e: &PromptEntry) -> Self {
        Self {
            id: e.id.clone(),
            display_name: e.display_name.clone(),
            enabled: e.enabled(),
            runnable: e.runnable().is_some(),
            column: None,
            version: e.def.as_ref().map(store::version_of),
            content_limit: e.def.as_ref().and_then(PromptDef::content_limit),
            issues: e.issues.iter().map(IssueView::from).collect(),
            statuses: BTreeMap::new(),
        }
    }
}

/// Prompts mit ihren Befunden und Spaltennamen; `cfg` enthält sie als `ai.prompts`.
fn views(app: &App, cfg: &CrawlConfig) -> Vec<PromptView> {
    let columns: BTreeMap<String, &'static str> = os_analyze::tabs::ai::prompt_columns(cfg)
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();
    let mut out: Vec<PromptView> = read_prompts(cfg, &cfg.ai.prompts)
        .iter()
        .map(|entry| {
            let mut view = PromptView::of(entry);
            let model = entry.def.as_ref();
            view.issues
                .extend(model.and_then(|def| super::ai_prompt_library::model_issue(app, def)));
            view
        })
        .collect();
    for p in &mut out {
        p.column = columns.get(&p.id).copied();
    }
    out
}

/// Antwort von `ai.promptsCheck`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftView {
    pub prompts: Vec<PromptView>,
    pub placeholders: Vec<String>,
    pub extractors: Vec<String>,
}

/// Antwort von `ai.promptsList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptsView {
    pub prompts: Vec<PromptView>,
    pub max_prompts: usize,
    pub default_content_chars: u32,
    /// Anbieter → Kategorien in der Reihenfolge des Dropdowns.
    pub categories: BTreeMap<String, Vec<&'static str>>,
    /// Anzeigenamen der Anbieter, auch der eigenen Endpunkte.
    pub provider_names: BTreeMap<String, String>,
    pub url_details: Vec<&'static str>,
    /// Platzhalter mit Klammern.
    pub placeholders: Vec<String>,
    pub extractors: Vec<String>,
}

fn category_lists(settings: &AiAppSettings) -> BTreeMap<String, Vec<&'static str>> {
    os_ai::run::env::PROVIDERS
        .iter()
        .map(|p| p.to_string())
        .chain(settings.custom_endpoints.iter().map(|e| e.provider_id()))
        .map(|p| {
            let names = prompt_categories(&p).iter().map(|c| c.as_str()).collect();
            (p, names)
        })
        .collect()
}

fn provider_names(settings: &AiAppSettings) -> BTreeMap<String, String> {
    let fixed = os_ai::run::env::PROVIDERS
        .iter()
        .map(|p| (p.to_string(), provider_label(p).to_string()));
    let own = settings
        .custom_endpoints
        .iter()
        .map(|e| (e.provider_id(), e.name.clone()));
    fixed.chain(own).collect()
}

fn placeholder_list(extractors: &[String]) -> Vec<String> {
    let fixed = PLACEHOLDERS.iter().map(|(n, _)| format!("{{{{{n}}}}}"));
    let own = extractors.iter().map(|n| format!("{{{{extraction:{n}}}}}"));
    fixed.chain(own).collect()
}

fn prompts_list<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let cfg = super::ai_settings::window_config(app, &ctx).await?;
        let mut prompts = views(app, &cfg);
        if let Some(s) = app.sessions().current(&ctx.window) {
            prompts = app
                .read_pool()
                .run(s.key.clone(), move |file, _| {
                    for p in &mut prompts {
                        if let Some(version) = &p.version {
                            p.statuses = store::status_counts(file.conn(), &p.id, version)?;
                        }
                    }
                    Ok(prompts)
                })
                .await?;
        }
        let extractors = extractor_names(&cfg);
        let settings = app.settings_snapshot().ai_app;
        to_json(&PromptsView {
            prompts,
            max_prompts: MAX_PROMPTS,
            default_content_chars: DEFAULT_CONTENT_CHARS,
            categories: category_lists(&settings),
            provider_names: provider_names(&settings),
            url_details: UrlDetail::ALL.iter().map(|d| d.label()).collect(),
            placeholders: placeholder_list(&extractors),
            extractors,
        })
    })
}

#[derive(Debug, Deserialize)]
struct CheckArgs {
    prompts: Vec<Value>,
    config: Option<CrawlConfig>,
}

fn prompts_check<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: CheckArgs = parse_args(args)?;
        if args.prompts.len() > MAX_PROMPTS {
            return Err(
                CmdError::invalid_input("err-ai-prompts-limit", "ai.prompts")
                    .with_arg("max", MAX_PROMPTS.to_string()),
            );
        }
        let mut cfg = match args.config {
            Some(draft) => draft,
            None => super::ai_settings::window_config(app, &ctx).await?,
        };
        cfg.ai.prompts = args.prompts;
        let extractors = extractor_names(&cfg);
        to_json(&DraftView {
            prompts: views(app, &cfg),
            placeholders: placeholder_list(&extractors),
            extractors,
        })
    })
}

/// Datenflüsse der ausführbaren Prompts (08 AI-018), je Anbieter und Aufgabe eine Zeile mit allen Feldern.
/// Modelle in Ollamas Cloud (laut Name oder Modellliste `ollama`) stehen in einer eigenen Zeile (AI-006).
pub(crate) fn flows(
    cfg: &CrawlConfig,
    settings: &AiAppSettings,
    ollama: &[AvailableModel],
) -> Vec<TaskDataFlow> {
    let mut rows: BTreeMap<(String, &'static str, Option<String>), TaskDataFlow> = BTreeMap::new();
    let mut prompts = active_prompts(cfg, &[]).prompts;
    // Die Embedding-Quelle sendet auch dann, wenn der Prompt selbst ausgeschaltet ist (04 INTEG-180).
    if cfg.embeddings.enabled {
        let source = embedding_prompt(cfg, cfg.embeddings.prompt_id());
        prompts.extend(
            source
                .filter(|p| !p.issues.iter().any(PromptIssue::blocks))
                .and_then(|p| p.def)
                .filter(|def| !prompts.iter().any(|p| p.id == def.id)),
        );
    }
    for def in prompts {
        let Some(category) = def.category() else {
            continue;
        };
        let task = task_of(category);
        let (endpoint, region) = super::ai_consent::endpoint_of(&def.provider, settings);
        let limit = def.content_limit();
        let limit = limit.map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        let flow = TaskDataFlow {
            task: task.into(),
            provider: def.provider.clone(),
            model: def.model.clone(),
            endpoint,
            region,
            fields: FieldSet::default(),
            max_chars: limit,
            api: Some(endpoint_of(&def, category).into()),
        };
        let flow = with_recipient(flow, ollama);
        let row = rows
            .entry((def.provider.clone(), task, flow.consent_key().origin))
            .or_insert(flow);
        for field in input::fields(&def).iter() {
            row.fields.insert(field);
        }
        if def.takes_image() && cfg.ai.images.include_external {
            row.fields.insert(InputField::ExternalImage);
        }
        // Ein Prompt ohne Begrenzung macht die ganze Zeile unbegrenzt.
        row.max_chars = row.max_chars.zip(limit).map(|(a, b)| a.max(b));
        if !row.model.split(", ").any(|m| m == def.model) {
            row.model = format!("{}, {}", row.model, def.model);
        }
    }
    rows.into_values().collect()
}

/// Kennungen aus `AiRunArgs::tasks`; `None` = der Auftrag meint keine Prompts.
fn selected(tasks: &[String]) -> Option<Vec<String>> {
    if tasks.iter().any(|t| t == TASK_CHAT) {
        return Some(Vec::new());
    }
    let ids: Vec<String> = tasks
        .iter()
        .filter_map(|t| t.strip_prefix(SELECT_PREFIX))
        .map(str::to_string)
        .collect();
    (!ids.is_empty()).then_some(ids)
}

fn prompts_error(e: PromptsError) -> CmdError {
    match e {
        PromptsError::NoPrompts(_) => {
            let detail = e.to_string();
            CmdError::new(ErrorCode::InvalidInput, "err-ai-prompts-none").with_detail(detail)
        }
        PromptsError::Job(e) => job_error(e),
    }
}

fn job(
    s: &SessionInfo,
    args: &AiRunArgs,
    only: Vec<String>,
    confirmation: JobConfirmation,
) -> PromptsJob {
    PromptsJob {
        crawl_path: s.path.clone(),
        config: (*s.config).clone(),
        only,
        pages: os_engine::prompt_input::reader(),
        confirmation,
        selection: super::ai_run::selection_of(args),
    }
}

/// Hat das Profil einen ausführbaren Prompt mit Bild-Eingabe (INTEG-163)?
pub(crate) fn takes_images(cfg: &CrawlConfig) -> bool {
    let prompts = active_prompts(cfg, &[]).prompts;
    prompts.iter().any(PromptDef::takes_image)
}

/// Bilder des Auftrags ohne Lader (08 AI-026); ohne Prompt mit Bild-Eingabe wird nichts gelesen.
fn images(job: &PromptsJob) -> Result<Option<RunImages>, CmdError> {
    let prompts = active_prompts(&job.config, &job.only).prompts;
    prompts
        .iter()
        .any(PromptDef::takes_image)
        .then(|| os_engine::ai_images::run_images(&job.crawl_path, &job.config, &[]))
        .transpose()
        .map_err(|e| crate::runtime::error::store_error(&e))
}

/// Modelle, deren Liste ein Lauf dieser Prompts braucht (08 AI-011).
fn needs(prompts: &[PromptDef]) -> Vec<os_ai::run::ModelNeed> {
    prompts
        .iter()
        .filter_map(os_ai::tasks::prompts::model_need)
        .collect()
}

/// Meldet den Voranschlag an (einmal je App, `ai_run::ensure_registered`).
pub(crate) fn register_sources(app: &App) {
    super::ai_cost::register_estimator(app, Arc::new(estimate));
}

fn estimate(
    app: App,
    ctx: CallCtx,
    args: AiRunArgs,
) -> BoxFuture<'static, Result<Vec<super::ai_cost::EstimateEntry>, CmdError>> {
    Box::pin(async move {
        let Some(only) = selected(&args.tasks) else {
            return Ok(Vec::new());
        };
        if !super::ai_preview::switch(&app).is_on() {
            return Ok(Vec::new());
        }
        let Some(s) = app.sessions().current(&ctx.window).filter(|s| s.writable) else {
            return Ok(Vec::new());
        };
        // Während des Crawls laufen Prompts mit Bildern nicht (08 AI-026); der Voranschlag zählt sie nicht.
        let crawling = own_crawl_running(&s);
        let active = active_prompts(&s.config, &only).prompts;
        if crawling && !active.is_empty() && active.iter().all(PromptDef::takes_image) {
            return Ok(Vec::new());
        }
        let env = super::ai_models::estimate_env(&app, &s.config, |_| needs(&active))
            .map_err(|e| internal("ai run env", e))?;
        let job = job(&s, &args, only, JobConfirmation::Unconfirmed);
        let (rows, reload) = tokio::task::spawn_blocking(move || {
            let images = if crawling { None } else { images(&job)? };
            estimate_prompts_with(&env, &job, images.as_ref()).map_err(prompts_error)
        })
        .await
        .map_err(|e| internal("ai prompts", e.to_string()))??;
        if let Some(reload) = reload {
            super::ai_run::put_image_reload(&app, &ctx.window, reload);
        }
        Ok(rows
            .into_iter()
            .map(|r| (r.estimate, r.reasoning, Some(r.requests)))
            .collect())
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RunArgs {
    #[serde(flatten)]
    run: AiRunArgs,
    confirmed: bool,
}

fn notice_json(id: &str, de: String, en: String) -> Value {
    json!({ "prompt": id, "de": de, "en": en })
}

/// Verlorene Ergebnisse eines KI-Laufs, übersetzt; `detail` ist der technische Wortlaut.
pub(super) fn loss_json(loss: &RunLoss) -> Value {
    json!({ "de": loss.message_de(), "en": loss.message_en(), "detail": loss.detail() })
}

/// `commitErrors` eines Laufs, dessen Antworten die Crawl-Datei nicht annahm; `errors` ist der technische Wortlaut.
pub(super) fn not_saved(errors: &[String]) -> Vec<Value> {
    let loss = |e: &String| loss_json(&RunLoss::NotSaved { detail: e.clone() });
    errors.iter().map(loss).collect()
}

fn outcome_json(o: &PromptsOutcome) -> Value {
    let own = |n: &PromptNotice| notice_json(&n.id, n.message_de(), n.message_en());
    let mut notices: Vec<Value> = o.notices.iter().map(own).collect();
    notices.extend(
        o.rejected
            .iter()
            .map(|n| notice_json("", n.message_de(), n.message_en())),
    );
    if let Some(stats) = o.images {
        let n = RunNotice::ImagesLoaded { stats };
        notices.push(notice_json("", n.message_de(), n.message_en()));
    }
    json!({
        "runId": o.run_id,
        "end": format!("{:?}", o.end),
        "requests": o.requests,
        "statuses": o.statuses,
        "notices": notices,
        "commitErrors": not_saved(&o.commit_errors),
    })
}

/// `ai.promptsRun` → Operation; Ergebnis `{runId, end, requests, statuses, notices, commitErrors}`.
fn prompts_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: RunArgs = if args.is_null() {
            RunArgs::default()
        } else {
            parse_args(args)?
        };
        preview_required(app)?;
        super::ai_run::ensure_registered(app);
        let s = app
            .sessions()
            .current(&ctx.window)
            .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))?;
        precheck(app, &s).await?;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
        }
        if own_crawl_running(&s) {
            let answers_estimate =
                args.confirmed && super::ai_run::selection_of(&args.run) == Selection::Open;
            if answers_estimate && os_ai::run::confirm_running(&s.path) {
                return Ok(json!({ "end": "Confirmed" }));
            }
            return Err(CmdError::new(
                ErrorCode::CrawlRunning,
                "err-ai-run-crawl-running",
            ));
        }
        let only = if args.run.tasks.is_empty() {
            Vec::new()
        } else {
            selected(&args.run.tasks)
                .ok_or_else(|| CmdError::invalid_input("err-ai-prompts-none", "tasks"))?
        };
        let active = active_prompts(&s.config, &only);
        if active.prompts.is_empty() {
            return Err(prompts_error(PromptsError::NoPrompts(active.notices)));
        }
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let confirmation = if args.confirmed {
            JobConfirmation::Confirmed
        } else {
            JobConfirmation::Unconfirmed
        };
        let mut job = job(&s, &args.run, only, confirmation);
        let needs = needs(&active.prompts);
        let app2 = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let path = s.path.clone();
                let _cancel = token.on_cancel(move || os_ai::run::controls().abort(&path));
                let prepared = super::ai_models::prepare(&app2, env, &needs, &s.path).await?;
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
                    run_prompts_blocking(env, job, images).map_err(prompts_error)
                })
                .await
                .map_err(|e| internal("ai prompts", e.to_string()))??;
                Ok(outcome_json(&outcome))
            })
        });
        to_json(&handle)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::ai::prompts::PromptCategory;

    fn cfg(prompts: Value) -> CrawlConfig {
        let mut cfg = CrawlConfig::default();
        cfg.ai.enabled = true;
        cfg.extraction.store_html = true;
        cfg.ai.prompts = prompts.as_array().unwrap().clone();
        cfg
    }

    // spec: AI-018
    // spec: INTEG-163
    #[test]
    fn prompts_of_one_provider_share_a_row_with_all_fields() {
        let cfg = cfg(json!([
            {"id": "a", "provider": "openai", "category": "chat", "model": "m1", "prompt": "{{url}}", "input": {"type": "pageText"}},
            {"id": "b", "provider": "openai", "category": "chat", "model": "m2", "prompt": "{{title}}", "limitContent": false},
            {"id": "c", "provider": "openai", "category": "moderation", "model": "m3", "input": {"type": "html"}},
            {"id": "d", "provider": "openai", "category": "chat", "model": "m1", "prompt": "x", "enabled": false, "input": {"type": "html"}},
        ]));
        let flows = flows(&cfg, &AiAppSettings::default(), &[]);
        assert_eq!(flows.len(), 2);
        assert_eq!(
            (flows[0].task.as_str(), flows[1].task.as_str()),
            ("moderation", "prompt")
        );
        assert_eq!(flows[0].fields.ids(), ["html"]);
        assert_eq!(flows[1].fields.ids(), ["url", "title", "page_text"]);
        assert_eq!(flows[1].model, "m1, m2");
        assert_eq!(flows[1].max_chars, None);
    }

    // spec: INTEG-180
    #[test]
    fn lost_results_are_told_in_both_languages() {
        let detail = "SQLite-Fehler: database is locked".to_string();
        assert_eq!(
            loss_json(&RunLoss::NotSaved { detail }),
            json!({
                "de": "Ergebnisse nicht gespeichert (die Crawl-Datei war gesperrt)",
                "en": "results could not be saved (the crawl file was locked)",
                "detail": "SQLite-Fehler: database is locked",
            })
        );
    }

    // spec: INTEG-162
    #[test]
    fn tasks_select_all_or_single_prompts() {
        let of = |t: &[&str]| selected(&t.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(of(&["page-type"]), None);
        assert_eq!(of(&["prompt"]), Some(vec![]));
        assert_eq!(
            of(&["prompt:a", "prompt:b"]),
            Some(vec!["a".into(), "b".into()])
        );
    }

    // spec: INTEG-166
    #[test]
    fn the_lists_of_the_editor_follow_the_model() {
        let lists = category_lists(&AiAppSettings::default());
        assert_eq!(lists["openai"], ["chat", "embeddings", "moderation"]);
        assert_eq!(lists["anthropic"], [PromptCategory::Chat.as_str()]);
        let names = placeholder_list(&["Preis".into()]);
        assert_eq!(names[0], "{{url}}");
        assert_eq!(names.last().unwrap(), "{{extraction:Preis}}");
    }
}
