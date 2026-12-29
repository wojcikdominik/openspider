//! Voranschlag und Lauf des Maßnahmenplans (08 AI-106; AI-012 bis AI-021): je [`CHUNK`] Issues ein Request mit strukturierter
//! Ausgabe. Protokollzeile und Cache stehen in einer Transaktion, danach wird die Reservierung abgerechnet; der fertige Plan
//! liegt in `crawl_meta` unter [`PLAN_META_KEY`].
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use os_model::ai::audit::{ActionPlan, AuditInput, AuditIssue, PLAN_META_KEY};
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, Reservation, AREA_AI};
use os_model::CrawlConfig;
use os_store::ai::answers::{self, ResponseCommit};
use os_store::ai::cache::{self, CacheRow, Connection, STATUS_REFUSAL, STATUS_SUCCESS};
use os_store::ai::requests::{self, RequestDetails, RequestRecord};
use os_store::{CrawlFile, OpenMode, StoreError};
use serde_json::{json, Value};

use super::{Reviewed, CHUNK, PROMPT_VERSION, TASK};
use crate::adapters::openai_responses::RequestMeta;
use crate::adapters::openrouter::OpenRouterModel;
use crate::cache::{canonical_json, input_hash, CacheKey, CacheKeyInput, ExecutionPath};
use crate::catalog::limits::ProviderLimitsFile;
use crate::catalog::{AnswerTokens, TaskPlan, TaskType};
use crate::cost::estimate::{
    estimate_requests, Calibration, EstimatePath, PlannedEntry, PlannedRequest,
    RequestEstimateInput, RequestTaskEstimate, CALIBRATION_WINDOW,
};
use crate::cost::output::output_calibration_from_log;
use crate::cost::tokens::{char_count, estimate_input_tokens};
use crate::cost::{
    cache_hit_record, detailed_request_record, raw_output_tokens, reservation_for, LogContext,
    OutcomeDetails, PriceBasis, PriceSource, Rates,
};
use crate::decisions::exec::{ControlState, RunControl, RunEnd};
use crate::decisions::routing::plan_with_policy;
use crate::policy::{guard, FieldSet};
use crate::provider::{AiProvider, Capabilities, Input, Outcome, Request};
use crate::run::job::{self, JobConfirmation, JobError, RunNotice, Tools};
use crate::run::{AdapterSet, RunEnv};
use crate::run_owner::RunOwner;
use crate::schema::{
    run_with_repair_redacted, FailureStatus, RawAnswer, RepairAttempts, ResponseSchema,
    StructuredOutcome,
};
use crate::tasks::prompts::run::rejections;
use crate::tasks::suggest::run::{with_details, Metered};

/// Auftrag eines Laufs. `input` ist die fertige Erhebung; der Lauf liest selbst keine Crawl-Daten.
#[derive(Debug, Clone)]
pub struct AuditJob {
    pub crawl_path: PathBuf,
    pub config: CrawlConfig,
    pub input: AuditInput,
    pub confirmation: JobConfirmation,
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditOutcome {
    pub run_id: Option<i64>,
    pub end: RunEnd,
    /// Gesendete Requests mit Protokollzeile.
    pub requests: u64,
    /// Status je Block von Issues.
    pub statuses: BTreeMap<String, u64>,
    /// Eingriffe der Zahlprüfung.
    pub removed_numbers: usize,
    /// `None`, wenn das Modell zu keinem Block eine Antwort gab; ein früherer Plan bleibt dann stehen.
    pub plan: Option<ActionPlan>,
    pub commit_errors: Vec<String>,
    pub notices: Vec<RunNotice>,
}

enum Price {
    Rates(Rates),
    OpenRouter(Box<OpenRouterModel>),
}

impl Price {
    fn of(env: &RunEnv, adapters: &AdapterSet, plan: &TaskPlan) -> Option<Self> {
        let (provider, model) = (plan.model.provider.as_str(), plan.model.id.as_str());
        let listed = adapters
            .openrouter
            .as_ref()
            .filter(|_| provider == "openrouter")
            .and_then(|a| a.cached_model(model));
        if let Some(m) = listed {
            return Some(Self::OpenRouter(Box::new(m)));
        }
        if provider == "ollama" {
            return Some(Self::Rates(crate::adapters::ollama::cloud::rates(
                &plan.model,
            )));
        }
        env.prices
            .rates(provider, model, &plan.model.endpoint)
            .map(Self::Rates)
    }

