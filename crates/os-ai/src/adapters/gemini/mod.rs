//! Adapter Gemini (AI-007): `POST <basis>/models/{modell}:generateContent` mit Header `x-goog-api-key` (der Schlüssel
//! steht nie in der URL), Systemtext in `systemInstruction`, strukturierte Ausgabe über
//! `generationConfig.responseFormat.text`, Bilder als `inlineData`, Modellliste über `GET <basis>/models`.
//! Embeddings: [`crate::embeddings::gemini`].
//!
//! Anbieterfakten aus der öffentlichen Gemini-Dokumentation, abgerufen am 22.12.2026 (`ai.google.dev` leitet dauerhaft
//! auf `aistudio.google.com` um):
//! - Request, Antwort, `finishReason`, `blockReason`, `usageMetadata`, `store`, `thinkingConfig`:
//!   <https://aistudio.google.com/api-reference/generate-content/generate-content.md>
//! - Antwortschema: <https://aistudio.google.com/docs/structured-output.md?generate-content=true>
//! - Thinking-Stufen: <https://aistudio.google.com/docs/thinking.md?generate-content=true>
//! - Bilder: <https://aistudio.google.com/docs/image-understanding.md?generate-content=true>
//! - Modellliste: <https://aistudio.google.com/api-reference/models/list-models.md>
//! - Fehler: <https://aistudio.google.com/docs/api-errors.md?generate-content=true>,
//!   <https://aistudio.google.com/docs/billing.md>
//! - Wartezeit im Fehlerkörper (`google.rpc.RetryInfo`, INTEG-005, Nachtrag 22.12.2026):
//!   <https://github.com/googleapis/googleapis/blob/master/google/rpc/error_details.proto>
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, CONTENT_TYPE};
use reqwest::StatusCode;
use serde_json::{json, Map, Value};

use crate::adapters::echo::hide_input;
use crate::adapters::openai_responses::{CapabilityLookup, ReasoningLookup};
use crate::adapters::shared::{
    elapsed_ms, error_message, http_failure, opt_u64, quota_failure, rate_limited, raw_from_text,
    redact_attempt, redact_failure, retry_after, screen_models, wall_millis, AdapterReply,
    Rejection,
};
pub use crate::adapters::shared::{ApiKey, QuotaLatch, QuotaStop};
use crate::embeddings::ENDPOINT as EMBEDDINGS_ENDPOINT;
use crate::keys::{percent_encode, redact_key};
use crate::limits::{AttemptFailure, Limiter};
use crate::provider::{
    resolve_reasoning_level, AiProvider, Capabilities, CapabilitySource, Input, Model,
    ProviderError, ProviderFuture, ReasoningLevel, Request, Response, Usage,
};
use crate::schema::{RawAnswer, RepairRequest};

/// Anbieterkennung.
pub const PROVIDER_ID: &str = "gemini";
/// Endpunkt im Preisschlüssel (AI-010). Die Spec kennt keinen eigenen Namen für `generateContent`; wie bei Ollama gilt
/// `chat-completions` (OS-Festlegung G01).
pub const ENDPOINT: &str = "chat-completions";
/// Standard-Basis-URL einschließlich API-Version.
pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
/// Header mit dem API-Schlüssel.
pub const API_KEY_HEADER: &str = "x-goog-api-key";
/// Bildformate, die der Anbieter annimmt. GIF gehört nicht dazu: [`GeminiAdapter::send`] sendet dann nichts und meldet
/// [`ProviderError::UnsupportedImageFormat`].
pub const SUPPORTED_MEDIA_TYPES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/heic",
    "image/heif",
];
/// Höchstgröße eines Requests mit eingebetteten Bildern (20 MB einschließlich Text).
pub const MAX_INLINE_REQUEST_BYTES: u64 = 20 * 1024 * 1024;
/// `ErrorInfo.reason` eines ungültigen Schlüssels; Gemini antwortet darauf mit HTTP 400, nicht 401.
pub const API_KEY_INVALID: &str = "API_KEY_INVALID";
/// `finishReason`-Werte, die eine Verweigerung bedeuten (AI-038); alle anderen Abbrüche sind unlesbare Antworten.
pub const REFUSAL_FINISH_REASONS: [&str; 7] = [
    "SAFETY",
    "RECITATION",
    "BLOCKLIST",
    "PROHIBITED_CONTENT",
    "SPII",
    "ESCALATION",
    "PUP_LIMITED_DISABLED",
];
/// `finishReason`-Werte eines Abbruchs an einer Ausgabegrenze (AI-020, Nachtrag Q00-H1): `MAX_TOKENS` und die Grenze je
/// Request (`CONTINUATION`). Ein Teilergebnis wird nie übernommen.
pub const OUTPUT_LIMIT_FINISH_REASONS: [&str; 2] = ["MAX_TOKENS", "CONTINUATION"];
/// Modelle je Seite der Modellliste (Höchstwert des Anbieters): „Verbinden“ kommt mit einem Request aus (INTEG-001).
const PAGE_SIZE: u32 = 1000;
/// Schutz gegen eine endlose Folge von `nextPageToken`.
const MAX_PAGES: usize = 20;

