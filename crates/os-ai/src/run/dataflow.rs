//! Datenfluss eines KI-Laufs (08 AI-018): welche Felder eine Aufgabe an welchen Empfänger sendet. Gemeinsame Quelle für den
//! Dialog der App (`os-app`, `commands::ai_consent`) und die KI-Werkzeuge des MCP-Servers (10 AGENT-030).
use std::collections::BTreeMap;

use os_model::config::{AiAppSettings, CrawlConfig};

use super::lists::candidates;
use super::RunEnv;
use crate::adapters::ollama::{cloud::OllamaCloud, PROVIDER_ID as OLLAMA};
use crate::catalog::{AvailableModel, ModelRef, TaskDefaults, TaskSettings, TaskType};
use crate::decisions::format::QuestionDef;
use crate::decisions::routing::{self, RoutingSetting};
use crate::policy::{FieldSet, InputField, TaskDataFlow};

/// AI-019 (Richtlinie „EU-Verarbeitung erzwingen“ / „Nur lokal“, EU-Endpunkte) in diesem Release verfügbar? In 1.1 aus:
/// Der Kern setzt die Richtlinie erst mit der 1.2-Etappe von M4-K07 durch (`release_split`); bis dahin erscheint keine Zusage
/// zu Datenort oder „nur lokal“, und `ai.settingsSet` lehnt eine andere Richtlinie als „Keine Einschränkung“ ab
/// (Entscheidung des Orchestrators, 26.11.2026). 1.2 schaltet hier ein.
pub const AI_019_ENABLED: bool = false;

/// EU-Basis-URLs laut AI-019 (vorbelegt; überschreibbar für Tests nach INTEG-019 über `base_url`).
pub const EU_ENDPOINTS: [(&str, &str); 2] = [
    ("openai", "https://eu.api.openai.com"),
    ("openrouter", "https://eu.openrouter.ai/api/v1"),
];

/// Standard-Basis-URLs der Anbieter (Konstanten der Adapter).
pub fn default_base_url(provider: &str) -> &'static str {
    match provider {
        "anthropic" => crate::adapters::anthropic::DEFAULT_BASE_URL,
        "openai" => crate::adapters::openai_responses::client::DEFAULT_BASE_URL,
        "openrouter" => crate::adapters::openrouter::DEFAULT_BASE_URL,
        "ollama" => crate::adapters::ollama::DEFAULT_BASE_URL,
        "gemini" => crate::adapters::gemini::DEFAULT_BASE_URL,
        _ => "",
    }
}

/// Basis-URL und Region eines Anbieters laut App-Einstellungen: eigene `base_url` (Tests, INTEG-019) vor dem
/// EU-Endpunkt (Schalter „EU-Endpunkt verwenden“, AI-019) vor dem Standard. Region `EU` nur über den EU-Endpunkt.
pub fn endpoint_of(provider: &str, app: &AiAppSettings) -> (String, Option<String>) {
    if let Some(custom) = crate::custom::find(app, provider) {
        use crate::custom::EndpointExt;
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

/// Feldmengen der aktiven Fragen (AI-018, AI-030/AI-032) aus **derselben Auflösung wie der KI-Lauf**
/// (`crate::run::items::resolve_active_questions`): Systemfragen der mitgelieferten Bibliothek (nur `id` in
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
    let settings = crate::catalog::choice::settings_from_profile(&config.ai.tasks).ok();
    let items = crate::run::items::resolve_active_questions(config, &[])
        .questions
        .iter()
        .filter(|q| q.routing == RoutingSetting::Automatic)
        .map(|q| question_fields(config, settings.as_ref(), &q.def))
        .collect();
    merge_fields(items)
}

/// Feldmenge einer Frage unter ihrer Aufgabe ([`profile_question_fields`]).
pub fn question_fields(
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
        let limit = crate::decisions::input::page_text_limit(def, model_setting);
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
        crate::catalog::choice::settings_from_profile(&config.ai.tasks).unwrap_or_default();
    crate::run::items::resolve_active_questions(config, &[])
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
            Some(flow_of(&tf, model, app))
        })
        .collect()
}

/// Nimmt `flow` in die Übersicht auf: eine Zeile je Empfänger (Anbieter, Endpunkt) und Aufgabe, weil die Einwilligung genau
/// dafür gilt. Felder werden vereinigt, Modelle aufgezählt; laufen beide über verschiedene API-Arten, steht deren
/// Speicherung nicht einheitlich fest (`api = None`, Anzeige `unknown`).
pub fn add_flow(flows: &mut Vec<TaskDataFlow>, flow: TaskDataFlow) {
    let Some(row) = flows.iter_mut().find(|f| {
        f.provider == flow.provider
            && f.task == flow.task
            && (f.endpoint == flow.endpoint || f.origin().is_some())
            && f.origin() == flow.origin()
    }) else {
        flows.push(flow);
        return;
    };
    let unlimited = [&*row, &flow]
        .iter()
        .any(|f| f.fields.contains(InputField::PageText) && f.max_chars.is_none());
    for field in flow.fields.iter() {
        row.fields.insert(field);
    }
    // Sendet eine der beiden Zeilen den Seitentext ungekürzt, gilt das für die ganze Zeile.
    row.max_chars = match (row.max_chars, flow.max_chars) {
        _ if unlimited => None,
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

/// Eingaben der Übersicht für einen Lauf in der Umgebung `env`: je Aufgabe das Modell, über das sie jetzt liefe, sonst der
/// erste Kandidat (AI-011).
pub fn env_flows(env: &RunEnv, app: &AiAppSettings, fields: &[TaskFields]) -> Vec<TaskDataFlow> {
    let plan = |task: TaskType| {
        let settings = env.task_settings.get(&task);
        routing::plan_with_policy(
            task,
            &settings.cloned().unwrap_or_default(),
            &env.defaults,
            &env.provider_states,
            env.policy,
        )
        .map(|p| p.model_ref)
        .ok()
        .or_else(|| candidates(&env.defaults, settings, task).next().cloned())
    };

    fields
        .iter()
        .filter_map(|tf| Some(flow_of(tf, plan(tf.task)?, app)))
        .collect()
}

/// Vermerkt an einem Datenfluss über Ollama, dass sein Modell laut Modellliste (`models`) in der Cloud rechnet, und wo
/// (AI-006, Nachtrag 28.12.2026). Was der Name schon zeigt, braucht keinen Vermerk.
pub fn with_recipient(mut flow: TaskDataFlow, models: &[AvailableModel]) -> TaskDataFlow {
    if flow.provider == OLLAMA {
        let listed = models.iter().find(|m| m.model.id == flow.model);
        if let Some(cloud) = listed.and_then(|m| OllamaCloud::of(&m.model)) {
            flow.endpoint = cloud.mark(&flow.endpoint);
        }
    }
    flow
}

/// Zeile einer Aufgabe über das Modell `model`.
pub fn flow_of(fields: &TaskFields, model: ModelRef, app: &AiAppSettings) -> TaskDataFlow {
    let (endpoint, region) = endpoint_of(&model.provider, app);
    TaskDataFlow {
        task: fields.task.as_str().to_string(),
        provider: model.provider,
        model: model.model,
        endpoint,
        region,
        fields: fields.fields.clone(),
        max_chars: fields.max_chars,
        api: Some(model.endpoint.as_str().to_string()),
    }
}
