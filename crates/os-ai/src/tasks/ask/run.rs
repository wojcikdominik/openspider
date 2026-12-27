//! Ablauf einer Frage: Voranschlag, Budget, ein Request, Protokoll und Cache; dazu die Schleife aus Ausführen und Korrektur.
use std::path::{Path, PathBuf};

use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, AREA_AI};
use os_model::CrawlConfig;
use os_store::ai::cache::{self, CacheRow, STATUS_REFUSAL, STATUS_SUCCESS};
use os_store::ai::{answers, queries, requests};
use os_store::readonly_sql::AiQueryError;
use os_store::{read_api, CrawlFile, OpenMode, StoreError};
use serde_json::{json, Value};

use super::prompt::{self, PROMPT_VERSION};
use super::schema::{describe, samples_block, sent_fields, SAMPLE_COLUMNS};
use super::{
    correctable, AskAnswer, AskError, AskOptions, Attempt, Conversation, FailedQuery,
    MAX_QUESTION_CHARS, ROUNDS,
};
use crate::adapters::openrouter::OpenRouterModel;
use crate::cache::{canonical_json, input_hash, CacheKey, CacheKeyInput, ExecutionPath};
use crate::catalog::limits::ProviderLimitsFile;
use crate::catalog::{AnswerTokens, TaskPlan, TaskType};
use crate::cost::estimate::{
    estimate_requests, Calibration, EstimatePath, PlannedEntry, PlannedRequest,
    RequestEstimateInput, RequestTaskEstimate,
};
use crate::cost::formula::{cost_of, FeeCounts, TokenCounts};
use crate::cost::tokens::{char_count, estimate_input_tokens};
use crate::cost::{
    cache_hit_record, detailed_request_record, raw_output_tokens, reservation_for, LogContext,
    OutcomeDetails, PriceBasis, PriceSource, Rates,
};
use crate::decisions::routing::plan_with_policy;
use crate::policy::{guard, ConsentKey, FieldSet};
use crate::provider::{AiProvider, Capabilities, Input, Outcome, Request};
use crate::run::env::{AdapterSet, RunEnv};
use crate::run::job::{self, JobError};
use crate::run_owner::RunOwner;
use crate::schema::{normalize_value, ResponseSchema};
use crate::tasks::suggest::run::{with_details, Metered};

const TASK: &str = "ask-sql";

enum Price {
    Rates(Rates),
    OpenRouter(Box<OpenRouterModel>),
}

impl Price {
    fn of(env: &RunEnv, adapters: &AdapterSet, plan: &TaskPlan) -> Option<Self> {
        let model = &plan.model;
        let live = adapters
            .openrouter
            .as_ref()
            .filter(|_| model.provider == "openrouter")
            .and_then(|a| a.cached_model(&model.id));
        if let Some(m) = live {
            return Some(Self::OpenRouter(Box::new(m)));
        }
        env.prices
            .rates(&model.provider, &model.id, &model.endpoint)
            .map(Self::Rates)
    }

    fn basis(&self) -> PriceBasis<'_> {
        match self {
            Self::Rates(r) => PriceBasis::Rates(r),
            Self::OpenRouter(m) => PriceBasis::OpenRouter(m),
        }
    }
}

fn adapter<'a>(set: &'a AdapterSet, provider: &str) -> Option<(&'a dyn AiProvider, String)> {
    fn view<P: AiProvider>(
        p: &Option<P>,
        url: impl Fn(&P) -> String,
    ) -> Option<(&dyn AiProvider, String)> {
        p.as_ref().map(|p| (p as &dyn AiProvider, url(p)))
    }
    match provider {
        "openai" => view(&set.responses, |a| a.http().config().base_url.clone()),
        "anthropic" => view(&set.anthropic, |a| a.config().base_url.clone()),
        "openrouter" => view(&set.openrouter, |a| a.config().base_url.clone()),
        "ollama" => view(&set.ollama, |a| a.config().base_url.clone()),
        "gemini" => view(&set.gemini, |a| a.config().base_url.clone()),
        custom => set.custom.iter().find(|c| c.id() == custom).map(|c| {
            let url = c.origin().unwrap_or_default();
            (c as &dyn AiProvider, url)
        }),
    }
}

fn plan(env: &RunEnv) -> Result<TaskPlan, AiStatus> {
    let task = TaskType::AskSql;
    let settings = env.task_settings.get(&task).cloned().unwrap_or_default();
    plan_with_policy(
        task,
        &settings,
        &env.defaults,
        &env.provider_states,
        env.policy,
    )
}

