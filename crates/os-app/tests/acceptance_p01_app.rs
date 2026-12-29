//! Unabhängige Abnahme P01, Teil 4: eigene Endpunkte über die Commands der App – anlegen, ändern, löschen, verbinden,
//! Fähigkeiten prüfen, Bindung an die Adresse, Einwilligung, Voranschlag ohne Preis, keine Geheimnisse in Dateien.
//!
//! Soll aus `docs/spec/04-custom-integrations.md` INTEG-161 und INTEG-179 sowie `docs/spec/08-ai.md` AI-009, AI-012,
//! AI-013, AI-018 (jeweils Nachtrag 22.12.2026). App, Mock-Schlüsselbund und Crawl der Fixture-Site aus den vorhandenen
//! Hilfen (nur Aufbau, kein Soll); Gegenstelle: eigener Testserver aus `os-ai/tests/acceptance_p01_support`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;
#[path = "ai_run_support.rs"]
mod run;
#[path = "acceptance_u03_support/run.rs"]
mod runu;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use base::{account, act, app_with, call, list, Keychain};
use os_app::{App, CmdError};
use p01::*;
use serde_json::{json, Value};

/// Definition in der Schreibweise der Oberfläche; ein kostenloses Modell `m`.
fn definition(id: &str, base_url: &str) -> Value {
    json!({
        "id": id,
        "name": format!("Gateway {id}"),
        "baseUrl": base_url,
        "usesKey": true,
        "headers": [{"name": "X-Tenant-Token", "value": "", "secret": true}],
        "models": [{
            "name": "m",
            "stated": {"text": true, "structured": "schema", "vision": null, "embeddings": null},
            "billing": {"mode": "free"},
        }],
    })
}

fn open_definition(id: &str, base_url: &str) -> Value {
    let mut d = definition(id, base_url);
    d["usesKey"] = json!(false);
    d["headers"] = json!([]);
    d
}

async fn save(app: &App, create: bool, definition: Value) -> Result<Value, CmdError> {
    let mut args = json!({
        "action": "saveEndpoint", "create": create, "endpointDefinition": definition, "remember": true,
    });
    if definition["usesKey"] == true {
        args["key"] = json!(KEY);
        args["secretHeaders"] = json!({"X-Tenant-Token": HEADER_SECRET});
    }
    act(app, args).await
}

async fn connect(app: &App, provider: &str) -> Value {
    act(app, json!({"action": "connect", "provider": provider}))
        .await
        .unwrap()
}

/// App mit eingeschaltetem Schalter „KI“ und ausführlichem Protokoll.
fn start(home: &Path) -> (App, Arc<Keychain>) {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.logging.level = "debug".into();
    s.save(home).unwrap();
    let keychain = Arc::new(Keychain::default());
    (app_with(home, keychain.clone()), keychain)
}

