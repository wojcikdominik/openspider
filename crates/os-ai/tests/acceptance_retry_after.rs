//! Unabhängige Abnahme des Fixes `fix/suggest-retry-after` (Q11-02), allein aus der Spec geschrieben:
//! 04 INTEG-005 (Wiederholung bei 429 und 500/502/503/504 mit Backoff und Jitter, `Retry-After` hat Vorrang; Sekunden oder
//! HTTP-Datum; Backoff ohne Kopf 0,8·2^(n−1) … min(60, 1,2·2^(n−1)) s; 5 Wiederholungen = 6 Requests), 08 AI-002 (529 wie
//! 503), AI-017 (führend ist INTEG-005), AI-020/AI-071 (Endstatus und Vorschlagslauf).
//!
//! Aufbau (eigene Hilfen, unabhängig von den Tests des Fixes):
//! - [`RecClock`]: Testuhr des Limiters, die jede Wartezeit **zählt** und virtuell vergehen lässt (keine Wanduhr gegen eine
//!   feste Grenze, CLAUDE.md „Zeitbudgets“); nur genau der Request-Timeout wartet echt (wird nie erreicht).
//! - [`Gate`]: kleiner HTTP-Server auf 127.0.0.1 vor dem ai-mock. Er beantwortet die nächsten POST-Requests mit vorgegebenen
//!   Fehlern (Status, `Retry-After` als Zahl oder HTTP-Datum, Fehlerkörper in der Form des Anbieters) und reicht danach
//!   alles an den ai-mock (`os-testsite`) durch. So sind alle Status und beide Kopfformen für alle Anbieter prüfbar.
//! - Vorschlagslauf über `tasks::suggest::Engine` (Weg der App, `os-app` `commands::ai_suggest::run_element`), KI-Analyse
//!   über denselben Aufruf wie `decisions::exec` (`Limiter::run_classified` mit `send` des Adapters bzw. `run` des
//!   OpenAI-Responses-Adapters).
//! - Seiten und Crawl-Datei aus den Test-Hilfen von M4-V01 (`suggest_support.rs`, unverändert eingebunden).
//!
//! acceptance: independent
#[path = "suggest_support.rs"]
#[allow(unused_imports)]
mod sup;

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig, ApiKey as AnthropicKey};
use os_ai::adapters::ollama::{self, OllamaAdapter, OllamaConfig};
use os_ai::adapters::openai_responses::{
    ApiKey as OpenAiKey, OpenAiAccount, OpenAiConfig, OpenAiHttp, OpenAiResponses,
    RESPONSES_CAPABILITIES,
};
use os_ai::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig};
use os_ai::cache::CacheOptions;
use os_ai::catalog::{AnswerTokens, Endpoint, ModelRef, ReasoningChoice, TaskPlan};
use os_ai::limits::{
    BreakerEffect, FixedJitter, JitterSource, LimitClock, Limiter, LimitsConfig, ProviderLimits,
    RandomJitter, RequestSpec,
};
use os_ai::policy::{ConsentGate, RedactionSettings, Redactor};
use os_ai::provider::{
    AiProvider, Capabilities, CapabilitySource, Input, Model, ReasoningLevel, Request,
};
use os_ai::tasks::suggest::{
    Element, ElementJob, ElementLimits, Engine, FileStore, NoStyleRules, RunControl, RunSummary,
    SiteIndex, SuggestOptions,
};
use os_ai::PreviewSwitch;
use os_model::budget::{BudgetLedger, BudgetLimits, BudgetSnapshot};
use os_model::CrawlConfig;
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Request-Timeout aller Anbieter im Test; nur genau diese Dauer wartet die Testuhr echt.
const TIMEOUT: Duration = Duration::from_millis(600_123);
/// Wanduhr der Testuhr beim Start: 2026-12-07T10:00:00Z (ganze Sekunde).
const WALL: i64 = 1_796_637_600_000;
/// Erfundene Testschlüssel.
const KEY: &str = "sk-ACC-RETRY-fake-0000";

/// Statuswerte, die nach INTEG-005 bzw. AI-002 wiederholt werden.
const STATUSES: [u16; 6] = [429, 500, 502, 503, 504, 529];

// ---------------------------------------------------------------------------------------------------------------------
// Testuhr

