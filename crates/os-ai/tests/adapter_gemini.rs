//! Adapter Gemini (AI-007) gegen ai-mock (`/gemini/v1beta/…`): Contract-Test, Request-Form, Bilder, Modellliste,
//! Verweigerung, Ausgabegrenze, Fehler- und Drosselbehandlung. Der Schlüssel erscheint nirgends.
#[path = "adapter_anthropic_support.rs"]
mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::adapters::anthropic::{image_input, AdapterReply};
use os_ai::adapters::gemini::{GeminiAdapter, GeminiConfig, PROVIDER_ID};
use os_ai::adapters::shared::ApiKey;
use os_ai::catalog::{Endpoint, PriceKey, PriceTable};
use os_ai::limits::{Execution, Limiter, ProviderLimits, RequestSpec};
use os_ai::provider::{
    execute, AiProvider, Capabilities, CapabilitySource, Outcome, ProviderError, ReasoningLevel,
    Request,
};
use os_ai::schema::RawAnswer;
use os_ai::{AiStatus, PreviewSwitch};
use serde_json::json;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const GENERATE: &str = "/gemini/v1beta/models/gemini-3.5-flash-lite:generateContent";
const GEMINI_KEY: &str = "TEST-AI-007+/=echo0123456789";

fn config(mock: &Mock) -> GeminiConfig {
    GeminiConfig::new(ApiKey::new(GEMINI_KEY))
        .with_base_url(format!("{}/v1beta", mock.server.base_url("gemini")))
}

/// Adapter mit den Fähigkeiten und Stufen der ausgelieferten Preistabelle.
fn adapter(mock: &Mock) -> GeminiAdapter {
    let table = PriceTable::bundled().unwrap();
    GeminiAdapter::new(reqwest::Client::new(), config(mock))
        .with_capabilities(table.capability_lookup(PROVIDER_ID, Endpoint::ChatCompletions))
        .with_reasoning_levels(table.reasoning_lookup(PROVIDER_ID, Endpoint::ChatCompletions))
}

fn gemini_model() -> os_ai::provider::Model {
    let mut m = model(PROVIDER_ID, "gemini-3.5-flash-lite", full_caps());
    m.capability_source = CapabilitySource::ModelCatalog;
    m.reasoning_levels = vec![
        ReasoningLevel::Minimal,
        ReasoningLevel::Low,
        ReasoningLevel::Medium,
        ReasoningLevel::High,
    ];
    m
}

/// Begrenzung mit Testuhr; der lange Timeout gilt auch für Gemini (die Testuhr überspringt jeden anderen sofort).
fn gemini_limiter() -> Arc<Limiter> {
    limiter_with(LONG_TIMEOUT, 1, |config| {
        config.providers.insert(
            "gemini".into(),
            ProviderLimits {
                concurrent_requests: 1,
                timeout: LONG_TIMEOUT,
            },
        );
    })
}

async fn run(
    limiter: &Limiter,
    adapter: &GeminiAdapter,
    request: &Request,
) -> Execution<AdapterReply> {
    limiter
        .run(
            &RequestSpec::new(PROVIDER_ID, request.model.id.clone(), 100),
            |_| adapter.send(request, None),
        )
        .await
}

// spec: AI-007
// spec: AI-001
// Contract-Test: dieselbe Aufgabe („gib {"ok": true} nach Schema zurück“) wie bei den anderen Adaptern, gleiches
// geparstes Ergebnis; `reasoning=40` ändert es nicht und liefert `reasoning_tokens = 40` als Teil der Ausgabe.
#[tokio::test]
async fn contract_task_returns_ok_true_through_the_common_interface() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    let request = schema_request(gemini_model(), "Return ok true", contract_schema());
    let Outcome::Completed(plain) = execute(PreviewSwitch::ON, &adapter, request.clone()).await
    else {
        panic!("Contract-Aufgabe nicht erfolgreich");
    };
    assert_eq!(plain.content, Some(json!({"ok": true})));
    assert_eq!(plain.usage.reasoning_tokens, None);
    assert_eq!(
        plain.provider_request_id.as_deref(),
        Some("resp_mock_gemini")
    );

    mock.scenario("gemini", "reasoning=40", 1).await;
    let thinking = adapter.execute(request).await.unwrap();
    assert_eq!(thinking.content, plain.content);
    assert_eq!(thinking.usage.reasoning_tokens, Some(40));
    assert_eq!(
        thinking.usage.output_tokens,
        plain.usage.output_tokens.map(|t| t + 40)
    );
    assert_eq!(thinking.usage.input_tokens, plain.usage.input_tokens);
    assert_eq!(thinking.usage.cache_write_tokens, None);
}

