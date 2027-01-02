//! Hilfen der unabhängigen Abnahmetests zu M4-P02a (eigene KI-Prompts): Seiten mit eindeutigen Markern je Feld, Crawl-Datei,
//! Umgebung gegen den ai-mock und ein eigener kleiner HTTP-Server für Antworten, die der ai-mock nicht kennt.
#![allow(
    dead_code,
    unused_imports,
    clippy::disallowed_types,
    clippy::disallowed_methods
)]
#[path = "../custom_support.rs"]
pub mod cs;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub use cs::rs::d01::{self, Mock};
pub use cs::rs::tmp;
use os_ai::catalog::{AvailableModel, ProviderState};
use os_ai::cost::{PriceSource, Rates};
use os_ai::decisions::exec::{PriceLookup, Selection};
use os_ai::provider::Capabilities;
use os_ai::run::{JobConfirmation, RunEnv};
use os_ai::tasks::prompts::run::{estimate_prompts, run_prompts, PromptsJob, PromptsOutcome};
use os_model::ai::prompts::{read_prompts, PromptPage, PromptPageReader, UrlDetail};
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use os_store::ai::prompt_results as store;
use os_store::ai::requests::{self, LoggedRequest, RequestFilter};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const RESPONSES: &str = "/openai/v1/responses";
pub const EMBEDDINGS: &str = "/openai/v1/embeddings";
pub const MODERATIONS: &str = "/openai/v1/moderations";
pub const MESSAGES: &str = "/anthropic/v1/messages";
pub const OLLAMA: &str = "/ollama/api/chat";

/// Preis je Modell; ein Modell ohne Eintrag hat keinen Preis.
pub struct Prices(pub BTreeMap<String, Rates>);
impl PriceLookup for Prices {
    fn rates(&self, _provider: &str, model: &str, _endpoint: &str) -> Option<Rates> {
        self.0.get(model).cloned()
    }
}

fn usd(input: &str, output: &str) -> Rates {
    Rates::per_million(input, output, PriceSource::Table).unwrap()
}

fn available(
    provider: &str,
    id: &str,
    endpoint: &str,
    local: bool,
    max: Option<u64>,
) -> AvailableModel {
    let embeddings = endpoint == "embeddings";
    AvailableModel {
        model: d01::model(
            provider,
            id,
            endpoint,
            Capabilities {
                text: !embeddings,
                structured_output: !embeddings,
                embeddings,
                ..d01::caps(false, false, local)
            },
        ),
        max_output_tokens: max,
    }
}

/// Umgebung mit OpenAI, Anthropic und Ollama gegen den Mock, eine gleichzeitige Anfrage, Schwärzung aus, Einwilligung erteilt.
/// Preis von `m-chat`: Eingabe 0, Ausgabe 1 USD je 1 Mio. Mit `max_tokens = n` beträgt die Reservierung damit n µUSD.
pub fn env(mock: &Mock) -> RunEnv {
    env_with(mock, &[], cs::Names::mock())
}

pub fn env_with(
    mock: &Mock,
    endpoints: &[os_model::config::CustomEndpoint],
    names: Arc<cs::Names>,
) -> RunEnv {
    let mut e = cs::env(
        mock,
        &["openai", "anthropic"],
        endpoints,
        &cs::keys(),
        names,
    );
    let state = |models: Vec<AvailableModel>| ProviderState {
        has_key: true,
        models,
    };
    e.provider_states.insert(
        "openai".into(),
        state(vec![
            available("openai", "m-chat", "responses", false, None),
            available("openai", "m-chat-b", "responses", false, None),
            available("openai", "m-small", "responses", false, Some(4_000)),
            available("openai", "m-unpriced", "responses", false, None),
            available("openai", "m-embed", "embeddings", false, None),
        ]),
    );
    e.provider_states.insert(
        "anthropic".into(),
        state(vec![available(
            "anthropic",
            "mock-claude",
            "messages",
            false,
            Some(8_192),
        )]),
    );
    e.provider_states.insert(
        "ollama".into(),
        state(vec![
            available("ollama", "mock-llama", "chat-completions", true, None),
            available("ollama", "mock-embed", "embeddings", true, None),
        ]),
    );
    e.providers.ollama = true;
    let prices = Arc::new(Prices(BTreeMap::from([
        ("m-chat".into(), usd("0", "1")),
        ("m-chat-b".into(), usd("0", "1")),
        ("m-small".into(), usd("0", "1")),
        ("m-embed".into(), usd("1", "0")),
        ("mock-claude".into(), usd("1", "5")),
    ])));
    let settings = os_model::config::AiAppSettings {
        custom_endpoints: endpoints.to_vec(),
        ..Default::default()
    };
    e.prices = os_ai::run::env::with_custom_prices(prices, &settings);
    e
}

