//! fix-ai-weiterleitung (04 INTEG-161, 08 AI-007): Gemini trägt den Schlüssel in `x-goog-api-key`, den `reqwest` bei einer
//! Weiterleitung nicht entfernt. Wie `redirects.rs` für die übrigen Anbieter: 301, 302, 307 und 308 auf einen zweiten
//! Testserver, der keine Anfrage erhalten darf. Fixture-Frage aus `tests/fixtures/ai/decisions`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use os_ai::adapters::gemini::{ApiKey, GeminiConfig};
use os_ai::embeddings::gemini::GeminiEmbeddings;
use os_ai::embeddings::EmbeddingProvider;
use os_ai::keys::AiKeyStore;
use os_ai::provider::{AiProvider, Capabilities, CapabilitySource, Input, Model, Request};
use os_ai::run::ProviderSetup;
use os_fetch::secrets::MemorySecretStore;
use os_model::config::AiAppSettings;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const KEY: &str = "TEST-GEMINI-REDIRECT-0123456789";

/// Zählt Anfragen und beantwortet jede mit `head` (Statuszeile und Köpfe) ohne Inhalt.
async fn server(head: String) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let count: Arc<AtomicUsize> = Arc::default();
    let seen = count.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut data = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let text = String::from_utf8_lossy(&data).to_ascii_lowercase();
                if let Some((head, _)) = text.split_once("\r\n\r\n") {
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if data.len() >= head.len() + 4 + length {
                        break;
                    }
                }
                match stream.read(&mut chunk).await {
                    Ok(n) if n > 0 => data.extend_from_slice(&chunk[..n]),
                    _ => break,
                }
            }
            seen.fetch_add(1, Ordering::SeqCst);
            let answer =
                format!("HTTP/1.1 {head}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    (base, count)
}

// spec: INTEG-161
// spec: AI-007
#[tokio::test]
async fn gemini_does_not_follow_a_redirect() {
    for status in [301, 302, 307, 308] {
        let (target, stolen) = server("200 OK".into()).await;
        let (source, sent) = server(format!("{status} Redirect\r\nlocation: {target}/x")).await;
        let secrets = Arc::new(MemorySecretStore::new());
        secrets.set("ai.gemini", KEY);
        let mut settings = AiAppSettings::default();
        settings
            .provider_endpoints
            .entry("gemini".into())
            .or_default()
            .base_url = Some(format!("{source}/v1beta"));
        let setup = ProviderSetup::from_store(&AiKeyStore::new(secrets), &settings);
        let gemini = setup.adapters().gemini.unwrap();
        let expected = format!("Error: {status} Weiterleitung nicht erlaubt");
        let request = Request {
            model: Model {
                provider: "gemini".into(),
                id: "gemini-3.5-flash-lite".into(),
                endpoint: "chat-completions".into(),
                capabilities: Capabilities {
                    text: true,
                    ..Default::default()
                },
                capability_source: CapabilitySource::ModelCatalog,
                reasoning_levels: Vec::new(),
            },
            required: Default::default(),
            input: vec![Input::Text {
                text: "Seitentext".into(),
            }],
            instructions: "Test".into(),
            questions: Vec::new(),
            response_schema: None,
            max_tokens: Some(64),
            temperature: None,
            effort: None,
            reasoning: Default::default(),
        };
        let models = gemini.list_models().await.unwrap_err();
        assert!(!models.is_transient() && !format!("{models:?}").contains(KEY));
        assert_eq!(models.error.status().unwrap().to_string(), expected);
        let run = gemini.execute(request).await.unwrap_err();
        assert_eq!(run.status().unwrap().to_string(), expected);
        let embeddings = GeminiEmbeddings::new(
            setup.client.clone(),
            GeminiConfig::new(ApiKey::new(KEY)).with_base_url(format!("{source}/v1beta")),
        );
        let texts = vec!["Seitentext".to_string()];
        let embed = embeddings.embed("m", &texts, None).await.unwrap_err();
        assert_eq!(embed.error.status().unwrap().to_string(), expected);
        assert_eq!(sent.load(Ordering::SeqCst), 3, "{status}: je Aufruf einer");
        assert_eq!(stolen.load(Ordering::SeqCst), 0, "{status}");
    }
}
