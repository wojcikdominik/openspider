//! Voranschlag und Lauf eigener Prompts über die Seiten einer Crawl-Datei (04 INTEG-162, -166, -172, -173; 08 AI-012 bis AI-020).
//!
//! * [`run_prompts`]: Auftrag nach dem Crawl mit eigenem Besitz und eigener Laufzeile. [`Session`] ist derselbe Lauf ohne diesen Rahmen;
//!   die KI-Warteschlange führt damit die Prompts während des Crawls aus.
//! * Je (URL, Prompt) höchstens ein Request außer Wiederholungen nach Fehlern. Embeddings gehen gebündelt hinaus, gleiche Texte
//!   einmal.
//! * Protokollzeile, Cache, Vektor und Ergebnis stehen in einer Transaktion; danach wird die Reservierung abgerechnet. Bis dahin ist
//!   der Eintrag `Pending`.
//! * Nach einer Absage, die weitere Einträge gleich träfe (Kontingent, abgelehnter Schlüssel, Budget), geht für sie nichts mehr
//!   hinaus ([`Halts`]). Das gilt über alle Seitenblöcke einer Sitzung.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use os_model::ai::hook::RunImages;
use os_model::ai::prompts::{
    PromptCategory, PromptDef, PromptNeeds, PromptPageReader, PromptParameter,
};
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, Reservation, AREA_AI};
use os_model::CrawlConfig;
use os_store::ai::cache::{self, CacheRow, Connection, STATUS_REFUSAL, STATUS_SUCCESS};
use os_store::ai::embeddings::{self as vectors, EmbeddingSource};
use os_store::ai::prompt_results::{self as store, PromptCommit, PromptResult};
use os_store::ai::suggestions::segment_url_ids;
use os_store::ai::{answers, requests};
use os_store::{CrawlFile, OpenMode, StoreError};
use serde_json::{json, Value};

use super::images::Pictures;
use super::input::{self, Composed};
use super::{active_prompts, endpoint_of, model_of, moderation, task_of, PromptModel};
use super::{PromptNotice, SELECT_PREFIX};
use crate::adapters::custom::{self, CustomEmbeddings};
use crate::adapters::ollama::cloud;
use crate::adapters::openrouter::OpenRouterModel;
use crate::adapters::{extra, ollama};
use crate::cache::{canonical_json, input_hash, CacheKey, CacheKeyInput};
use crate::catalog::reasoning::CHAT_PROMPT_ANSWER_TOKENS;
use crate::catalog::{chat_prompt_max_tokens, AnswerTokens};
use crate::cost::estimate::{
    estimate_requests_sized, Calibration, EstimatePath, EstimateTotals, PlannedEntry,
    PlannedRequest, RequestEstimateInput, RequestTaskEstimate, CALIBRATION_WINDOW,
};
use crate::cost::tokens::char_count;
use crate::cost::{
    cache_hit_record, detailed_request_record, raw_output_tokens, reservation_for, LogContext,
    OutcomeDetails, PriceBasis, PriceSource, Rates,
};
use crate::custom::is_custom;
use crate::decisions::exec::{
    Confirmation, ControlState, ImageReload, ImageStats, RunControl, RunEnd, Selection,
};
use crate::embeddings::run::InputContext;
use crate::embeddings::{
    embed_texts_gated, gemini::GeminiEmbeddings, openai::OpenAiEmbeddings,
    openai::OpenRouterEmbeddings, EmbeddingProvider, EmbeddingSettings, NoEmbeddingCache,
    RequestGate,
};
use crate::policy::{guard, ConsentKey, FieldSet};
use crate::provider::{AiProvider, Capabilities, Input, Model, Outcome, ReasoningLevel, Request};
use crate::run::job::{self, JobConfirmation, JobError, RunNotice, Tools};
use crate::run::{AdapterSet, RunEnv};
use crate::run_owner::RunOwner;
use crate::tasks::suggest::run::{join_all, with_details, Metered};

/// Seiten, die gleichzeitig im Speicher stehen. Ein Vielfaches der Bündelgröße der Embeddings.
const PAGES_PER_READ: usize = 64;

/// Auftrag eines Laufs.
#[derive(Clone)]
pub struct PromptsJob {
    pub crawl_path: PathBuf,
    pub config: CrawlConfig,
    /// Kennungen; leer = alle eingeschalteten.
    pub only: Vec<String>,
    pub pages: PromptPageReader,
    pub confirmation: JobConfirmation,
    pub selection: Selection,
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptsOutcome {
    /// `None`, wenn es keinen Eintrag gab.
    pub run_id: Option<i64>,
    pub end: RunEnd,
    /// Gesendete Requests mit Protokollzeile.
    pub requests: u64,
    /// Statuszählung je Prompt (Kennung → Status → Zahl).
    pub statuses: BTreeMap<String, BTreeMap<String, u64>>,
    pub commit_errors: Vec<String>,
    pub notices: Vec<PromptNotice>,
    /// Anbieter, die den Schlüssel abgelehnt haben, und ein vorzeitiges Ende ([`RunNotice::SaveFailed`]).
    pub rejected: Vec<RunNotice>,
    /// Bildabrufe (08 AI-026); `None` ohne Prompt mit Bild-Eingabe.
    pub images: Option<ImageStats>,
}

/// Warum ein Lauf nicht beginnt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptsError {
    /// Kein ausführbarer Prompt; die Meldungen nennen die Gründe.
    NoPrompts(Vec<PromptNotice>),
    Job(JobError),
}

impl std::fmt::Display for PromptsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPrompts(notices) => {
                let reasons: Vec<_> = notices.iter().map(PromptNotice::message_de).collect();
                write!(f, "keine ausführbaren Prompts: {}", reasons.join("; "))
            }
            Self::Job(e) => e.fmt(f),
        }
    }
}

impl From<StoreError> for PromptsError {
    fn from(e: StoreError) -> Self {
        Self::Job(e.into())
    }
}

enum Price {
    Rates(Rates),
    OpenRouter(Box<OpenRouterModel>),
}

impl Price {
    fn of(
        env: &RunEnv,
        adapters: &AdapterSet,
        def: &PromptDef,
        category: PromptCategory,
        model: Option<&Model>,
    ) -> Option<Self> {
        if category == PromptCategory::Moderation {
            return Some(Self::Rates(moderation::rates()));
        }
        if let Some(m) = adapters
            .openrouter
            .as_ref()
            .filter(|_| def.provider == "openrouter")
            .and_then(|a| a.cached_model(&def.model))
        {
            return Some(Self::OpenRouter(Box::new(m)));
        }
        if def.provider == "ollama" {
            return Some(Self::Rates(
                model.map_or_else(crate::adapters::ollama::rates, cloud::rates),
            ));
        }
        env.prices
            .rates(&def.provider, &def.model, endpoint_of(def, category))
            .map(Self::Rates)
    }

    fn basis(&self) -> PriceBasis<'_> {
        match self {
            Self::Rates(r) => PriceBasis::Rates(r),
            Self::OpenRouter(m) => PriceBasis::OpenRouter(m),
        }
    }
}

/// Ein Prompt mit allem, was für den ganzen Lauf feststeht.
pub(super) struct Planned {
    pub(super) def: PromptDef,
    category: PromptCategory,
    task: &'static str,
    pub(super) version: String,
    pub(super) fields: FieldSet,
    pub(super) model: Result<PromptModel, AiStatus>,
    price: Option<Price>,
    /// Was bei Embeddings außer dem Text in den Vektor eingeht (INTEG-180).
    context: InputContext,
    /// Geht auch bei leerer Eingabe hinaus (INTEG-190).
    pub(super) send_empty: bool,
    /// Parameter ohne eigenes Feld im Request (INTEG-175).
    extra: Vec<PromptParameter>,
    /// URLs des Segments (INTEG-165); `None` = alle.
    segment: Option<HashSet<i64>>,
}

impl Planned {
    fn new(
        env: &RunEnv,
        adapters: &AdapterSet,
        config: &CrawlConfig,
        def: &PromptDef,
    ) -> Option<Self> {
        let category = def.category()?;
        let model = model_of(env, def);
        let known = model.as_ref().ok().map(|m| &m.model);
        Some(Self {
            price: Price::of(env, adapters, def, category, known),
            category,
            task: task_of(category),
            version: store::version_of(def),
            fields: input::fields(def),
            model,
            context: InputContext::of(adapters, &def.provider, &def.model),
            send_empty: def.sends_empty(&config.ai),
            extra: def.extra_parameters(),
            segment: None,
            def: def.clone(),
        })
    }