/// Bis zu `n` gleichzeitige Anfragen.
pub fn parallel(mut e: RunEnv, n: u32) -> RunEnv {
    e.concurrency = n as usize;
    e.limits.default_provider.concurrent_requests = n;
    for v in e.limits.providers.values_mut() {
        v.concurrent_requests = n;
    }
    e
}

/// Seite mit einem eindeutigen Marker je Feld.
pub fn page(id: i64) -> PromptPage {
    let details = [
        (
            UrlDetail::Address,
            format!("https://shop.test/mark-url/{id}"),
        ),
        (UrlDetail::Title1, format!("MARK-TITLE-{id}")),
        (UrlDetail::MetaDescription1, format!("MARK-META-{id}")),
        (UrlDetail::H1First, format!("MARK-HEADONE-{id}")),
        (UrlDetail::H2First, format!("MARK-HEADTWO-{id}")),
        (UrlDetail::WordCount, "4711".to_string()),
    ];
    PromptPage {
        url_id: id,
        details: details.into_iter().collect(),
        page_text: Some(format!("MARK-TEXT-{id}")),
        html: Some(format!("<b>MARK-HTML-{id}</b>")),
        extractions: BTreeMap::from([("Preis".to_string(), format!("MARK-PRICE-{id}"))]),
    }
}

pub fn pages(n: i64) -> Vec<PromptPage> {
    (1..=n).map(page).collect()
}

pub fn text_page(id: i64, text: &str) -> PromptPage {
    PromptPage {
        page_text: Some(text.to_string()),
        ..page(id)
    }
}

/// Abgeschlossene Crawl-Datei mit den Seiten als interne HTML-URLs mit Status 200.
pub fn crawl(dir: &Path, pages: &[PromptPage]) -> PathBuf {
    let items: Vec<_> = pages
        .iter()
        .map(|p| d01::text_item(p.url_id, "x"))
        .collect();
    let (file, _) = d01::crawl_file(dir, &items);
    file.conn()
        .execute_batch(
            "UPDATE ai_runs SET ended_at = '2026-11-26T12:00:00Z'; \
             UPDATE urls SET content_class = 'HTML', status_code = 200;",
        )
        .unwrap();
    drop(file);
    dir.join("d01.ospider")
}

pub fn reader(pages: &[PromptPage]) -> PromptPageReader {
    let pages = pages.to_vec();
    Arc::new(move |_: &Path, _: &CrawlConfig, _: &_, ids: &[i64]| {
        Ok(pages
            .iter()
            .filter(|p| ids.contains(&p.url_id))
            .cloned()
            .collect())
    })
}

/// Chat-Prompt mit Eingabe Seitentext; `extra` überschreibt Felder.
pub fn prompt(id: &str, extra: Value) -> Value {
    let mut p = json!({
        "id": id, "name": format!("Name {id}"), "provider": "openai", "category": "chat", "model": "m-chat",
        "input": {"type": "pageText"}, "prompt": "Fasse zusammen.",
        "parameters": [{"name": "max_tokens", "value": 1000}],
    });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

pub fn embed_prompt(id: &str, extra: Value) -> Value {
    let mut p = json!({
        "id": id, "name": format!("Name {id}"), "provider": "openai", "category": "embeddings", "model": "m-embed",
        "input": {"type": "pageText"},
    });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

pub fn moderation_prompt(id: &str) -> Value {
    json!({"id": id, "name": format!("Name {id}"), "provider": "openai", "category": "moderation",
           "model": "omni-moderation-latest", "input": {"type": "pageText"}})
}

pub fn ollama_prompt(id: &str) -> Value {
    prompt(
        id,
        json!({"provider": "ollama", "model": "mock-llama", "parameters": []}),
    )
}

pub fn config(prompts: &[Value]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.extraction.store_html = true;
    cfg.ai.prompts = prompts.to_vec();
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Preis".into(),
        mode: os_model::ExtractorMode::Css,
        expression: ".preis".into(),
        ..Default::default()
    });
    cfg
}

