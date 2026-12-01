//! K4-19 (05 UI-004, Nachtrag 01.12.2026): Schalter „KI“ ab Release 1.1 standardmäßig an – App-Kern (`os-app`).
//!
//! * Neue Installation (Datenordner ohne gespeicherten Schalter, App wie im Produkt ohne die Testumgebung „aus“ von
//!   `AppConfig::new`): Schalter an, die vier KI-Tabs im Katalog.
//! * Sicherheitsnetz: Mit eingeschaltetem Schalter, aber ohne Einwilligung (AI-018) oder ohne Schlüssel (AI-009) geht
//!   kein Request an einen KI-Anbieter und es entstehen keine Kosten – frische Installation mit Standardprofil, Profil
//!   mit aktiven Fragen ohne Schlüssel, Profil mit Schlüssel ohne Einwilligung. Netzwerk-Wächter: Alle vier Anbieter
//!   zeigen auf den ai-mock; dessen Request-Log muss leer bleiben.
//! * Einstellungsdatei einer 1.0.x-Installation ohne den Schlüssel → an; gespeichertes „aus“ → aus, keine KI-Tabs.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::path::Path;
use std::sync::Arc;

use acceptance_d05_support::*;
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::CrawlConfig;
use serde_json::{json, Value};

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS: [&str; 3] = ["AI Decisions", "AI Suggestions", "AI Search"];

/// App wie im Produkt: der Schalter folgt dem Standard der Einstellung (keine Testumgebung „aus“).
fn product_app(home: &Path, secrets: Arc<MemorySecretStore>) -> App {
    App::new(
        AppConfig::new(home)
            .with_secrets(secrets)
            .with_setting_ai_default(),
    )
    .expect("App startet")
}

/// `settings.toml` ohne den Schlüssel des Schalters: nur die Endpunkte aller vier Anbieter zeigen auf den ai-mock
/// (Netzwerk-Wächter). Für den Schalter gilt damit derselbe Zustand wie bei einer neuen Installation.
fn write_guarded_settings(home: &Path, mock: &Mock) {
    let base = |p: &str| mock.server.base_url(p);
    let text = format!(
        "[ai_app]\nconfirmation_threshold = 1000000000000\nredact_personal_data = false\n\n\
         [ai_app.provider_endpoints.openai]\nbase_url = \"{}/v1\"\n\n\
         [ai_app.provider_endpoints.anthropic]\nbase_url = \"{}/v1\"\n\n\
         [ai_app.provider_endpoints.openrouter]\nbase_url = \"{}/api/v1\"\n\n\
         [ai_app.provider_endpoints.ollama]\nbase_url = \"{}\"\n",
        base("openai"),
        base("anthropic"),
        base("openrouter"),
        base("ollama"),
    );
    assert!(!text.contains("preview_enabled"));
    std::fs::create_dir_all(home).unwrap();
    std::fs::write(home.join("settings.toml"), text).unwrap();
}

/// Alle Requests, die den ai-mock erreicht haben (ohne Steueraufrufe des Tests).
fn provider_log(mock: &Mock) -> Vec<String> {
    mock.log()
        .into_iter()
        .filter(|r| !r.path.contains("__mock"))
        .map(|r| format!("{} {}", r.method, r.path))
        .collect()
}

async fn preview_enabled(app: &App) -> Value {
    call(app, "settings.get", Value::Null).await["aiApp"]["previewEnabled"].clone()
}

async fn ai_tabs_in_catalog(app: &App) -> Vec<String> {
    call(app, "catalog.tabs", Value::Null)
        .await
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["id"].as_str())
        .filter(|id| AI_TABS.contains(id))
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn all_ai_tabs() -> Vec<String> {
    let mut all: Vec<String> = AI_TABS.iter().map(|s| s.to_string()).collect();
    all.sort();
    all
}

/// Standardprofil mit der Auflösung `*.test` → Fixture-Site (sonst unverändert, Crawl-Analyse am Ende an).
fn standard_profile(site: &os_testsite::TestSite) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
    c
}

