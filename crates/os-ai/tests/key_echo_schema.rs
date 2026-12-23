//! Schlüssel in einer Antwort, die das Schema verletzt (AI-009): Die Meldung der Prüfung zitiert die Antwort und steht im
//! Protokoll; der Schlüssel darin ist geschwärzt, auch im Reparaturversuch.
mod acceptance_k02_support;

use acceptance_k02_support::*;
use os_ai::adapters::openai_responses::{OpenAiResponses, RESPONSES_CAPABILITIES};
use os_ai::provider::{Capabilities, CapabilitySource, Input, Model, Request};
use os_ai::schema::{RepairAttempts, ResponseSchema, StructuredOutcome};
use serde_json::json;

// spec: AI-009
// spec: AI-021
#[tokio::test]
async fn openai_responses_does_not_leak_an_echoed_key_through_the_validator() {
    for body in [json!({"ok": TEST_KEY}), json!({ TEST_KEY: 1 })] {
        let text = body.to_string();
        let server = LocalServer::start(move |_| {
            Canned::json(
                200,
                json!({"id": "r", "status": "completed", "output": [
                    {"type": "message", "content": [{"type": "output_text", "text": text}]}]}),
            )
        })
        .await;
        let schema = ResponseSchema::new(json!({
            "type": "object", "properties": {"ok": {"type": "boolean"}},
            "required": ["ok"], "additionalProperties": false
        }))
        .unwrap();
        let request = Request {
            model: Model {
                provider: "openai".into(),
                id: "gpt-6-luna".into(),
                endpoint: "responses".into(),
                capabilities: RESPONSES_CAPABILITIES,
                capability_source: CapabilitySource::ModelCatalog,
                reasoning_levels: Vec::new(),
            },
            required: Capabilities::default(),
            input: vec![Input::Text {
                text: "Seite".into(),
            }],
            instructions: "Return JSON".into(),
            questions: Vec::new(),
            response_schema: None,
            max_tokens: None,
            temperature: None,
            effort: None,
            reasoning: Default::default(),
        };
        let run = OpenAiResponses::new(server.http())
            .run_structured(
                &fast_limiter(),
                &request,
                &schema,
                RepairAttempts::default(),
                10,
            )
            .await;
        assert!(matches!(
            run.outcome,
            StructuredOutcome::InvalidOutput { .. }
        ));
        assert!(format!("{run:?}").contains("••••••••"), "Meldung vorhanden");
        assert!(!format!("{run:?}").contains(TEST_KEY));
        assert_eq!(server.requests().len(), 2);
        for sent in server.requests() {
            assert!(!sent.json().to_string().contains(TEST_KEY));
        }
    }
}
