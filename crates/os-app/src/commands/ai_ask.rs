//! „Frag den Crawl“ in der App (08 AI-100 bis AI-105).
//!
//! * `ai.askRun`: Frage → SQL (Operation [`OP_LABEL`]); ohne „Vor Ausführung bestätigen“ läuft die Abfrage gleich, samt Korrektur.
//! * `ai.askExecute`: SQL genau in der übergebenen Form ausführen, ohne KI-Request; lesend, auch während eines Crawls.
//! * `ai.askRows`, `ai.askFilter`: Seiten und Adressen des zuletzt gezeigten Ergebnisses; Export über `export.sidebar`.
//! * `ai.askSchema`, `ai.askPlan`, `ai.askQueries`, `ai.askSave`, `ai.askDelete`.
//!
//! Jede Abfrage läuft über [`os_store::readonly_sql::query_ai`] im Hilfsprozess (AI-102), gleich von wem sie stammt.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_ai::catalog::TaskType;
use os_ai::run::lists::task_need;
use os_ai::tasks::ask::{
    converse_blocking, correctable, describe, estimate_ask, sent_fields, valid_question, AskAnswer,
    AskError, AskOptions, Attempt, Conversation, FailedQuery, ROUNDS,
};
use os_analyze::defs::ColumnKind;
use os_export::{ExportError, Format, TableWriter};
use os_model::ai::AiStatus;
use os_model::config::SavedQuery;
use os_model::{CrawlConfig, Value as Cell};
use os_store::ai::queries;
use os_store::profile::ConfigProfiles;
use os_store::read_api;
use os_store::readonly_sql::{
    check_ai_limits, query_ai, AiQueryError, AiQueryLimits, AiQueryResult, AI_ROW_LIMIT,
    AI_TIMEOUT_SECS,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_run::{job_error, preview_required, run_env};
use crate::dto::ai::AiRunArgs;
use crate::dto::{CmdError, ErrorCode, RuleBool, RuleNode, RuleOp};
use crate::pool::CrawlKey;
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, to_json};
use crate::{App, CallCtx, WindowId};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-ask";
const TASK: &str = "ask-sql";
/// Höchste Zahl Adressen einer Filteransicht oder Segmentregel (Standard des Zeilenlimits).
const MAX_FILTER_ADDRESSES: usize = 10_000;
/// Länge eines Regex-Teils der Adressliste; die Suche nimmt höchstens 65.536 Zeichen.
const REGEX_CHARS: usize = 32_000;
const MAX_PAGE: usize = 500;

/// Handler im KI-Katalog.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.askRun").then_some(ask_run as Handler)
}

/// Trägt die übrigen Commands ein.
pub fn register(r: &mut Registry) {
    let commands: [(&'static str, &'static str, Handler); 8] = [
        ("ai.askSchema", "void", ask_schema),
        ("ai.askPlan", "JsonValue", ask_plan),
        ("ai.askExecute", "JsonValue", ask_execute),
        ("ai.askRows", "JsonValue", ask_rows),
        ("ai.askFilter", "JsonValue", ask_filter),
        ("ai.askQueries", "void", ask_queries),
        ("ai.askSave", "JsonValue", ask_save),
        ("ai.askDelete", "JsonValue", ask_delete),
    ];
    for (name, args, handler) in commands {
        r.register(
            CommandMeta {
                name,
                args,
                ret: "JsonValue",
                long_running: false,
            },
            handler,
        );
    }
}

// --- Zustand je Fenster ------------------------------------------------------------------------------------------

/// Die Frage, die dieses Fenster gerade plant: Nur sie erscheint im Dialog „Datenfluss bestätigen“ und im Voranschlag.
#[derive(Debug, Clone)]
struct Planned {
    question: String,
    samples: bool,
}

