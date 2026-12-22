//! Eigener Testserver der unabhängigen Abnahme G01 (Gemini, 08 AI-007). Er teilt nichts mit dem ai-mock.
//!
//! Form der Anfragen und Antworten nach der öffentlichen Dokumentation der Gemini API, gelesen am 22.12.2026
//! (`ai.google.dev/gemini-api/docs/…` und `ai.google.dev/api/…` leiten auf `aistudio.google.com` weiter):
//! - `…/api-reference/generate-content`: Pfad `POST /v1beta/models/{model}:generateContent`, `inlineData` mit `mimeType`
//!   und `data`, `promptFeedback.blockReason`, Werte von `finishReason`, `usageMetadata` (`promptTokenCount` enthält die
//!   gecachten Tokens, `totalTokenCount` zählt `thoughtsTokenCount` neben `candidatesTokenCount`), Feld `store`
//! - `…/docs/thinking.md?generate-content=true`: `generationConfig.thinkingConfig.thinkingLevel`, abgerechnet wird die
//!   Summe aus Ausgabe- und Thinking-Tokens, Gedanken sind Teile mit `thought: true`
//! - `…/docs/structured-output.md?generate-content=true`: `generationConfig.responseFormat.text.{mimeType,schema}`
//! - `…/docs/image-understanding.md?generate-content=true`: PNG, JPEG, WebP, HEIC, HEIF (kein GIF)
//! - `…/docs/embeddings.md?generate-content=true` und `…/api-reference/embeddings`: `:batchEmbedContents` mit
//!   `requests[].{model,content,embedContentConfig}`; mehrere Teile in einem `content` ergeben einen gemeinsamen Vektor;
//!   `gemini-embedding-001` liefert gekürzte Vektoren nicht normiert
//! - `…/api-reference/models/list-models`: `pageSize` (höchstens 1000), `pageToken`, `nextPageToken`
//! - `…/docs/api-errors.md?generate-content=true`: Fehlerkörper `{"error": {code, message, status, details}}`, HTTP 400
//!   mit `ErrorInfo.reason = API_KEY_INVALID`, 402 `RESOURCE_EXHAUSTED` (Guthaben leer, nicht wiederholen), 429, 5xx
//! - `google/rpc/error_details.proto` (github.com/googleapis/googleapis): `RetryInfo.retryDelay`
//!
//! Nicht belegt (Bericht): `usageMetadata` in der Antwort von `batchEmbedContents`, `Retry-After`-Header der Gemini API.
//!
//! Nur Loopback, nur Testwerte. Wird per `#[path]` auch von os-app und os-cli eingebunden.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Testschlüssel; `+`, `/` und `=` sehen URL-kodiert anders aus.
pub const KEY: &str = "TEST-g01-gemini+Zq8/Lm=Wx3_Vb7.Tn2~Hk9Jp4Rs6Qd1";

/// Eine empfangene Anfrage.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    /// Pfad samt Query, wie gesendet.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Seen {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("")
    }
    pub fn query(&self, name: &str) -> Option<&str> {
        self.target
            .split_once('?')?
            .1
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v)
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
    /// Antwortschema der Anfrage in einer der dokumentierten Formen.
    pub fn schema(&self) -> Option<Value> {
        let config = &self.json()["generationConfig"];
        let text = &config["responseFormat"]["text"];
        if text["mimeType"] == "APPLICATION_JSON" && text["schema"].is_object() {
            return Some(text["schema"].clone());
        }
        (config["responseMimeType"] == "application/json"
            && config["responseJsonSchema"].is_object())
        .then(|| config["responseJsonSchema"].clone())
    }
}

/// Eine Antwort.
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    pub fn new(status: u16, body: Value) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.to_string(),
        }
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

type Handler = dyn Fn(&Seen, usize) -> Reply + Send + Sync;

/// Laufender Testserver; `usize` der Regel ist die laufende Nummer der Anfrage ab 0.
pub struct Server {
    pub addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    pub async fn start(handler: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static) -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (log, handler) = (log.clone(), handler.clone());
                tokio::spawn(async move {
                    let _ = serve(stream, log, handler).await;
                });
            }
        });
        Self { addr, seen }
    }
    /// Basis-URL einschließlich `/v1beta`.
    pub fn base(&self) -> String {
        format!("http://{}/v1beta", self.addr)
    }
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    pub fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

