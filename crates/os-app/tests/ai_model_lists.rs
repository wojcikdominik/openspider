//! Modelllisten vor einem KI-Lauf (08 AI-011, Klarstellung 27.12.2026): Die App lädt nach einem Neustart die Liste eines
//! Anbieters selbst, wenn der Lauf sie braucht. Alles gegen den ai-mock (erfundene Schlüssel), nie „Verbinden“.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use acceptance_d05_support::*;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{DefaultOn, ProviderEndpoint};
use os_model::CrawlConfig;
use os_testsite::{SiteOptions, TestSite};
use serde_json::json;

const KEY: &str = "sk-ant-TEST-MODELLISTE-000000";
const HAIKU: &str = "claude-haiku-5-5";
const MODELS: &str = "/anthropic/v1/models";
const MESSAGES: &str = "/anthropic/v1/messages";

/// Mock, dessen Anthropic-Liste die Modelle der ausgelieferten Vorgabe enthält.
async fn mock() -> Mock {
    let mock = Mock::start().await;
    let list = std::fs::read_to_string(repo_file(
        "tests/fixtures/ai/k4-20-acceptance/anthropic-models.json",
    ))
    .unwrap();
    mock.mock
        .set_models("anthropic", serde_json::from_str(&list).unwrap());
    mock
}