/// Letzte Frage des Fensters mit ihren gescheiterten Abfragen (AI-104).
#[derive(Debug, Clone)]
struct Asked {
    crawl: CrawlKey,
    question: String,
    sql: String,
    failed: Vec<FailedQuery>,
    /// Zu so vielen der gescheiterten Abfragen hat das Modell schon eine Korrektur geliefert.
    corrected: usize,
}

/// Zuletzt gezeigtes Ergebnis eines Fensters, Grundlage von Paging, Export und Filteransicht.
#[derive(Debug, Clone)]
pub(crate) struct LastResult {
    id: u64,
    crawl: CrawlKey,
    name: String,
    result: Arc<AiQueryResult>,
}

#[derive(Default)]
struct WindowState {
    planned: Option<Planned>,
    asked: Option<Asked>,
    result: Option<LastResult>,
}

#[derive(Default)]
struct States(Mutex<(u64, HashMap<WindowId, WindowState>)>);

fn with_state<T>(
    app: &App,
    window: &WindowId,
    f: impl FnOnce(&mut u64, &mut WindowState) -> T,
) -> T {
    let states = app.ext::<States>();
    let mut guard = states.0.lock().unwrap_or_else(|p| p.into_inner());
    let (counter, windows) = &mut *guard;
    f(counter, windows.entry(window.clone()).or_default())
}

/// Das letzte Ergebnis dieses Fensters zu diesem Crawl.
pub(crate) fn last_result(app: &App, window: &WindowId, crawl: &CrawlKey) -> Option<LastResult> {
    with_state(app, window, |_, s| s.result.clone()).filter(|r| &r.crawl == crawl)
}

/// Merkt das Ergebnis und beschreibt es für die Oberfläche.
fn keep(
    app: &App,
    window: &WindowId,
    crawl: &CrawlKey,
    name: &str,
    result: AiQueryResult,
) -> Value {
    let address = address_column(&result);
    let mut view = json!({
        "columns": result.columns,
        "total": result.rows.len(),
        "notice": result.notice(),
        "hasAddress": address.is_some(),
    });
    view["resultId"] = with_state(app, window, |counter, s| {
        *counter += 1;
        s.result = Some(LastResult {
            id: *counter,
            crawl: crawl.clone(),
            name: name.trim().to_string(),
            result: Arc::new(result),
        });
        json!(*counter)
    });
    view
}

fn address_column(result: &AiQueryResult) -> Option<usize> {
    let named = |c: &String| c.eq_ignore_ascii_case("address");
    result.columns.iter().position(named)
}

impl LastResult {
    /// Exportname nach AI-103.
    pub(crate) fn sheet(&self) -> String {
        if self.name.is_empty() {
            "Ask the Crawl".into()
        } else {
            format!("Ask the Crawl – {}", self.name)
        }
    }

    pub(crate) fn write(&self, out: &mut dyn TableWriter) -> Result<(), ExportError> {
        let csv = out.format() == Some(Format::Csv);
        // Auch die Spaltennamen kommen aus der Abfrage und damit vom Modell.
        let columns: Vec<String> = self
            .result
            .columns
            .iter()
            .map(|c| guarded(c, csv))
            .collect();
        out.header(&columns)?;
        for row in &self.result.rows {
            let cells: Vec<(ColumnKind, Cell)> = row.iter().map(|v| cell(v, csv)).collect();
            let (kinds, values): (Vec<_>, Vec<_>) = cells.into_iter().unzip();
            out.row(&kinds, &values)?;
        }
        Ok(())
    }
}

/// Texte, die beginnen wie eine Formel, maskiert CSV (OUT-016); XLSX kennt eigene Textzellen.
fn guarded(text: &str, csv: bool) -> String {
    let formula = csv && text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    if formula {
        format!("'{text}")
    } else {
        text.to_string()
    }
}