    /// Gesendete Ausgabegrenze; 0 ohne Textausgabe.
    fn max_tokens(&self) -> u64 {
        if self.category != PromptCategory::Chat {
            return 0;
        }
        let limit = self.model.as_ref().ok().and_then(|m| m.output_limit);
        self.def
            .max_tokens()
            .unwrap_or_else(|| chat_prompt_max_tokens(limit))
    }

    fn answer_tokens(&self) -> u64 {
        CHAT_PROMPT_ANSWER_TOKENS.min(self.max_tokens())
    }

    fn estimated_output_tokens(&self) -> u64 {
        match self.category {
            PromptCategory::Chat => {
                raw_output_tokens(self.answer_tokens(), ReasoningLevel::ModelDefault)
            }
            _ => 0,
        }
    }

    /// Texte der Benutzernachricht, so aufgeteilt, wie der Adapter des Anbieters sie sendet (INTEG-170).
    fn sent_texts(&self, parts: &[String]) -> Vec<String> {
        let joined = match self.def.provider.as_str() {
            "ollama" => Some(ollama::user_text(parts)),
            p if is_custom(p) => custom::user_text(parts, self.takes_image()),
            _ => None,
        };
        joined.map_or_else(|| parts.to_vec(), |text| vec![text])
    }

    pub(super) fn takes_image(&self) -> bool {
        self.def.takes_image()
    }

    fn result(&self, url_id: i64, status: &AiStatus, result: Option<Value>) -> PromptResult {
        PromptResult {
            url_id,
            prompt_id: self.def.id.clone(),
            prompt_version: self.version.clone(),
            result,
            status: status.to_string(),
            model: Some(self.def.model.clone()),
            request_id: None,
        }
    }
}

/// Embedding-Zugänge; sie teilen Sperren und Konten mit den Text-Adaptern desselben Laufs.
pub(crate) struct Embedders<'a> {
    adapters: &'a AdapterSet,
    openai: Option<OpenAiEmbeddings>,
    openrouter: Option<OpenRouterEmbeddings>,
    gemini: Option<GeminiEmbeddings>,
}

impl<'a> Embedders<'a> {
    pub(crate) fn new(env: &RunEnv, adapters: &'a AdapterSet) -> Self {
        let client = &env.providers.client;
        Self {
            adapters,
            openai: adapters
                .responses
                .as_ref()
                .map(|r| OpenAiEmbeddings::new(r.http().clone())),
            openrouter: adapters.openrouter.as_ref().map(|a| {
                OpenRouterEmbeddings::new(client.clone(), a.config().clone())
                    .with_quota(a.quota().clone())
            }),
            gemini: adapters.gemini.as_ref().map(|a| {
                GeminiEmbeddings::new(client.clone(), a.config().clone())
                    .with_quota(a.quota().clone())
            }),
        }
    }

    pub(crate) fn get<'s>(&'s self, provider: &str, model: &'s str) -> Option<Embedder<'s>> {
        fn shared<P: EmbeddingProvider>(p: &Option<P>) -> Option<Embedder<'_>> {
            p.as_ref().map(|p| Embedder::Shared(p))
        }
        match provider {
            "openai" => shared(&self.openai),
            "openrouter" => shared(&self.openrouter),
            "gemini" => shared(&self.gemini),
            "ollama" => shared(&self.adapters.ollama),
            custom => {
                let adapter = self.adapters.custom.iter().find(|a| a.id() == custom)?;
                Some(Embedder::Custom(adapter.embeddings(model)))
            }
        }
    }
}

pub(crate) enum Embedder<'s> {
    Shared(&'s dyn EmbeddingProvider),
    Custom(CustomEmbeddings<'s>),
}

impl Embedder<'_> {
    pub(crate) fn provider(&self) -> &dyn EmbeddingProvider {
        match self {
            Self::Shared(p) => *p,
            Self::Custom(p) => p,
        }
    }
}

/// Gründe, aus denen für weitere Einträge nichts mehr gesendet wird.
#[derive(Default)]
struct Halts {
    all: Option<AiStatus>,
    tasks: BTreeMap<String, AiStatus>,
    providers: BTreeMap<String, AiStatus>,
}

/// Ein zu sendender Text für Embeddings mit allen Seiten, die ihn haben.
struct SharedText {
    hash: String,
    text: String,
    redactions: u32,
    pages: Vec<i64>,
}

enum Item {
    Entry(i64, Composed),
    Bundle(Vec<SharedText>),
    /// Ein Bild mit allen Prompts, die es brauchen (08 AI-026: je Lauf ein Abruf).
    Image(i64, Vec<(usize, Composed)>),
}

/// Zu Sendendes je Anbieter, mit der Position des Prompts.
type Queues = BTreeMap<String, VecDeque<(usize, Item)>>;

/// Reservierung eines Requests; beim Verwerfen freigegeben.
pub(super) struct Hold<'a> {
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

/// Seiten eines Laufs: Kennung und die Prompts (Position in der Sitzung), die sie noch brauchen.
pub(crate) type Work = Vec<(i64, Vec<usize>)>;

/// Was ein Voranschlag je Prompt findet.
#[derive(Default)]
struct Survey {
    requests: Vec<PlannedRequest>,
    /// Einträge, die etwas senden würden oder schon ein Ergebnis im Cache haben.
    open: Vec<i64>,
    decided: Vec<(i64, AiStatus)>,
    /// Geschätzte Bild-Tokens je Request; leer ohne Bild-Eingabe.
    image_tokens: Vec<Option<u64>>,
}

/// Prompts eines KI-Laufs mit Adaptern, Sperren und Begrenzung dieses Laufs.
pub(crate) struct Session<'a> {
    pub(super) env: &'a RunEnv,
    pub(super) tools: &'a Tools,
    path: &'a Path,
    config: &'a CrawlConfig,
    reader: PromptPageReader,
    pub(super) prompts: Vec<Planned>,
    needs: PromptNeeds,
    moderation: Option<moderation::Moderation>,
    embedders: Embedders<'a>,
    halts: RefCell<Halts>,
    /// Je Embedding-Prompt die vorhandenen Vektoren nach Text-Hash; beim ersten Zugriff gelesen.
    vectors: RefCell<BTreeMap<usize, store::TextIndex>>,
    pub(super) pictures: Option<Pictures>,
}

impl<'a> Session<'a> {
    pub(crate) fn new(
        env: &'a RunEnv,
        tools: &'a Tools,
        path: &'a Path,
        config: &'a CrawlConfig,
        reader: PromptPageReader,
        prompts: &[PromptDef],
    ) -> Self {
        let mut needs = PromptNeeds::default();
        prompts.iter().for_each(|p| p.needs(&mut needs));
        Self {
            env,
            tools,
            path,
            config,
            reader,
            prompts: prompts
                .iter()
                .filter_map(|p| Planned::new(env, &tools.adapters, config, p))
                .collect(),
            needs,
            moderation: tools
                .adapters
                .responses
                .as_ref()
                .map(|r| moderation::Moderation::new(r.http().clone())),
            embedders: Embedders::new(env, &tools.adapters),
            halts: RefCell::default(),
            vectors: RefCell::default(),
            pictures: None,
        }
    }

    /// Mit den Bildern des Crawls; ohne sie haben Prompts mit Bild-Eingabe keine Einträge.
    pub(super) fn with_images(mut self, images: Option<&RunImages>) -> Self {
        self.pictures = images
            .filter(|_| self.prompts.iter().any(Planned::takes_image))
            .map(Pictures::new);
        self
    }

    /// Beschränkt Prompts mit Segment auf dessen URLs (INTEG-165, CRAWL-134). Ohne diesen Aufruf gilt ein Prompt für jede URL.
    fn with_segments(mut self, file: &CrawlFile) -> Result<Self, StoreError> {
        if self.prompts.iter().all(|p| p.def.segment().is_none()) {
            return Ok(self);
        }
        let names = job::segment_names(file, self.config)?;
        for p in &mut self.prompts {
            let Some(segment) = p.def.segment() else {
                continue;
            };
            let index = names.iter().position(|n| n == segment);
            let index = index.and_then(|i| i64::try_from(i).ok());
            let ids = index.map(|i| segment_url_ids(file.conn(), i)).transpose()?;
            p.segment = Some(ids.unwrap_or_default().into_iter().collect());
        }
        Ok(self)
    }

