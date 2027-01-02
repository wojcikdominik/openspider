//! Umgebung eines KI-Laufs: Anbieter (Schlüssel, Basis-URLs), Routing, Preise, Einwilligung, Schwärzung, Begrenzung,
//! Schwelle der Kostenbestätigung, Uhr und Besitzerart.
//!
//! Auflage E8 (K4-29, 08 AI-020 „Kontingentsperre je KI-Lauf“): [`ProviderSetup::adapters`] legt je KI-Lauf **eigene**
//! Adapter-Instanzen an. Die Kontingentsperren (`QuotaLatch`, `OpenAiAccount`, `UnreachableLatch`) hängen an diesen
//! Instanzen; zwei gleichzeitige Läufe teilen deshalb keine Sperre, und ein später gestarteter Lauf beginnt ohne Sperre.
use std::collections::BTreeMap;
use std::sync::Arc;

use os_model::budget::MicroUsd;
use os_model::config::AiAppSettings;
use os_model::Clock;

use crate::adapters::anthropic::{AnthropicAdapter, AnthropicConfig};
use crate::adapters::custom::CustomAdapter;
use crate::adapters::gemini::{GeminiAdapter, GeminiConfig};
use crate::adapters::ollama::cloud::{self, OllamaCloud};
use crate::adapters::ollama::{OllamaAdapter, OllamaConfig};
use crate::adapters::openai_decisions::OpenAiDecisions;
use crate::adapters::openai_responses::{OpenAiAccount, OpenAiConfig, OpenAiHttp, OpenAiResponses};
use crate::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig};
use crate::catalog::{
    Endpoint, PriceKey, PriceTable, ProviderState, TaskDefaults, TaskSettings, TaskType,
};
use crate::cost::Rates;
use crate::custom::net::{resolves_to_loopback, NetGuard};
use crate::custom::{CustomSetup, EndpointExt};
use crate::decisions::exec::{Adapters, PriceLookup};
use crate::decisions::routing::{RoutingContext, RoutingPolicy};
use crate::keys::{AiKeyProvider, AiKeyStore};
use crate::limits::{Limiter, LimitsConfig, TokioClock};
use crate::policy::{ConsentGate, RedactionSettings, Redactor};
use crate::PreviewSwitch;

/// Anbieter der KI-Läufe.
pub const PROVIDERS: [&str; 5] = ["openai", "anthropic", "openrouter", "ollama", "gemini"];

/// Umgebungsvariable der Basis-URL eines Anbieters (INTEG-019: `OPENSPIDER_API_BASE_<ANBIETER>`; nur in Test- und
/// Debug-Builds wirksam, wie die API-Quellen aus 04).
pub fn base_url_env(provider: &str) -> String {
    format!("OPENSPIDER_API_BASE_{}", provider.to_uppercase())
}

/// Zugang zu den Anbietern: HTTP-Client, Schlüssel und Basis-URLs (ohne Basis-URL gilt die Standardadresse des
/// Adapters). Schlüssel erscheinen nie in `Debug`.
#[derive(Clone)]
pub struct ProviderSetup {
    pub client: reqwest::Client,
    /// Anbieter → Schlüssel (`openai`, `anthropic`, `openrouter`, `gemini`).
    pub keys: BTreeMap<String, String>,
    /// Anbieter → Basis-URL (OpenAI einschließlich `/v1`, OpenRouter einschließlich `/api/v1`, Gemini einschließlich
    /// `/v1beta`, Anthropic und Ollama ohne Pfad).
    pub base_urls: BTreeMap<String, String>,
    /// Ollama verwenden (lokal, ohne Schlüssel).
    pub ollama: bool,
    /// Eigene Endpunkte mit Schlüsseln und Netzregel (INTEG-161).
    pub custom: CustomSetup,
}

impl std::fmt::Debug for ProviderSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSetup")
            .field("keys", &self.keys.keys().collect::<Vec<_>>())
            .field(
                "base_urls",
                &self
                    .base_urls
                    .iter()
                    .map(|(p, u)| (p, crate::adapters::shared::strip_userinfo(u)))
                    .collect::<Vec<_>>(),
            )
            .field("ollama", &self.ollama)
            .field("custom", &self.custom)
            .finish()
    }
}