/// Ob der Anbieter den Medientyp annimmt.
pub fn accepts_image(media_type: &str) -> bool {
    SUPPORTED_MEDIA_TYPES
        .iter()
        .any(|m| m.eq_ignore_ascii_case(media_type.trim()))
}

/// Verbindungsdaten.
#[derive(Debug, Clone)]
pub struct GeminiConfig {
    /// Basis-URL einschließlich `/v1beta`.
    pub base_url: String,
    pub api_key: ApiKey,
}

impl GeminiConfig {
    /// Konfiguration mit der Standard-Basis-URL.
    pub fn new(api_key: ApiKey) -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.into(),
            api_key,
        }
    }

    /// Andere Basis-URL (ai-mock, `OPENSPIDER_API_BASE_GEMINI`).
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    /// `<basis>/models/<modell>:<methode>`; die Modell-ID wird kodiert, damit eine Kennung aus einem Profil den Pfad
    /// nicht verlassen kann.
    pub(crate) fn method_url(&self, model: &str, method: &str) -> String {
        format!(
            "{}/models/{}:{method}",
            self.base_url.trim_end_matches('/'),
            percent_encode(bare_id(model))
        )
    }
}

/// Modell-ID ohne das Präfix `models/`.
pub(crate) fn bare_id(name: &str) -> &str {
    name.strip_prefix("models/").unwrap_or(name)
}

/// Ein Eintrag der Modellliste. Die Liste nennt Methoden und Grenzen, aber weder Bildeingabe noch strukturierte Ausgabe;
/// diese Fähigkeiten kommen aus dem Modellkatalog (AI-010), Embeddings aus `supportedGenerationMethods`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiModel {
    pub id: String,
    pub display_name: Option<String>,
    pub input_token_limit: Option<u64>,
    pub output_token_limit: Option<u64>,
    pub methods: Vec<String>,
    /// Feld `thinking`; `Some(false)` = keine Stufen, auch wenn der Katalog welche nennt.
    pub thinking: Option<bool>,
}

impl GeminiModel {
    /// Liest einen Eintrag aus `models[]`.
    pub fn from_json(entry: &Value) -> Option<Self> {
        let id = bare_id(entry.get("name")?.as_str()?).to_string();
        (!id.is_empty()).then(|| Self {
            id,
            display_name: entry
                .get("displayName")
                .and_then(Value::as_str)
                .map(str::to_string),
            input_token_limit: opt_u64(entry.get("inputTokenLimit")),
            output_token_limit: opt_u64(entry.get("outputTokenLimit")),
            methods: entry
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            thinking: entry.get("thinking").and_then(Value::as_bool),
        })
    }

    fn has(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }

    /// Textgenerierung über `generateContent`.
    pub fn generates(&self) -> bool {
        self.has("generateContent")
    }

    /// Embeddings.
    pub fn embeds(&self) -> bool {
        self.has("embedContent") || self.has("batchEmbedContents")
    }
}

/// Adapter für ein Gemini-Konto; eine Instanz je Lauf (Kontingent-Sperre).
pub struct GeminiAdapter {
    client: reqwest::Client,
    config: GeminiConfig,
    limiter: Option<Arc<Limiter>>,
    latch: QuotaLatch,
    capabilities: CapabilityLookup,
    reasoning_levels: ReasoningLookup,
}

impl std::fmt::Debug for GeminiAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeminiAdapter")
            .field("config", &self.config)
            .field("quota", &self.latch.stop())
            .finish_non_exhaustive()
    }
}

impl GeminiAdapter {
    /// Ohne Katalog meldet [`AiProvider::models`] nur Embeddings als Fähigkeit (konservativ, wie AI-003).
    pub fn new(client: reqwest::Client, config: GeminiConfig) -> Self {
        Self {
            client,
            config,
            limiter: None,
            latch: QuotaLatch::default(),
            capabilities: Arc::new(|_| None),
            reasoning_levels: Arc::new(|_| Vec::new()),
        }
    }

