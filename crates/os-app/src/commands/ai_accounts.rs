//! KI-Konten in der Service-Schicht (M4-U03, 1.1-Teil): Schlüssel je Anbieter, „Verbinden“/Verbindungstest,
//! Modellanzahl, OpenRouter-Kontostand, Fähigkeitsmatrix, Preistabelle mit Nutzerüberschreibungen und die Server-URL von
//! Ollama (gemeinsames Feld `aiApp.providerEndpoints.ollama.baseUrl`, gespeichert über `settings.set`).
//!
//! Commands (Vertrag aus `ai_catalog`, Plan M4 3.3; der Katalog kennt im Bereich `ai.accounts*` genau zwei Commands):
//! - `ai.accountsList` (void → JSON [`AccountsView`]): Konten mit Status (INTEG-001), Schlüsselzustand ohne Wert
//!   (maskiert, Herkunft „aus Umgebungsvariable“, AI-009/INTEG-002), Modellanzahl, Kontostand (AI-005) und alle bekannten
//!   Modelle mit Fähigkeiten (AI-001) und Preisen (AI-010).
//! - `ai.accountsTest` (JSON → Operation, Ergebnis JSON): eine Aktion je Aufruf – `connect` (Standard; genau ein
//!   Test-Request = Modellliste, 30-s-Frist, danach bei OpenRouter der Kontostand über `/key`, der nicht als Test-Request
//!   zählt), `disconnect`, `saveKey`, `removeKey`, `setPrice`, `removePrice`, `resetPrices`. Ergebnis ist die Sicht
//!   [`AccountsView`] nach der Aktion.
//!
//! Beide antworten mit Schalter „KI (Vorschau)“ aus mit dem Fehler der übrigen KI-Commands (`err-ai-preview-off`).
//!
//! Schlüssel liest und schreibt ausschließlich `os_ai::keys` über den `SecretStoreMut` der App (Tests und Bridge: immer
//! `MemorySecretStore`); dieses Modul gibt nie einen Schlüssel zurück, protokolliert ihn nicht und schreibt ihn in keine
//! Datei. Die Nutzerüberschreibungen der Preise liegen in `<Einstellungsordner>/ai-price-overrides.json` (keine Geheimnisse;
//! Speicherort vorläufig, Bericht M4-U03).
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures_util::future::BoxFuture;
use os_ai::adapters::ollama::cloud::OllamaCloud;
use os_ai::adapters::ollama::{ConnectionError, DEFAULT_BASE_URL as OLLAMA_DEFAULT_URL};
use os_ai::adapters::openrouter::{format_micro_usd, KeyBalance, OpenRouterModel, Remaining};
use os_ai::catalog::{
    AvailableModel, CivilDate, Endpoint, PriceCatalog, PriceKey, PriceOverride, PriceTable,
    ResolvedPrice,
};
use os_ai::cost::rates::fraction_to_ppm;
use os_ai::keys::{AiKeyProvider, AiKeyStore, ApiKeySecret, KeySource, KeyStatus, SaveOutcome};
use os_ai::limits::AttemptFailure;
use os_ai::provider::{Capabilities, Model, ProviderError};
use os_ai::run::ProviderSetup;
use serde_json::Value;

use crate::dto::ai_accounts::{
    AccountError, AccountState, AccountView, AccountsTestArgs, AccountsView, BalanceView,
    CapabilitiesView, KeyView, ModelView, PriceInput, PriceView,
};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, Handler};
use crate::runtime::error::{internal, parse_args, to_json};
use crate::{App, CallCtx};

/// Bezeichnung der Operation von `ai.accountsTest`.
pub const OP_LABEL: &str = "op-ai-accounts";
/// Frist des Test-Requests (INTEG-001).
pub const TEST_TIMEOUT: Duration = os_ai::run::LIST_TIMEOUT;
/// Anbieter des Bereichs „KI“ in Anzeigereihenfolge (AI-009, Nachtrag 28.11.2026: Gemini ab 1.2).
pub const PROVIDERS: [&str; 5] = ["anthropic", "openai", "openrouter", "ollama", "gemini"];
/// Datei der Preisüberschreibungen im Einstellungsordner der App.
pub const OVERRIDES_FILE: &str = "ai-price-overrides.json";

/// Ereignisse des Statusautomaten (INTEG-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnEvent {
    /// Klick „Verbinden“.
    Connect,
    /// Test-Request mit HTTP 2xx beantwortet.
    Succeeded,
    /// Jedes andere Ergebnis des Test-Requests.
    Failed,
    /// Klick „Trennen“.
    Disconnect,
}

/// Die einzigen erlaubten Übergänge (INTEG-001); alles andere liefert `None`.
pub fn transition(state: AccountState, event: ConnEvent) -> Option<AccountState> {
    use AccountState::*;
    match (state, event) {
        (Disconnected, ConnEvent::Connect) => Some(Connecting),
        (Connecting, ConnEvent::Succeeded) => Some(Connected),
        (Connecting, ConnEvent::Failed) => Some(Error),
        (Connected | Error, ConnEvent::Disconnect) => Some(Disconnected),
        _ => None,
    }
}

/// Ein Modell einer Live-Liste mit den Angaben für Anzeige und Preise.
#[derive(Debug, Clone)]
struct LiveModel {
    model: Model,
    name: Option<String>,
    context: Option<u64>,
    max_output_tokens: Option<u64>,
    capabilities_known: bool,
    /// Nur OpenRouter: Preise und Langkontext-Schwelle aus der API.
    openrouter: Option<OpenRouterModel>,
}

#[derive(Debug, Clone, Default)]
struct Entry {
    state: AccountState,
    error: Option<AccountError>,
    models: Option<Vec<LiveModel>>,
    balance: Option<BalanceView>,
    /// Eigene Endpunkte: Namen der zuletzt geladenen Modellliste.
    discovered: Option<Vec<String>>,
}

/// Zustand der Konten dieser App (eine Instanz je App).
#[derive(Default)]
pub struct Accounts {
    entries: Mutex<BTreeMap<String, Entry>>,
    keys: OnceLock<Arc<AiKeyStore>>,
    overrides: Mutex<Option<BTreeMap<PriceKey, PriceOverride>>>,
}

