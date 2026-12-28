//! Fehlende Modelllisten vor einem Lauf (08 AI-011, Klarstellung 27.12.2026): `os_ai::run::lists` gegen den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "run_support.rs"]
mod run;

use std::sync::Arc;
use std::time::Duration;

use os_ai::catalog::{AvailableModel, Endpoint, ModelRef, TaskType};
use os_ai::policy::ConsentGate;
use os_ai::run::{ModelListCache, ModelListLoader, ModelNeed, PreparedEnv, RunEnv};
use os_model::ai::AiStatus;

const MODELS: &str = "/anthropic/v1/models";

fn need() -> ModelNeed {
    ModelNeed {
        consent_task: "decision".into(),
        task: Some(TaskType::Decision),
        candidates: vec![ModelRef::new(
            "anthropic",
            "claude-haiku-5-5",
            Endpoint::Messages,
        )],
        any_ollama: false,
    }
}

/// Verbundener Schlüssel, aber noch keine Liste.
fn env(mock: &run::Mock) -> RunEnv {
    let mut env = run::env(mock, &["anthropic"], run::NO_CONFIRMATION);
    env.provider_states.get_mut("anthropic").unwrap().models = Vec::new();
    env
}

async fn mock() -> run::Mock {
    let mock = run::Mock::start().await;
    let list = std::fs::read_to_string(
        run::d01::repo_root().join("tests/fixtures/ai/k4-20-acceptance/anthropic-models.json"),
    )
    .unwrap();
    mock.mock
        .set_models("anthropic", serde_json::from_str(&list).unwrap());
    mock
}

fn fetches(mock: &run::Mock) -> usize {
    mock.log()
        .iter()
        .filter(|r| r.path.starts_with(MODELS))
        .count()
}

fn models(p: &PreparedEnv) -> &[AvailableModel] {
    &p.env.provider_states["anthropic"].models
}

// spec: AI-011 [M4]
// Vier gleichzeitige Läufe: ein Abruf, alle bekommen die Liste.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_runs_fetch_a_list_once() {
    let mock = mock().await;
    let loader = ModelListLoader::new(Arc::new(ModelListCache::default()), Duration::from_secs(20));
    let needs = [need()];
    let (a, b, c, d) = tokio::join!(
        loader.prepare(env(&mock), &needs),
        loader.prepare(env(&mock), &needs),
        loader.prepare(env(&mock), &needs),
        loader.prepare(env(&mock), &needs),
    );
    for p in [&a, &b, &c, &d] {
        assert!(models(p).iter().any(|m| m.model.id == "claude-haiku-5-5"));
        assert_eq!(p.env.defaults.list_error("anthropic"), None);
    }
    assert_eq!(fetches(&mock), 1);
}

// spec: AI-011 [M4]
// Ein früherer Kandidat passt schon, der Schlüssel fehlt oder die Einwilligung fehlt: kein Abruf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_fetched_without_need_key_or_consent() {
    let mock = mock().await;
    let loader = ModelListLoader::new(Arc::new(ModelListCache::default()), Duration::from_secs(20));

    let known = loader.prepare(env(&mock), &[need()]).await;
    assert_eq!(fetches(&mock), 1);
    let fresh = ModelListLoader::new(Arc::new(ModelListCache::default()), Duration::from_secs(20));
    fresh.prepare(known.env, &[need()]).await;

    let mut no_key = env(&mock);
    no_key.provider_states.get_mut("anthropic").unwrap().has_key = false;
    fresh.prepare(no_key, &[need()]).await;

    let mut no_consent = env(&mock);
    no_consent.consent = ConsentGate::cli(false);
    let p = fresh.prepare(no_consent, &[need()]).await;
    assert_eq!(
        p.env.defaults.list_error("anthropic"),
        Some(&AiStatus::PendingConsent)
    );
    assert_eq!(fetches(&mock), 1);
}
