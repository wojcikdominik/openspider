//! acceptance: independent – Schalter „KI“ ab Release 1.1 (05 UI-004, Nachtrag 01.12.2026, Klärung K4-19, und Nachtrag
//! SCHALTER-N1/N2) in Modell und App-Schicht, allein aus der Spec abgeleitet.
//!
//! Soll laut Spec:
//! - Standard **an** bei neuer Installation (leerer Einstellungsordner) und bei einer Einstellungsdatei, die den Schalter nie
//!   gespeichert hat (1.0.x); eine gespeicherte Einstellung „aus“ bleibt aus. Der interne Name der Einstellung bleibt.
//! - Unlesbare `settings.toml` bzw. nur `settings.toml.broken` → Schalter aus, bis eine lesbare Datei den Wert nennt; alle
//!   übrigen Einstellungen gelten mit ihren Standardwerten.
//! - Mit Schalter an sind die vier KI-Tabs (AI, AI Decisions, AI Suggestions, AI Search) sichtbar, mit „aus“ keiner.
//!
//! Die App wird wie eine Installation gestartet (`AppConfig::with_setting_ai_default`: ohne die Testumgebung „aus“ des
//! Konstruktors `AppConfig::new`); der Produktionsweg `AppConfig::from_env` steht in `acceptance_k4_19_from_env.rs`.
//! Geheimnisse liegen nur im Arbeitsspeicher, der Einstellungsordner ist ein eigenes Temp-Verzeichnis.

use std::path::{Path, PathBuf};

use os_app::{App, AppConfig, CallCtx};
use os_model::settings::AppSettings;
use serde_json::{json, Value};

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS: [&str; 3] = ["AI Decisions", "AI Suggestions", "AI Search"];

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn fixture(name: &str) -> PathBuf {
    repo("tests/fixtures/ai/k4-19-acceptance").join(name)
}

/// App wie eine Installation mit Einstellungsordner `home` (Schlüssel nur im Arbeitsspeicher).
fn app(home: &Path) -> App {
    App::new(AppConfig::new(home).with_setting_ai_default()).expect("App startet")
}

async fn call(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(CallCtx::for_window("main"), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

async fn settings(app: &App) -> Value {
    call(app, "settings.get", Value::Null).await
}

async fn switch_of(app: &App) -> bool {
    settings(app).await["aiApp"]["previewEnabled"]
        .as_bool()
        .expect("aiApp.previewEnabled in settings.get")
}

async fn ai_tabs(app: &App) -> Vec<String> {
    call(app, "catalog.tabs", Value::Null)
        .await
        .as_array()
        .expect("Liste der Tabs")
        .iter()
        .filter_map(|t| t["id"].as_str())
        .filter(|id| AI_TABS.contains(id))
        .map(str::to_string)
        .collect()
}

async fn set(app: &App, patch: Value) {
    call(app, "settings.set", json!({ "patch": patch })).await;
}

fn settings_file(home: &Path) -> PathBuf {
    home.join("settings.toml")
}

fn broken_file(home: &Path) -> PathBuf {
    home.join("settings.toml.broken")
}

/// Wert des Schalters, wie ihn die gespeicherte Datei nennt (`None` = nicht genannt).
fn stored_switch(home: &Path) -> Option<bool> {
    let text = std::fs::read_to_string(settings_file(home)).ok()?;
    if !text
        .lines()
        .any(|l| l.trim_start().starts_with("preview_enabled"))
    {
        return None;
    }
    let parsed = AppSettings::from_toml_str(&text).expect("gespeicherte settings.toml lesbar");
    Some(parsed.ai_app.preview_enabled)
}

// spec: UI-004 [M4]
// acceptance: independent
// Neue Installation: leerer Einstellungsordner → Modell und App melden „an“, alle vier KI-Tabs sind im Katalog; der
// KI-Abschnitt der Einstellungen entspricht den Standardwerten (Fixture `ai-app-default.json`, auch Grundlage des
// Oberflächentests `acceptance-k4-19.test.tsx`). Nach einem Neustart der App-Schicht bleibt es so.
#[tokio::test]
async fn a_new_installation_has_the_switch_on_and_shows_the_four_ai_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();

    let model = AppSettings::load(&home).unwrap();
    assert!(model.ai_app.preview_enabled, "Modell: leerer Ordner → an");
    assert!(AppSettings::default().ai_app.preview_enabled);

    let first = app(&home);
    assert!(switch_of(&first).await, "settings.get: leerer Ordner → an");
    let mut tabs = ai_tabs(&first).await;
    tabs.sort();
    let mut want: Vec<String> = AI_TABS.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(tabs, want, "alle vier KI-Tabs im Katalog");
    let expected: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("ai-app-default.json")).unwrap())
            .unwrap();
    assert_eq!(
        settings(&first).await["aiApp"],
        expected,
        "KI-Abschnitt von settings.get mit Standardwerten"
    );
    drop(first);

    let again = app(&home);
    assert!(switch_of(&again).await, "nach Neustart weiter an");
    assert_eq!(ai_tabs(&again).await.len(), 3); // K4-106: drei KI-Tabs (vorher 4)
}

