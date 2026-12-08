// acceptance: independent
//! Unabhängige Abnahme A4-14 gegen den ai-mock: Ist-Antwort mit Cache-Schreiben bleibt unter der Reservierung
//! (AI-013, Nachtrag 08.12.2026, Kriterium 2).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`: AI-013 Nachtrag 08.12.2026 (Preise 0,10 / 0,125 USD je 1 Mio.,
//! Ausgabe 0, geschätzt 1.224 Eingabe-Tokens, `max_tokens` 0 → Reservierung 192 µUSD; Ist-Antwort 1.378 Eingabe-Tokens,
//! davon 1.094 `cache_write_tokens` → Kosten 284 × 0,10 + 1.094 × 0,125 = 165,15 → 165 µUSD ≤ Reservierung:
//! `over_reservation = false`, keine Sperre, der nächste Eintrag wird gesendet), AI-004 (`usage` der Decisions API,
//! `cache_write_tokens`), AI-014 (Protokollzeile, `over_reservation`), AI-010 (Nutzerüberschreibung).
//!
//! Weg: Reservierung über `reservation_for` → `BudgetLedger::reserve` → Request über den Decisions-Adapter an den ai-mock
//! → Protokollzeile `detailed_request_record` → `BudgetLedger::settle` → nächste Reservierung und zweiter Request. Der
//! ai-mock liefert `cache_write_tokens` heute immer als 0 und kennt kein Szenario mit anderen Werten; deshalb steht ein
//! Durchreicher davor, der nur `usage.input_tokens` und `usage.input_tokens_details.cache_write_tokens` der Mock-Antwort
//! auf die Werte des Kriteriums setzt.

mod acceptance_a4_14_support;

use acceptance_a4_14_support::*;
use os_ai::adapters::openai_decisions::{decisions_billing_rates, DecisionInput, Question};
use os_ai::cost::{
    detailed_request_record, reservation_for, OutcomeDetails, PriceBasis, RequestOutcome,
};
use os_model::budget::{
    BudgetLedger, BudgetLimits, BudgetScope, CrawlBudgetLedger, MicroUsd, AREA_AI,
};

const INPUT_TOKENS: u64 = 1_378;
const CACHE_WRITE_TOKENS: u64 = 1_094;

fn questions() -> [Question; 1] {
    [Question::predicate(
        "a4_14_product",
        "Is this page a product detail page?",
    )]
}

fn details() -> OutcomeDetails {
    OutcomeDetails {
        reasoning: None,
        reported_cost: None,
        estimated_output_tokens: None,
    }
}

// spec: AI-013
// spec: AI-004
// spec: AI-014
// acceptance: independent
#[tokio::test]
async fn cache_write_reply_stays_within_reservation_and_next_entry_is_sent() {
    let mock = Mock::start().await;
    let proxy = UsageProxy::start(mock.addr(), INPUT_TOKENS, CACHE_WRITE_TOKENS).await;

    // Preise: `pricing-test.json` mit Nutzerüberschreibung Cache-Schreiben 0,125 (AI-010).
    let rates = decisions_billing_rates(&luna_with_user_cache_write(Some("0.125")));
    let reservation =
        reservation_for(PriceBasis::Rates(&rates), 1_224, 0, 0, false).expect("Preis bekannt");

    let ledger = CrawlBudgetLedger::new(BudgetLimits {
        crawl: MicroUsd(1_000_000),
        ..BudgetLimits::default()
    });
    let scope = || BudgetScope::task(AREA_AI, "decision");

    // Erster Eintrag.
    let first = ledger
        .reserve(scope(), reservation)
        .expect("Reservierung passt in 1,00 USD");
    let reply = proxy
        .decisions()
        .send(
            "gpt-6-luna",
            &DecisionInput::text("A4-14 erster Eintrag"),
            &questions(),
            None,
        )
        .await
        .expect("ai-mock antwortet");
    assert_eq!(proxy.requests(), 1);
    let usage = reply.usage.clone().expect("usage gemeldet");
    assert_eq!(usage.input_tokens, Some(INPUT_TOKENS));
    assert_eq!(
        usage.cache_write_tokens,
        Some(CACHE_WRITE_TOKENS),
        "cache_write_tokens aus usage.input_tokens_details (AI-004, Q00-N1)"
    );

    let row = detailed_request_record(
        &ctx("decision", "openai", "gpt-6-luna", "decisions"),
        &rates,
        reservation,
        &RequestOutcome::success(usage, 0, 5),
        &details(),
    );
    assert_eq!(
        row.record.cost,
        MicroUsd(165),
        "284 × 0,10 + 1.094 × 0,125 = 165,15 → 165 µUSD"
    );
    assert!(
        !row.record.over_reservation,
        "over_reservation: Kosten {} µUSD > Reservierung {} µUSD (Soll: Reservierung 192 µUSD ≥ 165 µUSD)",
        row.record.cost.0,
        reservation.0
    );
    let settled = ledger
        .settle(first.id, row.record.cost)
        .expect("Abrechnung");
    assert!(!settled.over_reservation, "Ledger: keine Überschreitung");
    assert!(
        !ledger.snapshot().expect("Stand").halted,
        "keine Sperre nach der Ist-Antwort"
    );

    // Der nächste Eintrag wird gesendet.
    let second = ledger
        .reserve(scope(), reservation)
        .expect("nächster Eintrag erhält eine Reservierung");
    let reply = proxy
        .decisions()
        .send(
            "gpt-6-luna",
            &DecisionInput::text("A4-14 zweiter Eintrag"),
            &questions(),
            None,
        )
        .await
        .expect("ai-mock antwortet");
    assert_eq!(proxy.requests(), 2, "zweiter Request ist gesendet");
    let row = detailed_request_record(
        &ctx("decision", "openai", "gpt-6-luna", "decisions"),
        &rates,
        reservation,
        &RequestOutcome::success(reply.usage.expect("usage gemeldet"), 0, 5),
        &details(),
    );
    assert!(!row.record.over_reservation);
    assert!(
        !ledger
            .settle(second.id, row.record.cost)
            .expect("Abrechnung")
            .over_reservation
    );
    assert!(!ledger.snapshot().expect("Stand").halted);

    assert_eq!(
        reservation,
        MicroUsd(192),
        "Reservierung = 1.530 × 0,125 = 191,25 → 192 µUSD"
    );
}
