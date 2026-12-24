//! Antworten eigener Endpunkte und fester Anbieter (04 INTEG-161 (16)): Zuordnung der Embeddings nach `index`, Zählung an
//! der Obergrenze und kein Schlüssel in Text aus einer Antwort.
#[path = "acceptance_p01_support/mod.rs"]
mod support;

use os_ai::adapters::openai_responses::{
    ApiKey, OpenAiAccount, OpenAiConfig, OpenAiHttp, OpenAiResponses, RESPONSES_CAPABILITIES,
};
use os_ai::custom::CustomSetup;
use os_ai::embeddings::{embed_texts, EmbeddingRun, EmbeddingSettings, MemoryEmbeddingCache};
use os_ai::keys::AiKeyStore;
use os_ai::limits::{Limiter, TokioClock};
use os_ai::provider::{CapabilitySource, Input, Model, Request};
use os_ai::schema::{RepairAttempts, ResponseSchema, StructuredOutcome};
use os_fetch::secrets::MemorySecretStore;
use serde_json::{json, Value};
use std::sync::Arc;
use support::*;

async fn embed(server: &Server, cache: &MemoryEmbeddingCache) -> EmbeddingRun {
    let e = endpoint("gw", &server.base());
    let keys = AiKeyStore::with_env(Arc::new(MemorySecretStore::new()), Arc::new(|_: &str| None));
    let adapter = CustomSetup {
        endpoints: vec![(e.clone(), keys.resolve_custom(&e))],
        resolver: TestResolver::new(&[]),
        local_only: false,
    }
    .adapters()
    .pop()
    .unwrap();
    let texts: Vec<String> = (0..3).map(|i| format!("Text {i}")).collect();
    embed_texts(
        &adapter.embeddings("m"),
        &Limiter::new(Default::default(), Arc::new(TokioClock::new())),
        cache,
        &EmbeddingSettings::new("m"),
        &texts,
    )
    .await
    .unwrap()
}

// spec: INTEG-161
#[tokio::test]
async fn a_missing_double_or_foreign_index_rejects_the_whole_answer() {
    type Change = fn(&mut Vec<Value>);
    let cases: [(&str, Change); 4] = [
        ("fehlt", |d| {
            d[1].as_object_mut().unwrap().remove("index");
        }),
        ("doppelt", |d| d[1]["index"] = json!(0)),
        ("außerhalb", |d| d[2]["index"] = json!(3)),
        ("negativ", |d| d[0]["index"] = json!(-1)),
    ];
    for (what, change) in cases {
        let server = Server::start(move |seen, _| {
            let mut body = vectors(&embed_inputs(seen), 4);
            change(body["data"].as_array_mut().unwrap());
            Reply::json(200, body)
        })
        .await;
        let cache = MemoryEmbeddingCache::default();
        let run = embed(&server, &cache).await;
        let run = format!("{run:?}");
        assert!(
            run.contains("Invalid output") || run.contains("InvalidOutput"),
            "{what}: {run}"
        );
        assert_eq!(server.count(), 1, "{what}");
        assert!(cache.is_empty(), "{what}");
    }
}

// spec: INTEG-161
// spec: AI-009
// Auch ein fester Anbieter: Die Meldung der Schemaprüfung zitiert die Antwort, der Schlüssel darin ist geschwärzt; auch
// im Reparaturversuch.
#[tokio::test]
async fn a_fixed_provider_does_not_leak_an_echoed_key_through_the_validator() {
    for body in [json!({"ok": KEY}), json!({ KEY: 1 })] {
        let text = body.to_string();
        let server = Server::start(move |_, _| {
            Reply::json(
                200,
                json!({"id": "r", "status": "completed", "output": [
                    {"type": "message", "content": [{"type": "output_text", "text": text}]}]}),
            )
        })
        .await;
        let adapter = OpenAiResponses::new(OpenAiHttp::new(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            OpenAiConfig::new(ApiKey::new(KEY)).with_base_url(server.base()),
            OpenAiAccount::new(),
        ));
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
            required: Default::default(),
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
        let run = adapter
            .run_structured(
                &Limiter::new(Default::default(), Arc::new(TokioClock::new())),
                &request,
                &schema,
                RepairAttempts::default(),
                10,
            )
            .await;
        assert!(
            matches!(run.outcome, StructuredOutcome::InvalidOutput { .. }),
            "ungültig"
        );
        assert_eq!(leak(&format!("{run:?}")), None);
        assert_eq!(server.count(), 2);
        for seen in server.seen() {
            assert_eq!(leak(&seen.json().to_string()), None, "Reparaturversuch");
        }
    }
}
