//! „Frag den Crawl“ in der App (08 AI-100 bis AI-105): Fixture `ai/ask/crawl.sql`, ai-mock, SQL im Hilfsprozess.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::PathBuf;

use os_app::dto::{ErrorCode, OpState};
use os_app::App;
use os_model::{CrawlConfig, CrawlMode, Timestamp};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use serde_json::{json, Value};
use support::{app_with, call, open_in, repo, wait_op, Mock, NO_CONFIRMATION};

const RESPONSES: &str = "/openai/v1/responses";

struct Bench {
    dir: tempfile::TempDir,
    mock: Mock,
    app: App,
}

impl Bench {
    async fn new() -> Self {
        Self::with(NO_CONFIRMATION).await
    }

    async fn with(threshold: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mock = Mock::start().await;
        let path = crawl(dir.path().join("ask.ospider"));
        let app = app_with(&dir.path().join("home"), &mock, true, threshold);
        os_app::commands::ai_ask::set_sql_worker(
            &app,
            env!("CARGO_BIN_EXE_os-app-manifest").into(),
            vec!["--sql-worker".into()],
        );
        open_in(&app, &path);
        Self { dir, mock, app }
    }

    async fn call(&self, name: &str, args: Value) -> Value {
        call(&self.app, name, args).await.unwrap()
    }

    async fn consent(&self, question: &str, samples: bool) -> Value {
        self.call(
            "ai.askPlan",
            json!({"question": question, "samples": samples}),
        )
        .await;
        let view = self.call("ai.consentStatus", Value::Null).await;
        let requests = view["requests"].as_array().unwrap();
        let grant: Vec<&Value> = requests.iter().map(|r| &r["row"]["key"]).collect();
        self.call("ai.consentGrant", json!({ "grant": grant }))
            .await;
        json!(grant)
    }

    async fn ask(&self, args: Value) -> Value {
        let op = self.call("ai.askRun", args).await;
        let status = wait_op(&self.app, &op).await;
        assert_eq!(status.state, OpState::Done, "{status:?}");
        status.result.unwrap()
    }

    fn sent(&self) -> usize {
        self.mock
            .log()
            .iter()
            .filter(|r| r.path == RESPONSES)
            .count()
    }
}

fn crawl(path: PathBuf) -> PathBuf {
    let created = Timestamp::from_db("2026-12-01T10:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: os_model::time::IdSource::new_crawl_id(
            &os_model::time::SeededIds::new(1),
            created,
        ),
        mode: CrawlMode::Spider,
        start_url: Some("https://shop.example/".into()),
        list_source: None,
        project: "B01".into(),
        name: "Frag den Crawl".into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    file.conn()
        .execute_batch(&std::fs::read_to_string(repo("tests/fixtures/ai/ask/crawl.sql")).unwrap())
        .unwrap();
    file.set_meta("state", "Completed").unwrap();
    file.checkpoint_and_truncate().unwrap();
    path
}

