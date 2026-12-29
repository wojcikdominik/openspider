//! Adapter für eigene, OpenAI-kompatible Endpunkte (04 INTEG-161): Chat Completions, Embeddings und Modellliste an genau
//! der eingestellten Adresse. Eine Instanz je Endpunkt und KI-Lauf.
//!
//! Vor jedem Request: Kontingentsperre, Schlüssel für den aktuellen Ursprung, Netzregel ([`NetGuard`]) und – bei Modellen
//! ohne Preis – die Obergrenze des Laufs (AI-013). Jeder HTTP-Request zählt, auch Wiederholungen und Reparaturrunden.
//! Alle Anbietertexte sind ohne Schlüssel und ohne Werte geheimer Header (K4-102).
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use os_model::config::{CustomEndpoint, CustomModel, StructuredMode};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::Url;
use serde_json::{json, Map, Value};

use crate::adapters::echo::{hide_input, shorten_with_hint};
use crate::adapters::openrouter::{parse_completion, usage_from_json};
use crate::adapters::shared::{
    detailed_from_reply, elapsed_ms, http_failure, quota_failure, rate_limited, redact_attempt,
    redact_failure, retry_after, wall_millis, AdapterReply, QuotaLatch, QuotaStop, Rejection,
};
use crate::cost::PriceSource;
use crate::custom::net::NetGuard;
use crate::custom::EndpointExt;
use crate::embeddings::{EmbedFuture, EmbeddingBatchReply, EmbeddingProvider};
use crate::keys::custom::CustomSecrets;
use crate::limits::{AttemptFailure, FinalError};
use crate::provider::{
    AiProvider, DetailedFuture, Input, Model, ProviderError, ProviderFuture, Request, Response,
};
use crate::schema::{RawAnswer, RepairRequest};

/// Hinweis an einer 400 auf ein Schema-Format (AI-021: kein stiller Wechsel des Formats).
pub const CHECK_CAPABILITIES_HINT: &str = "check the model capabilities";
/// Größte gelesene Antwort; ein fehlgeleiteter Endpunkt soll den Speicher nicht füllen.
const MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

/// Verbindungsdaten.
#[derive(Clone, Debug)]
pub struct CustomConfig {
    pub endpoint: CustomEndpoint,
    pub secrets: CustomSecrets,
    pub guard: NetGuard,
}

/// Adapter eines eigenen Endpunkts.
pub struct CustomAdapter {
    provider: String,
    config: CustomConfig,
    client: reqwest::Client,
    latch: QuotaLatch,
    unpriced_sent: Arc<AtomicU32>,
    /// Modelle, die Bündel ablehnen (AI-008, Nachtrag): für den Rest des Laufs einzeln.
    single_only: Mutex<HashSet<String>>,
    /// Modell und verlangte Dimension → Dimension der ersten Antwort.
    dimensions: Mutex<HashMap<(String, Option<u32>), usize>>,
}

impl std::fmt::Debug for CustomAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomAdapter")
            .field("provider", &self.provider)
            .field("secrets", &self.config.secrets)
            .finish_non_exhaustive()
    }
}

/// Entfernt Leerraum am Rand und **eine** Codezaun-Hülle, die die ganze Antwort umschließt (AI-021). Sonst unverändert.
pub fn strip_fence(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let Some(body) = rest.strip_suffix("```") else {
        return trimmed;
    };
    let Some((head, inner)) = body.split_once('\n') else {
        return trimmed;
    };
    if head.trim().is_empty() || head.trim().eq_ignore_ascii_case("json") {
        inner.trim()
    } else {
        trimmed
    }
}

/// Schema als Text am Ende der Systemanweisung (Wege `json` und `none`).
pub fn schema_instruction(schema: &Value) -> String {
    format!(
        "Answer only with one JSON value that matches this JSON schema exactly, without any other text:\n{}",
        crate::cache::canonical_json(schema)
    )
}

