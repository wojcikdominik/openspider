//! M4-D02b-N1: K4-100 über den echten Preisdialog-Weg (M4-U03, `ai_accounts`: Preis-Überschreibung der Installation)
//! statt einer Ersatz-Preisquelle. Aufgabe `decision` fest auf Anthropic `mock-claude-b` (strukturierte Ausgabe; Modell
//! in der Live-Liste, nicht in der Preistabelle). Hilfen der U03-Abnahme unverändert eingebunden; nur erfundene Schlüssel
//! im Ersatz-Schlüsselbund der Tests, ai-mock.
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

const MODEL: &str = "mock-claude-b";

fn anthropic_requests(mock: &run::Mock) -> usize {
    mock.mock
        .requests()
        .iter()
        .filter(|r| r.path == "/anthropic/v1/messages")
        .count()
}

// spec: AI-010 [M4]
// Klärung K4-100: „Lauf ohne Preis → Einträge `Skipped (price unknown)`; Preis eingeben, ‚KI-Analyse starten‘ auf derselben
// Crawl-Datei → dieselben Einträge werden gesendet und tragen danach ein Ergebnis; Einträge mit anderem Status werden nicht
// erneut gesendet.“ Der Preis kommt über den Preisdialog (`ai.accounts`, Aktion „Preis setzen“ der U03-Hilfe); die Kosten
// rechnen danach mit dem eingegebenen Preis (`Price Source = user`).
#[tokio::test]
async fn price_unknown_entries_are_sent_on_the_same_file_after_entering_a_price() {
    runu::pricing_once(|| {
        let (y, m, d) = runu::today();
        json!([u03::price_entry(
            "anthropic",
            "mock-claude",
            "messages",
            1.0,
            5.0,
            &u03::days_before(y, m, d, 5)
        )])
    });
    let dir = tempfile::tempdir().unwrap();
    let mock = run::Mock::start().await;
    let kc = Arc::new(Keychain::default());
    SecretStoreMut::set(&kc.inner, "ai.anthropic", "sk-TEST-D02B-N1-price-0001").unwrap();
    let app = runu::app(&dir.path().join("home"), &mock, kc.clone());
    let view = base::act(&app, json!({"action": "connect", "provider": "anthropic"}))
        .await
        .unwrap();
    assert_eq!(
        base::account(&view, "anthropic")["state"],
        json!("connected"),
        "{view}"
    );
    let path = runu::open_new_crawl_with(
        &app,
        &dir.path().join("c1"),
        &runu::cfg_with_model("anthropic", MODEL, "messages"),
    )
    .await;
    runu::grant_for(&app, "anthropic");

    let status = runu::run_decisions(&app).await;
    let counts = run::counts(&path);
    assert_eq!(
        counts.get("Skipped (price unknown)"),
        Some(&22),
        "{counts:?} / {status:?}"
    );
    assert_eq!(anthropic_requests(&mock), 0, "ohne Preis kein Request");
    let scope = counts.get("Skipped (scope)").copied();

    // Preis im Dialog eingeben (Installation), dann erneut „KI-Analyse starten“ auf derselben Crawl-Datei.
    runu::set_price(&app, "anthropic", MODEL, "messages", "1", "0").await;
    let status = runu::run_decisions(&app).await;
    let counts = run::counts(&path);
    assert_eq!(
        counts.get("Skipped (price unknown)"),
        None,
        "{counts:?} / {status:?}"
    );
    assert_eq!(counts.get("Pending"), None, "{counts:?}");
    let processed: u64 = counts
        .iter()
        .filter(|(k, _)| k.as_str() != "Skipped (scope)")
        .map(|(_, v)| *v)
        .sum();
    assert_eq!(
        processed, 22,
        "dieselben Einträge tragen ein Ergebnis: {counts:?}"
    );
    assert_eq!(
        counts.get("Skipped (scope)").copied(),
        scope,
        "andere Status unverändert"
    );
    let sent = anthropic_requests(&mock);
    assert!(sent > 0, "{status:?}");
    let rows = runu::requests(&path);
    assert!(rows.iter().all(|r| r.price_source == "user"), "{rows:?}");

    // Ein weiterer Lauf sendet nichts erneut.
    runu::run_decisions(&app).await;
    assert_eq!(
        anthropic_requests(&mock),
        sent,
        "fertige Einträge werden nicht erneut gesendet"
    );
}
