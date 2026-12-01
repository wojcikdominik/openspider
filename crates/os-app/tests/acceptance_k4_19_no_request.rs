//! acceptance: independent – Schalter „KI“ ab 1.1 standardmäßig an, aber kein KI-Request ohne Schlüssel und Einwilligung
//! (05 UI-004, Nachtrag 01.12.2026, K4-19, erstes Kriterium „Netzwerk-Wächter“; 08 AI-018 „Ohne Bestätigung wird für die
//! Aufgabe kein Request gesendet … (Mock-Zähler 0)“; 08 AI-009 Schlüssel).
//!
//! Aufbau: Crawl der KI-Fixture-Site (`tests/fixtures/ai/site/`) mit der KI-Warteschlange der App
//! (`os_app::commands::ai_run::app_queue`, Besitzer `app`), Profil mit aktivierter Bibliotheksfrage `page-type` und
//! automatischer Ausführung (Standard). Die App läuft wie eine Installation (`with_setting_ai_default`), der Schalter ist
//! nicht gespeichert (Standard). Damit jeder Request beobachtbar ist, zeigen die Basis-URLs **aller vier** Anbieter
//! (Anthropic, OpenAI, OpenRouter, Ollama) auf den ai-mock; gezählt wird jeder Request an den Mock (auch Modelllisten),
//! zusätzlich das Request-Protokoll der Crawl-Datei (AI-014). Eine Gegenprobe mit Schlüssel und Einwilligung zeigt, dass
//! derselbe Aufbau Requests erzeugt und der Wächter sie sieht.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use os_app::{App, AppConfig, CallCtx};
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_fetch::MemorySecretStore;
use os_model::{CrawlConfig, SystemClock};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::Value;

const PROVIDERS: [&str; 4] = ["anthropic", "openai", "openrouter", "ollama"];
const KEY_ENV: [&str; 3] = [
    "OPENSPIDER_AI_KEY_ANTHROPIC",
    "OPENSPIDER_AI_KEY_OPENAI",
    "OPENSPIDER_AI_KEY_OPENROUTER",
];
const LIBRARY_QUESTION: &str = "page-type";

struct Mock {
    mock: AiMock,
    server: MockServer,
}

impl Mock {
    async fn start() -> Self {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Self { mock, server }
    }
    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.server.addr())
    }
    /// Jeder Request an einen Anbieter-Pfad des Mocks (ohne die Steuerpfade `/__mock`).
    fn provider_requests(&self) -> Vec<String> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| !r.path.starts_with("/__mock"))
            .map(|r| format!("{} {}", r.method, r.path))
            .collect()
    }
}

/// `settings.toml` nur mit den Basis-URLs der vier Anbieter (alles andere Standard, der Schalter nicht gespeichert).
fn write_settings(home: &Path, mock: &Mock) {
    std::fs::create_dir_all(home).unwrap();
    let mut text = String::new();
    for (provider, prefix) in [
        ("anthropic", "/anthropic"),
        ("openai", "/openai/v1"),
        ("openrouter", "/openrouter/api/v1"),
        ("ollama", "/ollama"),
    ] {
        text.push_str(&format!(
            "[ai_app.provider_endpoints.{provider}]\nbase_url = \"{}\"\n\n",
            mock.url(prefix)
        ));
    }
    assert!(!text.contains("preview_enabled"));
    std::fs::write(home.join("settings.toml"), text).unwrap();
}

fn app(home: &Path, keys: bool) -> App {
    let secrets = Arc::new(MemorySecretStore::new());
    if keys {
        // Erfundene Testschlüssel, nur im Arbeitsspeicher.
        secrets.set("ai.openai", "sk-TEST-K419-openai");
        secrets.set("ai.anthropic", "sk-TEST-K419-anthropic");
        secrets.set("ai.openrouter", "sk-TEST-K419-openrouter");
    }
    App::new(
        AppConfig::new(home)
            .with_setting_ai_default()
            .with_secrets(secrets),
    )
    .expect("App startet")
}

/// Einwilligung je Installation (AI-018) für die Bibliotheksfrage bei allen vier Anbietern (nur Gegenprobe).
fn grant_all(app: &App) {
    let def = os_ai::decisions::library::bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == LIBRARY_QUESTION)
        .expect("Bibliotheksfrage page-type");
    let gate = os_app::commands::ai_consent::consent_gate(app).unwrap();
    for provider in PROVIDERS {
        gate.grant(
            os_ai::policy::ConsentKey::new(provider, "decision", def.field_set()),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    }
}

