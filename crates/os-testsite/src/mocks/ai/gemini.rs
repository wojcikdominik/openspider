//! Gemini-Mock unter `/gemini/v1beta/…` (08 Konventionen, Nachtrag 21.11.2026; INTEG-019 [M4]): Modellliste,
//! `:generateContent` mit Antwortschema, `:embedContent` und `:batchEmbedContents`.
//!
//! Formen aus der öffentlichen Dokumentation, abgerufen am 22.12.2026:
//! <https://aistudio.google.com/api-reference/models/list-models.md>,
//! <https://aistudio.google.com/api-reference/generate-content/generate-content.md>,
//! <https://aistudio.google.com/api-reference/embeddings/batch-embed-contents.md>,
//! <https://aistudio.google.com/docs/api-errors.md?generate-content=true>.
use super::{q00, AnswerBook};
use axum::{
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

/// `responseId` der Textantworten.
const RESPONSE_ID: &str = "resp_mock_gemini";
/// Stufen von `gemini-3.5-flash-lite` laut Thinking-Leitfaden; andere Modelle prüft der Mock nicht.
const FLASH_LITE_LEVELS: [&str; 4] = ["MINIMAL", "LOW", "MEDIUM", "HIGH"];

/// Fehlerkörper `{"error": {"code", "message", "status", "details"?}}`.
pub(super) fn error(status: u16, message: &str, reason: Option<&str>) -> Response {
    let name = match status {
        400 => "INVALID_ARGUMENT",
        401 => "UNAUTHENTICATED",
        402 | 429 => "RESOURCE_EXHAUSTED",
        403 => "PERMISSION_DENIED",
        404 => "NOT_FOUND",
        503 => "UNAVAILABLE",
        504 => "DEADLINE_EXCEEDED",
        _ => "INTERNAL",
    };
    let mut e = json!({"code": status, "message": message, "status": name});
    if let Some(reason) = reason {
        e["details"] = json!([{
            "@type": "type.googleapis.com/google.rpc.ErrorInfo",
            "reason": reason,
            "domain": "googleapis.com",
            "metadata": {"service": "generativelanguage.googleapis.com"}
        }]);
    }
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(json!({"error": e})),
    )
        .into_response()
}

/// Szenarien mit eigener Gemini-Form; `None` = allgemeine Szenarien.
pub(super) fn scenario(name: &str) -> Option<Response> {
    match name {
        "key-invalid" => Some(error(
            400,
            "API key not valid. Please pass a valid API key.",
            Some("API_KEY_INVALID"),
        )),
        "insufficient-quota" | "402-prepay" => {
            Some(error(402, "Prepay credits are depleted", None))
        }
        _ => None,
    }
}

pub(super) fn models() -> Value {
    json!({"models": [
        {"name": "models/gemini-3.5-flash-lite", "baseModelId": "gemini-3.5-flash-lite", "version": "001",
         "displayName": "Mock Flash-Lite", "inputTokenLimit": 1048576, "outputTokenLimit": 65536,
         "supportedGenerationMethods": ["generateContent"], "thinking": true},
        {"name": "models/mock-gemini", "baseModelId": "mock-gemini", "version": "001",
         "displayName": "Mock ohne Katalogeintrag", "inputTokenLimit": 32768, "outputTokenLimit": 4000,
         "supportedGenerationMethods": ["generateContent"]},
        {"name": "models/gemini-embedding-001", "baseModelId": "gemini-embedding-001", "version": "001",
         "displayName": "Mock Embedding", "inputTokenLimit": 2048, "outputTokenLimit": 1,
         "supportedGenerationMethods": ["embedContent"]},
        {"name": "models/mock-live", "baseModelId": "mock-live", "version": "001",
         "displayName": "Mock Live", "supportedGenerationMethods": ["bidiGenerateContent"]}
    ]})
}

/// Zählregel des Mocks: ⌈Zeichen aller Textteile / 4⌉ + 85 je Bild.
fn token_count(contents: &[&Value]) -> u64 {
    let (mut chars, mut images) = (0usize, 0u64);
    for content in contents {
        for part in content["parts"].as_array().into_iter().flatten() {
            chars += part["text"].as_str().map_or(0, |t| t.chars().count());
            images += u64::from(part.get("inlineData").is_some());
        }
    }
    u64::try_from(chars.div_ceil(4)).unwrap_or(u64::MAX) + 85 * images
}

/// Antwort außerhalb der Fehlerszenarien.
pub(super) fn respond(
    book: &AnswerBook,
    method: &Method,
    path: &str,
    input: &Value,
    scenario: &str,
) -> Response {
    if path == "/v1beta/models" {
        return if method == Method::GET {
            let body = if scenario == "empty" {
                json!({})
            } else {
                models()
            };
            Json(body).into_response()
        } else {
            error(405, "Wrong HTTP method", None)
        };
    }
    let Some((model, action)) = path
        .strip_prefix("/v1beta/models/")
        .and_then(|rest| rest.split_once(':'))
    else {
        return error(404, "Unknown AI endpoint", None);
    };
    if method != Method::POST {
        return error(405, "Wrong HTTP method", None);
    }
    match action {
        "generateContent" => generate(book, model, input, scenario),
        "embedContent" => match vector(book, model, input) {
            Ok(values) => Json(json!({
                "embedding": {"values": values},
                "usageMetadata": {"promptTokenCount": token_count(&[&input["content"]])}
            }))
            .into_response(),
            Err(message) => error(400, &message, None),
        },
        "batchEmbedContents" => batch_embed(book, model, input),
        _ => error(404, "Unknown AI endpoint", None),
    }
}

