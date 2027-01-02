//! Eigener Testserver und Aufbau der unabhängigen Abnahme P01 (eigene, OpenAI-kompatible Endpunkte; 04 INTEG-161 mit
//! Nachtrag 22.12.2026). Er teilt nichts mit dem ai-mock und zählt auch reine Verbindungen („0 Bytes gesendet“).
//!
//! Nur Loopback, nur Testwerte; Namen löst ausschließlich der Testauflöser auf. Wird per `#[path]` auch von os-app
//! eingebunden.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::custom::net::HostResolver;
use os_model::config::{
    CustomBilling, CustomCapabilities, CustomEndpoint, CustomHeader, CustomModel, StructuredMode,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Testschlüssel; `+`, `/` und `=` sehen URL-kodiert anders aus.
pub const KEY: &str = "Qz7+Vw3/Nk9=Tb5_Xr1.Lm8~Hd4Jp6Rs2Gc0";
/// Wert eines geheimen Headers.
pub const HEADER_SECRET: &str = "uY4Zo8/Fe2+Wi6=Ka0_Pd3.Sn7~Bq5Mj9Ct1";
/// Adresse aus dem Dokumentationsnetz (RFC 5737); dorthin darf nie eine Verbindung aufgebaut werden.
pub const PUBLIC: &str = "203.0.113.10";

/// Eine empfangene Anfrage.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
    /// Systemanweisung der Chat-Anfrage.
    pub fn system(&self) -> String {
        self.json()["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["role"] == "system")
            .filter_map(|m| m["content"].as_str().map(str::to_string))
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// Antwortschema: aus `response_format` oder als Text am **Ende** der Systemanweisung (AI-021).
    pub fn schema(&self) -> Option<Value> {
        let format = &self.json()["response_format"]["json_schema"]["schema"];
        if format.is_object() {
            return Some(format.clone());
        }
        let system = self.system();
        system
            .match_indices('{')
            .find_map(|(i, _)| serde_json::from_str::<Value>(system[i..].trim()).ok())
            .filter(|v| v.get("type").is_some())
    }
}

/// Eine Antwort.
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub content_type: Option<&'static str>,
    pub body: Vec<u8>,
    pub delay: Duration,
    /// Behauptete Länge (Abbruch mitten im Körper).
    pub claimed_length: Option<usize>,
    /// Der Körper endet nie.
    pub endless: bool,
}

impl Reply {
    pub fn raw(status: u16, content_type: Option<&'static str>, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            content_type,
            body: body.into(),
            delay: Duration::ZERO,
            claimed_length: None,
            endless: false,
        }
    }
    pub fn json(status: u16, body: Value) -> Self {
        Self::raw(status, Some("application/json"), body.to_string())
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

type Handler = dyn Fn(&Seen, usize) -> Reply + Send + Sync;

/// Laufender Testserver auf `127.0.0.1`; `usize` der Regel ist die laufende Nummer der Anfrage ab 0.
pub struct Server {
    pub addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    connections: Arc<AtomicUsize>,
}

impl Server {
    pub async fn start(handler: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static) -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let handler: Arc<Handler> = Arc::new(handler);
        let (log, count) = (seen.clone(), connections.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let (log, handler) = (log.clone(), handler.clone());
                tokio::spawn(async move {
                    let _ = serve(stream, log, handler).await;
                });
            }
        });
        Self {
            addr,
            seen,
            connections,
        }
    }
    /// Server, der jede Anfrage passend beantwortet.
    pub async fn ok() -> Self {
        Self::start(|seen, _| answer(seen)).await
    }
    /// Basis-URL über die IP-Adresse (Loopback).
    pub fn base(&self) -> String {
        format!("http://{}/v1", self.addr)
    }
    /// Basis-URL über einen Namen, den nur der Testauflöser kennt.
    pub fn named(&self, host: &str) -> String {
        format!("http://{host}:{}/v1", self.addr.port())
    }
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    pub fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
    /// Angenommene TCP-Verbindungen.
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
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
    if !reply.delay.is_zero() {
        tokio::time::sleep(reply.delay).await;
    }
    let mut out = format!("HTTP/1.1 {} Test\r\nconnection: close\r\n", reply.status);
    if let Some(kind) = reply.content_type {
        out.push_str(&format!("content-type: {kind}\r\n"));
    }
    if !reply.endless {
        let length = reply.claimed_length.unwrap_or(reply.body.len());
        out.push_str(&format!("content-length: {length}\r\n"));
    }
    for (n, v) in &reply.headers {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    out.push_str("\r\n");
    stream.write_all(out.as_bytes()).await?;
    stream.write_all(&reply.body).await?;
    if reply.endless {
        let block = vec![b'x'; 256 * 1024];
        // Endet, sobald die Gegenseite schließt.
        while stream.write_all(&block).await.is_ok() {}
    }
    stream.shutdown().await
}

