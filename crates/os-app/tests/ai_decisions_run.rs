//! M4-D02b: Laufsteuerung über `ai.decisionsRun` gegen den ai-mock (Schlüssel nur erfunden, kein Schlüsselbund) –
//! Auswahl der Einträge (`selection`: „Fehlgeschlagene erneut anfragen“, „Budget erhöhen und fortsetzen“, „Refusals erneut
//! versuchen“), Modell nur für den Lauf („Refusals mit anderem Modell erneut versuchen“), Voranschlag (`ai.costEstimate`)
//! über dieselben Einträge wie der Lauf (AI-012), „Stoppen“ über `crawl.stop`, während nur noch ein KI-Lauf auf dem
//! abgeschlossenen Crawl läuft. Eigene kleine Site im temporären Verzeichnis (Szenario-Marker des ai-mock im Seitentext).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_app::dto::OpState;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const RESPONSES: &str = "/openai/v1/responses";

/// Seiten der eigenen Site: Pfad, Titel, Text (Marker des ai-mock im Text).
const PAGES: [(&str, &str, &str); 6] = [
    ("/", "Start", "Willkommen auf der Testseite."),
    ("/a", "Seite A", "Wanderschuhe für Damen."),
    ("/b", "Seite B", "Rucksäcke im Vergleich."),
    ("/c", "Seite C", "Zelte für zwei Personen."),
    ("/refuse", "Seite R", "Inhalt MOCK-SCENARIO:refusal"),
    ("/broken", "Seite X", "Inhalt MOCK-SCENARIO:context-length"),
];

fn site_dir(root: &Path) -> PathBuf {
    let dir = root.join("d02b-site");
    std::fs::create_dir_all(&dir).unwrap();
    let links: String = PAGES
        .iter()
        .map(|(p, t, _)| format!("<a href=\"{p}\">{t}</a> "))
        .collect();
    let mut toml = String::new();
    for (path, title, text) in PAGES {
        let body = format!(
            "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{title}</title></head><body><nav>{links}</nav><main><h1>{title}</h1><p>{text}</p></main></body></html>"
        );
        toml.push_str(&format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"{path}\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = {}\n\n",
            toml_string(&body)
        ));
    }
    std::fs::write(dir.join("scenario.toml"), toml).unwrap();
    dir
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn title_only() -> Value {
    question("tests/fixtures/ai/run/questions/title-only.question.json")
}

/// Crawl der eigenen Site (6 Seiten, `Completed`), App mit Schalter an und OpenAI auf dem Mock, Datei geöffnet,
/// Einwilligung erteilt. Aktive Fragen: Seitentyp (`t-page-type`, mit Seitentext) und `title-only` (nur URL und Titel).
async fn setup() -> (tempfile::TempDir, Mock, os_app::App, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    let questions = [page_type(), title_only()];
    with_questions(&mut cfg, &questions);
    let fx = os_engine::testing::crawl_dir_with(
        &site_dir(dir.path()),
        "http://ai.test/",
        cfg,
        os_engine::testing::test_deps(),
    )
    .await;
    let path = dir.path().join("crawl.ospider");
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    grant(&app, &questions);
    (dir, mock, app, path)
}

fn status_counts(path: &Path, id: &str) -> std::collections::BTreeMap<String, u64> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), id, "1.0.0").unwrap()
}

fn n(path: &Path, id: &str, status: &str) -> u64 {
    status_counts(path, id).get(status).copied().unwrap_or(0)
}

fn errors(path: &Path, id: &str) -> u64 {
    status_counts(path, id)
        .iter()
        .filter(|(s, _)| s.starts_with("Error: "))
        .map(|(_, c)| c)
        .sum()
}

fn posts(mock: &Mock, path: &str) -> usize {
    mock.log().iter().filter(|r| r.path == path).count()
}

/// `ai.decisionsRun` mit `args` (plus `confirmed`) bis zum Ende der Operation.
async fn run(app: &os_app::App, args: Value) -> Value {
    let mut args = args;
    args["confirmed"] = json!(true);
    let op = call(app, "ai.decisionsRun", args).await.unwrap();
    let status = wait_op(app, &op).await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    serde_json::to_value(status.result).unwrap()
}