    /// Liegt die URL im Segment des Prompts?
    fn in_segment(&self, index: usize, url_id: i64) -> bool {
        let segment = &self.prompts[index].segment;
        segment.as_ref().is_none_or(|ids| ids.contains(&url_id))
    }

    /// Ein übersprungener Eintrag, den die heutigen Einstellungen zulassen: die URL liegt inzwischen im Segment (INTEG-165) oder
    /// der Prompt geht jetzt auch bei leerer Eingabe hinaus (INTEG-190).
    pub(super) fn reopened(&self, index: usize, url_id: i64, status: Option<&str>) -> bool {
        let p = &self.prompts[index];
        let was = |skipped: AiStatus| status == Some(skipped.to_string().as_str());
        (p.segment.is_some() && was(AiStatus::SkippedSegment) && self.in_segment(index, url_id))
            || (p.send_empty && was(AiStatus::SkippedEmptyInput))
    }

    /// Einträge, die `selection` wählt: für `ids` die Prompts über Seiten, für die Bilder des Crawls die mit Bild-Eingabe.
    pub(crate) fn work(
        &self,
        conn: &Connection,
        ids: &[i64],
        selection: Selection,
    ) -> Result<Work, StoreError> {
        let mut out = Vec::new();
        for id in ids {
            let mut wanted = Vec::new();
            for (i, p) in self.prompts.iter().enumerate() {
                if p.takes_image() {
                    continue;
                }
                let row = store::get(conn, *id, &p.def.id, &p.version)?;
                let status = row.as_ref().map(|r| r.status.as_str());
                let reopened = selection.sends_open() && self.reopened(i, *id, status);
                if reopened || selection.selects(status) {
                    wanted.push(i);
                }
            }
            if !wanted.is_empty() {
                out.push((*id, wanted));
            }
        }
        self.image_work(conn, selection, &mut out)?;
        Ok(out)
    }

    fn text_adapter(&self, p: &Planned) -> Option<&dyn AiProvider> {
        fn view<P: AiProvider>(p: &Option<P>) -> Option<&dyn AiProvider> {
            p.as_ref().map(|p| p as &dyn AiProvider)
        }
        let a = &self.tools.adapters;
        match (p.category, p.def.provider.as_str()) {
            (PromptCategory::Moderation, _) => view(&self.moderation),
            (_, "openai") => view(&a.responses),
            (_, "anthropic") => view(&a.anthropic),
            (_, "openrouter") => view(&a.openrouter),
            (_, "ollama") => view(&a.ollama),
            (_, "gemini") => view(&a.gemini),
            (_, custom) => a
                .custom
                .iter()
                .find(|c| c.id() == custom)
                .map(|c| c as &dyn AiProvider),
        }
    }

    fn base_url(&self, provider: &str) -> String {
        let a = &self.tools.adapters;
        let url = match provider {
            "openai" => a
                .responses
                .as_ref()
                .map(|x| x.http().config().base_url.clone()),
            "anthropic" => a.anthropic.as_ref().map(|x| x.config().base_url.clone()),
            "openrouter" => a.openrouter.as_ref().map(|x| x.config().base_url.clone()),
            "ollama" => a.ollama.as_ref().map(|x| x.config().base_url.clone()),
            "gemini" => a.gemini.as_ref().map(|x| x.config().base_url.clone()),
            custom => a
                .custom
                .iter()
                .find(|c| c.id() == custom)
                .map(|c| c.cache_endpoint()),
        };
        crate::adapters::shared::strip_userinfo(&url.unwrap_or_default())
    }

    fn consented(&self, p: &Planned) -> bool {
        self.consented_to(p, p.fields.clone())
    }

    pub(super) fn consented_to(&self, p: &Planned, fields: FieldSet) -> bool {
        let model = p.model.as_ref().ok().map(|m| &m.model);
        let origin = model.and_then(cloud::origin_of).or_else(|| {
            let custom = &self.tools.adapters.custom;
            custom
                .iter()
                .find(|c| c.id() == p.def.provider)
                .and_then(|c| c.origin())
        });
        let key = ConsentKey::new(&p.def.provider, p.task, fields).with_origin(origin);
        self.env.consent.check(&key).is_granted()
    }

    /// Status aller Einträge des Prompts, solange für ihn nichts gesendet werden darf.
    pub(super) fn standing(&self, p: &Planned) -> Option<AiStatus> {
        if let Err(status) = &p.model {
            return Some(status.clone());
        }
        if p.price.is_none() {
            return Some(AiStatus::SkippedPriceUnknown);
        }
        // Ein erreichtes Budget steht hier nicht: Cache-Treffer und kostenlose Einträge laufen weiter ([`Session::reserve`]).
        let halts = self.halts.borrow();
        halts
            .providers
            .get(&p.def.provider)
            .cloned()
            .or_else(|| (!self.consented(p)).then_some(AiStatus::PendingConsent))
    }

    fn halt_provider(&self, p: &Planned, status: &AiStatus) {
        self.halts
            .borrow_mut()
            .providers
            .entry(p.def.provider.clone())
            .or_insert_with(|| status.clone());
    }

