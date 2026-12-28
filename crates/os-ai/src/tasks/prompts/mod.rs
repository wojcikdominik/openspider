//! Eigene KI-Prompts je URL (04 INTEG-162, -163, -164, -166, -172, -173), ausgeführt über die Adapter, das Budget, die
//! Einwilligung, den Cache und das Protokoll aller KI-Läufe (08 AI-001).
//!
//! * [`input`]: aus Prompt und Seitenangaben die gesendeten Teile (Platzhalter, Schwärzung, Kürzung, leere Eingaben).
//! * [`library`]: mitgelieferte Vorlagen, eigene Prompts als Datei.
//! * [`moderation`]: Zugang zur Moderation von OpenAI.
//! * [`run`]: Voranschlag und Lauf, nach dem Crawl als Auftrag, während des Crawls aus der KI-Warteschlange.
//! * [`tester`]: ein Prompt für eine URL, ohne die Ergebnisse des Crawls zu ändern.
//!
//! Form und Prüfung der Prompts stehen in `os_model::ai::prompts`, die Ergebnisse in `os_store::ai::prompt_results`.
mod images;
pub mod input;
pub mod library;
pub mod moderation;
pub mod run;
pub mod tester;

use std::collections::BTreeSet;

use os_model::ai::prompts::{read_prompts, PromptCategory, PromptDef, PromptEntry, PromptIssue};
use os_model::ai::AiStatus;
use os_model::CrawlConfig;

use crate::catalog::{Endpoint, ModelRef, TaskSettings, TaskType};
use crate::decisions::routing::plan_with_policy;
use crate::provider::{Capabilities, CapabilitySource, Model, ReasoningLevel};
use crate::run::{ModelNeed, RunEnv};

/// Aufgabe der Chat-Prompts in Protokoll, Budget, Cache und Einwilligung.
pub const TASK_CHAT: &str = "prompt";
/// Aufgabe der Moderation.
pub const TASK_MODERATION: &str = "moderation";
/// In `AiRunArgs::tasks`: `prompt` = alle Prompts, `prompt:<id>` = dieser.
pub const SELECT_PREFIX: &str = "prompt:";

/// Aufgabe eines Prompts. Embedding-Prompts teilen sie mit den übrigen Embeddings (08 AI-011).
pub fn task_of(category: PromptCategory) -> &'static str {
    match category {
        PromptCategory::Chat => TASK_CHAT,
        PromptCategory::Embeddings => crate::embeddings::TASK,
        PromptCategory::Moderation => TASK_MODERATION,
    }
}

/// Endpunkt eines Prompts, wie er im Protokoll und in der Preistabelle steht.
pub fn endpoint_of(def: &PromptDef, category: PromptCategory) -> &'static str {
    match (category, def.provider.as_str()) {
        (PromptCategory::Moderation, _) => moderation::ENDPOINT,
        (PromptCategory::Embeddings, _) => Endpoint::Embeddings.as_str(),
        (PromptCategory::Chat, "openai") => Endpoint::Responses.as_str(),
        (PromptCategory::Chat, "anthropic") => Endpoint::Messages.as_str(),
        (PromptCategory::Chat, _) => Endpoint::ChatCompletions.as_str(),
    }
}

/// Ein Prompt, der in diesem Lauf nicht oder nur teilweise läuft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptNotice {
    pub id: String,
    pub name: String,
    pub issue: PromptIssue,
}

impl PromptNotice {
    pub fn message_de(&self) -> String {
        format!("{}: {}", self.name, self.issue.message_de())
    }
    pub fn message_en(&self) -> String {
        format!("{}: {}", self.name, self.issue.message_en())
    }
}

/// Prompts eines Laufs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActivePrompts {
    pub prompts: Vec<PromptDef>,
    pub notices: Vec<PromptNotice>,
}

impl ActivePrompts {
    /// Nimmt Prompts mit Bild-Eingabe heraus und meldet sie: Dieser Lauf kann keine Bilder laden, weil der Crawl noch läuft
    /// oder der Aufrufer keinen Lader hat (08 AI-026).
    pub(crate) fn hold_images(&mut self, cfg: &CrawlConfig) {
        self.hold(cfg, |p| {
            p.takes_image().then_some(PromptIssue::ImagesNotLoadable)
        });
    }

    /// Segmente, auf die Prompts beschränkt sind.
    pub(crate) fn segments(&self) -> BTreeSet<String> {
        let segments = self.prompts.iter().filter_map(PromptDef::segment);
        segments.map(str::to_string).collect()
    }

    /// Nimmt Prompts heraus, deren Segment noch keine Zuordnung hat (INTEG-165), und meldet sie. Während des Crawls gilt das für
    /// alle ([`Self::segments`]): Die Zuordnung entsteht erst mit der Analyse nach dem Crawl (CRAWL-134).
    pub(crate) fn hold_segments(&mut self, cfg: &CrawlConfig, pending: &BTreeSet<String>) {
        self.hold(cfg, |p| {
            let segment = p.segment().filter(|s| pending.contains(*s))?;
            Some(PromptIssue::SegmentPending(segment.to_string()))
        });
    }