/// Zählt jede Wartezeit des Limiters und lässt sie sofort virtuell vergehen.
struct RecClock {
    now: Mutex<Duration>,
    sleeps: Mutex<Vec<Duration>>,
}

impl RecClock {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new(Duration::ZERO),
            sleeps: Mutex::new(Vec::new()),
        })
    }
    fn sleeps(&self) -> Vec<Duration> {
        self.sleeps.lock().unwrap().clone()
    }
}

impl LimitClock for RecClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap()
    }
    fn wall_unix_millis(&self) -> i64 {
        WALL + i64::try_from(self.now().as_millis()).unwrap()
    }
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        if duration == TIMEOUT {
            return Box::pin(tokio::time::sleep(duration));
        }
        self.sleeps.lock().unwrap().push(duration);
        *self.now.lock().unwrap() += duration;
        Box::pin(tokio::task::yield_now())
    }
}

fn limiter(clock: Arc<RecClock>, jitter: Arc<dyn JitterSource>) -> Arc<Limiter> {
    // INTEG-005-Standard (5 Wiederholungen, Backoff 1 s · 2^(n−1), Obergrenze 60 s, ±20 %), Timeout als Marke.
    let mut config = LimitsConfig::default();
    let limits = ProviderLimits {
        concurrent_requests: 1,
        timeout: TIMEOUT,
    };
    config.default_provider = limits;
    for p in ["openai", "anthropic", "openrouter", "ollama"] {
        config.providers.insert(p.into(), limits);
    }
    Arc::new(Limiter::with_jitter(config, clock, jitter))
}

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

// ---------------------------------------------------------------------------------------------------------------------
// HTTP-Server vor dem ai-mock