    /// Begrenzung, deren Uhr für `Retry-After` als Datum gilt (AI-017).
    pub fn with_limiter(mut self, limiter: Arc<Limiter>) -> Self {
        self.limiter = Some(limiter);
        self
    }

    /// Fähigkeiten je Modell aus dem Katalog (AI-010).
    pub fn with_capabilities(mut self, lookup: CapabilityLookup) -> Self {
        self.capabilities = lookup;
        self
    }

    /// Reasoning-Stufen je Modell aus dem Katalog (AI-010).
    pub fn with_reasoning_levels(mut self, lookup: ReasoningLookup) -> Self {
        self.reasoning_levels = lookup;
        self
    }

    /// Kontingent-Sperre dieses Laufs.
    pub fn quota(&self) -> &QuotaLatch {
        &self.latch
    }

    /// Die Konfiguration.
    pub fn config(&self) -> &GeminiConfig {
        &self.config
    }

    /// Modellliste; Einträge ohne `generateContent` und ohne Embeddings (z. B. Live- und Videomodelle) entfallen, weil
    /// keine Aufgabe sie aufrufen kann.
    pub async fn list_models(&self) -> Result<Vec<GeminiModel>, AttemptFailure> {
        let key = self.config.api_key.expose();
        let mut models = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut url = format!(
                "{}/models?pageSize={PAGE_SIZE}",
                self.config.base_url.trim_end_matches('/')
            );
            if let Some(token) = &page_token {
                url.push_str("&pageToken=");
                url.push_str(&percent_encode(token));
            }
            let reply = exchange(
                self.client.get(url),
                None,
                &self.config,
                &self.latch,
                self.limiter.as_ref(),
            )
            .await
            .map_err(|f| redact_failure(f, key))?;
            let body = reply
                .body
                .map_err(|_| AttemptFailure::from(ProviderError::InvalidOutput))?;
            models.extend(
                body.get("models")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(GeminiModel::from_json)
                    .filter(|m| m.generates() || m.embeds()),
            );
            page_token = body
                .get("nextPageToken")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if page_token.is_none() {
                break;
            }
        }
        // KEY-N3: IDs mit Schlüssel verwerfen, Anzeigenamen maskieren.
        Ok(screen_models(
            PROVIDER_ID,
            key,
            models,
            |m| m.id.as_str(),
            |m| m.display_name.as_mut(),
        ))
    }

    /// Gemeinsame Modellbeschreibung (AI-001): Endpunkt `chat-completions` bzw. `embeddings`.
    pub fn to_model(&self, model: &GeminiModel) -> Model {
        let generates = model.generates();
        let capabilities = if generates {
            Capabilities {
                embeddings: false,
                ..(self.capabilities)(&model.id).unwrap_or_default()
            }
        } else {
            Capabilities {
                embeddings: true,
                ..Capabilities::default()
            }
        };
        let reasoning_levels = if generates && model.thinking != Some(false) {
            (self.reasoning_levels)(&model.id)
        } else {
            Vec::new()
        };
        Model {
            provider: PROVIDER_ID.into(),
            id: model.id.clone(),
            endpoint: if generates {
                ENDPOINT
            } else {
                EMBEDDINGS_ENDPOINT
            }
            .into(),
            capabilities,
            capability_source: CapabilitySource::ModelCatalog,
            reasoning_levels,
        }
    }

    /// Ein Versuch (siehe [`crate::adapters::anthropic::AnthropicAdapter::send`]). Verweigerungen sind `Ok` mit
    /// [`AdapterReply::is_refusal`]. Jeder Anbietertext ist ohne Schlüssel (K4-102).
    pub async fn send(
        &self,
        request: &Request,
        repair: Option<&RepairRequest>,
    ) -> Result<AdapterReply, AttemptFailure> {
        redact_attempt(
            self.send_unmasked(request, repair).await,
            self.config.api_key.expose(),
        )
    }

    async fn send_unmasked(
        &self,
        request: &Request,
        repair: Option<&RepairRequest>,
    ) -> Result<AdapterReply, AttemptFailure> {
        let refused = request.input.iter().find_map(|input| match input {
            Input::Image { media_type, .. } if !accepts_image(media_type) => Some(media_type),
            _ => None,
        });
        if let Some(media_type) = refused {
            return Err(ProviderError::UnsupportedImageFormat {
                media_type: media_type.clone(),
            }
            .into());
        }
        let structured = request.response_schema.is_some();
        let mut sent = request_body(request, repair);
        crate::adapters::extra::within(
            &mut sent,
            "generationConfig",
            &["safetySettings", "labels"],
        );
        let builder = self
            .client
            .post(self.config.method_url(&request.model.id, "generateContent"))
            .header(CONTENT_TYPE, "application/json")
            .body(sent.to_string());
        let reply = exchange(
            builder,
            Some(&sent),
            &self.config,
            &self.latch,
            self.limiter.as_ref(),
        )
        .await?;
        Ok(match reply.body {
            Ok(body) => parse_generate(&body, reply.http_status, reply.duration_ms, structured),
            Err(detail) => AdapterReply {
                raw: RawAnswer::Unparsable { detail },
                usage: Usage::default(),
                refusal_reason: None,
                stop_reason: None,
                provider_request_id: None,
                http_status: reply.http_status,
                duration_ms: reply.duration_ms,
                structured,
                output_limit: None,
                reported_cost: None,
            },
        })
    }
}

