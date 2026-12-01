//! acceptance: independent – Schalter „KI“ ab 1.1 (05 UI-004, Nachtrag 01.12.2026, K4-19) über den Konstruktor der
//! ausgelieferten App (`AppConfig::from_env`), nicht über den Testkonstruktor.
//!
//! Dieses Testziel enthält genau einen Test: Er setzt `OPENSPIDER_HOME` (eigenes Temp-Verzeichnis als Einstellungsordner)
//! und `OPENSPIDER_SECRET_STORE=memory` (kein Schlüsselbund des Rechners) für den ganzen Prozess, bevor die App gebaut
//! wird. Soll laut Spec: leerer Ordner → an, 1.0.x-Datei ohne Schlüssel → an, gespeichertes „aus“ → aus.

use std::path::{Path, PathBuf};

use os_app::{App, AppConfig, CallCtx};
use serde_json::Value;

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS: [&str; 3] = ["AI Decisions", "AI Suggestions", "AI Search"];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/k4-19-acceptance")
        .join(name)
}

async fn state(home: &Path) -> (bool, usize) {
    let mut config = AppConfig::from_env();
    assert_eq!(
        config.paths.settings, home,
        "Einstellungsordner aus OPENSPIDER_HOME"
    );
    // Keine Update-Prüfung gegen das Netz aus dem Test (eigene Funktion, OUT-250; für den Schalter ohne Bedeutung).
    config.check_updates_on_startup = false;
    let app = App::new(config).expect("App startet");
    let get = app
        .dispatch(CallCtx::for_window("main"), "settings.get", Value::Null)
        .await
        .unwrap();
    let tabs = app
        .dispatch(CallCtx::for_window("main"), "catalog.tabs", Value::Null)
        .await
        .unwrap();
    let ai = tabs
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["id"].as_str().is_some_and(|id| AI_TABS.contains(&id)))
        .count();
    (get["aiApp"]["previewEnabled"].as_bool().unwrap(), ai)
}

// spec: UI-004 [M4]
// acceptance: independent
#[tokio::test]
async fn the_shipped_app_configuration_follows_the_default_and_the_stored_value() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("OPENSPIDER_HOME", &home);
    std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");

    assert_eq!(
        state(&home).await,
        (true, 3), // K4-106: drei KI-Tabs (vorher 4)
        "neue Installation → an, vier KI-Tabs"
    );

    std::fs::copy(fixture("settings-1.0.4.toml"), home.join("settings.toml")).unwrap();
    assert_eq!(
        state(&home).await,
        (true, 3), // K4-106: drei KI-Tabs (vorher 4)
        "1.0.x-Datei ohne Schlüssel → an"
    );

    let mut text = std::fs::read_to_string(fixture("settings-1.0.4.toml")).unwrap();
    text.push_str("\n[ai_app]\npreview_enabled = false\n");
    std::fs::write(home.join("settings.toml"), text).unwrap();
    assert_eq!(
        state(&home).await,
        (false, 0),
        "gespeichertes „aus“ → aus, keine KI-Tabs"
    );
}
