//! KI-Werkzeuge über MCP (10 AGENT-030) auf gespeicherten Fixture-Crawls gegen den ai-mock: Voranschlag, Bestätigung,
//! Einwilligung, Budget, Besitz. Schlüssel nur erfunden, Schlüsselspeicher im Arbeitsspeicher.
#[path = "tools_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_ai::catalog::TaskType;
use os_ai::keys::AiKeyStore;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_ai::PreviewSwitch;
use os_fetch::secrets::MemorySecretStore;
use os_mcp::ai_host::Standalone;
use os_mcp::permissions::{DomainPolicy, Permissions};
use os_mcp::server::McpServer;
use os_mcp::settings::McpSettings;
use os_mcp::{tools, ToolContext, ToolError, ToolOutput};
use os_model::budget::MicroUsd;
use os_model::config::{
    ProviderEndpoint, SegmentCondition, SegmentConfig, SegmentGroup, TaskModelConfig,
};
use os_model::{CrawlConfig, SegmentOp, SystemClock};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};
use support::World;

const QUESTION: &str = "t-page-type";
const PAGES: u64 = 22;
const KEY: &str = "sk-TEST-C02";

fn question() -> Value {
    let path = support::fixtures_dir().join("ai/decisions/questions/valid/page-type.question.json");
    let mut q: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    q["id"] = QUESTION.into();
    q
}

fn question_fields() -> FieldSet {
    os_ai::decisions::format::parse(&question().to_string())
        .unwrap()
        .field_set()
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![question()];
    cfg.ai.active_questions = vec![QUESTION.into()];
    cfg.segments.list = vec![SegmentConfig {
        name: "Products".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "/products/".into(),
            }],
        }],
    }];
    cfg
}

struct Bench {
    world: World,
    home: tempfile::TempDir,
    mock: AiMock,
    server: MockServer,
    ctx: Arc<ToolContext>,
}

impl Bench {
    async fn new() -> Self {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let (world, home) = (World::new(), tempfile::tempdir().unwrap());
        let mut settings = os_model::settings::AppSettings::default();
        settings.ai_app.preview_enabled = true;
        settings.ai_app.redact_personal_data = false;
        settings.ai_app.provider_endpoints.insert(
            "openai".into(),
            ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: 1,
                base_url: Some(format!("http://{}/openai/v1", server.addr())),
                ..Default::default()
            },
        );
        settings.ai_app.provider_endpoints.insert(
            "openrouter".into(),
            ProviderEndpoint {
                concurrent_requests: 1,
                base_url: Some(format!("http://{}/openrouter/api/v1", server.addr())),
                ..Default::default()
            },
        );
        settings.save(home.path()).unwrap();
        let ctx = Arc::new(Self::context(&world, home.path().into()));
        Self {
            world,
            home,
            mock,
            server,
            ctx,
        }
    }

    /// Eigener Server auf demselben Crawl-Ordner.
    fn context(world: &World, home: PathBuf) -> ToolContext {
        let mut ctx = ToolContext::new(world.dir.path().into());
        ctx.settings_dir = home.clone();
        let keys = AiKeyStore::with_env(
            Arc::new(MemorySecretStore::new()),
            Arc::new(|name| {
                let known = ["OPENSPIDER_AI_KEY_OPENAI", "OPENSPIDER_AI_KEY_OPENROUTER"];
                known.contains(&name).then(|| KEY.into())
            }),
        );
        ctx.ai_host = Some(Arc::new(
            Standalone::new(home, Arc::new(SystemClock), DomainPolicy::default())
                .with_keys(Arc::new(keys)),
        ));
        ctx
    }

    async fn site(&self, cfg: CrawlConfig, state: Option<&str>) -> String {
        self.world
            .add_with_state("ai/site", "http://ai.test/", cfg, 1, state)
            .await
            .id
    }

    fn grant(&self, task: TaskType, fields: FieldSet) {
        self.grant_to("openai", task, fields);
    }

    fn grant_to(&self, provider: &str, task: TaskType, fields: FieldSet) {
        let store = FileConsentStore::new(self.home.path().join(CONSENT_FILE));
        ConsentGate::with_store(Arc::new(store))
            .unwrap()
            .grant(
                ConsentKey::new(provider, task.as_str(), fields),
                1_764_000_000_000,
                None,
            )
            .unwrap();
    }

    async fn call(&self, tool: &'static str, args: Value) -> Result<ToolOutput, ToolError> {
        call(self.ctx.clone(), tool, args).await
    }

    /// Anfragen, die Seiteninhalte tragen (ohne das Laden der Modellliste und die Steuerung des Mocks).
    fn posts(&self) -> usize {
        let log = self.mock.requests();
        log.iter()
            .filter(|r| r.method == "POST" && !r.path.starts_with("/__mock/"))
            .count()
    }

    fn file(&self, id: &str, mode: OpenMode) -> CrawlFile {
        CrawlFile::open(&self.world.dir.path().join(format!("{id}.ospider")), mode).unwrap()
    }

    fn meta(&self, id: &str, key: &str) -> String {
        let file = self.file(id, OpenMode::ReadOnly);
        file.get_meta(key).unwrap().unwrap_or_default()
    }

    fn set_meta(&self, id: &str, pairs: &[(&str, &str)]) {
        let file = self.file(id, OpenMode::ReadWrite);
        for (key, value) in pairs {
            file.set_meta(key, value).unwrap();
        }
    }

    fn statuses(&self, id: &str) -> BTreeMap<String, u64> {
        let file = self.file(id, OpenMode::ReadOnly);
        os_store::ai::answers::status_counts(file.conn(), QUESTION, "1.0.0").unwrap()
    }

    /// Steuerung des Mocks (`/__mock/…`).
    fn control(&self, path: &str, body: Value) {
        let body = body.to_string();
        let mut stream = std::net::TcpStream::connect(self.server.addr()).unwrap();
        write!(
            stream,
            "POST {path} HTTP/1.1\r\nhost: mock\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 2"), "{path}: {answer}");
    }
}