/// Request-Körper für `generateContent`. Immer `"store": false` (das Feld übersteuert die Protokollierung des
/// Google-Projekts; Gegenstück zu AI-003).
pub fn request_body(request: &Request, repair: Option<&RepairRequest>) -> Value {
    let mut parts: Vec<Value> = request
        .input
        .iter()
        .map(|input| match input {
            Input::Text { text } => json!({"text": text}),
            Input::Image { media_type, base64 } => {
                json!({"inlineData": {"mimeType": media_type, "data": base64}})
            }
        })
        .collect();
    if let Some(repair) = repair {
        parts.push(json!({"text": repair.instruction()}));
    }
    let mut body = json!({
        "contents": [{"role": "user", "parts": parts}],
        "store": false,
    });
    if !request.instructions.trim().is_empty() {
        body["systemInstruction"] = json!({"parts": [{"text": request.instructions}]});
    }
    let mut generation = Map::new();
    if let Some(max) = request.max_tokens {
        generation.insert("maxOutputTokens".into(), json!(max));
    }
    if let Some(temperature) = request.temperature {
        generation.insert("temperature".into(), json!(temperature));
    }
    let effective = resolve_reasoning_level(request.reasoning, &request.model.reasoning_levels);
    if let Some(level) = thinking_level(effective) {
        generation.insert("thinkingConfig".into(), json!({"thinkingLevel": level}));
    }
    if let Some(schema) = &request.response_schema {
        generation.insert(
            "responseFormat".into(),
            json!({"text": {"mimeType": "APPLICATION_JSON", "schema": schema}}),
        );
    }
    if !generation.is_empty() {
        body["generationConfig"] = Value::Object(generation);
    }
    body
}

/// Wert von `thinkingConfig.thinkingLevel`. `off` und `max` kennt das Feld nicht; der Katalog führt sie für Gemini nicht.
pub fn thinking_level(level: ReasoningLevel) -> Option<&'static str> {
    match level {
        ReasoningLevel::Minimal => Some("MINIMAL"),
        ReasoningLevel::Low => Some("LOW"),
        ReasoningLevel::Medium => Some("MEDIUM"),
        ReasoningLevel::High => Some("HIGH"),
        ReasoningLevel::XHigh => Some("XHIGH"),
        ReasoningLevel::Off | ReasoningLevel::Max | ReasoningLevel::ModelDefault => None,
    }
}

/// Einheitliche Tokenzahlen aus `usageMetadata`: `promptTokenCount` enthält die gecachten Tokens;
/// `candidatesTokenCount` enthält die Thinking-Tokens nicht, sie werden deshalb zur Ausgabe addiert (AI-001:
/// `reasoning_tokens` ist Teilmenge von `output_tokens`). Fehlende Felder bleiben `None`.
pub fn usage_from_json(usage: Option<&Value>) -> Usage {
    let field = |name: &str| opt_u64(usage.and_then(|u| u.get(name)));
    let candidates = field("candidatesTokenCount");
    let thoughts = field("thoughtsTokenCount");
    Usage {
        input_tokens: field("promptTokenCount"),
        output_tokens: match (candidates, thoughts) {
            (None, None) => None,
            (c, t) => Some(c.unwrap_or(0).saturating_add(t.unwrap_or(0))),
        },
        cached_input_tokens: field("cachedContentTokenCount"),
        cache_write_tokens: None,
        reasoning_tokens: thoughts,
    }
}

