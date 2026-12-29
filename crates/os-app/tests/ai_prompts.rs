//! Eigene Prompts in der App (04 INTEG-162, -163, -166, -173; 08 AI-012, AI-018): Liste, Prüfung, Voranschlag, Einwilligung und Lauf
//! über eine gecrawlte Fixture-Site gegen den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use os_app::dto::OpState;
use os_app::App;
use os_model::{CrawlConfig, ExtractorMode};
use serde_json::{json, Value};
use support::{app_with, call, open_in, wait_op, Mock, NO_CONFIRMATION};

const RESPONSES: &str = "/openai/v1/responses";
const MODERATIONS: &str = "/openai/v1/moderations";

fn cfg() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.extraction.store_html = true;
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Preis".into(),
        mode: ExtractorMode::Css,
        expression: ".preis".into(),
        output: os_model::ExtractorOutput::Text,
        ..Default::default()
    });
    cfg.ai.prompts = vec![
        json!({"id": "preis", "provider": "openai", "category": "chat", "model": "gpt-6-luna",
            "prompt": "Preis von {{title}}:", "input": {"type": "customExtraction", "extractor": "Preis"}}),
        json!({"id": "pruefung", "name": "Prüfung", "provider": "openai", "category": "moderation",
            "model": "omni-moderation-latest", "input": {"type": "pageText"}}),
        json!({"id": "ton", "name": "Ton", "provider": "openai", "category": "textToSpeech", "model": "m"}),
    ];
    cfg
}

struct Bench {
    _dir: tempfile::TempDir,
    mock: Mock,
    app: App,
    path: std::path::PathBuf,
}

impl Bench {
    async fn new(threshold: u64) -> Self {
        Self::with(cfg(), threshold).await
    }

    async fn with(cfg: CrawlConfig, threshold: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mock = Mock::start().await;
        let fx = os_engine::testing::crawl_fixture_with(
            "integ-ai/site",
            "/",
            cfg,
            os_engine::testing::test_deps(),
        )
        .await;
        fx.file.checkpoint_and_truncate().unwrap();
        drop(fx.file);
        let path = dir.path().join("crawl.ospider");
        std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
        let app = app_with(&dir.path().join("home"), &mock, true, threshold);
        open_in(&app, &path);
        Self {
            _dir: dir,
            mock,
            app,
            path,
        }
    }

    async fn call(&self, name: &str, args: Value) -> Value {
        call(&self.app, name, args).await.unwrap()
    }

    async fn consent(&self) {
        let view = self.call("ai.consentStatus", Value::Null).await;
        let requests = view["requests"].as_array().unwrap();
        let grant: Vec<&Value> = requests.iter().map(|r| &r["row"]["key"]).collect();
        self.call("ai.consentGrant", json!({ "grant": grant }))
            .await;
    }

    async fn run(&self, args: Value) -> Value {
        let op = self.call("ai.promptsRun", args).await;
        let status = wait_op(&self.app, &op).await;
        assert_eq!(status.state, OpState::Done, "{status:?}");
        status.result.unwrap()
    }

    fn requests(&self, path: &str) -> usize {
        self.mock.log().iter().filter(|r| r.path == path).count()
    }
}

