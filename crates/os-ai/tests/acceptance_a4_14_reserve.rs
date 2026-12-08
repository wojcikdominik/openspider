// acceptance: independent
//! Unabhängige Abnahmetests A4-14: Reservierung deckt den Cache-Schreibpreis (AI-013, Nachtrag 08.12.2026).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`: AI-013 Nachtrag 08.12.2026 (Festlegung: Reservierung =
//! ⌈geschätzte Eingabe-Tokens × 1,25⌉ × max(Eingabepreis, Cache-Schreibpreis) + `max_tokens` × Ausgabepreis + Gebühren,
//! Langkontext-Faktor bei Tabellenpreisen auf beide Preise vor dem Maximum, OpenRouter max(`prompt`,
//! `input_cache_write`) des zutreffenden `overrides`-Eintrags bzw. der Grundpreise, fehlende Felder behalten den
//! Grundpreis; Cache-Schreibpreis fehlt/0/kleiner → Eingabepreis wie bisher; Nutzerüberschreibung wirkt; Voranschlag
//! ändert sich nicht) mit den Prüfwerten 192/153/93.750/157 µUSD, dazu AI-012 (Decisions-Prüfwert 500 Tokens → 50 µUSD)
//! und AI-005 (Preisfelder `input_cache_write`, `overrides`).
//!
//! Öffentliche Schnittstelle: `os_ai::cost::reservation_for` mit `PriceBasis::Rates` (Tabelle bzw. Nutzerüberschreibung
//! über `PriceCatalog`) und `PriceBasis::OpenRouter` (Modell aus der Mock-Modellliste), `os_ai::cost::reservation_amount`,
//! `os_ai::cost::estimate_requests`.

mod acceptance_a4_14_support;

use acceptance_a4_14_support::*;
use os_ai::catalog::ProviderLimitsFile;
use os_ai::cost::{
    estimate_requests, reservation_amount, reservation_for, Calibration, EstimatePath, NoCache,
    PlannedEntry, PlannedRequest, PriceBasis, Rates, RequestEstimateInput, RequestTaskEstimate,
};
use os_model::budget::MicroUsd;

