//! Unabhängige Abnahme M4-C02b: `openspider-mcp` als Prozess, Werkzeug `suggest_metadata` gegen den ai-mock.
//!
//! Soll nur aus `docs/spec/10-agent-interface.md` (AGENT-030 mit Nachträgen und Klarstellung 27.12.2026 M4-C02b, AGENT-003,
//! AGENT-020) und `docs/spec/08-ai.md` (AI-012, AI-013, AI-018, AI-020, AI-026, AI-070 bis AI-076). Vom Code nur Schema und
//! Antwortfelder. Seiten aus `tests/fixtures/ai/suggest/pages.json`, Bilder aus `tests/fixtures/ai/alt/`. Reparaturrunden
//! sind aus, damit je Eintrag genau ein Request entsteht (AI-070, K4-35). Der Testschlüssel ist erfunden.
// acceptance: independent

#[path = "tools_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_analyze::analysis::{run_after_crawl, CancelToken};
use os_engine::testing::{crawl_dir_with, crawl_fixture_with, test_deps, FixtureCrawl};
use os_model::budget::MicroUsd;
use os_model::config::{ProviderEndpoint, SegmentCondition, SegmentConfig, SegmentGroup};
use os_model::settings::AppSettings;
use os_model::{Clock, CrawlConfig, SeededIds, SegmentOp, SystemClock, Timestamp};
use os_store::ai::suggestions::{
    self as store, AcceptedValue, ElementRecord, Origin, ReviewStatus,
};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use rmcp::model::CallToolResult;
use serde_json::{json, Value};
use support::Reply;

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const WAIT: Duration = Duration::from_secs(120);
const TOOL: &str = "suggest_metadata";
/// PID, die es nicht gibt.
const FOREIGN_PID: &str = "4194303";
/// Alle Felder der Einwilligung außer „fremde Bilder“ (`external_image`).
const FIELDS: [&str; 14] = [
    "url",
    "title",
    "meta_description",
    "h1",
    "h2",
    "page_text",
    "word_count",
    "html_lang",
    "hreflang_self",
    "structured_data_types",
    "page_type",
    "image",
    "alt",
    "image_context",
];
/// Seiten der Fixture mit einem Title- bzw. Meta-Description-Problem.
const TITLE_PAGES: [&str; 7] = ["/a/", "/b/", "/c/", "/d/", "/e/", "/f/", "/g/"];
const META_PAGES: [&str; 5] = ["/m1/", "/m2/", "/m3/", "/m4/", "/m5/"];

fn addr(path: &str) -> String {
    format!("http://ai.test{path}")
}

fn addrs(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| addr(p)).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// ai-mock

struct Mock {
    mock: AiMock,
    server: MockServer,
}

impl Mock {
    async fn with(mock: AiMock) -> Self {
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Mock { mock, server }
    }

    /// Eigene Kandidaten je `MOCK-ID`.
    async fn answers(book: &Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("c02b.json"), book.to_string()).unwrap();
        Self::with(AiMock::from_fragments(dir.path()).unwrap()).await
    }

    /// Alle Anfragen, auch Modelllisten.
    fn log(&self) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| !r.path.contains("/__mock"))
            .collect()
    }

    fn posts(&self) -> Vec<RequestRecord> {
        self.log()
            .into_iter()
            .filter(|r| r.method == "POST")
            .collect()
    }
}