// spec: UI-004 [M4]
// acceptance: independent
// Aktualisierung von 1.0.4: `settings.toml` mit eigenen Werten, aber ohne `[ai_app]` → Schalter an; die übrigen Werte
// bleiben erhalten – beim Laden, nach dem Speichern einer anderen Einstellung und nach einem Neustart.
#[tokio::test]
async fn a_settings_file_from_1_0_x_without_the_key_turns_the_switch_on_and_keeps_other_values() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let legacy = std::fs::read_to_string(fixture("settings-1.0.4.toml")).unwrap();
    assert!(
        !legacy.contains("ai_app") && !legacy.contains("preview_enabled"),
        "Fixture ohne Schalter"
    );
    std::fs::write(settings_file(&home), &legacy).unwrap();

    let model = AppSettings::load(&home).unwrap();
    assert!(model.ai_app.preview_enabled, "Modell: 1.0.x-Datei → an");
    assert_eq!(model.general.language, os_model::UiLanguage::De);
    assert_eq!(model.appearance.zoom_pct, 110);
    assert_eq!(model.network.proxy.host, "proxy.example.test");
    assert_eq!(model.retention.custom_days, 45);

    let check_values = |s: &Value| {
        assert_eq!(s["general"]["language"], json!("de"), "{s}");
        assert_eq!(s["general"]["notifications"], json!(false), "{s}");
        assert_eq!(s["appearance"]["theme"], json!("dark"), "{s}");
        assert_eq!(s["appearance"]["accent"], json!("#3366cc"), "{s}");
        assert_eq!(s["appearance"]["zoomPct"], json!(110), "{s}");
        assert_eq!(s["appearance"]["liveIntervalMs"], json!(1000), "{s}");
        assert_eq!(
            s["storage"]["performanceProfile"],
            json!("min_memory"),
            "{s}"
        );
        assert_eq!(s["storage"]["ramLimitGb"], json!(6.5), "{s}");
        assert_eq!(s["retention"]["policy"], json!("custom"), "{s}");
        assert_eq!(s["retention"]["keepLast"], json!(12), "{s}");
        assert_eq!(s["export"]["format"], json!("xlsx"), "{s}");
        assert_eq!(s["export"]["directory"], json!("Kundenexporte"), "{s}");
        assert_eq!(s["network"]["proxy"]["mode"], json!("manual"), "{s}");
        assert_eq!(s["network"]["proxy"]["port"], json!(1080), "{s}");
        assert_eq!(
            s["network"]["proxy"]["bypass"],
            json!(["localhost", "intranet.example.test"]),
            "{s}"
        );
        assert_eq!(
            s["accounts"]["notifyTo"],
            json!(["seo@example.test"]),
            "{s}"
        );
        assert_eq!(s["mcp"]["autostart"], json!(true), "{s}");
        assert_eq!(s["updates"]["check"], json!(false), "{s}");
        assert_eq!(s["updates"]["channel"], json!("stable"), "{s}");
        assert_eq!(s["logging"]["level"], json!("debug"), "{s}");
        assert_eq!(s["crashReports"]["prompt"], json!(false), "{s}");
    };

    let first = app(&home);
    assert!(switch_of(&first).await, "App: 1.0.x-Datei → an");
    assert_eq!(ai_tabs(&first).await.len(), 3); // K4-106: drei KI-Tabs (vorher 4)
    check_values(&settings(&first).await);
    // Eine andere Einstellung speichern: übrige Werte und der Schalter bleiben.
    set(&first, json!({ "appearance": { "zebra": true } })).await;
    assert!(switch_of(&first).await);
    check_values(&settings(&first).await);
    drop(first);

    let again = app(&home);
    assert!(switch_of(&again).await, "nach Speichern und Neustart an");
    check_values(&settings(&again).await);
    assert_eq!(settings(&again).await["appearance"]["zebra"], json!(true));
    let reloaded = AppSettings::load(&home).unwrap();
    assert!(reloaded.ai_app.preview_enabled);
    assert_eq!(reloaded.general.language, os_model::UiLanguage::De);
    assert_eq!(reloaded.network.proxy.username.as_deref(), Some("crawler"));
}

