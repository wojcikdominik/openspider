//! Preise, die erst die Modellliste nennt (08 AI-005, AI-011 Klarstellung 27.12.2026, AI-012): Der Voranschlag nach einem
//! Neustart kennt sie nicht. Über der Schwelle wartet der Lauf deshalb trotz `confirmed` auf eine neue Bestätigung. Alles
//! gegen den ai-mock (OpenRouter, erfundener Schlüssel), nie „Verbinden“.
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

const MODELS: &str = "/openrouter/api/v1/models";
const CHAT: &str = "/openrouter/api/v1/chat/completions";
const EMBED: &str = "/openrouter/api/v1/embeddings";

async fn site(dir: &Path) -> TestSite {
    let page = "<!doctype html><html lang=\"en\"><head><title>Boots</title></head>\
        <body><main><h1>Boots</h1><p>One pair of boots for long walks in the rain.</p></main></body></html>";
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

/// Gecrawlte Site in einer App mit OpenRouter-Schlüssel, Einwilligung und der Schwelle `threshold` µUSD.
async fn crawled(mock: &Mock, site: &TestSite, threshold: u64) -> (Home, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openrouter", "sk-or-TEST-PREISE-000000");
    let config = AppConfig::new(dir.path());
    let opts = Opts {
        threshold,
        ..Opts::default()
    };
    let mut settings = app_settings(mock, opts);
    settings.ai_app.provider_endpoints.insert(
        "openrouter".into(),
        ProviderEndpoint {
            base_url: Some(format!("{}/api/v1", mock.server.base_url("openrouter"))),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(&config.paths.settings).unwrap();
    let store = FileConsentStore::new(config.paths.settings.join(CONSENT_FILE));
    let gate = ConsentGate::with_store(Arc::new(store)).unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for task in ["decision", "suggest-title", "embedding"] {
        gate.grant(ConsentKey::new("openrouter", task, fields.clone()), 1, None)
            .unwrap();
    }
    let app = AppConfig::new(dir.path()).with_secrets(secrets.clone());
    let app = App::new(app).expect("App startet");
    let h = Home { dir, secrets, app };
    h.profile(&profile_for(site));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    (h, path)
}

fn profile_for(site: &TestSite) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.auto_run = DefaultOn(false);
    cfg.ai.active_questions = vec!["page-type".into()];
    for task in ["decision", "suggest-title"] {
        let model = TaskModelConfig {
            model: Some(ModelChoice {
                provider: "openrouter".into(),
                model: "mock/text".into(),
                endpoint: "chat-completions".into(),
            }),
            ..TaskModelConfig::default()
        };
        cfg.ai.tasks.insert(task.into(), model);
    }
    cfg.extraction.store_html = true;
    cfg.embeddings.enabled = true;
    cfg.embeddings.source_prompt = Some("thema".into());
    cfg.ai.prompts = vec![json!({
        "id": "thema", "name": "Thema", "provider": "openrouter", "category": "embeddings",
        "model": "mock/embedding", "input": {"type": "pageText"},
    })];
    cfg
}

fn count(mock: &Mock, path: &str) -> usize {
    mock.log()
        .iter()
        .filter(|r| r.path.starts_with(path))
        .count()
}

async fn estimate(app: &App, tasks: Value) -> Value {
    call(app, "ai.costEstimate", json!({ "tasks": tasks })).await
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// Fragen über der Schwelle: Der erste Lauf ruft die Liste ab und wartet; der Voranschlag nennt danach die Kosten, und die
// Bestätigung dazu gibt den Lauf frei.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_wait_for_a_new_confirmation_once_the_price_is_known() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, 1).await;

    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_eq!((count(&mock, MODELS), count(&mock, CHAT)), (1, 0));
    assert_eq!(
        count_status(&path, "page-type", "Pending (confirmation)"),
        1
    );

    let plan = estimate(&h.app, json!([])).await;
    assert_eq!(plan["confirmationRequired"], true, "{plan}");
    run_ai(&h.app, true).await.expect("bestätigter KI-Lauf");
    assert_eq!(count(&mock, MODELS), 1);
    assert!(count(&mock, CHAT) >= 1);
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// Unter der Schwelle braucht der erst jetzt bekannte Preis keine Bestätigung.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn below_the_threshold_the_run_goes_on() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, _) = crawled(&mock, &site, 1_000_000).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let asked = count(&mock, CHAT);
    assert!(asked >= 1);
    let args = json!({"tasks": ["suggest-title"], "confirmed": true});
    outcome(&h.app, "ai.suggestRun", args)
        .await
        .expect("Vorschlagslauf");
    assert!(count(&mock, CHAT) > asked);
    assert_eq!(count(&mock, MODELS), 1);
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: AI-070 [M4]
// Vorschläge ebenso; ihr Voranschlag nennt nach dem Abruf Modell und Kosten.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn suggestions_wait_for_a_new_confirmation_once_the_price_is_known() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, 1).await;
    let args = json!({"tasks": ["suggest-title"], "confirmed": true});

    outcome(&h.app, "ai.suggestRun", args.clone())
        .await
        .expect("Vorschlagslauf");
    assert_eq!((count(&mock, MODELS), count(&mock, CHAT)), (1, 0));
    let waiting = "SELECT COUNT(*) FROM ai_suggestions WHERE status = 'Pending (confirmation)'";
    assert_eq!(q_i64(&path, waiting), 1);

    let plan = estimate(&h.app, json!(["suggest-title"])).await;
    assert_eq!(plan["confirmationRequired"], true, "{plan}");
    assert!(plan.to_string().contains("mock/text"), "{plan}");
    outcome(&h.app, "ai.suggestRun", args)
        .await
        .expect("bestätigter Vorschlagslauf");
    assert_eq!(count(&mock, MODELS), 1);
    assert!(count(&mock, CHAT) >= 1);
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: INTEG-185 [M4]
// Semantische Suche nach einem Neustart: Die Anfrage lädt die Liste, fragt mit den Kosten nach und liefert dann Treffer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_search_after_a_restart_loads_the_list_and_asks_with_the_cost() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, path) = crawled(&mock, &site, 1).await;
    let run = json!({"tasks": ["embedding"], "confirmed": true});
    for sent in [0, 1] {
        let r = outcome(&h.app, "ai.semanticRun", run.clone())
            .await
            .expect("Embedding-Lauf");
        assert_eq!(
            (count(&mock, MODELS), count(&mock, EMBED)),
            (1, sent),
            "{r}"
        );
        if let Some(op) = r["analysis"]["opId"].as_str() {
            wait_op(&h.app, op).await.expect("Analyse");
        }
    }
    close(&h.app).await;
    let h = h.restart();
    open(&h.app, &path).await;

    let search = json!({"query": "boots for hiking", "minScore": 0.0, "confirmed": true});
    let asked = try_call(&h.app, "ai.semanticSearch", search.clone())
        .await
        .expect_err("fragt zuerst nach");
    assert_eq!(asked.message_key, "err-embeddings-confirm", "{asked:?}");
    assert_eq!((count(&mock, MODELS), count(&mock, EMBED)), (2, 1));
    call(&h.app, "ai.semanticSearch", search).await;
    assert_eq!((count(&mock, MODELS), count(&mock, EMBED)), (2, 2));
}

// spec: AI-008 [M4]
// spec: AI-011 [M4]
// Nach „Verbinden“ ist das Embedding-Modell bekannt, sein Preis noch nicht: Der erste Lauf holt ihn und wartet, der zweite
// sendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_connected_account_can_run_embeddings() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = Mock::start().await;
    let (h, _) = crawled(&mock, &site, 1).await;
    let connect = json!({"action": "connect", "provider": "openrouter"});
    outcome(&h.app, "ai.accountsTest", connect)
        .await
        .expect("Verbinden");
    assert_eq!(count(&mock, MODELS), 1);
    for sent in [0, 1] {
        let args = json!({"tasks": ["embedding"], "confirmed": true});
        let r = outcome(&h.app, "ai.semanticRun", args)
            .await
            .expect("Embedding-Lauf");
        assert_eq!(
            (count(&mock, MODELS), count(&mock, EMBED)),
            (2, sent),
            "{r}"
        );
        if let Some(op) = r["analysis"]["opId"].as_str() {
            wait_op(&h.app, op).await.expect("Analyse");
        }
    }
}
