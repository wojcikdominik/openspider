//! Ausführung der Decision-Fragen eines KI-Laufs (AI-033, AI-034) mit Lebenszyklus der KI-Warteschlange (AI-020,
//! Nachtrag 26.11.2026, K4-13).
//!
//! Ablauf je Lauf ([`DecisionRun::run`]):
//! 1. Besitz für die Dauer des Laufs übernehmen ([`OwnerLease`], Anbindung an `os_ai::run_owner` aus M4-K11);
//! 2. jede verwendete Fragenversion unveränderlich in `ai_questions` ablegen (AI-031);
//! 3. je Eintrag (URL bzw. Bild × Frage): Geltungsbereich (`Skipped (scope)`), Routing (AI-035), Eingabe (AI-032) –
//!    zu sendende Einträge werden `Pending` (offen);
//! 4. Bündelung: gleiche gesendete Eingabe und gleicher Weg → ein Request, höchstens `max_questions` (Decisions,
//!    1–10) bzw. 10 Fragen (Ersatzweg mit Bündelung, sonst 1);
//! 5. optional Kostenvoranschlag mit Bestätigung (AI-012, nur bei neuem Lauf; beim Fortsetzen gilt die Bestätigung);
//! 6. Senden: Cache (AI-015), Budget-Reservierung unmittelbar vor dem Senden (AI-013), `policy::guard::execute` als
//!    einziger Weg zum Adapter (Vorschau-Schalter → Einwilligung → Routing → Schwärzung), Wiederholungen, Timeout und
//!    Schutzschalter über `Limiter::run_classified` (Refusal und Ausgabegrenze neutral, AI-017);
//! 7. Verarbeitung jeder Antwort atomar: Ergebnisse, Cache, Protokollzeile(n) in einer Transaktion, danach Abrechnung
//!    der Reservierung ([`os_store::ai::answers::commit_response`]).
//!
//! Lebenszyklus über [`RunControl`]: **Pause** und **Stopp** senden ab sofort keinen Request mehr, laufende werden
//! abgewartet und übernommen, offene Einträge bleiben `Pending` ohne Reservierung. **Abbruch** (geordnetes Beenden,
//! Schließen der Crawl-Datei) bricht laufende Requests ab, ohne sie zu übernehmen: Einträge `Pending`, keine
//! Protokollzeile, Reservierung freigegeben. Ein Absturz wirkt wie ein Abbruch: die Reservierung lebt nur im Speicher,
//! der Ledger wird beim Öffnen aus `ai_requests` aufgebaut. Fortsetzen = neuer Aufruf mit [`Selection::Open`]: sendet
//! genau die offenen Einträge, keine fertigen.
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::Poll;

use os_model::ai::hook::{ImageLoadError, ImageLoader, IMAGE_MAX_BYTES};
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, ReservationId, AREA_AI};
use os_model::Timestamp;
use os_store::ai::answers::{self, AnswerRow, ResponseCommit};
use os_store::ai::cache::{CacheRow, Connection};
use os_store::ai::requests::{RequestDetails, RequestRecord};
use os_store::StoreError;
use serde_json::{json, Value};
use tokio::sync::watch;

use super::fallback::{self, FallbackResult};
use super::format::{self, ParamValues, QuestionDef};
use super::input::images::{prepare_for_provider, ReadyImage};
use super::input::{self, ImageResizer, SubjectData};
use super::library;
use super::params::{self, Declared};
use super::routing::{self, Route, RoutingContext, RoutingSetting};
use crate::adapters::anthropic::shared::ReportedCost;
use crate::adapters::anthropic::{AdapterReply, AnthropicAdapter, OutputLimitReached};
use crate::adapters::custom::CustomAdapter;
use crate::adapters::gemini::GeminiAdapter;
use crate::adapters::ollama::{cloud, OllamaAdapter};
use crate::adapters::openai_decisions::{
    decisions_billing_rates, DecisionAnswer, DecisionInput, DecisionsReply, InputPart,
    MaxQuestionsPerRequest, OpenAiDecisions, Question, QuestionResult,
};
use crate::adapters::openai_responses::image::from_base64;
use crate::adapters::openai_responses::{OpenAiResponses, RequestMeta};
use crate::adapters::openrouter::{OpenRouterAdapter, OpenRouterModel};
use crate::cache::{
    input_hash, CacheKey, CacheKeyInput, CacheOptions, ExecutionPath, Lookup, ResultCache,
};
use crate::catalog::pricing::{DEFAULT_IMAGE_TOKENS, UNKNOWN_IMAGE_DIMENSIONS};
use crate::catalog::{AnswerTokens, Endpoint, ImageTokens, ProviderLimitsFile, TaskType};
use crate::cost::{
    self, cache_hit_record, confirmation_required, detailed_request_record,
    estimate_requests_sized, Calibration, EstimatePath, EstimateTotals, LogContext, OutcomeDetails,
    PlannedEntry, PlannedRequest, PriceBasis, PriceSource, Rates, RequestEstimateInput,
    RequestTaskEstimate,
};
use crate::limits::{BreakerEffect, FinalError, Limiter, RequestSpec};
use crate::policy::{self, ConsentGate, FieldValue, InputField, PreparedInput, Redactor};
use crate::preview::PreviewSwitch;
use crate::provider::{
    AiProvider, Capabilities, Input, Model, Outcome, ProviderError, ProviderFuture, Request,
    Response,
};
use crate::schema::{
    run_with_repair_redacted, RepairAttempts, RepairRequest, ResponseSchema, StructuredOutcome,
};

/// Höchstzahl gleichzeitig gehaltener Bilder eines Laufs (AI-026).
pub const MAX_LIVE_IMAGES: usize = 4;

/// Höchstzahl Fragen je gebündeltem Request im Ersatzweg (wie die Decisions API bis zur GA; Auslegung, Bericht d01).
pub const MAX_FALLBACK_BUNDLE: usize = 10;

// ---------------------------------------------------------------------------------------------------------------
// Eingaben eines Laufs

/// Eine aktive Frage mit ihrer Einstellung „Ausführung“ (AI-035). Reihenfolge = Reihenfolge der aktiven Fragen.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveQuestion {
    pub def: QuestionDef,
    pub routing: RoutingSetting,
}

/// Ein Element der Grundmenge G: interne Seiten-URL bzw. internes Bild mit den Angaben für den Geltungsbereich und den
/// Eingabefeldern.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunItem {
    pub url_id: i64,
    /// Bild statt Seite (Bildfragen gelten nur für Bilder, Seitenfragen nur für Seiten).
    pub is_image: bool,
    /// Inhaltsklasse (`html`, `image`, …); leer bei Antworten ohne verwertbaren Inhalt.
    pub content_class: String,
    pub status_code: Option<u16>,
    pub indexable: bool,
    /// Segmente der URL (CRAWL-134).
    pub segments: Vec<String>,
    pub data: SubjectData,
    /// Parameterwerte je Vorlagen-`id` (parametrisierte Systemfragen, AI-030).
    pub params: BTreeMap<String, ParamValues>,
}

/// Adapter der verbundenen Anbieter (Instanzen gelten für einen Lauf: Kontingentsperren je Instanz).
#[derive(Clone, Copy, Default)]
pub struct Adapters<'a> {
    pub decisions: Option<&'a OpenAiDecisions>,
    pub responses: Option<&'a OpenAiResponses>,
    pub anthropic: Option<&'a AnthropicAdapter>,
    pub openrouter: Option<&'a OpenRouterAdapter>,
    pub ollama: Option<&'a OllamaAdapter>,
    pub gemini: Option<&'a GeminiAdapter>,
    /// Eigene Endpunkte (INTEG-161).
    pub custom: &'a [CustomAdapter],
}

impl<'a> Adapters<'a> {
    /// Adapter eines eigenen Endpunkts zur Anbieterkennung `custom:<kennung>`.
    pub fn custom(&self, provider: &str) -> Option<&'a CustomAdapter> {
        self.custom.iter().find(|a| a.id() == provider)
    }

    /// Meldung zu einer Antwort ohne die Geheimnisse des Anbieters (INTEG-161 (16)).
    pub(crate) fn redact(&self, provider: &str, text: String) -> String {
        let adapter: Option<&dyn AiProvider> = match provider {
            "openai" => self.responses.map(|a| a as &dyn AiProvider),
            "anthropic" => self.anthropic.map(|a| a as &dyn AiProvider),
            "openrouter" => self.openrouter.map(|a| a as &dyn AiProvider),
            "gemini" => self.gemini.map(|a| a as &dyn AiProvider),
            _ => self.custom(provider).map(|a| a as &dyn AiProvider),
        };
        match adapter {
            Some(a) => a.redact(&text),
            None => text,
        }
    }
}

/// Preisgrundlage je (Anbieter, Modell, Endpunkt); OpenRouter zusätzlich über die Modellliste des Adapters.
pub trait PriceLookup {
    /// Aufgelöste Sätze (Preistabelle, Nutzerüberschreibung); `None` = Preis unbekannt.
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<Rates>;
    /// Belegter Bild-Token-Schätzwert des Modells (AI-010); `None` = nicht belegt.
    fn image_tokens(&self, _provider: &str, _model: &str, _endpoint: &str) -> Option<ImageTokens> {
        None
    }
}

/// Was der Crawl über ein Bild weiß (AI-012, AI-026): Ausschlüsse und Maße, ohne das Bild zu laden.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KnownImage {
    pub internal: bool,
    pub svg: bool,
    pub size_bytes: Option<u64>,
    pub dimensions: Option<(u32, u32)>,
}

/// Bilder eines Laufs (AI-026): Bildfragen laden ihr Bild erst unmittelbar vor dem Request.
#[derive(Clone, Default)]
pub struct ImageRun {
    /// Lader nach den Regeln des Crawls; `None` nur im Voranschlag (der lädt nichts).
    pub loader: Option<Arc<dyn ImageLoader>>,
    /// „Externe Bilder einbeziehen“.
    pub include_external: bool,
    /// Je `url_id` des Bildes.
    pub known: Arc<HashMap<i64, KnownImage>>,
}

impl<F> PriceLookup for F
where
    F: Fn(&str, &str, &str) -> Option<Rates>,
{
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
        self(provider, model, endpoint)
    }
}

/// Welche Einträge ein Lauf sendet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Selection {
    /// Offene Einträge (`Pending`, `Pending (confirmation)`, `Pending (consent)`) und Einträge ohne Zeile: neuer Lauf,
    /// „Fortsetzen“, „KI-Analyse starten“ nach dem Stoppen.
    #[default]
    Open,
    /// [`Self::Open`] und `Budget exceeded`: ein neuer Lauf der Kommandozeile bzw. einer geplanten Aufgabe holt auch nach,
    /// was am Budget des vorigen scheiterte (AI-013, AI-022).
    OpenAndBudget,
    /// „Fehlgeschlagene erneut anfragen“: nur `Error: …`, `Quota exceeded`, `Budget exceeded` (AI-020).
    Failed,
    /// „Neu analysieren“: alle Einträge im Geltungsbereich (erfolgreiche Ergebnisse kommen aus dem Cache).
    All,
    /// „Budget erhöhen und fortsetzen“: nur `Budget exceeded` (08 AI-013; M4-D02b, N01 Teil 2 Befund 3).
    BudgetExceeded,
    /// „Refusals erneut versuchen“ bzw. „… mit anderem Modell“: nur `Refusal` (08 AI-015, AI-038; M4-D02b). Der Lauf
    /// umgeht dafür den Cache nur für Refusals ([`CacheOptions::retry_refusals`], gesetzt im Laufrahmen).
    Refusals,
}

/// Schlüssel eines Eintrags: URL-Kennung, Frage, Version, Parameter-Hash.
pub type EntryKey = (i64, String, String, String);

thread_local! {
    static STATUS_OVERLAY: std::cell::RefCell<Option<HashMap<EntryKey, String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Führt `f` (einen Voranschlag) mit Statuszeilen aus, die der Laufrahmen vor dem Senden schreiben würde (z. B.
/// `Skipped (input unavailable)`, wieder offene `Skipped (segment)`), ohne sie zu schreiben (M4-D02b-N1, B1/B5: Voranschlag
/// = Lauf, ohne die Crawl-Datei zu verändern). Gilt nur für den aufrufenden Thread.
pub fn with_status_overlay<R>(overlay: HashMap<EntryKey, String>, f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            STATUS_OVERLAY.with(|o| *o.borrow_mut() = None);
        }
    }
    STATUS_OVERLAY.with(|o| *o.borrow_mut() = Some(overlay));
    let _reset = Reset;
    f()
}

impl Selection {
    /// Wählt die Auswahl einen Eintrag mit dem gespeicherten Status `existing` (`None` = noch keine Zeile)?
    pub fn selects(self, existing: Option<&str>) -> bool {
        match (existing, self) {
            (None, Self::Open | Self::OpenAndBudget | Self::All) => true,
            (None, Self::Failed | Self::BudgetExceeded | Self::Refusals) => false,
            // K4-100 (08 AI-010, 01.12.2026): `Skipped (price unknown)` ist kein Endstatus; ein neuer Lauf nimmt den
            // Eintrag wieder auf – ohne Preis setzt die Route denselben Status wieder.
            (Some(status), Self::Open) => {
                // AI-020, Nachtrag 22.12.2026: ebenso `Skipped (image unavailable)`.
                is_open_status(status)
                    || matches!(
                        status,
                        "Skipped (price unknown)" | "Skipped (image unavailable)"
                    )
            }
            (Some(status), Self::OpenAndBudget) => {
                Self::Open.selects(Some(status)) || Self::BudgetExceeded.selects(Some(status))
            }
            (Some(status), Self::Failed) => is_failed_status(status),
            (Some(status), Self::BudgetExceeded) => status == "Budget exceeded",
            (Some(status), Self::Refusals) => status == "Refusal",
            (Some(status), Self::All) => status != "Pending (batch)",
        }
    }

    /// Die Auswahl sendet keine offenen Einträge: keine Neubewertung von `Skipped (segment)` vor dem Lauf
    /// (08 AI-020, Nachtrag 28.11.2026 (c) 5; wie „Fehlgeschlagene erneut anfragen“).
    pub fn sends_open(self) -> bool {
        matches!(self, Self::Open | Self::OpenAndBudget | Self::All)
    }
}

/// Kostenbestätigung (AI-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    /// Bestätigt bzw. Fortsetzen eines bestätigten Laufs: kein Voranschlag (AI-020, Nachtrag 26.11.2026).
    Granted,
    /// Neuer Lauf: Voranschlag; erreicht er die Schwelle (≥, Nachtrag 26.11.2026) oder liegt er über 50 % des
    /// Restbudgets, werden die Einträge `Pending (confirmation)` und nichts wird gesendet.
    AskAbove(MicroUsd),
    /// Teil-Lauf während des Crawls: wie [`Confirmation::AskAbove`], aber für die Summe des Crawls
    /// ([`cost::confirmation_required_in_crawl`]). `earlier` = erwartete Kosten der früheren Teile.
    AskAboveInCrawl {
        threshold: MicroUsd,
        earlier: MicroUsd,
    },
}