    pub(super) fn reserve<'l>(
        &self,
        ledger: &'l dyn BudgetLedger,
        p: &Planned,
        input_tokens: u64,
    ) -> Result<Hold<'l>, AiStatus> {
        let amount = p
            .price
            .as_ref()
            .and_then(|price| {
                reservation_for(price.basis(), input_tokens, p.max_tokens(), 0, false)
            })
            .ok_or(AiStatus::SkippedPriceUnknown)?;
        // Nach erreichtem Budget bzw. der Sperre laufen nur Einträge mit Reservierung 0 weiter (AI-013, K4-60).
        if amount.0 > 0 {
            let halts = self.halts.borrow();
            if let Some(status) = halts.all.as_ref().or_else(|| halts.tasks.get(p.task)) {
                return Err(status.clone());
            }
        }
        let reservation = ledger
            .reserve(BudgetScope::task(AREA_AI, p.task), amount)
            .map_err(|e| {
                let status =
                    crate::cost::reserve::status_for(&e).unwrap_or(AiStatus::BudgetExceeded);
                let mut halts = self.halts.borrow_mut();
                if crate::cost::reserve::stops_all_ai_entries(&e) {
                    halts.all = Some(status.clone());
                } else if let Some(task) = crate::cost::reserve::exhausted_task(&e) {
                    halts.tasks.insert(task.to_string(), status.clone());
                }
                status
            })?;
        Ok(Hold {
            ledger,
            reservation: Some(reservation),
        })
    }

    fn cache_key(&self, p: &Planned, input: &Composed) -> CacheKey {
        let mut hashed = vec![Input::Text {
            text: input.system.clone(),
        }];
        hashed.extend(input.inputs());
        let model = &p.def.model;
        CacheKey::with_reasoning(
            CacheKeyInput {
                task: p.task.into(),
                definition_id: p.def.id.clone(),
                definition_version: p.version.clone(),
                params: json!({}),
                path: None,
                provider: p.def.provider.clone(),
                model: model.clone(),
                endpoint: self.base_url(&p.def.provider),
                result_params: self
                    .text_adapter(p)
                    .map_or_else(|| json!({}), |a| a.cache_params(model)),
                input_hash: input_hash(&hashed),
            },
            ReasoningLevel::ModelDefault,
        )
    }

    /// Vorhandener Vektor zu einem Text: (URL, Dimension).
    fn known_vector(
        &self,
        conn: &Connection,
        index: usize,
        hash: &str,
    ) -> Result<Option<(i64, u32)>, StoreError> {
        let mut all = self.vectors.borrow_mut();
        if let std::collections::btree_map::Entry::Vacant(slot) = all.entry(index) {
            let p = &self.prompts[index];
            slot.insert(store::vectors_by_text(
                conn,
                &p.def.id,
                &p.version,
                &p.def.provider,
                &p.def.model,
            )?);
        }
        Ok(all.get(&index).and_then(|v| v.get(hash)).copied())
    }

    /// Eingaben eines Seitenblocks: je Eintrag die Eingabe oder der Status ohne Request.
    #[allow(clippy::type_complexity)]
    fn compose(
        &self,
        block: &[(i64, Vec<usize>)],
    ) -> Result<Vec<(usize, i64, Result<Composed, AiStatus>)>, StoreError> {
        let of_page = |id: i64, wanted: &[usize]| {
            let mut wanted = wanted.iter();
            wanted.any(|i| !self.prompts[*i].takes_image() && self.in_segment(*i, id))
        };
        let ids: Vec<i64> = block
            .iter()
            .filter(|(id, wanted)| of_page(*id, wanted))
            .map(|(id, _)| *id)
            .collect();
        let pages = if ids.is_empty() {
            Vec::new()
        } else {
            (self.reader)(self.path, self.config, &self.needs, &ids)
                .map_err(StoreError::InvalidInput)?
        };
        let pages: BTreeMap<i64, _> = pages.into_iter().map(|p| (p.url_id, p)).collect();
        let mut out = Vec::new();
        for (id, wanted) in block {
            for &i in wanted {
                if !self.in_segment(i, *id) {
                    out.push((i, *id, Err(AiStatus::SkippedSegment)));
                    continue;
                }
                if self.prompts[i].takes_image() {
                    out.push((i, *id, self.compose_image(&self.prompts[i], *id)));
                    continue;
                }
                let input = match pages.get(id) {
                    Some(page) => {
                        let p = &self.prompts[i];
                        input::compose_with(&p.def, page, &self.tools.redactor, p.send_empty)
                    }
                    None => Err(AiStatus::SkippedInputUnavailable),
                };
                out.push((i, *id, input));
            }
        }
        Ok(out)
    }

    /// Bündelgröße der Embeddings eines Prompts.
    fn batch_size(&self, p: &Planned) -> usize {
        let settings = EmbeddingSettings::new(&p.def.model);
        self.embedders
            .get(&p.def.provider, &p.def.model)
            .map_or(1, |e| settings.effective_batch_size(e.provider()))
    }

    fn survey(
        &self,
        conn: &Connection,
        work: &[(i64, Vec<usize>)],
        retry_refusals: bool,
    ) -> Result<Vec<Survey>, StoreError> {
        let mut out: Vec<Survey> = self.prompts.iter().map(|_| Survey::default()).collect();
        let mut seen: Vec<BTreeSet<String>> = vec![BTreeSet::new(); self.prompts.len()];
        for block in work.chunks(PAGES_PER_READ) {
            let mut texts: BTreeMap<usize, Vec<PlannedEntry>> = BTreeMap::new();
            for (i, id, input) in self.compose(block)? {
                let p = &self.prompts[i];
                let input = match input {
                    Ok(input) => input,
                    Err(status) => {
                        out[i].decided.push((id, status));
                        continue;
                    }
                };
                out[i].open.push(id);
                // Gecachte Einträge tragen den leeren Schlüssel ([`Session::estimates`]).
                let free = || PlannedRequest {
                    entries: vec![PlannedEntry {
                        cache_key: Some(String::new()),
                        ..PlannedEntry::default()
                    }],
                    ..PlannedRequest::default()
                };
                if p.category == PromptCategory::Embeddings {
                    let text = input.text();
                    let hash = p.context.hash_of(&text);
                    let known = self.known_vector(conn, i, &hash)?.is_some();
                    if known || !seen[i].insert(hash) {
                        out[i].requests.push(free());
                    } else {
                        texts.entry(i).or_default().push(PlannedEntry {
                            question_chars: char_count(&p.context.wrap(&text)),
                            ..PlannedEntry::default()
                        });
                    }
                    continue;
                }
                if p.takes_image() {
                    // Ob ein Cache-Treffer vorliegt, zeigt sich erst nach dem Abruf (AI-026, „Reihenfolge“).
                    out[i].image_tokens.push(Some(self.image_tokens(p, id).0));
                    out[i].requests.push(PlannedRequest {
                        input_chars: input.chars(),
                        images: 1,
                        entries: vec![PlannedEntry::default()],
                    });
                    continue;
                }
                let key = self.cache_key(p, &input);
                let cached = cache::get(conn, key.as_str())?
                    .is_some_and(|r| !(retry_refusals && r.status == STATUS_REFUSAL));
                out[i].requests.push(if cached {
                    free()
                } else {
                    PlannedRequest {
                        input_chars: input.chars(),
                        images: 0,
                        entries: vec![PlannedEntry::default()],
                    }
                });
            }
            for (i, entries) in texts {
                for bundle in entries.chunks(self.batch_size(&self.prompts[i])) {
                    out[i].requests.push(PlannedRequest {
                        entries: bundle.to_vec(),
                        ..PlannedRequest::default()
                    });
                }
            }
        }
        Ok(out)
    }

    /// Zeilen des Voranschlags. Prompts, die gar nichts senden können (Richtlinie, kein passendes Modell), fehlen.
    fn estimates(
        &self,
        conn: &Connection,
        surveys: &[Survey],
    ) -> Result<Vec<RequestTaskEstimate>, StoreError> {
        let cached: BTreeSet<String> = [String::new()].into();
        let mut out = Vec::new();
        for (p, survey) in self.prompts.iter().zip(surveys) {
            let has_key = match &p.model {
                Ok(_) => true,
                Err(AiStatus::MissingApiKey) => false,
                Err(_) => continue,
            };
            let samples = requests::calibration_samples(
                conn,
                &p.def.provider,
                &p.def.model,
                CALIBRATION_WINDOW,
            )?;
            out.push(estimate_requests_sized(
                &RequestEstimateInput {
                    task: format!("{SELECT_PREFIX}{}", p.def.id),
                    model: p.def.model.clone(),
                    requests: &survey.requests,
                    path: match p.category {
                        PromptCategory::Chat => EstimatePath::Prompt {
                            instruction_tokens: 0,
                            schema_overhead_tokens: 0,
                            answer: AnswerTokens::Fixed(p.answer_tokens()),
                            reasoning: ReasoningLevel::ModelDefault,
                        },
                        // Nur Eingabe-Tokens, je Text auf ganze Tokens gerundet: die Formel der Decisions API ohne Grundanteil.
                        _ => EstimatePath::DecisionsApi {
                            question_overhead_tokens: 0,
                        },
                    },
                    basis: p.price.as_ref().map(Price::basis),
                    api_key_present: has_key,
                    calibration: Calibration::from_samples(samples),
                    output_calibration: Calibration::UNCALIBRATED,
                    batch_capable: false,
                },
                &survey.image_tokens,
                &cached,
            ));
        }
        Ok(out)
    }

    fn log_context(&self, run: &Run<'_>, p: &Planned, url: Option<i64>, n: u32) -> LogContext {
        LogContext {
            run_id: run.run_id,
            timestamp: self.env.clock.now().to_db(),
            task: p.task.into(),
            provider: p.def.provider.clone(),
            model: p.def.model.clone(),
            endpoint: endpoint_of(&p.def, p.category).into(),
            url_id: url,
            definition_version: Some(p.version.clone()),
            batch_id: None,
            redactions: n,
        }
    }

    fn free_row(
        &self,
        run: &Run<'_>,
        p: &Planned,
        url_id: i64,
        redactions: u32,
    ) -> requests::RequestRecord {
        let source = p
            .price
            .as_ref()
            .and_then(|b| b.basis().actual_rates(0))
            .map_or(PriceSource::Estimate, |r| r.source);
        cache_hit_record(
            &self.log_context(run, p, Some(url_id), redactions),
            source,
            0,
        )
    }

    /// Setzt den Status eines Eintrags ohne Request.
    pub(super) fn decide(
        &self,
        run: &Run<'_>,
        p: &Planned,
        url_id: i64,
        status: &AiStatus,
    ) -> Result<(), StoreError> {
        let status = status.to_string();
        store::set_status(run.conn, &p.def.id, &p.version, &[url_id], &status)
    }

    /// Ein Eintrag eines Chat- oder Moderations-Prompts.
    pub(super) async fn entry(
        &self,
        run: &Run<'_>,
        index: usize,
        url_id: i64,
        input: Composed,
    ) -> Result<(), StoreError> {
        let p = &self.prompts[index];
        let decide = |status: &AiStatus| self.decide(run, p, url_id, status);
        if let Some(status) = self.standing(p) {
            return decide(&status);
        }
        let key = self.cache_key(p, &input);
        let hit = cache::get(run.conn, key.as_str())?
            .filter(|r| !(run.retry_refusals && r.status == STATUS_REFUSAL));
        if let Some(hit) = hit {
            let mut row = self.free_row(run, p, url_id, input.redactions);
            let (status, result) = if hit.status == STATUS_REFUSAL {
                (AiStatus::Refusal, None)
            } else {
                (
                    AiStatus::SuccessCached,
                    serde_json::from_str(&hit.result_json).ok(),
                )
            };
            row.status = status.to_string();
            return store::commit(
                run.conn,
                &PromptCommit {
                    requests: vec![(row, requests::RequestDetails::default())],
                    results: vec![p.result(url_id, &status, result)],
                    ..PromptCommit::default()
                },
            );
        }
        let (Some(adapter), Ok(model), Some(price)) = (self.text_adapter(p), &p.model, &p.price)
        else {
            return decide(&AiStatus::MissingApiKey);
        };
        let input_tokens = input.tokens();
        let hold = match self.reserve(run.ledger, p, input_tokens) {
            Ok(hold) => hold,
            Err(status) => return decide(&status),
        };
        let request = Request {
            model: model.model.clone(),
            required: Capabilities {
                text: true,
                ..Capabilities::default()
            },
            input: Vec::new(),
            instructions: input.system.clone(),
            questions: Vec::new(),
            response_schema: None,
            max_tokens: Some(p.max_tokens()).filter(|n| *n > 0),
            temperature: p.def.temperature(),
            effort: None,
            reasoning: ReasoningLevel::ModelDefault,
        };
        let metered = Metered::new(adapter, &self.tools.limiter, input_tokens);
        let sending = guard::execute_parts(
            self.env.switch,
            &self.env.consent,
            p.task,
            &p.fields,
            input.inputs(),
            input.redactions,
            &metered,
            request,
        );
        let guarded = extra::with(p.extra.clone(), sending).await;
        let captured = metered.take();
        if let Some(rejection) = adapter.rejection() {
            self.halt_provider(p, &rejection.status());
        }
        let last_error = captured.final_error;
        let interrupted = last_error.as_ref().filter(|e| e.is_interrupted());
        // `None` = Pause oder Stopp während der Wartezeit: Der Eintrag bleibt offen.
        let outcome: Option<(AiStatus, Option<Value>)> = if interrupted.is_some() {
            None
        } else {
            match guarded.outcome {
                Outcome::Completed(response) => Some(match response.content {
                    Some(content) => (AiStatus::Success, Some(content)),
                    None => (AiStatus::InvalidOutput, None),
                }),
                Outcome::Status(status) => Some((
                    last_error.as_ref().map_or(status, |e| e.status.clone()),
                    None,
                )),
                Outcome::ProviderFailure(error) => {
                    let status = last_error.as_ref().map(|e| e.status.clone());
                    let status = status.or_else(|| error.status());
                    Some((status.unwrap_or(AiStatus::ConnectionFailed), None))
                }
                Outcome::Disabled => None,
            }
        };
        if let Some((status @ AiStatus::QuotaExceeded, _)) = &outcome {
            self.halt_provider(p, status);
        }
        let mut commit = PromptCommit::default();
        let mut cost = MicroUsd(0);
        let meta = captured
            .meta
            .map(|m| with_details(m, &guarded.details))
            .filter(|m| guarded.sent && m.attempts > 0);
        if let Some(meta) = meta {
            let logged = match (&outcome, interrupted) {
                (Some((status, _)), _) => status.clone(),
                (None, Some(e)) => e.log_status(),
                (None, None) => AiStatus::Pending,
            };
            let output_tokens = p.estimated_output_tokens();
            let tokens = meta
                .usage
                .as_ref()
                .and_then(|u| u.input_tokens)
                .unwrap_or(input_tokens);
            let rates = price
                .basis()
                .actual_rates(tokens)
                .or_else(|| price.basis().estimate_rates(tokens))
                .ok_or_else(|| StoreError::InvalidInput("Preis unbekannt".into()))?;
            let chat = p.category == PromptCategory::Chat;
            let row = detailed_request_record(
                &self.log_context(run, p, Some(url_id), guarded.redactions),
                &rates,
                hold.maximum(),
                &meta.request_outcome(logged, input_tokens, output_tokens, 0),
                &OutcomeDetails {
                    reasoning: chat.then_some(ReasoningLevel::ModelDefault),
                    reported_cost: None,
                    estimated_output_tokens: chat.then_some(output_tokens),
                },
            );
            cost = row.record.cost;
            commit.requests.push((row.record, row.details));
        }
        let sent = commit.requests.len() as u64;
        if let Some((status, result)) = outcome {
            let cached = match status {
                AiStatus::Success => Some(STATUS_SUCCESS),
                AiStatus::Refusal => Some(STATUS_REFUSAL),
                _ => None,
            };
            if let Some(cached) = cached {
                commit.cache.push(CacheRow {
                    cache_key: key.as_str().into(),
                    provider: key.input().provider.clone(),
                    model: key.input().model.clone(),
                    endpoint: key.input().endpoint.clone(),
                    definition_id: key.input().definition_id.clone(),
                    definition_version: key.input().definition_version.clone(),
                    input_hash: key.input().input_hash.clone(),
                    params_hash: key.params_hash().into(),
                    result_json: canonical_json(result.as_ref().unwrap_or(&Value::Null)),
                    status: cached.into(),
                    created_at: self.env.clock.now().to_db(),
                });
            }
            commit.results.push(p.result(url_id, &status, result));
        }
        let saved = store::commit(run.conn, &commit);
        // Auch eine nicht gespeicherte Antwort ist bezahlt und zählt zum Budget (AI-013, Klarstellung 23.12.2026).
        if sent > 0 {
            self.tools.limiter.note_save(saved.is_ok());
            hold.settle(cost);
        }
        saved?;
        run.requests.set(run.requests.get() + sent);
        Ok(())
    }

    /// Ein Bündel eines Embedding-Prompts.
    async fn bundle(
        &self,
        run: &Run<'_>,
        index: usize,
        texts: Vec<SharedText>,
    ) -> Result<(), StoreError> {
        let p = &self.prompts[index];
        let decide = |status: &AiStatus| {
            let ids: Vec<i64> = texts.iter().flat_map(|t| t.pages.clone()).collect();
            store::set_status(run.conn, &p.def.id, &p.version, &ids, &status.to_string())
        };
        if let Some(status) = self.standing(p) {
            return decide(&status);
        }
        let (Some(provider), Some(price)) = (
            self.embedders.get(&p.def.provider, &p.def.model),
            p.price.as_ref(),
        ) else {
            return decide(&AiStatus::MissingApiKey);
        };
        let gate = Gate {
            session: self,
            run,
            prompt: p,
            open: RefCell::default(),
            sent: RefCell::default(),
        };
        let settings = EmbeddingSettings {
            dimensions: p.def.dimensions(),
            ..EmbeddingSettings::new(&p.def.model)
        };
        let sent: Vec<String> = texts.iter().map(|t| p.context.wrap(&t.text)).collect();
        let sending = embed_texts_gated(
            provider.provider(),
            &self.tools.limiter,
            &NoEmbeddingCache,
            &gate,
            &settings,
            &sent,
        );
        let answer = extra::with(p.extra.clone(), sending).await?;
        let mut commit = PromptCommit::default();
        let mut costs = Vec::new();
        let holds = gate.sent.take();
        for (request, hold) in answer.requests.iter().zip(&holds) {
            let url = match request.texts.as_slice() {
                [one] => texts[*one].pages.first().copied(),
                _ => None,
            };
            let redactions = request.texts.iter().map(|i| texts[*i].redactions).sum();
            let tokens = request.estimated_input_tokens;
            let rates = price
                .basis()
                .actual_rates(tokens)
                .ok_or_else(|| StoreError::InvalidInput("Preis unbekannt".into()))?;
            let row = detailed_request_record(
                &self.log_context(run, p, url, redactions),
                &rates,
                hold.maximum(),
                &request.outcome().with_estimate(tokens),
                &OutcomeDetails::default(),
            );
            costs.push(row.record.cost);
            commit.requests.push((row.record, row.details));
        }
        let mut dimensions = None;
        let mut rows = Vec::new();
        for (text, result) in texts.iter().zip(answer.results) {
            if result.error.as_ref().is_some_and(|e| e.is_interrupted()) {
                continue;
            }
            let vector = result
                .vector
                .and_then(|v| Some((u32::try_from(v.len()).ok()?, v)));
            let (status, value) = match vector {
                // Vektoren eines Requests müssen vergleichbar sein.
                Some((n, _)) if *dimensions.get_or_insert(n) != n => {
                    (AiStatus::InvalidOutput, None)
                }
                Some((n, vector)) => {
                    for id in &text.pages {
                        rows.push((*id, text.hash.clone(), vector.clone()));
                    }
                    (AiStatus::Success, Some(json!({"dimensions": n})))
                }
                None => (result.status, None),
            };
            for (n, id) in text.pages.iter().enumerate() {
                let shared = n > 0 && status == AiStatus::Success;
                let status = if shared {
                    // Vor den gesendeten Requests: `request_id` der Ergebnisse ist die letzte Protokollzeile.
                    let row = self.free_row(run, p, *id, text.redactions);
                    commit
                        .requests
                        .insert(0, (row, requests::RequestDetails::default()));
                    &AiStatus::SuccessCached
                } else {
                    &status
                };
                commit.results.push(p.result(*id, status, value.clone()));
            }
            if matches!(status, AiStatus::QuotaExceeded) {
                self.halt_provider(p, &status);
            }
        }
        if let Some(dimensions) = dimensions.filter(|_| !rows.is_empty()) {
            let mut all = self.vectors.borrow_mut();
            let known = all.entry(index).or_default();
            for (id, hash, _) in &rows {
                known.entry(hash.clone()).or_insert((*id, dimensions));
            }
            let inputs = rows
                .iter()
                .map(|(id, hash, _)| (*id, vectors::text_hash(hash).to_string()));
            commit.inputs = Some((p.def.id.clone(), inputs.collect()));
            commit.vectors = Some((p.source(dimensions), rows));
        }
        let saved = store::commit(run.conn, &commit);
        let sent = costs.len() as u64;
        if sent > 0 {
            self.tools.limiter.note_save(saved.is_ok());
        }
        for (hold, cost) in holds.into_iter().zip(costs) {
            hold.settle(cost);
        }
        if let Err(e) = saved {
            // Der Vektorindex nennt sonst Vektoren, die nicht gespeichert sind.
            self.vectors.borrow_mut().remove(&index);
            return Err(e);
        }
        run.requests.set(run.requests.get() + sent);
        // Abgelehnter Schlüssel: Kein weiteres Bündel dieses Anbieters.
        for (_, rejection) in self
            .tools
            .adapters
            .rejections()
            .into_iter()
            .filter(|(name, _)| self.is_provider(p, name))
        {
            self.halt_provider(p, &rejection.status());
        }
        Ok(())
    }

    /// Gehört ein Name aus [`AdapterSet::rejections`] zum Anbieter des Prompts? Eigene Endpunkte stehen dort mit Anzeigenamen.
    fn is_provider(&self, p: &Planned, name: &str) -> bool {
        name == p.def.provider
            || self
                .tools
                .adapters
                .custom
                .iter()
                .any(|c| c.id() == p.def.provider && c.endpoint().name == name)
    }

    /// Übernimmt einen vorhandenen Vektor für eine Seite mit gleichem Text.
    fn reuse(
        &self,
        run: &Run<'_>,
        p: &Planned,
        url_id: i64,
        text: (&str, u32),
        (from, dimensions): (i64, u32),
    ) -> Result<(), StoreError> {
        let (hash, redactions) = text;
        let source = p.source(dimensions);
        let vectors = if from == url_id {
            None
        } else {
            store::vector(run.conn, &source, from)?
                .map(|v| (source, vec![(url_id, hash.to_string(), v)]))
        };
        let row = self.free_row(run, p, url_id, redactions);
        store::commit(
            run.conn,
            &PromptCommit {
                requests: vec![(row, requests::RequestDetails::default())],
                vectors,
                inputs: Some((
                    p.def.id.clone(),
                    vec![(url_id, vectors::text_hash(hash).to_string())],
                )),
                results: vec![p.result(
                    url_id,
                    &AiStatus::SuccessCached,
                    Some(json!({"dimensions": dimensions})),
                )],
                ..PromptCommit::default()
            },
        )
    }

    /// Eingabe des ersten Prompts für eine URL und die gesendeten Texte, wie sie der Anbieter bekommt (INTEG-170).
    pub(super) fn single_input(
        &self,
        url_id: i64,
    ) -> Result<(Result<Composed, AiStatus>, Vec<String>), StoreError> {
        let Some((_, _, input)) = self.compose(&[(url_id, vec![0])])?.pop() else {
            return Ok((Err(AiStatus::SkippedInputUnavailable), Vec::new()));
        };
        let p = &self.prompts[0];
        let parts = input.as_ref().map(|input| match p.category {
            PromptCategory::Chat => p.sent_texts(&input.parts),
            PromptCategory::Moderation => vec![input.text()],
            PromptCategory::Embeddings => vec![p.context.wrap(&input.text())],
        });
        let parts = parts.unwrap_or_default();
        Ok((input, parts))
    }

    /// Sendet den ersten Prompt für eine URL über denselben Weg wie ein Lauf (INTEG-170).
    pub(super) async fn single(
        &self,
        run: &Run<'_>,
        url_id: i64,
        input: Composed,
    ) -> Result<(), StoreError> {
        let p = &self.prompts[0];
        if p.takes_image() {
            return self.image(run, url_id, vec![(0, input)]).await;
        }
        if p.category != PromptCategory::Embeddings {
            return self.entry(run, 0, url_id, input).await;
        }
        let text = input.text();
        let shared = SharedText {
            hash: p.context.hash_of(&text),
            text,
            redactions: input.redactions,
            pages: vec![url_id],
        };
        self.bundle(run, 0, vec![shared]).await
    }

    /// Verteilt einen Seitenblock auf die Warteschlangen der Anbieter; Einträge ohne Request sind danach geschrieben.
    fn queue(&self, run: &Run<'_>, block: &[(i64, Vec<usize>)]) -> Result<Queues, StoreError> {
        let mut decided: BTreeMap<(usize, String), Vec<i64>> = BTreeMap::new();
        let standing: Vec<Option<AiStatus>> =
            self.prompts.iter().map(|p| self.standing(p)).collect();
        let mut open: Work = Vec::new();
        for (id, wanted) in block {
            let (stopped, send): (Vec<usize>, Vec<usize>) =
                wanted.iter().copied().partition(|i| standing[*i].is_some());
            for i in stopped {
                if let Some(status) = &standing[i] {
                    decided
                        .entry((i, status.to_string()))
                        .or_default()
                        .push(*id);
                }
            }
            if !send.is_empty() {
                open.push((*id, send));
            }
        }
        let mut queues: Queues = BTreeMap::new();
        let mut texts: BTreeMap<usize, Vec<SharedText>> = BTreeMap::new();
        let mut images: BTreeMap<i64, Vec<(usize, Composed)>> = BTreeMap::new();
        let inputs = if open.is_empty() {
            Vec::new()
        } else {
            self.compose(&open)?
        };
        for (i, id, input) in inputs {
            let p = &self.prompts[i];
            let input = match input {
                Ok(input) => input,
                Err(status) => {
                    decided.entry((i, status.to_string())).or_default().push(id);
                    continue;
                }
            };
            if p.takes_image() {
                images.entry(id).or_default().push((i, input));
                continue;
            }
            if p.category != PromptCategory::Embeddings {
                queues
                    .entry(p.def.provider.clone())
                    .or_default()
                    .push_back((i, Item::Entry(id, input)));
                continue;
            }
            let text = input.text();
            let hash = p.context.hash_of(&text);
            if let Some(known) = self.known_vector(run.conn, i, &hash)? {
                self.reuse(run, p, id, (&hash, input.redactions), known)?;
                continue;
            }
            let shared = texts.entry(i).or_default();
            match shared.iter_mut().find(|t| t.hash == hash) {
                Some(t) => t.pages.push(id),
                None => shared.push(SharedText {
                    hash,
                    text,
                    redactions: input.redactions,
                    pages: vec![id],
                }),
            }
        }
        for (i, mut rest) in texts {
            let p = &self.prompts[i];
            let size = self.batch_size(p).max(1);
            while !rest.is_empty() {
                let tail = rest.split_off(size.min(rest.len()));
                queues
                    .entry(p.def.provider.clone())
                    .or_default()
                    .push_back((i, Item::Bundle(rest)));
                rest = tail;
            }
        }
        for (id, entries) in images {
            let first = entries[0].0;
            queues
                .entry(self.prompts[first].def.provider.clone())
                .or_default()
                .push_back((first, Item::Image(id, entries)));
        }
        for ((i, status), ids) in decided {
            let p = &self.prompts[i];
            self.note_skipped(p, &status, &ids);
            store::set_status(run.conn, &p.def.id, &p.version, &ids, &status)?;
        }
        Ok(queues)
    }

    /// Weder angehalten noch wegen nicht gespeicherter Antworten am Ende.
    pub(super) fn may_send(&self, run: &Run<'_>) -> bool {
        run.control.state() == ControlState::Running && !self.tools.limiter.saves_exhausted()
    }

    async fn worker(&self, run: &Run<'_>, queue: &RefCell<VecDeque<(usize, Item)>>) {
        while self.may_send(run) {
            let Some((index, item)) = queue.borrow_mut().pop_front() else {
                return;
            };
            let result = match item {
                Item::Entry(url_id, input) => self.entry(run, index, url_id, input).await,
                Item::Bundle(texts) => self.bundle(run, index, texts).await,
                Item::Image(url_id, entries) => self.image(run, url_id, entries).await,
            };
            if let Err(e) = result {
                run.errors.borrow_mut().push(e.to_string());
            }
        }
    }

    fn set_all(
        &self,
        conn: &Connection,
        work: &[(i64, Vec<usize>)],
        status: &AiStatus,
    ) -> Result<(), StoreError> {
        for (i, p) in self.prompts.iter().enumerate() {
            let ids: Vec<i64> = work
                .iter()
                .filter(|(_, wanted)| wanted.contains(&i))
                .map(|(id, _)| *id)
                .collect();
            store::set_status(conn, &p.def.id, &p.version, &ids, &status.to_string())?;
        }
        Ok(())
    }

    /// Verlangt der Voranschlag eine Bestätigung? Dann stehen die Einträge danach auf `Pending (confirmation)`.
    fn must_wait(
        &self,
        run: &Run<'_>,
        work: &[(i64, Vec<usize>)],
        required: impl Fn(MicroUsd) -> bool,
    ) -> Result<bool, StoreError> {
        let surveys = self.survey(run.conn, work, run.retry_refusals)?;
        let rows = self.estimates(run.conn, &surveys)?;
        let requests: u64 = rows.iter().map(|r| r.requests).sum();
        let unpriced = rows
            .iter()
            .any(|r| r.requests > 0 && r.estimate.runs_unpriced());
        let tasks: Vec<_> = rows.into_iter().map(|r| r.estimate).collect();
        let expected = EstimateTotals::of_tasks(&tasks).expected;
        run.expected.set(expected);
        let wait = unpriced || (requests > 0 && required(expected));
        if !wait {
            return Ok(false);
        }
        for (p, survey) in self.prompts.iter().zip(surveys) {
            let set = |ids: &[i64], status: &AiStatus| {
                store::set_status(run.conn, &p.def.id, &p.version, ids, &status.to_string())
            };
            let blocked = p.model.as_ref().err().cloned();
            let blocked =
                blocked.or_else(|| p.price.is_none().then_some(AiStatus::SkippedPriceUnknown));
            set(
                &survey.open,
                &blocked.unwrap_or(AiStatus::PendingConfirmation),
            )?;
            for (id, status) in &survey.decided {
                set(&[*id], status)?;
            }
        }
        Ok(true)
    }

    /// Führt die Einträge `work` aus.
    pub(crate) async fn run(
        &self,
        run: &Run<'_>,
        work: Work,
        confirmation: Confirmation,
    ) -> Result<RunEnd, StoreError> {
        if work.is_empty() || !self.env.switch.is_on() {
            return Ok(RunEnd::Completed);
        }
        if let Some(required) = confirmation.required(run.ledger) {
            if self.must_wait(run, &work, required)? {
                return Ok(RunEnd::NeedsConfirmation);
            }
        }
        self.set_all(run.conn, &work, &AiStatus::Pending)?;
        for p in &self.prompts {
            if p.category == PromptCategory::Embeddings {
                vectors::set_suffix(run.conn, &p.source(0).label(), p.context.suffix())?;
            }
        }
        for a in &self.tools.adapters.custom {
            // Ein Lesefehler der Zählung darf die Obergrenze ohne Preis nicht aufheben (AI-013).
            a.resume_unpriced(
                requests::unpriced_requests(run.conn, run.run_id, a.id()).unwrap_or(u32::MAX),
            );
        }
        for block in work.chunks(PAGES_PER_READ) {
            if !self.may_send(run) {
                break;
            }
            let queues: Vec<_> = self
                .queue(run, block)?
                .into_iter()
                .map(|(provider, q)| (self.env.workers(&provider), RefCell::new(q)))
                .collect();
            let workers: Vec<_> = queues
                .iter()
                .flat_map(|(n, queue)| (0..*n).map(move |_| self.worker(run, queue)))
                .collect();
            tokio::select! {
                biased;
                () = self.watch(&run.control) => {}
                () = join_all(workers) => {}
            }
        }
        self.tools.limiter.set_halted(false);
        Ok(match run.control.state() {
            _ if self.tools.limiter.saves_exhausted() => RunEnd::SaveFailed,
            ControlState::Running => RunEnd::Completed,
            ControlState::Paused => RunEnd::Paused,
            ControlState::Stopped => RunEnd::Stopped,
            ControlState::Aborted => RunEnd::Aborted,
        })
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

    /// Schreibt offene Einträge für Seiten, die nicht mehr an die Reihe kamen (AI-020: ein offener Eintrag ist eine Zeile).
    pub(crate) fn mark_open(&self, conn: &Connection, ids: &[i64]) -> Result<(), StoreError> {
        for p in &self.prompts {
            store::mark_open(conn, &p.def.id, &p.version, ids)?;
        }
        Ok(())
    }
}

