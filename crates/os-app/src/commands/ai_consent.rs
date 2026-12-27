//! Datenflussübersicht und Einwilligung in der Service-Schicht (M4-U01, AI-018; Richtlinie und Region AI-019).
//!
//! Die Einwilligung gilt **je Installation** (Nutzerentscheidung 24.11.2026, Plan M4.md 7): [`FileConsentStore`] legt
//! das `ConsentBook` von `os_ai::policy` als `ai-consent.json` im Einstellungsordner der App ab; [`consent_gate`]
//! liefert das eine, geteilte `ConsentGate` der App (Widerruf wirkt vor dem nächsten Request jedes Workers). Die
//! Ausführung (D01) prüft über dasselbe Gate in `policy::guard::execute`.
//!
//! Commands (Vertrag aus `ai_catalog`):
//! - `ai.consentStatus` (void → JSON [`ConsentView`]): Zeilen der Übersicht „KI-Datenfluss“ für die konfigurierten
//!   Aufgaben des Fensters, die offenen Anfragen des Dialogs „Datenfluss bestätigen“ (fehlende Einwilligung oder neues
//!   Feld), Stand der Schwärzung, Richtlinie und der CSV-Export.
//! - `ai.consentGrant` (JSON → JSON [`ConsentView`]): `{ "grant": [{ "provider", "task", "fields": [..] }] }` bestätigt
//!   die gezeigten Zeilen (mit der Zeile im Protokoll), `{ "revokeProvider": "<anbieter>" }` widerruft je Anbieter.
//!
//! Welche Felder eine Aufgabe sendet, wissen die Fachpakete: Die aktiven Decision-Fragen (Systemfragen der Bibliothek
//! und Profilfragen, AI-030/AI-031) liest dieses Modul selbst über dieselbe Auflösung wie der KI-Lauf
//! ([`profile_question_fields`]); weitere Aufgaben melden ihre Feldmengen über [`register_flow_source`] an.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_ai::catalog::{plan_task, ModelRef, TaskDefaults, TaskSettings, TaskType};
use os_ai::decisions::format::QuestionDef;
use os_ai::decisions::routing::{self, RoutingSetting};
use os_ai::policy::{
    ConsentBook, ConsentGate, ConsentKey, ConsentStore, DataFlowOverview, DataFlowRow, FieldSet,
    InputField, ProviderPolicies, TaskDataFlow, COLUMNS,
};
use os_model::config::{AiAppSettings, AiPolicy, CrawlConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ai_settings::{window_config, ModelLists, AI_019_ENABLED, EU_ENDPOINTS};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, Handler};
use crate::runtime::error::{internal, parse_args, to_json};
use crate::{App, CallCtx};

/// Dateiname des Einwilligungsbuchs im Einstellungsordner (je Installation).
pub const CONSENT_FILE: &str = "ai-consent.json";

/// Standard-Basis-URLs der Anbieter (Konstanten der Adapter).
pub fn default_base_url(provider: &str) -> &'static str {
    match provider {
        "anthropic" => os_ai::adapters::anthropic::DEFAULT_BASE_URL,
        "openai" => os_ai::adapters::openai_responses::client::DEFAULT_BASE_URL,
        "openrouter" => os_ai::adapters::openrouter::DEFAULT_BASE_URL,
        "ollama" => os_ai::adapters::ollama::DEFAULT_BASE_URL,
        "gemini" => os_ai::adapters::gemini::DEFAULT_BASE_URL,
        _ => "",
    }
}

