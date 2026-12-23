//! Nimmt die Crawl-Datei Antworten eines KI-Laufs nicht an, nennt das Ergebnis des Laufs es in beiden Sprachen (08 AI-020): KI-Fragen,
//! eigene Prompts und Vorschläge, gegen den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use os_app::App;
use os_model::budget::{BudgetLedger, MicroUsd};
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
// spec: AI-013
// spec: AI-070
// spec: INTEG-162
// Antwort, Cache-Eintrag und Protokollzeile stehen in einer Transaktion; scheitert sie, bleibt der Eintrag offen und der nächste Lauf
// fragt ihn neu an. Klarstellung 23.12.2026: Nach drei solchen Fehlern in Folge endet der Lauf mit einer Meldung.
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
    let suggest = json!({"tasks": ["suggest-title"], "scope": {"kind": "all"}, "confirmed": true});
    call(&app, "ai.suggestPlan", suggest.clone()).await.unwrap();
    let view = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    let requests = view["requests"].as_array().unwrap();
    let keys: Vec<&Value> = requests.iter().map(|r| &r["row"]["key"]).collect();
    call(&app, "ai.consentGrant", json!({ "grant": keys }))
        .await
        .unwrap();

    let all = json!({"tasks": [], "confirmed": true});
    // Der Mock liefert keine gültigen Titel: Je Vorschlag gehört ein Reparaturversuch (AI-021) zur selben Antwort.
    for (command, args, per_answer) in [
        ("ai.decisionsRun", &all, 1),
        ("ai.promptsRun", &all, 1),
        ("ai.suggestRun", &suggest, 2),
    ] {
        let sent = || mock.log().len();
        sql(
            &path,
            "CREATE TRIGGER full BEFORE INSERT ON ai_requests WHEN NEW.cache_hit = 0 \
             BEGIN SELECT RAISE(ABORT, 'database is locked'); END;
             CREATE TRIGGER full_run BEFORE UPDATE OF ended_at ON ai_runs \
             BEGIN SELECT RAISE(ABORT, 'database is locked'); END;",
        );
        let before = sent();
        // Das Budget der Datei bleibt über den Lauf hinaus offen: Es zählt auch die nicht gespeicherten, bezahlten Antworten
        // (AI-013, Klarstellung 23.12.2026); nach dem erneuten Öffnen zählen nur die Protokollzeilen.
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let open_ledger =
            || os_ai::run::job::shared_ledger(&path, file.conn(), &cfg.ai.budget).unwrap();
        let ledger = open_ledger();
        let saved = ledger.snapshot().unwrap().spent;
        let result = finished(&app, command, args).await;
        let first = sent() - before;
        // Nach der dritten nicht gespeicherten Antwort in Folge geht nichts mehr hinaus.
        assert_eq!(first, 3 * per_answer, "{command}: {result}");
        assert_eq!(result["end"], "SaveFailed", "{command}: {result}");
        let now = ledger.snapshot().unwrap();
        assert!(now.spent > saved, "{command}: {saved:?}");
        assert_eq!(now.reserved, MicroUsd(0), "{command}");
        drop(ledger);
        assert_eq!(open_ledger().snapshot().unwrap().spent, saved, "{command}");
        drop(file);
        let notices = result["notices"].as_array().unwrap();
        let told = |lang: &str, text: &str| {
            notices
                .iter()
                .any(|n| n[lang].as_str().is_some_and(|m| m.starts_with(text)))
        };
        assert!(
            told("de", "Lauf beendet: Drei Antworten hintereinander")
                && told("en", "Run ended: three answers in a row"),
            "{command}: {result}"
        );
        let lost = &result["commitErrors"][0];
        assert_eq!(
            (lost["de"].as_str(), lost["en"].as_str()),
            (
                Some("Ergebnisse nicht gespeichert (die Crawl-Datei war gesperrt)"),
                Some("results could not be saved (the crawl file was locked)")
            ),
            "{command}: {result}"
        );

        sql(&path, "DROP TRIGGER full; DROP TRIGGER full_run;");
        let open = counts(&path);
        let result = finished(&app, command, args).await;
        assert_eq!(result["commitErrors"], json!([]), "{command}");
        assert_eq!(result["end"], "Completed", "{command}: {result}");
        let second = sent() - before - first;
        assert!(second > first, "{command}: {result}");
        if command == "ai.decisionsRun" {
            assert_eq!(open.get("Pending"), Some(&22), "{open:?}");
            assert_eq!(open.get("Success"), None, "{open:?}");
            assert_eq!(second, 22, "alle offenen Einträge: {result}");
        }
        if command == "ai.suggestRun" {
            assert_eq!(second, 22 * per_answer, "alle offenen Einträge: {result}");
        } else {
            // Kein Eintrag blieb offen: Ein dritter Lauf sendet nichts.
            finished(&app, command, args).await;
            assert_eq!(sent() - before, first + second, "{command}");
        }
    }
}
