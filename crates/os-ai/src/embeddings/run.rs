//! Anbieterlauf für die Seitenvektoren einer Crawl-Datei (04 INTEG-180, INTEG-188; 08 AI-008, AI-012, AI-013, AI-018, AI-020).
//!
//! Quelle ist der mitgelieferte Prompt [`PAGE_EMBEDDING_PROMPT`]: Seitentext des Inhaltsbereichs, geschwärzt (AI-024), danach auf
//! 5.000 Codepoints gekürzt. Anbieter und Modell kommen aus der Modellwahl der Aufgabe `embedding` (AI-011). Ist unter
//! `embeddings.source_prompt` ein eigener Prompt der Kategorie Embeddings gewählt, kommen Eingabe, Begrenzung, Anbieter, Modell und
//! Dimension von ihm ([`Source`]); alles Übrige ist gleich.
//!
//! * **Wer eine Anfrage braucht:** Seiten der Vergleichsmenge (INTEG-184) ohne Vektor zum heutigen Text. Gleicher Text-Hash heißt
//!   keine Anfrage, auch nach einem Modellwechsel und zurück, weil jeder Satz stehen bleibt. Gleiche Texte mehrerer Seiten gehen
//!   einmal hinaus. Der Zwischenspeicher ist `ai_embeddings` selbst; `ai_cache` hielte jeden Vektor ein zweites Mal als JSON.
//! * **Bündel:** Je Bündel Einwilligung und Schalter prüfen, je HTTP-Eintrag Budget reservieren, danach Protokollzeilen, Vektoren und
//!   Status in **einer** Transaktion schreiben und abrechnen.
//! * **Status je URL:** `url_ext` (`os_store::ai::embeddings::set_statuses`), Spalte `Embedding Status`.
//! * **Danach:** Der Satz des Laufs ist der gewählte Satz der Datei, der Analyseschritt „Embeddings“ gilt als veraltet. Gerechnet
//!   wird in `os_analyze::semantic`, ohne Anbieter.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;

use os_model::ai::hook::PageTextReader;
use os_model::ai::prompts::{
    embedding_prompt, PromptDef, PromptIssue, PromptNeeds, PromptPageReader, PromptParameter,
};
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, Reservation, AREA_AI};
use os_model::config::{
    EmbeddingScope, PAGE_EMBEDDING_MAX_CHARS, PAGE_EMBEDDING_PROMPT, PAGE_EMBEDDING_VERSION,
};
use os_model::CrawlConfig;
use os_store::ai::embeddings::{
    self as store, Connection, EmbeddingSource, NewEmbedding, SentText,
};
use os_store::ai::prompt_results::{self, version_of, PromptCommit, PromptResult};
use os_store::ai::{answers, requests};
use os_store::{CrawlFile, OpenMode, StoreError};

use super::{
    embed_texts_gated, EmbeddingProvider, EmbeddingRun, EmbeddingSettings, NoEmbeddingCache,
    RequestGate, TASK,
};
use crate::adapters::extra;
use crate::adapters::openrouter::OpenRouterModel;
use crate::cache::input_hash;
use crate::catalog::{Endpoint, ModelRef, TaskPlan, TaskSettings, TaskType};
use crate::cost::estimate::{
    estimate_requests, Calibration, EstimatePath, EstimateTotals, PlannedEntry, PlannedRequest,
    RequestEstimateInput, RequestTaskEstimate,
};
use crate::cost::log::detailed_request_record;
use crate::cost::{
    cache_hit_record, reservation_for, LogContext, OutcomeDetails, PriceBasis, Rates,
};
use crate::decisions::exec::{ControlState, RunControl, RunEnd, Selection};
use crate::decisions::input::truncate_chars;
use crate::decisions::routing::plan_with_policy;
use crate::limits::Limiter;
use crate::policy::{ConsentKey, FieldSet, FieldValues, InputField, PreparedInput, Redactor};
use crate::provider::{AiProvider, Input, Model};
use crate::run::env::{AdapterSet, RunEnv};
use crate::run::job::{self, JobConfirmation, JobError, RunNotice};
use crate::run::lists::ModelNeed;
use crate::run::loss::RunLoss;
use crate::run_owner::RunOwner;
use crate::tasks::prompts::run::{Embedder, Embedders};
use crate::tasks::prompts::{input, model_of};

/// Texte je Lesevorgang beim Vorbereiten.
const READ_CHUNK: usize = 256;

/// Wartezeiten vor den weiteren Versuchen, die Texte eines Bündels zu lesen. Direkt nach dem Crawl schreiben Nacharbeiten
/// dieselbe Datei; ein Lesefehler ist dann nur vorübergehend.
const READ_RETRIES: [std::time::Duration; 3] = [
    std::time::Duration::from_millis(100),
    std::time::Duration::from_millis(500),
    std::time::Duration::from_secs(2),
];

/// Felder, die ein Embedding-Lauf sendet (Einwilligung, AI-018).
pub fn sent_fields() -> FieldSet {
    FieldSet::new([InputField::PageText])
}

/// Was außer dem Seitentext in den Vektor eingeht (INTEG-180, Klarstellung 23.12.2026).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputContext {
    /// Aufgabe als Text vor der Eingabe; zählt zur Tokenschätzung, nicht zur Zeichengrenze.
    prefix: &'static str,
    /// Endung des Text-Hashs ([`store::input_suffix`]).
    suffix: String,
}

impl InputContext {
    /// `origin`: Adresse eines eigenen Endpunkts (Schema, Host, Port); bei festen Anbietern `None`, EU und global gelten als
    /// derselbe Satz.
    pub fn new(provider: &str, model: &str, origin: Option<&str>) -> Self {
        let prefix = match provider {
            crate::adapters::gemini::PROVIDER_ID => super::gemini::task_prefix(model),
            _ => "",
        };
        Self {
            prefix,
            suffix: store::input_suffix(prefix, origin),
        }
    }
    pub(crate) fn of(adapters: &AdapterSet, provider: &str, model: &str) -> Self {
        Self::new(provider, model, origin_of(adapters, provider).as_deref())
    }
    /// Gehören die Vektoren des Satzes `source` zu diesen Angaben? Nein nach einer Adressänderung des Endpunkts, auch wenn ein
    /// Lauf ohne Vektoren (z. B. ohne Einwilligung) die neue Adresse schon vermerkt hat.
    pub fn matches(&self, conn: &Connection, source: &EmbeddingSource) -> Result<bool, StoreError> {
        Ok(store::stored_suffix(conn, &source.label())? == self.suffix
            && store::any_with_suffix(conn, source, &self.suffix)?)
    }
    /// Hash neben dem Vektor eines Texts, den ein Prompt-Lauf sendet; derselbe wie im Embedding-Lauf.
    pub(crate) fn hash_of(&self, text: &str) -> String {
        let input = Input::Text { text: text.into() };
        format!("{}{}", input_hash(&[input]), self.suffix)
    }
    pub(crate) fn wrap(&self, text: &str) -> String {
        format!("{}{text}", self.prefix)
    }
    pub(crate) fn suffix(&self) -> &str {
        &self.suffix
    }
    fn hash(&self, text: &PreparedText) -> String {
        format!("{}{}", text.hash, self.suffix)
    }
    fn text(&self, text: &PreparedText) -> String {
        format!("{}{}", self.prefix, text.text)
    }
    fn chars(&self, sent: SentText) -> u64 {
        sent.chars + self.prefix.len() as u64
    }
}

/// Der Text, der für eine Seite gesendet wird.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedText {
    pub text: String,
    /// SHA-256 (hex) des Texts; steht mit der Endung aus [`InputContext`] neben dem Vektor.
    pub hash: String,
    pub sent: SentText,
    pub redactions: u32,
}

/// Bereitet den Seitentext auf: schwärzen, dann kürzen. Die Reihenfolge hält Angaben heil, die sonst an der Schnittstelle
/// zerteilt und deshalb nicht erkannt würden. `None` = nichts zu senden.
pub fn prepare_text(page_text: &str, redactor: &Redactor) -> Option<PreparedText> {
    if page_text.trim().is_empty() {
        return None;
    }
    let values = FieldValues::new().with_text(InputField::PageText, page_text);
    let prepared = PreparedInput::new(&values, &sent_fields(), redactor);
    let full = prepared.values.text(InputField::PageText)?;
    let text = truncate_chars(full, PAGE_EMBEDDING_MAX_CHARS).to_string();
    Some(PreparedText {
        hash: input_hash(&[Input::Text { text: text.clone() }]),
        sent: SentText {
            chars: crate::cost::tokens::char_count(&text),
            truncated: text.len() < full.len(),
        },
        text,
        redactions: prepared.redactions.total(),
    })
}

/// Embedding-Quelle (INTEG-180): der mitgelieferte Prompt oder ein eigener.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub prompt_id: String,
    pub prompt_version: String,
    /// `None` = mitgelieferter Prompt.
    own: Option<PromptDef>,
}

