//! Hilfen der unabhängigen Abnahmetests M4-U03 (nur aus `docs/spec/*` abgeleitet; per `#[path]` eingebunden).
//!
//! - `Echo`: kleiner HTTP-Server im Test, der die empfangenen Schlüssel (`Authorization: Bearer …`, `x-api-key`)
//!   festhält, damit Vorrang und Leerraum am tatsächlich gesendeten Schlüssel geprüft werden können (der ai-mock
//!   maskiert diese Header im Protokoll). Er kann den Schlüssel in der Fehlermeldung zurückspiegeln (Fall „Anbieter
//!   spiegelt den Schlüssel“).
//! - Volltextsuche über Verzeichnisse und ZIP-Inhalte.
//!
//! Nur Testwerte (`sk-TEST-…`), nie der Schlüsselbund des Systems (Mock-Schlüsselbund aus `ai_accounts_support.rs`).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::io::Read;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use os_model::config::ProviderEndpoint;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Antwortverhalten des Echo-Servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Modelllisten und `/key` mit 200.
    Ok,
    /// Jede Anfrage: Fehler mit diesem HTTP-Code, Meldung enthält den empfangenen Schlüssel.
    Reflect(u16),
    /// Nur `/key` (OpenRouter-Kontostand) mit Fehler und gespiegeltem Schlüssel, Modellliste 200.
    ReflectOnKey(u16),
    /// 200 mit kaputtem Körper, der den Schlüssel enthält.
    Garbage,
    /// Fehler mit diesem HTTP-Code, Meldung ohne Schlüssel.
    Fail(u16),
    /// 200 mit kaputtem Körper ohne Schlüssel.
    Broken,
}

#[derive(Debug, Clone)]
pub struct Seen {
    pub path: String,
    pub key: Option<String>,
}

pub struct Echo {
    pub addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    mode: Arc<Mutex<Mode>>,
}

impl Echo {
    pub async fn start() -> Echo {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mode = Arc::new(Mutex::new(Mode::Ok));
        let (s, m) = (seen.clone(), mode.clone());
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let (s, m) = (s.clone(), m.clone());
                tokio::spawn(async move {
                    let _ = handle(stream, s, m).await;
                });
            }
        });
        Echo { addr, seen, mode }
    }
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    pub fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    /// Gesendete Schlüssel an Pfade mit dem Präfix `/<provider>/`.
    pub fn keys(&self, provider: &str) -> Vec<Option<String>> {
        let prefix = format!("/{provider}/");
        self.seen()
            .into_iter()
            .filter(|s| s.path.starts_with(&prefix))
            .map(|s| s.key)
            .collect()
    }
    pub fn clear(&self) {
        self.seen.lock().unwrap().clear();
    }
}

async fn handle(
    mut stream: tokio::net::TcpStream,
    seen: Arc<Mutex<Vec<Seen>>>,
    mode: Arc<Mutex<Mode>>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    let mut lines = text.split("\r\n");
    let path = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .unwrap_or("")
        .to_string();
    let mut key = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if k == "authorization" {
                key = Some(v.strip_prefix("Bearer ").unwrap_or(v).to_string());
            } else if k == "x-api-key" {
                key = Some(v.to_string());
            }
        }
    }
    seen.lock().unwrap().push(Seen {
        path: path.clone(),
        key: key.clone(),
    });
    let mode = *mode.lock().unwrap();
    let (status, body) = respond(&path, key.as_deref().unwrap_or(""), mode);
    let head = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

fn reflect(provider: &str, status: u16, key: &str) -> (u16, String) {
    let message = format!("Incorrect API key provided: {key}");
    let body = if provider == "anthropic" {
        json!({"type": "error", "error": {"type": "authentication_error", "message": message}})
    } else {
        json!({"error": {"message": message, "type": "invalid_request_error", "code": "invalid_api_key"}})
    };
    (status, body.to_string())
}

fn respond(path: &str, key: &str, mode: Mode) -> (u16, String) {
    let provider = path.trim_start_matches('/').split('/').next().unwrap_or("");
    let is_key = path.ends_with("/key");
    match mode {
        Mode::Reflect(code) => return reflect(provider, code, key),
        Mode::ReflectOnKey(code) if is_key => return reflect(provider, code, key),
        Mode::Garbage => return (200, format!("{{broken {key}")),
        Mode::Fail(code) => return reflect(provider, code, "(hidden)"),
        Mode::Broken => return (200, "{broken".to_string()),
        _ => {}
    }
    let body = match provider {
        "anthropic" => {
            json!({"data": [{"id": "echo-claude", "display_name": "Echo", "max_input_tokens": 1000, "max_tokens": 100,
            "capabilities": {"structured_outputs": {"supported": true}, "image_input": {"supported": false}, "batch": {"supported": false}}}],
            "has_more": false})
        }
        "openrouter" if is_key => {
            json!({"data": {"limit": null, "limit_remaining": null, "usage": 0}})
        }
        "openrouter" => json!({"data": [{"id": "echo/text", "name": "Echo", "context_length": 1000,
            "supported_parameters": ["response_format", "structured_outputs"],
            "pricing": {"prompt": "0.000001", "completion": "0.000002"}}]}),
        _ => {
            json!({"object": "list", "data": [{"id": "gpt-6-luna", "object": "model", "owned_by": "openai"}]})
        }
    };
    (200, body.to_string())
}