    fn basis(&self) -> PriceBasis<'_> {
        match self {
            Self::Rates(r) => PriceBasis::Rates(r),
            Self::OpenRouter(m) => PriceBasis::OpenRouter(m),
        }
    }
}

/// Text-Adapter und Adresse des Anbieters.
fn adapter<'a>(set: &'a AdapterSet, provider: &str) -> Option<(&'a dyn AiProvider, String)> {
    let (adapter, url): (&dyn AiProvider, String) = match provider {
        "openai" => {
            let a = set.responses.as_ref()?;
            (a, a.http().config().base_url.clone())
        }
        "anthropic" => {
            let a = set.anthropic.as_ref()?;
            (a, a.config().base_url.clone())
        }
        "openrouter" => {
            let a = set.openrouter.as_ref()?;
            (a, a.config().base_url.clone())
        }
        "ollama" => {
            let a = set.ollama.as_ref()?;
            (a, a.config().base_url.clone())
        }
        "gemini" => {
            let a = set.gemini.as_ref()?;
            (a, a.config().base_url.clone())
        }
        custom => {
            let a = set.custom.iter().find(|a| a.id() == custom)?;
            (a, a.cache_endpoint())
        }
    };
    Some((adapter, crate::adapters::shared::strip_userinfo(&url)))
}

/// Reservierung eines Requests; beim Verwerfen freigegeben.
struct Hold<'a> {
    ledger: &'a dyn BudgetLedger,
    reservation: Option<Reservation>,
}

impl Hold<'_> {
    fn settle(mut self, cost: MicroUsd) {
        if let Some(r) = self.reservation.take() {
            let _ = self.ledger.settle(r.id, cost);
        }
    }
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        if let Some(r) = self.reservation.take() {
            let _ = self.ledger.release(r.id);
        }
    }
}

/// Ein gesendeter Request.
struct Sent<'a> {
    hold: Hold<'a>,
    amount: MicroUsd,
    meta: RequestMeta,
    input_tokens: u64,
    output_tokens: u64,
    redactions: u32,
}

struct Failure<'a> {
    status: AiStatus,
    sent: Option<Box<Sent<'a>>>,
    /// Pause oder Stopp: kein Ergebnis.
    open: bool,
}

impl FailureStatus for Failure<'_> {
    fn failure_status(&self) -> AiStatus {
        self.status.clone()
    }
}

/// Was für alle Blöcke eines Laufs feststeht.
struct Session<'a> {
    env: &'a RunEnv,
    tools: &'a Tools,
    input: &'a AuditInput,
    fields: FieldSet,
    instructions: String,
    plan: TaskPlan,
    price: Option<Price>,
    overhead: u64,
}

/// Datei und Budget eines Laufs.
struct Run<'a> {
    conn: &'a Connection,
    ledger: &'a dyn BudgetLedger,
    run_id: i64,
    control: &'a RunControl,
    requests: Cell<u64>,
    errors: RefCell<Vec<String>>,
    /// Status nach erreichtem Budget: Danach laufen nur Requests mit Reservierung 0 und Cache-Treffer weiter (AI-013, K4-60).
    exhausted: RefCell<Option<AiStatus>>,
}

/// Ergebnis eines Blocks; `None` = offen (Pause oder Stopp).
type ChunkResult = Option<(AiStatus, Option<Reviewed>)>;