impl ProviderSetup {
    /// Schlüssel aus dem Schlüsselbund bzw. `OPENSPIDER_AI_KEY_<ANBIETER>` (AI-009), Basis-URLs aus den App-Einstellungen
    /// (`provider_endpoints[..].base_url`) und – nur in Test- und Debug-Builds – aus `OPENSPIDER_API_BASE_<ANBIETER>`. Eine
    /// Basis-URL der festen Anbieter in den Einstellungen gilt ebenfalls nur in Test- und Debug-Builds; sonst wird sie
    /// ignoriert und gemeldet (INTEG-161 (1)). Die Server-URL von Ollama gilt immer.
    pub fn from_store(keys: &AiKeyStore, settings: &AiAppSettings) -> Self {
        let mut found = BTreeMap::new();
        for p in AiKeyProvider::ALL {
            if let Ok(Some(k)) = keys.resolve(p) {
                found.insert(p.id().to_string(), k.secret.expose().to_string());
            }
        }
        let mut base_urls = BTreeMap::new();
        for p in PROVIDERS {
            let configured = settings
                .provider_endpoints
                .get(p)
                .and_then(|e| e.base_url.as_deref())
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .map(str::to_string)
                .filter(|_| base_url_allowed(p, cfg!(debug_assertions)));
            let env = cfg!(debug_assertions)
                .then(|| std::env::var(base_url_env(p)).ok())
                .flatten()
                .filter(|u| !u.trim().is_empty());
            if let Some(url) = env.or(configured) {
                base_urls.insert(p.to_string(), url);
            }
        }
        for note in ignored_base_urls(settings, cfg!(debug_assertions)) {
            crate::run::note(note);
        }
        let (endpoints, notes) = crate::custom::usable(settings);
        for note in notes {
            crate::run::note(note);
        }
        Self {
            client: crate::http::client(),
            keys: found,
            ollama: base_urls.contains_key("ollama"),
            base_urls,
            custom: CustomSetup {
                endpoints: endpoints
                    .into_iter()
                    .map(|e| (e.clone(), keys.resolve_custom(e)))
                    .collect(),
                ..CustomSetup::default()
            },
        }
    }

    /// Server-URL von Ollama.
    fn ollama_url(&self) -> &str {
        self.base_urls
            .get("ollama")
            .map_or(crate::adapters::ollama::DEFAULT_BASE_URL, String::as_str)
    }

    /// HTTP-Client für Ollama: unter „Nur lokal“ verbindet er nur mit Loopback (AI-019).
    fn ollama_client(&self) -> reqwest::Client {
        match reqwest::Url::parse(self.ollama_url()) {
            Ok(url) if self.custom.local_only => {
                NetGuard::for_url(&url, true, self.custom.resolver.clone()).client()
            }
            _ => self.client.clone(),
        }
    }

    /// Schlüssel vorhanden (Ollama: nur mit eingestellter Server-URL).
    pub fn has_key(&self, provider: &str) -> bool {
        match provider {
            "ollama" => self.ollama,
            p => self
                .custom
                .ready(p)
                .unwrap_or_else(|| self.keys.contains_key(p)),
        }
    }

