//! Unabhängige Abnahme M4-U03 (KI-Konten, 1.1-Teil) auf Command-Ebene gegen den ai-mock: Schalter „KI (Vorschau)“,
//! Einträge unter „KI“, „Verbinden“ (Zustandsautomat, genau ein Test-Request, 401/403), Modellanzahl, OpenRouter-
//! Kontostand, Fähigkeitsmatrix, Schlüssel (Maskierung, Leerraum, merken/Sitzung, gesperrter Schlüsselbund, Entfernen),
//! Server-URL von Ollama.
//!
//! Soll ausschließlich aus `docs/spec/08-ai.md` (AI-001, AI-005, AI-006, AI-009), `docs/spec/04-custom-integrations.md`
//! (INTEG-001, INTEG-002, INTEG-160) und `docs/spec/05-ui.md` (UI-004, Nachträge 29.11.2026). Werkzeug: App, Mock und
//! Mock-Schlüsselbund aus `ai_accounts_support.rs` (nur Aufbau, kein Soll).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::sync::atomic::Ordering;
use std::time::Duration;

use base::{account, act, app, app_with, call, list, Keychain, Mock};
use os_app::{App, ErrorCode};
use os_fetch::SecretStoreMut;
use serde_json::{json, Value};

const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

fn models_requests(mock: &Mock, provider: &str) -> usize {
    let path = match provider {
        "anthropic" => "/anthropic/v1/models",
        "openai" => "/openai/v1/models",
        "openrouter" => "/openrouter/api/v1/models",
        _ => "/ollama/api/tags",
    };
    mock.log()
        .iter()
        .filter(|r| r.path.split('?').next() == Some(path))
        .count()
}

fn state(view: &Value, provider: &str) -> String {
    account(view, provider)["state"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn set_ollama_url(app: &App, url: Value) -> Result<Value, os_app::CmdError> {
    call(
        app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": url}}}}}),
    )
    .await
}

fn seed(kc: &Keychain, provider: &str, key: &str) {
    SecretStoreMut::set(&kc.inner, &format!("ai.{provider}"), key).unwrap();
}

async fn connect_result(app: &App, provider: &str) -> Value {
    act(app, json!({"action": "connect", "provider": provider}))
        .await
        .unwrap_or_else(|e| panic!("connect {provider}: {e:?}"))
}

// ---------------------------------------------------------------------------------------------------------------
// Schalter „KI (Vorschau)“

// spec: UI-004 [M4]
// spec: AI-009 [M4]
// Schalter aus: `ai.accountsList` und jede Aktion von `ai.accountsTest` antworten mit dem Fehler der übrigen KI-Commands;
// nichts verlässt die Maschine, nichts wird geschrieben oder gelöscht. Einschalten wirkt ohne Neustart.
#[tokio::test]
async fn switch_off_every_command_and_action_fails_like_the_other_ai_commands() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, false);
    seed(&kc, "openai", "sk-TEST-U03-switch-0001");
    // Bezug: ein übriger KI-Command, der mit Schalter aus nicht verfügbar ist (`ai.searchRun`; `ai.settingsGet` bleibt
    // für den Schalter selbst erreichbar).
    let reference = call(&app, "ai.searchRun", json!({}))
        .await
        .expect_err("ai.searchRun mit Schalter aus");
    let actions = [
        Value::Null,
        json!({}),
        json!({"action": "connect", "provider": "anthropic"}),
        json!({"action": "connect", "provider": "openai"}),
        json!({"action": "connect", "provider": "openrouter"}),
        json!({"action": "connect", "provider": "ollama"}),
        json!({"action": "disconnect", "provider": "openai"}),
        json!({"action": "saveKey", "provider": "openai", "key": "sk-TEST-U03-switch-0002", "remember": true}),
        json!({"action": "removeKey", "provider": "openai"}),
        json!({"action": "setPrice", "provider": "openai", "model": "gpt-6-luna", "endpoint": "responses", "price": {"inputPerMillion": "1"}}),
        json!({"action": "removePrice", "provider": "openai", "model": "gpt-6-luna", "endpoint": "responses"}),
        json!({"action": "resetPrices"}),
        json!({"action": "unknown"}),
    ];
    let e = call(&app, "ai.accountsList", Value::Null)
        .await
        .expect_err("ai.accountsList mit Schalter aus");
    assert_eq!(
        (e.code, &e.message_key),
        (reference.code, &reference.message_key)
    );
    for a in actions {
        let e = call(&app, "ai.accountsTest", a.clone())
            .await
            .expect_err("ai.accountsTest mit Schalter aus");
        assert_eq!(
            (e.code, &e.message_key),
            (reference.code, &reference.message_key),
            "Aktion {a}"
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mock.log().len(), 0, "kein Request an einen Anbieter");
    assert_eq!(
        kc.writes.load(Ordering::SeqCst),
        0,
        "nichts in den Schlüsselbund geschrieben"
    );
    assert_eq!(
        kc.get("ai.openai").as_deref(),
        Some("sk-TEST-U03-switch-0001"),
        "nichts entfernt"
    );
    assert!(
        !dir.path().join("ai-price-overrides.json").exists(),
        "keine Preisdatei"
    );

    // Einschalten ohne Neustart → die Commands antworten; Ausschalten → wieder der Fehler.
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": true}}}),
    )
    .await
    .unwrap();
    let view = list(&app).await;
    assert_eq!(view["accounts"].as_array().unwrap().len(), 5);
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": false}}}),
    )
    .await
    .unwrap();
    let e = call(&app, "ai.accountsList", Value::Null)
        .await
        .expect_err("wieder aus");
    assert_eq!(e.message_key, reference.message_key);
}