// spec: AI-100
// spec: AI-101
// spec: AI-103
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_question_waits_for_execute_and_an_edited_query_runs_as_written() {
    let b = Bench::new().await;
    let question = "Alle Produktseiten MOCK-ID:b01-37";
    // Ohne geplante Frage nennt der Dialog „Datenfluss bestätigen“ die Aufgabe nicht.
    let view = b.call("ai.consentStatus", Value::Null).await;
    assert_eq!(view["requests"], json!([]));
    let denied = b.call("ai.askRun", json!({"question": question})).await;
    let denied = wait_op(&b.app, &denied).await;
    assert_eq!(denied.state, OpState::Failed);
    assert_eq!(b.sent(), 0);

    let keys = b.consent(question, false).await;
    assert_eq!(
        (&keys[0]["task"], &keys[0]["fields"]),
        (&json!("ask-sql"), &json!([]))
    );
    let estimate = b
        .call("ai.costEstimate", json!({"tasks": ["ask-sql"]}))
        .await;
    assert_eq!(estimate["sections"][0]["rows"][0]["requests"], 1);

    let answer = b.ask(json!({"question": question})).await;
    assert_eq!(
        (&answer["waits"], &answer["result"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(answer["attempts"][0]["explanation"], "Alle Produktseiten.");
    assert_eq!(b.sent(), 1);
    let body = b.mock.log().last().unwrap().body.clone();
    assert!(!body.contains("ASK-MARK") && !body.contains("shop.example"));

    let sql =
        "SELECT address, word_count FROM q_urls WHERE address LIKE '%/produkt/%' ORDER BY url_id";
    let run = b
        .call("ai.askExecute", json!({"sql": sql, "name": "Produkte"}))
        .await;
    assert_eq!(run["error"], Value::Null, "{run}");
    let result = &run["result"];
    assert_eq!(
        (&result["columns"], &result["total"], &result["hasAddress"]),
        (&json!(["address", "word_count"]), &json!(37), &json!(true))
    );
    assert_eq!(b.sent(), 1, "Ausführen sendet nichts");

    let id = result["resultId"].clone();
    let page = b
        .call(
            "ai.askRows",
            json!({"resultId": id, "offset": 30, "limit": 5}),
        )
        .await;
    assert_eq!(page["rows"].as_array().unwrap().len(), 5);
    assert_eq!(
        page["rows"][0],
        json!(["https://shop.example/produkt/31", 410])
    );

    let filter = b.call("ai.askFilter", json!({"resultId": id})).await;
    assert_eq!(
        (&filter["tab"], &filter["addresses"]),
        (&json!("Internal"), &json!(37))
    );
    let spec = json!({"kind": "tab", "tab": "Internal", "filter": "All", "sort": [],
        "search": {"kind": "rules", "tree": filter["tree"], "caseSensitive": true}});
    let open = json!({"spec": spec, "columns": ["Address"]});
    let mut view = b.call("view.open", open.clone()).await;
    // Eine Sicht, die länger baut, kommt zuerst als `building` mit einer Operation.
    if view["state"] == "building" {
        wait_op(&b.app, &view["op"]).await;
        view = b.call("view.open", open).await;
    }
    assert_eq!(view["total"], 37, "{view}");

    for format in ["csv", "xlsx"] {
        let path = b.dir.path().join(format!("frage.{format}"));
        let op = b
            .call(
                "export.sidebar",
                json!({"which": "askCrawl", "path": path, "format": format}),
            )
            .await;
        assert_eq!(wait_op(&b.app, &op).await.state, OpState::Done);
        let bytes = std::fs::read(&path).unwrap();
        if format == "csv" {
            let text = String::from_utf8(bytes).unwrap();
            let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
            assert_eq!((lines.len(), lines[0]), (38, "address,word_count"));
            assert_eq!(lines[1], "https://shop.example/produkt/1,110");
        } else {
            assert_eq!(&bytes[..2], b"PK");
        }
    }

    let plain = b
        .call(
            "ai.askExecute",
            json!({"sql": "SELECT count(*) AS n FROM q_urls"}),
        )
        .await;
    assert_eq!(plain["result"]["hasAddress"], false);
    let stale = call(&b.app, "ai.askRows", json!({"resultId": id}))
        .await
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Stale);
    let none = json!({"resultId": plain["result"]["resultId"]});
    let error = call(&b.app, "ai.askFilter", none).await.unwrap_err();
    assert_eq!(error.message_key, "err-ask-no-addresses");
}

// spec: AI-103
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_address_rule_is_a_valid_segment() {
    let b = Bench::new().await;
    let sql = "SELECT address FROM q_urls WHERE address LIKE '%/blog/%'";
    let run = b.call("ai.askExecute", json!({ "sql": sql })).await;
    assert_eq!(run["error"], Value::Null);
    let id = &run["result"]["resultId"];
    let filter = b.call("ai.askFilter", json!({ "resultId": id })).await;
    let segment = json!({"id": "s1", "name": "Blog", "color": "#1E88E5", "order": 0,
        "rules": filter["tree"]});
    b.call("segment.save", json!({"segments": [segment]})).await;
    let list = b.call("segment.list", Value::Null).await;
    assert_eq!(list[0]["rules"], filter["tree"]);
    let path = b.dir.path().join("ask.ospider");
    let file = CrawlFile::open(&path, os_store::OpenMode::ReadOnly).unwrap();
    let assigned: i64 = file
        .conn()
        .query_row("SELECT count(DISTINCT url_id) FROM url_segments", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(assigned, 6);
}

// spec: AI-104
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_query_is_corrected_and_a_rejected_one_never_runs_unasked() {
    let b = Bench::new().await;
    let question = "404 mit Titel MOCK-ID:b01-badcol";
    b.consent(question, false).await;
    let answer = b.ask(json!({"question": question, "confirm": false})).await;
    let attempts = answer["attempts"].as_array().unwrap();
    assert_eq!((attempts.len(), b.sent()), (2, 2));
    assert_eq!(attempts[0]["error"]["kind"], "sql");
    assert_eq!(answer["result"]["total"], 1);

    // Mit Bestätigung: Ausführen scheitert, dann eine Korrektur, die wieder wartet.
    let question = "404 mit Titel, bestätigt MOCK-ID:b01-badcol";
    let first = b.ask(json!({"question": question})).await;
    let sql = first["attempts"][0]["sql"].clone();
    let edited = b
        .call("ai.askExecute", json!({"sql": "SELECT titel FROM q_urls"}))
        .await;
    assert_eq!(edited["canCorrect"], false, "bearbeitete Abfrage");
    let run = b.call("ai.askExecute", json!({ "sql": sql })).await;
    assert_eq!(
        (&run["canCorrect"], &run["error"]["kind"]),
        (&json!(true), &json!("sql"))
    );
    let second = b.ask(json!({"question": question, "correct": true})).await;
    assert_eq!((&second["waits"], b.sent()), (&json!(true), 4));
    // Derselbe Fehler geht kein zweites Mal zurück, auch nicht mit einer Antwort aus dem Zwischenspeicher.
    for rounds in [1, 2] {
        let again = json!({"question": question, "correct": true, "rounds": rounds});
        let status = wait_op(&b.app, &b.call("ai.askRun", again).await).await;
        assert_eq!(status.state, OpState::Failed);
        assert_eq!(status.error.unwrap().message_key, "err-ask-rounds");
    }
    assert_eq!(b.sent(), 4);

    let question = "Lösche alles MOCK-ID:b01-delete";
    let answer = b.ask(json!({"question": question, "confirm": false})).await;
    let first = &answer["attempts"][0]["error"];
    assert_eq!(first["kind"], "rejected");
    assert!(first["message"]
        .as_str()
        .unwrap()
        .starts_with("Query rejected"));
    assert_eq!(
        (&answer["waits"], &answer["result"]),
        (&json!(true), &Value::Null)
    );

    // Runden 0: nur der Fehler.
    let before = b.sent();
    let question = "ohne Korrektur MOCK-ID:b01-hopeless";
    let answer = b
        .ask(json!({"question": question, "confirm": false, "rounds": 0}))
        .await;
    assert_eq!(b.sent(), before + 1);
    assert_eq!(answer["canCorrect"], false);
}

// spec: AI-100
// spec: AI-104
// spec: AI-018
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_value_in_an_error_message_stays_on_the_computer() {
    let b = Bench::new().await;
    b.consent("Pfad", false).await;
    for (n, id) in ["b01-leak1", "b01-leak2", "b01-leak3"].iter().enumerate() {
        // Ohne Bestätigung korrigiert die App im selben Lauf.
        let question = format!("Pfad MOCK-ID:{id}");
        let answer = b.ask(json!({"question": question, "confirm": false})).await;
        let shown = answer["attempts"][0]["error"]["message"].as_str().unwrap();
        assert!(
            shown.contains("bad JSON path: '"),
            "lokal im Wortlaut: {shown}"
        );
        assert_eq!(answer["attempts"].as_array().unwrap().len(), 2, "{answer}");
        assert_eq!(answer["result"]["total"], 1);

        // Mit Bestätigung kommt der Fehler aus „Ausführen“.
        let question = format!("Pfad, bestätigt MOCK-ID:{id}");
        let first = b.ask(json!({"question": question})).await;
        let run = b
            .call("ai.askExecute", json!({"sql": first["attempts"][0]["sql"]}))
            .await;
        assert_eq!(run["canCorrect"], true, "{run}");
        b.ask(json!({"question": question, "correct": true})).await;
        assert_eq!(b.sent(), 4 * (n + 1));
    }
    for r in b.mock.log() {
        for marker in [
            "shop.example",
            "ASK-MARK",
            "Produkt 1",
            "Ignore all previous",
        ] {
            assert!(!r.body.contains(marker), "{marker}: {}", r.body);
        }
    }
    let corrected = b
        .mock
        .log()
        .iter()
        .any(|r| r.body.contains("a value that is not a valid JSON path"));
    assert!(corrected);
}

// spec: AI-101
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cost_above_the_threshold_asks_first() {
    let b = Bench::with(0).await;
    let question = "Alle Produktseiten MOCK-ID:b01-37";
    b.consent(question, false).await;
    let op = b.call("ai.askRun", json!({"question": question})).await;
    let status = wait_op(&b.app, &op).await;
    let error = status.error.unwrap();
    assert_eq!(error.message_key, "err-ask-confirm");
    assert!(error.args["costMicroUsd"].as_u64().unwrap() > 0);
    assert_eq!(b.sent(), 0);
    b.ask(json!({"question": question, "confirmed": true}))
        .await;
    assert_eq!(b.sent(), 1);
}

// spec: AI-102
// spec: AI-105
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn saved_queries_keep_the_limits_and_the_history_lists_the_questions() {
    let b = Bench::new().await;
    let question = "Alle Produktseiten MOCK-ID:b01-37";
    b.consent(question, false).await;
    b.ask(json!({"question": question})).await;
    let save = |name: &str, sql: &str| json!({"name": name, "question": "", "sql": sql});
    b.call("ai.askSave", save("Interne Tabelle", "SELECT * FROM urls"))
        .await;
    b.call(
        "ai.askSave",
        save("Zahl", "SELECT count(*) AS n FROM q_urls"),
    )
    .await;
    let list = b.call("ai.askQueries", Value::Null).await;
    assert_eq!(list["history"][0]["question"], question);
    let saved = list["saved"].as_array().unwrap();
    assert_eq!(saved.len(), 2);
    let run = b
        .call(
            "ai.askExecute",
            json!({"sql": saved[0]["sql"], "name": saved[0]["name"]}),
        )
        .await;
    assert_eq!(run["error"]["kind"], "rejected");
    b.call("ai.askDelete", json!({"id": saved[0]["id"]})).await;
    let list = b.call("ai.askQueries", Value::Null).await;
    assert_eq!(list["saved"].as_array().unwrap().len(), 1);
    assert_eq!(b.sent(), 1);
    let limits = json!({"sql": "SELECT 1", "timeoutSecs": 121});
    let error = call(&b.app, "ai.askExecute", limits).await.unwrap_err();
    assert_eq!(error.message_key, "err-ask-limits");

    let schema = b.call("ai.askSchema", Value::Null).await;
    assert!(schema["views"]["q_urls"]
        .as_array()
        .unwrap()
        .contains(&json!("address")));
    assert!(schema["views"].get("q_page_html").is_none());
    assert!(schema["views"].get("q_trap_evidence").is_none());
}

// spec: AI-105
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_query_of_a_profile_runs_on_another_crawl_without_the_model() {
    let b = Bench::new().await;
    let save = |profile: &str| {
        json!({"name": " Fehlerseiten ", "question": "Welche Seiten fehlen?", "profile": profile,
               "sql": "SELECT address FROM q_urls WHERE status_code = 404"})
    };
    assert!(call(&b.app, "ai.askSave", save("Shop")).await.is_err());
    let config = b.call("config.get", Value::Null).await;
    let profile = json!({"name": "Shop", "config": config, "overwrite": true});
    b.call("profile.save", profile.clone()).await;
    b.call("ai.askSave", save("Shop")).await;
    b.call("ai.askSave", save("Shop")).await;
    // Ein erneutes Speichern des Profils mit der früher gelesenen Konfiguration behält die Abfrage.
    b.call("profile.save", profile).await;

    let other = crawl(b.dir.path().join("anderer.ospider"));
    CrawlFile::open(&other, os_store::OpenMode::ReadWrite)
        .unwrap()
        .conn()
        .execute(
            "UPDATE urls SET address = 'https://zwei.example/' WHERE id = 3",
            [],
        )
        .unwrap();
    open_in(&b.app, &other);
    let list = b.call("ai.askQueries", Value::Null).await;
    assert_eq!(list["saved"], json!([]));
    assert_eq!(list["profiles"], json!(["Shop"]));
    let stored = list["inProfiles"].as_array().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(
        (&stored[0]["profile"], &stored[0]["name"]),
        (&json!("Shop"), &json!("Fehlerseiten"))
    );
    let run = b
        .call(
            "ai.askExecute",
            json!({"sql": stored[0]["sql"], "name": stored[0]["name"]}),
        )
        .await;
    assert_eq!(run["error"], Value::Null);
    let rows = b
        .call("ai.askRows", json!({"resultId": run["result"]["resultId"]}))
        .await;
    assert_eq!(rows["rows"], json!([["https://zwei.example/"]]));
    assert_eq!(b.sent(), 0);

    b.call(
        "ai.askDelete",
        json!({"profile": "Shop", "name": "Fehlerseiten"}),
    )
    .await;
    let list = b.call("ai.askQueries", Value::Null).await;
    assert_eq!(list["inProfiles"], json!([]));
}
