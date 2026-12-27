//! Lokale Modelle über Ollama kosten nichts (08 AI-006, AI-012): Fragen und Vorschläge laufen nach „Verbinden“ und nach einem
//! Neustart, der Voranschlag nennt 0, auch wenn ein eigener Preis hinterlegt ist. Alles gegen den ai-mock; Schwelle 1 µUSD,
//! jeder Preis über 0 würde den Lauf also anhalten.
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

/// Modell der Ollama-Liste des Mocks.
const MODEL: &str = "mock-llama";
const TAGS: &str = "/ollama/api/tags";
const CHAT: &str = "/ollama/api/chat";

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

fn profile_for(site: &TestSite, auto_run: bool) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.auto_run = DefaultOn(auto_run);
    cfg.ai.active_questions = vec!["page-type".into()];
    for task in ["decision", "suggest-title"] {
        let model = TaskModelConfig {
            model: Some(ModelChoice {
                provider: "ollama".into(),
                model: MODEL.into(),
                endpoint: "chat-completions".into(),
            }),
            ..TaskModelConfig::default()
        };
        cfg.ai.tasks.insert(task.into(), model);
    }
    cfg.extraction.store_html = true;
    cfg
}

/// Gecrawlte Site in einer frisch gestarteten App mit Server-URL und Einwilligung; niemand hat „Verbinden“ gedrückt.
async fn crawled(mock: &Mock, site: &TestSite, auto_run: bool) -> (Home, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let config = AppConfig::new(dir.path());
    let opts = Opts {
        threshold: 1,
        ..Opts::default()
    };
    let mut settings = app_settings(mock, opts);
    settings.ai_app.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(mock.server.base_url("ollama")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(&config.paths.settings).unwrap();
    let store = FileConsentStore::new(config.paths.settings.join(CONSENT_FILE));
    let gate = ConsentGate::with_store(Arc::new(store)).unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for task in ["decision", "suggest-title"] {
        gate.grant(ConsentKey::new("ollama", task, fields.clone()), 1, None)
            .unwrap();
    }
    let app = App::new(config.with_secrets(secrets.clone())).expect("App startet");
    let h = Home { dir, secrets, app };
    h.profile(&profile_for(site, auto_run));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    (h, path)
}

async fn restarted(h: Home, path: &Path) -> Home {
    close(&h.app).await;
    let h = h.restart();
    open(&h.app, path).await;
    h
}

async fn connect(app: &App) {
    let args = json!({"action": "connect", "provider": "ollama"});
    outcome(app, "ai.accountsTest", args)
        .await
        .expect("Verbinden");
}

fn count(mock: &Mock, path: &str) -> usize {
    mock.log()
        .iter()
        .filter(|r| r.path.starts_with(path))
        .count()
}

/// Kosten aller Protokollzeilen.
fn logged_cost(path: &Path) -> i64 {
    q_i64(
        path,
        "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests",
    )
}

fn assert_answered(path: &Path) {
    let all = statuses(path, "page-type");
    assert_eq!(all.get("Success"), Some(&1), "{all:?}");
    assert_eq!(logged_cost(path), 0);
}

/// Vorschlagslauf, der das Modell gefragt hat.
async fn suggest(app: &App, mock: &Mock, path: &Path) {
    let before = count(mock, CHAT);
    let args = json!({"tasks": ["suggest-title"], "confirmed": true});
    let r = outcome(app, "ai.suggestRun", args)
        .await
        .expect("Vorschlagslauf");
    assert!(count(mock, CHAT) > before, "{r}");
    assert_eq!(logged_cost(path), 0);
}

/// Voranschlag einer Aufgabe: ausführbar, Kosten 0, keine Rückfrage.
async fn assert_free(app: &App, tasks: Value, task: &str) {
    if task.starts_with("suggest-") {
        // Wie der Dialog: Er plant vor dem Voranschlag.
        let plan = call(app, "ai.suggestPlan", json!({ "tasks": tasks })).await;
        assert_eq!(plan["expectedMicroUsd"], 0, "{plan}");
        assert_eq!(
            plan["elements"][0]["estimate"]["provider"], "ollama",
            "{plan}"
        );
    }
    let view = call(app, "ai.costEstimate", json!({ "tasks": tasks })).await;
    let sections = view["sections"].as_array().expect("Abschnitte").iter();
    let row = sections
        .flat_map(|s| s["rows"].as_array().unwrap())
        .find(|r| r["task"] == task)
        .unwrap_or_else(|| panic!("{task}: {view}"));
    assert_eq!(row["model"], MODEL, "{row}");
    assert_eq!(row["executable"], true, "{row}");
    assert_eq!(row["expectedMicroUsd"], 0, "{row}");
    assert_eq!(view["confirmationRequired"], false, "{view}");
}

// spec: AI-006 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_run_after_connecting() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, false).await;
    connect(&h.app).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_answered(&path);
}

// spec: AI-006 [M4]
// spec: AI-011 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_run_after_a_restart() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, false).await;
    let h = restarted(h, &path).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_answered(&path);
    assert_eq!(count(&mock, TAGS), 1);
}

// spec: AI-006 [M4]
// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_run_during_the_crawl() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (_h, path) = crawled(&mock, &site, true).await;
    // Die Warteschlange darf nach dem Crawl-Ende noch arbeiten.
    let answered = || statuses(&path, "page-type").contains_key("Success");
    for _ in 0..3000 {
        if answered() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_answered(&path);
}

// spec: AI-006 [M4]
// spec: AI-070 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn suggestions_run_after_connecting() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, false).await;
    connect(&h.app).await;
    suggest(&h.app, &mock, &path).await;
}

// spec: AI-006 [M4]
// spec: AI-011 [M4]
// spec: AI-070 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn suggestions_run_after_a_restart() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, false).await;
    let h = restarted(h, &path).await;
    suggest(&h.app, &mock, &path).await;
}

// spec: AI-006 [M4]
// spec: AI-012 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_estimate_of_questions_is_zero() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, _) = crawled(&mock, &site, false).await;
    assert_free(&h.app, json!([]), "decision").await;
    assert_eq!((count(&mock, TAGS), count(&mock, CHAT)), (0, 0));
    connect(&h.app).await;
    assert_free(&h.app, json!([]), "decision").await;
}

// spec: AI-006 [M4]
// spec: AI-012 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_estimate_of_suggestions_is_zero() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, _) = crawled(&mock, &site, false).await;
    assert_free(&h.app, json!(["suggest-title"]), "suggest-title").await;
    assert_eq!((count(&mock, TAGS), count(&mock, CHAT)), (0, 0));
    connect(&h.app).await;
    assert_free(&h.app, json!(["suggest-title"]), "suggest-title").await;
}

// spec: AI-006 [M4]
// spec: AI-010 [M4]
// Ein hinterlegter eigener Preis macht ein lokales Modell nicht kostenpflichtig.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_own_price_does_not_make_a_local_model_cost_money() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, false).await;
    let price = json!({"inputPerMillion": "1000", "outputPerMillion": "1000"});
    let args = json!({"action": "setPrice", "provider": "ollama", "model": MODEL,
        "endpoint": "chat-completions", "price": price});
    outcome(&h.app, "ai.accountsTest", args)
        .await
        .expect("Preis");
    assert_free(&h.app, json!([]), "decision").await;
    assert_free(&h.app, json!(["suggest-title"]), "suggest-title").await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_answered(&path);
    suggest(&h.app, &mock, &path).await;
}
