//! `Retry-After` im Vorschlagslauf (Q11-02, Fix `fix/suggest-retry-after`): Bei 429 und vorübergehenden Serverfehlern
//! (500, 502, 503, 504; 529 wie 503 nach AI-002) hat ein `Retry-After`-Header Vorrang vor dem Backoff (04 INTEG-005).
//!
//! Gegen den ai-mock (Szenario `<status>-retry-after-<s>` für die ersten zwei Anfragen, danach `ok`). Die Wartezeiten
//! laufen auf einer Testuhr, die jede Wartezeit des Limiters zählt und virtuell vergehen lässt (nur der Request-Timeout
//! wartet echt und wird nicht gezählt). Backoff der Vorgabe (1 s, 2 s … bei Jitter 0,5), damit er sich vom Kopf
//! unterscheidet.
#[path = "suggest_support.rs"]
mod support;

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig, ApiKey};
use os_ai::limits::{FixedJitter, LimitClock, Limiter, LimitsConfig, ProviderLimits, RequestSpec};
use os_ai::provider::{
    AiProvider, Capabilities, CapabilitySource, Input, Model, ProviderError, Request,
};
use os_ai::tasks::suggest::Element;
use support::*;

const TIMEOUT: Duration = Duration::from_secs(120);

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
        1_795_514_400_000 + i64::try_from(self.now().as_millis()).unwrap()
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
    for provider in ["openai", "anthropic"] {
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