// spec: UI-004 [M4]
// acceptance: independent
// Gespeichertes „aus“ bleibt aus: über `settings.set` ausgeschaltet → kein KI-Tab; nach Neustart, nach dem Speichern
// einer anderen Einstellung und nach einem weiteren Neustart weiter aus. Der Name der Einstellung in der Datei bleibt
// `[ai_app] preview_enabled`; eine von Hand geschriebene Datei mit diesem Wert gilt ebenso.
#[tokio::test]
async fn a_stored_off_stays_off_across_load_save_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();

    let first = app(&home);
    assert!(switch_of(&first).await);
    set(&first, json!({ "aiApp": { "previewEnabled": false } })).await;
    assert!(!switch_of(&first).await);
    assert!(ai_tabs(&first).await.is_empty(), "aus → keine KI-Tabs");
    assert_eq!(
        stored_switch(&home),
        Some(false),
        "Datei nennt `preview_enabled = false`"
    );
    drop(first);

    let second = app(&home);
    assert!(!switch_of(&second).await, "nach Neustart aus");
    assert!(ai_tabs(&second).await.is_empty());
    set(&second, json!({ "general": { "language": "en" } })).await;
    assert!(
        !switch_of(&second).await,
        "nach Speichern einer anderen Einstellung aus"
    );
    drop(second);

    let third = app(&home);
    assert!(!switch_of(&third).await, "nach erneutem Neustart aus");
    assert!(ai_tabs(&third).await.is_empty());
    assert_eq!(settings(&third).await["general"]["language"], json!("en"));
    assert!(!AppSettings::load(&home).unwrap().ai_app.preview_enabled);
    drop(third);

    // Von Hand: 1.0.x-Datei plus ausdrücklich „aus“ unter dem internen Namen.
    let other = dir.path().join("hand");
    std::fs::create_dir_all(&other).unwrap();
    let mut text = std::fs::read_to_string(fixture("settings-1.0.4.toml")).unwrap();
    text.push_str("\n[ai_app]\npreview_enabled = false\n");
    std::fs::write(settings_file(&other), text).unwrap();
    assert!(!AppSettings::load(&other).unwrap().ai_app.preview_enabled);
    let hand = app(&other);
    assert!(!switch_of(&hand).await);
    assert!(ai_tabs(&hand).await.is_empty());
    assert_eq!(settings(&hand).await["general"]["language"], json!("de"));
}

// spec: UI-004 [M4]
// acceptance: independent
// SCHALTER-N1: unlesbare `settings.toml` (kein gültiges TOML) → Schalter aus, keine KI-Tabs, übrige Einstellungen mit
// Standardwerten. Gilt auch, wenn die vorher gespeicherte Wahl „an“ war (die Datei nannte vor der Beschädigung „an“).
#[tokio::test]
async fn an_unreadable_settings_file_turns_the_switch_off() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        settings_file(&home),
        "[general]\nlanguage = \"de\"\n[ai_app]\npreview_enabled = true\n[appearance\nzoom_pct = = 110\n",
    )
    .unwrap();
    assert!(
        AppSettings::load(&home).is_err()
            || !AppSettings::load(&home).unwrap().ai_app.preview_enabled,
        "Modell: unlesbare Datei liefert keinen eingeschalteten Schalter"
    );

    let first = app(&home);
    assert!(!switch_of(&first).await, "unlesbare Datei → aus");
    assert!(
        ai_tabs(&first).await.is_empty(),
        "unlesbare Datei → keine KI-Tabs"
    );
    let s = settings(&first).await;
    assert_eq!(
        s["general"]["language"],
        json!("system"),
        "übrige Werte Standard: {s}"
    );
    assert_eq!(s["appearance"]["zoomPct"], json!(100), "{s}");
    drop(first);

    // Neustart: die Wahl bleibt unbekannt (Datei beiseitegelegt oder weiter unlesbar) → aus.
    let again = app(&home);
    assert!(!switch_of(&again).await, "nach Neustart weiter aus");
    assert!(ai_tabs(&again).await.is_empty());
}