// ---------------------------------------------------------------------------------------------------------------
// Einträge und Zustandsautomat

// spec: INTEG-001 [M4]
// spec: AI-009 [M4]
// In 1.1 stehen unter „KI“ genau Anthropic, OpenAI, OpenRouter und Ollama (kein Gemini), jeder in genau einem Zustand,
// am Anfang `Nicht verbunden`.
#[tokio::test]
async fn the_ki_group_holds_exactly_the_four_1_1_providers_not_connected() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, _kc) = app(dir.path(), &mock, true);
    let view = list(&app).await;
    let mut providers: Vec<&str> = view["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["provider"].as_str().unwrap())
        .collect();
    providers.sort();
    assert_eq!(
        providers,
        ["anthropic", "gemini", "ollama", "openai", "openrouter"]
    );
    for p in ["anthropic", "openai", "openrouter", "ollama", "gemini"] {
        assert_eq!(state(&view, p), "disconnected", "{p}");
        assert!(
            account(&view, p)["modelCount"].is_null(),
            "{p}: keine Modellanzahl ohne Verbindung"
        );
    }
    assert!(
        !view.to_string().to_lowercase().contains("gemini"),
        "Gemini gehört nicht zu 1.1"
    );
}

// spec: INTEG-001 [M4]
// spec: AI-009 [M4]
// spec: AI-006 [M4]
// „Verbinden“ = genau ein Test-Request (Modellliste) je Klick, danach `Verbunden` mit Anzahl der Modelle
// (ai-mock: Anthropic 4, OpenAI 2, OpenRouter 8, Ollama 1).
#[tokio::test]
async fn connect_sends_exactly_one_model_list_request_per_click_and_counts_models() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    for p in ["anthropic", "openai", "openrouter"] {
        seed(&kc, p, &format!("sk-TEST-U03-{p}-0001"));
    }
    set_ollama_url(&app, json!(mock.url("/ollama")))
        .await
        .unwrap();
    for (p, n) in [
        ("anthropic", 4u64),
        ("openai", 2),
        ("openrouter", 8),
        ("ollama", 1),
    ] {
        let before = models_requests(&mock, p);
        let view = connect_result(&app, p).await;
        assert_eq!(state(&view, p), "connected", "{p}: {view}");
        assert_eq!(account(&view, p)["modelCount"], json!(n), "{p}");
        assert_eq!(
            models_requests(&mock, p) - before,
            1,
            "{p}: genau ein Test-Request"
        );
        assert_eq!(
            state(&list(&app).await, p),
            "connected",
            "{p}: Status bleibt sichtbar"
        );
    }
    // OpenRouter: Kontostand als zweiter Request an `/key` (zählt nicht zum Test-Request).
    let key_requests = mock
        .log()
        .iter()
        .filter(|r| r.path == "/openrouter/api/v1/key")
        .count();
    assert_eq!(key_requests, 1, "OpenRouter: genau ein /key nach Verbunden");
    assert_eq!(
        mock.count("openrouter"),
        2,
        "OpenRouter: Modellliste + /key, sonst nichts"
    );
    for p in ["anthropic", "openai", "ollama"] {
        assert_eq!(mock.count(p), 1, "{p}: nur die Modellliste");
    }
}

