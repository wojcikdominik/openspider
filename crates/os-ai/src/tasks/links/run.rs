//! Voranschlag und Lauf der Linkvorschläge (08 AI-090, AI-091; AI-012 bis AI-020).
//!
//! Je Paar (Quelle, Ziel) ein Request, bei einer abgelehnten Antwort höchstens einer mehr mit den Verstößen. Protokollzeile,
//! Cache und Ergebnis einer Antwort stehen in einer Transaktion; danach wird die Reservierung abgerechnet. Entschiedene Paare
//! (übernommen, abgelehnt) sind kein Eintrag des Laufs.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_model::ai::hook::PageAiFields;
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, Reservation, AREA_AI};
use os_model::CrawlConfig;
use os_store::ai::cache::{CacheRow, Connection, STATUS_REFUSAL, STATUS_SUCCESS};
use os_store::ai::embeddings::EmbeddingSource;
use os_store::ai::link_suggestions::{self as store, LinkCommit, LinkPage, Pair, Suggestion};
use os_store::ai::requests::{RequestDetails, RequestRecord};
use os_store::ai::{answers, questions};
use os_store::{CrawlFile, OpenMode, StoreError};
use serde_json::{json, Value};

use super::candidates::{Graph, Vectors};
use super::check::{self, Links, Verdict};
use super::{template, LinkSettings, Template, SCHEMA_JSON};
use crate::adapters::openrouter::OpenRouterModel;
use crate::cache::{
    canonical_json, input_hash, CacheKey, CacheKeyInput, CacheOptions, ExecutionPath, Lookup,
    ResultCache,
};
use crate::catalog::limits::ProviderLimitsFile;
use crate::catalog::{AnswerTokens, TaskPlan, TaskType};
use crate::cost::estimate::{
    estimate_requests, Calibration, EstimatePath, EstimateTotals, PlannedEntry, PlannedRequest,
    RequestEstimateInput, RequestTaskEstimate,
};
use crate::cost::tokens::{char_count, estimate_input_tokens, text_tokens};
use crate::cost::{
    cache_hit_record, detailed_request_record, raw_output_tokens, reservation_for, LogContext,
    OutcomeDetails, PriceBasis, PriceSource, Rates,
};
use crate::decisions::exec::{ControlState, RunControl, RunEnd, Selection};
use crate::decisions::input::truncate_page_text;
use crate::decisions::routing::plan_with_policy;
use crate::embeddings::run::InputContext;
use crate::policy::{guard, ConsentKey, FieldSet, FieldValues, InputField, PreparedInput};
use crate::provider::{AiProvider, Capabilities, Input, Outcome, Request};
use crate::run::env::RunEnv;
use crate::run::job::{self, JobConfirmation, JobError, RunNotice, Tools};
use crate::run::AdapterSet;
use crate::run_owner::RunOwner;
use crate::schema::{
    run_with_repair_redacted, FailureStatus, RawAnswer, RepairAttempts, ResponseSchema,
    StructuredOutcome,
};
use crate::tasks::prompts::run::rejections;
use crate::tasks::suggest::run::{join_all, with_details, Metered};

const TASK: TaskType = TaskType::LinkAnchor;
/// Höchstlänge eines Zielwerts in der Eingabe (Zeichen).
const MAX_TARGET_TEXT: usize = 300;
/// Runden je Paar: die erste Anfrage und eine Reparatur (AI-091).
const ROUNDS: usize = 2;

/// Liest die Seiten einer Crawl-Datei mit Text (App: `os_engine::ai_input::load_pages`).
pub type PageLoader = Arc<dyn Fn(&Path) -> Result<Vec<PageAiFields>, String> + Send + Sync>;

/// Text einer Seite mit den Stellen (Bytes) ihrer Links darin.
pub type LinkedText = (String, Vec<Range<usize>>);

/// Liest den Text einer Seite mit den Stellen ihrer Links (App: `os_engine::ai_input::linked_text`); `None` ohne gespeichertes HTML.
pub type LinkedTextReader =
    Arc<dyn Fn(&Path, i64) -> Result<Option<LinkedText>, String> + Send + Sync>;

/// Bestimmt den Embedding-Satz einer Datei (App: `os_analyze::semantic::active_set`).
pub type VectorChooser = Arc<
    dyn Fn(&Connection, &CrawlConfig) -> Result<Option<EmbeddingSource>, StoreError> + Send + Sync,
>;

/// Verbindung der Paarsuche zur App: Abbruch und Fortschritt (erledigt, gesamt).
#[derive(Clone)]
pub struct SearchHooks {
    pub cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    pub progress: Arc<dyn Fn(u64, u64) + Send + Sync>,
}

impl Default for SearchHooks {
    fn default() -> Self {
        Self {
            cancelled: Arc::new(|| false),
            progress: Arc::new(|_, _| {}),
        }
    }
}

/// Auftrag.
#[derive(Clone)]
pub struct LinksJob {
    pub crawl_path: PathBuf,
    pub config: CrawlConfig,
    pub settings: LinkSettings,
    pub loader: PageLoader,
    pub linked_text: LinkedTextReader,
    /// `None`, wenn Embeddings ausgeschaltet sind.
    pub vectors: Option<VectorChooser>,
    /// Kosten bestätigt (AI-012).
    pub confirmed: bool,
    /// Auch verweigerte Antworten erneut anfragen (AI-015).
    pub retry_refusals: bool,
    pub search: SearchHooks,
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinksOutcome {
    /// `None`, wenn es kein offenes Paar gab.
    pub run_id: Option<i64>,
    pub end: RunEnd,
    /// Gesendete Requests mit Protokollzeile (ohne Cache-Treffer).
    pub requests: u64,
    pub pairs: usize,
    /// Zeilen der Datei je Status.
    pub statuses: BTreeMap<String, u64>,
    pub commit_errors: Vec<String>,
    /// Abgelehnte Schlüssel und ein vorzeitiges Ende.
    pub notices: Vec<RunNotice>,
}

/// Warum ein Lauf nicht beginnt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinksError {
    /// Keine Seitenvektoren (INTEG-180): Die Funktion steht nicht zur Verfügung.
    NoEmbeddings,
    /// Die Einstellungen nennen ein Segment, das es nicht mehr gibt, oder einen ungültigen Wert.
    Settings(String),
    Job(JobError),
    /// Der Voranschlag wurde abgebrochen.
    Cancelled,
}

