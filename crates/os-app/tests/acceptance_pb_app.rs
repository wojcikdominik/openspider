//! Unabhängige Abnahme „Prompt-Bibliothek und Prompt-Tester“ in der App (04 INTEG-168, INTEG-169, INTEG-170, INTEG-190; 08 AI-013,
//! AI-018, AI-024) mit der KI-Fixture-Site und dem ai-mock. Erwartungen nur aus der Spec; vom Code nur Namen und Form der Commands.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_ai::policy::{ConsentKey, FieldSet};
use os_app::App;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const KEY: &str = "sk-TEST-D05";
const ZELT: &str = "http://ai.test/products/1";
/// Kontaktseite der Fixture-Site (AI-024: ihre Kontaktdaten gehen nie hinaus).
const CONTACT: &str = "http://ai.test/contact";

fn prompt(id: &str, name: &str) -> Value {
    json!({
        "id": id, "name": name, "provider": "openai", "category": "chat", "model": "gpt-6-luna",
        "input": {"type": "pageText"}, "prompt": "Worum geht es auf {{url}}?", "systemPrompt": "Antworte kurz.",
        "parameters": [{"name": "temperature", "value": 0.2}], "sendEmptyInput": "send", "version": "1.0.0"
    })
}

async fn library(app: &App, args: Value) -> Value {
    call(app, "ai.promptsLibrary", args.clone())
        .await
        .unwrap_or_else(|e| panic!("{args}: {e:?}"))
}

async fn user(app: &App) -> Vec<Value> {
    library(app, json!({"op": "list"})).await["user"]
        .as_array()
        .unwrap()
        .clone()
}

/// `ai.promptsTest`, abgewartet; ein Fehler der Operation oder des Aufrufs ist `Err`.
async fn tester(app: &App, args: Value) -> Result<Value, String> {
    let op = call(app, "ai.promptsTest", args)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let status = wait_op(app, &op).await;
    match status.error {
        Some(e) => Err(format!("{e:?}")),
        None => Ok(status.result.unwrap()),
    }
}

/// Gecrawlte Fixture-Site, in der App geöffnet; Schwärzung wie eingestellt, Einwilligung nur auf Wunsch.
async fn opened(redact: bool, consent: bool) -> (tempfile::TempDir, Mock, App, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    cfg.ai.prompts = vec![prompt("a", "Thema")];
    let path = crawled(dir.path(), &cfg).await;
    let home = dir.path().join("home");
    drop(app_with(&home, &mock, true, NO_CONFIRMATION));
    let mut settings = os_model::settings::AppSettings::load(&home).unwrap_or_default();
    settings.ai_app.redact_personal_data = redact;
    settings.save(&home).unwrap();
    let app = support::app(&home);
    open_in(&app, &path);
    if consent {
        let fields = FieldSet::from_ids(["url", "title", "page_text"]).unwrap();
        os_app::commands::ai_consent::consent_gate(&app)
            .unwrap()
            .grant(ConsentKey::new("openai", "prompt", fields), 1, None)
            .unwrap();
    }
    (dir, mock, app, path)
}

fn table_rows(path: &Path, table: &str) -> i64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

// spec: INTEG-168
// spec: INTEG-169
// spec: INTEG-190
// acceptance: independent
// Speichern → Exportdatei → Import in einer anderen Installation ergibt dieselben Prompts samt `sendEmptyInput`; die Datei enthält
// den hinterlegten Schlüssel nicht. „System“ und „Benutzer“ sind getrennt; ein zweiter Import verdoppelt nichts.
#[tokio::test]
async fn a_saved_prompt_travels_to_another_installation_without_keys() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mock = Mock::start().await;
    let source = app_with(one.path(), &mock, true, NO_CONFIRMATION);
    let system = library(&source, json!({"op": "list"})).await["system"].clone();
    assert!(system.as_array().unwrap().len() >= 20);
    assert_eq!(user(&source).await, Vec::<Value>::new());
    let mut other = prompt("b", "Thema");
    other["prompt"] = json!("Welche Themen fehlen auf {{url}}?");
    for p in [prompt("a", "Thema"), other] {
        library(&source, json!({"op": "save", "prompt": p})).await;
    }
    let saved = user(&source).await;
    assert_eq!(
        saved.len(),
        2,
        "gleicher Name, anderer Inhalt: beide bleiben"
    );
    assert_eq!(saved[0]["sendEmptyInput"], json!("send"));

    let file = one.path().join("export.json");
    let providers =
        json!({"openai": {"providerSystemPrompt": "Sei knapp.", "providerSendEmptyInput": true}});
    library(
        &source,
        json!({"op": "export", "path": file, "providers": providers}),
    )
    .await;
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(KEY));
    serde_json::from_str::<Value>(&text).expect("Exportdatei ist JSON");

    let target = app_with(two.path(), &mock, true, NO_CONFIRMATION);
    let imported = library(&target, json!({"op": "import", "path": file})).await;
    assert_eq!(imported["added"], json!(2));
    assert_eq!(
        imported["providers"]["openai"]["providerSendEmptyInput"],
        json!(true)
    );
    assert_eq!(user(&target).await, saved);
    library(&target, json!({"op": "import", "text": text})).await;
    assert_eq!(user(&target).await, saved, "zweiter Import verdoppelt");
    // Neustart: Die Benutzerbibliothek bleibt.
    drop(target);
    let target = app_with(two.path(), &mock, true, NO_CONFIRMATION);
    assert_eq!(user(&target).await, saved);
    assert_eq!(mock.log().len(), 0, "die Bibliothek sendet nichts");
}