// spec: INTEG-001 [M4]
// Zustandsautomat über die Commands: Verbunden/Fehler → Trennen → Nicht verbunden; alle anderen Übergänge sind nicht
// möglich (Trennen ohne Verbindung, Verbinden bei bestehender Verbindung) und erzeugen keinen Request.
#[tokio::test]
async fn only_the_integ_001_transitions_happen_through_the_commands() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    seed(&kc, "openai", "sk-TEST-U03-sm-0001");

    let e = act(&app, json!({"action": "disconnect", "provider": "openai"})).await;
    assert!(e.is_err(), "Trennen ohne Verbindung ist kein Übergang");
    assert_eq!(state(&list(&app).await, "openai"), "disconnected");

    connect_result(&app, "openai").await;
    let n = mock.count("openai");
    let again = act(&app, json!({"action": "connect", "provider": "openai"})).await;
    assert!(
        again.is_err(),
        "Verbinden bei `Verbunden` ist kein Übergang"
    );
    assert_eq!(mock.count("openai"), n, "kein weiterer Test-Request");
    assert_eq!(state(&list(&app).await, "openai"), "connected");

    let view = act(&app, json!({"action": "disconnect", "provider": "openai"}))
        .await
        .unwrap();
    assert_eq!(state(&view, "openai"), "disconnected");
    assert!(account(&view, "openai")["modelCount"].is_null());

    // Fehler → Trennen → Nicht verbunden.
    mock.scenario("openai", "401", 1).await;
    let view = connect_result(&app, "openai").await;
    assert_eq!(state(&view, "openai"), "error");
    let view = act(&app, json!({"action": "disconnect", "provider": "openai"}))
        .await
        .unwrap();
    assert_eq!(state(&view, "openai"), "disconnected");
    assert!(account(&view, "openai")["error"].is_null());
}

// spec: INTEG-001 [M4]
// Ungültiger Schlüssel (HTTP 401) → `Fehler: 401 <Meldung des Anbieters>` für alle drei Schlüssel-Anbieter; genau ein
// Request je Klick (keine Wiederholung).
#[tokio::test]
async fn http_401_reports_code_and_provider_message_after_one_request() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    for p in ["anthropic", "openai", "openrouter"] {
        seed(&kc, p, &format!("sk-TEST-U03-{p}-bad1"));
        mock.scenario(p, "401", 5).await;
        let view = connect_result(&app, p).await;
        assert_eq!(state(&view, p), "error", "{p}");
        assert_eq!(
            account(&view, p)["error"],
            json!({"kind": "http", "status": 401, "message": "Invalid fixture credentials"}),
            "{p}"
        );
        assert_eq!(
            models_requests(&mock, p),
            1,
            "{p}: genau ein Request, keine Wiederholung"
        );
        mock.scenario(p, "ok", 0).await;
    }
    assert_eq!(
        mock.count("openrouter"),
        1,
        "kein /key nach gescheitertem Test"
    );
}

// spec: INTEG-001 [M4]
// HTTP 403 des Anbieters → `Fehler: 403 <Meldung>`; genau ein Request.
#[tokio::test]
async fn http_403_reports_code_and_provider_message_after_one_request() {
    // Ungültiger Schlüssel mit HTTP 403 (Echo-Server; der ai-mock kennt 403 nur als Kontingent- bzw. Regionsfall).
    let dir = tempfile::tempdir().unwrap();
    let echo = u03::Echo::start().await;
    u03::write_settings_for(dir.path(), &echo.url(""), None);
    let kc = std::sync::Arc::new(Keychain::default());
    let app = app_with(dir.path(), kc.clone());
    echo.set(u03::Mode::Fail(403));
    for p in ["anthropic", "openai", "openrouter"] {
        seed(&kc, p, &format!("sk-TEST-U03-{p}-403"));
        let view = connect_result(&app, p).await;
        assert_eq!(state(&view, p), "error", "{p}");
        assert_eq!(
            account(&view, p)["error"],
            json!({"kind": "http", "status": 403, "message": "Incorrect API key provided: (hidden)"}),
            "{p}"
        );
        assert_eq!(echo.keys(p).len(), 1, "{p}: genau ein Request");
    }
}