/// Seite einer Anfrage über die erste Kennung `MOCK-ID:v01-<x>` des Seitentexts.
fn asked(records: &[RequestRecord]) -> BTreeSet<String> {
    records
        .iter()
        .map(|r| {
            let rest = r
                .body
                .split("MOCK-ID:v01-")
                .nth(1)
                .unwrap_or_else(|| panic!("Kennung fehlt: {}", r.body));
            let id: String = rest
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            addr(&format!("/{id}/"))
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Einstellungen und Crawls

struct Bench {
    mock: Mock,
    home: tempfile::TempDir,
    crawls: tempfile::TempDir,
}

impl Bench {
    async fn new() -> Self {
        Self::with(Mock::with(AiMock::fixtures().unwrap()).await)
    }

    fn with(mock: Mock) -> Self {
        let b = Bench {
            mock,
            home: tempfile::tempdir().unwrap(),
            crawls: tempfile::tempdir().unwrap(),
        };
        b.switch(true);
        b
    }

    /// Einstellungen mit dem Schalter „KI“; alle OpenAI-Aufrufe gehen an den ai-mock.
    fn switch(&self, on: bool) {
        let mut s = AppSettings::default();
        s.ai_app.preview_enabled = on;
        s.ai_app.confirmation_threshold = MicroUsd(1_000_000);
        s.ai_app.provider_endpoints.insert(
            "openai".into(),
            ProviderEndpoint {
                base_url: Some(format!("{}/v1", self.mock.server.base_url("openai"))),
                concurrent_requests: 1,
                timeout_seconds: 60,
                ..ProviderEndpoint::default()
            },
        );
        s.save(self.home.path()).unwrap();
    }

    /// Einwilligung wie in der App erteilt (AI-018).
    fn grant(&self, task: &str, fields: &[&str]) {
        let store = FileConsentStore::new(self.home.path().join(CONSENT_FILE));
        let fields = FieldSet::from_ids(fields.iter().copied()).unwrap();
        ConsentGate::with_store(Arc::new(store))
            .unwrap()
            .grant(ConsentKey::new("openai", task, fields), 1, None)
            .unwrap();
    }

    fn keep(&self, fx: FixtureCrawl) -> Crawl {
        run_after_crawl(fx.file.path(), &CancelToken::new()).expect("Crawl-Analyse");
        let id = fx.file.meta().unwrap().crawl_id.to_string();
        let path = self.crawls.path().join(format!("{id}.ospider"));
        fx.file.save_as(&path).expect("Crawl speichern");
        fx.site.reset_request_log();
        Crawl { id, path, fx }
    }

    /// Crawl der Seiten aus `ai/suggest/pages.json`.
    async fn pages(&self, cfg: CrawlConfig, seed: u64) -> Crawl {
        let dir = tempfile::tempdir().unwrap();
        write_pages(dir.path());
        let mut deps = test_deps();
        deps.ids = Arc::new(SeededIds::new(seed));
        self.keep(crawl_dir_with(dir.path(), "http://ai.test/", cfg, deps).await)
    }

    /// Crawl der Bilder aus `ai/alt`.
    async fn images(&self, cfg: CrawlConfig, seed: u64) -> Crawl {
        // Die Testsite liegt auf 127.0.0.1; ohne Freigabe schützt der MCP-Server private Ziele (AGENT-020).
        let settings = "allow_private_targets = true\n";
        std::fs::write(self.home.path().join("mcp.toml"), settings).unwrap();
        let mut deps = test_deps();
        deps.ids = Arc::new(SeededIds::new(seed));
        self.keep(crawl_fixture_with("ai/alt", "http://ai.test/", cfg, deps).await)
    }

    fn server(&self) -> Srv {
        Srv::start(self.home.path(), self.crawls.path(), &["--allow", "cost"])
    }
}

/// Startseite (nur Links, `noindex`) und die Seiten der Fixture als Routen von `ai.test`.
fn write_pages(dir: &Path) {
    let raw = std::fs::read_to_string(support::fixtures_dir().join("ai/suggest/pages.json"));
    let doc: Value = serde_json::from_str(&raw.unwrap()).unwrap();
    let noindex = "<meta name=\"robots\" content=\"noindex\">";
    let (mut routes, mut links) = (String::new(), String::new());
    let mut route = |path: &str, head: &str, body: &str| {
        routes.push_str(&format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"{path}\"\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\">{head}</head><body><main>{body}</main></body></html>'''\n\n"
        ));
    };
    for p in doc["pages"].as_array().unwrap() {
        let path = p["path"].as_str().unwrap();
        links.push_str(&format!("<a href=\"{path}\">{path}</a> "));
        let mut head = String::new();
        if let Some(t) = p["title"].as_str() {
            head.push_str(&format!("<title>{t}</title>"));
        }
        if let Some(m) = p["meta"].as_str() {
            head.push_str(&format!("<meta name=\"description\" content=\"{m}\">"));
        }
        if p["indexable"] == false {
            head.push_str(noindex);
        }
        let (h1, text) = (p["h1"].as_str().unwrap(), p["text"].as_str().unwrap());
        route(path, &head, &format!("<h1>{h1}</h1><p>{text}</p>"));
    }
    let head = format!("<title>Startseite der Vorschlagsabnahme</title>{noindex}");
    route("/", &head, &format!("<h1>Start</h1><p>{links}</p>"));
    std::fs::write(dir.join("scenario.toml"), routes).unwrap();
}

struct Crawl {
    id: String,
    path: PathBuf,
    fx: FixtureCrawl,
}

impl Crawl {
    fn open(&self, mode: OpenMode) -> CrawlFile {
        CrawlFile::open(&self.path, mode).unwrap()
    }

    fn set(&self, pairs: &[(&str, &str)]) {
        let f = self.open(OpenMode::ReadWrite);
        for (k, v) in pairs {
            f.set_meta(k, v).unwrap();
        }
        f.checkpoint_and_truncate().unwrap();
    }

    /// Gespeicherte Vorschläge eines Elements je Adresse.
    fn records(&self, element: &str) -> BTreeMap<String, ElementRecord> {
        let f = self.open(OpenMode::ReadOnly);
        store::load_all(f.conn(), element)
            .unwrap()
            .into_iter()
            .map(|r| {
                let sql = "SELECT address FROM urls WHERE id = ?1";
                let address = f.conn().query_row(sql, [r.url_id], |row| row.get(0));
                (address.unwrap(), r)
            })
            .collect()
    }

    fn statuses(&self, element: &str) -> BTreeMap<String, String> {
        let all = self.records(element);
        all.into_iter().map(|(a, r)| (a, r.status)).collect()
    }

    /// Abrufe von Bildern seit dem Crawl.
    fn image_fetches(&self) -> Vec<String> {
        let all = self.fx.site.requests().into_iter();
        all.map(|r| format!("{}{}", r.host, r.path_and_query))
            .filter(|p| p.contains(".png") || p.contains(".svg"))
            .collect()
    }
}

/// Je Adresse derselbe Status.
fn all_with(paths: &[&str], status: &str) -> BTreeMap<String, String> {
    paths.iter().map(|p| (addr(p), status.into())).collect()
}

fn config() -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.extraction.store_html = true;
    c.ai.enabled = true;
    c.ai.suggestions.repair_rounds = 0;
    c
}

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

    /// Ergebniszeile einer Adresse.
    fn row(&self, path: &str) -> Value {
        let rows = self.results();
        let hit = rows.iter().find(|r| r["url"] == addr(path));
        hit.unwrap_or_else(|| panic!("{path} fehlt: {rows:?}"))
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
            .env("OPENSPIDER_AI_KEY_OPENAI", "sk-TEST-C02B-000000000000")
            .env_remove("OPENSPIDER_AI_KEY_OPENROUTER")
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
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "c02b", "version": "0"}}),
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

    fn suggest(&mut self, crawl: &Crawl, element: &str, extra: Value) -> Answer {
        let mut args = json!({"crawl_id": crawl.id, "element": element});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        self.call(TOOL, args)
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
// Tests

// spec: AGENT-030 [M4]
// spec: AGENT-003 [M4]
// spec: AI-012 [M4]
// spec: AI-071 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_confirmed_call_generates_and_stores_suggestions() {
    let b = Bench::new().await;
    b.grant("suggest-title", &FIELDS);
    let c = b.pages(config(), 1).await;
    let mut s = b.server();
    for extra in [json!({}), json!({"confirm": false})] {
        let a = s.suggest(&c, "title", extra);
        let e = a.estimate();
        let (low, high) = (e["low"].as_f64().unwrap(), e["high"].as_f64().unwrap());
        assert!(0.0 < low && low <= high, "Unter-/Obergrenze: {e}");
        assert_eq!(e["currency"], "USD");
        assert_eq!(e["requests"], 7, "{e}");
        assert!(b.mock.log().is_empty(), "Voranschlag sendet nichts");
        assert!(c.records("title").is_empty(), "Voranschlag schreibt nichts");
    }

    let a = s.suggest(&c, "title", json!({"confirm": true}));
    assert_eq!(a.done()["requests"], 7, "{}", a.done());
    assert_eq!(a.done()["statuses"], json!({"Valid": 7}));
    assert_eq!(b.mock.posts().len(), 7);
    assert_eq!(c.statuses("title"), all_with(&TITLE_PAGES, "Valid"));

    // Kandidat 1 und der Verstoß des Nachlaufs für `/b/`, in der Datei und in der Antwort.
    let texts = [
        "Rucksäcke für Wanderungen im großen Vergleich",
        "Leichte Wanderschuhe für Damen und Herren",
        "Rucksack",
    ];
    let record = &c.records("title")[&addr("/b/")];
    let stored: Vec<_> = record.displayed().iter().map(|x| x.value.clone()).collect();
    assert_eq!(stored, texts);
    let row = a.row("/b/");
    let shown = row["suggestions"].as_array().unwrap();
    assert_eq!(shown.len(), 3, "{row}");
    for (i, valid) in [true, false, false].into_iter().enumerate() {
        assert_eq!(shown[i]["text"], texts[i], "{row}");
        assert_eq!(shown[i]["valid"], valid, "{row}");
    }
    let twin = format!("duplicate_candidate:{}", addr("/a/"));
    assert_eq!(shown[1]["violations"], json!([twin]), "{row}");
}