fn schema_overhead(plan: &TaskPlan) -> u64 {
    ProviderLimitsFile::bundled().map_or(0, |l| {
        let m = &plan.model_ref;
        l.schema_overhead(&m.provider, m.endpoint, &m.model)
    })
}

fn answer_tokens(plan: &TaskPlan) -> AnswerTokens {
    plan.answer_tokens.unwrap_or(AnswerTokens::Fixed(1024))
}

/// Eingabe eines Requests.
struct Prepared {
    instructions: String,
    text: String,
    fields: FieldSet,
    redactions: u32,
}

/// Ist die Frage weder leer noch zu lang?
pub fn valid_question(question: &str) -> bool {
    let question = question.trim();
    !question.is_empty() && question.chars().count() <= MAX_QUESTION_CHARS
}

fn prepare(
    env: &RunEnv,
    file: &CrawlFile,
    question: &str,
    failed: &[FailedQuery],
    samples: bool,
) -> Result<Prepared, AskError> {
    let question = question.trim();
    if !valid_question(question) {
        return Err(AskError::Question);
    }
    let redactor = env.redactor();
    let (question, counts) = redactor.redact_text(question);
    let mut redactions = counts.total();
    let mut examples = String::new();
    if samples {
        let columns: Vec<(&str, &str)> = SAMPLE_COLUMNS.iter().map(|(v, c, _)| (*v, *c)).collect();
        let (text, n) = samples_block(&queries::samples(file.conn(), &columns)?, &redactor);
        examples = text;
        redactions += n;
    }
    // Eine Abfrage kann Werte aus der Frage tragen.
    let failed: Vec<FailedQuery> = failed
        .iter()
        .map(|f| {
            let (sql, counts) = redactor.redact_text(&f.sql);
            redactions += counts.total();
            FailedQuery {
                sql,
                error: f.error.clone(),
            }
        })
        .collect();
    Ok(Prepared {
        instructions: prompt::instructions(&describe(&read_api::query_columns(file.conn(), true)?)),
        text: prompt::input(&question, &failed, &examples),
        fields: sent_fields(samples),
        redactions,
    })
}

