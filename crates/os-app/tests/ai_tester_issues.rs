//! M4-D04 über die App gegen ai-mock und die KI-Fixture-Site (Schlüssel nur erfunden): Issues und Segmente aus Antworten
//! (08 AI-040, AI-041) und der Fragentester `ai.testerRun` (AI-042).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::Path;

use os_app::dto::{CmdError, OpState};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const PAGE: &str = "http://ai.test/wrong-title";

async fn done(app: &os_app::App, name: &str, args: Value) -> Value {
    let op = call(app, name, args).await.unwrap();
    let status = wait_op(app, &op).await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    serde_json::to_value(status.result).unwrap()
}

async fn failed(app: &os_app::App, args: Value) -> CmdError {
    let op = call(app, "ai.testerRun", args).await.unwrap();
    let status = wait_op(app, &op).await;
    assert_eq!(status.state, OpState::Failed, "{status:?}");
    status.error.expect("Fehler")
}

fn test_args(paths: &[&str]) -> Value {
    json!({"question": "t-page-type", "paths": paths, "urls": [PAGE]})
}

/// Mock mit einer Antwort in Schemaform für [`PAGE`] im Ersatzweg (`default`); die Decisions API antwortet wie sonst.
async fn mock_with_schema_answer(dir: &Path) -> Mock {
    let mut probabilities = serde_json::Map::new();
    for choice in page_type()["choices"].as_array().unwrap() {
        let value = choice["value"].as_str().unwrap();
        let p = if value == "product" { 1.0 } else { 0.0 };
        probabilities.insert(value.to_string(), json!(p));
    }
    let fragments = dir.join("mock-answers.d");
    std::fs::create_dir(&fragments).unwrap();
    let answers = json!({"wrong-title": {
        "t_page_type": {"ok": true},
        "default": {"probabilities": probabilities, "abstain": false},
    }});
    std::fs::write(fragments.join("d04.json"), answers.to_string()).unwrap();
    let mock = os_testsite::mocks::ai::AiMock::from_fragments(&fragments).unwrap();
    let server = os_testsite::mocks::MockServer::start(mock.registrations())
        .await
        .unwrap();
    Mock { mock, server }
}

fn number(path: &Path, sql: &str) -> i64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

/// Alle Texte eines JSON-Werts.
fn texts(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|v| texts(v, out)),
        Value::Object(map) => map.values().for_each(|v| texts(v, out)),
        _ => {}
    }
}

// spec: AI-040 [M4]
// spec: AI-041 [M4]
// Fixture-Site mit Systemfragen und einer eigenen Frage mit Issue-Regel: Zähler wie im Golden, Kennzeichen „AI“, Segment aus
// `AI Page Type: product` mit fünf Seiten; ohne weiteren Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issues_and_segments_from_the_answers_of_the_fixture_site() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let library = |id: &str| {
        question(&format!(
            "resources/ai/questions/library/{id}.question.json"
        ))
    };
    let mut own = page_type();
    own["issues"] = json!([{"filter": "product", "type": "Warning", "priority": "Low"}]);
    let own_name = own["name"].as_str().unwrap().to_string();
    let questions = [
        library("page-type"),
        library("soft-404"),
        library("title-matches-content"),
        library("meta-description-matches-content"),
        own.clone(),
    ];
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.extraction.structured_data.json_ld = true;
    cfg.extraction.structured_data.microdata = true;
    cfg.extraction.structured_data.rdfa = true;
    with_questions(&mut cfg, &questions);
    cfg.ai.questions = vec![own];
    cfg.ai.auto_run.0 = false;
    let path = crawled(dir.path(), &cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    grant(&app, &questions);

    let find = |rows: &Value, filter: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["filter"] == filter)
            .cloned()
    };
    // Aktive Fragen ohne Antworten ergeben kein Issue.
    let before = call(&app, "sidebar.issues", json!({})).await.unwrap();
    assert!(find(&before, "Soft 404 / Placeholder (AI)").is_none());

    done(
        &app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await;
    let sent = mock.decisions();
    let rows = call(&app, "sidebar.issues", json!({})).await.unwrap();
    let golden = std::fs::read_to_string(repo("tests/golden/ai/issues.csv")).unwrap();
    for line in golden.lines().skip(1) {
        let (filter, n) = line.rsplit_once(',').unwrap();
        let row = find(&rows, filter).unwrap_or_else(|| panic!("{filter} fehlt: {rows}"));
        assert_eq!(row["count"], n.parse::<u64>().unwrap(), "{filter}");
        assert_eq!(row["detection"], "AI", "{filter}");
    }
    let row = find(&rows, &format!("{own_name}: product")).unwrap_or_else(|| panic!("{rows}"));
    assert_eq!(
        (&row["type"], &row["priority"], &row["detection"]),
        (&json!("warning"), &json!("low"), &json!("AI"))
    );

    let segment = json!({"id": "s1", "name": "AI Page Type: product", "color": "#336699", "order": 0,
        "rules": {"kind": "group", "op": "or", "children": [{"kind": "group", "op": "and", "children": [
            {"kind": "cond", "column": "AI Page Type", "op": "equals", "value": "product"}]}]}});
    let list = call(&app, "segment.list", Value::Null).await.unwrap();
    assert_eq!(list, json!([]));
    call(&app, "segment.save", json!({"segments": [segment]}))
        .await
        .unwrap();
    done(&app, "segment.reassign", Value::Null).await;
    assert_eq!(
        number(&path, "SELECT COUNT(*) FROM url_segments"),
        5,
        "Seiten im Segment"
    );
    assert_eq!(mock.decisions(), sent, "Issues und Segmente senden nichts");
}