fn cell(value: &Value, csv: bool) -> (ColumnKind, Cell) {
    match value {
        Value::Null => (ColumnKind::Text, Cell::Null),
        Value::Number(n) => match n.as_i64() {
            Some(n) => (ColumnKind::Int, Cell::Int(n)),
            None => (
                ColumnKind::Float { decimals: 9 },
                Cell::Float(n.as_f64().unwrap_or_default()),
            ),
        },
        other => {
            let text = other
                .as_str()
                .map_or_else(|| other.to_string(), str::to_string);
            (ColumnKind::Text, Cell::Text(guarded(&text, csv)))
        }
    }
}

// --- Hilfsprozess ------------------------------------------------------------------------------------------------

/// Programm und Argumente des SQL-Hilfsprozesses; leer: das mitgelieferte `openspider`.
#[derive(Default)]
struct SqlWorker(Mutex<Option<(PathBuf, Vec<String>)>>);

/// Setzt den SQL-Hilfsprozess (E2E-Bridge und Tests); das Programm muss `os_store::readonly_sql::worker_main` aufrufen.
pub fn set_sql_worker(app: &App, program: PathBuf, args: Vec<String>) {
    *app.ext::<SqlWorker>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some((program, args));
}

fn sql_worker(app: &App) -> Result<(PathBuf, Vec<String>), CmdError> {
    let own = app.ext::<SqlWorker>();
    let own = own.0.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(own) = own {
        return Ok(own);
    }
    let exe = std::env::current_exe().map_err(|e| internal("sql worker", e.to_string()))?;
    let name = if cfg!(windows) {
        "openspider.exe"
    } else {
        "openspider"
    };
    Ok((
        exe.with_file_name(name),
        vec!["mcp".into(), "--sql-worker".into()],
    ))
}

fn run_sql(
    worker: &(PathBuf, Vec<String>),
    path: &Path,
    sql: &str,
    limits: AiQueryLimits,
) -> Result<AiQueryResult, AiQueryError> {
    let mut command = std::process::Command::new(&worker.0);
    command.args(&worker.1);
    query_ai(&mut command, path, sql, limits)
}

fn limits(timeout_secs: Option<u32>, row_limit: Option<u32>) -> Result<AiQueryLimits, CmdError> {
    let limits = AiQueryLimits {
        timeout_secs: timeout_secs.unwrap_or(AI_TIMEOUT_SECS.0),
        row_limit: row_limit.unwrap_or(AI_ROW_LIMIT.0),
    };
    check_ai_limits(limits)
        .map_err(|e| CmdError::invalid_input("err-ask-limits", "limits").with_detail(e))?;
    Ok(limits)
}

fn query_error(e: &AiQueryError) -> Value {
    json!({ "kind": e.kind(), "message": e.to_string() })
}

// --- Fragen ------------------------------------------------------------------------------------------------------

/// Meldet Voranschlag und Datenfluss der gerade geplanten Frage an (einmal je App, `ai_run::ensure_registered`).
pub(crate) fn register_sources(app: &App) {
    super::ai_cost::register_estimator(app, Arc::new(estimate));
    super::ai_consent::register_window_flow_source(
        app,
        Arc::new(|app: &App, window: &WindowId, _: &CrawlConfig| {
            let planned = with_state(app, window, |_, s| s.planned.clone());
            planned
                .map(|p| super::ai_consent::TaskFields {
                    task: TaskType::AskSql,
                    fields: sent_fields(p.samples),
                    max_chars: None,
                })
                .into_iter()
                .collect()
        }),
    );
}

