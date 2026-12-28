//! Ablauf eines Vorschlagslaufs je Element (AI-070, AI-071, AI-072, AI-075; AI-012 … AI-021).
//!
//! Je URL: Eingabe aufbereiten (Feldauswahl, Schwärzung, [`PreparedInput`]), Cache prüfen (AI-015), Budget reservieren
//! (AI-013), **genau ein** Request über [`crate::policy::guard::execute`] (Vorschau-Schalter → Einwilligung → Routing →
//! Adapter; der einzige Weg zu den Adaptern), lokale Schema-Prüfung mit Reparaturversuch (AI-021), Prüfung jedes
//! Kandidaten (AI-075); ist keiner gültig, folgen höchstens `repair_rounds` Reparaturrunden mit den konkreten
//! Verstößen. Jede Antwort wird **atomar** übernommen: Protokollzeilen (AI-014, über `RequestMeta::request_outcome`),
//! Cache-Eintrag und Elementeintrag in einer Transaktion ([`SuggestStore::commit`]), danach `BudgetLedger::settle`.
//! Wiederholungen, Timeouts und der Schutzschalter laufen über [`Limiter::run_classified`] (nur eine Antwort mit Inhalt
//! setzt zurück, Refusals sind neutral, AI-017 Nachtrag 26.11.2026). Nach Abschluss aller URLs läuft der Nachlauf der
//! Dublettenprüfung (AI-071 Stufe 2) über die Einträge des Laufs ohne Request; bis dahin sind die Einträge vorläufig.
//!
//! Lebenszyklus (AI-020, Nachtrag 26.11.2026): Vor dem Senden sind alle Einträge `Pending`. Nach [`RunControl::stop`]
//! (Pause bzw. „Gestoppt (endgültig)“) geht kein weiterer Request hinaus; laufende werden abgewartet und übernommen,
//! offene bleiben `Pending` und belegen keine Reservierung (reserviert wird unmittelbar vor dem Senden). Bricht der
//! Prozess ab, fehlt für einen nicht übernommenen Request jede Spur (keine Protokollzeile, keine Kosten).
//!
//! Alt-Texte (AI-073, [`Engine::run_images`]): Das Bild wird je Eintrag erst geladen, wenn Einwilligung, Sperren und Budget
//! den Request zulassen (AI-026, „Reihenfolge“). Es bleibt bis zum letzten Request des Eintrags im Speicher,
//! Reparaturrunden senden dasselbe Bild. Den Nachlauf der Dublettenprüfung gibt es für Alt-Texte nicht.
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::Poll;

use os_model::ai::{sizes, AiStatus};
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, Reservation};
use os_model::time::Clock;
use os_store::ai::cache::{CacheRow, STATUS_REFUSAL, STATUS_SUCCESS};
use os_store::ai::requests::{RequestDetails, RequestRecord};
use os_store::ai::suggestions::{ElementRecord, StoredCandidate, SuggestionCommit};
use serde_json::{json, Value};
use tokio::sync::watch;

use super::alt::{image_tokens, AltImage, AltRun};
use super::dedupe::{post_pass, post_pass_run, select, SiteIndex};
use super::element::Element;
use super::limits::{ElementLimits, SuggestOptions};
use super::prompt::{self, PromptContext, PROMPT_VERSION};
use super::style::StyleRules;
use super::validate::{Checker, PixelMeter};
use crate::adapters::openai_responses::RequestMeta;
use crate::cache::{
    canonical_json, input_hash, CacheKey, CacheKeyInput, CacheOptions, ExecutionPath,
};
use crate::catalog::{AnswerTokens, TaskPlan};
use crate::cost::{
    cache_hit_record, detailed_request_record, raw_output_tokens, reservation_for, LogContext,
    OutcomeDetails, PriceBasis,
};
use crate::decisions::exec::ImageStats;
use crate::limits::{AttemptFailure, BreakerEffect, FinalError, Limiter, RequestSpec};
use crate::policy::{
    guard, ConsentGate, FieldValue, FieldValues, InputField, PreparedInput, Redactor,
};
use crate::preview::PreviewSwitch;
use crate::provider::{
    AiProvider, Capabilities, Model, Outcome, ProviderError, ProviderFuture, Request, Response,
};
use crate::run::images::{ImageRefusal, ReadyLease};
use crate::schema::{
    run_with_repair_redacted, FailureStatus, RawAnswer, RepairAttempts, ResponseSchema,
    StructuredOutcome,
};

/// Zukunft der Speicherschnittstelle.
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Gecachtes Ergebnis (AI-015: Erfolge und Refusals).
#[derive(Debug, Clone, PartialEq)]
pub enum CachedAnswer {
    Success(Value),
    Refusal,
}

/// Speicher eines Laufs: in der App die Schreibwarteschlange der Crawl-Datei, in Tests und im CLI [`FileStore`].
pub trait SuggestStore: Send + Sync {
    fn cached(&self, key: String) -> StoreFuture<'_, Option<CachedAnswer>>;
    /// Schreibt Protokollzeilen, Cache-Einträge und Elementeintrag atomar; liefert die neuen Protokoll-IDs.
    fn commit(&self, commit: SuggestionCommit) -> StoreFuture<'_, Vec<i64>>;
    fn load_all(&self, element: Element) -> StoreFuture<'_, Vec<ElementRecord>>;
    fn save_all(&self, records: Vec<ElementRecord>) -> StoreFuture<'_, ()>;
    fn mark_pending(&self, element: Element, url_ids: Vec<i64>, run_id: i64)
        -> StoreFuture<'_, ()>;
}

/// [`SuggestStore`] über einer geöffneten Crawl-Datei.
pub struct FileStore {
    file: Mutex<os_store::CrawlFile>,
    unsaved: std::sync::atomic::AtomicUsize,
}

impl FileStore {
    pub fn new(file: os_store::CrawlFile) -> Self {
        Self {
            file: Mutex::new(file),
            unsaved: Default::default(),
        }
    }

    /// Zahl der Einträge, die die Datei nicht annahm; sie bleiben `Pending`.
    pub fn unsaved(&self) -> usize {
        self.unsaved.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Zugriff auf die Datei (z. B. für Prüfungen in Tests).
    pub fn with<R>(&self, f: impl FnOnce(&os_store::CrawlFile) -> R) -> R {
        let guard = self.file.lock().unwrap_or_else(|p| p.into_inner());
        f(&guard)
    }

    pub fn into_inner(self) -> os_store::CrawlFile {
        self.file.into_inner().unwrap_or_else(|p| p.into_inner())
    }
}

fn store_err(e: os_store::StoreError) -> String {
    e.to_string()
}

impl SuggestStore for FileStore {
    fn cached(&self, key: String) -> StoreFuture<'_, Option<CachedAnswer>> {
        let result = self.with(|f| {
            let row = os_store::ai::cache::get(f.conn(), &key).map_err(store_err)?;
            Ok(row.and_then(|row| {
                if row.status == STATUS_REFUSAL {
                    Some(CachedAnswer::Refusal)
                } else {
                    serde_json::from_str(&row.result_json)
                        .ok()
                        .map(CachedAnswer::Success)
                }
            }))
        });
        Box::pin(async move { result })
    }
    fn commit(&self, commit: SuggestionCommit) -> StoreFuture<'_, Vec<i64>> {
        let result =
            self.with(|f| os_store::ai::suggestions::commit(f.conn(), &commit).map_err(store_err));
        if result.is_err() {
            self.unsaved
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Box::pin(async move { result })
    }
    fn load_all(&self, element: Element) -> StoreFuture<'_, Vec<ElementRecord>> {
        let result = self.with(|f| {
            os_store::ai::suggestions::load_all(f.conn(), element.id()).map_err(store_err)
        });
        Box::pin(async move { result })
    }
    fn save_all(&self, records: Vec<ElementRecord>) -> StoreFuture<'_, ()> {
        let result = self
            .with(|f| os_store::ai::suggestions::save_all(f.conn(), &records).map_err(store_err));
        Box::pin(async move { result })
    }
    fn mark_pending(
        &self,
        element: Element,
        url_ids: Vec<i64>,
        run_id: i64,
    ) -> StoreFuture<'_, ()> {
        let result = self.with(|f| {
            os_store::ai::suggestions::mark_pending(f.conn(), element.id(), &url_ids, Some(run_id))
                .map_err(store_err)
        });
        Box::pin(async move { result })
    }
}

