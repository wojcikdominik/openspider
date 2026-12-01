//! Unabhängige Abnahme M4-U03, AI-010 (K4-99 und K4-59 (a) Teil 4): Voranschlag und Lauf lesen dieselbe Preisquelle;
//! „Preise zurücksetzen“ → Voranschlag und Lauf rechnen wieder mit dem Tabellenpreis. Der Hinweis „Preis möglicherweise
//! veraltet“ hängt am verwendeten Tabellenpreis (Anbieter, Modell, Endpunkt), nicht an einem anderen Endpunkt desselben
//! Modells: Tabelle hier mit frischem `decisions`-Eintrag und veraltetem `responses`-Eintrag (121 Tage).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "ai_run_support.rs"]
mod run;
#[path = "acceptance_u03_support/run.rs"]
mod runu;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::sync::Arc;

use base::Keychain;
use os_fetch::SecretStoreMut;
use serde_json::{json, Value};

fn table() {
    runu::pricing_once(|| {
        let (y, m, d) = runu::today();
        json!([
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna",
                "decisions",
                0.1,
                0.0,
                &u03::days_before(y, m, d, 5),
                u03::openai_caps("decisions"),
            ),
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna",
                "responses",
                0.1,
                0.5,
                &u03::days_before(y, m, d, 121),
                u03::openai_caps("responses"),
            ),
        ])
    });
}

fn expected(view: &Value) -> u64 {
    runu::estimate_rows(view, "gpt-6-luna")
        .iter()
        .map(|r| r["expectedMicroUsd"].as_u64().unwrap_or(0))
        .sum()
}

// spec: AI-010 [M4]
#[tokio::test]
async fn estimate_and_run_use_the_override_and_return_to_the_table_after_reset() {
    table();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.openai", "sk-TEST-U03-RUN-reset-0001").unwrap();
    let app = runu::app(&home, &mock, kc.clone());
    let first = runu::open_new_crawl(&app, &dir.path().join("c1")).await;
    let table_estimate = expected(&runu::estimate(&app).await);
    runu::set_price(&app, "openai", "gpt-6-luna", "decisions", "1000", "0").await;
    let est = runu::estimate(&app).await;
    let user_estimate = expected(&est);
    assert!(table_estimate > 0, "Voranschlag mit Tabellenpreis: {est}");
    assert!(
        user_estimate >= table_estimate * 9000,
        "Voranschlag mit Überschreibung ({user_estimate} vs. {table_estimate})"
    );
    runu::run_decisions(&app).await;
    let rows = runu::requests(&first);
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|r| r.price_source == "user"), "{rows:?}");

    let e = base::act(&app, json!({"action": "resetPrices"})).await;
    assert!(e.is_ok(), "{e:?}");
    drop(app);
    let app = runu::app(&home, &mock, kc.clone());
    let second = runu::open_new_crawl(&app, &dir.path().join("c2")).await;
    let after_reset = expected(&runu::estimate(&app).await);
    assert_eq!(
        after_reset, table_estimate,
        "Voranschlag wieder mit dem Tabellenpreis"
    );
    runu::run_decisions(&app).await;
    let rows = runu::requests(&second);
    assert!(!rows.is_empty());
    assert!(
        rows.iter().all(|r| r.price_source == "table"),
        "Lauf wieder mit dem Tabellenpreis: {rows:?}"
    );
}

// spec: AI-010 [M4]
// Der Voranschlag verwendet für die Aufgabe `decision` den frischen `decisions`-Preis; der veraltete `responses`-Eintrag
// desselben Modells darf den Hinweis „Preis möglicherweise veraltet“ nicht auslösen.
#[tokio::test]
async fn stale_hint_only_for_the_price_actually_used() {
    table();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.openai", "sk-TEST-U03-RUN-stale-0001").unwrap();
    let app = runu::app(&home, &mock, kc);
    runu::open_new_crawl(&app, &dir.path().join("c1")).await;
    let est = runu::estimate(&app).await;
    let rows = runu::estimate_rows(&est, "gpt-6-luna");
    assert!(!rows.is_empty(), "Zeile der Aufgabe decision: {est}");
    for r in rows {
        assert_ne!(
            r["priceStale"],
            json!(true),
            "veralteter Hinweis aus einem anderen Endpunkt: {r}"
        );
    }
}