impl std::fmt::Display for LinksError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoEmbeddings => f.write_str("keine Embeddings in der Crawl-Datei"),
            Self::Settings(e) => f.write_str(e),
            Self::Job(e) => e.fmt(f),
            Self::Cancelled => f.write_str("abgebrochen"),
        }
    }
}

impl From<StoreError> for LinksError {
    fn from(e: StoreError) -> Self {
        Self::Job(e.into())
    }
}

/// Felder, die ein Request sendet (Einwilligung, AI-018).
pub fn fields() -> FieldSet {
    FieldSet::new([
        InputField::Title,
        InputField::MetaDescription,
        InputField::H1,
        InputField::PageText,
    ])
}

/// Satz der Seitenvektoren, mit dem gerechnet wird; `None` ohne Embeddings oder nach einem Wechsel des Endpunkts.
fn vector_source(
    adapters: &AdapterSet,
    conn: &Connection,
    job: &LinksJob,
) -> Result<Option<EmbeddingSource>, StoreError> {
    let Some(source) = job
        .vectors
        .as_ref()
        .map(|choose| choose(conn, &job.config))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    // Eigene Endpunkte: Nur Vektoren der heutigen Adresse zählen (INTEG-180, Klarstellung 23.12.2026).
    let context = InputContext::of(adapters, &source.provider, &source.model);
    Ok(context.matches(conn, &source)?.then_some(source))
}

/// Paare mit allem, was die Requests brauchen.
struct Prepared {
    pairs: Vec<Pair>,
    pages: HashMap<i64, LinkPage>,
    /// Texte der Quellseiten.
    texts: HashMap<i64, String>,
}

/// `None`, wenn `stopped` die Rechnung beendet hat.
fn prepare(
    tools: &Tools,
    file: &CrawlFile,
    job: &LinksJob,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Result<Option<Prepared>, LinksError> {
    if let Some(field) = job.settings.invalid_field() {
        return Err(LinksError::Settings(field.into()));
    }
    let source =
        vector_source(&tools.adapters, file.conn(), job)?.ok_or(LinksError::NoEmbeddings)?;
    let vectors = Vectors::load(file, &source, stopped)?;
    if stopped() {
        return Ok(None);
    }
    if vectors.is_empty() {
        return Err(LinksError::NoEmbeddings);
    }
    let graph = Graph::load(file, &job.config, &job.settings, vectors).map_err(|e| match e {
        StoreError::InvalidInput(e) => LinksError::Settings(e),
        e => e.into(),
    })?;
    let Some(mut pairs) = graph.remembered_pairs(&job.settings, stopped, &*job.search.progress)
    else {
        return Ok(None);
    };
    let decided = store::decided_pairs(file.conn())?;
    pairs.retain(|p| !decided.contains(&(p.source, p.target)));
    let sources: BTreeSet<i64> = pairs.iter().map(|p| p.source).collect();
    let targets: BTreeSet<i64> = pairs.iter().map(|p| p.target).collect();
    let texts = if pairs.is_empty() {
        HashMap::new()
    } else {
        (job.loader)(&job.crawl_path)
            .map_err(StoreError::InvalidInput)?
            .into_iter()
            .filter(|p| sources.contains(&p.url_id))
            .filter_map(|p| Some((p.url_id, p.page_text?)))
            .collect()
    };
    if stopped() {
        return Ok(None);
    }
    Ok(Some(Prepared {
        pages: graph
            .pages
            .into_iter()
            .filter(|p| targets.contains(&p.url_id))
            .map(|p| (p.url_id, p))
            .collect(),
        pairs,
        texts,
    }))
}

enum Price {
    Rates(Rates),
    OpenRouter(Box<OpenRouterModel>),
}

impl Price {
    fn of(env: &RunEnv, adapters: &AdapterSet, plan: &TaskPlan) -> Option<Self> {
        let model = &plan.model;
        if let Some(m) = adapters
            .openrouter
            .as_ref()
            .filter(|_| model.provider == "openrouter")
            .and_then(|a| a.cached_model(&model.id))
        {
            return Some(Self::OpenRouter(Box::new(m)));
        }
        if model.provider == "ollama" {
            return Some(Self::Rates(crate::adapters::ollama::cloud::rates(model)));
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

/// Zugang und Basisadresse des gewählten Modells.
fn adapter<'a>(set: &'a AdapterSet, provider: &str) -> Option<(&'a dyn AiProvider, String)> {
    fn of<P: AiProvider>(p: &P, url: String) -> Option<(&dyn AiProvider, String)> {
        Some((p, crate::adapters::shared::strip_userinfo(&url)))
    }
    match provider {
        "openai" => {
            let a = set.responses.as_ref()?;
            of(a, a.http().config().base_url.clone())
        }
        "anthropic" => {
            let a = set.anthropic.as_ref()?;
            of(a, a.config().base_url.clone())
        }
        "openrouter" => {
            let a = set.openrouter.as_ref()?;
            of(a, a.config().base_url.clone())
        }
        "ollama" => {
            let a = set.ollama.as_ref()?;
            of(a, a.config().base_url.clone())
        }
        "gemini" => {
            let a = set.gemini.as_ref()?;
            of(a, a.config().base_url.clone())
        }
        custom => {
            let a = set.custom.iter().find(|c| c.id() == custom)?;
            of(a, a.cache_endpoint())
        }
    }
}

/// Aufbereitete Eingabe eines Paars: geschwärzt, gekürzt.
struct Composed {
    text: String,
    /// Eingesetzte Zielwerte; sie gehen in den Cache-Schlüssel ein (AI-091, AI-015).
    params: Value,
    redactions: u32,
}

/// Reservierung eines Requests; beim Verwerfen freigegeben.
struct Hold<'a> {
    ledger: &'a dyn BudgetLedger,
    reservation: Option<Reservation>,
}

impl Hold<'_> {
    fn maximum(&self) -> MicroUsd {
        self.reservation.as_ref().map_or(MicroUsd(0), |r| r.maximum)
    }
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

/// Ein gesendeter Request mit seiner Reservierung und den Angaben für das Protokoll.
struct Sent<'a> {
    hold: Hold<'a>,
    meta: crate::adapters::openai_responses::RequestMeta,
    input_tokens: u64,
    output_tokens: u64,
    redactions: u32,
}

struct Failure<'a> {
    status: AiStatus,
    sent: Option<Box<Sent<'a>>>,
    /// Pause oder Stopp: Das Paar bleibt offen.
    interrupted: bool,
}