/// Eingabe einer Seite (Kontext nach AI-070). Der Seitentext ist bereits nach INTEG-172 gekürzt.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PageInput {
    pub url_id: i64,
    pub address: String,
    pub title: Option<String>,
    pub meta_description: Option<String>,
    pub h1: Option<String>,
    /// Seitentext-Auszug.
    pub text: Option<String>,
    /// Seitensprache (BCP-47), z. B. aus `<html lang>`, sonst aus der lokalen Erkennung.
    pub language: Option<String>,
    /// Seitentyp (AI-050), sofern vorhanden.
    pub page_type: Option<String>,
    /// Suchintention (AI-051), sofern vorhanden.
    pub search_intent: Option<String>,
    /// Fokus-Begriff (CSV-Import `Address,Keyword`).
    pub focus: Option<String>,
}

/// Nur Art und Größe (AI-026).
impl std::fmt::Debug for PageInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageInput")
            .field("url_id", &self.url_id)
            .field("address", &sizes::text(&self.address))
            .field("title", &sizes::optional(&self.title))
            .field("meta_description", &sizes::optional(&self.meta_description))
            .field("h1", &sizes::optional(&self.h1))
            .field("text", &sizes::optional(&self.text))
            .field("language", &sizes::optional(&self.language))
            .field("page_type", &sizes::optional(&self.page_type))
            .field("search_intent", &sizes::optional(&self.search_intent))
            .field("focus", &sizes::optional(&self.focus))
            .finish()
    }
}

impl PageInput {
    /// Werte, die auch in der Anweisung stehen dürfen (AI-070, Nachtrag 23.12.2026): `html_lang` nur als Sprachcode,
    /// sonst lokale Erkennung; Fokus-Keyword einzeilig und gekürzt; Suchabsicht nur aus den festen Werten.
    pub fn checked(&self) -> Self {
        use crate::prompt_text;
        let sample = [&self.text, &self.title, &self.h1, &self.meta_description];
        let sample: Vec<&str> = sample.into_iter().filter_map(|t| t.as_deref()).collect();
        let declared = self.language.as_deref();
        Self {
            language: declared.and_then(|l| prompt_text::page_language(Some(l), &sample.join(" "))),
            focus: self
                .focus
                .as_deref()
                .map(|f| prompt_text::single_line(f, prompt_text::MAX_USER_TEXT)),
            search_intent: self
                .search_intent
                .as_deref()
                .and_then(prompt_text::search_intent)
                .map(str::to_string),
            ..self.clone()
        }
    }

    /// Feldwerte vor Feldauswahl und Schwärzung.
    pub fn field_values(&self) -> FieldValues {
        let mut v = FieldValues::new();
        let mut put = |field: InputField, value: Option<&str>| {
            if let Some(value) = value.map(str::trim).filter(|s| !s.is_empty()) {
                v.insert(field, FieldValue::Text(value.to_string()));
            }
        };
        put(InputField::Url, Some(&self.address));
        put(InputField::Title, self.title.as_deref());
        put(
            InputField::MetaDescription,
            self.meta_description.as_deref(),
        );
        put(InputField::H1, self.h1.as_deref());
        put(InputField::PageText, self.text.as_deref());
        put(InputField::HtmlLang, self.language.as_deref());
        put(InputField::PageType, self.page_type.as_deref());
        v
    }
}

/// Steuerung eines laufenden Laufs (Pause und Stoppen nach AI-020, Nachtrag 26.11.2026).
#[derive(Debug)]
pub struct RunControl {
    stopped: watch::Sender<bool>,
}

impl Default for RunControl {
    fn default() -> Self {
        Self {
            stopped: watch::Sender::new(false),
        }
    }
}

impl RunControl {
    /// Ab jetzt kein neuer Request, auch keine Wiederholung; Wartezeiten enden. Laufende werden abgewartet und
    /// übernommen.
    pub fn stop(&self) {
        self.stopped.send_replace(true);
    }
    pub fn is_stopped(&self) -> bool {
        *self.stopped.borrow()
    }
    async fn until_stopped(&self) {
        let mut stopped = self.stopped.subscribe();
        let _ = stopped.wait_for(|s| *s).await;
    }
}

/// Ein Element-Lauf.
pub struct ElementJob<'a> {
    pub element: Element,
    /// URLs des Geltungsbereichs (jede höchstens einmal).
    pub pages: &'a [PageInput],
    pub index: &'a SiteIndex,
    pub limits: ElementLimits,
    pub options: SuggestOptions,
}

/// Ausführung eines Laufs: alle Abhängigkeiten aus dem Kern (K01 … K10) und der Anwendung.
pub struct Engine<'a> {
    pub switch: PreviewSwitch,
    pub consent: &'a ConsentGate,
    pub redactor: &'a Redactor,
    pub provider: &'a dyn AiProvider,
    pub limiter: &'a Limiter,
    pub ledger: &'a dyn BudgetLedger,
    /// Modell, effektive Reasoning-Stufe und `max_tokens` (AI-011, `catalog::plan_task`).
    pub plan: &'a TaskPlan,
    pub price: PriceBasis<'a>,
    pub store: &'a dyn SuggestStore,
    pub meter: &'a dyn PixelMeter,
    pub style: &'a dyn StyleRules,
    pub clock: &'a dyn Clock,
    pub control: &'a RunControl,
    pub run_id: i64,
    /// Endpunkt-Basis-URL (Cache-Schlüssel, global/EU).
    pub base_url: String,
    pub cache: CacheOptions,
    /// Schema-Zuschlag der Eingabeschätzung (`provider-limits.json`, AI-012).
    pub schema_overhead_tokens: u64,
    /// Gleichzeitig bearbeitete URLs (die Anbietergrenze setzt zusätzlich der [`Limiter`]).
    pub workers: usize,
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunSummary {
    pub entries: usize,
    /// Gesendete Requests (ohne Cache-Treffer).
    pub requests: usize,
    pub cache_hits: usize,
    /// Endstatus je Eintrag.
    pub statuses: BTreeMap<String, usize>,
    /// Vorzeitig beendet: gestoppt oder keine Antwort mehr speicherbar ([`Limiter::saves_exhausted`]); ohne Nachlauf.
    pub stopped: bool,
    /// URLs des Laufs (Geltungsbereich ohne übernommene URLs), aufsteigend nach Adresse.
    pub url_ids: Vec<i64>,
    /// Meldungen des Laufs: Kontoablehnung des Anbieters (08 AI-020, Nachtrag 01.12.2026, K4-54; KEY-N1).
    pub notices: Vec<crate::run::job::RunNotice>,
    /// Bildabrufe des Laufs (AI-026, „Ausgabe“).
    pub images: ImageStats,
}

