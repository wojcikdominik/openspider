//! Eigene KI-Endpunkte in der App (04 INTEG-161; 08 AI-010, AI-011, AI-013, AI-018) auf Command-Ebene gegen den ai-mock
//! (`/compat`): anlegen, verbinden, Fähigkeiten prüfen, Adresse ändern, löschen, Einwilligung, „Für alle Aufgaben
//! verwenden“ und ein Vorschlagslauf ohne Preis.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "suggest_support.rs"]
mod sug;

use std::path::Path;

use base::{account, act, app, call, connect, list, Mock};
use os_ai::tasks::suggest::Element;
use os_app::commands::ai_consent::consent_gate;
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, TaskModelConfig};
use serde_json::{json, Value};

const KEY: &str = "sk-TEST-INTEG-161-app-key";
const TENANT: &str = "tenant-TEST-INTEG-161";

fn definition(mock: &Mock) -> Value {
    json!({
        "id": "gw", "name": "Firmen-Gateway", "baseUrl": mock.url("/compat/v1"),
        "modelsPath": "/models", "chatPath": "/chat/completions", "embeddingsPath": "/embeddings",
        "usesKey": true, "keyHeader": "api-key",
        "headers": [{"name": "X-Tenant", "value": "", "secret": true}],
        "models": [{"name": "full"}],
        "concurrentRequests": null, "timeoutSeconds": null, "euStatement": false,
        "unpricedRequestLimit": 1000
    })
}

fn save(def: &Value, create: bool) -> Value {
    json!({
        "action": "saveEndpoint", "create": create, "endpointDefinition": def, "key": KEY,
        "secretHeaders": {"X-Tenant": TENANT}, "remember": true
    })
}

/// Dateien unter `dir`, die `needle` enthalten.
fn files_with(dir: &Path, needle: &str) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_with(&path, needle));
        } else if std::fs::read(&path)
            .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
        {
            out.push(path.display().to_string());
        }
    }
    out
}

// spec: INTEG-161
// spec: INTEG-001
#[tokio::test]
async fn an_endpoint_is_created_connected_checked_moved_and_deleted() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, keychain) = app(home.path(), &mock, true);
    let mut def = definition(&mock);
    let view = act(&app, save(&def, true)).await.unwrap();
    assert_eq!(view["accounts"].as_array().unwrap().len(), 6);
    let a = account(&view, "custom:gw");
    assert_eq!(a["key"]["status"], "present");
    assert_eq!(a["custom"]["loopback"], true);
    assert_eq!(a["custom"]["concurrentRequests"], 1);
    assert_eq!(a["custom"]["models"][0]["billing"], "free");
    assert_eq!(mock.log().len(), 0, "Speichern sendet nichts");
    // Schlüssel nur im Schlüsselbund.
    let stored: Value = serde_json::from_str(&keychain.get("ai.custom.gw").unwrap()).unwrap();
    assert_eq!(stored["key"], KEY);
    for secret in [KEY, TENANT] {
        assert!(!view.to_string().contains(secret));
        assert_eq!(files_with(home.path(), secret), Vec::<String>::new());
    }

    let view = connect(&app, "custom:gw").await;
    let a = account(&view, "custom:gw");
    assert_eq!(a["state"], "connected");
    assert!(a["custom"]["discovered"]
        .as_array()
        .unwrap()
        .contains(&json!("json-only")));
    assert_eq!(mock.count("compat"), 1);

    let check = json!({"action": "checkCapabilities", "provider": "custom:gw", "model": "full"});
    let view = act(&app, check).await.unwrap();
    let a = account(&view, "custom:gw");
    let m = &a["custom"]["models"][0];
    assert_eq!(
        (&m["structured"], &m["vision"], &m["embeddings"]),
        (&json!("schema"), &json!(true), &json!(true))
    );
    assert!(a["custom"]["definition"]["models"][0]["checkedAt"].is_string());
    assert!(mock.count("compat") <= 7);
    let row = view["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["provider"] == "custom:gw" && m["endpoint"] == "chat-completions")
        .unwrap()
        .clone();
    assert_eq!(row["structuredMode"], "schema");
    assert_eq!(row["capabilities"]["decisions"], false);

    // Echo des Schlüssels im Fehlertext bleibt maskiert.
    act(
        &app,
        json!({"action": "disconnect", "provider": "custom:gw"}),
    )
    .await
    .unwrap();
    mock.scenario("compat", "echo-secrets", 1).await;
    let view = connect(&app, "custom:gw").await;
    assert_eq!(account(&view, "custom:gw")["state"], "error");
    assert!(!view.to_string().contains(KEY) && !view.to_string().contains(TENANT));

    // Adresse ohne neue Eingabe geändert: gesperrt, kein Request.
    def["baseUrl"] = json!(mock.url("/compat/v1").replace("127.0.0.1", "localhost"));
    let mut moved = save(&def, false);
    moved["key"] = Value::Null;
    moved["secretHeaders"] = json!({});
    let view = act(&app, moved).await.unwrap();
    assert_eq!(
        account(&view, "custom:gw")["key"]["status"],
        "origin-changed"
    );
    let before = mock.count("compat");
    let view = connect(&app, "custom:gw").await;
    assert_eq!(
        account(&view, "custom:gw")["error"]["kind"],
        "origin-changed"
    );
    assert_eq!(mock.count("compat"), before);

    let remove = json!({"action": "removeEndpoint", "provider": "custom:gw"});
    let view = act(&app, remove).await.unwrap();
    assert_eq!(view["accounts"].as_array().unwrap().len(), 5);
    assert_eq!(keychain.get("ai.custom.gw"), None);
    assert!(app.settings_snapshot().ai_app.custom_endpoints.is_empty());
}