    /// Neue Adapter-Instanzen für **einen** KI-Lauf (Auflage E8).
    pub fn adapters(&self) -> AdapterSet {
        let base = |p: &str| self.base_urls.get(p).cloned();
        let openai = self.keys.get("openai").map(|key| {
            let mut config =
                OpenAiConfig::new(crate::adapters::openai_responses::ApiKey::new(key.clone()));
            if let Some(url) = base("openai") {
                config = config.with_base_url(url);
            }
            OpenAiHttp::new(self.client.clone(), config, OpenAiAccount::new())
        });
        AdapterSet {
            decisions: openai.clone().map(OpenAiDecisions::new),
            responses: openai.map(OpenAiResponses::new),
            anthropic: self.keys.get("anthropic").map(|key| {
                let mut config =
                    AnthropicConfig::new(crate::adapters::anthropic::ApiKey::new(key.clone()));
                if let Some(url) = base("anthropic") {
                    config = config.with_base_url(url);
                }
                AnthropicAdapter::new(self.client.clone(), config)
            }),
            openrouter: self.keys.get("openrouter").map(|key| {
                let mut config =
                    OpenRouterConfig::new(crate::adapters::openrouter::ApiKey::new(key.clone()));
                if let Some(url) = base("openrouter") {
                    config = config.with_base_url(url);
                }
                OpenRouterAdapter::new(self.client.clone(), config)
            }),
            ollama: self.ollama.then(|| {
                let mut config = OllamaConfig::new();
                if let Some(url) = base("ollama") {
                    config = config.with_base_url(url);
                }
                OllamaAdapter::new(self.ollama_client(), config)
            }),
            gemini: self.keys.get("gemini").map(|key| {
                let mut config =
                    GeminiConfig::new(crate::adapters::gemini::ApiKey::new(key.clone()));
                if let Some(url) = base("gemini") {
                    config = config.with_base_url(url);
                }
                GeminiAdapter::new(self.client.clone(), config)
            }),
            custom: self.custom.adapters(),
        }
    }
}

/// Adapter-Instanzen eines KI-Laufs.
pub struct AdapterSet {
    pub decisions: Option<OpenAiDecisions>,
    pub responses: Option<OpenAiResponses>,
    pub anthropic: Option<AnthropicAdapter>,
    pub openrouter: Option<OpenRouterAdapter>,
    pub ollama: Option<OllamaAdapter>,
    pub gemini: Option<GeminiAdapter>,
    /// Eigene Endpunkte (INTEG-161).
    pub custom: Vec<CustomAdapter>,
}

impl AdapterSet {
    /// Sicht für `DecisionRun::adapters`.
    pub fn view(&self) -> Adapters<'_> {
        Adapters {
            decisions: self.decisions.as_ref(),
            responses: self.responses.as_ref(),
            anthropic: self.anthropic.as_ref(),
            openrouter: self.openrouter.as_ref(),
            ollama: self.ollama.as_ref(),
            gemini: self.gemini.as_ref(),
            custom: &self.custom,
        }
    }

    /// Kontoablehnungen dieses Laufs je Anbieter (K4-54 (a)) für die Meldung an den Nutzer; die Meldung des Anbieters
    /// ist bereits ohne Schlüssel (K4-102).
    pub fn rejections(&self) -> Vec<(String, crate::adapters::shared::Rejection)> {
        let openai = self
            .decisions
            .as_ref()
            .and_then(|d| d.http().account().rejection())
            .or_else(|| {
                self.responses
                    .as_ref()
                    .and_then(|r| r.http().account().rejection())
            });
        [
            ("openai", openai),
            (
                "anthropic",
                self.anthropic.as_ref().and_then(|a| a.quota().rejection()),
            ),
            (
                "openrouter",
                self.openrouter.as_ref().and_then(|a| a.quota().rejection()),
            ),
            (
                "gemini",
                self.gemini.as_ref().and_then(|a| a.quota().rejection()),
            ),
        ]
        .into_iter()
        .map(|(p, r)| (p.to_string(), r))
        .chain(
            self.custom
                .iter()
                .map(|a| (a.endpoint().name.clone(), a.quota().rejection())),
        )
        .filter_map(|(p, r)| r.map(|r| (p, r)))
        .collect()
    }
}

/// Preise aus der Preistabelle (mitgeliefert bzw. in Test- und Debug-Builds `OPENSPIDER_AI_PRICING_FILE`).
#[derive(Debug, Clone)]
pub struct TablePrices(pub PriceTable);

impl TablePrices {
    /// Tabelle nach AI-010 (Testdatei nur in Test- und Debug-Builds).
    pub fn load() -> Result<Self, String> {
        PriceTable::load(&|k| std::env::var(k).ok())
            .map(Self)
            .map_err(|e| e.to_string())
    }
}