    fn hold(&mut self, cfg: &CrawlConfig, reason: impl Fn(&PromptDef) -> Option<PromptIssue>) {
        let entries = read_prompts(cfg, &cfg.ai.prompts);
        let notices = &mut self.notices;
        self.prompts.retain(|p| {
            let Some(issue) = reason(p) else {
                return true;
            };
            let entry = entries.iter().find(|e| e.id == p.id);
            notices.push(PromptNotice {
                id: p.id.clone(),
                name: entry.map_or_else(|| p.id.clone(), |e| e.display_name.clone()),
                issue,
            });
            false
        });
    }
}

/// Eingeschaltete Prompts des Profils (nur bei `ai.enabled`), eingeschränkt auf die Kennungen `only` (leer = alle).
pub fn active_prompts(cfg: &CrawlConfig, only: &[String]) -> ActivePrompts {
    let mut out = ActivePrompts::default();
    if !cfg.ai.enabled {
        return out;
    }
    let entries = read_prompts(cfg, &cfg.ai.prompts);
    for (i, entry) in entries.iter().enumerate() {
        if !entry.enabled() || !(only.is_empty() || only.contains(&entry.id)) {
            continue;
        }
        let over_limit = i >= os_model::ai::prompts::MAX_PROMPTS;
        out.notices.extend(notices(entry));
        if let Some(def) = entry.runnable().filter(|_| !over_limit) {
            out.prompts.push(def.clone());
        }
    }
    out
}

fn notices(entry: &PromptEntry) -> impl Iterator<Item = PromptNotice> + '_ {
    entry.issues.iter().map(|issue| PromptNotice {
        id: entry.id.clone(),
        name: entry.display_name.clone(),
        issue: issue.clone(),
    })
}

/// Modell eines Prompts und dessen Ausgabegrenze.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptModel {
    pub model: Model,
    pub output_limit: Option<u64>,
}

/// Modell eines Prompts für [`crate::run::ModelListLoader`]; `None` für Moderation, deren Modell keine Liste braucht.
pub fn model_need(def: &PromptDef) -> Option<ModelNeed> {
    let category = def
        .category()
        .filter(|c| *c != PromptCategory::Moderation)?;
    let endpoint = Endpoint::parse(endpoint_of(def, category))?;
    Some(ModelNeed {
        consent_task: task_of(category).to_string(),
        task: None,
        candidates: vec![ModelRef::new(&def.provider, &def.model, endpoint)],
        any_ollama: false,
    })
}

/// Prüft Schlüssel, Modell, Fähigkeit und Anbieterrichtlinie (08 AI-011, AI-019). Ein Prompt nennt genau ein Modell; ein Wechsel auf ein
/// anderes findet nie statt. Fehler ist der Status aller Einträge.
pub fn model_of(env: &RunEnv, def: &PromptDef) -> Result<PromptModel, AiStatus> {
    let category = def.category().ok_or(AiStatus::SkippedNoCapableModel)?;
    if category == PromptCategory::Moderation {
        let model = Model {
            provider: def.provider.clone(),
            id: def.model.clone(),
            endpoint: moderation::ENDPOINT.into(),
            capabilities: Capabilities {
                text: true,
                ..Capabilities::default()
            },
            capability_source: CapabilitySource::ModelCatalog,
            reasoning_levels: Vec::new(),
        };
        return if !env.policy.allows(&model) {
            Err(AiStatus::SkippedPolicy)
        } else if !env
            .provider_states
            .get(&def.provider)
            .is_some_and(|s| s.has_key)
        {
            Err(AiStatus::MissingApiKey)
        } else {
            Ok(PromptModel {
                model,
                output_limit: None,
            })
        };
    }
    let endpoint =
        Endpoint::parse(endpoint_of(def, category)).ok_or(AiStatus::SkippedNoCapableModel)?;
    let wanted = ModelRef::new(&def.provider, &def.model, endpoint);
    // Die Modellwahl kennt keine eigene Aufgabe für Prompts; diese verlangt wie ein Chat-Prompt nur Text.
    let task = match category {
        PromptCategory::Embeddings => TaskType::Embedding,
        _ => TaskType::LlmsSummary,
    };
    let settings = TaskSettings {
        model: Some(wanted.clone()),
        reasoning: Some(ReasoningLevel::ModelDefault),
        ..TaskSettings::default()
    };
    let plan = plan_with_policy(
        task,
        &settings,
        &env.defaults,
        &env.provider_states,
        env.policy,
    )?;
    if plan.model_ref != wanted {
        return Err(AiStatus::SkippedPolicy);
    }
    if def.takes_image() && !plan.model.capabilities.vision {
        return Err(AiStatus::SkippedNoCapableModel);
    }
    Ok(PromptModel {
        model: plan.model,
        output_limit: plan.model_output_limit,
    })
}