fn issues(e: &CmdError) -> Vec<String> {
    let e = serde_json::to_value(e).unwrap();
    e["args"]["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| i["path"].as_str().unwrap_or("").to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------

// spec: INTEG-161
// spec: AI-009
// Anlegen und verbinden: genau 1 Test-Request mit Schlüssel und geheimem Header; Schlüssel und Header stehen nur im
// Schlüsselbund, nicht in Antworten, Einstellungen, Protokoll oder irgendeiner Datei – auch wenn der Server sie spiegelt.
#[tokio::test]
async fn secrets_stay_in_the_keychain() {
    let dir = tempfile::tempdir().unwrap();
    let (app, keychain) = start(dir.path());
    let server = Server::start(|seen, i| {
        if i == 0 {
            answer(seen)
        } else {
            let mirrored = format!("{KEY} {HEADER_SECRET}");
            Reply::json(
                [400u16, 401, 404, 500][(i - 1) % 4],
                json!({"error": {"message": mirrored, "code": KEY}}),
            )
        }
    })
    .await;
    let saved = save(&app, true, definition("gw", &server.base()))
        .await
        .unwrap();
    assert_eq!(server.connections(), 0, "Speichern sendet nichts");
    assert_eq!(leak(&saved.to_string()), None);
    let entry: Value =
        serde_json::from_str(&keychain.get("ai.custom.gw").expect("Schlüsselbund")).unwrap();
    assert_eq!(entry["key"], KEY);
    assert_eq!(entry["origin"], format!("http://{}", server.addr));

    let view = connect(&app, "custom:gw").await;
    let a = account(&view, "custom:gw");
    assert_eq!(a["state"], "connected");
    assert_eq!(a["modelCount"], 2);
    assert_eq!(server.count(), 1);
    assert_eq!(
        server.seen()[0].header("x-tenant-token"),
        Some(HEADER_SECRET)
    );
    assert_eq!(leak(&view.to_string()), None);
    for _ in 0..4 {
        act(
            &app,
            json!({"action": "disconnect", "provider": "custom:gw"}),
        )
        .await
        .unwrap();
        let view = connect(&app, "custom:gw").await;
        assert_eq!(account(&view, "custom:gw")["state"], "error");
        assert_eq!(leak(&view.to_string()), None);
        let e = act(
            &app,
            json!({"action": "checkCapabilities", "provider": "custom:gw", "model": "m"}),
        )
        .await;
        assert_eq!(leak(&format!("{e:?}")), None);
    }
    let settings = call(&app, "settings.get", Value::Null).await.unwrap();
    assert_eq!(leak(&settings.to_string()), None);
    drop(app);
    assert_eq!(leaking_files(dir.path()), Vec::<String>::new());
}

// spec: INTEG-161
// (7) Die Einstellungsdatei wird ausgetauscht: anderer Port für denselben Endpunkt → Status „Adresse geändert“, weder die
// alte noch die neue Adresse sieht eine Verbindung. Ebenso beim Ändern im Formular ohne neue Eingabe. Nach Eingabe geht
// alles nur an die neue Adresse.
#[tokio::test]
async fn a_changed_address_needs_the_key_again() {
    let dir = tempfile::tempdir().unwrap();
    let (app, keychain) = start(dir.path());
    let (old, new) = (Server::ok().await, Server::ok().await);
    save(&app, true, definition("gw", &old.base()))
        .await
        .unwrap();
    drop(app);
    let mut s = os_model::settings::AppSettings::load(dir.path()).unwrap();
    s.ai_app.custom_endpoints[0].base_url = new.base();
    s.save(dir.path()).unwrap();
    let app = app_with(dir.path(), keychain.clone());
    let check = |view: &Value| {
        let a = account(view, "custom:gw");
        assert_eq!(a["key"]["status"], "origin-changed", "{a}");
        assert_eq!((old.connections(), new.connections()), (0, 0));
    };
    check(&list(&app).await);
    let view = connect(&app, "custom:gw").await;
    check(&view);
    assert_eq!(
        account(&view, "custom:gw")["error"]["kind"],
        "origin-changed"
    );
    // Im Formular geändert, ohne Schlüssel: zurück zur alten Adresse und wieder zur neuen.
    let view = act(
        &app,
        json!({"action": "saveEndpoint", "create": false,
               "endpointDefinition": definition("gw", &format!("{}/x", new.base()))}),
    )
    .await
    .unwrap();
    check(&view);
    save(&app, false, definition("gw", &new.base()))
        .await
        .unwrap();
    let view = connect(&app, "custom:gw").await;
    assert_eq!(account(&view, "custom:gw")["state"], "connected");
    assert_eq!((old.connections(), new.count()), (0, 1));
}

// spec: INTEG-161
// (2), (4), (6) Der sechste Endpunkt, eine doppelte Kennung und ungültige Felder werden mit Feldangabe abgelehnt: nichts
// gespeichert, kein Schreibvorgang im Schlüsselbund, kein eingegebener Wert in der Meldung.
#[tokio::test]
async fn invalid_endpoints_are_rejected_and_not_stored() {
    let dir = tempfile::tempdir().unwrap();
    let (app, keychain) = start(dir.path());
    let url = "https://a.compat.mock.test/v1";
    let with = |change: fn(&mut Value)| {
        let mut d = definition("neu", url);
        change(&mut d);
        d
    };
    for (field, d) in [
        ("id", with(|d| d["id"] = json!("Neu_1"))),
        ("name", with(|d| d["name"] = json!(""))),
        (
            "baseUrl",
            with(|d| d["baseUrl"] = json!(format!("https://x:{KEY}@b.test/v1"))),
        ),
        ("baseUrl", with(|d| d["baseUrl"] = json!("ftp://b.test"))),
        ("chatPath", with(|d| d["chatPath"] = json!("//b.test/x"))),
        ("keyHeader", with(|d| d["keyHeader"] = json!("Host"))),
        (
            "headers.0",
            with(|d| d["headers"][0]["name"] = json!("Cookie")),
        ),
        // spec: INTEG-179
        ("timeoutSeconds", with(|d| d["timeoutSeconds"] = json!(9))),
        (
            "timeoutSeconds",
            with(|d| d["timeoutSeconds"] = json!(3_601)),
        ),
        (
            "concurrentRequests",
            with(|d| d["concurrentRequests"] = json!(33)),
        ),
        (
            "unpricedRequestLimit",
            with(|d| d["unpricedRequestLimit"] = json!(0)),
        ),
    ] {
        let e = save(&app, true, d).await.expect_err(field);
        assert_eq!(issues(&e), [field]);
        assert_eq!(leak(&format!("{e:?}")), None, "{field}");
    }
    assert_eq!(keychain.writes.load(Ordering::SeqCst), 0);
    assert_eq!(list(&app).await["accounts"].as_array().unwrap().len(), 5);

    for i in 0..5 {
        save(&app, true, open_definition(&format!("e{i}"), url))
            .await
            .unwrap();
    }
    let e = save(&app, true, definition("e5", url)).await;
    assert!(e.is_err(), "sechster Endpunkt");
    let removed = act(
        &app,
        json!({"action": "removeEndpoint", "provider": "custom:e4"}),
    )
    .await
    .unwrap();
    assert_eq!(removed["accounts"].as_array().unwrap().len(), 9);
    let e = save(&app, true, definition("e0", url)).await.unwrap_err();
    assert!(issues(&e).contains(&"id".to_string()), "doppelte Kennung");
    assert_eq!(keychain.writes.load(Ordering::SeqCst), 0);
}

// spec: INTEG-161
// Auch der allgemeine Schreibweg `settings.set` nimmt keine unzulässige Definition und keinen geheimen Wert an.
#[tokio::test]
async fn settings_set_applies_the_same_rules() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = start(dir.path());
    let set = |list: Value| {
        call(
            &app,
            "settings.set",
            json!({"patch": {"aiApp": {"customEndpoints": list}}}),
        )
    };
    let url = "https://a.compat.mock.test/v1";
    let six: Vec<Value> = (0..6)
        .map(|i| open_definition(&format!("e{i}"), url))
        .collect();
    assert!(set(json!(six)).await.is_err());
    assert!(set(json!([
        open_definition("a", url),
        open_definition("a", url)
    ]))
    .await
    .is_err());
    assert!(set(json!([open_definition("a", "https://u:p@b.test")]))
        .await
        .is_err());
    let mut secret = definition("a", url);
    secret["headers"][0]["value"] = json!(HEADER_SECRET);
    let e = set(json!([secret])).await.unwrap_err();
    assert_eq!(leak(&format!("{e:?}")), None);
    assert_eq!(list(&app).await["accounts"].as_array().unwrap().len(), 5);
    assert_eq!(leaking_files(dir.path()), Vec::<String>::new());
    set(json!([open_definition("a", url)])).await.unwrap();
    assert_eq!(list(&app).await["accounts"].as_array().unwrap().len(), 6);
}

// spec: INTEG-161
// (11) Das Prüfergebnis steht mit Datum am Modell; vor dem Klick geht nichts hinaus.
#[tokio::test]
async fn checked_capabilities_are_stored_with_a_date() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = start(dir.path());
    let server = Server::ok().await;
    let mut d = open_definition("gw", &server.base());
    d["models"][0]["stated"] = json!({"embeddings": false});
    let view = save(&app, true, d).await.unwrap();
    assert_eq!(server.connections(), 0);
    let model =
        |view: &Value| account(view, "custom:gw")["custom"]["definition"]["models"][0].clone();
    assert_eq!(model(&view)["checkedAt"], Value::Null);
    let view = act(
        &app,
        json!({"action": "checkCapabilities", "provider": "custom:gw", "model": "m"}),
    )
    .await
    .unwrap();
    assert!((1..=6).contains(&server.count()));
    let m = model(&view);
    assert!(m["checkedAt"].as_str().unwrap().starts_with("20"), "{m}");
    assert_eq!(m["checked"]["text"], true);
    assert_eq!(m["checked"]["embeddings"], true);
    assert_eq!(m["stated"]["embeddings"], false, "eigene Angabe bleibt");
    assert_eq!(
        account(&view, "custom:gw")["custom"]["models"][0]["embeddings"],
        false,
        "eigene Angabe geht vor"
    );
}