impl FailureStatus for Failure<'_> {
    fn failure_status(&self) -> AiStatus {
        self.status.clone()
    }
}

/// Ausgang einer Runde.
enum Round {
    Answer(Value),
    Status(AiStatus),
    Open,
}

/// Gründe, aus denen nichts mehr hinausgeht.
#[derive(Default)]
struct Halts {
    /// Schlüssel abgelehnt oder Kontingent erschöpft.
    provider: Option<AiStatus>,
    /// Budget erreicht; Cache-Treffer und kostenlose Einträge laufen weiter (AI-013, K4-60).
    budget: Option<AiStatus>,
}

struct Session<'a> {
    env: &'a RunEnv,
    tools: &'a Tools,
    job: &'a LinksJob,
    prepared: &'a Prepared,
    plan: Result<TaskPlan, AiStatus>,
    price: Option<Price>,
    overhead: u64,
    fields: FieldSet,
    schema: ResponseSchema,
    generic: BTreeSet<String>,
    halts: RefCell<Halts>,
}

/// Datei, Budget und Steuerung eines Laufs.
struct Run<'a> {
    conn: &'a Connection,
    ledger: &'a dyn BudgetLedger,
    run_id: i64,
    control: RunControl,
    requests: Cell<u64>,
    errors: RefCell<Vec<String>>,
}

impl<'a> Session<'a> {
    fn new(env: &'a RunEnv, tools: &'a Tools, job: &'a LinksJob, prepared: &'a Prepared) -> Self {
        let settings = env.task_settings.get(&TASK).cloned().unwrap_or_default();
        let plan = plan_with_policy(
            TASK,
            &settings,
            &env.defaults,
            &env.provider_states,
            env.policy,
        );
        let overhead = plan.as_ref().ok().map_or(0, |p| {
            ProviderLimitsFile::bundled().map_or(0, |l| {
                l.schema_overhead(&p.model.provider, p.model_ref.endpoint, &p.model.id)
            })
        });
        Self {
            price: plan
                .as_ref()
                .ok()
                .and_then(|p| Price::of(env, &tools.adapters, p)),
            env,
            tools,
            job,
            prepared,
            plan,
            overhead,
            fields: fields(),
            schema: ResponseSchema::new(
                serde_json::from_str(SCHEMA_JSON).expect("bundled link-anchor schema is JSON"),
            )
            .expect("bundled link-anchor schema is valid"),
            generic: check::non_descriptive(&job.config.links.non_descriptive_anchors),
            halts: RefCell::default(),
        }
    }

    fn cache_options(&self) -> CacheOptions {
        job::cache_options(if self.job.retry_refusals {
            Selection::Refusals
        } else {
            Selection::Open
        })
    }

    /// Eingabe eines Paars; `None` ohne Text der Quelle.
    fn compose(&self, source: i64, target: i64) -> Option<Composed> {
        let text = self.prepared.texts.get(&source)?;
        let page = self.prepared.pages.get(&target)?;
        let one_line = |v: &Option<String>| {
            crate::prompt_text::single_line(v.as_deref().unwrap_or_default(), MAX_TARGET_TEXT)
        };
        let values = FieldValues::new()
            .with_text(InputField::Title, one_line(&page.title))
            .with_text(InputField::H1, one_line(&page.h1))
            .with_text(InputField::MetaDescription, one_line(&page.description))
            .with_text(InputField::PageText, text.clone());
        // Erst schwärzen, dann kürzen: So bleibt keine angeschnittene Angabe unerkannt.
        let prepared = PreparedInput::new(&values, &self.fields, &self.tools.redactor);
        let of = |f| prepared.values.text(f).unwrap_or_default();
        let cut = truncate_page_text(of(InputField::PageText), self.job.settings.max_source_chars);
        let paragraphs: Vec<&str> = cut
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if paragraphs.is_empty() {
            return None;
        }
        let paragraphs = paragraphs.join("\n\n");
        let params = json!({
            "target_title": of(InputField::Title),
            "target_h1": of(InputField::H1),
            "target_description": of(InputField::MetaDescription),
        });
        Some(Composed {
            text: template().render_input(|name| match name {
                "page_text" => Some(paragraphs.clone()),
                name => params[name].as_str().map(str::to_string),
            }),
            params,
            redactions: prepared.redactions.total(),
        })
    }

    fn cache_key(&self, plan: &TaskPlan, input: &Composed, feedback: Option<&str>) -> CacheKey {
        let mut params = input.params.clone();
        params["feedback"] = json!(feedback);
        let (endpoint, result_params) = adapter(&self.tools.adapters, &plan.model.provider)
            .map_or_else(
                || (String::new(), json!({})),
                |(a, url)| (url, a.cache_params(&plan.model.id)),
            );
        CacheKey::with_reasoning(
            CacheKeyInput {
                task: TASK.as_str().into(),
                definition_id: template().id.clone(),
                definition_version: template().version.clone(),
                params,
                path: Some(ExecutionPath::StructuredOutput),
                provider: plan.model.provider.clone(),
                model: plan.model.id.clone(),
                endpoint,
                result_params,
                input_hash: input_hash(&[Input::Text {
                    text: input.text.clone(),
                }]),
            },
            plan.reasoning.effective,
        )
    }

