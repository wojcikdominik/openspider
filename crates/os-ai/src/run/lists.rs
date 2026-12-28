//! Fehlende Modelllisten vor einem KI-Lauf (08 AI-011, Klarstellung 27.12.2026).
//!
//! Welche Modelle Anthropic, OpenRouter, Ollama und (bei Embeddings) Gemini mit welchen Fähigkeiten haben, meldet nur der
//! Anbieter selbst. Ohne seine Liste gilt für die Modellwahl kein Modell als geeignet. [`ModelListLoader::prepare`] lädt
//! deshalb vor dem Lauf die Listen, ohne die die Modellwahl nicht entscheiden kann:
//! * nur für einen Anbieter aus Modellwahl und Ersatzliste, solange kein früherer Kandidat bereits passt, nur mit Schlüssel
//!   (Ollama: mit Server-URL) und nur mit einer Einwilligung für diese Aufgabe (AI-018),
//! * je Anbieter höchstens ein Abruf, auch bei gleichzeitigen Läufen ([`ModelListCache`]); die Liste gilt bis zum
//!   Programmende bzw. bis Schlüssel oder Adresse sich ändern,
//! * ein gescheiterter Abruf wird nicht gemerkt; sein Status (AI-020) steht statt `Skipped (no capable model)` an den
//!   Einträgen ([`TaskDefaults::list_error`](crate::catalog::TaskDefaults::list_error)).
//!
//! OpenAI fehlt absichtlich: Seine Liste nennt keine Fähigkeiten, sie stehen im Katalog (AI-003). Modelle eigener
//! Endpunkte stehen in den Einstellungen.
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use os_model::ai::AiStatus;

use super::env::{AdapterSet, ProviderSetup, RunEnv};
use crate::adapters::anthropic::AnthropicModel;
use crate::adapters::ollama::cloud::OllamaCloud;
use crate::adapters::openrouter::OpenRouterModel;
use crate::catalog::{
    validate_assignment, AvailableModel, Endpoint, ModelRef, ProviderState, TaskDefaults,
    TaskSettings, TaskType,
};
use crate::cost::Rates;
use crate::custom::is_custom;
use crate::decisions::exec::{ActiveQuestion, ControlState, PriceLookup, RunControl};
use crate::decisions::routing::{task_of, RoutingSetting};
use crate::limits::AttemptFailure;
use crate::policy::{ConsentKey, FieldSet};
use crate::provider::{Capabilities, CapabilitySource, Model, ReasoningLevel};

/// Frist eines Abrufs; dieselbe wie beim Verbinden (INTEG-001).
pub const LIST_TIMEOUT: Duration = Duration::from_secs(30);

const OLLAMA: &str = "ollama";
const OPENROUTER: &str = "openrouter";

/// Meldet nur der Anbieter selbst, welche Modelle mit welchen Fähigkeiten es gibt?
pub fn needs_live_list(provider: &str) -> bool {
    matches!(provider, "anthropic" | "gemini" | OLLAMA | OPENROUTER)
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ergebnis der Abrufe für einen Lauf: Fehler je Anbieter und die Listen, die seine Adapter sonst selbst noch einmal
/// abrufen würden (Aufwand je Modell, AI-002, AI-005).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LoadedLists {
    pub(crate) errors: BTreeMap<String, AiStatus>,
    pub(crate) anthropic: Option<Arc<Vec<AnthropicModel>>>,
    pub(crate) openrouter: Option<Arc<Vec<OpenRouterModel>>>,
}

impl LoadedLists {
    fn keep(&mut self, list: &CachedList) {
        self.anthropic = list.anthropic.clone().or(self.anthropic.take());
        self.openrouter = list.openrouter.clone().or(self.openrouter.take());
    }
}

#[derive(Debug, Clone, Default)]
struct CachedList {
    anthropic: Option<Arc<Vec<AnthropicModel>>>,
    openrouter: Option<Arc<Vec<OpenRouterModel>>>,
    models: Vec<AvailableModel>,
    /// Preise aus der Liste (OpenRouter, AI-005) je Modell.
    rates: BTreeMap<String, Rates>,
    /// Prüfwert über Adresse und Schlüssel des Abrufs; `None` nach „Verbinden“ (gilt bis „Trennen“).
    access: Option<u64>,
}