// spec: AI-007
// Request-Form: Schlüssel nur im Header, Systemtext, Antwortschema, Ausgabegrenze, Bild inline mit Medientyp,
// `store: false`.
#[tokio::test]
async fn request_carries_schema_image_and_system_text_and_never_the_key() {
    let mock = Mock::start().await;
    let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
    let mut request = schema_request(gemini_model(), "Beschreibe", contract_schema());
    request.input.push(image_input(&png).unwrap());
    adapter(&mock).execute(request).await.unwrap();
    let log = mock.requests_to(GENERATE);
    assert_eq!(log.len(), 1);
    let body = &mock.bodies(GENERATE)[0];
    assert_eq!(body["store"], false);
    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][0]["parts"][0]["text"], "Beschreibe");
    let image = &body["contents"][0]["parts"][1]["inlineData"];
    assert_eq!(image["mimeType"], "image/png");
    assert_eq!(image["data"], "iVBORw0KGgoBAgM=");
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        "Antworte knapp."
    );
    let generation = &body["generationConfig"];
    assert_eq!(generation["maxOutputTokens"], 256);
    assert_eq!(
        generation["responseFormat"]["text"],
        json!({"mimeType": "APPLICATION_JSON", "schema": contract_schema()})
    );
    assert!(generation.get("thinkingConfig").is_none());
    assert_eq!(log[0].headers["x-goog-api-key"], "[REDACTED]");
    let text = serde_json::to_string(&log).unwrap();
    assert!(!text.contains(GEMINI_KEY) && !log[0].path.contains("key="));
}

// spec: AI-007
// spec: AI-011
// Reasoning-Stufe: `thinkingLevel` der effektiven Stufe; „aus“ gibt es bei diesem Modell nicht → niedrigste Stufe;
// `max` → höchste verfügbare; `model-default` → kein Feld.
#[tokio::test]
async fn reasoning_levels_map_to_thinking_level() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    for (level, expected) in [
        (ReasoningLevel::Off, Some("MINIMAL")),
        (ReasoningLevel::Low, Some("LOW")),
        (ReasoningLevel::Max, Some("HIGH")),
        (ReasoningLevel::ModelDefault, None),
    ] {
        let mut request = text_request(gemini_model(), "x");
        request.reasoning = level;
        adapter.execute(request).await.unwrap();
        let bodies = mock.bodies(GENERATE);
        let sent = bodies
            .last()
            .unwrap()
            .pointer("/generationConfig/thinkingConfig")
            .cloned();
        assert_eq!(
            sent,
            expected.map(|l| json!({"thinkingLevel": l})),
            "{level}"
        );
    }
}

// spec: AI-007
// spec: AI-010
// Modellliste mit einem Request: Grenzen und Embeddings aus der API, Bild und strukturierte Ausgabe aus dem Katalog;
// ein Modell ohne Katalogeintrag hat keine Fähigkeit, ein Live-Modell erscheint nicht.
#[tokio::test]
async fn model_list_combines_api_and_catalog() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    let list = adapter.list_models().await.unwrap();
    assert_eq!(mock.requests_to("/gemini/v1beta/models").len(), 1);
    let ids: Vec<_> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gemini-3.5-flash-lite",
            "mock-gemini",
            "gemini-embedding-001"
        ]
    );
    assert_eq!(list[0].output_token_limit, Some(65_536));
    let models: Vec<_> = list.iter().map(|m| adapter.to_model(m)).collect();
    let c = models[0].capabilities;
    assert!(c.text && c.structured_output && c.vision && !c.embeddings && !c.batch);
    assert_eq!(models[0].endpoint, "chat-completions");
    assert_eq!(
        models[0].reasoning_levels.first(),
        Some(&ReasoningLevel::Minimal)
    );
    assert_eq!(models[1].capabilities, Capabilities::default());
    assert!(models[2].capabilities.embeddings && !models[2].capabilities.text);
    assert_eq!(models[2].endpoint, "embeddings");
}