/// Aufruf wie im Server: Werkzeuge laufen in `spawn_blocking`.
async fn call(
    ctx: Arc<ToolContext>,
    tool: &'static str,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    tokio::task::spawn_blocking(move || {
        let all = tools::all();
        let tool = all.iter().find(|t| t.name() == tool).unwrap();
        tool.call(&ctx, args)
    })
    .await
    .unwrap()
}

fn results(output: &ToolOutput) -> &Vec<Value> {
    output.untrusted.as_ref().unwrap()["results"]
        .as_array()
        .unwrap()
}

// spec: AGENT-030
// spec: AGENT-003
// spec: AI-012
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_call_estimates_and_confirm_runs_the_same_entries() {
    let b = Bench::new().await;
    let id = b.site(config(), None).await;
    b.grant(TaskType::Decision, question_fields());

    let first = b
        .call("run_decisions", json!({ "crawl_id": id }))
        .await
        .unwrap();
    let estimate = &first.summary["estimate"];
    assert_eq!(first.summary["confirmation_required"], true);
    assert_eq!(estimate["currency"], "USD");
    assert_eq!(estimate["requests"], PAGES, "{estimate}");
    let amount = |key: &str| estimate[key].as_f64().unwrap();
    assert!(amount("low") > 0.0, "{estimate}");
    assert!(amount("low") <= amount("expected") && amount("expected") <= amount("high"));
    assert!(first.untrusted.is_none());
    assert_eq!(b.mock.requests().len(), 0, "der Voranschlag sendet nichts");
    assert!(b.statuses(&id).is_empty(), "und schreibt nichts");

    let run = b
        .call(
            "run_decisions",
            json!({"crawl_id": id, "confirm": true, "limit": 10}),
        )
        .await
        .unwrap();
    assert_eq!(run.summary["end"], "Completed", "{}", run.summary);
    assert_eq!(run.summary["requests"], b.posts());
    assert_eq!(b.posts() as u64, PAGES);
    let counted: u64 = b.statuses(&id).values().sum();
    assert_eq!(run.summary["statuses"][QUESTION], json!(b.statuses(&id)));
    // Antworten und Adressen stehen nur im nicht vertrauenswürdigen Teil.
    assert!(!run.summary.to_string().contains("ai.test"));
    assert_eq!(results(&run).len(), 10);
    assert_eq!(run.total, Some(counted));
    assert_eq!(b.meta(&id, "state"), "Completed");
    assert_eq!(b.meta(&id, "owner_pid"), "");

    // Weiterblättern liest nur, auch mit `confirm`.
    let sent = b.mock.requests().len();
    let mut seen = results(&run).clone();
    let mut cursor = run.next_cursor;
    while let Some(c) = cursor {
        let args = json!({"crawl_id": id, "confirm": true, "limit": 10, "cursor": c});
        let page = b.call("run_decisions", args).await.unwrap();
        seen.extend(results(&page).clone());
        cursor = page.next_cursor;
    }
    assert_eq!(seen.len() as u64, counted);
    seen.sort_by_key(Value::to_string);
    seen.dedup();
    assert_eq!(seen.len() as u64, counted, "keine Zeile doppelt");
    assert_eq!(b.mock.requests().len(), sent);

    // Beantwortete Einträge gehen nicht noch einmal hinaus.
    let again = b
        .call("run_decisions", json!({"crawl_id": id, "confirm": true}))
        .await
        .unwrap();
    assert_eq!(again.summary["requests"], 0, "{}", again.summary);
    assert_eq!(b.posts() as u64, PAGES);
}