/// Eine Frage an das Modell: höchstens ein Request (dazu Wiederholungen nach vorübergehenden Fehlern, AI-017). `failed` nennt die
/// bisher gescheiterten Abfragen einer Korrektur. Führt nichts aus.
pub async fn ask(
    env: &RunEnv,
    path: &Path,
    config: &CrawlConfig,
    question: &str,
    failed: &[FailedQuery],
    options: AskOptions,
) -> Result<AskAnswer, AskError> {
    let status = |s| Err(AskError::Status(s));
    if !env.switch.is_on() {
        return status(AiStatus::Pending);
    }
    let plan = plan(env).map_err(AskError::Status)?;
    let adapters = env.adapters();
    let Some((provider, base_url)) = adapter(&adapters, &plan.model.provider) else {
        return status(AiStatus::MissingApiKey);
    };
    let input = {
        let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
        prepare(env, &file, question, failed, options.samples)?
    };
    let key = ConsentKey::new(&plan.model.provider, TASK, input.fields.clone())
        .with_origin(provider.origin());
    if !env.consent.check(&key).is_granted() {
        return status(AiStatus::PendingConsent);
    }
    let Some(price) = Price::of(env, &adapters, &plan) else {
        return status(AiStatus::SkippedPriceUnknown);
    };
    let parts = vec![Input::Text {
        text: input.text.clone(),
    }];
    let cache_key = CacheKey::with_reasoning(
        CacheKeyInput {
            task: TASK.into(),
            definition_id: TASK.into(),
            definition_version: PROMPT_VERSION.into(),
            // Die Beschreibung ändert sich mit der Version der Leseschnittstelle.
            params: json!({ "schema": input_hash(&[Input::Text { text: input.instructions.clone() }]) }),
            path: Some(ExecutionPath::StructuredOutput),
            provider: plan.model.provider.clone(),
            model: plan.model.id.clone(),
            endpoint: crate::adapters::shared::strip_userinfo(&base_url),
            result_params: provider.cache_params(&plan.model.id),
            input_hash: input_hash(&parts),
        },
        plan.reasoning.effective,
    );

    let mut request = Request {
        model: plan.model.clone(),
        required: Capabilities {
            text: true,
            structured_output: true,
            ..Capabilities::default()
        },
        input: Vec::new(),
        instructions: input.instructions.clone(),
        questions: Vec::new(),
        response_schema: Some(prompt::answer_schema()),
        max_tokens: None,
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    };
    plan.apply_to(&mut request, None);
    let tokens_in = estimate_input_tokens(
        char_count(&input.instructions) + char_count(&input.text),
        0,
        0,
        schema_overhead(&plan),
    );
    let tokens_out = raw_output_tokens(answer_tokens(&plan).tokens(None), plan.reasoning.effective);
    let max_tokens = request.max_tokens.unwrap_or(tokens_out.saturating_mul(2));

    let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let hit = cache::get(conn, cache_key.as_str())?;
    if hit.is_none() && !options.cost_confirmed {
        if price.basis().is_unpriced() {
            return Err(AskError::NeedsConfirmation(None));
        }
        let expected = price
            .basis()
            .estimate_rates(tokens_in)
            .map(|rates| {
                let tokens = TokenCounts::plain(tokens_in, tokens_out);
                cost_of(&tokens, FeeCounts::one_request(0), &rates, false).cost
            })
            .unwrap_or_default();
        let ledger = os_store::ai::budget::open_ledger(conn, config.ai.budget.clone(), &[])?;
        let remaining = ledger.snapshot().ok().and_then(|s| s.remaining);
        if expected.0 > 0 && crate::cost::confirmation_required(expected, env.threshold, remaining)
        {
            return Err(AskError::NeedsConfirmation(Some(expected)));
        }
    }

    let owner = RunOwner::start(path, env.owner_kind, env.clock.clone())?;
    let sent = async {
        let ledger = job::shared_ledger(path, conn, &config.ai.budget)?;
        let run_id = job::begin_run(conn, env, config, &*ledger)?;
        let context = LogContext {
            run_id,
            timestamp: env.clock.now().to_db(),
            task: TASK.into(),
            provider: plan.model.provider.clone(),
            model: plan.model.id.clone(),
            endpoint: plan.model.endpoint.clone(),
            url_id: None,
            definition_version: Some(PROMPT_VERSION.into()),
            batch_id: None,
            redactions: input.redactions,
        };
        let end = |outcome| {
            answers::finish_run(conn, run_id, &env.clock.now().to_db())?;
            Ok::<_, StoreError>(outcome)
        };
        if let Some(hit) = hit {
            let source = price
                .basis()
                .actual_rates(0)
                .map_or(PriceSource::Estimate, |r| r.source);
            let mut row = cache_hit_record(&context, source, 0);
            let answer = if hit.status == STATUS_REFUSAL {
                row.status = AiStatus::Refusal.to_string();
                Err(AiStatus::Refusal)
            } else {
                serde_json::from_str(&hit.result_json)
                    .ok()
                    .and_then(|v| answer_of(&v))
                    .ok_or(AiStatus::InvalidOutput)
            };
            requests::insert(conn, &row)?;
            return end(answer.map(|a| (a, MicroUsd(0), true)));
        }
        for a in &adapters.custom {
            let used = requests::unpriced_requests(conn, run_id, a.id()).unwrap_or(u32::MAX);
            a.resume_unpriced(used);
        }
        let Some(amount) = reservation_for(price.basis(), tokens_in, max_tokens, 0, false) else {
            return end(Err(AiStatus::SkippedPriceUnknown));
        };
        let reservation = match ledger.reserve(BudgetScope::task(AREA_AI, TASK), amount) {
            Ok(r) => r,
            Err(e) => {
                let status = crate::cost::reserve::status_for(&e);
                return end(Err(status.unwrap_or(AiStatus::BudgetExceeded)));
            }
        };
        let limiter = env.limiter();
        let metered = Metered::new(provider, &limiter, tokens_in);
        let guarded = guard::execute_parts(
            env.switch,
            &env.consent,
            TASK,
            &input.fields,
            parts,
            input.redactions,
            &metered,
            request,
        )
        .await;
        let captured = metered.take();
        let meta = captured
            .meta
            .map(|meta| with_details(meta, &guarded.details));
        let was_sent = guarded.sent && meta.as_ref().is_some_and(|m| m.attempts > 0);
        let mut invalid = None;
        let answer = match guarded.outcome {
            Outcome::Completed(response) => check(response.content).map_err(|detail| {
                invalid = Some(provider.redact(&detail));
                AiStatus::InvalidOutput
            }),
            Outcome::Status(status) => Err(captured.final_error.map_or(status, |e| e.status)),
            Outcome::ProviderFailure(error) => Err(captured.final_error.map_or_else(
                || error.status().unwrap_or(AiStatus::ConnectionFailed),
                |e| e.status,
            )),
            Outcome::Disabled => Err(AiStatus::Pending),
        };
        if !was_sent {
            let _ = ledger.release(reservation.id);
            return end(answer.and(Err(AiStatus::Pending)));
        }
        let status = answer
            .as_ref()
            .map_or_else(Clone::clone, |_| AiStatus::Success);
        let meta = meta.unwrap_or_default();
        let mut outcome = meta.request_outcome(status.clone(), tokens_in, tokens_out, 0);
        if invalid.is_some() {
            outcome.error_message = invalid;
        }
        let used = meta.usage.as_ref().and_then(|u| u.input_tokens);
        let used = used.unwrap_or(tokens_in);
        let rates = price
            .basis()
            .actual_rates(used)
            .or_else(|| price.basis().estimate_rates(used))
            .ok_or_else(|| StoreError::InvalidInput("Preis unbekannt".into()))?;
        let details = OutcomeDetails {
            reasoning: Some(plan.reasoning.effective),
            reported_cost: None,
            estimated_output_tokens: Some(tokens_out),
        };
        let row = detailed_request_record(&context, &rates, amount, &outcome, &details);
        let cost = row.record.cost;
        let logged = requests::insert_with_details(conn, &row.record, &row.details);
        // Der Request ist bezahlt, auch wenn seine Zeile nicht gespeichert ist (AI-013).
        let _ = ledger.settle(reservation.id, cost);
        logged?;
        let cached = match &answer {
            Ok(answer) => Some((STATUS_SUCCESS, answer.clone())),
            Err(AiStatus::Refusal) => Some((STATUS_REFUSAL, Value::Null)),
            Err(_) => None,
        };
        if let Some((status, result)) = cached {
            cache::put(
                conn,
                &cache_row(&cache_key, status, &result, env.clock.now().to_db()),
            )?;
        }
        end(answer
            .and_then(|v| answer_of(&v).ok_or(AiStatus::InvalidOutput))
            .map(|a| (a, cost, false)))
    }
    .await;
    let finished = owner.finish();
    let sent = sent?;
    finished?;
    let ((sql, explanation, assumptions), cost, cached) = sent.map_err(AskError::Status)?;
    Ok(AskAnswer {
        sql,
        explanation,
        assumptions,
        model: plan.model.id.clone(),
        cost,
        cached,
    })
}

