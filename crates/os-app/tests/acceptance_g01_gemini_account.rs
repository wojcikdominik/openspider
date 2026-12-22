//! Unabhängige Abnahme G01 (Gemini-Konto in der App, Command-Ebene): „Verbinden“, Fehlertexte, Schlüssel, Schalter „KI“.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-007, AI-009 mit Nachtrag 22.12.2026, AI-020 K4-102) und
//! `docs/spec/04-custom-integrations.md` (INTEG-001, INTEG-002, INTEG-160). Gegenstelle: eigener Testserver nach der
//! Dokumentation der Gemini API (`crates/os-ai/tests/acceptance_g01_support/mod.rs`); App und Mock-Schlüsselbund aus
//! `ai_accounts_support.rs` (nur Aufbau, kein Soll).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "../../os-ai/tests/acceptance_g01_support/mod.rs"]
mod g01;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use base::{account, act, app_with, call, connect, list, save_key, Keychain};
use g01::{
    error, invalid_key, leak, leaking_files, models, transport_violations, Reply, Server, KEY,
};
use os_app::App;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use serde_json::{json, Value};

/// App mit Schalter `on` und Gemini auf dem eigenen Testserver.
fn app(home: &Path, server: &Server, on: bool) -> (App, Arc<Keychain>) {
    let mut settings = AppSettings::load(home).unwrap_or_default();
    settings.ai_app.preview_enabled = on;
    settings.ai_app.provider_endpoints.insert(
        "gemini".into(),
        ProviderEndpoint {
            base_url: Some(server.base()),
            ..ProviderEndpoint::default()
        },
    );
    settings.save(home).unwrap();
    let keychain = Arc::new(Keychain::default());
    (app_with(home, keychain.clone()), keychain)
}

fn five_models() -> Reply {
    let text: &[&str] = &["generateContent", "countTokens"];
    let embed: &[&str] = &["embedContent", "batchEmbedContents"];
    Reply::new(
        200,
        models(
            &[
                ("gemini-3.8-flash", text),
                ("gemini-3.5-flash-lite", text),
                ("gemini-3.1-flash-lite", text),
                ("gemini-embedding-001", embed),
                ("gemini-embedding-2", embed),
            ],
            None,
        ),
    )
}

// spec: INTEG-001
// spec: INTEG-160
// spec: INTEG-002
// spec: AI-009
// spec: AI-007
// Schlüssel hinterlegen (maskiert, Konto `ai.gemini`), „Verbinden“ = genau ein Request an die Modellliste → `Verbunden`
// mit 5 Modellen; „Trennen“ → `Nicht verbunden`. Der Schlüssel steht in keiner Antwort und keiner Datei.
#[tokio::test]
async fn connect_loads_the_model_list_with_one_request() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(|_, _| five_models()).await;
    let (app, keychain) = app(home.path(), &server, true);
    assert_eq!(
        account(&list(&app).await, "gemini")["state"],
        "disconnected"
    );
    let saved = save_key(&app, "gemini", KEY, true).await.unwrap();
    let key = &account(&saved, "gemini")["key"];
    assert_eq!(key["status"], "present");
    assert_eq!(key["source"], "keychain");
    assert_eq!(key["envVar"], "OPENSPIDER_AI_KEY_GEMINI");
    assert_eq!(
        key["masked"],
        format!("{}{}", "\u{2022}".repeat(8), &KEY[KEY.len() - 4..])
    );
    assert_eq!(keychain.get("ai.gemini").as_deref(), Some(KEY));
    assert_eq!(server.count(), 0, "Speichern sendet nichts");

    let view = connect(&app, "gemini").await;
    let seen = server.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path()),
        ("GET", "/v1beta/models")
    );
    assert_eq!(transport_violations(&seen[0]), Vec::<String>::new());
    let gemini = account(&view, "gemini");
    assert_eq!(gemini["state"], "connected");
    assert_eq!(gemini["modelCount"], 5);
    assert_eq!(leak(&view.to_string()), None);

    let view = act(&app, json!({"action": "disconnect", "provider": "gemini"}))
        .await
        .unwrap();
    assert_eq!(account(&view, "gemini")["state"], "disconnected");
    assert_eq!(leaking_files(home.path()), Vec::<String>::new());
}