impl Confirmation {
    /// Verlangen die erwarteten Kosten eine Bestätigung? `None`: ohne Voranschlag.
    pub(crate) fn required(self, ledger: &dyn BudgetLedger) -> Option<impl Fn(MicroUsd) -> bool> {
        let snapshot = ledger.snapshot().ok();
        let remaining = snapshot.as_ref().and_then(|s| s.remaining);
        (self != Self::Granted).then_some(move |expected| match self {
            Self::Granted => false,
            Self::AskAbove(threshold) => confirmation_required(expected, threshold, remaining),
            Self::AskAboveInCrawl { threshold, earlier } => cost::confirmation_required_in_crawl(
                expected,
                earlier,
                threshold,
                snapshot.as_ref(),
            ),
        })
    }
}

/// Einstellungen eines Laufs.
#[derive(Clone)]
pub struct RunOptions {
    /// Höchstzahl Fragen je Decisions-Request (1–10, Standard 10).
    pub max_questions: MaxQuestionsPerRequest,
    /// „Fragen im Fallback bündeln“ (Standard an).
    pub bundle_fallback: bool,
    /// Obergrenze gleichzeitig laufender Requests dieses Laufs über alle Anbieter; darunter gelten die Einstellungen der
    /// Anbieter, die der Lauf verwendet ([`LimitsConfig::concurrent_requests`](crate::limits::LimitsConfig::concurrent_requests)).
    pub concurrency: usize,
    /// Reparaturversuche bei Schemaverstoß (AI-021).
    pub repairs: RepairAttempts,
    pub cache: CacheOptions,
    pub selection: Selection,
    pub confirmation: Confirmation,
    pub resizer: Option<Arc<dyn ImageResizer>>,
    /// Sperren der Adapter (Kontingent, Erreichbarkeit) zu Beginn **nicht** zurücksetzen: Teil-Läufe desselben KI-Laufs
    /// mit denselben Adapter-Instanzen (KI-Warteschlange während des Crawls, M4-D05; AI-020, Nachtrag 26.11.2026
    /// „Kontingentsperre … gilt je KI-Lauf“). Standard `false` (jeder `DecisionRun` ist ein eigener Lauf).
    pub keep_latches: bool,
    /// Bilder dieses Laufs (AI-026); `None` = Bildfragen laufen nur mit Bytes in [`RunItem::data`].
    pub images: Option<ImageRun>,
    /// Lokale Vorprüfung der Sprache (AI-057, Standard an) mit ihrer Mindestkonfidenz: bestätigt der Detektor die
    /// deklarierte Sprache, wird die Frage ohne Request mit `true` beantwortet. `None` = aus.
    pub local_language: Option<f64>,
    /// Kennzeichen einer noch nicht gespeicherten Fassung (Fragentester, AI-042) im Cache-Schlüssel: Ihre Version ist noch
    /// nicht vergeben, die Antworten gelten nur für genau diesen Entwurf.
    pub draft: Option<String>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            max_questions: MaxQuestionsPerRequest::default(),
            bundle_fallback: true,
            concurrency: 1,
            repairs: RepairAttempts::default(),
            cache: CacheOptions::default(),
            selection: Selection::Open,
            confirmation: Confirmation::Granted,
            resizer: None,
            keep_latches: false,
            images: None,
            local_language: Some(crate::tasks::suggest::lang::MIN_CONFIDENCE),
            draft: None,
        }
    }
}

impl std::fmt::Debug for RunOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunOptions")
            .field("max_questions", &self.max_questions)
            .field("bundle_fallback", &self.bundle_fallback)
            .field("concurrency", &self.concurrency)
            .field("selection", &self.selection)
            .field("confirmation", &self.confirmation)
            .field("local_language", &self.local_language)
            .finish_non_exhaustive()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Steuerung und Besitz

/// Steuerzustand eines Laufs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlState {
    Running,
    /// Pause des Crawls (CRAWL-126): kein neuer Request, laufende werden übernommen.
    Paused,
    /// „Gestoppt (endgültig)“ (CRAWL-128): wie Pause, Fortsetzen nicht möglich.
    Stopped,
    /// Geordnetes Beenden bzw. Schließen der Crawl-Datei: laufende Requests werden abgebrochen.
    Aborted,
}

/// Steuerung eines laufenden KI-Laufs (Pause, Stopp, Abbruch); klonbar, aus jedem Task bedienbar.
#[derive(Debug, Clone)]
pub struct RunControl(Arc<watch::Sender<ControlState>>);

impl Default for RunControl {
    fn default() -> Self {
        Self::new()
    }
}

impl RunControl {
    pub fn new() -> Self {
        Self(Arc::new(watch::Sender::new(ControlState::Running)))
    }
    pub fn state(&self) -> ControlState {
        *self.0.borrow()
    }
    pub fn pause(&self) {
        self.set(ControlState::Paused);
    }
    pub fn stop(&self) {
        self.set(ControlState::Stopped);
    }
    pub fn abort(&self) {
        self.set(ControlState::Aborted);
    }
    fn set(&self, state: ControlState) {
        // Ein Abbruch bleibt Abbruch; Stopp überholt Pause.
        self.0.send_modify(|s| {
            if *s != ControlState::Aborted
                && !(*s == ControlState::Stopped && state == ControlState::Paused)
            {
                *s = state;
            }
        });
    }
    pub(crate) fn subscribe(&self) -> watch::Receiver<ControlState> {
        self.0.subscribe()
    }
}

/// Besitz eines KI-Laufs für dessen Dauer (AI-020, Nachtrag 26.11.2026; CRAWL-125/AGENT-020). Die echte Umsetzung
/// (`owner_kind`, `owner_pid`, Heartbeat alle 2 s, Ende mit leerem `owner_pid`; passiv, wenn der eigene Prozess den Crawl
/// führt) liefert `os_ai::run_owner::RunOwner` aus M4-K11; die Anbindung ist eine Zeile ([`OwnerStart`]).
pub trait OwnerLease {
    /// Ende des KI-Laufs (bei jedem Ende, auch Pause, Stopp und Abbruch).
    fn finish(self: Box<Self>) -> Result<(), StoreError>;
}

/// Beginn des Besitzes vor dem ersten Request; ein Fehler (z. B. fremder aktiver Besitzer mit Art und PID) wird
/// unverändert als Ergebnis von [`DecisionRun::run`] zurückgegeben – der Lauf sendet und schreibt nichts. `RunOwner`
/// (M4-K11) öffnet eine eigene Verbindung; die Anbindung ruft `start`/`finish` daher über
/// `tokio::task::block_in_place` bzw. `spawn_blocking` auf.
pub type OwnerStart<'a> = Box<dyn FnOnce() -> Result<Box<dyn OwnerLease>, StoreError> + 'a>;

/// Test-Hook der Schreibwarteschlange: läuft unmittelbar vor dem Commit einer Antwort (AI-020, „Atomarität“).
pub type BeforeCommit<'a> = &'a dyn Fn() -> Result<(), StoreError>;

// ---------------------------------------------------------------------------------------------------------------
// Ergebnis

/// Wie ein Lauf endete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    /// Warteschlange leer.
    Completed,
    Paused,
    Stopped,
    Aborted,
    /// Kostenvoranschlag über der Schwelle: Einträge `Pending (confirmation)`, nichts gesendet.
    NeedsConfirmation,
    /// Die Crawl-Datei nahm wiederholt keine Antwort an ([`Limiter::saves_exhausted`]); offene Einträge bleiben `Pending`.
    SaveFailed,
}

/// Voranschlag eines Laufs (AI-012, Abschnitt „KI“), je (Aufgabe, Modell).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunEstimate {
    pub tasks: Vec<RequestTaskEstimate>,
    pub totals: EstimateTotals,
    /// Bilder, die der Lauf neu laden würde (AI-012, Nachtrag 22.12.2026); `None` ohne Bildfrage.
    pub images: Option<ImageReload>,
}

/// Zeile „Bilder werden neu geladen“ des Voranschlags. Der Voranschlag lädt selbst kein Bild.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImageReload {
    pub images: u64,
    pub hosts: u64,
    /// Summe der Größen laut Crawl.
    pub bytes: u64,
    /// Bild-Tokens mindestens eines Modells nicht belegt (vorsichtiger Wert, K4-112).
    pub rough_tokens: bool,
}

/// Bildabrufe eines Laufs (AI-026, „Ausgabe“).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImageStats {
    pub loaded: u64,
    pub bytes: u64,
    pub unavailable: u64,
    /// Bilder mit einem in diesem Lauf geschriebenen `Skipped (…)` außer `Skipped (image unavailable)`.
    pub skipped: u64,
}

/// Bericht eines Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    pub end: RunEnd,
    /// Geschriebene Protokollzeilen mit gesendetem Request (ohne Cache-Treffer).
    pub requests_logged: u64,
    /// Voranschlag (bei [`Confirmation::AskAbove`]).
    pub estimate: Option<RunEstimate>,
    /// Fehler beim Schreiben einer Antwort (Eintrag bleibt `Pending`).
    pub commit_errors: Vec<String>,
    /// Bildabrufe dieses Laufs (AI-026).
    pub images: ImageStats,
}

// ---------------------------------------------------------------------------------------------------------------
// Lauf

/// Ein KI-Lauf über die aktiven Decision-Fragen.
pub struct DecisionRun<'a> {
    /// Schreibende Verbindung der Crawl-Datei.
    pub conn: &'a Connection,
    /// Zeile in `ai_runs` ([`os_store::ai::answers::begin_run`]).
    pub run_id: i64,
    pub questions: &'a [ActiveQuestion],
    pub items: &'a [RunItem],
    pub routing: RoutingContext<'a>,
    pub adapters: Adapters<'a>,
    pub limiter: &'a Limiter,
    /// Gemeinsamer Ledger, geöffnet über `os_store::ai::budget::open_ledger`.
    pub ledger: &'a dyn BudgetLedger,
    pub consent: &'a ConsentGate,
    pub switch: PreviewSwitch,
    pub redactor: &'a Redactor,
    pub prices: &'a dyn PriceLookup,
    pub control: RunControl,
    pub options: RunOptions,
    /// Zeitstempel der Protokoll- und Cachezeilen.
    pub now: &'a dyn Fn() -> Timestamp,
    /// Besitz für die Dauer des Laufs; `None` = nichts führen (z. B. Lauf während des eigenen Crawls).
    pub owner: Option<OwnerStart<'a>>,
    pub before_commit: Option<BeforeCommit<'a>>,
}

/// Ein Eintrag (Element × Frage) mit eingesetzten Parametern.
#[derive(Debug, Clone)]
struct Entry {
    item: usize,
    /// Instanz (bei Vorlagen mit eingesetzten Parametern), sonst die Frage selbst.
    instance: QuestionDef,
    params_hash: String,
    params_json: String,
}

/// Ein geplanter Request: ein Element, ein Weg, eine gesendete Eingabe, 1…n Fragen.
#[derive(Debug, Clone)]
struct Bundle {
    item: usize,
    question_route: usize,
    entries: Vec<(Entry, CacheKey)>,
    prepared: PreparedInput,
    /// Bild, das erst vor dem Request geladen wird (AI-026).
    image: Option<DeferredImage>,
}

/// Bild eines Bündels.
#[derive(Debug, Clone)]
struct DeferredImage {
    url_id: i64,
    url: String,
    known: KnownImage,
    /// Nach dem Laden. Solange ein Bündel lebt, zählt das Bild zu [`MAX_LIVE_IMAGES`].
    live: Option<Arc<LiveImage>>,
}

/// Geladenes Bild, je Anbieter der Gruppe aufbereitet; verworfen mit dem letzten Request der Gruppe.
#[derive(Debug)]
struct LiveImage {
    ready: HashMap<String, Result<ReadyImage, AiStatus>>,
    /// Platz im gemeinsamen Bildspeicher ([`crate::run::images::SharedImages`]).
    _hold: Hold,
}

/// Belegter Platz eines Bildes; `None` bei einem Lader ohne gemeinsamen Speicher.
struct Hold(Option<Arc<dyn std::any::Any + Send + Sync>>);

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Hold").field(&self.0.is_some()).finish()
    }
}

/// Ergebnis eines Bildabrufs für alle Bündel derselben Bild-URL.
struct LoadedGroup {
    bundles: Vec<Bundle>,
    result: Result<(Arc<LiveImage>, u64), ImageLoadError>,
}

type Loading<'f> = Pin<Box<dyn Future<Output = LoadedGroup> + 'f>>;

/// Ausgeschöpftes Budget: Bildeinträge erhalten den Status, ohne dass ihr Bild geladen wird (AI-026).
struct BudgetStop {
    /// `None` = alle KI-Einträge, sonst nur die Aufgabe.
    task: Option<String>,
    status: AiStatus,
}

/// Zuordnung der Ergebnisse eines Requests.
enum Wire {
    Decisions {
        meta: Box<RequestMeta>,
        reply: Box<Result<DecisionsReply, FinalError>>,
    },
    Structured {
        /// Je gesendetem Request: Protokolldaten, Validator-Fehler, Abbruch an der Ausgabegrenze.
        requests: Vec<SentRequest>,
        outcome: StructuredOutcome<String>,
    },
}

struct SentRequest {
    meta: RequestMeta,
    reported_cost: Option<ReportedCost>,
    validator_error: Option<String>,
    /// Status der Protokollzeile bei einem Fehler.
    final_status: Option<AiStatus>,
    /// Durch Pause bzw. Stopp beendet: Der Eintrag bleibt offen (AI-020).
    interrupted: bool,
}

struct Done {
    bundle: Bundle,
    reservation: Option<(ReservationId, MicroUsd)>,
    guarded: policy::GuardedOutcome,
    wire: Option<Wire>,
    /// Reservierungen der Reparaturversuche in der Reihenfolge der Requests (ohne den ersten).
    repairs: Vec<(ReservationId, MicroUsd)>,
    estimated_input_tokens: u64,
    estimated_output_tokens: Option<u64>,
}

/// Reserviert jeden Reparaturversuch einzeln, bevor er hinausgeht (AI-013: ein Höchstbetrag je Request, AI-021). Verfällt
/// der Request (Abbruch), gibt `Drop` die Beträge frei.
struct RepairBudget<'a> {
    ledger: &'a dyn BudgetLedger,
    task: String,
    basis: Basis,
    estimated_input_tokens: u64,
    max_tokens: u64,
    images: u64,
    held: Mutex<Vec<(ReservationId, MicroUsd)>>,
}

