//! M4-U03-N1: KI-Konten im KI-Lauf der App gegen den ai-mock (Schlüssel nur erfunden, Mock-Schlüsselbund). Ein Schlüssel ohne
//! „merken“ erreicht Lauf und Aufgabenstatus und ist nach einem Neustart weg (AI-009); Preise aus dem Dialog „KI-Anbieter ›
//! Preise“ gelten im Lauf (AI-010, Nachtrag 01.12.2026, K4-99); nach dem Lauf steht der Testschlüssel in keiner Datei
//! (Crawl-Datei, Profil, Einstellungsordner, Logs, Exporte; AI-009).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod run;
#[path = "ai_accounts_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_app::dto::{OpHandle, OpState};
use os_app::{App, AppConfig};
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::{account, act, call, connect, files_containing, save_key, Keychain, KEY};

const MESSAGES: &str = "/anthropic/v1/messages";

/// Profil mit der Seitentyp-Frage, Aufgabe `decision` auf Anthropic `mock-claude` (in `pricing.json` ohne Preis), Budget
/// 5 USD (Standard).
fn profile() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    run::with_questions(&mut cfg, &[run::page_type()]);
    cfg.ai.tasks.insert(
        "decision".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: "anthropic".into(),
                model: "mock-claude".into(),
                endpoint: "messages".into(),
            }),
            ..TaskModelConfig::default()
        },
    );
    assert!(!cfg.ai.budget.unlimited && cfg.ai.budget.crawl > MicroUsd(0));
    cfg
}

fn settings(home: &Path, mock: &run::Mock) {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(run::NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    s.ai_app.provider_endpoints.insert(
        "anthropic".into(),
        ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: 1,
            base_url: Some(mock.url("/anthropic")),
            ..ProviderEndpoint::default()
        },
    );
    s.save(home).unwrap();
}

fn start(home: &Path, keychain: Arc<Keychain>) -> App {
    App::new(AppConfig::new(home).with_secrets(keychain)).expect("App startet")
}

fn grant(app: &App) {
    let gate = os_app::commands::ai_consent::consent_gate(app).unwrap();
    let def = os_ai::decisions::format::parse(&run::page_type().to_string()).unwrap();
    gate.grant(
        os_ai::policy::ConsentKey::new("anthropic", "decision", def.field_set()),
        1_764_000_000_000,
        None,
    )
    .unwrap();
}

/// Gecrawlte KI-Fixture-Site in der App, Schlüssel ohne „merken“, Anthropic verbunden (Live-Liste mit Fähigkeiten).
async fn setup(dir: &Path, mock: &run::Mock) -> (App, PathBuf, Arc<Keychain>) {
    setup_in(dir, &dir.join("home"), mock).await
}

/// Wie [`setup`], Crawl-Datei unter `dir`, App-Einstellungen unter `home`.
async fn setup_in(dir: &Path, home: &Path, mock: &run::Mock) -> (App, PathBuf, Arc<Keychain>) {
    let path = run::crawled(dir, &profile()).await;
    settings(home, mock);
    let keychain = Arc::new(Keychain::default());
    let app = start(home, keychain.clone());
    run::open_in(&app, &path);
    grant(&app);
    save_key(&app, "anthropic", KEY, false).await.unwrap();
    assert_eq!(keychain.get("ai.anthropic"), None, "nur Sitzung");
    let view = connect(&app, "anthropic").await;
    assert_eq!(account(&view, "anthropic")["state"], "connected");
    (app, path, keychain)
}

