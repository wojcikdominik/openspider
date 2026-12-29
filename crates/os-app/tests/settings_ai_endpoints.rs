//! fix-ai-endpunkt: `settings.set` speichert die Vorgaben jedes KI-Anbieters (`aiApp.providerEndpoints.<anbieter>`), auch
//! wenn die Datei ihn noch nicht nennt – ab Werk steht dort nur Ollama. Unbekannte Anbieter und Felder bleiben
//! Eingabefehler. Fixture: `tests/fixtures/ai/k4-19/settings-1.0.x.toml` (Einstellungen ohne Abschnitt `[ai_app]`).

use std::path::Path;

use os_ai::limits::LimitsConfig;
use os_app::commands::ai_settings::{advanced_rows, PROVIDERS};
use os_app::{App, AppConfig, CallCtx, CmdError, ErrorCode};
use serde_json::{json, Value};

const FIELDS: [&str; 5] = [
    "timeoutSeconds",
    "concurrentRequests",
    "baseUrl",
    "useEuEndpoint",
    "euAccountConfirmed",
];

fn app_from_fixture(home: &Path) -> App {
    let config = AppConfig::new(home);
    let app = App::new(config).unwrap();
    let file = app.settings().path();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/k4-19/settings-1.0.x.toml");
    std::fs::copy(fixture, &file).unwrap();
    app.settings().reload().unwrap();
    app
}

async fn set(app: &App, endpoints: Value) -> Result<Value, CmdError> {
    app.dispatch(
        CallCtx::for_window("main"),
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": endpoints}}}),
    )
    .await
}

async fn endpoint(app: &App, provider: &str) -> Value {
    let dto = app
        .dispatch(CallCtx::for_window("main"), "settings.get", Value::Null)
        .await
        .unwrap();
    dto["aiApp"]["providerEndpoints"][provider].clone()
}

fn defaults(provider: &str) -> Value {
    let (timeout, concurrent) = if provider == "ollama" {
        (300, 1)
    } else {
        (120, 4)
    };
    json!({
        "timeoutSeconds": timeout,
        "concurrentRequests": concurrent,
        "baseUrl": null,
        "useEuEndpoint": false,
        "euAccountConfirmed": false,
    })
}

