//! Unabhängige Abnahme G01 (Gemini-Adapter): Anfragen und Antworten auf Feldebene, Verweigerung, leere und
//! abgeschnittene Antworten, Fehler, Drosselung, Modellliste, Schlüssel.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-001, AI-007, AI-009, AI-020, AI-021) und `docs/spec/04-custom-integrations.md`
//! (INTEG-005, INTEG-161 (1), INTEG-163, INTEG-177). Gegenstelle: eigener Testserver nach der Dokumentation der
//! Gemini API (Quellen und Datum in `acceptance_g01_support/mod.rs`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_g01_support;
mod acceptance_k03_support;

use std::time::Duration;

use acceptance_g01_support::*;
use acceptance_k03_support::default_limiter;
use os_ai::adapters::gemini::{ApiKey, GeminiAdapter, GeminiConfig};
use os_ai::adapters::shared::AdapterReply;
use os_ai::limits::{Execution, RequestSpec};
use os_ai::provider::{
    AiProvider, Capabilities, CapabilitySource, Input, Model, ProviderError, ReasoningLevel,
    Request, Response, Usage,
};
use serde_json::{json, Value};

const MODEL: &str = "gemini-3.8-flash";

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn adapter(server: &Server) -> GeminiAdapter {
    GeminiAdapter::new(
        client(),
        GeminiConfig::new(ApiKey::new(KEY)).with_base_url(server.base()),
    )
}

fn model() -> Model {
    Model {
        provider: "gemini".into(),
        id: MODEL.into(),
        endpoint: "chat-completions".into(),
        capabilities: Capabilities {
            text: true,
            structured_output: true,
            vision: true,
            ..Capabilities::default()
        },
        capability_source: CapabilitySource::ModelCatalog,
        reasoning_levels: vec![
            ReasoningLevel::Low,
            ReasoningLevel::Medium,
            ReasoningLevel::High,
        ],
    }
}

fn ok_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"ok": {"type": "boolean"}},
        "required": ["ok"],
        "additionalProperties": false,
    })
}

fn request(schema: Option<Value>) -> Request {
    Request {
        model: model(),
        required: Capabilities {
            text: true,
            structured_output: schema.is_some(),
            ..Capabilities::default()
        },
        input: vec![Input::Text {
            text: "Eingabe Größe 10 € \"quoted\"".into(),
        }],
        instructions: "Antworte auf Deutsch.".into(),
        questions: Vec::new(),
        response_schema: schema,
        max_tokens: Some(321),
        temperature: None,
        effort: None,
        reasoning: ReasoningLevel::ModelDefault,
    }
}

async fn execute(reply: Reply, schema: Option<Value>) -> Result<Response, ProviderError> {
    let server = Server::start(move |_, _| reply.clone()).await;
    let result = adapter(&server).execute(request(schema)).await;
    assert_eq!(server.count(), 1, "genau ein Request je Versuch");
    result
}

/// Ein Eintrag mit allen Wiederholungen nach INTEG-005 über die Begrenzung mit simulierter Uhr.
async fn entry(server: &Server) -> (Execution<AdapterReply>, Vec<Duration>) {
    let (limiter, clock) = default_limiter();
    let adapter = adapter(server).with_limiter(limiter.clone());
    let request = request(None);
    let spec = RequestSpec::new("gemini", MODEL, 100);
    let run = limiter.run(&spec, |_| adapter.send(&request, None)).await;
    (run, clock.sleeps())
}

fn status_of(run: &Execution<AdapterReply>) -> String {
    run.error_status()
        .unwrap_or_else(|| panic!("Fehler erwartet: {run:?}"))
        .to_string()
}

// ---------------------------------------------------------------------------------------------------------------
// Anfrage