impl Planned {
    fn source(&self, dimensions: u32) -> EmbeddingSource {
        EmbeddingSource {
            prompt_id: self.def.id.clone(),
            prompt_version: self.version.clone(),
            provider: self.def.provider.clone(),
            model: self.def.model.clone(),
            dimensions,
        }
    }
}

/// Datei, Budget und Steuerung eines Laufs.
pub(crate) struct Run<'a> {
    pub conn: &'a Connection,
    pub ledger: &'a dyn BudgetLedger,
    pub run_id: i64,
    pub control: RunControl,
    /// „Refusals erneut versuchen“ (08 AI-015).
    pub retry_refusals: bool,
    pub requests: Cell<u64>,
    pub errors: RefCell<Vec<String>>,
    /// Erwartete Kosten laut Voranschlag; 0 ohne Voranschlag.
    pub expected: Cell<MicroUsd>,
}

impl<'a> Run<'a> {
    pub(crate) fn new(
        conn: &'a Connection,
        ledger: &'a dyn BudgetLedger,
        run_id: i64,
        control: RunControl,
        selection: Selection,
    ) -> Self {
        Self {
            conn,
            ledger,
            run_id,
            control,
            retry_refusals: selection == Selection::Refusals,
            requests: Cell::new(0),
            errors: RefCell::default(),
            expected: Cell::new(MicroUsd(0)),
        }
    }
}