    fn source(&self, conn: &Connection, id: i64) -> Result<check::Source, StoreError> {
        let text = self.prepared.texts.get(&id).map_or("", String::as_str);
        let spans = (self.job.linked_text)(&self.job.crawl_path, id)
            .map_err(StoreError::InvalidInput)?
            .filter(|(linked, _)| linked == text)
            .map(|(_, spans)| spans);
        let links = match spans {
            Some(spans) => Links::Spans(spans),
            None => Links::Texts(store::anchors(conn, id)?),
        };
        Ok(check::Source::new(text, &links))
    }

    /// Status aller Paare, solange nichts gesendet werden darf.
    fn standing(&self) -> Option<AiStatus> {
        let plan = match &self.plan {
            Ok(plan) => plan,
            Err(status) => return Some(status.clone()),
        };
        let Some((adapter, _)) = adapter(&self.tools.adapters, &plan.model.provider) else {
            return Some(AiStatus::MissingApiKey);
        };
        if self.price.is_none() {
            return Some(AiStatus::SkippedPriceUnknown);
        }
        if let Some(status) = &self.halts.borrow().provider {
            return Some(status.clone());
        }
        let key = ConsentKey::new(&plan.model.provider, TASK.as_str(), self.fields.clone())
            .with_origin(crate::policy::guard::recipient_origin(adapter, &plan.model));
        (!self.env.consent.check(&key).is_granted()).then_some(AiStatus::PendingConsent)
    }

    fn halt_provider(&self, status: AiStatus) {
        self.halts.borrow_mut().provider.get_or_insert(status);
    }

