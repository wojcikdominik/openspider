//! OpenAI-kompatibler Server unter `/compat/…` für eigene Endpunkte (04 INTEG-161, Testfixture). Chat Completions,
//! Embeddings und Modellliste unter jedem Pfad mit passendem Ende (`/models`, `/chat/completions`, `/embeddings`; dazu die
//! ältere Azure-Form `/openai/deployments/<name>/…`).
//!
//! Das Modell bestimmt das Profil: `full` (Schema, Bild, Embedding; `max_completion_tokens` abgelehnt), `full-new` (wie
//! `full`, aber nur `max_completion_tokens`), `json-only`, `text-only`, `embed-only`, `embed-single` (nur ein Text je
//! Request); jeder andere Name verhält sich wie `full`. Szenarien: `redirect-307`, `html-200`, `models-404`, `no-usage`,
//! `fenced-json`, `prose-json`, `echo-secrets`, `embedding-count`, dazu die allgemeinen.
use super::{token_count, AnswerBook};
use axum::{
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

/// Zweiter Host der Weiterleitung; dort darf nichts ankommen.
pub const REDIRECT_TARGET: &str = "http://b.compat.mock.test/compat/v1/chat/completions";

fn error(status: u16, kind: &str, message: &str) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        Json(json!({"error": {"type": kind, "code": kind, "message": message}})),
    )
        .into_response()
}

pub(super) fn respond(
    book: &AnswerBook,
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    input: &Value,
    scenario: &str,
) -> Response {
    match scenario {
        "redirect-307" => {
            return (
                StatusCode::TEMPORARY_REDIRECT,
                [("location", REDIRECT_TARGET)],
                "moved",
            )
                .into_response()
        }
        "html-200" => {
            return (
                [("content-type", "text/html")],
                "<html><body>Gateway</body></html>",
            )
                .into_response()
        }
        // Der Server spiegelt alle Header-Werte im Fehlertext.
        "echo-secrets" => {
            let values: Vec<&str> = headers.values().filter_map(|v| v.to_str().ok()).collect();
            return error(
                400,
                "bad_request",
                &format!("rejected: {}", values.join(" ")),
            );
        }
        "insufficient-quota" => return error(429, "insufficient_quota", "Quota exhausted"),
        _ => {}
    }
    if path.ends_with("/models") {
        return match (method, scenario) {
            (&Method::GET, "models-404") => error(404, "not_found", "Not found"),
            (&Method::GET, _) => {
                let ids = [
                    "full",
                    "full-new",
                    "json-only",
                    "text-only",
                    "embed-only",
                    "embed-single",
                ];
                let data: Vec<Value> = ids
                    .iter()
                    .map(|id| json!({"id": id, "object": "model"}))
                    .collect();
                Json(json!({"object": "list", "data": data})).into_response()
            }
            _ => error(405, "invalid_request_error", "Wrong HTTP method"),
        };
    }
    if method != Method::POST {
        return error(405, "invalid_request_error", "Wrong HTTP method");
    }
    let model = input["model"].as_str().unwrap_or_default();
    if path.ends_with("/embeddings") {
        return embeddings(book, model, input, scenario);
    }
    if path.ends_with("/chat/completions") {
        return chat(book, model, input, scenario);
    }
    error(404, "not_found", "Unknown path")
}

fn embeddings(book: &AnswerBook, model: &str, input: &Value, scenario: &str) -> Response {
    if matches!(model, "json-only" | "text-only") {
        return error(400, "invalid_request_error", "Model has no embeddings");
    }
    let texts = match &input["input"] {
        Value::Array(a) => a.clone(),
        other => vec![other.clone()],
    };
    if model == "embed-single" && texts.len() > 1 {
        return error(400, "invalid_request_error", "Only one input per request");
    }
    let dimensions = input["dimensions"].as_u64().unwrap_or(8) as usize;
    let mut data: Vec<Value> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            json!({"object": "embedding", "index": i,
                   "embedding": book.vector(t.as_str().unwrap_or(""), dimensions)})
        })
        .collect();
    if scenario == "embedding-count" {
        data.pop();
    }
    let mut body = json!({"object": "list", "data": data, "model": model});
    if scenario != "no-usage" {
        let tokens = token_count(input);
        body["usage"] = json!({"prompt_tokens": tokens, "total_tokens": tokens});
    }
    Json(body).into_response()
}