// spec: AGENT-030 [M4]
// spec: AI-018 [M4]
// acceptance: independent
// Ohne Einwilligung und mit einer zu engen: Fehler mit Datenfluss, nichts gesendet, Einträge `Pending (consent)`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn confirm_does_not_replace_the_consent() {
    let b = Bench::new().await;
    let c = b.pages(config(), 1).await;
    let mut s = b.server();
    let host = b.mock.server.addr().ip().to_string();
    for narrow in [false, true] {
        if narrow {
            b.grant("suggest-title", &["url", "title"]);
        }
        let a = s.suggest(&c, "title", json!({"confirm": true}));
        let text = a.assert_plain_error("Einwilligung").to_string();
        let lower = text.to_lowercase();
        for part in ["openai", "gpt-6-luna", &host, "url", "title", "openspider"] {
            assert!(lower.contains(part), "Datenfluss ohne {part}: {text}");
        }
        assert!(b.mock.log().is_empty(), "auch keine Modellliste");
        assert_eq!(
            c.statuses("title"),
            all_with(&TITLE_PAGES, "Pending (consent)")
        );
    }

    // Die Einwilligung für ein Element gilt nicht für ein anderes.
    b.grant("suggest-title", &FIELDS);
    s.suggest(&c, "meta_description", json!({"confirm": true}))
        .assert_plain_error("anderes Element");
    assert!(b.mock.log().is_empty());
    let a = s.suggest(&c, "title", json!({"confirm": true}));
    assert_eq!(a.done()["requests"], 7);
    assert_eq!(c.statuses("title"), all_with(&TITLE_PAGES, "Valid"));
}