// spec: AI-042 [M4]
// Vergleich beider Wege: gesendete Eingabe byte-genau wie beim Mock, Quelle je Weg, kein Schlüssel in der Anzeige; keine
// Antwort in den Ergebnisspalten, Lauf „Test“ außerhalb des Crawl-Budgets; Wiederholung kommt aus dem Cache.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_test_compares_both_paths_and_leaves_the_results_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mock = mock_with_schema_answer(dir.path()).await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    with_questions(&mut cfg, &[page_type()]);
    let path = crawled(dir.path(), &cfg).await;
    // Nur ein OpenAI-Schlüssel: der Ersatzweg geht über OpenAI Responses.
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    grant(&app, &[page_type()]);

    let out = done(&app, "ai.testerRun", test_args(&["decisions", "fallback"])).await;
    let results = out["results"].as_array().unwrap().clone();
    assert_eq!(results.len(), 2, "{out}");
    let sources: Vec<&Value> = results.iter().map(|r| &r["source"]).collect();
    assert_eq!(sources, ["decisions-api", "self-reported"], "{out}");

    let log = mock.log();
    let sent_to: Vec<&str> = log.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(sent_to, [DECISIONS, "/openai/v1/responses"], "{out}");
    for (result, request) in results.iter().zip(&log) {
        assert_eq!(result["url"], PAGE);
        assert_eq!(result["status"], "Success", "{result}");
        let body: Value = serde_json::from_str(&request.body).unwrap();
        let mut sent = Vec::new();
        texts(&body, &mut sent);
        let shown = result["input"].as_str().unwrap();
        assert!(sent.iter().any(|t| t == shown), "{shown}\n{sent:?}");
        assert_eq!(result["exchanges"][0]["body"], body);
        assert!(result["exchanges"][0]["reply"].is_string());
        assert!(!result["columns"].as_array().unwrap().is_empty());
        assert!(result["costMicroUsd"].as_u64().unwrap() > 0, "{result}");
    }
    assert!(
        !out.to_string().contains("sk-TEST"),
        "Schlüssel in der Anzeige"
    );

    assert_eq!(counts(&path), Default::default(), "keine Antwortzeilen");
    let budget = call(&app, "ai.costBudget", Value::Null).await.unwrap();
    assert_eq!(
        budget["spentMicroUsd"], 0,
        "nicht im Crawl-Budget: {budget}"
    );
    let logged = {
        let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
        os_store::ai::requests::list(file.conn(), &Default::default()).unwrap()
    };
    assert_eq!(logged.len(), 2);
    assert!(logged.iter().all(|r| r.test));
    assert!(number(&path, "SELECT COUNT(*) FROM ai_cache") > 0);

    let again = done(&app, "ai.testerRun", test_args(&["decisions"])).await;
    assert_eq!(again["results"][0]["cacheHit"], true, "{again}");
    assert_eq!(again["results"][0]["input"], Value::Null);
    assert_eq!(mock.log().len(), 2, "aus dem Cache");
}