/// App mit geöffnetem Crawl der Fixture-Site; Seitentyp-Frage über `custom:gw`, Modell `m`.
async fn with_crawl(home: &Path, crawl: &Path, d: Value) -> (App, std::path::PathBuf) {
    let mock = run::Mock::start().await;
    let app = runu::app(home, &mock, Arc::new(Keychain::default()));
    save(&app, true, d).await.unwrap();
    let path = runu::open_new_crawl_with(
        &app,
        crawl,
        &runu::cfg_with_model("custom:gw", "m", "chat-completions"),
    )
    .await;
    (app, path)
}

/// Bestätigt die offenen Datenflüsse so, wie der Dialog sie zeigt.
async fn confirm_data_flow(app: &App) {
    let view = call(app, "ai.consentStatus", Value::Null).await.unwrap();
    let keys: Vec<Value> = view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["row"]["key"].clone())
        .collect();
    assert_eq!(keys.len(), 1, "{view}");
    call(app, "ai.consentGrant", json!({"grant": keys}))
        .await
        .unwrap();
}

fn flow_row(view: &Value) -> (Value, Vec<String>) {
    let row = view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"]["provider"] == "custom:gw")
        .unwrap_or_else(|| panic!("{view}"))
        .clone();
    let cells = row["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect();
    (row, cells)
}

// spec: AI-018
// spec: INTEG-161
// Einwilligung für eine Adresse; danach Port geändert und Schlüssel neu eingegeben → `Pending (consent)`, 0 Verbindungen
// zur neuen Adresse; Tabelle und CSV nennen den neuen Host; nach neuer Einwilligung läuft es dort. Kein Geheimnis in einer
// Datei. (15) Löschen entfernt Definition, Schlüssel und Einwilligung, Ergebnisse bleiben.
#[tokio::test]
async fn consent_follows_the_address() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (Server::ok().await, Server::ok().await);
    let (app, path) = with_crawl(
        &dir.path().join("home"),
        &dir.path().join("crawl"),
        definition("gw", &old.base()),
    )
    .await;
    let view = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    let (row, cells) = flow_row(&view);
    assert_eq!(cells[1], "Gateway gw (custom endpoint)");
    assert_eq!(cells[3], old.addr.to_string());
    assert_eq!(cells[4], "local");
    assert_eq!(row["customEndpoint"], true);
    runu::run_decisions(&app).await;
    assert_eq!(old.connections(), 0, "ohne Einwilligung");
    assert_eq!(run::counts(&path).get("Pending (consent)"), Some(&22));

    save(&app, false, definition("gw", &old.base()))
        .await
        .unwrap();
    confirm_data_flow(&app).await;
    save(&app, false, definition("gw", &new.base()))
        .await
        .unwrap();
    runu::run_decisions(&app).await;
    assert_eq!((old.connections(), new.connections()), (0, 0));
    assert_eq!(run::counts(&path).get("Pending (consent)"), Some(&22));
    let view = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    assert_eq!(flow_row(&view).1[3], new.addr.to_string());
    let csv = view["csv"].as_str().unwrap();
    assert!(csv.contains(&new.addr.to_string()) && !csv.contains(&old.addr.to_string()));

    confirm_data_flow(&app).await;
    runu::run_decisions(&app).await;
    assert_eq!((old.connections(), new.count()), (0, 22));
    assert_eq!(run::counts(&path).get("Success"), Some(&22));

    let view = act(
        &app,
        json!({"action": "removeEndpoint", "provider": "custom:gw"}),
    )
    .await
    .unwrap();
    assert!(!view.to_string().contains("custom:gw"));
    let view = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    assert!(
        !view["consentedProviders"].to_string().contains("custom:gw"),
        "{view}"
    );
    assert_eq!(run::counts(&path).get("Success"), Some(&22));
    // Dieselbe Kennung neu angelegt: weder Schlüssel noch Einwilligung kommen zurück.
    act(
        &app,
        json!({"action": "saveEndpoint", "create": true,
               "endpointDefinition": definition("gw", &new.base())}),
    )
    .await
    .unwrap();
    let a = list(&app).await;
    assert_eq!(account(&a, "custom:gw")["key"]["status"], "missing");
    drop(app);
    assert_eq!(leaking_files(dir.path()), Vec::<String>::new());
}

