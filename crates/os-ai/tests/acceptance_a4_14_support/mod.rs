// acceptance: independent
//! Hilfen der unabhängigen Abnahmetests A4-14 (AI-013, Nachtrag 08.12.2026 „Reservierung deckt den Cache-Schreibpreis“):
//! eigene Testpreise, ai-mock starten, OpenRouter-Modellliste über den Mock, und ein kleiner Durchreicher vor dem ai-mock,
//! der in der Decisions-Antwort `usage` auf die Werte des Kriteriums setzt (der ai-mock meldet heute immer
//! `cache_write_tokens: 0` und bietet kein Szenario mit anderen Werten).
//!
//! Erwartungswerte stehen in den Tests selbst und kommen nur aus `docs/spec/08-ai.md`. Alle Verbindungen gehen an
//! `127.0.0.1`; kein echter Anbieter, nur erfundene Schlüssel.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use os_ai::adapters::openai_decisions::OpenAiDecisions;
use os_ai::adapters::openai_responses::{OpenAiAccount, OpenAiConfig, OpenAiHttp};
use os_ai::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig, OpenRouterModel};
use os_ai::catalog::{Endpoint, PriceCatalog, PriceKey, PriceOverride, PriceTable};
use os_ai::cost::{LogContext, Rates};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Erfundene Schlüssel (keine echten Schlüssel).
pub const OPENAI_KEY: &str = "sk-TEST-A4-14-ACCEPTANCE";
pub const OPENROUTER_KEY: &str = "sk-or-TEST-A4-14-ACCEPTANCE";

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Eigene Fixture dieses Pakets unter `tests/fixtures/ai/a4-14-acceptance/`.
pub fn fixture_path(name: &str) -> PathBuf {
    repo_root()
        .join("tests")
        .join("fixtures")
        .join("ai")
        .join("a4-14-acceptance")
        .join(name)
}

pub fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(fixture_path(name)).expect("Fixture lesbar")
}

/// Gemeinsame Testpreisdatei `tests/fixtures/ai/pricing-test.json` (unverändert, ohne Cache-Schreibpreis bei
/// `openai/gpt-6-luna/decisions`).
pub fn shared_test_table() -> PriceTable {
    let path = repo_root()
        .join("tests")
        .join("fixtures")
        .join("ai")
        .join("pricing-test.json");
    PriceTable::from_json_str(&std::fs::read_to_string(path).expect("pricing-test.json lesbar"))
        .expect("pricing-test.json gültig")
}

/// Eigene Testpreisdatei mit Cache-Schreibpreisen.
pub fn own_table() -> PriceTable {
    PriceTable::from_json_str(&fixture_text("pricing-cache-write.json"))
        .expect("eigene Testpreisdatei gültig")
}

/// Sätze eines Decisions-Eintrags der Tabelle `table` (ohne Region).
pub fn decisions_rates(table: &PriceTable, model: &str) -> Rates {
    table
        .get(&PriceKey::new("openai", model, Endpoint::Decisions))
        .unwrap_or_else(|| panic!("Eintrag openai/{model}/decisions fehlt"))
        .rates(None)
        .expect("Sätze")
}

/// Sätze von `openai/gpt-6-luna/decisions` aus `pricing-test.json` mit einer Nutzerüberschreibung (AI-010) nur des
/// Cache-Schreibpreises (`None` = keine Überschreibung).
pub fn luna_with_user_cache_write(cache_write_per_million: Option<&str>) -> Rates {
    let key = PriceKey::new("openai", "gpt-6-luna", Endpoint::Decisions);
    let mut catalog = PriceCatalog::new(shared_test_table());
    if let Some(price) = cache_write_per_million {
        catalog
            .set_override(
                key.clone(),
                PriceOverride {
                    cache_write_per_million: Some(price.into()),
                    ..PriceOverride::default()
                },
            )
            .expect("Überschreibung gültig");
    }
    catalog
        .resolve(&key, None)
        .expect("Preis auflösbar")
        .expect("Preis bekannt")
        .rates
}

/// HTTP-Client ohne System-Proxy.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("HTTP-Client")
}

pub fn openai_http(base_url: &str) -> OpenAiHttp {
    OpenAiHttp::new(
        client(),
        OpenAiConfig::new(os_ai::adapters::openai_responses::ApiKey::new(OPENAI_KEY))
            .with_base_url(base_url),
        OpenAiAccount::new(),
    )
}

/// Laufender ai-mock (gemeinsame Antwortfragmente aus `tests/fixtures/ai/mock-answers.d`).
pub struct Mock {
    pub mock: AiMock,
    pub server: MockServer,
}

impl Mock {
    pub async fn start() -> Self {
        let mock = AiMock::fixtures().expect("ai-mock-Fragmente lesbar");
        let server = MockServer::start(mock.registrations())
            .await
            .expect("ai-mock startet");
        Self { mock, server }
    }

