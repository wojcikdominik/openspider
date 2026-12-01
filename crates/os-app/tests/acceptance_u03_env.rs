//! Unabhängige Abnahme M4-U03: Schlüssel aus Umgebungsvariablen (AI-009 mit Nachtrag 25.11.2026) – Leerraum, Vorrang
//! Umgebung > Sitzung > Schlüsselbund, Anzeige „aus Umgebungsvariable“, nie in den Schlüsselbund geschrieben. Geprüft am
//! tatsächlich gesendeten Schlüssel (Echo-Server im Test, weil der ai-mock die Header maskiert).
//!
//! Eigene Testdatei (eigener Prozess), weil die Prozessumgebung verändert wird; ein einziger Test, der die Fälle
//! nacheinander prüft.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use base::{account, act, app_with, list, Keychain};
use os_fetch::SecretStoreMut;
use serde_json::json;

const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
const ENV_OPENAI: &str = "OPENSPIDER_AI_KEY_OPENAI";
const ENV_OPENROUTER: &str = "OPENSPIDER_AI_KEY_OPENROUTER";
const ENV_ANTHROPIC: &str = "OPENSPIDER_AI_KEY_ANTHROPIC";

async fn connect(app: &os_app::App, provider: &str) -> serde_json::Value {
    act(app, json!({"action": "connect", "provider": provider}))
        .await
        .unwrap()
}

async fn disconnect(app: &os_app::App, provider: &str) {
    let _ = act(app, json!({"action": "disconnect", "provider": provider})).await;
}

// spec: AI-009 [M4]
// spec: INTEG-002 [M4]
#[tokio::test]
async fn environment_keys_whitespace_precedence_and_never_written_to_the_keychain() {
    std::env::remove_var(ENV_ANTHROPIC);
    let dir = tempfile::tempdir().unwrap();
    let echo = u03::Echo::start().await;
    u03::write_settings_for(dir.path(), &echo.url(""), None);
    let kc = Arc::new(Keychain::default());
    let app = app_with(dir.path(), kc.clone());

    // (1) Leerraum am Rand der Umgebungsvariable wird entfernt; Anzeige „aus Umgebungsvariable“; kein Schreibvorgang.
    std::env::set_var(ENV_OPENAI, "  sk-TEST-AI-009  ");
    std::env::set_var(ENV_OPENROUTER, "\tsk-TEST-U03-or-env-OREN\n");
    let view = list(&app).await;
    let k = &account(&view, "openai")["key"];
    assert_eq!(k["status"], json!("present"));
    assert_eq!(k["source"], json!("environment"), "„aus Umgebungsvariable“");
    assert_eq!(k["masked"], json!(format!("{MASK}-009")));
    assert_eq!(k["envVar"], json!(ENV_OPENAI));
    assert!(!view.to_string().contains("sk-TEST-AI-009"));
    connect(&app, "openai").await;
    connect(&app, "openrouter").await;
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-AI-009".to_string())]
    );
    assert!(
        echo.keys("openrouter")
            .iter()
            .all(|k| k.as_deref() == Some("sk-TEST-U03-or-env-OREN")),
        "{:?}",
        echo.keys("openrouter")
    );
    assert_eq!(
        kc.writes.load(Ordering::SeqCst),
        0,
        "Umgebungsschlüssel nie in den Schlüsselbund"
    );
    assert_eq!(kc.get("ai.openai"), None);

    // „Entfernen“ lässt die Umgebungsvariable unberührt; ein eingegebener Schlüssel ändert nicht den verwendeten.
    disconnect(&app, "openai").await;
    let view = act(&app, json!({"action": "removeKey", "provider": "openai"}))
        .await
        .unwrap();
    assert_eq!(
        account(&view, "openai")["key"]["source"],
        json!("environment")
    );
    base::save_key(&app, "openai", "sk-TEST-U03-typed-TTTT", true)
        .await
        .unwrap();
    assert_eq!(
        kc.get("ai.openai").as_deref(),
        Some("sk-TEST-U03-typed-TTTT"),
        "nur der eingegebene Wert"
    );
    echo.clear();
    connect(&app, "openai").await;
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-AI-009".to_string())],
        "Umgebung hat Vorrang"
    );

    // (2) Variable nur aus Leerraum + Schlüsselbund-Eintrag → der Schlüsselbund gilt.
    disconnect(&app, "openai").await;
    std::env::set_var(ENV_OPENAI, "   ");
    SecretStoreMut::set(&kc.inner, "ai.openai", "sk-TEST-U03-kc-KKKK").unwrap();
    let view = list(&app).await;
    assert_eq!(account(&view, "openai")["key"]["source"], json!("keychain"));
    echo.clear();
    connect(&app, "openai").await;
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-U03-kc-KKKK".to_string())]
    );

    // (3) Umgebung, Sitzung und Schlüsselbund mit drei verschiedenen Schlüsseln → Umgebung; ohne Umgebung → Sitzung;
    // ohne beide (Neustart beendet die Sitzung) → Schlüsselbund.
    disconnect(&app, "openai").await;
    base::save_key(&app, "openai", "sk-TEST-U03-sess-SSSS", false)
        .await
        .unwrap();
    SecretStoreMut::set(&kc.inner, "ai.openai", "sk-TEST-U03-kc-KKKK").unwrap();
    std::env::set_var(ENV_OPENAI, "sk-TEST-U03-env-EEEE");
    echo.clear();
    let view = connect(&app, "openai").await;
    assert_eq!(
        account(&view, "openai")["key"]["source"],
        json!("environment")
    );
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-U03-env-EEEE".to_string())]
    );

    disconnect(&app, "openai").await;
    std::env::remove_var(ENV_OPENAI);
    echo.clear();
    let view = connect(&app, "openai").await;
    assert_eq!(account(&view, "openai")["key"]["source"], json!("session"));
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-U03-sess-SSSS".to_string())]
    );
    drop(app);

    let app = app_with(dir.path(), kc.clone());
    echo.clear();
    let view = connect(&app, "openai").await;
    assert_eq!(account(&view, "openai")["key"]["source"], json!("keychain"));
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-U03-kc-KKKK".to_string())]
    );

    // Kein Umgebungsschlüssel in einer Datei des Test-Homes.
    assert_eq!(
        u03::leaks(dir.path(), "sk-TEST-AI-009"),
        Vec::<String>::new()
    );
    assert_eq!(
        u03::leaks(dir.path(), "sk-TEST-U03-or-env"),
        Vec::<String>::new()
    );
    std::env::remove_var(ENV_OPENROUTER);
}
