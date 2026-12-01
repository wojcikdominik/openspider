//! M4-V01c-N2 (Befund B1 der Abnahme V01c): Einwilligung (08 AI-018) für die im Dialog „Vorschläge erzeugen“ gewählten
//! Elemente des Laufs, der im Fenster gerade geplant wird – unabhängig vom Profil, nicht breiter als gewählt; eine Aufgabe,
//! die weder das Profil noch der laufende Dialog nennt, bleibt abgelehnt. Dazu die Fokus-Begriff-Datei: eine fehlerhafte
//! Datei wird abgelehnt, die übernommenen Begriffe bleiben (08 AI-070, Nachtrag K4-105). Fixture
//! `tests/fixtures/ai/suggest/`, ai-mock, nur erfundene Schlüssel.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use os_ai::tasks::suggest::Element;
use os_app::ErrorCode;
use serde_json::{json, Value};
use support::*;

struct Env {
    _dir: tempfile::TempDir,
    mock: Mock,
    app: os_app::App,
    path: std::path::PathBuf,
}

/// Fixture-Crawl, App ohne erteilte Einwilligung, Profil mit den Vorschlagselementen `title`/`meta`.
async fn env(title: bool, meta: bool) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 1);
    open_in(&app, &path);
    let mut dto = call(&app, "config.get", Value::Null).await.unwrap();
    dto["config"]["ai"]["suggestions"]["title"] = json!(title);
    dto["config"]["ai"]["suggestions"]["meta"] = json!(meta);
    call(&app, "config.set", dto).await.unwrap();
    Env {
        _dir: dir,
        mock,
        app,
        path,
    }
}