/// Crawl der Fixture-Site bis „Fertig“; mit aktiver Frage zusätzlich, bis die KI-Warteschlange jeden Eintrag entschieden
/// hat (kein Eintrag mehr im Status `Pending`). Prüft danach Netzwerk-Wächter (0 Requests) und Kosten (0).
async fn crawl_and_assert_no_ai_request(
    app: &App,
    mock: &Mock,
    what: &str,
    question: Option<&str>,
) {
    crawl_to_end(app, START).await;
    let path = crawl_path(app);
    if let Some(q) = question {
        wait_until(
            "Einträge der Frage entschieden",
            std::time::Duration::from_secs(60),
            || {
                let all = statuses(&path, q);
                !all.is_empty() && !all.contains_key("Pending")
            },
        )
        .await;
        let all = statuses(&path, q);
        assert!(
            !all.keys().any(|s| s == "Success" || s == "Refusal"),
            "{what}: Antworten trotz fehlender Voraussetzung: {all:?}"
        );
    }
    assert!(
        q_i64(&path, CRAWLED) > 0,
        "{what}: Crawl ohne gecrawlte URLs"
    );
    let log = provider_log(mock);
    assert!(log.is_empty(), "{what}: Requests an KI-Anbieter: {log:?}");
    let (spent, reserved, logged) = budget_on_open(&path);
    assert_eq!((spent, reserved, logged), (0, 0, 0), "{what}: Kosten");
    assert_eq!(
        q_i64(
            &path,
            "SELECT COUNT(*) FROM ai_requests WHERE cost_microusd > 0"
        ),
        0,
        "{what}: Protokollzeilen mit Kosten"
    );
}

// spec: UI-004 [M4]
// Nachtrag 01.12.2026 (K4-19), erstes Kriterium (Kern): leerer Einstellungsordner → Schalter „KI“ an, die vier KI-Tabs
// stehen im Tab-Katalog; danach gespeichertes „aus“ → keine KI-Tabs.
#[tokio::test]
async fn a_new_installation_has_the_switch_on_and_lists_the_four_ai_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(preview_enabled(&app).await, json!(true));
    assert_eq!(ai_tabs_in_catalog(&app).await, all_ai_tabs());
    assert!(
        !dir.path().join("settings.toml").exists(),
        "Lesen schreibt nichts"
    );
    call(
        &app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": false } } }),
    )
    .await;
    assert!(ai_tabs_in_catalog(&app).await.is_empty());
    drop(app);
    let again = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(preview_enabled(&again).await, json!(false));
    assert!(ai_tabs_in_catalog(&again).await.is_empty());
}

// spec: UI-004 [M4]
// Nachtrag 01.12.2026 (K4-19), zweites Kriterium (Kern): Fixtures `tests/fixtures/ai/k4-19/` – Einstellungsdatei einer
// 1.0.x-Installation ohne den Schlüssel → an mit KI-Tabs; gespeichertes „aus“ → aus, keine KI-Tabs. Die Datei bleibt
// beim Lesen unverändert (interner Name des Schlüssels unverändert).
#[tokio::test]
async fn a_1_0_settings_file_turns_the_switch_on_and_a_stored_off_stays_off() {
    for (fixture, on) in [
        ("settings-1.0.x.toml", true),
        ("settings-stored-off.toml", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let source = repo_file(&format!("tests/fixtures/ai/k4-19/{fixture}"));
        let target = dir.path().join("settings.toml");
        std::fs::copy(&source, &target).unwrap();
        let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
        assert_eq!(preview_enabled(&app).await, json!(on), "{fixture}");
        let tabs = ai_tabs_in_catalog(&app).await;
        if on {
            assert_eq!(tabs, all_ai_tabs(), "{fixture}");
        } else {
            assert!(tabs.is_empty(), "{fixture}: {tabs:?}");
        }
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            std::fs::read_to_string(&source).unwrap(),
            "{fixture}: Datei unverändert"
        );
    }
}