// spec: INTEG-169
// acceptance: independent
// Klarstellung 28.12.2026: Stimmt ein Prompt bis auf die `id` mit einem gespeicherten desselben Anbieters überein, entsteht weder beim
// Speichern noch beim Import ein zweiter Eintrag; bei einem anderen Anbieter oder anderem Inhalt schon.
#[tokio::test]
async fn a_prompt_that_differs_only_in_its_id_is_not_stored_twice() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = app_with(home.path(), &mock, true, NO_CONFIRMATION);
    library(&app, json!({"op": "save", "prompt": prompt("a", "Thema")})).await;
    let saved = user(&app).await;
    assert_eq!(saved.len(), 1);
    let same = library(&app, json!({"op": "save", "prompt": prompt("b", "Thema")})).await;
    assert_eq!(same["added"], json!(false));
    assert_eq!(user(&app).await, saved, "Speichern");
    let file = |p: Value| json!({"formatVersion": 1, "prompts": [p]}).to_string();
    let text = file(prompt("c", "Thema"));
    let same = library(&app, json!({"op": "import", "text": text})).await;
    assert_eq!(same["added"], json!(0));
    assert_eq!(user(&app).await, saved, "Import");

    let mut other = prompt("d", "Thema");
    other["prompt"] = json!("Welche Themen fehlen?");
    let mut elsewhere = prompt("e", "Thema");
    elsewhere["provider"] = json!("anthropic");
    for (i, p) in [other, elsewhere].into_iter().enumerate() {
        let new = library(&app, json!({"op": "import", "text": file(p)})).await;
        assert_eq!(new["added"], json!(1));
        assert_eq!(user(&app).await.len(), i + 2);
    }
}

// spec: INTEG-169
// acceptance: independent
// Ein fehlgeschlagener Import (kaputt, fremd, ein ungültiger Prompt neben einem gültigen, fehlende Datei) ändert die
// Benutzerbibliothek nicht.
#[tokio::test]
async fn a_failed_import_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = app_with(home.path(), &mock, true, NO_CONFIRMATION);
    library(&app, json!({"op": "save", "prompt": prompt("a", "Thema")})).await;
    let before = user(&app).await;
    let mut bad = prompt("schlecht", "Schlecht");
    bad["provider"] = json!("fremd");
    let mixed = json!({"formatVersion": 1, "prompts": [prompt("neu", "Neu"), bad]}).to_string();
    for text in ["", "{", "[]", r#"{"questions": []}"#, mixed.as_str()] {
        let result = call(
            &app,
            "ai.promptsLibrary",
            json!({"op": "import", "text": text}),
        )
        .await;
        assert!(result.is_err(), "{text}");
        assert_eq!(user(&app).await, before, "{text}");
    }
    let missing = home.path().join("fehlt.json");
    let result = call(
        &app,
        "ai.promptsLibrary",
        json!({"op": "import", "path": missing}),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(user(&app).await, before);
}

// spec: INTEG-168
// acceptance: independent
// Ohne Verbindung wird eine Vorlage ohne Prüfung übernommen: kein Request, keine Aussage zur Verfügbarkeit. Ihre Kennung ist im
// Entwurf frei, auch wenn dieselbe Vorlage schon darin steht.
#[tokio::test]
async fn a_template_is_taken_without_a_connection() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = app_with(home.path(), &mock, true, NO_CONFIRMATION);
    let take = |taken: Value| json!({"op": "take", "source": "system", "provider": "anthropic", "id": "page-language", "taken": taken});
    let first = library(&app, take(json!([]))).await;
    assert_eq!(first["available"], Value::Null, "{first}");
    assert!(!first["prompt"]["model"].as_str().unwrap().is_empty());
    let id = first["prompt"]["id"].as_str().unwrap().to_string();
    let second = library(&app, take(json!([id]))).await;
    assert_ne!(second["prompt"]["id"], json!(id));
    assert_eq!(second["prompt"]["prompt"], first["prompt"]["prompt"]);
    assert_eq!(mock.log().len(), 0);
}

// spec: INTEG-170
// spec: AI-018
// acceptance: independent
// Ohne Einwilligung geht aus dem Tester nichts hinaus, auch nicht nach `prepare`; nichts wird verbraucht.
#[tokio::test]
async fn the_tester_sends_nothing_without_consent() {
    let (_dir, mock, app, path) = opened(true, false).await;
    for prepare in [true, false] {
        let out = tester(
            &app,
            json!({"prompt": prompt("a", "Thema"), "url": ZELT, "prepare": prepare}),
        )
        .await
        .unwrap();
        if !prepare {
            assert_eq!(out["result"]["status"], json!("Pending (consent)"), "{out}");
            assert_eq!(out["result"]["sent"], json!(false));
        }
        assert_eq!(out["budget"]["spentMicroUsd"], json!(0));
        assert_eq!(mock.log().len(), 0, "prepare = {prepare}");
    }
    assert_eq!(table_rows(&path, "ai_requests"), 0);
}