fn estimate(
    app: App,
    ctx: CallCtx,
    args: AiRunArgs,
) -> BoxFuture<'static, Result<Vec<super::ai_cost::EstimateEntry>, CmdError>> {
    Box::pin(async move {
        if !args.tasks.iter().any(|t| t == TASK) || !super::ai_preview::switch(&app).is_on() {
            return Ok(Vec::new());
        }
        let planned = with_state(&app, &ctx.window, |_, s| s.planned.clone());
        let session = app.sessions().current(&ctx.window);
        let (Some(planned), Some(s)) = (planned, session) else {
            return Ok(Vec::new());
        };
        let env = super::ai_models::estimate_env(&app, &s.config, |env| {
            vec![task_need(env, TaskType::AskSql)]
        })
        .map_err(|e| internal("ai run env", e))?;
        let row = tokio::task::spawn_blocking(move || {
            estimate_ask(&env, &s.path, &planned.question, planned.samples)
        })
        .await
        .map_err(|e| internal("ai ask", e.to_string()))?
        .map_err(ask_error)?;
        Ok(vec![(row.estimate, row.reasoning, Some(row.requests))])
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PlanArgs {
    /// Leer: Es ist keine Frage mehr geplant.
    question: String,
    samples: bool,
}

/// `ai.askPlan`: nennt die Frage, für die als Nächstes Einwilligung und Voranschlag geholt werden.
fn ask_plan<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        super::ai_run::ensure_registered(app);
        let args: PlanArgs = parse_args(args)?;
        let planned = (!args.question.trim().is_empty()).then_some(Planned {
            question: args.question,
            samples: args.samples,
        });
        with_state(app, &ctx.window, |_, s| s.planned = planned);
        Ok(Value::Null)
    })
}

/// Argumente von `ai.askRun`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AskArgs {
    question: String,
    #[serde(default)]
    samples: bool,
    #[serde(default = "yes")]
    confirm: bool,
    #[serde(default = "default_rounds")]
    rounds: u8,
    /// Korrektur der zuletzt gescheiterten Abfrage derselben Frage.
    #[serde(default)]
    correct: bool,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    timeout_secs: Option<u32>,
    #[serde(default)]
    row_limit: Option<u32>,
}

fn yes() -> bool {
    true
}

fn default_rounds() -> u8 {
    ROUNDS.0
}

fn attempt_json(a: &Attempt) -> Value {
    let AskAnswer {
        sql,
        explanation,
        assumptions,
        model,
        cost,
        cached,
    } = &a.answer;
    json!({
        "sql": sql, "explanation": explanation, "assumptions": assumptions, "model": model,
        "costMicroUsd": cost.0, "cached": cached, "error": a.error.as_ref().map(query_error),
    })
}

/// `ai.askRun` → Operation; Ergebnis `{attempts, result, waits, stopped, canCorrect}`.
fn ask_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: AskArgs = parse_args(args)?;
        let limits = limits(args.timeout_secs, args.row_limit)?;
        if args.rounds > ROUNDS.1 {
            return Err(CmdError::invalid_input("err-ask-limits", "rounds"));
        }
        let s = super::ai_semantic::writable_session(app, &ctx).await?;
        let env = run_env(app, &s.config).map_err(|e| internal("ai run env", e))?;
        let worker = sql_worker(app)?;
        let (earlier, corrected) = if args.correct {
            with_state(app, &ctx.window, |_, state| {
                state
                    .asked
                    .as_ref()
                    .filter(|a| a.crawl == s.key && a.question == args.question)
                    .map(|a| (a.failed.clone(), a.corrected))
            })
            .filter(|(failed, _)| !failed.is_empty())
            .ok_or_else(|| CmdError::new(ErrorCode::Stale, "err-ask-nothing-to-correct"))?
        } else {
            (Vec::new(), 0)
        };
        // Jeder Fehler geht einmal zurück (AI-104); auch eine Antwort aus dem Zwischenspeicher ist keine weitere Runde.
        let used_up = args.correct && corrected >= earlier.len();
        let mut options = AskOptions {
            samples: args.samples,
            confirm: args.confirm,
            rounds: args.rounds,
            cost_confirmed: args.confirmed,
        };
        let worker_app = app.clone();
        let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
            Box::pin(async move {
                if used_up {
                    return Err(ask_error(AskError::RoundsUsed));
                }
                let app = worker_app;
                // Eine unzulässige Frage sendet nichts, also auch keinen Abruf der Modellliste.
                let needs: Vec<_> = valid_question(&args.question)
                    .then(|| task_need(&env, TaskType::AskSql))
                    .into_iter()
                    .collect();
                let prepared = super::ai_models::prepare(&app, env, &needs, &s.path).await?;
                options.cost_confirmed &= !prepared.new_prices;
                let env = prepared.env;
                let (path, config) = (s.path.clone(), (*s.config).clone());
                let (question, failed) = (args.question.clone(), earlier.clone());
                let sql_path = s.path.clone();
                let done = tokio::task::spawn_blocking(move || {
                    converse_blocking(env, path, config, question, failed, options, move |sql| {
                        run_sql(&worker, &sql_path, sql, limits)
                    })
                })
                .await
                .map_err(|e| internal("ai ask", e.to_string()))?
                .map_err(ask_error)?;
                Ok(finish(&app, &ctx.window, &s, args, earlier, done).await)
            })
        });
        to_json(&handle)
    })
}