fn sensitive(value: &str) -> Option<HeaderValue> {
    let mut value = HeaderValue::from_str(value).ok()?;
    value.set_sensitive(true);
    Some(value)
}

/// Text der Benutzernachricht; `None` = die Teile gehen einzeln hinaus. Ohne Bild als einfacher Text: Nicht jeder kompatible
/// Server nimmt eine Liste von Teilen an. Auch der Prompt-Tester zeigt ihn (INTEG-170).
pub(crate) fn user_text(texts: &[String], images: bool) -> Option<String> {
    (!images).then(|| texts.join("\n\n"))
}

/// Anbietermeldung: `error.message`, `error` als Text, `message`, sonst der Grund des Status.
fn message_of(body: &Value, status: reqwest::StatusCode) -> String {
    body.pointer("/error/message")
        .or_else(|| body.get("error"))
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| status.canonical_reason().unwrap_or("").to_string())
}

/// Header `x-request-id`, ersatzweise die Antwort-`id`.
fn request_id(body: &Value, headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .or_else(|| body.get("id").and_then(Value::as_str))
        .map(str::to_string)
}

/// Ob die Embedding-Antwort jeden `index` von 0 bis `count` − 1 genau einmal nennt (INTEG-161 (16)). Sonst wäre ein Vektor
/// womöglich dem falschen Text zugeordnet.
pub(crate) fn indexed(body: &Value, count: usize) -> bool {
    let Some(data) = body.get("data").and_then(Value::as_array) else {
        return false;
    };
    let mut seen = vec![false; count];
    data.len() == count
        && data.iter().all(|entry| {
            entry
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| seen.get_mut(i))
                .is_some_and(|slot| !std::mem::replace(slot, true))
        })
}

/// Antwort eines Requests vor der Auswertung.
pub(crate) struct Reply {
    pub(crate) status: reqwest::StatusCode,
    pub(crate) headers: HeaderMap,
    /// `None` = kein lesbares JSON.
    pub(crate) body: Option<Value>,
    pub(crate) duration_ms: u64,
}

impl CustomAdapter {
    pub fn new(config: CustomConfig) -> Self {
        Self {
            provider: config.endpoint.provider_id(),
            client: config.guard.client(),
            config,
            latch: QuotaLatch::default(),
            unpriced_sent: Arc::default(),
            single_only: Mutex::default(),
            dimensions: Mutex::default(),
        }
    }

    /// Anbieterkennung `custom:<kennung>`.
    pub fn id(&self) -> &str {
        &self.provider
    }

    pub fn endpoint(&self) -> &CustomEndpoint {
        &self.config.endpoint
    }

    /// Zustand der Schlüssel.
    pub fn secrets(&self) -> &CustomSecrets {
        &self.config.secrets
    }

    /// Kontingentsperre und Kontoablehnung dieses Laufs.
    pub fn quota(&self) -> &QuotaLatch {
        &self.latch
    }

    /// Neuer Lauf mit derselben Instanz: Sperren und Zählung beginnen neu.
    pub fn reset_run(&self) {
        self.latch.reset();
        self.unpriced_sent.store(0, Ordering::SeqCst);
    }

    /// Fortgesetzter Lauf: Die schon protokollierten Requests ohne Preis zählen weiter (AI-013).
    pub fn resume_unpriced(&self, already_sent: u32) {
        self.unpriced_sent.fetch_max(already_sent, Ordering::SeqCst);
    }

    /// Kennung des Endpunkts im Cache-Schlüssel (Adresse ohne Modell).
    pub fn cache_endpoint(&self) -> String {
        let e = &self.config.endpoint;
        format!(
            "{}{}",
            e.base_url.trim().trim_end_matches('/'),
            e.chat_path.trim()
        )
    }

    /// Weg der strukturierten Ausgabe eines Modells.
    pub fn structured_mode(&self, model: &str) -> StructuredMode {
        self.model(model).effective().structured
    }