    fn reserve<'l>(
        &self,
        ledger: &'l dyn BudgetLedger,
        input_tokens: u64,
        max_tokens: u64,
    ) -> Result<Hold<'l>, AiStatus> {
        let amount = self
            .price
            .as_ref()
            .and_then(|p| reservation_for(p.basis(), input_tokens, max_tokens, 0, false))
            .ok_or(AiStatus::SkippedPriceUnknown)?;
        if amount.0 > 0 {
            if let Some(status) = &self.halts.borrow().budget {
                return Err(status.clone());
            }
        }
        let reservation = ledger
            .reserve(BudgetScope::task(AREA_AI, TASK.as_str()), amount)
            .map_err(|e| {
                let status =
                    crate::cost::reserve::status_for(&e).unwrap_or(AiStatus::BudgetExceeded);
                if crate::cost::reserve::stops_all_ai_entries(&e)
                    || crate::cost::reserve::exhausted_task(&e).is_some()
                {
                    self.halts.borrow_mut().budget = Some(status.clone());
                }
                status
            })?;
        Ok(Hold {
            ledger,
            reservation: Some(reservation),
        })
    }

    fn answer_tokens(plan: &TaskPlan) -> u64 {
        plan.answer_tokens
            .unwrap_or(AnswerTokens::Fixed(512))
            .tokens(None)
    }

    /// Ein Request. `Ok` = Antwort zur Schemaprüfung.
    async fn send<'l>(
        &self,
        run: &Run<'l>,
        plan: &TaskPlan,
        input: &Composed,
        instructions: String,
    ) -> Result<(RawAnswer, Sent<'l>), Failure<'l>> {
        let fail = |status, sent: Option<Sent<'l>>| Failure {
            status,
            sent: sent.map(Box::new),
            interrupted: false,
        };
        if !self.may_send(run) {
            return Err(Failure {
                interrupted: true,
                ..fail(AiStatus::Pending, None)
            });
        }
        let Some((adapter, _)) = adapter(&self.tools.adapters, &plan.model.provider) else {
            return Err(fail(AiStatus::MissingApiKey, None));
        };
        let input_tokens = estimate_input_tokens(
            char_count(&input.text) + char_count(&instructions),
            0,
            0,
            self.overhead,
        );
        let output_tokens = raw_output_tokens(Self::answer_tokens(plan), plan.reasoning.effective);
        let mut request = Request {
            model: plan.model.clone(),
            required: Capabilities {
                text: true,
                structured_output: true,
                ..Capabilities::default()
            },
            input: Vec::new(),
            instructions,
            questions: Vec::new(),
            response_schema: Some(self.schema.schema().clone()),
            max_tokens: None,
            temperature: None,
            effort: None,
            reasoning: Default::default(),
        };
        plan.apply_to(&mut request, None);
        let max_tokens = request
            .max_tokens
            .unwrap_or(output_tokens.saturating_mul(2));
        let hold = self
            .reserve(run.ledger, input_tokens, max_tokens)
            .map_err(|status| fail(status, None))?;
        let metered = Metered::new(adapter, &self.tools.limiter, input_tokens);
        let guarded = guard::execute_parts(
            self.env.switch,
            &self.env.consent,
            TASK.as_str(),
            &self.fields,
            vec![Input::Text {
                text: input.text.clone(),
            }],
            input.redactions,
            &metered,
            request,
        )
        .await;
        let captured = metered.take();
        if let Some(rejection) = adapter.rejection() {
            self.halt_provider(rejection.status());
        }
        let was_sent = guarded.sent;
        let sent = captured
            .meta
            .map(|m| with_details(m, &guarded.details))
            .filter(|m| was_sent && m.attempts > 0)
            .map(|meta| Sent {
                hold,
                meta,
                input_tokens,
                output_tokens,
                redactions: guarded.redactions,
            });
        if let Some(e) = captured.final_error.as_ref().filter(|e| e.is_interrupted()) {
            return Err(Failure {
                interrupted: true,
                ..fail(e.log_status(), sent)
            });
        }
        let last = captured.final_error.map(|e| e.status);
        let (answer, status) = match guarded.outcome {
            Outcome::Completed(response) => (
                Some(match response.content {
                    Some(value) => RawAnswer::Json(value),
                    None => RawAnswer::Unparsable {
                        detail: "response has no content".into(),
                    },
                }),
                AiStatus::InvalidOutput,
            ),
            Outcome::Status(AiStatus::Refusal) => (Some(RawAnswer::Refusal), AiStatus::Refusal),
            Outcome::Status(AiStatus::InvalidOutput) => (
                Some(RawAnswer::Unparsable {
                    detail: "response is not valid JSON".into(),
                }),
                AiStatus::InvalidOutput,
            ),
            Outcome::Status(status) => (None, last.unwrap_or(status)),
            Outcome::ProviderFailure(error) => (
                None,
                last.or_else(|| error.status())
                    .unwrap_or(AiStatus::ConnectionFailed),
            ),
            Outcome::Disabled => {
                return Err(Failure {
                    interrupted: true,
                    ..fail(AiStatus::Pending, sent)
                })
            }
        };
        if status == AiStatus::QuotaExceeded {
            self.halt_provider(status.clone());
        }
        match (answer, sent) {
            (Some(answer), Some(sent)) => Ok((answer, sent)),
            (_, sent) => Err(fail(status, sent)),
        }
    }

    fn log_context(
        &self,
        run: &Run<'_>,
        plan: &TaskPlan,
        source: i64,
        redactions: u32,
    ) -> LogContext {
        LogContext {
            run_id: run.run_id,
            timestamp: self.env.clock.now().to_db(),
            task: TASK.as_str().into(),
            provider: plan.model.provider.clone(),
            model: plan.model.id.clone(),
            endpoint: plan.model.endpoint.clone(),
            url_id: Some(source),
            definition_version: Some(template().version.clone()),
            batch_id: None,
            redactions,
        }
    }

    /// Protokollzeile eines Requests (AI-014).
    fn log_row(
        &self,
        run: &Run<'_>,
        plan: &TaskPlan,
        source: i64,
        sent: &Sent<'_>,
        status: AiStatus,
        validator_error: Option<String>,
    ) -> Option<(RequestRecord, RequestDetails)> {
        let mut outcome =
            sent.meta
                .request_outcome(status, sent.input_tokens, sent.output_tokens, 0);
        if validator_error.is_some() {
            outcome.error_message = validator_error;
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
            &self.log_context(run, plan, source, sent.redactions),
            &rates,
            sent.hold.maximum(),
            &outcome,
            &OutcomeDetails {
                reasoning: Some(plan.reasoning.effective),
                reported_cost: None,
                estimated_output_tokens: Some(sent.output_tokens),
            },
        );
        Some((row.record, row.details))
    }

    /// Sendet eine Runde mit höchstens einer Reparatur eines Schemafehlers (AI-021) und bereitet ihre Protokollzeilen vor.
    async fn round<'l>(
        &self,
        run: &Run<'l>,
        plan: &TaskPlan,
        source: i64,
        input: &Composed,
        instructions: &str,
    ) -> (Round, LinkCommit, Vec<(Hold<'l>, MicroUsd)>) {
        let redact = |text: String| match adapter(&self.tools.adapters, &plan.model.provider) {
            Some((a, _)) => a.redact(&text),
            None => text,
        };
        let result =
            run_with_repair_redacted(&self.schema, RepairAttempts::default(), redact, |repair| {
                let text = match repair {
                    Some(r) => format!("{instructions}\n\n{}", r.instruction()),
                    None => instructions.to_string(),
                };
                self.send(run, plan, input, text)
            })
            .await;
        let mut sent: Vec<(Sent<'l>, AiStatus, Option<String>)> = Vec::new();
        let last = result.requests.len().saturating_sub(1);
        let refused = matches!(result.outcome, StructuredOutcome::Refusal);
        for (i, r) in result.requests.into_iter().enumerate() {
            let status = match &r.validator_error {
                Some(_) => AiStatus::InvalidOutput,
                None if refused && i == last => AiStatus::Refusal,
                None => AiStatus::Success,
            };
            sent.push((r.meta, status, r.validator_error));
        }
        let round = match result.outcome {
            StructuredOutcome::Valid(value) => Round::Answer(value),
            StructuredOutcome::Refusal => Round::Status(AiStatus::Refusal),
            StructuredOutcome::InvalidOutput { .. } => Round::Status(AiStatus::InvalidOutput),
            StructuredOutcome::Failed(f) => {
                sent.extend(f.sent.map(|s| (*s, f.status.clone(), None)));
                if f.interrupted {
                    Round::Open
                } else {
                    Round::Status(f.status)
                }
            }
        };
        let mut commit = LinkCommit::default();
        let mut holds = Vec::new();
        for (s, status, error) in sent {
            let cost = match self.log_row(run, plan, source, &s, status, error) {
                Some(row) => {
                    let cost = row.0.cost;
                    commit.requests.push(row);
                    cost
                }
                // Ohne Preis der Antwort zählt vorsichtshalber der reservierte Betrag.
                None => s.hold.maximum(),
            };
            holds.push((s.hold, cost));
        }
        (round, commit, holds)
    }

    /// Speichert eine Runde und rechnet sie ab. Auch eine nicht gespeicherte Antwort ist bezahlt (AI-013, Klarstellung
    /// 23.12.2026).
    fn save(
        &self,
        run: &Run<'_>,
        commit: &LinkCommit,
        holds: Vec<(Hold<'_>, MicroUsd)>,
    ) -> Result<(), StoreError> {
        let saved = store::commit(run.conn, commit);
        let sent = holds.len() as u64;
        if sent > 0 {
            self.tools.limiter.note_save(saved.is_ok());
        }
        for (hold, cost) in holds {
            hold.settle(cost);
        }
        saved?;
        run.requests.set(run.requests.get() + sent);
        Ok(())
    }

    /// Bearbeitet ein Paar bis zum Endstatus; nach Pause oder Stopp bleibt es offen.
    async fn entry(&self, run: &Run<'_>, mut row: Suggestion) -> Result<(), StoreError> {
        let finish = |row: &mut Suggestion, status: String, violations: Vec<String>| {
            row.status = status;
            row.anchor = None;
            row.details.sentence = None;
            row.details.fit = None;
            row.details.violations = violations;
        };
        let only_status = |row: &mut Suggestion, status: &AiStatus| {
            finish(row, status.to_string(), Vec::new());
            store::commit(
                run.conn,
                &LinkCommit {
                    row: Some(row.clone()),
                    ..LinkCommit::default()
                },
            )
        };
        let Some(input) = self.compose(row.source, row.target) else {
            return only_status(&mut row, &AiStatus::SkippedInputUnavailable);
        };
        let source = self.source(run.conn, row.source)?;
        // Ohne neue Antwort bleibt ein fertiger Vorschlag stehen, solange er zum heutigen Text passt.
        let keep = row.is_valid()
            && {
                let stored = json!({"sentence": row.details.sentence, "anchor": row.anchor, "fit": row.details.fit, "abstain": false});
                matches!(
                    check::check(&stored, &source, &self.generic),
                    Verdict::Valid { .. }
                )
            };
        let plan = match &self.plan {
            Ok(plan) => plan,
            Err(_) if keep => return Ok(()),
            Err(status) => return only_status(&mut row, status),
        };
        row.details.model = Some(plan.model.id.clone());
        let cache = ResultCache::new(run.conn, self.cache_options());
        let base = template().instructions();
        let mut feedback: Option<String> = None;
        for n in 1..=ROUNDS {
            let key = self.cache_key(plan, &input, feedback.as_deref());
            let (round, mut commit, holds) = match cache.lookup(&key)? {
                Lookup::Hit { result, status, .. } => {
                    let source_of_price = self
                        .price
                        .as_ref()
                        .and_then(|p| p.basis().actual_rates(0))
                        .map_or(PriceSource::Estimate, |r| r.source);
                    let mut log = cache_hit_record(
                        &self.log_context(run, plan, row.source, input.redactions),
                        source_of_price,
                        0,
                    );
                    let round = if status == AiStatus::Refusal {
                        log.status = AiStatus::Refusal.to_string();
                        Round::Status(AiStatus::Refusal)
                    } else {
                        Round::Answer(result)
                    };
                    let commit = LinkCommit {
                        requests: vec![(log, RequestDetails::default())],
                        ..LinkCommit::default()
                    };
                    (round, commit, Vec::new())
                }
                // Erst hier: Treffer im Cache brauchen weder Einwilligung noch Zugang, es geht nichts hinaus (wie bei Fragen und
                // Vorschlägen mit Text).
                Lookup::Miss => {
                    if let Some(status) = self.standing() {
                        return if keep {
                            Ok(())
                        } else {
                            only_status(&mut row, &status)
                        };
                    }
                    let text = match &feedback {
                        Some(f) => format!("{base}\n\n{f}"),
                        None => base.clone(),
                    };
                    let (round, mut commit, holds) =
                        self.round(run, plan, row.source, &input, &text).await;
                    let cached = match &round {
                        Round::Answer(value) => Some((STATUS_SUCCESS, value.clone())),
                        Round::Status(AiStatus::Refusal) => Some((STATUS_REFUSAL, Value::Null)),
                        _ => None,
                    };
                    commit.cache.extend(cached.map(|(status, value)| CacheRow {
                        cache_key: key.as_str().into(),
                        provider: key.input().provider.clone(),
                        model: key.input().model.clone(),
                        endpoint: key.input().endpoint.clone(),
                        definition_id: key.input().definition_id.clone(),
                        definition_version: key.input().definition_version.clone(),
                        input_hash: key.input().input_hash.clone(),
                        params_hash: key.params_hash().into(),
                        result_json: canonical_json(&value),
                        status: status.into(),
                        created_at: self.env.clock.now().to_db(),
                    }));
                    (round, commit, holds)
                }
            };
            let answer = match round {
                Round::Open => return self.save(run, &commit, holds),
                Round::Status(status) => {
                    let answered = matches!(status, AiStatus::Refusal | AiStatus::InvalidOutput);
                    if answered || !keep {
                        finish(&mut row, status.to_string(), Vec::new());
                        commit.row = Some(row);
                    }
                    return self.save(run, &commit, holds);
                }
                Round::Answer(answer) => answer,
            };
            match check::check(&answer, &source, &self.generic) {
                Verdict::Valid {
                    sentence,
                    anchor,
                    fit,
                } => {
                    finish(&mut row, store::STATUS_VALID.into(), Vec::new());
                    row.anchor = Some(anchor);
                    row.details.sentence = Some(sentence);
                    row.details.fit = Some(fit);
                    commit.row = Some(row);
                    return self.save(run, &commit, holds);
                }
                Verdict::Abstained => {
                    finish(&mut row, store::STATUS_NONE.into(), Vec::new());
                    commit.row = Some(row);
                    return self.save(run, &commit, holds);
                }
                Verdict::Invalid(violations) => {
                    feedback = Some(check::repair_feedback(&answer, &violations));
                    if n == ROUNDS {
                        let status = if violations.contains(&check::FIT_RANGE) {
                            AiStatus::InvalidOutput.to_string()
                        } else {
                            store::STATUS_NO_VALID.into()
                        };
                        let violations = violations.iter().map(|v| (*v).to_string()).collect();
                        finish(&mut row, status, violations);
                        commit.row = Some(row.clone());
                    }
                    self.save(run, &commit, holds)?;
                }
            }
        }
        Ok(())
    }

    /// Weder angehalten noch wegen nicht gespeicherter Antworten am Ende.
    fn may_send(&self, run: &Run<'_>) -> bool {
        run.control.state() == ControlState::Running && !self.tools.limiter.saves_exhausted()
    }

    async fn worker(&self, run: &Run<'_>, queue: &RefCell<VecDeque<Suggestion>>) {
        while self.may_send(run) {
            let Some(row) = queue.borrow_mut().pop_front() else {
                return;
            };
            if let Err(e) = self.entry(run, row).await {
                run.errors.borrow_mut().push(e.to_string());
            }
        }
    }

    /// Pause und Stopp beenden Wartezeiten, laufende Requests werden übernommen. Endet nur beim Abbruch (AI-020).
    async fn watch(&self, control: &RunControl) {
        let mut state = control.subscribe();
        loop {
            let now = *state.borrow_and_update();
            self.tools.limiter.set_halted(now != ControlState::Running);
            if now == ControlState::Aborted {
                return;
            }
            if state.changed().await.is_err() {
                return std::future::pending().await;
            }
        }
    }

    async fn run(&self, run: &Run<'_>, rows: Vec<Suggestion>) -> RunEnd {
        for a in &self.tools.adapters.custom {
            // Ein Lesefehler der Zählung darf die Obergrenze ohne Preis nicht aufheben (AI-013).
            a.resume_unpriced(
                os_store::ai::requests::unpriced_requests(run.conn, run.run_id, a.id())
                    .unwrap_or(u32::MAX),
            );
        }
        let workers = self
            .plan
            .as_ref()
            .map_or(1, |p| self.env.workers(&p.model.provider));
        let queue = RefCell::new(VecDeque::from(rows));
        let work = (0..workers).map(|_| self.worker(run, &queue)).collect();
        tokio::select! {
            biased;
            () = self.watch(&run.control) => {}
            () = join_all(work) => {}
        }
        self.tools.limiter.set_halted(false);
        if self.tools.limiter.saves_exhausted() {
            return RunEnd::SaveFailed;
        }
        end_of(run.control.state())
    }

    /// Zeile des Voranschlags; `None`, wenn es kein Paar gibt oder die Aufgabe nach der Richtlinie nichts senden darf.
    fn estimate(&self, file: &CrawlFile) -> Result<Option<RequestTaskEstimate>, StoreError> {
        let pairs = &self.prepared.pairs;
        if pairs.is_empty() {
            return Ok(None);
        }
        let task = TASK.as_str().to_string();
        let plan = match &self.plan {
            Ok(plan) => plan,
            Err(AiStatus::MissingApiKey) => {
                let model = self.env.defaults.get(TASK).model.as_ref();
                let model = model.map_or_else(String::new, |m| m.model.clone());
                return Ok(Some(RequestTaskEstimate::missing_key(
                    task,
                    model,
                    pairs.len() as u64,
                )));
            }
            Err(_) => return Ok(None),
        };
        let conn = file.conn();
        let cache = ResultCache::new(conn, self.cache_options());
        let mut planned = Vec::with_capacity(pairs.len());
        for p in pairs {
            let Some(input) = self.compose(p.source, p.target) else {
                continue;
            };
            let cached = self.answered(conn, &cache, plan, p, &input)?;
            planned.push(PlannedRequest {
                input_chars: char_count(&input.text),
                images: 0,
                entries: vec![PlannedEntry {
                    // Beantwortete Paare tragen den leeren Schlüssel.
                    cache_key: cached.then(String::new),
                    ..PlannedEntry::default()
                }],
            });
        }
        let known: BTreeSet<String> = [String::new()].into();
        Ok(Some(estimate_requests(
            &RequestEstimateInput {
                task,
                model: plan.model.id.clone(),
                requests: &planned,
                path: EstimatePath::Prompt {
                    instruction_tokens: text_tokens(char_count(&template().instructions())),
                    schema_overhead_tokens: self.overhead,
                    answer: AnswerTokens::Fixed(Self::answer_tokens(plan)),
                    reasoning: plan.reasoning.effective,
                },
                basis: self.price.as_ref().map(Price::basis),
                api_key_present: true,
                calibration: Calibration::from_log(file, &plan.model.provider, &plan.model.id)?,
                output_calibration: crate::cost::output::output_calibration_from_log(
                    file,
                    &plan.model.provider,
                    &plan.model.id,
                    TASK.as_str(),
                    Some(plan.reasoning.effective),
                )?,
                batch_capable: false,
            },
            &known,
        )))
    }

    /// Braucht das Paar keinen Request mehr, weil alle Runden im Cache stehen?
    fn answered(
        &self,
        conn: &Connection,
        cache: &ResultCache<'_>,
        plan: &TaskPlan,
        pair: &Pair,
        input: &Composed,
    ) -> Result<bool, StoreError> {
        let mut feedback: Option<String> = None;
        for _ in 0..ROUNDS {
            let key = self.cache_key(plan, input, feedback.as_deref());
            let Lookup::Hit { result, status, .. } = cache.lookup(&key)? else {
                return Ok(false);
            };
            if status == AiStatus::Refusal {
                return Ok(true);
            }
            let source = self.source(conn, pair.source)?;
            match check::check(&result, &source, &self.generic) {
                Verdict::Invalid(v) => feedback = Some(check::repair_feedback(&result, &v)),
                _ => return Ok(true),
            }
        }
        Ok(true)
    }
}

fn end_of(state: ControlState) -> RunEnd {
    match state {
        ControlState::Running => RunEnd::Completed,
        ControlState::Paused => RunEnd::Paused,
        ControlState::Stopped => RunEnd::Stopped,
        ControlState::Aborted => RunEnd::Aborted,
    }
}

/// Kostenvoranschlag (AI-012): dieselben Paare wie der Lauf, ohne Request und ohne Schreibzugriff.
pub fn estimate(env: &RunEnv, job: &LinksJob) -> Result<Vec<RequestTaskEstimate>, LinksError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadOnly)?;
    let occupancy = file.occupancy(&*env.clock)?;
    if occupancy.foreign_led(std::process::id()) {
        return Err(LinksError::Job(JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        }));
    }
    if file.effective_state(&*env.clock)? == os_model::CrawlState::Incomplete {
        return Err(LinksError::Job(JobError::Interrupted));
    }
    let tools = Tools::new(env);
    let Some(prepared) = prepare(&tools, &file, job, &*job.search.cancelled)? else {
        return Err(LinksError::Cancelled);
    };
    let session = Session::new(env, &tools, job, &prepared);
    Ok(session.estimate(&file)?.into_iter().collect())
}

