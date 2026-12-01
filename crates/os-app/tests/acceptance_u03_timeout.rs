//! Unabhängige Abnahme M4-U03: 30-s-Frist des Test-Requests (INTEG-001) mit der Testuhr (tokio, angehaltene Zeit) –
//! ohne echtes Warten. Der Mock nimmt den Request an und antwortet nie (Szenario `hold`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;

use std::time::Duration;

use base::{account, app, call, list, Mock};
use os_fetch::SecretStoreMut;
use serde_json::{json, Value};

async fn timeout_case(provider: &str, models_path: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    let key = format!("sk-TEST-U03-timeout-{provider}");
    if provider == "ollama" {
        call(
            &app,
            "settings.set",
            json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": mock.url("/ollama")}}}}}),
        )
        .await
        .unwrap();
    } else {
        SecretStoreMut::set(&kc.inner, &format!("ai.{provider}"), &key).unwrap();
    }
    mock.scenario(provider, "hold", 1).await;
    let start = tokio::time::Instant::now();
    let handle = call(
        &app,
        "ai.accountsTest",
        json!({"action": "connect", "provider": provider}),
    )
    .await
    .unwrap();
    // Warten, bis der Request beim Mock liegt (kurze Schritte der Testuhr, damit die 30 s nicht übersprungen werden).
    for _ in 0..2000 {
        if mock.log().iter().any(|r| r.path.starts_with(models_path)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let id = handle["opId"].as_str().unwrap().to_string();
    let status = app.ops().wait(&id).await.unwrap();
    let elapsed = start.elapsed();
    let view: Value = match status.result.clone() {
        Some(v) if !v.is_null() => v,
        _ => list(&app).await,
    };
    let a = account(&view, provider);
    assert_eq!(a["state"], json!("error"), "{provider}: {a}");
    assert_eq!(
        a["error"],
        json!({"kind": "timeout", "seconds": 30}),
        "{provider}: `Fehler: Zeitüberschreitung nach 30 s`"
    );
    assert!(
        elapsed >= Duration::from_secs(30) && elapsed < Duration::from_secs(31),
        "{provider}: Frist nach Testuhr {elapsed:?}"
    );
    let n = mock
        .log()
        .iter()
        .filter(|r| r.path.starts_with(models_path))
        .count();
    assert_eq!(n, 1, "{provider}: genau ein Test-Request");
    assert!(
        !view.to_string().contains(&key),
        "{provider}: kein Schlüssel in der Antwort"
    );
    assert!(
        !format!("{status:?}").contains(&key),
        "{provider}: kein Schlüssel im Debug"
    );
}

// spec: INTEG-001 [M4]
// Antwortet der Test-Request nicht innerhalb von 30 s → `Fehler: Zeitüberschreitung nach 30 s` (Anthropic).
#[tokio::test(start_paused = true)]
async fn anthropic_test_request_times_out_after_30_s_on_the_test_clock() {
    timeout_case("anthropic", "/anthropic/v1/models").await;
}

// spec: INTEG-001 [M4]
#[tokio::test(start_paused = true)]
async fn openai_test_request_times_out_after_30_s_on_the_test_clock() {
    timeout_case("openai", "/openai/v1/models").await;
}

// spec: INTEG-001 [M4]
#[tokio::test(start_paused = true)]
async fn openrouter_test_request_times_out_after_30_s_on_the_test_clock() {
    timeout_case("openrouter", "/openrouter/api/v1/models").await;
}

// spec: INTEG-001 [M4]
#[tokio::test(start_paused = true)]
async fn ollama_test_request_times_out_after_30_s_on_the_test_clock() {
    timeout_case("ollama", "/ollama/api/tags").await;
}
