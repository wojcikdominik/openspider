//! Unabhängige Abnahme M4-U03: Dialog „KI-Anbieter › Preise“ auf Command-Ebene (AI-010 mit Nachträgen 28.11. und
//! 01.12.2026, K4-99; AI-005 Preisspalten und `Long Context From`). Preistabelle über `OPENSPIDER_AI_PRICING_FILE`
//! (eigener Prozess), Datum über eine feste Uhr der App (120-Tage-Grenze ohne Warten).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::path::Path;
use std::sync::{Arc, OnceLock};

use base::{account, act, call, list, Keychain, Mock};
use os_app::{App, AppConfig, ErrorCode};
use os_fetch::SecretStoreMut;
use serde_json::{json, Value};

/// „Heute“ der App: 2026-12-01.
const TODAY: (i32, u32, u32) = (2026, 12, 1);

fn pricing() -> &'static Path {
    static FILE: OnceLock<std::path::PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("u03-prices-{}", std::process::id()));
        let (y, m, d) = TODAY;
        let path = u03::pricing_file(
            &dir,
            json!([
                u03::price_entry(
                    "openai",
                    "gpt-6-luna",
                    "responses",
                    0.1,
                    0.5,
                    &u03::days_before(y, m, d, 120)
                ),
                u03::price_entry(
                    "openai",
                    "gpt-6-luna",
                    "decisions",
                    0.1,
                    0.0,
                    &u03::days_before(y, m, d, 121)
                ),
                u03::price_entry(
                    "anthropic",
                    "mock-claude",
                    "messages",
                    1.0,
                    5.0,
                    &u03::days_before(y, m, d, 3)
                ),
            ]),
        );
        std::env::set_var("OPENSPIDER_AI_PRICING_FILE", &path);
        path
    })
}

fn new_app(home: &Path, mock: &Mock, kc: Arc<Keychain>) -> App {
    pricing();
    base::write_settings(home, mock, true);
    let (y, m, d) = TODAY;
    let clock = Arc::new(os_model::ManualClock::new(
        os_model::Timestamp::from_unix_millis(u03::noon_utc_millis(y, m, d)),
    ));
    App::new(AppConfig::new(home).with_secrets(kc).with_clock(clock)).expect("App startet")
}

fn row(view: &Value, provider: &str, model: &str, endpoint: &str) -> Value {
    base::model(view, provider, model, endpoint).clone()
}

async fn set_price(
    app: &App,
    provider: &str,
    model: &str,
    endpoint: &str,
    input: &str,
    output: &str,
) -> Result<Value, os_app::CmdError> {
    act(
        app,
        json!({"action": "setPrice", "provider": provider, "model": model, "endpoint": endpoint,
               "price": {"inputPerMillion": input, "outputPerMillion": output}}),
    )
    .await
}

fn num(v: &Value) -> f64 {
    v.as_str()
        .unwrap_or("NaN")
        .parse::<f64>()
        .unwrap_or(f64::NAN)
}