// spec: INTEG-170
// spec: AI-042
// acceptance: independent
// Der Tester zeigt Eingabe, Antwort, Tokens und Laufzeit des einen Requests. Danach hat kein Prompt des Crawls ein Ergebnis, auch
// nicht der gleichnamige; Schlüssel stehen nirgends in der Antwort. Eine Adresse außerhalb des Crawls wird nicht gesendet.
#[tokio::test]
async fn a_test_shows_everything_and_leaves_the_crawl_results_alone() {
    let (_dir, mock, app, _path) = opened(true, true).await;
    let before = call(&app, "ai.promptsList", Value::Null).await.unwrap();
    let out = tester(&app, json!({"prompt": prompt("a", "Thema"), "url": ZELT}))
        .await
        .unwrap();
    let r = &out["result"];
    assert_eq!(r["status"], json!("Success"), "{out}");
    let log = mock.log();
    assert_eq!(log.len(), 1);
    let body: Value = serde_json::from_str(&log[0].body).unwrap();
    let received: Vec<&Value> = body["input"][0]["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["text"])
        .collect();
    assert_eq!(
        r["input"].as_array().unwrap().iter().collect::<Vec<_>>(),
        received
    );
    assert_eq!(received[0], &json!(format!("Worum geht es auf {ZELT}?")));
    assert_eq!(r["system"], json!("Antworte kurz."));
    assert!(!r["answer"].is_null());
    assert!(r["inputTokens"].as_u64().unwrap() > 0);
    assert!(r["outputTokens"].as_u64().unwrap() > 0);
    assert!(r["durationMs"].is_u64());
    assert!(!out.to_string().contains(KEY));
    assert!(out["budget"]["spentMicroUsd"].as_u64().unwrap() > 0);

    let after = call(&app, "ai.promptsList", Value::Null).await.unwrap();
    assert_eq!(after["prompts"][0]["statuses"], json!({}));
    assert_eq!(after["prompts"], before["prompts"]);

    for url in ["http://ai.test/not-crawled", "http://other.test/"] {
        assert!(
            tester(&app, json!({"prompt": prompt("a", "Thema"), "url": url}))
                .await
                .is_err()
        );
    }
    assert_eq!(mock.log().len(), 1);
}

// spec: INTEG-170
// spec: AI-013
// spec: AI-042
// acceptance: independent
// Testbudget 0: kein Request, egal ob der Aufruf mit Fehler endet oder `Budget exceeded` meldet.
#[tokio::test]
async fn an_exhausted_test_budget_stops_the_tester() {
    let (_dir, mock, app, _path) = opened(true, true).await;
    let args = json!({"prompt": prompt("a", "Thema"), "url": ZELT, "budgetMicroUsd": 0});
    if let Ok(out) = tester(&app, args).await {
        assert_eq!(out["result"]["status"], json!("Budget exceeded"), "{out}");
        assert_eq!(out["budget"]["exhausted"], json!(true));
    }
    assert_eq!(mock.log().len(), 0);
}

// spec: INTEG-170
// spec: AI-024
// acceptance: independent
// Standard-Einstellung (Schwärzung an): Die Kontaktdaten der Kontaktseite stehen weder im Request noch in der Anzeige; ausgeschaltet
// zeigt der Tester, was wirklich hinausgeht.
#[tokio::test]
async fn the_tester_redacts_like_a_run() {
    for redact in [true, false] {
        let (_dir, mock, app, path) = opened(redact, true).await;
        let html: Vec<u8> = std::fs::read(repo("tests/fixtures/ai/site/scenario.toml")).unwrap();
        let mail = String::from_utf8(html)
            .unwrap()
            .split("path = \"/contact\"")
            .nth(1)
            .and_then(|rest| {
                rest.split(|c: char| !(c.is_ascii_alphanumeric() || "@.-_+".contains(c)))
                    .find(|w| w.contains('@'))
                    .map(|w| w.trim_matches('.').to_string())
            })
            .expect("E-Mail-Adresse auf der Kontaktseite");
        let out = tester(
            &app,
            json!({"prompt": prompt("a", "Thema"), "url": CONTACT}),
        )
        .await
        .unwrap();
        assert_eq!(out["result"]["status"], json!("Success"), "{out}");
        let body = mock.log()[0].body.clone();
        assert_eq!(body.contains(&mail), !redact, "Request, redact = {redact}");
        assert_eq!(
            out["result"].to_string().contains(&mail),
            !redact,
            "Anzeige, redact = {redact}"
        );
        assert_eq!(body.contains("[EMAIL]"), redact);
        drop(path);
    }
}