/// Merkt Verlauf, gescheiterte Abfragen und Ergebnis und beschreibt sie für die Oberfläche.
async fn finish(
    app: &App,
    window: &WindowId,
    s: &crate::runtime::sessions::SessionInfo,
    args: AskArgs,
    mut failed: Vec<FailedQuery>,
    done: Conversation<AiQueryResult>,
) -> Value {
    failed.extend(done.attempts.iter().filter_map(|a| {
        let error = a.error.clone().filter(correctable)?;
        Some(FailedQuery {
            sql: a.answer.sql.clone(),
            error,
        })
    }));
    let last = done.attempts.last();
    let open = last.is_some_and(|a| a.error.as_ref().is_some_and(correctable));
    let can_correct = open && failed.len() <= usize::from(args.rounds);
    // Die letzte Antwort ist, wenn sie selbst scheiterte, noch ohne Korrektur.
    let corrected = failed.len() - usize::from(open);
    let sql = last.map(|a| a.answer.sql.clone()).unwrap_or_default();
    let mut view = json!({
        "attempts": done.attempts.iter().map(attempt_json).collect::<Vec<_>>(),
        "result": null,
        "waits": done.waits,
        "stopped": done.stopped.map(ask_error),
        "canCorrect": can_correct,
    });
    if let Some(result) = done.result {
        view["result"] = keep(app, window, &s.key, &args.question, result);
    }
    with_state(app, window, |_, state| {
        state.planned = None;
        state.asked = Some(Asked {
            crawl: s.key.clone(),
            question: args.question.clone(),
            sql: sql.clone(),
            failed,
            corrected,
        });
    });
    if !sql.is_empty() {
        let now = app.config().clock.now().to_db();
        let question = args.question;
        let saved = app
            .write_queue()
            .submit_file(&s.key, move |file| {
                queries::remember(file.conn(), &question, &sql, &now)
                    .map_err(|e| crate::runtime::error::store_error(&e))
            })
            .await;
        // Die Antwort ist bezahlt und gezeigt; ohne Verlaufseintrag bleibt sie brauchbar.
        if let Err(e) = saved {
            tracing::warn!(error = ?e, "Verlauf von „Frag den Crawl“ nicht gespeichert");
        }
    }
    view
}

fn ask_error(e: AskError) -> CmdError {
    let new = CmdError::new;
    match e {
        AskError::Question => CmdError::invalid_input("err-ask-question", "question"),
        AskError::RoundsUsed => new(ErrorCode::InvalidInput, "err-ask-rounds"),
        AskError::NeedsConfirmation(cost) => new(ErrorCode::InvalidInput, "err-ask-confirm")
            .with_arg("costMicroUsd", cost.map(|c| c.0)),
        AskError::Status(AiStatus::PendingConsent) => new(ErrorCode::Permission, "err-ask-consent"),
        AskError::Status(AiStatus::MissingApiKey) => {
            new(ErrorCode::Unsupported, "err-ask-no-provider")
        }
        AskError::Status(status) => new(ErrorCode::Unsupported, "err-ask-status")
            .with_arg("status", status.to_string())
            .with_detail(status.to_string()),
        AskError::Job(e) => job_error(e),
    }
}