impl CachedList {
    fn serves(&self, raw: bool) -> bool {
        !raw || self.openrouter.is_some()
    }
}

/// Abrufe eines Anbieters: Wer auf einen laufenden Abruf wartet, übernimmt dessen Ergebnis.
#[derive(Default)]
struct Slot {
    turn: tokio::sync::Mutex<()>,
    /// Zahl beendeter Abrufe und Fehler des letzten.
    last: Mutex<(u64, Option<AiStatus>)>,
}

/// Geladene Modelllisten dieses Prozesses; nur im Arbeitsspeicher.
#[derive(Default)]
pub struct ModelListCache {
    lists: Mutex<BTreeMap<String, CachedList>>,
    slots: Mutex<BTreeMap<(String, u64), Arc<Slot>>>,
}

impl ModelListCache {
    /// Ersetzt die Liste eines Anbieters („Verbinden“).
    pub fn set(&self, provider: &str, models: Vec<AvailableModel>) {
        let list = CachedList {
            models,
            ..CachedList::default()
        };
        locked(&self.lists).insert(provider.to_string(), list);
    }

    /// Vergisst die Liste eines Anbieters („Trennen“, geänderter Schlüssel).
    pub fn remove(&self, provider: &str) {
        locked(&self.lists).remove(provider);
    }

    /// Alle geladenen Listen.
    pub fn all(&self) -> BTreeMap<String, Vec<AvailableModel>> {
        locked(&self.lists)
            .iter()
            .map(|(p, l)| (p.clone(), l.models.clone()))
            .collect()
    }

    /// Geladene Listen, die zu Schlüssel und Adresse dieses Laufs gehören.
    pub fn current(&self, providers: &ProviderSetup) -> BTreeMap<String, Vec<AvailableModel>> {
        let mut lists = self.all();
        lists.retain(|p, _| self.get(p, access(providers, p)).is_some());
        lists
    }

    /// OpenRouter-Preise einer vor einem Lauf geladenen Liste, je Modell.
    pub fn openrouter_rates(&self) -> BTreeMap<String, Rates> {
        locked(&self.lists)
            .get(OPENROUTER)
            .map(|l| l.rates.clone())
            .unwrap_or_default()
    }

    fn get(&self, provider: &str, access: u64) -> Option<CachedList> {
        locked(&self.lists)
            .get(provider)
            .filter(|l| l.access.is_none_or(|a| a == access))
            .cloned()
    }

    fn slot(&self, provider: &str, access: u64) -> Arc<Slot> {
        locked(&self.slots)
            .entry((provider.to_string(), access))
            .or_default()
            .clone()
    }
}

/// Was ein Lauf an Modellen braucht: die Kandidaten einer Aufgabe bzw. eines eigenen Prompts in ihrer Reihenfolge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelNeed {
    /// Aufgabe der Einwilligung (AI-018).
    pub consent_task: String,
    /// Aufgabe, deren Fähigkeiten das Modell braucht; `None` = nur das Modell selbst muss bekannt sein.
    pub task: Option<TaskType>,
    pub candidates: Vec<ModelRef>,
    /// Danach passt jedes Ollama-Modell („Nur lokal“, AI-019).
    pub any_ollama: bool,
}

/// Kandidaten einer Aufgabe: Modellwahl des Profils bzw. Standard, dann die Ersatzliste (AI-011).
pub fn candidates<'a>(
    defaults: &'a TaskDefaults,
    settings: Option<&'a TaskSettings>,
    task: TaskType,
) -> impl Iterator<Item = &'a ModelRef> {
    let default = defaults.get(task);
    let (first, rest) = match settings {
        Some(s) if s.model.is_some() => (&s.model, &s.fallback),
        _ => (&default.model, &default.fallback),
    };
    first.iter().chain(rest)
}

