//! Modelllisten vor „Frag den Crawl“, Redirect-Mapping, Linkvorschlägen und Maßnahmenplan (08 AI-011, Klarstellung
//! 27.12.2026; AI-012): Nach einem Neustart läuft jede Aufgabe ohne „Verbinden“. Fixture-Site `ai/links`, alles über
//! OpenRouter am ai-mock mit erfundenem Schlüssel.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;

use os_app::dto::{OpState, OpStatus};
use os_app::{App, AppConfig};
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_fetch::{MemorySecretStore, SecretStoreMut};
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::{call, open_in, wait_op, Mock, NO_CONFIRMATION};

const MODELS: &str = "/openrouter/api/v1/models";
const CHAT: &str = "/openrouter/api/v1/chat/completions";
const EMBED: &str = "/openrouter/api/v1/embeddings";

/// Eine der Aufgaben mit ihren Commands.
struct Task {
    id: &'static str,
    plan: &'static str,
    settings: Value,
    run: &'static str,
    args: Value,
    /// Meldung, mit der ein Lauf statt eines Ergebnisses auf die Bestätigung wartet.
    waits_with: Option<&'static str>,
}

struct Bench {
    dir: tempfile::TempDir,
    mock: Mock,
    path: PathBuf,
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    for task in [
        "ask-sql",
        "redirect-confirm",
        "link-anchor",
        "audit-summary",
    ] {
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
    cfg.embeddings.enabled = true;
    cfg.embeddings.source_prompt = Some("thema".into());
    cfg.ai.prompts = vec![json!({
        "id": "thema", "name": "Thema", "provider": "openrouter", "category": "embeddings",
        "model": "mock/embedding", "input": {"type": "pageText"},
    })];
    cfg
}

impl Bench {
    /// Gecrawlte Website, deren Seiten Vektoren haben.
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mock = Mock::start().await;
        let fx = crawl_fixture_with("ai/links", "http://www.links.test/", config(), test_deps());
        let fx = fx.await;
        fx.file.checkpoint_and_truncate().unwrap();
        drop(fx.file);
        let path = dir.path().join("links.ospider");
        std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
        let bench = Self { dir, mock, path };
        let app = bench.start(NO_CONFIRMATION);
        done(&app, "analysis.start", json!({"steps": null})).await;
        grant(&app, "embedding").await;
        let run = json!({"tasks": ["embedding"], "confirmed": true});
        let r = done(&app, "ai.semanticRun", run).await;
        assert!(r["vectors"].as_u64().unwrap() > 1, "{r}");
        if r["analysis"]["opId"].is_string() {
            wait_op(&app, &r["analysis"]).await;
        }
        bench
    }

    /// Programmstart mit geöffneter Crawl-Datei: Schlüssel und Einwilligungen bleiben, Modelllisten nicht.
    fn start(&self, threshold: u64) -> App {
        let home = self.dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut s = os_model::settings::AppSettings::load(&home).unwrap_or_default();
        s.ai_app.preview_enabled = true;
        s.ai_app.confirmation_threshold = MicroUsd(threshold);
        s.ai_app.provider_endpoints.insert(
            "openrouter".into(),
            ProviderEndpoint {
                base_url: Some(self.mock.url("/openrouter/api/v1")),
                concurrent_requests: 1,
                ..ProviderEndpoint::default()
            },
        );
        s.save(&home).unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        secrets.set("ai.openrouter", "sk-or-TEST-AUFGABEN-000");
        let app = App::new(AppConfig::new(&home).with_secrets(secrets)).expect("App startet");
        open_in(&app, &self.path);
        app
    }

    fn count(&self, path: &str) -> usize {
        let log = self.mock.mock.requests();
        log.iter().filter(|r| r.path.starts_with(path)).count()
    }

    /// Abrufe der Modellliste, Anfragen an das Textmodell, Anfragen an das Embedding-Modell.
    fn sent(&self) -> (usize, usize, usize) {
        (self.count(MODELS), self.count(CHAT), self.count(EMBED))
    }
}