// spec: AI-010 [M4]
// Nutzerüberschreibung hat Vorrang vor Tabelle (je Endpunkt, kein Rückgriff auf einen anderen Endpunkt) und vor API
// (OpenRouter); „Preise zurücksetzen“ entfernt sie. `Price Source` = `table` | `user` | `api`.
#[tokio::test]
async fn user_override_wins_over_table_and_api_and_reset_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.openrouter", "sk-TEST-U03-prices-or").unwrap();
    let app = new_app(dir.path(), &mock, kc);

    let view = list(&app).await;
    let r = row(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(r["price"]["source"], json!("table"));
    assert_eq!(num(&r["price"]["inputPerMillion"]), 0.1);

    let view = set_price(&app, "openai", "gpt-6-luna", "responses", "0.3", "0.9")
        .await
        .unwrap();
    let r = row(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(r["price"]["source"], json!("user"), "{r}");
    assert_eq!(
        (
            num(&r["price"]["inputPerMillion"]),
            num(&r["price"]["outputPerMillion"])
        ),
        (0.3, 0.9)
    );
    assert_eq!(r["overridden"], json!(true));
    let d = row(&view, "openai", "gpt-6-luna", "decisions");
    assert_eq!(
        d["price"]["source"],
        json!("table"),
        "Überschreibung gilt nur für ihren Endpunkt"
    );
    assert_eq!(num(&d["price"]["inputPerMillion"]), 0.1);

    // OpenRouter: API-Preis, Überschreibung vor API.
    act(&app, json!({"action": "connect", "provider": "openrouter"}))
        .await
        .unwrap();
    let view = list(&app).await;
    assert_eq!(
        row(&view, "openrouter", "mock/text", "chat-completions")["price"]["source"],
        json!("api")
    );
    let view = set_price(
        &app,
        "openrouter",
        "mock/text",
        "chat-completions",
        "7",
        "8",
    )
    .await
    .unwrap();
    let t = row(&view, "openrouter", "mock/text", "chat-completions");
    assert_eq!(t["price"]["source"], json!("user"));
    assert_eq!(num(&t["price"]["inputPerMillion"]), 7.0);

    let view = act(&app, json!({"action": "resetPrices"})).await.unwrap();
    let r = row(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(r["price"]["source"], json!("table"));
    assert_eq!(num(&r["price"]["inputPerMillion"]), 0.1);
    assert_eq!(r["overridden"], json!(false));
    let t = row(&view, "openrouter", "mock/text", "chat-completions");
    assert_eq!(t["price"]["source"], json!("api"));
    assert_eq!(num(&t["price"]["inputPerMillion"]), 1.0);
}

// spec: AI-010 [M4]
// K4-99: Überschreibungen liegen in `ai-price-overrides.json` im Einstellungsordner, enthalten keine Schlüssel und
// überstehen einen Neustart; „Preise zurücksetzen“ leert die Datei.
#[tokio::test]
async fn overrides_file_in_settings_dir_survives_restart_and_reset_empties_it() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let kc = Arc::new(Keychain::default());
    let app = new_app(dir.path(), &mock, kc.clone());
    base::save_key(&app, "openai", "sk-TEST-U03-prices-file-1", true)
        .await
        .unwrap();
    base::save_key(&app, "anthropic", "sk-TEST-U03-prices-file-2", false)
        .await
        .unwrap();
    set_price(&app, "openai", "gpt-6-luna", "decisions", "0.25", "0")
        .await
        .unwrap();
    let file = dir.path().join("ai-price-overrides.json");
    assert!(file.exists(), "Datei im Einstellungsordner");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("gpt-6-luna"));
    assert!(
        !text.contains("sk-TEST"),
        "keine Schlüssel in der Preisdatei"
    );
    drop(app);

    let app = new_app(dir.path(), &mock, kc.clone());
    let d = row(&list(&app).await, "openai", "gpt-6-luna", "decisions");
    assert_eq!(d["price"]["source"], json!("user"), "nach Neustart noch da");
    assert_eq!(num(&d["price"]["inputPerMillion"]), 0.25);

    act(&app, json!({"action": "resetPrices"})).await.unwrap();
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let parsed: Value =
        serde_json::from_str(if text.trim().is_empty() { "[]" } else { &text }).unwrap();
    assert!(
        parsed.as_array().is_some_and(|a| a.is_empty())
            || parsed.as_object().is_some_and(|o| o.is_empty()),
        "Datei geleert: {text}"
    );
    drop(app);
    let app = new_app(dir.path(), &mock, kc);
    let d = row(&list(&app).await, "openai", "gpt-6-luna", "decisions");
    assert_eq!(d["price"]["source"], json!("table"));
    assert_eq!(
        u03::leaks(dir.path(), "sk-TEST-U03-prices-file"),
        Vec::<String>::new()
    );
}