/// Eine Seite, deren Antwort im Mock zur Systemfrage `page-type` passt.
async fn site(dir: &Path) -> TestSite {
    let page = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Boots</title></head>\
        <body><main><h1>Boots</h1><p>One pair of boots. MOCK-ID:d01-fb-choice</p></main></body></html>";
    std::fs::write(
        dir.join("scenario.toml"),
        format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{page}'''\n"
        ),
    )
    .unwrap();
    TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Site startet")
}

/// Frisch gestartete App mit gespeichertem Anthropic-Schlüssel; Einwilligung für `tasks`. Niemand drückt „Verbinden“.
fn app(mock: &Mock, base: &str, tasks: &[&str]) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.anthropic", KEY);
    let config = AppConfig::new(dir.path());
    let mut settings = app_settings(mock, Opts::default());
    settings.ai_app.provider_endpoints.insert(
        "anthropic".into(),
        ProviderEndpoint {
            base_url: Some(base.to_string()),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(&config.paths.settings).unwrap();
    let gate = ConsentGate::with_store(Arc::new(FileConsentStore::new(
        config.paths.settings.join(CONSENT_FILE),
    )))
    .unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for task in tasks {
        gate.grant(ConsentKey::new("anthropic", *task, fields.clone()), 1, None)
            .unwrap();
    }
    let app =
        App::new(AppConfig::new(dir.path()).with_secrets(secrets.clone())).expect("App startet");
    Home { dir, secrets, app }
}

fn config(site: &TestSite, auto_run: bool) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec!["page-type".into()];
    cfg.ai.auto_run = DefaultOn(auto_run);
    cfg
}

fn count(mock: &Mock, path: &str) -> usize {
    mock.log()
        .iter()
        .filter(|r| r.path.starts_with(path))
        .count()
}

fn only_status(path: &Path) -> String {
    let all = statuses(path, "page-type");
    assert_eq!(all.len(), 1, "{all:?}");
    all.into_keys().next().unwrap()
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: INTEG-011 [M4]
// Neustart mit gespeichertem Schlüssel und Einwilligung: Start und Voranschlag senden nichts, der Lauf lädt die Liste einmal
// und beantwortet die Seite; nach einem weiteren Neustart ebenso.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_after_a_restart_loads_the_list_and_answers() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock().await;
    let h = app(&mock, &mock.server.base_url("anthropic"), &["decision"]);
    h.profile(&config(&site, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    close(&h.app).await;
    let h = h.restart();
    open(&h.app, &path).await;

    let estimate = call(&h.app, "ai.costEstimate", json!({})).await;
    assert!(mock.log().is_empty(), "Start und Voranschlag senden nichts");
    assert!(
        estimate.to_string().contains(HAIKU),
        "der Voranschlag nennt das Modell des Laufs: {estimate}"
    );

    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_eq!(only_status(&path), "Success");
    assert_eq!((count(&mock, MODELS), count(&mock, MESSAGES)), (1, 1));

    // Die Liste gilt bis zum Programmende.
    run_ai(&h.app, true).await.expect("zweiter KI-Lauf");
    assert_eq!(count(&mock, MODELS), 1);
}

// spec: AI-011 [M4]
// spec: AI-018 [M4]
// Einwilligung nur für eine andere Aufgabe: kein Request an den Anbieter, auch keine Modellliste.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_consent_for_the_task_no_list_is_fetched() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock().await;
    let h = app(
        &mock,
        &mock.server.base_url("anthropic"),
        &["suggest-title"],
    );
    h.profile(&config(&site, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert!(mock.log().is_empty(), "{:?}", mock.log().len());
    assert_eq!(only_status(&path), "Pending (consent)");
}

// spec: AI-011 [M4]
// spec: AI-020 [M4]
// Gescheiterter Abruf: Die Seite nennt den wirklichen Grund; der nächste Lauf versucht es erneut und beantwortet sie.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_fetch_is_named_and_the_next_run_tries_again() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock().await;
    let h = app(&mock, &mock.server.base_url("anthropic"), &["decision"]);
    h.profile(&config(&site, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    mock.scenario("anthropic", "401", 1).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let status = only_status(&path);
    assert!(status.starts_with("Error: 401"), "{status}");
    assert_eq!((count(&mock, MODELS), count(&mock, MESSAGES)), (1, 0));

    let again = json!({"confirmed": true, "selection": "failed"});
    outcome(&h.app, "ai.decisionsRun", again)
        .await
        .expect("Fehlgeschlagene erneut anfragen");
    assert_eq!(only_status(&path), "Success");
    assert_eq!((count(&mock, MODELS), count(&mock, MESSAGES)), (2, 1));
}

// spec: AI-011 [M4]
// spec: AI-009 [M4]
// Der Anbieter wiederholt den Schlüssel in seiner Fehlermeldung: Er steht weder im Status noch sonst in der Crawl-Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_echoed_key_is_not_stored() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let body = json!({"type": "error", "error": {"type": "authentication_error",
                "message": format!("invalid x-api-key {KEY}")}})
            .to_string();
            let _ = stream
                .write_all(
                    format!(
                        "HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await;
        }
    });
    let h = app(&mock, &base, &["decision"]);
    h.profile(&config(&site, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let result = run_ai(&h.app, true).await;
    assert!(!format!("{result:?}").contains(KEY));
    let status = only_status(&path);
    assert!(status.starts_with("Error: 401"), "{status}");
    close(&h.app).await;
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes()));
}

// spec: AI-011 [M4]
// spec: AI-035 [M4]
// Fragen während des Crawls: Der Crawl lädt seine Seite, obwohl die Modellliste noch aussteht; danach wird sie beantwortet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_during_the_crawl_wait_for_the_list_but_the_crawl_does_not() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock().await;
    let h = app(&mock, &mock.server.base_url("anthropic"), &["decision"]);
    h.profile(&config(&site, true));
    mock.scenario("anthropic", "hold", 1).await;
    start_crawl(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until(
        "Seite trotz ausstehender Liste gespeichert",
        Duration::from_secs(60),
        || count(&mock, MODELS) == 1 && q_i64(&path, CRAWLED) >= 1,
    )
    .await;
    assert_eq!(count(&mock, MESSAGES), 0);
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("{}/release", mock.server.base_url("__mock")))
        .json(&json!({"provider": "anthropic"}))
        .send()
        .await
        .unwrap();
    wait_state(
        &h.app,
        os_model::CrawlState::Completed,
        Duration::from_secs(90),
    )
    .await;
    // Die KI-Warteschlange darf nach dem Crawl-Ende noch arbeiten.
    wait_until("Frage beantwortet", Duration::from_secs(60), || {
        statuses(&path, "page-type").contains_key("Success")
    })
    .await;
    assert_eq!(only_status(&path), "Success");
    assert_eq!((count(&mock, MODELS), count(&mock, MESSAGES)), (1, 1));
}

// spec: AI-011 [M4]
// spec: AI-041 [M4]
// Titelvorschläge laden die Liste ebenso, mit der Einwilligung ihrer eigenen Aufgabe.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn suggestions_load_the_list_as_well() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path()).await;
    let mock = mock().await;
    let h = app(
        &mock,
        &mock.server.base_url("anthropic"),
        &["suggest-title"],
    );
    h.profile(&config(&site, false));
    crawl_to_end(&h.app, START).await;
    outcome(
        &h.app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "confirmed": true}),
    )
    .await
    .expect("Vorschlagslauf");
    assert_eq!(count(&mock, MODELS), 1);
    assert!(count(&mock, MESSAGES) >= 1);
}