// spec: AGENT-030
// spec: AI-018
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_consent_nothing_is_sent_and_entries_stay_pending() {
    let b = Bench::new().await;
    let id = b.site(config(), None).await;
    let host = b.server.addr().ip().to_string();
    for confirm in [false, true] {
        let args = json!({"crawl_id": id, "confirm": confirm});
        let error = b.call("run_decisions", args).await.unwrap_err();
        assert_eq!(error.code(), "consent_required");
        assert!(!error.retryable());
        let text = error.to_string();
        let mut parts = vec![
            "provider: openai",
            "model: ",
            &host,
            "decision",
            "Confirm data flow",
        ];
        let fields = question_fields().ids();
        parts.extend(fields.iter().map(|f| &f[..]));
        for part in parts {
            assert!(text.contains(part), "{part} fehlt: {text}");
        }
        assert!(!text.contains(KEY));
        let pending = b.statuses(&id);
        if confirm {
            // Die übrigen Seiten liegen wie in jedem Lauf außerhalb des Bereichs der Frage.
            assert_eq!(pending["Pending (consent)"], PAGES, "{pending:?}");
            let others = pending.keys().filter(|s| *s != "Pending (consent)");
            assert_eq!(others.collect::<Vec<_>>(), ["Skipped (scope)"]);
        } else {
            assert!(pending.is_empty(), "{pending:?}");
        }
    }
    assert_eq!(b.mock.requests().len(), 0);

    // Einwilligung für weniger Felder genügt nicht; der Fehler nennt die neuen.
    let all = question_fields();
    let first = all.iter().next().unwrap();
    b.grant(TaskType::Decision, FieldSet::from_iter([first]));
    let args = json!({"crawl_id": id, "confirm": true});
    let error = b.call("run_decisions", args.clone()).await.unwrap_err();
    assert_eq!(error.code(), "consent_required");
    assert!(error.to_string().contains("(new: "), "{error}");
    assert_eq!(b.mock.requests().len(), 0);

    // Nach der Einwilligung laufen genau die wartenden Einträge.
    b.grant(TaskType::Decision, all);
    let run = b.call("run_decisions", args).await.unwrap();
    assert_eq!(run.summary["requests"], PAGES, "{}", run.summary);
}

// spec: AGENT-030
// spec: AI-012
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_budget_of_the_crawl_stops_the_run() {
    let b = Bench::new().await;
    let mut cfg = config();
    cfg.ai.budget.crawl = MicroUsd(1);
    let id = b.site(cfg, None).await;
    b.grant(TaskType::Decision, question_fields());
    let run = b
        .call("run_decisions", json!({"crawl_id": id, "confirm": true}))
        .await
        .unwrap();
    let statuses = &run.summary["statuses"][QUESTION];
    assert_eq!(statuses["Budget exceeded"], PAGES, "{}", run.summary);
    assert_eq!(b.posts(), 0);
}

