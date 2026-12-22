//! M4-U03: KI-Konten in der App gegen den ai-mock (Schlüssel nur erfunden, Mock-Schlüsselbund, nie der Schlüsselbund des
//! Systems). `ai.accountsList`/`ai.accountsTest`: Schalter aus, Schlüssel hinterlegen/ändern/entfernen mit Leerraumregel,
//! „Verbinden“ nach INTEG-001 für die vier KI-Einträge (Zustände, genau ein Test-Request, 30-s-Frist, 401), Modellanzahl,
//! Kontostand (AI-005), Fähigkeitsmatrix (AI-001), Preisüberschreibungen (AI-010), Server-URL von Ollama (AI-006).
#[path = "ai_accounts_support.rs"]
mod support;

use std::sync::atomic::Ordering;

use os_app::ErrorCode;
use serde_json::{json, Value};
use support::*;

// spec: AI-009 [M4]
// spec: INTEG-001 [M4]
// Schalter „KI (Vorschau)“ aus: beide Konto-Commands antworten mit dem Fehler der übrigen KI-Commands, keine Aktion
// wirkt, kein Request geht hinaus.
#[tokio::test]
async fn switch_off_answers_like_the_other_ai_commands() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = app(home.path(), &mock, false);
    let reference = call(&app, "ai.decisionsRun", Value::Null)
        .await
        .expect_err("ai.decisionsRun mit Schalter aus");
    let list = call(&app, "ai.accountsList", Value::Null)
        .await
        .expect_err("Schalter aus");
    assert_eq!(list.code, ErrorCode::Unsupported);
    assert_eq!(list.message_key, "err-ai-preview-off");
    assert_eq!(
        (list.code, list.message_key.as_str()),
        (reference.code, reference.message_key.as_str())
    );
    for args in [
        json!({"action": "connect", "provider": "openrouter"}),
        json!({"action": "saveKey", "provider": "openai", "key": KEY}),
        json!({"action": "resetPrices"}),
        json!({}),
    ] {
        let err = call(&app, "ai.accountsTest", args.clone())
            .await
            .expect_err("Schalter aus");
        assert_eq!(err.message_key, "err-ai-preview-off", "{args}");
    }
    assert_eq!(keychain.writes.load(Ordering::SeqCst), 0);
    assert_eq!(mock.log().len(), 0);
}

// spec: AI-009 [M4]
// spec: INTEG-002 [M4]
// Ablage Dienst `OpenSpider`, Konto `ai.<anbieter>`, Wert Klartext; Leerraum am Rand entfernt; Eingabe nur aus Leerraum
// abgelehnt ohne Schreibvorgang; Anzeige maskiert; Schlüssel ändern ersetzt, entfernen löscht; kein Schlüssel in der
// Antwort.
#[tokio::test]
async fn keys_are_stored_masked_trimmed_replaced_and_removed() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = app(home.path(), &mock, true);

    let view = save_key(&app, "openai", &format!("  {KEY}  "), true)
        .await
        .unwrap();
    assert_eq!(keychain.get("ai.openai").as_deref(), Some(KEY));
    let key = &account(&view, "openai")["key"];
    assert_eq!(key["status"], "present");
    assert_eq!(key["source"], "keychain");
    assert_eq!(key["masked"], "••••••••-009");
    assert!(!view.to_string().contains(KEY), "{view}");
    assert!(!list(&app).await.to_string().contains(KEY));

    let writes = keychain.writes.load(Ordering::SeqCst);
    let err = save_key(&app, "openai", "   ", true).await.unwrap_err();
    assert_eq!(err.message_key, "err-ai-key-empty");
    assert_eq!(
        keychain.writes.load(Ordering::SeqCst),
        writes,
        "kein Schreibvorgang"
    );
    assert_eq!(keychain.get("ai.openai").as_deref(), Some(KEY));

    save_key(&app, "openai", "sk-TEST-AI-009-NEU1", true)
        .await
        .unwrap();
    assert_eq!(
        keychain.get("ai.openai").as_deref(),
        Some("sk-TEST-AI-009-NEU1")
    );
    assert_eq!(
        account(&list(&app).await, "openai")["key"]["masked"],
        "••••••••NEU1"
    );

    let view = act(&app, json!({"action": "removeKey", "provider": "openai"}))
        .await
        .unwrap();
    assert_eq!(keychain.get("ai.openai"), None);
    assert_eq!(account(&view, "openai")["key"]["status"], "missing");
    // Ollama braucht keinen Schlüssel.
    assert_eq!(account(&view, "ollama")["key"]["status"], "not-required");
    let err = save_key(&app, "ollama", KEY, true).await.unwrap_err();
    assert_eq!(err.message_key, "err-ai-account-no-key");
}