/// Aufbereitete Texte je Seite oder der Status, mit dem für sie nichts gesendet wird.
type PageTexts = Vec<(i64, Result<PreparedText, AiStatus>)>;

impl Source {
    /// Quelle mit dieser Kennung. Ein Prompt mit Fehlern wird nie durch den mitgelieferten ersetzt.
    pub fn find(config: &CrawlConfig, prompt_id: &str) -> Result<Self, EmbeddingJobError> {
        if prompt_id == PAGE_EMBEDDING_PROMPT {
            return Ok(Self {
                prompt_id: prompt_id.into(),
                prompt_version: PAGE_EMBEDDING_VERSION.into(),
                own: None,
            });
        }
        let unknown = || EmbeddingJobError::UnknownPrompt(prompt_id.to_string());
        let entry = embedding_prompt(config, prompt_id).ok_or_else(unknown)?;
        if let Some(issue) = entry.issues.iter().find(|i| i.blocks()) {
            return Err(EmbeddingJobError::UnusablePrompt {
                name: entry.display_name,
                issue: issue.clone(),
            });
        }
        let def = entry.def.ok_or_else(unknown)?;
        // Die Analyse vergleicht alle Seiten; auf ein Segment beschränkte Vektoren ergäben ein falsches Bild.
        if let Some(segment) = def.segment() {
            return Err(EmbeddingJobError::UnusablePrompt {
                name: entry.display_name,
                issue: PromptIssue::SegmentInAnalysis(segment.to_string()),
            });
        }
        Ok(Self {
            prompt_id: prompt_id.into(),
            prompt_version: version_of(&def),
            own: Some(def),
        })
    }

    /// Gesendete Felder (Einwilligung, AI-018).
    pub fn fields(&self) -> FieldSet {
        self.own.as_ref().map_or_else(sent_fields, input::fields)
    }

    /// Modell der Quelle oder der Status, den alle Einträge ohne Modell erhalten.
    fn model(&self, env: &RunEnv) -> Result<Model, AiStatus> {
        match &self.own {
            None => plan(env).map(|p| p.model),
            Some(def) => model_of(env, def).map(|m| m.model),
        }
    }

    /// Gewähltes Modell, auch wenn sein Anbieter hier nicht eingerichtet ist; leer ohne eigene Wahl.
    fn chosen_model(&self, env: &RunEnv) -> String {
        let of_task = || {
            let settings = env.task_settings.get(&TaskType::Embedding)?;
            settings.model.as_ref().map(|m| m.model.clone())
        };
        self.own
            .as_ref()
            .map(|def| def.model.clone())
            .or_else(of_task)
            .unwrap_or_default()
    }

    fn settings(&self, model: &str) -> EmbeddingSettings {
        EmbeddingSettings {
            dimensions: self.own.as_ref().and_then(PromptDef::dimensions),
            ..EmbeddingSettings::new(model)
        }
    }

    /// Modellparameter ohne eigenes Feld (04 INTEG-175).
    fn extra(&self) -> Vec<PromptParameter> {
        let own = self.own.as_ref();
        own.map(PromptDef::extra_parameters).unwrap_or_default()
    }

    /// Liest und bereitet die Texte der Seiten auf, wie sie gesendet würden.
    pub fn texts(
        &self,
        job: &EmbeddingJob,
        redactor: &Redactor,
        ids: &[i64],
    ) -> Result<PageTexts, String> {
        let Some(def) = &self.own else {
            let texts = (job.texts)(&job.crawl_path, &job.config, ids)?;
            let prepare = |text: Option<String>| {
                let text = text.ok_or(AiStatus::SkippedInputUnavailable)?;
                prepare_text(&text, redactor).ok_or(AiStatus::SkippedEmptyInput)
            };
            return Ok(texts.into_iter().map(|(id, t)| (id, prepare(t))).collect());
        };
        let reader = job.pages.as_ref().ok_or("Leser für eigene Prompts fehlt")?;
        let mut needs = PromptNeeds::default();
        def.needs(&mut needs);
        let mut pages: HashMap<i64, _> = reader(&job.crawl_path, &job.config, &needs, ids)?
            .into_iter()
            .map(|p| (p.url_id, p))
            .collect();
        let mut prepare = |id: &i64| {
            let page = pages.remove(id).ok_or(AiStatus::SkippedInputUnavailable)?;
            let composed =
                input::compose_with(def, &page, redactor, def.sends_empty(&job.config.ai))?;
            let text = composed.text();
            Ok(PreparedText {
                hash: input_hash(&[Input::Text { text: text.clone() }]),
                sent: SentText {
                    chars: crate::cost::tokens::char_count(&text),
                    truncated: composed.truncated,
                },
                text,
                redactions: composed.redactions,
            })
        };
        Ok(ids.iter().map(|id| (*id, prepare(id))).collect())
    }
}

/// Auftrag eines Laufs.
#[derive(Clone)]
pub struct EmbeddingJob {
    pub crawl_path: PathBuf,
    pub config: CrawlConfig,
    pub texts: PageTextReader,
    /// Leser für eigene Prompts; ohne ihn läuft nur der mitgelieferte.
    pub pages: Option<PromptPageReader>,
    pub confirmation: JobConfirmation,
    /// `Open`: Seiten ohne aktuellen Vektor, deren letzte Anfrage nicht gescheitert ist. `Failed`: nur die gescheiterten.
    /// `BudgetExceeded`: nur die am Budget gescheiterten. `All`: beides. Seiten mit aktuellem Vektor sendet keine Auswahl.
    pub selection: Selection,
}

/// Warum ein Lauf gar nicht beginnt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbeddingJobError {
    /// `embeddings.enabled` ist aus.
    Disabled,
    /// Der eingestellte Prompt existiert nicht; kein stiller Wechsel auf den mitgelieferten.
    UnknownPrompt(String),
    /// Der eingestellte eigene Prompt kann so nicht laufen.
    UnusablePrompt {
        name: String,
        issue: PromptIssue,
    },
    /// Die Crawl-Datei enthält nach diesen Einstellungen keine Seitentexte ([`CrawlConfig::missing_embedding_text`]).
    MissingText(&'static str),
    /// Ungültige Regel (INTEG-184).
    InvalidRule {
        key: String,
        message: String,
    },
    Job(JobError),
}

impl std::fmt::Display for EmbeddingJobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => f.write_str("embeddings.enabled ist aus"),
            Self::UnknownPrompt(id) => write!(f, "Embedding-Prompt nicht gefunden: {id}"),
            Self::UnusablePrompt { name, issue } => write!(f, "{name}: {}", issue.message_de()),
            Self::MissingText(keys) => write!(f, "Embeddings benötigt: {keys}"),
            Self::InvalidRule { key, message } => write!(f, "{key}: {message}"),
            Self::Job(e) => e.fmt(f),
        }
    }
}