impl RepairBudget<'_> {
    fn reserve(&self, repair: &RepairRequest) -> Result<(), AiStatus> {
        let added = cost::tokens::text_tokens(cost::tokens::char_count(&repair.instruction()));
        let amount = cost::reservation_for(
            self.basis.as_basis(),
            self.estimated_input_tokens.saturating_add(added),
            self.max_tokens,
            self.images,
            false,
        )
        .ok_or(AiStatus::SkippedPriceUnknown)?;
        let reservation = self
            .ledger
            .reserve(BudgetScope::task(AREA_AI, &self.task), amount)
            .map_err(|e| cost::reserve::status_for(&e).unwrap_or(AiStatus::BudgetExceeded))?;
        self.held().push((reservation.id, amount));
        Ok(())
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Vec<(ReservationId, MicroUsd)>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn take(&self) -> Vec<(ReservationId, MicroUsd)> {
        std::mem::take(&mut *self.held())
    }
}

impl Drop for RepairBudget<'_> {
    fn drop(&mut self) {
        for (id, _) in self.take() {
            let _ = self.ledger.release(id);
        }
    }
}

type InFlight<'f> = Pin<Box<dyn Future<Output = Done> + 'f>>;

/// Wartet auf das nächste fertige Element (einfacher Ersatz für `FuturesUnordered`, ohne neue Abhängigkeit).
async fn next_done<T>(set: &mut Vec<Pin<Box<dyn Future<Output = T> + '_>>>) -> T {
    std::future::poll_fn(|cx| {
        for i in 0..set.len() {
            if let Poll::Ready(done) = set[i].as_mut().poll(cx) {
                drop(set.swap_remove(i));
                return Poll::Ready(done);
            }
        }
        Poll::Pending
    })
    .await
}

fn is_failed_status(status: &str) -> bool {
    status.starts_with("Error: ") || status == "Quota exceeded" || status == "Budget exceeded"
}

fn is_open_status(status: &str) -> bool {
    matches!(
        status,
        "Pending" | "Pending (confirmation)" | "Pending (consent)"
    )
}

/// Basis der Preise eines Modells (Tabelle bzw. OpenRouter-Modellliste).
enum Basis {
    Rates(Rates),
    OpenRouter(Box<OpenRouterModel>),
}

impl Basis {
    fn as_basis(&self) -> PriceBasis<'_> {
        match self {
            Self::Rates(r) => PriceBasis::Rates(r),
            Self::OpenRouter(m) => PriceBasis::OpenRouter(m),
        }
    }
}

struct Plan {
    routes: Vec<Result<Route, AiStatus>>,
    /// Einträge ohne Anbieter je Frage (nur im Voranschlag gelesen).
    unrouted: RefCell<BTreeMap<usize, u64>>,
    /// Bilder, die dieser Lauf mit `Skipped (…)` geschrieben hat ([`ImageStats::skipped`]).
    skipped_images: RefCell<BTreeSet<i64>>,
}

impl<'a> DecisionRun<'a> {
    fn now_db(&self) -> String {
        (self.now)().to_db()
    }

    fn basis(&self, route: &Route) -> Option<Basis> {
        let m = &route.plan.model;
        if m.provider == crate::adapters::openrouter::PROVIDER_ID {
            if let Some(model) = self.adapters.openrouter.and_then(|a| a.cached_model(&m.id)) {
                return Some(Basis::OpenRouter(Box::new(model)));
            }
        }
        if cloud::origin_of(m).is_some() {
            return Some(Basis::Rates(cloud::unpriced()));
        }
        self.prices
            .rates(&m.provider, &m.id, &m.endpoint)
            .map(Basis::Rates)
    }

    fn endpoint_base(&self, provider: &str) -> String {
        match provider {
            "openai" => self
                .adapters
                .decisions
                .map(|d| d.http().config().base_url.clone())
                .or_else(|| {
                    self.adapters
                        .responses
                        .map(|r| r.http().config().base_url.clone())
                })
                .unwrap_or_default(),
            "anthropic" => self
                .adapters
                .anthropic
                .map(|a| a.config().base_url.clone())
                .unwrap_or_default(),
            "openrouter" => self
                .adapters
                .openrouter
                .map(|a| a.config().base_url.clone())
                .unwrap_or_default(),
            "ollama" => self
                .adapters
                .ollama
                .map(|a| a.config().base_url.clone())
                .unwrap_or_default(),
            "gemini" => self
                .adapters
                .gemini
                .map(|a| a.config().base_url.clone())
                .unwrap_or_default(),
            _ => self
                .adapters
                .custom(provider)
                .map(CustomAdapter::cache_endpoint)
                .unwrap_or_default(),
        }
    }

    /// Voranschlag über die Einträge, die dieser Lauf senden würde (AI-012, Nachtrag Q00: Decisions je Frage, Ersatzweg
    /// mit Stufe und Antwortanteil nach W). Sendet nichts und schreibt nichts in die Crawl-Datei (M4-D02b-N1, Befund B1
    /// der Abnahme: ein Voranschlag verändert keinen Status); Statuszeilen, die ein Lauf vor dem Senden setzt, liefert der
    /// Laufrahmen über [`with_status_overlay`].
    pub fn estimate(&self) -> Result<RunEstimate, StoreError> {
        let plan = self.plan();
        let mut bundles = self.build_wave(&plan, false, false)?;
        bundles.extend(self.build_wave(&plan, true, false)?);
        let mut estimate = self.estimate_bundles(&plan, &bundles);
        estimate.tasks.extend(self.missing_endpoints(&plan));
        Ok(estimate)
    }

    /// Zeilen für Fragen, deren gewählter eigener Endpunkt hier nicht nutzbar ist (INTEG-161 (15)).
    fn missing_endpoints(&self, plan: &Plan) -> Vec<RequestTaskEstimate> {
        let mut rows: BTreeMap<(String, String), u64> = BTreeMap::new();
        for (qi, items) in plan.unrouted.borrow().iter() {
            let task = routing::task_of(&self.questions[*qi].def);
            let model = match &self.questions[*qi].routing {
                RoutingSetting::StructuredOutput { model } => Some(model),
                _ => self
                    .routing
                    .settings
                    .get(&task)
                    .and_then(|s| s.model.as_ref()),
            };
            let missing = matches!(plan.routes[*qi], Err(AiStatus::MissingApiKey));
            if let Some(m) = model.filter(|m| missing && crate::custom::is_custom(&m.provider)) {
                *rows
                    .entry((task.as_str().into(), m.model.clone()))
                    .or_default() += items;
            }
        }
        rows.into_iter()
            .map(|((task, model), items)| RequestTaskEstimate::missing_key(task, model, items))
            .collect()
    }

    /// Gespeicherter Eintrag, wie ihn der Lauf sähe: mit den Statuszeilen des Laufrahmens aus [`with_status_overlay`]
    /// (nur im Voranschlag gesetzt).
    fn existing(
        &self,
        url_id: i64,
        id: &str,
        version: &str,
        params_hash: &str,
    ) -> Result<Option<AnswerRow>, StoreError> {
        let row = answers::get(self.conn, url_id, id, version, params_hash)?;
        let overlaid = STATUS_OVERLAY.with(|o| {
            o.borrow().as_ref().and_then(|m| {
                m.get(&(
                    url_id,
                    id.to_string(),
                    version.to_string(),
                    params_hash.to_string(),
                ))
                .cloned()
            })
        });
        Ok(match overlaid {
            Some(status) => Some(match row {
                Some(r) => AnswerRow { status, ..r },
                None => AnswerRow::status_only(url_id, id, version, params_hash, "{}", &status),
            }),
            None => row,
        })
    }

    fn plan(&self) -> Plan {
        Plan {
            routes: self
                .questions
                .iter()
                .map(|q| routing::route(&q.def, &q.routing, &self.routing))
                .collect(),
            unrouted: RefCell::default(),
            skipped_images: RefCell::default(),
        }
    }

    /// Führt den Lauf aus.
    pub async fn run(mut self) -> Result<RunReport, StoreError> {
        let mut report = RunReport {
            end: RunEnd::Completed,
            requests_logged: 0,
            estimate: None,
            commit_errors: Vec::new(),
            images: ImageStats::default(),
        };
        if let Err(errors) = format::validate_active(
            &self
                .questions
                .iter()
                .map(|q| q.def.clone())
                .collect::<Vec<_>>(),
        ) {
            return Err(StoreError::InvalidInput(
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; "),
            ));
        }
        let lease = match self.owner.take() {
            // Fehler (z. B. fremder aktiver Besitzer) unverändert durchreichen: nichts gesendet, nichts geschrieben.
            Some(start) => Some(start()?),
            None => None,
        };
        if !self.options.keep_latches {
            self.reset_run_latches();
        }
        for a in self.adapters.custom {
            // Ein Lesefehler der Zählung darf die Obergrenze nicht aufheben.
            a.resume_unpriced(
                os_store::ai::requests::unpriced_requests(self.conn, self.run_id, a.id())
                    .unwrap_or(u32::MAX),
            );
        }
        let result = self.run_owned(&mut report).await;
        // `finish` in jedem Ende-Pfad: fertig, Pause, Stopp, Budget, Bestätigung, Abbruch und Fehler des Laufs.
        let finished = lease.map(|l| l.finish()).transpose();
        result?;
        if report.end != RunEnd::SaveFailed {
            finished?;
        }
        Ok(report)
    }

    async fn run_owned(&self, report: &mut RunReport) -> Result<(), StoreError> {
        for q in self.questions {
            library::record_used(self.conn, &q.def)?;
        }
        let plan = self.plan();
        let result = self.run_waves(&plan, report).await;
        let skipped = plan.skipped_images.borrow().len();
        report.images.skipped = u64::try_from(skipped).unwrap_or(u64::MAX);
        result
    }

    async fn run_waves(&self, plan: &Plan, report: &mut RunReport) -> Result<(), StoreError> {
        let wave1 = self.build_wave(plan, false, true)?;
        if let Some(required) = self.options.confirmation.required(self.ledger) {
            let mut all = wave1.clone();
            all.extend(self.build_wave(plan, true, true)?);
            let estimate = self.estimate_bundles(plan, &all);
            // AI-012, Nachtrag 26.11.2026: „Bestätigung verlangen ab“ gilt einschließlich (≥ Schwelle); die Regel
            // „über 50 % des Restbudgets“ bleibt echt größer (`cost::confirmation_required`, Kostenkern K05).
            // Ohne Preis immer (AI-013, Nachtrag 22.12.2026).
            let unpriced = estimate
                .tasks
                .iter()
                .any(|t| t.requests > 0 && t.estimate.runs_unpriced());
            let needs = unpriced || !all.is_empty() && required(estimate.totals.expected);
            report.estimate = Some(estimate);
            if needs {
                let rows: Vec<AnswerRow> = all
                    .iter()
                    .flat_map(|b| b.entries.iter())
                    .map(|(e, _)| self.status_row(e, &AiStatus::PendingConfirmation))
                    .collect();
                answers::upsert_all(self.conn, &rows)?;
                report.end = RunEnd::NeedsConfirmation;
                return Ok(());
            }
        }
        let end = self.dispatch(plan, wave1, report).await?;
        if end != RunEnd::Completed {
            report.end = end;
            return Ok(());
        }
        // Zweite Welle: Fragen mit Eingabefeld `page_type` nach den Antworten der Seitentyp-Frage (AI-032).
        let wave2 = self.build_wave(plan, true, true)?;
        report.end = self.dispatch(plan, wave2, report).await?;
        Ok(())
    }

    fn status_row(&self, e: &Entry, status: &AiStatus) -> AnswerRow {
        AnswerRow::status_only(
            self.items[e.item].url_id,
            &e.instance.id,
            &e.instance.version.to_string(),
            &e.params_hash,
            &e.params_json,
            &status.to_string(),
        )
    }