// spec: INTEG-002 [M4]
// „Schlüssel merken“ aus: nur für die Sitzung (kein Eintrag im Schlüsselbund), nach einem Neustart nicht mehr vorhanden;
// gesperrter Schlüsselbund → verständliche Meldung, der Schlüssel gilt für die Sitzung.
#[tokio::test]
async fn remember_off_and_locked_keychain_keep_the_key_for_the_session_only() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = app(home.path(), &mock, true);
    let view = save_key(&app, "anthropic", KEY, false).await.unwrap();
    assert_eq!(keychain.get("ai.anthropic"), None);
    assert_eq!(account(&view, "anthropic")["key"]["source"], "session");
    let connected = connect(&app, "anthropic").await;
    assert_eq!(account(&connected, "anthropic")["state"], "connected");
    drop(app);
    let restarted = app_with(home.path(), keychain.clone());
    assert_eq!(
        account(&list(&restarted).await, "anthropic")["key"]["status"],
        "missing"
    );

    keychain.locked.store(true, Ordering::SeqCst);
    let err = save_key(&restarted, "openrouter", KEY, true)
        .await
        .unwrap_err();
    assert_eq!(err.message_key, "err-ai-keychain-session");
    assert!(!format!("{err:?}").contains(KEY));
    let view = list(&restarted).await;
    let key = &account(&view, "openrouter")["key"];
    assert_eq!(key["status"], "present");
    assert_eq!(key["source"], "session");
    keychain.locked.store(false, Ordering::SeqCst);
    assert_eq!(keychain.get("ai.openrouter"), None);
}