/// Basis-URL und Region eines Anbieters laut App-Einstellungen: eigene `base_url` (Tests, INTEG-019) vor dem
/// EU-Endpunkt (Schalter „EU-Endpunkt verwenden“, AI-019) vor dem Standard. Region `EU` nur über den EU-Endpunkt.
pub fn endpoint_of(provider: &str, app: &AiAppSettings) -> (String, Option<String>) {
    if let Some(custom) = os_ai::custom::find(app, provider) {
        use os_ai::custom::EndpointExt;
        return (custom.base_url.clone(), Some(custom.region().to_string()));
    }
    let mut e = app
        .provider_endpoints
        .get(provider)
        .cloned()
        .unwrap_or_default();
    // AI-019 erst mit 1.2: ohne Durchsetzung keine EU-Angabe in der Übersicht (Host und Region wie gesendet).
    e.use_eu_endpoint &= AI_019_ENABLED;
    let eu = EU_ENDPOINTS
        .iter()
        .find(|(p, _)| *p == provider)
        .map(|(_, url)| *url);
    match (e.base_url, eu) {
        (Some(url), _) if !url.trim().is_empty() => {
            let region = (e.use_eu_endpoint && eu.is_some()).then(|| "EU".to_string());
            (url, region)
        }
        (_, Some(url)) if e.use_eu_endpoint => (url.to_string(), Some("EU".to_string())),
        _ => (default_base_url(provider).to_string(), None),
    }
}

/// Feldmenge einer Aufgabe (Eingabe der Übersicht).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskFields {
    pub task: TaskType,
    pub fields: FieldSet,
    /// Höchstzahl Zeichen von `page_text`.
    pub max_chars: Option<u32>,
}

/// Quelle von Feldmengen eines Fachpakets.
pub type FlowSource = Arc<dyn Fn(&CrawlConfig) -> Vec<TaskFields> + Send + Sync>;

/// Angemeldete Quellen dieser App.
#[derive(Default)]
pub struct FlowSources(Mutex<Vec<FlowSource>>);

/// Meldet eine Quelle von Feldmengen an (z. B. Vorschläge V01, Fragenbibliothek D01).
pub fn register_flow_source(app: &App, source: FlowSource) {
    app.ext::<FlowSources>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(source);
}

/// Quelle von Feldmengen, die vom Fenster abhängt (M4-V01c-N2, Befund B1): z. B. die im Dialog „Vorschläge erzeugen“
/// gewählten Elemente des Laufs, der in diesem Fenster gerade geplant wird – unabhängig davon, ob das Profil sie
/// eingeschaltet hat (08 AI-018, AI-070 Nachtrag K4-105). Die Übersicht und `ai.consentGrant` kennen nur, was eine Quelle
/// liefert; eine Aufgabe, die weder eine Profil- noch eine Fensterquelle nennt, bleibt abgelehnt.
pub type WindowFlowSource =
    Arc<dyn Fn(&App, &crate::WindowId, &CrawlConfig) -> Vec<TaskFields> + Send + Sync>;

/// Angemeldete Fensterquellen dieser App.
#[derive(Default)]
pub struct WindowFlowSources(Mutex<Vec<WindowFlowSource>>);

/// Meldet eine Fensterquelle an (M4-V01c-N2: Vorschläge).
pub fn register_window_flow_source(app: &App, source: WindowFlowSource) {
    app.ext::<WindowFlowSources>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(source);
}

