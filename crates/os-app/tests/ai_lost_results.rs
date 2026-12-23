//! Nimmt die Crawl-Datei Antworten eines KI-Laufs nicht an, nennt das Ergebnis des Laufs es in beiden Sprachen (08 AI-020): KI-Fragen,
//! eigene Prompts und Vorschläge, gegen den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use os_app::App;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

async fn finished(app: &App, command: &str, args: &Value) -> Value {
    let op = call(app, command, args.clone()).await.unwrap();
    let status = wait_op(app, &op).await;
    status
        .result
        .clone()
        .unwrap_or_else(|| panic!("{command}: {status:?}"))
}

fn sql(path: &std::path::Path, text: &str) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    file.conn().execute_batch(text).unwrap();
}

// spec: AI-020
// spec: AI-070
// spec: INTEG-162
// Antwort, Cache-Eintrag und Protokollzeile stehen in einer Transaktion; scheitert sie, bleibt der Eintrag offen und der nächste Lauf
// fragt ihn neu an.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_run_names_answers_the_crawl_file_did_not_take() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    with_questions(&mut cfg, &[page_type()]);
    cfg.ai.suggestions.title = true;
    cfg.ai.prompts = vec![
        json!({"id": "titel", "provider": "openai", "category": "chat", "model": "gpt-6-luna",
        "prompt": "Thema von {{title}}:", "input": {"type": "pageText"}}),
    ];
    let path = crawled(dir.path(), &cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    grant(&app, &[page_type()]);
    let suggest = json!({"tasks": ["suggest-title"], "scope": {"kind": "all"}, "sample": 2, "confirmed": true});
    call(&app, "ai.suggestPlan", suggest.clone()).await.unwrap();
    let view = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    let requests = view["requests"].as_array().unwrap();
    let keys: Vec<&Value> = requests.iter().map(|r| &r["row"]["key"]).collect();
    call(&app, "ai.consentGrant", json!({ "grant": keys }))
        .await
        .unwrap();

    let all = json!({"tasks": [], "confirmed": true});
    for (command, args) in [
        ("ai.decisionsRun", &all),
        ("ai.promptsRun", &all),
        ("ai.suggestRun", &suggest),
    ] {
        let sent = || mock.log().len();
        sql(
            &path,
            "CREATE TRIGGER full BEFORE INSERT ON ai_requests WHEN NEW.cache_hit = 0 \
             BEGIN SELECT RAISE(ABORT, 'database is locked'); END;",
        );
        let before = sent();
        let result = finished(&app, command, args).await;
        let first = sent() - before;
        assert!(first > 0, "{command}: nichts gesendet: {result}");
        let lost = &result["commitErrors"][0];
        assert_eq!(
            (lost["de"].as_str(), lost["en"].as_str()),
            (
                Some("Ergebnisse nicht gespeichert (die Crawl-Datei war gesperrt)"),
                Some("results could not be saved (the crawl file was locked)")
            ),
            "{command}: {result}"
        );

        sql(&path, "DROP TRIGGER full;");
        let result = finished(&app, command, args).await;
        assert_eq!(result["commitErrors"], json!([]), "{command}");
        assert_eq!(sent() - before, 2 * first, "{command}: {result}");
    }
}