// spec: INTEG-001 [M4]
// spec: AI-009 [M4]
// Für alle vier KI-Einträge: `Nicht verbunden` → „Verbinden“ → `Verbunden` nach genau einem Test-Request (Modellliste),
// danach Anzahl der Modelle; „Trennen“ → `Nicht verbunden`; andere Übergänge werden abgelehnt. OpenRouter lädt danach den
// Kontostand über einen zweiten Request an `/key`, der nicht als Test-Request zählt.
#[tokio::test]
async fn connect_runs_exactly_one_test_request_per_click_for_all_four_entries() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": mock.url("/ollama")}}}}}),
    )
    .await
    .unwrap();
    for p in ["anthropic", "openai", "openrouter"] {
        save_key(&app, p, KEY, true).await.unwrap();
    }
    let view = list(&app).await;
    assert_eq!(
        view["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["provider"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["anthropic", "openai", "openrouter", "ollama", "gemini"],
        "ab 1.2: fünf KI-Einträge"
    );
    let expected = [
        ("anthropic", "/anthropic/v1/models", 4),
        ("openai", "/openai/v1/models", 2),
        ("openrouter", "/openrouter/api/v1/models", 8),
        ("ollama", "/ollama/api/tags", 1),
    ];
    for (p, path, models) in expected {
        assert_eq!(account(&view, p)["state"], "disconnected", "{p}");
        let before = mock.count(p);
        let after = connect(&app, p).await;
        let acc = account(&after, p);
        assert_eq!(acc["state"], "connected", "{p}: {acc}");
        assert_eq!(acc["modelCount"], models, "{p}");
        let requests: Vec<_> = mock.log().into_iter().skip(before).collect();
        let tests: Vec<_> = requests
            .iter()
            .filter(|r| r.path.starts_with(path))
            .collect();
        assert_eq!(tests.len(), 1, "{p}: genau ein Test-Request");
        let others: Vec<_> = requests
            .iter()
            .filter(|r| r.path.starts_with(&format!("/{p}/")) && !r.path.starts_with(path))
            .map(|r| r.path.clone())
            .collect();
        if p == "openrouter" {
            assert_eq!(others, ["/openrouter/api/v1/key"], "zweiter Request /key");
            assert!(acc["balance"].is_object(), "{acc}");
        } else {
            assert!(others.is_empty(), "{p}: {others:?}");
        }
        // Verbinden aus `Verbunden` ist kein erlaubter Übergang.
        let err = call(
            &app,
            "ai.accountsTest",
            json!({"action": "connect", "provider": p}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message_key, "err-ai-account-state");
    }
    // Die Live-Listen erreichen die Modellwahl (AI-011, `ai.settingsGet`).
    let settings = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    for p in ["anthropic", "openrouter", "ollama"] {
        assert_eq!(settings["listsLoaded"][p], true, "{p}");
    }
    let view = act(
        &app,
        json!({"action": "disconnect", "provider": "openrouter"}),
    )
    .await
    .unwrap();
    let acc = account(&view, "openrouter");
    assert_eq!(acc["state"], "disconnected");
    assert_eq!(acc["modelCount"], Value::Null);
    assert_eq!(view["live"]["openrouter"], false);
    let err = call(
        &app,
        "ai.accountsTest",
        json!({"action": "disconnect", "provider": "openrouter"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.message_key, "err-ai-account-state");
}

// spec: INTEG-001 [M4]
// Ungültiger Schlüssel (HTTP 401 des Anbieters) → `Fehler: <HTTP-Code> <Meldung des Anbieters>`, genau ein Request; aus
// `Fehler` führt nur „Trennen“ zurück. Ohne Schlüssel endet „Verbinden“ ohne Request im Fehler.
#[tokio::test]
async fn http_401_ends_in_the_error_state_with_code_and_provider_message() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    for p in ["anthropic", "openai", "openrouter"] {
        let missing = connect(&app, p).await;
        assert_eq!(account(&missing, p)["state"], "error");
        assert_eq!(account(&missing, p)["error"]["kind"], "missing-key");
        act(&app, json!({"action": "disconnect", "provider": p}))
            .await
            .unwrap();
        save_key(&app, p, KEY, true).await.unwrap();
        mock.scenario(p, "401", 1).await;
        let before = mock.count(p);
        let view = connect(&app, p).await;
        let acc = account(&view, p);
        assert_eq!(acc["state"], "error", "{p}: {acc}");
        assert_eq!(acc["error"]["kind"], "http", "{p}: {acc}");
        assert_eq!(acc["error"]["status"], 401, "{p}: {acc}");
        assert!(
            acc["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Invalid fixture credentials"),
            "{p}: {acc}"
        );
        assert_eq!(
            mock.count(p) - before,
            1,
            "{p}: genau ein Request, keine Wiederholung"
        );
        let err = call(
            &app,
            "ai.accountsTest",
            json!({"action": "connect", "provider": p}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message_key, "err-ai-account-state");
        let view = act(&app, json!({"action": "disconnect", "provider": p}))
            .await
            .unwrap();
        assert_eq!(account(&view, p)["state"], "disconnected");
        assert_eq!(account(&view, p)["error"], Value::Null);
    }
}

// spec: INTEG-001 [M4]
// Antwortet der Test-Request nicht innerhalb von 30 s → `Fehler: Zeitüberschreitung nach 30 s` (Testuhr: die Frist läuft
// mit pausierter Zeit ab, ohne 30 s zu warten). Während des Tests zeigt die Liste `Verbinde…`.
#[tokio::test(start_paused = true)]
async fn a_hanging_test_request_times_out_after_30_seconds() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    mock.scenario("openrouter", "hang", 1).await;
    let handle = call(
        &app,
        "ai.accountsTest",
        json!({"action": "connect", "provider": "openrouter"}),
    )
    .await
    .unwrap();
    assert_eq!(
        account(&list(&app).await, "openrouter")["state"],
        "connecting"
    );
    let id = handle["opId"].as_str().unwrap().to_string();
    let status = app.ops().wait(&id).await.unwrap();
    let acc = account(status.result.as_ref().unwrap(), "openrouter").clone();
    assert_eq!(acc["state"], "error", "{acc}");
    assert_eq!(acc["error"], json!({"kind": "timeout", "seconds": 30}));
    assert!(mock.count("openrouter") <= 1);
}

// spec: AI-005 [M4]
// Kontostand: Mock `/key` mit `limit = 10`, `usage = 42.00`, `limit_remaining = 5.80`, `limit_reset = "monthly"` →
// `Limit Remaining 5.80` (nicht 10 − 42), `Limit Reset monthly`; Variante ohne Limit → unbegrenzt.
#[tokio::test]
async fn openrouter_balance_shows_limit_remaining_directly_and_unlimited() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    mock.scenario("openrouter", "key-periodic", 2).await;
    let view = connect(&app, "openrouter").await;
    let b = &account(&view, "openrouter")["balance"];
    assert_eq!(b["limitRemaining"], "5.80", "{b}");
    assert_eq!(b["limitReset"], "monthly");
    assert_eq!(b["limit"], "10.00");
    assert_eq!(b["usageTotal"], "42.00");
    assert_eq!(b["usageDay"], "1.50");
    assert_eq!(b["usageWeek"], "7.25");
    assert_eq!(b["usageMonth"], "30.00");
    assert_eq!(b["unlimited"], false);

    act(
        &app,
        json!({"action": "disconnect", "provider": "openrouter"}),
    )
    .await
    .unwrap();
    mock.scenario("openrouter", "key-unlimited", 2).await;
    let view = connect(&app, "openrouter").await;
    let b = &account(&view, "openrouter")["balance"];
    assert_eq!(b["unlimited"], true, "{b}");
    assert_eq!(b["limitRemaining"], Value::Null);
}

// spec: AI-005 [M4]
// Modellauswahl: Preise von USD je Token in USD je 1 Mio. (`"0.000003"` → `3.00`), `Per Request $ 0.0010`,
// `Per Image $ 0.0020`, Kontext, `Long Context From 1000` für `M-LC`; 8 Modelle, 3 ohne Structured Output, 2 mit
// Vision (Fixture `openrouter-models.json`). Preisquelle `api`.
#[tokio::test]
async fn openrouter_model_rows_carry_the_price_columns_and_capabilities() {
    let mock = Mock::start().await;
    mock.mock
        .set_models("openrouter", fixture("openrouter-models.json"));
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    let view = connect(&app, "openrouter").await;
    assert_eq!(account(&view, "openrouter")["modelCount"], 8);
    let priced = model(&view, "openrouter", "fx/priced", "chat-completions");
    assert_eq!(priced["price"]["inputPerMillion"], "3.00");
    assert_eq!(priced["price"]["outputPerMillion"], "15.00");
    assert_eq!(priced["price"]["source"], "api");
    assert_eq!(priced["context"], 128000);
    let fees = model(&view, "openrouter", "fx/fees-vision", "chat-completions");
    assert_eq!(fees["price"]["perRequest"], "0.0010");
    assert_eq!(fees["price"]["perImage"], "0.0020");
    let lc = model(&view, "openrouter", "fx/m-lc", "chat-completions");
    assert_eq!(lc["price"]["longContextFrom"], 1000);
    let rows: Vec<&Value> = view["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["provider"] == "openrouter")
        .collect();
    assert_eq!(rows.len(), 8);
    assert_eq!(
        rows.iter()
            .filter(|m| m["capabilities"]["structuredOutput"] == false)
            .count(),
        3
    );
    assert_eq!(
        rows.iter()
            .filter(|m| m["capabilities"]["vision"] == true)
            .count(),
        2
    );
    assert!(rows
        .iter()
        .all(|m| m["capabilities"]["pricesViaApi"] == true && m["live"] == true));
}

// spec: AI-005 [M4]
// Spalte `Long Context From` mit der Mock-Liste aus 08 (Nachtrag Q00): `M-LC` = `mock/global-a` → 1000.
#[tokio::test]
async fn long_context_from_of_the_mock_list() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    let view = connect(&app, "openrouter").await;
    let lc = model(&view, "openrouter", "mock/global-a", "chat-completions");
    assert_eq!(lc["price"]["longContextFrom"], 1000, "{lc}");
    let plain = model(&view, "openrouter", "mock/text", "chat-completions");
    assert_eq!(plain["price"]["longContextFrom"], Value::Null);
}

// spec: AI-001 [M4]
// Fähigkeitsmatrix: Anzeige der Quellen – Anthropic live aus `capabilities` (fehlt das Objekt: unbekannt), OpenRouter
// live (`Prices via API`), OpenAI aus dem Katalog, Ollama `Local`.
#[tokio::test]
async fn capability_matrix_shows_the_sources_of_each_provider() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": mock.url("/ollama")}}}}}),
    )
    .await
    .unwrap();
    for p in ["anthropic", "openai", "openrouter"] {
        save_key(&app, p, KEY, true).await.unwrap();
    }
    for p in ["anthropic", "openai", "openrouter", "ollama"] {
        connect(&app, p).await;
    }
    let view = list(&app).await;
    let a = model(&view, "anthropic", "mock-claude", "messages");
    assert_eq!(a["capabilitySource"], "live");
    assert_eq!(
        a["capabilities"],
        json!({"text": true, "structuredOutput": true, "vision": true, "embeddings": false, "decisions": false, "batch": true, "pricesViaApi": false, "local": false})
    );
    let c = model(&view, "anthropic", "mock-claude-c", "messages");
    assert_eq!(c["capabilities"]["structuredOutput"], false);
    assert_eq!(c["capabilities"]["vision"], false);
    let d = model(&view, "anthropic", "mock-claude-d", "messages");
    assert_eq!(d["capabilitiesKnown"], false);
    let luna = model(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(luna["capabilitySource"], "catalog");
    assert_eq!(luna["capabilities"]["structuredOutput"], true);
    assert_eq!(luna["live"], true);
    let decisions = model(&view, "openai", "gpt-6-luna", "decisions");
    assert_eq!(decisions["capabilities"]["decisions"], true);
    let vision = model(&view, "openrouter", "mock/vision", "chat-completions");
    assert_eq!(vision["capabilities"]["vision"], true);
    assert_eq!(vision["capabilities"]["pricesViaApi"], true);
    let llama = model(&view, "ollama", "mock-llama", "chat-completions");
    assert_eq!(llama["capabilities"]["local"], true);
    assert_eq!(llama["capabilities"]["text"], true);
}

