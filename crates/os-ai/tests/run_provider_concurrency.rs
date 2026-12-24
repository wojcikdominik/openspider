//! fix-ai-endpunkt: Wie viele Requests ein KI-Lauf gleichzeitig sendet, richtet sich nach den gleichzeitigen Anfragen des
//! Anbieters, den er verwendet (04 INTEG-005, 08 AI-017/AI-006), nicht nach dem OpenAI-Wert. Je Anbieter ein Lauf über
//! `RunEnv::from_settings` und `run_decisions` gegen den ai-mock (`hold`), Fixture-Site aus `tests/fixtures/ai/decisions`.
//! Gezählt werden offene Requests; keine Dauer wird gemessen.
#[path = "run_support.rs"]
mod rs;

use std::sync::Arc;
use std::time::Duration;

use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::RunEnd;
use os_ai::keys::AiKeyStore;
use os_ai::policy::ConsentGate;
use os_ai::run::{run_decisions, JobConfirmation, RunEnv};
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{AiAppSettings, ModelChoice, TaskModelConfig};
use os_model::{CrawlConfig, SystemClock};
use rs::*;

/// Einträge der Seitentyp-Frage auf der Fixture-Site.
const ENTRIES: usize = 22;

struct Provider {
    id: &'static str,
    base: &'static str,
    post: &'static str,
    model: &'static str,
    endpoint: &'static str,
    /// Requests je Eintrag: Über den Ersatzweg liefert der Mock für diese Seiten keine zum Schema passende Antwort, es folgt
    /// genau ein Reparaturversuch (AI-021).
    requests: usize,
}

const OPENAI: Provider = Provider {
    id: "openai",
    base: "/openai/v1",
    post: d01::DECISIONS,
    model: "gpt-6-luna",
    endpoint: "decisions",
    requests: 1,
};
const ANTHROPIC: Provider = Provider {
    id: "anthropic",
    base: "/anthropic",
    post: d01::MESSAGES,
    model: "claude-haiku-5-5",
    endpoint: "messages",
    requests: 2,
};
const OPENROUTER: Provider = Provider {
    id: "openrouter",
    base: "/openrouter/api/v1",
    post: d01::COMPLETIONS,
    model: "openai/gpt-6-luna",
    endpoint: "chat-completions",
    requests: 2,
};
const OLLAMA: Provider = Provider {
    id: "ollama",
    base: "/ollama",
    post: d01::OLLAMA_CHAT,
    model: "mock-llama",
    endpoint: "chat-completions",
    requests: 2,
};

/// App-Einstellungen: Basis-URL des Anbieters auf den Mock; `concurrent` = ausdrücklich eingestellte Werte.
fn settings(mock: &Mock, p: &Provider, concurrent: &[(&str, u16)]) -> AiAppSettings {
    let mut s = AiAppSettings {
        redact_personal_data: false,
        confirmation_threshold: NO_CONFIRMATION,
        ..AiAppSettings::default()
    };
    for (id, n) in concurrent {
        s.provider_endpoints
            .entry(id.to_string())
            .or_default()
            .concurrent_requests = *n;
    }
    s.provider_endpoints
        .entry(p.id.to_string())
        .or_default()
        .base_url = Some(mock.url(p.base));
    s
}

fn profile(p: &Provider) -> CrawlConfig {
    let mut cfg = config(&[t_page_type()], 50_000_000);
    cfg.ai.tasks.insert(
        "decision".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: p.id.into(),
                model: p.model.into(),
                endpoint: p.endpoint.into(),
            }),
            ..Default::default()
        },
    );
    cfg
}

fn run_env(settings: &AiAppSettings, cfg: &CrawlConfig, p: &Provider) -> RunEnv {
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set(&format!("ai.{}", p.id), "sk-TEST-CONCURRENCY");
    let base = RunEnv::from_settings(
        settings,
        cfg,
        &AiKeyStore::new(secrets),
        ConsentGate::cli(true),
        Arc::new(SystemClock),
        "app",
    )
    .unwrap();
    let local = AvailableModel {
        model: d01::model(
            "ollama",
            OLLAMA.model,
            OLLAMA.endpoint,
            d01::caps(false, true, true),
        ),
        max_output_tokens: None,
    };
    RunEnv {
        provider_states: d01::providers(&[p.id], vec![local]),
        prices: Arc::new(d01::TestPrices),
        ..base
    }
}