#[derive(Debug, Clone)]
struct Canned {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

/// Fehlerantwort in der Form des Anbieters; `retry_after` wird unverändert als Kopf gesendet.
fn error(provider: Prov, status: u16, retry_after: Option<&str>) -> Canned {
    let kind = match status {
        429 => "rate_limit_error",
        529 => "overloaded_error",
        _ => "api_error",
    };
    let body = match provider {
        Prov::Anthropic => {
            serde_json::json!({"type": "error", "error": {"type": kind, "message": "acc temporary"}})
        }
        Prov::Ollama => serde_json::json!({"error": "acc temporary"}),
        Prov::OpenAi | Prov::OpenRouter => {
            serde_json::json!({"error": {"type": kind, "message": "acc temporary", "code": null}})
        }
    };
    Canned {
        status,
        headers: retry_after
            .map(|v| vec![("retry-after".to_string(), v.to_string())])
            .unwrap_or_default(),
        body: body.to_string(),
    }
}

struct Gate {
    addr: SocketAddr,
    script: Arc<Mutex<VecDeque<Canned>>>,
    log: Arc<Mutex<Vec<(String, String)>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Gate {
    async fn start(upstream: SocketAddr, script: Vec<Canned>) -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let script = Arc::new(Mutex::new(script.into_iter().collect::<VecDeque<_>>()));
        let log = Arc::new(Mutex::new(Vec::new()));
        let (s, l) = (script.clone(), log.clone());
        let task = tokio::spawn(async move {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            while let Ok((sock, _)) = listener.accept().await {
                tokio::spawn(handle(sock, upstream, s.clone(), l.clone(), client.clone()));
            }
        });
        Self {
            addr,
            script,
            log,
            task,
        }
    }
    fn base(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    /// Gesendete POST-Requests (Versuche an den Anbieter).
    fn posts(&self) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == "POST")
            .count()
    }
    fn pending(&self) -> usize {
        self.script.lock().unwrap().len()
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

async fn handle(
    mut sock: tokio::net::TcpStream,
    upstream: SocketAddr,
    script: Arc<Mutex<VecDeque<Canned>>>,
    log: Arc<Mutex<Vec<(String, String)>>>,
    client: reqwest::Client,
) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 16 * 1024];
    let head_end = loop {
        let n = match sock.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = find(&buf, b"\r\n\r\n") {
            break p + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").to_string();
    let mut headers = Vec::new();
    let mut len = 0usize;
    for line in lines.filter(|l| !l.is_empty()) {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim().to_string(), v.trim().to_string());
            if k.eq_ignore_ascii_case("content-length") {
                len = v.parse().unwrap_or(0);
            }
            headers.push((k, v));
        }
    }
    while buf.len() < head_end + len {
        let n = match sock.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = buf[head_end..head_end + len].to_vec();
    log.lock().unwrap().push((method.clone(), path.clone()));
    let canned = if method == "POST" {
        script.lock().unwrap().pop_front()
    } else {
        None
    };
    let (status, extra, out) = match canned {
        Some(c) => (
            c.status,
            [
                vec![("content-type".to_string(), "application/json".to_string())],
                c.headers,
            ]
            .concat(),
            c.body.into_bytes(),
        ),
        None => {
            let mut rb = client.request(
                reqwest::Method::from_bytes(method.as_bytes()).unwrap(),
                format!("http://{upstream}{path}"),
            );
            for (k, v) in &headers {
                let lower = k.to_ascii_lowercase();
                if !["host", "content-length", "connection", "transfer-encoding"]
                    .contains(&lower.as_str())
                {
                    rb = rb.header(k, v);
                }
            }
            let resp = rb.body(body).send().await.unwrap();
            let status = resp.status().as_u16();
            let ct = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();
            let bytes = resp.bytes().await.unwrap().to_vec();
            (status, vec![("content-type".to_string(), ct)], bytes)
        }
    };
    let mut response = format!(
        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n",
        out.len()
    );
    for (k, v) in extra {
        response.push_str(&format!("{k}: {v}\r\n"));
    }
    response.push_str("\r\n");
    let _ = sock.write_all(response.as_bytes()).await;
    let _ = sock.write_all(&out).await;
    let _ = sock.shutdown().await;
}

// ---------------------------------------------------------------------------------------------------------------------
// Anbieter

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prov {
    OpenAi,
    Anthropic,
    OpenRouter,
    Ollama,
}

const PROVIDERS: [Prov; 4] = [
    Prov::OpenAi,
    Prov::Anthropic,
    Prov::OpenRouter,
    Prov::Ollama,
];

fn text_caps() -> Capabilities {
    Capabilities {
        text: true,
        structured_output: true,
        ..Capabilities::default()
    }
}

impl Prov {
    fn id(self) -> &'static str {
        match self {
            Prov::OpenAi => "openai",
            Prov::Anthropic => "anthropic",
            Prov::OpenRouter => "openrouter",
            Prov::Ollama => "ollama",
        }
    }
    fn model(self) -> Model {
        let (id, endpoint, caps, source) = match self {
            Prov::OpenAi => (
                "gpt-6-luna",
                "responses",
                RESPONSES_CAPABILITIES,
                CapabilitySource::ModelCatalog,
            ),
            Prov::Anthropic => (
                "mock-claude",
                "messages",
                text_caps(),
                CapabilitySource::AnthropicModels,
            ),
            Prov::OpenRouter => (
                "mock/text",
                "chat-completions",
                text_caps(),
                CapabilitySource::OpenRouterModels,
            ),
            Prov::Ollama => (
                "mock-llama",
                ollama::ENDPOINT,
                ollama::default_capabilities(),
                CapabilitySource::ModelCatalog,
            ),
        };
        Model {
            provider: self.id().into(),
            id: id.into(),
            endpoint: endpoint.into(),
            capabilities: caps,
            capability_source: source,
            reasoning_levels: Vec::new(),
        }
    }
    fn endpoint(self) -> Endpoint {
        match self {
            Prov::OpenAi => Endpoint::Responses,
            Prov::Anthropic => Endpoint::Messages,
            Prov::OpenRouter | Prov::Ollama => Endpoint::ChatCompletions,
        }
    }
    fn plan(self, element: Element) -> TaskPlan {
        let model = self.model();
        TaskPlan {
            task: element.task(),
            model_ref: ModelRef::new(self.id(), &model.id, self.endpoint()),
            model,
            candidate_index: 0,
            reasoning: ReasoningChoice {
                requested: ReasoningLevel::ModelDefault,
                effective: ReasoningLevel::ModelDefault,
                dropdown: vec![ReasoningLevel::ModelDefault],
                warning: None,
            },
            answer_tokens: Some(AnswerTokens::Fixed(512)),
            model_output_limit: None,
            user_max_tokens: None,
        }
    }
}

/// Adapter des Anbieters gegen den [`Gate`]; der Limiter liefert dem Adapter die Wanduhr (HTTP-Datum).
enum Adapter {
    OpenAi(OpenAiResponses),
    Anthropic(AnthropicAdapter),
    OpenRouter(OpenRouterAdapter),
    Ollama(OllamaAdapter),
}