/// Budget je HTTP-Eintrag eines Bündels.
struct Gate<'a> {
    session: &'a Session<'a>,
    run: &'a Run<'a>,
    prompt: &'a Planned,
    open: RefCell<Option<Hold<'a>>>,
    /// In der Reihenfolge der gesendeten Requests.
    sent: RefCell<Vec<Hold<'a>>>,
}

impl RequestGate for Gate<'_> {
    fn reserve(&self, input_tokens: u64) -> Result<(), AiStatus> {
        let hold = self
            .session
            .reserve(self.run.ledger, self.prompt, input_tokens)?;
        *self.open.borrow_mut() = Some(hold);
        Ok(())
    }
    fn sent(&self) {
        self.sent.borrow_mut().extend(self.open.take());
    }
    fn unsent(&self) {
        self.open.take();
    }
}

/// Hält Prompts zurück, deren Segment noch keine Zuordnung hat: die Analyse fehlt oder kannte das Segment nicht.
fn hold_unassigned(
    active: &mut super::ActivePrompts,
    file: &CrawlFile,
    cfg: &CrawlConfig,
) -> Result<(), StoreError> {
    let used = active.segments();
    if used.is_empty() {
        return Ok(());
    }
    let mut pending = job::pending_segments(file, cfg, &used)?;
    let known = job::segment_names(file, cfg)?;
    pending.extend(used.into_iter().filter(|s| !known.contains(s)));
    active.hold_segments(cfg, &pending);
    Ok(())
}