fn generate(book: &AnswerBook, model: &str, input: &Value, scenario: &str) -> Response {
    let config = &input["generationConfig"];
    let contents = input["contents"].as_array().cloned().unwrap_or_default();
    if contents.is_empty() {
        return error(400, "contents is not specified", None);
    }
    let level = config.pointer("/thinkingConfig/thinkingLevel");
    if model == "gemini-3.5-flash-lite"
        && level.is_some_and(|l| !l.as_str().is_some_and(|l| FLASH_LITE_LEVELS.contains(&l)))
    {
        return error(400, "Thinking level is not supported for this model.", None);
    }
    let mut counted: Vec<&Value> = contents.iter().collect();
    counted.push(&input["systemInstruction"]);
    let prompt = token_count(&counted);
    let usage = |candidates: Option<u64>, thoughts: u64| {
        let mut usage = json!({"promptTokenCount": prompt,
            "totalTokenCount": prompt + candidates.unwrap_or(0) + thoughts});
        if let Some(c) = candidates {
            usage["candidatesTokenCount"] = json!(c);
        }
        if thoughts > 0 {
            usage["thoughtsTokenCount"] = json!(thoughts);
        }
        usage
    };
    let reply = |candidate: Value, usage: Value| {
        let mut body =
            json!({"candidates": [candidate], "modelVersion": model, "responseId": RESPONSE_ID});
        if scenario != "missing-usage" {
            body["usageMetadata"] = usage;
        }
        Json(body).into_response()
    };
    match scenario {
        "empty" => return Json(json!({"candidates": []})).into_response(),
        // Verweigerung der Eingabe: keine Kandidaten.
        "refusal" => {
            return Json(json!({
                "promptFeedback": {"blockReason": "SAFETY"},
                "usageMetadata": usage(None, 0), "modelVersion": model, "responseId": RESPONSE_ID
            }))
            .into_response()
        }
        // Verweigerung der Ausgabe.
        "refusal-finish" => {
            return reply(
                json!({"index": 0, "finishReason": "PROHIBITED_CONTENT"}),
                usage(None, 0),
            )
        }
        "finish-other" => {
            return reply(json!({"index": 0, "finishReason": "OTHER"}), usage(None, 0))
        }
        _ => {}
    }
    let output = if scenario == "schema-violation" {
        json!({"unexpected": ["not the requested schema"]}).to_string()
    } else {
        book.answer(input, "default").to_string()
    };
    let answer_tokens = u64::try_from(output.chars().count().div_ceil(4)).unwrap_or(u64::MAX);
    let thoughts = q00::reasoning_tokens(scenario);
    let limit = config["maxOutputTokens"].as_u64();
    if let Some(abort) = q00::abort(scenario, limit, answer_tokens, thoughts) {
        let rest = abort.limit - abort.reasoning;
        let parts = if rest > 0 {
            json!([{"text": q00::truncate(&output, rest)}])
        } else {
            json!([])
        };
        return reply(
            json!({"index": 0, "content": {"role": "model", "parts": parts}, "finishReason": "MAX_TOKENS"}),
            usage((rest > 0).then_some(rest), abort.reasoning),
        );
    }
    let mut parts = Vec::new();
    if thoughts > 0 {
        parts.push(json!({"text": q00::REASONING_TEXT, "thought": true}));
    }
    let mut text = json!({"text": output});
    if thoughts > 0 {
        text["thoughtSignature"] = json!(q00::SIGNATURE);
    }
    parts.push(text);
    reply(
        json!({"index": 0, "content": {"role": "model", "parts": parts}, "finishReason": "STOP"}),
        usage(Some(answer_tokens), thoughts),
    )
}

/// Vektor eines `EmbedContentRequest`.
fn vector(book: &AnswerBook, model: &str, request: &Value) -> Result<Vec<f64>, String> {
    if let Some(named) = request["model"].as_str() {
        if named != format!("models/{model}") {
            return Err("The model in each request must match the model in the path".into());
        }
    }
    let dims = request
        .pointer("/embedContentConfig/outputDimensionality")
        .map_or(Some(3072), Value::as_u64)
        .filter(|d| (128..=3072).contains(d))
        .ok_or("Invalid outputDimensionality")?;
    let text: String = request["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["text"].as_str())
        .collect();
    if text.is_empty() {
        return Err("content is empty".into());
    }
    Ok(book.vector(&text, usize::try_from(dims).unwrap_or(3072)))
}

fn batch_embed(book: &AnswerBook, model: &str, input: &Value) -> Response {
    let requests = input["requests"].as_array().cloned().unwrap_or_default();
    if requests.is_empty() {
        return error(400, "requests is empty", None);
    }
    let vectors: Result<Vec<_>, _> = requests.iter().map(|r| vector(book, model, r)).collect();
    match vectors {
        Ok(vectors) => {
            let contents: Vec<&Value> = requests.iter().map(|r| &r["content"]).collect();
            // Die echte API lässt gekürzte Vektoren unnormiert (gemini-embedding-001): Faktor 2 deckt die Normierung auf.
            Json(json!({
                "embeddings": vectors.iter()
                    .map(|v| json!({"values": v.iter().map(|x| x * 2.0).collect::<Vec<_>>()}))
                    .collect::<Vec<_>>(),
                "usageMetadata": {"promptTokenCount": token_count(&contents)}
            }))
            .into_response()
        }
        Err(message) => error(400, &message, None),
    }
}