impl From<StoreError> for EmbeddingJobError {
    fn from(e: StoreError) -> Self {
        Self::Job(e.into())
    }
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddingOutcome {
    /// `None`, wenn nichts zu senden war (keine Laufzeile).
    pub run_id: Option<i64>,
    pub end: RunEnd,
    /// Gesendete Requests mit Protokollzeile.
    pub requests: u64,
    /// Neu gespeicherte Vektoren.
    pub vectors: u64,
    pub estimate: RequestTaskEstimate,
    /// Statuszählung der Seiten der Grundmenge.
    pub statuses: BTreeMap<String, u64>,
    /// Warum Seiten trotz Auftrag ohne Ergebnis blieben: Lese- und Schreibfehler der Crawl-Datei, geänderte Texte.
    pub commit_errors: Vec<RunLoss>,
    pub notices: Vec<RunNotice>,
}

/// Prüft, ob dieser Auftrag überhaupt möglich ist.
pub fn check(config: &CrawlConfig) -> Result<EmbeddingScope, EmbeddingJobError> {
    if !config.embeddings.enabled {
        return Err(EmbeddingJobError::Disabled);
    }
    let source = Source::find(config, config.embeddings.prompt_id())?;
    // Ein eigener Prompt nennt fehlende Eingaben je Seite; er braucht nicht unbedingt einen Seitentext.
    if let (None, Some(keys)) = (&source.own, config.missing_embedding_text()) {
        return Err(EmbeddingJobError::MissingText(keys));
    }
    EmbeddingScope::compile(&config.embeddings)
        .map_err(|(key, message)| EmbeddingJobError::InvalidRule { key, message })
}

/// Modell der Aufgabe `embedding` oder der Status, den alle Einträge ohne Modell erhalten.
pub fn plan(env: &RunEnv) -> Result<TaskPlan, AiStatus> {
    let default = TaskSettings::default();
    let settings = env
        .task_settings
        .get(&TaskType::Embedding)
        .unwrap_or(&default);
    plan_with_policy(
        TaskType::Embedding,
        settings,
        &env.defaults,
        &env.provider_states,
        env.policy,
    )
}

/// Modell der Embedding-Quelle für [`crate::run::ModelListLoader`]; `None` ohne brauchbare Quelle.
pub fn model_need(env: &RunEnv, config: &CrawlConfig) -> Option<ModelNeed> {
    match Source::find(config, config.embeddings.prompt_id())
        .ok()?
        .own
    {
        Some(def) => crate::tasks::prompts::model_need(&def),
        None => Some(crate::run::lists::task_need(env, TaskType::Embedding)),
    }
}

/// Modell eines gespeicherten Satzes für eine Suchanfrage (INTEG-185).
pub fn source_need(source: &EmbeddingSource) -> ModelNeed {
    ModelNeed {
        consent_task: TASK.to_string(),
        task: None,
        candidates: vec![ModelRef::new(
            &source.provider,
            &source.model,
            Endpoint::Embeddings,
        )],
        any_ollama: false,
    }
}

/// Den Preis nennt bei OpenRouter die Modellliste; ohne sie gilt der Grund ihres Fehlens (AI-011).
fn price_missing(env: &RunEnv, provider: &str) -> AiStatus {
    let missing = env.defaults.list_error(provider).cloned();
    missing.unwrap_or(AiStatus::SkippedPriceUnknown)
}

/// Schlüssel der Einwilligung (AI-018); bei eigenen Endpunkten gehört ihre Adresse dazu, bei Ollama die Cloud.
fn consent_key(adapters: &AdapterSet, model: &Model, fields: FieldSet) -> ConsentKey {
    let origin = crate::adapters::ollama::cloud::origin_of(model)
        .or_else(|| origin_of(adapters, &model.provider));
    ConsentKey::new(&model.provider, TASK, fields).with_origin(origin)
}

/// Adresse eines eigenen Endpunkts; `None` bei festen Anbietern.
fn origin_of(adapters: &AdapterSet, provider: &str) -> Option<String> {
    let custom = adapters.custom.iter().find(|a| a.id() == provider);
    custom.and_then(AiProvider::origin)
}

/// Setzt die Zählung der Requests ohne Preis fort (AI-013); ein Lesefehler darf die Obergrenze nicht aufheben.
fn resume_unpriced(conn: &Connection, adapters: &AdapterSet, run_id: i64) {
    for a in &adapters.custom {
        a.resume_unpriced(requests::unpriced_requests(conn, run_id, a.id()).unwrap_or(u32::MAX));
    }
}

/// Preisgrundlage des Modells.
enum Price {
    Rates(Rates),
    OpenRouter(Box<OpenRouterModel>),
}

impl Price {
    fn of(
        env: &RunEnv,
        adapters: &AdapterSet,
        provider: &dyn EmbeddingProvider,
        model: &Model,
    ) -> Option<Self> {
        if model.provider == crate::adapters::ollama::PROVIDER_ID {
            return Some(Self::Rates(crate::adapters::ollama::cloud::rates(model)));
        }
        if let Some(rates) = provider.rates() {
            return Some(Self::Rates(rates));
        }
        if let Some(m) = adapters
            .openrouter
            .as_ref()
            .filter(|_| model.provider == "openrouter")
            .and_then(|a| a.cached_model(&model.id))
        {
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

/// Seiten mit demselben zu sendenden Text.
#[derive(Debug, Clone)]
struct Group {
    hash: String,
    sent: SentText,
    /// Kennungen aufsteigend; die erste wird gelesen und gesendet.
    pages: Vec<i64>,
}

/// Was ein Lauf vorfindet. Nur gelesen, damit der Voranschlag nichts schreibt.
#[derive(Debug, Default)]
struct Work {
    set: String,
    context: InputContext,
    /// Vorhandener Satz dieses Modells; `None` vor dem ersten Vektor.
    source: Option<EmbeddingSource>,
    /// Hash des heutigen Texts (ohne Endung) je Seite der Vergleichsmenge; leer ohne Text.
    inputs: Vec<(i64, String)>,
    /// Status, die ohne Anfrage feststehen.
    decided: Vec<(i64, AiStatus)>,
    /// Seiten mit aktuellem Vektor.
    current: u64,
    /// Seiten, deren Text schon einen Vektor bei einer anderen Seite hat.
    reusable: Vec<Group>,
    /// Zu sendende Texte.
    groups: Vec<Group>,
}

/// Der Satz dieses Modells in der Datei; bei mehreren Dimensionen der größte.
fn stored_source(
    conn: &Connection,
    origin: &Source,
    provider: &str,
    model: &str,
) -> Result<Option<EmbeddingSource>, StoreError> {
    Ok(store::sets(conn)?
        .into_iter()
        .filter(|s| {
            s.source.prompt_id == origin.prompt_id
                && s.source.prompt_version == origin.prompt_version
                && s.source.provider == provider
                && s.source.model == model
        })
        .max_by_key(|s| (s.vectors, s.source.dimensions))
        .map(|s| s.source))
}

fn collect(
    conn: &Connection,
    job: &EmbeddingJob,
    scope: &EmbeddingScope,
    origin: &Source,
    model: Option<(&str, &str)>,
    adapters: &AdapterSet,
    redactor: &Redactor,
) -> Result<Work, EmbeddingJobError> {
    let (provider, model) = model.unwrap_or_default();
    let context = InputContext::of(adapters, provider, model);
    let mut work = Work {
        set: store::set_label(&origin.prompt_id, &origin.prompt_version, provider, model),
        source: stored_source(conn, origin, provider, model)?,
        context,
        ..Work::default()
    };
    let hashes = match &work.source {
        Some(source) => store::input_hashes(conn, source)?,
        None => BTreeMap::new(),
    };
    let statuses = store::statuses(conn, &work.set)?;
    let mut in_scope = Vec::new();
    for page in store::html_pages(conn)? {
        let matches =
            scope
                .contains(&page.address)
                .map_err(|message| EmbeddingJobError::InvalidRule {
                    key: page.address.clone(),
                    message,
                })?;
        if matches && (page.indexable || !job.config.embeddings.only_indexable) {
            in_scope.push(page.url_id);
        } else {
            work.decided.push((page.url_id, AiStatus::SkippedScope));
        }
    }
    let mut groups: Vec<Group> = Vec::new();
    let mut by_hash: HashMap<String, usize> = HashMap::new();
    for ids in in_scope.chunks(READ_CHUNK) {
        let texts = origin
            .texts(job, redactor, ids)
            .map_err(|e| EmbeddingJobError::Job(JobError::Store(e)))?;
        for (url_id, text) in texts {
            let prepared = match text {
                Ok(prepared) => prepared,
                Err(status) => {
                    work.inputs.push((url_id, String::new()));
                    work.decided.push((url_id, status));
                    continue;
                }
            };
            let hash = work.context.hash(&prepared);
            work.inputs.push((url_id, prepared.hash));
            if hashes.get(&url_id) == Some(&hash) {
                work.current += 1;
                // Der Vektor zählt, auch wenn eine spätere Anfrage zu einem anderen Stand gescheitert war.
                if !statuses
                    .get(&url_id)
                    .is_some_and(|s| s.starts_with("Success"))
                {
                    work.decided.push((url_id, AiStatus::SuccessCached));
                }
                continue;
            }
            let has = |of: Selection| {
                let status = statuses.get(&url_id);
                status.is_some_and(|s| of.selects(Some(s)))
            };
            let failed = has(Selection::Failed);
            let selected = match job.selection {
                Selection::Open => !failed,
                Selection::OpenAndBudget => !failed || has(Selection::BudgetExceeded),
                Selection::All => true,
                other => has(other),
            };
            if !selected {
                continue;
            }
            let index = *by_hash.entry(hash.clone()).or_insert_with(|| {
                groups.push(Group {
                    hash,
                    sent: prepared.sent,
                    pages: Vec::new(),
                });
                groups.len() - 1
            });
            groups[index].pages.push(url_id);
        }
    }
    let known: BTreeSet<&String> = hashes.values().collect();
    (work.reusable, work.groups) = groups.into_iter().partition(|g| known.contains(&g.hash));
    Ok(work)
}

/// Voranschlag über die gesammelten Texte, je Bündel ein Request. Die Eingabe-Tokens eines Bündels sind die Summe der auf ganze
/// Tokens gerundeten Texte; das ist die Formel der Decisions API ohne Grundanteil. Ausgabe-Tokens gibt es nicht.
fn estimate_work(
    file: &CrawlFile,
    env: &RunEnv,
    model: Option<&Model>,
    price: Option<&Price>,
    work: &Work,
) -> Result<RequestTaskEstimate, StoreError> {
    let entry = |hash: &str, chars: u64| PlannedEntry {
        cache_key: Some(hash.to_string()),
        question_chars: chars,
        weight: 0,
    };
    // Einträge ohne Request: aktuelle Vektoren und Texte, die schon einen haben oder im selben Lauf doppelt vorkommen.
    let free = work.current
        + work
            .reusable
            .iter()
            .map(|g| g.pages.len() as u64)
            .sum::<u64>()
        + work
            .groups
            .iter()
            .map(|g| g.pages.len() as u64 - 1)
            .sum::<u64>();
    let mut planned: Vec<PlannedRequest> = work
        .groups
        .chunks(super::DEFAULT_BATCH_SIZE)
        .map(|bundle| PlannedRequest {
            input_chars: 0,
            images: 0,
            entries: bundle
                .iter()
                .map(|g| entry(&g.hash, work.context.chars(g.sent)))
                .collect(),
        })
        .collect();
    planned.push(PlannedRequest {
        entries: (0..free).map(|_| entry("", 0)).collect(),
        ..PlannedRequest::default()
    });
    let cached: BTreeSet<String> = [String::new()].into();
    let (provider, model) = model.map_or(("", ""), |m| (&*m.provider, &*m.id));
    Ok(estimate_requests(
        &RequestEstimateInput {
            task: TASK.into(),
            model: model.to_string(),
            requests: &planned,
            path: EstimatePath::DecisionsApi {
                question_overhead_tokens: 0,
            },
            basis: price.map(Price::basis),
            api_key_present: env.providers.has_key(provider),
            calibration: Calibration::from_log(file, provider, model)?,
            output_calibration: Calibration::UNCALIBRATED,
            batch_capable: false,
        },
        &cached,
    ))
}

fn open_for_estimate(env: &RunEnv, path: &std::path::Path) -> Result<CrawlFile, JobError> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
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
    Ok(file)
}

/// Kostenvoranschlag (AI-012): dieselben Einträge wie der Lauf, ohne Request und ohne Schreibzugriff.
pub fn estimate_embeddings(
    env: &RunEnv,
    job: &EmbeddingJob,
) -> Result<RequestTaskEstimate, EmbeddingJobError> {
    let scope = check(&job.config)?;
    let file = open_for_estimate(env, &job.crawl_path).map_err(EmbeddingJobError::Job)?;
    let origin = Source::find(&job.config, job.config.embeddings.prompt_id())?;
    let chosen = origin.model(env).ok();
    let adapters = env.adapters();
    let embedders = Embedders::new(env, &adapters);
    let model = chosen.as_ref().map(|m| (&*m.provider, &*m.id));
    let work = collect(
        file.conn(),
        job,
        &scope,
        &origin,
        model,
        &adapters,
        &env.redactor(),
    )?;
    let price = chosen.as_ref().and_then(|m| {
        let embedder = embedders.get(&m.provider, &m.id)?;
        Price::of(env, &adapters, embedder.provider(), m)
    });
    let mut row = estimate_work(&file, env, chosen.as_ref(), price.as_ref(), &work)?;
    if chosen.is_none() {
        row.estimate.model = origin.chosen_model(env);
    }
    Ok(row)
}

/// Budget je HTTP-Eintrag eines Bündels.
struct Gate<'a> {
    ledger: &'a dyn BudgetLedger,
    price: PriceBasis<'a>,
    open: RefCell<Option<Reservation>>,
    /// Reservierungen in der Reihenfolge von [`EmbeddingRun::requests`].
    sent: RefCell<Vec<Reservation>>,
}

impl RequestGate for Gate<'_> {
    fn reserve(&self, estimated_input_tokens: u64) -> Result<(), AiStatus> {
        let amount = reservation_for(self.price, estimated_input_tokens, 0, 0, false)
            .ok_or(AiStatus::SkippedPriceUnknown)?;
        let reservation = self
            .ledger
            .reserve(BudgetScope::task(AREA_AI, TASK), amount)
            .map_err(|e| {
                crate::cost::reserve::status_for(&e).unwrap_or(AiStatus::BudgetExceeded)
            })?;
        self.unsent();
        *self.open.borrow_mut() = Some(reservation);
        Ok(())
    }
    fn sent(&self) {
        self.sent.borrow_mut().extend(self.open.borrow_mut().take());
    }
    fn unsent(&self) {
        if let Some(r) = self.open.borrow_mut().take() {
            let _ = self.ledger.release(r.id);
        }
    }
}

impl Gate<'_> {
    fn release_all(&self) {
        self.unsent();
        for r in self.sent.borrow_mut().drain(..) {
            let _ = self.ledger.release(r.id);
        }
    }
}

