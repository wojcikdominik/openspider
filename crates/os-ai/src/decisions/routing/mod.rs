//! Routing je Frage (AI-035): „automatisch“ (Standard), „immer Decisions API“ oder „immer strukturierte Ausgabe mit
//! Modell X“.
//!
//! * Automatisch: Decisions API, wenn ein OpenAI-Schlüssel vorhanden ist, die Richtlinie sie erlaubt und – bei
//!   Bildfragen – Bildeingabe unterstützt wird; sonst das erste verfügbare Modell der Ersatzliste der Aufgabe `decision`
//!   bzw. `decision-vision` (Modellwahl nach AI-011, [`plan_task`]).
//! * Immer Decisions API ohne OpenAI-Schlüssel → `Error: Missing API key` (kein stiller Wechsel auf den Ersatzweg).
//! * Unter „Nur lokal“ (AI-019) nur Ollama; ohne lokales Modell `Skipped (policy)`.
//! * Der Weg geht in den Cache-Schlüssel ein ([`Route::path`], AI-015).
use std::collections::BTreeMap;

use os_model::ai::AiStatus;
use serde::{Deserialize, Serialize};

use super::format::{QuestionDef, Subject};
use crate::adapters::ollama::cloud::OllamaCloud;
use crate::adapters::ollama::PROVIDER_ID as OLLAMA;
use crate::adapters::openai_decisions::DEFAULT_MODEL as DECISIONS_MODEL;
use crate::adapters::openai_responses::PROVIDER_ID as OPENAI;
use crate::cache::ExecutionPath;
use crate::catalog::{
    plan_task, Endpoint, ModelRef, ProviderState, TaskDefaults, TaskPlan, TaskSettings, TaskType,
};

/// `<Q> Source` über die Decisions API.
pub const SOURCE_DECISIONS: &str = "decisions-api";
/// `<Q> Source` im Ersatzweg (Selbsteinschätzung des Modells, AI-034).
pub const SOURCE_SELF_REPORTED: &str = "self-reported";
/// `<Q> Source` der lokalen Vorprüfung der Sprache (AI-057), ohne Request.
pub const SOURCE_LOCAL_DETECTOR: &str = "local-detector";

/// Dropdown „Ausführung“ je Frage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum RoutingSetting {
    #[default]
    Automatic,
    DecisionsApi,
    StructuredOutput {
        model: ModelRef,
    },
}

impl RoutingSetting {
    /// Ausführung einer Frage aus dem Profil (`ai.routing.<id>`, M4-D06b); ohne Eintrag „automatisch“. Ein Eintrag ohne
    /// brauchbares Modell ist ein Fehler und kein stiller Wechsel auf „automatisch“, der Daten an einen anderen Anbieter
    /// senden könnte.
    pub fn from_profile(entry: Option<&os_model::config::QuestionRouting>) -> Result<Self, String> {
        use os_model::config::QuestionRoutingMode as Mode;
        let Some(entry) = entry else {
            return Ok(Self::Automatic);
        };
        match entry.mode {
            Mode::Automatic => Ok(Self::Automatic),
            Mode::DecisionsApi => Ok(Self::DecisionsApi),
            Mode::StructuredOutput => {
                let choice = entry
                    .model
                    .as_ref()
                    .ok_or("Ausführung „strukturierte Ausgabe“ ohne Modell")?;
                let model = ModelRef::try_from(choice).map_err(|e| format!("Ausführung: {e}"))?;
                if matches!(model.endpoint, Endpoint::Decisions | Endpoint::Embeddings) {
                    return Err(format!(
                        "Ausführung: {} {} liefert keine strukturierte Ausgabe",
                        model.provider, model.model
                    ));
                }
                Ok(Self::StructuredOutput { model })
            }
        }
    }
}

/// Richtlinie (AI-019, Release 1.2; hier nur die Wirkung auf das Routing).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RoutingPolicy {
    /// „Nur lokal“: nur Ollama und eigene Endpunkte auf diesem Rechner.
    pub local_only: bool,
    /// Die Richtlinie verbietet die Decisions API (z. B. EU-Verarbeitung ohne EU-Endpunkt).
    pub decisions_forbidden: bool,
    /// „EU-Verarbeitung erzwingen“: nur Modelle auf diesem Rechner und eigene Endpunkte mit der Angabe des Nutzers. Die
    /// EU-Hosts von OpenAI und OpenRouter wertet der Laufweg noch nicht aus; ohne sie gilt hier `Skipped (policy)`.
    pub eu_only: bool,
}