pub fn budget(mut cfg: CrawlConfig, micro: u64) -> CrawlConfig {
    cfg.ai.budget.crawl = MicroUsd(micro);
    cfg
}

pub fn job(
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PromptPage],
    selection: Selection,
) -> PromptsJob {
    PromptsJob {
        crawl_path: path.to_path_buf(),
        config: cfg.clone(),
        only: Vec::new(),
        pages: reader(pages),
        confirmation: JobConfirmation::Unconfirmed,
        selection,
    }
}

/// Lauf ohne „Starten“.
pub async fn run(
    env: &RunEnv,
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PromptPage],
) -> PromptsOutcome {
    select(env, path, cfg, pages, Selection::Open).await
}

pub async fn select(
    env: &RunEnv,
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PromptPage],
    selection: Selection,
) -> PromptsOutcome {
    let out = run_prompts(env, &job(path, cfg, pages, selection))
        .await
        .unwrap();
    assert_eq!(out.commit_errors, Vec::<String>::new());
    out
}

/// Lauf nach „Starten“. Nötig für kleine Budgets: Über 50 % des Restbudgets verlangt AI-012 immer eine Bestätigung.
pub async fn run_confirmed(
    env: &RunEnv,
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PromptPage],
    selection: Selection,
) -> PromptsOutcome {
    let mut job = job(path, cfg, pages, selection);
    job.confirmation = JobConfirmation::Confirmed;
    let out = run_prompts(env, &job).await.unwrap();
    assert_eq!(out.commit_errors, Vec::<String>::new());
    out
}

/// Zahl der Requests laut Voranschlag, je Aufgabe `prompt:<id>`.
pub fn estimated(
    env: &RunEnv,
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PromptPage],
) -> BTreeMap<String, u64> {
    estimate_prompts(env, &job(path, cfg, pages, Selection::Open))
        .unwrap()
        .into_iter()
        .map(|r| (r.estimate.task, r.requests))
        .collect()
}

pub fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadWrite).unwrap()
}

/// Status und Ergebnis je URL eines Prompts im Stand der Konfiguration.
pub fn results(path: &Path, cfg: &CrawlConfig, id: &str) -> BTreeMap<i64, (String, Option<Value>)> {
    let entry = read_prompts(cfg, &cfg.ai.prompts)
        .into_iter()
        .find(|p| p.id == id)
        .unwrap();
    let version = store::version_of(entry.def.as_ref().unwrap());
    store::list(open(path).conn(), id, &version)
        .unwrap()
        .into_iter()
        .map(|r| (r.url_id, (r.status, r.result)))
        .collect()
}

/// Statuswerte in der Reihenfolge der URLs.
pub fn statuses(path: &Path, cfg: &CrawlConfig, id: &str) -> Vec<String> {
    results(path, cfg, id).into_values().map(|r| r.0).collect()
}

/// Protokollzeilen mit gesendetem Request.
pub fn logged(path: &Path) -> Vec<LoggedRequest> {
    d01::logged(open(path).conn())
}

/// Alle Protokollzeilen als Text (Volltextsuche).
pub fn log_text(path: &Path) -> String {
    format!(
        "{:?}",
        requests::list(open(path).conn(), &RequestFilter::default()).unwrap()
    )
}

/// Summe der Ist-Kosten in µUSD.
pub fn cost(path: &Path) -> u64 {
    logged(path).iter().map(|r| r.record.cost.0).sum()
}

/// Gespeicherte Vektoren eines Prompts je URL.
pub fn vectors(path: &Path, id: &str) -> BTreeMap<i64, Vec<f32>> {
    let file = open(path);
    let mut out = BTreeMap::new();
    for set in os_store::ai::embeddings::sets(file.conn()).unwrap() {
        if set.source.prompt_id != id {
            continue;
        }
        for url_id in store::page_ids(file.conn()).unwrap() {
            if let Some(v) = store::vector(file.conn(), &set.source, url_id).unwrap() {
                out.insert(url_id, v);
            }
        }
    }
    out
}

