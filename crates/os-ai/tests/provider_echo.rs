//! Seiteninhalt in Fehlermeldungen der Anbieter (AI-014): Jeder Adapter ersetzt die gesendete Eingabe in der Meldung, bevor
//! sie in Status und Protokoll gelangt; der Grund des Anbieters bleibt lesbar.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig};
use os_ai::adapters::ollama::{OllamaAdapter, OllamaConfig};
use os_ai::adapters::openai_responses::client::{self, OpenAiAccount, OpenAiConfig, OpenAiHttp};
use os_ai::adapters::openai_responses::OpenAiResponses;
use os_ai::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig};
use os_ai::adapters::shared::ApiKey;
use os_ai::limits::AttemptFailure;
use os_ai::provider::{
    Capabilities, CapabilitySource, Input, Model, ProviderError, ReasoningLevel, Request,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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

/// Server, der jeden Request mit HTTP 400 und dessen eigenen Texten beantwortet; liefert Adresse und Zähler.
async fn echo_server() -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let (mut data, mut chunk) = (Vec::new(), [0u8; 4096]);
            let body: Value = loop {
                let n = socket.read(&mut chunk).await.unwrap();
                assert_ne!(n, 0, "Request unvollständig");
                data.extend_from_slice(&chunk[..n]);
                let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                if let Ok(body) = serde_json::from_slice(&data[end + 4..]) {
                    break body;
                }
            };
            seen.fetch_add(1, Ordering::SeqCst);
            let text = format!("Input rejected: {}(code 7)", echo(&body));
            // Ollama meldet den Text direkt unter `error`.
            let error = if body.get("options").is_some() {
                json!(text)
            } else {
                json!({"message": text, "type": "invalid_request_error"})
            };
            let reply = json!({ "error": error }).to_string();
            let head = format!(
                "HTTP/1.1 400 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                reply.len()
            );
            socket.write_all(head.as_bytes()).await.unwrap();
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (base, count)
}

// spec: AI-014
#[tokio::test]
async fn no_adapter_passes_the_sent_page_on() {
    let (base, count) = echo_server().await;
    let http = || reqwest::Client::builder().no_proxy().build().unwrap();
    let key = || ApiKey::new("sk-test-0123456789");
    let anthropic = AnthropicAdapter::new(
        http(),
        AnthropicConfig::new(key()).with_base_url(base.clone()),
    );
    let openrouter = OpenRouterAdapter::new(
        http(),
        OpenRouterConfig::new(key()).with_base_url(base.clone()),
    );
    let ollama = OllamaAdapter::new(http(), OllamaConfig::new().with_base_url(base.clone()));
    let openai = OpenAiResponses::new(OpenAiHttp::new(
        http(),
        OpenAiConfig::new(client::ApiKey::new("sk-test-0123456789")).with_base_url(base.clone()),
        OpenAiAccount::new(),
    ));
    let failures = [
        (
            "anthropic",
            anthropic.send(&request("anthropic"), None).await,
        ),
        (
            "openrouter",
            openrouter.send(&request("openrouter"), None).await,
        ),
        ("ollama", ollama.send(&request("ollama"), None).await),
    ];
    assert_eq!(count.load(Ordering::SeqCst), failures.len());
    let openai = openai.send(&request("openai"), None, None).await;
    let failures = failures.map(|(name, result)| (name, message(result.unwrap_err())));
    let openai = ("openai", message(openai.unwrap_err()));
    for (name, text) in failures.into_iter().chain([openai]) {
        assert!(text.contains("Input rejected: "), "{name}: {text}");
        assert!(text.contains("[…]"), "{name}: {text}");
        for part in ["ANFANG", "Zitat", "ENDE"] {
            assert!(!text.contains(part), "{name}: {text}");
        }
    }
}
