//! Modelllisten vor den KI-Fragen eines über MCP gestarteten Crawls (08 AI-011, Klarstellung 27.12.2026). Der Server läuft
//! als eigener Prozess (STDIO) gegen den ai-mock; der erfundene Schlüssel kommt aus `OPENSPIDER_AI_KEY_ANTHROPIC`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use os_ai::policy::{ConsentGate, ConsentKey, FieldSet, InputField};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_mcp::settings::{self, McpSettings};
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{fixtures_root, SiteOptions, TestSite};
use rmcp::model::CallToolRequestParams;
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::ServiceExt;
use serde_json::json;

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const KEY: &str = "sk-ant-TEST-MODELLISTE-MCP-000000";

fn answer(crawls: &Path) -> Option<String> {
    let file = std::fs::read_dir(crawls).ok()?.flatten().find(|f| {
        let name = f.file_name();
        name.to_string_lossy().ends_with(".ospider")
    })?;
    let file = CrawlFile::open(&file.path(), OpenMode::ReadOnly).ok()?;
    let sql = "SELECT status FROM ai_answers WHERE question_id = 'page-type'";
    file.conn().query_row(sql, [], |r| r.get(0)).ok()
}

// spec: AI-011 [M4]
// spec: AI-018 [M4]
// spec: AGENT-020 [M4]
// Mit Einwilligung ein Abruf der Liste und eine Antwort, ohne Einwilligung kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_crawl_over_mcp_loads_the_anthropic_list_only_with_consent() {
    for consent in [true, false] {
        let home = tempfile::tempdir().unwrap();
        let crawls = home.path().join("crawls");
        let mock = AiMock::fixtures().unwrap();
        let list = fixtures_root().join("ai/k4-20-acceptance/anthropic-models.json");
        let list = std::fs::read_to_string(list).unwrap();
        mock.set_models("anthropic", serde_json::from_str(&list).unwrap());
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let page = "<!doctype html><html lang=\"en\"><head><title>Boots</title></head>\
            <body><main><h1>Boots</h1><p>One pair of boots. MOCK-ID:d01-fb-choice</p></main></body></html>";
        let dir = tempfile::tempdir().unwrap();
        let scenario = format!("[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{page}'''\n");
        std::fs::write(dir.path().join("scenario.toml"), scenario).unwrap();
        let options = SiteOptions {
            port: 0,
            log_requests: true,
        };
        let site = TestSite::start_dir_with(dir.path(), options).await.unwrap();

        let mut app = AppSettings::default();
        app.ai_app.preview_enabled = true;
        app.ai_app.confirmation_threshold = MicroUsd(u64::MAX);
        let endpoint = ProviderEndpoint {
            base_url: Some(server.base_url("anthropic")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        };
        app.ai_app
            .provider_endpoints
            .insert("anthropic".into(), endpoint);
        app.save(home.path()).unwrap();
        let mcp = McpSettings {
            allow_private_targets: true,
            ..McpSettings::default()
        };
        settings::save(&home.path().join("mcp.toml"), &mcp).unwrap();
        if consent {
            let store = FileConsentStore::new(home.path().join(CONSENT_FILE));
            let gate = ConsentGate::with_store(Arc::new(store)).unwrap();
            let fields = FieldSet::from_iter(InputField::ALL);
            let key = ConsentKey::new("anthropic", "decision", fields);
            gate.grant(key, 1, None).unwrap();
        }
        let mut config = CrawlConfig::default();
        config.analysis.auto_at_end = false;
        config.speed.threads = 1;
        config.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
        config.ai.enabled = true;
        config.ai.active_questions = vec!["page-type".into()];
        config.save_default(home.path()).unwrap();

        let command = tokio::process::Command::new(BIN).configure(|cmd| {
            cmd.env("OPENSPIDER_HOME", home.path())
                .env("OPENSPIDER_SECRET_STORE", "memory")
                .env("OPENSPIDER_AI_KEY_ANTHROPIC", KEY)
                .env(
                    "OPENSPIDER_API_BASE_ANTHROPIC",
                    server.base_url("anthropic"),
                )
                .arg("--crawl-dir")
                .arg(&crawls)
                .args(["--allow", "crawl"]);
        });
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let args = json!({"url": "http://ai.test/"});
        let request = CallToolRequestParams::new("start_crawl")
            .with_arguments(args.as_object().unwrap().clone());
        let started = client.call_tool(request).await.unwrap();
        assert_ne!(started.is_error, Some(true), "{started:?}");
        assert!(!format!("{started:?}").contains(KEY));

        let want = if consent {
            "Success"
        } else {
            "Pending (consent)"
        };
        // Die KI-Warteschlange darf nach dem Crawl-Ende noch arbeiten.
        let done = tokio::time::timeout(Duration::from_secs(90), async {
            while answer(&crawls).as_deref() != Some(want) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        assert!(done.await.is_ok(), "{:?} statt {want}", answer(&crawls));
        let count = |path: &str| {
            let log = mock.requests();
            log.iter().filter(|r| r.path.starts_with(path)).count()
        };
        let sent = (
            count("/anthropic/v1/models"),
            count("/anthropic/v1/messages"),
        );
        assert_eq!(sent, if consent { (1, 1) } else { (0, 0) });
        client.cancel().await.unwrap();
    }
}