impl<'a> Session<'a> {
    fn new(env: &'a RunEnv, tools: &'a Tools, input: &'a AuditInput) -> Result<Self, AiStatus> {
        let settings = env
            .task_settings
            .get(&TaskType::AuditSummary)
            .cloned()
            .unwrap_or_default();
        let plan = plan_with_policy(
            TaskType::AuditSummary,
            &settings,
            &env.defaults,
            &env.provider_states,
            env.policy,
        )?;
        let overhead = ProviderLimitsFile::bundled().map_or(0, |l| {
            l.schema_overhead(
                &plan.model_ref.provider,
                plan.model_ref.endpoint,
                &plan.model_ref.model,
            )
        });
        Ok(Self {
            price: Price::of(env, &tools.adapters, &plan),
            fields: super::fields(&input.options),
            instructions: super::instructions(&input.options),
            env,
            tools,
            input,
            plan,
            overhead,
        })
    }

    fn answer_tokens(&self) -> u64 {
        self.plan
            .answer_tokens
            .unwrap_or(AnswerTokens::Fixed(8192))
            .tokens(None)
    }

    fn cache_key(&self, text: &str) -> CacheKey {
        let model = &self.plan.model;
        let found = adapter(&self.tools.adapters, &model.provider);
        CacheKey::with_reasoning(
            CacheKeyInput {
                task: TASK.into(),
                definition_id: TASK.into(),
                definition_version: PROMPT_VERSION.into(),
                params: json!({
                    "language": self.input.options.language,
                    "audience": self.input.options.audience,
                }),
                path: Some(ExecutionPath::StructuredOutput),
                provider: model.provider.clone(),
                model: model.id.clone(),
                result_params: found
                    .as_ref()
                    .map_or_else(|| json!({}), |(a, _)| a.cache_params(&model.id)),
                endpoint: found.map(|(_, url)| url).unwrap_or_default(),
                input_hash: input_hash(&[Input::Text { text: text.into() }]),
            },
            self.plan.reasoning.effective,
        )
    }

    /// Voranschlag über dieselben Requests wie der Lauf (AI-012).
    fn estimate(&self, file: &CrawlFile) -> Result<RequestTaskEstimate, StoreError> {
        let mut cached = BTreeSet::new();
        let mut requests = Vec::new();
        for chunk in self.input.issues.chunks(CHUNK) {
            let text = super::input_text(self.input, chunk);
            let key = self.cache_key(&text).as_str().to_string();
            if cache::get(file.conn(), &key)?.is_some() {
                cached.insert(key.clone());
            }
            requests.push(PlannedRequest {
                input_chars: char_count(&text) + char_count(&self.instructions),
                images: 0,
                entries: vec![PlannedEntry {
                    cache_key: Some(key),
                    ..PlannedEntry::default()
                }],
            });
        }
        let model = &self.plan.model;
        let samples = requests::calibration_samples(
            file.conn(),
            &model.provider,
            &model.id,
            CALIBRATION_WINDOW,
        )?;
        Ok(estimate_requests(
            &RequestEstimateInput {
                task: TASK.into(),
                model: model.id.clone(),
                requests: &requests,
                path: EstimatePath::Prompt {
                    instruction_tokens: 0,
                    schema_overhead_tokens: self.overhead,
                    answer: AnswerTokens::Fixed(self.answer_tokens()),
                    reasoning: self.plan.reasoning.effective,
                },
                basis: self.price.as_ref().map(Price::basis),
                api_key_present: true,
                calibration: Calibration::from_samples(samples),
                output_calibration: output_calibration_from_log(
                    file,
                    &model.provider,
                    &model.id,
                    TASK,
                    Some(self.plan.reasoning.effective),
                )?,
                batch_capable: false,
            },
            &cached,
        ))
    }