/// Feldmengen der aktiven Fragen (AI-018, AI-030/AI-032) aus **derselben Auflösung wie der KI-Lauf**
/// (`os_ai::run::items::resolve_active_questions`): Systemfragen der mitgelieferten Bibliothek (nur `id` in
/// `ai.active_questions`, K4-63), Profilfragen mit `inputs` als Feldname oder Objekt (`{"field", "max_chars",
/// "required"}`), und bei gleicher `id` gilt die Systemfrage. Je Frage `QuestionDef::field_set()` – genau die Menge, die
/// der Lauf als Einwilligungsschlüssel prüft (`PreparedInput`, `policy::guard`) – unter ihrer Aufgabe
/// (`routing::task_of`); `max_chars` ist die Grenze, mit der der Lauf `page_text` kürzt (`input::page_text_limit`).
/// Bildfragen (seit 1.2) tragen das Feld `image`, mit „Externe Bilder einbeziehen“ dazu `external_image`. Nur bei
/// `ai.enabled`.
/// (Befund A4-07: zuvor las diese Funktion nur `ai.questions` mit Text-`inputs`; Systemfragen fehlten.)
///
/// Nur Fragen mit Ausführung „automatisch“ (AI-035): Sie folgen der Modellwahl der Aufgabe. Fragen mit fester Ausführung
/// liefert [`routed_question_flows`].
pub fn profile_question_fields(config: &CrawlConfig) -> Vec<TaskFields> {
    let settings = os_ai::catalog::choice::settings_from_profile(&config.ai.tasks).ok();
    let items = os_ai::run::items::resolve_active_questions(config, &[])
        .questions
        .iter()
        .filter(|q| q.routing == RoutingSetting::Automatic)
        .map(|q| question_fields(config, settings.as_ref(), &q.def))
        .collect();
    merge_fields(items)
}

/// Feldmenge einer Frage unter ihrer Aufgabe ([`profile_question_fields`]).
pub(super) fn question_fields(
    config: &CrawlConfig,
    settings: Option<&BTreeMap<TaskType, TaskSettings>>,
    def: &QuestionDef,
) -> TaskFields {
    let task = routing::task_of(def);
    let mut fields = def.field_set();
    // AI-018, Nachtrag 22.12.2026: fremde Bilder sind ein eigenes Feld; wer sie einschaltet, wird erneut gefragt.
    if fields.has_images() && config.ai.images.include_external {
        fields.insert(InputField::ExternalImage);
    }
    let max_chars = fields.contains(InputField::PageText).then(|| {
        let model_setting = settings
            .and_then(|s| s.get(&task))
            .and_then(|s| s.max_input_chars);
        let limit = os_ai::decisions::input::page_text_limit(def, model_setting);
        u32::try_from(limit).unwrap_or(u32::MAX)
    });
    TaskFields {
        task,
        fields,
        max_chars,
    }
}

/// Datenfluss der aktiven Fragen mit fester Ausführung (AI-035, `ai.routing.<id>`; M4-D06b): „immer Decisions API“ und
/// „immer strukturierte Ausgabe mit Modell X“ gehen an ihren eigenen Empfänger, unabhängig von der Modellwahl der Aufgabe.
/// Ohne diese Zeilen fragte der Dialog nie nach der Einwilligung für diesen Anbieter, und die Einträge blieben auf
/// `Pending (consent)`.
pub fn routed_question_flows(
    config: &CrawlConfig,
    app: &AiAppSettings,
    defaults: &TaskDefaults,
) -> Vec<TaskDataFlow> {
    let settings =
        os_ai::catalog::choice::settings_from_profile(&config.ai.tasks).unwrap_or_default();
    os_ai::run::items::resolve_active_questions(config, &[])
        .questions
        .iter()
        .filter_map(|q| {
            let tf = question_fields(config, Some(&settings), &q.def);
            let model = match &q.routing {
                RoutingSetting::Automatic => return None,
                RoutingSetting::DecisionsApi => routing::decisions_model(
                    &settings.get(&tf.task).cloned().unwrap_or_default(),
                    defaults.get(tf.task),
                ),
                RoutingSetting::StructuredOutput { model } => model.clone(),
            };
            let (endpoint, region) = endpoint_of(&model.provider, app);
            Some(TaskDataFlow {
                task: tf.task.as_str().to_string(),
                provider: model.provider,
                model: model.model,
                endpoint,
                region,
                fields: tf.fields,
                max_chars: tf.max_chars,
                api: Some(model.endpoint.as_str().to_string()),
            })
        })
        .collect()
}