/// Fehler, der einen Lauf gar nicht erst starten lässt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// Schalter „KI (Vorschau)“ aus: kein Request, keine Zeile (Plan M4 E1).
    PreviewOff,
    Options(String),
    Store(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PreviewOff => f.write_str("AI preview switch is off"),
            Self::Options(e) => write!(f, "invalid options: {e}"),
            Self::Store(e) => write!(f, "storage: {e}"),
        }
    }
}

impl std::error::Error for RunError {}

/// Führt `futures` nebenläufig im selben Task aus (ohne `tokio::spawn`: die Crawl-Datei ist nicht `'static`).
pub async fn join_all<F: Future<Output = ()>>(futures: Vec<F>) {
    let mut slots: Vec<Option<Pin<Box<F>>>> =
        futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for slot in &mut slots {
            if let Some(f) = slot {
                if f.as_mut().poll(cx).is_ready() {
                    *slot = None;
                } else {
                    pending = true;
                }
            }
        }
        if pending {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
}

/// Protokolldaten des letzten Requests des Adapters hinter [`Metered`].
#[derive(Debug, Clone, Default)]
pub(crate) struct Captured {
    pub(crate) meta: Option<RequestMeta>,
    pub(crate) final_error: Option<FinalError>,
    /// Angaben des letzten Versuchs aus `execute_detailed` (M4-N01 B11/B12).
    details: crate::provider::ExecutionDetails,
}

/// Adapter mit Wiederholungen, Timeout und Schutzschalter über den [`Limiter`] (AI-017) und Protokolldaten je Request
/// ([`RequestMeta`]). Steht hinter [`guard::execute`], damit Einwilligung, Routing und Schwärzung unverändert vorher
/// greifen.
pub(crate) struct Metered<'a> {
    inner: &'a dyn AiProvider,
    limiter: &'a Limiter,
    estimated_input_tokens: u64,
    captured: Mutex<Captured>,
}

impl<'a> Metered<'a> {
    pub(crate) fn new(
        inner: &'a dyn AiProvider,
        limiter: &'a Limiter,
        estimated_input_tokens: u64,
    ) -> Self {
        Self {
            inner,
            limiter,
            estimated_input_tokens,
            captured: Mutex::new(Captured::default()),
        }
    }
    pub(crate) fn take(&self) -> Captured {
        std::mem::take(&mut *self.captured.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

fn attempt_failure(error: ProviderError) -> AttemptFailure {
    match &error {
        ProviderError::OutputLimitReached { reason } => {
            let reason = reason.clone();
            let mut f = AttemptFailure::from(error).with_error_code(reason);
            f.http_status = Some(200);
            f
        }
        _ => AttemptFailure::from(error),
    }
}

impl AiProvider for Metered<'_> {
    fn provider_id(&self) -> &str {
        self.inner.provider_id()
    }
    fn origin(&self) -> Option<String> {
        self.inner.origin()
    }
    fn cache_params(&self, model: &str) -> Value {
        self.inner.cache_params(model)
    }
    /// Wie `execute`; reicht die Angaben des letzten Versuchs weiter (M4-N01 B11/B12).
    fn execute_detailed(&self, request: Request) -> crate::provider::DetailedFuture<'_> {
        Box::pin(async move {
            let result = self.execute(request).await;
            let details = self
                .captured
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .details
                .clone();
            crate::provider::DetailedResult { result, details }
        })
    }
    fn models(&self) -> ProviderFuture<'_, Vec<Model>> {
        self.inner.models()
    }
    fn execute(&self, request: Request) -> ProviderFuture<'_, Response> {
        Box::pin(async move {
            let spec = RequestSpec::new(
                request.model.provider.clone(),
                request.model.id.clone(),
                self.estimated_input_tokens,
            );
            let exec = self
                .limiter
                .run_classified(
                    &spec,
                    |_| {
                        let request = request.clone();
                        async move {
                            let detailed = self.inner.execute_detailed(request).await;
                            // Q11-02 (INTEG-005): `Retry-After` des Adapters geht an den Limiter wie in der KI-Analyse
                            // (dort erreicht das `AttemptFailure` des Adapters den Limiter unverändert) – auch bei 5xx/529.
                            let (retry_after, retry_at) =
                                (detailed.details.retry_after, detailed.details.retry_at);
                            self.captured
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .details = detailed.details;
                            detailed.result.map_err(|error| {
                                let mut failure = attempt_failure(error);
                                failure.retry_after = retry_after.or(failure.retry_after);
                                failure.retry_at = retry_at.or(failure.retry_at);
                                failure
                            })
                        }
                    },
                    |response: &Response| {
                        if response.refusal {
                            BreakerEffect::Neutral
                        } else {
                            BreakerEffect::Reset
                        }
                    },
                )
                .await;
            let reply = exec
                .result
                .as_ref()
                .ok()
                .map(|r| (200u16, Some(r.usage.clone()), r.provider_request_id.clone()));
            let meta = RequestMeta::from_execution(&exec, reply);
            let mut captured = self.captured.lock().unwrap_or_else(|p| p.into_inner());
            captured.meta = Some(meta);
            captured.final_error = exec.result.as_ref().err().cloned();
            drop(captured);
            exec.result.map_err(|e| e.error)
        })
    }
}

/// Ergänzt die Protokolldaten eines Requests um die Angaben aus `execute_detailed` (M4-N01 B11/B12): gemeldete Tokens
/// einer 2xx-Antwort (auch beim Abbruch an der Ausgabegrenze; die Tokens werden verbucht, AI-020), fehlende Request-ID
/// und den Refusal-Text, gekürzt auf 500 Zeichen an einer Zeichengrenze (AI-014).
pub(crate) fn with_details(
    mut meta: RequestMeta,
    details: &crate::provider::ExecutionDetails,
) -> RequestMeta {
    let success = details.http_status.is_some_and(|s| (200..300).contains(&s));
    if meta.usage.is_none() && success {
        // Auch ohne `usage` kam eine Antwort: Kosten aus der Schätzung (AI-014).
        meta.usage = details.usage.clone();
        meta.response_received = true;
    }
    if meta.provider_request_id.is_none() {
        meta.provider_request_id = details.provider_request_id.clone();
    }
    if let Some(reason) = &details.refusal_reason {
        let max = os_store::ai::requests::REFUSAL_REASON_MAX_CHARS;
        meta.refusal_reason = Some(match reason.char_indices().nth(max) {
            Some((byte, _)) => reason[..byte].to_string(),
            None => reason.clone(),
        });
    }
    meta
}

/// Ein Request innerhalb einer Runde.
#[derive(Debug, Clone)]
struct Sent {
    reservation: Option<Reservation>,
    amount: MicroUsd,
    estimated_input_tokens: u64,
    estimated_output_tokens: u64,
    redactions: u32,
    sent: bool,
    meta: Option<RequestMeta>,
}

