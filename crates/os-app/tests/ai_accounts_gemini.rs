//! KI-Konto Gemini in der App (AI-007, AI-009, INTEG-001 ab 1.2: fünf KI-Anbieter) gegen den ai-mock.
#[path = "ai_accounts_support.rs"]
mod support;

use std::path::Path;
use std::sync::Arc;

use os_app::App;
use os_model::config::ProviderEndpoint;
use serde_json::{json, Value};
use support::*;

/// App mit allen fünf Basis-URLs auf dem Mock.
fn gemini_app(home: &Path, mock: &Mock) -> (App, Arc<Keychain>) {
    write_settings(home, mock, true);
    let mut s = os_model::settings::AppSettings::load(home).unwrap();
    s.ai_app.provider_endpoints.insert(
        "gemini".into(),
        ProviderEndpoint {
            base_url: Some(mock.url("/gemini/v1beta")),
            ..ProviderEndpoint::default()
        },
    );
    s.save(home).unwrap();
    let keychain = Arc::new(Keychain::default());
    (app_with(home, keychain.clone()), keychain)
}

// spec: AI-009
// spec: INTEG-001 [M4]
// Ab 1.2 (AI-007) führt der Bereich „KI“ fünf Anbieter; jeder beginnt mit `Nicht verbunden`.
#[tokio::test]
async fn five_ai_providers_are_listed_and_start_disconnected() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _) = gemini_app(home.path(), &mock);
    let view = list(&app).await;
    let accounts = view["accounts"].as_array().unwrap();
    let ids: Vec<_> = accounts.iter().map(|a| a["provider"].clone()).collect();
    assert_eq!(
        ids,
        ["anthropic", "openai", "openrouter", "ollama", "gemini"]
    );
    assert!(accounts.iter().all(|a| a["state"] == "disconnected"));
    let key = &account(&view, "gemini")["key"];
    assert_eq!(key["status"], "missing");
    assert_eq!(key["envVar"], "OPENSPIDER_AI_KEY_GEMINI");
    assert_eq!(mock.count("gemini"), 0);
}

// spec: AI-007
// spec: AI-009
// spec: INTEG-002 [M4]
// Schlüssel unter `ai.gemini`, genau ein Test-Request, Modellanzahl, Fähigkeiten aus dem Katalog, Preis aus der
// Tabelle, Modell in der Modellwahl; Trennen und Entfernen; der Schlüssel steht in keiner Datei und keiner Antwort.
#[tokio::test]
async fn gemini_connects_with_one_request_and_offers_its_models() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = gemini_app(home.path(), &mock);
    save_key(&app, "gemini", KEY, true).await.unwrap();
    assert_eq!(keychain.get("ai.gemini").as_deref(), Some(KEY));
    let view = connect(&app, "gemini").await;
    let acc = account(&view, "gemini");
    assert_eq!(acc["state"], "connected", "{acc}");
    assert_eq!(acc["modelCount"], 3);
    assert_eq!(acc["balance"], Value::Null);
    assert_eq!(mock.count("gemini"), 1);
    assert!(mock.log()[0].path.starts_with("/gemini/v1beta/models?"));

    let lite = model(&view, "gemini", "gemini-3.5-flash-lite", "chat-completions");
    assert_eq!(lite["live"], true);
    assert_eq!(lite["name"], "Mock Flash-Lite");
    assert_eq!(lite["context"], 1_048_576);
    assert_eq!(lite["capabilities"]["vision"], true);
    assert_eq!(lite["capabilities"]["structuredOutput"], true);
    assert_eq!(lite["price"]["inputPerMillion"], "0.30");
    assert_eq!(lite["price"]["source"], "table");
    let unknown = model(&view, "gemini", "mock-gemini", "chat-completions");
    assert_eq!(unknown["capabilitiesKnown"], false);
    let embed = model(&view, "gemini", "gemini-embedding-001", "embeddings");
    assert_eq!(embed["capabilities"]["embeddings"], true);

    let settings = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    assert_eq!(settings["keys"]["gemini"], "present");
    let title = settings["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["task"] == "suggest-title")
        .unwrap();
    let assignable = |id: &str| {
        title["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["provider"] == "gemini" && m["model"] == id)
            .map(|m| m["assignable"].clone())
    };
    assert_eq!(assignable("gemini-3.5-flash-lite"), Some(json!(true)));
    assert_eq!(assignable("mock-gemini"), Some(json!(false)));

    assert!(!view.to_string().contains(KEY) && !settings.to_string().contains(KEY));
    assert!(files_containing(home.path(), KEY).is_empty());
    let view = act(&app, json!({"action": "removeKey", "provider": "gemini"}))
        .await
        .unwrap();
    assert_eq!(account(&view, "gemini")["state"], "disconnected");
    assert_eq!(keychain.get("ai.gemini"), None);
}

// spec: AI-007
// spec: INTEG-001 [M4]
// Ungültiger Schlüssel: Gemini antwortet mit HTTP 400, der Status nennt Code und Meldung des Anbieters.
#[tokio::test]
async fn an_invalid_gemini_key_shows_the_provider_message() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _) = gemini_app(home.path(), &mock);
    save_key(&app, "gemini", KEY, true).await.unwrap();
    mock.scenario("gemini", "key-invalid", 1).await;
    let view = connect(&app, "gemini").await;
    let acc = account(&view, "gemini");
    assert_eq!(acc["state"], "error");
    assert_eq!(
        acc["error"],
        json!({"kind": "http", "status": 400, "message": "API key not valid. Please pass a valid API key."})
    );
}
