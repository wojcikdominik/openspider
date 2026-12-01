//! Gemeinsame Hilfen der Tests `ai_accounts*.rs` von M4-U03 (per `#[path]` eingebunden, ohne eigene Tests): ai-mock,
//! App mit Mock-Schlüsselbund (nie der Schlüsselbund des Systems) und Basis-URLs der Anbieter auf den Mock.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use os_app::{App, AppConfig, CallCtx, CmdError};
use os_fetch::{MemorySecretStore, SecretBackend, SecretError, SecretStore, SecretStoreMut};
use os_model::config::ProviderEndpoint;
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

/// Testschlüssel aus AI-009 (Dateisystem-Scan).
pub const KEY: &str = "sk-TEST-AI-009";

pub struct Mock {
    pub mock: AiMock,
    pub server: MockServer,
}

impl Mock {
    pub async fn start() -> Self {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Self { mock, server }
    }
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.server.addr())
    }
    /// Requests an Anbieter (ohne Steuerung `/__mock`).
    pub fn log(&self) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| !r.path.starts_with("/__mock"))
            .collect()
    }
    pub fn count(&self, provider: &str) -> usize {
        let prefix = format!("/{provider}/");
        self.log()
            .iter()
            .filter(|r| r.path.starts_with(&prefix))
            .count()
    }
    pub async fn scenario(&self, provider: &str, scenario: &str, count: usize) {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(self.url("/__mock/scenario"))
            .header("content-type", "application/json")
            .body(json!({"provider": provider, "scenario": scenario, "count": count}).to_string())
            .send()
            .await
            .unwrap();
    }
}

/// Mock-Schlüsselbund mit Schreibzähler; `locked` simuliert einen gesperrten Schlüsselbund (INTEG-002).
#[derive(Default)]
pub struct Keychain {
    pub inner: MemorySecretStore,
    pub writes: AtomicUsize,
    pub locked: AtomicBool,
}

impl Keychain {
    pub fn get(&self, id: &str) -> Option<String> {
        SecretStore::get(&self.inner, id)
    }
}

impl SecretStore for Keychain {
    fn as_mut_store(&self) -> Option<&dyn SecretStoreMut> {
        Some(self)
    }
    fn get(&self, id: &str) -> Option<String> {
        SecretStore::get(&self.inner, id)
    }
    fn try_get(&self, id: &str) -> Result<Option<String>, SecretError> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(SecretError::new("Schlüsselbund gesperrt (Test)"));
        }
        Ok(SecretStore::get(&self.inner, id))
    }
}

impl SecretStoreMut for Keychain {
    fn set(&self, id: &str, value: &str) -> Result<(), SecretError> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(SecretError::new("Schlüsselbund gesperrt (Test)"));
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        SecretStoreMut::set(&self.inner, id, value)
    }
    fn delete(&self, id: &str) -> Result<(), SecretError> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(SecretError::new("Schlüsselbund gesperrt (Test)"));
        }
        SecretStoreMut::delete(&self.inner, id)
    }
    fn backend(&self) -> SecretBackend {
        SecretBackend::Memory
    }
}

pub fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

pub fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

pub fn fixture(rel: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(repo(&format!("tests/fixtures/ai/accounts/{rel}"))).unwrap(),
    )
    .unwrap()
}

/// App-Einstellungen im Home: Schalter `on`, Basis-URLs von Anthropic, OpenAI und OpenRouter auf den Mock (Ollama bleibt
/// auf dem Standard, bis ein Test `settings.set` nutzt).
pub fn write_settings(home: &Path, mock: &Mock, on: bool) {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = on;
    for (p, path) in [
        ("anthropic", "/anthropic"),
        ("openai", "/openai/v1"),
        ("openrouter", "/openrouter/api/v1"),
    ] {
        s.ai_app.provider_endpoints.insert(
            p.into(),
            ProviderEndpoint {
                base_url: Some(mock.url(path)),
                ..ProviderEndpoint::default()
            },
        );
    }
    s.save(home).unwrap();
}

pub fn app_with(home: &Path, keychain: Arc<Keychain>) -> App {
    App::new(AppConfig::new(home).with_secrets(keychain)).expect("App startet")
}

/// App mit Schalter `on`, Mock-Basis-URLs und leerem Mock-Schlüsselbund.
pub fn app(home: &Path, mock: &Mock, on: bool) -> (App, Arc<Keychain>) {
    write_settings(home, mock, on);
    let keychain = Arc::new(Keychain::default());
    (app_with(home, keychain.clone()), keychain)
}

pub async fn call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(ctx(), name, args).await
}

/// `ai.accountsTest` bis zum Ende der Operation; Ergebnis die Sicht nach der Aktion.
pub async fn act(app: &App, args: Value) -> Result<Value, CmdError> {
    let handle = call(app, "ai.accountsTest", args).await?;
    let id = handle["opId"].as_str().expect("OpHandle").to_string();
    let status = app.ops().wait(&id).await.expect("Operation bekannt");
    match status.error {
        Some(e) => Err(e),
        None => Ok(status.result.expect("Ergebnis")),
    }
}

pub async fn list(app: &App) -> Value {
    call(app, "ai.accountsList", Value::Null)
        .await
        .expect("ai.accountsList")
}

pub fn account<'a>(view: &'a Value, provider: &str) -> &'a Value {
    view["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["provider"] == provider)
        .unwrap_or_else(|| panic!("Konto {provider} fehlt: {view}"))
}

pub fn model<'a>(view: &'a Value, provider: &str, id: &str, endpoint: &str) -> &'a Value {
    view["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["provider"] == provider && m["model"] == id && m["endpoint"] == endpoint)
        .unwrap_or_else(|| {
            panic!(
                "Modell {provider}/{id}/{endpoint} fehlt: {}",
                view["models"]
            )
        })
}

pub async fn save_key(
    app: &App,
    provider: &str,
    key: &str,
    remember: bool,
) -> Result<Value, CmdError> {
    act(
        app,
        json!({"action": "saveKey", "provider": provider, "key": key, "remember": remember}),
    )
    .await
}

pub async fn connect(app: &App, provider: &str) -> Value {
    act(app, json!({"action": "connect", "provider": provider}))
        .await
        .expect("connect")
}

/// Alle Dateien unter `dir`, die `needle` enthalten.
pub fn files_containing(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::read(&p)
                .map(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
                .unwrap_or(false)
            {
                out.push(p);
            }
        }
    }
    out
}
