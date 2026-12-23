//! Gemeinsame Bausteine der HTTP-Adapter (Anthropic, OpenRouter, OpenAI, Ollama, Embeddings): geheimer Schlüssel,
//! Antwort eines Versuchs, Kontingent-Sperre je Lauf, Bildkodierung und Hilfen für Fehlerantworten.
//!
//! Lag bis M4-N01 (Auflage B5) unter `adapters::anthropic::shared`; dieser Pfad bleibt als Wiederexport bestehen.
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::HeaderMap;
use serde_json::Value;

use crate::limits::{parse_retry_after, AttemptFailure, Limiter};
use crate::provider::{Input, ProviderError, Response, Usage};
use crate::schema::{RawAnswer, ResponseSchema};

/// API-Schlüssel eines Anbieters. `Debug` und `Display` zeigen ihn nie (AI-002: der Schlüssel erscheint in keinem
/// Log von OpenSpider).
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Übernimmt den Schlüssel (aus dem Schlüsselbund, AI-009).
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// Der Schlüssel für den Request-Header.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// Antwort eines einzelnen Versuchs (ein HTTP-Request) im gemeinsamen Format (AI-001) mit den Angaben, die das
/// gemeinsame [`Response`] nicht trägt (Rohantwort für die Schema-Validierung, Refusal-Grund, Stoppgrund).
#[derive(Debug, Clone, PartialEq)]
pub struct AdapterReply {
    /// Rohantwort für [`crate::schema::run_with_repair`]: bei Schema-Aufgaben `Json` bzw. `Unparsable`, sonst `Text`;
    /// `Refusal` ohne Parse-Versuch.
    pub raw: RawAnswer,
    /// Einheitliche Tokenzahlen; fehlende Felder des Anbieters bleiben `None` (AI-001).
    pub usage: Usage,
    /// Spalte `<Q> Refusal Reason` (AI-038): Kategorie bzw. Text des Anbieters.
    pub refusal_reason: Option<String>,
    /// Stoppgrund des Anbieters (`stop_reason` bzw. `finish_reason`).
    pub stop_reason: Option<String>,
    /// Anbieter-Request-ID (Antwort-ID bzw. Header).
    pub provider_request_id: Option<String>,
    /// HTTP-Status der Antwort.
    pub http_status: u16,
    /// Laufzeit des Requests.
    pub duration_ms: u64,
    /// Ob die Aufgabe ein Antwortschema hatte.
    pub structured: bool,
    /// Abbruch an der Ausgabegrenze (AI-020, Nachtrag Q00-H1) mit dem Grund des Anbieters (`max_tokens` bzw.
    /// `length`); dann ist [`AdapterReply::raw`] nie ein Teilergebnis. Siehe [`AdapterReply::for_repair`].
    pub output_limit: Option<String>,
    /// Vom Anbieter gemeldete Ist-Kosten (OpenRouter `usage.cost`, Nachtrag Q00-M3); bei anderen Anbietern `None`.
    pub reported_cost: Option<ReportedCost>,
}

/// Gemeldete Ist-Kosten einer Antwort (AI-005, Nachtrag Q00-M3), auf µUSD kaufmännisch gerundet. Ob sie als
/// `Price Source = reported` verbucht werden, entscheidet die Kostenseite (M4-K10) mit [`ReportedCost::usable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedCost {
    /// `usage.cost`; `None`, wenn das Feld fehlt, keine Zahl oder negativ ist.
    pub cost_micro_usd: Option<u64>,
    /// `usage.cost_details.upstream_inference_cost`.
    pub upstream_inference_cost_micro_usd: Option<u64>,
    /// `usage.is_byok`.
    pub is_byok: Option<bool>,
}

impl ReportedCost {
    /// Der verwertbare Betrag: `usage.cost` als nichtnegative Zahl und `is_byok` nicht `true` (sonst lokale Rechnung,
    /// `Price Source = api`).
    pub fn usable(&self) -> Option<u64> {
        if self.is_byok == Some(true) {
            None
        } else {
            self.cost_micro_usd
        }
    }
}