    fn model(&self, name: &str) -> CustomModel {
        self.config
            .endpoint
            .model(name)
            .cloned()
            .unwrap_or_else(|| CustomModel {
                name: name.to_string(),
                ..CustomModel::default()
            })
    }

    fn unpriced(&self, model: &str) -> bool {
        self.config
            .endpoint
            .rates(model)
            .is_some_and(|r| r.source == PriceSource::Unpriced)
    }

    /// Obergrenze der Requests ohne Preis in diesem Lauf erreicht (AI-013)?
    pub fn unpriced_exhausted(&self, model: &str) -> bool {
        self.unpriced(model)
            && self.unpriced_sent.load(Ordering::SeqCst)
                >= self.config.endpoint.unpriced_request_limit
    }

    fn take_unpriced(&self, model: &str) -> Result<(), AttemptFailure> {
        if !self.unpriced(model) {
            return Ok(());
        }
        let limit = self.config.endpoint.unpriced_request_limit;
        if self.unpriced_sent.fetch_add(1, Ordering::SeqCst) >= limit {
            self.unpriced_sent.fetch_sub(1, Ordering::SeqCst);
            return Err(AttemptFailure::from(ProviderError::BudgetExceeded));
        }
        Ok(())
    }

    fn request_headers(&self) -> Result<HeaderMap, AttemptFailure> {
        let invalid = || AttemptFailure::from(ProviderError::MissingApiKey);
        let CustomSecrets::Ready { key, headers, .. } = &self.config.secrets else {
            return Err(invalid());
        };
        let e = &self.config.endpoint;
        let mut out = HeaderMap::new();
        for h in &e.headers {
            let name = h.name.trim().to_ascii_lowercase();
            let value = if h.secret {
                headers.get(&name).and_then(|v| sensitive(v.expose()))
            } else {
                HeaderValue::from_str(&h.value).ok()
            };
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
            out.insert(name, value.ok_or_else(invalid)?);
        }
        if let Some(key) = key {
            let custom = e.key_header.trim().to_ascii_lowercase();
            let (name, value) = if custom.is_empty() || custom == "authorization" {
                (
                    "authorization".to_string(),
                    format!("Bearer {}", key.expose()),
                )
            } else {
                (custom, key.expose().to_string())
            };
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
            out.insert(name, sensitive(&value).ok_or_else(invalid)?);
        }
        Ok(out)
    }

    /// Ein HTTP-Request an die eingestellte Adresse; `counted` = Modell, dessen Request zählt.
    pub(crate) async fn exchange(
        &self,
        url: Url,
        body: Option<&Value>,
        counted: Option<&str>,
    ) -> Result<Reply, AttemptFailure> {
        if let Some(blocked) = self.latch.blocked_failure() {
            return Err(blocked.unsent());
        }
        let headers = self.request_headers()?;
        self.config.guard.check(&url).await?;
        if let Some(model) = counted {
            self.take_unpriced(model)?;
        }
        let started = Instant::now();
        if let Some(body) = body {
            crate::decisions::tester::probe::sent(body);
        }
        let builder = match body {
            Some(body) => self
                .client
                .post(url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_string()),
            None => self.client.get(url),
        };
        let mut response = builder
            .headers(headers)
            .send()
            .await
            .map_err(|e| AttemptFailure::from_reqwest(&e.without_url()))?;
        let status = response.status();
        let headers = response.headers().clone();
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| AttemptFailure::from_reqwest(&e.without_url()))?
        {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                bytes.clear();
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        crate::decisions::tester::probe::reply(&bytes);
        let mut answer: Option<Value> = serde_json::from_slice(&bytes).ok();
        if let (false, Some(sent)) = (status.is_success(), body) {
            answer = answer.map(|a| hide_input(a, sent));
        }
        Ok(Reply {
            status,
            headers,
            body: answer,
            duration_ms: elapsed_ms(started),
        })
    }

