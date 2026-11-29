//! Gemeinsame Hilfen der App-Tests der Vorschläge von M4-N01 (`suggest_run_app.rs`, `suggest_page_source.rs`; per `#[path]`
//! eingebunden, ohne eigene Tests): Crawl-Datei mit den Seiten aus `tests/fixtures/ai/suggest/pages.json` (Pixelbreiten nach
//! UI-038) und – wahlweise – gespeicherten KI-Eingaben (`page_ai_inputs`, Seitentext mit der MOCK-ID, `html_lang`), App mit
//! erfundenem OpenAI-Schlüssel und Basis-URL auf den ai-mock, Einwilligung je Installation.
#![allow(dead_code, unused_imports)]
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use os_ai::tasks::suggest::Element;
use os_app::commands::ai_suggest::ui038;
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, CallCtx, CmdError, WindowId};
use os_fetch::{MemorySecretStore, SecretStoreMut};
use os_model::budget::MicroUsd;
use os_model::{CrawlConfig, CrawlState};
use os_store::ai::suggestions::{self as store, ElementRecord};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

pub const BASE: &str = "http://ai.test:8080";
pub const RESPONSES: &str = "/openai/v1/responses";
/// Schwelle, die nie greift.
pub const NO_CONFIRMATION: u64 = 1_000_000_000_000;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ai")
}

pub fn pages() -> Vec<Value> {
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("suggest/pages.json")).unwrap())
            .unwrap();
    doc["pages"].as_array().unwrap().clone()
}

pub fn id_of(path: &str) -> i64 {
    pages()
        .iter()
        .position(|p| p["path"] == path)
        .unwrap_or_else(|| panic!("{path}")) as i64
        + 1
}

fn lit(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("'{}'", s.replace('\'', "''")),
        other => format!("'{}'", other.to_string().replace('\'', "''")),
    }
}

/// Speicherung der KI-Eingaben in der Fixture-Datei.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inputs {
    /// „KI-Eingaben speichern“ an: Seitentext (mit MOCK-ID) und `html_lang` aus `pages.json` in `page_ai_inputs`.
    Stored,
    /// Weder gespeicherte KI-Eingaben noch gespeichertes HTML.
    None,
}

/// Crawl-Datei `Completed` mit den Fixture-Seiten (URL-IDs 1 … n in Fixture-Reihenfolge), Vorschläge für Title und Meta
/// Description im Profil aktiv.
pub fn crawl(path: &Path, inputs: Inputs) {
    use os_model::time::{IdSource, SeededIds};
    let created = os_model::Timestamp::from_db("2026-11-26T08:00:00.000Z").unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.suggestions.title = true;
    cfg.ai.suggestions.meta = true;
    let f = CrawlFile::create(
        path,
        &os_store::CrawlInit {
            crawl_id: SeededIds::new(71).new_crawl_id(created),
            mode: os_model::CrawlMode::Spider,
            start_url: Some(format!("{BASE}/")),
            list_source: None,
            project: "N01".into(),
            name: "ai-suggestions".into(),
            config: cfg,
            created_at: created,
        },
        os_store::StorageProfile::Balanced,
    )
    .unwrap();
    for (i, p) in pages().iter().enumerate() {
        let address = format!("{BASE}{}", p["path"].as_str().unwrap());
        let text = |k: &str| p[k].as_str().map(|s| s.to_string());
        let len = |v: &Option<String>| v.as_ref().map(|s| json!(s.chars().count()));
        let px = |v: &Option<String>, size| v.as_ref().map(|s| json!(ui038(s, size)));
        let (title, meta, h1) = (text("title"), text("meta"), text("h1"));
        let indexable = p["indexable"].as_bool().unwrap_or(true);
        let values = [
            json!(i + 1),
            json!(address),
            json!(address.len()),
            json!(if indexable {
                "Indexable"
            } else {
                "Non-Indexable"
            }),
            json!(if indexable {
                Value::Null
            } else {
                json!("noindex")
            }),
            json!(title.is_some() as i64),
            json!(title),
            len(&title).unwrap_or(Value::Null),
            px(&title, 20.0).unwrap_or(Value::Null),
            json!(meta.is_some() as i64),
            json!(meta),
            len(&meta).unwrap_or(Value::Null),
            px(&meta, 14.0).unwrap_or(Value::Null),
            json!(h1.is_some() as i64),
            json!(h1),
            len(&h1).unwrap_or(Value::Null),
        ];
        let v: Vec<String> = values.iter().map(lit).collect();
        f.conn()
            .execute_batch(&format!(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,
                   content_class,content_type,status_code,status,indexability,indexability_status,title_count,title_1,
                   title_1_len,title_1_px,meta_desc_count,meta_desc_1,meta_desc_1_len,meta_desc_1_px,h1_count,h1_1,h1_1_len)
                 VALUES({id},{a},{a},'{BASE}',1,'Done','Seed',1,{l},'HTML','text/html; charset=utf-8',200,'OK',{rest});",
                id = v[0],
                a = v[1],
                l = v[2],
                rest = v[3..].join(","),
            ))
            .unwrap();
        if inputs == Inputs::Stored {
            os_store::ai::inputs::write(
                f.conn(),
                i as i64 + 1,
                &os_store::ai::inputs::StoredInputs {
                    page_text: text("text"),
                    html_lang: text("lang"),
                    ..Default::default()
                },
            )
            .unwrap();
        }
    }
    f.set_meta("state", "Completed").unwrap();
    f.set_meta("end_reason", "queue_empty").unwrap();
    f.checkpoint_and_truncate().unwrap();
}