// --- Ausführen und Ergebnis --------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExecuteArgs {
    sql: String,
    /// Name des Exports: gespeicherter Name oder Frage.
    #[serde(default)]
    name: String,
    #[serde(default = "default_rounds")]
    rounds: u8,
    #[serde(default)]
    timeout_secs: Option<u32>,
    #[serde(default)]
    row_limit: Option<u32>,
}

/// `ai.askExecute` → `{result, error, canCorrect}`; `canCorrect` nur für die unveränderte Abfrage des Modells.
fn ask_execute<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: ExecuteArgs = parse_args(args)?;
        let limits = limits(args.timeout_secs, args.row_limit)?;
        let s = super::catalog::session(app, &ctx)?;
        let worker = sql_worker(app)?;
        let (path, sql) = (s.path.clone(), args.sql.clone());
        let outcome = tokio::task::spawn_blocking(move || run_sql(&worker, &path, &sql, limits))
            .await
            .map_err(|e| internal("ai ask", e.to_string()))?;
        match outcome {
            Ok(result) => {
                let result = keep(app, &ctx.window, &s.key, &args.name, result);
                Ok(json!({ "result": result, "error": null, "canCorrect": false }))
            }
            Err(error) => {
                let can_correct = with_state(app, &ctx.window, |_, state| {
                    let Some(asked) = state
                        .asked
                        .as_mut()
                        .filter(|a| a.crawl == s.key && a.sql == args.sql)
                    else {
                        return false;
                    };
                    if !correctable(&error) {
                        return false;
                    }
                    if !asked.failed.iter().any(|f| f.sql == args.sql) {
                        asked.failed.push(FailedQuery {
                            sql: args.sql.clone(),
                            error: error.clone(),
                        });
                    }
                    asked.failed.len() > asked.corrected
                        && asked.failed.len() <= usize::from(args.rounds.min(ROUNDS.1))
                });
                Ok(json!({
                    "result": null, "error": query_error(&error), "canCorrect": can_correct,
                }))
            }
        }
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultArgs {
    result_id: u64,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
}

fn shown(app: &App, ctx: &CallCtx, id: u64) -> Result<LastResult, CmdError> {
    let s = super::catalog::session(app, ctx)?;
    last_result(app, &ctx.window, &s.key)
        .filter(|r| r.id == id)
        .ok_or_else(|| CmdError::new(ErrorCode::Stale, "err-ask-no-result"))
}

/// `ai.askRows` → `{rows}`: eine Seite des Ergebnisses, höchstens [`MAX_PAGE`] Zeilen.
fn ask_rows<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ResultArgs = parse_args(args)?;
        let last = shown(app, &ctx, args.result_id)?;
        let limit = args.limit.unwrap_or(100).clamp(1, MAX_PAGE);
        let rows: Vec<&Vec<Value>> = last
            .result
            .rows
            .iter()
            .skip(args.offset)
            .take(limit)
            .collect();
        Ok(json!({ "rows": rows }))
    })
}

/// `ai.askFilter` → `{tab, tree, addresses}`: Regelbaum „Adresse ist in Abfrageergebnis“ für Filteransicht und Segment.
fn ask_filter<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: ResultArgs = parse_args(args)?;
        let last = shown(app, &ctx, args.result_id)?;
        let mut seen = HashSet::new();
        let addresses: Vec<String> = address_column(&last.result)
            .map(|column| {
                let cells = last
                    .result
                    .rows
                    .iter()
                    .filter_map(|r| r.get(column)?.as_str());
                cells
                    .filter(|a| !a.is_empty() && seen.insert(*a))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if addresses.is_empty() {
            return Err(CmdError::new(
                ErrorCode::Unsupported,
                "err-ask-no-addresses",
            ));
        }
        if addresses.len() > MAX_FILTER_ADDRESSES {
            return Err(
                CmdError::new(ErrorCode::Unsupported, "err-ask-too-many-addresses")
                    .with_arg("max", MAX_FILTER_ADDRESSES),
            );
        }
        let tree = address_rule(&addresses);
        let count = addresses.len();
        let internal = app
            .read_pool()
            .run(last.crawl, move |file, _| {
                let list: Vec<&str> = addresses.iter().map(String::as_str).collect();
                queries::internal_count(file.conn(), &list)
            })
            .await?;
        let tab = if internal > 0 { "Internal" } else { "External" };
        Ok(json!({ "tab": tab, "tree": to_json(&tree)?, "addresses": count }))
    })
}