/// Fehlschlag einer Runde mit dem Endstatus nach AI-020.
#[derive(Debug, Clone)]
struct RoundFailure {
    status: AiStatus,
    sent: Option<Sent>,
    /// Stoppen vor dem Senden bzw. in einer Wartezeit (Eintrag bleibt `Pending`).
    stopped: bool,
}

impl FailureStatus for RoundFailure {
    fn failure_status(&self) -> AiStatus {
        self.status.clone()
    }
}

/// Ergebnis einer Runde.
enum Round {
    Candidates(Answer),
    Status(AiStatus),
    Stopped,
}

/// Inhalt einer gültigen Antwort.
struct Answer {
    candidates: Vec<String>,
    /// Nur Alt-Texte (AI-073).
    decorative: Option<bool>,
}

fn answer_of(value: &Value) -> Answer {
    let candidates = value["candidates"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Answer {
        candidates,
        decorative: value["decorative"].as_bool(),
    }
}

/// AI-073: `decorative = false` ohne Kandidaten ist ein Schemaverstoß (AI-021), den das Antwortschema nicht ausdrücken
/// kann.
fn raw_answer(element: Element, value: Value) -> RawAnswer {
    let answer = answer_of(&value);
    if element == Element::Alt
        && answer.decorative == Some(false)
        && answer.candidates.iter().all(|c| c.trim().is_empty())
    {
        return RawAnswer::Unparsable {
            detail: "candidates must not be empty when decorative is false".into(),
        };
    }
    RawAnswer::Json(value)
}

/// Ausgang des Ladens vor dem ersten Request eines Bildes.
enum ImageStep {
    Ready(ReadyLease),
    /// Kein Request; Status und Detailgrund.
    Status(AiStatus, Option<String>),
    /// Gestoppt: Der Eintrag bleibt `Pending`.
    Stopped,
}

impl Engine<'_> {
    fn task(&self, element: Element) -> &'static str {
        element.task().as_str()
    }

    fn halted(&self, halt: &Mutex<Option<AiStatus>>) -> Option<AiStatus> {
        halt.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Führt den Lauf eines Elements aus und schließt mit dem Nachlauf ab (AI-071, Nachträge K4-32 und K4-33).
    ///
    /// URLs, deren Element übernommen ist (`Accepted`/`Edited`), bleiben außen vor: kein Request, kein Eintrag des Laufs,
    /// alles unverändert. Endet der Lauf regulär (Warteschlange leer, auch nach erreichtem Budget bzw. Kontingentsperre),
    /// folgt der Nachlauf über die Einträge des Laufs ([`post_pass_run`]). Nach [`RunControl::stop`] folgt hier **kein**
    /// Nachlauf: Ob das Ende ein Stoppen (Nachlauf über [`finish_run`]) oder eine Pause bzw. ein Abbruch ist (kein
    /// Nachlauf, Einträge bleiben vorläufig), entscheidet der Laufrahmen an seinem Ende-Pfad.
    pub async fn run(&self, job: &ElementJob<'_>) -> Result<RunSummary, RunError> {
        if job.element == Element::Alt {
            return Err(RunError::Options(
                "alt text suggestions need the images of the crawl".into(),
            ));
        }
        self.run_with(job, None).await
    }

    /// Wie [`Self::run`] für Alt-Texte (AI-073); `job.pages` sind die Eingaben der Bilder ([`AltImage::input`]).
    pub async fn run_images(
        &self,
        job: &ElementJob<'_>,
        images: &AltRun<'_>,
    ) -> Result<RunSummary, RunError> {
        self.run_with(job, Some(images)).await
    }

    async fn run_with(
        &self,
        job: &ElementJob<'_>,
        alt: Option<&AltRun<'_>>,
    ) -> Result<RunSummary, RunError> {
        if !self.switch.is_on() {
            return Err(RunError::PreviewOff);
        }
        let options = job
            .options
            .validated()
            .map_err(|e| RunError::Options(e.to_string()))?;
        let existing = self
            .store
            .load_all(job.element)
            .await
            .map_err(RunError::Store)?;
        let skipped = super::estimate::taken_over_ids(&existing);
        let mut pages: Vec<&PageInput> = job
            .pages
            .iter()
            .filter(|p| !skipped.contains(&p.url_id))
            .collect();
        pages.sort_by(|a, b| a.address.as_bytes().cmp(b.address.as_bytes()));
        pages.dedup_by_key(|p| p.url_id);
        let ids: Vec<i64> = pages.iter().map(|p| p.url_id).collect();
        self.store
            .mark_pending(job.element, ids.clone(), self.run_id)
            .await
            .map_err(RunError::Store)?;
        if let Some(alt) = alt {
            store_subjects(self.store, alt.images, &ids)
                .await
                .map_err(RunError::Store)?;
        }
        let stats = Mutex::new(ImageStats::default());
        let queue = Mutex::new(pages.into_iter().collect::<VecDeque<_>>());
        // K4-54 (KEY-N1): Hat der Anbieter den Schlüssel in diesem Lauf schon abgelehnt (z. B. beim vorigen Element),
        // geht für dieses Element kein Request hinaus; die Einträge erhalten den Status der Ablehnung.
        let halt = Mutex::new(self.provider.rejection().map(|r| r.status()));
        let counters = Mutex::new((0usize, 0usize));
        let workers = self.workers.max(1).min(ids.len().max(1));
        let worker = || async {
            loop {
                if self.limiter.saves_exhausted() {
                    break;
                }
                let next = queue.lock().unwrap_or_else(|p| p.into_inner()).pop_front();
                let Some(page) = next else { break };
                let (sent, hits) = self.process(job, options, page, alt, &halt, &stats).await;
                let mut c = counters.lock().unwrap_or_else(|p| p.into_inner());
                c.0 += sent;
                c.1 += hits;
            }
        };
        self.limiter.set_halted(self.control.is_stopped());
        {
            let work = join_all((0..workers).map(|_| worker()).collect());
            tokio::pin!(work);
            tokio::select! {
                () = &mut work => {}
                () = self.control.until_stopped() => {
                    // Wartezeiten enden, laufende Requests werden zu Ende geführt (AI-020).
                    self.limiter.set_halted(true);
                    work.await;
                }
            }
        }
        self.limiter.set_halted(false);
        let failed = self.limiter.saves_exhausted();
        let stopped = self.control.is_stopped() || failed;
        let records = if stopped {
            self.store
                .load_all(job.element)
                .await
                .map_err(RunError::Store)?
        } else {
            finish_run(
                self.store,
                job.element,
                &ids,
                job.index,
                options.rules.duplicates,
            )
            .await
            .map_err(RunError::Store)?
        };
        let mut statuses = BTreeMap::new();
        for r in records.iter().filter(|r| ids.contains(&r.url_id)) {
            *statuses.entry(r.status.clone()).or_insert(0) += 1;
        }
        let (requests, cache_hits) = *counters.lock().unwrap_or_else(|p| p.into_inner());
        let images = *stats.lock().unwrap_or_else(|p| p.into_inner());
        let mut notices: Vec<_> = self
            .provider
            .rejection()
            .map(|r| crate::run::job::RunNotice::ProviderRejected {
                provider: self.plan.model.provider.clone(),
                http_status: r.http_status,
            })
            .into_iter()
            .collect();
        if failed {
            notices.push(crate::run::job::RunNotice::SaveFailed);
        }
        if images != ImageStats::default() {
            notices.push(crate::run::job::RunNotice::ImagesLoaded { stats: images });
        }
        Ok(RunSummary {
            entries: ids.len(),
            requests,
            cache_hits,
            statuses,
            stopped,
            url_ids: ids,
            notices,
            images,
        })
    }

    fn checker<'c>(&'c self, job: &'c ElementJob<'_>, options: SuggestOptions) -> Checker<'c> {
        Checker {
            element: job.element,
            limits: job.limits,
            rules: options.rules,
            meter: self.meter,
            index: job.index,
            style: self.style,
        }
    }

    fn log_context(&self, element: Element, url_id: i64, redactions: u32) -> LogContext {
        LogContext {
            run_id: self.run_id,
            timestamp: self.clock.now().to_db(),
            task: self.task(element).to_string(),
            provider: self.plan.model.provider.clone(),
            model: self.plan.model.id.clone(),
            endpoint: self.plan.model.endpoint.clone(),
            url_id: Some(url_id),
            definition_version: Some(PROMPT_VERSION.to_string()),
            batch_id: None,
            redactions,
        }
    }

    /// Protokollzeile eines gesendeten Requests (AI-014) über `RequestMeta::request_outcome`.
    fn log_row(
        &self,
        element: Element,
        url_id: i64,
        sent: &Sent,
        status: AiStatus,
        validator_error: Option<String>,
    ) -> Option<(RequestRecord, RequestDetails)> {
        if !sent.sent {
            return None;
        }
        let meta = sent.meta.clone().unwrap_or_default();
        let mut outcome = meta.request_outcome(
            status,
            sent.estimated_input_tokens,
            sent.estimated_output_tokens,
            u32::from(element == Element::Alt),
        );
        if let Some(error) = validator_error {
            outcome.error_message = Some(error);
        }
        let tokens = meta
            .usage
            .as_ref()
            .and_then(|u| u.input_tokens)
            .unwrap_or(sent.estimated_input_tokens);
        let rates = self
            .price
            .actual_rates(tokens)
            .or_else(|| self.price.estimate_rates(tokens))?;
        let row = detailed_request_record(
            &self.log_context(element, url_id, sent.redactions),
            &rates,
            sent.amount,
            &outcome,
            &OutcomeDetails {
                reasoning: Some(self.plan.reasoning.effective),
                reported_cost: None,
                estimated_output_tokens: Some(sent.estimated_output_tokens),
            },
        );
        Some((row.record, row.details))
    }

    fn cache_key(
        &self,
        job: &ElementJob<'_>,
        options: SuggestOptions,
        page: &PageInput,
        prepared: &PreparedInput,
        feedback: Option<&str>,
    ) -> CacheKey {
        let mut params = json!({
            "candidates": options.candidates,
            "limits": job.limits,
            "language": page.language,
            "focus": page.focus,
            "search_intent": page.search_intent,
            "style": self.style.prompt_lines(job.element),
            "feedback": feedback,
        });
        if job.element == Element::H1 {
            params["distinct_from_title"] = json!(distinct_from_title(job, page));
        }
        let input = CacheKeyInput {
            task: self.task(job.element).to_string(),
            definition_id: job.element.definition_id().to_string(),
            definition_version: PROMPT_VERSION.to_string(),
            params,
            path: Some(ExecutionPath::StructuredOutput),
            provider: self.plan.model.provider.clone(),
            model: self.plan.model.id.clone(),
            // KEY-N5: Kennung ohne Benutzerinfo (Zugangsdaten nie in `ai_cache`).
            endpoint: crate::adapters::shared::strip_userinfo(&self.base_url),
            result_params: self.provider.cache_params(&self.plan.model.id),
            input_hash: input_hash(&prepared.inputs()),
        };
        CacheKey::with_reasoning(input, self.plan.reasoning.effective)
    }

    fn cache_row(&self, key: &CacheKey, status: &str, result: &Value) -> CacheRow {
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
            created_at: self.clock.now().to_db(),
        }
    }

    async fn commit(
        &self,
        requests: Vec<(RequestRecord, RequestDetails)>,
        cache: Vec<CacheRow>,
        record: &ElementRecord,
        sent: &[Sent],
    ) {
        let costs: Vec<MicroUsd> = requests.iter().map(|(r, _)| r.cost).collect();
        let result = self
            .store
            .commit(SuggestionCommit {
                requests,
                cache,
                record: record.clone(),
            })
            .await;
        if sent.iter().any(|s| s.sent) {
            self.limiter.note_save(result.is_ok());
        }
        // Gesendete Requests zählen mit ihren Ist-Kosten, auch wenn die Antwort nicht gespeichert ist (AI-013, Klarstellung
        // 23.12.2026); nicht gesendete werden freigegeben.
        let mut cost = costs.into_iter();
        for s in sent {
            let Some(reservation) = &s.reservation else {
                continue;
            };
            if s.sent {
                let actual = cost.next().unwrap_or(MicroUsd(0));
                let _ = self.ledger.settle(reservation.id, actual);
            } else {
                let _ = self.ledger.release(reservation.id);
            }
        }
    }

    /// Request eines Eintrags mit Schätzung und Reservierungsbetrag (`None` = Preis unbekannt).
    fn planned(
        &self,
        element: Element,
        schema: Value,
        prepared: &PreparedInput,
        text: &str,
        image_tokens: Option<u64>,
    ) -> Planned {
        let answer = self
            .plan
            .answer_tokens
            .unwrap_or(AnswerTokens::Fixed(512))
            .tokens(None);
        let mut request = Request {
            model: self.plan.model.clone(),
            required: Capabilities {
                text: true,
                structured_output: true,
                vision: element == Element::Alt,
                ..Capabilities::default()
            },
            input: Vec::new(),
            instructions: text.to_string(),
            questions: Vec::new(),
            response_schema: Some(schema),
            max_tokens: None,
            temperature: None,
            effort: None,
            reasoning: Default::default(),
        };
        self.plan.apply_to(&mut request, None);
        let chars = crate::cost::tokens::char_count(&prepared.values.text_block())
            + crate::cost::tokens::char_count(text);
        let images = u64::from(image_tokens.is_some());
        let estimated_input_tokens = crate::cost::tokens::estimate_input_tokens(
            chars,
            images,
            image_tokens.unwrap_or(0),
            self.schema_overhead_tokens,
        );
        let estimated_output_tokens = raw_output_tokens(answer, self.plan.reasoning.effective);
        let max_tokens = request
            .max_tokens
            .unwrap_or(estimated_output_tokens.saturating_mul(2));
        let amount = reservation_for(
            self.price,
            estimated_input_tokens,
            max_tokens,
            images,
            false,
        );
        Planned {
            request,
            amount,
            estimated_input_tokens,
            estimated_output_tokens,
        }
    }

    /// Reserviert `amount`; ein ausgeschöpftes Budget hält den Rest des Laufs an (AI-013).
    fn reserve(
        &self,
        task: &'static str,
        amount: MicroUsd,
        halt: &Mutex<Option<AiStatus>>,
    ) -> Result<Reservation, AiStatus> {
        self.ledger
            .reserve(BudgetScope::task("ai", task), amount)
            .map_err(|error| {
                let status =
                    crate::cost::reserve::status_for(&error).unwrap_or(AiStatus::BudgetExceeded);
                if crate::cost::reserve::stops_all_ai_entries(&error)
                    || crate::cost::reserve::exhausted_task(&error) == Some(task)
                {
                    *halt.lock().unwrap_or_else(|p| p.into_inner()) = Some(status.clone());
                }
                status
            })
    }

    /// Schritte vor dem Bildabruf und der Abruf selbst (AI-026, „Reihenfolge“): bekannte Ausschlüsse, Einwilligung,
    /// Sperren des Anbieters, Budget. Scheitert einer, wird nichts geladen.
    async fn load_image(
        &self,
        alt: &AltRun<'_>,
        entry: &AltImage,
        prepared: &PreparedInput,
        instructions: &str,
        halt: &Mutex<Option<AiStatus>>,
        stats: &Mutex<ImageStats>,
    ) -> ImageStep {
        let task = self.task(Element::Alt);
        let provider = &self.plan.model.provider;
        if self.control.is_stopped() {
            return ImageStep::Stopped;
        }
        if let Some(status) = entry.excluded().or_else(|| self.halted(halt)) {
            return ImageStep::Status(status, None);
        }
        // Eigene Endpunkte und Ollamas Cloud: Die Einwilligung gilt je Ursprung (AI-018).
        let key = prepared.consent_key(provider, task).with_origin(
            crate::policy::guard::recipient_origin(self.provider, &self.plan.model),
        );
        if !self.consent.check(&key).is_granted() {
            return ImageStep::Status(AiStatus::PendingConsent, None);
        }
        // Untergrenze der Reservierung (ohne Bild-Tokens): Passt sie nicht, kann der Request nie hinausgehen.
        let least = self.planned(Element::Alt, Value::Null, prepared, instructions, None);
        let Some(least) = least.amount else {
            return ImageStep::Status(AiStatus::SkippedPriceUnknown, None);
        };
        if least.0 > 0 {
            match self.reserve(task, least, halt) {
                Ok(probe) => {
                    let _ = self.ledger.release(probe.id);
                }
                Err(status) => return ImageStep::Status(status, None),
            }
        }
        // Fremde Hosts, auch als Ziel einer Weiterleitung, nur mit Option und Einwilligung (AI-018, AI-026).
        let mut foreign_key = key;
        foreign_key.fields.insert(InputField::ExternalImage);
        let foreign = alt.include_external && self.consent.check(&foreign_key).is_granted();
        let loaded = tokio::select! {
            r = alt.shared.ready(&entry.image.url, foreign, provider, alt.max_base64) => r,
            // Stoppen beendet Bildabrufe und ihre Wartezeiten sofort.
            () = self.control.until_stopped() => return ImageStep::Stopped,
        };
        let mut stats = stats.lock().unwrap_or_else(|p| p.into_inner());
        let mut count = |bytes: u64| {
            stats.loaded += 1;
            stats.bytes = stats.bytes.saturating_add(bytes);
        };
        match loaded {
            Ok(lease) => {
                count(lease.loaded_bytes);
                ImageStep::Ready(lease)
            }
            Err(refusal) => {
                let (status, detail) = refusal.status();
                if let ImageRefusal::NotUsable(_, bytes) = refusal {
                    count(bytes);
                }
                ImageStep::Status(status, detail)
            }
        }
    }

    /// Eine Runde: ein Request mit höchstens `schema_repairs` Reparaturversuchen (AI-021).
    #[allow(clippy::too_many_arguments)]
    async fn send_round(
        &self,
        job: &ElementJob<'_>,
        options: SuggestOptions,
        prepared: &PreparedInput,
        instructions: &str,
        image_tokens: Option<u64>,
        halt: &Mutex<Option<AiStatus>>,
    ) -> (StructuredOutcome<RoundFailure>, Vec<(Sent, Option<String>)>) {
        let schema = ResponseSchema::new(prompt::schema_of(job.element))
            .expect("suggestion schema is valid");
        let repairs = RepairAttempts::new(options.schema_repairs).unwrap_or_default();
        let task = self.task(job.element);
        let redact = |text: String| self.provider.redact(&text);
        let run = run_with_repair_redacted(&schema, repairs, redact, |repair| {
            let mut text = instructions.to_string();
            if let Some(repair) = &repair {
                text.push_str("\n\n");
                text.push_str(&repair.instruction());
            }
            let schema_value = schema.schema().clone();
            async move {
                if self.control.is_stopped() {
                    return Err(RoundFailure {
                        status: AiStatus::Pending,
                        sent: None,
                        stopped: true,
                    });
                }
                if let Some(status) = self.halted(halt) {
                    return Err(RoundFailure {
                        status,
                        sent: None,
                        stopped: false,
                    });
                }
                let Planned {
                    request,
                    amount,
                    estimated_input_tokens,
                    estimated_output_tokens,
                } = self.planned(job.element, schema_value, prepared, &text, image_tokens);
                let Some(amount) = amount else {
                    return Err(RoundFailure {
                        status: AiStatus::SkippedNoCapableModel,
                        sent: None,
                        stopped: false,
                    });
                };
                let reservation = match self.reserve(task, amount, halt) {
                    Ok(r) => r,
                    Err(status) => {
                        return Err(RoundFailure {
                            status,
                            sent: None,
                            stopped: false,
                        });
                    }
                };
                let metered = Metered::new(self.provider, self.limiter, estimated_input_tokens);
                let guarded =
                    guard::execute(self.switch, self.consent, task, prepared, &metered, request)
                        .await;
                let captured = metered.take();
                // K4-54 (KEY-N1): Nach einer Kontoablehnung (HTTP 401) geht an diesen Anbieter im Lauf kein weiterer
                // Request; alle noch nicht gesendeten Einträge erhalten den Status der auslösenden Antwort.
                if let Some(rejection) = self.provider.rejection() {
                    halt.lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get_or_insert(rejection.status());
                }
                // Protokollstelle (AI-014, AI-020; M4-N01 B11/B12): Angaben aus `guard::execute` übernehmen – die
                // gemeldeten Tokens auch beim Abbruch an der Ausgabegrenze, Request-ID und den gekürzten Refusal-Text.
                let meta = captured
                    .meta
                    .map(|meta| with_details(meta, &guarded.details));
                let sent = Sent {
                    reservation: Some(reservation),
                    amount,
                    estimated_input_tokens,
                    estimated_output_tokens,
                    redactions: guarded.redactions,
                    sent: guarded.sent && meta.as_ref().is_some_and(|m| m.attempts > 0),
                    meta,
                };
                let fail = |status: AiStatus, sent: Sent| RoundFailure {
                    status,
                    sent: Some(sent),
                    stopped: false,
                };
                // Pause bzw. Stopp während der Wartezeit: Der Eintrag bleibt offen, der gelaufene Versuch steht mit
                // seinem Fehler im Protokoll.
                if let Some(e) = captured.final_error.as_ref().filter(|e| e.is_interrupted()) {
                    return Err(RoundFailure {
                        status: e.log_status(),
                        sent: Some(sent),
                        stopped: true,
                    });
                }
                match guarded.outcome {
                    Outcome::Completed(response) => match response.content {
                        Some(value) => Ok((raw_answer(job.element, value), sent)),
                        None => Ok((
                            RawAnswer::Unparsable {
                                detail: "response has no content".into(),
                            },
                            sent,
                        )),
                    },
                    Outcome::Status(AiStatus::Refusal) => Ok((RawAnswer::Refusal, sent)),
                    Outcome::Status(AiStatus::InvalidOutput) if sent.sent => Ok((
                        RawAnswer::Unparsable {
                            detail: "response is not valid JSON".into(),
                        },
                        sent,
                    )),
                    Outcome::Status(status) => {
                        let status = captured.final_error.map_or(status, |e| e.status);
                        Err(fail(status, sent))
                    }
                    Outcome::ProviderFailure(error) => {
                        let status = captured.final_error.map_or_else(
                            || error.status().unwrap_or(AiStatus::ConnectionFailed),
                            |e| e.status,
                        );
                        Err(fail(status, sent))
                    }
                    Outcome::Disabled => Err(RoundFailure {
                        status: AiStatus::Pending,
                        sent: Some(sent),
                        stopped: true,
                    }),
                }
            }
        })
        .await;
        let mut sent: Vec<(Sent, Option<String>)> = run
            .requests
            .into_iter()
            .map(|r| (r.meta, r.validator_error))
            .collect();
        let outcome = match run.outcome {
            StructuredOutcome::Failed(mut failure) => {
                if let Some(s) = failure.sent.take() {
                    sent.push((s, None));
                }
                StructuredOutcome::Failed(failure)
            }
            other => other,
        };
        (outcome, sent)
    }

    /// Bearbeitet eine URL bis zum Endstatus (bzw. bis zum Stoppen); liefert (gesendete Requests, Cache-Treffer).
    async fn process(
        &self,
        job: &ElementJob<'_>,
        options: SuggestOptions,
        page: &PageInput,
        alt: Option<&AltRun<'_>>,
        halt: &Mutex<Option<AiStatus>>,
        stats: &Mutex<ImageStats>,
    ) -> (usize, usize) {
        let element = job.element;
        let checker = self.checker(job, options);
        let mut record = ElementRecord::pending(page.url_id, element.id());
        record.run_id = Some(self.run_id);
        record.focus = page.focus.clone();
        let page = &page.checked();
        record.model = Some(self.plan.model.id.clone());
        record.provisional = true;
        let image = alt.and_then(|a| a.images.get(&page.url_id));
        let mut prepared = match image {
            Some(i) => {
                record.subject = Some(i.subject.clone());
                PreparedInput::new(&i.field_values(), &i.fields(), self.redactor)
            }
            None => PreparedInput::new(&page.field_values(), &element.fields(), self.redactor),
        };
        let base = prompt::instructions(
            element,
            &job.limits,
            &PromptContext {
                candidates: options.candidates,
                language: page.language.as_deref(),
                focus: page.focus.as_deref(),
                search_intent: page.search_intent.as_deref(),
                style_lines: self.style.prompt_lines(element),
                distinct_from_title: distinct_from_title(job, page),
            },
        );
        // Belegt den Platz des Bildes bis zum letzten Request dieses Eintrags.
        let mut _lease = None;
        let mut sent_image_tokens = None;
        if let Some(alt) = alt {
            let step = match image {
                Some(i) => self.load_image(alt, i, &prepared, &base, halt, stats).await,
                None => ImageStep::Status(AiStatus::SkippedScope, None),
            };
            match step {
                ImageStep::Ready(lease) => {
                    sent_image_tokens = Some(image_tokens(
                        alt.image_tokens.as_ref(),
                        Some(lease.image.dimensions),
                    ));
                    prepared.values.insert(
                        InputField::Image,
                        FieldValue::Image {
                            media_type: lease.image.media_type.to_string(),
                            base64: crate::adapters::openai_responses::image::encode_base64(
                                &lease.image.bytes,
                            ),
                        },
                    );
                    _lease = Some(lease);
                }
                ImageStep::Status(status, detail) => {
                    record.status = status.to_string();
                    // AI-026, Nachtrag 23.12.2026, Punkt 13: auch die aus dem Crawl bekannten Ausschlüsse.
                    if status == AiStatus::SkippedImageUnavailable {
                        stats.lock().unwrap_or_else(|p| p.into_inner()).unavailable += 1;
                    } else if record.status.starts_with("Skipped (") {
                        stats.lock().unwrap_or_else(|p| p.into_inner()).skipped += 1;
                    }
                    record.status_detail = detail;
                    record.provisional = false;
                    self.commit(Vec::new(), Vec::new(), &record, &[]).await;
                    return (0, 0);
                }
                ImageStep::Stopped => return (0, 0),
            }
        }
        let rounds = 1 + u32::from(options.repair_rounds);
        let mut feedback: Option<String> = None;
        let (mut requests_sent, mut cache_hits) = (0usize, 0usize);
        for round in 1..=rounds {
            if self.control.is_stopped() || self.limiter.saves_exhausted() {
                break;
            }
            let instructions = match &feedback {
                Some(f) => format!("{base}\n\n{f}"),
                None => base.clone(),
            };
            let key = self.cache_key(job, options, page, &prepared, feedback.as_deref());
            let mut rows = Vec::new();
            let mut cache_rows = Vec::new();
            let mut sent_list: Vec<Sent> = Vec::new();
            let cached = if self.cache.use_cache {
                self.store
                    .cached(key.as_str().to_string())
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            let cached =
                cached.filter(|c| !(self.cache.retry_refusals && *c == CachedAnswer::Refusal));
            // Cache-Treffer laufen auch nach erreichtem Budget (AI-013, K4-60).
            if let (None, Some(status)) = (&cached, self.halted(halt)) {
                record.status = status.to_string();
                record.provisional = false;
                self.commit(Vec::new(), Vec::new(), &record, &[]).await;
                break;
            }
            let result = if let Some(hit) = cached {
                cache_hits += 1;
                let mut row = cache_hit_record(
                    &self.log_context(element, page.url_id, prepared.redactions.total()),
                    self.price
                        .estimate_rates(0)
                        .map_or(crate::cost::PriceSource::Table, |r| r.source),
                    0,
                );
                if hit == CachedAnswer::Refusal {
                    row.status = AiStatus::Refusal.to_string();
                }
                rows.push((row, RequestDetails::default()));
                match hit {
                    CachedAnswer::Success(value) => Round::Candidates(answer_of(&value)),
                    CachedAnswer::Refusal => Round::Status(AiStatus::Refusal),
                }
            } else {
                let (outcome, sent) = self
                    .send_round(
                        job,
                        options,
                        &prepared,
                        &instructions,
                        sent_image_tokens,
                        halt,
                    )
                    .await;
                let last = sent.len().saturating_sub(1);
                for (i, (s, validator_error)) in sent.iter().enumerate() {
                    let status = match (&outcome, validator_error) {
                        (_, Some(_)) => AiStatus::InvalidOutput,
                        (StructuredOutcome::Valid(_), None) if i == last => AiStatus::Success,
                        (StructuredOutcome::Refusal, None) if i == last => AiStatus::Refusal,
                        (StructuredOutcome::Failed(f), None) if i == last => f.status.clone(),
                        _ => AiStatus::InvalidOutput,
                    };
                    if let Some(row) =
                        self.log_row(element, page.url_id, s, status, validator_error.clone())
                    {
                        requests_sent += 1;
                        rows.push(row);
                    }
                    sent_list.push(s.clone());
                }
                match outcome {
                    StructuredOutcome::Valid(value) => {
                        if self.cache.use_cache {
                            cache_rows.push(self.cache_row(&key, STATUS_SUCCESS, &value));
                        }
                        Round::Candidates(answer_of(&value))
                    }
                    StructuredOutcome::Refusal => {
                        if self.cache.use_cache {
                            cache_rows.push(self.cache_row(&key, STATUS_REFUSAL, &Value::Null));
                        }
                        Round::Status(AiStatus::Refusal)
                    }
                    StructuredOutcome::InvalidOutput { .. } => {
                        Round::Status(AiStatus::InvalidOutput)
                    }
                    StructuredOutcome::Failed(f) if f.stopped => Round::Stopped,
                    StructuredOutcome::Failed(f) => Round::Status(f.status),
                }
            };
            match result {
                Round::Stopped => {
                    // Gesendete Requests der Runde bleiben verbucht; der Eintrag bleibt offen.
                    self.commit(rows, cache_rows, &record, &sent_list).await;
                    break;
                }
                Round::Status(status) => {
                    if status == AiStatus::QuotaExceeded && sent_image_tokens.is_some() {
                        // Weitere Bilder würden nur für einen gesperrten Anbieter geladen.
                        halt.lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get_or_insert(status.clone());
                    }
                    record.status = status.to_string();
                    record.provisional = false;
                    record.rounds = round;
                    self.commit(rows, cache_rows, &record, &sent_list).await;
                    break;
                }
                Round::Candidates(answer) => {
                    let first = record.candidates.len() as u32 + 1;
                    record.decorative = answer.decorative;
                    let new: Vec<StoredCandidate> =
                        texts_of(answer, usize::from(options.candidates))
                            .iter()
                            .enumerate()
                            .map(|(i, raw)| {
                                let mut c =
                                    checker.check(page.url_id, page.language.as_deref(), raw);
                                if record.decorative == Some(true) && c.value.is_empty() {
                                    c.violations.clear();
                                }
                                StoredCandidate {
                                    index: first + i as u32,
                                    valid: c.valid(),
                                    value: c.value,
                                    length: c.length,
                                    pixel_width: element.has_pixel_rule().then_some(c.pixel_width),
                                    violations: c.violations,
                                    round,
                                }
                            })
                            .collect();
                    let any_valid = new.iter().any(|c| c.valid);
                    record.candidates.extend(new.iter().cloned());
                    record.rounds = round;
                    record.generated_at = Some(self.clock.now().to_db());
                    let finished = any_valid || round == rounds;
                    select(&mut record, finished);
                    if !finished {
                        record.status = os_store::ai::suggestions::STATUS_PENDING.to_string();
                    }
                    self.commit(rows, cache_rows, &record, &sent_list).await;
                    if finished {
                        break;
                    }
                    let refs: Vec<&StoredCandidate> = new.iter().collect();
                    feedback = Some(if refs.is_empty() {
                        format!(
                            "Your previous answer contained no candidates. Write {} new candidates.",
                            options.candidates
                        )
                    } else {
                        prompt::repair_feedback(&refs, options.candidates)
                    });
                }
            }
        }
        (requests_sent, cache_hits)
    }
}