// spec: INTEG-162
// spec: INTEG-163
// spec: INTEG-166
// spec: INTEG-173
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn prompts_run_over_the_crawled_pages_after_consent() {
    let b = Bench::new(NO_CONFIRMATION).await;
    let view = b.call("ai.consentStatus", Value::Null).await;
    let keys: Vec<(&str, &Value)> = view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["row"]["key"])
        .map(|k| (k["task"].as_str().unwrap(), &k["fields"]))
        .collect();
    assert_eq!(
        keys,
        [
            ("moderation", &json!(["page_text"])),
            ("prompt", &json!(["title", "custom_extraction"])),
        ]
    );
    let without = b.run(json!({"tasks": [], "confirmed": true})).await;
    assert_eq!(without["requests"], 0, "ohne Einwilligung");
    b.consent().await;

    let estimate = b
        .call("ai.costEstimate", json!({"tasks": ["prompt"]}))
        .await;
    let rows = estimate["sections"][0]["rows"].as_array().unwrap().clone();
    let rows: Vec<_> = rows
        .iter()
        .map(|r| (r["task"].as_str().unwrap(), r["requests"].as_u64().unwrap()))
        .collect();
    assert_eq!(rows, [("prompt:preis", 2), ("prompt:pruefung", 4)]);
    let plain = b.call("ai.costEstimate", json!({"tasks": []})).await;
    assert_eq!(plain["sections"][0]["rows"], json!([]));

    let result = b
        .run(json!({"tasks": ["prompt:preis"], "confirmed": true}))
        .await;
    assert_eq!(result["requests"], 2);
    assert_eq!((b.requests(RESPONSES), b.requests(MODERATIONS)), (2, 0));
    let sent: Vec<String> = b.mock.log().into_iter().map(|r| r.body).collect();
    assert!(sent
        .iter()
        .any(|t| t.contains("Preis von Zelt:") && t.contains("199 EUR\\n219 EUR")));

    let result = b.run(json!({"tasks": [], "confirmed": true})).await;
    assert_eq!((b.requests(RESPONSES), b.requests(MODERATIONS)), (2, 4));
    assert_eq!(
        result["statuses"]["preis"],
        json!({"Success": 2, "Skipped (empty input)": 3})
    );
    assert_eq!(
        result["statuses"]["pruefung"],
        json!({"Success": 4, "Skipped (empty input)": 1})
    );
    assert_eq!(result["notices"][0]["prompt"], "ton");

    let list = b.call("ai.promptsList", Value::Null).await;
    assert_eq!(list["prompts"][0]["displayName"], "OpenAI: 1");
    assert_eq!(list["prompts"][0]["statuses"]["Success"], 2);
    assert_eq!(list["prompts"][2]["runnable"], false);
    assert_eq!(
        list["prompts"][2]["issues"][0]["code"],
        "categoryUnavailable"
    );
    assert_eq!(list["extractors"], json!(["Preis"]));
    let file = os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadOnly).unwrap();
    assert_eq!(file.get_meta("owner_pid").unwrap().unwrap_or_default(), "");
}

// spec: AI-012
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unconfirmed_run_above_the_threshold_sends_nothing() {
    let b = Bench::new(1).await;
    b.consent().await;
    let result = b.run(json!({"tasks": ["prompt:preis"]})).await;
    assert_eq!(result["end"], "NeedsConfirmation");
    assert_eq!(b.mock.log().len(), 0);
}

// spec: INTEG-162
// spec: INTEG-164
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draft_is_checked_without_saving() {
    let b = Bench::new(NO_CONFIRMATION).await;
    let draft = json!({"id": "neu", "provider": "openai", "category": "chat", "model": "m", "prompt": "{{foo}}"});
    let view = b
        .call("ai.promptsCheck", json!({ "prompts": [draft.clone()] }))
        .await;
    let issue = &view["prompts"][0]["issues"][0];
    assert_eq!(
        (&issue["code"], &issue["value"]),
        (&json!("unknownPlaceholder"), &json!("foo"))
    );
    assert_eq!(issue["field"], "prompt");
    let list = b.call("ai.promptsList", Value::Null).await;
    assert_eq!(list["prompts"].as_array().unwrap().len(), 3);
    let many = vec![draft; 101];
    let error = call(&b.app, "ai.promptsCheck", json!({ "prompts": many }))
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-ai-prompts-limit");
    let error = call(&b.app, "ai.promptsRun", json!({"tasks": ["prompt:ton"]}))
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-ai-prompts-none");
}

