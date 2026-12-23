//! Gemini-Embeddings (AI-007, AI-008): `POST <basis>/models/{modell}:batchEmbedContents` mit einem Eintrag je Text,
//! Antwort `embeddings[].values` in Eingabereihenfolge, `usageMetadata.promptTokenCount`.
//!
//! Quelle, abgerufen am 22.12.2026:
//! <https://aistudio.google.com/api-reference/embeddings/batch-embed-contents.md> (Feldlage: die Dimensionen stehen in
//! `embedContentConfig.outputDimensionality`). Eine Höchstzahl Texte je Request nennt die Dokumentation nicht.
use serde_json::{json, Value};

use super::{vector_from_json, EmbedFuture, EmbeddingBatchReply, EmbeddingProvider};
use crate::adapters::gemini::{bare_id, exchange, GeminiConfig, PROVIDER_ID};
use crate::adapters::shared::{opt_u64, redact_failure, QuotaLatch};
use crate::limits::{AttemptFailure, FinalError};
use crate::provider::{ProviderError, Usage};
use os_model::ai::AiStatus;

/// Request-Körper. `autoTruncate: false`, damit ein zu langer Text einen Fehler ergibt (AI-008) und nicht unbemerkt
/// gekürzt wird.
pub fn request_body(model: &str, texts: &[String], dimensions: Option<u32>) -> Value {
    let name = format!("models/{}", bare_id(model));
    let mut config = json!({"autoTruncate": false});
    if let Some(dimensions) = dimensions {
        config["outputDimensionality"] = json!(dimensions);
    }
    let requests: Vec<Value> = texts
        .iter()
        .map(|text| {
            json!({
                "model": name,
                "content": {"parts": [{"text": text}]},
                "embedContentConfig": config,
            })
        })
        .collect();
    json!({"requests": requests})
}

/// Liest die Antwort; `None` bei fehlender oder unvollständiger Liste.
pub fn parse_response(body: &Value) -> Option<(Vec<Vec<f64>>, Usage)> {
    let vectors = body
        .get("embeddings")?
        .as_array()?
        .iter()
        .map(|e| vector_from_json(e.get("values")?))
        .collect::<Option<Vec<_>>>()?;
    Some((
        vectors,
        Usage {
            input_tokens: opt_u64(body.pointer("/usageMetadata/promptTokenCount")),
            ..Usage::default()
        },
    ))
}

/// Embeddings über ein Gemini-Konto.
#[derive(Debug, Clone)]
pub struct GeminiEmbeddings {
    client: reqwest::Client,
    config: GeminiConfig,
    latch: QuotaLatch,
}

impl GeminiEmbeddings {
    /// Mit eigener Kontingent-Sperre.
    pub fn new(client: reqwest::Client, config: GeminiConfig) -> Self {
        Self {
            client,
            config,
            latch: QuotaLatch::default(),
        }
    }

    /// Teilt die Kontingent-Sperre mit dem Text-Adapter desselben Kontos (`GeminiAdapter::quota`).
    pub fn with_quota(mut self, latch: QuotaLatch) -> Self {
        self.latch = latch;
        self
    }

    /// Die Kontingent-Sperre.
    pub fn quota(&self) -> &QuotaLatch {
        &self.latch
    }

    async fn embed_once(
        &self,
        model: &str,
        texts: &[String],
        dimensions: Option<u32>,
    ) -> Result<EmbeddingBatchReply, AttemptFailure> {
        let sent = request_body(model, texts, dimensions);
        let builder = self
            .client
            .post(self.config.method_url(model, "batchEmbedContents"))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(sent.to_string());
        // K4-102: Anbietertext ohne Schlüssel.
        let reply = exchange(builder, Some(&sent), &self.config, &self.latch, None)
            .await
            .map_err(|f| redact_failure(f, self.config.api_key.expose()))?;
        let (vectors, usage) = reply
            .body
            .ok()
            .as_ref()
            .and_then(parse_response)
            .ok_or_else(|| AttemptFailure::from(ProviderError::InvalidOutput))?;
        Ok(EmbeddingBatchReply {
            vectors,
            usage,
            provider_request_id: None,
            http_status: reply.http_status,
            duration_ms: reply.duration_ms,
        })
    }
}

impl EmbeddingProvider for GeminiEmbeddings {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }

    /// Kennung im Cache-Schlüssel; das Modell steht dort in einem eigenen Feld.
    fn endpoint_url(&self) -> String {
        format!(
            "{}/models:batchEmbedContents",
            self.config.base_url.trim_end_matches('/')
        )
    }

    /// Gesperrtes Konto (endgültiger Kontingentfehler) oder abgelehnter Schlüssel (AI-020, K4-54): kein Request, also
    /// auch keine Einzelversuche nach dem Bündel. Der ungültige Schlüssel kommt als HTTP 400 wie ein Fehler am Text.
    fn blocked(&self) -> Option<FinalError> {
        if let Some(rejection) = self.latch.rejection() {
            return Some(FinalError {
                status: rejection.status(),
                error: ProviderError::Http {
                    status: rejection.http_status,
                    message: rejection.message.clone(),
                },
                http_status: Some(rejection.http_status),
                error_code: rejection.error_code,
                message: rejection.message,
                provider_request_id: None,
            });
        }
        self.latch.stop().map(|stop| FinalError {
            message: AiStatus::QuotaExceeded.to_string(),
            error: ProviderError::QuotaExceeded,
            status: AiStatus::QuotaExceeded,
            http_status: None,
            error_code: stop.error_code,
            provider_request_id: None,
        })
    }

    fn embed<'a>(
        &'a self,
        model: &'a str,
        texts: &'a [String],
        dimensions: Option<u32>,
    ) -> EmbedFuture<'a> {
        Box::pin(self.embed_once(model, texts, dimensions))
    }
}