// spec: UI-004 [M4]
// spec: AI-009
// spec: AI-018
// Nachtrag 01.12.2026 (K4-19), erstes Kriterium (Sicherheitsnetz): frische Installation (kein Schlüssel, keine
// Einwilligung, Schalter nach Standard an) + Crawl der KI-Fixture-Site mit dem Standardprofil → kein Request an einen
// KI-Anbieter, keine Kosten.
#[tokio::test]
async fn a_fresh_installation_crawl_with_the_standard_profile_sends_no_ai_request() {
    let _serial = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let dir = tempfile::tempdir().unwrap();
    write_guarded_settings(dir.path(), &mock);
    let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(preview_enabled(&app).await, json!(true));
    standard_profile(&site)
        .save_default(&app.config().paths.settings)
        .unwrap();
    crawl_and_assert_no_ai_request(&app, &mock, "frische Installation", None).await;
}

// spec: UI-004 [M4]
// spec: AI-009
// Nachtrag 01.12.2026 (K4-19), Sicherheitsnetz: Schalter an (Standard), Profil mit aktiven Fragen und Einwilligung,
// aber ohne Schlüssel → kein Request, keine Kosten.
#[tokio::test]
async fn active_questions_without_a_key_send_no_ai_request() {
    let _serial = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let dir = tempfile::tempdir().unwrap();
    write_guarded_settings(dir.path(), &mock);
    grant_consent(dir.path());
    let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(preview_enabled(&app).await, json!(true));
    let mut cfg = standard_profile(&site);
    let q = question("k419-no-key", &["url", "title"]);
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![q];
    cfg.ai.active_questions = vec!["k419-no-key".into()];
    cfg.save_default(&app.config().paths.settings).unwrap();
    crawl_and_assert_no_ai_request(
        &app,
        &mock,
        "aktive Fragen ohne Schlüssel",
        Some("k419-no-key"),
    )
    .await;
}

// spec: UI-004 [M4]
// spec: AI-018
// Nachtrag 01.12.2026 (K4-19), Sicherheitsnetz: Schalter an (Standard), Profil mit aktiven Fragen und erfundenem
// Testschlüssel (nur im Arbeitsspeicher), aber ohne Einwilligung → kein Request, keine Kosten.
#[tokio::test]
async fn a_key_without_consent_sends_no_ai_request() {
    let _serial = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let dir = tempfile::tempdir().unwrap();
    write_guarded_settings(dir.path(), &mock);
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", TEST_KEY);
    let app = product_app(dir.path(), secrets);
    assert_eq!(preview_enabled(&app).await, json!(true));
    let mut cfg = standard_profile(&site);
    let q = question("k419-no-consent", &["url", "title"]);
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![q];
    cfg.ai.active_questions = vec!["k419-no-consent".into()];
    cfg.save_default(&app.config().paths.settings).unwrap();
    crawl_and_assert_no_ai_request(
        &app,
        &mock,
        "Schlüssel ohne Einwilligung",
        Some("k419-no-consent"),
    )
    .await;
}

// spec: UI-004 [M4]
// Gegenprobe zum Netzwerk-Wächter: derselbe Aufbau mit Schlüssel und Einwilligung erreicht den ai-mock – ein Request,
// der hinausginge, stünde also im Log.
#[tokio::test]
async fn with_key_and_consent_the_same_setup_reaches_the_mock() {
    let _serial = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let dir = tempfile::tempdir().unwrap();
    write_guarded_settings(dir.path(), &mock);
    grant_consent(dir.path());
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", TEST_KEY);
    let app = product_app(dir.path(), secrets);
    let mut cfg = standard_profile(&site);
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![question("k419-control", &["url", "title"])];
    cfg.ai.active_questions = vec!["k419-control".into()];
    cfg.save_default(&app.config().paths.settings).unwrap();
    crawl_to_end(&app, START).await;
    wait_until(
        "Request am ai-mock",
        std::time::Duration::from_secs(60),
        || provider_log(&mock).iter().any(|l| l.starts_with("POST ")),
    )
    .await;
}