    /// Plant eine Welle: schreibt `Skipped …`/Routing-/Eingabestatus und `Pending` für zu sendende Einträge und liefert
    /// die gebündelten Requests.
    /// `write = false` im Voranschlag: nichts wird geschrieben (M4-D02b-N1, B1).
    fn build_wave(
        &self,
        plan: &Plan,
        page_type_wave: bool,
        write: bool,
    ) -> Result<Vec<Bundle>, StoreError> {
        let mut rows = Vec::new();
        let mut bundles: Vec<Bundle> = Vec::new();
        let mut index: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        // Je (URL, Frage) höchstens ein Eintrag im Lauf (08 AI-020, Nachtrag 28.11.2026; AI-015): Steht eine URL mehrfach
        // in den Elementen (z. B. beim Fortsetzen aus der Datei und frisch gemeldet), zählt nur ihr letztes Element.
        let mut last_item: HashMap<(i64, bool), usize> = HashMap::new();
        for (ii, item) in self.items.iter().enumerate() {
            last_item.insert((item.url_id, item.is_image), ii);
        }
        let mut image_entries: HashSet<(usize, i64, String)> = HashSet::new();
        for (qi, q) in self.questions.iter().enumerate() {
            let uses_page_type = q
                .def
                .inputs
                .iter()
                .any(|i| i.field == policy::InputField::PageType);
            if uses_page_type != page_type_wave {
                continue;
            }
            let scope = q.def.scope();
            let image_question = q.def.subject == format::Subject::Image;
            for (ii, item) in self.items.iter().enumerate() {
                // AI-026: Einträge je Paar (Bild-URL, Alt-Text); das Bild wird erst vor dem Request geladen.
                let deferred = self
                    .options
                    .images
                    .as_ref()
                    .filter(|_| image_question && item.data.image.is_none());
                if item.is_image != image_question
                    || (deferred.is_none()
                        && last_item.get(&(item.url_id, item.is_image)) != Some(&ii))
                {
                    continue;
                }
                let known = deferred
                    .and_then(|r| r.known.get(&item.url_id).copied())
                    .unwrap_or_default();
                // Vorlagen: Werte des Aufrufers (AI-082), sonst aus den Feldern der Seite (AI-057).
                let declared = match item.params.get(&q.def.id) {
                    Some(values) => Declared::Values(values.clone()),
                    None => params::declared(
                        &q.def,
                        item.data.html_lang.as_deref(),
                        &item.data.hreflang_self,
                    ),
                };
                let (instance, params_hash, params_json) = if q.def.is_template() {
                    match &declared {
                        Declared::Unsupported => continue,
                        Declared::Missing => (q.def.clone(), String::new(), "{}".to_string()),
                        Declared::Values(values) => match format::instantiate(&q.def, values) {
                            Ok(inst) => {
                                let (hash, json) = params::hashed(values);
                                (inst, hash, json)
                            }
                            Err(_) => continue,
                        },
                    }
                } else if deferred.is_some() && q.def.field_set().contains(InputField::Alt) {
                    // 08 AI-030, Nachtrag 22.12.2026: Alt-Text in `params_json` (`null` = kein Attribut).
                    let json = json!({"alt": item.data.alt});
                    (
                        q.def.clone(),
                        crate::cache::params_hash(&json),
                        crate::cache::canonical_json(&json),
                    )
                } else {
                    (q.def.clone(), String::new(), "{}".to_string())
                };
                // Ohne Feld `alt` ein Eintrag je Bild-URL: das erste Element (kleinste Seitenadresse).
                if deferred.is_some()
                    && !image_entries.insert((qi, item.url_id, params_hash.clone()))
                {
                    continue;
                }
                let entry = Entry {
                    item: ii,
                    instance,
                    params_hash,
                    params_json,
                };
                // Geltungsbereich (08 Konventionen).
                let in_type = scope.content_types.contains(&item.content_class)
                    && item
                        .status_code
                        .is_some_and(|c| scope.status_codes.contains(&c))
                    && (!scope.indexable_only || item.indexable)
                    && deferred.is_none_or(|r| known.internal || r.include_external);
                let in_segment = scope
                    .segment
                    .as_ref()
                    .is_none_or(|s| item.segments.contains(s));
                let existing = self.existing(
                    item.url_id,
                    &entry.instance.id,
                    &entry.instance.version.to_string(),
                    &entry.params_hash,
                )?;
                if !in_type || !in_segment {
                    // 08 AI-020, Nachtrag 28.11.2026 („Wiederholte Läufe“): Ein neuer Lauf ändert keinen fertigen
                    // Eintrag. `Skipped (scope)` bzw. `Skipped (segment)` nur für Paare ohne Zeile bzw. mit offenem
                    // Eintrag; ein fertiger (`Success`, `Skipped (…)`, Fehler, `Pending (batch)` …) bleibt mit Antwort,
                    // Kosten und Protokollbezug unverändert. Die Neubewertung von `Skipped (segment)` nach K4-56 (b)
                    // macht der Laufrahmen vor dem Lauf (`run::job`).
                    if existing
                        .as_ref()
                        .is_some_and(|r| !is_open_status(&r.status))
                    {
                        continue;
                    }
                    let status = if in_type {
                        AiStatus::SkippedSegment
                    } else {
                        AiStatus::SkippedScope
                    };
                    rows.push(self.status_row(&entry, &status));
                    continue;
                }
                // Auswahl nach vorhandenem Status.
                let selected = self
                    .options
                    .selection
                    .selects(existing.as_ref().map(|r| r.status.as_str()))
                    || deferred.is_some() && self.reopens(existing.as_ref(), &plan.routes[qi]);
                if !selected {
                    continue;
                }
                // AI-057: ohne deklarierte Sprache keine Frage; die lokale Vorprüfung braucht keinen Anbieter.
                match (&declared, self.options.local_language) {
                    (Declared::Missing, _) if q.def.is_template() => {
                        rows.push(self.status_row(&entry, &AiStatus::SkippedNoDeclaredLanguage));
                        continue;
                    }
                    (Declared::Values(values), Some(min))
                        if params::confirmed_locally(
                            &q.def,
                            values,
                            item.data.page_text.as_deref(),
                            min,
                        ) =>
                    {
                        rows.push(AnswerRow {
                            answer_json: Some(
                                json!({"type": "predicate", "probability": 1.0}).to_string(),
                            ),
                            source: Some(routing::SOURCE_LOCAL_DETECTOR.to_string()),
                            ..self.status_row(&entry, &AiStatus::Success)
                        });
                        continue;
                    }
                    _ => {}
                }
                // AI-026: schon aus dem Crawl bekannte Ausschlüsse vor Anbieter, Einwilligung und Abruf.
                let mut later = None;
                if deferred.is_some() {
                    let excluded = match input::build_deferred_values(&entry.instance, &item.data) {
                        Err(status) => Some(status),
                        Ok(_) if known.svg => Some(AiStatus::SkippedUnsupportedFormat),
                        Ok(_) if known.size_bytes.is_some_and(|n| n > IMAGE_MAX_BYTES) => {
                            Some(AiStatus::SkippedImageTooLarge)
                        }
                        Ok(values) => {
                            later = Some(values);
                            None
                        }
                    };
                    if let Some(status) = excluded {
                        rows.push(self.status_row(&entry, &status));
                        continue;
                    }
                }
                let route = match &plan.routes[qi] {
                    Ok(route) => route,
                    Err(status) => {
                        *plan.unrouted.borrow_mut().entry(qi).or_default() += 1;
                        rows.push(self.status_row(&entry, status));
                        continue;
                    }
                };
                // Eingabe (AI-032).
                let page_type = if page_type_wave {
                    self.page_type_of(item.url_id)?
                } else {
                    None
                };
                let max_input = self
                    .routing
                    .settings
                    .get(&route.task)
                    .and_then(|s| s.max_input_chars);
                let built = match later {
                    Some(values) => Ok(values),
                    None => input::build_values(
                        &entry.instance,
                        &item.data,
                        page_type.as_deref(),
                        max_input,
                        self.options.resizer.as_deref(),
                    ),
                };
                let values = match built {
                    Ok(v) => v,
                    Err(status) => {
                        rows.push(self.status_row(&entry, &status));
                        continue;
                    }
                };
                let mut prepared = PreparedInput::new(&values, &q.def.field_set(), self.redactor);
                let hash = input_hash(&prepared.inputs());
                let image = deferred.map(|_| DeferredImage {
                    url_id: item.url_id,
                    url: item.data.url.clone(),
                    known,
                    live: None,
                });
                let key = match &image {
                    // Der Byte-Hash steht erst nach dem Laden fest; bis dahin ein eindeutiger Platzhalter.
                    Some(i) => self.cache_key(&entry, route, &format!("image:{}:{hash}", i.url_id)),
                    None => self.cache_key(&entry, route, &hash),
                };
                if image.is_some() && !known.internal {
                    // AI-018, Nachtrag 22.12.2026: fremde Bilder verlangen eine eigene Einwilligung.
                    prepared.fields.insert(InputField::ExternalImage);
                }
                rows.push(self.status_row(&entry, &AiStatus::Pending));
                let bundle_key = input::bundle_key(
                    &hash,
                    route.provider(),
                    route.model_id(),
                    &route.plan.model.endpoint,
                    route.path().as_str(),
                    route.plan.reasoning.effective.as_str(),
                ) + &format!("\u{1f}{ii}");
                let limit = match route.path() {
                    ExecutionPath::DecisionsApi => self.options.max_questions.get(),
                    ExecutionPath::StructuredOutput if self.options.bundle_fallback => {
                        MAX_FALLBACK_BUNDLE
                    }
                    ExecutionPath::StructuredOutput => 1,
                };
                let slots = index.entry(bundle_key).or_default();
                match slots
                    .last()
                    .copied()
                    .filter(|&b| bundles[b].entries.len() < limit)
                {
                    Some(b) => {
                        // Gleiche Eingabe, aber evtl. andere Parameterquellen (AI-057): die Einwilligung umfasst alle.
                        for field in prepared.fields.iter() {
                            bundles[b].prepared.fields.insert(field);
                        }
                        bundles[b].entries.push((entry, key));
                    }
                    None => {
                        slots.push(bundles.len());
                        bundles.push(Bundle {
                            item: ii,
                            question_route: qi,
                            entries: vec![(entry, key)],
                            prepared,
                            image,
                        });
                    }
                }
            }
        }
        if write {
            self.note_skipped(plan, &rows);
            answers::upsert_all(self.conn, &rows)?;
        }
        Ok(bundles)
    }

    /// Ergebnis der Seitentyp-Frage einer URL (`choice`), falls vorhanden.
    fn page_type_of(&self, url_id: i64) -> Result<Option<String>, StoreError> {
        let Some(q) = self
            .questions
            .iter()
            .find(|q| q.def.id == format::PAGE_TYPE_QUESTION_ID)
        else {
            return Ok(None);
        };
        let row = answers::get(self.conn, url_id, &q.def.id, &q.def.version.to_string(), "")?;
        Ok(row
            .filter(|r| r.status.starts_with("Success"))
            .and_then(|r| r.answer_json)
            .and_then(|j| serde_json::from_str::<Value>(&j).ok())
            .and_then(|v| v["choice"].as_str().map(str::to_string)))
    }

    fn cache_key(&self, entry: &Entry, route: &Route, input_hash: &str) -> CacheKey {
        let m = &route.plan.model;
        let params: Value = serde_json::from_str(&entry.params_json).unwrap_or_else(|_| json!({}));
        CacheKey::with_reasoning(
            CacheKeyInput {
                task: route.task.as_str().to_string(),
                definition_id: entry.instance.id.clone(),
                definition_version: match &self.options.draft {
                    Some(tag) => format!("{}+draft.{tag}", entry.instance.version),
                    None => entry.instance.version.to_string(),
                },
                params,
                path: Some(route.path()),
                provider: m.provider.clone(),
                model: m.id.clone(),
                // KEY-N5: Kennung ohne Benutzerinfo (Zugangsdaten nie in `ai_cache`).
                endpoint: crate::adapters::shared::strip_userinfo(&self.endpoint_base(&m.provider)),
                result_params: self
                    .adapters
                    .custom(&m.provider)
                    .map_or_else(|| json!({}), |a| a.cache_params(&m.id)),
                input_hash: input_hash.to_string(),
            },
            route.plan.reasoning.effective,
        )
    }

    fn route_of(&self, plan: &'_ Plan, bundle: &Bundle) -> Route {
        plan.routes[bundle.question_route]
            .clone()
            .expect("bundles only exist for routed questions")
    }

    /// Eingabe-Korrekturfaktor des Modells aus dem Protokoll der Crawl-Datei (AI-012: Median Ist/Schätzung der letzten
    /// 200 Requests, ab 20; Kern `Calibration::from_samples`). Ein Lesefehler lässt den Voranschlag unkalibriert.
    fn input_calibration(&self, route: &Route) -> Calibration {
        os_store::ai::requests::calibration_samples(
            self.conn,
            route.provider(),
            route.model_id(),
            cost::estimate::CALIBRATION_WINDOW,
        )
        .map(Calibration::from_samples)
        .unwrap_or(Calibration::UNCALIBRATED)
    }

    /// Ausgabe-Korrekturfaktor je (Anbieter, Modell, Aufgabe, effektive Stufe) aus dem Protokoll (AI-012, Nachträge
    /// 24.11. und 26.11.2026; wie `cost::output_calibration_from_log`).
    fn output_calibration(&self, route: &Route) -> Calibration {
        os_store::ai::requests::output_calibration_samples(
            self.conn,
            route.provider(),
            route.model_id(),
            route.task.as_str(),
            Some(route.plan.reasoning.effective.as_str()),
            cost::estimate::CALIBRATION_WINDOW,
        )
        .map(Calibration::from_samples)
        .unwrap_or(Calibration::UNCALIBRATED)
    }

    fn estimate_bundles(&self, plan: &Plan, bundles: &[Bundle]) -> RunEstimate {
        let cache = ResultCache::new(self.conn, self.options.cache);
        let cached: HashSet<String> = bundles
            .iter()
            .flat_map(|b| b.entries.iter())
            .filter(|(_, key)| matches!(cache.lookup(key), Ok(Lookup::Hit { .. })))
            .map(|(_, key)| key.as_str().to_string())
            .chain(self.cached_image_entries(plan, bundles))
            .collect();
        let mut reload = ImageReload::default();
        let mut hosts: HashSet<&str> = HashSet::new();
        let mut reloaded: HashSet<i64> = HashSet::new();
        type Group = (Route, Vec<PlannedRequest>, Vec<Option<u64>>);
        let mut groups: BTreeMap<(String, String, String), Group> = BTreeMap::new();
        for b in bundles {
            let route = self.route_of(plan, b);
            let input_chars = cost::tokens::char_count(&b.prepared.values.text_block());
            let images = image_count(b);
            let image_tokens = b.image.as_ref().map(|i| {
                let (tokens, documented) = self.image_tokens(
                    &route,
                    i.known.dimensions.unwrap_or(UNKNOWN_IMAGE_DIMENSIONS),
                );
                if b.entries.iter().any(|(_, k)| !cached.contains(k.as_str())) {
                    reload.rough_tokens |= !documented;
                    if reloaded.insert(i.url_id) {
                        reload.images += 1;
                        reload.bytes = reload.bytes.saturating_add(i.known.size_bytes.unwrap_or(0));
                        hosts.insert(host_of(&i.url));
                    }
                }
                tokens
            });
            let entries = b
                .entries
                .iter()
                .map(|(e, key)| {
                    let wire = e.instance.wire_json();
                    PlannedEntry {
                        cache_key: Some(key.as_str().to_string()),
                        question_chars: cost::question_text_chars(&wire),
                        weight: crate::catalog::reasoning::question_weight(&wire),
                    }
                })
                .collect();
            let group = groups
                .entry((
                    route.task.as_str().to_string(),
                    route.provider().to_string(),
                    route.model_id().to_string(),
                ))
                .or_insert_with(|| (route.clone(), Vec::new(), Vec::new()));
            group.1.push(PlannedRequest {
                input_chars,
                images,
                entries,
            });
            group.2.push(image_tokens);
        }
        let limits = ProviderLimitsFile::bundled().ok();
        let mut tasks = Vec::new();
        for ((task, _, model), (route, requests, image_tokens)) in groups {
            let basis = self.basis(&route);
            let path = match route.path() {
                ExecutionPath::DecisionsApi => EstimatePath::DecisionsApi {
                    question_overhead_tokens: cost::decisions::bundled_question_overhead(),
                },
                ExecutionPath::StructuredOutput => EstimatePath::Prompt {
                    instruction_tokens: cost::tokens::text_tokens(fallback_instruction_chars()),
                    schema_overhead_tokens: limits.as_ref().map_or(0, |l| {
                        Endpoint::parse(&route.plan.model.endpoint).map_or(0, |e| {
                            l.schema_overhead(route.provider(), e, route.model_id())
                        })
                    }),
                    answer: route.plan.answer_tokens.unwrap_or(AnswerTokens::Formula(
                        crate::catalog::reasoning::AnswerFormula::DecisionW,
                    )),
                    reasoning: route.plan.reasoning.effective,
                },
            };
            let input = RequestEstimateInput {
                task,
                model,
                requests: &requests,
                path,
                basis: basis.as_ref().map(Basis::as_basis),
                api_key_present: true,
                calibration: self.input_calibration(&route),
                output_calibration: self.output_calibration(&route),
                batch_capable: false,
            };
            tasks.push(estimate_requests_sized(&input, &image_tokens, &cached));
        }
        let totals =
            EstimateTotals::of_tasks(&tasks.iter().map(|t| t.estimate.clone()).collect::<Vec<_>>());
        reload.hosts = hosts.len() as u64;
        RunEstimate {
            tasks,
            totals,
            images: bundles.iter().any(|b| b.image.is_some()).then_some(reload),
        }
    }