// spec: AGENT-030 [M4]
// spec: AI-070 [M4]
// spec: AI-072 [M4]
// acceptance: independent
// Ohne Auswahl nur Seiten mit Problem; mit `segment` bzw. `urls` alle gewählten, hier lauter Seiten ohne Title-Problem.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_selection_decides_which_pages_are_asked() {
    let b = Bench::new().await;
    b.grant("suggest-title", &FIELDS);
    b.grant("suggest-meta", &FIELDS);
    let mut cfg = config();
    cfg.segments.list = vec![segment("Licht und Wasser", &["/m1/", "/m2/"])];
    let c = b.pages(cfg, 1).await;
    let mut s = b.server();
    let a = s.suggest(&c, "meta_description", json!({}));
    assert_eq!(a.estimate()["requests"], 5, "Meta: {}", a.estimate());

    let picked = [addr("/m3/"), addr("/noindex/")];
    for (extra, pages, skipped) in [
        (json!({}), &TITLE_PAGES[..], 0),
        (json!({"segment": "Licht und Wasser"}), &META_PAGES[..2], 0),
        (json!({"urls": picked}), &META_PAGES[2..3], 1),
    ] {
        let before = b.mock.posts().len();
        let a = s.suggest(&c, "title", extra.clone());
        let e = a.estimate();
        assert_eq!(e["requests"], pages.len(), "{extra}: {e}");
        if skipped > 0 {
            assert_eq!(e["urls_out_of_scope"], skipped, "{extra}: {e}");
        }
        assert_eq!(b.mock.posts().len(), before);

        let mut args = extra.clone();
        args["confirm"] = json!(true);
        let a = s.suggest(&c, "title", args);
        assert_eq!(a.done()["requests"], pages.len(), "{extra}: {}", a.done());
        if skipped > 0 {
            assert_eq!(a.done()["urls_out_of_scope"], skipped, "{}", a.done());
        }
        let sent = b.mock.posts().split_off(before);
        assert_eq!(sent.len(), pages.len(), "{extra}: je Seite ein Request");
        assert_eq!(asked(&sent), addrs(pages), "{extra}");
    }
    let stored: BTreeSet<String> = c.records("title").into_keys().collect();
    let mut want = addrs(&TITLE_PAGES);
    want.extend(addrs(&META_PAGES[..3]));
    assert_eq!(stored, want, "kein Eintrag für die Seite mit noindex");
}