/// Antwort, die dem Schema entspricht; sonst die Meldung der Prüfung.
fn check(content: Option<Value>) -> Result<Value, String> {
    let value = normalize_value(content.ok_or("response has no content")?);
    ResponseSchema::new(prompt::answer_schema())
        .expect("ask-sql schema is valid")
        .validate(&value)
        .map_err(|errors| errors.join("; "))?;
    if value["sql"].as_str().is_none_or(|s| s.trim().is_empty()) {
        return Err("sql must not be empty".into());
    }
    Ok(value)
}

fn answer_of(value: &Value) -> Option<(String, String, Vec<String>)> {
    let text = |key: &str| value[key].as_str().map(|s| s.trim().to_string());
    let assumptions = value["assumptions"].as_array()?;
    Some((
        text("sql")?,
        text("explanation")?,
        assumptions
            .iter()
            .filter_map(|a| a.as_str().map(|s| s.trim().to_string()))
            .filter(|a| !a.is_empty())
            .collect(),
    ))
}

fn cache_row(key: &CacheKey, status: &str, result: &Value, now: String) -> CacheRow {
    let input = key.input();
    CacheRow {
        cache_key: key.as_str().to_string(),
        provider: input.provider.clone(),
        model: input.model.clone(),
        endpoint: input.endpoint.clone(),
        definition_id: input.definition_id.clone(),
        definition_version: input.definition_version.clone(),
        input_hash: input.input_hash.clone(),
        params_hash: key.params_hash().to_string(),
        result_json: canonical_json(result),
        status: status.to_string(),
        created_at: now,
    }
}