// spec: AI-042 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exhausted_test_budget_stops_the_tester_until_it_is_raised() {
    let (_dir, mock, app, _path) = setup(NO_CONFIRMATION).await;
    let start = done(&app, "ai.testerRun", json!({})).await;
    assert_eq!(
        start["budget"],
        json!({"limitMicroUsd": 500_000, "spentMicroUsd": 0, "exhausted": false})
    );
    let mut args = test_args(&["decisions"]);
    args["budgetMicroUsd"] = json!(1);
    let out = done(&app, "ai.testerRun", args).await;
    assert_eq!(out["results"][0]["status"], "Budget exceeded", "{out}");
    assert_eq!(out["budget"]["exhausted"], true);
    assert_eq!(mock.log().len(), 0);
    let error = failed(&app, test_args(&["decisions"])).await;
    assert_eq!(error.message_key, "err-ai-tester-budget");
    let raised = done(&app, "ai.testerRun", json!({"budgetMicroUsd": 500_000})).await;
    assert_eq!(raised["budget"]["exhausted"], false);
    let out = done(&app, "ai.testerRun", test_args(&["decisions"])).await;
    assert_eq!(out["results"][0]["status"], "Success", "{out}");
}

// spec: AI-042 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pasted_sample_works_and_foreign_urls_are_refused() {
    let (_dir, mock, app, path) = setup(NO_CONFIRMATION).await;
    let args = json!({"question": "t-page-type", "paths": ["decisions"],
        "sample": {"title": "Wanderschuhe", "text": "Wanderschuhe für Damen, 89 Euro."}});
    let out = done(&app, "ai.testerRun", args).await;
    let result = &out["results"][0];
    assert_eq!(result["status"], "Success", "{out}");
    assert!(result["input"].as_str().unwrap().contains("89 Euro"));
    assert_eq!(counts(&path), Default::default());

    let foreign = json!({"question": "t-page-type", "paths": ["decisions"], "urls": ["https://other.example/"]});
    assert_eq!(failed(&app, foreign).await.message_key, "err-ai-tester-url");
    let many: Vec<String> = (0..11).map(|i| format!("http://ai.test/{i}")).collect();
    let error = call(
        &app,
        "ai.testerRun",
        json!({"question": "t-page-type", "paths": ["decisions"], "urls": many}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.message_key, "err-ai-tester-count");
    assert_eq!(mock.log().len(), 1);
}

// spec: AI-042 [M4]
// Entwurf aus dem Fragen-Editor: Die Einwilligung fragt nach seinen Feldern, gesendet wird die bearbeitete Fassung, das Profil
// bleibt unverändert, und der Cache gilt nur für genau diese Fassung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unsaved_draft_is_tested_as_edited() {
    let (_dir, mock, app, path) = setup(NO_CONFIRMATION).await;
    let draft = |instructions: &str| {
        let mut q = page_type();
        q["instructions"] = json!(instructions);
        q["name"] = json!("Edited Type");
        q["inputs"] = json!([
            "url",
            "title",
            "meta_description",
            "h1",
            "h2",
            "word_count",
            "page_text"
        ]);
        q
    };
    let args =
        |q: &Value| json!({"definition": q.to_string(), "paths": ["decisions"], "urls": [PAGE]});
    let requests =
        || async { call(&app, "ai.consentStatus", json!({})).await.unwrap()["requests"].clone() };
    let first = draft("Which type is it? Draft one.");
    assert_eq!(
        requests().await,
        json!([]),
        "gespeicherte Frage ist bestätigt"
    );
    let mut prepare = args(&first);
    prepare["prepare"] = json!(true);
    done(&app, "ai.testerRun", prepare).await;
    let asked = requests().await;
    assert_eq!(asked.as_array().unwrap().len(), 1, "{asked}");
    assert!(asked.to_string().contains("word_count"), "{asked}");
    done(&app, "ai.testerRun", json!({})).await;
    assert_eq!(requests().await, json!([]), "Vormerkung verworfen");
    assert_eq!(mock.log().len(), 0);

    grant(&app, std::slice::from_ref(&first));
    let out = done(&app, "ai.testerRun", args(&first)).await;
    let result = &out["results"][0];
    assert_eq!(result["status"], "Success", "{out}");
    let columns = result["columns"].as_array().unwrap();
    assert!(
        columns
            .iter()
            .any(|c| c["column"] == "Edited Type" && c["value"].is_string()),
        "{columns:?}"
    );
    assert!(mock.log()[0].body.contains("Draft one."));

    let again = done(&app, "ai.testerRun", args(&first)).await;
    assert_eq!(again["results"][0]["cacheHit"], true, "{again}");
    let second = done(&app, "ai.testerRun", args(&draft("Draft two."))).await;
    assert_eq!(second["results"][0]["cacheHit"], false, "{second}");
    let log = mock.log();
    assert_eq!(log.len(), 2);
    assert!(log[1].body.contains("Draft two."));

    assert_eq!(counts(&path), Default::default());
    let saved = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(saved.config().unwrap().ai.questions, [page_type()]);

    // Systemfragen sind schreibgeschützt; ein Entwurf mit ihrer Kennung ist wie beim Speichern ungültig.
    let mut system = first;
    system["id"] = json!("soft-404");
    let error = call(&app, "ai.testerRun", args(&system)).await.unwrap_err();
    assert_eq!(error.message_key, "err-ai-tester-question");
}