/// Auch beim Abbruch mitten im Request bleibt keine Reservierung offen.
impl Drop for Gate<'_> {
    fn drop(&mut self) {
        self.release_all();
    }
}

struct Runner<'a> {
    env: &'a RunEnv,
    job: &'a EmbeddingJob,
    conn: &'a Connection,
    provider: &'a dyn EmbeddingProvider,
    origin: &'a Source,
    model: &'a Model,
    consent: ConsentKey,
    price: PriceBasis<'a>,
    limiter: &'a Limiter,
    redactor: &'a Redactor,
    ledger: &'a dyn BudgetLedger,
    control: &'a RunControl,
    run_id: i64,
    set: &'a str,
    context: &'a InputContext,
    /// Dimension des Satzes; `None` bis zum ersten Vektor.
    dimensions: Cell<Option<u32>>,
    /// Status aller noch nicht gesendeten Seiten, sobald kein Request mehr hinausgehen darf.
    halt: RefCell<Option<AiStatus>>,
    queue: RefCell<VecDeque<Vec<Group>>>,
    requests: Cell<u64>,
    vectors: Cell<u64>,
    errors: RefCell<Vec<RunLoss>>,
}

impl Runner<'_> {
    fn source(&self, dimensions: u32) -> EmbeddingSource {
        EmbeddingSource {
            prompt_id: self.origin.prompt_id.clone(),
            prompt_version: self.origin.prompt_version.clone(),
            provider: self.model.provider.clone(),
            model: self.model.id.clone(),
            dimensions,
        }
    }

    fn log_context(&self, url_id: Option<i64>, redactions: u32) -> LogContext {
        LogContext {
            run_id: self.run_id,
            timestamp: self.env.clock.now().to_db(),
            task: TASK.into(),
            provider: self.model.provider.clone(),
            model: self.model.id.clone(),
            endpoint: super::ENDPOINT.into(),
            url_id,
            definition_version: Some(self.origin.prompt_version.clone()),
            batch_id: None,
            redactions,
        }
    }

    fn may_send(&self) -> bool {
        if self.halt.borrow().is_some()
            || self.control.state() != ControlState::Running
            || self.limiter.saves_exhausted()
        {
            return false;
        }
        if !self.env.switch.is_on() || !self.env.consent.check(&self.consent).is_granted() {
            *self.halt.borrow_mut() = Some(AiStatus::PendingConsent);
            return false;
        }
        true
    }

    async fn worker(&self) {
        while self.may_send() {
            let Some(bundle) = self.queue.borrow_mut().pop_front() else {
                return;
            };
            if let Err(e) = self.bundle(&bundle).await {
                self.errors.borrow_mut().push(e);
            }
        }
    }

    /// Liest die Texte eines Bündels; ein Fehler gilt erst nach den Wartezeiten aus [`READ_RETRIES`].
    async fn read(&self, ids: &[i64]) -> Result<PageTexts, String> {
        let mut waits = READ_RETRIES.iter();
        loop {
            match self.origin.texts(self.job, self.redactor, ids) {
                Ok(texts) => return Ok(texts),
                Err(e) => match waits.next() {
                    Some(wait) => tokio::time::sleep(*wait).await,
                    None => return Err(e),
                },
            }
        }
    }

    async fn bundle(&self, bundle: &[Group]) -> Result<(), RunLoss> {
        let pages = bundle.iter().map(|g| g.pages.len()).sum::<usize>();
        let ids: Vec<i64> = bundle.iter().map(|g| g.pages[0]).collect();
        let mut texts: HashMap<i64, PreparedText> = self
            .read(&ids)
            .await
            .map_err(|detail| RunLoss::NotRead { pages, detail })?
            .into_iter()
            .filter_map(|(id, text)| Some((id, text.ok()?)))
            .collect();
        // Was sich seit dem Vorbereiten geändert hat, bleibt offen: Voranschlag und Einwilligung galten dem alten Text.
        let ready: Vec<(&Group, PreparedText)> = bundle
            .iter()
            .filter_map(|g| {
                Some((
                    g,
                    texts
                        .remove(&g.pages[0])
                        .filter(|t| self.context.hash(t) == g.hash)?,
                ))
            })
            .collect();
        let changed = pages - ready.iter().map(|(g, _)| g.pages.len()).sum::<usize>();
        if changed > 0 {
            let loss = RunLoss::TextChanged { pages: changed };
            self.errors.borrow_mut().push(loss);
        }
        if ready.is_empty() {
            return Ok(());
        }
        let gate = Gate {
            ledger: self.ledger,
            price: self.price,
            open: RefCell::new(None),
            sent: RefCell::new(Vec::new()),
        };
        let settings = self.origin.settings(&self.model.id);
        let sent: Vec<String> = ready.iter().map(|(_, t)| self.context.text(t)).collect();
        let sending = embed_texts_gated(
            self.provider,
            self.limiter,
            &NoEmbeddingCache,
            &gate,
            &settings,
            &sent,
        );
        let run = extra::with(self.origin.extra(), sending).await?;
        Ok(self.commit(&ready, &run, &gate)?)
    }

    /// Schreibt ein Bündel und rechnet seine Requests ab. Auch nicht gespeicherte Antworten sind bezahlt und zählen zum Budget
    /// (AI-013, Klarstellung 23.12.2026).
    fn commit(
        &self,
        ready: &[(&Group, PreparedText)],
        run: &EmbeddingRun,
        gate: &Gate<'_>,
    ) -> Result<(), StoreError> {
        let mut rows = Vec::new();
        for (request, reservation) in run.requests.iter().zip(gate.sent.borrow().iter()) {
            let single = (request.texts.len() == 1).then(|| ready[request.texts[0]].0.pages[0]);
            let redactions = request.texts.iter().map(|i| ready[*i].1.redactions).sum();
            let outcome = request
                .outcome()
                .with_estimate(request.estimated_input_tokens);
            let rates = self
                .price
                .actual_rates(request.estimated_input_tokens)
                .ok_or_else(|| StoreError::InvalidInput("Preis unbekannt".into()))?;
            let row = detailed_request_record(
                &self.log_context(single, redactions),
                &rates,
                reservation.maximum,
                &outcome,
                &OutcomeDetails::default(),
            );
            rows.push((row.record, row.details));
        }
        let saved = self.save(ready, run, &rows);
        if !rows.is_empty() {
            self.limiter.note_save(saved.is_ok());
        }
        for (reservation, (record, _)) in gate.sent.borrow_mut().drain(..).zip(&rows) {
            let _ = self.ledger.settle(reservation.id, record.cost);
        }
        saved?;
        // Budget und Kontingent gelten für alle weiteren Bündel gleich: kein weiterer Versuch in diesem Lauf.
        if let Some(status) = run
            .results
            .iter()
            .map(|r| &r.status)
            .find(|s| matches!(s, AiStatus::BudgetExceeded | AiStatus::QuotaExceeded))
        {
            self.halt.borrow_mut().get_or_insert_with(|| status.clone());
        }
        Ok(())
    }

    /// Protokollzeilen, Vektoren und Status eines Bündels in einer Transaktion.
    fn save(
        &self,
        ready: &[(&Group, PreparedText)],
        run: &EmbeddingRun,
        rows: &[(requests::RequestRecord, requests::RequestDetails)],
    ) -> Result<(), StoreError> {
        let mut statuses = Vec::new();
        let mut stored = 0;
        let mut dimensions = self.dimensions.get();
        let tx = os_store::owner::immediate(self.conn)?;
        for (record, details) in rows {
            requests::insert_with_details(&tx, record, details)?;
        }
        for ((group, text), result) in ready.iter().zip(&run.results) {
            let vector = result
                .vector
                .as_ref()
                .and_then(|v| Some((u32::try_from(v.len()).ok()?, v)));
            let status = match vector {
                // Eine abweichende Länge gehört zu einem anderen Satz und wäre mit den übrigen nicht vergleichbar.
                Some((d, _)) if dimensions.is_some_and(|known| known != d) => {
                    AiStatus::InvalidOutput
                }
                Some((d, vector)) => {
                    dimensions = Some(d);
                    let source = self.source(d);
                    let rows: Vec<NewEmbedding<'_>> = group
                        .pages
                        .iter()
                        .map(|id| NewEmbedding {
                            url_id: *id,
                            input_hash: &group.hash,
                            vector,
                        })
                        .collect();
                    store::put(&tx, &source, &rows)?;
                    for id in &group.pages {
                        store::set_sent_text(&tx, &source, *id, text.sent)?;
                    }
                    stored += group.pages.len() as u64;
                    for id in &group.pages[1..] {
                        self.log_reuse(&tx, *id)?;
                    }
                    AiStatus::Success
                }
                None => result.status.clone(),
            };
            for (i, id) in group.pages.iter().enumerate() {
                let status = if i > 0 && status == AiStatus::Success {
                    &AiStatus::SuccessCached
                } else {
                    &status
                };
                statuses.push((*id, short_status(status)));
            }
        }
        store::set_statuses(&tx, self.set, &statuses)?;
        self.record(&tx, &statuses, dimensions)?;
        tx.commit()?;
        self.dimensions.set(dimensions);
        self.requests
            .set(self.requests.get() + run.requests.len() as u64);
        self.vectors.set(self.vectors.get() + stored);
        Ok(())
    }

    /// Bei einem eigenen Prompt erscheinen die Ergebnisse auch in seiner Spalte im Tab „AI“ (INTEG-174).
    fn record(
        &self,
        conn: &Connection,
        statuses: &[(i64, String)],
        dimensions: Option<u32>,
    ) -> Result<(), StoreError> {
        if self.origin.own.is_none() {
            return Ok(());
        }
        let result = |(url_id, status): &(i64, String)| PromptResult {
            url_id: *url_id,
            prompt_id: self.origin.prompt_id.clone(),
            prompt_version: self.origin.prompt_version.clone(),
            result: dimensions
                .filter(|_| status.starts_with("Success"))
                .map(|n| serde_json::json!({ "dimensions": n })),
            status: status.clone(),
            model: Some(self.model.id.clone()),
            request_id: None,
        };
        let commit = PromptCommit {
            results: statuses.iter().map(result).collect(),
            ..PromptCommit::default()
        };
        prompt_results::commit(conn, &commit)
    }

    /// Protokollzeile eines Eintrags ohne Request.
    fn log_reuse(&self, conn: &Connection, url_id: i64) -> Result<(), StoreError> {
        let source = self
            .price
            .actual_rates(0)
            .map(|r| r.source)
            .unwrap_or(crate::cost::PriceSource::Estimate);
        requests::insert(
            conn,
            &cache_hit_record(&self.log_context(Some(url_id), 0), source, 0),
        )?;
        Ok(())
    }

    /// Übernimmt Vektoren gleicher Texte ohne Request.
    fn reuse(&self, source: &EmbeddingSource, groups: &[Group]) -> Result<(), StoreError> {
        if groups.is_empty() {
            return Ok(());
        }
        let tx = os_store::owner::immediate(self.conn)?;
        let mut statuses = Vec::new();
        for group in groups {
            let Some(vector) = store::vector_of_text(&tx, source, &group.hash)? else {
                continue;
            };
            for id in &group.pages {
                let row = NewEmbedding {
                    url_id: *id,
                    input_hash: &group.hash,
                    vector: &vector,
                };
                store::put(&tx, source, &[row])?;
                store::set_sent_text(&tx, source, *id, group.sent)?;
                self.log_reuse(&tx, *id)?;
                statuses.push((*id, AiStatus::SuccessCached.to_string()));
            }
        }
        store::set_statuses(&tx, self.set, &statuses)?;
        self.record(&tx, &statuses, Some(source.dimensions))?;
        tx.commit()?;
        self.vectors.set(self.vectors.get() + statuses.len() as u64);
        Ok(())
    }
}