/// Alle Zeichenketten eines JSON-Werts.
pub fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().flat_map(strings).collect(),
        Value::Object(o) => o.values().flat_map(strings).collect(),
        _ => Vec::new(),
    }
}

/// Prompt-Einträge (`input_text`) eines Requests an OpenAI Responses.
pub fn input_texts(body: &Value) -> Vec<String> {
    body["input"][0]["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["text"].as_str().unwrap().to_string())
        .collect()
}

/// Durchsucht alle Dateien unter `dir` nach `needle`.
pub fn files_contain(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            hits.extend(files_contain(&path, needle));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            if bytes.windows(needle.len()).any(|w| w == needle.as_bytes()) {
                hits.push(path);
            }
        }
    }
    hits
}

type Answer = dyn Fn(&str, &Value, usize) -> (u16, String) + Send + Sync;

/// Kleiner HTTP-Server auf dem eigenen Rechner: antwortet je Request mit `answer(Pfad, Body, laufende Nummer ab 0)`.
pub struct Raw {
    pub addr: SocketAddr,
    pub seen: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Raw {
    pub async fn start(
        answer: impl Fn(&str, &Value, usize) -> (u16, String) + Send + Sync + 'static,
    ) -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let (log, answer): (_, Arc<Answer>) = (seen.clone(), Arc::new(answer));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (log, answer) = (log.clone(), answer.clone());
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut chunk = [0u8; 16 * 1024];
                    let (head, length) = loop {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&chunk[..n]);
                        let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&data[..end]).to_string();
                        let length = head
                            .lines()
                            .filter_map(|l| l.split_once(':'))
                            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        data.drain(..end + 4);
                        break (head, length);
                    };
                    while data.len() < length {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&chunk[..n]);
                    }
                    let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                    let body: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
                    let number = {
                        let mut log = log.lock().unwrap();
                        log.push((path.clone(), body.clone()));
                        log.len() - 1
                    };
                    let (status, reply) = answer(&path, &body, number);
                    let head = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        reply.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(reply.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { addr, seen }
    }

    pub fn requests(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }

    /// Lenkt OpenAI auf diesen Server.
    pub fn as_openai(&self, mut env: RunEnv) -> RunEnv {
        env.providers
            .base_urls
            .insert("openai".into(), format!("http://{}/v1", self.addr));
        env
    }
}

/// Als Index in [`embedding_reply`]: Der Eintrag hat keinen `index`.
pub const NO_INDEX: usize = usize::MAX;

/// Antwort der Embeddings-Schnittstelle mit den Vektoren in der angegebenen Reihenfolge (Index, Werte).
pub fn embedding_reply(vectors: &[(usize, Vec<f64>)]) -> String {
    let data: Vec<Value> = vectors
        .iter()
        .map(|(i, v)| {
            let mut row = json!({"object": "embedding", "embedding": v});
            if *i != NO_INDEX {
                row["index"] = json!(i);
            }
            row
        })
        .collect();
    json!({"object": "list", "data": data, "model": "m", "usage": {"prompt_tokens": 1, "total_tokens": 1}})
        .to_string()
}

/// Texte eines Embedding-Requests.
pub fn embedding_texts(body: &Value) -> Vec<String> {
    match &body["input"] {
        Value::Array(a) => a.iter().map(|t| t.as_str().unwrap().to_string()).collect(),
        other => vec![other.as_str().unwrap().to_string()],
    }
}

/// Antwort von OpenAI Responses mit Text und gemeldeten Tokens.
pub fn responses_reply(text: &str, output_tokens: u64) -> String {
    json!({"id": "resp_x", "object": "response", "status": "completed", "model": "m",
           "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
           "usage": {"input_tokens": 10, "output_tokens": output_tokens,
                     "input_tokens_details": {"cached_tokens": 0}, "output_tokens_details": {"reasoning_tokens": 0}}})
    .to_string()
}