/// Genau diese Adressen, unter Beachtung der Groß-/Kleinschreibung zu prüfen.
fn address_rule(addresses: &[String]) -> RuleNode {
    let mut parts: Vec<String> = Vec::new();
    for address in addresses {
        let escaped = escape(address);
        match parts.last_mut() {
            Some(part) if part.len() + escaped.len() < REGEX_CHARS => {
                part.push('|');
                part.push_str(&escaped);
            }
            _ => parts.push(escaped),
        }
    }
    RuleNode::Group {
        op: RuleBool::Or,
        children: parts
            .into_iter()
            .map(|p| RuleNode::Cond {
                column: Some("Address".into()),
                op: RuleOp::Regex,
                value: Some(format!("^(?:{p})\\z")),
            })
            .collect(),
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if r"\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `ai.askSchema` → `{text, views}`: was mit jeder Frage an das Modell geht, dazu die Namen für die Vervollständigung.
fn ask_schema<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = super::catalog::session(app, &ctx)?;
        app.read_pool()
            .run(s.key, |file, _| {
                let columns = read_api::query_columns(file.conn(), true)?;
                let allowed = |view: &str| read_api::ai_query_views().any(|v| v == view);
                let mut views = serde_json::Map::new();
                for c in columns.iter().filter(|c| allowed(&c.view)) {
                    let list = views.entry(c.view.clone()).or_insert_with(|| json!([]));
                    if let Value::Array(list) = list {
                        list.push(json!(c.column));
                    }
                }
                Ok(json!({ "text": describe(&columns), "views": views }))
            })
            .await
    })
}

// --- Gespeicherte Abfragen und Verlauf (AI-105) --------------------------------------------------------------------

fn stored_json(q: &queries::StoredQuery) -> Value {
    json!({
        "id": q.id, "name": q.name, "question": q.question, "sql": q.sql, "createdAt": q.created_at,
    })
}

fn profiles(app: &App) -> ConfigProfiles {
    ConfigProfiles::new(&app.config().paths.settings)
}

/// `ai.askQueries` → `{saved, history, inProfiles, profiles}`: Abfragen des Crawls und aller Profile, dazu die Namen der
/// Profile als Ziel für „Speichern“.
fn ask_queries<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = super::catalog::session(app, &ctx)?;
        let store = profiles(app);
        let (names, stored) = app
            .write_queue()
            .submit_admin(move || {
                let error = |e| crate::runtime::error::store_error(&e);
                Ok((
                    store.names().map_err(error)?,
                    store.queries().map_err(error)?,
                ))
            })
            .await?;
        let stored: Vec<Value> = stored
            .into_iter()
            .map(|(profile, q)| {
                json!({ "profile": profile, "name": q.name, "question": q.question, "sql": q.sql })
            })
            .collect();
        app.read_pool()
            .run(s.key, move |file, _| {
                let list = |q: Vec<queries::StoredQuery>| -> Vec<Value> {
                    q.iter().map(stored_json).collect()
                };
                Ok(json!({
                    "saved": list(queries::saved(file.conn())?),
                    "history": list(queries::history(file.conn())?),
                    "inProfiles": stored,
                    "profiles": names,
                }))
            })
            .await
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveArgs {
    name: String,
    #[serde(default)]
    question: String,
    sql: String,
    /// Name des Profils; ohne Angabe die Crawl-Datei.
    #[serde(default)]
    profile: Option<String>,
}