impl Adapter {
    fn new(p: Prov, gate: &Gate, limiter: &Arc<Limiter>) -> Self {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        match p {
            Prov::OpenAi => Adapter::OpenAi(OpenAiResponses::new(
                OpenAiHttp::new(
                    client,
                    OpenAiConfig::new(OpenAiKey::new(KEY)).with_base_url(gate.base("/openai/v1")),
                    OpenAiAccount::new(),
                )
                .with_limiter(limiter.clone()),
            )),
            Prov::Anthropic => Adapter::Anthropic(
                AnthropicAdapter::new(
                    client,
                    AnthropicConfig::new(AnthropicKey::new(KEY))
                        .with_base_url(gate.base("/anthropic")),
                )
                .with_limiter(limiter.clone()),
            ),
            Prov::OpenRouter => Adapter::OpenRouter(
                OpenRouterAdapter::new(
                    client,
                    OpenRouterConfig::new(AnthropicKey::new(KEY))
                        .with_base_url(gate.base("/openrouter/api/v1")),
                )
                .with_limiter(limiter.clone()),
            ),
            Prov::Ollama => Adapter::Ollama(OllamaAdapter::new(
                client,
                OllamaConfig::new().with_base_url(gate.base("/ollama")),
            )),
        }
    }
    fn provider(&self) -> &dyn AiProvider {
        match self {
            Adapter::OpenAi(a) => a,
            Adapter::Anthropic(a) => a,
            Adapter::OpenRouter(a) => a,
            Adapter::Ollama(a) => a,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Läufe

/// Ergebnis eines Laufs: gezählte Wartezeiten, Versuche am Anbieter, Endstatus, Protokoll und Budget.
#[derive(Debug)]
struct Outcome {
    sleeps: Vec<Duration>,
    posts: usize,
    unused_script: usize,
    summary: Option<RunSummary>,
    log: Vec<os_store::ai::requests::LoggedRequest>,
    budget: Option<BudgetSnapshot>,
}

impl Outcome {
    fn waited(&self) -> Duration {
        self.sleeps.iter().sum()
    }
    /// `Retries` der ersten Protokollzeile (Request der ersten Runde).
    fn first_retries(&self) -> u32 {
        self.log
            .iter()
            .min_by_key(|r| r.id)
            .map(|r| r.record.retries)
            .expect("eine Protokollzeile")
    }
    fn statuses(&self) -> BTreeMap<String, usize> {
        self.summary.as_ref().unwrap().statuses.clone()
    }
}

/// Seite der V01-Fixture je Element: Title `/a/` (v01-a), Meta Description `v01-m1` (Kandidaten passender Länge).
fn mock_id(element: Element) -> &'static str {
    match element {
        Element::Title => "v01-a",
        Element::MetaDescription => "v01-m1",
        _ => unreachable!("nur Title und Meta Description"),
    }
}

/// Vorschlagslauf eines Elements für eine Seite über `Engine` (Weg der App).
async fn suggest(
    p: Prov,
    element: Element,
    script: Vec<Canned>,
    jitter: Arc<dyn JitterSource>,
) -> Outcome {
    let mock = AiMock::fixtures().expect("ai-mock-Fragmente");
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let gate = Gate::start(server.addr(), script).await;
    let clock = RecClock::new();
    let limiter = limiter(clock.clone(), jitter);
    let adapter = Adapter::new(p, &gate, &limiter);

    let dir = sup::TempDir::new("acc-retry-after");
    let pages = sup::pages();
    let file = sup::crawl_file(&dir.0, &pages);
    let ledger = os_store::ai::budget::open_ledger(
        file.conn(),
        BudgetLimits {
            unlimited: true,
            ..BudgetLimits::default()
        },
        &[],
    )
    .unwrap();
    let store = FileStore::new(file);
    let inputs = sup::inputs(&pages, &BTreeMap::new());
    let idx = pages
        .iter()
        .position(|pg| pg.mock_id == mock_id(element))
        .expect("Seite der Fixture");
    let page = [inputs[idx].clone()];
    let index = SiteIndex::from_pages(&sup::page_rows(&pages));
    let plan = p.plan(element);
    let rates = sup::rates();
    let consent = ConsentGate::cli(true);
    let redactor = Redactor::new(RedactionSettings::default());
    let control = RunControl::default();
    let mclock = sup::clock();
    let engine = Engine {
        switch: PreviewSwitch::ON,
        consent: &consent,
        redactor: &redactor,
        provider: adapter.provider(),
        limiter: &limiter,
        ledger: &ledger,
        plan: &plan,
        price: os_ai::cost::PriceBasis::Rates(&rates),
        store: &store,
        meter: &sup::fake_px,
        style: &NoStyleRules,
        clock: &mclock,
        control: &control,
        run_id: 1,
        base_url: gate.base("/"),
        cache: CacheOptions::default(),
        schema_overhead_tokens: 80,
        workers: 1,
    };
    let summary = engine
        .run(&ElementJob {
            element,
            pages: &page,
            index: &index,
            limits: ElementLimits::from_config(element, &CrawlConfig::default()),
            options: SuggestOptions::default(),
        })
        .await
        .expect("Lauf startet");
    let log = store.with(|f| {
        os_store::ai::requests::list(
            f.conn(),
            &os_store::ai::requests::RequestFilter {
                task: Some(element.task().as_str().into()),
                ..Default::default()
            },
        )
        .unwrap()
    });
    let budget = ledger.snapshot().ok();
    Outcome {
        sleeps: clock.sleeps(),
        posts: gate.posts(),
        unused_script: gate.pending(),
        summary: Some(summary),
        log,
        budget,
    }
}

/// KI-Analyse-Weg (wie `decisions::exec`): ein Eintrag über `Limiter::run_classified` mit `send` des Adapters bzw. `run`
/// des Responses-Adapters (beide Wege der KI-Analyse).
async fn analysis(p: Prov, script: Vec<Canned>, jitter: Arc<dyn JitterSource>) -> Outcome {
    let mock = AiMock::fixtures().expect("ai-mock-Fragmente");
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let gate = Gate::start(server.addr(), script).await;
    let clock = RecClock::new();
    let limiter = limiter(clock.clone(), jitter);
    let adapter = Adapter::new(p, &gate, &limiter);
    let request = Request {
        model: p.model(),
        required: Capabilities {
            text: true,
            ..Capabilities::default()
        },
        input: vec![Input::Text {
            text: "MOCK-ID:v01-a Wanderschuhe".into(),
        }],
        instructions: "Antworte knapp.".into(),
        questions: Vec::new(),
        response_schema: None,
        max_tokens: Some(256),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    };
    let spec = RequestSpec::new(p.id(), request.model.id.clone(), 100);
    match &adapter {
        Adapter::OpenAi(a) => {
            let _ = a.run(&limiter, &request, 100).await;
        }
        Adapter::Anthropic(a) => {
            let _ = limiter
                .run_classified(&spec, |_| a.send(&request, None), |_| BreakerEffect::Reset)
                .await;
        }
        Adapter::OpenRouter(a) => {
            let _ = limiter
                .run_classified(&spec, |_| a.send(&request, None), |_| BreakerEffect::Reset)
                .await;
        }
        Adapter::Ollama(a) => {
            let _ = a.run(&limiter, &request, None, 100).await;
        }
    }
    Outcome {
        sleeps: clock.sleeps(),
        posts: gate.posts(),
        unused_script: gate.pending(),
        summary: None,
        log: Vec::new(),
        budget: None,
    }
}

fn half() -> Arc<dyn JitterSource> {
    Arc::new(FixedJitter(0.5))
}

/// IMF-fixdate (RFC 9110) der Testwanduhr + `offset` Sekunden; eigene Umrechnung für die Testwerte vom 07.12.2026.
fn http_date(offset: u64) -> String {
    // WALL = Mon, 07 Dec 2026 10:00:00 GMT; Offsets im Test < 60 s.
    assert!(offset < 60);
    format!("Mon, 07 Dec 2026 10:00:{offset:02} GMT")
}

fn errors(p: Prov, status: u16, n: usize, retry_after: Option<&str>) -> Vec<Canned> {
    (0..n).map(|_| error(p, status, retry_after)).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Tests

// spec: INTEG-005
// spec: AI-002 [M4]
// spec: AI-071 [M4]
// acceptance: independent
// Vorschlagslauf (OpenAI Responses, Standardweg von suggest-title/-meta): je Status und je Element wartet jede Wiederholung
// genau den Wert des Kopfes `Retry-After: <s>` (statt Backoff 1 s, 2 s …); 2 Fehler → 3 Requests, Erfolg, `Retries = 2`.
#[tokio::test]
async fn suggest_waits_retry_after_seconds_for_every_status_and_element() {
    let mut failures = Vec::new();
    for element in Element::ALL {
        for (i, status) in STATUSES.into_iter().enumerate() {
            let h = 3 + i as u64; // je Status ein anderer Wert, damit kein Zufallstreffer mit dem Backoff passt
            let header = h.to_string();
            let out = suggest(
                Prov::OpenAi,
                element,
                errors(Prov::OpenAi, status, 2, Some(&header)),
                half(),
            )
            .await;
            let expected = vec![secs(h), secs(h)];
            if out.sleeps != expected || out.unused_script != 0 || out.first_retries() != 2 {
                failures.push(format!(
                    "{element:?} {status}: Wartezeiten {:?} (erwartet {expected:?}), Requests {}, Retries {}",
                    out.sleeps,
                    out.posts,
                    out.first_retries()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// spec: INTEG-005
// spec: AI-002 [M4]
// spec: AI-071 [M4]
// acceptance: independent
// `Retry-After` als HTTP-Datum (INTEG-005: „bzw. ein HTTP-Datum 7 s in der Zukunft“): erste Wiederholung wartet 7 s, die
// zweite (Datum 12 s nach Start, Uhr steht dann bei 7 s) 5 s – je Status und je Element.
#[tokio::test]
async fn suggest_waits_retry_after_http_date_for_every_status_and_element() {
    let mut failures = Vec::new();
    for element in Element::ALL {
        for status in STATUSES {
            let script = vec![
                error(Prov::OpenAi, status, Some(&http_date(7))),
                error(Prov::OpenAi, status, Some(&http_date(12))),
            ];
            let out = suggest(Prov::OpenAi, element, script, half()).await;
            let expected = vec![secs(7), secs(5)];
            if out.sleeps != expected || out.unused_script != 0 {
                failures.push(format!(
                    "{element:?} {status}: Wartezeiten {:?} (erwartet {expected:?})",
                    out.sleeps
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// spec: INTEG-005
// spec: AI-017 [M4]
// acceptance: independent
// Ohne Kopf Backoff nach INTEG-005: mit Jitter-Mitte genau 1, 2, 4, 8, 16 s; mit zufälligem Jitter je Wiederholung n im
// Bereich 0,8·2^(n−1) … min(60, 1,2·2^(n−1)) s. 5 Wiederholungen, insgesamt 6 Requests, danach endgültiger Fehler.
#[tokio::test]
async fn suggest_without_header_uses_the_integ_005_backoff() {
    for status in STATUSES {
        let out = suggest(
            Prov::OpenAi,
            Element::Title,
            errors(Prov::OpenAi, status, 6, None),
            half(),
        )
        .await;
        assert_eq!(
            out.sleeps,
            vec![secs(1), secs(2), secs(4), secs(8), secs(16)],
            "{status}"
        );
        assert_eq!(out.posts, 6, "{status}: 1 + 5 Wiederholungen");
        assert_eq!(out.first_retries(), 5, "{status}");
    }
    let out = suggest(
        Prov::OpenAi,
        Element::MetaDescription,
        errors(Prov::OpenAi, 503, 6, None),
        Arc::new(RandomJitter),
    )
    .await;
    assert_eq!(out.sleeps.len(), 5, "{:?}", out.sleeps);
    for (i, d) in out.sleeps.iter().enumerate() {
        let n = i as i32 + 1;
        let lo = 0.8 * 2f64.powi(n - 1);
        let hi = (1.2 * 2f64.powi(n - 1)).min(60.0);
        let s = d.as_secs_f64();
        assert!(
            s >= lo - 1e-9 && s <= hi + 1e-9,
            "Wiederholung {n}: {s} s ∉ [{lo}, {hi}]"
        );
    }
}

// spec: INTEG-005
// acceptance: independent
// Ein nicht lesbarer Kopf (`Retry-After: soon`) ist keine Angabe → Backoff (1 s).
#[tokio::test]
async fn suggest_unreadable_header_falls_back_to_backoff() {
    let out = suggest(
        Prov::OpenAi,
        Element::Title,
        errors(Prov::OpenAi, 503, 1, Some("soon")),
        half(),
    )
    .await;
    assert_eq!(out.sleeps, vec![secs(1)]);
}

// spec: INTEG-005
// spec: AI-002 [M4]
// acceptance: independent
// `Retry-After: 0` → keine Wartezeit vor der Wiederholung (auch nicht der Backoff); die Wiederholung findet statt.
#[tokio::test]
async fn suggest_header_zero_means_no_wait() {
    let mut failures = Vec::new();
    for element in Element::ALL {
        for status in STATUSES {
            let out = suggest(
                Prov::OpenAi,
                element,
                errors(Prov::OpenAi, status, 2, Some("0")),
                half(),
            )
            .await;
            if out.waited() != Duration::ZERO || out.first_retries() != 2 {
                failures.push(format!(
                    "{element:?} {status}: Wartezeiten {:?}, Retries {}",
                    out.sleeps,
                    out.first_retries()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// spec: INTEG-005
// acceptance: independent
// Sehr großer Kopf (1 Tag): INTEG-005 nennt für `Retry-After` keine Obergrenze (die 60 s gelten dem Backoff; Deckel von
// 60 s bzw. 300 s stehen nur in 01 CRAWL für Crawl-Requests). Geprüft wird nur „mindestens der Kopf“ (Wortlaut des
// Kriteriums „Wartezeit von mindestens 7 s“) – also kein Rückfall auf den Backoff bzw. dessen 60-s-Deckel. Ob eine
// Obergrenze gewollt ist, ist eine Unklarheit der Spec (Bericht).
#[tokio::test]
async fn suggest_very_large_header_is_not_reduced_to_the_backoff_cap() {
    for status in [429, 503, 529] {
        let out = suggest(
            Prov::OpenAi,
            Element::Title,
            errors(Prov::OpenAi, status, 1, Some("86400")),
            half(),
        )
        .await;
        assert_eq!(out.sleeps.len(), 1, "{status}: {:?}", out.sleeps);
        assert!(out.sleeps[0] >= secs(86_400), "{status}: {:?}", out.sleeps);
        assert_eq!(out.first_retries(), 1);
    }
}

// spec: INTEG-005
// spec: AI-020 [M4]
// spec: AI-071 [M4]
// acceptance: independent
// Wiederholungszahl und Endstatus hängen nicht vom Kopf ab: dauerhaft 503/529/429 mit bzw. ohne `Retry-After` → je 6
// Requests, `Retries = 5`, derselbe Endstatus des Eintrags und dieselbe Statuszählung; 2 Fehler und dann Erfolg → derselbe
// Endstatus wie ein Lauf ohne Fehler.
#[tokio::test]
async fn suggest_retry_count_and_final_status_do_not_depend_on_the_header() {
    for status in [429, 500, 503, 529] {
        let with = suggest(
            Prov::OpenAi,
            Element::Title,
            errors(Prov::OpenAi, status, 6, Some("2")),
            half(),
        )
        .await;
        let without = suggest(
            Prov::OpenAi,
            Element::Title,
            errors(Prov::OpenAi, status, 6, None),
            half(),
        )
        .await;
        assert_eq!(with.sleeps, vec![secs(2); 5], "{status}");
        assert_eq!(with.posts, 6, "{status}");
        assert_eq!(without.posts, 6, "{status}");
        assert_eq!(with.first_retries(), without.first_retries(), "{status}");
        assert_eq!(with.statuses(), without.statuses(), "{status}");
        let st = |o: &Outcome| {
            let r = &o.log[0].record;
            (r.status.clone(), r.http_status)
        };
        assert_eq!(
            st(&with),
            st(&without),
            "{status}: Endstatus der Protokollzeile"
        );
        assert!(
            !with.statuses().contains_key("Success"),
            "{status}: {:?}",
            with.statuses()
        );
    }
    let clean = suggest(Prov::OpenAi, Element::Title, Vec::new(), half()).await;
    let retried = suggest(
        Prov::OpenAi,
        Element::Title,
        errors(Prov::OpenAi, 503, 2, Some("4")),
        half(),
    )
    .await;
    assert_eq!(clean.statuses(), retried.statuses());
    assert_eq!(retried.first_retries(), 2);
    assert_eq!(clean.first_retries(), 0);
}

// spec: INTEG-005
// spec: AI-017 [M4]
// spec: AI-002 [M4]
// acceptance: independent
// Vorschlagslauf und KI-Analyse verhalten sich gleich: dieselben Fehlerfolgen (je Status, Kopf als Zahl, als HTTP-Datum und
// ohne Kopf) ergeben auf beiden Wegen dieselben Wartezeiten und dieselbe Zahl der Requests – je Anbieter (OpenAI
// Responses, Anthropic, OpenRouter, Ollama).
#[tokio::test]
async fn suggest_and_analysis_wait_the_same() {
    let mut failures = Vec::new();
    for p in PROVIDERS {
        for status in STATUSES {
            for header in [Some("6".to_string()), Some(http_date(9)), None] {
                let script = || errors(p, status, 2, header.as_deref());
                let a = analysis(p, script(), half()).await;
                let s = suggest(p, Element::Title, script(), half()).await;
                if a.sleeps != s.sleeps || a.posts.min(3) != s.posts.min(3) {
                    failures.push(format!(
                        "{} {status} Kopf {header:?}: KI-Analyse {:?} ({} Requests), Vorschlagslauf {:?} ({} Requests)",
                        p.id(),
                        a.sleeps,
                        a.posts,
                        s.sleeps,
                        s.posts
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// spec: INTEG-005
// spec: AI-002 [M4]
// spec: AI-071 [M4]
// acceptance: independent
// Über alle Anbieter, die in 1.1 Vorschläge können (Adapter-Wege OpenAI Responses, Anthropic, OpenRouter, Ollama): je
// Status und je Element wartet der Vorschlagslauf den Kopf `Retry-After` (Zahl und HTTP-Datum).
#[tokio::test]
async fn suggest_honours_retry_after_for_every_provider() {
    let mut failures = Vec::new();
    for p in PROVIDERS {
        for element in Element::ALL {
            for status in STATUSES {
                let number = suggest(p, element, errors(p, status, 1, Some("11")), half()).await;
                if number.sleeps != vec![secs(11)] {
                    failures.push(format!(
                        "{} {element:?} {status} Kopf 11: Wartezeiten {:?}",
                        p.id(),
                        number.sleeps
                    ));
                }
                let date = suggest(
                    p,
                    element,
                    errors(p, status, 1, Some(&http_date(8))),
                    half(),
                )
                .await;
                if date.sleeps != vec![secs(8)] {
                    failures.push(format!(
                        "{} {element:?} {status} HTTP-Datum +8 s: Wartezeiten {:?}",
                        p.id(),
                        date.sleeps
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// spec: INTEG-005
// spec: AI-013 [M4]
// spec: AI-071 [M4]
// acceptance: independent
// Budget bei Wiederholungen: Ein Eintrag mit 3 Wiederholungen (Kopf `Retry-After`) verbucht genau so viel wie derselbe
// Eintrag ohne Fehler (eine Reservierung je Request der Runde, kein doppeltes Verbuchen je Versuch); danach ist nichts mehr
// reserviert, und es gibt gleich viele Protokollzeilen.
#[tokio::test]
async fn suggest_budget_is_booked_once_across_retries() {
    for p in [Prov::OpenAi, Prov::Anthropic, Prov::OpenRouter] {
        for element in Element::ALL {
            let clean = suggest(p, element, Vec::new(), half()).await;
            let retried = suggest(p, element, errors(p, 503, 3, Some("5")), half()).await;
            let (bc, br) = (
                clean.budget.clone().unwrap(),
                retried.budget.clone().unwrap(),
            );
            assert_eq!(retried.sleeps, vec![secs(5); 3], "{} {element:?}", p.id());
            assert_eq!(
                br.reserved.0,
                0,
                "{} {element:?}: offene Reservierung",
                p.id()
            );
            assert_eq!(bc.reserved.0, 0);
            assert_eq!(
                br.spent,
                bc.spent,
                "{} {element:?}: Verbrauch mit Wiederholungen = ohne",
                p.id()
            );
            assert_eq!(
                retried.log.len(),
                clean.log.len(),
                "{} {element:?}: Protokollzeilen",
                p.id()
            );
            let cost = |o: &Outcome| o.log.iter().map(|r| r.record.cost.0).sum::<u64>();
            assert_eq!(cost(&retried), cost(&clean), "{} {element:?}", p.id());
            assert_eq!(retried.first_retries(), 3);
        }
    }
}