impl PriceLookup for TablePrices {
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
        let endpoint = Endpoint::parse(endpoint)?;
        self.0
            .get(&PriceKey::new(provider, model, endpoint))
            .and_then(|e| e.rates(None).ok())
    }

    fn image_tokens(
        &self,
        provider: &str,
        model: &str,
        endpoint: &str,
    ) -> Option<crate::catalog::ImageTokens> {
        let endpoint = Endpoint::parse(endpoint)?;
        self.0
            .get(&PriceKey::new(provider, model, endpoint))
            .and_then(|e| e.image_tokens.clone())
    }
}

/// Gilt die Basis-URL eines Anbieters aus den Einstellungen? Feste Anbieter nur in Test- und Debug-Builds: Ihr Schlüssel
/// geht sonst nur an die offizielle Adresse (INTEG-161 (1)).
pub fn base_url_allowed(provider: &str, debug_build: bool) -> bool {
    provider == "ollama" || debug_build
}

/// Meldungen zu ignorierten Basis-URLs fester Anbieter (nennen den Anbieter, nicht die Adresse).
pub fn ignored_base_urls(settings: &AiAppSettings, debug_build: bool) -> Vec<String> {
    settings
        .provider_endpoints
        .iter()
        .filter(|(p, e)| {
            !base_url_allowed(p, debug_build)
                && e.base_url.as_deref().is_some_and(|u| !u.trim().is_empty())
        })
        .map(|(p, _)| {
            format!("Basis-URL für {p} in den Einstellungen ignoriert: feste Adresse; andere Adressen als eigenen Endpunkt einrichten")
        })
        .collect()
}

struct CustomPrices {
    inner: Arc<dyn PriceLookup + Send + Sync>,
    settings: AiAppSettings,
}

impl PriceLookup for CustomPrices {
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
        if crate::custom::is_custom(provider) {
            return crate::custom::rates(&self.settings, provider, model);
        }
        // Lokale Modelle kosten nichts; in der Preistabelle stehen sie nicht (AI-006). Der Preis eines Cloud-Modells ist
        // unbekannt; eines, das nur die Modellliste verrät, erkennen die Aufgaben am Modell ([`cloud::rates`]).
        if provider == crate::adapters::ollama::PROVIDER_ID {
            return Some(match OllamaCloud::named(provider, model) {
                Some(_) => cloud::unpriced(),
                None => crate::adapters::ollama::rates(),
            });
        }
        self.inner.rates(provider, model, endpoint)
    }
}

/// Preisquelle mit der Preiswahl der eigenen Endpunkte (AI-010, Nachtrag 22.12.2026) und Kosten 0 für Ollama (AI-006); für
/// beide gilt `inner` nie.
pub fn with_custom_prices(
    inner: Arc<dyn PriceLookup + Send + Sync>,
    settings: &AiAppSettings,
) -> Arc<dyn PriceLookup + Send + Sync> {
    Arc::new(CustomPrices {
        inner,
        settings: settings.clone(),
    })
}

/// Alles, was ein KI-Lauf über die Crawl-Datei hinaus braucht. Wird je Lauf bzw. je Sitzung der Warteschlange gebaut.
#[derive(Clone)]
pub struct RunEnv {
    pub providers: ProviderSetup,
    /// Anbieterzustand für das Routing (Schlüssel und bekannte Modelle).
    pub provider_states: BTreeMap<String, ProviderState>,
    pub defaults: TaskDefaults,
    /// Einstellungen je Aufgabe aus dem Profil (`ai.tasks`).
    pub task_settings: BTreeMap<TaskType, TaskSettings>,
    /// Mindestkonfidenz der lokalen Vorprüfung aus dem Profil (`ai.language_check`, AI-057); `None` = aus.
    pub language_check: Option<f64>,
    pub policy: RoutingPolicy,
    pub limits: LimitsConfig,
    pub prices: Arc<dyn PriceLookup + Send + Sync>,
    pub consent: ConsentGate,
    pub switch: PreviewSwitch,
    pub redaction: RedactionSettings,
    /// „Bestätigung verlangen ab“ (AI-012).
    pub threshold: MicroUsd,
    /// Obergrenze gleichzeitig laufender Requests eines Laufs über alle Anbieter. Was ein Lauf davon nutzt, bestimmen die
    /// Einstellungen der Anbieter, an die er sendet ([`RunEnv::workers`], `DecisionRun`).
    pub concurrency: usize,
    /// Zeitstempel der Protokollzeilen und der Besitzerangaben.
    pub clock: Arc<dyn Clock>,
    /// `owner_kind` des Prozesses (`app`, `cli`, `mcp-stdio`).
    pub owner_kind: &'static str,
}

