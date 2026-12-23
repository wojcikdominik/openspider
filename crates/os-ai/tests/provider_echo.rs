//! Seiteninhalt in Fehlermeldungen der Anbieter (AI-014): Jeder Adapter ersetzt die gesendete Eingabe in der Meldung, bevor
//! sie in Status und Protokoll gelangt; der Grund des Anbieters bleibt lesbar.
#[path = "acceptance_p02a_support/mod.rs"]
mod support;

use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig};
use os_ai::adapters::gemini::{GeminiAdapter, GeminiConfig};
use os_ai::adapters::ollama::{OllamaAdapter, OllamaConfig};
use os_ai::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig};
use os_ai::adapters::shared::ApiKey;
use os_ai::limits::AttemptFailure;
use os_ai::provider::{
    Capabilities, CapabilitySource, Input, Model, ProviderError, ReasoningLevel, Request,
};
use os_model::config::StructuredMode;
use serde_json::{json, Value};
use support::*;

const PAGE: &str = "ANFANG der Seite\n\nmit \"Zitat\" und genug Text für einen Abschnitt ENDE";

fn request(provider: &str) -> Request {
    Request {
        model: Model {
            id: "modell".into(),
            provider: provider.into(),
            endpoint: "chat-completions".into(),
            capabilities: Capabilities {
                text: true,
                ..Capabilities::default()
            },
            capability_source: CapabilitySource::ModelCatalog,
            reasoning_levels: Vec::new(),
        },
        required: Capabilities::default(),
        input: vec![Input::Text { text: PAGE.into() }],
        instructions: "Fasse zusammen.".into(),
        questions: Vec::new(),
        response_schema: None,
        max_tokens: Some(10),
        temperature: None,
        effort: None,
        reasoning: ReasoningLevel::ModelDefault,
    }
}

/// Alle Texte des Körpers, wie ein Anbieter sie wiederholen würde.
fn echo(body: &Value) -> String {
    match body {
        Value::String(text) => format!("{text} "),
        Value::Array(items) => items.iter().map(echo).collect(),
        Value::Object(map) => map.values().map(echo).collect(),
        _ => String::new(),
    }
}

fn message(failure: AttemptFailure) -> String {
    match failure.error {
        ProviderError::Http { message, .. } => message,
        other => panic!("{other:?}"),
    }
}

// spec: AI-014
#[tokio::test]
async fn no_adapter_passes_the_sent_page_on() {
    let raw = Raw::start(|_, body, _| {
        let text = format!("Input rejected: {}(code 7)", echo(body));
        // Ollama meldet den Text direkt unter `error`.
        let error = if body.get("options").is_some() {
            json!(text)
        } else {
            json!({"message": text, "type": "invalid_request_error"})
        };
        (400, json!({ "error": error }).to_string())
    })
    .await;
    let base = format!("http://{}", raw.addr);
    let client = || reqwest::Client::builder().no_proxy().build().unwrap();
    let key = || ApiKey::new("sk-test-0123456789");
    let anthropic = AnthropicAdapter::new(
        client(),
        AnthropicConfig::new(key()).with_base_url(base.clone()),
    );
    let openrouter = OpenRouterAdapter::new(
        client(),
        OpenRouterConfig::new(key()).with_base_url(base.clone()),
    );
    let gemini = GeminiAdapter::new(
        client(),
        GeminiConfig::new(key()).with_base_url(base.clone()),
    );
    let ollama = OllamaAdapter::new(client(), OllamaConfig::new().with_base_url(base.clone()));
    let local = cs::endpoint(
        "gw",
        &format!("{base}/v1"),
        vec![cs::model("modell", StructuredMode::None)],
    );
    let custom = cs::adapter(&local, &cs::keys(), cs::Names::mock());
    let failures = [
        (
            "anthropic",
            anthropic.send(&request("anthropic"), None).await,
        ),
        (
            "openrouter",
            openrouter.send(&request("openrouter"), None).await,
        ),
        ("gemini", gemini.send(&request("gemini"), None).await),
        ("ollama", ollama.send(&request("ollama"), None).await),
        ("custom", custom.send(&request("custom:gw"), None).await),
    ];
    assert_eq!(raw.requests().len(), failures.len());
    for (name, result) in failures {
        let text = message(result.unwrap_err());
        assert!(text.contains("Input rejected: "), "{name}: {text}");
        assert!(text.contains("[…]"), "{name}: {text}");
        for part in ["ANFANG", "Zitat", "ENDE"] {
            assert!(!text.contains(part), "{name}: {text}");
        }
    }
}