    /// Fehler einer Antwort ohne 2xx.
    pub(crate) fn failure(&self, reply: &Reply, schema_sent: bool) -> AttemptFailure {
        let null = Value::Null;
        let body = reply.body.as_ref().unwrap_or(&null);
        let code = reply.status.as_u16();
        let kind = ["/error/code", "/error/type"]
            .into_iter()
            .filter_map(|p| body.pointer(p).and_then(Value::as_str))
            .collect::<Vec<_>>();
        let retry = retry_after(&reply.headers, wall_millis(None));
        let quota = "insufficient_quota";
        let failure = if code == 429 && kind.contains(&quota) {
            self.latch.trip(QuotaStop {
                http_status: code,
                error_code: Some(quota.into()),
                message: self.redact_secrets(&message_of(body, reply.status)),
            });
            quota_failure(code, Some(quota.into()))
        } else if code == 429 {
            rate_limited(retry, code)
        } else {
            let mut message = self.redact_secrets(&message_of(body, reply.status));
            if code == 400 && schema_sent {
                message = shorten_with_hint(&message, CHECK_CAPABILITIES_HINT);
            }
            http_failure(code, message, retry)
        };
        let failure = match (failure.error_code.is_some(), kind.first()) {
            (false, Some(kind)) => failure.with_error_code(*kind),
            _ => failure,
        };
        failure.with_request_id(request_id(body, &reply.headers))
    }

    fn redact_secrets(&self, text: &str) -> String {
        self.config
            .secrets
            .values()
            .iter()
            .fold(text.to_string(), |t, s| crate::keys::redact_key(&t, s))
    }

    /// Fehler ohne Schlüssel und ohne Werte geheimer Header.
    pub(crate) fn clean(&self, failure: AttemptFailure) -> AttemptFailure {
        self.config
            .secrets
            .values()
            .iter()
            .fold(failure, |f, s| redact_failure(f, s))
    }