async fn ok(app: &App, name: &str, args: Value) -> Value {
    call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

async fn done(app: &App, name: &str, args: Value) -> Value {
    let op = wait_op(app, &ok(app, name, args).await).await;
    assert_eq!(op.state, OpState::Done, "{name}: {op:?}");
    serde_json::to_value(op.result).unwrap()
}

/// Stimmt den Zeilen der Datenflussübersicht zu, die diese Aufgabe nennen.
async fn grant(app: &App, task: &str) {
    ok(app, "ai.costBudget", Value::Null).await;
    let status = ok(app, "ai.consentStatus", Value::Null).await;
    let rows = status["requests"].as_array().unwrap().iter();
    let keys: Vec<Value> = rows
        .map(|r| r["row"]["key"].clone())
        .filter(|k| k["task"] == task)
        .collect();
    assert!(!keys.is_empty(), "{task}: {status}");
    ok(app, "ai.consentGrant", json!({ "grant": keys })).await;
}

async fn run(app: &App, task: &Task) -> OpStatus {
    ok(app, task.plan, task.settings.clone()).await;
    wait_op(app, &ok(app, task.run, task.args.clone()).await).await
}

fn assert_waits(op: &OpStatus, task: &Task) {
    match task.waits_with {
        Some(message) => assert_eq!(op.error.as_ref().unwrap().message_key, message, "{op:?}"),
        None => {
            assert_eq!(op.state, OpState::Done, "{op:?}");
            let result = serde_json::to_value(&op.result).unwrap();
            assert_eq!(result["end"], "NeedsConfirmation", "{result}");
        }
    }
}

/// Übersicht und Voranschlag senden nichts, ohne Einwilligung auch der Lauf nicht. Danach lädt der Lauf die Liste einmal;
/// über der Schwelle wartet er trotz `confirmed`, weil der Voranschlag den Preis nicht kannte.
async fn runs_after_a_restart(b: &Bench, task: Task) {
    let before = b.sent();
    let app = b.start(1);
    ok(&app, task.plan, task.settings.clone()).await;
    // Das Mapping hat die Einwilligung für Embeddings schon und darf dafür die Liste laden.
    if task.id != "redirect-confirm" {
        run(&app, &task).await;
        assert_eq!(b.sent(), before, "{}: ohne Einwilligung", task.id);
    }
    grant(&app, task.id).await;
    if task.id == "redirect-confirm" {
        grant(&app, "embedding").await;
    }
    let plan = ok(&app, "ai.costEstimate", json!({"tasks": [task.id]})).await;
    assert!(plan.to_string().contains("mock/text"), "{plan}");
    assert_eq!(b.sent(), before, "{}: Voranschlag", task.id);

    assert_waits(&run(&app, &task).await, &task);
    let (models, chat, embed) = before;
    assert_eq!(b.sent(), (models + 1, chat, embed), "{}: wartet", task.id);
    let op = run(&app, &task).await;
    assert_eq!(b.count(MODELS), models + 1, "{}: ein Abruf", task.id);
    assert!(b.count(CHAT) > chat, "{}: bestätigt: {op:?}", task.id);
}

/// Unter der Schwelle genügt ein Lauf.
async fn runs_at_once(b: &Bench, task: Task) {
    let app = b.start(NO_CONFIRMATION);
    ok(&app, task.plan, task.settings.clone()).await;
    grant(&app, task.id).await;
    if task.id == "redirect-confirm" {
        grant(&app, "embedding").await;
    }
    let (models, chat, embed) = b.sent();
    let op = run(&app, &task).await;
    assert_eq!(b.count(MODELS), models + 1, "{}", task.id);
    assert!(b.count(CHAT) > chat, "{}: {op:?}", task.id);
    if task.id == "redirect-confirm" {
        assert!(b.count(EMBED) > embed, "Vektoren der alten Adressen");
    }
}

fn ask() -> Task {
    let question = json!({"question": "Wie viele Seiten gibt es?", "samples": false});
    let mut args = question.clone();
    args["confirmed"] = json!(true);
    Task {
        id: "ask-sql",
        plan: "ai.askPlan",
        settings: question,
        run: "ai.askRun",
        args,
        waits_with: Some("err-ask-confirm"),
    }
}

fn links() -> Task {
    Task {
        id: "link-anchor",
        plan: "ai.linksPlan",
        settings: json!({"minSimilarity": 0.0}),
        run: "ai.linksRun",
        args: json!({"tasks": ["link-anchor"], "confirmed": true}),
        waits_with: None,
    }
}

fn audit() -> Task {
    Task {
        id: "audit-summary",
        plan: "ai.auditPlan",
        settings: json!({"language": "de", "scope": "all", "examples": false}),
        run: "ai.auditRun",
        args: json!({"confirmed": true}),
        waits_with: None,
    }
}

/// Zwei alte Adressen, die nur über ihren Vektor Kandidaten bekommen.
fn redirects(b: &Bench) -> Task {
    let list = b.dir.path().join("alt.csv");
    std::fs::write(
        &list,
        "Address,Title\nhttp://www.alt.test/x1.html,Unterwegs bei Regen\n\
         http://www.alt.test/x2.html,Kochen am Feuer\n",
    )
    .unwrap();
    Task {
        id: "redirect-confirm",
        plan: "ai.redirectsPlan",
        settings: json!({"source": {"kind": "list", "path": list}, "minSimilarity": 0.0}),
        run: "ai.redirectsRun",
        args: json!({"tasks": ["redirect-confirm"], "confirmed": true}),
        waits_with: None,
    }
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: AI-100 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_question_to_the_crawl_loads_the_missing_list() {
    let b = Bench::new().await;
    runs_after_a_restart(&b, ask()).await;
}

// spec: AI-011 [M4]
// spec: AI-100 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_question_to_the_crawl_runs_without_connecting() {
    let b = Bench::new().await;
    runs_at_once(&b, ask()).await;
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: AI-082 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_redirect_mapping_loads_the_missing_list() {
    let b = Bench::new().await;
    runs_after_a_restart(&b, redirects(&b)).await;
}

// spec: AI-011 [M4]
// spec: AI-082 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_redirect_mapping_runs_without_connecting() {
    let b = Bench::new().await;
    runs_at_once(&b, redirects(&b)).await;
}

// spec: AI-011 [M4]
// spec: AI-081 [M4]
// Nur die Verfahren ohne KI brauchen kein Modell, ebenso eine Liste ohne offene Adresse.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mapping_without_open_addresses_loads_nothing() {
    let b = Bench::new().await;
    let app = b.start(NO_CONFIRMATION);
    let mut task = redirects(&b);
    ok(&app, task.plan, task.settings.clone()).await;
    grant(&app, task.id).await;
    let before = b.sent();
    task.args["withoutAi"] = json!(true);
    assert_eq!(run(&app, &task).await.state, OpState::Done);
    assert_eq!(b.sent(), before, "ohne KI");

    task.args["withoutAi"] = json!(false);
    std::fs::write(
        b.dir.path().join("alt.csv"),
        "Address\nhttp://www.links.test/\n",
    )
    .unwrap();
    assert_eq!(run(&app, &task).await.state, OpState::Done);
    assert_eq!(b.sent(), before, "Adresse gibt es noch");
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: AI-091 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn link_suggestions_load_the_missing_list() {
    let b = Bench::new().await;
    runs_after_a_restart(&b, links()).await;
}

// spec: AI-011 [M4]
// spec: AI-091 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn link_suggestions_runs_without_connecting() {
    let b = Bench::new().await;
    runs_at_once(&b, links()).await;
}

// spec: AI-011 [M4]
// spec: AI-012 [M4]
// spec: AI-106 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_action_plan_loads_the_missing_list() {
    let b = Bench::new().await;
    runs_after_a_restart(&b, audit()).await;
}

// spec: AI-011 [M4]
// spec: AI-106 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_action_plan_runs_without_connecting() {
    let b = Bench::new().await;
    runs_at_once(&b, audit()).await;
}