// spec: AGENT-030 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_parameters_are_errors_and_send_nothing() {
    let b = Bench::new().await;
    b.grant("suggest-title", &FIELDS);
    let mut cfg = config();
    cfg.segments.list = vec![segment("Licht", &["/m1/"])];
    let c = b.pages(cfg, 1).await;
    let mut s = b.server();
    let (known, unknown) = (addr("/a/"), addr("/gibt-es-nicht/"));
    for args in [
        json!({"element": "title", "segment": "Licht", "urls": [known]}),
        json!({"element": "title", "urls": [unknown]}),
        json!({"element": "title", "urls": [known, unknown]}),
        json!({"element": "title", "segment": "licht"}),
        json!({"element": "titles"}),
        json!({"element": ["title", "h1"]}),
        json!({}),
    ] {
        for confirm in [false, true] {
            let mut call = args.clone();
            call["crawl_id"] = json!(c.id);
            call["confirm"] = json!(confirm);
            s.call(TOOL, call).assert_plain_error(&args.to_string());
        }
    }
    assert!(b.mock.log().is_empty());
    assert!(c.records("title").is_empty(), "keine Einträge");
}

// spec: AGENT-030 [M4]
// spec: AI-071 [M4]
// spec: AI-076 [M4]
// spec: AI-015 [M4]
// acceptance: independent
// `/a/` übernommen, `/b/` bearbeitet, `/c/` abgelehnt, `/d/` offen: Weitere Läufe betreffen nur `/c/` und `/d/`. `/c/` wird
// erst mit neuen Kandidaten des Anbieters wieder `Open`, nicht mit denselben aus dem Cache (AI-076, 28.12.2026; AI-015).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accepted_and_edited_suggestions_stay_untouched() {
    let b = Bench::new().await;
    b.grant("suggest-title", &FIELDS);
    let c = b.pages(config(), 1).await;
    let mut s = b.server();
    let paths = &TITLE_PAGES[..4];
    let args = |confirm: bool| json!({"urls": addrs(paths), "confirm": confirm});
    s.suggest(&c, "title", args(true)).done();
    let first = c.records("title");
    assert_eq!(first.len(), 4);
    for (address, r) in &first {
        assert_eq!(r.review, ReviewStatus::Open, "{address}");
        assert!(r.accepted.is_none(), "{address}: nur der Nutzer übernimmt");
    }

    // Entscheidungen des Nutzers in der App.
    let f = c.open(OpenMode::ReadWrite);
    for (path, review, origin) in [
        ("/a/", ReviewStatus::Accepted, Some(Origin::Ai)),
        ("/b/", ReviewStatus::Edited, Some(Origin::Edited)),
        ("/c/", ReviewStatus::Rejected, None),
    ] {
        let mut r = first[&addr(path)].clone();
        r.review = review;
        let top = r.displayed()[0].clone();
        r.accepted = origin.map(|origin| AcceptedValue {
            value: match origin {
                Origin::Ai => top.value.clone(),
                Origin::Edited => "Rucksäcke von Hand beschrieben und geprüft".into(),
            },
            length: top.length,
            pixel_width: top.pixel_width,
            violations: Vec::new(),
            origin,
            candidate: (origin == Origin::Ai).then_some(top.index),
            at: "2026-01-02T00:00:00.000Z".into(),
        });
        store::save(f.conn(), &r).unwrap();
    }
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    let decided = c.records("title");
    assert_eq!(decided[&addr("/c/")].review, ReviewStatus::Rejected);

    // Erst unveränderte Eingabe (Antworten aus dem Cache), dann mehr Vorschläge je Seite (Teil der
    // Anweisung; die Tonalität aus AI-077 geht noch nicht in die Anfrage ein).
    for (changed, review) in [(false, ReviewStatus::Rejected), (true, ReviewStatus::Open)] {
        if changed {
            let f = c.open(OpenMode::ReadWrite);
            let mut cfg = f.config().unwrap();
            cfg.ai.suggestions.candidates = 4;
            f.set_config(&cfg).unwrap();
            f.checkpoint_and_truncate().unwrap();
        }
        let before = b.mock.posts().len();
        let a = s.suggest(&c, "title", args(false));
        assert_eq!(a.estimate()["tasks"][0]["items"], 2, "{}", a.estimate());
        s.suggest(&c, "title", args(true)).done();
        let sent = b.mock.posts().split_off(before);
        if changed {
            assert_eq!(sent.len(), 2, "je Eintrag ein Request");
            assert_eq!(asked(&sent), addrs(&["/c/", "/d/"]));
        } else {
            assert!(sent.is_empty(), "unveränderte Eingabe: {}", sent.len());
        }

        let after = c.records("title");
        for path in ["/a/", "/b/"] {
            let (old, new) = (&decided[&addr(path)], &after[&addr(path)]);
            assert_eq!(new, old, "{path}, geändert: {changed}");
        }
        for (path, review) in [("/c/", review), ("/d/", ReviewStatus::Open)] {
            let new = &after[&addr(path)];
            assert_eq!(new.review, review, "{path}, geändert: {changed}");
            assert_eq!(new.status, "Valid", "{path}, geändert: {changed}");
            assert!(new.accepted.is_none(), "{path}, geändert: {changed}");
        }
    }
}