    /// Bildeinträge, für die schon ein gültiges Ergebnis derselben Frageversion, desselben Modells und Alt-Texts vorliegt
    /// (AI-012, Nachtrag 22.12.2026: der Byte-Hash ist vor dem Laden unbekannt).
    fn cached_image_entries(&self, plan: &Plan, bundles: &[Bundle]) -> Vec<String> {
        let mut out = Vec::new();
        for b in bundles.iter().filter(|b| b.image.is_some()) {
            let route = self.route_of(plan, b);
            for (e, key) in &b.entries {
                let row = answers::get(
                    self.conn,
                    self.items[e.item].url_id,
                    &e.instance.id,
                    &e.instance.version.to_string(),
                    &e.params_hash,
                );
                if let Ok(Some(row)) = row {
                    if row.status.starts_with("Success")
                        && row.model.as_deref() == Some(route.model_id())
                    {
                        out.push(key.as_str().to_string());
                    }
                }
            }
        }
        out
    }

    /// Tokens eines Bildes mit den Maßen `dimensions` und ob der Wert für das Modell belegt ist (AI-010, AI-012): Raster
    /// bzw. fester Wert der Preistabelle, sonst der vorsichtige Wert ([`DEFAULT_IMAGE_TOKENS`], K4-112).
    fn image_tokens(&self, route: &Route, dimensions: (u32, u32)) -> (u64, bool) {
        let m = &route.plan.model;
        match self
            .prices
            .image_tokens(&m.provider, &m.id, &m.endpoint)
            .and_then(|t| t.tokens(dimensions))
        {
            Some(tokens) => (tokens, true),
            None => (DEFAULT_IMAGE_TOKENS, false),
        }
    }

    /// Ein neuer Lauf nimmt einen Bildeintrag wieder auf, wenn der Grund seines Ausschlusses entfallen ist (AI-020,
    /// Nachtrag 22.12.2026: „bis … die Einstellung geändert ist“): Er liegt jetzt im Geltungsbereich (externe Bilder
    /// eingeschaltet, Segment), oder Format bzw. Größe waren am früheren Modell gescheitert und das Modell ist ein anderes.
    fn reopens(&self, existing: Option<&AnswerRow>, route: &Result<Route, AiStatus>) -> bool {
        let Some(row) = existing.filter(|_| self.options.selection.sends_open()) else {
            return false;
        };
        match row.status.as_str() {
            "Skipped (scope)" | "Skipped (segment)" => true,
            "Skipped (unsupported format)" | "Skipped (image too large)" => {
                match (&row.model, route) {
                    (Some(model), Ok(route)) => model != route.model_id(),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Gleichzeitige Requests für `bundles`: Summe der Einstellungen „gleichzeitige Anfragen“ (INTEG-005) der Anbieter,
    /// an die sie gehen, höchstens [`RunOptions::concurrency`]. Je Anbieter begrenzt weiterhin der Limiter. Mehr Requests
    /// würden nur mit Reservierung auf einen Platz warten und nach „Pause“ noch hinausgehen.
    fn concurrency_for(&self, plan: &Plan, bundles: &[Bundle]) -> usize {
        let routes: BTreeSet<usize> = bundles.iter().map(|b| b.question_route).collect();
        let providers: BTreeSet<&str> = routes
            .into_iter()
            .filter_map(|r| plan.routes[r].as_ref().ok())
            .map(Route::provider)
            .collect();
        let slots = providers
            .into_iter()
            .map(|p| self.limiter.config().concurrent_requests(p))
            .sum::<usize>();
        slots.min(self.options.concurrency).max(1)
    }

    /// Sendet die Bündel einer Welle unter der Steuerung von [`RunControl`].
    async fn dispatch(
        &self,
        plan: &Plan,
        bundles: Vec<Bundle>,
        report: &mut RunReport,
    ) -> Result<RunEnd, StoreError> {
        let concurrency = self.concurrency_for(plan, &bundles);
        let (mut groups, bundles) = image_groups(bundles);
        let mut queue: VecDeque<Bundle> = bundles.into();
        let mut loading: Vec<Loading<'_>> = Vec::new();
        let mut live: Vec<Weak<LiveImage>> = Vec::new();
        let mut stops: Vec<BudgetStop> = Vec::new();
        // Höchstens ein Bild wird gleichzeitig dekodiert (Speicherspitze).
        let decoding = Arc::new(Mutex::new(()));
        let mut inflight: Vec<InFlight<'_>> = Vec::new();
        let reservations: RefCell<Vec<ReservationId>> = RefCell::new(Vec::new());
        let mut control = self.control.subscribe();
        let _release = ReleaseLimiter(self.limiter);
        loop {
            let state = *control.borrow_and_update();
            let failed = self.limiter.saves_exhausted();
            let sending = state == ControlState::Running && !failed;
            if !sending {
                // AI-026: Pause, Stopp und Abbruch beenden Bildabrufe und Wartezeiten sofort; die Einträge sind `Pending`.
                loading.clear();
            }
            // Pause bzw. Stopp: Wartezeiten enden, Wiederholungen und Reparaturversuche gehen nicht mehr hinaus.
            self.limiter.set_halted(state != ControlState::Running);
            if state == ControlState::Aborted {
                // Laufende Requests abbrechen (Verbindung schließen), nicht übernehmen; Reservierungen verfallen.
                drop(std::mem::take(&mut inflight));
                for id in reservations.borrow_mut().drain(..) {
                    let _ = self.ledger.release(id);
                }
                return Ok(RunEnd::Aborted);
            }
            if sending {
                while inflight.len() < concurrency {
                    let Some(bundle) = queue.pop_front() else {
                        break;
                    };
                    if let Some(fut) = self.prepare(plan, bundle, &mut queue, &mut stops)? {
                        if let Some((id, _)) = fut.reservation {
                            reservations.borrow_mut().push(id);
                        }
                        inflight.push(fut.future);
                    }
                }
                live.retain(|l| l.strong_count() > 0);
                while loading.len() + live.len() < MAX_LIVE_IMAGES {
                    let Some(group) = groups.pop_front() else {
                        break;
                    };
                    let (group, foreign, rest) = self.split_by_external_consent(plan, group);
                    if let Some(rest) = rest {
                        groups.push_front(rest);
                    }
                    let load = self.start_load(plan, group, foreign, &decoding, &mut stops)?;
                    if let Some(load) = load {
                        loading.push(load);
                    }
                }
            }
            if inflight.is_empty() && loading.is_empty() {
                return Ok(match state {
                    _ if failed => RunEnd::SaveFailed,
                    ControlState::Running if queue.is_empty() && groups.is_empty() => {
                        RunEnd::Completed
                    }
                    ControlState::Running => continue,
                    ControlState::Paused => RunEnd::Paused,
                    ControlState::Stopped => RunEnd::Stopped,
                    ControlState::Aborted => RunEnd::Aborted,
                });
            }
            tokio::select! {
                done = next_done(&mut inflight) => {
                    if let Some((id, _)) = done.reservation {
                        reservations.borrow_mut().retain(|r| *r != id);
                    }
                    self.finish(plan, done, report)?;
                }
                group = next_done(&mut loading) => {
                    if let Some(image) = self.accept_image(plan, group, &mut queue, report)? {
                        live.push(image);
                    }
                }
                _ = control.changed() => {}
            }
        }
    }
}

/// Bilder eines Bündels: gesendete bzw. noch zu ladendes.
fn image_count(bundle: &Bundle) -> u64 {
    match bundle.image {
        Some(_) => 1,
        None => bundle.prepared.values.images().len() as u64,
    }
}

/// Host (mit Port) einer Adresse.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// Trennt Bündel mit noch zu ladendem Bild ab, gruppiert nach Bild-URL (AI-026: ein Abruf je Bild-URL und Lauf).
fn image_groups(bundles: Vec<Bundle>) -> (VecDeque<Vec<Bundle>>, Vec<Bundle>) {
    let mut groups: VecDeque<Vec<Bundle>> = VecDeque::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut rest = Vec::new();
    for b in bundles {
        match &b.image {
            None => rest.push(b),
            Some(i) => match index.get(&i.url) {
                Some(&g) => groups[g].push(b),
                None => {
                    index.insert(i.url.clone(), groups.len());
                    groups.push_back(vec![b]);
                }
            },
        }
    }
    (groups, rest)
}

/// Gibt die Begrenzung am Ende einer Welle wieder frei; sie kann einem weiteren Lauf dienen.
struct ReleaseLimiter<'a>(&'a Limiter);

impl Drop for ReleaseLimiter<'_> {
    fn drop(&mut self) {
        self.0.set_halted(false);
    }
}

/// Zeichen der festen Systemanweisung des Ersatzwegs (ohne Fragentexte) für die Schätzung.
fn fallback_instruction_chars() -> u64 {
    cost::tokens::char_count(&fallback::instructions(&[]))
}

impl BudgetStop {
    /// Ausgeschöpftes Crawl-Budget bzw. „KI gesamt“ (alle Einträge) oder Teilbudget (nur die Aufgabe).
    fn of(error: &os_model::budget::BudgetError, status: &AiStatus) -> Option<Self> {
        let all = cost::reserve::stops_all_ai_entries(error);
        let task = cost::reserve::exhausted_task(error).map(str::to_string);
        (all || task.is_some()).then(|| Self {
            task: if all { None } else { task },
            status: status.clone(),
        })
    }
}

struct Prepared<'f> {
    future: InFlight<'f>,
    reservation: Option<(ReservationId, MicroUsd)>,
}

/// Was ein Request-Future braucht (nur Referenzen mit der Lebensdauer des Laufs).
#[derive(Clone, Copy)]
struct SendCtx<'a> {
    adapters: Adapters<'a>,
    limiter: &'a Limiter,
    consent: &'a ConsentGate,
    switch: PreviewSwitch,
    repairs: RepairAttempts,
}

