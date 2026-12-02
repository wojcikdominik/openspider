//! Platzhalter M4-K07 (Plan M4 E4): Kriterien aus AI-018 und AI-024, die erst mit späteren Paketen auf Oberflächen-,
//! CLI-, Lauf- oder Protokollebene prüfbar sind, sowie Teile, die AI-019 (Release 1.2) voraussetzen. Die Kernteile
//! sind in `policy_consent.rs`, `policy_redaction.rs` und `policy_mock.rs` geprüft.
//!
//! Aufgelöst durch M4-N01 (Teil 2, Auflagen D1 und D3): gelöschte Platzhalter mit Ersatztest im Bericht
//! `docs/plan/M4-reports/n01.md`; die Protokollspalte `Redactions` ist durch einen Lauf über `DecisionRun` gegen ai-mock
//! ersetzt (Prüfstand der D01-Abnahme). Zwei Platzhalter warten auf ungebaute Pakete bzw. Etappen.
mod acceptance_d01_support;

use acceptance_d01_support as s;
use os_ai::policy::{RedactionSettings, Redactor};

// spec: AI-018
// Im CLI ersetzt `--ai-consent` den Dialog; ohne ihn laufen keine KI-Aufgaben, und der Lauf meldet das
// (`ConsentGate::cli`, `CLI_CONSENT_MISSING`; Exit-Code 2 vor dem Crawl nach AI-022).
#[test]
#[ignore = "wartet auf M4-C01: Schalter --ai-consent in os-cli (AI-022)"]
fn cli_ai_consent_switch_end_to_end() {
    panic!(
        "CLI-Test gegen tests/fixtures/ai/site + ai-mock; Kern: policy_consent.rs, policy_mock.rs"
    );
}

// spec: AI-018
// Spalte `Region` und „Richtlinie in Datenflussübersicht“ (EU erzwingen / Nur lokal, „EU nicht freigeschaltet“)
// setzen AI-019 voraus. Bis dahin bleibt `TaskDataFlow::region` leer, sofern der Aufrufer keine Region festlegt.
#[test]
#[ignore = "Klärung K4-18: wartet auf die 1.2-Etappe von M4-K07 (AI-019) – Region und Richtlinie in der Datenflussübersicht"]
fn dataflow_shows_region_and_policy() {
    panic!("AI-019 gehört zur 1.2-Etappe (K4-18)");
}

// spec: AI-024 [M4]
// Kriterium: „Seite mit `max@example.com`, `+49 30 1234567` und einer gültigen IBAN → der Mock-Request enthält keinen
// dieser Werte, aber die drei Platzhalter; `Redactions = 3`.“ Hier im KI-Lauf: die Protokollzeile des Requests
// (`ai_requests.redactions`, Spalte `Redactions` aus AI-014) zeigt 3.
#[tokio::test]
async fn redactions_column_in_request_log() {
    let mut bench = s::Bench::new(&["openai"], 1).await;
    bench.redactor = Redactor::new(RedactionSettings::default());
    let text =
        "Kontakt: max@example.com, Telefon +49 30 1234567, IBAN DE77 1001 0010 0123 4567 89.";
    let question = s::active(s::predicate("pii-q", "PII Q", &["page_text"]));
    bench
        .run(&[question], &[s::page(1, "Kontakt", text)], s::options())
        .await;
    let bodies = bench.mock.bodies(s::DECISIONS);
    assert_eq!(bodies.len(), 1);
    let sent = bodies[0].to_string();
    for original in [
        "max@example.com",
        "+49 30 1234567",
        "DE77 1001 0010 0123 4567 89",
    ] {
        assert!(!sent.contains(original), "{original} im Request: {sent}");
    }
    for placeholder in ["[EMAIL]", "[PHONE]", "[IBAN]"] {
        assert!(sent.contains(placeholder), "{placeholder} fehlt: {sent}");
    }
    let rows = bench.sent_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].record.redactions, 3, "Redactions = 3");
}