    fn log_context(&self, run: &Run<'_>, redactions: u32) -> LogContext {
        LogContext {
            run_id: run.run_id,
            timestamp: self.env.clock.now().to_db(),
            task: TASK.into(),
            provider: self.plan.model.provider.clone(),
            model: self.plan.model.id.clone(),
            endpoint: self.plan.model.endpoint.clone(),
            url_id: None,
            definition_version: Some(PROMPT_VERSION.into()),
            batch_id: None,
            redactions,
        }
    }

    async fn send<'r>(
        &self,
        run: &Run<'r>,
        text: &str,
        instructions: String,
        schema: Value,
    ) -> Result<(RawAnswer, Option<Sent<'r>>), Failure<'r>> {
        let stopped = |status: AiStatus, open: bool| Failure {
            status,
            sent: None,
            open,
        };
        if run.control.state() != ControlState::Running {
            return Err(stopped(AiStatus::Pending, true));
        }
        let Some((provider, _)) = adapter(&self.tools.adapters, &self.plan.model.provider) else {
            return Err(stopped(AiStatus::MissingApiKey, false));
        };
        let price = self
            .price
            .as_ref()
            .ok_or_else(|| stopped(AiStatus::SkippedPriceUnknown, false))?;
        let input_tokens = estimate_input_tokens(
            char_count(text) + char_count(&instructions),
            0,
            0,
            self.overhead,
        );
        let output_tokens = raw_output_tokens(self.answer_tokens(), self.plan.reasoning.effective);
        let mut request = Request {
            model: self.plan.model.clone(),
            required: Capabilities {
                text: true,
                structured_output: true,
                ..Capabilities::default()
            },
            input: Vec::new(),
            instructions,
            questions: Vec::new(),
            response_schema: Some(schema),
            max_tokens: None,
            temperature: None,
            effort: None,
            reasoning: Default::default(),
        };
        self.plan.apply_to(&mut request, None);
        let max_tokens = request
            .max_tokens
            .unwrap_or(output_tokens.saturating_mul(2));
        let amount = reservation_for(price.basis(), input_tokens, max_tokens, 0, false)
            .ok_or_else(|| stopped(AiStatus::SkippedPriceUnknown, false))?;
        if let Some(status) = run.exhausted.borrow().clone().filter(|_| amount.0 > 0) {
            return Err(stopped(status, false));
        }
        let reservation = run
            .ledger
            .reserve(BudgetScope::task(AREA_AI, TASK), amount)
            .map_err(|e| {
                let status =
                    crate::cost::reserve::status_for(&e).unwrap_or(AiStatus::BudgetExceeded);
                *run.exhausted.borrow_mut() = Some(status.clone());
                stopped(status, false)
            })?;
        let hold = Hold {
            ledger: run.ledger,
            reservation: Some(reservation),
        };
        let metered = Metered::new(provider, &self.tools.limiter, input_tokens);
        let guarded = guard::execute_parts(
            self.env.switch,
            &self.env.consent,
            TASK,
            &self.fields,
            vec![Input::Text { text: text.into() }],
            0,
            &metered,
            request,
        )
        .await;
        let captured = metered.take();
        let sent = captured
            .meta
            .map(|m| with_details(m, &guarded.details))
            .filter(|m| guarded.sent && m.attempts > 0)
            .map(|meta| Sent {
                hold,
                amount,
                meta,
                input_tokens,
                output_tokens,
                redactions: guarded.redactions,
            });
        if let Some(e) = captured.final_error.as_ref().filter(|e| e.is_interrupted()) {
            return Err(Failure {
                status: e.log_status(),
                sent: sent.map(Box::new),
                open: true,
            });
        }
        let unparsable = |detail: &str| RawAnswer::Unparsable {
            detail: detail.into(),
        };
        let status = match guarded.outcome {
            Outcome::Completed(response) => {
                let raw = match response.content {
                    Some(value) => RawAnswer::Json(value),
                    None => unparsable("response has no content"),
                };
                return Ok((raw, sent));
            }
            Outcome::Status(AiStatus::Refusal) => return Ok((RawAnswer::Refusal, sent)),
            Outcome::Status(AiStatus::InvalidOutput) if sent.is_some() => {
                return Ok((unparsable("response is not valid JSON"), sent));
            }
            Outcome::Status(status) => status,
            Outcome::ProviderFailure(error) => error.status().unwrap_or(AiStatus::ConnectionFailed),
            Outcome::Disabled => return Err(stopped(AiStatus::Pending, true)),
        };
        Err(Failure {
            status: captured.final_error.map_or(status, |e| e.status),
            sent: sent.map(Box::new),
            open: false,
        })
    }

    fn row(
        &self,
        run: &Run<'_>,
        sent: &Sent<'_>,
        status: AiStatus,
        note: Option<String>,
    ) -> Option<(RequestRecord, RequestDetails)> {
        let mut outcome =
            sent.meta
                .request_outcome(status, sent.input_tokens, sent.output_tokens, 0);
        if note.is_some() {
            outcome.error_message = note;
        }
        let tokens = sent
            .meta
            .usage
            .as_ref()
            .and_then(|u| u.input_tokens)
            .unwrap_or(sent.input_tokens);
        let basis = self.price.as_ref()?.basis();
        let rates = basis
            .actual_rates(tokens)
            .or_else(|| basis.estimate_rates(tokens))?;
        let row = detailed_request_record(
            &self.log_context(run, sent.redactions),
            &rates,
            sent.amount,
            &outcome,
            &OutcomeDetails {
                reasoning: Some(self.plan.reasoning.effective),
                reported_cost: None,
                estimated_output_tokens: Some(sent.output_tokens),
            },
        );
        Some((row.record, row.details))
    }

    /// Ein Block von Issues: Cache, sonst Request mit Schema-Prüfung und Reparaturversuch, dann Zahlprüfung.
    async fn chunk(&self, run: &Run<'_>, issues: &[AuditIssue]) -> Result<ChunkResult, StoreError> {
        let text = super::input_text(self.input, issues);
        let key = self.cache_key(&text);
        let note = |r: &Reviewed| {
            (r.removed > 0).then(|| format!("fact check removed {} numbers", r.removed))
        };
        if let Some(hit) = cache::get(run.conn, key.as_str())? {
            let reviewed = (hit.status != STATUS_REFUSAL)
                .then(|| serde_json::from_str(&hit.result_json).ok())
                .flatten()
                .map(|v: Value| super::review(self.input, issues, &v));
            let status = match reviewed {
                Some(_) => AiStatus::SuccessCached,
                None => AiStatus::Refusal,
            };
            let source = self
                .price
                .as_ref()
                .and_then(|p| p.basis().actual_rates(0))
                .map_or(PriceSource::Estimate, |r| r.source);
            let mut row = cache_hit_record(&self.log_context(run, 0), source, 0);
            row.status = status.to_string();
            row.error_message = reviewed.as_ref().and_then(note);
            let requests = [(row, RequestDetails::default())];
            commit(run.conn, &requests, &[])?;
            return Ok(Some((status, reviewed)));
        }
        let schema = ResponseSchema::new(super::schema()).expect("Antwortschema ist gültig");
        let provider = adapter(&self.tools.adapters, &self.plan.model.provider).map(|(a, _)| a);
        let redact = |t: String| provider.map_or(t.clone(), |p| p.redact(&t));
        let answer =
            run_with_repair_redacted(&schema, RepairAttempts::default(), redact, |repair| {
                let mut instructions = self.instructions.clone();
                if let Some(repair) = &repair {
                    instructions.push_str("\n\n");
                    instructions.push_str(&repair.instruction());
                }
                self.send(run, &text, instructions, schema.schema().clone())
            })
            .await;
        let mut sent = Vec::new();
        for request in answer.requests {
            let status = match (&request.validator_error, &answer.outcome) {
                (Some(_), _) => AiStatus::InvalidOutput,
                (None, StructuredOutcome::Refusal) => AiStatus::Refusal,
                _ => AiStatus::Success,
            };
            sent.extend(request.meta.map(|s| (s, status, request.validator_error)));
        }
        let mut cached = None;
        let result: ChunkResult = match answer.outcome {
            StructuredOutcome::Valid(value) => {
                let reviewed = super::review(self.input, issues, &value);
                if let Some(last) = sent.last_mut() {
                    last.2 = note(&reviewed);
                }
                cached = Some((STATUS_SUCCESS, canonical_json(&value)));
                Some((AiStatus::Success, Some(reviewed)))
            }
            StructuredOutcome::Refusal => {
                cached = Some((STATUS_REFUSAL, "null".to_string()));
                Some((AiStatus::Refusal, None))
            }
            StructuredOutcome::InvalidOutput { .. } => Some((AiStatus::InvalidOutput, None)),
            StructuredOutcome::Failed(failure) => {
                if let Some(s) = failure.sent {
                    sent.push((*s, failure.status.clone(), None));
                }
                (!failure.open).then_some((failure.status, None))
            }
        };
        let cached = cached.map(|(status, result_json)| CacheRow {
            cache_key: key.as_str().into(),
            provider: key.input().provider.clone(),
            model: key.input().model.clone(),
            endpoint: key.input().endpoint.clone(),
            definition_id: key.input().definition_id.clone(),
            definition_version: key.input().definition_version.clone(),
            input_hash: key.input().input_hash.clone(),
            params_hash: key.params_hash().into(),
            result_json,
            status: status.into(),
            created_at: self.env.clock.now().to_db(),
        });
        let mut rows = Vec::new();
        let mut holds = Vec::new();
        for (s, status, message) in sent {
            let row = self.row(run, &s, status, message);
            let cost = row.as_ref().map_or(s.amount, |(r, _)| r.cost);
            holds.push((s.hold, cost));
            rows.extend(row);
        }
        let saved = commit(run.conn, &rows, cached.as_slice());
        // Auch eine nicht gespeicherte Antwort ist bezahlt und zählt zum Budget (AI-013, Klarstellung 23.12.2026).
        if !holds.is_empty() {
            self.tools.limiter.note_save(saved.is_ok());
        }
        for (hold, cost) in holds {
            hold.settle(cost);
        }
        run.requests.set(run.requests.get() + rows.len() as u64);
        saved?;
        Ok(result)
    }

    /// Alle Blöcke nacheinander. Ein abgelehnter Schlüssel oder ein erschöpftes Kontingent beendet das Senden.
    async fn all(&self, run: &Run<'_>, results: &RefCell<Vec<(AiStatus, Option<Reviewed>)>>) {
        let mut halt: Option<AiStatus> = None;
        for issues in self.input.issues.chunks(CHUNK) {
            if let Some(status) = &halt {
                results.borrow_mut().push((status.clone(), None));
                continue;
            }
            if run.control.state() != ControlState::Running || self.tools.limiter.saves_exhausted()
            {
                return;
            }
            match self.chunk(run, issues).await {
                Ok(Some((status, reviewed))) => {
                    let rejected = adapter(&self.tools.adapters, &self.plan.model.provider)
                        .and_then(|(a, _)| a.rejection())
                        .map(|r| r.status());
                    halt = rejected
                        .or_else(|| (status == AiStatus::QuotaExceeded).then(|| status.clone()));
                    results.borrow_mut().push((status, reviewed));
                }
                Ok(None) => return,
                Err(e) => run.errors.borrow_mut().push(e.to_string()),
            }
        }
    }
}

