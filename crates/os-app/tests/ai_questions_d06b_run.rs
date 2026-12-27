//! M4-D06b: Ausführung je Frage (08 AI-035, `ai.routing.<id>`) im KI-Lauf der App gegen den ai-mock (Schlüssel nur erfunden).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod run;
#[path = "ai_accounts_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_app::dto::OpState;
use os_app::{App, AppConfig};
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, QuestionRouting, QuestionRoutingMode};
use os_model::CrawlConfig;
use serde_json::json;
use support::{act, call, connect, save_key, Keychain, KEY};

const MESSAGES: &str = "/anthropic/v1/messages";

/// Gecrawlte KI-Fixture-Site mit der Seitentyp-Frage und `routing`; OpenAI und Anthropic zeigen auf den Mock, verbunden sind
/// `keys`; die Einwilligung liegt für beide Anbieter vor.
async fn setup(
    dir: &Path,
    mock: &run::Mock,
    routing: QuestionRouting,
    keys: &[&str],
) -> (App, PathBuf) {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    run::with_questions(&mut cfg, &[run::page_type()]);
    cfg.ai.routing.insert("t-page-type".into(), routing);
    let path = run::crawled(dir, &cfg).await;
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut s = os_model::settings::AppSettings::load(&home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(run::NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    for (provider, base) in [("openai", "/openai/v1"), ("anthropic", "/anthropic")] {
        s.ai_app.provider_endpoints.insert(
            provider.into(),
            ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: 1,
                base_url: Some(mock.url(base)),
                ..ProviderEndpoint::default()
            },
        );
    }
    s.save(&home).unwrap();
    let app = App::new(AppConfig::new(&home).with_secrets(Arc::new(Keychain::default())))
        .expect("App startet");
    run::open_in(&app, &path);
    let def = os_ai::decisions::format::parse(&run::page_type().to_string()).unwrap();
    let gate = os_app::commands::ai_consent::consent_gate(&app).unwrap();
    for provider in ["openai", "anthropic"] {
        gate.grant(
            os_ai::policy::ConsentKey::new(provider, "decision", def.field_set()),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    }
    for provider in keys {
        save_key(&app, provider, KEY, false).await.unwrap();
        connect(&app, provider).await;
    }
    (app, path)
}

async fn decisions_run(app: &App) {
    let handle = call(
        app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await
    .expect("ai.decisionsRun");
    let status = run::wait_op(app, &handle).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
}

fn posts(mock: &run::Mock, path: &str) -> usize {
    mock.log().iter().filter(|r| r.path == path).count()
}

// spec: AI-035 [M4]
// Ausführung „immer Decisions API“ ohne OpenAI-Schlüssel, aber mit verbundenem Anthropic → `Error: Missing API key`, kein
// stiller Wechsel auf den Ersatzweg.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn always_decisions_api_without_a_key_is_missing_api_key() {
    let mock = run::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let routing = QuestionRouting {
        mode: QuestionRoutingMode::DecisionsApi,
        model: None,
    };
    let (app, path) = setup(dir.path(), &mock, routing, &["anthropic"]).await;
    decisions_run(&app).await;
    assert_eq!(posts(&mock, MESSAGES), 0);
    assert_eq!(posts(&mock, run::DECISIONS), 0);
    let counts = run::counts(&path);
    assert!(
        counts.get("Error: Missing API key").copied().unwrap_or(0) > 0,
        "{counts:?}"
    );
    assert_eq!(counts.get("Success"), None, "{counts:?}");
}

// spec: AI-035 [M4]
// Ausführung „immer strukturierte Ausgabe mit Modell X“ mit beiden Schlüsseln → alle Requests an X, keiner an
// `/v1/decisions`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn always_structured_output_goes_to_the_chosen_model() {
    let mock = run::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let routing = QuestionRouting {
        mode: QuestionRoutingMode::StructuredOutput,
        model: Some(ModelChoice {
            provider: "anthropic".into(),
            model: "mock-claude".into(),
            endpoint: "messages".into(),
        }),
    };
    let (app, _path) = setup(dir.path(), &mock, routing, &["openai", "anthropic"]).await;
    act(
        &app,
        json!({"action": "setPrice", "provider": "anthropic", "model": "mock-claude", "endpoint": "messages",
               "price": {"inputPerMillion": "1", "outputPerMillion": "2"}}),
    )
    .await
    .unwrap();
    decisions_run(&app).await;
    assert_eq!(posts(&mock, run::DECISIONS), 0);
    assert!(posts(&mock, MESSAGES) > 0);
}