impl RoutingPolicy {
    /// Richtlinie des Profils (AI-019).
    pub fn from_config(policy: &os_model::config::AiPolicy) -> Self {
        use os_model::config::AiPolicy;
        Self {
            local_only: *policy == AiPolicy::LocalOnly,
            decisions_forbidden: *policy != AiPolicy::Unrestricted,
            eu_only: *policy == AiPolicy::EuOnly,
        }
    }

    fn restricted(self) -> bool {
        self.local_only || self.eu_only
    }

    /// Darf ein Request an dieses Modell gehen? Ein Ollama-Modell in der Cloud ist weder lokal noch mit einer EU-Zusage
    /// belegt (AI-019, Nachtrag 28.12.2026).
    pub fn allows(self, model: &crate::provider::Model) -> bool {
        use crate::provider::CapabilitySource;
        let local = model.capabilities.local && OllamaCloud::of(model).is_none();
        (!self.local_only || local)
            && (!self.eu_only
                || local
                || model.capability_source == CapabilitySource::CustomEndpoint { eu: true })
    }
}

/// Modellwahl einer Aufgabe unter der Richtlinie (AI-011, AI-019): wie [`plan_task`], aber nur mit zulässigen Modellen.
/// Bleibt unter einer Richtlinie kein zulässiger Kandidat, gilt `Skipped (policy)`. Unter „Nur lokal“ folgt nach den
/// gewählten Modellen das erste passende Ollama-Modell; auf einen eigenen Endpunkt wechselt nichts von selbst. Wer ein Modell
/// in Ollamas Cloud eingestellt hat, bekommt den Status statt eines stillen Ersatzes; nur seine Ersatzliste gilt.
pub fn plan_with_policy(
    task: TaskType,
    settings: &TaskSettings,
    defaults: &TaskDefaults,
    providers: &BTreeMap<String, ProviderState>,
    policy: RoutingPolicy,
) -> Result<TaskPlan, AiStatus> {
    if !policy.restricted() {
        return plan_task(task, settings, defaults, providers);
    }
    let default = defaults.get(task);
    let candidates: Vec<ModelRef> = match &settings.model {
        Some(model) => std::iter::once(model.clone())
            .chain(settings.fallback.iter().cloned())
            .collect(),
        None => default
            .model
            .iter()
            .chain(default.fallback.iter())
            .cloned()
            .collect(),
    };
    let ollama = providers
        .get(OLLAMA)
        .into_iter()
        .flat_map(|s| &s.models)
        .filter_map(|m| {
            let endpoint = Endpoint::parse(&m.model.endpoint)?;
            Some(ModelRef::new(OLLAMA, &m.model.id, endpoint))
        });
    let allowed = |r: &ModelRef| {
        providers.get(&r.provider).is_some_and(|s| {
            s.models
                .iter()
                .any(|m| r.matches(&m.model) && policy.allows(&m.model))
        })
    };
    // Nur Ollama hat eine Liste, die unter einer Richtlinie fehlen kann.
    // Ein Cloud-Modell ist am Namen erkennbar und auch ohne Liste unzulässig.
    let list_matters = candidates
        .iter()
        .any(|c| c.provider == OLLAMA && OllamaCloud::named(OLLAMA, &c.model).is_none());
    let only_cloud = !candidates.is_empty()
        && candidates
            .iter()
            .all(|c| OllamaCloud::named(&c.provider, &c.model).is_some());
    let unlisted = (list_matters || policy.local_only && !only_cloud)
        .then(|| defaults.list_error(OLLAMA).cloned())
        .flatten()
        .unwrap_or(AiStatus::SkippedPolicy);
    let chose_cloud = settings.model.as_ref().is_some_and(|c| {
        let listed = providers.get(&c.provider).into_iter();
        let mut listed = listed.flat_map(|s| &s.models);
        OllamaCloud::named(&c.provider, &c.model).is_some()
            || listed.any(|m| c.matches(&m.model) && OllamaCloud::of(&m.model).is_some())
    });
    let mut iter = candidates
        .into_iter()
        .chain(ollama.filter(|_| policy.local_only && !chose_cloud))
        .filter(allowed);
    let restricted = TaskSettings {
        model: Some(iter.next().ok_or(unlisted)?),
        fallback: iter.collect(),
        ..settings.clone()
    };
    plan_task(task, &restricted, defaults, providers).map_err(|_| AiStatus::SkippedPolicy)
}

/// Aufgabentyp einer Frage: `decision` bzw. `decision-vision`; die mitgelieferte Vorlage des Redirect-Mappings
/// hat eine eigene Aufgabe (AI-082).
pub fn task_of(question: &QuestionDef) -> TaskType {
    match question.subject {
        _ if crate::tasks::redirects::is_question(question) => TaskType::RedirectConfirm,
        Subject::Page => TaskType::Decision,
        Subject::Image => TaskType::DecisionVision,
    }
}