fn commit(
    conn: &Connection,
    requests: &[(RequestRecord, RequestDetails)],
    cache: &[CacheRow],
) -> Result<(), StoreError> {
    answers::commit_response(
        conn,
        &ResponseCommit {
            requests,
            answers: &[],
            cache,
        },
        &|| Ok(()),
    )
    .map(|_| ())
}

/// Pause und Stopp beenden Wartezeiten, laufende Requests werden übernommen. Endet nur beim Abbruch (AI-020).
async fn watch(tools: &Tools, control: &RunControl) {
    let mut state = control.subscribe();
    loop {
        let now = *state.borrow_and_update();
        tools.limiter.set_halted(now != ControlState::Running);
        if now == ControlState::Aborted {
            return;
        }
        if state.changed().await.is_err() {
            return std::future::pending().await;
        }
    }
}

/// Zuletzt gespeicherter Plan der Datei.
pub fn load_plan(file: &CrawlFile) -> Result<Option<ActionPlan>, StoreError> {
    Ok(file
        .get_meta(PLAN_META_KEY)?
        .and_then(|json| serde_json::from_str(&json).ok()))
}

/// Kostenvoranschlag (AI-012) ohne Request und ohne Schreibzugriff.
pub fn estimate_audit(env: &RunEnv, job: &AuditJob) -> Result<RequestTaskEstimate, JobError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadOnly)?;
    let occupancy = file.occupancy(&*env.clock)?;
    if occupancy.foreign_led(std::process::id()) {
        return Err(JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        });
    }
    if file.effective_state(&*env.clock)? == os_model::CrawlState::Incomplete {
        return Err(JobError::Interrupted);
    }
    let tools = Tools::new(env);
    match Session::new(env, &tools, &job.input) {
        Ok(session) => Ok(session.estimate(&file)?),
        Err(_) => Ok(RequestTaskEstimate::missing_key(
            TASK.into(),
            String::new(),
            job.input.issues.chunks(CHUNK).len() as u64,
        )),
    }
}

