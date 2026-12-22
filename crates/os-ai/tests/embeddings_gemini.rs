//! Gemini als Embedding-Anbieter (AI-008, AI-007) gegen ai-mock: Bündelung, Normalisierung, Dimensionen, Cache und
//! Einzelversuch nach einem Bündelfehler.
#[path = "adapter_anthropic_support.rs"]
mod support;

use std::sync::Arc;

use os_ai::adapters::gemini::{GeminiAdapter, GeminiConfig};
use os_ai::adapters::shared::ApiKey;
use os_ai::embeddings::gemini::GeminiEmbeddings;
use os_ai::embeddings::{
    embed_texts, embedding_models, l2_norm, EmbeddingSettings, MemoryEmbeddingCache,
    NoEmbeddingCache, NORM_TOLERANCE,
};
use os_ai::limits::{Limiter, ProviderLimits};
use os_ai::provider::AiProvider;
use os_ai::AiStatus;
use support::*;

const MODEL: &str = "gemini-embedding-001";
const BATCH: &str = "/gemini/v1beta/models/gemini-embedding-001:batchEmbedContents";

fn config(mock: &Mock) -> GeminiConfig {
    GeminiConfig::new(ApiKey::new("TEST-AI-008-gemini"))
        .with_base_url(format!("{}/v1beta", mock.server.base_url("gemini")))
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

// spec: AI-008
// 130 Texte bei Bündelgröße 64 → 3 Requests (64, 64, 2); der Mock liefert Vektoren der Länge 2, gespeichert wird
// Länge 1; Reihenfolge und Tokens stimmen.
#[tokio::test]
async fn gemini_embeddings_are_bundled_and_normalized() {
    let mock = Mock::start().await;
    let provider = GeminiEmbeddings::new(reqwest::Client::new(), config(&mock));
    let texts: Vec<String> = (0..130).map(|i| format!("Text {i}")).collect();
    let settings = EmbeddingSettings::new(MODEL).with_dimensions(256);
    let limiter = gemini_limiter();
    let run = embed_texts(&provider, &limiter, &NoEmbeddingCache, &settings, &texts)
        .await
        .unwrap();
    assert_eq!(run.request_sizes(), vec![64, 64, 2]);
    let bodies = mock.bodies(BATCH);
    let sizes: Vec<_> = bodies
        .iter()
        .map(|b| b["requests"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, vec![64, 64, 2]);
    let first = &bodies[1]["requests"][0];
    assert_eq!(first["model"], "models/gemini-embedding-001");
    assert_eq!(first["content"]["parts"][0]["text"], texts[64]);
    assert_eq!(first["embedContentConfig"]["outputDimensionality"], 256);
    assert_eq!(first["embedContentConfig"]["autoTruncate"], false);
    for result in &run.results {
        assert_eq!(result.status, AiStatus::Success);
        let vector = result.vector.as_ref().unwrap();
        assert_eq!(vector.len(), 256);
        assert!((l2_norm(vector) - 1.0).abs() <= NORM_TOLERANCE);
    }
    let usage = &run.requests[0].result.as_ref().unwrap().usage;
    assert!(usage.input_tokens.unwrap() > 0);
    assert_eq!(usage.output_tokens, None);
}

// spec: AI-008
// Ein Text im Cache wird nicht erneut gesendet; ein Text über dem Kontextlimit scheitert allein.
#[tokio::test]
async fn cache_and_single_retry_work_for_gemini() {
    let mock = Mock::start().await;
    let provider = GeminiEmbeddings::new(reqwest::Client::new(), config(&mock));
    let limiter = gemini_limiter();
    let cache = MemoryEmbeddingCache::default();
    let settings = EmbeddingSettings::new(MODEL);
    let texts = vec![
        "a".to_string(),
        "MOCK-SCENARIO:context-length".to_string(),
        "c".to_string(),
    ];
    let run = embed_texts(&provider, &limiter, &cache, &settings, &texts)
        .await
        .unwrap();
    assert_eq!(run.request_sizes(), vec![3, 1, 1, 1]);
    assert_eq!(run.results[0].status, AiStatus::Success);
    assert!(matches!(
        run.results[1].status,
        AiStatus::HttpError { code: 400, .. }
    ));
    assert_eq!(run.results[2].status, AiStatus::Success);
    let again = embed_texts(&provider, &limiter, &cache, &settings, &texts[..1])
        .await
        .unwrap();
    assert_eq!(again.results[0].status, AiStatus::SuccessCached);
    assert_eq!(mock.requests_to(BATCH).len(), 4);
}

// spec: AI-008
// Die Kontingent-Sperre gilt gemeinsam mit dem Text-Adapter; die Embedding-Modellwahl bietet genau das
// Embedding-Modell der Gemini-Liste an.
#[tokio::test]
async fn quota_is_shared_and_only_embedding_models_are_offered() {
    let mock = Mock::start().await;
    let adapter = GeminiAdapter::new(reqwest::Client::new(), config(&mock));
    let offered: Vec<_> = embedding_models(&adapter.models().await.unwrap())
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(offered, [MODEL]);
    let provider = GeminiEmbeddings::new(reqwest::Client::new(), config(&mock))
        .with_quota(adapter.quota().clone());
    mock.scenario("gemini", "402-prepay", 1).await;
    let texts = vec!["a".to_string(), "b".to_string()];
    let settings = EmbeddingSettings::new(MODEL).with_batch_size(1);
    let limiter = gemini_limiter();
    let run = embed_texts(&provider, &limiter, &NoEmbeddingCache, &settings, &texts)
        .await
        .unwrap();
    assert!(run
        .results
        .iter()
        .all(|r| r.status == AiStatus::QuotaExceeded));
    assert_eq!(mock.requests_to(BATCH).len(), 1);
    assert!(adapter.quota().is_tripped());
}

// spec: AI-020
// spec: AI-008
// Abgelehnter Schlüssel (HTTP 400 mit `API_KEY_INVALID`): genau ein Request, auch bei mehreren Bündeln; keine
// Einzelversuche je Text. Alle Texte tragen den Status der auslösenden Antwort.
#[tokio::test]
async fn a_rejected_key_ends_the_embedding_run_after_one_request() {
    let mock = Mock::start().await;
    let provider = GeminiEmbeddings::new(reqwest::Client::new(), config(&mock));
    mock.scenario("gemini", "key-invalid", 100).await;
    let texts: Vec<String> = (0..5).map(|i| format!("Text {i}")).collect();
    let settings = EmbeddingSettings::new(MODEL).with_batch_size(3);
    let run = embed_texts(
        &provider,
        &gemini_limiter(),
        &NoEmbeddingCache,
        &settings,
        &texts,
    )
    .await
    .unwrap();
    assert_eq!(mock.requests_to(BATCH).len(), 1);
    assert_eq!(run.requests.len(), 1);
    for result in &run.results {
        assert_eq!(
            result.status.to_string(),
            "Error: 400 API key not valid. Please pass a valid API key."
        );
    }
}