async fn decisions_run(app: &App) -> os_app::dto::OpStatus {
    let handle = call(
        app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await
    .expect("ai.decisionsRun");
    run::wait_op(app, &handle).await
}

fn messages(mock: &run::Mock) -> usize {
    mock.mock
        .requests()
        .iter()
        .filter(|r| r.path == MESSAGES)
        .count()
}

fn price_sources(path: &Path) -> Vec<String> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT price_source FROM ai_requests WHERE cache_hit = 0")
        .unwrap();
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

fn set_price() -> Value {
    json!({"action": "setPrice", "provider": "anthropic", "model": "mock-claude", "endpoint": "messages",
           "price": {"inputPerMillion": "1", "outputPerMillion": "2"}})
}

// spec: AI-010 [M4]
// Nachtrag 01.12.2026 (K4-99), Kriterium 1 in der berichtigten Fassung (Commit 1412e936): Modell ohne Tabellenpreis →
// „KI-Analyse starten“ sendet nichts, alle Einträge der Aufgabe tragen `Skipped (price unknown)` (AI-020, Nachtrag
// 26.11.2026); nach Eingabe eines Preises im Dialog läuft die Aufgabe auf einer neuen Crawl-Datei derselben Installation, das
// Protokoll rechnet mit `Price Source = user`. Die Wiederaufnahme auf derselben Datei (K4-100) baut M4-D02b.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_price_nothing_is_sent_and_an_entered_price_runs_with_source_user() {
    let mock = run::Mock::start().await;

    let dir = tempfile::tempdir().unwrap();
    let (app, path, _keychain) = setup(dir.path(), &mock).await;
    let status = decisions_run(&app).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    assert_eq!(messages(&mock), 0, "ohne Preis kein Request");
    let counts = run::counts(&path);
    assert!(
        counts.get("Skipped (price unknown)").copied().unwrap_or(0) > 0,
        "{counts:?}"
    );
    assert_eq!(counts.get("Success"), None, "{counts:?}");

    // Preis im Dialog eingeben (gilt je Installation); Voranschlag und Lauf lesen dieselbe Quelle. Neue Crawl-Datei, dieselbe
    // Installation.
    act(&app, set_price()).await.unwrap();
    drop(app);
    let dir2 = tempfile::tempdir().unwrap();
    let (app, path2, _keychain) = setup_in(dir2.path(), &dir.path().join("home"), &mock).await;
    let status = decisions_run(&app).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    assert!(messages(&mock) > 0, "mit Preis wird gesendet");
    let counts = run::counts(&path2);
    assert_eq!(counts.get("Skipped (price unknown)"), None, "{counts:?}");
    let sources = price_sources(&path2);
    assert!(!sources.is_empty());
    assert!(sources.iter().all(|s| s == "user"), "{sources:?}");
}

// spec: AI-010 [M4]
// Nachtrag 01.12.2026 (K4-99), Kriterium 2: Überschreibung eintragen, App neu starten → noch da (Datei
// `ai-price-overrides.json` im Einstellungsordner); „Preise zurücksetzen“ → Voranschlag und Lauf rechnen wieder mit dem
// Tabellenpreis (`gpt-6-luna` über `responses`: Tabelle 0,10 USD je 1 Mio.). Voranschlag und Lauf lesen dieselbe Quelle
// (`ai_run::run_env`, `RunEnv::prices`).
#[tokio::test]
async fn override_survives_a_restart_and_reset_restores_the_table_price_for_estimate_and_run() {
    let mock = run::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    settings(&home, &mock);
    let keychain = Arc::new(Keychain::default());
    let app = start(&home, keychain.clone());
    act(
        &app,
        json!({"action": "setPrice", "provider": "openai", "model": "gpt-6-luna", "endpoint": "responses",
               "price": {"inputPerMillion": "9"}}),
    )
    .await
    .unwrap();
    drop(app);
    assert!(home.join("ai-price-overrides.json").is_file());
    let app = start(&home, keychain);
    let lookup = os_app::commands::ai_accounts::price_lookup(&app).unwrap();
    let rates = lookup.rates("openai", "gpt-6-luna", "responses").unwrap();
    assert_eq!(rates.input_pico, 9_000_000);
    assert_eq!(rates.source, os_ai::cost::PriceSource::User);
    let env = os_app::commands::ai_run::run_env(&app, &CrawlConfig::default()).unwrap();
    assert_eq!(
        env.prices
            .rates("openai", "gpt-6-luna", "responses")
            .unwrap()
            .source,
        os_ai::cost::PriceSource::User
    );

    act(&app, json!({"action": "resetPrices"})).await.unwrap();
    let env = os_app::commands::ai_run::run_env(&app, &CrawlConfig::default()).unwrap();
    let rates = env
        .prices
        .rates("openai", "gpt-6-luna", "responses")
        .unwrap();
    assert_eq!(rates.source, os_ai::cost::PriceSource::Table);
    assert_eq!(rates.input_pico, 100_000);
}