/// Abbruch an der Ausgabegrenze (AI-002, AI-005, AI-006, Nachtrag Q00-H1): eigene Antwortklasse des Adapters. Kein
/// Teilergebnis, kein Reparaturversuch (AI-021), keine Wiederholung; die gemeldeten Tokens werden verbucht. Status
/// `Error: Output limit reached` (M4-K10, freigegeben 26.11.2026), `HTTP Status` und `Error Code` wie im Nachtrag zu
/// AI-014.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputLimitReached {
    /// Grund des Anbieters für die Protokollspalte `Error Code` (`max_tokens`, `max_output_tokens`, `length`).
    pub reason: String,
    /// Gemeldete Tokens (verbucht, `Output Tokens` = gesendete Grenze).
    pub usage: Usage,
    pub provider_request_id: Option<String>,
    /// `HTTP Status` (200).
    pub http_status: u16,
    pub duration_ms: u64,
    /// Gemeldete Ist-Kosten (OpenRouter).
    pub reported_cost: Option<ReportedCost>,
}

impl OutputLimitReached {
    /// Fehlerklasse `Error: Output limit reached` (nicht wiederholbar, AI-020 Nachtrag Q00-H1).
    pub fn provider_error(&self) -> ProviderError {
        ProviderError::output_limit(self.reason.clone())
    }

    /// Fehler eines Versuchs mit `HTTP Status` und `Error Code` = Grund des Anbieters.
    pub fn attempt_failure(&self) -> AttemptFailure {
        let mut failure = AttemptFailure::from(self.provider_error()).with_error_code(&self.reason);
        failure.http_status = Some(self.http_status);
        failure.with_request_id(self.provider_request_id.clone())
    }
}

impl AdapterReply {
    /// Ob die Antwort eine Verweigerung ist.
    pub fn is_refusal(&self) -> bool {
        matches!(self.raw, RawAnswer::Refusal)
    }

    /// Ob die Antwort an der Ausgabegrenze abbrach.
    pub fn is_output_limit(&self) -> bool {
        self.output_limit.is_some()
    }

    /// Schritt für [`crate::schema::run_with_repair`]: `Ok((Rohantwort, Antwort))`, außer bei einem Abbruch an der
    /// Ausgabegrenze – dann `Err`; der Eintrag endet ohne Reparaturversuch (AI-021, Nachtrag Q00-H1).
    pub fn for_repair(self) -> Result<(RawAnswer, AdapterReply), Box<OutputLimitReached>> {
        match self.output_limit {
            Some(reason) => Err(Box::new(OutputLimitReached {
                reason,
                usage: self.usage,
                provider_request_id: self.provider_request_id,
                http_status: self.http_status,
                duration_ms: self.duration_ms,
                reported_cost: self.reported_cost,
            })),
            None => Ok((self.raw.clone(), self)),
        }
    }

    /// Gemeinsames Ergebnis (AI-001). Mit `schema` wird die Antwort lokal validiert (AI-021, ohne Reparatur);
    /// nicht lesbare oder schemawidrige Antworten ergeben `Error: Invalid output`.
    pub fn into_response(self, schema: Option<&Value>) -> Result<Response, ProviderError> {
        if let Err(limit) = self.clone().for_repair() {
            return Err(limit.provider_error());
        }
        let content = match self.raw {
            RawAnswer::Refusal => None,
            RawAnswer::Json(value) => Some(value),
            RawAnswer::Text(text) if self.structured => Some(
                serde_json::from_str::<Value>(text.trim())
                    .map_err(|_| ProviderError::InvalidOutput)?,
            ),
            RawAnswer::Text(text) => Some(Value::String(crate::schema::normalize_text(&text))),
            RawAnswer::Unparsable { .. } => return Err(ProviderError::InvalidOutput),
        };
        let content = match (content, schema) {
            (Some(value), Some(schema)) => {
                let value = crate::schema::normalize_value(value);
                let checker = ResponseSchema::new(schema.clone())
                    .map_err(|_| ProviderError::InvalidOutput)?;
                checker
                    .validate(&value)
                    .map_err(|_| ProviderError::InvalidOutput)?;
                Some(value)
            }
            (content, _) => content,
        };
        Ok(Response {
            refusal: content.is_none(),
            content,
            usage: self.usage,
            provider_request_id: self.provider_request_id,
            duration_ms: self.duration_ms,
        })
    }
}