// spec: AI-010 [M4]
// Preisdialog: Nutzerüberschreibung je (Modell, Endpunkt) hat Vorrang vor Tabelle und API, gilt über einen Neustart;
// „Preise zurücksetzen“ entfernt sie. Ein Modell ohne Preis („Preis unbekannt“) erhält durch Eingabe einen Preis.
#[tokio::test]
async fn user_override_wins_persists_and_reset_removes_it() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = app(home.path(), &mock, true);
    save_key(&app, "openai", KEY, true).await.unwrap();
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    connect(&app, "openai").await;
    let view = connect(&app, "openrouter").await;
    let luna = model(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(luna["price"]["source"], "table");
    assert_eq!(luna["price"]["inputPerMillion"], "0.10");
    assert_eq!(luna["price"]["verifiedAt"], json!(luna_verified_at()));
    let unpriced = model(&view, "openai", "mock-embedding", "responses");
    assert_eq!(unpriced["price"], Value::Null, "Preis unbekannt");
    let lookup = os_app::commands::ai_accounts::price_lookup(&app).unwrap();
    assert!(lookup
        .rates("openai", "mock-embedding", "responses")
        .is_none());

    let set = |m: &str, e: &str, provider: &str, input: &str| {
        json!({"action": "setPrice", "provider": provider, "model": m, "endpoint": e,
               "price": {"inputPerMillion": input, "outputPerMillion": "2"}})
    };
    act(&app, set("gpt-6-luna", "responses", "openai", "9"))
        .await
        .unwrap();
    act(
        &app,
        set("mock/text", "chat-completions", "openrouter", "7.5"),
    )
    .await
    .unwrap();
    let view = act(&app, set("mock-embedding", "responses", "openai", "0.02"))
        .await
        .unwrap();
    let luna = model(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(luna["price"]["source"], "user");
    assert_eq!(luna["price"]["inputPerMillion"], "9.00");
    assert_eq!(luna["price"]["outputPerMillion"], "2.00");
    assert_eq!(
        luna["price"]["cacheReadPerMillion"], "0.01",
        "nicht überschriebene Felder bleiben"
    );
    assert_eq!(luna["overridden"], true);
    assert_eq!(
        model(&view, "openai", "gpt-6-luna", "decisions")["price"]["source"],
        "table",
        "anderer Endpunkt unverändert"
    );
    let text = model(&view, "openrouter", "mock/text", "chat-completions");
    assert_eq!(text["price"]["source"], "user", "Nutzer vor API");
    assert_eq!(text["price"]["inputPerMillion"], "7.50");
    let unpriced = model(&view, "openai", "mock-embedding", "responses");
    assert_eq!(unpriced["price"]["inputPerMillion"], "0.02");
    // Die Preise für Voranschlag und Lauf (bereit für `RunEnv::prices`) enthalten die Eingabe.
    let lookup = os_app::commands::ai_accounts::price_lookup(&app).unwrap();
    let rates = lookup
        .rates("openai", "mock-embedding", "responses")
        .unwrap();
    assert_eq!(rates.input_pico, 20_000);
    assert_eq!(rates.source, os_ai::cost::PriceSource::User);
    assert_eq!(
        lookup
            .rates("openai", "gpt-6-luna", "responses")
            .unwrap()
            .input_pico,
        9_000_000
    );

    for bad in ["-1", "abc", "1,5"] {
        let err = call(
            &app,
            "ai.accountsTest",
            set("gpt-6-luna", "responses", "openai", bad),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message_key, "err-ai-price-invalid", "{bad}");
    }

    drop(app);
    let app = app_with(home.path(), keychain);
    let view = list(&app).await;
    assert_eq!(
        model(&view, "openai", "gpt-6-luna", "responses")["price"]["source"],
        "user"
    );

    let view = act(&app, json!({"action": "resetPrices"})).await.unwrap();
    let luna = model(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(luna["price"]["source"], "table");
    assert_eq!(luna["price"]["inputPerMillion"], "0.10");
    assert_eq!(luna["overridden"], false);
    assert!(view["models"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["overridden"] == false));
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(home.path().join("ai-price-overrides.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(stored, json!([]));
}

// spec: AI-006 [M4]
// Server-URL von Ollama: `settings.set` nimmt `aiApp.providerEndpoints.ollama.baseUrl` an (gemeinsames Feld, gilt ohne
// weitere Eingabe auch für die KI-Läufe), lehnt ungültige URLs ab; nicht erreichbarer Server →
// `Fehler: Server nicht erreichbar (<URL>)`. Die übrigen Anbieter bleiben in 1.1 unverändert (N01 E7).
#[tokio::test]
async fn ollama_server_url_is_the_shared_setting_and_unreachable_is_reported() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    let view = list(&app).await;
    assert_eq!(
        account(&view, "ollama")["defaultServerUrl"],
        "http://localhost:11434"
    );
    assert_eq!(account(&view, "ollama")["serverUrl"], Value::Null);

    let closed = "http://127.0.0.1:9";
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": closed}}}}}),
    )
    .await
    .unwrap();
    let view = connect(&app, "ollama").await;
    let acc = account(&view, "ollama");
    assert_eq!(acc["serverUrl"], closed);
    assert_eq!(acc["state"], "error");
    assert_eq!(acc["error"], json!({"kind": "unreachable", "url": closed}));

    act(&app, json!({"action": "disconnect", "provider": "ollama"}))
        .await
        .unwrap();
    let url = mock.url("/ollama");
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": url}}}}}),
    )
    .await
    .unwrap();
    // Dieselbe Einstellung nutzt der KI-Lauf (`ProviderSetup` der Läufe).
    let setup = os_ai::run::ProviderSetup::from_store(
        &os_app::commands::ai_accounts::key_store(&app),
        &app.settings_snapshot().ai_app,
    );
    assert_eq!(setup.base_urls.get("ollama"), Some(&url));
    let view = connect(&app, "ollama").await;
    assert_eq!(account(&view, "ollama")["state"], "connected");
    assert_eq!(account(&view, "ollama")["modelCount"], 1);

    for bad in ["ftp://example.test", "localhost:11434", "http://"] {
        let err = call(
            &app,
            "settings.set",
            json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": bad}}}}}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message_key, "err-invalid-setting", "{bad}");
    }
    assert_eq!(
        app.settings_snapshot().ai_app.provider_endpoints["ollama"].base_url,
        Some(url)
    );
    let err = call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"openai": {"baseUrl": "http://127.0.0.1:9"}}}}}),
    )
    .await;
    // OpenAI ist in diesem Test schon eingetragen (Basis-URL auf den Mock); ein Anbieter, den die App nicht kennt, wird abgelehnt.
    assert!(err.is_ok());
    let err = call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"unbekannt": {"baseUrl": "http://127.0.0.1:9"}}}}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.message_key, "err-unknown-setting");
}

