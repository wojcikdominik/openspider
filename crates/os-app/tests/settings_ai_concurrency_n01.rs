//! M4-N01 C5 (04 INTEG-005, Nachtrag 26.11.2026, Befund B2-3 der Abnahme U01): `settings.set` lehnt gleichzeitige
//! Anfragen eines KI-Anbieters außerhalb des Bereichs der Integration (1–50) mit Eingabefehler und Feldangabe ab und
//! speichert nichts. Fixture: leeres Einstellungsverzeichnis (Standard: Ollama mit 1 gleichzeitigen Anfrage).

use os_app::{App, AppConfig, CallCtx, ErrorCode};
use serde_json::{json, Value};

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

fn patch(n: i64) -> Value {
    json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"concurrentRequests": n}}}}})
}

async fn stored(app: &App) -> Value {
    let dto = app
        .dispatch(ctx(), "settings.get", Value::Null)
        .await
        .unwrap();
    dto["aiApp"]["providerEndpoints"]["ollama"]["concurrentRequests"].clone()
}

// spec: INTEG-005 [M4]
// `settings.set` mit 51 bzw. 0 gleichzeitigen Anfragen für einen KI-Anbieter → Eingabefehler mit Feldangabe, Einstellung
// (Speicher und `settings.toml`) unverändert; 50 → gespeichert.
#[tokio::test]
async fn settings_set_rejects_ai_concurrency_outside_one_to_fifty() {
    let home = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(home.path())).unwrap();
    assert_eq!(stored(&app).await, json!(1));
    let file = app.settings().path();
    let before = std::fs::read(&file).ok();

    for bad in [51, 0] {
        let err = app
            .dispatch(ctx(), "settings.set", patch(bad))
            .await
            .expect_err("außerhalb des Bereichs");
        assert_eq!(err.code, ErrorCode::InvalidInput, "{bad}: {err:?}");
        assert_eq!(
            err.field.as_deref(),
            Some("ai_app.provider_endpoints.ollama.concurrent_requests"),
            "Feldangabe ({bad}): {err:?}"
        );
        assert_eq!(stored(&app).await, json!(1), "{bad}: nichts gespeichert");
        assert_eq!(
            std::fs::read(&file).ok(),
            before,
            "{bad}: Datei unverändert"
        );
    }

    app.dispatch(ctx(), "settings.set", patch(50))
        .await
        .expect("50 liegt im Bereich");
    assert_eq!(stored(&app).await, json!(50));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("concurrent_requests = 50"), "{text}");
}
