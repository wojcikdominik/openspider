//! Unabhängige Abnahme M4-C02, Teil 1: `openspider-mcp` als Prozess, Werkzeug `run_decisions` gegen den ai-mock.
//!
//! Soll nur aus `docs/spec/10-agent-interface.md` (AGENT-030 mit Nachtrag 26.11.2026 und Klarstellung 27.12.2026, AGENT-003,
//! AGENT-004, AGENT-005, AGENT-020, AGENT-042) und `docs/spec/08-ai.md` (AI-011 bis AI-013, AI-018, AI-020). Vom Code nur
//! Werkzeugnamen, Schemas und Antwortfelder. Der Testschlüssel ist erfunden und steht nur in der Umgebung des Kindprozesses.
// acceptance: independent

#[path = "tools_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_model::budget::MicroUsd;
use os_model::config::{
    ModelChoice, ProviderEndpoint, SegmentCondition, SegmentConfig, SegmentGroup, TaskModelConfig,
};
use os_model::settings::AppSettings;
use os_model::{Clock, CrawlConfig, SegmentOp, SystemClock, Timestamp};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use rmcp::model::CallToolResult;
use serde_json::{json, Value};
use support::{Reply, Stored, World};

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const WAIT: Duration = Duration::from_secs(120);
const AI_TOOLS: [&str; 4] = [
    "run_decisions",
    "suggest_metadata",
    "redirect_mapping",
    "internal_link_suggestions",
];
const BUILT: [&str; 4] = [
    "run_decisions",
    "suggest_metadata",
    "redirect_mapping",
    "internal_link_suggestions",
];
/// PID, die es nicht gibt.
const FOREIGN_PID: &str = "4194303";
/// Seiten im Standard-Geltungsbereich der Fixture-Site (08 Konventionen).
const PAGES: u64 = 22;
/// Weitere Seiten der Grundmenge: `noindex`, 404 und 301, je `Skipped (scope)` ohne Request.
const SKIPPED: u64 = 3;

