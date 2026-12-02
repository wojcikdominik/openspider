//! `Retry-After` im Vorschlagslauf (Q11-02, Fix `fix/suggest-retry-after`): Bei 429 und vorübergehenden Serverfehlern
//! (500, 502, 503, 504; 529 wie 503 nach AI-002) hat ein `Retry-After`-Header Vorrang vor dem Backoff (04 INTEG-005).
//!
//! Gegen den ai-mock (Szenario `<status>-retry-after-<s>` für die ersten zwei Anfragen, danach `ok`). Die Wartezeiten
//! laufen auf einer Testuhr, die jede Wartezeit des Limiters zählt und virtuell vergehen lässt (nur der Request-Timeout
//! wartet echt und wird nicht gezählt). Backoff der Vorgabe (1 s, 2 s … bei Jitter 0,5), damit er sich vom Kopf
//! unterscheidet.
//!
//! N1 (Abnahme K08-Retry, B-1): `Retry-After` als HTTP-Datum (Szenario `<status>-retry-at-<unix-s>`) rechnet der Limiter
//! gegen seine Uhr um; geprüft für Ollama (Datum als `retry_at`) und Anthropic (rechnet im Adapter mit der Uhr des
//! Limiters), je im Weg der KI-Analyse und im Vorschlagslauf.
#[path = "suggest_support.rs"]
mod support;

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig, ApiKey};
use os_ai::adapters::ollama::{self, OllamaAdapter, OllamaConfig};
use os_ai::catalog::{AnswerTokens, Endpoint, ModelRef, ReasoningChoice, TaskPlan};
use os_ai::limits::{
    AttemptFailure, FixedJitter, LimitClock, Limiter, LimitsConfig, ProviderLimits, RequestSpec,
};
use os_ai::policy::ConsentGate;
use os_ai::provider::ReasoningLevel;
use os_ai::provider::{
    AiProvider, Capabilities, CapabilitySource, Input, Model, ProviderError, Request,
};
use os_ai::tasks::suggest::Element;
use os_ai::tasks::suggest::Engine;
use support::*;

const TIMEOUT: Duration = Duration::from_secs(120);
/// Wanduhr der Testuhr beim Start (2026-11-24T10:00:00Z, Unix-Sekunden).
const WALL_S: i64 = 1_795_514_400;

/// Testuhr: zählt jede Wartezeit außer dem Request-Timeout und lässt sie virtuell vergehen.
#[derive(Default)]
struct CountingClock {
    now: Mutex<Duration>,
    waits: Mutex<Vec<Duration>>,
}

impl CountingClock {
    fn waits(&self) -> Vec<Duration> {
        self.waits.lock().unwrap().clone()
    }
}

impl LimitClock for CountingClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap()
    }
    fn wall_unix_millis(&self) -> i64 {
        WALL_S * 1000 + i64::try_from(self.now().as_millis()).unwrap()
    }
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        if duration == TIMEOUT {
            return Box::pin(tokio::time::sleep(duration));
        }
        self.waits.lock().unwrap().push(duration);
        *self.now.lock().unwrap() += duration;
        Box::pin(tokio::task::yield_now())
    }
}

/// Limiter mit Vorgaben aus INTEG-005 (Basis 1 s, Faktor 2), Jitter 0,5 (ohne Zufall: 1 s, 2 s, 4 s …), einer Anfrage
/// zur Zeit und der zählenden Testuhr.
fn counting_limiter(clock: Arc<CountingClock>) -> Limiter {
    let mut config = LimitsConfig::default();
    let limits = ProviderLimits {
        concurrent_requests: 1,
        timeout: TIMEOUT,
    };
    config.default_provider = limits;
    for provider in ["openai", "anthropic", "openrouter", "ollama"] {
        config.providers.insert(provider.into(), limits);
    }
    Limiter::with_jitter(config, clock, Arc::new(FixedJitter(0.5)))
}

/// Vorschlagslauf (Title) für eine URL; die ersten zwei Anfragen beantwortet der Mock mit `scenario`. Liefert die
/// gezählten Wartezeiten, die Zahl der Requests und den Status der Protokollzeile.
async fn suggest_run(scenario: &str) -> (Vec<Duration>, usize, String, u32) {
    let dir = TempDir::new(&format!("retry-after-{scenario}"));
    let fixture = pages();
    let file = crawl_file(&dir.0, &fixture);
    let mut kit = Kit::new(file, Element::Title, &fixture, Kit::unlimited());
    let clock = Arc::new(CountingClock::default());
    kit.limiter = counting_limiter(clock.clone());
    let mock = Mock::start().await;
    mock.scenario(scenario, 2).await;
    let provider = mock.provider();
    let page: Vec<_> = inputs(&fixture, &Default::default())
        .into_iter()
        .filter(|p| p.address == format!("{BASE}/a/"))
        .collect();
    kit.engine(&provider)
        .run(&kit.job(Element::Title, &page))
        .await
        .unwrap();
    let log = kit.log("suggest-title");
    assert_eq!(log.len(), 1, "{scenario}");
    (
        clock.waits(),
        mock.responses().len(),
        log[0].record.status.clone(),
        log[0].record.retries,
    )
}