// spec: AGENT-030
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn question_set_and_segment_limit_the_run_and_name_valid_values() {
    let b = Bench::new().await;
    let id = b.site(config(), None).await;
    b.grant(TaskType::Decision, question_fields());
    for (args, valid) in [
        (json!({"crawl_id": id, "question_set": ["nope"]}), QUESTION),
        (json!({"crawl_id": id, "segment": "nope"}), "Products"),
    ] {
        let error = b.call("run_decisions", args).await.unwrap_err();
        assert_eq!(error.code(), "invalid_arguments");
        assert!(error.to_string().contains(valid), "{error}");
    }
    for bad in [json!([]), json!("t-page-type"), json!([1])] {
        let args = json!({"crawl_id": id, "question_set": bad});
        let error = b.call("run_decisions", args).await.unwrap_err();
        assert_eq!(error.code(), "invalid_arguments");
    }
    let args =
        json!({"crawl_id": id, "question_set": [QUESTION], "segment": "Products", "confirm": true});
    let run = b.call("run_decisions", args).await.unwrap();
    assert_eq!(b.posts(), 5, "{}", run.summary);
    assert_eq!(results(&run).len(), 5);
    for row in results(&run) {
        assert!(row["url"].as_str().unwrap().contains("/products/"), "{row}");
    }
}

// spec: AGENT-030
// spec: AI-020
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_and_state_are_checked_before_estimate_and_consent() {
    let b = Bench::new().await;
    let id = b.site(config(), Some("Paused")).await;
    let foreign = (std::process::id() + 1).to_string();
    b.set_meta(
        &id,
        &[
            ("owner_kind", "cli"),
            ("owner_pid", &foreign),
            ("heartbeat_at", "2099-01-01T00:00:00.000Z"),
        ],
    );
    // Ohne Einwilligung: `busy` geht vor.
    for confirm in [false, true] {
        let args = json!({"crawl_id": id, "confirm": confirm});
        let error = b.call("run_decisions", args).await.unwrap_err();
        assert_eq!(error.code(), "busy", "{error}");
        let text = error.to_string();
        assert!(text.contains("cli") && text.contains(&foreign), "{text}");
    }
    b.set_meta(
        &id,
        &[
            ("state", "Running"),
            ("heartbeat_at", "2026-01-01T00:00:00.000Z"),
        ],
    );
    let args = json!({"crawl_id": id, "confirm": true});
    let error = b.call("run_decisions", args.clone()).await.unwrap_err();
    assert_eq!(error.code(), "invalid_arguments", "{error}");
    assert!(error.to_string().contains("interrupted"), "{error}");
    assert!(b.statuses(&id).is_empty());

    // Pausiert ohne Besitzer: erlaubt, der Crawl bleibt pausiert.
    b.set_meta(
        &id,
        &[
            ("state", "Paused"),
            ("owner_kind", ""),
            ("owner_pid", ""),
            ("heartbeat_at", ""),
        ],
    );
    b.grant(TaskType::Decision, question_fields());
    let run = b.call("run_decisions", args).await.unwrap();
    assert_eq!(run.summary["end"], "Completed", "{}", run.summary);
    assert_eq!(b.meta(&id, "state"), "Paused");
}