/// Statustext für die Spalte; Anbietermeldungen können sehr lang sein.
fn short_status(status: &AiStatus) -> String {
    let text = status.to_string();
    match text.char_indices().nth(300) {
        Some((byte, _)) => format!("{}…", &text[..byte]),
        None => text,
    }
}

fn status_rows(ids: impl IntoIterator<Item = i64>, status: &AiStatus) -> Vec<(i64, String)> {
    let text = status.to_string();
    ids.into_iter().map(|id| (id, text.clone())).collect()
}

fn pages_of(groups: &[Group]) -> impl Iterator<Item = i64> + '_ {
    groups.iter().flat_map(|g| g.pages.iter().copied())
}

/// Führt einen Lauf aus. `control` steuert ihn zusätzlich zum Register der Datei. Die Zukunft ist nicht `Send`; siehe
/// [`run_embeddings_blocking`].
pub async fn run_embeddings(
    env: &RunEnv,
    job: &EmbeddingJob,
    control: RunControl,
) -> Result<EmbeddingOutcome, EmbeddingJobError> {
    let scope = check(&job.config)?;
    // Besitz vor jedem Schreibzugriff wie bei den Decision-Fragen (AI-020).
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let result = run_owned(env, job, &scope, control).await;
    let finished = owner.finish();
    let outcome = result?;
    if outcome.end != RunEnd::SaveFailed {
        finished?;
    }
    Ok(outcome)
}