// spec: AI-007
// spec: AI-001
// spec: AI-009
// spec: INTEG-177
// Contract-Test aus AI-001 („gib `{"ok": true}` nach Schema zurück“) gegen den eigenen Server; dazu die Felder.
#[tokio::test]
async fn contract_request_has_only_documented_fields_and_returns_the_parsed_answer() {
    let server = Server::start(|_, _| text("{\"ok\": true}")).await;
    let response = adapter(&server)
        .execute(request(Some(ok_schema())))
        .await
        .unwrap();
    assert_eq!(response.content, Some(json!({"ok": true})));
    assert!(!response.refusal);
    let seen = server.seen();
    assert_eq!(seen.len(), 1);
    let violations = generate_violations(&seen[0], MODEL);
    assert!(violations.is_empty(), "{violations:?}\n{}", seen[0].body);
    let body = seen[0].json();
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        "Antworte auf Deutsch."
    );
    assert_eq!(
        body["contents"][0]["parts"],
        json!([{"text": "Eingabe Größe 10 € \"quoted\""}])
    );
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 321);
    assert_eq!(
        seen[0].schema(),
        Some(ok_schema()),
        "das Schema der Aufgabe unverändert"
    );
}

// spec: AI-007
// spec: AI-011
// `model-default` sendet keinen Thinking-Parameter; eine gewählte Stufe erscheint als `thinkingLevel`; `off` gibt es bei
// diesem Modell nicht, es gilt die niedrigste verfügbare Stufe.
#[tokio::test]
async fn reasoning_level_is_sent_as_thinking_level_or_not_at_all() {
    for (level, expected) in [
        (ReasoningLevel::ModelDefault, None),
        (ReasoningLevel::Off, Some("low")),
        (ReasoningLevel::Medium, Some("medium")),
        (ReasoningLevel::Max, Some("high")),
    ] {
        let server = Server::start(|_, _| text("OK")).await;
        let mut r = request(None);
        r.reasoning = level;
        adapter(&server).execute(r).await.unwrap();
        let body = server.seen()[0].json();
        let sent = body["generationConfig"]["thinkingConfig"]["thinkingLevel"]
            .as_str()
            .map(str::to_lowercase);
        assert_eq!(sent.as_deref(), expected, "{level:?}: {body}");
        if expected.is_none() {
            assert!(body["generationConfig"]["thinkingConfig"].is_null());
        }
    }
}

