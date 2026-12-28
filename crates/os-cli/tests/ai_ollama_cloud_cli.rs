//! Richtlinien „Nur lokal“ und „EU-Verarbeitung erzwingen“ in einem CLI-Crawl: Ein Modell in Ollamas Cloud bekommt keinen
//! Request (08 AI-006, AI-019, Nachträge 28.12.2026). Das Binary läuft als eigener Prozess gegen den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::sync::Arc;

use common::{Env, Run};
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_model::budget::MicroUsd;
use os_model::config::{AiPolicy, ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};

/// Eingabefelder aus AI-032 (Einwilligung über alle).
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

// spec: AI-006 [M4]
// spec: AI-019 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cli_crawl_sends_nothing_to_a_forbidden_cloud_model() {
    for policy in [AiPolicy::LocalOnly, AiPolicy::EuOnly] {
        // Nur der Name verrät die Cloud; der zweite Fall steht auch in keiner Modellliste.
        for model in ["gemma4:cloud", "gemma4:27b-cloud"] {
            let (status, chats) = crawl(model, policy.clone()).await;
            assert_eq!(
                (status.as_str(), chats),
                ("Skipped (policy)", 0),
                "{policy:?} {model}"
            );
        }
        let (status, chats) = crawl("mock-llama", policy.clone()).await;
        assert_eq!((status.as_str(), chats), ("Success", 1), "{policy:?}");
    }
}

/// Crawlt eine Seite mit der Frage „Seitentyp“ über `model`; Status der Antwort und Zahl der Chat-Requests.
async fn crawl(model: &str, policy: AiPolicy) -> (String, usize) {
    let env = Env::new();
    let home = env.home.path();
    let mock = AiMock::fixtures().unwrap();
    mock.set_models(
        "ollama",
        serde_json::json!({"models": [
            {"name": "mock-llama", "model": "mock-llama"},
            {"name": "gemma4:cloud", "model": "gemma4:cloud"},
        ]}),
    );
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let page = "<!doctype html><html lang=\"en\"><head><title>Boots</title></head>\
            <body><main><h1>Boots</h1><p>One pair of boots. MOCK-ID:d01-fb-choice</p></main></body></html>";
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
            dir.path().join("scenario.toml"),
            format!("[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{page}'''\n"),
        )
        .unwrap();
    let site = TestSite::start_dir_with(
        dir.path(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap();

    let mut settings = AppSettings::load(home).unwrap_or_default();
    settings.ai_app.preview_enabled = true;
    settings.ai_app.confirmation_threshold = MicroUsd(1);
    settings.ai_app.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(server.base_url("ollama")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(home).unwrap();
    let fields = FieldSet::from_ids(FIELDS).unwrap();
    ConsentGate::with_store(Arc::new(FileConsentStore::new(home.join(CONSENT_FILE))))
        .unwrap()
        .grant(ConsentKey::new("ollama", "decision", fields), 1, None)
        .unwrap();
    let mut config = CrawlConfig::default();
    config.analysis.auto_at_end = false;
    config.speed.threads = 1;
    config.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
    config.ai.enabled = true;
    config.ai.policy = policy;
    config.ai.active_questions = vec!["page-type".into()];
    let choice = TaskModelConfig {
        model: Some(ModelChoice {
            provider: "ollama".into(),
            model: model.into(),
            endpoint: "chat-completions".into(),
        }),
        ..TaskModelConfig::default()
    };
    config.ai.tasks.insert("decision".into(), choice);
    config.save_default(home).unwrap();

    let mut cmd = env.command();
    cmd.env("OPENSPIDER_LOG", "debug")
        .args(["--crawl", "http://ai.test/"]);
    let run = tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
        .await
        .unwrap();
    assert_eq!(run.code, 0, "{}", run.dump());

    let log = mock.requests();
    let chats = log.iter().filter(|r| r.path == "/ollama/api/chat").count();
    let file = CrawlFile::open(&env.crawl_files()[0], OpenMode::ReadOnly).unwrap();
    let status = file
        .conn()
        .query_row(
            "SELECT status FROM ai_answers WHERE question_id = 'page-type'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    (status, chats)
}