// spec: AI-010 [M4]
// Grenzfälle der Eingabe: 0 ist ein gültiger Preis; negativ wird abgelehnt (Preise sind nichtnegativ), ohne etwas zu
// speichern; ein sehr großer Wert führt nicht zu einem internen Fehler oder einem verfälschten Wert; Komma statt Punkt
// wird entweder als Dezimaltrenner verstanden oder abgelehnt, nie verfälscht; Text wird abgelehnt.
#[tokio::test]
async fn price_inputs_zero_negative_huge_comma_and_text() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = new_app(dir.path(), &mock, Arc::new(Keychain::default()));

    let view = set_price(&app, "openai", "gpt-6-luna", "responses", "0", "0")
        .await
        .expect("0 ist gültig");
    let r = row(&view, "openai", "gpt-6-luna", "responses");
    assert_eq!(r["price"]["source"], json!("user"));
    assert_eq!(num(&r["price"]["inputPerMillion"]), 0.0);

    let before = std::fs::read_to_string(dir.path().join("ai-price-overrides.json")).unwrap();
    let e = set_price(&app, "openai", "gpt-6-luna", "responses", "-1", "0.5")
        .await
        .expect_err("negativ");
    assert_eq!(e.code, ErrorCode::InvalidInput);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("ai-price-overrides.json")).unwrap(),
        before,
        "nichts gespeichert"
    );
    assert_eq!(
        num(
            &row(&list(&app).await, "openai", "gpt-6-luna", "responses")["price"]
                ["inputPerMillion"]
        ),
        0.0
    );

    for huge in ["1000000000", "99999999999999999999999"] {
        match set_price(&app, "openai", "gpt-6-luna", "decisions", huge, "0").await {
            Ok(view) => {
                let d = row(&view, "openai", "gpt-6-luna", "decisions");
                let shown = num(&d["price"]["inputPerMillion"]);
                let want: f64 = huge.parse().unwrap();
                assert!(
                    (shown - want).abs() <= want * 1e-9,
                    "{huge} angezeigt als {shown}"
                );
            }
            Err(e) => assert_eq!(e.code, ErrorCode::InvalidInput, "{huge}: {e:?}"),
        }
        let _ = list(&app).await;
    }

    match set_price(&app, "anthropic", "mock-claude", "messages", "0,5", "2,5").await {
        Ok(view) => {
            let a = row(&view, "anthropic", "mock-claude", "messages");
            assert_eq!(
                (
                    num(&a["price"]["inputPerMillion"]),
                    num(&a["price"]["outputPerMillion"])
                ),
                (0.5, 2.5),
                "Komma verfälscht: {a}"
            );
        }
        Err(e) => {
            assert_eq!(e.code, ErrorCode::InvalidInput);
            let a = row(&list(&app).await, "anthropic", "mock-claude", "messages");
            assert_eq!(
                a["price"]["source"],
                json!("table"),
                "abgelehnt → nichts gespeichert"
            );
        }
    }
    let e = set_price(&app, "anthropic", "mock-claude", "messages", "abc", "1")
        .await
        .expect_err("Text");
    assert_eq!(e.code, ErrorCode::InvalidInput);
}

// spec: AI-010 [M4]
// „Preise zurücksetzen“ ohne Überschreibungen ist harmlos (kein Fehler, Tabelle unverändert).
#[tokio::test]
async fn reset_without_overrides_is_harmless() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = new_app(dir.path(), &mock, Arc::new(Keychain::default()));
    let before = list(&app).await;
    let after = act(&app, json!({"action": "resetPrices"}))
        .await
        .expect("ohne Überschreibung");
    assert_eq!(before["models"], after["models"]);
}