/// Nimmt `flow` in die Übersicht auf: eine Zeile je Empfänger (Anbieter, Endpunkt) und Aufgabe, weil die Einwilligung genau
/// dafür gilt. Felder werden vereinigt, Modelle aufgezählt; laufen beide über verschiedene API-Arten, steht deren
/// Speicherung nicht einheitlich fest (`api = None`, Anzeige `unknown`).
pub fn add_flow(flows: &mut Vec<TaskDataFlow>, flow: TaskDataFlow) {
    let Some(row) = flows.iter_mut().find(|f| {
        f.provider == flow.provider && f.task == flow.task && f.endpoint == flow.endpoint
    }) else {
        flows.push(flow);
        return;
    };
    for field in flow.fields.iter() {
        row.fields.insert(field);
    }
    row.max_chars = match (row.max_chars, flow.max_chars) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    if !row.model.split(", ").any(|m| m == flow.model) {
        row.model = format!("{}, {}", row.model, flow.model);
    }
    if row.api != flow.api {
        row.api = None;
    }
}

/// Führt Feldmengen derselben Aufgabe zusammen (Vereinigung, größte Zeichengrenze).
pub fn merge_fields(items: Vec<TaskFields>) -> Vec<TaskFields> {
    let mut map: BTreeMap<TaskType, TaskFields> = BTreeMap::new();
    for item in items {
        match map.get_mut(&item.task) {
            Some(cur) => {
                for f in item.fields.iter() {
                    cur.fields.insert(f);
                }
                cur.max_chars = match (cur.max_chars, item.max_chars) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
            }
            None => {
                map.insert(item.task, item);
            }
        }
    }
    // „Frag den Crawl“ sendet immer die Frage und die Schema-Beschreibung, auch ohne Felder des Crawls (AI-100).
    map.into_values()
        .filter(|t| !t.fields.is_empty() || t.task == TaskType::AskSql)
        .collect()
}

/// Modell einer Aufgabe für die Übersicht: das, über das sie jetzt liefe, sonst der erste Kandidat (gewählt bzw.
/// Standard); `None` ohne Kandidaten.
pub fn flow_model(
    task: TaskType,
    settings: &TaskSettings,
    defaults: &TaskDefaults,
    lists: &ModelLists,
    has_key: &BTreeMap<String, bool>,
) -> Option<ModelRef> {
    match plan_task(task, settings, defaults, &lists.provider_states(has_key)) {
        Ok(plan) => Some(plan.model_ref),
        Err(_) => settings
            .model
            .clone()
            .or_else(|| defaults.get(task).model.clone()),
    }
}

/// Eingaben der Übersicht je Aufgabe (`TaskDataFlow` mit Endpunktart `api`, damit `Stored by Provider` für OpenAI
/// Responses `no (store: false)` zeigt; Abnahme K10, Plan M4.md 7).
pub fn task_flows(
    config: &CrawlConfig,
    app: &AiAppSettings,
    fields: &[TaskFields],
    defaults: &TaskDefaults,
    lists: &ModelLists,
    has_key: &BTreeMap<String, bool>,
) -> Result<Vec<TaskDataFlow>, CmdError> {
    let settings =
        os_ai::catalog::choice::settings_from_profile(&config.ai.tasks).map_err(|e| {
            CmdError::invalid_input("err-ai-task-settings", "ai.tasks").with_detail(e.to_string())
        })?;
    Ok(fields
        .iter()
        .filter_map(|tf| {
            let s = settings.get(&tf.task).cloned().unwrap_or_default();
            let model = flow_model(tf.task, &s, defaults, lists, has_key)?;
            let (endpoint, region) = endpoint_of(&model.provider, app);
            Some(TaskDataFlow {
                task: tf.task.as_str().to_string(),
                provider: model.provider.clone(),
                model: model.model.clone(),
                endpoint,
                region,
                fields: tf.fields.clone(),
                max_chars: tf.max_chars,
                api: Some(model.endpoint.as_str().to_string()),
            })
        })
        .collect())
}