impl std::fmt::Debug for RunEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunEnv")
            .field("providers", &self.providers)
            .field("switch", &self.switch)
            .field("threshold", &self.threshold)
            .field("owner_kind", &self.owner_kind)
            .finish_non_exhaustive()
    }
}

impl RunEnv {
    /// Adapter dieses Laufs mit den Modelllisten, die vor ihm geladen wurden ([`super::lists`]).
    pub fn adapters(&self) -> AdapterSet {
        let mut set = self.providers.adapters();
        let lists = &self.defaults.loaded;
        if let Some(models) = &lists.anthropic {
            set.anthropic = set.anthropic.map(|a| a.with_models(models));
        }
        if let Some(models) = &lists.openrouter {
            set.openrouter = set.openrouter.map(|a| a.with_models(models));
        }
        if self.policy.local_only || self.policy.eu_only {
            let ollama = self
                .provider_states
                .get(crate::adapters::ollama::PROVIDER_ID);
            let listed = ollama
                .into_iter()
                .flat_map(|s| &s.models)
                .filter(|m| OllamaCloud::of(&m.model).is_some())
                .map(|m| m.model.id.clone())
                .collect();
            set.ollama = set.ollama.map(|a| a.without_cloud(listed));
        }
        set
    }

    /// Preis eines Modells. Bei Ollama zählt, wo das Modell rechnet; das kann nur die Modellliste zeigen (AI-006).
    pub fn rates(&self, model: &crate::provider::Model) -> Option<Rates> {
        if OllamaCloud::of(model).is_some() {
            return Some(cloud::unpriced());
        }
        self.prices
            .rates(&model.provider, &model.id, &model.endpoint)
    }