// spec: INTEG-162
// spec: AI-039
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn prompts_run_during_the_crawl() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    let gate = os_app::commands::ai_consent::consent_gate(&app).unwrap();
    for (task, fields) in [
        ("prompt", ["title", "custom_extraction"].as_slice()),
        ("moderation", &["page_text"]),
    ] {
        let fields = os_ai::policy::FieldSet::from_ids(fields.iter().copied()).unwrap();
        gate.grant(
            os_ai::policy::ConsentKey::new("openai", task, fields),
            1,
            None,
        )
        .unwrap();
    }
    let mut deps = os_engine::testing::test_deps();
    deps.clock = std::sync::Arc::new(os_model::SystemClock);
    deps.owner_kind = "app";
    deps.ai_queue = os_app::commands::ai_run::app_queue(&app);
    let fx = os_engine::testing::crawl_fixture_with("integ-ai/site", "/", cfg(), deps).await;
    let sent = |path: &str| mock.log().iter().filter(|r| r.path == path).count();
    assert_eq!((sent(RESPONSES), sent(MODERATIONS)), (2, 4));
    let def = serde_json::from_value(cfg().ai.prompts[0].clone()).unwrap();
    let version = os_store::ai::prompt_results::version_of(&def);
    let counts =
        os_store::ai::prompt_results::status_counts(fx.file.conn(), "preis", &version).unwrap();
    let want = [("Skipped (empty input)", 3), ("Success", 2)];
    assert_eq!(counts, want.map(|(s, n)| (s.to_string(), n)).into());
}

// spec: INTEG-161
// spec: AI-012
// (15) Ein eigener Endpunkt, der auf diesem Rechner nicht eingerichtet ist: Der Voranschlag nennt für Fragen, Vorschläge und
// eigene Prompts `Missing API key` und die Kennung, nicht `Price unknown`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_estimate_names_an_endpoint_missing_on_this_computer() {
    let mut cfg = cfg();
    cfg.ai.active_questions = vec!["page-type".into()];
    for task in ["decision", "suggest-title"] {
        cfg.ai.tasks.insert(
            task.into(),
            os_model::config::TaskModelConfig {
                model: Some(os_model::config::ModelChoice {
                    provider: "custom:fremd".into(),
                    model: "llm".into(),
                    endpoint: "chat-completions".into(),
                }),
                ..Default::default()
            },
        );
    }
    cfg.ai.prompts[0]["provider"] = json!("custom:fremd");
    let b = Bench::with(cfg, NO_CONFIRMATION).await;
    for (tasks, task) in [
        (json!([]), "decision"),
        (json!(["suggest-title"]), "suggest-title"),
        (json!(["prompt:preis"]), "prompt:preis"),
    ] {
        let estimate = b.call("ai.costEstimate", json!({ "tasks": tasks })).await;
        let rows = estimate["sections"][0]["rows"].as_array().unwrap();
        let row = rows.iter().find(|r| r["task"] == task);
        let row = row.unwrap_or_else(|| panic!("{task}: {rows:?}"));
        assert_eq!(row["reason"], "Missing API key", "{row}");
        assert_eq!(row["missingEndpoint"], "fremd", "{row}");
        assert_eq!(row["executable"], false, "{row}");
        assert_ne!(row["items"], 0, "{row}");
    }
    // Ein eingerichteter Anbieter trägt keinen Hinweis.
    let estimate = b
        .call("ai.costEstimate", json!({"tasks": ["prompt:pruefung"]}))
        .await;
    let rows = estimate["sections"][0]["rows"].as_array().unwrap();
    assert!(rows[0].get("missingEndpoint").is_none(), "{rows:?}");
    assert_eq!(b.mock.log().len(), 0);
}