    /// Request-Körper für Chat Completions. Eine Reasoning-Stufe wird nie gesendet.
    pub fn request_body(&self, request: &Request, repair: Option<&RepairRequest>) -> Value {
        let model = self.model(&request.model.id);
        let mode = model.effective().structured;
        let mut system = request.instructions.clone();
        if let (Some(schema), StructuredMode::Json | StructuredMode::None) =
            (&request.response_schema, mode)
        {
            if !system.is_empty() {
                system.push_str("\n\n");
            }
            system.push_str(&schema_instruction(schema));
        }
        let mut texts: Vec<String> = Vec::new();
        let mut parts: Vec<Value> = Vec::new();
        let mut images = false;
        for input in &request.input {
            match input {
                Input::Text { text } => {
                    texts.push(text.clone());
                    parts.push(json!({"type": "text", "text": text}));
                }
                Input::Image { media_type, base64 } => {
                    images = true;
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": {"url": format!("data:{media_type};base64,{base64}")},
                    }));
                }
            }
        }
        if let Some(repair) = repair {
            let text = repair.instruction();
            parts.push(json!({"type": "text", "text": text}));
            texts.push(text);
        }
        let content = match user_text(&texts, images) {
            Some(text) => json!(text),
            None => Value::Array(parts),
        };
        let mut messages = Vec::new();
        if !system.is_empty() {
            messages.push(json!({"role": "system", "content": system}));
        }
        messages.push(json!({"role": "user", "content": content}));
        let mut body = Map::new();
        body.insert("model".into(), json!(request.model.id));
        body.insert("messages".into(), Value::Array(messages));
        if let Some(max) = request.max_tokens {
            body.insert(model.limit_param.as_str().into(), json!(max));
        }
        if let Some(temperature) = request.temperature {
            body.insert("temperature".into(), json!(temperature));
        }
        if let Some(schema) = &request.response_schema {
            let format = match mode {
                StructuredMode::Schema => Some(json!({
                    "type": "json_schema",
                    "json_schema": {"name": "response", "strict": true, "schema": schema},
                })),
                StructuredMode::Json => Some(json!({"type": "json_object"})),
                StructuredMode::None => None,
            };
            if let Some(format) = format {
                body.insert("response_format".into(), format);
            }
        }
        Value::Object(body)
    }

    /// Ein Versuch. Eine Kontoablehnung (HTTP 401) wird für den Laufrahmen gemerkt (K4-54).
    pub async fn send(
        &self,
        request: &Request,
        repair: Option<&RepairRequest>,
    ) -> Result<AdapterReply, AttemptFailure> {
        let mut result = self.send_unmasked(request, repair).await;
        for secret in self.config.secrets.values() {
            result = redact_attempt(result, &secret);
        }
        if let Err(failure) = &result {
            self.latch.observe(failure);
        }
        result
    }

    async fn send_unmasked(
        &self,
        request: &Request,
        repair: Option<&RepairRequest>,
    ) -> Result<AdapterReply, AttemptFailure> {
        let e = &self.config.endpoint;
        let url = e
            .path_url(&e.chat_path, &request.model.id)
            .ok_or_else(|| AttemptFailure::from(ProviderError::MissingApiKey))?;
        let mut body = self.request_body(request, repair);
        crate::adapters::extra::top_level(&mut body);
        let reply = self
            .exchange(url, Some(&body), Some(&request.model.id))
            .await?;
        let mode = self.structured_mode(&request.model.id);
        let structured = request.response_schema.is_some();
        if !reply.status.is_success() {
            return Err(self.failure(&reply, structured && mode == StructuredMode::Schema));
        }
        // Nicht lesbarer Körper (z. B. HTML eines Gateways): endgültig, kein Reparaturversuch.
        let Some(body) = reply.body.filter(|b| b.pointer("/choices/0").is_some()) else {
            let mut failure = AttemptFailure::from(ProviderError::InvalidOutput);
            failure.http_status = Some(reply.status.as_u16());
            return Err(failure);
        };
        let mut out = parse_completion(
            &body,
            &reply.headers,
            reply.status.as_u16(),
            reply.duration_ms,
            structured && mode == StructuredMode::Schema,
        );
        out.provider_request_id = request_id(&body, &reply.headers);
        // Kosten folgen nur der Preiswahl des Nutzers.
        out.reported_cost = None;
        if structured {
            out.structured = true;
            if let RawAnswer::Text(text) = &out.raw {
                out.raw = match serde_json::from_str::<Value>(strip_fence(text)) {
                    Ok(value) => RawAnswer::Json(value),
                    Err(error) => RawAnswer::Unparsable {
                        detail: error.to_string(),
                    },
                };
            }
        }
        Ok(out)
    }

    async fn embed_once(
        &self,
        model: &str,
        texts: &[String],
        dimensions: Option<u32>,
    ) -> Result<EmbeddingBatchReply, AttemptFailure> {
        let e = &self.config.endpoint;
        let url = e
            .path_url(&e.embeddings_path, model)
            .ok_or_else(|| AttemptFailure::from(ProviderError::MissingApiKey))?;
        let mut body = crate::embeddings::openai::request_body(model, texts, dimensions);
        crate::adapters::extra::top_level(&mut body);
        let reply = self.exchange(url, Some(&body), Some(model)).await?;
        if !reply.status.is_success() {
            if texts.len() > 1 && reply.status.as_u16() == 400 {
                self.single_only
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(model.to_string());
            }
            return Err(self.failure(&reply, false));
        }
        let invalid = || {
            let mut failure = AttemptFailure::from(ProviderError::InvalidOutput);
            failure.http_status = Some(reply.status.as_u16());
            failure
        };
        let body = reply.body.as_ref().ok_or_else(invalid)?;
        let (vectors, mut usage) =
            crate::embeddings::openai::parse_response(body).ok_or_else(invalid)?;
        if usage.input_tokens.is_none() {
            usage = usage_from_json(body.get("usage"));
        }
        let size = vectors.first().map_or(0, Vec::len);
        if !indexed(body, texts.len()) || size == 0 || vectors.iter().any(|v| v.len() != size) {
            return Err(invalid());
        }
        let known = *self
            .dimensions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry((model.to_string(), dimensions))
            .or_insert(size);
        if known != size {
            return Err(invalid());
        }
        Ok(EmbeddingBatchReply {
            vectors,
            usage,
            provider_request_id: request_id(body, &reply.headers).map(|t| self.redact_secrets(&t)),
            http_status: reply.status.as_u16(),
            duration_ms: reply.duration_ms,
        })
    }
}