// spec: AI-011 [M4]
// spec: AI-042 [M4]
// Neustart mit gespeichertem Schlüssel, ohne „Verbinden“: Der Ersatzweg über OpenRouter lädt die Modellliste einmal und fragt
// dann das Modell. Der Weg Decisions, ein ungültiger Test und ein Test ohne Einwilligung laden keine Liste.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_restart_the_tester_loads_the_missing_list() {
    let dir = tempfile::tempdir().unwrap();
    let mock = mock_with_schema_answer(dir.path()).await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    with_questions(&mut cfg, &[page_type()]);
    let model = os_model::config::TaskModelConfig {
        model: Some(os_model::config::ModelChoice {
            provider: "openrouter".into(),
            model: "mock/text".into(),
            endpoint: "chat-completions".into(),
        }),
        ..Default::default()
    };
    cfg.ai.tasks.insert("decision".into(), model);
    let path = crawled(dir.path(), &cfg).await;

    let home = dir.path().join("home");
    drop(app_with(&home, &mock, true, NO_CONFIRMATION));
    let mut settings = os_model::settings::AppSettings::load(&home).unwrap();
    settings.ai_app.provider_endpoints.insert(
        "openrouter".into(),
        os_model::config::ProviderEndpoint {
            base_url: Some(mock.url("/openrouter/api/v1")),
            concurrent_requests: 1,
            ..Default::default()
        },
    );
    settings.save(&home).unwrap();
    let start = || {
        let secrets = std::sync::Arc::new(os_fetch::MemorySecretStore::new());
        secrets.set("ai.openrouter", "sk-or-TEST-D03C");
        let config = os_app::AppConfig::new(&home).with_secrets(secrets);
        let app = os_app::App::new(config).expect("App startet");
        open_in(&app, &path);
        app
    };
    let sent = || {
        let log = mock.mock.requests();
        let count = |p: &str| log.iter().filter(|r| r.path.starts_with(p)).count();
        (
            count("/openrouter/api/v1/models"),
            count("/openrouter/api/v1/chat/completions"),
        )
    };

    let app = start();
    done(&app, "ai.testerRun", test_args(&["fallback"])).await;
    assert_eq!(sent(), (0, 0), "ohne Einwilligung");
    let def = os_ai::decisions::format::parse(&page_type().to_string()).unwrap();
    let key = os_ai::policy::ConsentKey::new("openrouter", "decision", def.field_set());
    os_app::commands::ai_consent::consent_gate(&app)
        .unwrap()
        .grant(key, 1_764_000_000_000, None)
        .unwrap();
    drop(app);

    let app = start();
    done(&app, "ai.testerRun", test_args(&["decisions"])).await;
    let mut foreign = test_args(&["fallback"]);
    foreign["urls"] = json!(["https://other.example/"]);
    assert_eq!(failed(&app, foreign).await.message_key, "err-ai-tester-url");
    assert_eq!(sent(), (0, 0), "kein Bedarf");

    let out = done(&app, "ai.testerRun", test_args(&["decisions", "fallback"])).await;
    assert_eq!(sent(), (1, 1), "{out}");
    let fallback = &out["results"][1];
    assert_eq!(fallback["status"], "Success", "{out}");
    assert_eq!(fallback["source"], "self-reported", "{out}");
    done(&app, "ai.testerRun", test_args(&["fallback"])).await;
    assert_eq!(sent(), (1, 1), "Liste und Antwort liegen schon vor");
}