    pub fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr())
    }

    pub fn openrouter(&self) -> OpenRouterAdapter {
        OpenRouterAdapter::new(
            client(),
            OpenRouterConfig::new(os_ai::adapters::openrouter::ApiKey::new(OPENROUTER_KEY))
                .with_base_url(self.url("/openrouter/api/v1")),
        )
    }

    /// Lädt die eigene OpenRouter-Modellliste in den Mock und liest sie über den Adapter (AI-005).
    pub async fn openrouter_models(&self) -> Vec<OpenRouterModel> {
        let list: Value =
            serde_json::from_str(&fixture_text("openrouter-models.json")).expect("Modellliste");
        self.mock.set_models("openrouter", list);
        self.openrouter()
            .list_models()
            .await
            .expect("Modellliste über den Mock")
    }
}

pub fn openrouter_model<'a>(models: &'a [OpenRouterModel], id: &str) -> &'a OpenRouterModel {
    models
        .iter()
        .find(|m| m.id == id)
        .unwrap_or_else(|| panic!("Modell {id} fehlt in der Mock-Liste"))
}

/// Protokollkontext einer Decisions-Zeile.
pub fn ctx(task: &str, provider: &str, model: &str, endpoint: &str) -> LogContext {
    LogContext {
        run_id: 1,
        timestamp: "2026-12-08T10:01:00Z".into(),
        task: task.into(),
        provider: provider.into(),
        model: model.into(),
        endpoint: endpoint.into(),
        url_id: None,
        definition_version: Some("1".into()),
        batch_id: None,
        redactions: 0,
    }
}

/// Durchreicher vor dem ai-mock: leitet jede Anfrage unverändert an den Mock weiter und setzt in der JSON-Antwort
/// `usage.input_tokens` und `usage.input_tokens_details.cache_write_tokens` (Form der Decisions-/Responses-`usage`,
/// AI-003/AI-004 Q00-N1). Zählt die weitergeleiteten Anfragen.
pub struct UsageProxy {
    addr: SocketAddr,
    count: Arc<Mutex<usize>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for UsageProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl UsageProxy {
    pub async fn start(upstream: SocketAddr, input_tokens: u64, cache_write_tokens: u64) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("Port");
        let addr = listener.local_addr().expect("Adresse");
        let count = Arc::new(Mutex::new(0));
        let seen = count.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let seen = seen.clone();
                tokio::spawn(async move {
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 8192];
                    let header_end = loop {
                        let Ok(n) = socket.read(&mut chunk).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        buffer.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos + 4;
                        }
                    };
                    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                    let mut lines = head.split("\r\n");
                    let request_line = lines.next().unwrap_or_default().to_string();
                    let mut parts = request_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET").to_string();
                    let path = parts.next().unwrap_or("/").to_string();
                    let headers: Vec<(String, String)> = lines
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                        .collect();
                    let length = headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    while buffer.len() < header_end + length {
                        let Ok(n) = socket.read(&mut chunk).await else {
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        buffer.extend_from_slice(&chunk[..n]);
                    }
                    let body = buffer[header_end..].to_vec();
                    *seen.lock().unwrap() += 1;

                    let method = reqwest::Method::from_bytes(method.as_bytes())
                        .unwrap_or(reqwest::Method::GET);
                    let mut forward = client().request(method, format!("http://{upstream}{path}"));
                    for (k, v) in &headers {
                        let skip = ["host", "content-length", "connection", "transfer-encoding"]
                            .iter()
                            .any(|h| k.eq_ignore_ascii_case(h));
                        if !skip {
                            forward = forward.header(k.as_str(), v.as_str());
                        }
                    }
                    let (status, text) = match forward.body(body).send().await {
                        Ok(r) => {
                            let status = r.status().as_u16();
                            (status, r.text().await.unwrap_or_default())
                        }
                        Err(_) => (502, String::from("{}")),
                    };
                    let text = match serde_json::from_str::<Value>(&text) {
                        Ok(mut json) if json.get("usage").is_some_and(Value::is_object) => {
                            json["usage"]["input_tokens"] = Value::from(input_tokens);
                            if !json["usage"]["input_tokens_details"].is_object() {
                                json["usage"]["input_tokens_details"] = serde_json::json!({});
                            }
                            json["usage"]["input_tokens_details"]["cache_write_tokens"] =
                                Value::from(cache_write_tokens);
                            json.to_string()
                        }
                        _ => text,
                    };
                    let response = format!(
                        "HTTP/1.1 {status} A4-14\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                        text.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { addr, count, task }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// Decisions-Adapter gegen den Durchreicher (Basis `/openai/v1`).
    pub fn decisions(&self) -> OpenAiDecisions {
        OpenAiDecisions::new(openai_http(&self.url("/openai/v1")))
    }

    pub fn requests(&self) -> usize {
        *self.count.lock().unwrap()
    }
}