// spec: AI-010 [M4]
// Modell ohne Preis (Live-Liste, weder Tabelle, API noch Nutzer) → „Preis unbekannt“; im Dialog eingegebener Preis gilt
// (`user`); „entfernen“ macht ihn wieder unbekannt.
#[tokio::test]
async fn model_without_price_is_unknown_until_a_user_price_is_entered() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.anthropic", "sk-TEST-U03-prices-an").unwrap();
    let app = new_app(dir.path(), &mock, kc);
    let view = act(&app, json!({"action": "connect", "provider": "anthropic"}))
        .await
        .unwrap();
    assert_eq!(account(&view, "anthropic")["state"], json!("connected"));
    let b = row(&view, "anthropic", "mock-claude-b", "messages");
    assert!(b["price"].is_null(), "Preis unbekannt: {b}");
    assert_eq!(b["live"], json!(true), "wählbar (in der Live-Liste)");

    let view = set_price(&app, "anthropic", "mock-claude-b", "messages", "2", "10")
        .await
        .unwrap();
    let b = row(&view, "anthropic", "mock-claude-b", "messages");
    assert_eq!(b["price"]["source"], json!("user"));
    assert_eq!(
        (
            num(&b["price"]["inputPerMillion"]),
            num(&b["price"]["outputPerMillion"])
        ),
        (2.0, 10.0)
    );

    let view = act(
        &app,
        json!({"action": "removePrice", "provider": "anthropic", "model": "mock-claude-b", "endpoint": "messages"}),
    )
    .await
    .unwrap();
    assert!(row(&view, "anthropic", "mock-claude-b", "messages")["price"].is_null());
}

// spec: AI-010 [M4]
// „Preis möglicherweise veraltet“: `verified_at` älter als 120 Tage. Genau 120 Tage → nicht veraltet; 121 Tage → veraltet;
// eine Nutzerüberschreibung ist kein Tabellenpreis und damit nicht veraltet.
#[tokio::test]
async fn stale_price_boundary_is_more_than_120_days() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = new_app(dir.path(), &mock, Arc::new(Keychain::default()));
    let view = list(&app).await;
    let r = row(&view, "openai", "gpt-6-luna", "responses");
    let d = row(&view, "openai", "gpt-6-luna", "decisions");
    assert_eq!(r["price"]["stale"], json!(false), "genau 120 Tage: {r}");
    assert_eq!(d["price"]["stale"], json!(true), "121 Tage: {d}");
    assert_eq!(
        row(&view, "anthropic", "mock-claude", "messages")["price"]["stale"],
        json!(false)
    );
    let view = set_price(&app, "openai", "gpt-6-luna", "decisions", "0.1", "0")
        .await
        .unwrap();
    assert_eq!(
        row(&view, "openai", "gpt-6-luna", "decisions")["price"]["stale"],
        json!(false)
    );
    let _ = call(&app, "ai.accountsList", Value::Null).await;
}

// spec: AI-005 [M4]
// Preisspalten aus der OpenRouter-Liste: USD je Token → USD je 1 Mio. (`"0.000001"` → `1.00`), `Per Request $ 0.0010`,
// `Per Image $ 0.0020`, `Long Context From 1000` für `M-LC` (kleinstes `min_prompt_tokens`), Kontext aus
// `context_length`, Preisquelle `api`.
#[tokio::test]
async fn openrouter_price_columns_and_long_context_from() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.openrouter", "sk-TEST-U03-prices-or2").unwrap();
    let app = new_app(dir.path(), &mock, kc);
    let view = act(&app, json!({"action": "connect", "provider": "openrouter"}))
        .await
        .unwrap();
    let t = row(&view, "openrouter", "mock/text", "chat-completions");
    assert_eq!(t["price"]["inputPerMillion"], json!("1.00"));
    assert_eq!(t["price"]["outputPerMillion"], json!("5.00"));
    assert_eq!(t["price"]["source"], json!("api"));
    assert_eq!(t["context"], json!(200000));
    let v = row(&view, "openrouter", "mock/vision", "chat-completions");
    assert_eq!(v["price"]["perRequest"], json!("0.0010"));
    assert_eq!(v["price"]["perImage"], json!("0.0020"));
    let lc = row(&view, "openrouter", "mock/global-a", "chat-completions");
    assert_eq!(lc["price"]["longContextFrom"], json!(1000), "{lc}");
    assert!(t["price"]["longContextFrom"].is_null());
}