impl AiProvider for CustomAdapter {
    fn provider_id(&self) -> &str {
        &self.provider
    }

    fn models(&self) -> ProviderFuture<'_, Vec<Model>> {
        let models = self
            .config
            .endpoint
            .available()
            .into_iter()
            .map(|m| m.model)
            .collect();
        Box::pin(async move { Ok(models) })
    }

    fn execute(&self, request: Request) -> ProviderFuture<'_, Response> {
        Box::pin(async move { self.execute_detailed(request).await.result })
    }

    fn execute_detailed(&self, request: Request) -> DetailedFuture<'_> {
        Box::pin(async move {
            detailed_from_reply(
                self.send(&request, None).await,
                request.response_schema.as_ref(),
            )
        })
    }

    fn rejection(&self) -> Option<Rejection> {
        self.latch.rejection()
    }

    fn redact(&self, text: &str) -> String {
        self.redact_secrets(text)
    }

    fn origin(&self) -> Option<String> {
        Some(self.config.endpoint.origin())
    }

    fn cache_params(&self, model: &str) -> Value {
        json!({"structured": self.structured_mode(model).as_str()})
    }
}

/// Embeddings eines eigenen Endpunkts für genau ein Modell (AI-008, Nachtrag 22.12.2026).
#[derive(Clone, Copy, Debug)]
pub struct CustomEmbeddings<'a> {
    adapter: &'a CustomAdapter,
    model: &'a str,
}

impl CustomAdapter {
    /// Embedding-Anbieter für `model`; er teilt Sperren und Zählung mit den Chat-Requests des Laufs.
    pub fn embeddings<'a>(&'a self, model: &'a str) -> CustomEmbeddings<'a> {
        CustomEmbeddings {
            adapter: self,
            model,
        }
    }
}

impl EmbeddingProvider for CustomEmbeddings<'_> {
    fn provider_id(&self) -> &str {
        &self.adapter.provider
    }

    fn endpoint_url(&self) -> String {
        let e = &self.adapter.config.endpoint;
        format!(
            "{}{}",
            e.base_url.trim().trim_end_matches('/'),
            e.embeddings_path.trim()
        )
    }

    fn max_batch_size(&self) -> Option<usize> {
        self.adapter
            .single_only
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(self.model)
            .then_some(1)
    }

    /// Falsche Anzahl und wechselnde Dimension gelten für den ganzen Request (INTEG-161 (14)).
    fn retry_individually(&self, error: &FinalError) -> bool {
        matches!(&error.error, ProviderError::Http { status, .. } if matches!(status, 400 | 413 | 422))
    }

    fn rates(&self) -> Option<crate::cost::Rates> {
        self.adapter.config.endpoint.rates(self.model)
    }

    fn embed<'a>(
        &'a self,
        model: &'a str,
        texts: &'a [String],
        dimensions: Option<u32>,
    ) -> EmbedFuture<'a> {
        Box::pin(async move {
            let result = self
                .adapter
                .embed_once(model, texts, dimensions)
                .await
                .map_err(|f| self.adapter.clean(f));
            if let Err(failure) = &result {
                self.adapter.latch.observe(failure);
            }
            result
        })
    }
}