// spec: AI-007
// Folgeseiten der Modellliste werden über `nextPageToken` geladen.
#[tokio::test]
async fn model_list_follows_the_page_token() {
    let page = |id: &str, next: Option<&str>| {
        Canned {
        status: 200,
        headers: Vec::new(),
        body: json!({
            "models": [{"name": format!("models/{id}"), "supportedGenerationMethods": ["generateContent"]}],
            "nextPageToken": next,
        })
        .to_string(),
    }
    };
    let server = HeaderServer::start(vec![page("a", Some("t/2")), page("b", None)]).await;
    let adapter = GeminiAdapter::new(
        reqwest::Client::new(),
        GeminiConfig::new(ApiKey::new(GEMINI_KEY)).with_base_url(server.base_url()),
    );
    let ids: Vec<_> = adapter
        .list_models()
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, ["a", "b"]);
    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen[0], "GET /models?pageSize=1000 HTTP/1.1");
    assert_eq!(
        seen[1],
        "GET /models?pageSize=1000&pageToken=t%2F2 HTTP/1.1"
    );
}

// spec: AI-007
// Die ausgelieferte Tabelle führt für Gemini Preis mit Quelle und Prüfdatum, Fähigkeiten und Ausgabegrenze.
#[test]
fn bundled_catalog_has_priced_gemini_models_with_source() {
    let table = PriceTable::bundled().unwrap();
    let entries: Vec<_> = table
        .entries()
        .iter()
        .filter(|e| e.provider == PROVIDER_ID)
        .collect();
    assert!(entries.iter().any(|e| e.endpoint == Endpoint::Embeddings));
    for e in entries {
        assert!(e.source_url.starts_with("https://aistudio.google.com/"));
        assert!(e.verified_date().is_some() && e.capabilities.is_some());
        assert!(!e.reasoning_levels().contains(&ReasoningLevel::Off));
    }
    let key = PriceKey::new(
        PROVIDER_ID,
        "gemini-3.5-flash-lite",
        Endpoint::ChatCompletions,
    );
    let rates = table.get(&key).unwrap().rates(None).unwrap();
    assert_eq!((rates.input_pico, rates.output_pico), (300_000, 2_500_000));
}

// spec: AI-038
// spec: AI-007
// Verweigerung der Eingabe (`promptFeedback.blockReason`) und der Ausgabe (`finishReason`): Refusal mit Grund, ein
// Request, kein Parse-Versuch. Ein anderer Abbruch ist keine Verweigerung.
#[tokio::test]
async fn blocked_prompt_and_blocked_answer_are_refusals() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    let limiter = gemini_limiter();
    let schema = contract_schema();
    let request = schema_request(gemini_model(), "x", schema.clone());
    for (scenario, reason) in [
        ("refusal", "SAFETY"),
        ("refusal-finish", "PROHIBITED_CONTENT"),
    ] {
        let before = mock.requests_to(GENERATE).len();
        mock.scenario("gemini", scenario, 1).await;
        let execution = run(&limiter, &adapter, &request).await;
        assert_eq!(status(&execution, Some(&schema)), AiStatus::Refusal);
        let reply = execution.result.unwrap();
        assert_eq!(reply.refusal_reason.as_deref(), Some(reason));
        assert_eq!(mock.requests_to(GENERATE).len() - before, 1);
    }
    mock.scenario("gemini", "finish-other", 1).await;
    let reply = adapter.send(&request, None).await.unwrap();
    assert!(matches!(reply.raw, RawAnswer::Unparsable { .. }));
}

// spec: AI-020
// spec: AI-007
// Abbruch an der Ausgabegrenze: `Error: Output limit reached`, `Error Code = MAX_TOKENS`, kein Teilergebnis, Tokens
// verbucht.
#[tokio::test]
async fn output_limit_is_its_own_error_with_reported_tokens() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    let request = schema_request(gemini_model(), "x", contract_schema());
    mock.scenario("gemini", "output-limit", 1).await;
    let detailed = adapter.execute_detailed(request).await;
    let error = detailed.result.unwrap_err();
    assert_eq!(error.status(), Some(AiStatus::OutputLimitReached));
    assert_eq!(
        error,
        os_ai::provider::ProviderError::output_limit("MAX_TOKENS")
    );
    let usage = detailed.details.usage.unwrap();
    assert_eq!(usage.output_tokens, Some(256));
    assert_eq!(usage.reasoning_tokens, Some(256));
}