// spec: INTEG-161
#[tokio::test]
async fn rejected_definitions_name_the_field_and_store_nothing() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, keychain) = app(home.path(), &mock, true);
    let mut bad = definition(&mock);
    bad["baseUrl"] = json!("https://user:geheim123@h.example.test/v1");
    let error = act(&app, save(&bad, true)).await.unwrap_err();
    assert_eq!(error.message_key, "err-ai-endpoint-invalid");
    let text = serde_json::to_string(&error).unwrap();
    assert!(text.contains("baseUrl") && text.contains("url-userinfo"));
    assert!(!text.contains("geheim123") && !text.contains(KEY));
    assert_eq!(keychain.get("ai.custom.gw"), None);
    // Derselbe Schutz auf dem Weg über `settings.set`.
    let patch = json!({"patch": {"aiApp": {"customEndpoints": [bad]}}});
    assert!(call(&app, "settings.set", patch).await.is_err());
    act(&app, save(&definition(&mock), true)).await.unwrap();
    let twice = act(&app, save(&definition(&mock), true)).await.unwrap_err();
    assert!(serde_json::to_string(&twice)
        .unwrap()
        .contains("id-duplicate"));
    // Ein festes Konto nimmt keine Endpunkt-Aktionen an.
    let remove = json!({"action": "removeEndpoint", "provider": "openai"});
    assert!(act(&app, remove).await.is_err());
    assert_eq!(list(&app).await["accounts"].as_array().unwrap().len(), 6);
}

// spec: AI-011
#[tokio::test]
async fn use_for_all_tasks_clears_the_fallback_lists_and_names_the_rest() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, _keychain) = app(home.path(), &mock, true);
    let mut def = definition(&mock);
    def["models"] =
        json!([{"name": "full", "stated": {"text": true, "vision": true, "embeddings": false}}]);
    act(&app, save(&def, true)).await.unwrap();
    let args = json!({"ai": {}, "useForAll": {"provider": "custom:gw", "model": "full"}});
    let out = call(&app, "ai.settingsSet", args).await.unwrap();
    assert_eq!(out["unchanged"], json!(["embedding"]));
    assert_eq!(out["changed"].as_array().unwrap().len(), 11);
    for (task, entry) in out["ai"]["tasks"].as_object().unwrap() {
        assert_eq!(entry["model"]["provider"], "custom:gw", "{task}");
        assert_eq!(entry["fallback"], json!([]), "{task}");
    }
    let unknown = json!({"ai": {}, "useForAll": {"provider": "custom:gw", "model": "x"}});
    assert!(call(&app, "ai.settingsSet", unknown).await.is_err());
}