/// Schlüssel einer Zeile in der Form der Oberfläche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyView {
    pub provider: String,
    pub task: String,
    pub fields: Vec<String>,
    /// Ursprung eines eigenen Endpunkts; die Einwilligung gilt nur für ihn (AI-018, Nachtrag 22.12.2026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

impl From<&ConsentKey> for KeyView {
    fn from(k: &ConsentKey) -> Self {
        Self {
            provider: k.provider.clone(),
            task: k.task.clone(),
            fields: k.fields.ids().into_iter().map(str::to_string).collect(),
            origin: k.origin.clone(),
        }
    }
}

/// Eine Zeile der Datenflusstabelle (Zellen in der Reihenfolge von `COLUMNS`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowView {
    pub key: KeyView,
    pub cells: Vec<String>,
    pub pii_notice: bool,
    pub consent_given: bool,
    /// Eigener Endpunkt: „OpenSpider kennt die Bedingungen dieses Betreibers nicht“.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub custom_endpoint: bool,
    /// `http` außerhalb dieses Rechners: „unverschlüsselt“.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unencrypted: bool,
}

impl RowView {
    fn of(row: &DataFlowRow) -> Self {
        Self {
            key: KeyView::from(&row.consent_key()),
            cells: row.cells().to_vec(),
            pii_notice: row.pii_notice(),
            consent_given: row.consent_given_at_ms.is_some(),
            custom_endpoint: row.origin.is_some(),
            unencrypted: row.unencrypted(),
        }
    }
}

/// Eine offene Anfrage des Dialogs „Datenfluss bestätigen“.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestView {
    pub row: RowView,
    /// Felder der früheren Einwilligung (Kennungen), falls vorhanden.
    pub previous_fields: Option<Vec<String>>,
    /// Neue Felder (Kennungen; beim ersten Mal alle).
    pub added_fields: Vec<String>,
    pub pii_notice: bool,
}

/// Antwort von `ai.consentStatus` / `ai.consentGrant`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentView {
    pub columns: Vec<String>,
    pub rows: Vec<RowView>,
    pub requests: Vec<RequestView>,
    /// Stand der Schwärzung (AI-024).
    pub redaction: bool,
    /// Richtlinie (AI-019).
    pub policy: AiPolicy,
    /// Anbieter mit gespeicherter Einwilligung (für „Widerruf je Anbieter“).
    pub consented_providers: Vec<String>,
    /// Export der Übersicht (RFC 4180).
    pub csv: String,
}

/// Baut die Sicht (reine Funktion).
pub fn consent_view(
    flows: &[TaskDataFlow],
    policies: &ProviderPolicies,
    gate: &ConsentGate,
    redaction: bool,
    policy: AiPolicy,
) -> ConsentView {
    let overview = DataFlowOverview::build(flows, policies, gate, redaction);
    let requests = DataFlowOverview::consent_requests(flows, policies, gate, redaction)
        .into_iter()
        .map(|r| RequestView {
            row: RowView::of(&r.row),
            previous_fields: r
                .previous_fields
                .map(|f| f.ids().into_iter().map(str::to_string).collect()),
            added_fields: r
                .added_fields
                .ids()
                .into_iter()
                .map(str::to_string)
                .collect(),
            pii_notice: r.pii_notice,
        })
        .collect();
    let mut consented: Vec<String> = gate
        .book()
        .records()
        .iter()
        .map(|r| r.key.provider.clone())
        .collect();
    consented.sort();
    consented.dedup();
    ConsentView {
        columns: COLUMNS.iter().map(|c| c.to_string()).collect(),
        rows: overview.rows.iter().map(RowView::of).collect(),
        requests,
        redaction,
        policy,
        consented_providers: consented,
        csv: overview.to_csv(),
    }
}

/// Einwilligungsbuch als Datei (eine je Installation); schreibt über eine temporäre Datei und Umbenennen.
pub struct FileConsentStore {
    path: PathBuf,
}