// spec: INTEG-005
// spec: AI-071 [M4]
// spec: AI-017 [M4]
// 500, 503 und 529 mit `retry-after: 0` bzw. `retry-after: 7`: Der Vorschlagslauf wartet genau so lange, wie der Kopf
// sagt (nicht 1 s und 2 s Backoff), wiederholt und endet mit `Success`.
#[tokio::test]
async fn suggest_run_follows_retry_after_on_5xx_and_529() {
    for (scenario, seconds) in [
        ("500-retry-after-0", 0),
        ("503-retry-after-0", 0),
        ("529-retry-after-0", 0),
        ("500-retry-after-7", 7),
        ("503-retry-after-7", 7),
        ("529-retry-after-7", 7),
    ] {
        let (waits, requests, status, retries) = suggest_run(scenario).await;
        let header = Duration::from_secs(seconds);
        assert_eq!(waits, vec![header, header], "{scenario}: Wartezeiten");
        assert_eq!(requests, 3, "{scenario}: 2 Fehler + 1 Erfolg");
        assert_eq!(status, "Success", "{scenario}");
        assert_eq!(retries, 2, "{scenario}");
    }
}

// spec: INTEG-005
// spec: AI-071 [M4]
// Vergleich: 429 mit `retry-after: 0` wurde schon vorher beachtet (bleibt grün); ohne Kopf gilt der Backoff (1 s, 2 s).
#[tokio::test]
async fn suggest_run_429_and_backoff_without_header() {
    let (waits, requests, status, _) = suggest_run("429-retry-after-0").await;
    assert_eq!(waits, vec![Duration::ZERO, Duration::ZERO]);
    assert_eq!((requests, status.as_str()), (3, "Success"));
    let (waits, requests, status, _) = suggest_run("500-always").await;
    assert_eq!(
        waits,
        vec![Duration::from_secs(1), Duration::from_secs(2)],
        "ohne Retry-After: Backoff"
    );
    assert_eq!((requests, status.as_str()), (3, "Success"));
}

/// `POST /__mock/scenario` für einen anderen Anbieter als OpenAI.
async fn scenario_for(mock: &Mock, provider: &str, scenario: &str, count: usize) {
    let r = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("http://{}/__mock/scenario", mock.server.addr()))
        .json(&serde_json::json!({"provider": provider, "scenario": scenario, "count": count}))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
}

fn anthropic_request(text: &str) -> Request {
    Request {
        model: Model {
            provider: "anthropic".into(),
            id: "mock-claude".into(),
            endpoint: "messages".into(),
            capabilities: Capabilities {
                text: true,
                ..Capabilities::default()
            },
            capability_source: CapabilitySource::AnthropicModels,
            reasoning_levels: Vec::new(),
        },
        required: Capabilities {
            text: true,
            ..Capabilities::default()
        },
        input: vec![Input::Text { text: text.into() }],
        instructions: "Antworte knapp.".into(),
        questions: Vec::new(),
        response_schema: None,
        max_tokens: Some(256),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    }
}

// spec: INTEG-005
// spec: AI-002 [M4]
// spec: AI-017 [M4]
// Weg der KI-Analyse (`limiter.run_classified` mit `send` des Adapters, wie `decisions::exec`) und Angaben eines
// Versuchs über `execute_detailed` (Weg des Vorschlagslaufs) tragen denselben `Retry-After` – Anthropic 529.
#[tokio::test]
async fn analysis_path_and_detailed_attempt_carry_the_same_retry_after() {
    let mock = Mock::start().await;
    let adapter = AnthropicAdapter::new(
        reqwest::Client::new(),
        AnthropicConfig::new(ApiKey::new("sk-ant-TEST-Q11-02"))
            .with_base_url(mock.server.base_url("anthropic")),
    );
    // KI-Analyse: 529 × 2 mit `retry-after: 7`, dann Erfolg.
    let clock = Arc::new(CountingClock::default());
    let limiter = counting_limiter(clock.clone());
    scenario_for(&mock, "anthropic", "529-retry-after-7", 2).await;
    let request = anthropic_request("Q11-02 Analyse");
    let exec = limiter
        .run(&RequestSpec::new("anthropic", "mock-claude", 10), |_| {
            adapter.send(&request, None)
        })
        .await;
    assert!(exec.result.is_ok(), "{:?}", exec.result.err());
    assert_eq!(
        clock.waits(),
        vec![Duration::from_secs(7), Duration::from_secs(7)]
    );
    // Ein Versuch über `execute_detailed`: der Kopf steht in den Angaben, der Fehler ist 529 (überlastet).
    scenario_for(&mock, "anthropic", "529-retry-after-7", 1).await;
    let detailed = adapter
        .execute_detailed(anthropic_request("Q11-02 Vorschlag"))
        .await;
    assert_eq!(detailed.result.unwrap_err(), ProviderError::Overloaded);
    assert_eq!(detailed.details.retry_after, Some(Duration::from_secs(7)));
}