/// Ergebnis eines einzelnen Versuchs für [`crate::provider::AiProvider::execute_detailed`] (M4-N01 B11/B12): die
/// Antwort im gemeinsamen Format plus gemeldete Tokens, Request-ID, HTTP-Status und Refusal-Text – auch dann, wenn die
/// Antwort an der Ausgabegrenze abbrach (dann `Err(OutputLimitReached)` mit den gemeldeten Tokens in den Angaben).
pub(crate) fn detailed_from_reply(
    reply: Result<AdapterReply, AttemptFailure>,
    schema: Option<&Value>,
) -> crate::provider::DetailedResult {
    use crate::provider::{DetailedResult, ExecutionDetails};
    match reply {
        Ok(reply) => {
            let details = ExecutionDetails {
                usage: Some(reply.usage.clone()),
                provider_request_id: reply.provider_request_id.clone(),
                refusal_reason: reply
                    .is_refusal()
                    .then(|| reply.refusal_reason.clone())
                    .flatten(),
                http_status: Some(reply.http_status),
                retry_after: None,
                retry_at: None,
            };
            DetailedResult {
                result: reply.into_response(schema),
                details,
            }
        }
        Err(failure) => DetailedResult {
            details: ExecutionDetails::from_failure(&failure),
            result: Err(failure.error),
        },
    }
}

/// Grund, aus dem ein Anbieter für den Rest des Laufs gesperrt ist (endgültige Kontingent- oder Ausgabengrenze).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaStop {
    /// HTTP-Status der auslösenden Antwort.
    pub http_status: u16,
    /// Fehlercode für die Protokollspalte `Error Code` (z. B. `enforced_spend_limit_reached`, `openrouter_credits`).
    pub error_code: Option<String>,
    /// Meldung des Anbieters.
    pub message: String,
}

/// Kontoablehnung eines Anbieters in einem KI-Lauf (Klärung K4-54, Vorschlag (a); Fix `fix/ai-key-echo`): Der Anbieter
/// hat den Schlüssel mit HTTP 401 abgelehnt. Der Adapter merkt sich die Ablehnung nur; der Laufrahmen
/// (`decisions::exec`) sendet danach für diesen Anbieter keinen Request mehr und gibt weiteren Einträgen im selben Lauf
/// den Status derselben Antwort (`Error: 401 <Meldung>`, AI-020). `message` ist bereits nach K4-102 maskiert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// HTTP-Status der auslösenden Antwort (401).
    pub http_status: u16,
    /// Meldung des Anbieters ohne Schlüssel ([`crate::keys::redact_key`]).
    pub message: String,
    /// Fehlercode der Antwort für die Protokollspalte `Error Code`.
    pub error_code: Option<String>,
}

impl Rejection {
    /// HTTP-Status, die als Kontoablehnung gelten (engste Lesart von K4-54 (a): nur 401; 403 offen, Bericht).
    pub const STATUSES: [u16; 1] = [401];

    /// Kontoablehnung aus einem endgültigen Fehler einer Antwort (`ProviderError::Http` mit Status aus
    /// [`Rejection::STATUSES`]), sonst `None`.
    pub(crate) fn from_failure(failure: &AttemptFailure) -> Option<Self> {
        match &failure.error {
            ProviderError::Http { status, message } if Self::STATUSES.contains(status) => {
                Some(Self {
                    http_status: *status,
                    message: super::echo::shorten(message),
                    error_code: failure.error_code.clone(),
                })
            }
            _ => None,
        }
    }

    /// Status der Einträge (AI-020, Zeile `Error: <HTTP-Code> <Meldung>`).
    pub fn status(&self) -> os_model::ai::AiStatus {
        os_model::ai::AiStatus::HttpError {
            code: self.http_status,
            message: self.message.clone(),
        }
    }
}

#[derive(Debug, Default)]
struct LatchState {
    quota: Option<QuotaStop>,
    rejection: Option<Rejection>,
}

/// Sperren eines Adapters für einen Lauf. **Kontingent** (AI-002, AI-005, AI-020): Nach einer endgültigen
/// Kontingentantwort erhalten alle weiteren Einträge dieses Anbieters `Quota exceeded`, ohne dass ein weiterer Request
/// hinausgeht. Bei n gleichzeitigen Anfragen können höchstens die n bereits gesendeten Requests noch ankommen.
/// **Kontoablehnung** (K4-54 (a), [`Rejection`]): nur gemerkt; ob weiter gesendet wird, entscheidet der Laufrahmen.
#[derive(Debug, Default, Clone)]
pub struct QuotaLatch(Arc<Mutex<LatchState>>);