impl FileConsentStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl ConsentStore for FileConsentStore {
    fn load(&self) -> Result<ConsentBook, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => ConsentBook::from_json(&text).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ConsentBook::new()),
            Err(e) => Err(e.to_string()),
        }
    }
    fn save(&self, book: &ConsentBook) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, book.to_json()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[derive(Default)]
struct GateSlot(Mutex<Option<ConsentGate>>);

/// Das geteilte Einwilligungs-Gate dieser App (geladen aus `ai-consent.json` im Einstellungsordner).
pub fn consent_gate(app: &App) -> Result<ConsentGate, CmdError> {
    let slot = app.ext::<GateSlot>();
    let mut guard = slot.0.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(gate) = guard.as_ref() {
        return Ok(gate.clone());
    }
    let store = FileConsentStore::new(app.config().paths.settings.join(CONSENT_FILE));
    let gate = ConsentGate::with_store(Arc::new(store))
        .map_err(|e| CmdError::new(ErrorCode::Io, "err-ai-consent-store").with_detail(e))?;
    *guard = Some(gate.clone());
    Ok(gate)
}

/// Fensterkennung des Einstellungsfensters (`tauri.conf.json`, `label`).
pub const SETTINGS_WINDOW: &str = "settings";

/// Zuletzt fokussiertes Hauptfenster (08 AI-018, Nachtrag 26.11.2026).
#[derive(Default)]
struct LastMainFocus(Mutex<Option<crate::WindowId>>);

/// Meldet, dass ein Hauptfenster den Fokus erhalten hat (08 AI-018, Nachtrag 26.11.2026). Die Desktop-Hülle ruft das
/// bei `Focused(true)` eines Hauptfensters auf; das Einstellungsfenster selbst zählt nicht.
pub fn note_main_focus(app: &App, window: crate::WindowId) {
    if window.0 == SETTINGS_WINDOW {
        return;
    }
    *app.ext::<LastMainFocus>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(window);
}

/// Fenster, dessen Konfiguration die Datenflussübersicht zeigt: im Einstellungsfenster das zuletzt fokussierte
/// Hauptfenster (geöffneter bzw. laufender Crawl, sonst Entwurf, sonst Standardprofil – wie `config.get` dort); ohne
/// gemeldetes Hauptfenster bleibt es beim Einstellungsfenster, dessen `config.get` das Standardprofil liefert. In einem
/// Hauptfenster dessen eigene Konfiguration.
fn flow_ctx(app: &App, ctx: &CallCtx) -> CallCtx {
    if ctx.window.0 != SETTINGS_WINDOW {
        return ctx.clone();
    }
    let last = app
        .ext::<LastMainFocus>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    match last {
        Some(window) => CallCtx {
            window,
            cancel: ctx.cancel.clone(),
        },
        None => ctx.clone(),
    }
}

async fn window_flows(
    app: &App,
    ctx: &CallCtx,
) -> Result<(CrawlConfig, Vec<TaskDataFlow>), CmdError> {
    let flow_ctx = flow_ctx(app, ctx);
    let config = window_config(app, &flow_ctx).await?;
    let settings = app.settings_snapshot().ai_app;
    let mut fields = profile_question_fields(&config);
    let sources: Vec<FlowSource> = app
        .ext::<FlowSources>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    for s in sources {
        fields.extend(s(&config));
    }
    // M4-V01c-N2: Quellen, die vom Fenster abhängen (gewählte Elemente des geplanten Vorschlagslaufs).
    let window_sources: Vec<WindowFlowSource> = app
        .ext::<WindowFlowSources>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    for s in window_sources {
        fields.extend(s(app, &flow_ctx.window, &config));
    }
    let fields = merge_fields(fields);
    use os_ai::run::lists::candidates;
    let defaults = TaskDefaults::bundled().map_err(|e| internal("ai.consent", e.to_string()))?;
    let tasks = os_ai::catalog::choice::settings_from_profile(&config.ai.tasks).unwrap_or_default();
    let lists = super::ai_settings::lists_for(app)?.with_expected(
        &super::ai_settings::live_models(app),
        fields
            .iter()
            .flat_map(|f| candidates(&defaults, tasks.get(&f.task), f.task)),
    );
    // M4-U03-N2 (freigegeben 01.12.2026): eine Schlüsselverwaltung je App (Sitzungsschlüssel, AI-009).
    let (_, has) = super::ai_settings::app_key_states(app);
    let mut flows = task_flows(&config, &settings, &fields, &defaults, &lists, &has)?;
    for flow in routed_question_flows(&config, &settings, &defaults) {
        add_flow(&mut flows, flow);
    }
    // Eigene Prompts nennen ihr Modell selbst und haben keine Modellwahl je Aufgabe.
    flows.extend(super::ai_prompts::flows(&config, &settings));
    Ok((config, flows))
}