// ---------------------------------------------------------------------------------------------------------------
// Antworten

/// `usage` einer Chat-Antwort.
pub fn usage(input: u64, output: u64) -> Value {
    json!({"prompt_tokens": input, "completion_tokens": output, "total_tokens": input + output})
}

/// Chat-Antwort mit Text, Ende-Grund `stop` und 1.000/200 Tokens.
pub fn chat(text: &str) -> Value {
    json!({
        "id": "chatcmpl-p01",
        "object": "chat.completion",
        "model": "p01",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": text},
            "finish_reason": "stop",
        }],
        "usage": usage(1_000, 200),
    })
}

/// Fehlerkörper im OpenAI-Format.
pub fn error(status: u16, code: &str, message: &str) -> Reply {
    Reply::json(
        status,
        json!({"error": {"message": message, "type": "invalid_request_error", "code": code}}),
    )
}

/// Gültige Antwort auf ein Schema: jede Zahl 0,1 (Wahrscheinlichkeiten), jeder Schalter `false`.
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

/// Text der gültigen Antwort zur Anfrage.
pub fn answer_text(seen: &Seen) -> String {
    seen.schema()
        .map_or_else(|| "OK".into(), |s| instance(&s).to_string())
}

/// Rohvektor eines Textes „Text <n>“: (n + 1, 2, 0, …), nicht normiert.
pub fn raw_vector(text: &str, dimensions: usize) -> Vec<f64> {
    let n: f64 = text
        .rsplit(' ')
        .next()
        .and_then(|t| t.parse().ok())
        .unwrap_or(0.0);
    let mut v = vec![0.0; dimensions];
    v[0] = n + 1.0;
    v[1] = 2.0;
    v
}

/// Texte einer Embedding-Anfrage.
pub fn embed_inputs(seen: &Seen) -> Vec<String> {
    match &seen.json()["input"] {
        Value::Array(a) => a
            .iter()
            .map(|t| t.as_str().unwrap_or("").to_string())
            .collect(),
        other => vec![other.as_str().unwrap_or("").to_string()],
    }
}

/// Embedding-Antwort in Eingabereihenfolge.
pub fn vectors(texts: &[String], dimensions: usize) -> Value {
    json!({
        "object": "list",
        "data": texts.iter().enumerate().map(|(i, t)| json!({
            "object": "embedding", "index": i, "embedding": raw_vector(t, dimensions),
        })).collect::<Vec<_>>(),
        "model": "p01",
        "usage": {"prompt_tokens": 100, "total_tokens": 100},
    })
}

/// Passende Antwort je Pfad.
pub fn answer(seen: &Seen) -> Reply {
    let path = seen.target.split('?').next().unwrap_or("");
    if path.ends_with("/models") {
        return Reply::json(
            200,
            json!({"object": "list", "data": [{"id": "m", "object": "model"}, {"id": "e", "object": "model"}]}),
        );
    }
    if path.ends_with("/embeddings") {
        return Reply::json(200, vectors(&embed_inputs(seen), 4));
    }
    Reply::json(200, chat(&answer_text(seen)))
}

// ---------------------------------------------------------------------------------------------------------------
// Namensauflösung

