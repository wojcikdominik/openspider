//! Befund A4-07 der Nutzer-Abnahme 1.1 (08 AI-018, AI-031 Nachtrag K4-63): Der Dialog „Datenfluss bestätigen“ muss für
//! aktivierte **Systemfragen** und für Kopien von Systemfragen (Objektform von `inputs`) genau die Feldmenge anfragen,
//! die der KI-Lauf als Einwilligungsschlüssel prüft. Weg wie in der App, ohne `register_flow_source` und ohne direktes
//! Schreiben ins Gate: `ai.questionsActivate` / `ai.questionsCopy` → `ai.consentStatus` → `ai.consentGrant` →
//! `ai.decisionsRun` gegen den ai-mock. Fixtures: eingebettete Systembibliothek (`resources/ai/questions/library`, über
//! `library::bundled`) und die KI-Fixture-Site `tests/fixtures/ai/site`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::path::Path;

use os_ai::decisions::format::QuestionDef;
use os_app::App;
use serde_json::{json, Value};

#[path = "ai_run_support.rs"]
mod run_support;
use run_support::*;

async fn ok(app: &App, name: &str, args: Value) -> Value {
    call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn system(id: &str) -> QuestionDef {
    os_ai::decisions::library::bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == id)
        .unwrap_or_else(|| panic!("Systemfrage {id} fehlt"))
}

/// Feldkennungen einer Frage, wie der Lauf sie als Einwilligungsschlüssel prüft (`QuestionDef::field_set`).
fn field_ids(def: &QuestionDef) -> Vec<String> {
    def.field_set()
        .ids()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Gecrawlte KI-Fixture-Site ohne aktive Fragen, in der App geöffnet (Schalter an, OpenAI auf den Mock, ohne
/// Kostenbestätigung, ohne Einwilligung); `questions` stehen als Profileinträge in `ai.questions` (nicht aktiv).
async fn opened(dir: &Path, mock: &Mock, questions: Vec<Value>) -> (App, std::path::PathBuf) {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.ai.questions = questions;
    cfg.extraction.store_html = true;
    cfg.extraction.structured_data.json_ld = true;
    let path = crawled(dir, &cfg).await;
    let app = app_with(&dir.join("home"), mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    (app, path)
}

async fn activate(app: &App, id: &str) {
    let r = ok(
        app,
        "ai.questionsActivate",
        json!({"id": id, "active": true}),
    )
    .await;
    assert_eq!(r["ok"], json!(true), "{r}");
}

/// Offene Anfragen des Dialogs „Datenfluss bestätigen“ (`requests[].row.key`).
async fn requests(app: &App) -> Vec<Value> {
    let view = ok(app, "ai.consentStatus", Value::Null).await;
    view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["row"]["key"].clone())
        .collect()
}

/// Einwilligung wie der Dialog: genau die gezeigten Schlüssel über `ai.consentGrant`.
async fn grant_shown(app: &App, keys: &[Value]) -> Value {
    ok(app, "ai.consentGrant", json!({ "grant": keys })).await
}

/// Lauf „KI-Analyse starten“ mit erteilter Kostenbestätigung; Statuszählung der Frage danach.
async fn run(app: &App, path: &Path, def: &QuestionDef) -> std::collections::BTreeMap<String, u64> {
    let op = ok(
        app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await;
    let status = wait_op(app, &op).await;
    assert_eq!(status.state, os_app::dto::OpState::Done, "{status:?}");
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), &def.id, &def.version.to_string()).unwrap()
}

// spec: AI-018 [M4]
// A4-07: Systemfrage `page-type` aktivieren (nur die `id` im Profil, K4-63) → `ai.consentStatus` liefert genau eine
// offene Anfrage für (openai, decision) mit der Feldmenge der mitgelieferten Frage; nach `ai.consentGrant` keine offene
// Anfrage mehr, und „KI-Analyse starten“ sendet an `/v1/decisions`, statt die Einträge auf `Pending (consent)` zu lassen.
#[tokio::test]
async fn activated_system_question_asks_for_consent_and_runs_after_grant() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, path) = opened(dir.path(), &mock, Vec::new()).await;
    activate(&app, "page-type").await;
    let def = system("page-type");

    let shown = requests(&app).await;
    assert_eq!(
        shown.len(),
        1,
        "genau eine offene Anfrage (Systemfrage page-type): {shown:?}"
    );
    assert_eq!(shown[0]["task"], json!("decision"));
    assert_eq!(shown[0]["provider"], json!("openai"));
    assert_eq!(shown[0]["fields"], json!(field_ids(&def)));

    let after = grant_shown(&app, &shown).await;
    assert_eq!(after["requests"], json!([]), "nach der Einwilligung offen");
    let row = after["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"]["task"] == json!("decision"))
        .expect("Zeile decision in der Übersicht „KI-Datenfluss“");
    assert_eq!(row["consentGiven"], json!(true));

    let counts = run(&app, &path, &def).await;
    assert_eq!(
        counts.get("Pending (consent)"),
        None,
        "kein Eintrag wartet auf Einwilligung: {counts:?}"
    );
    assert!(
        mock.decisions() > 0,
        "Mock-Log ohne /v1/decisions: {:?}",
        mock.log()
    );
}

