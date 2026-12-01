//! Unabhängige Abnahme M4-U03, AI-010 (K4-59 (a) Teil 4): Hinweis „Preis möglicherweise veraltet“ im Kostenvoranschlag,
//! wenn `verified_at` des verwendeten Tabellenpreises älter als 120 Tage ist (hier 121 Tage für
//! (openai, gpt-6-luna, decisions)).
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
use serde_json::json;

// spec: AI-010 [M4]
#[tokio::test]
async fn estimate_marks_a_stale_table_price_and_not_an_overridden_one() {
    runu::pricing_once(|| {
        let (y, m, d) = runu::today();
        json!([
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna",
                "decisions",
                0.1,
                0.0,
                &u03::days_before(y, m, d, 121),
                u03::openai_caps("decisions"),
            ),
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna",
                "responses",
                0.1,
                0.5,
                &u03::days_before(y, m, d, 5),
                u03::openai_caps("responses"),
            ),
        ])
    });
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.openai", "sk-TEST-U03-EST-0001").unwrap();
    let app = runu::app(&home, &mock, kc);
    runu::open_new_crawl(&app, &dir.path().join("c1")).await;
    let est = runu::estimate(&app).await;
    let rows = runu::estimate_rows(&est, "gpt-6-luna");
    assert!(!rows.is_empty(), "{est}");
    assert!(
        rows.iter().all(|r| r["priceStale"] == json!(true)),
        "veraltet: {est}"
    );

    runu::set_price(&app, "openai", "gpt-6-luna", "decisions", "0.1", "0").await;
    let est = runu::estimate(&app).await;
    for r in runu::estimate_rows(&est, "gpt-6-luna") {
        assert_ne!(
            r["priceStale"],
            json!(true),
            "Nutzerpreis ist nicht veraltet: {r}"
        );
    }
}