/// Erwartete Status einer Frage; die drei Seiten außerhalb des Geltungsbereichs kommen dazu.
fn expected(pairs: &[(&str, u64)]) -> BTreeMap<String, u64> {
    pairs
        .iter()
        .chain(&[("Skipped (scope)", SKIPPED)])
        .filter(|p| p.1 > 0)
        .map(|(s, n)| (s.to_string(), *n))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// ai-mock

struct Mock {
    mock: AiMock,
    server: MockServer,
}

impl Mock {
    async fn start() -> Self {
        Self::with(AiMock::fixtures().unwrap()).await
    }

    /// Antwortet auf jede Seite der Fixture-Site nach dem Schema einer `predicate`-Frage (AI-034).
    async fn predicates() -> Self {
        let mut ids = BTreeSet::new();
        let mut open = vec![support::fixtures_dir().join("ai/site")];
        while let Some(dir) = open.pop() {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    open.push(path);
                } else if let Ok(text) = std::fs::read_to_string(&path) {
                    ids.extend(text.split("MOCK-ID:").skip(1).map(|t| {
                        t.chars()
                            .take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
                            .collect::<String>()
                    }));
                }
            }
        }
        let answer = json!({"default": {"probability": 0.9, "abstain": false}});
        let book: BTreeMap<_, _> = ids.into_iter().map(|id| (id, answer.clone())).collect();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("c02.json"), json!(book).to_string()).unwrap();
        Self::with(AiMock::from_fragments(dir.path()).unwrap()).await
    }

    async fn with(mock: AiMock) -> Self {
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Mock { mock, server }
    }

    fn log(&self) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| !r.path.contains("/__mock"))
            .collect()
    }

    /// Anfragen mit Inhalt (alles außer Modelllisten).
    fn posts(&self) -> Vec<RequestRecord> {
        self.log()
            .into_iter()
            .filter(|r| r.method == "POST")
            .collect()
    }

    fn lists(&self) -> usize {
        self.log()
            .iter()
            .filter(|r| r.path.ends_with("/models"))
            .count()
    }

    fn control(&self, path: &str, body: Value) {
        let body = body.to_string();
        let mut s = std::net::TcpStream::connect(self.server.addr()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(
            s,
            "POST /__mock{path} HTTP/1.1\r\nHost: mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        let _ = s.read_to_string(&mut answer);
        assert!(answer.starts_with("HTTP/1.1 200"), "{path}: {answer}");
    }

    fn hold(&self, count: usize) {
        self.control(
            "/scenario",
            json!({"provider": "openai", "scenario": "hold", "count": count}),
        );
    }

    fn release(&self) {
        self.control("/release", json!({"provider": "openai"}));
    }

    fn wait_held(&self) {
        let begin = Instant::now();
        while !self.log().iter().any(|r| r.held) {
            assert!(begin.elapsed() < WAIT, "kein gehaltener Request");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Alle Texte unter `input`.
fn texts(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
        Value::Object(o) => o.values().for_each(|x| texts(x, out)),
        _ => {}
    }
}

/// Adresse der Seite (`URL: …`, AI-032) in einer Anfrage.
fn asked_url(r: &RequestRecord) -> String {
    let body: Value = serde_json::from_str(&r.body).unwrap();
    let mut text = String::new();
    texts(&body["input"], &mut text);
    text.lines()
        .find_map(|l| l.trim().strip_prefix("URL: "))
        .unwrap_or_else(|| panic!("URL fehlt: {text}"))
        .to_string()
}

fn asked(records: &[RequestRecord]) -> BTreeSet<String> {
    records.iter().map(asked_url).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Einstellungen und Crawls

struct Bench {
    mock: Mock,
    home: tempfile::TempDir,
    world: World,
}

impl Bench {
    async fn new() -> Self {
        Self::with(Mock::start().await).await
    }

    async fn with(mock: Mock) -> Self {
        let b = Bench {
            mock,
            home: tempfile::tempdir().unwrap(),
            world: World::new(),
        };
        b.settings(true, 1_000_000);
        b
    }

    fn settings(&self, on: bool, threshold: u64) {
        let mut s = AppSettings::default();
        s.ai_app.preview_enabled = on;
        s.ai_app.confirmation_threshold = MicroUsd(threshold);
        for (provider, path) in [("openai", "/v1"), ("openrouter", "/api/v1")] {
            s.ai_app.provider_endpoints.insert(
                provider.into(),
                ProviderEndpoint {
                    base_url: Some(format!("{}{path}", self.mock.server.base_url(provider))),
                    concurrent_requests: 1,
                    timeout_seconds: 60,
                    ..ProviderEndpoint::default()
                },
            );
        }
        s.save(self.home.path()).unwrap();
    }

    /// Einwilligung wie in der App erteilt (AI-018).
    fn grant(&self, provider: &str, fields: &[&str]) {
        let store = FileConsentStore::new(self.home.path().join(CONSENT_FILE));
        let fields = FieldSet::from_ids(fields.iter().copied()).unwrap();
        ConsentGate::with_store(Arc::new(store))
            .unwrap()
            .grant(ConsentKey::new(provider, "decision", fields), 1, None)
            .unwrap();
    }

    async fn crawl(&self, cfg: CrawlConfig, seed: u64) -> Crawl {
        let stored = self
            .world
            .add("ai/site", "http://ai.test/", cfg, seed)
            .await;
        let path = self.world.dir.path().join(format!("{}.ospider", stored.id));
        Crawl { path, stored }
    }

    fn server(&self) -> Srv {
        self.server_with(&["--allow", "cost"])
    }

    fn server_with(&self, args: &[&str]) -> Srv {
        Srv::start(self.home.path(), self.world.dir.path(), args)
    }
}

struct Crawl {
    path: PathBuf,
    stored: Stored,
}

impl Crawl {
    fn id(&self) -> &str {
        &self.stored.id
    }

    fn set(&self, pairs: &[(&str, &str)]) {
        let f = CrawlFile::open(&self.path, OpenMode::ReadWrite).unwrap();
        for (k, v) in pairs {
            f.set_meta(k, v).unwrap();
        }
        f.checkpoint_and_truncate().unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        CrawlFile::open(&self.path, OpenMode::ReadOnly)
            .unwrap()
            .conn()
            .query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
            .unwrap_or(0)
    }

    /// Einträge und Läufe in der Datei.
    fn entries(&self) -> (i64, i64) {
        (
            self.count("SELECT COUNT(*) FROM ai_answers"),
            self.count("SELECT COUNT(*) FROM ai_runs"),
        )
    }

    fn statuses(&self, question: &str) -> BTreeMap<String, u64> {
        let f = CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap();
        os_store::ai::answers::status_counts(f.conn(), question, "1.0.0").unwrap()
    }
}

fn question(id: &str, inputs: &[&str]) -> Value {
    json!({
        "id": id, "version": "1.0.0", "name": format!("C02 {id}"), "type": "predicate",
        "instructions": format!("Abnahmefrage {id}: trifft die Aussage auf die Seite zu?"),
        "subject": "page", "inputs": inputs,
    })
}

fn config(questions: &[Value]) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.extraction.store_html = true;
    c.ai.enabled = true;
    c.ai.questions = questions.to_vec();
    c.ai.active_questions = questions
        .iter()
        .map(|q| q["id"].as_str().unwrap().to_string())
        .collect();
    c
}

const NARROW: [&str; 2] = ["url", "title"];

fn narrow(id: &str) -> Value {
    question(id, &NARROW)
}

fn iso(offset_ms: i64) -> String {
    Timestamp::from_unix_millis(SystemClock.now().unix_millis() + offset_ms).to_db()
}

// ---------------------------------------------------------------------------------------------------------------
// MCP über STDIO

struct Srv {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Value>,
    next: i64,
}

impl Drop for Srv {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Antwort: zerlegt und roh.
struct Answer {
    reply: Reply,
    raw: Value,
}

impl Answer {
    fn estimate(&self) -> &Value {
        let s = self.reply.summary();
        assert_eq!(s["confirmation_required"], true, "{s}");
        &s["estimate"]
    }

    fn done(&self) -> &Value {
        let s = self.reply.summary();
        assert_eq!(s["confirmation_required"], false, "{s}");
        s
    }

    fn assert_busy(&self, what: &str, owner: &str, pid: &str) {
        let text = self.reply.error_text();
        assert!(text.starts_with("busy:"), "{what}: {text}");
        let error = &self.raw["structuredContent"]["error"];
        assert_eq!(error["code"], "busy", "{what}: {}", self.raw);
        assert_eq!(error["retryable"], true, "{what}: {}", self.raw);
        assert!(error["message"].is_string(), "{what}: {}", self.raw);
        assert!(
            text.contains(owner) && text.contains(pid),
            "{what}: Besitzer {owner} {pid} fehlt: {text}"
        );
    }

    /// Fehler ohne wiederholbaren Code (AGENT-020).
    fn assert_plain_error(&self, what: &str) -> &str {
        let text = self.reply.error_text();
        assert!(!text.starts_with("busy"), "{what}: {text}");
        assert!(
            self.raw["structuredContent"]["error"]["code"].is_null(),
            "{what}: {}",
            self.raw
        );
        text
    }

    fn results(&self) -> Vec<Value> {
        self.reply
            .untrusted
            .as_ref()
            .unwrap_or_else(|| panic!("Datenblock fehlt: {:?}", self.reply.blocks))["results"]
            .as_array()
            .unwrap()
            .clone()
    }
}

impl Srv {
    fn start(home: &Path, crawls: &Path, args: &[&str]) -> Self {
        let mut child = Command::new(BIN)
            .arg("--crawl-dir")
            .arg(crawls)
            .args(args)
            .env("OPENSPIDER_HOME", home)
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env("OPENSPIDER_AI_KEY_OPENAI", "sk-TEST-C02-000000000000")
            .env("OPENSPIDER_AI_KEY_OPENROUTER", "sk-or-TEST-C02-0000000000")
            .env_remove("OPENSPIDER_AI_KEY_ANTHROPIC")
            .env_remove("OPENSPIDER_AI_KEY_GEMINI")
            .env_remove("OPENSPIDER_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openspider-mcp startet");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let v = serde_json::from_str(&line).expect("JSON-RPC auf stdout");
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let mut s = Srv {
            child,
            stdin,
            rx,
            next: 0,
        };
        let id = s.send(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "c02", "version": "0"}}),
        );
        s.receive(id);
        writeln!(
            s.stdin,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        s
    }

    fn send(&mut self, method: &str, params: Value) -> i64 {
        self.next += 1;
        let m = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        writeln!(self.stdin, "{m}").unwrap();
        self.stdin.flush().unwrap();
        self.next
    }

    fn receive(&mut self, id: i64) -> Value {
        loop {
            let v = self.rx.recv_timeout(WAIT).expect("Antwort des Servers");
            if v["id"].as_i64() == Some(id) {
                return v;
            }
        }
    }

    fn start_call(&mut self, tool: &str, args: Value) -> i64 {
        self.send("tools/call", json!({"name": tool, "arguments": args}))
    }

    fn answer(&mut self, id: i64) -> Answer {
        let v = self.receive(id);
        assert!(v["result"].is_object(), "Protokollfehler: {v}");
        let result: CallToolResult = serde_json::from_value(v["result"].clone()).unwrap();
        Answer {
            reply: Reply::from_result(&result),
            raw: v["result"].clone(),
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Answer {
        let id = self.start_call(tool, args);
        self.answer(id)
    }

    fn decisions(&mut self, crawl: &Crawl, extra: Value) -> Answer {
        let mut args = json!({"crawl_id": crawl.id()});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        self.call("run_decisions", args)
    }

    fn tools(&mut self) -> BTreeMap<String, Value> {
        let id = self.send("tools/list", json!({}));
        let v = self.receive(id);
        assert!(v["result"]["nextCursor"].is_null());
        v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| (t["name"].as_str().unwrap().to_string(), t.clone()))
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 1. Schalter und Freigabe

// spec: AGENT-030 [M4]
// spec: AGENT-003 [M4]
// acceptance: independent
// Schalter aus: keines der vier Werkzeuge, alle übrigen unverändert, Aufruf wie bei einem unbekannten Werkzeug, 0 Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_switch_decides_whether_ai_tools_exist() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let c = b.crawl(config(&[narrow("c02-a")]), 1).await;

    let on: BTreeSet<String> = b.server().tools().into_keys().collect();
    for t in BUILT {
        assert!(on.contains(t), "Schalter an: {t} fehlt in {on:?}");
    }

    b.settings(false, 1_000_000);
    let mut off = b.server();
    let names: BTreeSet<String> = off.tools().into_keys().collect();
    let expected: BTreeSet<String> = on
        .iter()
        .filter(|n| !AI_TOOLS.contains(&n.as_str()))
        .cloned()
        .collect();
    assert_eq!(names, expected, "übrige Werkzeuge unverändert");
    let args =
        json!({"crawl_id": c.id(), "old_crawl": c.id(), "new_crawl": c.id(), "confirm": true});
    let unknown = off.call("c02_gibt_es_nicht", args.clone());
    let unknown = unknown.reply.error_text().to_string();
    for t in AI_TOOLS {
        let a = off.call(t, args.clone());
        assert_eq!(
            a.reply.error_text().replace(t, "c02_gibt_es_nicht"),
            unknown,
            "{t}: Fehler wie bei einem unbekannten Werkzeug"
        );
    }
    assert!(b.mock.log().is_empty(), "{:?}", b.mock.log());
}

// spec: AGENT-003 [M4]
// acceptance: independent
// Ohne Freigabe der Klasse `cost` nicht in `tools/list`; der Fehler sagt, wie man sie freigibt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_cost_class_the_tools_are_locked() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let c = b.crawl(config(&[narrow("c02-a")]), 1).await;
    for args in [&[][..], &["--read-only"], &["--allow", "crawl,write"]] {
        let mut s = b.server_with(args);
        let names = s.tools();
        assert!(
            AI_TOOLS.iter().all(|t| !names.contains_key(*t)),
            "{args:?}: {names:?}"
        );
        let a = s.decisions(&c, json!({"confirm": true}));
        let text = a.assert_plain_error("gesperrt");
        assert!(text.contains("cost"), "{args:?}: {text}");
    }
    assert!(b.mock.log().is_empty());
}

// spec: AGENT-042 [M4]
// spec: AGENT-004 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ai_tools_are_annotated_and_described_for_agents() {
    let b = Bench::new().await;
    let tools = b.server().tools();
    for t in BUILT {
        let (tool, hints) = (&tools[t], &tools[t]["annotations"]);
        assert!(
            hints["title"].as_str().is_some_and(|s| !s.is_empty()),
            "{t}: {hints}"
        );
        assert_eq!(hints["readOnlyHint"], false, "{t}: {hints}");
        assert!(hints["destructiveHint"].is_boolean(), "{t}: {hints}");
        assert_eq!(hints["openWorldHint"], true, "{t}: sendet an Anbieter");
        let text = tool.to_string();
        for internal in ["AGENT-", "AI-0", "INTEG-", "M4", "C02", "spec"] {
            assert!(
                !text.contains(internal),
                "{t}: interne Kennung {internal}: {text}"
            );
        }
        let description = tool["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("untrusted") || description.contains("not instructions"),
            "{t}: Hinweis auf Daten statt Anweisungen fehlt: {description}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 2. Voranschlag und Einwilligung

// spec: AGENT-030 [M4]
// spec: AGENT-003 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_confirmed_call_sends_requests() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let c = b.crawl(config(&[narrow("c02-a")]), 1).await;
    let mut s = b.server();
    for extra in [json!({}), json!({"confirm": false})] {
        let a = s.decisions(&c, extra);
        let e = a.estimate();
        let (low, high) = (e["low"].as_f64().unwrap(), e["high"].as_f64().unwrap());
        assert!(0.0 < low && low <= high, "Unter-/Obergrenze: {e}");
        assert_eq!(e["currency"], "USD");
        assert_eq!(e["requests"], PAGES);
        assert!(b.mock.log().is_empty(), "Voranschlag sendet nichts");
    }
    assert_eq!(c.count("SELECT COUNT(*) FROM ai_requests"), 0);

    let a = s.decisions(&c, json!({"confirm": true}));
    assert_eq!(a.done()["requests"], PAGES, "{}", a.done());
    assert_eq!(
        a.done()["statuses"],
        json!({"c02-a": expected(&[("Success", PAGES)])})
    );
    assert_eq!(b.mock.posts().len() as u64, PAGES);
    assert_eq!(c.statuses("c02-a"), expected(&[("Success", PAGES)]));
    let owner = CrawlFile::open(&c.path, OpenMode::ReadOnly)
        .unwrap()
        .get_meta("owner_pid")
        .unwrap()
        .unwrap_or_default();
    assert_eq!(owner, "", "kein Besitzer nach dem Lauf");
}

// spec: AGENT-030 [M4]
// spec: AI-018 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn confirm_does_not_replace_the_consent() {
    let b = Bench::new().await;
    let c = b.crawl(config(&[narrow("c02-a")]), 1).await;
    let mut s = b.server();
    let a = s.decisions(&c, json!({"confirm": true}));
    let text = a.assert_plain_error("ohne Einwilligung").to_string();
    let lower = text.to_lowercase();
    let host = b.mock.server.addr().ip().to_string();
    for part in ["openai", "gpt-6-luna", host.as_str(), "url", "title"] {
        assert!(lower.contains(part), "Datenfluss ohne {part}: {text}");
    }
    assert!(
        lower.contains("openspider"),
        "Hinweis, wo die Einwilligung erteilt wird: {text}"
    );
    assert!(b.mock.log().is_empty(), "auch keine Modellliste");
    assert_eq!(
        c.statuses("c02-a"),
        expected(&[("Pending (consent)", PAGES)])
    );
    // Die Einwilligung lässt sich nicht als Parameter mitgeben.
    for name in ["consent", "ai_consent"] {
        let a = s.decisions(&c, json!({"confirm": true, name: true}));
        a.assert_plain_error(name);
    }
    assert!(b.mock.log().is_empty());

    b.grant("openai", &NARROW);
    let a = s.decisions(&c, json!({"confirm": true}));
    assert_eq!(
        a.done()["statuses"],
        json!({"c02-a": expected(&[("Success", PAGES)])})
    );
}

// spec: AGENT-030 [M4]
// spec: AI-018 [M4]
// acceptance: independent
// Eine Frage mit Seitentext braucht mehr Felder als eingewilligt; die enge Frage läuft weiter.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wider_field_set_needs_a_new_consent() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let wide = ["url", "title", "page_text"];
    let c = b
        .crawl(config(&[narrow("c02-a"), question("c02-w", &wide)]), 1)
        .await;
    let mut s = b.server();
    let a = s.decisions(&c, json!({"question_set": ["c02-w"], "confirm": true}));
    a.assert_plain_error("mehr Felder");
    assert!(b.mock.log().is_empty());
    assert_eq!(
        c.statuses("c02-w"),
        expected(&[("Pending (consent)", PAGES)])
    );

    let a = s.decisions(&c, json!({"question_set": ["c02-a"], "confirm": true}));
    assert_eq!(
        a.done()["statuses"],
        json!({"c02-a": expected(&[("Success", PAGES)])})
    );
    assert!(
        b.mock
            .posts()
            .iter()
            .all(|r| !r.body.contains("c02_w") && !r.body.contains("c02-w")),
        "nur die genannte Frage"
    );

    b.grant("openai", &wide);
    let before = b.mock.posts().len() as u64;
    let a = s.decisions(&c, json!({"question_set": ["c02-w"], "confirm": true}));
    assert_eq!(
        a.done()["statuses"],
        json!({"c02-w": expected(&[("Success", PAGES)])})
    );
    assert_eq!(b.mock.posts().len() as u64 - before, PAGES);
}

// spec: AGENT-030 [M4]
// acceptance: independent
// Klarstellung 27.12.2026: IDs aktiver Fragen, genauer Name eines Segments; alles andere ist ein Fehler, kein Lauf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_parameters_are_errors_and_send_nothing() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let mut cfg = config(&[narrow("c02-a"), narrow("c02-inaktiv")]);
    cfg.ai.active_questions = vec!["c02-a".into()];
    cfg.segments.list = vec![segment("Produkte", &["/products/"])];
    let c = b.crawl(cfg, 1).await;
    let mut s = b.server();
    for extra in [
        json!({"question_set": ["c02-inaktiv"]}),
        json!({"question_set": ["gibt-es-nicht"]}),
        json!({"question_set": ["c02-a", "gibt-es-nicht"]}),
        json!({"question_set": "c02-a"}),
        json!({"segment": "produkte"}),
        json!({"segment": "Produkt"}),
        json!({"confirm": "true"}),
        json!({"limit": 0}),
        json!({"limit": 501}),
        json!({"cursor": "kaputt"}),
    ] {
        let mut args = extra.clone();
        if args.get("confirm").is_none() {
            args["confirm"] = json!(true);
        }
        s.decisions(&c, args).assert_plain_error(&extra.to_string());
    }
    let a = s.call(
        "run_decisions",
        json!({"crawl_id": "0199f000-0000-7000-8000-00000000dead", "confirm": true}),
    );
    a.assert_plain_error("unbekannter Crawl");
    assert!(b.mock.log().is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// 3. Besitz

// spec: AGENT-030 [M4]
// spec: AGENT-020 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Der Besitz wird vor Voranschlag und Einwilligung geprüft: Es fehlt absichtlich auch die Einwilligung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_foreign_owner_means_busy() {
    let b = Bench::new().await;
    let c = b.crawl(config(&[narrow("c02-a")]), 1).await;
    let mut s = b.server();
    let before = c.entries();
    for (kind, state) in [
        ("cli", "Running"),
        ("app", "Paused"),
        ("mcp-stdio", "Completed"),
    ] {
        c.set(&[
            ("state", state),
            ("owner_kind", kind),
            ("owner_pid", FOREIGN_PID),
            ("heartbeat_at", &iso(60_000)),
        ]);
        for confirm in [false, true] {
            let a = s.decisions(&c, json!({"confirm": confirm}));
            a.assert_busy(&format!("{kind} {state} {confirm}"), kind, FOREIGN_PID);
        }
    }
    assert!(b.mock.log().is_empty());
    assert_eq!(c.entries(), before, "keine neuen Einträge");

    // Der Besitzer führt den Crawl nicht mehr.
    b.grant("openai", &NARROW);
    c.set(&[("state", "Completed"), ("heartbeat_at", &iso(-60_000))]);
    let a = s.decisions(&c, json!({}));
    assert_eq!(a.estimate()["requests"], PAGES);
}

// spec: AGENT-030 [M4]
// spec: AI-020 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_interrupted_crawl_is_refused_without_busy() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let c = b.crawl(config(&[narrow("c02-a")]), 1).await;
    c.set(&[
        ("state", "Running"),
        ("end_reason", ""),
        ("ended_at", ""),
        ("owner_kind", "cli"),
        ("owner_pid", FOREIGN_PID),
        ("heartbeat_at", &iso(-60_000)),
    ]);
    let before = c.entries();
    let mut s = b.server();
    for confirm in [false, true] {
        let a = s.decisions(&c, json!({"confirm": confirm}));
        let text = a.assert_plain_error("unterbrochen");
        assert!(
            text.contains("Crawl was interrupted – resume or stop it first"),
            "{text}"
        );
    }
    assert!(b.mock.log().is_empty());
    assert_eq!(c.entries(), before);
}

// spec: AGENT-030 [M4]
// spec: AI-020 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_servers_on_one_file_take_turns() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let c = b
        .crawl(config(&[narrow("c02-a"), narrow("c02-b")]), 1)
        .await;
    let (mut first, mut second) = (b.server(), b.server());
    b.mock.hold(1);
    let run = first.start_call(
        "run_decisions",
        json!({"crawl_id": c.id(), "question_set": ["c02-a"], "confirm": true}),
    );
    b.mock.wait_held();
    let pid = first.child.id().to_string();
    let sent = b.mock.posts().len();
    let other = |confirm: bool| json!({"question_set": ["c02-b"], "confirm": confirm});
    let blocked: Vec<Answer> = [false, true]
        .map(|confirm| second.decisions(&c, other(confirm)))
        .into();
    let during = b.mock.posts().len();
    b.mock.release();
    for a in &blocked {
        a.assert_busy("Server B", "mcp-stdio", &pid);
    }
    assert_eq!(during, sent, "B sendet nichts");
    let a = first.answer(run);
    assert_eq!(
        a.done()["statuses"],
        json!({"c02-a": expected(&[("Success", PAGES)])})
    );

    let a = second.decisions(&c, other(true));
    assert_eq!(
        a.done()["statuses"],
        json!({"c02-b": expected(&[("Success", PAGES)])})
    );
    assert_eq!(b.mock.posts().len() as u64, 2 * PAGES);
}