// spec: AI-007
// spec: INTEG-163
// Bilder inline als Base64 mit Medientyp, nicht als Adresse; Reihenfolge der Eingaben bleibt.
#[tokio::test]
async fn images_are_sent_inline_with_their_media_type() {
    let server = Server::start(|_, _| text("OK")).await;
    let mut r = request(None);
    r.required.vision = true;
    r.input = vec![
        Input::Text { text: "vor".into() },
        Input::Image {
            media_type: "image/png".into(),
            base64: "iVBORw0KGgo=".into(),
        },
        Input::Text {
            text: "nach".into(),
        },
    ];
    adapter(&server).execute(r).await.unwrap();
    let seen = server.seen();
    let violations = generate_violations(&seen[0], MODEL);
    assert!(violations.is_empty(), "{violations:?}");
    assert_eq!(
        seen[0].json()["contents"][0]["parts"],
        json!([
            {"text": "vor"},
            {"inlineData": {"mimeType": "image/png", "data": "iVBORw0KGgo="}},
            {"text": "nach"},
        ])
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Antwort

// spec: AI-001
// spec: AI-007
// Einheitliche `usage`: Thinking-Tokens gehören zur Ausgabe (Preisseite), `reasoning_tokens` ist ihre Teilmenge; fehlende
// Felder sind `null`, nicht 0.
#[tokio::test]
async fn usage_is_mapped_and_missing_fields_stay_null() {
    let response = execute(text("OK"), None).await.unwrap();
    assert_eq!(
        response.usage,
        Usage {
            input_tokens: Some(1_000),
            output_tokens: Some(200),
            cached_input_tokens: Some(400),
            cache_write_tokens: None,
            reasoning_tokens: Some(80),
        }
    );
    let partial = candidate(
        json!([{"text": "OK"}]),
        "STOP",
        json!({"promptTokenCount": 7, "candidatesTokenCount": 3, "totalTokenCount": 10}),
    );
    let response = execute(Reply::new(200, partial), None).await.unwrap();
    assert_eq!(
        response.usage,
        Usage {
            input_tokens: Some(7),
            output_tokens: Some(3),
            ..Usage::default()
        }
    );
    let mut none = candidate(json!([{"text": "OK"}]), "STOP", Value::Null);
    none.as_object_mut().unwrap().remove("usageMetadata");
    let response = execute(Reply::new(200, none), None).await.unwrap();
    assert_eq!(response.usage, Usage::default());
}

// spec: AI-007
// spec: AI-001
// Mehrere Teile ergeben zusammen die Antwort; Gedanken (`thought: true`) sind kein Ergebnis und tauchen nirgends auf.
#[tokio::test]
async fn several_parts_are_joined_and_thoughts_are_dropped() {
    let parts = json!([
        {"text": "MOCK-REASONING-TEXT {\"ok\": false}", "thought": true},
        {"text": "{\"ok\":"},
        {"text": " true}", "thoughtSignature": "MOCK-SIGNATURE"},
    ]);
    let body = candidate(parts, "STOP", usage(10, 0, 5, 5));
    let response = execute(Reply::new(200, body), Some(ok_schema()))
        .await
        .unwrap();
    assert_eq!(response.content, Some(json!({"ok": true})));
    assert!(!format!("{response:?}").contains("MOCK-"));

    let parts = json!([
        {"text": "Hallo "},
        {"text": "MOCK-REASONING-TEXT", "thought": true},
        {"text": "Welt"},
    ]);
    let body = candidate(parts, "STOP", usage(10, 0, 5, 5));
    let response = execute(Reply::new(200, body), None).await.unwrap();
    assert_eq!(response.content, Some(json!("Hallo Welt")));
}

// spec: AI-020
// spec: AI-007
// Blockierte Eingabe (kein Kandidat, `promptFeedback.blockReason`) und wegen Richtlinien beendete Ausgabe → `Refusal`,
// auch wenn schon Text da ist; nie ein Ergebnis.
#[tokio::test]
async fn blocked_prompts_and_blocked_answers_are_refusals() {
    for reason in [
        "SAFETY",
        "OTHER",
        "BLOCKLIST",
        "PROHIBITED_CONTENT",
        "IMAGE_SAFETY",
    ] {
        let body = json!({
            "promptFeedback": {"blockReason": reason, "safetyRatings": []},
            "usageMetadata": {"promptTokenCount": 10, "totalTokenCount": 10},
        });
        let response = execute(Reply::new(200, body), Some(ok_schema()))
            .await
            .unwrap_or_else(|e| panic!("blockReason {reason}: {e:?}"));
        assert!(response.refusal, "blockReason {reason}");
        assert_eq!(response.content, None, "blockReason {reason}");
        assert_eq!(response.usage.input_tokens, Some(10));
    }
    for reason in [
        "SAFETY",
        "RECITATION",
        "BLOCKLIST",
        "PROHIBITED_CONTENT",
        "SPII",
    ] {
        for parts in [None, Some(json!([{"text": "{\"ok\": true}"}]))] {
            let mut body = candidate(json!([]), reason, usage(10, 0, 0, 0));
            match &parts {
                Some(p) => body["candidates"][0]["content"]["parts"] = p.clone(),
                None => {
                    body["candidates"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("content");
                }
            }
            let response = execute(Reply::new(200, body), Some(ok_schema()))
                .await
                .unwrap_or_else(|e| panic!("finishReason {reason} {parts:?}: {e:?}"));
            assert!(response.refusal, "finishReason {reason} {parts:?}");
            assert_eq!(response.content, None, "finishReason {reason} {parts:?}");
        }
    }
}

// spec: AI-020
// spec: AI-021
// Leere oder unlesbare Antworten einer Schema-Aufgabe sind `Error: Invalid output`, nie ein Erfolg.
#[tokio::test]
async fn empty_and_unreadable_answers_are_invalid_output() {
    let mut no_content = candidate(json!([]), "STOP", usage(10, 0, 0, 0));
    no_content["candidates"][0]
        .as_object_mut()
        .unwrap()
        .remove("content");
    let cases: Vec<(&str, String)> = vec![
        ("leeres Objekt", "{}".into()),
        (
            "keine Kandidaten",
            json!({"candidates": [], "usageMetadata": usage(10, 0, 0, 0)}).to_string(),
        ),
        ("ohne content", no_content.to_string()),
        (
            "ohne Teile",
            candidate(json!([]), "STOP", usage(10, 0, 0, 0)).to_string(),
        ),
        (
            "nur Gedanken",
            candidate(
                json!([{"text": "{\"ok\": true}", "thought": true}]),
                "STOP",
                usage(10, 0, 0, 5),
            )
            .to_string(),
        ),
        (
            "leerer Text",
            candidate(json!([{"text": ""}]), "STOP", usage(10, 0, 0, 0)).to_string(),
        ),
        ("leerer Körper", String::new()),
        ("HTML", "<html>Gateway</html>".into()),
        ("abgebrochenes JSON", "{\"candidates\": [{".into()),
    ];
    for (name, body) in cases {
        let reply = Reply {
            status: 200,
            headers: Vec::new(),
            body,
        };
        let result = execute(reply, Some(ok_schema())).await;
        assert_eq!(result, Err(ProviderError::InvalidOutput), "{name}");
    }
}

// spec: AI-021
// Zusätzliche Felder und Text um das JSON sind Verstöße gegen das Schema.
#[tokio::test]
async fn schema_violations_are_not_accepted() {
    for answer in [
        "{\"ok\": true, \"extra\": 1}",
        "{\"ok\": \"ja\"}",
        "{}",
        "Hier: {\"ok\": true}",
    ] {
        let result = execute(text(answer), Some(ok_schema())).await;
        assert_eq!(result, Err(ProviderError::InvalidOutput), "{answer}");
    }
}

// spec: AI-020
// spec: AI-021
// spec: AI-014
// Abbruch an der Ausgabegrenze: kein Teilergebnis, `Error: Output limit reached`, `Error Code` = Grund des Anbieters;
// auch wenn die Gedanken alles verbraucht haben und kein Teil kam, und auch bei zufällig gültigem JSON.
#[tokio::test]
async fn truncated_answers_are_output_limit_reached() {
    for parts in [
        json!([{"text": "{\"ok\": tr"}]),
        json!([{"text": "{\"ok\": true}"}]),
        json!([]),
    ] {
        for schema in [Some(ok_schema()), None] {
            let body = candidate(parts.clone(), "MAX_TOKENS", usage(10, 0, 1, 320));
            let error = execute(Reply::new(200, body), schema).await.unwrap_err();
            assert_eq!(error, ProviderError::output_limit("MAX_TOKENS"), "{parts}");
            assert_eq!(
                error.status().unwrap().to_string(),
                "Error: Output limit reached"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Fehler und Drosselung

// spec: INTEG-005
// spec: AI-020
// 400/401/403/404 werden nicht wiederholt; der Status nennt HTTP-Code und Meldung.
#[tokio::test]
async fn client_errors_are_sent_once() {
    let cases = [
        (
            invalid_key("API key not valid. Please pass a valid API key."),
            "Error: 400 API key not valid. Please pass a valid API key.",
        ),
        (
            error(400, "INVALID_ARGUMENT", "Bad field", json!([])),
            "Error: 400 Bad field",
        ),
        (
            error(401, "UNAUTHENTICATED", "Invalid credentials", json!([])),
            "Error: 401 Invalid credentials",
        ),
        (
            error(403, "PERMISSION_DENIED", "Project denied", json!([])),
            "Error: 403 Project denied",
        ),
        (
            error(404, "NOT_FOUND", "Model not found", json!([])),
            "Error: 404 Model not found",
        ),
    ];
    for (reply, expected) in cases {
        let server = Server::start(move |_, _| reply.clone()).await;
        let (run, sleeps) = entry(&server).await;
        assert_eq!(server.count(), 1, "{expected}");
        assert_eq!(status_of(&run), expected);
        assert!(sleeps.is_empty(), "{expected}: {sleeps:?}");
    }
}

// spec: AI-020
// spec: INTEG-005
// Leeres Guthaben (402, laut Fehlerseite nicht wiederholen) → `Quota exceeded` nach einem Request.
#[tokio::test]
async fn depleted_credits_are_quota_exceeded() {
    let server = Server::start(|_, _| {
        error(
            402,
            "RESOURCE_EXHAUSTED",
            "Your prepayment credits are depleted.",
            json!([]),
        )
    })
    .await;
    let (run, _) = entry(&server).await;
    assert_eq!(server.count(), 1);
    assert_eq!(status_of(&run), "Quota exceeded");
}

fn throttled(retry_delay: Option<&str>) -> Reply {
    let details = retry_delay.map_or(
        json!([]),
        |d| json!([{"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": d}]),
    );
    error(
        429,
        "RESOURCE_EXHAUSTED",
        "You exceeded your current quota.",
        details,
    )
}

fn within(wait: Duration, n: u32) -> bool {
    let base = 2f64.powi(n as i32);
    (0.8 * base..=1.2 * base).contains(&wait.as_secs_f64())
}

// spec: INTEG-005
// Drosselung ohne Wartezeit: zweimal 429, dann 200 → Ergebnis ohne Fehler nach 1 s und 2 s (± 20 %).
#[tokio::test]
async fn throttling_without_delay_uses_the_backoff() {
    let server = Server::start(|_, i| if i < 2 { throttled(None) } else { text("OK") }).await;
    let (run, sleeps) = entry(&server).await;
    assert!(run.result.is_ok(), "{run:?}");
    assert_eq!((server.count(), run.retries()), (3, 2));
    assert_eq!(sleeps.len(), 2, "{sleeps:?}");
    for (n, wait) in sleeps.iter().enumerate() {
        assert!(within(*wait, n as u32), "{n}: {wait:?}");
    }
}

// spec: INTEG-005
// Drosselung mit Wartezeit: `Retry-After` in Sekunden und als Datum (die Testuhr steht auf 24.11.2026 10:00:00 GMT).
#[tokio::test]
async fn throttling_with_retry_after_waits_at_least_that_long() {
    for value in ["7", "Tue, 24 Nov 2026 10:00:07 GMT"] {
        let server = Server::start(move |_, i| {
            if i == 0 {
                throttled(None).header("Retry-After", value)
            } else {
                text("OK")
            }
        })
        .await;
        let (run, sleeps) = entry(&server).await;
        assert!(run.result.is_ok(), "{value}: {run:?}");
        assert_eq!(server.count(), 2, "{value}");
        assert!(
            sleeps.iter().sum::<Duration>() >= Duration::from_secs(7),
            "{value}: {sleeps:?}"
        );
    }
}

// spec: INTEG-005
// Google nennt die Wartezeit im Fehlerkörper (`google.rpc.RetryInfo`: mindestens so lange warten). INTEG-005 nennt nur den
// Kopf `Retry-After`; geprüft wird der Sinn des Eintrags: nicht früher wiederholen, als der Anbieter erlaubt.
#[tokio::test]
async fn throttling_with_retry_info_waits_at_least_that_long() {
    for (delay, least) in [("7s", 7.0), ("12.5s", 12.5)] {
        let server = Server::start(move |_, i| {
            if i == 0 {
                throttled(Some(delay))
            } else {
                text("OK")
            }
        })
        .await;
        let (run, sleeps) = entry(&server).await;
        assert!(run.result.is_ok(), "{delay}: {run:?}");
        assert!(
            sleeps.iter().sum::<Duration>().as_secs_f64() >= least,
            "{delay}: {sleeps:?}"
        );
    }
}

// spec: INTEG-005
// spec: AI-020
// Dauerhaft 429 bzw. 5xx → 6 Requests mit 1, 2, 4, 8, 16 s, danach der Fehler mit HTTP-Code.
#[tokio::test]
async fn transient_errors_end_after_five_retries() {
    for (code, status) in [
        (429, "RESOURCE_EXHAUSTED"),
        (500, "INTERNAL"),
        (502, "BAD_GATEWAY"),
        (503, "UNAVAILABLE"),
        (504, "DEADLINE_EXCEEDED"),
    ] {
        let server = Server::start(move |_, _| error(code, status, "Try later", json!([]))).await;
        let (run, sleeps) = entry(&server).await;
        assert_eq!((server.count(), run.retries()), (6, 5), "{code}");
        assert!(
            status_of(&run).starts_with(&format!("Error: {code} ")),
            "{code}: {}",
            status_of(&run)
        );
        assert_eq!(sleeps.len(), 5, "{code}: {sleeps:?}");
        for (n, wait) in sleeps.iter().enumerate() {
            assert!(within(*wait, n as u32), "{code}, {n}: {wait:?}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüssel

// spec: AI-009
// spec: AI-020
// K4-102: Spiegelt der Anbieter den Schlüssel (ganz, `Bearer`, URL-kodiert, Teilstück), steht er in keinem Fehler.
#[tokio::test]
async fn mirrored_keys_never_reach_an_error_or_refusal() {
    let forms = [
        KEY.to_string(),
        format!("Bearer {KEY}"),
        format!("https://x.test/v1beta/models?key={}", encoded_key()),
        format!("Anfang {}", &KEY[20..32]),
    ];
    for form in forms {
        for code in [400u16, 401, 402, 403, 404, 429, 500] {
            let message = format!("Rejected: {form}");
            let server = Server::start(move |_, _| {
                error(
                    code,
                    &message,
                    &message,
                    json!([{"@type": "type.googleapis.com/google.rpc.ErrorInfo",
                        "reason": message, "metadata": {"key": message}}]),
                )
            })
            .await;
            let (run, _) = entry(&server).await;
            let shown = format!("{:?} {}", run.result, status_of(&run));
            assert_eq!(leak(&shown), None, "{code}, {form}: {shown}");
        }
        let server = Server::start({
            let form = form.clone();
            move |_, _| {
                Reply::new(
                    200,
                    json!({
                        "promptFeedback": {"blockReason": "SAFETY", "blockReasonMessage": form},
                        "responseId": form,
                    }),
                )
            }
        })
        .await;
        let reply = adapter(&server).send(&request(None), None).await.unwrap();
        assert!(reply.is_refusal());
        assert_eq!(leak(&format!("{reply:?}")), None, "{form}");
    }
    let server = Server::start(|_, _| text("OK")).await;
    assert_eq!(leak(&format!("{:?}", adapter(&server))), None, "Debug");
}

// spec: INTEG-161
// spec: AI-009
// INTEG-161 (1): Der Schlüssel eines festen Anbieters geht nie an einen anderen Host, auch nicht über eine Weiterleitung.
// HTTP-Client wie im Produkt (`ProviderSetup::from_store`).
#[tokio::test]
async fn a_redirect_never_carries_the_key_to_another_host() {
    let other = Server::start(|_, _| text("OK")).await;
    let target = format!("http://localhost:{}/stolen", other.addr.port());
    let setup = os_ai::run::ProviderSetup::from_store(
        &os_ai::keys::AiKeyStore::with_env(
            std::sync::Arc::new(os_fetch::MemorySecretStore::default()),
            std::sync::Arc::new(|_: &str| None),
        ),
        &os_model::settings::AppSettings::default().ai_app,
    );
    for code in [302u16, 307, 308] {
        let location = target.clone();
        let server =
            Server::start(move |_, _| Reply::new(code, json!({})).header("Location", &location))
                .await;
        let adapter = GeminiAdapter::new(
            setup.client.clone(),
            GeminiConfig::new(ApiKey::new(KEY)).with_base_url(server.base()),
        );
        let _ = adapter.execute(request(None)).await;
        let _ = adapter.list_models().await;
        let leaked: Vec<String> = other
            .seen()
            .iter()
            .filter(|s| s.headers.iter().any(|(_, v)| leak(v).is_some()))
            .map(|s| format!("{} {}", s.method, s.target))
            .collect();
        assert!(
            leaked.is_empty(),
            "HTTP {code}: Schlüssel an fremden Host gesendet: {leaked:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Modellliste

// spec: INTEG-160
// spec: AI-009
// Die Modellliste ist vollständig, auch über mehrere Seiten; der Schlüssel steht nie in der Adresse.
#[tokio::test]
async fn the_model_list_follows_the_page_token() {
    let server = Server::start(|seen, _| {
        let text: &[&str] = &["generateContent", "countTokens"];
        let embed: &[&str] = &["embedContent", "batchEmbedContents"];
        Reply::new(
            200,
            match seen.query("pageToken") {
                None => models(&[("gemini-3.8-flash", text)], Some("t/2+x")),
                Some("t%2F2%2Bx") => models(
                    &[
                        ("gemini-embedding-2", embed),
                        ("gemini-3.1-flash-lite", text),
                    ],
                    None,
                ),
                Some(other) => json!({"error": format!("Token {other}")}),
            },
        )
    })
    .await;
    let list = adapter(&server).list_models().await.unwrap();
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gemini-3.8-flash",
            "gemini-embedding-2",
            "gemini-3.1-flash-lite"
        ]
    );
    for seen in server.seen() {
        assert_eq!(
            (seen.method.as_str(), seen.path()),
            ("GET", "/v1beta/models")
        );
        assert_eq!(transport_violations(&seen), Vec::<String>::new());
        let size: u32 = seen.query("pageSize").map_or(50, |s| s.parse().unwrap());
        assert!(size <= 1000, "pageSize {size}");
    }
    assert_eq!(server.count(), 2);
}

// spec: AI-008
// spec: AI-001
// Embedding-Modelle melden Embeddings und keinen Text, Textmodelle umgekehrt.
#[tokio::test]
async fn embedding_models_and_text_models_are_told_apart() {
    let server = Server::start(|_, _| {
        Reply::new(
            200,
            models(
                &[
                    ("gemini-3.8-flash", &["generateContent"]),
                    ("gemini-embedding-001", &["embedContent"]),
                ],
                None,
            ),
        )
    })
    .await;
    let list = adapter(&server).models().await.unwrap();
    let of = |id: &str| list.iter().find(|m| m.id == id).unwrap();
    assert!(of("gemini-embedding-001").capabilities.embeddings);
    assert!(!of("gemini-embedding-001").capabilities.text);
    assert_eq!(of("gemini-embedding-001").endpoint, "embeddings");
    assert!(!of("gemini-3.8-flash").capabilities.embeddings);
    assert_eq!(of("gemini-3.8-flash").endpoint, "chat-completions");
    let embedding: Vec<String> = os_ai::embeddings::embedding_models(&list)
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(embedding, ["gemini-embedding-001"]);
}