/// Geplanter Request.
struct Planned {
    request: Request,
    amount: Option<MicroUsd>,
    estimated_input_tokens: u64,
    estimated_output_tokens: u64,
}

/// „H1 darf Title gleichen“ ist für diese Seite aus (AI-074).
fn distinct_from_title(job: &ElementJob<'_>, page: &PageInput) -> bool {
    job.element == Element::H1 && !job.index.forbidden_titles(page.url_id).is_empty()
}

/// Texte einer Antwort, höchstens `n` (K4-51). Bei einem dekorativen Bild ist Kandidat 1 der leere Text („leer lassen“,
/// AI-073); Vorschläge des Modells stehen dahinter.
fn texts_of(answer: Answer, n: usize) -> Vec<String> {
    let decorative = answer.decorative == Some(true);
    let texts = answer
        .candidates
        .into_iter()
        .filter(|t| !decorative || !t.trim().is_empty());
    if decorative {
        std::iter::once(String::new())
            .chain(texts)
            .take(n)
            .collect()
    } else {
        texts.take(n).collect()
    }
}

/// Schreibt die Angaben der maßgeblichen Einbindung (`Alt Text`, `Pages`) an die Einträge der Bilder (AI-073).
pub async fn store_subjects(
    store: &dyn SuggestStore,
    images: &BTreeMap<i64, AltImage>,
    url_ids: &[i64],
) -> Result<(), String> {
    let ids: std::collections::BTreeSet<i64> = url_ids.iter().copied().collect();
    let mut records = store.load_all(Element::Alt).await?;
    records.retain(|r| ids.contains(&r.url_id));
    for r in &mut records {
        r.subject = images.get(&r.url_id).map(|i| i.subject.clone());
    }
    store.save_all(records).await
}