/// `verified_at` des ausgelieferten Tabelleneintrags (`openai`, `gpt-6-luna`, `responses`).
fn luna_verified_at() -> String {
    let doc: Value = serde_json::from_str(os_ai::catalog::pricing::BUNDLED_PRICING).unwrap();
    doc["prices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["model"] == "gpt-6-luna" && e["endpoint"] == "responses")
        .unwrap()["verified_at"]
        .as_str()
        .unwrap()
        .to_string()
}

// spec: AI-009 [M4]
// Fehlt für eine konfigurierte Aufgabe der Schlüssel: die Aufgaben zeigen `Error: Missing API key`; nach dem Hinterlegen
// über die Konten nicht mehr, nach dem Entfernen wieder.
#[tokio::test]
async fn task_rows_follow_the_keys_entered_in_the_accounts() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, _keychain) = app(home.path(), &mock, true);
    let statuses = |v: &Value| -> Vec<String> {
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["status"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    let before = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    assert!(
        statuses(&before)
            .iter()
            .all(|s| s == "Error: Missing API key"),
        "{before}"
    );
    save_key(&app, "openai", KEY, true).await.unwrap();
    let with_key = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    assert!(
        statuses(&with_key)
            .iter()
            .all(|s| s != "Error: Missing API key"),
        "{with_key}"
    );
    act(&app, json!({"action": "removeKey", "provider": "openai"}))
        .await
        .unwrap();
    let after = call(&app, "ai.settingsGet", Value::Null).await.unwrap();
    assert!(statuses(&after)
        .iter()
        .all(|s| s == "Error: Missing API key"));
}

// spec: AI-009 [M4]
// spec: INTEG-002 [M4]
// Dateisystem-Scan nach `sk-TEST-AI-009` über das Datenverzeichnis der App (Einstellungen, Profile, Preisdatei, Logs)
// nach Hinterlegen (merken an und aus), Verbinden, Preiseingabe und Neustart → 0 Treffer.
#[tokio::test]
async fn no_key_appears_in_any_file_of_the_data_directory() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let (app, keychain) = app(home.path(), &mock, true);
    save_key(&app, "openrouter", KEY, true).await.unwrap();
    save_key(&app, "anthropic", &format!("{KEY}-SESSION"), false)
        .await
        .unwrap();
    connect(&app, "openrouter").await;
    connect(&app, "anthropic").await;
    act(
        &app,
        json!({"action": "setPrice", "provider": "openrouter", "model": "mock/text", "endpoint": "chat-completions",
               "price": {"inputPerMillion": "1"}}),
    )
    .await
    .unwrap();
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"providerEndpoints": {"ollama": {"baseUrl": mock.url("/ollama")}}}}}),
    )
    .await
    .unwrap();
    drop(app);
    let _restarted = app_with(home.path(), keychain);
    assert_eq!(
        files_containing(home.path(), KEY),
        Vec::<std::path::PathBuf>::new()
    );
    // Gegenprobe: der Scan findet einen Wert, der tatsächlich in einer Datei steht.
    assert!(!files_containing(home.path(), "mock/text").is_empty());
}