impl<'a> DecisionRun<'a> {
    fn send_ctx(&self) -> SendCtx<'a> {
        SendCtx {
            adapters: self.adapters,
            limiter: self.limiter,
            consent: self.consent,
            switch: self.switch,
            repairs: self.options.repairs,
        }
    }

    fn commit(
        &self,
        requests: &[(RequestRecord, RequestDetails)],
        rows: &[AnswerRow],
        cache: &[CacheRow],
    ) -> Result<Option<i64>, StoreError> {
        self.commit_marked(requests, rows, cache, false)
    }

    /// Wie [`Self::commit`]; mit `normalized` wird die (einzige) Protokollzeile in derselben Transaktion als normiert
    /// vermerkt (AI-033, Spalte `normalized`).
    fn commit_marked(
        &self,
        requests: &[(RequestRecord, RequestDetails)],
        rows: &[AnswerRow],
        cache: &[CacheRow],
        normalized: bool,
    ) -> Result<Option<i64>, StoreError> {
        let hook = || {
            if normalized && !requests.is_empty() {
                os_store::ai::requests::mark_last_normalized(self.conn)?;
            }
            match self.before_commit {
                Some(h) => h(),
                None => Ok(()),
            }
        };
        answers::commit_response(
            self.conn,
            &ResponseCommit {
                requests,
                answers: rows,
                cache,
            },
            &hook,
        )
    }

    fn log_context(&self, bundle: &Bundle, route: &Route, redactions: u32) -> LogContext {
        let versions: BTreeSet<String> = bundle
            .entries
            .iter()
            .map(|(e, _)| e.instance.version.to_string())
            .collect();
        LogContext {
            run_id: self.run_id,
            timestamp: self.now_db(),
            task: route.task.as_str().to_string(),
            provider: route.provider().to_string(),
            model: route.model_id().to_string(),
            endpoint: route.plan.model.endpoint.clone(),
            // Ohne Zeile in `urls`: alte Adressen eines Relaunches (negative Kennung, AI-082) und eine eingefügte Probe des
            // Fragentesters (Kennung 0, AI-042).
            url_id: Some(self.items[bundle.item].url_id).filter(|id| *id > 0),
            definition_version: Some(versions.into_iter().collect::<Vec<_>>().join(",")),
            batch_id: None,
            redactions,
        }
    }

    /// Status für alle Einträge eines Bündels ohne Request schreiben.
    fn write_status(
        &self,
        plan: &Plan,
        entries: &[(Entry, CacheKey)],
        status: &AiStatus,
    ) -> Result<(), StoreError> {
        let rows: Vec<AnswerRow> = entries
            .iter()
            .map(|(e, _)| self.status_row(e, status))
            .collect();
        self.note_skipped(plan, &rows);
        answers::upsert_all(self.conn, &rows)
    }

    /// Merkt die Bilder geschriebener Zeilen mit `Skipped (…)` außer `Skipped (image unavailable)`, auch die schon aus dem
    /// Crawl bekannten Ausschlüsse (AI-026, Nachtrag 23.12.2026, Punkt 13).
    fn note_skipped(&self, plan: &Plan, rows: &[AnswerRow]) {
        let unavailable = AiStatus::SkippedImageUnavailable.to_string();
        let of_image = |id: &str| {
            self.questions
                .iter()
                .any(|q| q.def.id == id && q.def.subject == format::Subject::Image)
        };
        plan.skipped_images.borrow_mut().extend(
            rows.iter()
                .filter(|r| r.status.starts_with("Skipped (") && r.status != unavailable)
                .filter(|r| of_image(&r.question_id))
                .map(|r| r.url_id),
        );
    }

    /// Schritte vor dem Bildabruf (AI-026, „Reihenfolge“): Schalter, Einwilligung, Sperren des Anbieters, Preis und
    /// Budget. Scheitert einer, erhalten die Einträge ihren Status und das Bild wird für sie nicht geladen.
    fn may_load(
        &self,
        plan: &Plan,
        bundle: &Bundle,
        stops: &mut Vec<BudgetStop>,
    ) -> Result<bool, StoreError> {
        let route = self.route_of(plan, bundle);
        let task = route.task.as_str();
        if !self.switch.is_on() {
            return Ok(false);
        }
        let refuse = |status: &AiStatus| {
            self.write_status(plan, &bundle.entries, status)?;
            Ok(false)
        };
        // Eigene Endpunkte: Die Einwilligung gilt je Ursprung (AI-018), wie in `policy::guard::execute`.
        let consent = bundle
            .prepared
            .consent_key(route.provider(), task)
            .with_origin(self.origin_of(&route));
        if !self.consent.check(&consent).is_granted() {
            return refuse(&AiStatus::PendingConsent);
        }
        if self.quota_blocked(route.provider()) {
            return refuse(&AiStatus::QuotaExceeded);
        }
        if let Some(rejection) = self.rejection(route.provider()) {
            return refuse(&rejection.status());
        }
        // Untergrenze der Reservierung (ohne Bild-Tokens): Passt sie nicht, kann der Request nie hinausgehen.
        let Some(least) = self.reservation_amount(&route, bundle, 0) else {
            return refuse(&AiStatus::SkippedPriceUnknown);
        };
        if least.0 == 0 {
            return Ok(true);
        }
        if let Some(stop) = stops
            .iter()
            .find(|s| s.task.as_deref().is_none_or(|t| t == task))
        {
            return refuse(&stop.status);
        }
        match self.ledger.reserve(BudgetScope::task(AREA_AI, task), least) {
            Ok(probe) => {
                let _ = self.ledger.release(probe.id);
                Ok(true)
            }
            Err(error) => {
                let status = cost::reserve::status_for(&error).unwrap_or(AiStatus::BudgetExceeded);
                if let Some(stop) = BudgetStop::of(&error, &status) {
                    stops.push(stop);
                }
                refuse(&status)
            }
        }
    }

    /// Ursprung eines eigenen Endpunkts bzw. von Ollamas Cloud für den Einwilligungsschlüssel (AI-018).
    fn origin_of(&self, route: &Route) -> Option<String> {
        cloud::origin_of(&route.plan.model).or_else(|| {
            self.adapters
                .custom(route.provider())
                .and_then(|a| a.origin())
        })
    }

    /// Decken Option und Einwilligung für dieses Bündel auch Bilder fremder Hosts (`external_image`)? Nur dann darf sein
    /// Bild auf einen fremden Host weiterleiten (AI-018, AI-026).
    fn may_go_foreign(&self, plan: &Plan, bundle: &Bundle) -> bool {
        if !self
            .options
            .images
            .as_ref()
            .is_some_and(|i| i.include_external)
        {
            return false;
        }
        let route = self.route_of(plan, bundle);
        let mut key = bundle
            .prepared
            .consent_key(route.provider(), route.task.as_str())
            .with_origin(self.origin_of(&route));
        key.fields.insert(InputField::ExternalImage);
        self.consent.check(&key).is_granted()
    }

    /// Teilt eine Gruppe, deren Bündel verschieden weit eingewilligt sind (mehrere Anbieter bzw. Aufgaben): zuerst die
    /// Bündel mit Einwilligung für fremde Hosts, der Rest als eigene Gruppe mit eigenem Abruf. So erhält kein Anbieter ein
    /// Bild von einem fremden Host, für den seine Einwilligung fehlt.
    fn split_by_external_consent(
        &self,
        plan: &Plan,
        group: Vec<Bundle>,
    ) -> (Vec<Bundle>, bool, Option<Vec<Bundle>>) {
        let (foreign, own): (Vec<_>, Vec<_>) = group
            .into_iter()
            .partition(|b| self.may_go_foreign(plan, b));
        match (foreign.is_empty(), own.is_empty()) {
            (true, _) => (own, false, None),
            (false, true) => (foreign, true, None),
            (false, false) => (foreign, true, Some(own)),
        }
    }

    /// Beginnt den Abruf des Bildes einer Gruppe; `None`, wenn kein Eintrag das Bild braucht.
    fn start_load(
        &self,
        plan: &Plan,
        group: Vec<Bundle>,
        foreign_redirects: bool,
        decoding: &Arc<Mutex<()>>,
        stops: &mut Vec<BudgetStop>,
    ) -> Result<Option<Loading<'a>>, StoreError> {
        let mut bundles = Vec::new();
        for b in group {
            if self.may_load(plan, &b, stops)? {
                bundles.push(b);
            }
        }
        let loader = self.options.images.as_ref().and_then(|i| i.loader.clone());
        let (Some(loader), Some(url)) = (
            loader,
            bundles
                .first()
                .and_then(|b| b.image.as_ref())
                .map(|i| i.url.clone()),
        ) else {
            return Ok(None);
        };
        let limits = ProviderLimitsFile::bundled().ok();
        let providers: BTreeMap<String, u64> = bundles
            .iter()
            .map(|b| {
                let provider = self.route_of(plan, b).provider().to_string();
                let max = limits.as_ref().map_or(
                    crate::catalog::limits::DEFAULT_MAX_IMAGE_BASE64_BYTES,
                    |l| l.max_image_base64(&provider),
                );
                (provider, max)
            })
            .collect();
        let decoding = decoding.clone();
        Ok(Some(Box::pin(async move {
            let result = match loader.lease(&url, foreign_redirects).await {
                Err(e) => Err(e),
                Ok(lease) => {
                    let (bytes, hold) = (lease.bytes, Hold(lease.hold));
                    let size = bytes.0.len() as u64;
                    let ready = tokio::task::spawn_blocking(move || {
                        let _one = decoding.lock().unwrap_or_else(|p| p.into_inner());
                        providers
                            .into_iter()
                            .map(|(p, max)| {
                                let r = prepare_for_provider(&bytes.0, &p, max);
                                (p, r)
                            })
                            .collect::<HashMap<_, _>>()
                    })
                    .await
                    // Ein Absturz des Dekoders gilt als nicht dekodierbar.
                    .unwrap_or_default();
                    Ok((Arc::new(LiveImage { ready, _hold: hold }), size))
                }
            };
            LoadedGroup { bundles, result }
        })))
    }

    /// Übernimmt einen beendeten Bildabruf: sendefähige Bündel an den Anfang der Warteschlange, sonst der Status.
    fn accept_image(
        &self,
        plan: &Plan,
        group: LoadedGroup,
        queue: &mut VecDeque<Bundle>,
        report: &mut RunReport,
    ) -> Result<Option<Weak<LiveImage>>, StoreError> {
        let (image, size) = match group.result {
            Ok(v) => v,
            Err(error) => {
                let status = if error == ImageLoadError::TooLarge {
                    AiStatus::SkippedImageTooLarge
                } else {
                    report.images.unavailable += 1;
                    AiStatus::SkippedImageUnavailable
                };
                let rows: Vec<AnswerRow> = group
                    .bundles
                    .iter()
                    .flat_map(|b| b.entries.iter())
                    .map(|(e, _)| self.status_row(e, &status))
                    .collect();
                self.note_skipped(plan, &rows);
                answers::upsert_with_details(self.conn, &rows, error.detail().as_deref())?;
                return Ok(None);
            }
        };
        report.images.loaded += 1;
        report.images.bytes = report.images.bytes.saturating_add(size);
        for mut b in group.bundles.into_iter().rev() {
            let route = self.route_of(plan, &b);
            match image.ready.get(route.provider()) {
                Some(Ok(_)) => {
                    if let Some(i) = &mut b.image {
                        i.live = Some(image.clone());
                    }
                    queue.push_front(b);
                }
                other => {
                    let status = match other {
                        Some(Err(s)) => s.clone(),
                        _ => AiStatus::SkippedUnsupportedFormat,
                    };
                    // Das Modell steht dabei, damit ein Lauf mit einem anderen Modell den Eintrag wieder aufnimmt.
                    let rows: Vec<AnswerRow> = b
                        .entries
                        .iter()
                        .map(|(e, _)| AnswerRow {
                            model: Some(route.model_id().to_string()),
                            ..self.status_row(e, &status)
                        })
                        .collect();
                    self.note_skipped(plan, &rows);
                    answers::upsert_all(self.conn, &rows)?;
                }
            }
        }
        Ok(Some(Arc::downgrade(&image)))
    }

    /// Setzt das geladene Bild in die Eingabe ein und bildet die Cache-Schlüssel über die gesendeten Bytes (AI-015).
    fn attach_image(&self, route: &Route, bundle: &mut Bundle) {
        let Some(ready) = bundle
            .image
            .as_ref()
            .and_then(|i| i.live.as_ref())
            .and_then(|l| l.ready.get(route.provider()))
            .and_then(|r| r.as_ref().ok())
        else {
            return;
        };
        bundle.prepared.values.insert(
            InputField::Image,
            FieldValue::Image {
                media_type: ready.media_type.to_string(),
                base64: crate::adapters::openai_responses::image::encode_base64(&ready.bytes),
            },
        );
        let hash = input_hash(&bundle.prepared.inputs());
        for (entry, key) in &mut bundle.entries {
            *key = self.cache_key(entry, route, &hash);
        }
    }

    /// Bild-Tokens eines Bündels für Schätzung und Reservierung: nach dem Laden mit den Maßen des gesendeten Bildes.
    fn bundle_image_tokens(&self, route: &Route, bundle: &Bundle) -> u64 {
        match &bundle.image {
            Some(i) => {
                let sent = i
                    .live
                    .as_ref()
                    .and_then(|l| l.ready.get(route.provider()))
                    .and_then(|r| r.as_ref().ok())
                    .map(|r| r.dimensions);
                let dims = sent
                    .or(i.known.dimensions)
                    .unwrap_or(UNKNOWN_IMAGE_DIMENSIONS);
                self.image_tokens(route, dims).0
            }
            None => self
                .basis(route)
                .as_ref()
                .and_then(|b| b.as_basis().estimate_rates(0))
                .map_or(0, |r| r.image_token_estimate),
        }
    }

    /// Kontingent- und Erreichbarkeitssperren gelten je KI-Lauf (AI-020, Entscheidung 27.11.2026): Die Sperren liegen
    /// in den Adapter-Instanzen (K01–K03); ein neuer Lauf mit wiederverwendeten Adaptern beginnt ohne alte Sperre.
    /// Laufen zwei Läufe gleichzeitig mit denselben Adaptern, teilen sie sich die Sperre (Auslegung, Bericht d01).
    fn reset_run_latches(&self) {
        if let Some(a) = self.adapters.anthropic {
            a.quota().reset();
        }
        if let Some(a) = self.adapters.openrouter {
            a.quota().reset();
        }
        if let Some(a) = self.adapters.gemini {
            a.quota().reset();
        }
        if let Some(a) = self.adapters.ollama {
            a.unreachable().reset();
        }
        for a in self.adapters.custom {
            a.reset_run();
        }
        if let Some(d) = self.adapters.decisions {
            d.http().account().clear_quota_stop();
        }
        if let Some(r) = self.adapters.responses {
            r.http().account().clear_quota_stop();
        }
    }

    fn quota_blocked(&self, provider: &str) -> bool {
        match provider {
            "anthropic" => self
                .adapters
                .anthropic
                .is_some_and(|a| a.quota().is_tripped()),
            "openrouter" => self
                .adapters
                .openrouter
                .is_some_and(|a| a.quota().is_tripped()),
            "gemini" => self.adapters.gemini.is_some_and(|a| a.quota().is_tripped()),
            "openai" => self
                .adapters
                .decisions
                .map(|d| d.http().account().quota_stop().is_some())
                .or_else(|| {
                    self.adapters
                        .responses
                        .map(|r| r.http().account().quota_stop().is_some())
                })
                .unwrap_or(false),
            _ => self
                .adapters
                .custom(provider)
                .is_some_and(|a| a.quota().is_tripped()),
        }
    }

    /// Kontoablehnung des Anbieters in diesem Lauf (K4-54 (a)); die Sperre liegt wie die Kontingentsperre in den
    /// Adapter-Instanzen des Laufs und wird mit ihr zurückgesetzt ([`Self::reset_run_latches`]).
    fn rejection(&self, provider: &str) -> Option<crate::adapters::shared::Rejection> {
        match provider {
            "anthropic" => self.adapters.anthropic.and_then(|a| a.quota().rejection()),
            "openrouter" => self.adapters.openrouter.and_then(|a| a.quota().rejection()),
            "gemini" => self.adapters.gemini.and_then(|a| a.quota().rejection()),
            "openai" => self
                .adapters
                .decisions
                .and_then(|d| d.http().account().rejection())
                .or_else(|| {
                    self.adapters
                        .responses
                        .and_then(|r| r.http().account().rejection())
                }),
            _ => self
                .adapters
                .custom(provider)
                .and_then(|a| a.quota().rejection()),
        }
    }

    /// Cache-Treffer eines Bündels schreiben (Status, Antwort, Protokollzeile ohne Request); im Bündel bleiben die
    /// Einträge ohne Treffer.
    fn serve_cached(&self, route: &Route, bundle: &mut Bundle) -> Result<(), StoreError> {
        let cache = ResultCache::new(self.conn, self.options.cache);
        let mut remaining = Vec::new();
        for (entry, key) in std::mem::take(&mut bundle.entries) {
            match cache.lookup(&key)? {
                Lookup::Hit { status, mut result } => {
                    let ctx = self.log_context(
                        &Bundle {
                            entries: vec![(entry.clone(), key.clone())],
                            ..bundle.clone()
                        },
                        route,
                        0,
                    );
                    let record = cache_hit_record(&ctx, PriceSource::Table, 0);
                    let mut row = self.status_row(&entry, &status);
                    row.source = Some(route.source().to_string());
                    row.model = Some(route.model_id().to_string());
                    row.raw_confidence = result
                        .as_object_mut()
                        .and_then(|m| m.remove("raw_confidence"))
                        .and_then(|v| v.as_f64());
                    row.answer_json =
                        (!result.is_null()).then(|| crate::cache::canonical_json(&result));
                    self.commit(&[(record, RequestDetails::default())], &[row], &[])?;
                }
                Lookup::Miss => remaining.push((entry, key)),
            }
        }
        bundle.entries = remaining;
        Ok(())
    }

    /// Request eines Bündels mit geschätzten Eingabe- und Ausgabe-Tokens und Bildzahl (Grundlage der Reservierung).
    /// `image_estimate`: Tokens je Bild ([`Self::bundle_image_tokens`]).
    fn build_request(
        &self,
        route: &Route,
        bundle: &Bundle,
        image_estimate: u64,
    ) -> (Request, u64, Option<u64>, u64) {
        // Request zusammenstellen.
        let defs: Vec<&QuestionDef> = bundle.entries.iter().map(|(e, _)| &e.instance).collect();
        let decisions = route.path() == ExecutionPath::DecisionsApi;
        let wires: Vec<Value> = defs.iter().map(|d| d.wire_json()).collect();
        let weight = crate::catalog::reasoning::request_weight(&wires);
        let images = image_count(bundle);
        let text_chars = cost::tokens::char_count(&bundle.prepared.values.text_block());
        let mut request = Request {
            model: route.plan.model.clone(),
            required: route.task.required_capabilities(
                Endpoint::parse(&route.plan.model.endpoint).unwrap_or(Endpoint::Messages),
            ),
            input: bundle.prepared.inputs(),
            instructions: String::new(),
            questions: wires.clone(),
            response_schema: None,
            max_tokens: None,
            temperature: None,
            effort: None,
            reasoning: Default::default(),
        };
        let (estimated_input_tokens, estimated_output_tokens) = if decisions {
            let chars: Vec<u64> = wires.iter().map(cost::question_text_chars).collect();
            (
                cost::decisions_input_tokens(
                    text_chars,
                    images,
                    image_estimate,
                    &chars,
                    cost::decisions::bundled_question_overhead(),
                ),
                None,
            )
        } else {
            route.plan.apply_to(&mut request, Some(weight));
            request.instructions = fallback::instructions(&defs);
            request.response_schema = Some(fallback::bundle_schema(&defs));
            let overhead = ProviderLimitsFile::bundled().ok().map_or(0, |l| {
                Endpoint::parse(&route.plan.model.endpoint).map_or(0, |e| {
                    l.schema_overhead(route.provider(), e, route.model_id())
                })
            });
            let answer = route
                .plan
                .answer_tokens
                .map_or(crate::catalog::decision_answer_tokens(weight), |a| {
                    a.tokens(Some(weight))
                });
            (
                cost::tokens::estimate_input_tokens(
                    text_chars,
                    images,
                    image_estimate,
                    cost::tokens::text_tokens(cost::tokens::char_count(&request.instructions))
                        .saturating_add(overhead),
                ),
                Some(cost::raw_output_tokens(
                    answer,
                    route.plan.reasoning.effective,
                )),
            )
        };
        (
            request,
            estimated_input_tokens,
            estimated_output_tokens,
            images,
        )
    }

    /// Reservierung, die das Bündel vor dem Senden bräuchte (AI-013); `None` bei unbekanntem Preis.
    fn reservation_amount(
        &self,
        route: &Route,
        bundle: &Bundle,
        image_estimate: u64,
    ) -> Option<MicroUsd> {
        let (request, estimated_input_tokens, _, images) =
            self.build_request(route, bundle, image_estimate);
        let basis = self.basis(route)?;
        cost::reservation_for(
            basis.as_basis(),
            estimated_input_tokens,
            request.max_tokens.unwrap_or(0),
            images,
            false,
        )
    }

    /// Vor dem Senden: Cache, Kontingentsperre, Reservierung. `None` = nichts zu senden.
    fn prepare(
        &self,
        plan: &Plan,
        mut bundle: Bundle,
        queue: &mut VecDeque<Bundle>,
        stops: &mut Vec<BudgetStop>,
    ) -> Result<Option<Prepared<'a>>, StoreError> {
        let route = self.route_of(plan, &bundle);
        self.attach_image(&route, &mut bundle);
        self.serve_cached(&route, &mut bundle)?;
        if bundle.entries.is_empty() {
            return Ok(None);
        }
        if self.quota_blocked(route.provider()) {
            self.write_status(plan, &bundle.entries, &AiStatus::QuotaExceeded)?;
            return Ok(None);
        }
        // K4-54 (a): Kontoablehnung (HTTP 401) – wie die Kontingentsperre ohne Request und ohne Protokollzeile.
        if let Some(rejection) = self.rejection(route.provider()) {
            self.write_status(plan, &bundle.entries, &rejection.status())?;
            return Ok(None);
        }
        // AI-013, Nachtrag 22.12.2026: Obergrenze der Requests ohne Preis je Lauf.
        if self
            .adapters
            .custom(route.provider())
            .is_some_and(|a| a.unpriced_exhausted(route.model_id()))
        {
            self.write_status(plan, &bundle.entries, &AiStatus::BudgetExceeded)?;
            return Ok(None);
        }
        let (request, estimated_input_tokens, estimated_output_tokens, images) =
            self.build_request(&route, &bundle, self.bundle_image_tokens(&route, &bundle));
        let basis = self.basis(&route);
        // Reservierung unmittelbar vor dem Senden (AI-013).
        let Some(basis) = basis else {
            // Preis unbekannt: nicht ausführbar (AI-012 „Price unknown“; AI-020, Nachtrag 26.11.2026).
            self.write_status(plan, &bundle.entries, &AiStatus::SkippedPriceUnknown)?;
            return Ok(None);
        };
        let Some(amount) = cost::reservation_for(
            basis.as_basis(),
            estimated_input_tokens,
            request.max_tokens.unwrap_or(0),
            images,
            false,
        ) else {
            self.write_status(plan, &bundle.entries, &AiStatus::SkippedPriceUnknown)?;
            return Ok(None);
        };
        let reservation = match self
            .ledger
            .reserve(BudgetScope::task(AREA_AI, route.task.as_str()), amount)
        {
            Ok(r) => (r.id, amount),
            Err(error) => {
                let status = cost::reserve::status_for(&error).unwrap_or(AiStatus::BudgetExceeded);
                self.write_status(plan, &bundle.entries, &status)?;
                // Crawl-Budget, „KI gesamt“ oder Sperre: alle offenen KI-Einträge; Teilbudget: die der Aufgabe.
                // Entscheidung K4-60 (a): Cache-Treffer und Einträge mit Reservierung 0 (lokaler Anbieter, Preis 0)
                // laufen weiter; `Budget exceeded` bekommen nur offene Einträge mit Reservierung > 0.
                let all = cost::reserve::stops_all_ai_entries(&error);
                let task = cost::reserve::exhausted_task(&error).map(str::to_string);
                stops.extend(BudgetStop::of(&error, &status));
                if all || task.is_some() {
                    let mut kept = VecDeque::new();
                    for mut b in queue.drain(..) {
                        let route = self.route_of(plan, &b);
                        if !all && task.as_deref() != Some(route.task.as_str()) {
                            kept.push_back(b);
                            continue;
                        }
                        self.attach_image(&route, &mut b);
                        self.serve_cached(&route, &mut b)?;
                        if b.entries.is_empty() {
                            continue;
                        }
                        let image_tokens = self.bundle_image_tokens(&route, &b);
                        if self
                            .reservation_amount(&route, &b, image_tokens)
                            .is_some_and(|m| m.0 > 0)
                        {
                            self.write_status(plan, &b.entries, &status)?;
                        } else {
                            kept.push_back(b);
                        }
                    }
                    *queue = kept;
                }
                return Ok(None);
            }
        };
        let ctx = self.send_ctx();
        let task = route.task.as_str().to_string();
        let schema = request.response_schema.clone();
        let repair_budget = RepairBudget {
            ledger: self.ledger,
            task: task.clone(),
            basis,
            estimated_input_tokens,
            max_tokens: request.max_tokens.unwrap_or(0),
            images,
            held: Mutex::default(),
        };
        let future: InFlight<'a> = Box::pin(async move {
            let wire = WireProvider {
                ctx,
                provider: request.model.provider.clone(),
                defs: bundle
                    .entries
                    .iter()
                    .map(|(e, _)| e.instance.clone())
                    .collect(),
                estimated_input_tokens,
                schema,
                repair_budget,
                slot: Mutex::new(None),
            };
            let guarded = policy::guard::execute(
                ctx.switch,
                ctx.consent,
                &task,
                &bundle.prepared,
                &wire,
                request,
            )
            .await;
            let repairs = wire.repair_budget.take();
            let wire = wire.slot.into_inner().unwrap_or_else(|p| p.into_inner());
            Done {
                repairs,
                bundle,
                reservation: Some(reservation),
                guarded,
                wire,
                estimated_input_tokens,
                estimated_output_tokens,
            }
        });
        Ok(Some(Prepared {
            future,
            reservation: Some(reservation),
        }))
    }

    /// Verarbeitet eine Antwort atomar und rechnet die Reservierung ab.
    fn finish(&self, plan: &Plan, done: Done, report: &mut RunReport) -> Result<(), StoreError> {
        let route = self.route_of(plan, &done.bundle);
        let release = |r: Option<(ReservationId, MicroUsd)>| {
            if let Some((id, _)) = r {
                let _ = self.ledger.release(id);
            }
        };
        let wire = match (&done.guarded.outcome, done.wire) {
            (Outcome::Completed(_), Some(wire)) => wire,
            (outcome, _) => {
                release(done.reservation);
                done.repairs.iter().for_each(|r| release(Some(*r)));
                let status = match outcome {
                    Outcome::Disabled => AiStatus::Pending,
                    Outcome::Status(s) => s.clone(),
                    Outcome::ProviderFailure(e) => e.status().unwrap_or(AiStatus::ConnectionFailed),
                    Outcome::Completed(_) => AiStatus::InvalidOutput,
                };
                return self.write_status(plan, &done.bundle.entries, &status);
            }
        };
        let basis = self.basis(&route);
        let ctx = self.log_context(&done.bundle, &route, done.guarded.redactions);
        let images = u32::try_from(done.bundle.prepared.values.images().len()).unwrap_or(u32::MAX);
        // Je gesendetem Request eine Reservierung: der erste, dann die Reparaturversuche.
        let holds: Vec<_> = done.reservation.into_iter().chain(done.repairs).collect();
        let reserved = |i: usize| holds.get(i).map_or(MicroUsd(0), |r| r.1);
        let mut costs: Vec<Option<MicroUsd>> = vec![None; holds.len()];
        let mut rows: Vec<(RequestRecord, RequestDetails)> = Vec::new();
        // AI-033: eine Antwort des Decisions-Wegs wurde normiert → Spalte `normalized` der Protokollzeile.
        let mut any_normalized = false;
        let mut answer_rows = Vec::new();
        let mut cache_rows = Vec::new();
        let created = (self.now)();
        let source = route.source().to_string();
        let model = route.model_id().to_string();
        let mut add_answer = |entry: &Entry,
                              key: &CacheKey,
                              status: AiStatus,
                              answer: Option<Value>,
                              raw_confidence: Option<f64>| {
            let mut row = self.status_row(entry, &status);
            if status == AiStatus::Pending {
                // Durch Pause bzw. Stopp unterbrochen: offen wie ein nicht begonnener Eintrag (AI-020).
                answer_rows.push(row);
                return;
            }
            row.source = Some(source.clone());
            row.model = Some(model.clone());
            row.raw_confidence = raw_confidence;
            row.answer_json = answer.as_ref().map(crate::cache::canonical_json);
            if matches!(status, AiStatus::Success | AiStatus::Refusal)
                && self.options.cache.use_cache
            {
                let input = key.input();
                let mut result = answer.clone().unwrap_or(Value::Null);
                if let (Some(c), Value::Object(map)) = (raw_confidence, &mut result) {
                    map.insert("raw_confidence".into(), json!(c));
                }
                cache_rows.push(CacheRow {
                    cache_key: key.as_str().to_string(),
                    provider: input.provider.clone(),
                    model: input.model.clone(),
                    endpoint: input.endpoint.clone(),
                    definition_id: input.definition_id.clone(),
                    definition_version: input.definition_version.clone(),
                    input_hash: input.input_hash.clone(),
                    params_hash: key.params_hash().to_string(),
                    result_json: crate::cache::canonical_json(&result),
                    status: if status == AiStatus::Success {
                        "Success"
                    } else {
                        "Refusal"
                    }
                    .into(),
                    created_at: created.to_db(),
                });
            }
            answer_rows.push(row);
        };
        match wire {
            Wire::Decisions { meta, reply } => {
                let status = match reply.as_ref() {
                    Ok(r) if r.readable => AiStatus::Success,
                    Ok(_) => AiStatus::InvalidOutput,
                    Err(e) => e.log_status(),
                };
                let mut mismatch = false;
                match *reply {
                    Ok(r) => {
                        for ((entry, key), result) in done.bundle.entries.iter().zip(r.results) {
                            match result {
                                QuestionResult::Answered(mut a) => {
                                    mismatch |= a.confidence_mismatch();
                                    let normalized = fallback::normalize_decisions(&mut a);
                                    any_normalized |= normalized;
                                    let raw = a.confidence_raw().or(a.confidence()).or(match &a {
                                        DecisionAnswer::Predicate { probability } => {
                                            Some(*probability)
                                        }
                                        _ => None,
                                    });
                                    add_answer(
                                        entry,
                                        key,
                                        AiStatus::Success,
                                        Some(answer_value(&a, normalized)),
                                        raw,
                                    );
                                }
                                QuestionResult::Refusal { reason } => add_answer(
                                    entry,
                                    key,
                                    AiStatus::Refusal,
                                    Some(json!({"refusal_reason": reason})),
                                    None,
                                ),
                                other => add_answer(entry, key, other.status(), None, None),
                            }
                        }
                    }
                    Err(e) => {
                        for (entry, key) in &done.bundle.entries {
                            add_answer(entry, key, e.status.clone(), None, None);
                        }
                    }
                }
                if meta.attempts > 0 {
                    let mut outcome =
                        meta.request_outcome(status, done.estimated_input_tokens, 0, images);
                    outcome.confidence_mismatch = mismatch;
                    let rates = basis
                        .as_ref()
                        .and_then(|b| b.as_basis().actual_rates(done.estimated_input_tokens))
                        .map(|r| decisions_billing_rates(&r))
                        .unwrap_or_else(crate::adapters::ollama::rates);
                    let row = detailed_request_record(
                        &ctx,
                        &rates,
                        reserved(0),
                        &outcome,
                        &OutcomeDetails::default(),
                    );
                    if let Some(cost) = costs.first_mut() {
                        *cost = Some(row.record.cost);
                    }
                    rows.push((row.record, row.details));
                }
            }
            Wire::Structured { requests, outcome } => {
                let defs: Vec<&QuestionDef> = done
                    .bundle
                    .entries
                    .iter()
                    .map(|(e, _)| &e.instance)
                    .collect();
                match &outcome {
                    StructuredOutcome::Valid(value) => {
                        for ((entry, key), result) in done
                            .bundle
                            .entries
                            .iter()
                            .zip(fallback::split_bundle(&defs, value))
                        {
                            match result {
                                FallbackResult::Answered { answer, normalized } => {
                                    let raw = answer.confidence().or(match &answer {
                                        DecisionAnswer::Predicate { probability } => {
                                            Some(*probability)
                                        }
                                        _ => None,
                                    });
                                    add_answer(
                                        entry,
                                        key,
                                        AiStatus::Success,
                                        Some(answer_value(&answer, normalized)),
                                        raw,
                                    )
                                }
                                FallbackResult::Abstained => add_answer(
                                    entry,
                                    key,
                                    AiStatus::Refusal,
                                    Some(json!({"refusal_reason": fallback::ABSTAIN_REASON})),
                                    None,
                                ),
                                FallbackResult::Invalid(_) => {
                                    add_answer(entry, key, AiStatus::InvalidOutput, None, None)
                                }
                            }
                        }
                    }
                    StructuredOutcome::Refusal => {
                        let reason = requests.last().and_then(|r| r.meta.refusal_reason.clone());
                        for (entry, key) in &done.bundle.entries {
                            add_answer(
                                entry,
                                key,
                                AiStatus::Refusal,
                                Some(json!({"refusal_reason": reason})),
                                None,
                            );
                        }
                    }
                    StructuredOutcome::InvalidOutput { .. } => {
                        for (entry, key) in &done.bundle.entries {
                            add_answer(entry, key, AiStatus::InvalidOutput, None, None);
                        }
                    }
                    StructuredOutcome::Failed(_) => {
                        let status = match requests.last() {
                            Some(r) if r.interrupted => AiStatus::Pending,
                            last => last
                                .and_then(|r| r.final_status.clone())
                                .unwrap_or(AiStatus::ConnectionFailed),
                        };
                        for (entry, key) in &done.bundle.entries {
                            add_answer(entry, key, status.clone(), None, None);
                        }
                    }
                }
                let last = requests.len().saturating_sub(1);
                for (i, sent) in requests.iter().enumerate() {
                    if sent.meta.attempts == 0 {
                        continue;
                    }
                    let status = if let Some(s) = &sent.final_status {
                        s.clone()
                    } else if sent.validator_error.is_some() {
                        AiStatus::InvalidOutput
                    } else if i == last && matches!(outcome, StructuredOutcome::Refusal) {
                        AiStatus::Refusal
                    } else {
                        AiStatus::Success
                    };
                    let mut outcome = sent
                        .meta
                        .request_outcome(
                            status,
                            done.estimated_input_tokens,
                            done.estimated_output_tokens.unwrap_or(0),
                            images,
                        )
                        .with_reported_cost(sent.reported_cost);
                    // AI-021: der Validator-Fehler steht im Protokoll (Spalte `Error Message`).
                    if let Some(error) = &sent.validator_error {
                        outcome.error_message = Some(format!("schema violation: {error}"));
                    }
                    let input_tokens = sent
                        .meta
                        .usage
                        .as_ref()
                        .and_then(|u| u.input_tokens)
                        .unwrap_or(done.estimated_input_tokens);
                    let rates = basis
                        .as_ref()
                        .and_then(|b| b.as_basis().actual_rates(input_tokens))
                        .unwrap_or_else(crate::adapters::ollama::rates);
                    let row = detailed_request_record(
                        &ctx,
                        &rates,
                        reserved(i),
                        &outcome,
                        &OutcomeDetails {
                            reasoning: Some(route.plan.reasoning.effective),
                            reported_cost: sent.reported_cost,
                            estimated_output_tokens: done.estimated_output_tokens,
                        },
                    );
                    if let Some(cost) = costs.get_mut(i) {
                        *cost = Some(row.record.cost);
                    }
                    rows.push((row.record, row.details));
                }
            }
        }
        let logged = rows.len() as u64;
        let saved = self.commit_marked(&rows, &answer_rows, &cache_rows, any_normalized);
        // Auch eine nicht gespeicherte Antwort ist bezahlt und zählt zum Budget (AI-013, Klarstellung 23.12.2026).
        if logged > 0 {
            self.limiter.note_save(saved.is_ok());
        }
        for (hold, cost) in holds.iter().zip(costs) {
            match cost {
                Some(cost) => {
                    let _ = self.ledger.settle(hold.0, cost);
                }
                None => release(Some(*hold)),
            }
        }
        match saved {
            Ok(_) => report.requests_logged += logged,
            // Die Einträge bleiben `Pending` (AI-020).
            Err(e) => report.commit_errors.push(e.to_string()),
        }
        Ok(())
    }
}