async fn switch_of(app: &App) -> bool {
    app.dispatch(CallCtx::for_window("main"), "settings.get", Value::Null)
        .await
        .unwrap()["aiApp"]["previewEnabled"]
        .as_bool()
        .unwrap()
}

fn profile() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![LIBRARY_QUESTION.to_string()];
    assert!(
        cfg.ai.auto_run.get(),
        "automatische Ausführung ist Standard"
    );
    cfg
}

/// Crawl mit der KI-Warteschlange der App; liefert (Requests an den Mock, Zeilen im KI-Protokoll der Crawl-Datei).
async fn crawl(app: &App, mock: &Mock) -> (Vec<String>, i64) {
    let mut deps = test_deps();
    deps.clock = Arc::new(SystemClock);
    deps.owner_kind = "app";
    deps.ai_queue = os_app::commands::ai_run::app_queue(app);
    assert!(
        deps.ai_queue.is_some(),
        "Schalter an → die App stellt ihre KI-Warteschlange bereit"
    );
    let fx = crawl_fixture_with("ai/site", "http://ai.test/", profile(), deps).await;
    // Nachlaufende Requests der Warteschlange abwarten (kein Zeitbudget: danach wird nur gezählt).
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let conn = fx.file.conn();
    let table: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'ai_requests'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let logged: i64 = if table == 0 {
        0
    } else {
        conn.query_row("SELECT COUNT(*) FROM ai_requests", [], |r| r.get(0))
            .unwrap()
    };
    (mock.provider_requests(), logged)
}

fn no_key_from_environment() {
    for var in KEY_ENV {
        assert!(
            std::env::var(var)
                .map(|v| v.trim().is_empty())
                .unwrap_or(true),
            "{var} ist gesetzt – der Test braucht eine Umgebung ohne KI-Schlüssel"
        );
    }
}

// spec: UI-004 [M4]
// spec: AI-018 [M4]
// spec: AI-009 [M4]
// acceptance: independent
// Standard-Einstellungen (Schalter an, nicht gespeichert), kein Schlüssel, keine Einwilligung, Bibliotheksfrage aktiv,
// automatische Ausführung → kein Request an irgendeinen Anbieter, keine Protokollzeile.
#[tokio::test]
async fn with_defaults_no_key_and_no_consent_a_crawl_sends_no_ai_request() {
    no_key_from_environment();
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    write_settings(&home, &mock);
    let app = app(&home, false);
    assert!(switch_of(&app).await, "Standard: Schalter an");
    let (requests, logged) = crawl(&app, &mock).await;
    assert_eq!(
        requests,
        Vec::<String>::new(),
        "Mock-Zähler 0; {:?}",
        os_ai::run::notes()
    );
    assert_eq!(logged, 0, "keine Zeile im KI-Protokoll");
}

// spec: UI-004 [M4]
// spec: AI-018 [M4]
// acceptance: independent
// Wie oben, aber mit Schlüsseln für Anthropic, OpenAI und OpenRouter (Ollama braucht keinen) und ohne Einwilligung →
// kein Request.
#[tokio::test]
async fn with_keys_but_without_consent_a_crawl_sends_no_ai_request() {
    no_key_from_environment();
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    write_settings(&home, &mock);
    let app = app(&home, true);
    assert!(switch_of(&app).await, "Standard: Schalter an");
    let (requests, logged) = crawl(&app, &mock).await;
    assert_eq!(
        requests,
        Vec::<String>::new(),
        "Mock-Zähler 0; {:?}",
        os_ai::run::notes()
    );
    assert_eq!(logged, 0, "keine Zeile im KI-Protokoll");
}

// spec: UI-004 [M4]
// acceptance: independent
// Gegenprobe des Wächters: derselbe Aufbau mit Schlüsseln und Einwilligung erzeugt Requests an den Mock. Bleibt diese
// Probe bei 0, sind die beiden Tests oben ohne Aussage.
#[tokio::test]
async fn control_with_keys_and_consent_the_same_crawl_reaches_the_mock() {
    no_key_from_environment();
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    write_settings(&home, &mock);
    let app = app(&home, true);
    grant_all(&app);
    let (requests, logged) = crawl(&app, &mock).await;
    assert!(
        !requests.is_empty(),
        "Gegenprobe ohne Request – Aufbau prüft nichts; {:?}",
        os_ai::run::notes()
    );
    assert!(logged > 0, "Gegenprobe: Protokollzeilen erwartet");
}