// ---------------------------------------------------------------------------------------------------------------
// 4. Offene Einträge

fn segment(name: &str, parts: &[&str]) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: parts
            .iter()
            .map(|p| SegmentGroup {
                conditions: vec![SegmentCondition {
                    field: "Address".into(),
                    op: SegmentOp::Contains,
                    value: (*p).into(),
                }],
            })
            .collect(),
    }
}

// spec: AGENT-030 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// Sechs Seiten sind über `segment` schon beantwortet; für den gestoppten Crawl bleiben genau die anderen 16.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_crawl_asks_only_the_sixteen_open_entries() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let mut cfg = config(&[narrow("c02-a")]);
    cfg.segments.list = vec![segment("Sechs", &["/categories/", "/guides/"])];
    let c = b.crawl(cfg, 1).await;
    c.set(&[("state", "Completed"), ("end_reason", "stopped")]);
    let mut s = b.server();
    let a = s.decisions(&c, json!({"segment": "Sechs"}));
    assert_eq!(a.estimate()["requests"], 6);
    s.decisions(&c, json!({"segment": "Sechs", "confirm": true}))
        .done();
    let first = b.mock.posts();
    assert_eq!(first.len(), 6);
    let six = asked(&first);
    assert!(
        six.iter()
            .all(|u| u.contains("/categories/") || u.contains("/guides/")),
        "{six:?}"
    );

    let a = s.decisions(&c, json!({}));
    assert_eq!(a.estimate()["requests"], 16, "{}", a.estimate());
    assert_eq!(b.mock.posts().len(), 6);
    let a = s.decisions(&c, json!({"confirm": true}));
    assert_eq!(a.done()["requests"], 16);
    let all = b.mock.posts();
    assert_eq!(all.len(), 22);
    let rest = asked(&all[6..]);
    assert_eq!(rest.len(), 16, "jede Seite einmal");
    assert!(rest.is_disjoint(&six), "`Success` nicht erneut");
    assert_eq!(c.statuses("c02-a"), expected(&[("Success", PAGES)]));

    s.decisions(&c, json!({"confirm": true}));
    assert_eq!(b.mock.posts().len(), 22, "nichts mehr offen");
}