/// Bedarf einer Aufgabe.
pub fn task_need(env: &RunEnv, task: TaskType) -> ModelNeed {
    ModelNeed {
        consent_task: task.as_str().to_string(),
        task: Some(task),
        candidates: candidates(&env.defaults, env.task_settings.get(&task), task)
            .cloned()
            .collect(),
        any_ollama: env.policy.local_only,
    }
}

/// Bedarf der aktiven Fragen (AI-035), gleiche nur einmal.
pub fn question_needs(env: &RunEnv, questions: &[ActiveQuestion]) -> Vec<ModelNeed> {
    let mut out: Vec<ModelNeed> = Vec::new();
    for q in questions {
        let mut need = task_need(env, task_of(&q.def));
        match &q.routing {
            RoutingSetting::Automatic => {}
            // Nur OpenAI, dessen Modelle der Katalog kennt.
            RoutingSetting::DecisionsApi => continue,
            RoutingSetting::StructuredOutput { model } => need.candidates = vec![model.clone()],
        }
        if !out.contains(&need) {
            out.push(need);
        }
    }
    out
}

/// Umgebung mit den Listen, die [`ModelListLoader::prepare`] geladen hat.
#[derive(Debug, Clone)]
pub struct PreparedEnv {
    pub env: RunEnv,
    /// Der Preis eines Kandidaten ist erst jetzt bekannt. Der Voranschlag davor konnte ihn nicht nennen; eine dort erteilte
    /// Bestätigung gilt deshalb nicht (AI-012).
    pub new_prices: bool,
}

/// Lädt fehlende Modelllisten vor einem Lauf (siehe Moduldokumentation).
#[derive(Clone)]
pub struct ModelListLoader {
    cache: Arc<ModelListCache>,
    limit: Duration,
}

impl std::fmt::Debug for ModelListLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelListLoader").finish_non_exhaustive()
    }
}

impl ModelListLoader {
    pub fn new(cache: Arc<ModelListCache>, limit: Duration) -> Self {
        Self { cache, limit }
    }

    /// Ergänzt die Umgebung um die fehlenden Listen für `needs`. Ohne Bedarf geht nichts hinaus.
    pub async fn prepare(&self, mut env: RunEnv, needs: &[ModelNeed]) -> PreparedEnv {
        let mut new_prices = false;
        if !env.switch.is_on() {
            return PreparedEnv { env, new_prices };
        }
        // Anbieter, deren Abruf in diesem Aufruf schon feststeht (geladen oder gescheitert).
        let mut settled: BTreeSet<(String, bool)> = BTreeSet::new();
        // Davon erst jetzt abgerufen: Preise daraus kannte der Voranschlag nicht.
        let mut fetched: BTreeSet<String> = BTreeSet::new();
        let mut rates = BTreeMap::new();
        for need in needs {
            for (provider, model) in steps(&env, need) {
                if let Some(list) = self.cache.get(&provider, access(&env.providers, &provider)) {
                    env.defaults.loaded.keep(&list);
                }
                let raw = needs_raw(&provider, model);
                let priced = !raw || env.defaults.loaded.openrouter.is_some();
                if priced && model.is_some_and(|m| usable(&env, need, m)) {
                    break;
                }
                if !env
                    .provider_states
                    .get(&provider)
                    .is_some_and(|s| s.has_key)
                    || !needs_live_list(&provider)
                {
                    continue;
                }
                if !settled.contains(&(provider.clone(), raw)) {
                    let access = access(&env.providers, &provider);
                    let known = self.cache.get(&provider, access).filter(|l| l.serves(raw));
                    if known.is_none() && !may_list(&env, &provider, &need.consent_task) {
                        env.defaults
                            .loaded
                            .errors
                            .insert(provider.clone(), AiStatus::PendingConsent);
                        continue;
                    }
                    settled.insert((provider.clone(), raw));
                    let loaded = match known {
                        Some(list) => Ok(list),
                        None => {
                            fetched.insert(provider.clone());
                            self.load(&env.providers, &provider, access, raw).await
                        }
                    };
                    match loaded {
                        Ok(list) => {
                            env.defaults.loaded.keep(&list);
                            env.defaults.loaded.errors.remove(&provider);
                            if let Some(state) = env.provider_states.get_mut(&provider) {
                                merge(state, list.models);
                            }
                            rates.extend(list.rates);
                        }
                        Err(status) => {
                            env.defaults.loaded.errors.insert(provider.clone(), status);
                        }
                    }
                }
                let Some(model) = model else { continue };
                new_prices |= provider == OPENROUTER
                    && fetched.contains(&provider)
                    && rates.contains_key(&model.model)
                    && env
                        .prices
                        .rates(&provider, &model.model, model.endpoint.as_str())
                        .is_none();
                if usable(&env, need, model) {
                    break;
                }
            }
        }
        if !rates.is_empty() {
            env.prices = Arc::new(ListPrices {
                inner: env.prices.clone(),
                rates,
            });
        }
        if !settled.is_empty() {
            env = env.with_policy();
        }
        PreparedEnv { env, new_prices }
    }