// spec: AI-013
// spec: AI-018
// Vorschlagslauf (Title) über einen eigenen Endpunkt ohne Preis: Einwilligung für den Ursprung, Bestätigung trotz hoher
// Schwelle, Obergrenze der Requests, Zusatz „+ unbekannt“.
#[tokio::test]
async fn an_unpriced_suggestion_run_needs_consent_and_confirmation_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    sug::crawl(&path, sug::Inputs::Stored);
    {
        let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
        let mut cfg = f.config().unwrap();
        cfg.ai.suggestions.title = true;
        cfg.ai.suggestions.meta = false;
        cfg.ai.tasks.insert(
            "suggest-title".into(),
            TaskModelConfig {
                model: Some(ModelChoice {
                    provider: "custom:gw".into(),
                    model: "full".into(),
                    endpoint: "chat-completions".into(),
                }),
                ..Default::default()
            },
        );
        f.set_config(&cfg).unwrap();
        f.checkpoint_and_truncate().unwrap();
    }
    let mock = Mock::start().await;
    let smock = sug::Mock::start().await;
    let home = dir.path().join("home");
    let app = sug::app(&home, &smock, u64::MAX / 4, 4);
    let mut def = definition(&mock);
    def["models"] = json!([{"name": "full", "billing": {"mode": "unpriced"},
        "stated": {"structured": "schema"}}]);
    def["unpricedRequestLimit"] = json!(2);
    act(&app, save(&def, true)).await.unwrap();
    sug::open_in(&app, &path);

    let plan = call(&app, "ai.suggestPlan", json!({"tasks": ["suggest-title"]}))
        .await
        .unwrap();
    assert_eq!(plan["confirmationRequired"], true);
    let estimate = call(&app, "ai.costEstimate", json!({"tasks": ["suggest-title"]}))
        .await
        .unwrap();
    assert_eq!(estimate["priceUnknown"], true);
    assert_eq!(estimate["confirmationRequired"], true);
    let row = &estimate["sections"][0]["rows"][0];
    assert_eq!(
        (&row["executable"], &row["expectedMicroUsd"]),
        (&json!(true), &Value::Null)
    );

    // Datenfluss: Name, Host, Ursprung; Einwilligung über den Dialogweg.
    let status = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    let request = status["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["row"]["key"]["provider"] == "custom:gw")
        .unwrap();
    let cells: Vec<&str> = request["row"]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert_eq!(cells[1], "Firmen-Gateway (eigener Endpunkt)");
    assert!(cells[3].starts_with("127.0.0.1:"));
    assert_eq!((cells[4], cells[9], cells[10]), ("local", "local", "local"));
    let key = request["row"]["key"].clone();
    let mut wrong = key.clone();
    wrong["origin"] = json!("http://fremd.example.test");
    assert!(call(&app, "ai.consentGrant", json!({"grant": [wrong]}))
        .await
        .is_err());
    call(&app, "ai.consentGrant", json!({"grant": [key]}))
        .await
        .unwrap();
    assert_eq!(consent_gate(&app).unwrap().book().records().len(), 1);

    let handle = call(
        &app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "confirmed": true}),
    )
    .await
    .unwrap();
    sug::result_of(&app, &handle).await;
    assert_eq!(mock.count("compat"), 2);
    assert_eq!(smock.mock.requests().len(), 0);
    let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly).unwrap();
    let logged = os_store::ai::requests::list(f.conn(), &Default::default()).unwrap();
    assert_eq!(logged.len(), 2);
    assert!(logged.iter().all(|r| r.record.cost == MicroUsd(0)
        && os_store::ai::requests::logged_flags_cell(r) == "price_unknown"));
    let records = os_store::ai::suggestions::load_all(f.conn(), Element::Title.id()).unwrap();
    assert!(records.iter().any(|r| r.status == "Budget exceeded"));
    let cost = call(&app, "ai.costBudget", Value::Null).await.unwrap();
    assert_eq!(cost["priceUnknown"], true);
}

// spec: INTEG-179
#[tokio::test]
async fn request_timeouts_outside_the_range_are_rejected() {
    let home = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, _keychain) = app(home.path(), &mock, true);
    let patch = |seconds: u32| json!({"patch": {"aiApp": {"providerEndpoints": {"openai": {"timeoutSeconds": seconds}}}}});
    for bad in [0, 9, 3_601] {
        let error = call(&app, "settings.set", patch(bad)).await.unwrap_err();
        assert_eq!(error.message_key, "err-invalid-setting", "{bad}");
    }
    for good in [10, 3_600] {
        call(&app, "settings.set", patch(good)).await.unwrap();
    }
    let limits = os_ai::limits::LimitsConfig::from_app_settings(&app.settings_snapshot().ai_app);
    assert_eq!(limits.provider("openai").timeout.as_secs(), 3_600);
    assert_eq!(limits.provider("ollama").timeout.as_secs(), 300);
}