// spec: INTEG-163
// spec: AI-012
// spec: AI-018
// spec: AI-026
// Fixture-Site `ai/site` (6 Bilder, davon ein SVG): Der Prompt läuft über die Bild-URLs, nicht über die Seiten. Voranschlag und
// Einwilligung nennen die Bilder ohne Abruf; der Lauf ruft je Bild einmal ab und keine Seite.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_image_prompt_runs_over_the_images_of_the_crawl() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.prompts = vec![
        json!({"id": "bild", "name": "Bild", "provider": "openai", "category": "chat",
        "model": "gpt-6-luna", "prompt": "Was zeigt das Bild?", "input": {"type": "image"}}),
    ];
    let deps = os_engine::testing::test_deps();
    let fx = os_engine::testing::crawl_fixture_with("ai/site", "http://ai.test/", cfg, deps).await;
    fx.file.checkpoint_and_truncate().unwrap();
    let path = dir.path().join("crawl.ospider");
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    fx.site.reset_request_log();
    let b = Bench {
        app: app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION),
        _dir: dir,
        mock,
        path,
    };
    open_in(&b.app, &b.path);

    let view = b.call("ai.consentStatus", Value::Null).await;
    assert_eq!(
        view["requests"][0]["row"]["key"]["fields"],
        json!(["image"])
    );
    assert_eq!(view["images"]["count"], 5, "{view}");
    b.consent().await;
    let args = json!({"tasks": ["prompt"]});
    let estimate = b.call("ai.costEstimate", args).await;
    assert_eq!(estimate["images"]["count"], 5, "{estimate}");
    assert_eq!(fx.site.total_requests(), 0, "Voranschlag ohne Abruf");

    let result = b.run(json!({"tasks": [], "confirmed": true})).await;
    let mut paths: Vec<String> = fx
        .site
        .requests()
        .into_iter()
        .map(|r| r.path_and_query)
        .collect();
    paths.sort();
    let mut unique = paths.clone();
    unique.dedup();
    assert_eq!(paths, unique, "je Adresse ein Abruf");
    assert!(paths
        .iter()
        .all(|p| p.starts_with("/images/") || p == "/robots.txt"));
    let sent = result["statuses"]["bild"]["Success"].as_u64().unwrap();
    assert!(sent >= 3, "{result}");
    assert_eq!(b.requests(RESPONSES) as u64, sent);
    let summary = &result["notices"][0];
    assert!(summary["de"].as_str().unwrap().starts_with("Bilder: "));
}

