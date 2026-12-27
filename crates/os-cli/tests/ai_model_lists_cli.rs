//! Modelllisten vor den KI-Fragen eines CLI-Crawls (08 AI-011, Klarstellung 27.12.2026). Das Binary läuft als eigener
//! Prozess gegen den ai-mock; der erfundene Schlüssel kommt aus `OPENSPIDER_AI_KEY_ANTHROPIC`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::sync::Arc;

use common::{Env, Run};
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{fixtures_root, SiteOptions, TestSite};

const KEY: &str = "sk-ant-TEST-MODELLISTE-CLI-000000";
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

// spec: AI-011 [M4]
// spec: AI-018 [M4]
// Nur ein Anthropic-Schlüssel, Vorgabemodelle: Mit Einwilligung ein Abruf der Liste und eine Antwort, ohne kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cli_crawl_loads_the_anthropic_list_only_with_consent() {
    for consent in [true, false] {
        let env = Env::new();
        let home = env.home.path();
        let mock = AiMock::fixtures().unwrap();
        let list = fixtures_root().join("ai/k4-20-acceptance/anthropic-models.json");
        mock.set_models(
            "anthropic",
            serde_json::from_str(&std::fs::read_to_string(list).unwrap()).unwrap(),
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
        settings.ai_app.confirmation_threshold = MicroUsd(u64::MAX);
        settings.ai_app.provider_endpoints.insert(
            "anthropic".into(),
            ProviderEndpoint {
                base_url: Some(server.base_url("anthropic")),
                concurrent_requests: 1,
                ..ProviderEndpoint::default()
            },
        );
        settings.save(home).unwrap();
        if consent {
            let fields = FieldSet::from_ids(FIELDS).unwrap();
            ConsentGate::with_store(Arc::new(FileConsentStore::new(home.join(CONSENT_FILE))))
                .unwrap()
                .grant(ConsentKey::new("anthropic", "decision", fields), 1, None)
                .unwrap();
        }
        let mut config = CrawlConfig::default();
        config.analysis.auto_at_end = false;
        config.speed.threads = 1;
        config.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
        config.ai.enabled = true;
        config.ai.active_questions = vec!["page-type".into()];
        config.save_default(home).unwrap();

        let mut cmd = env.command();
        cmd.env("OPENSPIDER_AI_KEY_ANTHROPIC", KEY)
            .env("OPENSPIDER_LOG", "debug")
            .args(["--crawl", "http://ai.test/"]);
        let run = tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
            .await
            .unwrap();
        assert_eq!(run.code, 0, "{}", run.dump());
        assert!(!run.dump().contains(KEY));

        let count = |path: &str| {
            let log = mock.requests();
            log.iter().filter(|r| r.path.starts_with(path)).count()
        };
        let sent = (
            count("/anthropic/v1/models"),
            count("/anthropic/v1/messages"),
        );
        let file = CrawlFile::open(&env.crawl_files()[0], OpenMode::ReadOnly).unwrap();
        let status: String = file
            .conn()
            .query_row(
                "SELECT status FROM ai_answers WHERE question_id = 'page-type'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let want = if consent {
            "Success"
        } else {
            "Pending (consent)"
        };
        assert_eq!(
            (status.as_str(), sent),
            (want, if consent { (1, 1) } else { (0, 0) })
        );
    }
}