impl QuotaLatch {
    fn state(&self) -> std::sync::MutexGuard<'_, LatchState> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Sperrt den Anbieter; ein früherer Grund bleibt erhalten.
    pub fn trip(&self, stop: QuotaStop) {
        self.state().quota.get_or_insert(stop);
    }

    /// Der Sperrgrund (Kontingent), falls gesperrt.
    pub fn stop(&self) -> Option<QuotaStop> {
        self.state().quota.clone()
    }

    /// Ob wegen Kontingent gesperrt.
    pub fn is_tripped(&self) -> bool {
        self.stop().is_some()
    }

    /// Hebt beide Sperren auf (neuer Lauf, z. B. nach Aufladen des Guthabens bzw. neuem Schlüssel).
    pub fn reset(&self) {
        *self.state() = LatchState::default();
    }

    /// Die Kontoablehnung dieses Laufs (K4-54 (a)), falls eingetreten.
    pub fn rejection(&self) -> Option<Rejection> {
        self.state().rejection.clone()
    }

    /// Merkt eine Kontoablehnung aus dem Fehler einer Antwort; eine frühere bleibt erhalten.
    pub(crate) fn observe(&self, failure: &AttemptFailure) {
        if let Some(rejection) = Rejection::from_failure(failure) {
            self.state().rejection.get_or_insert(rejection);
        }
    }

    /// Fehler eines nicht gesendeten Eintrags: `Quota exceeded` ohne HTTP-Status (es ging kein Request hinaus).
    pub(crate) fn blocked_failure(&self) -> Option<AttemptFailure> {
        self.stop().map(|stop| {
            let failure = AttemptFailure::from(ProviderError::QuotaExceeded);
            match stop.error_code {
                Some(code) => failure.with_error_code(code),
                None => failure,
            }
        })
    }
}

/// KEY-N5: Endpunkt-URL als Kennung (Cache-Schlüssel, Protokoll, Ausgaben) ohne Benutzerinfo: `http://user:pass@host/x`
/// → `http://host/x`. Ohne Benutzerinfo unverändert (bestehende Cache-Schlüssel bleiben gleich). Für die Verbindung gilt
/// weiter die volle URL.
pub fn strip_userinfo(url: &str) -> String {
    let Some(start) = url.find("://").map(|i| i + 3) else {
        return url.to_string();
    };
    let rest = &url[start..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{}{}", &url[..start], &rest[at + 1..]),
        None => url.to_string(),
    }
}

/// KEY-N3 (Entscheidung des Orchestrators 01.12.2026): Einträge einer Modellliste, deren ID den gesendeten Schlüssel
/// oder ein Teilstück ab 8 Zeichen enthält (dieselbe Erkennung wie [`crate::keys::redact_key`], auch URL-kodiert), werden
/// verworfen – Modell-IDs werden nie maskiert, weil Routing, Preis und Cache an ihnen hängen. Anzeigenamen (`name`) laufen
/// durch `redact_key`. Eine Diagnosenotiz ohne Schlüssel meldet die Zahl der verworfenen Einträge.
pub(crate) fn screen_models<T>(
    provider: &str,
    key: &str,
    models: Vec<T>,
    id: impl Fn(&T) -> &str,
    name: impl Fn(&mut T) -> Option<&mut String>,
) -> Vec<T> {
    let before = models.len();
    let mut kept: Vec<T> = models
        .into_iter()
        .filter(|m| crate::keys::redact_key(id(m), key) == id(m))
        .collect();
    for m in &mut kept {
        if let Some(n) = name(m) {
            *n = crate::keys::redact_key(n, key);
        }
    }
    let dropped = before - kept.len();
    if dropped > 0 {
        crate::run::note(format!(
            "Modellliste {provider}: {dropped} Eintrag/Einträge verworfen (Modell-ID enthält den API-Schlüssel)"
        ));
    }
    kept
}

/// K4-102: Anbietertext eines Fehlers ohne Schlüssel ([`crate::keys::redact_key`]) – Meldung, Grund, Transporttext.
pub(crate) fn redact_error(error: ProviderError, key: &str) -> ProviderError {
    let r = |text: String| crate::keys::redact_key(&text, key);
    match error {
        ProviderError::Http { status, message } => ProviderError::Http {
            status,
            message: r(message),
        },
        ProviderError::Transport { message } => ProviderError::Transport {
            message: r(message),
        },
        ProviderError::OutputLimitReached { reason } => {
            ProviderError::OutputLimitReached { reason: r(reason) }
        }
        other => other,
    }
}

