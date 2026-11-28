//! M4-N01 C6 (08 AI-018, Nachtrag 26.11.2026, Befund B3-5 der Abnahme U01): Die Übersicht „KI-Datenfluss“ im
//! Einstellungsfenster zeigt die Konfiguration des zuletzt fokussierten Hauptfensters, ohne Hauptfenster die des
//! Standardprofils. Fixture: zwei Hauptfenster mit je einem Konfigurationsentwurf (`config.set`), Feldmengen über
//! `register_flow_source` (Title-Vorschläge im einen, Meta-Description-Vorschläge im anderen Fenster).

use std::sync::Arc;

use os_ai::catalog::TaskType;
use os_ai::policy::{FieldSet, InputField};
use os_app::commands::ai_consent::{note_main_focus, register_flow_source, TaskFields};
use os_app::dto::config::CrawlConfigDto;
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_model::CrawlConfig;
use serde_json::{json, Value};

async fn call(app: &App, window: &str, name: &str, args: Value) -> Value {
    app.dispatch(CallCtx::for_window(window), name, args)
        .await
        .unwrap_or_else(|e| panic!("{window} {name}: {e:?}"))
}

async fn set_draft(app: &App, window: &str, f: impl FnOnce(&mut CrawlConfig)) {
    let dto = call(app, window, "config.get", Value::Null).await;
    let mut cfg: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
    f(&mut cfg);
    let dto = serde_json::to_value(CrawlConfigDto {
        schema_version: cfg.schema_version,
        generator: cfg.generator.clone(),
        config: serde_json::to_value(&cfg).unwrap(),
    })
    .unwrap();
    call(app, window, "config.set", dto).await;
}

/// Aufgaben der Übersicht im Einstellungsfenster.
async fn settings_tasks(app: &App) -> Vec<String> {
    let view = call(app, "settings", "ai.consentStatus", Value::Null).await;
    let mut tasks: Vec<String> = view["rows"]
        .as_array()
        .unwrap_or_else(|| panic!("rows fehlt: {view}"))
        .iter()
        .filter_map(|r| r["key"]["task"].as_str().map(str::to_string))
        .collect();
    tasks.sort();
    tasks.dedup();
    tasks
}

fn flows(app: &App) {
    register_flow_source(
        app,
        Arc::new(|cfg: &CrawlConfig| {
            let fields = || FieldSet::new([InputField::Url, InputField::Title]);
            let mut out = Vec::new();
            if cfg.ai.suggestions.title {
                out.push(TaskFields {
                    task: TaskType::SuggestTitle,
                    fields: fields(),
                    max_chars: None,
                });
            }
            if cfg.ai.suggestions.meta {
                out.push(TaskFields {
                    task: TaskType::SuggestMeta,
                    fields: fields(),
                    max_chars: None,
                });
            }
            out
        }),
    );
}

// spec: AI-018 [M4]
// Zwei Hauptfenster mit unterschiedlichen aktiven Aufgaben: Die Übersicht zeigt die Aufgaben des zuletzt fokussierten
// Fensters; nach einem Fokuswechsel und erneutem Öffnen die des anderen. Ohne gemeldetes Hauptfenster: Standardprofil
// (hier ohne Aufgaben).
#[tokio::test]
async fn overview_in_the_settings_window_follows_the_last_focused_main_window() {
    let home = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(home.path())).unwrap();
    call(
        &app,
        "settings",
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
    )
    .await;
    flows(&app);
    set_draft(&app, "main", |c| c.ai.suggestions.title = true).await;
    set_draft(&app, "main-2", |c| c.ai.suggestions.meta = true).await;

    assert!(
        settings_tasks(&app).await.is_empty(),
        "ohne Hauptfenster: Standardprofil"
    );

    note_main_focus(&app, WindowId("main".into()));
    assert_eq!(settings_tasks(&app).await, ["suggest-title"]);

    note_main_focus(&app, WindowId("main-2".into()));
    // Das Einstellungsfenster selbst verdrängt das Hauptfenster nicht.
    note_main_focus(&app, WindowId("settings".into()));
    assert_eq!(settings_tasks(&app).await, ["suggest-meta"]);

    // Im Hauptfenster selbst gilt weiter dessen eigene Konfiguration.
    let own = call(&app, "main", "ai.consentStatus", Value::Null).await;
    assert!(own.to_string().contains("suggest-title"), "{own}");
    assert!(!own.to_string().contains("suggest-meta"), "{own}");
}
