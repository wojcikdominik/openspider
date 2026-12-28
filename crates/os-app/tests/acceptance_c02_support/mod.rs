//! MCP-Client der unabhängigen Abnahme M4-C02 gegen den Server in der App (Streamable HTTP mit Token).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::time::Duration;

use os_app::{App, CallCtx};
use os_mcp::server::{UNTRUSTED_BEGIN, UNTRUSTED_END};
use serde_json::{json, Value};

pub const BUILT: [&str; 4] = [
    "run_decisions",
    "suggest_metadata",
    "redirect_mapping",
    "internal_link_suggestions",
];

pub struct Mcp {
    client: reqwest::Client,
    url: String,
    token: String,
    session: String,
}

async fn command(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(CallCtx::for_window("main"), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Kennung des Crawls in einer Datei.
pub fn crawl_id(path: &std::path::Path) -> String {
    os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly)
        .unwrap()
        .meta()
        .unwrap()
        .crawl_id
        .to_string()
}

impl Mcp {
    /// Gibt die Klassen `cost` und `crawl` (für `crawl_status`) frei, startet den Server der App und verbindet sich.
    pub async fn start(app: &App) -> Self {
        command(
            app,
            "mcp.setClasses",
            json!({"classes": ["read", "crawl", "cost"]}),
        )
        .await;
        let ready = command(app, "mcp.start", json!({"port": 0})).await;
        let port = ready["port"].as_u64().unwrap_or_else(|| panic!("{ready}"));
        let token = command(app, "mcp.token", json!({"reveal": true})).await;
        let mut m = Mcp {
            client: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(180))
                .build()
                .unwrap(),
            url: format!("http://127.0.0.1:{port}/mcp"),
            token: token["value"].as_str().unwrap().to_string(),
            session: String::new(),
        };
        m.connect().await;
        m
    }

    async fn connect(&mut self) {
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "c02", "version": "0"}}});
        let r = self.post(init).await;
        self.session = r
            .headers()
            .get("mcp-session-id")
            .expect("Sitzung")
            .to_str()
            .unwrap()
            .to_string();
        r.text().await.unwrap();
        let done = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert_eq!(self.post(done).await.status().as_u16(), 202);
    }

    async fn post(&self, body: Value) -> reqwest::Response {
        let mut r = self
            .client
            .post(&self.url)
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/json, text/event-stream")
            .json(&body);
        if !self.session.is_empty() {
            r = r
                .header("mcp-session-id", &self.session)
                .header("mcp-protocol-version", "2025-06-18");
        }
        r.send().await.expect("MCP-Server antwortet")
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
        let text = self.post(body).await.text().await.unwrap();
        text.lines()
            .map(|l| l.strip_prefix("data:").unwrap_or(l).trim())
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["id"] == 7)
            .unwrap_or_else(|| panic!("{method}: {text}"))
    }

    pub async fn tools(&self) -> BTreeSet<String> {
        self.request("tools/list", json!({})).await["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    pub async fn call(&self, tool: &str, args: Value) -> Answer {
        let v = self
            .request("tools/call", json!({"name": tool, "arguments": args}))
            .await;
        assert!(v["result"].is_object(), "Protokollfehler: {v}");
        Answer::new(v["result"].clone())
    }
}

/// Zerlegte Antwort eines Werkzeugs.
pub struct Answer {
    pub raw: Value,
    pub is_error: bool,
    /// Alles außerhalb des Datenblocks.
    pub trusted: String,
    /// Der Datenblock als Text.
    pub untrusted: String,
    pub envelope: Value,
}

impl Answer {
    fn new(raw: Value) -> Self {
        let texts: Vec<String> = raw["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().expect("Textblock").to_string())
            .collect();
        let (untrusted, mut trusted): (Vec<_>, Vec<_>) = texts
            .into_iter()
            .partition(|t| t.starts_with(UNTRUSTED_BEGIN));
        let is_error = raw["isError"] == true;
        let envelope = if is_error {
            Value::Null
        } else {
            serde_json::from_str(&trusted[0]).expect("Zusammenfassung ist JSON")
        };
        trusted.push(raw["structuredContent"].to_string());
        Answer {
            is_error,
            trusted: trusted.join("\n"),
            untrusted: untrusted.join("\n"),
            envelope,
            raw,
        }
    }

    pub fn estimate(&self) -> &Value {
        assert!(!self.is_error, "{}", self.trusted);
        let s = &self.envelope["summary"];
        assert_eq!(s["confirmation_required"], true, "{s}");
        &s["estimate"]
    }

    pub fn done(&self) -> &Value {
        assert!(!self.is_error, "{}", self.trusted);
        let s = &self.envelope["summary"];
        assert_eq!(s["confirmation_required"], false, "{s}");
        s
    }

    pub fn next(&self) -> Option<String> {
        self.envelope["next_cursor"].as_str().map(str::to_string)
    }

    pub fn results(&self) -> Vec<Value> {
        let data = self
            .untrusted
            .strip_suffix(&format!("\n{UNTRUSTED_END}"))
            .and_then(|t| t.lines().last())
            .unwrap_or_else(|| panic!("Datenblock fehlt: {}", self.trusted));
        let v: Value = serde_json::from_str(data).expect("Datenblock ist JSON");
        v["results"].as_array().unwrap().clone()
    }

    pub fn assert_busy(&self, what: &str) {
        assert!(self.is_error, "{what}: {}", self.trusted);
        let error = &self.raw["structuredContent"]["error"];
        assert_eq!(error["code"], "busy", "{what}: {}", self.raw);
        assert_eq!(error["retryable"], true, "{what}: {}", self.raw);
    }

    pub fn assert_plain_error(&self, what: &str) -> &str {
        assert!(self.is_error, "{what}: {}", self.trusted);
        assert!(
            self.raw["structuredContent"]["error"]["code"].is_null(),
            "{what}: {}",
            self.raw
        );
        &self.trusted
    }
}
