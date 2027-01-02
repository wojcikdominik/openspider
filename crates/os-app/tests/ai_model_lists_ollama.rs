//! Lokale Modelle über Ollama (08 AI-006, AI-008, AI-011 Klarstellung 27.12.2026): Fragen und Embeddings finden ihr Modell
//! nach „Verbinden“ und nach einem Neustart ohne „Verbinden“. Die Modellliste des ai-mock nennt `capabilities` wie der
//! Ollama-Server (`completion`, `embedding`); ein Fall kommt ohne diese Angabe aus.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use acceptance_d05_support::*;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{DefaultOn, ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::CrawlConfig;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const TAGS: &str = "/ollama/api/tags";
const CHAT: &str = "/ollama/api/chat";
const EMBED: &str = "/ollama/api/embed";
/// Der Name verrät die Fähigkeit absichtlich nicht.
const VECTORS: &str = "lokal-b";

fn labelled() -> Value {
    json!({"models": [
        {"name": "lokal-a", "model": "lokal-a", "capabilities": ["completion", "tools"]},
        {"name": VECTORS, "model": VECTORS, "capabilities": ["embedding"]},
    ]})
}

fn unlabelled() -> Value {
    json!({"models": [{"name": VECTORS, "model": VECTORS}]})
}

async fn mock(models: Value) -> Mock {
    let mock = Mock::start().await;
    mock.mock.set_models("ollama", models);
    mock
}