/// Führt einen Lauf aus und speichert den Plan. Die Zukunft ist nicht `Send` (SQLite-Verbindung); siehe
/// [`run_audit_blocking`].
pub async fn run_audit(env: &RunEnv, job: &AuditJob) -> Result<AuditOutcome, JobError> {
    // Besitz vor jedem Schreibzugriff (AI-020).
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let result = run_owned(env, job, &job.crawl_path).await;
    let finished = owner.finish();
    let outcome = result?;
    if outcome.end != RunEnd::SaveFailed {
        finished?;
    }
    Ok(outcome)
}

async fn run_owned(env: &RunEnv, job: &AuditJob, path: &Path) -> Result<AuditOutcome, JobError> {
    let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let control = RunControl::new();
    let _registered = crate::run::controls().register(path, control.clone());
    let lock = crate::run::queue::file_lock(path);
    let _turn = lock.lock().await;
    let tools = Tools::new(env);
    let _limiter = crate::run::controls().register_limiter(path, tools.limiter.clone());
    let mut outcome = AuditOutcome {
        run_id: None,
        end: RunEnd::Completed,
        requests: 0,
        statuses: BTreeMap::new(),
        removed_numbers: 0,
        plan: None,
        commit_errors: Vec::new(),
        notices: Vec::new(),
    };
    let blocks = job.input.issues.chunks(CHUNK).len() as u64;
    if blocks == 0 || !env.switch.is_on() {
        return Ok(outcome);
    }
    let session = match Session::new(env, &tools, &job.input) {
        Ok(session) => session,
        Err(status) => {
            outcome.statuses.insert(status.to_string(), blocks);
            return Ok(outcome);
        }
    };
    let ledger = job::shared_ledger(path, conn, &job.config.ai.budget)?;
    let run_id = job::begin_run(conn, env, &job.config, &*ledger)?;
    outcome.run_id = Some(run_id);
    let run = Run {
        conn,
        ledger: &*ledger,
        run_id,
        control: &control,
        requests: Cell::new(0),
        errors: RefCell::default(),
        exhausted: RefCell::default(),
    };
    let results = RefCell::new(Vec::new());
    let end = execute(env, job, &file, &session, &run, &results).await;
    // Immer abschließen: „Fortsetzen“ der Decision-Fragen nimmt die jüngste offene Laufzeile.
    let closed = answers::finish_run(conn, run_id, &env.clock.now().to_db());
    outcome.end = end?;
    let failed = outcome.end == RunEnd::SaveFailed;
    if !failed {
        closed?;
    }
    outcome.requests = run.requests.get();
    outcome.commit_errors = run.errors.take();
    let mut reviewed = Vec::new();
    for (status, answer) in results.into_inner() {
        *outcome.statuses.entry(status.to_string()).or_default() += 1;
        reviewed.extend(answer);
    }
    outcome.removed_numbers = reviewed.iter().map(|r| r.removed).sum();
    if outcome.end == RunEnd::Completed && !reviewed.is_empty() {
        let model = &session.plan.model;
        let plan = super::assemble(
            &job.input,
            reviewed,
            format!("{}/{}", model.provider, model.id),
            &job.config.ai.policy,
            env.clock.now().to_db(),
        );
        let json = serde_json::to_string(&plan).map_err(|e| JobError::Store(e.to_string()))?;
        file.set_meta(PLAN_META_KEY, &json)?;
        outcome.plan = Some(plan);
    }
    outcome.notices = rejections(&tools.adapters);
    if failed {
        outcome.notices.push(RunNotice::SaveFailed);
    }
    Ok(outcome)
}

