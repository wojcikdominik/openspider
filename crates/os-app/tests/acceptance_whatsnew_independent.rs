#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
//! Unabhängige Abnahme „Neuigkeiten nach einem Update“ (Testagent; Grundlage allein die Spec OUT-257 mit OUT-255; Bericht,
//! Tests und Fixtures des Bauers nicht gelesen).
//! acceptance: independent
//!
//! Geprüft wird der Kern: wann der erste Start einer neueren Version angekündigt wird (`app.info`, Feld `whatsNew`) und
//! welche Version danach in `settings.toml` steht. Die laufende Version wird injiziert. Profile:
//! `tests/fixtures/out-whatsnew-acceptance/profiles/`. Den Dialog selbst prüfen die Vitest- und Playwright-Tests.

use std::path::{Path, PathBuf};

use os_app::update::whatsnew;
use os_app::{App, AppConfig, CallCtx};
use os_model::settings::AppSettings;
use serde_json::{json, Value};

/// Einstellungsordner mit einem Profil der Fixture als `settings.toml`; `None` = Erstinstallation (leer).
fn home(profile: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if let Some(name) = profile {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/out-whatsnew-acceptance/profiles")
            .join(format!("{name}.toml"));
        std::fs::copy(source, AppSettings::path_in(dir.path())).unwrap();
    }
    dir
}

/// Ein Start der Desktop-App in der Version `version`.
fn start(home: &Path, version: &str) -> App {
    let app = App::new(AppConfig::new(home)).expect("App startet");
    whatsnew::on_startup(&app, &version.parse().unwrap());
    app
}

/// Ankündigung laut `app.info`: `None` = kein Dialog, `Some(None)` = vorige Version unbekannt.
async fn announced(app: &App) -> Option<Option<String>> {
    let info = app
        .dispatch(CallCtx::for_window("main"), "app.info", json!({}))
        .await
        .expect("app.info");
    match info.get("whatsNew") {
        None | Some(Value::Null) => None,
        Some(news) => Some(news["previous"].as_str().map(str::to_owned)),
    }
}

/// Die Oberfläche hat den Dialog gezeigt und meldet die Version als gestartet.
async fn shown(app: &App, version: &str) {
    app.dispatch(
        CallCtx::for_window("main"),
        "settings.set",
        json!({ "patch": { "updates": { "lastStartedVersion": version } } }),
    )
    .await
    .expect("settings.set");
}