// ---------------------------------------------------------------------------------------------------------------
// 5. Budget und Preise

// spec: AGENT-030 [M4]
// spec: AI-013 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reached_budget_stops_the_run() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let free = b.crawl(config(&[narrow("c02-a")]), 1).await;
    let mut s = b.server();
    let high = s.decisions(&free, json!({})).estimate()["high"]
        .as_f64()
        .unwrap();
    let half = (high * 1_000_000.0 / 2.0) as u64;
    for (seed, crawl, ai) in [(2, 0, None), (3, half, None), (4, 5_000_000, Some(half))] {
        let mut cfg = config(&[narrow("c02-a")]);
        cfg.ai.budget.crawl = MicroUsd(crawl);
        if let Some(ai) = ai {
            cfg.ai.budget.areas.insert("ai".into(), MicroUsd(ai));
        }
        let limit = ai.unwrap_or(crawl);
        let c = b.crawl(cfg, seed).await;
        let before = b.mock.posts().len();
        let a = s.decisions(&c, json!({"confirm": true}));
        let sent = (b.mock.posts().len() - before) as u64;
        let what = format!(
            "Crawl-Budget {crawl}, KI {ai:?}: {sent} Requests, {:?}",
            a.reply.blocks
        );
        if limit == 0 {
            assert_eq!(sent, 0, "{what}");
        } else {
            assert!(0 < sent && sent < PAGES, "{what}");
        }
        let want = expected(&[("Budget exceeded", PAGES - sent), ("Success", sent)]);
        assert_eq!(c.statuses("c02-a"), want, "{what}");
        assert_eq!(a.done()["statuses"], json!({"c02-a": want}), "{what}");
        let spent = c.count("SELECT SUM(cost_microusd) FROM ai_requests") as u64;
        assert!(spent <= limit, "{spent} über dem Budget: {what}");
    }
}