async fn execute(
    env: &RunEnv,
    job: &AuditJob,
    file: &CrawlFile,
    session: &Session<'_>,
    run: &Run<'_>,
    results: &RefCell<Vec<(AiStatus, Option<Reviewed>)>>,
) -> Result<RunEnd, StoreError> {
    let confirmation = job::confirmation_for(run.conn, env, run.run_id, job.confirmation)?;
    if let Some(required) = confirmation.required(run.ledger) {
        let row = session.estimate(file)?;
        let expected = row.estimate.expected.unwrap_or(MicroUsd(0));
        if row.requests > 0 && (row.estimate.runs_unpriced() || required(expected)) {
            return Ok(RunEnd::NeedsConfirmation);
        }
    }
    for a in &session.tools.adapters.custom {
        // Ein Lesefehler der Zählung darf die Obergrenze ohne Preis nicht aufheben (AI-013).
        a.resume_unpriced(
            requests::unpriced_requests(run.conn, run.run_id, a.id()).unwrap_or(u32::MAX),
        );
    }
    tokio::select! {
        biased;
        () = watch(session.tools, run.control) => {}
        () = session.all(run, results) => {}
    }
    session.tools.limiter.set_halted(false);
    Ok(match run.control.state() {
        _ if session.tools.limiter.saves_exhausted() => RunEnd::SaveFailed,
        ControlState::Running => RunEnd::Completed,
        ControlState::Paused => RunEnd::Paused,
        ControlState::Stopped => RunEnd::Stopped,
        ControlState::Aborted => RunEnd::Aborted,
    })
}

/// Wie [`run_audit`] auf einem eigenen Thread mit eigener Laufzeit; blockiert bis zum Ende. Aufruf aus `spawn_blocking`.
pub fn run_audit_blocking(env: RunEnv, job: AuditJob) -> Result<AuditOutcome, JobError> {
    let failed = JobError::Store;
    std::thread::Builder::new()
        .name("os-ai-audit".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| JobError::Store(e.to_string()))?
                .block_on(run_audit(&env, &job))
        })
        .map_err(|e| failed(e.to_string()))?
        .join()
        .map_err(|_| failed("Lauf des Maßnahmenplans abgestürzt".into()))?
}