// spec: INTEG-001 [M4]
// Jedes andere Ergebnis als 2xx → `Fehler: …` (Serverfehler 500), genau ein Request je Klick; kaputte Antwort des Mocks
// führt nicht zu einem Absturz und nicht zu mehr als einem Request.
#[tokio::test]
async fn server_error_and_broken_answer_still_one_request_per_click() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    seed(&kc, "anthropic", "sk-TEST-U03-anthropic-500");
    mock.scenario("anthropic", "500-always", 10).await;
    let view = connect_result(&app, "anthropic").await;
    assert_eq!(state(&view, "anthropic"), "error");
    assert_eq!(account(&view, "anthropic")["error"]["status"], json!(500));
    assert_eq!(
        models_requests(&mock, "anthropic"),
        1,
        "500: genau ein Request"
    );

    seed(&kc, "openai", "sk-TEST-U03-openai-broken");
    mock.scenario("openai", "malformed-json", 10).await;
    let view = connect_result(&app, "openai").await;
    let s = state(&view, "openai");
    assert!(
        s == "error" || s == "connected",
        "genau einer der Zustände: {s}"
    );
    assert_eq!(
        models_requests(&mock, "openai"),
        1,
        "kaputte Antwort: genau ein Request"
    );
}

// spec: INTEG-001 [M4]
// Zwei schnelle Klicks und „Verbinden“ während ein Test läuft: Während des laufenden Tests ist der Status `Verbinde…`;
// weitere Klicks führen keinen zweiten Test-Request aus; „Trennen“ ist währenddessen kein Übergang.
#[tokio::test]
async fn second_click_while_a_test_runs_sends_no_second_request() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    seed(&kc, "openai", "sk-TEST-U03-openai-hold");
    mock.scenario("openai", "hold", 1).await;
    let first = call(
        &app,
        "ai.accountsTest",
        json!({"action": "connect", "provider": "openai"}),
    )
    .await
    .expect("erster Klick");
    for _ in 0..500 {
        if models_requests(&mock, "openai") >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(models_requests(&mock, "openai"), 1, "Test-Request gehalten");
    assert_eq!(
        state(&list(&app).await, "openai"),
        "connecting",
        "`Verbinde…` während des Tests"
    );

    let (a, b) = tokio::join!(
        call(
            &app,
            "ai.accountsTest",
            json!({"action": "connect", "provider": "openai"})
        ),
        call(
            &app,
            "ai.accountsTest",
            json!({"action": "connect", "provider": "openai"})
        ),
    );
    // Ein angenommener Klick darf keinen zweiten Test-Request auslösen.
    for handle in [a, b].into_iter().flatten() {
        let id = handle["opId"].as_str().unwrap().to_string();
        let _ = tokio::time::timeout(Duration::from_millis(300), app.ops().wait(&id)).await;
    }
    let d = call(
        &app,
        "ai.accountsTest",
        json!({"action": "disconnect", "provider": "openai"}),
    )
    .await;
    assert!(d.is_err(), "Trennen während `Verbinde…` ist kein Übergang");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        models_requests(&mock, "openai"),
        1,
        "kein zweiter Test-Request"
    );

    reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(mock.url("/__mock/release"))
        .header("content-type", "application/json")
        .body(json!({"provider": "openai"}).to_string())
        .send()
        .await
        .unwrap();
    let id = first["opId"].as_str().unwrap().to_string();
    let status = app.ops().wait(&id).await.unwrap();
    assert!(status.error.is_none(), "{status:?}");
    assert_eq!(state(&list(&app).await, "openai"), "connected");
    assert_eq!(
        models_requests(&mock, "openai"),
        1,
        "insgesamt genau ein Test-Request"
    );
}