async fn serve(
    mut stream: tokio::net::TcpStream,
    log: Arc<Mutex<Vec<Seen>>>,
    handler: Arc<Handler>,
) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    let head_end = loop {
        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let target = first.next().unwrap_or("").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_string(), v.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buffer[head_end + 4..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let request = Seen {
        method,
        target,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    let index = {
        let mut log = log.lock().unwrap();
        log.push(request.clone());
        log.len() - 1
    };
    let reply = handler(&request, index);
    let mut out = format!(
        "HTTP/1.1 {} Test\r\ncontent-type: application/json; charset=UTF-8\r\ncontent-length: {}\r\nconnection: close\r\n",
        reply.status,
        reply.body.len()
    );
    for (n, v) in &reply.headers {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(&reply.body);
    stream.write_all(out.as_bytes()).await?;
    stream.shutdown().await
}

// ---------------------------------------------------------------------------------------------------------------
// Antworten

/// `usageMetadata` mit den dokumentierten Feldern.
pub fn usage(prompt: u64, cached: u64, candidates: u64, thoughts: u64) -> Value {
    json!({
        "promptTokenCount": prompt,
        "cachedContentTokenCount": cached,
        "candidatesTokenCount": candidates,
        "thoughtsTokenCount": thoughts,
        "totalTokenCount": prompt + candidates + thoughts,
    })
}

/// Antwort mit einem Kandidaten.
pub fn candidate(parts: Value, finish: &str, usage: Value) -> Value {
    json!({
        "candidates": [{
            "content": {"role": "model", "parts": parts},
            "finishReason": finish,
            "index": 0,
        }],
        "usageMetadata": usage,
        "modelVersion": "gemini-3.8-flash",
        "responseId": "resp-g01-1",
    })
}

/// Antwort mit einem Textteil und `STOP`.
pub fn text(answer: &str) -> Reply {
    Reply::new(
        200,
        candidate(
            json!([{"text": answer}]),
            "STOP",
            usage(1_000, 400, 120, 80),
        ),
    )
}

/// Fehlerkörper `google.rpc.Status`.
pub fn error(code: u16, status: &str, message: &str, details: Value) -> Reply {
    Reply::new(
        code,
        json!({"error": {"code": code, "message": message, "status": status, "details": details}}),
    )
}

/// Ungültiger Schlüssel, wie die Fehlerseite ihn zeigt: HTTP 400 mit `API_KEY_INVALID`.
pub fn invalid_key(message: &str) -> Reply {
    error(
        400,
        "INVALID_ARGUMENT",
        message,
        json!([{
            "@type": "type.googleapis.com/google.rpc.ErrorInfo",
            "reason": "API_KEY_INVALID",
            "domain": "googleapis.com",
            "metadata": {"service": "generativelanguage.googleapis.com"},
        }]),
    )
}

/// Gültige Antwort auf das Schema der Anfrage: jede Zahl 0,1 (Wahrscheinlichkeiten), jeder Schalter `false`.
pub fn instance(schema: &Value) -> Value {
    let kind = schema["type"]
        .as_str()
        .or_else(|| schema["type"][0].as_str())
        .unwrap_or("");
    match kind {
        "object" => Value::Object(
            schema["properties"]
                .as_object()
                .map(|p| p.iter().map(|(k, v)| (k.clone(), instance(v))).collect())
                .unwrap_or_default(),
        ),
        "boolean" => json!(false),
        "number" => json!(0.1),
        "integer" => json!(1),
        "string" => schema["enum"][0].as_str().map_or(json!("x"), |s| json!(s)),
        "array" => json!([]),
        _ => Value::Null,
    }
}

/// Erfolgsantwort zum Schema der Anfrage.
pub fn answer(seen: &Seen) -> Reply {
    match seen.schema() {
        Some(schema) => text(&instance(&schema).to_string()),
        None => text("OK"),
    }
}

/// Eine Modellliste; `methods` je Modell.
pub fn models(entries: &[(&str, &[&str])], next: Option<&str>) -> Value {
    let mut body = json!({"models": entries.iter().map(|(id, methods)| json!({
        "name": format!("models/{id}"),
        "baseModelId": id,
        "version": "001",
        "displayName": id,
        "inputTokenLimit": 1_048_576,
        "outputTokenLimit": 65_536,
        "supportedGenerationMethods": methods,
        "thinking": true,
    })).collect::<Vec<_>>()});
    if let Some(next) = next {
        body["nextPageToken"] = json!(next);
    }
    body
}

// ---------------------------------------------------------------------------------------------------------------
// Prüfungen

fn unknown(object: &Value, allowed: &[&str], at: &str, out: &mut Vec<String>) {
    for key in object.as_object().into_iter().flat_map(|o| o.keys()) {
        if !allowed.contains(&key.as_str()) {
            out.push(format!("{at}: unbekanntes Feld {key}"));
        }
    }
}

/// Abweichungen einer `generateContent`-Anfrage von der dokumentierten Form.
pub fn generate_violations(seen: &Seen, model: &str) -> Vec<String> {
    let mut out = transport_violations(seen);
    if seen.method != "POST" || seen.path() != format!("/v1beta/models/{model}:generateContent") {
        out.push(format!("Ziel {} {}", seen.method, seen.target));
    }
    let body = seen.json();
    unknown(
        &body,
        &["contents", "systemInstruction", "generationConfig", "store"],
        "Körper",
        &mut out,
    );
    let contents = body["contents"].as_array().cloned().unwrap_or_default();
    if contents.is_empty() {
        out.push("contents fehlt".into());
    }
    for content in &contents {
        unknown(content, &["role", "parts"], "contents[]", &mut out);
        if !matches!(content["role"].as_str(), None | Some("user" | "model")) {
            out.push(format!("Rolle {}", content["role"]));
        }
        for part in content["parts"].as_array().into_iter().flatten() {
            unknown(part, &["text", "inlineData"], "parts[]", &mut out);
            if part.as_object().map_or(0, |o| o.len()) != 1 {
                out.push(format!("Teil mit mehreren Inhalten: {part}"));
            }
            if part["inlineData"].is_object() {
                unknown(
                    &part["inlineData"],
                    &["mimeType", "data"],
                    "inlineData",
                    &mut out,
                );
            }
        }
    }
    let config = &body["generationConfig"];
    unknown(
        config,
        &[
            "maxOutputTokens",
            "temperature",
            "thinkingConfig",
            "responseFormat",
            "responseMimeType",
            "responseJsonSchema",
        ],
        "generationConfig",
        &mut out,
    );
    if !config["thinkingConfig"].is_null() {
        unknown(
            &config["thinkingConfig"],
            &["thinkingLevel"],
            "thinkingConfig",
            &mut out,
        );
    }
    out
}

/// Schlüssel nur im Kopf `x-goog-api-key`, nie in Adresse, Körper oder einem anderen Kopf (AI-009).
pub fn transport_violations(seen: &Seen) -> Vec<String> {
    let mut out = Vec::new();
    if seen.header("x-goog-api-key") != Some(KEY) {
        out.push("x-goog-api-key fehlt oder ist falsch".into());
    }
    if seen.header("authorization").is_some() {
        out.push("Authorization gesendet".into());
    }
    if leak(&seen.target).is_some() || seen.query("key").is_some() {
        out.push(format!("Schlüssel in der Adresse {}", seen.target));
    }
    if leak(&seen.body).is_some() {
        out.push("Schlüssel im Körper".into());
    }
    for (name, value) in &seen.headers {
        if !name.eq_ignore_ascii_case("x-goog-api-key") && leak(value).is_some() {
            out.push(format!("Schlüssel im Kopf {name}"));
        }
    }
    out
}

/// URL-kodierte Form des Schlüssels.
pub fn encoded_key() -> String {
    KEY.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Erstes Teilstück des Schlüssels ab 8 Zeichen in `text` (K4-102), auch URL-kodiert.
pub fn leak(text: &str) -> Option<String> {
    leak_bytes(text.as_bytes())
}

/// Wie [`leak`] über Bytes (Crawl-Datei).
pub fn leak_bytes(bytes: &[u8]) -> Option<String> {
    for form in [KEY.to_string(), encoded_key()] {
        for piece in form.as_bytes().windows(8) {
            // Der Anfang des Testwerts ist kein Geheimnis und könnte in Testnamen vorkommen.
            if piece.starts_with(b"TEST-g01")
                || form.as_bytes()[..15].windows(8).any(|w| w == piece)
            {
                continue;
            }
            if bytes.windows(8).any(|w| w == piece) {
                return Some(String::from_utf8_lossy(piece).into_owned());
            }
        }
    }
    None
}

/// Dateien unter `dir`, die ein Stück des Schlüssels enthalten.
pub fn leaking_files(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                if let Some(piece) = leak_bytes(&bytes) {
                    out.push(format!("{}: {piece}", path.display()));
                }
            }
        }
    }
    out
}