// spec: AI-010 [M4]
// Hinweis „Preis möglicherweise veraltet“: Zeilen des Kostenvoranschlags, deren Tabellenpreis (`verified_at` des
// ausgelieferten Eintrags) älter als 120 Tage ist, tragen `priceStale`; genau 120 Tage gelten noch als aktuell; Zeilen ohne
// Preis nie.
#[tokio::test]
async fn stale_table_prices_are_marked_in_the_estimate_rows() {
    use os_app::commands::ai_accounts::stale_models;
    use os_app::commands::ai_cost::mark_stale_prices;
    let mock = Mock::start().await;
    let verified =
        os_model::Timestamp::from_db(&format!("{}T12:00:00.000Z", luna_verified_at())).unwrap();
    let day = std::time::Duration::from_secs(86_400);
    for (days, stale) in [(120u32, false), (121, true)] {
        let date = verified.plus(day * days).to_db()[..10].to_string();
        let home = tempfile::tempdir().unwrap();
        write_settings(home.path(), &mock, true);
        let clock = std::sync::Arc::new(os_model::ManualClock::new(
            os_model::Timestamp::from_db(&format!("{date}T12:00:00.000Z")).unwrap(),
        ));
        let app = os_app::App::new(
            os_app::AppConfig::new(home.path())
                .with_secrets(std::sync::Arc::new(Keychain::default()))
                .with_clock(clock),
        )
        .unwrap();
        let models = stale_models(&app);
        assert_eq!(
            models.contains(&"gpt-6-luna".to_string()),
            stale,
            "{date}: {models:?}"
        );
        let mut view = json!({"sections": [{"id": "ai", "rows": [
            {"task": "decision", "model": "gpt-6-luna", "expectedMicroUsd": 200},
            {"task": "suggest-title", "model": "gpt-6-luna", "expectedMicroUsd": null},
            {"task": "ask-sql", "model": "mock-claude", "expectedMicroUsd": 10}
        ]}]});
        mark_stale_prices(&mut view, &|_: &str, m: &str| models.iter().any(|s| s == m));
        let rows = view["sections"][0]["rows"].as_array().unwrap();
        assert_eq!(rows[0].get("priceStale").is_some(), stale, "{date}");
        assert!(
            rows[1].get("priceStale").is_none(),
            "Preis unbekannt: kein Hinweis"
        );
        assert!(rows[2].get("priceStale").is_none());
    }
}