fn accounts(app: &App) -> Arc<Accounts> {
    app.ext::<Accounts>()
}

impl Accounts {
    fn entries(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Schlüsselverwaltung der App (eine Instanz, damit Sitzungsschlüssel – „Schlüssel merken“ aus bzw. gesperrter
/// Schlüsselbund – bis zum Beenden gelten). Andere Teile der App, die Sitzungsschlüssel sehen sollen, nehmen diese
/// Instanz.
pub fn key_store(app: &App) -> Arc<AiKeyStore> {
    accounts(app)
        .keys
        .get_or_init(|| Arc::new(AiKeyStore::new(app.config().secrets.clone())))
        .clone()
}

fn preview_required(app: &App) -> Result<(), CmdError> {
    if super::ai_preview::switch(app).is_on() {
        Ok(())
    } else {
        Err(CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"))
    }
}

fn provider_arg(p: Option<&str>) -> Result<&'static str, CmdError> {
    p.and_then(|p| PROVIDERS.into_iter().find(|x| *x == p))
        .ok_or_else(|| CmdError::invalid_input("err-ai-account-provider", "provider"))
}

/// Wie [`provider_arg`], dazu eingerichtete eigene Endpunkte.
fn account_arg(app: &App, p: Option<&str>) -> Result<String, CmdError> {
    match p {
        Some(p) if os_ai::custom::find(&app.settings_snapshot().ai_app, p).is_some() => {
            Ok(p.to_string())
        }
        other => provider_arg(other).map(str::to_string),
    }
}

fn key_provider(p: &str) -> Result<AiKeyProvider, CmdError> {
    AiKeyProvider::from_id(p)
        .ok_or_else(|| CmdError::invalid_input("err-ai-account-no-key", "provider"))
}

// ---------------------------------------------------------------------------------------------------------------
// Anzeigeformate

/// Dezimaltext von `value / 10^scale` mit mindestens `min_dec` Nachkommastellen (überzählige Nullen entfallen).
fn decimal(value: u64, scale: u32, min_dec: usize) -> String {
    let unit = 10u64.pow(scale);
    let int = value / unit;
    let frac = format!("{:0width$}", value % unit, width = scale as usize);
    let mut frac = frac.trim_end_matches('0').to_string();
    while frac.len() < min_dec {
        frac.push('0');
    }
    if frac.is_empty() {
        int.to_string()
    } else {
        format!("{int}.{frac}")
    }
}

/// USD je 1 Mio. Tokens aus Piko-USD je Token (`Input $/1M`, Mock `"0.000003"` → `3.00`).
pub fn per_million(pico_per_token: u64) -> String {
    decimal(pico_per_token, 6, 2)
}

/// USD je Request bzw. Bild aus Piko-USD (`Per Request $ 0.0010`).
pub fn per_unit(pico: u64) -> String {
    decimal(pico, 12, 4)
}

/// Prozent aus ppm (500.000 → `50`).
fn percent(ppm: u64) -> String {
    decimal(ppm, 4, 0)
}

/// Heute als Kalenderdatum (Uhr der App).
fn today(app: &App) -> Option<CivilDate> {
    let ts = app.config().clock.now().to_db();
    CivilDate::parse(ts.get(..10)?)
}

fn balance_view(b: &KeyBalance) -> BalanceView {
    let money = |m: Option<u64>| m.map(|m| format_micro_usd(m, 2));
    let (remaining, unlimited) = match b.remaining() {
        Remaining::Unlimited => (None, true),
        Remaining::MicroUsd(m) => (Some(format_micro_usd(m, 2)), false),
    };
    BalanceView {
        limit: money(b.limit),
        limit_remaining: remaining,
        unlimited,
        limit_reset: b.limit_reset.clone(),
        usage_total: money(b.usage),
        usage_day: money(b.usage_daily),
        usage_week: money(b.usage_weekly),
        usage_month: money(b.usage_monthly),
        error: None,
    }
}

fn caps_view(c: Capabilities) -> CapabilitiesView {
    CapabilitiesView {
        text: c.text,
        structured_output: c.structured_output,
        vision: c.vision,
        embeddings: c.embeddings,
        decisions: c.decisions,
        batch: c.batch,
        prices_via_api: c.prices_via_api,
        local: c.local,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüssel

/// Schlüsselzustand ohne Wert (AI-009: Herkunft „aus Umgebungsvariable“; INTEG-002: maskiert).
pub fn key_view(store: &AiKeyStore, provider: &str) -> KeyView {
    let Some(p) = AiKeyProvider::from_id(provider) else {
        return KeyView {
            status: "not-required".into(),
            source: None,
            masked: None,
            env_var: None,
            message: None,
        };
    };
    let env_var = Some(p.env_var().to_string());
    match store.status(p) {
        KeyStatus::Present { source, masked } => KeyView {
            status: "present".into(),
            source: Some(
                match source {
                    KeySource::Environment => "environment",
                    KeySource::Session => "session",
                    KeySource::Keychain => "keychain",
                }
                .into(),
            ),
            masked: Some(masked),
            env_var,
            message: None,
        },
        KeyStatus::Missing => KeyView {
            status: "missing".into(),
            source: None,
            masked: None,
            env_var,
            message: None,
        },
        KeyStatus::KeychainUnavailable { message } => KeyView {
            status: "keychain-unavailable".into(),
            source: None,
            masked: None,
            env_var,
            message: Some(message),
        },
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Preise

fn overrides_path(app: &App) -> PathBuf {
    app.config().home.join(OVERRIDES_FILE)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StoredOverride {
    provider: String,
    model: String,
    endpoint: Endpoint,
    #[serde(flatten)]
    price: PriceOverride,
}

fn load_overrides(app: &App) -> BTreeMap<PriceKey, PriceOverride> {
    let acc = accounts(app);
    let mut guard = acc.overrides.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(o) = guard.as_ref() {
        return o.clone();
    }
    let loaded: BTreeMap<PriceKey, PriceOverride> = std::fs::read_to_string(overrides_path(app))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<StoredOverride>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| (PriceKey::new(&s.provider, &s.model, s.endpoint), s.price))
        .collect();
    *guard = Some(loaded.clone());
    loaded
}

fn store_overrides(
    app: &App,
    overrides: BTreeMap<PriceKey, PriceOverride>,
) -> Result<(), CmdError> {
    let list: Vec<StoredOverride> = overrides
        .iter()
        .map(|(k, p)| StoredOverride {
            provider: k.provider.clone(),
            model: k.model.clone(),
            endpoint: k.endpoint,
            price: p.clone(),
        })
        .collect();
    let path = overrides_path(app);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| internal("ai price overrides", e.to_string()))?;
    }
    let text = serde_json::to_string_pretty(&list)
        .map_err(|e| internal("ai price overrides", e.to_string()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| internal("ai price overrides", e.to_string()))?;
    std::fs::rename(&tmp, &path).map_err(|e| internal("ai price overrides", e.to_string()))?;
    *accounts(app)
        .overrides
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(overrides);
    Ok(())
}

/// Preiskatalog der App: Preistabelle (in Test- und Debug-Builds `OPENSPIDER_AI_PRICING_FILE`), Preise der verbundenen
/// OpenRouter-Liste (`api`) und Nutzerüberschreibungen (`user`, Vorrang vor Tabelle und API, AI-010).
pub fn price_catalog(app: &App) -> Result<PriceCatalog, CmdError> {
    let table = PriceTable::load(&|k| std::env::var(k).ok())
        .map_err(|e| internal("ai pricing", e.to_string()))?;
    let mut catalog = PriceCatalog::new(table);
    for (model, rates) in super::ai_settings::live_models(app).openrouter_rates() {
        catalog.set_api_rates(
            PriceKey::new("openrouter", &model, Endpoint::ChatCompletions),
            rates,
        );
    }
    let live = accounts(app)
        .entries()
        .get("openrouter")
        .and_then(|e| e.models.clone())
        .unwrap_or_default();
    for m in live {
        if let Some(rates) = m.openrouter.as_ref().and_then(OpenRouterModel::rates) {
            catalog.set_api_rates(
                PriceKey::new("openrouter", &m.model.id, Endpoint::ChatCompletions),
                rates,
            );
        }
    }
    for (key, price) in load_overrides(app) {
        // Ungültige gespeicherte Einträge (von Hand geändert) bleiben unberücksichtigt.
        let _ = catalog.set_override(key, price);
    }
    Ok(catalog)
}

/// Preise für Voranschlag und Lauf mit den Überschreibungen der Oberfläche (AI-010: „startet erst nach Eingabe eines
/// Preises“). Fertig zum Einsetzen in `RunEnv::prices` (`ai_run::run_env`); bis der Besitzer des Laufs das tut, gilt
/// dort nur die Preistabelle (Bericht M4-U03, offene Frage an den Planer).
pub fn price_lookup(
    app: &App,
) -> Result<Arc<dyn os_ai::decisions::exec::PriceLookup + Send + Sync>, CmdError> {
    Ok(Arc::new(CatalogPrices(price_catalog(app)?)))
}

/// [`price_lookup`]: aufgelöste Preise und der belegte Bild-Token-Schätzwert des Katalogs (AI-010).
struct CatalogPrices(PriceCatalog);

impl os_ai::decisions::exec::PriceLookup for CatalogPrices {
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<os_ai::cost::Rates> {
        let endpoint = Endpoint::parse(endpoint)?;
        self.0
            .resolve(&PriceKey::new(provider, model, endpoint), None)
            .ok()
            .flatten()
            .map(|p| p.rates)
    }

    fn image_tokens(
        &self,
        provider: &str,
        model: &str,
        endpoint: &str,
    ) -> Option<os_ai::catalog::ImageTokens> {
        let endpoint = Endpoint::parse(endpoint)?;
        self.0
            .image_tokens(&PriceKey::new(provider, model, endpoint))
            .cloned()
    }
}

/// Prädikat (Aufgabe, Modell) → Hinweis „Preis möglicherweise veraltet“.
pub type StalePredicate = Box<dyn Fn(&str, &str) -> bool>;

/// M4-U03-N4 (Befund B-2): Verwendet die Zeile (Aufgabe, Modell) des Kostenvoranschlags einen Tabellenpreis mit
/// `verified_at` älter als 120 Tage (AI-010)? Maßgeblich ist der Preisschlüssel (Anbieter, Modell, Endpunkt), über den die
/// Aufgabe läuft: das Modell, das die Modellwahl (`plan_task`, Profil des Fensters) für die Aufgabe bestimmt, bzw. bei
/// Aufgaben über die Decisions API der Decisions-Endpunkt. Nie bei Nutzerüberschreibung oder Preis aus der Anbieter-API.
pub fn stale_price_used(app: &App, cfg: &os_model::CrawlConfig) -> StalePredicate {
    let never: StalePredicate = Box::new(|_: &str, _: &str| false);
    let (Some(today), Ok(catalog), Ok(env)) = (
        today(app),
        price_catalog(app),
        super::ai_models::estimate_env(app, cfg, |env| {
            os_ai::catalog::TaskType::ALL
                .into_iter()
                .map(|t| os_ai::run::lists::task_need(env, t))
                .collect()
        }),
    ) else {
        return never;
    };
    Box::new(move |task: &str, model: &str| {
        let Some(task) = os_ai::catalog::TaskType::parse(task) else {
            return false;
        };
        let settings = env.task_settings.get(&task).cloned().unwrap_or_default();
        let used =
            match os_ai::catalog::plan_task(task, &settings, &env.defaults, &env.provider_states) {
                Ok(plan) if plan.model_ref.model == model => Some(plan.model_ref),
                _ if task.may_use_decisions() => Some(os_ai::catalog::ModelRef::new(
                    "openai",
                    model,
                    Endpoint::Decisions,
                )),
                _ => None,
            };
        used.and_then(|r| {
            catalog
                .resolve(&PriceKey::new(&r.provider, &r.model, r.endpoint), None)
                .ok()
                .flatten()
        })
        .is_some_and(|p| p.possibly_stale(today))
    })
}

/// Modelle, deren verwendeter Tabellenpreis „möglicherweise veraltet“ ist (AI-010: `verified_at` älter als 120 Tage),
/// als Modell-IDs. Die Zeilen des Kostenvoranschlags nennen nur die Modell-ID; ein Modell gilt als veraltet, wenn einer
/// seiner Preisschlüssel ohne Überschreibung einen veralteten Tabellenpreis hat.
pub fn stale_models(app: &App) -> Vec<String> {
    let Some(today) = today(app) else {
        return Vec::new();
    };
    let Ok(catalog) = price_catalog(app) else {
        return Vec::new();
    };
    let mut out: Vec<String> = catalog
        .table()
        .entries()
        .iter()
        .filter(|e| {
            catalog
                .resolve(&e.key(), None)
                .ok()
                .flatten()
                .is_some_and(|p| p.possibly_stale(today))
        })
        .map(|e| e.model.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn price_view(
    resolved: &ResolvedPrice,
    table: &PriceTable,
    key: &PriceKey,
    long_context_from: Option<u64>,
    today: Option<CivilDate>,
) -> PriceView {
    let r = &resolved.rates;
    let entry = table.get(key);
    let uplift = entry
        .and_then(|e| e.regional_surcharge.get("eu"))
        .and_then(|n| fraction_to_ppm(&n.to_string()))
        .filter(|ppm| *ppm > 0)
        .map(percent);
    PriceView {
        input_per_million: per_million(r.input_pico),
        output_per_million: per_million(r.output_pico),
        cache_read_per_million: per_million(r.cache_read_pico),
        cache_write_per_million: per_million(r.cache_write_pico),
        batch_discount_percent: (r.batch_discount_ppm > 0).then(|| percent(r.batch_discount_ppm)),
        long_context_from: r
            .long_context
            .as_ref()
            .map(|l| l.threshold_input_tokens)
            .or(long_context_from),
        regional_uplift_percent: uplift,
        per_request: per_unit(r.per_request_pico),
        per_image: per_unit(r.per_image_pico),
        source: resolved.source.as_str().to_string(),
        verified_at: resolved.verified_at.map(|d| d.to_string()),
        stale: today.is_some_and(|t| resolved.possibly_stale(t)),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sicht

fn account_view(app: &App, provider: &str, entry: &Entry) -> AccountView {
    let settings = app.settings_snapshot().ai_app;
    let ollama = provider == "ollama";
    AccountView {
        provider: provider.to_string(),
        state: entry.state,
        error: entry.error.clone(),
        key: key_view(&key_store(app), provider),
        model_count: (entry.state == AccountState::Connected)
            .then(|| entry.models.as_deref().map(model_count))
            .flatten(),
        balance: (entry.state == AccountState::Connected)
            .then(|| entry.balance.clone())
            .flatten(),
        server_url: ollama
            .then(|| {
                settings
                    .provider_endpoints
                    .get("ollama")
                    .and_then(|e| e.base_url.clone())
                    .filter(|u| !u.trim().is_empty())
            })
            .flatten(),
        default_server_url: ollama.then(|| OLLAMA_DEFAULT_URL.to_string()),
        live: entry.models.is_some(),
        custom: None,
    }
}

struct Known {
    provider: String,
    model: String,
    endpoint: Endpoint,
    name: Option<String>,
    context: Option<u64>,
    live: bool,
    caps: Capabilities,
    caps_known: bool,
    cap_source: &'static str,
    long_context_from: Option<u64>,
    cloud: bool,
}

/// Die vollständige Sicht `ai.accountsList`.
pub fn accounts_view(app: &App) -> Result<AccountsView, CmdError> {
    let entries = accounts(app).entries().clone();
    let catalog = price_catalog(app)?;
    let today = today(app);
    let mut known: BTreeMap<PriceKey, Known> = BTreeMap::new();
    for e in catalog.table().entries() {
        let caps = e.capabilities.map(Capabilities::from);
        known.insert(
            e.key(),
            Known {
                provider: e.provider.clone(),
                model: e.model.clone(),
                endpoint: e.endpoint,
                name: None,
                context: None,
                live: false,
                caps: caps.unwrap_or_default(),
                caps_known: caps.is_some(),
                cap_source: "catalog",
                long_context_from: None,
                cloud: false,
            },
        );
    }
    for (provider, entry) in &entries {
        for m in entry.models.iter().flatten() {
            let Some(endpoint) = Endpoint::parse(&m.model.endpoint) else {
                continue;
            };
            let key = PriceKey::new(provider, &m.model.id, endpoint);
            let cap_source = match provider.as_str() {
                "anthropic" | "openrouter" => "live",
                _ => "catalog",
            };
            known.insert(
                key,
                Known {
                    provider: provider.clone(),
                    model: m.model.id.clone(),
                    endpoint,
                    name: m.name.clone(),
                    context: m.context,
                    live: true,
                    cloud: OllamaCloud::of(&m.model).is_some(),
                    caps: m.model.capabilities,
                    caps_known: m.capabilities_known,
                    cap_source,
                    long_context_from: m
                        .openrouter
                        .as_ref()
                        .and_then(OpenRouterModel::long_context_from),
                },
            );
        }
    }
    for key in catalog.overrides().keys() {
        known.entry(key.clone()).or_insert_with(|| Known {
            provider: key.provider.clone(),
            model: key.model.clone(),
            endpoint: key.endpoint,
            name: None,
            context: None,
            live: false,
            caps: Capabilities::default(),
            caps_known: false,
            cap_source: "catalog",
            long_context_from: None,
            cloud: OllamaCloud::named(&key.provider, &key.model).is_some(),
        });
    }
    let models = known
        .into_iter()
        .map(|(key, k)| {
            let price = catalog
                .resolve(&key, None)
                .map_err(|e| internal("ai pricing", e.to_string()))?
                .map(|p| price_view(&p, catalog.table(), &key, k.long_context_from, today));
            Ok(ModelView {
                overridden: catalog.overrides().contains_key(&key),
                provider: k.provider,
                model: k.model,
                endpoint: k.endpoint.as_str().to_string(),
                name: k.name,
                context: k.context,
                live: k.live,
                capabilities: caps_view(k.caps),
                capabilities_known: k.caps_known,
                capability_source: k.cap_source.to_string(),
                price,
                structured_mode: None,
                cloud: k.cloud,
            })
        })
        .collect::<Result<Vec<_>, CmdError>>()?;
    let default = Entry::default();
    let settings = app.settings_snapshot().ai_app;
    let custom = os_ai::custom::usable(&settings).0;
    let models = models
        .into_iter()
        .chain(custom.iter().flat_map(|e| super::ai_custom::model_views(e)))
        .collect();
    Ok(AccountsView {
        accounts: PROVIDERS
            .iter()
            .map(|p| account_view(app, p, entries.get(*p).unwrap_or(&default)))
            .chain(custom.iter().map(|e| {
                let id = e.provider_id();
                let entry = entries.get(&id).unwrap_or(&default);
                AccountView {
                    key: super::ai_custom::key_view(&key_store(app), e),
                    model_count: (entry.state == AccountState::Connected)
                        .then(|| entry.discovered.as_ref().map(|d| d.len() as u64))
                        .flatten(),
                    custom: Some(super::ai_custom::endpoint_view(e, entry.discovered.clone())),
                    ..account_view(app, &id, entry)
                }
            }))
            .collect(),
        models,
        live: PROVIDERS
            .iter()
            .map(|p| {
                (
                    p.to_string(),
                    entries.get(*p).is_some_and(|e| e.models.is_some()),
                )
            })
            // Die Modelle eigener Endpunkte stehen in den Einstellungen und sind immer bekannt.
            .chain(custom.iter().map(|e| (e.provider_id(), true)))
            .collect(),
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Verbinden

/// Fehlertext eines gescheiterten Test-Requests (`<HTTP-Code> <Meldung des Anbieters>` bzw. Meldung des Kerns).
fn failure_error(f: &AttemptFailure) -> AccountError {
    let plain = |e: &ProviderError| {
        let text = e.to_string();
        text.strip_prefix("Error: ").unwrap_or(&text).to_string()
    };
    match &f.error {
        ProviderError::Http { status, message } => AccountError::Http {
            status: *status,
            message: message.clone(),
        },
        ProviderError::Timeout { seconds } => AccountError::Timeout { seconds: *seconds },
        ProviderError::Transport { message } => match f.http_status {
            Some(status) => AccountError::Http {
                status,
                message: message.clone(),
            },
            None => AccountError::Failed {
                message: message.clone(),
            },
        },
        other => match f.http_status {
            Some(status) => AccountError::Http {
                status,
                message: plain(other),
            },
            None => AccountError::Failed {
                message: plain(other),
            },
        },
    }
}

/// Ergebnis eines Test-Requests.
#[derive(Default)]
struct Tested {
    models: Vec<LiveModel>,
    balance: Option<BalanceView>,
    discovered: Option<Vec<String>>,
}

async fn within<T>(
    limit: Duration,
    fut: impl std::future::Future<Output = Result<T, AccountError>>,
) -> Result<T, AccountError> {
    match tokio::time::timeout(limit, fut).await {
        Ok(r) => r,
        Err(_) => Err(AccountError::Timeout {
            seconds: limit.as_secs(),
        }),
    }
}

async fn run_test(app: &App, provider: &str, limit: Duration) -> Result<Tested, AccountError> {
    let settings = app.settings_snapshot().ai_app;
    let store = key_store(app);
    if let Some(e) = os_ai::custom::find(&settings, provider) {
        let adapter = super::ai_custom::adapter(&store, e);
        let discovered = within(limit, async {
            os_ai::custom::probe::connect(&adapter)
                .await
                .map_err(|e| super::ai_custom::connect_error(e, failure_error))
        })
        .await?;
        return Ok(Tested {
            discovered,
            ..Tested::default()
        });
    }
    let mut setup = ProviderSetup::from_store(&store, &settings);
    setup.ollama = true;
    if provider != "ollama" && !setup.keys.contains_key(provider) {
        return Err(AccountError::MissingKey);
    }
    let set = setup.adapters();
    match provider {
        "anthropic" => {
            let a = set.anthropic.ok_or(AccountError::MissingKey)?;
            let list = within(limit, async {
                a.list_models().await.map_err(|f| failure_error(&f))
            })
            .await?;
            Ok(Tested {
                models: list
                    .into_iter()
                    .map(|m| LiveModel {
                        model: m.to_model(),
                        name: m.display_name.clone(),
                        context: m.max_input_tokens,
                        max_output_tokens: m.max_tokens,
                        capabilities_known: m.capabilities_known,
                        openrouter: None,
                    })
                    .collect(),
                ..Tested::default()
            })
        }
        "openai" => {
            let table =
                PriceTable::load(&|k| std::env::var(k).ok()).map_err(|e| AccountError::Failed {
                    message: e.to_string(),
                })?;
            let responses = set
                .responses
                .ok_or(AccountError::MissingKey)?
                .with_capabilities(table.capability_lookup("openai", Endpoint::Responses))
                .with_reasoning_levels(table.reasoning_lookup("openai", Endpoint::Responses));
            let list = within(limit, async {
                responses.list_models().await.map_err(|f| failure_error(&f))
            })
            .await?;
            Ok(Tested {
                models: list
                    .into_iter()
                    .map(|m| {
                        let key = PriceKey::new("openai", &m.id, Endpoint::Responses);
                        let entry = table.get(&key);
                        LiveModel {
                            capabilities_known: entry.is_some_and(|e| e.capabilities.is_some()),
                            max_output_tokens: entry.and_then(|e| e.max_output_tokens),
                            model: m,
                            name: None,
                            context: None,
                            openrouter: None,
                        }
                    })
                    .collect(),
                ..Tested::default()
            })
        }
        "openrouter" => {
            let a = set.openrouter.ok_or(AccountError::MissingKey)?;
            let list = within(limit, async {
                a.list_models().await.map_err(|f| failure_error(&f))
            })
            .await?;
            // Kontostand (AI-005): zweiter Request an `/key`, zählt nicht als Test-Request; ein Fehler hier ändert den
            // Verbindungsstatus nicht.
            let balance = match within(limit, async {
                a.key_balance().await.map_err(|f| failure_error(&f))
            })
            .await
            {
                Ok(b) => balance_view(&b),
                Err(e) => BalanceView {
                    limit: None,
                    limit_remaining: None,
                    unlimited: false,
                    limit_reset: None,
                    usage_total: None,
                    usage_day: None,
                    usage_week: None,
                    usage_month: None,
                    error: Some(error_text(&e)),
                },
            };
            Ok(Tested {
                models: list
                    .into_iter()
                    .map(|m| LiveModel {
                        model: m.to_model(),
                        name: m.name.clone(),
                        context: m.context_length,
                        max_output_tokens: m.max_completion_tokens,
                        capabilities_known: true,
                        openrouter: Some(m),
                    })
                    .collect(),
                balance: Some(balance),
                ..Tested::default()
            })
        }
        "gemini" => {
            let table =
                PriceTable::load(&|k| std::env::var(k).ok()).map_err(|e| AccountError::Failed {
                    message: e.to_string(),
                })?;
            let a = set
                .gemini
                .ok_or(AccountError::MissingKey)?
                .with_capabilities(table.capability_lookup("gemini", Endpoint::ChatCompletions))
                .with_reasoning_levels(table.reasoning_lookup("gemini", Endpoint::ChatCompletions));
            let list = within(limit, async {
                a.list_models().await.map_err(|f| failure_error(&f))
            })
            .await?;
            Ok(Tested {
                models: list
                    .into_iter()
                    .map(|m| {
                        let model = a.to_model(&m);
                        // Embeddings meldet die Liste selbst; Bild und strukturierte Ausgabe nur der Katalog.
                        let known = !m.generates()
                            || table
                                .get(&PriceKey::new("gemini", &m.id, Endpoint::ChatCompletions))
                                .is_some_and(|e| e.capabilities.is_some());
                        LiveModel {
                            model,
                            name: m.display_name,
                            context: m.input_token_limit,
                            max_output_tokens: m.output_token_limit,
                            capabilities_known: known,
                            openrouter: None,
                        }
                    })
                    .collect(),
                ..Tested::default()
            })
        }
        "ollama" => {
            let a = set.ollama.ok_or(AccountError::Failed {
                message: "Ollama".into(),
            })?;
            // KEY-N1 d: Benutzerinfo der Server-URL nie in Meldungen (gespeichert bleibt sie unverändert).
            let url =
                os_ai::adapters::ollama::display_url(a.config().base_url.trim_end_matches('/'));
            let list = within(limit, async {
                a.connect().await.map_err(|e| match e {
                    ConnectionError::Unreachable { .. } => {
                        AccountError::Unreachable { url: url.clone() }
                    }
                    ConnectionError::Failed { message } => AccountError::Failed { message },
                })
            })
            .await?;
            Ok(Tested {
                models: list
                    .iter()
                    .flat_map(|m| a.choices(m))
                    .map(|model| LiveModel {
                        model,
                        name: None,
                        context: None,
                        max_output_tokens: None,
                        capabilities_known: true,
                        openrouter: None,
                    })
                    .collect(),
                ..Tested::default()
            })
        }
        other => Err(AccountError::Failed {
            message: format!("unknown provider {other}"),
        }),
    }
}

/// Englischer Kurztext eines Fehlers (für Felder ohne Übersetzung, z. B. den Kontostand).
fn error_text(e: &AccountError) -> String {
    match e {
        AccountError::Http { status, message } if message.is_empty() => status.to_string(),
        AccountError::Http { status, message } => format!("{status} {message}"),
        AccountError::Timeout { seconds } => format!("Timeout after {seconds} s"),
        AccountError::Unreachable { url } => format!("Server not reachable ({url})"),
        AccountError::MissingKey => "Missing API key".into(),
        AccountError::OriginChanged => "Address changed".into(),
        AccountError::NotCompatible => "Response is not OpenAI-compatible".into(),
        AccountError::ModelsNotFound { message } => format!("404 {message}"),
        AccountError::NoModel => "No model".into(),
        AccountError::Failed { message } => message.clone(),
    }
}

fn apply(app: &App, provider: &str, event: ConnEvent, update: impl FnOnce(&mut Entry)) -> bool {
    let acc = accounts(app);
    let mut entries = acc.entries();
    let entry = entries.entry(provider.to_string()).or_default();
    match transition(entry.state, event) {
        Some(next) => {
            entry.state = next;
            update(entry);
            true
        }
        None => false,
    }
}

/// Zahl der Modelle; ein Ollama-Modell steht je Endpunkt einmal in der Liste.
fn model_count(models: &[LiveModel]) -> u64 {
    let ids: std::collections::BTreeSet<_> = models.iter().map(|m| &m.model.id).collect();
    ids.len() as u64
}

fn set_live(app: &App, provider: &str, models: Option<&[LiveModel]>) {
    let live = super::ai_settings::live_models(app);
    let Some(models) = models else {
        live.remove(provider);
        return;
    };
    live.set(
        provider,
        models
            .iter()
            .map(|m| AvailableModel {
                model: m.model.clone(),
                max_output_tokens: m.max_output_tokens,
            })
            .collect(),
    );
}

/// „Verbinden“ (INTEG-001): `Nicht verbunden` → `Verbinde…`, genau ein Test-Request (Modellliste) mit Frist `limit`, dann
/// `Verbunden` bzw. `Fehler: …`. Liefert `false`, wenn der Übergang im aktuellen Zustand nicht erlaubt ist.
pub fn begin_connect(app: &App, provider: &str) -> bool {
    apply(app, provider, ConnEvent::Connect, |e| {
        e.error = None;
        e.models = None;
        e.balance = None;
    })
}

/// Führt den Test-Request eines mit [`begin_connect`] begonnenen Verbindens aus.
pub async fn finish_connect(app: &App, provider: &str, limit: Duration) {
    // M4-U03-N3 (Befund B-1): Jeder Anbietertext dieses Moduls (Fehler des Test-Requests, Fehler von `/key`) geht nur über
    // diese Stelle in den Zustand und damit in Antworten, `Debug` und Oberfläche – vorher wird jeder Schlüssel maskiert.
    let scrub = KeyScrubber::for_app(app);
    match run_test(app, provider, limit).await {
        Ok(mut t) => {
            if let Some(b) = t.balance.as_mut() {
                b.error = b.error.take().map(|m| scrub.text(&m));
            }
            // Modelle eigener Endpunkte stehen in den Einstellungen, nicht in der Live-Liste.
            let custom = os_ai::custom::is_custom(provider);
            if !custom {
                set_live(app, provider, Some(&t.models));
            }
            apply(app, provider, ConnEvent::Succeeded, |e| {
                e.models = (!custom).then_some(t.models);
                e.discovered = t.discovered;
                e.balance = t.balance;
            });
        }
        Err(err) => {
            let err = scrub.error(err);
            apply(app, provider, ConnEvent::Failed, |e| e.error = Some(err));
        }
    }
}

/// Mindestlänge eines Teilstücks eines Schlüssels, das in Anbietertexten maskiert wird (Kernregel
/// [`os_ai::keys::REDACT_MIN_RUN`], K4-102).
pub const SCRUB_MIN_RUN: usize = os_ai::keys::REDACT_MIN_RUN;

/// Maskiert Schlüssel in Texten des Anbieters (AI-009, INTEG-002: der Schlüssel wird nie angezeigt): je bekanntem
/// Schlüssel über die Kernfunktion [`os_ai::keys::redact_key`] (ganz, URL-kodiert, jedes Teilstück ab
/// [`SCRUB_MIN_RUN`] Zeichen → Maske `••••••••abcd`). Seit K4-102 maskieren schon die Adapter; diese Stelle bleibt als
/// zweite Sicherung für alle Schlüssel, die die App kennt.
pub struct KeyScrubber {
    keys: Vec<ApiKeySecret>,
}

impl std::fmt::Debug for KeyScrubber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyScrubber")
            .field("keys", &self.keys.len())
            .finish()
    }
}

/// Prozentkodierung aller Zeichen außer `A-Z a-z 0-9 - . _ ~` (RFC 3986, „unreserved“); nur noch für den Modultest.
#[cfg(test)]
fn percent_encoded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl KeyScrubber {
    /// Alle Schlüssel, die die App gerade kennt (Umgebung, Sitzung, Schlüsselbund; je Anbieter).
    pub fn for_app(app: &App) -> Self {
        let store = key_store(app);
        let settings = app.settings_snapshot().ai_app;
        let custom = os_ai::custom::usable(&settings)
            .0
            .into_iter()
            .flat_map(|e| store.resolve_custom(e).values())
            .filter_map(|v| ApiKeySecret::new(&v));
        Self::new(
            AiKeyProvider::ALL
                .into_iter()
                .filter_map(|p| store.resolve(p).ok().flatten().map(|k| k.secret))
                .chain(custom)
                .collect(),
        )
    }

    pub fn new(keys: Vec<ApiKeySecret>) -> Self {
        Self { keys }
    }

    /// Text ohne Schlüssel.
    pub fn text(&self, text: &str) -> String {
        self.keys.iter().fold(text.to_string(), |out, key| {
            os_ai::keys::redact_key(&out, key.expose())
        })
    }

    /// Fehler ohne Schlüssel (Meldung des Anbieters).
    pub fn error(&self, e: AccountError) -> AccountError {
        match e {
            AccountError::Http { status, message } => AccountError::Http {
                status,
                message: self.text(&message),
            },
            AccountError::Failed { message } => AccountError::Failed {
                message: self.text(&message),
            },
            AccountError::ModelsNotFound { message } => AccountError::ModelsNotFound {
                message: self.text(&message),
            },
            other => other,
        }
    }
}

/// Vergisst den Verbindungszustand eines gelöschten Endpunkts.
pub(super) fn accounts_changed(app: &App, provider: &str) {
    accounts(app).entries().remove(provider);
}

/// „Trennen“: `Verbunden`/`Fehler` → `Nicht verbunden`; die Live-Liste des Anbieters entfällt.
pub(super) fn disconnect(app: &App, provider: &str) -> bool {
    let done = apply(app, provider, ConnEvent::Disconnect, |e| {
        e.error = None;
        e.models = None;
        e.balance = None;
        e.discovered = None;
    });
    if done {
        set_live(app, provider, None);
    }
    done
}

// ---------------------------------------------------------------------------------------------------------------
// Commands

fn accounts_list<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        to_json(&accounts_view(app)?)
    })
}

fn price_override(input: PriceInput) -> PriceOverride {
    let text = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    PriceOverride {
        input_per_million: text(input.input_per_million),
        output_per_million: text(input.output_per_million),
        cache_read_per_million: text(input.cache_read_per_million),
        cache_write_per_million: text(input.cache_write_per_million),
        per_request: text(input.per_request),
        per_image: text(input.per_image),
    }
}

fn price_key(args: &AccountsTestArgs) -> Result<PriceKey, CmdError> {
    let provider = provider_arg(args.provider.as_deref())?;
    let model = args
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| CmdError::invalid_input("err-ai-price-model", "model"))?;
    let endpoint = args
        .endpoint
        .as_deref()
        .and_then(Endpoint::parse)
        .ok_or_else(|| CmdError::invalid_input("err-ai-price-endpoint", "endpoint"))?;
    Ok(PriceKey::new(provider, model, endpoint))
}

/// Aktionen, die sofort wirken (alles außer `connect`); Ergebnis ist die neue Sicht.
fn immediate(app: &App, args: &AccountsTestArgs, action: &str) -> Result<(), CmdError> {
    match action {
        "disconnect" => {
            let p = account_arg(app, args.provider.as_deref())?;
            if !disconnect(app, &p) {
                return Err(CmdError::invalid_input("err-ai-account-state", "action"));
            }
            Ok(())
        }
        "saveKey" => {
            let p = provider_arg(args.provider.as_deref())?;
            let kp = key_provider(p)?;
            let key = args.key.as_deref().unwrap_or_default();
            let outcome = key_store(app)
                .save(kp, key, args.remember.unwrap_or(true))
                .map_err(|_| CmdError::invalid_input("err-ai-key-empty", "key"))?;
            // Ein geänderter Schlüssel gilt erst nach erneutem Verbinden: eine bestehende Verbindung wird getrennt.
            disconnect(app, p);
            if let SaveOutcome::SessionFallback { message } = outcome {
                return Err(
                    CmdError::new(ErrorCode::Io, "err-ai-keychain-session").with_detail(message)
                );
            }
            Ok(())
        }
        "removeKey" => {
            let p = provider_arg(args.provider.as_deref())?;
            let kp = key_provider(p)?;
            disconnect(app, p);
            key_store(app).remove(kp).map_err(|e| {
                CmdError::new(ErrorCode::Io, "err-ai-keychain").with_detail(e.to_string())
            })
        }
        "setPrice" => {
            let key = price_key(args)?;
            let price = price_override(args.price.clone().unwrap_or_default());
            let mut overrides = load_overrides(app);
            // Prüfung der Dezimaltexte über den Kern (nichtnegative Dezimalzahl je Feld).
            let mut check = price_catalog(app)?;
            check
                .set_override(key.clone(), price.clone())
                .map_err(|e| {
                    CmdError::invalid_input("err-ai-price-invalid", "price")
                        .with_detail(e.to_string())
                })?;
            overrides.insert(key, price);
            store_overrides(app, overrides)
        }
        "removePrice" => {
            let key = price_key(args)?;
            let mut overrides = load_overrides(app);
            overrides.remove(&key);
            store_overrides(app, overrides)
        }
        "resetPrices" => store_overrides(app, BTreeMap::new()),
        _ => Err(CmdError::invalid_input("err-ai-account-action", "action")),
    }
}

fn accounts_test<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: AccountsTestArgs = if args.is_null() {
            AccountsTestArgs::default()
        } else {
            parse_args(args)?
        };
        let action = args.action.clone().unwrap_or_else(|| "connect".into());
        let owned = app.clone();
        if action == "connect" {
            let provider = account_arg(app, args.provider.as_deref())?;
            if !begin_connect(app, &provider) {
                return Err(CmdError::invalid_input("err-ai-account-state", "action"));
            }
            let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
                Box::pin(async move {
                    finish_connect(&owned, &provider, TEST_TIMEOUT).await;
                    to_json(&accounts_view(&owned)?)
                })
            });
            return to_json(&handle);
        }
        // Sofort wirkende Aktionen: Fehler (Eingabe, Zustand, Schlüsselbund) direkt am Aufruf, Ergebnis über die Operation.
        if action == "checkCapabilities" {
            let provider = account_arg(app, args.provider.as_deref())?;
            let model = args.model.clone().unwrap_or_default();
            super::ai_custom::require_model(app, &provider, &model)?;
            let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
                Box::pin(async move {
                    super::ai_custom::check(&owned, ctx, &provider, &model).await?;
                    to_json(&accounts_view(&owned)?)
                })
            });
            return to_json(&handle);
        }
        match action.as_str() {
            "saveEndpoint" => super::ai_custom::save(app, &ctx, &args).await?,
            "removeEndpoint" => {
                super::ai_custom::remove(app, &ctx, args.provider.as_deref()).await?
            }
            _ => immediate(app, &args, &action)?,
        }
        let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
            Box::pin(async move { to_json(&accounts_view(&owned)?) })
        });
        to_json(&handle)
    })
}

