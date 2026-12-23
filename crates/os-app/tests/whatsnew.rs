//! OUT-257 „Neuigkeiten nach einem Update“, Kern: Entscheidung beim Desktop-Start gegen Profilverzeichnisse aus
//! `tests/fixtures/out-whatsnew`. Die laufende Version ist injiziert; kein Netz.
use std::path::{Path, PathBuf};

use os_app::update::whatsnew::on_startup;
use os_app::{App, AppConfig, CallCtx};
use os_model::settings::AppSettings;
use semver::Version;
use serde_json::{json, Value};

const CASES: &str = include_str!("../../../tests/fixtures/out-whatsnew/cases.json");

fn fixture(profile: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/out-whatsnew")
        .join(profile)
        .join("settings.toml")
}

/// Profile folder: `empty` stays empty, `management` holds only crawl management data, the others bring settings.
fn profile(name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    match name {
        "empty" => {}
        "management" => {
            let crawls = AppConfig::new(dir.path()).paths.crawls;
            std::fs::create_dir_all(&crawls).unwrap();
            std::fs::write(crawls.join(".registry.sqlite"), []).unwrap();
        }
        _ => {
            std::fs::copy(fixture(name), AppSettings::path_in(dir.path())).unwrap();
        }
    }
    dir
}

async fn info(app: &App) -> Value {
    app.dispatch(CallCtx::for_window("main"), "app.info", Value::Null)
        .await
        .unwrap()
}

/// What the desktop app does at a start of `current`.
fn start(dir: &Path, current: &str) -> App {
    let app = App::new(AppConfig::new(dir)).unwrap();
    on_startup(&app, &current.parse::<Version>().unwrap());
    app
}

fn stored(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(AppSettings::path_in(dir)).ok()?;
    AppSettings::from_toml_str(&text)
        .unwrap()
        .updates
        .last_started_version
}

// spec: OUT-257
#[tokio::test]
async fn every_profile_announces_or_stores_as_specified() {
    for case in serde_json::from_str::<Vec<Value>>(CASES).unwrap() {
        let dir = profile(case["profile"].as_str().unwrap());
        let app = start(dir.path(), case["current"].as_str().unwrap());
        let info = info(&app).await;
        let expected = if case["announce"].as_bool().unwrap() {
            json!({ "previous": case["previous"] })
        } else {
            Value::Null
        };
        // Without an announcement the field is absent, not null.
        assert_eq!(info.get("whatsNew").is_some(), case["announce"], "{case}");
        assert_eq!(info["whatsNew"], expected, "{case}");
        // An announced version is not stored before the dialog was shown.
        assert_eq!(
            stored(dir.path()).as_deref(),
            case["stored"].as_str(),
            "{case}"
        );
    }
}

// spec: OUT-257
// spec: OUT-255
#[tokio::test]
async fn a_version_is_announced_until_shown_and_then_never_again() {
    let dir = profile("beta3");
    // Ended before the dialog appeared: the next start announces again.
    drop(start(dir.path(), "1.0.0-beta.4"));
    let app = start(dir.path(), "1.0.0-beta.4");
    assert!(info(&app).await.get("whatsNew").is_some());

    // The frontend stores the shown version with the regular settings command.
    app.dispatch(
        CallCtx::for_window("main"),
        "settings.set",
        json!({"patch": {"updates": {"lastStartedVersion": "1.0.0-beta.4"}}}),
    )
    .await
    .unwrap();
    assert!(info(&app).await.get("whatsNew").is_none());
    assert!(!app.settings_snapshot().updates.check, "other values stay");
    drop(app);

    let again = start(dir.path(), "1.0.0-beta.4");
    assert!(info(&again).await.get("whatsNew").is_none());
    drop(again);
    let newer = start(dir.path(), "1.0.0-beta.5");
    assert_eq!(
        info(&newer).await["whatsNew"],
        json!({"previous": "1.0.0-beta.4"})
    );
}

// spec: OUT-257
#[tokio::test]
async fn first_installation_stays_silent_and_the_next_update_is_announced() {
    let dir = profile("empty");
    let app = start(dir.path(), "1.0.0-beta.4");
    assert!(info(&app).await.get("whatsNew").is_none());
    drop(app);
    let updated = start(dir.path(), "1.0.0-beta.10");
    assert_eq!(
        info(&updated).await["whatsNew"],
        json!({"previous": "1.0.0-beta.4"})
    );
}

// spec: OUT-257
// spec: OUT-250
#[tokio::test]
async fn only_the_desktop_start_announces_or_stores() {
    // Bridge and test apps (`AppConfig::new`) neither announce nor write.
    let dir = profile("transition");
    let app = App::new(AppConfig::new(dir.path())).unwrap();
    assert!(info(&app).await.get("whatsNew").is_none());
    drop(app);
    assert_eq!(stored(dir.path()), None);

    // The desktop start hook runs the decision although update checks are switched off in this profile (no request).
    let mut config = AppConfig::new(dir.path());
    config.check_updates_on_startup = true;
    let app = App::new(config).unwrap();
    assert_eq!(info(&app).await["whatsNew"], json!({"previous": null}));
}

// spec: OUT-257 (Nachtrag 22.12.2026)
#[tokio::test]
async fn after_a_fallback_to_an_older_version_the_next_update_announces_again() {
    let dir = profile("same");
    let older = start(dir.path(), "1.0.0-beta.3");
    assert!(info(&older).await.get("whatsNew").is_none());
    drop(older);
    assert_eq!(stored(dir.path()).as_deref(), Some("1.0.0-beta.3"));
    let again = start(dir.path(), "1.0.0-beta.4");
    assert_eq!(
        info(&again).await["whatsNew"],
        json!({"previous": "1.0.0-beta.3"})
    );
}