    /// Routing-Kontext (AI-035).
    pub fn routing(&self) -> RoutingContext<'_> {
        RoutingContext {
            defaults: &self.defaults,
            settings: &self.task_settings,
            providers: &self.provider_states,
            policy: self.policy,
        }
    }

    /// Gleichzeitige Requests eines Laufs, der nur an `provider` sendet (INTEG-005).
    pub fn workers(&self, provider: &str) -> usize {
        self.limits
            .concurrent_requests(provider)
            .min(self.concurrency)
            .max(1)
    }

    /// Begrenzung eines Laufs (eigene Instanz je Lauf).
    pub fn limiter(&self) -> Limiter {
        Limiter::new(self.limits.clone(), Arc::new(TokioClock::new()))
    }

    /// Schwärzung (AI-024).
    pub fn redactor(&self) -> Redactor {
        Redactor::new(self.redaction.clone())
    }

    /// Anbieterzustand aus Katalogmodellen (Preistabelle mit Fähigkeiten) und den Schlüsseln; für CLI und MCP, die keine
    /// Live-Modelllisten kennen (U01/P01 liefern sie in der App).
    pub fn catalog_states(
        prices: &PriceTable,
        providers: &ProviderSetup,
    ) -> BTreeMap<String, ProviderState> {
        let mut out: BTreeMap<String, ProviderState> = PROVIDERS
            .iter()
            .map(|p| {
                (
                    p.to_string(),
                    ProviderState {
                        has_key: providers.has_key(p),
                        models: Vec::new(),
                    },
                )
            })
            .collect();
        for (endpoint, secrets) in &providers.custom.endpoints {
            out.insert(
                endpoint.provider_id(),
                ProviderState {
                    has_key: secrets.is_ready(),
                    models: endpoint.available(),
                },
            );
        }
        for entry in prices.entries() {
            let Some(caps) = entry.capabilities else {
                continue;
            };
            if let Some(state) = out.get_mut(&entry.provider) {
                state.models.push(crate::catalog::AvailableModel {
                    model: crate::provider::Model {
                        provider: entry.provider.clone(),
                        id: entry.model.clone(),
                        endpoint: entry.endpoint.as_str().to_string(),
                        capabilities: caps.into(),
                        capability_source: crate::provider::CapabilitySource::ModelCatalog,
                        reasoning_levels: entry.reasoning_levels(),
                    },
                    max_output_tokens: entry.max_output_tokens,
                });
            }
        }
        out
    }

    /// Umgebung aus den App-Einstellungen für CLI und MCP STDIO (Schlüssel aus `keys`, Einwilligung aus `consent`,
    /// Anbieterzustand aus dem Katalog).
    pub fn from_settings(
        settings: &AiAppSettings,
        config: &os_model::CrawlConfig,
        keys: &AiKeyStore,
        consent: ConsentGate,
        clock: Arc<dyn Clock>,
        owner_kind: &'static str,
    ) -> Result<Self, String> {
        let providers = ProviderSetup::from_store(keys, settings);
        let prices = TablePrices::load()?;
        let provider_states = Self::catalog_states(&prices.0, &providers);
        let limits = LimitsConfig::from_app_settings(settings);
        let concurrency = PROVIDERS
            .iter()
            .map(|p| limits.concurrent_requests(p))
            .chain(
                providers
                    .custom
                    .endpoints
                    .iter()
                    .map(|(e, _)| usize::from(e.effective_concurrency())),
            )
            .sum();
        Ok(Self {
            provider_states,
            defaults: TaskDefaults::bundled().map_err(|e| e.to_string())?,
            task_settings: crate::catalog::choice::settings_from_profile(&config.ai.tasks)
                .map_err(|e| e.to_string())?,
            language_check: config.ai.language_check.active(),
            policy: RoutingPolicy::from_config(&config.ai.policy),
            prices: with_custom_prices(Arc::new(prices), settings),
            consent,
            switch: PreviewSwitch::from_ai_settings(settings),
            redaction: RedactionSettings::from_app_settings(settings).unwrap_or_else(|_| {
                RedactionSettings::from_app_settings_with(
                    &AiAppSettings {
                        redaction_patterns: Vec::new(),
                        ..settings.clone()
                    },
                    &crate::policy::FancyRegexEngine,
                )
                .unwrap_or_else(|_| RedactionSettings::off())
            }),
            threshold: settings.confirmation_threshold,
            concurrency,
            limits,
            providers,
            clock,
            owner_kind,
        }
        .with_policy())
    }

    /// Setzt die Richtlinie aus [`RunEnv::policy`] am Netz und am Anbieterzustand durch (AI-019, Nachtrag 22.12.2026). Nach
    /// jeder Änderung von `provider_states` oder `providers` erneut aufrufen. Ollama auf einem anderen Rechner ist nicht
    /// lokal.
    pub fn with_policy(mut self) -> Self {
        self.providers.custom.local_only = self.policy.local_only;
        if self.policy == RoutingPolicy::default() {
            return self;
        }
        let resolver = self.providers.custom.resolver.clone();
        let mut not_local = Vec::new();
        if !resolves_to_loopback(self.providers.ollama_url(), &*resolver) {
            not_local.push("ollama".to_string());
        }
        for (e, _) in &self.providers.custom.endpoints {
            let local = resolves_to_loopback(&e.base_url, &*resolver);
            if let Some(state) = self.provider_states.get_mut(&e.provider_id()) {
                for m in &mut state.models {
                    m.model.capabilities.local = local;
                }
            }
        }
        for provider in not_local {
            if let Some(state) = self.provider_states.get_mut(&provider) {
                for m in &mut state.models {
                    m.model.capabilities.local = false;
                }
            }
        }
        self
    }
}