// spec: AGENT-030
// spec: AGENT-020
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_running_task_answers_busy_to_everyone_else() {
    let b = Bench::new().await;
    let id = b.site(config(), Some("Paused")).await;
    b.grant(TaskType::Decision, question_fields());
    b.control(
        "/__mock/scenario",
        json!({"provider": "openai", "scenario": "hold", "count": 1}),
    );
    let args = json!({"crawl_id": id, "confirm": true});
    let running = tokio::spawn(call(b.ctx.clone(), "run_decisions", args.clone()));
    let start = Instant::now();
    while !b.mock.requests().iter().any(|r| r.held) {
        assert!(start.elapsed() < Duration::from_secs(60), "kein Request");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let other = Arc::new(Bench::context(&b.world, b.home.path().into()));
    for (ctx, tool) in [
        (&other, "run_decisions"),
        (&b.ctx, "run_decisions"),
        (&b.ctx, "internal_link_suggestions"),
        (&b.ctx, "resume_crawl"),
        (&b.ctx, "stop_crawl"),
    ] {
        let mut args = json!({ "crawl_id": id });
        if tool == "run_decisions" {
            args["confirm"] = true.into();
        }
        let error = call(ctx.clone(), tool, args).await.unwrap_err();
        assert_eq!(error.code(), "busy", "{tool}: {error}");
    }
    assert_eq!(b.meta(&id, "state"), "Paused");
    b.control("/__mock/release", json!({"provider": "openai"}));
    let run = running.await.unwrap().unwrap();
    assert_eq!(run.summary["end"], "Completed", "{}", run.summary);
    let after = call(other, "run_decisions", args).await.unwrap();
    assert_eq!(after.summary["requests"], 0);
    assert_eq!(b.posts() as u64, PAGES);
}

// spec: AGENT-030
// spec: AI-080
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redirect_mapping_estimates_asks_and_stores_the_mapping_in_the_new_crawl() {
    let b = Bench::new().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    cfg.ai.tasks.insert(
        "redirect-confirm".into(),
        TaskModelConfig {
            model: Some(os_model::config::ModelChoice {
                provider: "openai".into(),
                model: "gpt-6-luna".into(),
                endpoint: "decisions".into(),
            }),
            ..Default::default()
        },
    );
    let (old, new) = ("ai/relaunch/old", "ai/relaunch/new");
    let old = b
        .world
        .add(old, "http://www.alt.test/", cfg.clone(), 1)
        .await
        .id;
    let new = b.world.add(new, "http://www.neu.test/", cfg, 2).await.id;
    let args = json!({"old_crawl": old, "new_crawl": new});
    let same = json!({"old_crawl": new, "new_crawl": new});
    let error = b.call("redirect_mapping", same).await.unwrap_err();
    assert_eq!(error.code(), "invalid_arguments");

    let error = b.call("redirect_mapping", args.clone()).await.unwrap_err();
    assert_eq!(error.code(), "consent_required", "{error}");
    assert!(error.to_string().contains("redirect-confirm"), "{error}");
    b.grant(
        TaskType::RedirectConfirm,
        os_ai::tasks::redirects::question().field_set(),
    );
    let first = b.call("redirect_mapping", args.clone()).await.unwrap();
    let requests = first.summary["estimate"]["requests"].as_u64().unwrap();
    assert!(requests > 0, "{}", first.summary);
    assert_eq!(b.mock.requests().len(), 0);

    let mut confirmed = args;
    confirmed["confirm"] = true.into();
    let run = b.call("redirect_mapping", confirmed).await.unwrap();
    assert_eq!(run.summary["end"], "Completed", "{}", run.summary);
    assert_eq!(run.summary["requests"], b.posts());
    assert!(b.posts() > 0);
    assert!(run.total.unwrap() > 0);
    assert_eq!(results(&run).len() as u64, run.total.unwrap().min(50));
    let stored = b.file(&new, OpenMode::ReadOnly);
    let rows: u64 = stored
        .conn()
        .query_row("SELECT COUNT(*) FROM ai_redirect_map", [], |r| r.get(0))
        .unwrap();
    assert_eq!(Some(rows), run.total);
}

// spec: AGENT-030
// spec: AI-018 [M4]
// spec: AI-081 [M4]
// Vektoren über einen eigenen Prompt bei OpenRouter, die Aufgabe nennt OpenAI: Das Werkzeug fragt nach dem Anbieter des
// Prompts und sendet ohne dessen Zustimmung nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redirect_mapping_names_the_provider_of_an_own_embedding_prompt() {
    use os_store::ai::embeddings as vectors;
    let b = Bench::new().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    cfg.embeddings.enabled = true;
    cfg.embeddings.source_prompt = Some("thema".into());
    cfg.ai.prompts = vec![json!({
        "id": "thema", "name": "Thema", "provider": "openrouter", "category": "embeddings",
        "model": "mock/embedding", "input": {"type": "pageText"},
    })];
    for (task, model, endpoint) in [
        ("redirect-confirm", "gpt-6-luna", "decisions"),
        ("embedding", "text-embedding-3-small", "embeddings"),
    ] {
        let model = os_model::config::ModelChoice {
            provider: "openai".into(),
            model: model.into(),
            endpoint: endpoint.into(),
        };
        let task_config = TaskModelConfig {
            model: Some(model),
            ..Default::default()
        };
        cfg.ai.tasks.insert(task.into(), task_config);
    }
    let old = b
        .world
        .add("ai/relaunch/old", "http://www.alt.test/", cfg.clone(), 1);
    let old = old.await.id;
    let new = b
        .world
        .add("ai/relaunch/new", "http://www.neu.test/", cfg.clone(), 2);
    let new = new.await.id;
    {
        let file = b.file(&new, OpenMode::ReadWrite);
        let source = vectors::EmbeddingSource {
            prompt_id: "thema".into(),
            prompt_version: vectors::version_in(&cfg, "thema").unwrap(),
            provider: "openrouter".into(),
            model: "mock/embedding".into(),
            dimensions: 8,
        };
        let vector = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let pages = vectors::html_pages(file.conn()).unwrap();
        let rows: Vec<_> = pages
            .iter()
            .map(|p| vectors::NewEmbedding {
                url_id: p.url_id,
                input_hash: "fixture",
                vector: &vector,
            })
            .collect();
        assert!(!rows.is_empty());
        vectors::put(file.conn(), &source, &rows).unwrap();
    }
    let args = json!({"old_crawl": old, "new_crawl": new});
    let mut confirmed = args.clone();
    confirmed["confirm"] = true.into();
    b.grant(
        TaskType::RedirectConfirm,
        os_ai::tasks::redirects::question().field_set(),
    );
    // Zustimmungen für die Aufgabe bei OpenAI und für den Prompt selbst (nur Seitentext) genügen nicht.
    let fields = os_ai::tasks::redirects::run::embedding_fields();
    b.grant(TaskType::Embedding, fields.clone());
    let page_text = FieldSet::new([os_ai::policy::InputField::PageText]);
    b.grant_to("openrouter", TaskType::Embedding, page_text);
    for args in [&args, &confirmed] {
        let error = b
            .call("redirect_mapping", args.clone())
            .await
            .expect_err("ohne Zustimmung");
        assert_eq!(error.code(), "consent_required", "{error}");
        let text = error.to_string().to_lowercase();
        assert!(text.contains("openrouter"), "{text}");
        assert!(!text.contains("openai"), "{text}");
    }
    assert_eq!(b.posts(), 0);

    b.grant_to("openrouter", TaskType::Embedding, fields);
    b.call("redirect_mapping", args).await.unwrap();
    assert_eq!(b.posts(), 0, "Voranschlag");
    let mut run = b.call("redirect_mapping", confirmed.clone()).await.unwrap();
    if run.summary["price_changed"] == true {
        // Den Preis nennt erst die jetzt geladene Liste.
        assert_eq!(b.posts(), 0, "{}", run.summary);
        run = b.call("redirect_mapping", confirmed).await.unwrap();
    }
    assert_eq!(run.summary["end"], "Completed", "{}", run.summary);
    let log = b.mock.requests();
    let vectors: Vec<_> = log
        .iter()
        .filter(|r| r.path.ends_with("/embeddings"))
        .collect();
    assert!(!vectors.is_empty(), "{}", run.summary);
    assert!(vectors.iter().all(|r| r.path.starts_with("/openrouter/")));
}