async fn run_owned(
    env: &RunEnv,
    job: &EmbeddingJob,
    scope: &EmbeddingScope,
    control: RunControl,
) -> Result<EmbeddingOutcome, EmbeddingJobError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let _registered = crate::run::controls().register(&job.crawl_path, control.clone());
    let lock = crate::run::queue::file_lock(&job.crawl_path);
    let _turn = lock.lock().await;

    let origin = Source::find(&job.config, job.config.embeddings.prompt_id())?;
    let planned = origin.model(env);
    let adapters = env.adapters();
    let embedders = Embedders::new(env, &adapters);
    let redactor = env.redactor();
    let model = planned.as_ref().ok().map(|m| (&*m.provider, &*m.id));
    let work = collect(conn, job, scope, &origin, model, &adapters, &redactor)?;
    let embedder = model.and_then(|(provider, id)| embedders.get(provider, id));
    let provider = embedder.as_ref().map(Embedder::provider);
    let price = planned
        .as_ref()
        .ok()
        .zip(provider)
        .and_then(|(model, p)| Price::of(env, &adapters, p, model));
    let estimate = estimate_work(&file, env, planned.as_ref().ok(), price.as_ref(), &work)?;

    let decided: Vec<(i64, String)> = work
        .decided
        .iter()
        .map(|(id, s)| (*id, s.to_string()))
        .collect();
    store::set_statuses(conn, &work.set, &decided)?;
    let texts_changed = store::set_inputs_of(conn, &origin.prompt_id, &work.inputs)?;
    if store::set_suffix(conn, &work.set, &work.context.suffix)? || texts_changed {
        store::mark_analysis_stale(conn)?;
    }
    let done = |run_id, end, requests, vectors, commit_errors, notices| {
        Ok(EmbeddingOutcome {
            run_id,
            end,
            requests,
            vectors,
            estimate: estimate.clone(),
            statuses: count(store::statuses(conn, &work.set)?.into_values()),
            commit_errors,
            notices,
        })
    };
    // Vektoren sind da, aber die Datei zeigt vielleicht noch einen anderen Satz (Modellwechsel und zurück).
    if let Some(source) = &work.source {
        if work.current > 0 {
            select(conn, &job.config, source)?;
        }
    }
    let blocked = match (&planned, provider, &price) {
        (Err(status), ..) => Some(status.clone()),
        (Ok(_), None, _) => Some(AiStatus::SkippedNoCapableModel),
        (Ok(model), Some(_), None) => Some(price_missing(env, &model.provider)),
        _ => None,
    };
    let open = || pages_of(&work.groups);
    if let Some(status) = blocked {
        let all = open().chain(pages_of(&work.reusable));
        store::set_statuses(conn, &work.set, &status_rows(all, &status))?;
        return done(None, RunEnd::Completed, 0, 0, Vec::new(), Vec::new());
    }
    if work.groups.is_empty() && work.reusable.is_empty() {
        return done(None, RunEnd::Completed, 0, 0, Vec::new(), Vec::new());
    }
    let (Ok(model), Some(provider), Some(price)) = (&planned, provider, &price) else {
        unreachable!("oben behandelt");
    };

    let ledger = job::shared_ledger(&job.crawl_path, conn, &job.config.ai.budget)?;
    let run_id = job::begin_run(conn, env, &job.config, &*ledger)?;
    let confirmation = job::confirmation_for(conn, env, run_id, job.confirmation)?;
    resume_unpriced(conn, &adapters, run_id);
    let expected = EstimateTotals::of_tasks(std::slice::from_ref(&estimate.estimate)).expected;
    let must_wait = estimate.requests > 0
        && confirmation
            .required(&*ledger)
            // Ohne Preis immer nachfragen (AI-013, Nachtrag 22.12.2026).
            .is_some_and(|required| estimate.estimate.runs_unpriced() || required(expected));
    let limiter = std::sync::Arc::new(env.limiter());
    let _limiter = crate::run::controls().register_limiter(&job.crawl_path, limiter.clone());
    let settings = origin.settings(&model.id);
    let runner = Runner {
        env,
        job,
        conn,
        provider,
        origin: &origin,
        model,
        consent: consent_key(&adapters, model, origin.fields()),
        price: price.basis(),
        limiter: &limiter,
        redactor: &redactor,
        ledger: &*ledger,
        control: &control,
        run_id,
        set: &work.set,
        context: &work.context,
        dimensions: Cell::new(work.source.as_ref().map(|s| s.dimensions)),
        halt: RefCell::new(must_wait.then_some(AiStatus::PendingConfirmation)),
        queue: RefCell::new(
            work.groups
                .chunks(settings.effective_batch_size(provider))
                .map(<[Group]>::to_vec)
                .collect(),
        ),
        requests: Cell::new(0),
        vectors: Cell::new(0),
        errors: RefCell::new(Vec::new()),
    };
    let result = async {
        if let Some(source) = &work.source {
            runner.reuse(source, &work.reusable)?;
        }
        store::set_statuses(conn, &work.set, &status_rows(open(), &AiStatus::Pending))?;
        let workers = env.workers(&model.provider);
        let all = crate::tasks::suggest::run::join_all(
            (0..workers).map(|_| runner.worker()).collect::<Vec<_>>(),
        );
        let watch = async {
            let mut state = control.subscribe();
            loop {
                let now = *state.borrow_and_update();
                // Pause und Stopp beenden Wartezeiten sofort (AI-020); ein laufender Request wird noch übernommen.
                limiter.set_halted(now != ControlState::Running);
                // Schließen der Datei und Beenden der App verwerfen auch laufende Requests.
                if now == ControlState::Aborted || state.changed().await.is_err() {
                    return;
                }
            }
        };
        tokio::select! {
            biased;
            () = watch => {}
            () = all => {}
        }
        let halt = runner.halt.borrow().clone();
        if let Some(status) = &halt {
            let rest: Vec<i64> = runner
                .queue
                .borrow()
                .iter()
                .flat_map(|b| pages_of(b).collect::<Vec<_>>())
                .collect();
            store::set_statuses(conn, &work.set, &status_rows(rest, status))?;
        }
        let failed = limiter.saves_exhausted();
        let selected = match runner.dimensions.get().filter(|_| runner.vectors.get() > 0) {
            Some(d) => select(conn, &job.config, &runner.source(d))
                .and_then(|()| store::mark_analysis_stale(conn)),
            None => Ok(()),
        };
        // Nimmt die Datei nichts mehr an, zählt die Meldung zum Lauf, nicht der Fehler dieser Zeilen.
        if !failed {
            selected?;
        }
        Ok::<_, StoreError>(match control.state() {
            _ if failed => RunEnd::SaveFailed,
            _ if must_wait => RunEnd::NeedsConfirmation,
            ControlState::Running => RunEnd::Completed,
            ControlState::Paused => RunEnd::Paused,
            ControlState::Stopped => RunEnd::Stopped,
            ControlState::Aborted => RunEnd::Aborted,
        })
    }
    .await;
    // Die Laufzeile ist immer abgeschlossen: Ein späterer Lauf beginnt neu bei den Seiten ohne Vektor, und „Fortsetzen“ der
    // Decision-Fragen nimmt die jüngste offene Zeile.
    let closed = answers::finish_run(conn, run_id, &env.clock.now().to_db());
    let end = result?;
    if end != RunEnd::SaveFailed {
        closed?;
    }
    let mut notices: Vec<RunNotice> = adapters
        .rejections()
        .into_iter()
        .map(|(provider, r)| RunNotice::ProviderRejected {
            provider: provider.to_string(),
            http_status: r.http_status,
        })
        .collect();
    if end == RunEnd::SaveFailed {
        notices.push(RunNotice::SaveFailed);
    }
    let errors = runner.errors.take();
    done(
        Some(run_id),
        end,
        runner.requests.get(),
        runner.vectors.get(),
        errors,
        notices,
    )
}

fn count(statuses: impl Iterator<Item = String>) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for status in statuses {
        *out.entry(status).or_default() += 1;
    }
    out
}

/// Macht `source` zum gewählten Satz; ein Wechsel lässt die gespeicherte Rechnung veralten.
fn select(
    conn: &Connection,
    config: &CrawlConfig,
    source: &EmbeddingSource,
) -> Result<(), StoreError> {
    let choice = config.embedding_choice();
    if store::selected(conn, &choice)?.as_ref() == Some(source) {
        return Ok(());
    }
    store::select(conn, &choice, source)?;
    store::mark_analysis_stale(conn)
}

/// Führt `future` auf einem eigenen Thread mit eigener Laufzeit aus und wartet auf das Ergebnis.
fn on_own_thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce(tokio::runtime::Runtime) -> T + Send + 'static,
) -> Result<T, String> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map(work)
                .map_err(|e| e.to_string())
        })
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|_| "Embedding-Lauf abgestürzt".to_string())?
}

/// Wie [`run_embeddings`], blockierend; Aufruf aus `spawn_blocking`.
pub fn run_embeddings_blocking(
    env: RunEnv,
    job: EmbeddingJob,
) -> Result<EmbeddingOutcome, EmbeddingJobError> {
    on_own_thread("os-ai-embeddings", move |rt| {
        rt.block_on(run_embeddings(&env, &job, RunControl::new()))
    })
    .unwrap_or_else(|e| Err(EmbeddingJobError::Job(JobError::Store(e))))
}

/// Vektor einer Suchanfrage samt Kosten (INTEG-185).
#[derive(Debug, Clone, PartialEq)]
pub struct QueryVector {
    pub vector: Vec<f32>,
    pub cost: MicroUsd,
}