/// In der Datei gespeicherte Version (von der Platte gelesen, nicht aus dem Speicher der App).
fn stored(home: &Path) -> Option<String> {
    AppSettings::load(home)
        .expect("settings.toml lesbar")
        .updates
        .last_started_version
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn first_installation_announces_nothing_and_stores_the_current_version() {
    let home = home(None);
    let app = start(home.path(), "1.0.0-beta.4");
    assert_eq!(announced(&app).await, None, "Erstinstallation: kein Dialog");
    assert_eq!(stored(home.path()).as_deref(), Some("1.0.0-beta.4"));
    drop(app);
    // Ab hier gibt es Einstellungen; der zweite Start derselben Version bleibt trotzdem still.
    let app = start(home.path(), "1.0.0-beta.4");
    assert_eq!(
        announced(&app).await,
        None,
        "Neustart nach der Installation"
    );
    drop(app);
    // Das erste echte Update danach wird angekündigt.
    let app = start(home.path(), "1.0.0");
    assert_eq!(announced(&app).await, Some(Some("1.0.0-beta.4".into())));
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn an_update_is_announced_once_with_the_previous_version() {
    for (profile, previous, current) in [
        // Beta zu Beta
        ("beta3", "1.0.0-beta.3", "1.0.0-beta.4"),
        // übersprungene Version
        ("beta2", "1.0.0-beta.2", "1.0.0-beta.4"),
        // Nummer der Vorabversion zählt als Zahl, nicht als Text
        ("beta2", "1.0.0-beta.2", "1.0.0-beta.10"),
        // Beta zu Release-Kandidat und zu stabil
        ("beta4", "1.0.0-beta.4", "1.0.0-rc.1"),
        ("beta4", "1.0.0-beta.4", "1.0.0"),
        // stabil zu stabil und stabil zur nächsten Beta
        ("stabil-1.0.0", "1.0.0", "1.0.1"),
        ("stabil-1.0.0", "1.0.0", "1.1.0-beta.1"),
    ] {
        let case = format!("{previous} → {current}");
        let home = home(Some(profile));
        let app = start(home.path(), current);
        assert_eq!(
            announced(&app).await,
            Some(Some(previous.to_owned())),
            "{case}: erster Start"
        );
        shown(&app, current).await;
        assert_eq!(stored(home.path()).as_deref(), Some(current), "{case}");
        drop(app);
        for restart in 1..=2 {
            let app = start(home.path(), current);
            assert_eq!(announced(&app).await, None, "{case}: Neustart {restart}");
            assert_eq!(stored(home.path()).as_deref(), Some(current), "{case}");
        }
    }
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn settings_of_an_earlier_installation_without_a_version_announce_the_current_version_only() {
    let home = home(Some("ohne-version"));
    let app = start(home.path(), "1.0.0-beta.4");
    // `previous` unbekannt: die Oberfläche zeigt nur die Notes der aktuellen Version.
    assert_eq!(announced(&app).await, Some(None));
    shown(&app, "1.0.0-beta.4").await;
    drop(app);
    let app = start(home.path(), "1.0.0-beta.4");
    assert_eq!(announced(&app).await, None);
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn crawl_management_data_alone_count_as_an_earlier_installation() {
    // Verwaltungsdaten entstehen durch eine echte frühere App, die Einstellungen fehlen danach.
    let home = home(None);
    drop(App::new(AppConfig::new(home.path())).unwrap());
    let crawls = home.path().join("crawls");
    std::fs::create_dir_all(&crawls).unwrap();
    let registry = crawls.join(".registry.sqlite");
    if !registry.exists() {
        rusqlite::Connection::open(&registry)
            .unwrap()
            .execute_batch("PRAGMA user_version = 0; VACUUM;")
            .unwrap();
    }
    let settings: PathBuf = AppSettings::path_in(home.path());
    if settings.exists() {
        std::fs::remove_file(settings).unwrap();
    }
    assert!(registry.exists());
    let app = start(home.path(), "1.0.0-beta.4");
    assert_eq!(announced(&app).await, Some(None));
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn the_same_version_announces_nothing_whatever_its_build_number() {
    for current in ["1.0.0-beta.4", "1.0.0-beta.4+2790"] {
        let home = home(Some("beta4"));
        let app = start(home.path(), current);
        assert_eq!(announced(&app).await, None, "{current}");
    }
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn a_downgrade_announces_nothing_and_stores_the_started_version() {
    for (profile, current) in [
        ("beta4", "1.0.0-beta.3"),
        // stabil zurück auf die eigene Beta: SemVer älter
        ("stabil-1.0.0", "1.0.0-beta.4"),
        ("stabil-1.1.0", "1.0.0"),
        ("stabil-1.1.0", "1.1.0-beta.1"),
    ] {
        let home = home(Some(profile));
        let app = start(home.path(), current);
        assert_eq!(announced(&app).await, None, "{profile} → {current}");
        // „Die zuletzt gestartete Version wird in den Einstellungen gespeichert.“
        assert_eq!(
            stored(home.path()).as_deref(),
            Some(current),
            "{profile} → {current}"
        );
        drop(app);
        let app = start(home.path(), current);
        assert_eq!(
            announced(&app).await,
            None,
            "{profile} → {current}: Neustart"
        );
    }
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn after_a_downgrade_the_next_update_is_announced_from_the_older_version() {
    let home = home(Some("stabil-1.1.0"));
    drop(start(home.path(), "1.0.0"));
    let app = start(home.path(), "1.1.0");
    assert_eq!(announced(&app).await, Some(Some("1.0.0".into())));
}

// spec: OUT-257
// spec: OUT-255
// acceptance: independent
#[tokio::test]
async fn storing_the_version_keeps_every_other_setting() {
    let home = home(Some("beta3"));
    let before = AppSettings::load(home.path()).unwrap();
    let app = start(home.path(), "1.0.0-beta.4");
    shown(&app, "1.0.0-beta.4").await;
    drop(app);
    let mut after = AppSettings::load(home.path()).unwrap();
    assert_eq!(
        after.updates.last_started_version.as_deref(),
        Some("1.0.0-beta.4")
    );
    after.updates.last_started_version = before.updates.last_started_version.clone();
    assert_eq!(after.updates, before.updates);
    assert_eq!(after.general.language, before.general.language);
}

// spec: OUT-257
// acceptance: independent
#[tokio::test]
async fn announcing_needs_no_update_check() {
    // Die Profile schalten die Update-Prüfung ab (`check = false`): Die Neuigkeiten hängen nicht am Netzwerk.
    let home = home(Some("beta3"));
    assert!(!AppSettings::load(home.path()).unwrap().updates.check);
    let app = start(home.path(), "1.0.0-beta.4");
    assert_eq!(announced(&app).await, Some(Some("1.0.0-beta.3".into())));
    assert_eq!(
        AppSettings::load(home.path()).unwrap().updates.last_check,
        None,
        "keine Update-Prüfung"
    );
}
