//! fix-ai-endpunkt: `ai.suggestRun` sendet so viele Requests gleichzeitig, wie für den Anbieter der Modellwahl eingestellt
//! ist (04 INTEG-005), nicht nach dem OpenAI-Wert. Gegen den ai-mock (`hold`), Fixture `tests/fixtures/ai/suggest/`
//! (sieben offene Titles); gezählt werden offene Requests, keine Dauer.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use std::sync::Arc;
use std::time::Duration;

use os_ai::catalog::AvailableModel;
use os_ai::provider::{Capabilities, CapabilitySource, Model};
use os_ai::tasks::suggest::Element;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, WindowId};
use os_fetch::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use serde_json::{json, Value};
use support::*;

const ENTRIES: usize = 7;

fn posts(mock: &Mock, path: &str) -> usize {
    mock.mock
        .requests()
        .into_iter()
        .filter(|r| r.method == "POST" && r.path == path)
        .count()
}

async fn control(mock: &Mock, path: &str, body: Value) {
    let r = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(mock.url(path))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
}

/// Vorschlagslauf (Title) mit `choice` als Modell und gleichzeitigen Anfragen je Anbieter; Requests an `post`.
async fn assert_open_requests(
    choice: (&str, &str, &str),
    post: &str,
    openai: u16,
    anthropic: u16,
    expected: usize,
) {
    let (provider, model, endpoint) = choice;
    let what = format!("{provider}: openai={openai}, anthropic={anthropic}");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    let mock = Mock::start().await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut s = os_model::settings::AppSettings::default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    for (id, n, base) in [
        ("openai", openai, "/openai/v1"),
        ("anthropic", anthropic, "/anthropic"),
    ] {
        s.ai_app.provider_endpoints.insert(
            id.into(),
            ProviderEndpoint {
                concurrent_requests: n,
                base_url: Some(mock.url(base)),
                ..Default::default()
            },
        );
    }
    s.save(&home).unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", "sk-TEST-CONCURRENCY");
    secrets.set("ai.anthropic", "sk-ant-TEST-CONCURRENCY");
    let app = App::new(AppConfig::new(&home).with_secrets(secrets)).unwrap();
    // Der Katalog nennt für Anthropic keine Fähigkeiten; sie kommen wie in der App aus der Live-Modellliste.
    os_app::commands::ai_settings::live_models(&app).set(
        "anthropic",
        vec![AvailableModel {
            model: Model {
                provider: "anthropic".into(),
                id: "claude-haiku-5-5".into(),
                endpoint: "messages".into(),
                capabilities: Capabilities {
                    text: true,
                    structured_output: true,
                    vision: true,
                    embeddings: false,
                    decisions: false,
                    batch: false,
                    prices_via_api: false,
                    local: false,
                },
                capability_source: CapabilitySource::AnthropicModels,
                reasoning_levels: Vec::new(),
            },
            max_output_tokens: None,
        }],
    );
    let element = Element::Title;
    os_app::commands::ai_consent::consent_gate(&app)
        .unwrap()
        .grant(
            os_ai::policy::ConsentKey::new(provider, element.task().as_str(), element.fields()),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    let mut cfg = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    cfg.ai.tasks.insert(
        element.task().as_str().into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: provider.into(),
                model: model.into(),
                endpoint: endpoint.into(),
            }),
            ..Default::default()
        },
    );
    let key = CrawlKey("suggest-concurrency".into());
    app.register_crawl(key.clone(), path.clone());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.clone(),
            config: Arc::new(cfg),
            state: os_model::CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
    control(
        &mock,
        "/__mock/scenario",
        json!({"provider": provider, "scenario": "hold", "count": expected}),
    )
    .await;
    let op = call(
        &app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "confirmed": true}),
    )
    .await
    .unwrap();
    until(&what, || posts(&mock, post) >= expected).await;
    // Ein überzähliger Request ginge zusammen mit den erwarteten hinaus; kurz warten, damit er gezählt würde.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(posts(&mock, post), expected, "{what}: offene Requests");
    control(&mock, "/__mock/release", json!({"provider": provider})).await;
    let result = result_of(&app, &op).await;
    assert_eq!(result["end"], "Completed", "{what}: {result}");
    assert_eq!(result["elements"][0]["entries"], ENTRIES, "{what}");
}

// spec: INTEG-005 [M4]
// spec: AI-070 [M4]
#[tokio::test]
async fn suggestion_runs_use_the_setting_of_the_chosen_provider() {
    let claude = ("anthropic", "claude-haiku-5-5", "messages");
    assert_open_requests(claude, "/anthropic/v1/messages", 1, 6, 6).await;
    assert_open_requests(claude, "/anthropic/v1/messages", 6, 2, 2).await;
    let luna = ("openai", "gpt-6-luna", "responses");
    assert_open_requests(luna, RESPONSES, 6, 2, 6).await;
    assert_open_requests(luna, RESPONSES, 2, 6, 2).await;
}