// spec: INTEG-005
// spec: AI-007
// 429 und 503 werden wiederholt, `Retry-After` geht vor dem Backoff; 400 wird nicht wiederholt.
#[tokio::test]
async fn throttling_and_overload_are_retried() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    let request = text_request(gemini_model(), "x");
    for (scenario, count, attempts, waited) in [
        ("429x2", 3, 3, 3),
        ("retry-after-7", 2, 2, 7),
        ("503-retry-after-4", 1, 2, 4),
    ] {
        let limiter = gemini_limiter();
        mock.scenario("gemini", scenario, count).await;
        let execution = run(&limiter, &adapter, &request).await;
        assert_eq!(status(&execution, None), AiStatus::Success, "{scenario}");
        assert_eq!(execution.attempts, attempts, "{scenario}");
        assert!(
            limiter.clock().now() >= Duration::from_secs(waited),
            "{scenario}: {:?}",
            limiter.clock().now()
        );
        mock.scenario("gemini", "ok", 0).await;
    }
    let limiter = gemini_limiter();
    mock.scenario("gemini", "context-length", 1).await;
    let execution = run(&limiter, &adapter, &request).await;
    assert_eq!(execution.attempts, 1);
    let error = execution.result.unwrap_err();
    assert_eq!(error.http_status, Some(400));
    assert_eq!(error.error_code.as_deref(), Some("INVALID_ARGUMENT"));
}

// spec: AI-020
// spec: AI-007
// Aufgebrauchtes Prepay-Guthaben (402) ist endgültig: keine Wiederholung, kein weiterer Request; ein ungültiger
// Schlüssel (400 mit `API_KEY_INVALID`) ist eine Kontoablehnung wie 401.
#[tokio::test]
async fn depleted_credits_and_invalid_key_stop_the_account() {
    let mock = Mock::start().await;
    let request = text_request(gemini_model(), "x");
    let limiter = gemini_limiter();
    let adapter = adapter(&mock);
    mock.scenario("gemini", "402-prepay", 5).await;
    for _ in 0..2 {
        let execution = run(&limiter, &adapter, &request).await;
        assert_eq!(status(&execution, None), AiStatus::QuotaExceeded);
    }
    assert_eq!(mock.requests_to(GENERATE).len(), 1);
    assert_eq!(adapter.quota().stop().unwrap().http_status, 402);
    assert!(adapter.rejection().is_none());

    for (scenario, code) in [("key-invalid", 400), ("401", 401)] {
        adapter.quota().reset();
        mock.scenario("gemini", scenario, 1).await;
        assert!(adapter.send(&request, None).await.is_err());
        let rejection = adapter.rejection().expect(scenario);
        assert_eq!(rejection.http_status, code);
    }
    // 403 kann je Modell verschieden ausfallen und sperrt nicht (AI-020, K4-54).
    adapter.quota().reset();
    let server = HeaderServer::start(vec![Canned {
        status: 403,
        headers: Vec::new(),
        body: json!({"error": {"code": 403, "message": "no", "status": "PERMISSION_DENIED"}})
            .to_string(),
    }])
    .await;
    let other = GeminiAdapter::new(
        reqwest::Client::new(),
        GeminiConfig::new(ApiKey::new(GEMINI_KEY)).with_base_url(server.base_url()),
    );
    assert!(other.send(&request, None).await.is_err());
    assert!(other.rejection().is_none() && !other.quota().is_tripped());
}

/// Server, der den empfangenen Schlüssel in jedem Feld der Antwort spiegelt.
async fn echo_server(status: Arc<Mutex<u16>>) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = vec![0u8; 65_536];
            let mut len = 0;
            while !buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf[len..]).await {
                    Ok(n) if n > 0 => len += n,
                    _ => break,
                }
            }
            let head = String::from_utf8_lossy(&buf[..len]).to_string();
            let key = head
                .lines()
                .find_map(|l| l.strip_prefix("x-goog-api-key: "))
                .unwrap_or("fehlt")
                .to_string();
            let code = *status.lock().unwrap();
            let body = if code == 200 {
                json!({
                    "responseId": key,
                    "promptFeedback": {"blockReason": format!("R {key}")},
                    "models": [
                        {"name": format!("models/x-{key}"), "supportedGenerationMethods": ["generateContent"]},
                        {"name": "models/clean", "displayName": format!("N {key}"),
                         "supportedGenerationMethods": ["generateContent"]}
                    ]
                })
            } else {
                json!({"error": {"code": code, "message": format!("bad {key}"), "status": key,
                                 "details": [{"reason": format!("r-{key}")}]}})
            }
            .to_string();
            let reply = format!(
                "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    base
}