/// Reservierung eines Decisions-Requests ohne Bilder, ohne Batch.
fn reserve(rates: &Rates, estimated_input_tokens: u64, max_tokens: u64) -> Option<MicroUsd> {
    reservation_for(
        PriceBasis::Rates(rates),
        estimated_input_tokens,
        max_tokens,
        0,
        false,
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1: 0,10 / 0,125 USD je 1 Mio., Ausgabe 0, geschätzt 1.224, `max_tokens` 0, keine Gebühren
// → 1.530 × 0,125 = 191,25 → 192 µUSD (ohne Cache-Schreibpreis: 153 µUSD).

// spec: AI-013
// acceptance: independent
#[test]
fn cache_write_price_from_own_test_pricing_file_reserves_192() {
    let rates = decisions_rates(&own_table(), "gpt-6-luna");
    assert_eq!(
        reserve(&rates, 1_224, 0),
        Some(MicroUsd(192)),
        "⌈1.224 × 1,25⌉ = 1.530 × max(0,10; 0,125) = 191,25 → 192 µUSD"
    );
}

// spec: AI-013
// spec: AI-010
// acceptance: independent
#[test]
fn user_override_of_cache_write_price_reserves_192() {
    // Nutzerüberschreibung (AI-010) nur des Cache-Schreibpreises auf dem Eintrag aus pricing-test.json.
    let rates = luna_with_user_cache_write(Some("0.125"));
    assert_eq!(
        reserve(&rates, 1_224, 0),
        Some(MicroUsd(192)),
        "Nutzerüberschreibung des Cache-Schreibpreises wirkt auch auf die Reservierung"
    );
}

// spec: AI-013
// acceptance: independent
#[test]
fn reservation_amount_also_covers_cache_write_price() {
    // Dieselbe Festlegung über die zweite öffentliche Reservierungsfunktion des Crates.
    let rates = decisions_rates(&own_table(), "gpt-6-luna");
    assert_eq!(
        reservation_amount(1_224, 0, 0, &rates, false),
        MicroUsd(192),
        "reservation_amount: 1.530 × 0,125 = 191,25 → 192 µUSD"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 3: Cache-Schreibpreis nicht gesetzt oder 0 → 153 µUSD wie bisher; 0,05 bei Eingabe 0,10 → ebenfalls 153.

// spec: AI-013
// acceptance: independent
#[test]
fn without_cache_write_price_in_pricing_test_json_reservation_stays_153() {
    let rates = decisions_rates(&shared_test_table(), "gpt-6-luna");
    assert_eq!(
        rates.cache_write_pico, 0,
        "Testaufbau: pricing-test.json ohne Cache-Schreibpreis"
    );
    assert_eq!(
        reserve(&rates, 1_224, 0),
        Some(MicroUsd(153)),
        "1.530 × 0,10 = 153 µUSD"
    );
    assert_eq!(
        reservation_amount(1_224, 0, 0, &rates, false),
        MicroUsd(153)
    );
}

// spec: AI-013
// acceptance: independent
#[test]
fn cache_write_price_zero_or_below_input_price_reservation_stays_153() {
    let table = own_table();
    for model in ["a4-14-write-zero", "a4-14-write-low"] {
        let rates = decisions_rates(&table, model);
        assert_eq!(
            reserve(&rates, 1_224, 0),
            Some(MicroUsd(153)),
            "{model}: Eingabepreis 0,10 gilt"
        );
        assert_eq!(
            reservation_amount(1_224, 0, 0, &rates, false),
            MicroUsd(153),
            "{model}"
        );
    }
    // Dasselbe über Nutzerüberschreibungen 0 und 0,05 bzw. ganz ohne Überschreibung.
    for price in [None, Some("0"), Some("0.05")] {
        let rates = luna_with_user_cache_write(price);
        assert_eq!(
            reserve(&rates, 1_224, 0),
            Some(MicroUsd(153)),
            "Überschreibung {price:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 4: Langkontext (Tabelle) 0,10 / 0,125, Schwelle 272.000, Eingabe-Faktor 2, geschätzt 300.000,
// `max_tokens` 0 → 375.000 × 0,25 = 93.750 µUSD.

// spec: AI-013
// acceptance: independent
#[test]
fn long_context_factor_applies_to_both_prices_before_the_maximum() {
    let rates = decisions_rates(&own_table(), "a4-14-long");
    assert_eq!(
        rates
            .long_context
            .as_ref()
            .map(|lc| lc.threshold_input_tokens),
        Some(272_000),
        "Testaufbau: Schwelle 272.000"
    );
    assert_eq!(
        reserve(&rates, 300_000, 0),
        Some(MicroUsd(93_750)),
        "375.000 × max(0,10 × 2; 0,125 × 2) = 375.000 × 0,25 = 93.750 µUSD"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 5: OpenRouter `prompt = 0.0000001`, `input_cache_write = 0.000000125`, geschätzt 1.000, `max_tokens` 0,
// keine Gebühren → 1.250 × 0,125 = 156,25 → 157 µUSD.

// spec: AI-013
// spec: AI-005
// acceptance: independent
#[tokio::test]
async fn openrouter_input_cache_write_reserves_157() {
    let mock = Mock::start().await;
    let models = mock.openrouter_models().await;
    let m = openrouter_model(&models, "a4-14/cache-write");
    assert_eq!(
        (m.request_pico, m.image_pico),
        (0, 0),
        "Testaufbau: keine Gebühren"
    );
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(m), 1_000, 0, 0, false),
        Some(MicroUsd(157)),
        "1.250 × max(0,10; 0,125) = 156,25 → 157 µUSD"
    );
}

// spec: AI-013
// spec: AI-005
// acceptance: independent
#[tokio::test]
async fn openrouter_without_input_cache_write_reserves_with_prompt_price() {
    let mock = Mock::start().await;
    let models = mock.openrouter_models().await;
    let m = openrouter_model(&models, "a4-14/no-cache-write");
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(m), 1_000, 0, 0, false),
        Some(MicroUsd(125)),
        "1.250 × 0,10 = 125 µUSD wie bisher"
    );
}

// spec: AI-013
// spec: AI-005
// acceptance: independent
#[tokio::test]
async fn openrouter_overrides_use_maximum_of_the_applicable_entry() {
    // Abgeleitet aus der Festlegung (kein eigener Prüfwert der Spec): max(`prompt`, `input_cache_write`) des zutreffenden
    // `overrides`-Eintrags (ab ⌈geschätzt × 1,25⌉ ≥ `min_prompt_tokens`) bzw. der Grundpreise; fehlende Felder des
    // Eintrags behalten den Grundpreis (AI-005).
    let mock = Mock::start().await;
    let models = mock.openrouter_models().await;
    let both = openrouter_model(&models, "a4-14/overrides");
    // ⌈800 × 1,25⌉ = 1.000 ≥ 1.000 → Eintrag: max(0,20; 0,25) → 1.000 × 0,25 = 250 µUSD.
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(both), 800, 0, 0, false),
        Some(MicroUsd(250))
    );
    // ⌈799 × 1,25⌉ = 999 < 1.000 → Grundpreise: max(0,10; 0,125) → 999 × 0,125 = 124,875 → 125 µUSD.
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(both), 799, 0, 0, false),
        Some(MicroUsd(125))
    );
    // Eintrag ohne `input_cache_write`: Grundpreis 0,30 bleibt → max(0,20; 0,30) → 1.000 × 0,30 = 300 µUSD.
    let prompt_only = openrouter_model(&models, "a4-14/overrides-prompt-only");
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(prompt_only), 800, 0, 0, false),
        Some(MicroUsd(300))
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Voranschlag (AI-012) ändert sich nicht.

fn decisions_estimate(rates: &Rates, g: u64) -> RequestTaskEstimate {
    let planned = [PlannedRequest {
        input_chars: 350,
        images: 0,
        entries: vec![
            PlannedEntry {
                cache_key: None,
                question_chars: 140,
                weight: 2,
            },
            PlannedEntry {
                cache_key: None,
                question_chars: 210,
                weight: 2,
            },
        ],
    }];
    estimate_requests(
        &RequestEstimateInput {
            task: "decision".into(),
            model: "gpt-6-luna".into(),
            requests: &planned,
            path: EstimatePath::DecisionsApi {
                question_overhead_tokens: g,
            },
            basis: Some(PriceBasis::Rates(rates)),
            api_key_present: true,
            calibration: Calibration::UNCALIBRATED,
            output_calibration: Calibration::UNCALIBRATED,
            batch_capable: false,
        },
        &NoCache,
    )
}

// spec: AI-013
// spec: AI-012
// acceptance: independent
#[test]
fn cost_estimate_keeps_the_input_price_with_cache_write_price() {
    // AI-012-Prüfwert: 1 Request, Eingabetext 350 Zeichen, Fragen 140 und 210 Zeichen, unkalibriert → 500 Eingabe-Tokens,
    // erwartet 50 µUSD (Eingabepreis 0,10). Mit Cache-Schreibpreis 0,125 bleibt der Voranschlag unverändert.
    let g = ProviderLimitsFile::bundled()
        .expect("provider-limits.json")
        .decisions_question_overhead();
    let plain = decisions_estimate(&decisions_rates(&shared_test_table(), "gpt-6-luna"), g);
    let with_write = decisions_estimate(&decisions_rates(&own_table(), "gpt-6-luna"), g);
    let with_user_write = decisions_estimate(&luna_with_user_cache_write(Some("0.125")), g);
    assert_eq!(plain.estimate.est_input_tokens, 500);
    assert_eq!(plain.estimate.expected, Some(MicroUsd(50)));
    for (label, est) in [
        ("Testpreisdatei", &with_write),
        ("Nutzerüberschreibung", &with_user_write),
    ] {
        assert_eq!(
            est.estimate.est_input_tokens, 500,
            "{label}: Eingabe-Tokens"
        );
        assert_eq!(
            est.estimate.expected,
            Some(MicroUsd(50)),
            "{label}: erwartete Kosten mit dem Eingabepreis"
        );
        assert_eq!(
            (est.estimate.low, est.estimate.high),
            (plain.estimate.low, plain.estimate.high),
            "{label}: Spanne unverändert"
        );
    }
}