// spec: AGENT-030 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// Budget 0 und ein Budget in Höhe der doppelten erwarteten Kosten eines Eintrags: Das deckt die Reservierung des ersten
// Requests (Eingabe × 1,25, doppelter Antwortanteil), nicht aber die aller sieben.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reached_budget_stops_the_run() {
    let b = Bench::new().await;
    b.grant("suggest-title", &FIELDS);
    let mut s = b.server();
    let free = b.pages(config(), 1).await;
    let a = s.suggest(&free, "title", json!({}));
    let expected = a.estimate()["expected"].as_f64().unwrap();
    let double = (expected * 1_000_000.0 / 7.0 * 2.0 * 1.1).ceil() as u64;
    for (seed, limit) in [(2, 0), (3, double)] {
        let mut cfg = config();
        cfg.ai.budget.crawl = MicroUsd(limit);
        let c = b.pages(cfg, seed).await;
        let before = b.mock.posts().len();
        let a = s.suggest(&c, "title", json!({"confirm": true}));
        let sent = b.mock.posts().len() - before;
        let what = format!("Budget {limit}: {sent} Requests, {:?}", a.reply.blocks);
        if limit == 0 {
            assert_eq!(sent, 0, "{what}");
        } else {
            assert!(0 < sent && sent < 7, "{what}");
        }
        let stored = c.statuses("title");
        let count = |status: &str| stored.values().filter(|v| *v == status).count();
        assert_eq!(stored.len(), 7, "{what}");
        assert_eq!(count("Valid"), sent, "{stored:?}");
        assert_eq!(count("Budget exceeded"), 7 - sent, "{stored:?}");
        let answer = &a.done()["statuses"];
        assert_eq!(answer["Budget exceeded"], 7 - sent, "{what}");
        let sql = "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests";
        let f = c.open(OpenMode::ReadOnly);
        let spent: i64 = f.conn().query_row(sql, [], |r| r.get(0)).unwrap();
        assert!(spent as u64 <= limit, "{spent} über dem Budget: {what}");
    }
}

