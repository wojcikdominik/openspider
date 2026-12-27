//! KI-Fragen eines CLI-Crawls über Ollama kosten nichts und laufen (08 AI-006). Das Binary läuft als eigener Prozess gegen
//! den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::sync::Arc;

use common::{Env, Run};
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};

const MODEL: &str = "mock-llama";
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
// spec: AI-011 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cli_crawl_asks_a_local_model_for_free() {
    let env = Env::new();
    let home = env.home.path();
    let mock = AiMock::fixtures().unwrap();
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
    config.ai.active_questions = vec!["page-type".into()];
    let model = TaskModelConfig {
        model: Some(ModelChoice {
            provider: "ollama".into(),
            model: MODEL.into(),
            endpoint: "chat-completions".into(),
        }),
        ..TaskModelConfig::default()
    };
    config.ai.tasks.insert("decision".into(), model);
    config.save_default(home).unwrap();

    let mut cmd = env.command();
    cmd.env("OPENSPIDER_LOG", "debug")
        .args(["--crawl", "http://ai.test/"]);
    let run = tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
        .await
        .unwrap();
    assert_eq!(run.code, 0, "{}", run.dump());

    let count = |path: &str| {
        let log = mock.requests();
        log.iter().filter(|r| r.path.starts_with(path)).count()
    };
    let sent = (count("/ollama/api/tags"), count("/ollama/api/chat"));
    let file = CrawlFile::open(&env.crawl_files()[0], OpenMode::ReadOnly).unwrap();
    let status: String = file
        .conn()
        .query_row(
            "SELECT status FROM ai_answers WHERE question_id = 'page-type'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let cost: i64 = file
        .conn()
        .query_row(
            "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!((status.as_str(), sent, cost), ("Success", (1, 1), 0));
}