/// Erfolgsantwort von `generateContent` → [`AdapterReply`]. Teile mit `thought: true` werden verworfen (AI-001).
fn parse_generate(
    body: &Value,
    http_status: u16,
    duration_ms: u64,
    structured: bool,
) -> AdapterReply {
    let candidate = body.pointer("/candidates/0");
    let finish = candidate
        .and_then(|c| c.get("finishReason"))
        .and_then(Value::as_str);
    let blocked = body
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str);
    let refusal = blocked.or_else(|| finish.filter(|f| REFUSAL_FINISH_REASONS.contains(f)));
    let output_limit = finish
        .filter(|f| refusal.is_none() && OUTPUT_LIMIT_FINISH_REASONS.contains(f))
        .map(str::to_string);
    let raw = if refusal.is_some() {
        RawAnswer::Refusal
    } else if candidate.is_none() {
        RawAnswer::Unparsable {
            detail: "response without candidates".into(),
        }
    } else if let Some(reason) = finish.filter(|f| *f != "STOP" && output_limit.is_none()) {
        RawAnswer::Unparsable {
            detail: format!("response incomplete ({reason})"),
        }
    } else {
        let text: String = candidate
            .and_then(|c| c.pointer("/content/parts"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect();
        raw_from_text(text, structured, output_limit.as_deref())
    };
    AdapterReply {
        raw,
        usage: usage_from_json(body.get("usageMetadata")),
        refusal_reason: refusal.map(str::to_string),
        stop_reason: finish.map(str::to_string),
        provider_request_id: body
            .get("responseId")
            .and_then(Value::as_str)
            .map(str::to_string),
        http_status,
        duration_ms,
        structured,
        output_limit,
        reported_cost: None,
    }
}

/// Erfolgreiche HTTP-Antwort: JSON-Körper oder der Grund, warum er nicht lesbar ist.
pub(crate) struct Exchange {
    pub body: Result<Value, String>,
    pub http_status: u16,
    pub duration_ms: u64,
}

/// Sendet einen Request mit Schlüssel-Header und wertet Fehlerantworten aus; gemeinsam für Text, Modellliste und
/// Embeddings; `sent` ist der gesendete Körper. Ist das Konto gesperrt, geht nichts hinaus.
pub(crate) async fn exchange(
    builder: reqwest::RequestBuilder,
    sent: Option<&Value>,
    config: &GeminiConfig,
    latch: &QuotaLatch,
    limiter: Option<&Arc<Limiter>>,
) -> Result<Exchange, AttemptFailure> {
    if let Some(blocked) = latch.blocked_failure() {
        return Err(blocked);
    }
    if let Some(sent) = sent {
        crate::decisions::tester::probe::sent(sent);
    }
    let started = Instant::now();
    let response = builder
        .header(API_KEY_HEADER, config.api_key.expose())
        .send()
        .await
        .map_err(|e| AttemptFailure::from_reqwest(&e))?;
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AttemptFailure::from_reqwest(&e))?;
    crate::decisions::tester::probe::reply(&bytes);
    let body: Result<Value, String> = serde_json::from_slice(&bytes).map_err(|e| e.to_string());
    if !status.is_success() {
        let body = body.unwrap_or(Value::Null);
        let body = match sent {
            Some(sent) => hide_input(body, sent),
            None => body,
        };
        return Err(classify_error(
            status, &headers, &body, config, latch, limiter,
        ));
    }
    Ok(Exchange {
        body,
        http_status: status.as_u16(),
        duration_ms: elapsed_ms(started),
    })
}