/// Führt einen Lauf aus. Die Zukunft ist nicht `Send` (SQLite-Verbindung); App: [`run_blocking`].
pub async fn run(env: &RunEnv, job: &LinksJob) -> Result<LinksOutcome, LinksError> {
    // Besitz vor jedem Schreibzugriff (AI-020): unterbrochen oder fremd geführt lehnt ab, ohne die Datei zu ändern.
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let result = run_owned(env, job).await;
    let finished = owner.finish();
    let outcome = result?;
    if outcome.end != RunEnd::SaveFailed {
        finished?;
    }
    Ok(outcome)
}

async fn run_owned(env: &RunEnv, job: &LinksJob) -> Result<LinksOutcome, LinksError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let control = RunControl::new();
    let _registered = crate::run::controls().register(&job.crawl_path, control.clone());
    // Ein Abbruch vor der Anmeldung erreicht `controls().abort` nicht.
    if (job.search.cancelled)() {
        control.abort();
    }
    let lock = crate::run::queue::file_lock(&job.crawl_path);
    let _turn = lock.lock().await;
    let tools = Tools::new(env);
    let _limiter = crate::run::controls().register_limiter(&job.crawl_path, tools.limiter.clone());
    let mut outcome = LinksOutcome {
        run_id: None,
        end: RunEnd::Completed,
        requests: 0,
        pairs: 0,
        statuses: BTreeMap::new(),
        commit_errors: Vec::new(),
        notices: Vec::new(),
    };
    let stopped = || control.state() != ControlState::Running;
    let Some(prepared) = prepare(&tools, &file, job, &stopped)? else {
        outcome.end = end_of(control.state());
        return Ok(outcome);
    };
    outcome.pairs = prepared.pairs.len();
    let session = Session::new(env, &tools, job, &prepared);
    let settings = serde_json::to_string(&job.settings)
        .map_err(|e| StoreError::InvalidInput(e.to_string()))?;
    let rows = store::begin(conn, &prepared.pairs, &settings)?;
    if !rows.is_empty() && env.switch.is_on() {
        let ledger = job::shared_ledger(&job.crawl_path, conn, &job.config.ai.budget)?;
        let run_id = job::begin_run(conn, env, &job.config, &*ledger)?;
        let run = Run {
            conn,
            ledger: &*ledger,
            run_id,
            control: control.clone(),
            requests: Cell::new(0),
            errors: RefCell::default(),
        };
        let end = start(&session, &run, &file, rows).await;
        let closed = answers::finish_run(conn, run_id, &env.clock.now().to_db());
        outcome.end = end?;
        if outcome.end != RunEnd::SaveFailed {
            closed?;
        }
        outcome.run_id = Some(run_id);
        outcome.requests = run.requests.get();
        outcome.commit_errors = run.errors.take();
    }
    outcome.statuses = store::status_counts(conn)?;
    outcome.notices = rejections(&tools.adapters);
    if outcome.end == RunEnd::SaveFailed {
        outcome.notices.push(RunNotice::SaveFailed);
    }
    Ok(outcome)
}