/// Gewählter Weg einer Frage.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub task: TaskType,
    pub plan: TaskPlan,
}

impl Route {
    pub fn path(&self) -> ExecutionPath {
        if self.plan.uses_decisions_api() {
            ExecutionPath::DecisionsApi
        } else {
            ExecutionPath::StructuredOutput
        }
    }
    /// `<Q> Source`.
    pub fn source(&self) -> &'static str {
        match self.path() {
            ExecutionPath::DecisionsApi => SOURCE_DECISIONS,
            ExecutionPath::StructuredOutput => SOURCE_SELF_REPORTED,
        }
    }
    /// `<Q> Model`.
    pub fn model_id(&self) -> &str {
        &self.plan.model.id
    }
    pub fn provider(&self) -> &str {
        &self.plan.model.provider
    }
}

/// Eingaben des Routings: Standardwerte, Aufgabeneinstellungen (`decision`, `decision-vision`) und Anbieterzustand.
#[derive(Debug, Clone)]
pub struct RoutingContext<'a> {
    pub defaults: &'a TaskDefaults,
    pub settings: &'a BTreeMap<TaskType, TaskSettings>,
    pub providers: &'a BTreeMap<String, ProviderState>,
    pub policy: RoutingPolicy,
}

fn decisions_ref() -> ModelRef {
    ModelRef::new(OPENAI, DECISIONS_MODEL, Endpoint::Decisions)
}

/// Modell bei „immer Decisions API“: das gewählte, sonst das Standardmodell der Aufgabe, soweit es über die Decisions API
/// läuft.
pub fn decisions_model(settings: &TaskSettings, default: &crate::catalog::TaskDefault) -> ModelRef {
    [&settings.model, &default.model]
        .into_iter()
        .flatten()
        .find(|m| m.endpoint == Endpoint::Decisions)
        .cloned()
        .unwrap_or_else(decisions_ref)
}

/// Wählt den Weg einer Frage. Fehler ist der Status aller Einträge der Frage ohne Request.
pub fn route(
    question: &QuestionDef,
    setting: &RoutingSetting,
    ctx: &RoutingContext<'_>,
) -> Result<Route, AiStatus> {
    let task = task_of(question);
    let base = ctx.settings.get(&task).cloned().unwrap_or_default();
    let default = ctx.defaults.get(task);
    let mut settings = base.clone();
    match setting {
        RoutingSetting::Automatic => {
            // Gewähltes Modell bzw. Standard, dann die Ersatzliste (AI-011).
            let (primary, fallback) = match &base.model {
                Some(model) => (Some(model.clone()), base.fallback.clone()),
                None => (default.model.clone(), default.fallback.clone()),
            };
            let mut candidates: Vec<ModelRef> = primary.into_iter().chain(fallback).collect();
            if ctx.policy.decisions_forbidden {
                candidates.retain(|c| c.endpoint != Endpoint::Decisions);
            }
            if ctx.policy.restricted() {
                let plan = plan_with_policy(task, &base, ctx.defaults, ctx.providers, ctx.policy)?;
                return Ok(Route { task, plan });
            }
            let mut iter = candidates.into_iter();
            settings.model = iter.next();
            settings.fallback = iter.collect();
            if settings.model.is_none() {
                return Err(AiStatus::SkippedNoCapableModel);
            }
        }
        RoutingSetting::DecisionsApi => {
            if ctx.policy.restricted() || ctx.policy.decisions_forbidden {
                return Err(AiStatus::SkippedPolicy);
            }
            let model = decisions_model(&base, default);
            settings.model = Some(model);
            settings.fallback = Vec::new();
        }
        RoutingSetting::StructuredOutput { model } => {
            if model.endpoint == Endpoint::Decisions {
                return Err(AiStatus::SkippedNoCapableModel);
            }
            settings.model = Some(model.clone());
            settings.fallback = Vec::new();
            if ctx.policy.restricted() {
                let listed = ctx
                    .providers
                    .get(&model.provider)
                    .and_then(|s| s.models.iter().find(|m| model.matches(&m.model)));
                let allowed = match listed {
                    Some(m) => ctx.policy.allows(&m.model),
                    // Ohne Liste nennt `plan_task` den Grund ihres Fehlens.
                    None => {
                        ctx.policy.local_only
                            && model.provider == OLLAMA
                            && OllamaCloud::named(OLLAMA, &model.model).is_none()
                    }
                };
                if !allowed {
                    return Err(AiStatus::SkippedPolicy);
                }
            }
        }
    }
    let plan = plan_task(task, &settings, ctx.defaults, ctx.providers)?;
    Ok(Route { task, plan })
}
