//! Gemeinsame Hilfen der Tests zu eigenen Endpunkten (04 INTEG-161): fester Namensauflöser (nie echte Hosts),
//! Endpunkt-Definitionen und Laufumgebung gegen den ai-mock (`/compat`). Als eigene Testdatei ohne Tests.
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "run_support.rs"]
pub mod rs;

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use os_ai::adapters::custom::CustomAdapter;
use os_ai::custom::net::HostResolver;
use os_ai::custom::{CustomSetup, EndpointExt};
use os_ai::keys::AiKeyStore;
use os_ai::limits::ProviderLimits;
use os_ai::run::env::with_custom_prices;
use os_ai::run::RunEnv;
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{
    AiAppSettings, CustomBilling, CustomCapabilities, CustomEndpoint, CustomModel, ModelChoice,
    StructuredMode, TaskModelConfig,
};
use os_model::CrawlConfig;
use rs::Mock;

pub const KEY: &str = "sk-TEST-INTEG-161-abcdefgh";

/// Auflöser mit festen Adressen; jede Abfrage wird gezählt. Unbekannte Namen lösen nicht auf.
#[derive(Default)]
pub struct Names {
    pub table: Mutex<BTreeMap<String, Vec<IpAddr>>>,
    pub asked: Mutex<Vec<String>>,
}

impl Names {
    pub fn new(entries: &[(&str, &[&str])]) -> Arc<Self> {
        let names = Self::default();
        for (host, ips) in entries {
            names.set(host, ips);
        }
        Arc::new(names)
    }
    pub fn set(&self, host: &str, ips: &[&str]) {
        let ips = ips.iter().map(|i| i.parse().unwrap()).collect();
        self.table.lock().unwrap().insert(host.to_string(), ips);
    }
    /// Alle Mock-Hosts auf den eigenen Rechner.
    pub fn mock() -> Arc<Self> {
        Self::new(&[
            ("compat.mock.test", &["127.0.0.1"]),
            ("a.compat.mock.test", &["127.0.0.1"]),
            ("b.compat.mock.test", &["127.0.0.1"]),
        ])
    }
}

impl HostResolver for Names {
    fn resolve(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        self.asked.lock().unwrap().push(host.to_string());
        self.table
            .lock()
            .unwrap()
            .get(host)
            .cloned()
            .ok_or_else(|| std::io::Error::other("dns: unknown test host"))
    }
}

pub fn model(name: &str, structured: StructuredMode) -> CustomModel {
    CustomModel {
        name: name.into(),
        stated: CustomCapabilities {
            text: Some(true),
            structured: Some(structured),
            vision: None,
            embeddings: None,
        },
        billing: Some(CustomBilling::Free),
        ..CustomModel::default()
    }
}

pub fn embedding_model(name: &str) -> CustomModel {
    CustomModel {
        name: name.into(),
        stated: CustomCapabilities {
            text: Some(false),
            embeddings: Some(true),
            ..CustomCapabilities::default()
        },
        billing: Some(CustomBilling::Free),
        ..CustomModel::default()
    }
}

pub fn endpoint(id: &str, base_url: &str, models: Vec<CustomModel>) -> CustomEndpoint {
    CustomEndpoint {
        id: id.into(),
        name: format!("Test {id}"),
        base_url: base_url.into(),
        models,
        ..CustomEndpoint::default()
    }
}

/// Basis-URL des Mocks unter `host`.
pub fn base(mock: &Mock, host: &str) -> String {
    format!("http://{host}:{}/compat/v1", mock.addr().port())
}

/// Schlüsselverwaltung ohne Umgebungsvariablen im Speicher.
pub fn keys() -> AiKeyStore {
    keys_with_env(&[])
}

pub fn keys_with_env(env: &[(&str, &str)]) -> AiKeyStore {
    let env: BTreeMap<String, String> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    AiKeyStore::with_env(
        Arc::new(MemorySecretStore::default()),
        Arc::new(move |name| env.get(name).cloned()),
    )
}

pub fn setup(endpoints: &[CustomEndpoint], keys: &AiKeyStore, names: Arc<Names>) -> CustomSetup {
    CustomSetup {
        endpoints: endpoints
            .iter()
            .map(|e| (e.clone(), keys.resolve_custom(e)))
            .collect(),
        resolver: names,
        local_only: false,
    }
}

pub fn adapter(e: &CustomEndpoint, keys: &AiKeyStore, names: Arc<Names>) -> CustomAdapter {
    setup(std::slice::from_ref(e), keys, names)
        .adapters()
        .pop()
        .unwrap()
}

/// Umgebung eines Laufs: eigene Endpunkte und zusätzlich verbundene feste Anbieter `fixed`.
pub fn env(
    mock: &Mock,
    fixed: &[&str],
    endpoints: &[CustomEndpoint],
    keys: &AiKeyStore,
    names: Arc<Names>,
) -> RunEnv {
    let settings = AiAppSettings {
        custom_endpoints: endpoints.to_vec(),
        ..AiAppSettings::default()
    };
    let mut env = rs::env(mock, fixed, rs::NO_CONFIRMATION);
    env.providers.custom = setup(endpoints, keys, names);
    for (provider, state) in
        os_ai::custom::provider_states(&settings, |e| keys.resolve_custom(e).is_ready())
    {
        env.limits.providers.insert(
            provider.clone(),
            ProviderLimits {
                concurrent_requests: 1,
                timeout: std::time::Duration::from_secs(20),
            },
        );
        env.provider_states.insert(provider, state);
    }
    env.prices = with_custom_prices(env.prices.clone(), &settings);
    env
}

pub fn choice(provider: &str, model: &str, endpoint: &str) -> ModelChoice {
    ModelChoice {
        provider: provider.into(),
        model: model.into(),
        endpoint: endpoint.into(),
    }
}

/// Profil mit der Seitentyp-Frage auf `provider`/`model`, ohne Ersatzliste.
pub fn config(provider: &str, model: &str, budget: u64) -> CrawlConfig {
    let mut cfg = rs::config(&[rs::t_page_type()], budget);
    set_model(&mut cfg, provider, model);
    cfg
}

pub fn set_model(cfg: &mut CrawlConfig, provider: &str, model: &str) {
    cfg.ai.tasks.insert(
        "decision".into(),
        TaskModelConfig {
            model: Some(choice(provider, model, "chat-completions")),
            ..TaskModelConfig::default()
        },
    );
}

/// Requests an `/compat`.
pub fn compat(mock: &Mock) -> Vec<os_testsite::mocks::ai::RequestRecord> {
    mock.mock
        .requests()
        .into_iter()
        .filter(|r| r.path.starts_with("/compat/"))
        .collect()
}

/// Requests an alle anderen KI-Mocks.
pub fn others(mock: &Mock) -> usize {
    mock.mock
        .requests()
        .iter()
        .filter(|r| !r.path.starts_with("/compat/") && !r.path.starts_with("/__mock/"))
        .count()
}

/// Prüft, dass der Endpunkt in den Testhilfen gültig ist.
pub fn assert_valid(e: &CustomEndpoint) {
    assert_eq!(os_ai::custom::validate(e), vec![], "{}", e.origin());
}