/// `ai.askSave`: speichert die Abfrage unter ihrem Namen in der Crawl-Datei oder im Profil; derselbe Name ersetzt.
fn ask_save<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: SaveArgs = parse_args(args)?;
        let chars = args.name.trim().chars().count();
        if !(1..=queries::MAX_NAME_CHARS).contains(&chars) || args.sql.trim().is_empty() {
            return Err(CmdError::invalid_input("err-ask-name", "name"));
        }
        if let Some(profile) = args.profile {
            let query = SavedQuery {
                name: args.name.trim().to_string(),
                question: args.question,
                sql: args.sql,
            };
            return change_profile(app, profile, move |all| {
                match all.iter_mut().find(|q| q.name == query.name) {
                    Some(present) => *present = query,
                    None => all.push(query),
                }
            })
            .await;
        }
        let s = super::catalog::session(app, &ctx)?;
        crate::session::writable(&s)?;
        let now = app.config().clock.now().to_db();
        app.write_queue()
            .submit_file(&s.key, move |file| {
                queries::save(file.conn(), &args.name, &args.question, &args.sql, &now)
                    .map_err(|e| crate::runtime::error::store_error(&e))
            })
            .await?;
        Ok(Value::Null)
    })
}

async fn change_profile(
    app: &App,
    profile: String,
    change: impl FnOnce(&mut Vec<SavedQuery>) + Send + 'static,
) -> CmdResult {
    let store = profiles(app);
    app.write_queue()
        .submit_admin(move || {
            store
                .update_queries(&profile, change)
                .map_err(|e| crate::runtime::error::store_error(&e))
        })
        .await?;
    Ok(Value::Null)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum DeleteArgs {
    Stored { id: i64 },
    InProfile { profile: String, name: String },
}

/// `ai.askDelete`: entfernt eine gespeicherte Abfrage des Crawls oder eines Profils oder einen Eintrag des Verlaufs.
fn ask_delete<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let id = match parse_args(args)? {
            DeleteArgs::Stored { id } => id,
            DeleteArgs::InProfile { profile, name } => {
                return change_profile(app, profile, move |all| all.retain(|q| q.name != name))
                    .await
            }
        };
        let s = super::catalog::session(app, &ctx)?;
        crate::session::writable(&s)?;
        app.write_queue()
            .submit_file(&s.key, move |file| {
                queries::delete(file.conn(), id).map_err(|e| crate::runtime::error::store_error(&e))
            })
            .await?;
        Ok(Value::Null)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-103
    #[test]
    fn the_address_rule_escapes_and_splits_long_lists() {
        assert_eq!(
            escape("https://a.test/x?y=(1)"),
            r"https://a\.test/x\?y=\(1\)"
        );
        let many: Vec<String> = (0..5_000)
            .map(|i| format!("https://shop.example/produkt/{i}?a=1"))
            .collect();
        let RuleNode::Group { children, .. } = address_rule(&many) else {
            panic!("keine Gruppe")
        };
        assert!(children.len() > 1);
        for child in children {
            let RuleNode::Cond { value, .. } = child else {
                panic!("keine Bedingung")
            };
            assert!(value.unwrap().len() < 65_536);
        }
    }

    // spec: AI-103
    #[test]
    fn cells_of_the_website_never_become_formulas_in_csv() {
        let text = |v: &Value, csv| cell(v, csv).1;
        assert_eq!(text(&json!("=1+1"), true), Cell::Text("'=1+1".into()));
        assert_eq!(text(&json!("=1+1"), false), Cell::Text("=1+1".into()));
        assert_eq!(text(&json!(-5), true), Cell::Int(-5));
        assert_eq!(text(&Value::Null, true), Cell::Null);
        assert_eq!(guarded("=kopf", true), "'=kopf");
        assert_eq!(guarded("=kopf", false), "=kopf");
    }
}