fn prepare(
    job: &PromptsJob,
    images: Option<&RunImages>,
) -> Result<super::ActivePrompts, PromptsError> {
    let mut active = active_prompts(&job.config, &job.only);
    if images.is_none() {
        active.hold_images(&job.config);
    }
    if active.prompts.is_empty() {
        return Err(PromptsError::NoPrompts(active.notices));
    }
    Ok(active)
}

/// Kostenvoranschlag (AI-012): dieselben Einträge wie der Lauf, ohne Request und ohne Schreibzugriff. Je Prompt eine Zeile mit der
/// Aufgabe `prompt:<id>`. Ohne Bilder: Prompts mit Bild-Eingabe laufen nicht; mit Bildern [`estimate_prompts_with`].
pub fn estimate_prompts(
    env: &RunEnv,
    job: &PromptsJob,
) -> Result<Vec<RequestTaskEstimate>, PromptsError> {
    estimate_prompts_with(env, job, None).map(|(rows, _)| rows)
}

/// Wie [`estimate_prompts`] mit den Bildern des Crawls; dazu die Zeile „Bilder werden neu geladen“ (AI-012).
pub fn estimate_prompts_with(
    env: &RunEnv,
    job: &PromptsJob,
    images: Option<&RunImages>,
) -> Result<(Vec<RequestTaskEstimate>, Option<ImageReload>), PromptsError> {
    let mut active = prepare(job, images)?;
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadOnly)?;
    let occupancy = file.occupancy(&*env.clock)?;
    if occupancy.foreign_led(std::process::id()) {
        return Err(PromptsError::Job(JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        }));
    }
    if file.effective_state(&*env.clock)? == os_model::CrawlState::Incomplete {
        return Err(PromptsError::Job(JobError::Interrupted));
    }
    let conn = file.conn();
    let tools = Tools::new(env);
    hold_unassigned(&mut active, &file, &job.config)?;
    let session = Session::new(
        env,
        &tools,
        &job.crawl_path,
        &job.config,
        job.pages.clone(),
        &active.prompts,
    )
    .with_images(images)
    .with_segments(&file)?;
    let work = session.work(conn, &store::page_ids(conn)?, job.selection)?;
    let surveys = session.survey(conn, &work, job.selection == Selection::Refusals)?;
    let open = session.prompts.iter().zip(&surveys);
    let open: Vec<_> = open.map(|(p, s)| (p, s.open.as_slice())).collect();
    let reload = session.reload(&open);
    Ok((session.estimates(conn, &surveys)?, reload))
}