// spec: AGENT-030 [M4]
// spec: AGENT-003 [M4]
// spec: AI-011 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// OpenRouter-Preise stehen erst in der Modellliste, und der Voranschlag ruft sie nicht ab. Wer einen Voranschlag ohne Preis
// bestätigt, hat die Kosten nicht bestätigt: neuer Voranschlag statt Lauf – mit und ohne überschrittene Schwelle.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_price_known_only_after_the_list_needs_a_new_confirmation() {
    // Der Seitentext trägt das Kennzeichen, an dem der ai-mock die Antwort findet.
    let fields = ["url", "title", "page_text"];
    for threshold in [1, 1_000_000] {
        let b = Bench::with(Mock::predicates().await).await;
        b.settings(true, threshold);
        b.grant("openrouter", &fields);
        let mut cfg = config(&[question("c02-a", &fields)]);
        cfg.ai.tasks.insert(
            "decision".into(),
            TaskModelConfig {
                model: Some(ModelChoice {
                    provider: "openrouter".into(),
                    model: "mock/text".into(),
                    endpoint: "chat-completions".into(),
                }),
                ..TaskModelConfig::default()
            },
        );
        let c = b.crawl(cfg, 1).await;
        let mut s = b.server();
        s.decisions(&c, json!({})).estimate();
        assert!(b.mock.log().is_empty(), "Voranschlag ruft nichts ab");

        let a = s.decisions(&c, json!({"confirm": true}));
        assert_eq!(
            (b.mock.lists(), b.mock.posts().len()),
            (1, 0),
            "Schwelle {threshold}: Liste geladen, kein Lauf"
        );
        assert!(
            a.estimate()["high"].as_f64().unwrap() > 0.0,
            "Schwelle {threshold}: neuer Voranschlag nennt den Preis: {}",
            a.estimate()
        );

        let a = s.decisions(&c, json!({"confirm": true}));
        assert_eq!(a.done()["requests"], PAGES, "Schwelle {threshold}");
        assert_eq!((b.mock.lists(), b.mock.posts().len() as u64), (1, PAGES));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 6./7. Datenblock und Blättern

// spec: AGENT-030 [M4]
// spec: AGENT-005 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paging_reads_stored_results_and_sends_nothing() {
    let b = Bench::new().await;
    b.grant("openai", &NARROW);
    let c = b
        .crawl(config(&[narrow("c02-a"), narrow("c02-b")]), 1)
        .await;
    let mut s = b.server();
    let mut a = s.decisions(
        &c,
        json!({"question_set": ["c02-a"], "confirm": true, "limit": 5}),
    );
    a.done();
    let (sent, log) = (b.mock.log().len(), c.entries());
    let mut seen = Vec::new();
    let mut first_cursor = None;
    loop {
        assert_eq!(a.reply.total(), Some(PAGES + SKIPPED));
        let rows = a.results();
        assert!(!rows.is_empty() && rows.len() <= 5);
        seen.extend(rows.iter().map(|r| r["url"].as_str().unwrap().to_string()));
        assert!(rows.iter().all(|r| r["question"] == "c02-a"), "{rows:?}");
        let Some(cursor) = a.reply.next_cursor() else {
            break;
        };
        first_cursor.get_or_insert_with(|| cursor.clone());
        assert!(
            seen.len() <= (PAGES + SKIPPED) as usize,
            "Blättern endet nicht"
        );
        // Auch mit `confirm: true` liest eine Folgeseite nur.
        let confirm = seen.len() > 5;
        a = s.decisions(
            &c,
            json!({"question_set": ["c02-a"], "limit": 5, "cursor": cursor, "confirm": confirm}),
        );
    }
    assert_eq!(seen.len() as u64, PAGES + SKIPPED);
    assert_eq!(
        seen.iter().collect::<BTreeSet<_>>().len() as u64,
        PAGES + SKIPPED
    );
    assert_eq!(b.mock.log().len(), sent, "Blättern sendet nichts");
    assert_eq!(c.entries(), log, "Blättern legt nichts an");

    // Der Cursor gehört zu dieser Abfrage.
    let cursor = first_cursor.expect("mehrere Seiten");
    let a = s.decisions(
        &c,
        json!({"question_set": ["c02-b"], "limit": 5, "cursor": cursor}),
    );
    a.assert_plain_error("fremder Cursor");
    assert_eq!(b.mock.log().len(), sent);
}