/// Warum eine Suchanfrage keinen Vektor hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// Die Anfrage liegt über der Bestätigungsschwelle (AI-012); erwartete Kosten, `None` ohne bekannten Preis (AI-013).
    NeedsConfirmation(Option<MicroUsd>),
    /// Die Vektoren des Satzes stammen von einer anderen Adresse des Endpunkts; ein Vergleich wäre sinnlos.
    Outdated,
    /// Status nach AI-020 (z. B. `Pending (consent)`, `Error: Missing API key`, `Budget exceeded`).
    Status(AiStatus),
    Job(JobError),
}

impl From<StoreError> for QueryError {
    fn from(e: StoreError) -> Self {
        Self::Job(e.into())
    }
}

/// Gehören die Vektoren des Satzes zu einer früheren Adresse seines Endpunkts?
pub fn address_changed(
    env: &RunEnv,
    path: &std::path::Path,
    source: &EmbeddingSource,
) -> Result<bool, QueryError> {
    let context = InputContext::of(&env.adapters(), &source.provider, &source.model);
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
    Ok(!context.matches(file.conn(), source)?)
}

/// Bettet eine Suchanfrage mit dem Modell des Satzes `source` ein: genau ein Request, mit Einwilligung, Budget und Protokoll wie
/// jeder KI-Lauf (INTEG-185, INTEG-188).
pub async fn embed_query(
    env: &RunEnv,
    path: &std::path::Path,
    config: &CrawlConfig,
    source: &EmbeddingSource,
    query: &str,
    confirmed: bool,
) -> Result<QueryVector, QueryError> {
    let status = |s| Err(QueryError::Status(s));
    let adapters = env.adapters();
    let Ok(origin) = Source::find(config, &source.prompt_id) else {
        return status(AiStatus::SkippedNoCapableModel);
    };
    // Ein Modell, das der Anbieter nicht mehr führt, scheitert dort mit seiner eigenen Meldung.
    let model = env
        .provider_states
        .get(&source.provider)
        .and_then(|s| {
            s.models
                .iter()
                .find(|m| m.model.id == source.model && m.model.endpoint == super::ENDPOINT)
        })
        .map_or_else(
            || Model {
                provider: source.provider.clone(),
                id: source.model.clone(),
                endpoint: super::ENDPOINT.into(),
                capabilities: Default::default(),
                capability_source: crate::provider::CapabilitySource::ModelCatalog,
                reasoning_levels: Vec::new(),
            },
            |m| m.model.clone(),
        );
    let key = consent_key(&adapters, &model, origin.fields());
    if !env.switch.is_on() || !env.consent.check(&key).is_granted() {
        return status(AiStatus::PendingConsent);
    }
    let Some(text) = prepare_text(query, &env.redactor()) else {
        return status(AiStatus::SkippedEmptyInput);
    };
    let embedders = Embedders::new(env, &adapters);
    let Some(embedder) = embedders.get(&source.provider, &source.model) else {
        return status(AiStatus::MissingApiKey);
    };
    let provider = embedder.provider();
    if !env.policy.allows(&model) {
        return status(AiStatus::SkippedPolicy);
    }
    let Some(price) = Price::of(env, &adapters, provider, &model) else {
        return status(price_missing(env, &source.provider));
    };
    let context = InputContext::of(&adapters, &source.provider, &source.model);
    if !context.matches(CrawlFile::open(path, OpenMode::ReadOnly)?.conn(), source)? {
        return Err(QueryError::Outdated);
    }
    if !confirmed && price.basis().is_unpriced() {
        return Err(QueryError::NeedsConfirmation(None));
    }
    if !confirmed {
        let tokens = crate::cost::tokens::text_tokens(context.chars(text.sent));
        let expected = price
            .basis()
            .estimate_rates(tokens)
            .map(|rates| {
                crate::cost::formula::cost_of(
                    &crate::cost::formula::TokenCounts::plain(tokens, 0),
                    crate::cost::formula::FeeCounts::one_request(0),
                    &rates,
                    false,
                )
                .cost
            })
            .unwrap_or_default();
        let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
        let ledger = os_store::ai::budget::open_ledger(file.conn(), config.ai.budget.clone(), &[])?;
        let remaining = ledger.snapshot().ok().and_then(|s| s.remaining);
        // Kostenlose Modelle (Ollama) fragen nie nach.
        if expected.0 > 0 && crate::cost::confirmation_required(expected, env.threshold, remaining)
        {
            return Err(QueryError::NeedsConfirmation(Some(expected)));
        }
    }
    let owner = RunOwner::start(path, env.owner_kind, env.clock.clone())?;
    let result = async {
        let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
        let conn = file.conn();
        let ledger = job::shared_ledger(path, conn, &config.ai.budget)?;
        let run_id = job::begin_run(conn, env, config, &*ledger)?;
        resume_unpriced(conn, &adapters, run_id);
        let gate = Gate {
            ledger: &*ledger,
            price: price.basis(),
            open: RefCell::new(None),
            sent: RefCell::new(Vec::new()),
        };
        let settings = origin.settings(&source.model);
        let limiter = env.limiter();
        let texts = [context.text(&text)];
        let sending = embed_texts_gated(
            provider,
            &limiter,
            &NoEmbeddingCache,
            &gate,
            &settings,
            &texts,
        );
        let run = extra::with(origin.extra(), sending).await?;
        let mut cost = MicroUsd(0);
        for (request, reservation) in run.requests.iter().zip(gate.sent.borrow_mut().drain(..)) {
            let context = LogContext {
                run_id,
                timestamp: env.clock.now().to_db(),
                task: TASK.into(),
                provider: source.provider.clone(),
                model: source.model.clone(),
                endpoint: super::ENDPOINT.into(),
                url_id: None,
                definition_version: Some(source.prompt_version.clone()),
                batch_id: None,
                redactions: text.redactions,
            };
            let rates = price
                .basis()
                .actual_rates(request.estimated_input_tokens)
                .ok_or_else(|| StoreError::InvalidInput("Preis unbekannt".into()))?;
            let row = detailed_request_record(
                &context,
                &rates,
                reservation.maximum,
                &request
                    .outcome()
                    .with_estimate(request.estimated_input_tokens),
                &OutcomeDetails::default(),
            );
            let logged = requests::insert_with_details(conn, &row.record, &row.details);
            let _ = ledger.settle(reservation.id, row.record.cost);
            logged?;
            cost = MicroUsd(cost.0 + row.record.cost.0);
        }
        answers::finish_run(conn, run_id, &env.clock.now().to_db())?;
        let result = run.results.into_iter().next();
        Ok::<_, StoreError>((result, cost))
    }
    .await;
    let finished = owner.finish();
    let (result, cost) = result?;
    finished?;
    match result {
        Some(r) => match r.vector {
            Some(vector) if vector.len() == source.dimensions as usize => {
                Ok(QueryVector { vector, cost })
            }
            Some(_) => status(AiStatus::InvalidOutput),
            None => status(r.status),
        },
        None => status(AiStatus::InvalidOutput),
    }
}

/// Wie [`embed_query`], blockierend.
pub fn embed_query_blocking(
    env: RunEnv,
    path: PathBuf,
    config: CrawlConfig,
    source: EmbeddingSource,
    query: String,
    confirmed: bool,
) -> Result<QueryVector, QueryError> {
    on_own_thread("os-ai-query", move |rt| {
        rt.block_on(embed_query(
            &env, &path, &config, &source, &query, confirmed,
        ))
    })
    .unwrap_or_else(|e| Err(QueryError::Job(JobError::Store(e))))
}

/// Texte außerhalb der Seitenvektoren, die mit dem Modell des Satzes `source` eingebettet werden (alte Adressen des
/// Redirect-Mappings, 08 AI-081). Der Zwischenspeicher ist `ai_cache`.
pub(crate) struct ExtraTexts<'a> {
    pub env: &'a RunEnv,
    pub adapters: &'a AdapterSet,
    pub conn: &'a Connection,
    pub config: &'a CrawlConfig,
    pub source: &'a EmbeddingSource,
    /// Gesendete Felder (Einwilligung, AI-018).
    pub fields: FieldSet,
}

/// Je Text der schon bezahlte Vektor.
type CachedVectors = Vec<Option<Vec<f32>>>;

/// Kennung der Definition im Zwischenspeicher.
const EXTRA_DEFINITION: &str = "embedding-text";