/// Testauflöser: je Name eine Folge von Antworten, die letzte gilt weiter; unbekannte Namen schlagen fehl.
#[derive(Default)]
pub struct TestResolver {
    answers: Mutex<BTreeMap<String, Vec<Vec<IpAddr>>>>,
    asked: Mutex<Vec<String>>,
}

impl TestResolver {
    pub fn new(entries: &[(&str, &[&[&str]])]) -> Arc<Self> {
        let out = Self::default();
        for (host, sequence) in entries {
            out.set(host, sequence);
        }
        Arc::new(out)
    }
    pub fn set(&self, host: &str, sequence: &[&[&str]]) {
        self.answers.lock().unwrap().insert(
            host.to_string(),
            sequence
                .iter()
                .map(|a| a.iter().map(|ip| ip.parse().unwrap()).collect())
                .collect(),
        );
    }
    pub fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl HostResolver for TestResolver {
    fn resolve(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        self.asked.lock().unwrap().push(host.to_string());
        let mut answers = self.answers.lock().unwrap();
        let sequence = answers.get_mut(host).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "unbekannter Testname")
        })?;
        Ok(if sequence.len() > 1 {
            sequence.remove(0)
        } else {
            sequence[0].clone()
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Endpunkte

/// Modell mit JSON-Schema und der Preiswahl `billing`.
pub fn model(name: &str, billing: Option<CustomBilling>) -> CustomModel {
    CustomModel {
        name: name.into(),
        stated: CustomCapabilities {
            text: Some(true),
            structured: Some(StructuredMode::Schema),
            vision: None,
            embeddings: Some(true),
        },
        billing,
        ..CustomModel::default()
    }
}

/// Preis 1/5 USD je 1 Mio. Tokens (Prüfwert aus AI-010).
pub fn price() -> CustomBilling {
    CustomBilling::Price {
        input_per_million: "1".into(),
        output_per_million: "5".into(),
    }
}

/// Endpunkt mit einem kostenlosen Modell `m`, ohne Schlüssel.
pub fn endpoint(id: &str, base_url: &str) -> CustomEndpoint {
    CustomEndpoint {
        id: id.into(),
        name: format!("Gateway {id}"),
        base_url: base_url.into(),
        models: vec![model("m", Some(CustomBilling::Free))],
        ..CustomEndpoint::default()
    }
}

/// Wie [`endpoint`], mit Schlüssel und einem geheimen Header `x-tenant-token`.
pub fn secret_endpoint(id: &str, base_url: &str) -> CustomEndpoint {
    CustomEndpoint {
        uses_key: true,
        headers: vec![CustomHeader {
            name: "X-Tenant-Token".into(),
            value: String::new(),
            secret: true,
        }],
        ..endpoint(id, base_url)
    }
}

/// Eingegebener Wert des geheimen Headers.
pub fn secret_headers() -> BTreeMap<String, String> {
    BTreeMap::from([("X-Tenant-Token".to_string(), HEADER_SECRET.to_string())])
}

// ---------------------------------------------------------------------------------------------------------------
// Suche nach Geheimnissen

/// URL-kodierte Form (RFC 3986).
pub fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Erstes Teilstück ab 8 Zeichen eines der beiden Geheimnisse in `bytes`, auch URL-kodiert (K4-102).
pub fn leak_bytes(bytes: &[u8]) -> Option<String> {
    let forms: Vec<String> = [KEY, HEADER_SECRET]
        .iter()
        .flat_map(|s| [s.to_string(), percent(s)])
        .collect();
    let pieces: std::collections::HashSet<&[u8]> =
        forms.iter().flat_map(|f| f.as_bytes().windows(8)).collect();
    bytes
        .windows(8)
        .find(|w| pieces.contains(w))
        .map(|w| String::from_utf8_lossy(w).into_owned())
}

pub fn leak(text: &str) -> Option<String> {
    leak_bytes(text.as_bytes())
}

/// Dateien unter `dir`, die ein Stück eines Geheimnisses enthalten.
pub fn leaking_files(dir: &Path) -> Vec<String> {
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