/// Prüft die Bestätigung und bearbeitet die Zeilen.
async fn start(
    session: &Session<'_>,
    run: &Run<'_>,
    file: &CrawlFile,
    rows: Vec<Suggestion>,
) -> Result<RunEnd, StoreError> {
    let confirmation = if session.job.confirmed {
        JobConfirmation::Confirmed
    } else {
        JobConfirmation::Unconfirmed
    };
    let confirmation = job::confirmation_for(run.conn, session.env, run.run_id, confirmation)?;
    if let Some(required) = confirmation.required(run.ledger) {
        if let Some(row) = session.estimate(file)? {
            let unpriced = row.requests > 0 && row.estimate.runs_unpriced();
            let expected = EstimateTotals::of_tasks(&[row.estimate]).expected;
            if unpriced || row.requests > 0 && required(expected) {
                // Ein vorhandener Vorschlag bleibt sichtbar.
                let waiting: Vec<i64> = rows
                    .iter()
                    .filter(|r| !r.is_valid())
                    .map(|r| r.id)
                    .collect();
                store::set_status(
                    run.conn,
                    &waiting,
                    &AiStatus::PendingConfirmation.to_string(),
                )?;
                return Ok(RunEnd::NeedsConfirmation);
            }
        }
    }
    questions::ensure(
        run.conn,
        &template().id,
        &template().version,
        &Template::stored_json(),
    )?;
    Ok(session.run(run, rows).await)
}

/// Wie [`run`] auf einem eigenen Thread mit eigener Laufzeit; Aufruf aus `spawn_blocking`.
pub fn run_blocking(env: RunEnv, job: LinksJob) -> Result<LinksOutcome, LinksError> {
    let failed = |e: String| LinksError::Job(JobError::Store(e));
    std::thread::Builder::new()
        .name("os-ai-links".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| failed(e.to_string()))?
                .block_on(run(&env, &job))
        })
        .map_err(|e| failed(e.to_string()))?
        .join()
        .map_err(|_| failed("Lauf der Linkvorschläge abgestürzt".into()))?
}

/// Hat die Datei passende Seitenvektoren? Davon hängt ab, ob die Funktion angeboten wird (AI-090).
pub fn has_vectors(env: &RunEnv, job: &LinksJob) -> Result<bool, StoreError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadOnly)?;
    let adapters = env.adapters();
    Ok(vector_source(&adapters, file.conn(), job)?.is_some())
}

/// Namen der Segmente der Datei, zur Auswahl der Ziele (AI-090) und der Segmentpaare (AI-093).
pub fn segments(file: &CrawlFile, config: &CrawlConfig) -> Result<Vec<String>, StoreError> {
    job::segment_names(file, config)
}