// spec: INTEG-001
// spec: AI-009
// spec: AI-020
// Abgelehnter Schlüssel als 400 (`API_KEY_INVALID`), 401 und 403 → ein Request, `Fehler: <Code> <Meldung>`; spiegelt der
// Anbieter den Schlüssel, ist er in der Meldung maskiert.
#[tokio::test]
async fn a_rejected_key_shows_code_and_message_without_the_key() {
    for code in [400u16, 401, 403] {
        let home = tempfile::tempdir().unwrap();
        let server = Server::start(move |_, _| {
            let message = format!("API key not valid: {KEY}");
            match code {
                400 => invalid_key(&message),
                401 => error(401, "UNAUTHENTICATED", &message, json!([])),
                _ => error(403, "PERMISSION_DENIED", &message, json!([])),
            }
        })
        .await;
        let (app, _keychain) = app(home.path(), &server, true);
        save_key(&app, "gemini", KEY, true).await.unwrap();
        let view = connect(&app, "gemini").await;
        assert_eq!(server.count(), 1, "HTTP {code}");
        let gemini = account(&view, "gemini");
        assert_eq!(gemini["state"], "error", "HTTP {code}: {gemini}");
        assert_eq!(gemini["error"]["kind"], "http", "HTTP {code}: {gemini}");
        assert_eq!(gemini["error"]["status"], code);
        let message = gemini["error"]["message"].as_str().unwrap();
        assert!(message.starts_with("API key not valid"), "{message}");
        assert_eq!(leak(&view.to_string()), None, "HTTP {code}");
        assert_eq!(leaking_files(home.path()), Vec::<String>::new());
    }
}

// spec: INTEG-002
// spec: AI-009
// „Schlüssel merken“ aus: nutzbar in der Sitzung, nichts im Schlüsselbund, nach dem Neustart fort.
#[tokio::test]
async fn a_session_key_is_never_stored() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(|_, _| five_models()).await;
    let (app, keychain) = app(home.path(), &server, true);
    let view = save_key(&app, "gemini", KEY, false).await.unwrap();
    assert_eq!(account(&view, "gemini")["key"]["source"], "session");
    assert_eq!(keychain.writes.load(Ordering::SeqCst), 0);
    let view = connect(&app, "gemini").await;
    assert_eq!(account(&view, "gemini")["state"], "connected");
    drop(app);
    let app = app_with(home.path(), keychain);
    assert_eq!(
        account(&list(&app).await, "gemini")["key"]["status"],
        "missing"
    );
    assert_eq!(leaking_files(home.path()), Vec::<String>::new());
}

// spec: UI-004
// spec: AI-009
// Schalter „KI“ aus: Jede Konto-Aktion für Gemini scheitert wie die übrigen KI-Commands; kein Request, kein Schreiben.
#[tokio::test]
async fn with_the_switch_off_no_account_action_reaches_gemini() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(|_, _| five_models()).await;
    let (app, keychain) = app(home.path(), &server, false);
    let reference = call(&app, "ai.searchRun", json!({})).await.unwrap_err();
    for action in [
        json!({"action": "saveKey", "provider": "gemini", "key": KEY, "remember": true}),
        json!({"action": "connect", "provider": "gemini"}),
        json!({"action": "removeKey", "provider": "gemini"}),
    ] {
        let error = act(&app, action).await.unwrap_err();
        assert_eq!(
            (error.code, &error.message_key),
            (reference.code, &reference.message_key)
        );
        assert_eq!(leak(&format!("{error:?}")), None);
    }
    let error = call(&app, "ai.accountsList", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(error.message_key, reference.message_key);
    assert_eq!(server.count(), 0);
    assert_eq!(keychain.get("ai.gemini"), None);
    assert_eq!(leaking_files(home.path()), Vec::<String>::new());
}