/// K4-102: Fehler eines Versuchs ohne Schlüssel – Fehlerklasse, `Error Code` und Anbieter-Request-ID.
pub(crate) fn redact_failure(mut failure: AttemptFailure, key: &str) -> AttemptFailure {
    failure.error = redact_error(failure.error, key);
    failure.error_code = failure.error_code.map(|c| crate::keys::redact_key(&c, key));
    failure.provider_request_id = failure
        .provider_request_id
        .map(|c| crate::keys::redact_key(&c, key));
    failure
}

/// K4-102: Antwort eines Versuchs ohne Schlüssel in den Begleittexten (Refusal-Grund, Stoppgrund, Request-ID,
/// Parse-Fehler) und – ganze Vorkommen – im Antworttext selbst, bevor er geprüft, gespeichert oder angezeigt wird
/// (AI-009).
pub(crate) fn redact_reply(mut reply: AdapterReply, key: &str) -> AdapterReply {
    let r = |text: Option<String>| text.map(|t| crate::keys::redact_key(&t, key));
    reply.refusal_reason = r(reply.refusal_reason);
    reply.stop_reason = r(reply.stop_reason);
    reply.provider_request_id = r(reply.provider_request_id);
    reply.output_limit = r(reply.output_limit);
    reply.raw = match reply.raw {
        RawAnswer::Unparsable { detail } => RawAnswer::Unparsable {
            detail: crate::keys::redact_key(&detail, key),
        },
        RawAnswer::Json(value) => RawAnswer::Json(crate::keys::redact_json(value, key)),
        RawAnswer::Text(text) => RawAnswer::Text(crate::keys::redact_content(&text, key)),
        RawAnswer::Refusal => RawAnswer::Refusal,
    };
    reply
}

/// K4-102: Ergebnis eines Versuchs ohne Schlüssel ([`redact_reply`], [`redact_failure`]).
pub(crate) fn redact_attempt(
    result: Result<AdapterReply, AttemptFailure>,
    key: &str,
) -> Result<AdapterReply, AttemptFailure> {
    result
        .map(|reply| redact_reply(reply, key))
        .map_err(|failure| redact_failure(failure, key))
}

/// Endgültiger Kontingentfehler einer Antwort: Fehlerklasse `Quota exceeded` mit HTTP-Status und Fehlercode.
pub(crate) fn quota_failure(http_status: u16, error_code: Option<String>) -> AttemptFailure {
    let mut failure = AttemptFailure::from(ProviderError::QuotaExceeded);
    failure.http_status = Some(http_status);
    match error_code {
        Some(code) => failure.with_error_code(code),
        None => failure,
    }
}

/// Fehler „vorübergehend gedrosselt“ mit optionalem `Retry-After` (INTEG-005).
pub(crate) fn rate_limited(retry_after: Option<Duration>, http_status: u16) -> AttemptFailure {
    let mut failure = AttemptFailure::from(ProviderError::RateLimited {
        retry_after_seconds: retry_after.map(|d| d.as_secs() + u64::from(d.subsec_nanos() > 0)),
    });
    failure.retry_after = retry_after;
    failure.http_status = Some(http_status);
    failure
}

/// Sonstiger HTTP-Fehler (`Error: <HTTP-Code> <Meldung>`); 429/5xx werden vom Limiter wiederholt. Eine 3xx-Antwort ist
/// endgültig und trägt statt des Antworttextes [`crate::http::REDIRECT_MESSAGE`] (INTEG-161).
pub(crate) fn http_failure(
    http_status: u16,
    message: String,
    retry_after: Option<Duration>,
) -> AttemptFailure {
    let message = if (300..400).contains(&http_status) {
        crate::http::REDIRECT_MESSAGE.to_string()
    } else {
        message
    };
    let mut failure = AttemptFailure::from(ProviderError::Http {
        status: http_status,
        message,
    });
    failure.retry_after = retry_after;
    failure
}

/// `Retry-After` einer Antwort (Sekunden oder HTTP-Datum).
pub(crate) fn retry_after(headers: &HeaderMap, now_unix_millis: i64) -> Option<Duration> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| parse_retry_after(v, now_unix_millis))
}