/// Zeile des Kostenvoranschlags (AI-012) für einen Request ohne Korrektur.
pub fn estimate_ask(
    env: &RunEnv,
    path: &Path,
    question: &str,
    samples: bool,
) -> Result<RequestTaskEstimate, AskError> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
    let input = prepare(env, &file, question, &[], samples)?;
    let plan = match plan(env) {
        Ok(plan) => plan,
        Err(AiStatus::MissingApiKey) => {
            return Ok(RequestTaskEstimate::missing_key(
                TASK.into(),
                String::new(),
                1,
            ))
        }
        Err(status) => return Err(AskError::Status(status)),
    };
    let adapters = env.adapters();
    let price = Price::of(env, &adapters, &plan);
    let planned = [PlannedRequest {
        input_chars: char_count(&input.instructions) + char_count(&input.text),
        images: 0,
        entries: vec![PlannedEntry::default()],
    }];
    let nothing = std::collections::BTreeSet::<String>::new();
    Ok(estimate_requests(
        &RequestEstimateInput {
            task: TASK.into(),
            model: plan.model.id.clone(),
            requests: &planned,
            path: EstimatePath::Prompt {
                instruction_tokens: 0,
                schema_overhead_tokens: schema_overhead(&plan),
                answer: answer_tokens(&plan),
                reasoning: plan.reasoning.effective,
            },
            basis: price.as_ref().map(Price::basis),
            api_key_present: env.providers.has_key(&plan.model.provider),
            calibration: Calibration::UNCALIBRATED,
            output_calibration: Calibration::UNCALIBRATED,
            batch_capable: false,
        },
        &nothing,
    ))
}

/// Fragt, führt aus und korrigiert (AI-101, AI-104). `earlier` sind gescheiterte Abfragen derselben Frage aus früheren
/// Aufrufen (mit „Vor Ausführung bestätigen“ läuft die Ausführung getrennt); sie zählen als verbrauchte Runden. Ein Fehler
/// vor der ersten Antwort ist `Err`, danach steht er in [`Conversation::stopped`].
pub async fn converse<T>(
    env: &RunEnv,
    path: &Path,
    config: &CrawlConfig,
    question: &str,
    earlier: Vec<FailedQuery>,
    options: AskOptions,
    mut run: impl FnMut(&str) -> Result<T, AiQueryError>,
) -> Result<Conversation<T>, AskError> {
    let rounds = usize::from(options.rounds.min(ROUNDS.1));
    let mut failed = earlier;
    let mut out = Conversation {
        attempts: Vec::new(),
        result: None,
        waits: false,
        stopped: None,
    };
    if failed.len() > rounds {
        return Err(AskError::RoundsUsed);
    }
    loop {
        let answer = match ask(env, path, config, question, &failed, options).await {
            Ok(answer) => answer,
            Err(e) if out.attempts.is_empty() => return Err(e),
            Err(e) => {
                out.stopped = Some(e);
                return Ok(out);
            }
        };
        let sql = answer.sql.clone();
        out.attempts.push(Attempt {
            answer,
            error: None,
        });
        // Nach einem Schreibversuch läuft nichts mehr ohne Bestätigung (AI-104).
        let rejected = failed
            .iter()
            .any(|f| matches!(f.error, AiQueryError::Rejected(_)));
        if options.confirm || rejected {
            out.waits = true;
            return Ok(out);
        }
        match run(&sql) {
            Ok(result) => {
                out.result = Some(result);
                return Ok(out);
            }
            Err(error) => {
                if let Some(last) = out.attempts.last_mut() {
                    last.error = Some(error.clone());
                }
                if failed.len() >= rounds || !correctable(&error) {
                    return Ok(out);
                }
                failed.push(FailedQuery { sql, error });
            }
        }
    }
}

/// Wie [`converse`] auf einem eigenen Thread mit eigener Laufzeit; Aufruf aus `spawn_blocking`.
pub fn converse_blocking<T: Send + 'static>(
    env: RunEnv,
    path: PathBuf,
    config: CrawlConfig,
    question: String,
    earlier: Vec<FailedQuery>,
    options: AskOptions,
    run: impl FnMut(&str) -> Result<T, AiQueryError> + Send + 'static,
) -> Result<Conversation<T>, AskError> {
    let failed = |e: String| AskError::Job(JobError::Store(e));
    std::thread::Builder::new()
        .name("os-ai-ask".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| AskError::Job(JobError::Store(e.to_string())))?;
            runtime.block_on(converse(
                &env, &path, &config, &question, earlier, options, run,
            ))
        })
        .map_err(|e| failed(e.to_string()))?
        .join()
        .unwrap_or_else(|_| Err(failed("Frage abgestürzt".into())))
}