// spec: AI-018 [M4]
// A4-07, Gegenprobe: Kopie einer Systemfrage (`ai.questionsCopy`, Profileintrag mit `inputs` in Objektform, z. B.
// `{"field": "page_text", "max_chars": 3000}`) aktivieren → die Anfrage enthält `page_text` und die volle Feldmenge der
// Frage; nach der Einwilligung bleibt im Lauf kein Eintrag `Pending (consent)`.
#[tokio::test]
async fn copy_of_system_question_with_object_inputs_asks_for_page_text() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, path) = opened(dir.path(), &mock, Vec::new()).await;
    let r = ok(
        &app,
        "ai.questionsCopy",
        json!({"id": "title-matches-content"}),
    )
    .await;
    assert_eq!(r["ok"], json!(true), "{r}");
    let copy_id = r["id"].as_str().unwrap().to_string();
    let ai = ok(&app, "config.get", Value::Null).await["config"]["ai"].clone();
    let entry = ai["questions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["id"] == json!(copy_id))
        .cloned()
        .expect("Kopie im Profil");
    assert!(
        entry["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["field"] == json!("page_text")),
        "Vorbedingung: page_text in Objektform: {entry}"
    );
    activate(&app, &copy_id).await;
    let mut def = system("title-matches-content");
    def.id = copy_id;

    let shown = requests(&app).await;
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0]["task"], json!("decision"));
    assert!(
        shown[0]["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("page_text")),
        "Anfrage ohne page_text: {shown:?}"
    );
    assert_eq!(shown[0]["fields"], json!(field_ids(&def)));

    let after = grant_shown(&app, &shown).await;
    assert_eq!(after["requests"], json!([]));
    let counts = run(&app, &path, &def).await;
    assert_eq!(counts.get("Pending (consent)"), None, "{counts:?}");
    assert!(mock.decisions() > 0, "{:?}", mock.log());
}

// spec: AI-018 [M4]
// A4-07, überdeckte Frage (AI-031, Nachtrag K4-63): Ein Profileintrag mit der `id` der Systemfrage `soft-404`, aber
// kleinerer Feldmenge, wird im Lauf nicht verwendet; die Einwilligung fragt deshalb die Feldmenge der Systemfrage an.
#[tokio::test]
async fn shadowed_profile_entry_asks_for_the_system_question_fields() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let def = system("soft-404");
    let mut entry = serde_json::to_value(&def).unwrap();
    entry["inputs"] = json!(["url"]);
    let (app, _path) = opened(dir.path(), &mock, vec![entry]).await;
    activate(&app, "soft-404").await;

    let shown = requests(&app).await;
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0]["fields"], json!(field_ids(&def)));
}