// spec: AI-012
// spec: AI-013
// Ohne bekannten Preis verlangt der Voranschlag immer eine Bestätigung (Schwelle praktisch unendlich) und zeigt keinen
// Betrag für die Aufgabe; der Lauf ohne Bestätigung sendet nichts. Nach dem Lauf trägt das Feld `Kosten` den Zusatz.
#[tokio::test]
async fn an_unpriced_run_is_confirmed_and_marked() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::ok().await;
    let mut d = open_definition("gw", &server.base());
    d["models"][0]["billing"] = json!({"mode": "unpriced"});
    d["unpricedRequestLimit"] = json!(3);
    let (app, path) = with_crawl(&dir.path().join("home"), &dir.path().join("crawl"), d).await;
    confirm_data_flow(&app).await;
    let view = runu::estimate(&app).await;
    assert_eq!(view["confirmationRequired"], true, "{view}");
    assert_eq!(view["priceUnknown"], true, "{view}");
    let rows = runu::estimate_rows(&view, "m");
    assert_eq!(rows.len(), 1);
    for (key, value) in rows[0].as_object().unwrap() {
        if key.to_lowercase().contains("microusd") {
            assert!(value.is_null(), "{key} = {value}");
        }
    }
    let op = run::call(
        &app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": false}),
    )
    .await
    .unwrap();
    run::wait_op(&app, &op).await;
    assert_eq!(server.connections(), 0, "ohne Bestätigung");
    assert_eq!(run::counts(&path).get("Pending (confirmation)"), Some(&22));

    runu::run_decisions(&app).await;
    assert_eq!(server.count(), 3);
    assert_eq!(run::counts(&path).get("Budget exceeded"), Some(&19));
    let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly).unwrap();
    assert!(os_store::ai::requests::has_unknown_price(file.conn()).unwrap());
}