/// `answer_json` eines Ergebnisses: die Antwort (gleiche Form auf beiden Wegen, AI-034) und bei Normierung
/// `"normalized": true` (AI-033).
fn answer_value(answer: &DecisionAnswer, normalized: bool) -> Value {
    let mut v = serde_json::to_value(answer).unwrap_or(Value::Null);
    if normalized {
        if let Value::Object(map) = &mut v {
            map.insert("normalized".into(), Value::Bool(true));
        }
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Adapterseite: ein `AiProvider`, den `policy::guard::execute` aufruft; er führt den Request mit allen Versuchen über
// den Limiter aus und legt die Protokolldaten in `slot` ab.

struct WireProvider<'a> {
    ctx: SendCtx<'a>,
    /// Anbieter des Requests (der Guard prüft ihn gegen `request.model.provider`).
    provider: String,
    defs: Vec<QuestionDef>,
    estimated_input_tokens: u64,
    schema: Option<Value>,
    repair_budget: RepairBudget<'a>,
    slot: Mutex<Option<Wire>>,
}

fn decision_input(parts: &[Input]) -> Result<DecisionInput, AiStatus> {
    let mut out = Vec::new();
    for part in parts {
        match part {
            Input::Text { text } => out.push(InputPart::Text(text.clone())),
            Input::Image { media_type, base64 } => out.push(InputPart::Image(
                from_base64(media_type, base64).map_err(|e| e.status())?,
            )),
        }
    }
    Ok(DecisionInput::from_parts(out))
}

/// Fehlerform eines Schritts im Ersatzweg.
struct StructFail {
    sent: SentRequest,
}

fn breaker_effect(reply: &AdapterReply) -> BreakerEffect {
    if reply.is_refusal() || reply.is_output_limit() {
        BreakerEffect::Neutral
    } else {
        BreakerEffect::Reset
    }
}

impl WireProvider<'_> {
    async fn decisions(&self, d: &OpenAiDecisions, request: &Request) -> Wire {
        let limiter = self.ctx.limiter;
        let questions: Vec<Question> = self.defs.iter().map(QuestionDef::to_wire).collect();
        let input = match decision_input(&request.input) {
            Ok(input) => input,
            Err(status) => {
                return Wire::Decisions {
                    meta: Box::default(),
                    reply: Box::new(Err(FinalError {
                        error: ProviderError::InvalidOutput,
                        status,
                        http_status: None,
                        error_code: None,
                        message: String::new(),
                        provider_request_id: None,
                    })),
                }
            }
        };
        let spec = RequestSpec::new(
            d_provider(),
            request.model.id.clone(),
            self.estimated_input_tokens,
        );
        let exec = limiter
            .run_classified(
                &spec,
                |_| d.send(&request.model.id, &input, &questions, Some(limiter)),
                |reply: &DecisionsReply| {
                    if reply.readable {
                        BreakerEffect::Reset
                    } else {
                        BreakerEffect::Neutral
                    }
                },
            )
            .await;
        let meta = RequestMeta::from_execution(
            &exec,
            exec.result.as_ref().ok().map(|r| {
                (
                    r.http_status,
                    r.usage.clone(),
                    r.provider_request_id.clone(),
                )
            }),
        );
        Wire::Decisions {
            meta: Box::new(meta),
            reply: Box::new(exec.result),
        }
    }

    async fn structured(&self, request: &Request) -> Wire {
        let limiter = self.ctx.limiter;
        let Some(schema) = self
            .schema
            .clone()
            .and_then(|s| ResponseSchema::new(s).ok())
        else {
            return Wire::Structured {
                requests: Vec::new(),
                outcome: StructuredOutcome::InvalidOutput {
                    validator_error: "schema".into(),
                },
            };
        };
        let est = self.estimated_input_tokens;
        let a = self.ctx.adapters;
        let provider = request.model.provider.clone();
        if provider == crate::adapters::openai_responses::PROVIDER_ID {
            let Some(responses) = a.responses else {
                return missing_adapter();
            };
            let run = responses
                .run_structured_gated(limiter, request, &schema, self.ctx.repairs, est, |repair| {
                    self.repair_budget.reserve(repair)
                })
                .await;
            let mut requests: Vec<SentRequest> = run
                .requests
                .into_iter()
                .map(|r| SentRequest {
                    meta: r.meta,
                    reported_cost: None,
                    validator_error: r.validator_error,
                    final_status: None,
                    interrupted: false,
                })
                .collect();
            let outcome = match run.outcome {
                StructuredOutcome::Failed(f) => {
                    requests.push(SentRequest {
                        meta: f.meta,
                        reported_cost: None,
                        validator_error: None,
                        final_status: Some(f.error.log_status()),
                        interrupted: f.error.is_interrupted(),
                    });
                    StructuredOutcome::Failed(f.error.message)
                }
                StructuredOutcome::Valid(v) => StructuredOutcome::Valid(v),
                StructuredOutcome::Refusal => StructuredOutcome::Refusal,
                StructuredOutcome::InvalidOutput { validator_error } => {
                    StructuredOutcome::InvalidOutput { validator_error }
                }
            };
            return Wire::Structured { requests, outcome };
        }
        let redact = |text: String| a.redact(&provider, text);
        let run = run_with_repair_redacted(&schema, self.ctx.repairs, redact, |repair| {
            let request = request.clone();
            let provider = provider.clone();
            async move {
                if let Some(Err(status)) = repair.as_ref().map(|r| self.repair_budget.reserve(r)) {
                    return Err(StructFail {
                        sent: SentRequest {
                            final_status: Some(status),
                            ..missing_sent()
                        },
                    });
                }
                let spec = RequestSpec::new(provider.clone(), request.model.id.clone(), est);
                let exec = match provider.as_str() {
                    "anthropic" => match a.anthropic {
                        Some(adapter) => {
                            limiter
                                .run_classified(
                                    &spec,
                                    |_| adapter.send(&request, repair.as_ref()),
                                    breaker_effect,
                                )
                                .await
                        }
                        None => {
                            return Err(StructFail {
                                sent: missing_sent(),
                            })
                        }
                    },
                    "openrouter" => match a.openrouter {
                        Some(adapter) => {
                            limiter
                                .run_classified(
                                    &spec,
                                    |_| adapter.send(&request, repair.as_ref()),
                                    breaker_effect,
                                )
                                .await
                        }
                        None => {
                            return Err(StructFail {
                                sent: missing_sent(),
                            })
                        }
                    },
                    "gemini" => match a.gemini {
                        Some(adapter) => {
                            limiter
                                .run_classified(
                                    &spec,
                                    |_| adapter.send(&request, repair.as_ref()),
                                    breaker_effect,
                                )
                                .await
                        }
                        None => {
                            return Err(StructFail {
                                sent: missing_sent(),
                            })
                        }
                    },
                    "ollama" => match a.ollama {
                        Some(adapter) => adapter.run(limiter, &request, repair.as_ref(), est).await,
                        None => {
                            return Err(StructFail {
                                sent: missing_sent(),
                            })
                        }
                    },
                    other => match a.custom(other) {
                        Some(adapter) => {
                            limiter
                                .run_classified(
                                    &spec,
                                    |_| adapter.send(&request, repair.as_ref()),
                                    breaker_effect,
                                )
                                .await
                        }
                        None => {
                            return Err(StructFail {
                                sent: missing_sent(),
                            })
                        }
                    },
                };
                let mut meta = RequestMeta::from_execution(
                    &exec,
                    exec.result.as_ref().ok().map(|r| {
                        (
                            r.http_status,
                            Some(r.usage.clone()),
                            r.provider_request_id.clone(),
                        )
                    }),
                );
                match exec.result {
                    Ok(reply) => {
                        meta.refusal_reason = reply.refusal_reason.clone();
                        let reported_cost = reply.reported_cost;
                        match reply.for_repair() {
                            Ok((raw, _)) => Ok((
                                raw,
                                SentRequest {
                                    meta,
                                    reported_cost,
                                    validator_error: None,
                                    final_status: None,
                                    interrupted: false,
                                },
                            )),
                            Err(limit) => Err(StructFail {
                                sent: output_limit_sent(meta, &limit, reported_cost),
                            }),
                        }
                    }
                    Err(error) => Err(StructFail {
                        sent: SentRequest {
                            meta,
                            reported_cost: None,
                            validator_error: None,
                            final_status: Some(error.log_status()),
                            interrupted: error.is_interrupted(),
                        },
                    }),
                }
            }
        })
        .await;
        let mut requests: Vec<SentRequest> = run
            .requests
            .into_iter()
            .map(|r| SentRequest {
                validator_error: r.validator_error,
                ..r.meta
            })
            .collect();
        let outcome = match run.outcome {
            StructuredOutcome::Failed(f) => {
                requests.push(f.sent);
                StructuredOutcome::Failed(String::new())
            }
            StructuredOutcome::Valid(v) => StructuredOutcome::Valid(v),
            StructuredOutcome::Refusal => StructuredOutcome::Refusal,
            StructuredOutcome::InvalidOutput { validator_error } => {
                StructuredOutcome::InvalidOutput { validator_error }
            }
        };
        Wire::Structured { requests, outcome }
    }
}