/// Anbieterrichtlinien mit den Anzeigenamen der eigenen Endpunkte.
fn policies(app: &App) -> ProviderPolicies {
    let mut out = ProviderPolicies::embedded();
    out.labels = os_ai::custom::usable(&app.settings_snapshot().ai_app)
        .0
        .into_iter()
        .map(|e| (e.provider_id(), format!("{} (custom endpoint)", e.name)))
        .collect();
    out
}

async fn status_of(app: &App, ctx: &CallCtx) -> Result<(ConsentView, Vec<TaskDataFlow>), CmdError> {
    let (config, flows) = window_flows(app, ctx).await?;
    let gate = consent_gate(app)?;
    let redaction = app.settings_snapshot().ai_app.redact_personal_data;
    let view = consent_view(
        &flows,
        &policies(app),
        &gate,
        redaction,
        config.ai.policy.clone(),
    );
    Ok((view, flows))
}

/// Bilder, die ein Lauf neu laden würde: Zahl, Hosts und davon externe Bilder (AI-018, Nachtrag 22.12.2026), aus der geöffneten Crawl-Datei
/// und ohne Abruf; ohne die schon bekannten Ausschlüsse wie im Voranschlag. `None` ohne offene Anfrage mit dem Feld
/// `image` bzw. ohne Crawl.
async fn image_counts(app: &App, ctx: &CallCtx, view: &ConsentView) -> Option<(u64, u64, u64)> {
    use os_ai::decisions::{format::Subject, input};
    let asks = view
        .requests
        .iter()
        .any(|r| r.row.key.fields.iter().any(|f| f == InputField::Image.id()));
    if !asks {
        return None;
    }
    // Der Dialog „Vorschläge erzeugen“ hat seine Bilder schon gezählt (AI-073).
    let alt = os_ai::catalog::TaskType::SuggestAlt.as_str();
    if view.requests.iter().any(|r| r.row.key.task == alt) {
        if let Some(planned) = super::ai_suggest::planned_images(app, &ctx.window) {
            return Some(planned);
        }
    }
    let path = app.sessions().current(&ctx.window)?.path.clone();
    let config = window_config(app, ctx).await.ok()?;
    let external = config.ai.images.include_external;
    let questions: Vec<_> = os_ai::run::items::resolve_active_questions(&config, &[])
        .questions
        .into_iter()
        .filter(|q| q.def.subject == Subject::Image)
        .collect();
    // Eigene Prompts mit Bild-Eingabe brauchen jedes Bild, auch ohne Alt-Text (04 INTEG-163).
    let by_prompt = super::ai_prompts::takes_images(&config);
    let entries =
        tokio::task::spawn_blocking(move || os_engine::ai_images::load_images(&path, &[]))
            .await
            .ok()?
            .ok()?;
    let mut urls = std::collections::BTreeSet::new();
    let mut hosts = std::collections::BTreeSet::new();
    let mut foreign = std::collections::BTreeSet::new();
    for e in &entries {
        let data = input::SubjectData {
            url: e.url.clone(),
            alt: e.alt.clone(),
            ..Default::default()
        };
        let wanted = e.status_code == Some(200)
            && (e.internal || external)
            && !e.is_svg()
            && (by_prompt
                || questions
                    .iter()
                    .any(|q| input::build_deferred_values(&q.def, &data).is_ok()));
        if wanted {
            urls.insert(e.url_id);
            hosts.insert(e.host());
            if !e.internal {
                foreign.insert(e.url_id);
            }
        }
    }
    Some((urls.len() as u64, hosts.len() as u64, foreign.len() as u64))
}