/// Ein Lauf mit angehaltenen Antworten: Es sind genau `expected` Requests offen, nach deren Freigabe wieder höchstens
/// `expected`; danach endet der Lauf, jeder Eintrag ist gesendet.
async fn assert_open_requests(p: &Provider, concurrent: &[(&str, u16)], expected: usize) {
    let what = format!("{} mit {concurrent:?}", p.id);
    let mock = Mock::start().await;
    let dir = tmp("run-concurrency");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    let cfg = profile(p);
    let env = run_env(&settings(&mock, p, concurrent), &cfg, p);
    mock.hold(p.id, expected * 2).await;
    let run = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed));
    let driver = async {
        for round in 1..=2 {
            mock.until(&what, |_| mock.posts(p.post).len() >= expected * round)
                .await;
            // Ein überzähliger Request ginge zusammen mit den erwarteten hinaus; kurz warten, damit er gezählt würde.
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert_eq!(
                mock.posts(p.post).len(),
                expected * round,
                "{what}: offene Requests in Runde {round}"
            );
            if round == 1 {
                assert_eq!(mock.release(p.id, expected).await, expected as u64);
            }
        }
        mock.release(p.id, expected).await;
    };
    let (outcome, ()) = tokio::join!(run, driver);
    assert_eq!(outcome.unwrap().end, RunEnd::Completed, "{what}");
    assert_eq!(mock.posts(p.post).len(), ENTRIES * p.requests, "{what}");
}

// spec: INTEG-005 [M4]
// spec: AI-017 [M4]
#[tokio::test]
async fn openai_runs_use_the_openai_setting() {
    assert_open_requests(&OPENAI, &[("openai", 6), ("anthropic", 2)], 6).await;
    assert_open_requests(&OPENAI, &[("openai", 2), ("anthropic", 6)], 2).await;
}

// spec: INTEG-005 [M4]
// spec: AI-017 [M4]
// Über und unter dem Standard 4, jeweils mit abweichendem OpenAI-Wert; ohne eigenen Wert gilt der Standard.
#[tokio::test]
async fn anthropic_runs_use_the_anthropic_setting() {
    assert_open_requests(&ANTHROPIC, &[("anthropic", 6), ("openai", 1)], 6).await;
    assert_open_requests(&ANTHROPIC, &[("anthropic", 2), ("openai", 9)], 2).await;
    assert_open_requests(&ANTHROPIC, &[("openai", 9)], 4).await;
}

// spec: INTEG-005 [M4]
// spec: AI-017 [M4]
#[tokio::test]
async fn openrouter_runs_use_the_openrouter_setting() {
    assert_open_requests(&OPENROUTER, &[("openrouter", 6), ("openai", 1)], 6).await;
    assert_open_requests(&OPENROUTER, &[("openrouter", 2), ("openai", 9)], 2).await;
}

// spec: AI-006 [M4]
// spec: INTEG-005 [M4]
// Ollama startet mit 1, auch wenn OpenAI höher steht; ein eigener Wert gilt unabhängig vom OpenAI-Wert. Nicht nur die offenen
// Requests, auch die Arbeitsplätze des Laufs sind 1: Es wartet kein Request mit Reservierung auf einen Platz.
#[tokio::test]
async fn ollama_runs_start_with_one_request_and_use_the_ollama_setting() {
    assert_open_requests(&OLLAMA, &[("openai", 9)], 1).await;
    assert_open_requests(&OLLAMA, &[("ollama", 6), ("openai", 1)], 6).await;
    let mock = Mock::start().await;
    let s = settings(&mock, &OLLAMA, &[("openai", 9)]);
    assert_eq!(run_env(&s, &profile(&OLLAMA), &OLLAMA).workers("ollama"), 1);
}