pub struct Mock {
    pub mock: AiMock,
    pub server: MockServer,
}

impl Mock {
    pub async fn start() -> Self {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Self { mock, server }
    }
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.server.addr())
    }
    /// Requests an `/openai/v1/responses` (Vorschläge).
    pub fn responses(&self) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.path == RESPONSES)
            .collect()
    }
    pub fn held(&self) -> usize {
        self.responses()
            .iter()
            .filter(|r| r.held && !r.aborted)
            .count()
    }
    async fn control(&self, path: &str, body: Value) {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(self.url(path))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success());
    }
    pub async fn hold(&self, count: usize) {
        self.control(
            "/__mock/scenario",
            json!({"provider": "openai", "scenario": "hold", "count": count}),
        )
        .await;
    }
    pub async fn release(&self, count: usize) {
        self.control(
            "/__mock/release",
            json!({"provider": "openai", "count": count}),
        )
        .await;
    }
}

pub async fn until(what: &str, pred: impl Fn() -> bool) {
    for _ in 0..3000 {
        if pred() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nicht erreicht: {what}");
}

/// App unter `home`: Schalter „KI (Vorschau)“ an, OpenAI auf den Mock mit `concurrency` gleichzeitigen Anfragen,
/// Bestätigungsschwelle `threshold` µUSD, Schwärzung aus, erfundener OpenAI-Schlüssel.
pub fn app(home: &Path, mock: &Mock, threshold: u64, concurrency: u16) -> App {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(threshold);
    s.ai_app.redact_personal_data = false;
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        os_model::config::ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: concurrency,
            base_url: Some(mock.url("/openai/v1")),
            ..Default::default()
        },
    );
    s.save(home).unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", "sk-TEST-N01-C2");
    App::new(AppConfig::new(home).with_secrets(secrets)).expect("App startet")
}

/// Einwilligung je Installation (AI-018) für die Vorschläge (OpenAI, `suggest-title`/`suggest-meta`).
pub fn grant(app: &App, elements: &[Element]) {
    let gate = os_app::commands::ai_consent::consent_gate(app).unwrap();
    for e in elements {
        gate.grant(
            os_ai::policy::ConsentKey::new("openai", e.task().as_str(), e.fields()),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    }
}

pub fn open_in(app: &App, path: &Path) {
    let cfg = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let key = CrawlKey("n01-suggest".into());
    app.register_crawl(key.clone(), path.to_path_buf());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.to_path_buf(),
            config: Arc::new(cfg),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

pub fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

pub async fn call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(ctx(), name, args).await
}

pub async fn wait_op(app: &App, handle: &Value) -> os_app::dto::OpStatus {
    let id = handle["opId"]
        .as_str()
        .unwrap_or_else(|| panic!("OpHandle: {handle}"))
        .to_string();
    let status = tokio::time::timeout(Duration::from_secs(60), app.ops().wait(&id))
        .await
        .expect("Operation endet")
        .expect("Operation bekannt");
    assert_eq!(status.state, OpState::Done, "{status:?}");
    status
}

/// Ergebnis einer beendeten Operation.
pub async fn result_of(app: &App, handle: &Value) -> Value {
    wait_op(app, handle)
        .await
        .result
        .expect("Ergebnis der Operation")
}

pub fn record(path: &Path, url: &str, element: Element) -> Option<ElementRecord> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    store::load(f.conn(), id_of(url), element.id()).unwrap()
}

pub fn meta(path: &Path, key: &str) -> String {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .get_meta(key)
        .unwrap()
        .unwrap_or_default()
}

/// Gültiger Kandidat 1 eines Eintrags.
pub fn first(r: &ElementRecord) -> &str {
    r.selected_candidate()
        .map(|c| c.value.as_str())
        .unwrap_or("")
}

pub fn violations_of<'a>(r: &'a ElementRecord, value: &str) -> &'a [String] {
    &r.candidates
        .iter()
        .find(|c| c.value == value)
        .unwrap_or_else(|| panic!("{value} fehlt: {r:?}"))
        .violations
}