fn consent_status<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let view = status_of(app, &ctx).await?.0;
        let images = image_counts(app, &flow_ctx(app, &ctx), &view).await;
        let mut json = to_json(&view)?;
        if let (Some((count, hosts, external)), Some(obj)) = (images, json.as_object_mut()) {
            obj.insert(
                "images".into(),
                serde_json::json!({ "count": count, "hosts": hosts, "external": external }),
            );
        }
        Ok(json)
    })
}

/// Argumente von `ai.consentGrant`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrantArgs {
    #[serde(default)]
    pub grant: Vec<KeyView>,
    pub revoke_provider: Option<String>,
}

fn now_ms(app: &App) -> i64 {
    let nanos = app.config().clock.now().0.unix_timestamp_nanos();
    i64::try_from(nanos / 1_000_000).unwrap_or(i64::MAX)
}

/// Bestätigt `keys` mit der jeweils gezeigten Zeile; ein Schlüssel ohne passende Zeile der aktuellen Übersicht wird
/// abgelehnt (es wird nur bestätigt, was der Dialog zeigt).
pub fn grant_keys(
    gate: &ConsentGate,
    flows: &[TaskDataFlow],
    policies: &ProviderPolicies,
    redaction: bool,
    keys: &[KeyView],
    at_ms: i64,
) -> Result<(), CmdError> {
    for k in keys {
        let fields = FieldSet::from_ids(k.fields.iter().map(String::as_str))
            .map_err(|_| CmdError::invalid_input("err-ai-consent-fields", "grant.fields"))?;
        let key = ConsentKey::new(&k.provider, &k.task, fields).with_origin(k.origin.clone());
        let Some(flow) = flows.iter().find(|f| f.consent_key() == key) else {
            return Err(CmdError::invalid_input("err-ai-consent-unknown", "grant")
                .with_arg("task", k.task.clone())
                .with_arg("provider", k.provider.clone()));
        };
        let row = DataFlowRow::new(flow, policies, redaction);
        gate.grant(key, at_ms, Some(row))
            .map_err(|e| CmdError::new(ErrorCode::Io, "err-ai-consent-store").with_detail(e))?;
    }
    Ok(())
}

fn consent_grant<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: GrantArgs = parse_args(args)?;
        let gate = consent_gate(app)?;
        let (_, flows) = status_of(app, &ctx).await?;
        let redaction = app.settings_snapshot().ai_app.redact_personal_data;
        let policies = policies(app);
        grant_keys(
            &gate,
            &flows,
            &policies,
            redaction,
            &args.grant,
            now_ms(app),
        )?;
        if let Some(provider) = args.revoke_provider {
            gate.revoke_provider(&provider)
                .map_err(|e| CmdError::new(ErrorCode::Io, "err-ai-consent-store").with_detail(e))?;
        }
        to_json(&status_of(app, &ctx).await?.0)
    })
}

/// Handler der U01-Commands dieses Bereichs (Eintrag im Katalog `ai_catalog`, M4-F02).
pub(crate) fn handler(name: &str) -> Option<Handler> {
    match name {
        "ai.consentStatus" => Some(consent_status),
        "ai.consentGrant" => Some(consent_grant),
        _ => None,
    }
}
