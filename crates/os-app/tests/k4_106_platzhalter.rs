//! K4-106 (05 UI-004, Nachtrag 01.12.2026): In Release 1.1 keine Platzhalter – Modellwahl und Teilbudgets der
//! Konfigurationsseite „KI“ zeigen nur Aufgaben mit Funktion in 1.1; gespeicherte Werte anderer Aufgaben bleiben.
//! Fixture: `tests/fixtures/ai/k4-106/profile-hidden-tasks.osconfig`.
use std::path::{Path, PathBuf};

use os_app::{App, AppConfig, CallCtx};
use os_model::CrawlConfig;
use serde_json::{json, Value};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/k4-106/profile-hidden-tasks.osconfig")
}

async fn call(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(CallCtx::for_window("main"), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Aufgaben, die die Oberfläche in Modellwahl und Teilbudgets zeigt (`offered`); dazu die Zahl aller Zeilen.
fn task_ids(view: &Value) -> (Vec<String>, usize) {
    let rows = view["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("tasks fehlt: {view}"));
    let offered = rows
        .iter()
        .filter(|r| r["offered"] == json!(true))
        .map(|r| r["task"].as_str().unwrap().to_string())
        .collect();
    (offered, rows.len())
}

// spec: UI-004 [M4]
// spec: AI-011
// spec: AI-013
// Nachtrag K4-106, drittes Kriterium: Mit dem Profil aus der Fixture (Werte für `embedding`, `suggest-h1`,
// `audit-summary`) als Standardprofil markieren `ai.settingsGet` und `ai.settingsSet { ai }` genau die elf Aufgaben mit
// Funktion (seit 1.2 auch Bildfragen, H1, Alt-Text, Redirect-Mapping, Linkvorschläge, „Frag den Crawl“, Maßnahmenplan und Embeddings) als angeboten (`offered`; nur sie zeigen Modellwahl und Teilbudgets); das Profil wird unverändert
// gelesen und geschrieben.
#[tokio::test]
async fn model_choice_and_task_budgets_show_only_built_tasks_and_keep_other_values() {
    let text = std::fs::read_to_string(fixture()).unwrap();
    let loaded = CrawlConfig::load_str(&text).unwrap().config;
    for task in ["embedding", "suggest-h1", "audit-summary", "decision"] {
        assert!(loaded.ai.tasks.contains_key(task), "{task}");
    }
    let rewritten = CrawlConfig::load_str(&loaded.to_osconfig_string().unwrap())
        .unwrap()
        .config;
    assert_eq!(
        rewritten, loaded,
        "Profil unverändert gelesen und geschrieben"
    );
    assert_eq!(rewritten.ai.tasks["embedding"].max_input_chars, Some(1234));
    assert_eq!(
        rewritten.ai.budget.tasks["ai"]["embedding"],
        os_model::budget::MicroUsd(250_000)
    );

    let dir = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(dir.path()).with_setting_ai_default()).unwrap();
    loaded.save_default(&app.config().paths.settings).unwrap();
    let want = [
        "decision",
        "decision-vision",
        "suggest-title",
        "suggest-meta",
        "suggest-h1",
        "suggest-alt",
        "redirect-confirm",
        "link-anchor",
        "ask-sql",
        "audit-summary",
        "embedding",
    ];
    let view = call(&app, "ai.settingsGet", Value::Null).await;
    // Alle zwölf Zeilen werden weiter berechnet und geprüft; angeboten sind die Aufgaben mit Funktion.
    assert_eq!(task_ids(&view), (want.map(String::from).to_vec(), 12));
    let rows = call(
        &app,
        "ai.settingsSet",
        json!({ "ai": serde_json::to_value(&loaded.ai).unwrap() }),
    )
    .await;
    assert_eq!(task_ids(&rows), (want.map(String::from).to_vec(), 12));
    let stored = CrawlConfig::load_default(&app.config().paths.settings)
        .unwrap()
        .config;
    assert_eq!(stored, loaded, "Lesen schreibt das Profil nicht um");
}