/// Basis-URLs der drei Schlüssel-Anbieter auf `base` (`http://host:port`), Schalter an; optional Log-Stufe.
pub fn write_settings_for(home: &Path, base: &str, log_level: Option<&str>) {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    for (p, path) in [
        ("anthropic", "/anthropic"),
        ("openai", "/openai/v1"),
        ("openrouter", "/openrouter/api/v1"),
    ] {
        s.ai_app.provider_endpoints.insert(
            p.into(),
            ProviderEndpoint {
                base_url: Some(format!("{base}{path}")),
                ..ProviderEndpoint::default()
            },
        );
    }
    if let Some(level) = log_level {
        s.logging.level = level.into();
    }
    s.save(home).unwrap();
}

/// Alle Dateien unter `dir`, die `needle` enthalten – auch innerhalb von ZIP-Archiven (Diagnosepaket, Exporte).
pub fn leaks(dir: &Path, needle: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            if contains(&bytes, needle) {
                out.push(p.display().to_string());
            }
            if bytes.starts_with(b"PK") {
                if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
                    for i in 0..zip.len() {
                        let Ok(mut f) = zip.by_index(i) else { continue };
                        let mut content = Vec::new();
                        let _ = f.read_to_end(&mut content);
                        if contains(&content, needle) {
                            let name = f.name().map(|n| n.to_string()).unwrap_or_default();
                            out.push(format!("{}!{name}", p.display()));
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn contains(hay: &[u8], needle: &str) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

/// Text eines Ergebnisses oder Fehlers inkl. `Debug`-Form (für die Suche nach Schlüsseln).
pub fn texts<T: std::fmt::Debug>(r: &T) -> String {
    format!("{r:?}")
}

/// Preistabelle für Tests (`OPENSPIDER_AI_PRICING_FILE`) mit den angegebenen Einträgen.
pub fn pricing_file(dir: &Path, entries: Value) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("u03-pricing.json");
    let doc = json!({
        "test_only": true,
        "source_url": "docs/spec/08-ai.md",
        "verified_at": "2026-11-09",
        "currency": "USD",
        "prices": entries,
    });
    std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    path
}

/// Ein Tabelleneintrag (Anbieter, Modell, Endpunkt) mit Eingabe-/Ausgabepreis je 1 Mio. und `verified_at`.
pub fn price_entry(
    provider: &str,
    model: &str,
    endpoint: &str,
    input: f64,
    output: f64,
    verified_at: &str,
) -> Value {
    json!({
        "provider": provider,
        "model": model,
        "endpoint": endpoint,
        "input_per_million": input,
        "output_per_million": output,
        "source_url": "docs/spec/08-ai.md",
        "verified_at": verified_at,
    })
}

/// Unix-Millisekunden eines Kalendertags (UTC, 12:00 Uhr).
pub fn noon_utc_millis(year: i32, month: u32, day: u32) -> i64 {
    // Tage seit 1970-01-01 nach dem Algorithmus von H. Hinnant (days_from_civil).
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400_000 + 12 * 3_600_000
}

/// Datum `n` Tage vor `(year, month, day)` als `YYYY-MM-DD`.
pub fn days_before(year: i32, month: u32, day: u32, n: i64) -> String {
    let ms = noon_utc_millis(year, month, day) - n * 86_400_000;
    let ts = os_model::Timestamp::from_unix_millis(ms).to_db();
    ts[..10].to_string()
}

/// Wie [`price_entry`], mit Fähigkeitsangaben (OpenAI: Fähigkeiten stehen im Katalog, AI-001/AI-010).
pub fn price_entry_caps(
    provider: &str,
    model: &str,
    endpoint: &str,
    input: f64,
    output: f64,
    verified_at: &str,
    caps: Value,
) -> Value {
    let mut e = price_entry(provider, model, endpoint, input, output, verified_at);
    e["capabilities"] = caps;
    e
}

/// Fähigkeiten der OpenAI-Einträge wie in der mitgelieferten Preistabelle.
pub fn openai_caps(endpoint: &str) -> Value {
    if endpoint == "decisions" {
        json!({"decisions": true})
    } else {
        json!({"text": true, "structured_output": true, "vision": true, "batch": true})
    }
}