    /// Wie [`Self::prepare`] für einen Lauf über die Crawl-Datei `path`: Pause, Stopp und Schließen der Datei beenden das
    /// Warten sofort (`None`; nichts von den Seiten ging hinaus).
    pub async fn prepare_for(
        &self,
        env: RunEnv,
        needs: &[ModelNeed],
        path: &Path,
    ) -> Option<PreparedEnv> {
        let control = RunControl::new();
        let _registered = super::controls().register(path, control.clone());
        let mut state = control.subscribe();
        tokio::select! {
            prepared = self.prepare(env, needs) => Some(prepared),
            _ = state.wait_for(|s| *s != ControlState::Running) => None,
        }
    }

    /// Umgebung für Voranschlag und Datenflussübersicht, die nichts senden (AI-012): Fehlt die Liste eines Kandidaten, gilt
    /// er als geeignet. Den Request gibt erst der Lauf frei, nachdem er die Liste geladen hat.
    pub fn assume(&self, mut env: RunEnv, needs: &[ModelNeed]) -> RunEnv {
        for model in needs.iter().flat_map(|n| &n.candidates) {
            let known = |s: &ProviderState| s.models.iter().any(|m| model.matches(&m.model));
            if !needs_live_list(&model.provider) {
                continue;
            }
            if let Some(list) = self
                .cache
                .get(&model.provider, access(&env.providers, &model.provider))
            {
                env.defaults.loaded.keep(&list);
                continue;
            }
            if let Some(state) = env.provider_states.get_mut(&model.provider) {
                if state.has_key && !known(state) {
                    state.models.push(assumed_model(model));
                }
            }
        }
        env.with_policy()
    }

    async fn load(
        &self,
        providers: &ProviderSetup,
        provider: &str,
        access: u64,
        raw: bool,
    ) -> Result<CachedList, AiStatus> {
        let slot = self.cache.slot(provider, access);
        let before = locked(&slot.last).0;
        let _turn = slot.turn.lock().await;
        if let Some(list) = self.cache.get(provider, access).filter(|l| l.serves(raw)) {
            return Ok(list);
        }
        {
            let last = locked(&slot.last);
            if let (true, Some(status)) = (last.0 != before, &last.1) {
                return Err(status.clone());
            }
        }
        let fetched = tokio::time::timeout(self.limit, fetch(providers.adapters(), provider))
            .await
            .unwrap_or(Err(AiStatus::Timeout {
                seconds: self.limit.as_secs(),
            }))
            .map_err(|status| without_keys(status, providers));
        let mut last = locked(&slot.last);
        last.0 += 1;
        last.1 = fetched.as_ref().err().cloned();
        drop(last);
        match fetched {
            Ok(list) => {
                let list = CachedList {
                    access: Some(access),
                    ..list
                };
                locked(&self.cache.lists).insert(provider.to_string(), list.clone());
                Ok(list)
            }
            Err(status) => {
                super::note(format!(
                    "Modellliste von {provider} nicht geladen: {status}"
                ));
                Err(status)
            }
        }
    }
}

