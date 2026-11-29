//! `AiProvider::execute_detailed` je Adapter (M4-N01, Auflagen B11/B12): Abbruch an der Ausgabegrenze mit den gemeldeten
//! Tokens, Refusal mit dem Text des Anbieters – über `provider::execute_detailed`, den Weg von `policy::guard::execute`.
//! Gegen den ai-mock; der Anthropic-Refusal-Grund (`stop_details`) über einen vorbereiteten Server, weil der Mock kein
//! `stop_details` sendet (bekannte Abweichung B6).
#[path = "adapter_anthropic_support.rs"]
mod support;

use os_ai::adapters::anthropic::AnthropicAdapter;
use os_ai::adapters::ollama::{self, OllamaAdapter, OllamaConfig};
use os_ai::adapters::openrouter::OpenRouterAdapter;
use os_ai::provider::{execute_detailed, Model, Outcome, ProviderError};
use os_ai::{AiStatus, PreviewSwitch};
use support::*;

fn ollama_model() -> Model {
    Model {
        provider: "ollama".into(),
        id: "mock-llama".into(),
        endpoint: ollama::ENDPOINT.into(),
        capabilities: ollama::default_capabilities(),
        capability_source: os_ai::provider::CapabilitySource::ModelCatalog,
        reasoning_levels: Vec::new(),
    }
}

// spec: AI-014 [M4]
// spec: AI-020 [M4]
// Über den Weg von `guard::execute`: Szenario `output-limit` → `Error: Output limit reached`, und die Angaben tragen die
// gemeldeten Tokens (Ausgabe > 0) und HTTP 200 – für Anthropic, OpenRouter und Ollama.
#[tokio::test]
async fn output_limit_carries_the_reported_usage() {
    let mock = Mock::start().await;
    let anthropic = AnthropicAdapter::new(reqwest::Client::new(), mock.anthropic_config());
    let openrouter = OpenRouterAdapter::new(reqwest::Client::new(), mock.openrouter_config());
    let ollama = OllamaAdapter::new(
        reqwest::Client::new(),
        OllamaConfig::new().with_base_url(mock.server.base_url("ollama")),
    );
    let cases: [(&dyn os_ai::provider::AiProvider, Model); 3] = [
        (&anthropic, anthropic_model()),
        (&openrouter, openrouter_model()),
        (&ollama, ollama_model()),
    ];
    for (adapter, model) in cases {
        let name = model.provider.clone();
        let request = text_request(model, "N01 B11 MOCK-SCENARIO:output-limit");
        let (outcome, details) = execute_detailed(PreviewSwitch::ON, adapter, request).await;
        assert!(
            matches!(outcome, Outcome::Status(AiStatus::OutputLimitReached)),
            "{name}: {outcome:?}"
        );
        assert_eq!(details.http_status, Some(200), "{name}");
        let usage = details.usage.expect("gemeldete Tokens");
        assert!(usage.output_tokens.unwrap_or(0) > 0, "{name}: {usage:?}");
        assert!(usage.input_tokens.unwrap_or(0) > 0, "{name}: {usage:?}");
    }
}

// spec: AI-014 [M4]
// spec: AI-005 [M4]
// OpenRouter-Refusal (Szenario `refusal`): Status `Refusal`, Refusal-Text des Anbieters in den Angaben.
#[tokio::test]
async fn openrouter_refusal_carries_the_text() {
    let mock = Mock::start().await;
    let adapter = OpenRouterAdapter::new(reqwest::Client::new(), mock.openrouter_config());
    let request = text_request(openrouter_model(), "N01 B12 MOCK-SCENARIO:refusal");
    let (outcome, details) = execute_detailed(PreviewSwitch::ON, &adapter, request).await;
    assert!(
        matches!(outcome, Outcome::Status(AiStatus::Refusal)),
        "{outcome:?}"
    );
    assert_eq!(details.refusal_reason.as_deref(), Some("Fixture refusal"));
}

// spec: AI-014 [M4]
// spec: AI-002 [M4]
// Anthropic-Refusal mit `stop_details` (vorbereiteter Server): der Grund kommt ungekürzt in den Angaben an; ohne
// `stop_details` (ai-mock) bleibt er leer.
#[tokio::test]
async fn anthropic_refusal_carries_stop_details() {
    let long = "r".repeat(600);
    let body = serde_json::json!({
        "id": "msg_n01", "type": "message", "role": "assistant", "model": "mock-claude",
        "content": [{"type": "text", "text": "No."}],
        "stop_reason": "refusal", "stop_details": long,
        "usage": {"input_tokens": 10, "output_tokens": 2}
    })
    .to_string();
    let server = HeaderServer::start(vec![Canned {
        status: 200,
        headers: vec![("request-id".into(), "req_n01".into())],
        body,
    }])
    .await;
    let adapter = AnthropicAdapter::new(
        reqwest::Client::new(),
        os_ai::adapters::anthropic::AnthropicConfig::new(os_ai::adapters::anthropic::ApiKey::new(
            KEY,
        ))
        .with_base_url(server.base_url()),
    );
    let request = text_request(anthropic_model(), "N01 B12");
    let (outcome, details) = execute_detailed(PreviewSwitch::ON, &adapter, request).await;
    assert!(
        matches!(outcome, Outcome::Status(AiStatus::Refusal)),
        "{outcome:?}"
    );
    assert_eq!(details.refusal_reason.as_deref(), Some(long.as_str()));
    assert_eq!(details.provider_request_id.as_deref(), Some("req_n01"));

    let mock = Mock::start().await;
    let adapter = AnthropicAdapter::new(reqwest::Client::new(), mock.anthropic_config());
    let request = text_request(anthropic_model(), "N01 B12 MOCK-SCENARIO:refusal");
    let (outcome, details) = execute_detailed(PreviewSwitch::ON, &adapter, request).await;
    assert!(
        matches!(outcome, Outcome::Status(AiStatus::Refusal)),
        "{outcome:?}"
    );
    assert_eq!(details.refusal_reason, None);
}

// spec: AI-001 [M4]
// Der Standardrumpf von `execute_detailed` ruft `execute` und liefert keine Zusatzangaben.
#[tokio::test]
async fn default_execute_detailed_has_no_details() {
    struct Plain;
    impl os_ai::provider::AiProvider for Plain {
        fn provider_id(&self) -> &str {
            "anthropic"
        }
        fn models(&self) -> os_ai::provider::ProviderFuture<'_, Vec<Model>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn execute(
            &self,
            _request: os_ai::provider::Request,
        ) -> os_ai::provider::ProviderFuture<'_, os_ai::provider::Response> {
            Box::pin(async { Err(ProviderError::output_limit("max_tokens")) })
        }
    }
    let request = text_request(anthropic_model(), "x");
    let (outcome, details) = execute_detailed(PreviewSwitch::ON, &Plain, request).await;
    assert!(matches!(
        outcome,
        Outcome::Status(AiStatus::OutputLimitReached)
    ));
    assert_eq!(details, os_ai::provider::ExecutionDetails::default());
}