/// Führt einen Lauf aus. Die Zukunft ist nicht `Send` (SQLite-Verbindung); siehe [`run_prompts_blocking`].
///
/// Ohne Bilder: Prompts mit Bild-Eingabe laufen nicht und werden gemeldet. Mit Bildern: [`run_prompts_with`].
pub async fn run_prompts(env: &RunEnv, job: &PromptsJob) -> Result<PromptsOutcome, PromptsError> {
    run_prompts_with(env, job, None).await
}

/// Wie [`run_prompts`] mit den Bildern des Crawls und ihrem Lader (08 AI-026).
pub async fn run_prompts_with(
    env: &RunEnv,
    job: &PromptsJob,
    images: Option<&RunImages>,
) -> Result<PromptsOutcome, PromptsError> {
    let active = prepare(job, images)?;
    // Besitz vor jedem Schreibzugriff (AI-020): unterbrochen oder fremd geführt lehnt ab, ohne die Datei zu ändern.
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let result = run_owned(env, job, active, images).await;
    let finished = owner.finish();
    let outcome = result?;
    if outcome.end != RunEnd::SaveFailed {
        finished?;
    }
    Ok(outcome)
}

async fn run_owned(
    env: &RunEnv,
    job: &PromptsJob,
    mut active: super::ActivePrompts,
    images: Option<&RunImages>,
) -> Result<PromptsOutcome, PromptsError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let control = RunControl::new();
    let _registered = crate::run::controls().register(&job.crawl_path, control.clone());
    let lock = crate::run::queue::file_lock(&job.crawl_path);
    let _turn = lock.lock().await;
    hold_unassigned(&mut active, &file, &job.config)?;
    let tools = Tools::new(env);
    let _limiter = crate::run::controls().register_limiter(&job.crawl_path, tools.limiter.clone());
    let session = Session::new(
        env,
        &tools,
        &job.crawl_path,
        &job.config,
        job.pages.clone(),
        &active.prompts,
    )
    .with_images(images)
    .with_segments(&file)?;
    let work = session.work(conn, &store::page_ids(conn)?, job.selection)?;
    let mut outcome = PromptsOutcome {
        run_id: None,
        end: RunEnd::Completed,
        requests: 0,
        statuses: BTreeMap::new(),
        commit_errors: Vec::new(),
        notices: active.notices,
        rejected: Vec::new(),
        images: None,
    };
    if !work.is_empty() {
        let ledger = job::shared_ledger(&job.crawl_path, conn, &job.config.ai.budget)?;
        let run_id = job::begin_run(conn, env, &job.config, &*ledger)?;
        let run = Run::new(conn, &*ledger, run_id, control, job.selection);
        let end = match job::confirmation_for(conn, env, run_id, job.confirmation) {
            Ok(confirmation) => session.run(&run, work, confirmation).await,
            Err(e) => Err(e),
        };
        // Immer abschließen: „Fortsetzen“ der Decision-Fragen nimmt die jüngste offene Laufzeile.
        let closed = answers::finish_run(conn, run_id, &env.clock.now().to_db());
        outcome.end = end?;
        // Nimmt die Datei nichts mehr an, zählt die Meldung, nicht der Fehler der Laufzeile.
        let failed = outcome.end == RunEnd::SaveFailed;
        if !failed {
            closed?;
        }
        outcome.run_id = Some(run_id);
        outcome.requests = run.requests.get();
        outcome.commit_errors = run.errors.take();
        // Neue Vektoren der Embedding-Quelle machen die gespeicherte Analyse alt (INTEG-180).
        let source = job.config.embeddings.prompt_id();
        if job.config.embeddings.enabled && session.prompts.iter().any(|p| p.def.id == source) {
            let marked = vectors::mark_analysis_stale(conn);
            if !failed {
                marked?;
            }
        }
    }
    for p in &session.prompts {
        outcome.statuses.insert(
            p.def.id.clone(),
            store::status_counts(conn, &p.def.id, &p.version)?,
        );
    }
    outcome.rejected = rejections(&tools.adapters);
    if outcome.end == RunEnd::SaveFailed {
        outcome.rejected.push(RunNotice::SaveFailed);
    }
    outcome.images = session.pictures.as_ref().map(Pictures::stats);
    Ok(outcome)
}

/// Anbieter, die den Schlüssel in diesem Lauf abgelehnt haben.
pub(crate) fn rejections(adapters: &AdapterSet) -> Vec<RunNotice> {
    adapters
        .rejections()
        .into_iter()
        .map(|(provider, r)| RunNotice::ProviderRejected {
            provider,
            http_status: r.http_status,
        })
        .collect()
}

/// Wie [`run_prompts`] auf einem eigenen Thread mit eigener Laufzeit; blockiert bis zum Ende. Aufruf aus `spawn_blocking`.
pub fn run_prompts_blocking(
    env: RunEnv,
    job: PromptsJob,
    images: Option<RunImages>,
) -> Result<PromptsOutcome, PromptsError> {
    let failed = |e: String| PromptsError::Job(JobError::Store(e));
    std::thread::Builder::new()
        .name("os-ai-prompts".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| failed(e.to_string()))?
                .block_on(run_prompts_with(&env, &job, images.as_ref()))
        })
        .map_err(|e| failed(e.to_string()))?
        .join()
        .map_err(|_| failed("Prompt-Lauf abgestürzt".into()))?
}