/// Darf der Lauf die Modellliste abrufen? Bei Ollama genügt die Einwilligung für ein lokales oder ein Cloud-Modell: Der Abruf
/// geht an den eingestellten Server, trägt keine Inhalte und zeigt erst, wo ein Modell rechnet.
fn may_list(env: &RunEnv, provider: &str, task: &str) -> bool {
    let key = ConsentKey::new(provider, task, FieldSet::default());
    env.consent.check(&key).is_granted()
        || provider == OLLAMA && env.consent.any_for(provider, task)
}

/// Den Preis eines Embedding-Modells von OpenRouter kennt nur die Liste selbst; „Verbinden“ behält davon die Modelle.
fn needs_raw(provider: &str, model: Option<&ModelRef>) -> bool {
    provider == OPENROUTER && model.is_some_and(|m| m.endpoint == Endpoint::Embeddings)
}

/// Kandidaten in Reihenfolge; ohne Modell steht am Ende Ollama als Ganzes. Unter einer Richtlinie zählen nur Anbieter, die
/// sie zulassen kann, und keine Modelle in Ollamas Cloud (AI-019).
fn steps<'a>(env: &RunEnv, need: &'a ModelNeed) -> Vec<(String, Option<&'a ModelRef>)> {
    let restricted = env.policy.local_only || env.policy.eu_only;
    need.candidates
        .iter()
        .filter(|m| !restricted || m.provider == OLLAMA || is_custom(&m.provider))
        .filter(|m| !restricted || OllamaCloud::named(&m.provider, &m.model).is_none())
        .filter(|m| !(env.policy.decisions_forbidden && m.endpoint == Endpoint::Decisions))
        .map(|m| (m.provider.clone(), Some(m)))
        .chain(need.any_ollama.then(|| (OLLAMA.to_string(), None)))
        .collect()
}

/// Kann die Modellwahl diesen Kandidaten jetzt nehmen?
fn usable(env: &RunEnv, need: &ModelNeed, model: &ModelRef) -> bool {
    env.provider_states.get(&model.provider).is_some_and(|s| {
        s.has_key
            && s.models.iter().any(|m| {
                model.matches(&m.model)
                    && need
                        .task
                        .is_none_or(|task| validate_assignment(task, &m.model).is_ok())
            })
    })
}

fn merge(state: &mut ProviderState, models: Vec<AvailableModel>) {
    state.models.retain(|old| {
        !models
            .iter()
            .any(|m| m.model.id == old.model.id && m.model.endpoint == old.model.endpoint)
    });
    state.models.extend(models);
}

/// Ein Kandidat, dessen Fähigkeiten ohne Liste niemand kennt, als geeignet angenommen.
pub fn assumed_model(model: &ModelRef) -> AvailableModel {
    use ReasoningLevel::*;
    let embeddings = model.endpoint == Endpoint::Embeddings;
    let cloud = OllamaCloud::named(&model.provider, &model.model);
    AvailableModel {
        model: Model {
            provider: model.provider.clone(),
            id: model.model.clone(),
            endpoint: model.endpoint.as_str().to_string(),
            capabilities: Capabilities {
                text: !embeddings,
                structured_output: !embeddings && cloud.is_none(),
                vision: !embeddings,
                embeddings,
                local: model.provider == OLLAMA && cloud.is_none(),
                ..Capabilities::default()
            },
            capability_source: match cloud {
                Some(c) => CapabilitySource::OllamaCloud {
                    remote_host: c.remote_host,
                },
                None => CapabilitySource::ModelCatalog,
            },
            reasoning_levels: vec![Off, Minimal, Low, Medium, High, XHigh, Max],
        },
        max_output_tokens: None,
    }
}