// spec: INTEG-174
// spec: INTEG-162
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn results_appear_in_the_ai_tab_with_a_filter_per_prompt() {
    let b = Bench::new(NO_CONFIRMATION).await;
    b.consent().await;
    b.run(json!({"tasks": [], "confirmed": true})).await;

    let list = b.call("ai.promptsList", Value::Null).await;
    let columns: Vec<&Value> = (0..3).map(|i| &list["prompts"][i]["column"]).collect();
    assert_eq!(
        columns,
        [&json!("OpenAI: 1"), &json!("Prüfung"), &Value::Null]
    );
    assert_eq!(list["providerNames"]["openai"], "OpenAI");

    let tabs = b.call("catalog.tabs", Value::Null).await;
    let tab = tabs.as_array().unwrap().iter().find(|t| t["id"] == "AI");
    let filters: Vec<&str> = tab.unwrap()["filters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(filters, ["All", "Errors", "OpenAI: 1", "Prüfung"]);

    let spec = json!({"kind": "tab", "tab": "AI", "filter": "OpenAI: 1", "sort": []});
    let names = json!(["Address", "OpenAI: 1", "OpenAI: 1 Status", "Prüfung"]);
    let view = b
        .call("view.open", json!({"spec": spec, "columns": names}))
        .await;
    let rows = b
        .call(
            "view.rows",
            json!({"viewId": view["viewId"], "version": view["version"], "offset": 0, "limit": 10, "columns": names}),
        )
        .await;
    let cells = rows["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 2, "{rows}");
    for row in cells {
        assert!(!row[1].as_str().unwrap().is_empty());
        assert_eq!(row[2], "Success");
        assert!(row[3].is_boolean(), "{row}");
    }
}

// spec: INTEG-162
// spec: INTEG-163
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draft_is_checked_against_the_configuration_in_the_draft() {
    let b = Bench::new(NO_CONFIRMATION).await;
    let prompt = json!({"id": "neu", "name": "Neu", "provider": "openai", "category": "chat", "model": "m",
        "prompt": "x", "input": {"type": "pageText"}});
    let check = |config: Value| {
        b.call(
            "ai.promptsCheck",
            json!({"prompts": [prompt.clone()], "config": config}),
        )
    };
    let mut draft = b.call("config.get", Value::Null).await["config"].clone();
    let view = check(draft.clone()).await;
    assert_eq!(view["prompts"][0]["issues"], json!([]));
    assert_eq!(view["prompts"][0]["column"], "Neu");
    draft["extraction"]["store_html"] = json!(false);
    draft["custom_extraction"]["extractors"] = json!([]);
    let view = check(draft).await;
    let issue = &view["prompts"][0]["issues"][0];
    assert_eq!(
        (&issue["code"], &issue["value"]),
        (&json!("htmlNotStored"), &json!("extraction.store_html"))
    );
    assert_eq!(view["extractors"], json!([]));
}

/// Sprachmodell mit Bild-Eingabe in einer Live-Liste.
fn chat_model(id: &str) -> os_ai::catalog::AvailableModel {
    let capabilities = os_ai::provider::Capabilities {
        vision: true,
        structured_output: true,
        ..Default::default()
    };
    os_ai::catalog::AvailableModel {
        model: os_ai::provider::Model {
            provider: "openai".into(),
            id: id.into(),
            endpoint: "responses".into(),
            capabilities,
            capability_source: os_ai::provider::CapabilitySource::ModelCatalog,
            reasoning_levels: Vec::new(),
        },
        max_output_tokens: None,
    }
}

// spec: INTEG-168
// Ohne Verbindung wird nicht geprüft; nach dem Verbinden nennt die Bibliothek ein fehlendes Vorlagenmodell mit Ersatz, und die Prüfung
// des Entwurfs holt den Hinweis nach.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_template_is_checked_against_the_live_list() {
    let b = Bench::new(NO_CONFIRMATION).await;
    let list = b.call("ai.promptsLibrary", json!({"op": "list"})).await;
    assert_eq!(list["system"].as_array().unwrap().len(), 20);
    assert_eq!(list["user"], json!([]));
    let take = json!({"op": "take", "source": "system", "provider": "openai", "id": "alt-text", "taken": ["alt-text"]});
    let taken = b.call("ai.promptsLibrary", take.clone()).await;
    assert_eq!(taken["prompt"]["id"], "alt-text-2");
    assert_eq!(
        (&taken["available"], &taken["models"]),
        (&Value::Null, &json!([]))
    );
    let check = json!({"prompts": [taken["prompt"]]});
    let view = b.call("ai.promptsCheck", check.clone()).await;
    assert_eq!(view["prompts"][0]["issues"], json!([]));

    let live = os_app::commands::ai_settings::live_models(&b.app);
    live.set("openai", vec![chat_model("anderes-modell")]);
    let taken = b.call("ai.promptsLibrary", take).await;
    assert_eq!(
        (&taken["available"], &taken["models"]),
        (&json!(false), &json!(["anderes-modell"]))
    );
    let view = b.call("ai.promptsCheck", check).await;
    let prompt = &view["prompts"][0];
    assert_eq!(prompt["issues"][0]["code"], "modelUnavailable");
    assert_eq!(prompt["issues"][0]["field"], "model");
    assert_eq!(prompt["runnable"], true, "nur ein Hinweis");
    // Die Moderation steht in keiner Liste.
    let take = json!({"op": "take", "source": "system", "provider": "openai", "id": "moderation"});
    let taken = b.call("ai.promptsLibrary", take).await;
    assert_eq!(taken["available"], Value::Null);
    assert_eq!(b.mock.log().len(), 0);
}

// spec: INTEG-169
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn own_prompts_are_saved_exported_and_imported() {
    let b = Bench::new(NO_CONFIRMATION).await;
    let prompt = cfg().ai.prompts[0].clone();
    let save = json!({"op": "save", "prompt": prompt});
    let saved = b.call("ai.promptsLibrary", save.clone()).await;
    assert_eq!(saved, json!({"id": "preis", "added": true}));
    let again = b.call("ai.promptsLibrary", save).await;
    assert_eq!(again["added"], false);
    let target = b._dir.path().join("prompts.json");
    let export = json!({"op": "export", "path": target, "providers": {"gemini": {"providerSendEmptyInput": true}}});
    let exported = b.call("ai.promptsLibrary", export).await;
    assert_eq!(exported["prompts"], 1);
    let text = std::fs::read_to_string(&target).unwrap();
    assert_eq!(exported["text"], text.as_str());
    assert!(!text.contains("sk-TEST") && !text.contains("gemini"));

    let list = b.call("ai.promptsLibrary", json!({"op": "list"})).await;
    let remove = json!({"op": "remove", "provider": "openai", "id": "preis"});
    b.call("ai.promptsLibrary", remove).await;
    let imported = b
        .call("ai.promptsLibrary", json!({"op": "import", "path": target}))
        .await;
    assert_eq!(
        (&imported["added"], &imported["known"]),
        (&json!(1), &json!(0))
    );
    let read = b.call("ai.promptsLibrary", json!({"op": "list"})).await;
    assert_eq!(read, list);
    let error = call(
        &b.app,
        "ai.promptsLibrary",
        json!({"op": "import", "text": "{}"}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.message_key, "err-ai-prompts-library");
}

// spec: INTEG-170
// spec: AI-018
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draft_is_tested_on_one_url_after_consent() {
    let b = Bench::new(NO_CONFIRMATION).await;
    let draft = json!({"id": "neu", "provider": "openai", "category": "chat", "model": "gpt-6-luna",
        "prompt": "Titel: {{title}} {{h1}}", "systemPrompt": "Kurz.", "input": {"type": "none"}, "enabled": false});
    let url: String = {
        let file = os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadOnly).unwrap();
        file.conn()
            .query_row("SELECT url FROM urls ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap()
    };
    let test = |args: Value| async {
        let op = b.call("ai.promptsTest", args).await;
        wait_op(&b.app, &op).await
    };
    // Die Felder des vorgemerkten Entwurfs stehen im Einwilligungsdialog; {{h1}} nutzt kein Prompt des Profils.
    let args = json!({"prompt": draft, "url": url, "prepare": true});
    test(args).await;
    let view = b.call("ai.consentStatus", Value::Null).await;
    let keys = view["requests"].as_array().unwrap();
    let asks = |field: &str| {
        let mut keys = keys.iter();
        keys.any(|r| {
            let fields = r["row"]["key"]["fields"].as_array().unwrap();
            r["row"]["key"]["task"] == "prompt" && fields.contains(&json!(field))
        })
    };
    assert!(asks("h1") && asks("title"), "{view}");
    b.consent().await;
    assert_eq!(b.mock.log().len(), 0);

    let args = json!({"prompt": draft, "url": url});
    let status = test(args.clone()).await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    let outcome = status.result.unwrap();
    let result = &outcome["result"];
    assert_eq!(result["status"], "Success");
    let sent: Value = serde_json::from_str(&b.mock.log()[0].body).unwrap();
    assert_eq!(sent["input"][0]["content"][0]["text"], result["input"][0]);
    assert_eq!(result["system"], "Kurz.");
    assert!(result["inputTokens"].is_u64() && result["durationMs"].is_u64());
    assert!(outcome["budget"]["spentMicroUsd"].is_u64());
    let list = b.call("ai.promptsList", Value::Null).await;
    assert_eq!(list["prompts"].as_array().unwrap().len(), 3);

    let args = json!({"prompt": draft, "url": "https://fremd.example/"});
    let status = test(args).await;
    assert_eq!(status.error.unwrap().message_key, "err-ai-tester-url");
    let error = call(
        &b.app,
        "ai.promptsTest",
        json!({"prompt": {"id": "x", "provider": "openai", "category": "chat", "model": ""}, "url": url}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.message_key, "err-ai-prompts-library");
    assert_eq!(b.mock.log().len(), 1);
}
