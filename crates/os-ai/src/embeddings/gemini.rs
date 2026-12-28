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

/// Aufgabentyp der Vektoren (04 INTEG-168): OpenSpider vergleicht Seiten miteinander.
const TASK_TYPE: &str = "SEMANTIC_SIMILARITY";

/// Kennt das Modell den Parameter `taskType`? Laut Dokumentation (<https://aistudio.google.com/docs/embeddings.md>, abgerufen am
/// 22.12.2026) gilt er für `gemini-embedding-001`, für `gemini-embedding-2` ausdrücklich nicht; dort steht die Aufgabe im Text ([`task_prefix`]).
fn has_task_type(model: &str) -> bool {
    bare_id(model) == "gemini-embedding-001"
}

/// Aufgabe als Text vor der Eingabe für Modelle ohne den Parameter (04 INTEG-180, Klarstellung 23.12.2026; dieselbe Quelle).
pub fn task_prefix(model: &str) -> &'static str {
    match bare_id(model) {
        "gemini-embedding-2" => "task: sentence similarity | query: ",
        _ => "",
    }
}

/// Request-Körper. `autoTruncate: false`, damit ein zu langer Text einen Fehler ergibt (AI-008) und nicht unbemerkt
/// gekürzt wird.
pub fn request_body(model: &str, texts: &[String], dimensions: Option<u32>) -> Value {
    let name = format!("models/{}", bare_id(model));
    let mut config = json!({"autoTruncate": false});
    if has_task_type(model) {
        config["taskType"] = json!(TASK_TYPE);
    }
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
        let mut sent = request_body(model, texts, dimensions);
        for request in sent["requests"].as_array_mut().into_iter().flatten() {
            crate::adapters::extra::within(request, "embedContentConfig", &[]);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-168
    #[test]
    fn the_task_type_is_sent_only_to_models_that_know_it() {
        let config = |model: &str| {
            request_body(model, &["Text".into()], Some(256))["requests"][0]["embedContentConfig"]
                .clone()
        };
        assert_eq!(
            config("models/gemini-embedding-001"),
            json!({"autoTruncate": false, "taskType": "SEMANTIC_SIMILARITY", "outputDimensionality": 256})
        );
        assert!(config("gemini-embedding-2").get("taskType").is_none());
    }
}