// ---------------------------------------------------------------------------------------------------------------------
// N1: HTTP-Datum über die Uhr des Limiters (Ollama, Anthropic), Datum in der Vergangenheit, nicht lesbarer Kopf

fn model_of(provider: &str) -> Model {
    let (id, endpoint, capabilities, source) = match provider {
        "ollama" => (
            "mock-llama",
            ollama::ENDPOINT,
            ollama::default_capabilities(),
            CapabilitySource::ModelCatalog,
        ),
        _ => (
            "mock-claude",
            "messages",
            Capabilities {
                text: true,
                structured_output: true,
                ..Capabilities::default()
            },
            CapabilitySource::AnthropicModels,
        ),
    };
    Model {
        provider: provider.into(),
        id: id.into(),
        endpoint: endpoint.into(),
        capabilities,
        capability_source: source,
        reasoning_levels: Vec::new(),
    }
}

fn plan_of(provider: &str) -> TaskPlan {
    let model = model_of(provider);
    let endpoint = if provider == "ollama" {
        Endpoint::ChatCompletions
    } else {
        Endpoint::Messages
    };
    TaskPlan {
        task: Element::Title.task(),
        model_ref: ModelRef::new(provider, &model.id, endpoint),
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

/// Adapter des Anbieters gegen den ai-mock; Anthropic erhält wie in der App den Limiter (Wanduhr für das HTTP-Datum),
/// Ollama keinen.
fn adapter_of(provider: &str, mock: &Mock, limiter: &Arc<Limiter>) -> Box<dyn AiProvider> {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    match provider {
        "ollama" => Box::new(OllamaAdapter::new(
            client,
            OllamaConfig::new().with_base_url(mock.server.base_url("ollama")),
        )),
        _ => Box::new(
            AnthropicAdapter::new(
                client,
                AnthropicConfig::new(ApiKey::new("sk-ant-TEST-N1"))
                    .with_base_url(mock.server.base_url("anthropic")),
            )
            .with_limiter(limiter.clone()),
        ),
    }
}

/// Weg der KI-Analyse (wie `decisions::exec`): ein Eintrag über den Limiter mit `send` bzw. `run` des Adapters; die erste
/// Anfrage beantwortet der Mock mit `scenario`. Liefert die gezählten Wartezeiten.
async fn analysis_waits(provider: &str, scenario: &str) -> Vec<Duration> {
    let mock = Mock::start().await;
    scenario_for(&mock, provider, scenario, 1).await;
    let clock = Arc::new(CountingClock::default());
    let limiter = Arc::new(counting_limiter(clock.clone()));
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut request = anthropic_request("N1 Analyse");
    request.model = model_of(provider);
    let ok = match provider {
        "ollama" => OllamaAdapter::new(
            client,
            OllamaConfig::new().with_base_url(mock.server.base_url("ollama")),
        )
        .run(&limiter, &request, None, 10)
        .await
        .result
        .is_ok(),
        _ => {
            let adapter = AnthropicAdapter::new(
                client,
                AnthropicConfig::new(ApiKey::new("sk-ant-TEST-N1"))
                    .with_base_url(mock.server.base_url("anthropic")),
            )
            .with_limiter(limiter.clone());
            limiter
                .run(&RequestSpec::new(provider, "mock-claude", 10), |_| {
                    adapter.send(&request, None)
                })
                .await
                .result
                .is_ok()
        }
    };
    assert!(ok, "{provider} {scenario}: Eintrag endet mit Erfolg");
    clock.waits()
}

/// Vorschlagslauf (Title, Seite `/a/`) über `Engine` mit dem Adapter des Anbieters; die erste Anfrage beantwortet der
/// Mock mit `scenario`. Liefert die gezählten Wartezeiten und den Status der Protokollzeile.
async fn suggest_waits(provider: &str, scenario: &str) -> (Vec<Duration>, String) {
    let dir = TempDir::new(&format!("n1-{provider}-{scenario}"));
    let fixture = pages();
    let file = crawl_file(&dir.0, &fixture);
    let mut kit = Kit::new(file, Element::Title, &fixture, Kit::unlimited());
    kit.plan = plan_of(provider);
    kit.consent = ConsentGate::cli(true);
    let clock = Arc::new(CountingClock::default());
    let limiter = Arc::new(counting_limiter(clock.clone()));
    let mock = Mock::start().await;
    scenario_for(&mock, provider, scenario, 1).await;
    let adapter = adapter_of(provider, &mock, &limiter);
    let page: Vec<_> = inputs(&fixture, &Default::default())
        .into_iter()
        .filter(|p| p.address == format!("{BASE}/a/"))
        .collect();
    let engine = Engine {
        provider: adapter.as_ref(),
        limiter: limiter.as_ref(),
        base_url: mock.server.base_url(provider),
        ..kit.engine(adapter.as_ref())
    };
    engine.run(&kit.job(Element::Title, &page)).await.unwrap();
    let log = kit.log("suggest-title");
    assert_eq!(log.len(), 1, "{provider} {scenario}");
    (clock.waits(), log[0].record.status.clone())
}

// spec: INTEG-005
// spec: AI-071 [M4]
// spec: AI-017 [M4]
// HTTP-Datum 9 s nach der Wanduhr der Testuhr → genau 9 s Wartezeit, für Ollama (Datum als `retry_at`, Limiter rechnet)
// und Anthropic (rechnet im Adapter mit der Uhr des Limiters), je im Weg der KI-Analyse und im Vorschlagslauf.
#[tokio::test]
async fn http_date_is_waited_on_the_limiter_clock_in_both_paths() {
    for provider in ["ollama", "anthropic"] {
        for status in [429, 503, 529] {
            let scenario = format!("{status}-retry-at-{}", WALL_S + 9);
            assert_eq!(
                analysis_waits(provider, &scenario).await,
                vec![Duration::from_secs(9)],
                "{provider} {status}: KI-Analyse"
            );
            let (waits, status_text) = suggest_waits(provider, &scenario).await;
            assert_eq!(
                waits,
                vec![Duration::from_secs(9)],
                "{provider} {status}: Vorschlagslauf"
            );
            assert_eq!(status_text, "Success", "{provider} {status}");
        }
    }
}

// spec: INTEG-005
// HTTP-Datum in der Vergangenheit → wie `Retry-After: 0` (keine Wartezeit, kein Überlauf); nicht lesbarer Kopf → wie
// fehlender Kopf (Backoff 1 s). Beide Wege, Ollama.
#[tokio::test]
async fn past_date_waits_zero_and_an_unreadable_header_falls_back_to_backoff() {
    let past = format!("503-retry-at-{}", WALL_S - 30);
    assert_eq!(analysis_waits("ollama", &past).await, vec![Duration::ZERO]);
    assert_eq!(suggest_waits("ollama", &past).await.0, vec![Duration::ZERO]);
    assert_eq!(
        analysis_waits("ollama", "503-retry-junk").await,
        vec![Duration::from_secs(1)]
    );
    assert_eq!(
        suggest_waits("ollama", "503-retry-junk").await.0,
        vec![Duration::from_secs(1)]
    );
}

// spec: INTEG-005
// Limiter: `retry_at` gegen die eigene Uhr (Vergangenheit → 0); tragen beide Felder einen Wert, gilt die Sekundenangabe.
#[tokio::test]
async fn limiter_waits_until_retry_at_and_seconds_take_precedence() {
    for (failure, expected) in [
        (
            AttemptFailure::from(ProviderError::Overloaded),
            Duration::from_secs(1),
        ),
        (
            {
                let mut f = AttemptFailure::from(ProviderError::Overloaded);
                f.retry_at = Some(WALL_S * 1000 + 4_500);
                f
            },
            Duration::from_millis(4_500),
        ),
        (
            {
                let mut f = AttemptFailure::from(ProviderError::Overloaded);
                f.retry_at = Some(WALL_S * 1000 - 1);
                f
            },
            Duration::ZERO,
        ),
        (
            {
                let mut f = AttemptFailure::from(ProviderError::Overloaded)
                    .with_retry_after(Duration::from_secs(2));
                f.retry_at = Some(WALL_S * 1000 + 30_000);
                f
            },
            Duration::from_secs(2),
        ),
    ] {
        let clock = Arc::new(CountingClock::default());
        let limiter = counting_limiter(clock.clone());
        let failure = Mutex::new(Some(failure));
        let exec = limiter
            .run(&RequestSpec::new("anthropic", "mock-claude", 10), |_| {
                let next = failure.lock().unwrap().take();
                async move { next.map_or(Ok(()), Err) }
            })
            .await;
        assert!(exec.result.is_ok());
        assert_eq!(clock.waits(), vec![expected]);
    }
}