fn d_provider() -> &'static str {
    crate::adapters::openai_responses::PROVIDER_ID
}

fn missing_sent() -> SentRequest {
    SentRequest {
        meta: RequestMeta::default(),
        reported_cost: None,
        validator_error: None,
        final_status: Some(AiStatus::MissingApiKey),
        interrupted: false,
    }
}

fn missing_adapter() -> Wire {
    Wire::Structured {
        requests: vec![missing_sent()],
        outcome: StructuredOutcome::Failed(String::new()),
    }
}

/// Abbruch an der Ausgabegrenze: Status, `HTTP Status` der Antwort, `Error Code` = Grund, Tokens verbucht.
fn output_limit_sent(
    mut meta: RequestMeta,
    limit: &OutputLimitReached,
    reported_cost: Option<ReportedCost>,
) -> SentRequest {
    meta.error_code = Some(limit.reason.clone());
    meta.error_message = Some(format!("output limit reached ({})", limit.reason));
    meta.http_status = Some(limit.http_status);
    meta.usage = Some(limit.usage.clone());
    meta.response_received = true;
    SentRequest {
        meta,
        reported_cost,
        validator_error: None,
        final_status: Some(AiStatus::OutputLimitReached),
        interrupted: false,
    }
}

impl AiProvider for WireProvider<'_> {
    fn provider_id(&self) -> &str {
        &self.provider
    }

    fn origin(&self) -> Option<String> {
        self.ctx
            .adapters
            .custom(&self.provider)
            .and_then(AiProvider::origin)
    }

    fn models(&self) -> ProviderFuture<'_, Vec<Model>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn execute(&self, request: Request) -> ProviderFuture<'_, Response> {
        Box::pin(async move {
            super::tester::probe::input(&request.input);
            let wire = if request.model.endpoint == crate::adapters::openai_decisions::ENDPOINT {
                match self.ctx.adapters.decisions {
                    Some(d) => self.decisions(d, &request).await,
                    None => Wire::Decisions {
                        meta: Box::default(),
                        reply: Box::new(Err(FinalError {
                            error: ProviderError::MissingApiKey,
                            status: AiStatus::MissingApiKey,
                            http_status: None,
                            error_code: None,
                            message: String::new(),
                            provider_request_id: None,
                        })),
                    },
                }
            } else {
                self.structured(&request).await
            };
            *self.slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(wire);
            Ok(Response {
                content: None,
                usage: Default::default(),
                refusal: false,
                provider_request_id: None,
                duration_ms: 0,
            })
        })
    }
}

/// Fähigkeiten, die ein Request einer Decision-Frage verlangt (für Aufrufer, die eigene Modelle bauen).
pub fn required_capabilities(task: TaskType, endpoint: Endpoint) -> Capabilities {
    task.required_capabilities(endpoint)
}

/// Ob ein Statustext zum Filter „Errors“ bzw. zu „Fehlgeschlagene erneut anfragen“ gehört (AI-020).
pub fn is_error_status(status: &str) -> bool {
    is_failed_status(status)
}

/// Ob ein gespeichertes Ergebnis eine Selbsteinschätzung ist (Filter „Self-reported Probabilities“, AI-034).
pub fn is_self_reported(row: &AnswerRow) -> bool {
    row.source.as_deref() == Some(routing::SOURCE_SELF_REPORTED)
}