/// Kleinste gültige Antwort zu einem Schema (für „Fähigkeiten prüfen“ und Aufgaben ohne hinterlegte Antwort).
fn sample(schema: &Value) -> Value {
    if let Some(first) = schema["enum"].as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    let kind = match &schema["type"] {
        Value::Array(kinds) => kinds.first().and_then(Value::as_str),
        other => other.as_str(),
    };
    match kind {
        Some("object") => Value::Object(
            schema["properties"]
                .as_object()
                .into_iter()
                .flatten()
                // `abstain: true` hieße „keine Antwort möglich“ (08 AI-034).
                .map(|(k, v)| {
                    let value = if k == "abstain" {
                        json!(false)
                    } else {
                        sample(v)
                    };
                    (k.clone(), value)
                })
                .collect(),
        ),
        Some("array") => {
            let n = schema["minItems"].as_u64().unwrap_or(1).max(1);
            Value::Array((0..n).map(|_| sample(&schema["items"])).collect())
        }
        Some("boolean") => json!(true),
        Some("number" | "integer") => schema.get("minimum").cloned().unwrap_or(json!(1)),
        Some("string") => json!("Mock"),
        _ => Value::Null,
    }
}

/// Schema aus `response_format` oder – Wege `json` und `none` – aus der letzten Zeile der Systemanweisung.
fn requested_schema(input: &Value) -> Option<Value> {
    if let Some(schema) = input.pointer("/response_format/json_schema/schema") {
        return Some(schema.clone());
    }
    let system = input["messages"]
        .as_array()?
        .iter()
        .find(|m| m["role"] == "system")?["content"]
        .as_str()?;
    let value: Value = serde_json::from_str(system.lines().last()?).ok()?;
    value.get("type").is_some().then_some(value)
}

fn chat(book: &AnswerBook, model: &str, input: &Value, scenario: &str) -> Response {
    if matches!(model, "embed-only" | "embed-single") {
        return error(400, "invalid_request_error", "Model has no chat");
    }
    let format = input
        .pointer("/response_format/type")
        .and_then(Value::as_str);
    let rejected = match model {
        "json-only" => format == Some("json_schema"),
        "text-only" => format.is_some(),
        _ => false,
    };
    if rejected {
        return error(
            400,
            "invalid_request_error",
            "response_format is not supported",
        );
    }
    let wrong_limit = if model == "full-new" {
        "max_tokens"
    } else {
        "max_completion_tokens"
    };
    if model.starts_with("full") && input.get(wrong_limit).is_some() {
        return error(
            400,
            "unsupported_parameter",
            &format!("Unsupported parameter: {wrong_limit}"),
        );
    }
    let has_image = input.to_string().contains("\"image_url\"");
    if has_image && matches!(model, "json-only" | "text-only") {
        return error(400, "invalid_request_error", "Model has no image input");
    }
    let schema = requested_schema(input);
    let answer = book.answer(input, "default");
    // Eine hinterlegte Antwort gilt nur, wenn sie zum verlangten Schema gehört.
    let fits = schema.as_ref().is_none_or(|s| {
        s["properties"]
            .as_object()
            .is_none_or(|p| p.keys().all(|k| answer.get(k).is_some()))
    });
    let known = answer != json!({"ok": true}) && fits;
    let mut text = match &schema {
        Some(schema) if !known => sample(schema).to_string(),
        _ if known => answer.to_string(),
        _ if format == Some("json_object") => json!({"ok": true}).to_string(),
        _ if has_image => "Red".to_string(),
        _ => "OK".to_string(),
    };
    match scenario {
        "malformed-json" => text = "{\"unterminated\":".into(),
        "schema-violation" => text = json!({"unexpected": 1}).to_string(),
        "fenced-json" => text = format!("```json\n{text}\n```"),
        "prose-json" => text = format!("Here is the answer: {text}"),
        _ => {}
    }
    let mut message = json!({"role": "assistant", "content": text});
    let mut finish = "stop";
    match scenario {
        "refusal" => {
            message["content"] = Value::Null;
            message["refusal"] = json!("Fixture refusal");
        }
        "refusal-filter-only" => {
            message["content"] = json!("");
            finish = "content_filter";
        }
        "output-limit" => finish = "length",
        _ => {}
    }
    let mut body = json!({
        "id": "chatcmpl_mock", "object": "chat.completion", "model": model,
        "choices": [{"index": 0, "message": message, "finish_reason": finish}],
    });
    if scenario != "no-usage" {
        let tokens = token_count(input);
        body["usage"] =
            json!({"prompt_tokens": tokens, "completion_tokens": 20, "total_tokens": tokens + 20});
    }
    ([("x-request-id", "req_compat_mock")], Json(body)).into_response()
}