// spec: AI-009 [M4]
// Fehlt der Schlüssel, endet „Verbinden“ im Fehlerzustand mit dem Grund „Schlüssel fehlt“, ohne Request.
#[tokio::test]
async fn connect_without_key_fails_without_request() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    seed(&kc, "anthropic", "   ");
    for p in ["anthropic", "openai", "openrouter"] {
        let view = connect_result(&app, p).await;
        assert_eq!(state(&view, p), "error", "{p}");
        assert_eq!(
            account(&view, p)["error"]["kind"],
            json!("missing-key"),
            "{p}"
        );
        assert_eq!(
            account(&view, p)["key"]["status"],
            json!("missing"),
            "{p}: leerer Eintrag zählt als fehlend"
        );
    }
    assert_eq!(mock.log().len(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// OpenRouter-Kontostand

// spec: AI-005 [M4]
// spec: AI-009 [M4]
// Kontostand nach `Verbunden`: `limit_remaining` direkt (5.80, nicht 10 − 42), `Limit Reset monthly`; ohne Limit
// „unbegrenzt“. `/key` zählt nicht als Test-Request (weiterhin genau ein Request an die Modellliste je Klick).
#[tokio::test]
async fn openrouter_balance_shows_limit_remaining_directly_and_unlimited() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    seed(&kc, "openrouter", "sk-TEST-U03-openrouter-bal");

    mock.scenario("openrouter", "key-periodic", 2).await;
    let view = connect_result(&app, "openrouter").await;
    let b = &account(&view, "openrouter")["balance"];
    assert_eq!(b["limitRemaining"], json!("5.80"), "{b}");
    assert_eq!(b["limitReset"], json!("monthly"));
    assert_eq!(b["unlimited"], json!(false));
    assert_eq!(models_requests(&mock, "openrouter"), 1);
    for other in ["anthropic", "openai", "ollama"] {
        assert!(
            account(&view, other)["balance"].is_null(),
            "Kontostand nur bei OpenRouter"
        );
    }

    act(
        &app,
        json!({"action": "disconnect", "provider": "openrouter"}),
    )
    .await
    .unwrap();
    assert!(
        account(&list(&app).await, "openrouter")["balance"].is_null(),
        "kein Kontostand ohne Verbindung"
    );

    mock.scenario("openrouter", "key-unlimited", 2).await;
    let view = connect_result(&app, "openrouter").await;
    let b = &account(&view, "openrouter")["balance"];
    assert_eq!(b["unlimited"], json!(true), "{b}");
    assert!(b["limitRemaining"].is_null() || b["limitRemaining"] == json!("unbegrenzt"));
    assert_eq!(
        models_requests(&mock, "openrouter"),
        2,
        "ein Test-Request je Klick"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Fähigkeitsmatrix

fn caps(view: &Value, provider: &str, model: &str) -> Value {
    view["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["provider"] == provider && m["model"] == model)
        .unwrap_or_else(|| panic!("{provider}/{model} fehlt in der Matrix"))
        .clone()
}

// spec: AI-001 [M4]
// Fähigkeitsmatrix zeigt die Quellen: Anthropic je Modell aus `capabilities` (fehlend = nicht vorhanden/unbekannt),
// OpenRouter aus `supported_parameters` mit `Prices via API`, OpenAI aus dem Katalog (Responses: Text, Structured Output,
// Vision, Batch; Decisions: Decisions), Ollama Text/Structured Output/Embeddings/Local.
#[tokio::test]
async fn capability_matrix_reflects_the_sources() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    for p in ["anthropic", "openai", "openrouter"] {
        seed(&kc, p, &format!("sk-TEST-U03-{p}-caps"));
    }
    set_ollama_url(&app, json!(mock.url("/ollama")))
        .await
        .unwrap();
    for p in ["anthropic", "openai", "openrouter", "ollama"] {
        connect_result(&app, p).await;
    }
    let view = list(&app).await;

    let a = caps(&view, "anthropic", "mock-claude");
    let c = &a["capabilities"];
    assert_eq!(
        (
            c["text"].clone(),
            c["structuredOutput"].clone(),
            c["vision"].clone(),
            c["batch"].clone()
        ),
        (json!(true), json!(true), json!(true), json!(true)),
        "{a}"
    );
    assert_eq!(
        (
            c["embeddings"].clone(),
            c["decisions"].clone(),
            c["local"].clone()
        ),
        (json!(false), json!(false), json!(false))
    );
    assert_eq!(a["capabilitySource"], json!("live"));
    let ac = caps(&view, "anthropic", "mock-claude-c");
    assert_eq!(ac["capabilities"]["structuredOutput"], json!(false));
    assert_eq!(ac["capabilities"]["vision"], json!(false));
    assert_eq!(ac["capabilities"]["batch"], json!(false));
    let ad = caps(&view, "anthropic", "mock-claude-d");
    assert!(
        ad["capabilitiesKnown"] == json!(false)
            || (ad["capabilities"]["structuredOutput"] == json!(false)
                && ad["capabilities"]["vision"] == json!(false)),
        "ohne `capabilities` gilt die Fähigkeit als nicht vorhanden: {ad}"
    );

    let text = caps(&view, "openrouter", "mock/text");
    assert_eq!(text["capabilities"]["structuredOutput"], json!(true));
    assert_eq!(text["capabilities"]["pricesViaApi"], json!(true));
    assert_eq!(text["capabilitySource"], json!("live"));
    assert_eq!(
        caps(&view, "openrouter", "mock/vision")["capabilities"]["vision"],
        json!(true)
    );
    assert_eq!(
        caps(&view, "openrouter", "mock/text")["capabilities"]["vision"],
        json!(false)
    );
    assert_eq!(
        caps(&view, "openrouter", "mock/embedding")["capabilities"]["structuredOutput"],
        json!(false)
    );

    let rows: Vec<&Value> = view["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["provider"] == "openai" && m["model"] == "gpt-6-luna")
        .collect();
    let resp = rows
        .iter()
        .find(|m| m["endpoint"] == "responses")
        .expect("gpt-6-luna responses");
    let rc = &resp["capabilities"];
    assert_eq!(
        (
            rc["text"].clone(),
            rc["structuredOutput"].clone(),
            rc["vision"].clone(),
            rc["batch"].clone()
        ),
        (json!(true), json!(true), json!(true), json!(true)),
        "{resp}"
    );
    assert_eq!(resp["capabilitySource"], json!("catalog"));
    let dec = rows
        .iter()
        .find(|m| m["endpoint"] == "decisions")
        .expect("gpt-6-luna decisions");
    assert_eq!(dec["capabilities"]["decisions"], json!(true), "{dec}");

    let o = caps(&view, "ollama", "mock-llama");
    let oc = &o["capabilities"];
    assert_eq!(
        (
            oc["text"].clone(),
            oc["structuredOutput"].clone(),
            oc["embeddings"].clone(),
            oc["local"].clone()
        ),
        (json!(true), json!(true), json!(true), json!(true)),
        "{o}"
    );
    assert_eq!(oc["pricesViaApi"], json!(false));
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüssel

// spec: AI-009 [M4]
// spec: INTEG-002 [M4]
// Hinterlegen: Ablage unter Konto `ai.<anbieter>`, Wert ohne Randleerraum als Klartext; Anzeige maskiert
// (`••••••••` + letzte vier Zeichen); ändern überschreibt denselben Eintrag; entfernen löscht ihn; Eingabe nur aus
// Leerraum wird abgelehnt, ohne Schreibvorgang. Kein Ergebnis enthält den Schlüssel.
#[tokio::test]
async fn save_change_remove_key_with_mask_and_whitespace_rules() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    let key = "sk-TEST-U03-save-wxyz";
    for p in ["anthropic", "openai", "openrouter"] {
        let view = base::save_key(&app, p, &format!("  {key}{p}  \t"), true)
            .await
            .unwrap();
        assert_eq!(
            kc.get(&format!("ai.{p}")).as_deref(),
            Some(format!("{key}{p}").as_str()),
            "{p}"
        );
        let k = &account(&view, p)["key"];
        let tail: String = format!("{key}{p}")
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(k["status"], json!("present"));
        assert_eq!(k["source"], json!("keychain"));
        assert_eq!(k["masked"], json!(format!("{MASK}{tail}")), "{p}");
        assert!(
            !view.to_string().contains(key),
            "{p}: Schlüssel in der Antwort"
        );
        assert!(!list(&app).await.to_string().contains(key));
    }
    let writes = kc.writes.load(Ordering::SeqCst);
    assert_eq!(writes, 3);
    // Dienst `OpenSpider` des echten Schlüsselbunds (nur die Konstante; der System-Schlüsselbund wird nie angefasst).
    assert_eq!(
        os_fetch::secrets::KeyringSecretStore::DEFAULT_SERVICE,
        "OpenSpider"
    );

    // Leerraum-Eingabe → abgelehnt, nichts geschrieben, bestehender Schlüssel bleibt.
    let e = base::save_key(&app, "openai", " \t  ", true)
        .await
        .expect_err("Leerraum");
    assert_eq!(e.code, ErrorCode::InvalidInput);
    assert_eq!(
        kc.writes.load(Ordering::SeqCst),
        writes,
        "kein Schreibvorgang"
    );
    assert_eq!(
        kc.get("ai.openai").as_deref(),
        Some(format!("{key}openai").as_str())
    );

    // Ändern überschreibt denselben Eintrag.
    let view = base::save_key(&app, "openai", "sk-TEST-U03-new-1234", true)
        .await
        .unwrap();
    assert_eq!(kc.get("ai.openai").as_deref(), Some("sk-TEST-U03-new-1234"));
    assert_eq!(
        account(&view, "openai")["key"]["masked"],
        json!(format!("{MASK}1234"))
    );

    // Entfernen.
    let view = act(&app, json!({"action": "removeKey", "provider": "openai"}))
        .await
        .unwrap();
    assert_eq!(kc.get("ai.openai"), None);
    assert_eq!(account(&view, "openai")["key"]["status"], json!("missing"));
    let view = connect_result(&app, "openai").await;
    assert_eq!(
        account(&view, "openai")["error"]["kind"],
        json!("missing-key")
    );
    assert_eq!(mock.count("openai"), 0);
}

// spec: INTEG-002 [M4]
// „Schlüssel merken“ an → nach Neustart ohne erneute Eingabe nutzbar; aus → nur in der Sitzung, nach Neustart weg.
#[tokio::test]
async fn remember_on_survives_restart_remember_off_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app1, kc) = app(dir.path(), &mock, true);
    base::save_key(&app1, "anthropic", "sk-TEST-U03-keep-0001", true)
        .await
        .unwrap();
    let view = base::save_key(&app1, "openrouter", "sk-TEST-U03-sess-0002", false)
        .await
        .unwrap();
    assert_eq!(
        account(&view, "openrouter")["key"]["source"],
        json!("session")
    );
    assert_eq!(
        kc.get("ai.openrouter"),
        None,
        "merken aus: nicht im Schlüsselbund"
    );
    // Der Sitzungsschlüssel ist in der Sitzung nutzbar.
    let view = connect_result(&app1, "openrouter").await;
    assert_eq!(state(&view, "openrouter"), "connected");
    drop(app1);

    let app2 = app_with(dir.path(), kc.clone());
    let view = list(&app2).await;
    assert_eq!(
        account(&view, "anthropic")["key"]["status"],
        json!("present")
    );
    assert_eq!(
        account(&view, "openrouter")["key"]["status"],
        json!("missing"),
        "nach Neustart weg"
    );
    let view = connect_result(&app2, "anthropic").await;
    assert_eq!(
        state(&view, "anthropic"),
        "connected",
        "ohne erneute Eingabe nutzbar"
    );
}

// spec: INTEG-002 [M4]
// spec: AI-009 [M4]
// Gesperrter Schlüsselbund: verständliche Meldung (ohne Schlüssel), Schlüssel gilt für die Sitzung und ist nutzbar.
#[tokio::test]
async fn locked_keychain_gives_message_and_session_key() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    kc.locked.store(true, Ordering::SeqCst);
    let view = list(&app).await;
    assert_eq!(
        account(&view, "openai")["key"]["status"],
        json!("keychain-unavailable")
    );
    let r = base::save_key(&app, "openai", "sk-TEST-U03-locked-9876", true).await;
    let e = r.expect_err("Meldung bei gesperrtem Schlüsselbund");
    assert!(
        !format!("{e:?}").contains("sk-TEST-U03-locked"),
        "Meldung ohne Schlüssel"
    );
    assert!(
        e.detail.as_deref().is_some_and(|d| !d.is_empty()) || !e.message_key.is_empty(),
        "verständliche Meldung"
    );
    let view = list(&app).await;
    assert_eq!(account(&view, "openai")["key"]["source"], json!("session"));
    assert_eq!(
        account(&view, "openai")["key"]["masked"],
        json!(format!("{MASK}9876"))
    );
    let view = connect_result(&app, "openai").await;
    assert_eq!(
        state(&view, "openai"),
        "connected",
        "Sitzungsschlüssel nutzbar"
    );
}

// spec: AI-009 [M4]
// Vorrang Sitzung vor Schlüsselbund (ohne Umgebungsvariable; die Umgebung prüft `acceptance_u03_env.rs`): Anzeige und
// gesendeter Schlüssel kommen aus der Sitzung; ohne Sitzung aus dem Schlüsselbund.
#[tokio::test]
async fn session_key_wins_over_keychain_and_reaches_the_test_request() {
    let dir = tempfile::tempdir().unwrap();
    let echo = u03::Echo::start().await;
    u03::write_settings_for(dir.path(), &echo.url(""), None);
    let kc = std::sync::Arc::new(Keychain::default());
    let app = app_with(dir.path(), kc.clone());
    base::save_key(&app, "openai", "sk-TEST-U03-session-AAAA", false)
        .await
        .unwrap();
    seed(&kc, "openai", "sk-TEST-U03-keychain-BBBB");
    let view = list(&app).await;
    assert_eq!(account(&view, "openai")["key"]["source"], json!("session"));
    assert_eq!(
        account(&view, "openai")["key"]["masked"],
        json!(format!("{MASK}AAAA"))
    );
    connect_result(&app, "openai").await;
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-U03-session-AAAA".to_string())]
    );

    act(&app, json!({"action": "removeKey", "provider": "openai"}))
        .await
        .unwrap();
    seed(&kc, "openai", "sk-TEST-U03-keychain-BBBB");
    echo.clear();
    let view = connect_result(&app, "openai").await;
    assert_eq!(account(&view, "openai")["key"]["source"], json!("keychain"));
    assert_eq!(
        echo.keys("openai"),
        vec![Some("sk-TEST-U03-keychain-BBBB".to_string())]
    );
}