impl ExtraTexts<'_> {
    fn model(&self) -> Model {
        let known = self
            .env
            .provider_states
            .get(&self.source.provider)
            .and_then(|s| {
                s.models.iter().find(|m| {
                    m.model.id == self.source.model && m.model.endpoint == super::ENDPOINT
                })
            });
        known.map_or_else(
            || Model {
                provider: self.source.provider.clone(),
                id: self.source.model.clone(),
                endpoint: super::ENDPOINT.into(),
                capabilities: Default::default(),
                capability_source: crate::provider::CapabilitySource::ModelCatalog,
                reasoning_levels: Vec::new(),
            },
            |m| m.model.clone(),
        )
    }

    fn context(&self) -> InputContext {
        InputContext::of(self.adapters, &self.source.provider, &self.source.model)
    }

    fn settings(&self) -> Result<EmbeddingSettings, AiStatus> {
        Source::find(self.config, &self.source.prompt_id)
            .map(|origin| origin.settings(&self.source.model))
            .map_err(|_| AiStatus::SkippedNoCapableModel)
    }

    /// Wie gesendet: geschwärzt, gekürzt, mit der Aufgabe des Modells.
    fn prepared(&self, texts: &[String]) -> Vec<Option<PreparedText>> {
        let redactor = self.env.redactor();
        texts.iter().map(|t| prepare_text(t, &redactor)).collect()
    }

    /// Schon bezahlte Vektoren je Text; Fehler des Zwischenspeichers zählen als Fehltreffer.
    fn cached(
        &self,
        provider: &dyn EmbeddingProvider,
        settings: &EmbeddingSettings,
        texts: &[Option<PreparedText>],
    ) -> Result<CachedVectors, StoreError> {
        let results = crate::cache::ResultCache::new(self.conn, Default::default());
        let cache = self.cache(&results);
        let context = self.context();
        texts
            .iter()
            .map(|t| match t {
                Some(t) => super::EmbeddingCache::get(
                    &cache,
                    &super::EmbeddingKey::new(provider, settings, &context.text(t)),
                ),
                None => Ok(None),
            })
            .collect()
    }

    fn cache<'c>(
        &self,
        results: &'c crate::cache::ResultCache<'c>,
    ) -> super::StoredEmbeddingCache<'c> {
        // Die Adresse eines eigenen Endpunkts gehört zum Vektor (INTEG-180, Klarstellung 23.12.2026).
        let version = format!("{}{}", self.source.prompt_version, self.context().suffix());
        super::StoredEmbeddingCache::new(results, EXTRA_DEFINITION, version, self.env.clock.now())
    }

    /// Voranschlag samt den Vektoren, die ohne Anfrage da sind. `None` ohne Zeile: Es ist nichts zu senden.
    pub fn estimate(
        &self,
        file: &CrawlFile,
        texts: &[String],
    ) -> Result<(CachedVectors, Option<RequestTaskEstimate>), StoreError> {
        let nothing = || vec![None; texts.len()];
        let embedders = Embedders::new(self.env, self.adapters);
        let (Some(embedder), Ok(settings)) = (
            embedders.get(&self.source.provider, &self.source.model),
            self.settings(),
        ) else {
            let row = RequestTaskEstimate::missing_key(
                TASK.into(),
                self.source.model.clone(),
                texts.len() as u64,
            );
            return Ok((nothing(), (!texts.is_empty()).then_some(row)));
        };
        let provider = embedder.provider();
        let prepared = self.prepared(texts);
        let vectors = self.cached(provider, &settings, &prepared)?;
        let context = self.context();
        let open: Vec<&PreparedText> = prepared
            .iter()
            .zip(&vectors)
            .filter_map(|(t, v)| t.as_ref().filter(|_| v.is_none()))
            .collect();
        if open.is_empty() {
            return Ok((vectors, None));
        }
        let planned: Vec<PlannedRequest> = open
            .chunks(settings.effective_batch_size(provider))
            .map(|bundle| PlannedRequest {
                entries: bundle
                    .iter()
                    .map(|t| PlannedEntry {
                        cache_key: Some(t.hash.clone()),
                        question_chars: context.chars(t.sent),
                        weight: 0,
                    })
                    .collect(),
                ..PlannedRequest::default()
            })
            .collect();
        let price = Price::of(self.env, self.adapters, provider, &self.model());
        let row = estimate_requests(
            &RequestEstimateInput {
                task: TASK.into(),
                model: self.source.model.clone(),
                requests: &planned,
                path: EstimatePath::DecisionsApi {
                    question_overhead_tokens: 0,
                },
                basis: price.as_ref().map(Price::basis),
                api_key_present: self.env.providers.has_key(&self.source.provider),
                calibration: Calibration::from_log(
                    file,
                    &self.source.provider,
                    &self.source.model,
                )?,
                output_calibration: Calibration::UNCALIBRATED,
                batch_capable: false,
            },
            &BTreeSet::<String>::new(),
        );
        Ok((vectors, Some(row)))
    }

    /// Bettet die Texte im laufenden KI-Lauf `run_id` ein: bündelweise mit Einwilligung, Budget, Protokoll und
    /// Zwischenspeicher. Nach Pause, Stopp oder Abbruch bleiben die übrigen Texte `Pending`.
    pub async fn embed(
        &self,
        ledger: &dyn BudgetLedger,
        run_id: i64,
        control: &RunControl,
        limiter: &Limiter,
        texts: &[String],
    ) -> Result<(Vec<Result<Vec<f32>, AiStatus>>, u64), StoreError> {
        let all = |status: AiStatus| Ok((vec![Err(status); texts.len()], 0));
        let settings = match self.settings() {
            Ok(s) => s,
            Err(status) => return all(status),
        };
        let embedders = Embedders::new(self.env, self.adapters);
        let Some(embedder) = embedders.get(&self.source.provider, &self.source.model) else {
            return all(AiStatus::MissingApiKey);
        };
        let provider = embedder.provider();
        let model = self.model();
        if !self.env.policy.allows(&model) {
            return all(AiStatus::SkippedPolicy);
        }
        let Some(price) = Price::of(self.env, self.adapters, provider, &model) else {
            return all(AiStatus::SkippedPriceUnknown);
        };
        resume_unpriced(self.conn, self.adapters, run_id);
        let key = consent_key(self.adapters, &model, self.fields.clone());
        let context = self.context();
        let prepared = self.prepared(texts);
        let mut out: Vec<Result<Vec<f32>, AiStatus>> = self
            .cached(provider, &settings, &prepared)?
            .into_iter()
            .zip(&prepared)
            .map(|(vector, text)| match (vector, text) {
                (Some(v), _) => Ok(v),
                (None, Some(_)) => Err(AiStatus::Pending),
                (None, None) => Err(AiStatus::SkippedEmptyInput),
            })
            .collect();
        let open: Vec<usize> = (0..out.len())
            .filter(|&i| out[i] == Err(AiStatus::Pending))
            .collect();
        let mut sent = 0;
        for bundle in open.chunks(settings.effective_batch_size(provider)) {
            if control.state() != ControlState::Running {
                break;
            }
            if !self.env.switch.is_on() || !self.env.consent.check(&key).is_granted() {
                for &i in bundle {
                    out[i] = Err(AiStatus::PendingConsent);
                }
                continue;
            }
            let bundle_texts: Vec<String> = bundle
                .iter()
                .filter_map(|&i| prepared[i].as_ref())
                .map(|t| context.text(t))
                .collect();
            let gate = Gate {
                ledger,
                price: price.basis(),
                open: RefCell::new(None),
                sent: RefCell::new(Vec::new()),
            };
            let run = embed_texts_gated(
                provider,
                limiter,
                &NoEmbeddingCache,
                &gate,
                &settings,
                &bundle_texts,
            )
            .await?;
            let mut rows = Vec::new();
            let reservations: Vec<Reservation> = gate.sent.borrow_mut().drain(..).collect();
            for (request, reservation) in run.requests.iter().zip(reservations) {
                sent += 1;
                let log = LogContext {
                    run_id,
                    timestamp: self.env.clock.now().to_db(),
                    task: TASK.into(),
                    provider: self.source.provider.clone(),
                    model: self.source.model.clone(),
                    endpoint: super::ENDPOINT.into(),
                    url_id: None,
                    definition_version: Some(self.source.prompt_version.clone()),
                    batch_id: None,
                    redactions: request
                        .texts
                        .iter()
                        .filter_map(|&t| prepared[bundle[t]].as_ref())
                        .map(|t| t.redactions)
                        .sum(),
                };
                let Some(rates) = price.basis().actual_rates(request.estimated_input_tokens) else {
                    let _ = ledger.settle(reservation.id, reservation.maximum);
                    continue;
                };
                let row = detailed_request_record(
                    &log,
                    &rates,
                    reservation.maximum,
                    &request
                        .outcome()
                        .with_estimate(request.estimated_input_tokens),
                    &OutcomeDetails::default(),
                );
                // Bezahlt ist bezahlt, auch wenn das Speichern danach scheitert (AI-013).
                let _ = ledger.settle(reservation.id, row.record.cost);
                rows.push(row);
            }
            let tx = os_store::owner::immediate(self.conn)?;
            for row in &rows {
                requests::insert_with_details(&tx, &row.record, &row.details)?;
            }
            {
                let results = crate::cache::ResultCache::new(&tx, Default::default());
                let cache = self.cache(&results);
                for ((&i, text), result) in bundle.iter().zip(&bundle_texts).zip(run.results) {
                    out[i] = match result.vector {
                        Some(v) if v.len() == self.source.dimensions as usize => {
                            super::EmbeddingCache::put(
                                &cache,
                                &super::EmbeddingKey::new(provider, &settings, text),
                                &v,
                            )?;
                            Ok(v)
                        }
                        Some(_) => Err(AiStatus::InvalidOutput),
                        None => Err(result.status),
                    };
                }
            }
            tx.commit()?;
        }
        Ok((out, sent))
    }
}