/// Nachlauf ohne Request (AI-071 Stufe 2) am Ende eines Laufs über dessen Einträge `url_ids` (AI-071, Nachträge
/// K4-32 und K4-33; [`post_pass_run`]): regulär am Ende von [`Engine::run`], nach dem Stoppen durch den Laufrahmen
/// (laufende Requests sind übernommen). Schreibt nur die Einträge des Laufs; Rückgabe: alle Einträge des Elements.
pub async fn finish_run(
    store: &dyn SuggestStore,
    element: Element,
    url_ids: &[i64],
    index: &SiteIndex,
    duplicates: bool,
) -> Result<Vec<ElementRecord>, String> {
    let run: std::collections::BTreeSet<i64> = url_ids.iter().copied().collect();
    let duplicates = duplicates && element.has_duplicate_rule();
    let records = post_pass_run(store.load_all(element).await?, &run, index, duplicates);
    let changed: Vec<ElementRecord> = records
        .iter()
        .filter(|r| run.contains(&r.url_id) && !super::dedupe::taken_over(r))
        .cloned()
        .collect();
    store.save_all(changed).await?;
    Ok(records)
}

/// Nachlauf ohne Request (AI-071 Stufe 2) für alle Einträge eines Elements, z. B. nach einer Neuprüfung (AI-075,
/// Nachtrag 28.11.2026; übernommene Werte reserviert, ihre Einträge unverändert).
pub async fn finish(
    store: &dyn SuggestStore,
    element: Element,
    index: &SiteIndex,
    duplicates: bool,
) -> Result<Vec<ElementRecord>, String> {
    let duplicates = duplicates && element.has_duplicate_rule();
    let records = post_pass(store.load_all(element).await?, index, duplicates);
    store.save_all(records.clone()).await?;
    Ok(records)
}

/// Einträge ohne Request mit einem Status abschließen (z. B. `Error: Missing API key` oder `Skipped (no capable
/// model)` aus der Modellwahl, AI-011; ohne Schlüssel 0 Requests).
pub async fn finish_without_request(
    store: &dyn SuggestStore,
    element: Element,
    pages: &[PageInput],
    status: &AiStatus,
    run_id: i64,
) -> Result<(), String> {
    let ids: Vec<i64> = pages.iter().map(|p| p.url_id).collect();
    store.mark_pending(element, ids, run_id).await?;
    for page in pages {
        let mut record = ElementRecord::pending(page.url_id, element.id());
        record.status = status.to_string();
        record.focus = page.focus.clone();
        record.run_id = Some(run_id);
        store
            .commit(SuggestionCommit {
                requests: Vec::new(),
                cache: Vec::new(),
                record,
            })
            .await?;
    }
    Ok(())
}
