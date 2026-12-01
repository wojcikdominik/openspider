//! Unabhängige Abnahme M4-U03, Nacharbeit N1, im KI-Lauf (`ai.decisionsRun`, Aufgabe `decision` fest auf Anthropic
//! `mock-claude-b` über strukturierte Ausgabe): Das Modell steht in der Live-Liste (Fähigkeiten aus `capabilities`), aber
//! nicht in der Preistabelle. (OpenAI-Modelle eignen sich dafür nicht: deren Fähigkeiten stehen im selben Katalogeintrag
//! wie der Preis, AI-001/AI-010.)
//! - AI-010 (K4-99, berichtigte Fassung 01.12.2026): ohne Preis sendet der Lauf nichts, alle Einträge tragen
//!   `Skipped (price unknown)`; nach Eingabe eines Preises im Dialog läuft die Aufgabe auf einer neuen Crawl-Datei derselben
//!   Installation, die Kosten rechnen mit dem eingegebenen Preis (`Price Source = user`).
//! - AI-009 (Vorrang Sitzung): ein nur für die Sitzung hinterlegter Schlüssel („merken“ aus) erreicht den Lauf.
//! - AI-009: nach dem Lauf steht der Schlüssel in keiner Datei (Crawl-Datei, Einstellungsordner, Logs).
//!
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

/// 1 USD je 1 Mio. Eingabe-Tokens = 1 µUSD je Token, Ausgabe 0 (genau rechenbar, weit unter dem Crawl-Budget).
const USER_PRICE: &str = "1";
const MODEL: &str = "mock-claude-b";

fn table_without_model() {
    runu::pricing_once(|| {
        let (y, m, d) = runu::today();
        json!([u03::price_entry(
            "anthropic",
            "mock-claude",
            "messages",
            1.0,
            5.0,
            &u03::days_before(y, m, d, 5)
        ),])
    });
}

/// Der Lauf hat gesendet: kein Eintrag mehr `Skipped (price unknown)`, `Error: Missing API key` oder offen; die
/// Antwortqualität des Mocks für das Anthropic-Modell ist nicht Gegenstand dieser Abnahme.
fn assert_ran(
    counts: &std::collections::BTreeMap<String, u64>,
    status: &os_app::dto::OpStatus,
    what: &str,
) {
    for s in [
        "Skipped (price unknown)",
        "Error: Missing API key",
        "Pending",
        "Skipped (no capable model)",
    ] {
        assert_eq!(counts.get(s), None, "{what}: {s} – {counts:?} / {status:?}");
    }
    let processed: u64 = counts
        .iter()
        .filter(|(k, _)| k.as_str() != "Skipped (scope)")
        .map(|(_, v)| *v)
        .sum();
    assert_eq!(processed, 22, "{what}: {counts:?}");
}

fn assert_user_priced(rows: &[runu::Row]) {
    assert!(!rows.is_empty(), "Requests protokolliert");
    for r in rows {
        assert_eq!((r.model.as_str(), r.endpoint.as_str()), (MODEL, "messages"));
        assert_eq!(r.price_source, "user", "{r:?}");
        assert_eq!(
            r.cost,
            r.input_tokens - r.cached_input_tokens,
            "Kosten mit dem eingegebenen Preis: {r:?}"
        );
    }
}

async fn prepared(app: &os_app::App, dir: &std::path::Path) -> std::path::PathBuf {
    let view = base::act(app, json!({"action": "connect", "provider": "anthropic"}))
        .await
        .unwrap();
    assert_eq!(
        base::account(&view, "anthropic")["state"],
        json!("connected"),
        "{view}"
    );
    let path = runu::open_new_crawl_with(
        app,
        dir,
        &runu::cfg_with_model("anthropic", MODEL, "messages"),
    )
    .await;
    runu::grant_for(app, "anthropic");
    path
}

fn anthropic_requests(mock: &run::Mock) -> usize {
    mock.mock
        .requests()
        .iter()
        .filter(|r| r.path == "/anthropic/v1/messages")
        .count()
}

// spec: AI-010 [M4]
#[tokio::test]
async fn without_price_entries_are_skipped_after_entering_a_price_the_run_uses_it() {
    table_without_model();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.anthropic", "sk-TEST-U03-RUN-price-0001").unwrap();
    let app = runu::app(&home, &mock, kc.clone());
    let first = prepared(&app, &dir.path().join("c1")).await;
    let status = runu::run_decisions(&app).await;
    assert_eq!(
        anthropic_requests(&mock),
        0,
        "ohne Preis wird nichts gesendet: {status:?}"
    );
    let counts = run::counts(&first);
    assert_eq!(
        counts.get("Skipped (price unknown)"),
        Some(&22),
        "{counts:?} / {status:?}"
    );

    runu::set_price(&app, "anthropic", MODEL, "messages", USER_PRICE, "0").await;
    drop(app);
    // Neue Crawl-Datei derselben Installation (Neustart: die Überschreibung liegt in der Installation).
    let app = runu::app(&home, &mock, kc.clone());
    let second = prepared(&app, &dir.path().join("c2")).await;
    let status = runu::run_decisions(&app).await;
    assert!(anthropic_requests(&mock) > 0, "{status:?}");
    let counts = run::counts(&second);
    assert_ran(&counts, &status, "nach Preiseingabe");
    assert_user_priced(&runu::requests(&second));
}

// spec: AI-009 [M4]
// Sitzungsschlüssel (merken aus) erreicht den Lauf; danach kein Schlüssel in irgendeiner Datei (Crawl-Datei,
// Einstellungsordner, Logs, Preisdatei) und nicht im Ergebnis der Operation.
#[tokio::test]
async fn session_key_reaches_the_run_and_no_key_is_in_any_file_afterwards() {
    table_without_model();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    let app = runu::app(&home, &mock, kc.clone());
    os_app::logging::init_for_app(&app);
    let key = "sk-TEST-U03-RUN-session-7Qx";
    let view = base::save_key(&app, "anthropic", key, false).await.unwrap();
    assert_eq!(
        base::account(&view, "anthropic")["key"]["source"],
        json!("session")
    );
    assert_eq!(kc.get("ai.anthropic"), None);
    runu::set_price(&app, "anthropic", MODEL, "messages", USER_PRICE, "0").await;
    let path = prepared(&app, &dir.path().join("c1")).await;
    let status = runu::run_decisions(&app).await;
    let counts = run::counts(&path);
    assert_ran(&counts, &status, "Sitzungsschlüssel im Lauf");
    assert_eq!(counts.get("Error: Missing API key"), None);
    assert!(anthropic_requests(&mock) > 0);
    assert_user_priced(&runu::requests(&path));
    assert!(!format!("{status:?}").contains(key));
    let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    assert_eq!(
        u03::leaks(dir.path(), key),
        Vec::<String>::new(),
        "Schlüssel in einer Datei"
    );
}