/// Prüfwert über Adresse und Schlüssel; nur zum Vergleich im Arbeitsspeicher.
fn access(providers: &ProviderSetup, provider: &str) -> u64 {
    let mut h = DefaultHasher::new();
    providers.base_urls.get(provider).hash(&mut h);
    providers.keys.get(provider).hash(&mut h);
    h.finish()
}

/// Die Adapter maskieren ihren Schlüssel selbst (K4-102); hier zusätzlich jeden, den der Lauf kennt (AI-009).
fn without_keys(status: AiStatus, providers: &ProviderSetup) -> AiStatus {
    match status {
        AiStatus::HttpError { code, message } => AiStatus::HttpError {
            code,
            message: providers
                .keys
                .values()
                .fold(message, |text, key| crate::keys::redact_key(&text, key)),
        },
        other => other,
    }
}

/// Status eines gescheiterten Abrufs nach AI-020.
fn status_of(failure: AttemptFailure) -> AiStatus {
    failure.error.status().unwrap_or(AiStatus::ConnectionFailed)
}

/// Genau eine Modellliste, ohne Wiederholung (wie beim Verbinden).
async fn fetch(adapters: AdapterSet, provider: &str) -> Result<CachedList, AiStatus> {
    let mut list = CachedList::default();
    match provider {
        "anthropic" => {
            let a = adapters.anthropic.as_ref().ok_or(AiStatus::MissingApiKey)?;
            let models = a.list_models().await.map_err(status_of)?;
            list.models = models
                .iter()
                .map(|m| AvailableModel {
                    model: m.to_model(),
                    max_output_tokens: m.max_tokens,
                })
                .collect();
            list.anthropic = Some(Arc::new(models));
        }
        OPENROUTER => {
            let a = adapters
                .openrouter
                .as_ref()
                .ok_or(AiStatus::MissingApiKey)?;
            let models = a.list_models().await.map_err(status_of)?;
            for m in &models {
                if let Some(rates) = m.rates() {
                    list.rates.insert(m.id.clone(), rates);
                }
                list.models.push(AvailableModel {
                    model: m.to_model(),
                    max_output_tokens: m.max_completion_tokens,
                });
            }
            list.openrouter = Some(Arc::new(models));
        }
        "gemini" => {
            let table = super::env::TablePrices::load()
                .map_err(|_| AiStatus::SkippedNoCapableModel)?
                .0;
            let a = adapters
                .gemini
                .ok_or(AiStatus::MissingApiKey)?
                .with_capabilities(table.capability_lookup("gemini", Endpoint::ChatCompletions))
                .with_reasoning_levels(table.reasoning_lookup("gemini", Endpoint::ChatCompletions));
            for m in a.list_models().await.map_err(status_of)? {
                list.models.push(AvailableModel {
                    model: a.to_model(&m),
                    max_output_tokens: m.output_token_limit,
                });
            }
        }
        OLLAMA => {
            let a = adapters.ollama.as_ref().ok_or(AiStatus::MissingApiKey)?;
            for m in a.list_models().await.map_err(status_of)? {
                list.models
                    .extend(a.choices(&m).into_iter().map(|model| AvailableModel {
                        model,
                        max_output_tokens: None,
                    }));
            }
        }
        _ => return Err(AiStatus::SkippedNoCapableModel),
    }
    Ok(list)
}

/// Preise des Laufs, ergänzt um die der eben geladenen OpenRouter-Liste (AI-005); eine Überschreibung des Nutzers geht vor.
struct ListPrices {
    inner: Arc<dyn PriceLookup + Send + Sync>,
    rates: BTreeMap<String, Rates>,
}

impl PriceLookup for ListPrices {
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
        self.inner.rates(provider, model, endpoint).or_else(|| {
            let listed = provider == OPENROUTER && endpoint == Endpoint::ChatCompletions.as_str();
            listed.then(|| self.rates.get(model).cloned()).flatten()
        })
    }

    fn image_tokens(
        &self,
        provider: &str,
        model: &str,
        endpoint: &str,
    ) -> Option<crate::catalog::ImageTokens> {
        self.inner.image_tokens(provider, model, endpoint)
    }
}