/// Fehlerklasse einer Nicht-2xx-Antwort `{"error": {"code", "message", "status", "details"}}`:
/// - 402 (Prepay-Guthaben aufgebraucht): endgültig, `Quota exceeded`, das Konto ist für den Lauf gesperrt;
/// - 401 und 400 mit `API_KEY_INVALID`: Kontoablehnung (AI-020, K4-54), weitere Einträge gehen nicht hinaus;
/// - 429: Rate-Limit, wird nach INTEG-005 wiederholt. Eine Ausgabengrenze kommt mit demselben Status und ist nicht
///   unterscheidbar dokumentiert.
fn classify_error(
    status: StatusCode,
    headers: &HeaderMap,
    body: &Value,
    config: &GeminiConfig,
    latch: &QuotaLatch,
    limiter: Option<&Arc<Limiter>>,
) -> AttemptFailure {
    let code = status.as_u16();
    // K4-102: auch Sperrgrund und Ablehnung (sichtbar in `Debug` und Status) ohne Schlüssel.
    let clean = |text: &str| redact_key(text, config.api_key.expose());
    let message = clean(&error_message(body, status));
    let reason = body
        .pointer("/error/details")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|d| d.get("reason").and_then(Value::as_str));
    let error_code = reason
        .or_else(|| body.pointer("/error/status").and_then(Value::as_str))
        .map(clean);
    if code == 402 {
        latch.trip(QuotaStop {
            http_status: code,
            error_code: error_code.clone(),
            message,
        });
        return quota_failure(code, error_code);
    }
    if code == 401 || (code == 400 && reason == Some(API_KEY_INVALID)) {
        latch.reject(Rejection {
            http_status: code,
            message: message.clone(),
            error_code: error_code.clone(),
        });
    }
    // INTEG-005, Nachtrag 22.12.2026: Kopf und Körper nennen eine Wartezeit → die längere gilt.
    let retry = retry_after(headers, wall_millis(limiter)).max(retry_info(body));
    let failure = if code == 429 {
        rate_limited(retry, code)
    } else {
        http_failure(code, message, retry)
    };
    match error_code {
        Some(code) => failure.with_error_code(code),
        None => failure,
    }
}

/// Wartezeit aus `error.details[]` (`google.rpc.RetryInfo`, Feld `retryDelay`, z. B. `"12.5s"`); nicht lesbar → `None`.
fn retry_info(body: &Value) -> Option<Duration> {
    body.pointer("/error/details")?
        .as_array()?
        .iter()
        .filter(|d| {
            d.get("@type")
                .and_then(Value::as_str)
                .is_some_and(|t| t.ends_with("/google.rpc.RetryInfo"))
        })
        .filter_map(|d| {
            let seconds = d.get("retryDelay")?.as_str()?.trim().strip_suffix('s')?;
            Duration::try_from_secs_f64(seconds.parse().ok()?).ok()
        })
        .max()
}

impl AiProvider for GeminiAdapter {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }

    fn redact(&self, text: &str) -> String {
        crate::keys::redact_key(text, self.config.api_key.expose())
    }

    fn models(&self) -> ProviderFuture<'_, Vec<Model>> {
        Box::pin(async move {
            self.list_models()
                .await
                .map(|models| models.iter().map(|m| self.to_model(m)).collect())
                .map_err(|failure| failure.error)
        })
    }

    fn execute(&self, request: Request) -> ProviderFuture<'_, Response> {
        Box::pin(async move { self.execute_detailed(request).await.result })
    }

    /// Kontoablehnung dieses Laufs (K4-54, KEY-N1).
    fn rejection(&self) -> Option<Rejection> {
        self.latch.rejection()
    }

    /// Ein Versuch ohne Limiter mit den Angaben der Antwort (M4-N01 B11/B12).
    fn execute_detailed(&self, request: Request) -> crate::provider::DetailedFuture<'_> {
        Box::pin(async move {
            let reply = self.send(&request, None).await;
            crate::adapters::shared::detailed_from_reply(reply, request.response_schema.as_ref())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-007
    #[test]
    fn model_ids_cannot_leave_the_path() {
        let config = GeminiConfig::new(ApiKey::new("k")).with_base_url("http://x.test/v1beta/");
        assert_eq!(
            config.method_url("models/gemini-3.5-flash-lite", "generateContent"),
            "http://x.test/v1beta/models/gemini-3.5-flash-lite:generateContent"
        );
        assert_eq!(
            config.method_url("../a?key=1", "generateContent"),
            "http://x.test/v1beta/models/..%2Fa%3Fkey%3D1:generateContent"
        );
    }

    // spec: AI-001
    #[test]
    fn thinking_tokens_count_as_output_and_missing_fields_stay_null() {
        // Zahlen aus dem Beispiel der API-Referenz: 8 + 96 + 412 = 516.
        let usage = usage_from_json(Some(&json!({
            "promptTokenCount": 8, "candidatesTokenCount": 96, "thoughtsTokenCount": 412,
            "totalTokenCount": 516
        })));
        assert_eq!(usage.output_tokens, Some(508));
        assert_eq!(usage.reasoning_tokens, Some(412));
        assert_eq!(usage.cached_input_tokens, None);
        assert_eq!(usage_from_json(None), Usage::default());
    }

    // spec: AI-007
    #[test]
    fn gif_is_not_an_accepted_image_format() {
        assert!(accepts_image("image/png") && accepts_image("IMAGE/JPEG"));
        assert!(!accepts_image("image/gif"));
    }
}