// spec: AGENT-030 [M4]
// spec: AGENT-020 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Der Besitz wird vor Voranschlag und Einwilligung geprüft: Es fehlt absichtlich auch die Einwilligung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_foreign_owner_means_busy() {
    let b = Bench::new().await;
    let c = b.pages(config(), 1).await;
    let mut s = b.server();
    for (kind, state) in [("cli", "Running"), ("app", "Paused")] {
        let now = SystemClock.now().unix_millis();
        c.set(&[
            ("state", state),
            ("owner_kind", kind),
            ("owner_pid", FOREIGN_PID),
            (
                "heartbeat_at",
                &Timestamp::from_unix_millis(now + 60_000).to_db(),
            ),
        ]);
        for confirm in [false, true] {
            let a = s.suggest(&c, "title", json!({"confirm": confirm}));
            a.assert_busy(&format!("{kind} {state} {confirm}"), kind, FOREIGN_PID);
        }
    }
    assert!(b.mock.log().is_empty());
    assert!(c.records("title").is_empty(), "keine neuen Einträge");
}

// spec: AGENT-030 [M4]
// spec: AI-073 [M4]
// spec: AI-026 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn alt_sends_each_image_once_and_the_estimate_counts_them() {
    let b = Bench::new().await;
    b.grant("suggest-alt", &FIELDS);
    let c = b.images(config(), 1).await;
    let mut s = b.server();
    let urls = [addr("/images/zelt.png"), addr("/images/rucksack.png")];
    let a = s.suggest(&c, "alt", json!({"urls": urls}));
    assert_eq!(a.estimate()["images_to_load"], 2, "{}", a.estimate());
    assert_eq!(a.estimate()["requests"], 2, "{}", a.estimate());
    assert!(b.mock.log().is_empty() && c.image_fetches().is_empty());

    let a = s.suggest(&c, "alt", json!({"urls": urls, "confirm": true}));
    let posts = b.mock.posts();
    assert_eq!(posts.len(), 2, "{:?}", a.reply.blocks);
    for r in &posts {
        let images = r.body.matches("data:image/png;base64,").count();
        assert_eq!(images, 1, "Bild geht mit: {}", r.body);
    }
    let fetched = c.image_fetches();
    assert_eq!(fetched.len(), 2, "je Bild ein Abruf: {fetched:?}");
    assert_eq!(
        c.statuses("alt"),
        all_with(&["/images/zelt.png", "/images/rucksack.png"], "Valid")
    );
    // „Foto von …“ verstößt gegen die Präfixregel, Kandidat 1 ist der nächste gültige.
    let row = a.row("/images/rucksack.png");
    let top = &row["suggestions"][0];
    assert_eq!(
        top["text"], "Roter Rucksack mit dunklen Trageriemen",
        "{row}"
    );
}

// spec: AGENT-030 [M4]
// spec: AI-018 [M4]
// spec: AI-026 [M4]
// acceptance: independent
// Das Profil schließt fremde Bilder ein: Eine Einwilligung ohne das Feld `external_image` reicht nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_images_need_their_own_consent() {
    let b = Bench::new().await;
    b.grant("suggest-alt", &FIELDS);
    let mut cfg = config();
    cfg.ai.images.include_external = true;
    let c = b.images(cfg, 1).await;
    let mut s = b.server();
    let external = "http://bilder-extern.test/fremd.png";
    let a = s.suggest(&c, "alt", json!({"confirm": true}));
    a.assert_plain_error("fremde Bilder ohne Einwilligung");
    assert!(b.mock.log().is_empty());
    assert!(c.image_fetches().is_empty(), "{:?}", c.image_fetches());
    let status = c.statuses("alt").get(external).cloned();
    assert_eq!(status.as_deref(), Some("Pending (consent)"));

    let mut wide = FIELDS.to_vec();
    wide.push("external_image");
    b.grant("suggest-alt", &wide);
    s.suggest(&c, "alt", json!({"confirm": true})).done();
    let hits = c.image_fetches();
    let count = hits.iter().filter(|h| h.contains("bilder-extern")).count();
    assert_eq!(count, 1, "{hits:?}");
}

