//! Unabhängige Abnahme M4-U03, Nacharbeit N1, im KI-Lauf (`ai.decisionsRun`, Aufgabe `decision` → OpenAI Decisions
//! `gpt-6-luna`): Preistabelle ohne Eintrag für (openai, gpt-6-luna, decisions).
//! - AI-010 (K4-99, berichtigte Fassung 01.12.2026): ohne Preis sendet der Lauf nichts, alle Einträge tragen
//!   `Skipped (price unknown)`; nach Eingabe eines Preises im Dialog läuft die Aufgabe auf einer neuen Crawl-Datei derselben
//!   Installation, die Kosten rechnen mit dem eingegebenen Preis (`Price Source = user`).
//! - AI-009 (Vorrang Sitzung): ein nur für die Sitzung hinterlegter Schlüssel („merken“ aus) erreicht den Lauf.
//! - AI-009: nach dem Lauf steht der Schlüssel in keiner Datei (Crawl-Datei, Einstellungsordner, Logs).
//! K4-100 (erneuter Start auf derselben Datei) gehört nicht zu U03 und wird hier nicht geprüft.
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

/// 1000 USD je 1 Mio. Eingabe-Tokens = 1000 µUSD je Token (genau rechenbar).
const USER_PRICE: &str = "1000";

fn table_without_decisions() {
    runu::pricing_once(|| {
        let (y, m, d) = runu::today();
        json!([
            u03::price_entry("openai", "gpt-6-luna", "responses", 0.1, 0.5, &u03::days_before(y, m, d, 5)),
            u03::price_entry("anthropic", "mock-claude", "messages", 1.0, 5.0, &u03::days_before(y, m, d, 5)),
        ])
    });
}

fn assert_user_priced(rows: &[runu::Row]) {
    assert!(!rows.is_empty(), "Requests protokolliert");
    for r in rows {
        assert_eq!((r.model.as_str(), r.endpoint.as_str()), ("gpt-6-luna", "decisions"));
        assert_eq!(r.price_source, "user", "{r:?}");
        assert_eq!(r.cost, (r.input_tokens - r.cached_input_tokens) * 1000, "Kosten mit dem eingegebenen Preis: {r:?}");
    }
}

// spec: AI-010 [M4]
#[tokio::test]
async fn without_price_entries_are_skipped_after_entering_a_price_the_run_uses_it() {
    table_without_decisions();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.openai", "sk-TEST-U03-RUN-price-0001").unwrap();
    let app = runu::app(&home, &mock, kc.clone());
    let first = runu::open_new_crawl(&app, &dir.path().join("c1")).await;
    let status = runu::run_decisions(&app).await;
    assert_eq!(mock.decisions(), 0, "ohne Preis wird nichts gesendet: {status:?}");
    let counts = run::counts(&first);
    assert_eq!(counts.get("Skipped (price unknown)"), Some(&22), "{counts:?} / {status:?}");

    runu::set_price(&app, "openai", "gpt-6-luna", "decisions", USER_PRICE, "0").await;
    drop(app);
    // Neue Crawl-Datei derselben Installation (Neustart der App: die Überschreibung liegt in der Installation).
    let app = runu::app(&home, &mock, kc.clone());
    let second = runu::open_new_crawl(&app, &dir.path().join("c2")).await;
    let status = runu::run_decisions(&app).await;
    assert!(mock.decisions() > 0, "{status:?}");
    let counts = run::counts(&second);
    assert_eq!(counts.get("Success"), Some(&22), "{counts:?} / {status:?}");
    assert_user_priced(&runu::requests(&second));
}

// spec: AI-009 [M4]
// Sitzungsschlüssel (merken aus) erreicht den Lauf; danach kein Schlüssel in irgendeiner Datei (Crawl-Datei,
// Einstellungsordner, Logs, Preisdatei) und nicht im Ergebnis der Operation.
#[tokio::test]
async fn session_key_reaches_the_run_and_no_key_is_in_any_file_afterwards() {
    table_without_decisions();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    let app = runu::app(&home, &mock, kc.clone());
    os_app::logging::init_for_app(&app);
    let key = "sk-TEST-U03-RUN-session-7Qx";
    let view = base::save_key(&app, "openai", key, false).await.unwrap();
    assert_eq!(base::account(&view, "openai")["key"]["source"], json!("session"));
    assert_eq!(kc.get("ai.openai"), None);
    runu::set_price(&app, "openai", "gpt-6-luna", "decisions", USER_PRICE, "0").await;
    let path = runu::open_new_crawl(&app, &dir.path().join("c1")).await;
    let status = runu::run_decisions(&app).await;
    let counts = run::counts(&path);
    assert_eq!(counts.get("Success"), Some(&22), "Sitzungsschlüssel im Lauf: {counts:?} / {status:?}");
    assert_eq!(counts.get("Error: Missing API key"), None);
    assert!(mock.decisions() > 0);
    assert_user_priced(&runu::requests(&path));
    assert!(!format!("{status:?}").contains(key));
    let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    assert_eq!(u03::leaks(dir.path(), key), Vec::<String>::new(), "Schlüssel in einer Datei");
}
