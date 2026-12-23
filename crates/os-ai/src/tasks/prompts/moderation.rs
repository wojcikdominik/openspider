//! Moderation von OpenAI (04 INTEG-166): `POST /v1/moderations` mit Modell und Text. Antwort `results[0].flagged` und
//! `results[0].categories` (Name → bool). Der Endpunkt ist laut Anbieter kostenlos und meldet keine Tokens
//! (<https://developers.openai.com/api/docs/guides/moderation>, gelesen am 23.12.2026).
use serde_json::{json, Value};

use crate::adapters::openai_responses::{OpenAiHttp, PROVIDER_ID};
use crate::adapters::shared::elapsed_ms;
use crate::cost::{PriceSource, Rates};
use crate::provider::{
    AiProvider, DetailedFuture, DetailedResult, ExecutionDetails, Input, Model, ProviderError,
    ProviderFuture, Request, Response, Usage,
};

pub const ENDPOINT: &str = "moderations";

/// Preis je Anfrage: 0.
pub fn rates() -> Rates {
    Rates::free(PriceSource::Table)
}

/// Zugang über das Konto der übrigen OpenAI-Adapter (gemeinsamer Schlüssel und Sperren).
pub struct Moderation {
    http: OpenAiHttp,
}

/// `{"flagged": bool, "categories": [..]}` mit den zutreffenden Kategorien, alphabetisch.
fn parse(body: &Value) -> Option<Value> {
    let result = body.pointer("/results/0")?;
    let flagged = result.get("flagged")?.as_bool()?;
    let mut categories: Vec<&String> = result
        .get("categories")?
        .as_object()?
        .iter()
        .filter(|(_, v)| v.as_bool() == Some(true))
        .map(|(k, _)| k)
        .collect();
    categories.sort();
    Some(json!({"flagged": flagged, "categories": categories}))
}

impl Moderation {
    pub fn new(http: OpenAiHttp) -> Self {
        Self { http }
    }

    async fn send(&self, request: &Request) -> DetailedResult {
        let started = std::time::Instant::now();
        let text = request
            .input
            .iter()
            .filter_map(|part| match part {
                Input::Text { text } => Some(text.as_str()),
                Input::Image { .. } => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let body = json!({"model": request.model.id, "input": text});
        let reply = match self
            .http
            .post_json(ENDPOINT, &body, self.http.limiter())
            .await
        {
            Ok(reply) => reply,
            Err(failure) => {
                return DetailedResult {
                    details: ExecutionDetails::from_failure(&failure),
                    result: Err(failure.error),
                }
            }
        };
        let usage = Usage {
            input_tokens: Some(0),
            output_tokens: Some(0),
            ..Usage::default()
        };
        let content = serde_json::from_slice::<Value>(&reply.body)
            .ok()
            .as_ref()
            .and_then(parse);
        DetailedResult {
            details: ExecutionDetails {
                usage: Some(usage.clone()),
                provider_request_id: reply.request_id.clone(),
                http_status: Some(reply.status),
                ..ExecutionDetails::default()
            },
            result: content
                .map(|content| Response {
                    content: Some(content),
                    usage,
                    refusal: false,
                    provider_request_id: reply.request_id,
                    duration_ms: elapsed_ms(started),
                })
                .ok_or(ProviderError::InvalidOutput),
        }
    }
}

impl AiProvider for Moderation {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }
    fn models(&self) -> ProviderFuture<'_, Vec<Model>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn execute(&self, request: Request) -> ProviderFuture<'_, Response> {
        Box::pin(async move { self.send(&request).await.result })
    }
    fn execute_detailed(&self, request: Request) -> DetailedFuture<'_> {
        Box::pin(async move { self.send(&request).await })
    }
    fn rejection(&self) -> Option<crate::adapters::shared::Rejection> {
        self.http.account().rejection()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-166
    #[test]
    fn the_result_lists_only_categories_that_apply() {
        let body = json!({"results": [{"flagged": true, "categories": {"violence": true, "hate": false, "harassment": true}}]});
        assert_eq!(
            parse(&body),
            Some(json!({"flagged": true, "categories": ["harassment", "violence"]}))
        );
        assert_eq!(parse(&json!({"results": []})), None);
    }
}