// spec: AI-009 [M4]
// Ollama braucht keinen Schlüssel: kein Schlüsselfeld-Zustand „fehlt“, ein Schlüssel für Ollama wird nicht angenommen
// und nichts geschrieben.
#[tokio::test]
async fn ollama_has_no_key() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    let view = list(&app).await;
    assert_ne!(account(&view, "ollama")["key"]["status"], json!("missing"));
    let r = base::save_key(&app, "ollama", "sk-TEST-U03-ollama-0000", true).await;
    assert!(r.is_err());
    assert_eq!(kc.writes.load(Ordering::SeqCst), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Ollama-Server-URL

// spec: AI-006 [M4]
// spec: INTEG-160 [M4]
// Server-URL über `settings.set` (gemeinsames Feld): Standard `http://localhost:11434`; eigene URL (auch mit
// Schrägstrich am Ende) verbindet; unerreichbarer Server → `Fehler: Server nicht erreichbar (<URL>)`; URL ohne Schema wird
// nicht als gültige Server-URL übernommen; die Einstellung übersteht einen Neustart.
#[tokio::test]
async fn ollama_server_url_default_custom_trailing_slash_unreachable_and_no_scheme() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let (app, kc) = app(dir.path(), &mock, true);
    let view = list(&app).await;
    let o = account(&view, "ollama");
    assert_eq!(
        o["serverUrl"].as_str().or(o["defaultServerUrl"].as_str()),
        Some("http://localhost:11434"),
        "Standard nach INTEG-160"
    );

    set_ollama_url(&app, json!(format!("{}/", mock.url("/ollama"))))
        .await
        .unwrap();
    let view = connect_result(&app, "ollama").await;
    assert_eq!(
        state(&view, "ollama"),
        "connected",
        "mit Schrägstrich am Ende: {view}"
    );
    assert_eq!(account(&view, "ollama")["modelCount"], json!(1));
    assert_eq!(models_requests(&mock, "ollama"), 1);
    act(&app, json!({"action": "disconnect", "provider": "ollama"}))
        .await
        .unwrap();

    // Unerreichbar: Port, auf dem niemand lauscht.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let url = format!("http://{closed}");
    set_ollama_url(&app, json!(url)).await.unwrap();
    let view = connect_result(&app, "ollama").await;
    assert_eq!(state(&view, "ollama"), "error");
    assert_eq!(
        account(&view, "ollama")["error"],
        json!({"kind": "unreachable", "url": url}),
        "Meldung nach INTEG-160 mit URL"
    );
    act(&app, json!({"action": "disconnect", "provider": "ollama"}))
        .await
        .unwrap();

    // Ohne Schema: kein gültiger Wert; gespeichert bleibt der vorige.
    let r = set_ollama_url(&app, json!("localhost:11434")).await;
    let after = list(&app).await;
    match r {
        Err(e) => {
            assert_eq!(e.code, ErrorCode::InvalidInput);
            assert_eq!(
                account(&after, "ollama")["serverUrl"],
                json!(url),
                "nichts gespeichert"
            );
        }
        Ok(_) => {
            // Falls normalisiert wird, muss eine verbindbare http-URL entstehen (kein stilles Speichern von Unsinn).
            let s = account(&after, "ollama")["serverUrl"]
                .as_str()
                .unwrap_or("")
                .to_string();
            assert!(
                s.starts_with("http://") || s.starts_with("https://"),
                "ohne Schema gespeichert: {s}"
            );
        }
    }

    // Neustart: die URL bleibt (gemeinsames Feld der App-Einstellungen).
    set_ollama_url(&app, json!(mock.url("/ollama")))
        .await
        .unwrap();
    drop(app);
    let app2 = app_with(dir.path(), kc);
    let view = list(&app2).await;
    assert_eq!(
        account(&view, "ollama")["serverUrl"],
        json!(mock.url("/ollama"))
    );
    // Zurück auf Standard (`null`).
    set_ollama_url(&app2, Value::Null).await.unwrap();
    let view = list(&app2).await;
    let o = account(&view, "ollama");
    assert_eq!(
        o["serverUrl"].as_str().or(o["defaultServerUrl"].as_str()),
        Some("http://localhost:11434")
    );
}