/// Handler der Commands dieses Moduls (Eintrag im Katalog `ai_catalog`).
pub(crate) fn handler(name: &str) -> Option<Handler> {
    match name {
        "ai.accountsList" => Some(accounts_list),
        "ai.accountsTest" => Some(accounts_test),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-001 [M4]
    // Zustandsautomat-Unittest: nur die Übergänge aus INTEG-001 sind möglich (für die vier KI-Einträge derselbe Automat).
    #[test]
    fn only_the_integ_001_transitions_are_possible() {
        use AccountState::*;
        let states = [Disconnected, Connecting, Connected, Error];
        let events = [
            ConnEvent::Connect,
            ConnEvent::Succeeded,
            ConnEvent::Failed,
            ConnEvent::Disconnect,
        ];
        let mut allowed = Vec::new();
        for s in states {
            for e in events {
                if let Some(n) = transition(s, e) {
                    allowed.push((s, e, n));
                }
            }
        }
        assert_eq!(
            allowed,
            vec![
                (Disconnected, ConnEvent::Connect, Connecting),
                (Connecting, ConnEvent::Succeeded, Connected),
                (Connecting, ConnEvent::Failed, Error),
                (Connected, ConnEvent::Disconnect, Disconnected),
                (Error, ConnEvent::Disconnect, Disconnected),
            ]
        );
    }

    // spec: AI-009 [M4]
    // Maskierung von Schlüsseln in Anbietertexten (Befund B-1): ganz, mit Leerraum, als `Bearer …`, URL-kodiert und als
    // Teilstück ab acht Zeichen; kürzere Teilstücke (z. B. die vier Zeichen der Maske) bleiben.
    #[test]
    fn provider_text_never_contains_the_key() {
        let key = "sk-TEST-U03N3+/=abcDEF123456789xyz";
        let s = KeyScrubber::new(vec![ApiKeySecret::new(key).unwrap()]);
        let mask = ApiKeySecret::new(key).unwrap().masked();
        let tail12: String = key
            .chars()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        for text in [
            format!("invalid key {key}"),
            format!("invalid key   {key}  !"),
            format!("Authorization: Bearer {key}"),
            format!("key={}", percent_encoded(key)),
            format!("…{tail12}"),
        ] {
            let out = s.text(&text);
            assert!(!out.contains(key), "{out}");
            assert!(!out.contains(&tail12), "{out}");
            assert!(!out.contains(&percent_encoded(key)), "{out}");
            assert!(out.contains(&mask), "{out}");
        }
        assert_eq!(s.text("no secret here, xyz"), "no secret here, xyz");
    }

    // spec: AI-005 [M4]
    // Preisspalten der Modellauswahl: USD je Token → USD je 1 Mio. (`"0.000003"` → `3.00`), Gebühren mit vier Stellen.
    #[test]
    fn price_columns_use_the_spec_formats() {
        use os_ai::cost::rates::usd_to_pico;
        assert_eq!(per_million(usd_to_pico("0.000003").unwrap()), "3.00");
        assert_eq!(per_million(usd_to_pico("0.0000001").unwrap()), "0.10");
        assert_eq!(per_million(usd_to_pico("0.000000125").unwrap()), "0.125");
        assert_eq!(per_unit(usd_to_pico("0.001").unwrap()), "0.0010");
        assert_eq!(per_unit(usd_to_pico("0.002").unwrap()), "0.0020");
        assert_eq!(per_unit(0), "0.0000");
        assert_eq!(percent(500_000), "50");
        assert_eq!(percent(100_000), "10");
    }
}