// spec: AGENT-030 [M4]
// spec: AI-071 [M4]
// spec: AI-072 [M4]
// spec: AI-075 [M4]
// acceptance: independent
// Zu kurz, zu lang und gleich dem Wert einer anderen Seite: ungültig mit Grund, nichts wird still korrigiert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn length_and_duplicate_rules_reject_with_a_reason() {
    let long = "Wanderschuhe für Damen, Herren und Kinder im großen Vergleich aller Hersteller und Modelle";
    let title = "Schlafsäcke für Sommer und Winter im Vergleich";
    let meta = "Alles für Ihre nächste Tour: Ausrüstung, Tipps und Ratgeber rund ums Wandern, Trekking und Camping in den Bergen.";
    let book = json!({
        "v01-a": {"default": {"candidates": ["Schuhe", long, title]}},
        "v01-m1": {"default": {"candidates": ["Stirnlampen kaufen.", meta]}},
    });
    let b = Bench::with(Mock::answers(&book).await);
    b.grant("suggest-title", &FIELDS);
    b.grant("suggest-meta", &FIELDS);
    let c = b.pages(config(), 1).await;
    let mut s = b.server();
    for (element, path, texts, duplicate) in [
        ("title", "/a/", vec!["Schuhe", long, title], title),
        (
            "meta_description",
            "/m1/",
            vec!["Stirnlampen kaufen.", meta],
            meta,
        ),
    ] {
        let args = json!({"urls": [addr(path)], "confirm": true});
        let a = s.suggest(&c, element, args);
        assert_eq!(a.done()["statuses"], json!({"No valid suggestion": 1}));
        assert_eq!(
            c.records(element)[&addr(path)].status,
            "No valid suggestion"
        );
        let row = a.row(path);
        assert_eq!(row["status"], "No valid suggestion", "{row}");
        let shown = row["suggestions"].as_array().unwrap();
        let got: BTreeSet<_> = shown.iter().map(|x| x["text"].as_str().unwrap()).collect();
        assert_eq!(got, texts.into_iter().collect(), "{row}");
        for x in shown {
            assert_eq!(x["valid"], false, "{x}");
            let text = x["text"].as_str().unwrap();
            assert_eq!(x["length"], text.chars().count(), "{x}");
            let why = x["violations"].as_array().unwrap();
            assert!(!why.is_empty(), "Grund fehlt: {x}");
            let twin = why.iter().any(|v| {
                let v = v.as_str().unwrap();
                v.starts_with("duplicate_of:http://ai.test/")
            });
            assert_eq!(twin, text == duplicate, "{x}");
        }
    }
    assert_eq!(b.mock.posts().len(), 2, "ohne Reparaturrunden");
}

// spec: AGENT-030 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_switch_the_tool_does_not_exist() {
    let b = Bench::new().await;
    b.grant("suggest-title", &FIELDS);
    let c = b.pages(config(), 1).await;
    assert!(b.server().tools().contains_key(TOOL), "Schalter an");

    b.switch(false);
    let mut off = b.server();
    assert!(!off.tools().contains_key(TOOL), "Schalter aus");
    let args = json!({"crawl_id": c.id, "element": "title", "confirm": true});
    let unknown = off.call("c02b_gibt_es_nicht", args.clone());
    let refused = off.call(TOOL, args);
    assert_eq!(
        refused
            .reply
            .error_text()
            .replace(TOOL, "c02b_gibt_es_nicht"),
        unknown.reply.error_text(),
        "Fehler wie bei einem unbekannten Werkzeug"
    );
    assert!(b.mock.log().is_empty());
    assert!(c.records("title").is_empty());
}