async fn site(dir: &Path) -> TestSite {
    let page = "<!doctype html><html lang=\"en\"><head><title>Boots</title></head>\
        <body><main><h1>Boots</h1><p>One pair of boots. MOCK-ID:d01-fb-choice</p></main></body></html>";
    std::fs::write(
        dir.join("scenario.toml"),
        format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{page}'''\n"
        ),
    )
    .unwrap();
    let options = SiteOptions {
        port: 0,
        log_requests: true,
    };
    TestSite::start_dir_with(dir, options)
        .await
        .expect("Site startet")
}

fn config(site: &TestSite) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.auto_run = DefaultOn(false);
    cfg.ai.active_questions = vec!["page-type".into()];
    for (task, model, endpoint) in [
        ("decision", "lokal-a", "chat-completions"),
        ("embedding", VECTORS, "embeddings"),
    ] {
        let model = TaskModelConfig {
            model: Some(ModelChoice {
                provider: "ollama".into(),
                model: model.into(),
                endpoint: endpoint.into(),
            }),
            ..TaskModelConfig::default()
        };
        cfg.ai.tasks.insert(task.into(), model);
    }
    cfg.extraction.store_html = true;
    cfg.embeddings.enabled = true;
    cfg
}

/// Gecrawlte Site in einer frisch gestarteten App mit Server-URL und Einwilligung; niemand hat „Verbinden“ gedrückt.
async fn crawled(mock: &Mock, site: &TestSite) -> (Home, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let app_config = AppConfig::new(dir.path());
    let mut settings = app_settings(mock, Opts::default());
    settings.ai_app.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(mock.server.base_url("ollama")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(&app_config.paths.settings).unwrap();
    let store = FileConsentStore::new(app_config.paths.settings.join(CONSENT_FILE));
    let gate = ConsentGate::with_store(Arc::new(store)).unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for task in ["decision", "embedding"] {
        gate.grant(ConsentKey::new("ollama", task, fields.clone()), 1, None)
            .unwrap();
    }
    let app = App::new(app_config.with_secrets(secrets.clone())).expect("App startet");
    let h = Home { dir, secrets, app };
    h.profile(&config(site));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    (h, path)
}

async fn connect(app: &App) {
    let args = json!({"action": "connect", "provider": "ollama"});
    outcome(app, "ai.accountsTest", args)
        .await
        .expect("Verbinden");
}

/// Embedding-Lauf samt anschließender Analyse.
async fn embed(app: &App) -> Value {
    let args = json!({"tasks": ["embedding"], "confirmed": true});
    let r = outcome(app, "ai.semanticRun", args)
        .await
        .expect("Embedding-Lauf");
    if let Some(op) = r["analysis"]["opId"].as_str() {
        wait_op(app, op).await.expect("Analyse");
    }
    r
}

fn count(mock: &Mock, path: &str) -> usize {
    mock.log()
        .iter()
        .filter(|r| r.path.starts_with(path))
        .count()
}

/// Zuweisbare Ollama-Modelle einer Aufgabe in der Modellwahl.
async fn offered(app: &App, task: &str) -> Vec<String> {
    let view = call(app, "ai.settingsGet", Value::Null).await;
    let rows = view["tasks"].as_array().expect("Aufgaben");
    let row = rows.iter().find(|r| r["task"] == task).expect("Aufgabe");
    row["models"]
        .as_array()
        .expect("Modelle")
        .iter()
        .filter(|o| o["provider"] == "ollama" && o["assignable"] == true)
        .map(|o| o["model"].as_str().unwrap().to_string())
        .collect()
}

// spec: AI-006 [M4]
// spec: AI-008 [M4]
// spec: AI-011 [M4]
// Nach „Verbinden“ bietet die Modellwahl das Embedding-Modell nur für Embeddings an, das Chat-Modell nur für Textaufgaben;
// der Lauf fordert die Vektoren an.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_connected_server_offers_and_runs_its_embedding_model() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock(labelled()).await;
    let (h, _) = crawled(&mock, &site).await;
    connect(&h.app).await;
    assert_eq!(offered(&h.app, "embedding").await, [VECTORS]);
    assert_eq!(offered(&h.app, "suggest-title").await, ["lokal-a"]);
    let r = embed(&h.app).await;
    assert_eq!(r["vectors"], 1, "{r}");
    assert_eq!((count(&mock, TAGS), count(&mock, EMBED)), (1, 1));
}

// spec: AI-008 [M4]
// spec: AI-011 [M4]
// spec: INTEG-185 [M4]
// Ohne „Verbinden“ lädt der Lauf die Liste selbst; nach einem Neustart ebenso die semantische Suche.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn embeddings_find_their_model_after_a_restart() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock(labelled()).await;
    let (h, path) = crawled(&mock, &site).await;
    let r = embed(&h.app).await;
    assert_eq!(r["vectors"], 1, "{r}");
    assert_eq!((count(&mock, TAGS), count(&mock, EMBED)), (1, 1));

    close(&h.app).await;
    let h = h.restart();
    open(&h.app, &path).await;
    let search = json!({"query": "boots for hiking", "minScore": 0.0, "confirmed": true});
    call(&h.app, "ai.semanticSearch", search).await;
    assert_eq!(count(&mock, EMBED), 2);
}

// spec: AI-001 [M4]
// spec: AI-008 [M4]
// Nennt der Server keine Fähigkeiten, ist das Modell für beides wählbar und zählt als eines.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_without_capabilities_offers_its_model_for_both() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock(unlabelled()).await;
    let (h, _) = crawled(&mock, &site).await;
    connect(&h.app).await;
    assert_eq!(offered(&h.app, "embedding").await, [VECTORS]);
    assert_eq!(offered(&h.app, "suggest-title").await, [VECTORS]);
    let view = call(&h.app, "ai.accountsList", Value::Null).await;
    let accounts = view["accounts"].as_array().expect("Konten");
    let ollama = accounts.iter().find(|a| a["provider"] == "ollama");
    assert_eq!(ollama.expect("Ollama")["modelCount"], 1);
    let r = embed(&h.app).await;
    assert_eq!(r["vectors"], 1, "{r}");
}

// spec: AI-006 [M4]
// spec: AI-011 [M4]
// Fragen über ein lokales Modell: Nach einem Neustart lädt der Lauf die Liste einmal und beantwortet die Seite.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_load_the_local_list_after_a_restart() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock(labelled()).await;
    let (h, path) = crawled(&mock, &site).await;
    close(&h.app).await;
    let h = h.restart();
    open(&h.app, &path).await;
    assert_eq!(count(&mock, TAGS), 0);
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let all = statuses(&path, "page-type");
    assert_eq!(all.get("Success"), Some(&1), "{all:?}");
    assert_eq!((count(&mock, TAGS), count(&mock, CHAT)), (1, 1));
}