async fn requests(app: &os_app::App) -> Vec<Value> {
    call(app, "ai.consentStatus", Value::Null).await.unwrap()["requests"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn suggest_tasks(reqs: &[Value]) -> Vec<String> {
    let mut t: Vec<String> = reqs
        .iter()
        .filter_map(|r| r["row"]["key"]["task"].as_str().map(String::from))
        .filter(|t| t.starts_with("suggest-"))
        .collect();
    t.sort();
    t.dedup();
    t
}

async fn plan(app: &os_app::App, elements: &[&str]) {
    let tasks: Vec<String> = elements
        .iter()
        .map(|e| {
            if *e == "title" {
                "suggest-title"
            } else {
                "suggest-meta"
            }
            .to_string()
        })
        .collect();
    call(app, "ai.suggestPlan", json!({"tasks": tasks, "elements": elements, "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}}))
        .await
        .unwrap();
}

fn key(provider: &str, task: &str, fields: &[&str]) -> Value {
    json!({"provider": provider, "task": task, "fields": fields})
}

// spec: AI-018 [M4]
// spec: AI-070 [M4]
// Standardprofil (keine Vorschläge eingeschaltet): ohne Planung keine Anfrage für `suggest-title`, ein Erteilen wird
// abgelehnt; nach der Planung mit Title fragt die Übersicht genau `suggest-title` an (nicht `suggest-meta`), das Erteilen
// gelingt, danach sendet der bestätigte Lauf; nach dem Start gilt die Übersicht wieder für das Profil.
#[tokio::test]
async fn consent_for_the_dialog_elements_of_a_profile_without_suggestions() {
    let e = env(false, false).await;
    assert_eq!(suggest_tasks(&requests(&e.app).await), Vec::<String>::new());
    let err = call(
        &e.app,
        "ai.consentGrant",
        json!({"grant": [key("openai", "suggest-title", &["url", "title", "h1", "page_text"])]}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err.message_key, "err-ai-consent-unknown",
        "weder Profil noch Dialog → abgelehnt"
    );

    plan(&e.app, &["title"]).await;
    let reqs = requests(&e.app).await;
    assert_eq!(
        suggest_tasks(&reqs),
        vec!["suggest-title".to_string()],
        "genau die gewählte Aufgabe"
    );
    let row_key = reqs
        .iter()
        .find(|r| r["row"]["key"]["task"] == "suggest-title")
        .unwrap()["row"]["key"]
        .clone();
    // Nicht breiter als gewählt: `suggest-meta` steht nicht in der Übersicht und bleibt abgelehnt.
    let mut meta = row_key.clone();
    meta["task"] = json!("suggest-meta");
    let err = call(&e.app, "ai.consentGrant", json!({"grant": [meta]}))
        .await
        .unwrap_err();
    assert_eq!(err.message_key, "err-ai-consent-unknown");
    call(&e.app, "ai.consentGrant", json!({"grant": [row_key]}))
        .await
        .unwrap();
    assert_eq!(
        suggest_tasks(&requests(&e.app).await),
        Vec::<String>::new(),
        "erteilt"
    );

    let op = call(
        &e.app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "elements": ["title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}, "confirmed": true}),
    )
    .await
    .unwrap();
    wait_op(&e.app, &op).await;
    assert_eq!(
        e.mock.responses().len(),
        2,
        "mit erteilter Einwilligung gesendet"
    );
    assert!(record(&e.path, "/a/", Element::Title).is_some());
}

// spec: AI-018 [M4]
// Profil mit Title, Dialog wählt nur Meta Description → angefragt wird `suggest-meta`, nicht `suggest-title`; ohne
// erteilte Einwilligung sendet der bestätigte Lauf nichts.
#[tokio::test]
async fn consent_follows_the_chosen_element_not_the_profile() {
    let e = env(true, false).await;
    // Ohne Planung: das Profil (Title). Die Feldmengen der Vorschläge meldet sonst erst der erste Vorschlags-Command an.
    os_app::commands::ai_suggest::ensure_registered(&e.app);
    assert_eq!(
        suggest_tasks(&requests(&e.app).await),
        vec!["suggest-title".to_string()]
    );
    plan(&e.app, &["meta_description"]).await;
    assert_eq!(
        suggest_tasks(&requests(&e.app).await),
        vec!["suggest-meta".to_string()]
    );
    let op = call(
        &e.app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-meta"], "elements": ["meta_description"], "scope": {"kind": "selected", "urlIds": [id_of("/a/")]}, "confirmed": true}),
    )
    .await
    .unwrap();
    wait_op(&e.app, &op).await;
    assert_eq!(
        e.mock.responses().len(),
        0,
        "ohne Einwilligung kein Request"
    );
}

// spec: AI-070 [M4]
// Nachtrag K4-105 (V01c-N2): Eine fehlerhafte Fokus-Begriff-Datei (keine gültige Zeile, bzw. keine Adresse des Crawls)
// wird mit Fehler abgelehnt; die bereits übernommenen Fokus-Begriffe bleiben unverändert.
#[tokio::test]
async fn malformed_focus_file_is_rejected_and_keeps_existing_terms() {
    let e = env(true, false).await;
    let ok = call(
        &e.app,
        "ai.suggestFocusImport",
        json!({"csv": format!("Address,Keyword\n{BASE}/a/,Wanderschuhe leicht\n")}),
    )
    .await
    .unwrap();
    assert_eq!(ok["imported"], json!(1));
    // Übernommene Fokus-Begriffe stehen als Element `focus` in `ai_suggestions` (os-store `replace_focus`).
    fn focus(path: &std::path::Path) -> Vec<(i64, String)> {
        let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
        let mut stmt = f
            .conn()
            .prepare(
                "SELECT url_id, value FROM ai_suggestions WHERE element = 'focus' ORDER BY url_id",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    }
    let before = focus(&e.path);
    assert_eq!(
        before,
        vec![(id_of("/a/"), "Wanderschuhe leicht".to_string())],
        "übernommen"
    );
    for csv in [
        "keine CSV-Datei\nnur Text\n".to_string(),
        format!("{BASE}/fehlt/,Unbekannt\n"),
    ] {
        let err = call(&e.app, "ai.suggestFocusImport", json!({"csv": csv}))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
        assert_eq!(err.message_key, "err-suggest-focus");
        assert_eq!(focus(&e.path), before, "bisherige Fokus-Begriffe bleiben");
    }
}