// spec: AGENT-030
// spec: AI-090
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn link_suggestions_without_embeddings_say_what_is_missing() {
    let b = Bench::new().await;
    let id = b.site(config(), None).await;
    let error = b
        .call("internal_link_suggestions", json!({"crawl_id": id}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "invalid_arguments");
    assert!(error.to_string().contains("embeddings"), "{error}");
    assert_eq!(b.mock.requests().len(), 0);
}

// spec: AGENT-030
// spec: UI-004 [M4]
// Der Schalter wirkt ohne Neustart des Servers.
#[tokio::test]
async fn the_switch_hides_the_ai_tools_of_a_running_server() {
    let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut ctx = ToolContext::new(tempfile::tempdir().unwrap().path().into());
    let switch = on.clone();
    ctx.ai_preview = Arc::new(move || {
        if switch.load(std::sync::atomic::Ordering::SeqCst) {
            PreviewSwitch::ON
        } else {
            PreviewSwitch::OFF
        }
    });
    let settings = McpSettings {
        classes: os_mcp::permissions::ALL_CLASSES.into(),
        ..McpSettings::default()
    };
    let permissions = Permissions::resolve(&[], false, &settings).unwrap();
    let server = McpServer::new(tools::offered_live(), permissions, ctx);
    let listed = |names: Vec<&str>| {
        let ai = names.iter().filter(|n| tools::AI_TOOLS.contains(n));
        ai.count()
    };
    assert_eq!(listed(server.exposed_tool_names()), 4);
    on.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(listed(server.exposed_tool_names()), 0);
    let ask = |name: &'static str| {
        let server = server.clone();
        async move {
            let answer = serde_json::to_string(&server.call(name, None).await).unwrap();
            answer.replace(name, "<TOOL>")
        }
    };
    assert_eq!(ask("run_decisions").await, ask("no_such_tool").await);
}