// spec: AI-009 [M4]
// Ein Schlüssel ohne „merken“ (nur Sitzung) erreicht den Aufgabenstatus und den KI-Lauf (Request am Mock mit Schlüssel-Header;
// der Mock protokolliert ihn nur geschwärzt); nach einem Neustart der App ist er weg.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_key_reaches_task_status_and_run_and_is_gone_after_a_restart() {
    let mock = run::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, _path, keychain) = setup(dir.path(), &mock).await;
    let settings_view = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    assert_eq!(
        settings_view["keys"]["anthropic"], "present",
        "{settings_view}"
    );
    let decision = settings_view["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["task"] == "decision")
        .unwrap();
    assert_ne!(decision["status"], "Error: Missing API key", "{decision}");
    act(&app, set_price()).await.unwrap();
    let status = decisions_run(&app).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    let sent: Vec<_> = mock
        .mock
        .requests()
        .into_iter()
        .filter(|r| r.path == MESSAGES)
        .collect();
    assert!(!sent.is_empty(), "Lauf sendet mit dem Sitzungsschlüssel");
    assert!(sent
        .iter()
        .all(|r| r.headers.get("x-api-key").map(String::as_str) == Some("[REDACTED]")));

    drop(app);
    let app = start(&dir.path().join("home"), keychain);
    let settings_view = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    assert_eq!(
        settings_view["keys"]["anthropic"], "missing",
        "{settings_view}"
    );
}

/// Gibt es unter `dir` eine Datei, deren Name `part` enthält?
fn file_named(dir: &Path, part: &str) -> bool {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().contains(part))
            {
                return true;
            }
        }
    }
    false
}

/// Export (Crawl Overview, Issues) der geöffneten Crawl-Datei nach `dir`.
async fn export(app: &App, dir: &Path) {
    let handle: OpHandle = serde_json::from_value(
        call(
            app,
            "export.multi",
            json!({
                "items": [{"kind": "report", "name": "Crawl Overview"},
                          {"kind": "bulk", "name": "Issues:All Issues"}],
                "format": "csv", "dir": dir, "singleWorkbook": false, "skipEmpty": false
            }),
        )
        .await
        .expect("export.multi"),
    )
    .unwrap();
    let state = app.ops().wait(&handle.op_id).await.unwrap();
    assert_eq!(state.state, OpState::Done, "{:?}", state.error);
}

// spec: AI-009 [M4]
// Ersatz für den Platzhalter `pending_m4_k04::no_key_in_any_file_after_an_ai_run`: Schlüssel in der App hinterlegen (merken
// an und aus), Lauf gegen ai-mock, gespeichertes Profil, Export – danach Volltextsuche nach dem Testschlüssel über
// Crawl-Datei (samt WAL), Profil, Einstellungsordner, Logs und Exporte → 0 Treffer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_key_in_any_file_after_an_ai_run() {
    let mock = run::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, path, _keychain) = setup(dir.path(), &mock).await;
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    act(&app, set_price()).await.unwrap();
    let status = decisions_run(&app).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    assert!(messages(&mock) > 0);
    let dto = call(&app, "config.get", Value::Null).await.unwrap();
    call(
        &app,
        "profile.save",
        json!({"name": "u03-scan", "overwrite": true, "config": dto}),
    )
    .await
    .expect("profile.save");
    let exports = dir.path().join("exports");
    export(&app, &exports).await;
    drop(app);

    let home = dir.path().join("home");
    assert!(
        file_named(&home, "u03-scan"),
        "Profil liegt im Einstellungsordner"
    );
    assert!(
        std::fs::read_dir(&exports).unwrap().next().is_some(),
        "Export geschrieben"
    );
    assert!(path.is_file());
    for root in [dir.path().to_path_buf(), home, exports] {
        assert_eq!(
            files_containing(&root, KEY),
            Vec::<PathBuf>::new(),
            "{}",
            root.display()
        );
    }
}

// spec: AI-012 [M4]
// M4-U03-N5 (Befund O-1 der Abnahme): Der erste `ai.costEstimate` einer frisch gestarteten App enthält die KI-Zeilen (die
// Schätzer sind angemeldet, bevor gesammelt wird); mit eingegebenem Preis ist die Zeile ausführbar.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_estimate_of_a_fresh_app_has_the_ai_rows() {
    let mock = run::Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (app, _path, _keychain) = setup(dir.path(), &mock).await;
    act(&app, set_price()).await.unwrap();
    let estimate = call(&app, "ai.costEstimate", json!({"tasks": []}))
        .await
        .unwrap();
    let rows = estimate["sections"][0]["rows"].as_array().unwrap();
    assert!(!rows.is_empty(), "erster Aufruf: {estimate}");
    assert!(
        rows.iter()
            .any(|r| r["model"] == "mock-claude" && r["executable"] == true),
        "{estimate}"
    );
}