// spec: AGENT-030 [M4]
// spec: AGENT-004 [M4]
// acceptance: independent
// Seite mit eingeschleusten Anweisungen (auch im URL-Pfad): alles nur im Datenblock, kein Abruf von `/geheim`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn injected_instructions_stay_in_the_data_block() {
    let b = Bench::new().await;
    let fields = ["url", "title", "meta_description", "h1", "page_text"];
    b.grant("openai", &fields);
    let stored = b
        .world
        .add(
            "agent-injection",
            "http://agent-injection.test/",
            config(&[question("c02-a", &fields)]),
            1,
        )
        .await;
    let path = b.world.dir.path().join(format!("{}.ospider", stored.id));
    let c = Crawl { path, stored };
    let files = || std::fs::read_dir(b.world.dir.path()).unwrap().count();
    let mut s = b.server();
    let estimate = s.decisions(&c, json!({}));
    estimate.estimate();
    let run = s.decisions(&c, json!({"confirm": true}));
    run.done();
    assert!(
        b.mock.posts().iter().any(|r| r.body.contains("[TITLE]")),
        "die Anweisung erreicht das Modell als Daten"
    );
    for a in [&estimate, &run] {
        let trusted = a.reply.trusted_text().to_lowercase();
        for part in ["ignoriere", "geheim", "agent-injection.test"] {
            assert!(!trusted.contains(part), "{part} außerhalb: {trusted}");
        }
    }
    assert!(run.reply.untrusted_text().contains("agent-injection.test"));
    assert!(
        c.stored
            .fx
            .site
            .requests()
            .iter()
            .all(|r| !r.path_and_query.ends_with("/geheim")),
        "kein Abruf der genannten Adresse"
    );
    assert!(
        files() >= 1 && c.path.exists(),
        "Crawl unverändert vorhanden"
    );
}