/// Wanduhrzeit für `Retry-After`: die Uhr des Limiters, sonst die Systemuhr.
pub(crate) fn wall_millis(limiter: Option<&Arc<Limiter>>) -> i64 {
    match limiter {
        Some(limiter) => limiter.clock().wall_unix_millis(),
        None => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or(0),
    }
}

/// Meldung eines Fehlerkörpers (`error.message`), sonst der kanonische Grund des Status.
pub(crate) fn error_message(body: &Value, status: reqwest::StatusCode) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| status.canonical_reason().unwrap_or("").to_string())
}

/// Liest eine Zahl aus JSON (`null` bzw. fehlend → `None`, nicht 0; AI-001).
pub(crate) fn opt_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64)
}

/// Bildformat aus den ersten Bytes (Signatur). Unterstützt sind PNG, JPEG, WebP und GIF (AI-002); andere Formate
/// (z. B. SVG) ergeben `None` (`Skipped (unsupported format)`).
pub fn sniff_image_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

/// Standard-Base64 (RFC 4648, mit Auffüllung).
pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Bildeingabe aus Dateibytes: Format aus der Signatur, Inhalt als Base64 (AI-002). `None` bei nicht unterstütztem
/// Format.
pub fn image_input(bytes: &[u8]) -> Option<Input> {
    sniff_image_media_type(bytes).map(|media_type| Input::Image {
        media_type: media_type.to_string(),
        base64: base64_encode(bytes),
    })
}

/// Millisekunden seit `start`.
pub(crate) fn elapsed_ms(start: std::time::Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Rohantwort aus dem Antworttext: bei Schema-Aufgaben JSON (bzw. `Unparsable` mit Grund), sonst Text. Ein Abbruch an
/// der Ausgabegrenze (`output_limit` = Grund des Anbieters) ergibt bei jeder Aufgabe `Unparsable`: Ein Teilergebnis
/// wird nie übernommen (AI-002, AI-005, AI-006, Nachtrag Q00-H1).
pub(crate) fn raw_from_text(
    text: String,
    structured: bool,
    output_limit: Option<&str>,
) -> RawAnswer {
    if let Some(reason) = output_limit {
        return RawAnswer::Unparsable {
            detail: format!("output limit reached ({reason})"),
        };
    }
    if !structured {
        return RawAnswer::Text(text);
    }
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(value) => RawAnswer::Json(value),
        Err(error) => RawAnswer::Unparsable {
            detail: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-009
    // Anthropic und OpenRouter: Die Meldung der Schemaprüfung zitiert die Antwort; der Schlüssel darin ist geschwärzt.
    #[test]
    fn an_echoed_key_is_masked_before_the_schema_check_quotes_the_answer() {
        const KEY: &str = "sk-TEST-invented-Zq8Lm4Wx3Vb7";
        let schema = crate::schema::ResponseSchema::new(serde_json::json!({
            "type": "object", "properties": {"ok": {"type": "boolean"}},
            "required": ["ok"], "additionalProperties": false
        }))
        .unwrap();
        let reply = |raw| AdapterReply {
            raw,
            usage: Usage::default(),
            refusal_reason: None,
            stop_reason: None,
            provider_request_id: None,
            http_status: 200,
            duration_ms: 0,
            structured: true,
            output_limit: None,
            reported_cost: None,
        };
        for body in [
            serde_json::json!({"ok": KEY}),
            serde_json::json!({ KEY: [KEY] }),
        ] {
            let RawAnswer::Json(value) = redact_reply(reply(RawAnswer::Json(body)), KEY).raw else {
                panic!("JSON bleibt JSON");
            };
            let message = schema.validate(&value).unwrap_err().join("; ");
            assert!(message.contains("••••••••"), "zitiert die Antwort");
            assert!(!message.contains(KEY));
        }
        let text = redact_reply(reply(RawAnswer::Text(format!("a {KEY} b"))), KEY).raw;
        assert_eq!(text, RawAnswer::Text("a ••••••••3Vb7 b".into()));
    }

    #[test]
    fn base64_matches_rfc_4648_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(input.as_bytes()), expected);
        }
    }

    #[test]
    fn api_key_never_prints() {
        let key = ApiKey::new("sk-ant-TEST-AI-002");
        assert_eq!(format!("{key:?}"), "ApiKey(***)");
        assert_eq!(format!("{key}"), "***");
    }
}
