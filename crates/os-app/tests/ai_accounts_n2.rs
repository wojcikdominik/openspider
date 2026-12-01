//! M4-U03-N2: Sitzungsschlüssel (Schlüssel ohne „merken“, nur in der Schlüsselverwaltung der App) in der
//! Einwilligungsprüfung (`ai.consentStatus`) und im Vorschlagslauf (`ai.suggestRun`) gegen den ai-mock. Nur erfundene
//! Schlüssel, Mock-Schlüsselbund ohne Eintrag.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod suggest;

use std::path::Path;
use std::sync::Arc;

use os_app::{App, AppConfig};
use os_fetch::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use serde_json::{json, Value};

const SESSION_KEY: &str = "sk-TEST-U03-N2-SESSION";

/// App mit Schalter an, OpenAI auf den Mock, leerem Mock-Schlüsselbund; der OpenAI-Schlüssel wird nur für die Sitzung
/// hinterlegt („Schlüssel merken“ aus).
async fn app_with_session_key(home: &Path, mock_url: &str, secrets: Arc<MemorySecretStore>) -> App {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(suggest::NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: 2,
            base_url: Some(mock_url.to_string()),
            ..ProviderEndpoint::default()
        },
    );
    s.save(home).unwrap();
    let app = App::new(AppConfig::new(home).with_secrets(secrets.clone())).expect("App startet");
    let handle = suggest::call(
        &app,
        "ai.accountsTest",
        json!({"action": "saveKey", "provider": "openai", "key": SESSION_KEY, "remember": false}),
    )
    .await
    .expect("saveKey");
    suggest::wait_op(&app, &handle).await;
    assert_eq!(
        os_fetch::SecretStore::get(&*secrets, "ai.openai"),
        None,
        "nur Sitzung, kein Schlüsselbund-Eintrag"
    );
    app
}

/// `decision` mit Modell Anthropic (ohne Schlüssel) und Ersatz OpenAI Decisions (`gpt-6-luna`, Katalog).
async fn decision_with_openai_fallback(app: &App) {
    let mut dto = suggest::call(app, "config.get", Value::Null).await.unwrap();
    dto["config"]["ai"]["enabled"] = json!(true);
    dto["config"]["ai"]["questions"] = json!([{
        "id": "t-page-type", "version": "1.0.0", "name": "Page Type", "type": "predicate",
        "instructions": "Is this a product page?", "subject": "page", "inputs": ["url", "title", "page_text"]
    }]);
    dto["config"]["ai"]["active_questions"] = json!(["t-page-type"]);
    dto["config"]["ai"]["tasks"] = json!({"decision": {
        "model": {"provider": "anthropic", "model": "mock-claude", "endpoint": "messages"},
        "fallback": [{"provider": "openai", "model": "gpt-6-luna", "endpoint": "decisions"}],
        "max_tokens": null, "temperature": null, "effort": null, "max_input_chars": null
    }});
    suggest::call(app, "config.set", dto)
        .await
        .expect("config.set");
}

// spec: AI-009 [M4]
// Ein nur für die Sitzung hinterlegter Schlüssel reicht für die Einwilligungsprüfung (AI-018): Die Datenflusszeile der
// Aufgabe `decision` nennt den Anbieter, über den die Aufgabe mit diesem Schlüssel tatsächlich läuft (OpenAI über die
// Ersatzliste), nicht das gewählte Modell ohne Schlüssel. Nach einem Neustart (Schlüssel weg) fällt die Zeile auf das
// gewählte Modell zurück.
#[tokio::test]
async fn a_session_key_is_enough_for_the_consent_check() {
    let mock = suggest::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let secrets = Arc::new(MemorySecretStore::new());
    let app = app_with_session_key(&home, &mock.url("/openai/v1"), secrets.clone()).await;
    decision_with_openai_fallback(&app).await;
    let provider_of = |v: &Value| -> Vec<String> {
        v["requests"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["row"]["key"]["task"] == "decision")
            .map(|r| r["row"]["key"]["provider"].as_str().unwrap().to_string())
            .collect()
    };
    let v = suggest::call(&app, "ai.consentStatus", Value::Null)
        .await
        .unwrap();
    assert_eq!(provider_of(&v), ["openai"], "{v}");

    drop(app);
    let app = App::new(AppConfig::new(&home).with_secrets(secrets)).expect("App startet");
    decision_with_openai_fallback(&app).await;
    let v = suggest::call(&app, "ai.consentStatus", Value::Null)
        .await
        .unwrap();
    assert_eq!(provider_of(&v), ["anthropic"], "ohne Schlüssel: {v}");
}

// spec: AI-009 [M4]
// Ein nur für die Sitzung hinterlegter Schlüssel erreicht einen Vorschlagslauf gegen den ai-mock: `ai.suggestRun` mit
// Bestätigung sendet an `/openai/v1/responses` (Schlüssel-Header vorhanden; der Mock protokolliert ihn nur geschwärzt),
// der Lauf endet `Completed`.
#[tokio::test]
async fn a_session_key_reaches_a_suggestion_run() {
    let mock = suggest::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    suggest::crawl(&path, suggest::Inputs::Stored);
    let secrets = Arc::new(MemorySecretStore::new());
    let app =
        app_with_session_key(&dir.path().join("home"), &mock.url("/openai/v1"), secrets).await;
    suggest::open_in(&app, &path);
    suggest::grant(&app, &os_ai::tasks::suggest::Element::ALL);
    let op = suggest::call(
        &app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [suggest::id_of("/a/")]}, "confirmed": true}),
    )
    .await
    .expect("ai.suggestRun");
    let result = suggest::result_of(&app, &op).await;
    assert_eq!(result["end"], "Completed", "{result}");
    let sent = mock.responses();
    assert!(
        !sent.is_empty(),
        "Vorschlagslauf sendet mit dem Sitzungsschlüssel"
    );
    assert!(sent
        .iter()
        .all(|r| r.headers.get("authorization").map(String::as_str) == Some("[REDACTED]")));
}