/// Einträge im Voranschlag (`ai.costEstimate`, Summe der Zeilen aller Abschnitte).
async fn estimated(app: &os_app::App, args: Value) -> u64 {
    let view = call(app, "ai.costEstimate", args).await.unwrap();
    view["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .map(|r| r["items"].as_u64().unwrap_or(0))
        .sum()
}

async fn spent(app: &os_app::App) -> u64 {
    call(app, "ai.costBudget", Value::Null).await.unwrap()["spentMicroUsd"]
        .as_u64()
        .unwrap()
}

async fn raise_budget(app: &os_app::App, crawl: u64) {
    call(
        app,
        "ai.settingsSet",
        json!({"raiseBudget": {"crawl": crawl, "unlimited": false, "areas": {}, "tasks": {}, "warning_percent": 80}}),
    )
    .await
    .unwrap();
}

/// Ausgangslage für die Auswahl-Tests: Seitentyp gelaufen (Erfolge, 1 `Refusal`, 1 `Error: 400 …`), danach `title-only`
/// mit erschöpftem Budget (nur `Budget exceeded`), Budget wieder erhöht. Liefert die Zahl der `Budget exceeded`.
async fn failed_and_budget_exceeded(app: &os_app::App, path: &Path) -> u64 {
    run(app, json!({"tasks": ["t-page-type"]})).await;
    assert_eq!(
        n(path, "t-page-type", "Refusal"),
        1,
        "{:?}",
        status_counts(path, "t-page-type")
    );
    assert_eq!(
        errors(path, "t-page-type"),
        1,
        "{:?}",
        status_counts(path, "t-page-type")
    );
    raise_budget(app, spent(app).await).await;
    run(app, json!({"tasks": ["title-only"]})).await;
    let exceeded = n(path, "title-only", "Budget exceeded");
    assert!(exceeded > 0, "{:?}", status_counts(path, "title-only"));
    raise_budget(app, 5_000_000).await;
    exceeded
}

// spec: AI-013 [M4]
// spec: AI-012 [M4]
// „Budget erhöhen und fortsetzen“ über die App: `ai.settingsSet {raiseBudget}` hebt die Grenze, `ai.decisionsRun` mit
// `selection = budgetExceeded` sendet nur die Einträge mit `Budget exceeded`; Fehler, Refusal und Erfolge werden nicht erneut
// angefragt. Der Voranschlag derselben Auswahl zählt genau diese Einträge und ändert sie nicht.
#[tokio::test]
async fn raise_budget_and_continue_sends_only_budget_exceeded() {
    let (_dir, mock, app, path) = setup().await;
    let exceeded = failed_and_budget_exceeded(&app, &path).await;
    let before = status_counts(&path, "t-page-type");
    let sent = posts(&mock, DECISIONS);
    let args = json!({"tasks": [], "selection": "budgetExceeded"});
    assert_eq!(estimated(&app, args.clone()).await, exceeded);
    assert_eq!(
        n(&path, "title-only", "Budget exceeded"),
        exceeded,
        "Voranschlag ändert nichts"
    );
    run(&app, args).await;
    assert_eq!(posts(&mock, DECISIONS) - sent, exceeded as usize);
    assert_eq!(n(&path, "title-only", "Budget exceeded"), 0);
    assert_eq!(
        status_counts(&path, "t-page-type"),
        before,
        "Fehler, Refusal, Erfolge unverändert"
    );
}

// spec: AI-020 [M4]
// spec: AI-012 [M4]
// Kontextmenü „KI → Fehlgeschlagene erneut anfragen“ über `selection = failed`: sendet nur Einträge mit `Error: …`,
// `Quota exceeded`, `Budget exceeded` (Mock-Zähler = deren Anzahl); Refusal und Erfolge bleiben. Voranschlag = Lauf.
#[tokio::test]
async fn retry_failed_sends_only_failed_entries() {
    let (_dir, mock, app, path) = setup().await;
    let exceeded = failed_and_budget_exceeded(&app, &path).await;
    let failed = exceeded + errors(&path, "t-page-type");
    let refusal_before = n(&path, "t-page-type", "Refusal");
    let success_before = n(&path, "t-page-type", "Success");
    let sent = posts(&mock, DECISIONS);
    let args = json!({"tasks": [], "selection": "failed"});
    assert_eq!(estimated(&app, args.clone()).await, failed);
    run(&app, args).await;
    assert_eq!(
        posts(&mock, DECISIONS) - sent,
        failed as usize,
        "Mock-Zähler = Zahl der fehlgeschlagenen"
    );
    assert_eq!(n(&path, "t-page-type", "Refusal"), refusal_before);
    assert_eq!(n(&path, "t-page-type", "Success"), success_before);
    assert_eq!(n(&path, "title-only", "Budget exceeded"), 0);
}

// spec: AI-015 [M4]
// spec: AI-038 [M4]
// „Refusals erneut versuchen“ (umgeht den Cache nur für Refusals): ein neuer Lauf sendet für den Refusal nichts, die Auswahl
// `refusals` genau 1 Request. „Refusals mit anderem Modell erneut versuchen“ (`model`): genau 1 Request an das gewählte Modell
// (Ersatzweg über `responses`), `<Q> Model`/`<Q> Source` des Eintrags zeigen den neuen Weg; das Profil bleibt unverändert.
#[tokio::test]
async fn retry_refusals_with_the_same_and_another_model() {
    let (_dir, mock, app, path) = setup().await;
    run(&app, json!({"tasks": ["t-page-type"]})).await;
    assert_eq!(n(&path, "t-page-type", "Refusal"), 1);
    let sent = posts(&mock, DECISIONS);
    run(&app, json!({"tasks": ["t-page-type"]})).await;
    assert_eq!(
        posts(&mock, DECISIONS),
        sent,
        "ohne die Aktion kein Request"
    );

    let same = json!({"tasks": [], "selection": "refusals"});
    assert_eq!(estimated(&app, same.clone()).await, 1);
    run(&app, same).await;
    assert_eq!(posts(&mock, DECISIONS) - sent, 1, "genau 1 Request");

    let model = json!({"provider": "openai", "model": "gpt-6-luna", "endpoint": "responses"});
    let other = json!({"tasks": [], "selection": "refusals", "model": model});
    assert_eq!(estimated(&app, other.clone()).await, 1);
    let responses = posts(&mock, RESPONSES);
    run(&app, other).await;
    assert_eq!(
        posts(&mock, RESPONSES) - responses,
        1,
        "genau 1 Request an das gewählte Modell"
    );
    assert_eq!(
        posts(&mock, DECISIONS) - sent,
        1,
        "kein weiterer Decisions-Request"
    );
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let rows =
        os_store::ai::answers::list_for_question(f.conn(), "t-page-type", Some("1.0.0")).unwrap();
    let refused = rows
        .iter()
        .find(|r| r.status == "Refusal")
        .expect("Refusal-Eintrag");
    assert_eq!(refused.model.as_deref(), Some("gpt-6-luna"));
    assert_ne!(
        refused.source.as_deref(),
        Some("decisions-api"),
        "neuer Weg: Ersatzweg"
    );
    let cfg = f.config().unwrap();
    assert!(
        cfg.ai
            .tasks
            .get("decision")
            .and_then(|t| t.model.as_ref())
            .is_none(),
        "Profil unverändert"
    );
}

// spec: AI-039 [M4]
// „Neu analysieren“ (Auslegung M4-D02b): Ergebnisse einer älteren Fragenversion bleiben, bis neu analysiert wird; der Lauf
// über die aktualisierte Frage (`tasks` = ihre Kennung, Auswahl offen) sendet genau die Einträge der neuen Version.
#[tokio::test]
async fn reanalyse_sends_the_entries_of_the_new_version_only() {
    let (_dir, mock, app, path) = setup().await;
    run(&app, json!({"tasks": ["title-only"]})).await;
    let first = n(&path, "title-only", "Success");
    assert!(first > 0);
    let sent = posts(&mock, DECISIONS);
    // Neue Version der Frage im Profil der Crawl-Datei (inhaltliche Änderung, AI-031).
    let mut q = title_only();
    q["version"] = json!("1.1.0");
    q["instructions"] = json!("Does the title describe the page? (revised)");
    let mut dto = call(&app, "config.get", Value::Null).await.unwrap();
    let questions = dto["config"]["ai"]["questions"].as_array_mut().unwrap();
    for entry in questions.iter_mut() {
        if entry["id"] == "title-only" {
            *entry = q.clone();
        }
    }
    call(&app, "config.set", dto).await.unwrap();
    assert_eq!(
        posts(&mock, DECISIONS),
        sent,
        "ohne Neu analysieren kein Request"
    );
    run(&app, json!({"tasks": ["title-only"]})).await;
    assert_eq!(posts(&mock, DECISIONS) - sent, first as usize);
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let new = os_store::ai::answers::status_counts(f.conn(), "title-only", "1.1.0").unwrap();
    assert_eq!(new.get("Success").copied().unwrap_or(0), first);
    let old = os_store::ai::answers::status_counts(f.conn(), "title-only", "1.0.0").unwrap();
    assert_eq!(
        old.get("Success").copied().unwrap_or(0),
        first,
        "alte Ergebnisse bleiben erhalten"
    );
}

// spec: AI-020 [M4]
// „Stoppen“, während nur noch ein KI-Lauf auf dem abgeschlossenen Crawl läuft (E14 (2)): `crawl.stop` erreicht den Lauf
// über die Laufsteuerung, obwohl keine Engine mehr läuft; der gehaltene Request wird nach der Freigabe übernommen, danach geht
// kein weiterer hinaus, die übrigen Einträge bleiben `Pending`, der Crawl bleibt `Completed`.
#[tokio::test]
async fn stop_reaches_an_ai_run_on_a_completed_crawl() {
    let (_dir, mock, app, path) = setup().await;
    let op = held_run(&app, &mock).await;
    call(&app, "crawl.stop", Value::Null)
        .await
        .expect("Stoppen ohne Engine");
    mock.release(1).await;
    let status = wait_op(&app, &op).await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    let result = serde_json::to_value(&status.result).unwrap();
    assert_eq!(result["end"], "Stopped", "{result}");
    assert_eq!(
        posts(&mock, DECISIONS),
        1,
        "kein weiterer Request nach dem Stoppen"
    );
    assert!(n(&path, "t-page-type", "Pending") + n(&path, "title-only", "Pending") > 0);
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(f.get_meta("state").unwrap().as_deref(), Some("Completed"));
}