// spec: UI-004 [M4]
// SCHALTER-N1 (Entscheidung des Orchestrators 01.12.2026, K4-19): Ist `settings.toml` nicht lesbar, ist die gespeicherte
// Wahl unbekannt – der Schalter „KI“ ist aus, auch nach einem Neustart (die Datei liegt dann als `settings.toml.broken`
// beiseite), bis der Nutzer den Schalter neu setzt.
#[tokio::test]
async fn an_unreadable_settings_file_turns_the_switch_off_until_the_user_sets_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "[ai_app\npreview_enabled = false\n",
    )
    .unwrap();
    let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(preview_enabled(&app).await, json!(false));
    assert!(ai_tabs_in_catalog(&app).await.is_empty());
    assert!(dir.path().join("settings.toml.broken").exists());
    drop(app);
    let restarted = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(
        preview_enabled(&restarted).await,
        json!(false),
        "nach Neustart"
    );
    call(
        &restarted,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
    )
    .await;
    assert_eq!(ai_tabs_in_catalog(&restarted).await, all_ai_tabs());
    drop(restarted);
    let again = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    assert_eq!(preview_enabled(&again).await, json!(true), "neu gesetzt");
}

// spec: UI-004 [M4]
// SCHALTER-N3 (Befund B1 der Abnahme K4-19; 05 UI-004, K4-89 „zum Zeitpunkt der Ausgabe“): Der MCP-Server der App folgt
// dem Schalter der laufenden App bei jedem Aufruf von `list_catalog` – Server einmal gebaut, Schalter aus → an → aus.
#[tokio::test]
async fn the_in_app_mcp_server_follows_the_switch_aus_an_aus_without_restart() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        repo_file("tests/fixtures/ai/k4-19/settings-stored-off.toml"),
        dir.path().join("settings.toml"),
    )
    .unwrap();
    let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
    let server = os_app::mcp::server(&app, os_mcp::McpSettings::default()).unwrap();
    let args = json!({"kind": "tabs", "limit": 500}).as_object().cloned();
    let mut seen = Vec::new();
    for on in [false, true, false] {
        call(
            &app,
            "settings.set",
            json!({ "patch": { "aiApp": { "previewEnabled": on } } }),
        )
        .await;
        let text = serde_json::to_string(&server.call("list_catalog", args.clone()).await).unwrap();
        let mut tabs: Vec<String> = AI_TABS
            .iter()
            .filter(|t| {
                text.contains(&format!("\\\"{t}\\\"")) || text.contains(&format!("\"{t}\""))
            })
            .map(|t| t.to_string())
            .collect();
        tabs.sort();
        seen.push(tabs);
    }
    assert_eq!(
        seen,
        vec![Vec::<String>::new(), all_ai_tabs(), Vec::new()],
        "aus → an → aus"
    );
}

// spec: UI-004 [M4]
// Nachtrag 01.12.2026 (SCHALTER-N3, aus der Abnahme U1): Speichert der Nutzer nach einer unlesbaren bzw. beiseitegelegten
// Datei irgendeine Einstellung, schreibt die neue `settings.toml` den Schalter ausdrücklich als „aus“; er bleibt aus, bis
// der Nutzer ihn wieder einschaltet. (U2/(b): eine lesbare Datei ohne den Schlüssel neben `.broken` → Standard an, siehe
// `os-model` `config::ai::tests::a_settings_file_set_aside_as_broken_…`.)
#[tokio::test]
async fn saving_another_setting_after_an_unreadable_file_writes_the_switch_as_off() {
    for set_aside_before_start in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let broken = "[ai_app\npreview_enabled = true\n";
        if set_aside_before_start {
            std::fs::write(dir.path().join("settings.toml.broken"), broken).unwrap();
        } else {
            std::fs::write(dir.path().join("settings.toml"), broken).unwrap();
        }
        let app = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
        call(
            &app,
            "settings.set",
            json!({ "patch": { "general": { "language": "de" } } }),
        )
        .await;
        let text = std::fs::read_to_string(dir.path().join("settings.toml")).unwrap();
        let stored = os_model::settings::AppSettings::from_toml_str(&text).unwrap();
        assert!(
            text.contains("preview_enabled = false") && !stored.ai_app.preview_enabled,
            "{set_aside_before_start}: {text}"
        );
        drop(app);
        let again = product_app(dir.path(), Arc::new(MemorySecretStore::new()));
        assert_eq!(preview_enabled(&again).await, json!(false));
    }
}