// spec: AI-009
// spec: AI-007
// Spiegelt der Anbieter den Schlüssel, steht er in keinem Fehler, keiner Antwort, keinem Sperrgrund und keiner
// Modellliste.
#[tokio::test]
async fn an_echoed_key_never_leaves_the_adapter() {
    let code = Arc::new(Mutex::new(401));
    let base = echo_server(code.clone()).await;
    let adapter = GeminiAdapter::new(
        reqwest::Client::new(),
        GeminiConfig::new(ApiKey::new(GEMINI_KEY)).with_base_url(base),
    );
    let request = text_request(gemini_model(), "x");
    let mut seen = String::new();
    for status in [400, 401, 402, 403, 429, 500, 200] {
        *code.lock().unwrap() = status;
        adapter.quota().reset();
        seen.push_str(&format!("{:?}", adapter.send(&request, None).await));
        adapter.quota().reset();
        seen.push_str(&format!("{:?}", adapter.list_models().await));
        seen.push_str(&format!("{:?} {adapter:?}", adapter.rejection()));
    }
    assert!(seen.contains("bad ") && seen.contains("clean"));
    assert!(!seen.contains(GEMINI_KEY), "{seen}");
    assert!(!seen.contains(&GEMINI_KEY[GEMINI_KEY.len() - 12..]));
}

// spec: AI-007
// GIF und andere Formate außerhalb der Liste des Anbieters gehen nicht hinaus: eigene Fehlerart, kein Versuch zählt für
// Wiederholung oder Schutzschalter, auch wenn daneben ein zulässiges Bild steht.
#[tokio::test]
async fn unsupported_image_formats_are_refused_before_sending() {
    let mock = Mock::start().await;
    let adapter = adapter(&mock);
    let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1];
    let mut request = text_request(gemini_model(), "x");
    request.input.push(image_input(&png).unwrap());
    request.input.push(image_input(b"GIF89a....").unwrap());
    let execution = run(&gemini_limiter(), &adapter, &request).await;
    assert_eq!(execution.attempts, 1);
    let error = execution.result.unwrap_err();
    assert_eq!(
        error.error,
        ProviderError::UnsupportedImageFormat {
            media_type: "image/gif".into()
        }
    );
    assert_eq!(error.status, AiStatus::SkippedUnsupportedFormat);
    assert!(mock.requests_to(GENERATE).is_empty());
}

// spec: INTEG-005
// Nachtrag 22.12.2026: `RetryInfo.retryDelay` im Fehlerkörper gilt wie `Retry-After`; stehen beide da, gilt die längere
// Wartezeit; ein nicht lesbarer Wert zählt als fehlend (Backoff 1 s).
#[tokio::test]
async fn retry_delay_in_the_error_body_counts_like_retry_after() {
    for (delay, header, expected_ms) in [
        ("12.5s", None, 12_500),
        ("12.5s", Some("20"), 20_000),
        ("12.5s", Some("3"), 12_500),
        ("bald", None, 1_000),
        ("-4s", None, 1_000),
    ] {
        let server = HeaderServer::start(vec![
            Canned {
                status: 429,
                headers: header
                    .iter()
                    .map(|h: &&str| ("retry-after".to_string(), h.to_string()))
                    .collect(),
                body: json!({"error": {"code": 429, "message": "quota", "status": "RESOURCE_EXHAUSTED",
                    "details": [{"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": delay}]}})
                .to_string(),
            },
            Canned {
                status: 200,
                headers: Vec::new(),
                body: json!({"candidates": [{"finishReason": "STOP", "content": {"parts": [{"text": "ok"}]}}]})
                    .to_string(),
            },
        ])
        .await;
        let adapter = GeminiAdapter::new(
            reqwest::Client::new(),
            GeminiConfig::new(ApiKey::new(GEMINI_KEY)).with_base_url(server.base_url()),
        );
        let limiter = gemini_limiter();
        let execution = run(&limiter, &adapter, &text_request(gemini_model(), "x")).await;
        assert!(execution.result.is_ok(), "{delay} {header:?}");
        assert_eq!(execution.attempts, 2);
        let waited = execution.attempt_starts[1] - execution.attempt_starts[0];
        assert_eq!(
            waited,
            Duration::from_millis(expected_ms),
            "{delay} {header:?}"
        );
    }
}