// spec: UI-004 [M4]
// acceptance: independent
// SCHALTER-N1: `settings.toml` ohne Leserecht (Unix) → Schalter aus.
#[cfg(unix)]
#[tokio::test]
async fn a_settings_file_without_read_permission_turns_the_switch_off() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(settings_file(&home), "[ai_app]\npreview_enabled = true\n").unwrap();
    std::fs::set_permissions(settings_file(&home), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_to_string(settings_file(&home)).is_ok() {
        // Als root lesbar – der Fall lässt sich hier nicht herstellen.
        eprintln!("übersprungen: Datei trotz Modus 000 lesbar");
        return;
    }
    let first = app(&home);
    let on = switch_of(&first).await;
    let tabs = ai_tabs(&first).await;
    drop(first);
    let _ = std::fs::set_permissions(settings_file(&home), std::fs::Permissions::from_mode(0o644));
    assert!(!on, "nicht lesbare Datei → aus");
    assert!(tabs.is_empty(), "nicht lesbare Datei → keine KI-Tabs");
}

// spec: UI-004 [M4]
// acceptance: independent
// SCHALTER-N2: nur `settings.toml.broken` vorhanden → aus (Modell und App); danach eingeschaltet und gespeichert → an,
// auch nach Neustart; die gespeicherte Datei nennt den Wert.
#[tokio::test]
async fn only_a_broken_file_aside_keeps_the_switch_off_until_a_value_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(broken_file(&home), "[ai_app]\npreview_enabled = true\n[[[").unwrap();
    assert!(!settings_file(&home).exists());

    assert!(
        !AppSettings::load(&home).unwrap().ai_app.preview_enabled,
        "Modell: nur .broken → aus"
    );
    let first = app(&home);
    assert!(!switch_of(&first).await, "App: nur .broken → aus");
    assert!(ai_tabs(&first).await.is_empty());
    drop(first);

    let second = app(&home);
    assert!(!switch_of(&second).await, "Neustart mit nur .broken → aus");
    set(&second, json!({ "aiApp": { "previewEnabled": true } })).await;
    assert!(switch_of(&second).await, "gespeicherter Wert gilt");
    assert_eq!(ai_tabs(&second).await.len(), 3); // K4-106: drei KI-Tabs (vorher 4)
    assert_eq!(
        stored_switch(&home),
        Some(true),
        "lesbare Datei nennt den Wert"
    );
    drop(second);

    let third = app(&home);
    assert!(
        switch_of(&third).await,
        "nach Neustart gilt der gespeicherte Wert"
    );
    assert_eq!(ai_tabs(&third).await.len(), 3); // K4-106: drei KI-Tabs (vorher 4)
    assert!(AppSettings::load(&home).unwrap().ai_app.preview_enabled);
}

// spec: UI-004 [M4]
// acceptance: independent
// SCHALTER-N1/N2, zweiter Teil des Kriteriums: nach einer unlesbaren Datei eine andere Einstellung speichern → es entsteht
// eine lesbare Datei; ab dann gilt der Wert, den sie für den Schalter nennt (App und Modell gleich, auch nach Neustart).
// Welcher Wert das ist, legt die Spec nicht fest (siehe Bericht, Unklarheiten); geprüft wird die Übereinstimmung.
#[tokio::test]
async fn after_saving_another_setting_the_readable_file_decides() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(settings_file(&home), "das ist = kein [toml").unwrap();
    let first = app(&home);
    assert!(!switch_of(&first).await);
    set(&first, json!({ "general": { "language": "en" } })).await;
    drop(first);

    let named = stored_switch(&home);
    assert!(named.is_some(), "die gespeicherte Datei nennt den Schalter");
    let again = app(&home);
    assert_eq!(Some(switch_of(&again).await), named, "App folgt der Datei");
    assert_eq!(
        Some(AppSettings::load(&home).unwrap().ai_app.preview_enabled),
        named,
        "Modell (CLI/MCP-Weg) folgt der Datei"
    );
    assert_eq!(settings(&again).await["general"]["language"], json!("en"));
    // Eine wieder lesbare Datei, die „an“ nennt, gilt.
    drop(again);
    std::fs::write(settings_file(&home), "[ai_app]\npreview_enabled = true\n").unwrap();
    let on = app(&home);
    assert!(switch_of(&on).await, "lesbare Datei mit „an“ → an");
    assert_eq!(ai_tabs(&on).await.len(), 3); // K4-106: drei KI-Tabs (vorher 4)
}
