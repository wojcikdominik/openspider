//! M4-U03: Schlüssel aus Umgebungsvariablen (AI-009). Eigene Testdatei mit genau einem Test, weil der Test die
//! Prozessumgebung ändert (`OPENSPIDER_AI_KEY_*`); kein anderer Test läuft in diesem Prozess.
#[path = "ai_accounts_support.rs"]
mod support;

use std::sync::atomic::Ordering;

use serde_json::json;
use support::*;

const VAR: &str = "OPENSPIDER_AI_KEY_OPENROUTER";

// spec: AI-009 [M4]
// Ein über Umgebungsvariable gesetzter Schlüssel wird verwendet (Leerraum am Rand entfernt) und nie in den Schlüsselbund
// geschrieben; die Konten zeigen „aus Umgebungsvariable“. Variable nur aus Leerraum → der Schlüsselbund-Eintrag gilt.
// Vorrang: Umgebung vor Sitzung vor Schlüsselbund (drei verschiedene Testschlüssel).
#[tokio::test]
async fn environment_key_is_used_shown_as_such_and_never_written() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = app(home.path(), &mock, true);

    std::env::set_var(VAR, format!("  {KEY}  "));
    let view = list(&app).await;
    let key = &account(&view, "openrouter")["key"];
    assert_eq!(key["status"], "present");
    assert_eq!(key["source"], "environment");
    assert_eq!(key["envVar"], VAR);
    assert_eq!(key["masked"], "••••••••-009");
    let view = connect(&app, "openrouter").await;
    assert_eq!(account(&view, "openrouter")["state"], "connected");
    assert_eq!(keychain.writes.load(Ordering::SeqCst), 0);
    assert_eq!(keychain.get("ai.openrouter"), None);
    assert!(!view.to_string().contains(KEY));

    // Drei Quellen mit drei Schlüsseln: Umgebung > Sitzung > Schlüsselbund.
    keychain.inner.set("ai.openrouter", "sk-TEST-AI-009-KCHN");
    let session = os_app::commands::ai_accounts::key_store(&app);
    session
        .save(
            os_ai::keys::AiKeyProvider::OpenRouter,
            "sk-TEST-AI-009-SESS",
            false,
        )
        .unwrap();
    keychain.inner.set("ai.openrouter", "sk-TEST-AI-009-KCHN");
    std::env::set_var(VAR, "sk-TEST-AI-009-ENVV");
    let masked = |v: &serde_json::Value| account(v, "openrouter")["key"]["masked"].clone();
    assert_eq!(masked(&list(&app).await), json!("••••••••ENVV"));
    std::env::remove_var(VAR);
    assert_eq!(masked(&list(&app).await), json!("••••••••SESS"));
    session
        .remove(os_ai::keys::AiKeyProvider::OpenRouter)
        .unwrap();
    keychain.inner.set("ai.openrouter", "sk-TEST-AI-009-KCHN");
    assert_eq!(masked(&list(&app).await), json!("••••••••KCHN"));

    // Variable nur aus Leerraum hat keinen Vorrang.
    std::env::set_var(VAR, "   ");
    let view = list(&app).await;
    let key = &account(&view, "openrouter")["key"];
    assert_eq!(key["source"], "keychain");
    assert_eq!(key["masked"], "••••••••KCHN");
    std::env::remove_var(VAR);
}