// spec: INTEG-005 [M4]
// spec: INTEG-179
// spec: AI-019
// Jeder Anbieter × jedes Feld einzeln: gespeichert, nach Neustart noch da, die übrigen Felder auf dem Standard des
// Anbieters, die Einträge anderer Anbieter unverändert.
#[tokio::test]
async fn every_provider_accepts_every_field_on_its_own() {
    let mut failed = Vec::new();
    for provider in PROVIDERS {
        for field in FIELDS {
            let value = match field {
                "timeoutSeconds" => json!(90),
                "concurrentRequests" => json!(7),
                "baseUrl" => json!("http://127.0.0.1:9/v1"),
                _ => json!(true),
            };
            let home = tempfile::tempdir().unwrap();
            let app = app_from_fixture(home.path());
            if let Err(e) = set(&app, json!({ provider: { field: value.clone() } })).await {
                failed.push(format!(
                    "{provider}.{field}: {} {:?}",
                    e.message_key, e.field
                ));
                continue;
            }
            let mut expected = defaults(provider);
            expected[field] = value;
            assert_eq!(
                endpoint(&app, provider).await,
                expected,
                "{provider}.{field}"
            );
            drop(app);
            let again = App::new(AppConfig::new(home.path())).unwrap();
            assert_eq!(
                endpoint(&again, provider).await,
                expected,
                "{provider}.{field} nach Neustart"
            );
            if provider != "ollama" {
                assert_eq!(endpoint(&again, "ollama").await, defaults("ollama"));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "nicht gespeichert:\n{}",
        failed.join("\n")
    );
}

// spec: INTEG-005 [M4]
// Der ganze Eintrag, wie ihn der Reiter „Erweitert“ sendet: die Sicht zeigt den Wert, und der Limiter der Läufe
// verwendet ihn für diesen Anbieter.
#[tokio::test]
async fn the_advanced_tab_value_reaches_the_view_and_the_run_limits() {
    let home = tempfile::tempdir().unwrap();
    let app = app_from_fixture(home.path());
    for (i, provider) in PROVIDERS.iter().enumerate() {
        let n = 2 + i as u16;
        let mut entry = defaults(provider);
        entry["concurrentRequests"] = json!(n);
        set(&app, json!({ *provider: entry })).await.unwrap();
    }
    let settings = app.settings_snapshot().ai_app;
    let limits = LimitsConfig::from_app_settings(&settings);
    let rows = advanced_rows(&settings);
    for (i, provider) in PROVIDERS.iter().enumerate() {
        let n = 2 + i as u16;
        let row = rows.iter().find(|r| r.provider == *provider).unwrap();
        assert_eq!(row.concurrent, n, "{provider}");
        assert_eq!(
            limits.provider(provider).concurrent_requests,
            u32::from(n),
            "{provider}"
        );
    }
}

// spec: OUT-222
// spec: INTEG-005 [M4]
// Unbekannter Anbieter, unbekanntes Feld (auch bei einem Anbieter ohne Eintrag), falscher Typ und Wert außerhalb 1–50:
// Eingabefehler mit Feldangabe, Datei und Speicher unverändert – auch wenn der Patch daneben Gültiges enthält.
#[tokio::test]
async fn unknown_providers_fields_and_bad_values_are_still_rejected() {
    let home = tempfile::tempdir().unwrap();
    let app = app_from_fixture(home.path());
    let file = app.settings().path();
    let before = std::fs::read(&file).unwrap();
    let settings = app.settings_snapshot();
    let base = "ai_app.provider_endpoints";
    for (patch, key, field) in [
        (
            json!({"nobody": {"concurrentRequests": 2}}),
            "err-unknown-setting",
            "nobody",
        ),
        (
            json!({"openai": {"concurrentRequests": 2}, "nobody": {}}),
            "err-unknown-setting",
            "nobody",
        ),
        (
            json!({"openai": {"colour": 1}}),
            "err-unknown-setting",
            "openai.colour",
        ),
        (
            json!({"anthropic": {"concurrentRequests": 51}}),
            "err-invalid-setting",
            "anthropic.concurrent_requests",
        ),
        (
            json!({"openrouter": {"useEuEndpoint": "ja"}}),
            "err-invalid-setting",
            "openrouter.use_eu_endpoint",
        ),
        (json!({"openai": 5}), "err-invalid-setting", "openai"),
    ] {
        let err = set(&app, patch.clone()).await.expect_err("abgelehnt");
        assert_eq!(err.code, ErrorCode::InvalidInput, "{patch}: {err:?}");
        assert_eq!(err.message_key, key, "{patch}: {err:?}");
        assert_eq!(
            err.field.as_deref(),
            Some(format!("{base}.{field}").as_str()),
            "{patch}"
        );
        assert_eq!(app.settings_snapshot(), settings, "{patch}");
        assert_eq!(std::fs::read(&file).unwrap(), before, "{patch}");
    }
}

// spec: OUT-222
// `null` für einen Anbieter ohne Eintrag ändert nichts; mit Eintrag entfernt es ihn (es gilt wieder der Standard).
#[tokio::test]
async fn null_resets_a_provider() {
    let home = tempfile::tempdir().unwrap();
    let app = app_from_fixture(home.path());
    let before = app.settings_snapshot();
    set(&app, json!({"openai": null})).await.unwrap();
    assert_eq!(app.settings_snapshot(), before);
    set(&app, json!({"openai": {"concurrentRequests": 9}}))
        .await
        .unwrap();
    assert_ne!(app.settings_snapshot(), before);
    set(&app, json!({"openai": null})).await.unwrap();
    assert_eq!(app.settings_snapshot(), before);
}
