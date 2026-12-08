//! Fix A4-14: Die Reservierung deckt den Cache-Schreibpreis (08 AI-013, Nachtrag 08.12.2026).
//!
//! Für die Eingabe-Tokens gilt in der Reservierung max(Eingabepreis, Cache-Schreibpreis); Voranschlag (AI-012),
//! Ist-Kosten und `Computed Cost` (AI-014) ändern sich nicht. Preise mit Cache-Schreibpreis kommen über eine
//! Nutzerüberschreibung (AI-010) auf die Einträge von `tests/fixtures/ai/pricing-test.json`; der Eintrag
//! `openai/gpt-6-luna/decisions` selbst bleibt ohne Cache-Schreibpreis. Der Lauf gegen ai-mock nutzt das Szenario
//! `cache-write=<n>` (`usage.input_tokens_details.cache_write_tokens`, 08 Konventionen, Q00-N1).
mod acceptance_d01_support;

use acceptance_d01_support as s;
use os_ai::adapters::openrouter::OpenRouterModel;
use os_ai::catalog::{Endpoint, PriceCatalog, PriceKey, PriceOverride, PriceTable};
use os_ai::cost::rates::usd_per_million_to_pico;
use os_ai::cost::reserve::reservation_rates;
use os_ai::cost::{
    cost_of, estimate_requests, reservation_amount, reservation_for, Calibration, EstimatePath,
    FeeCounts, NoCache, PlannedEntry, PlannedRequest, PriceBasis, PriceSource, Rates,
    RequestEstimateInput, TokenCounts,
};
use os_model::budget::{
    BudgetLedger, BudgetLimits, BudgetScope, CrawlBudgetLedger, MicroUsd, AREA_AI,
};
use serde_json::json;
use std::path::Path;

fn pricing_test_table() -> PriceTable {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("ai")
        .join("pricing-test.json");
    PriceTable::from_json_str(&std::fs::read_to_string(path).expect("pricing-test.json"))
        .expect("Testpreisdatei gültig")
}

/// Aufgelöster Preis des Testeintrags `openai/gpt-6-luna/<endpoint>`, optional mit Nutzerüberschreibung des
/// Cache-Schreibpreises (USD je 1 Mio. Tokens).
fn luna(endpoint: Endpoint, cache_write: Option<&str>) -> Rates {
    let key = PriceKey::new("openai", "gpt-6-luna", endpoint);
    let mut catalog = PriceCatalog::new(pricing_test_table());
    if let Some(price) = cache_write {
        catalog
            .set_override(
                key.clone(),
                PriceOverride {
                    cache_write_per_million: Some(price.into()),
                    ..PriceOverride::default()
                },
            )
            .expect("Überschreibung gültig");
    }
    catalog
        .resolve(&key, None)
        .expect("Preis auflösbar")
        .expect("Preis vorhanden")
        .rates
}

fn ai_scope() -> BudgetScope {
    BudgetScope::task(AREA_AI, "decision")
}

// spec: AI-013 [M4]
// Nachtrag 08.12.2026, Kriterium 1: Eingabe 0,10, Cache-Schreiben 0,125 USD je 1 Mio., Ausgabe 0, geschätzt 1.224
// Eingabe-Tokens, `max_tokens` 0, keine Gebühren → ⌈1.530 × 0,125⌉ = 192 µUSD (ohne Cache-Schreibpreis 153 µUSD).
#[test]
fn reservation_uses_the_cache_write_price_when_it_is_higher() {
    let rates = luna(Endpoint::Decisions, Some("0.125"));
    assert_eq!(rates.source, PriceSource::User);
    assert_eq!(rates.input_pico, 100_000);
    assert_eq!(rates.cache_write_pico, 125_000);
    assert_eq!(
        reservation_amount(1_224, 0, 0, &rates, false),
        MicroUsd(192)
    );
    assert_eq!(
        reservation_for(PriceBasis::Rates(&rates), 1_224, 0, 0, false),
        Some(MicroUsd(192))
    );
    let table = luna(Endpoint::Decisions, None);
    assert_eq!(
        reservation_for(PriceBasis::Rates(&table), 1_224, 0, 0, false),
        Some(MicroUsd(153))
    );
    // Nur die Reservierungssätze tragen das Maximum; die Sätze selbst bleiben unverändert.
    assert_eq!(reservation_rates(&rates).input_pico, 125_000);
    assert_eq!(rates.input_pico, 100_000);
}

// spec: AI-013 [M4]
// Nachtrag 08.12.2026, Kriterium 2: derselbe Request, Ist-Antwort 1.378 Eingabe-Tokens, davon 1.094
// `cache_write_tokens` → Kosten 165 µUSD (284 × 0,10 + 1.094 × 0,125 = 165,15) ≤ Reservierung 192: keine Sperre, der
// nächste Eintrag wird gesendet. Gegenprobe: mit der alten Reservierung (153 µUSD) hätte die Sperre gegriffen.
#[test]
fn actual_cost_with_cache_writes_stays_within_the_reservation() {
    let rates = luna(Endpoint::Decisions, Some("0.125"));
    let actual = TokenCounts {
        input_tokens: 1_378,
        cache_write_tokens: 1_094,
        ..TokenCounts::default()
    };
    let cost = cost_of(&actual, FeeCounts::one_request(0), &rates, false).cost;
    assert_eq!(cost, MicroUsd(165), "Ist-Kosten mit Cache-Schreibpreis");
    let amount = reservation_amount(1_224, 0, 0, &rates, false);
    assert!(cost <= amount, "{cost:?} ≤ {amount:?}");

    let limits = BudgetLimits {
        crawl: MicroUsd(1_000_000),
        ..BudgetLimits::default()
    };
    let ledger = CrawlBudgetLedger::new(limits.clone());
    let r = ledger.reserve(ai_scope(), amount).expect("Reservierung");
    ledger.settle(r.id, cost).expect("Abrechnung");
    assert!(!ledger.snapshot().unwrap().halted, "keine Sperre");
    let next = ledger.reserve(ai_scope(), amount);
    assert!(next.is_ok(), "der nächste Eintrag wird gesendet: {next:?}");

    // Gegenprobe mit der bisherigen Reservierung (nur Eingabepreis): 165 > 153 → Sperre.
    let old = CrawlBudgetLedger::new(limits);
    let r = old.reserve(ai_scope(), MicroUsd(153)).unwrap();
    old.settle(r.id, cost).unwrap();
    assert!(old.snapshot().unwrap().halted);
}

// spec: AI-013 [M4]
// Nachtrag 08.12.2026, Kriterium 3: Cache-Schreibpreis nicht gesetzt (Eintrag `openai/gpt-6-luna/decisions` aus
// `pricing-test.json`) oder 0 → 153 µUSD wie bisher; Cache-Schreibpreis 0,05 bei Eingabepreis 0,10 → ebenfalls 153.
#[test]
fn missing_zero_or_lower_cache_write_price_keeps_the_input_price() {
    let table = luna(Endpoint::Decisions, None);
    assert_eq!(table.source, PriceSource::Table);
    assert_eq!(
        table.cache_write_pico, 0,
        "Testeintrag ohne Cache-Schreibpreis"
    );
    for (label, rates) in [
        ("nicht gesetzt", table),
        ("0", luna(Endpoint::Decisions, Some("0"))),
        ("0,05", luna(Endpoint::Decisions, Some("0.05"))),
    ] {
        assert_eq!(
            reservation_amount(1_224, 0, 0, &rates, false),
            MicroUsd(153),
            "{label}"
        );
        assert_eq!(
            reservation_for(PriceBasis::Rates(&rates), 1_224, 0, 0, false),
            Some(MicroUsd(153)),
            "{label}"
        );
    }
}

// spec: AI-013 [M4]
// Nachtrag 08.12.2026, Kriterium 4: Langkontext (Tabelle) – Preise 0,10 / 0,125, Schwelle 272.000, Eingabe-Faktor 2,
// geschätzt 300.000 Eingabe-Tokens, `max_tokens` 0 → 375.000 × 0,25 = 93.750 µUSD. Testeintrag
// `openai/gpt-6-luna/responses` (Schwelle 272.000, Faktor 2) mit Nutzerüberschreibung Cache-Schreiben 0,125.
#[test]
fn long_context_factor_applies_to_both_prices_before_the_maximum() {
    let rates = luna(Endpoint::Responses, Some("0.125"));
    let lc = rates
        .long_context
        .as_ref()
        .expect("Langkontext im Testeintrag");
    assert_eq!(lc.threshold_input_tokens, 272_000);
    assert_eq!(lc.input_factor_ppm, 2_000_000);
    assert_eq!(
        reservation_amount(300_000, 0, 0, &rates, false),
        MicroUsd(93_750)
    );
    assert_eq!(
        reservation_for(PriceBasis::Rates(&rates), 300_000, 0, 0, false),
        Some(MicroUsd(93_750))
    );
    // Ohne Cache-Schreibpreis: 375.000 × 0,20 = 75.000 µUSD wie bisher.
    let table = luna(Endpoint::Responses, None);
    assert_eq!(
        reservation_amount(300_000, 0, 0, &table, false),
        MicroUsd(75_000)
    );
    // Unter der Schwelle (⌈217.000 × 1,25⌉ = 271.250): ohne Faktor, 271.250 × 0,125 = 33.906,25 → 33.907 µUSD.
    assert_eq!(
        reservation_amount(217_000, 0, 0, &rates, false),
        MicroUsd(33_907)
    );
}

// spec: AI-013 [M4]
// Nachtrag 08.12.2026, Kriterium 5: OpenRouter-Modell mit `pricing.prompt = "0.0000001"` und
// `pricing.input_cache_write = "0.000000125"`, geschätzt 1.000 Eingabe-Tokens, `max_tokens` 0, keine Gebühren →
// 1.250 × 0,125 = 156,25 → 157 µUSD. Bei Langkontext zählt das Maximum des zutreffenden `overrides`-Eintrags
// (fehlende Felder behalten den Grundpreis, AI-005).
#[test]
fn openrouter_reservation_uses_max_of_prompt_and_input_cache_write() {
    let model = OpenRouterModel::from_json(&json!({"id": "mock/cache-write", "pricing": {
        "prompt": "0.0000001", "completion": "0", "input_cache_write": "0.000000125"
    }}))
    .expect("Modell lesbar");
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(&model), 1_000, 0, 0, false),
        Some(MicroUsd(157))
    );
    // Ohne `input_cache_write` bzw. mit niedrigerem Wert: 1.250 × 0,10 = 125 µUSD wie bisher.
    for pricing in [
        json!({"prompt": "0.0000001", "completion": "0"}),
        json!({"prompt": "0.0000001", "completion": "0", "input_cache_write": "0"}),
        json!({"prompt": "0.0000001", "completion": "0", "input_cache_write": "0.00000005"}),
    ] {
        let m = OpenRouterModel::from_json(&json!({"id": "mock/plain", "pricing": pricing}))
            .expect("Modell lesbar");
        assert_eq!(
            reservation_for(PriceBasis::OpenRouter(&m), 1_000, 0, 0, false),
            Some(MicroUsd(125)),
            "{pricing}"
        );
    }
    // `overrides`: ab 1.000 Tokens prompt 0,20 und input_cache_write 0,30 → 1.250 × 0,30 = 375 µUSD; Eintrag ohne
    // `input_cache_write` behält den Grundpreis 0,125 < 0,20 → 1.250 × 0,20 = 250 µUSD.
    let with = OpenRouterModel::from_json(&json!({"id": "mock/lc", "pricing": {
        "prompt": "0.0000001", "completion": "0", "input_cache_write": "0.000000125",
        "overrides": [{"min_prompt_tokens": 1000, "prompt": "0.0000002", "input_cache_write": "0.0000003"}]
    }}))
    .unwrap();
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(&with), 1_000, 0, 0, false),
        Some(MicroUsd(375))
    );
    let base_write = OpenRouterModel::from_json(&json!({"id": "mock/lc2", "pricing": {
        "prompt": "0.0000001", "completion": "0", "input_cache_write": "0.000000125",
        "overrides": [{"min_prompt_tokens": 1000, "prompt": "0.0000002"}]
    }}))
    .unwrap();
    assert_eq!(
        reservation_for(PriceBasis::OpenRouter(&base_write), 1_000, 0, 0, false),
        Some(MicroUsd(250))
    );
    // Voranschlagssätze bleiben beim Eingabepreis (AI-012 unverändert).
    assert_eq!(
        PriceBasis::OpenRouter(&model)
            .estimate_rates(1_250)
            .unwrap()
            .input_pico,
        100_000
    );
}

// spec: AI-013 [M4]
// spec: AI-012 [M4]
// Nachtrag 08.12.2026: „Voranschlag (AI-012), Ist-Kosten und `Computed Cost` (AI-014) ändern sich nicht.“ Prüfwert aus
// AI-012 (Decisions: 350 Zeichen Eingabe, Fragentexte 140 und 210 Zeichen → 500 Tokens, 50 µUSD) mit und ohne
// Cache-Schreibpreis identisch; Ist-Kosten ohne Cache-Schreib-Tokens ebenfalls.
#[test]
fn estimate_and_actual_cost_ignore_the_reservation_maximum() {
    let with = luna(Endpoint::Decisions, Some("0.125"));
    let without = luna(Endpoint::Decisions, None);
    let entry = |key: &str, chars: u64| PlannedEntry {
        cache_key: Some(key.into()),
        question_chars: chars,
        weight: 0,
    };
    let requests = [PlannedRequest {
        input_chars: 350,
        images: 0,
        entries: vec![entry("a", 140), entry("b", 210)],
    }];
    let estimate = |rates: &Rates| {
        estimate_requests(
            &RequestEstimateInput {
                task: "decision".into(),
                model: "gpt-6-luna".into(),
                requests: &requests,
                path: EstimatePath::DecisionsApi {
                    question_overhead_tokens: 100,
                },
                basis: Some(PriceBasis::Rates(rates)),
                api_key_present: true,
                calibration: Calibration::UNCALIBRATED,
                output_calibration: Calibration::UNCALIBRATED,
                batch_capable: false,
            },
            &NoCache,
        )
    };
    let a = estimate(&with);
    let b = estimate(&without);
    assert_eq!(a.estimate.est_input_tokens, 500);
    assert_eq!(a.estimate.expected, Some(MicroUsd(50)));
    assert_eq!(a, b, "Voranschlag unverändert");
    let plain = TokenCounts::plain(1_378, 0);
    assert_eq!(
        cost_of(&plain, FeeCounts::one_request(0), &with, false),
        cost_of(&plain, FeeCounts::one_request(0), &without, false),
    );
    assert_eq!(
        PriceBasis::Rates(&with).actual_rates(1_378),
        Some(with.clone()),
        "Sätze für `Computed Cost` unverändert"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Lauf gegen ai-mock (Decisions API, Szenario `cache-write=<n>`)

/// Testpreise des Prüfstands, Decisions-Endpunkt mit Cache-Schreibpreis `price` (Nutzerüberschreibung).
fn with_cache_write(provider: &str, model: &str, endpoint: &str, price: &str) -> Option<Rates> {
    let mut rates = s::test_prices(provider, model, endpoint)?;
    if endpoint == "decisions" {
        rates.cache_write_pico = usd_per_million_to_pico(price)?;
        rates.source = PriceSource::User;
    }
    Some(rates)
}

fn prices_0125(provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
    with_cache_write(provider, model, endpoint, "0.125")
}

fn prices_025(provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
    with_cache_write(provider, model, endpoint, "0.25")
}

/// Drei Seiten, eine Decisions-Frage; der Mock meldet für jeden Request alle Eingabe-Tokens als Cache-Schreiben.
async fn run_with_cache_writes(
    prices: fn(&str, &str, &str) -> Option<Rates>,
    write_usd: &str,
) -> s::Bench {
    let mut bench = s::Bench::new(&["openai"], 1).await;
    bench.prices = prices;
    bench.set_budget(1_000_000);
    bench
        .mock
        .scenario("openai", "cache-write=1000000", 100)
        .await;
    let items: Vec<_> = (1..=3)
        .map(|i| {
            s::page(
                i,
                &format!("Cache write page {i}"),
                "A short product description that the provider writes into its prompt cache.",
            )
        })
        .collect();
    let q = s::predicate("cache-write-q", "Cache Write Q", &["title", "page_text"]);
    bench.run(&[s::active(q)], &items, s::options()).await;

    assert_eq!(
        bench.mock.posts(s::DECISIONS).len(),
        3,
        "jeder Eintrag wird gesendet"
    );
    assert_eq!(
        bench.count("cache-write-q", "Success"),
        3,
        "{:?}",
        bench.status_counts("cache-write-q")
    );
    assert!(!bench.ledger.snapshot().unwrap().halted, "keine Sperre");
    let write = usd_per_million_to_pico(write_usd).unwrap();
    let rows = bench.sent_rows();
    assert_eq!(rows.len(), 3);
    for row in &rows {
        let r = &row.record;
        let input = r.input_tokens.expect("Eingabe-Tokens");
        assert!(input > 0);
        assert_eq!(
            r.cache_write_tokens,
            Some(input),
            "alle Eingabe-Tokens geschrieben"
        );
        assert!(!r.over_reservation, "over_reservation = false: {r:?}");
        assert!(
            r.cost <= r.reservation,
            "{:?} ≤ {:?}",
            r.cost,
            r.reservation
        );
        // Ist-Kosten zum Cache-Schreibpreis (kaufmännisch gerundet), nicht zum Reservierungs-Maximum.
        let expected = (u128::from(input) * u128::from(write) + 500_000) / 1_000_000;
        assert_eq!(u128::from(r.cost.0), expected, "Ist-Kosten: {r:?}");
        // Reservierung = ⌈geschätzt × 1,25⌉ × Cache-Schreibpreis (höher als der Eingabepreis 0,10).
        let est = r.estimated_input_tokens.expect("geschätzte Eingabe-Tokens");
        let rates = prices("openai", "gpt-6-luna", "decisions").unwrap();
        assert_eq!(r.reservation, reservation_amount(est, 0, 0, &rates, false));
    }
    bench
}

// spec: AI-013 [M4]
// Nachtrag 08.12.2026, Kriterium 2 im Lauf: Preise 0,10 / 0,125, ai-mock meldet `cache_write_tokens` → jeder Eintrag
// wird gesendet, `over_reservation = false`, keine Sperre.
#[tokio::test]
async fn run_with_cache_writes_keeps_sending() {
    run_with_cache_writes(prices_0125, "0.125").await;
}

// spec: AI-013 [M4]
// Wie oben mit Cache-Schreibpreis 0,25 (2,5 × Eingabepreis): Die Ist-Kosten liegen über der bisherigen Reservierung
// (nur Eingabepreis) – ohne das Maximum hätte die Sperre nach dem ersten Request gegriffen; mit dem Maximum werden
// alle Einträge gesendet.
#[tokio::test]
async fn run_with_expensive_cache_writes_keeps_sending() {
    let bench = run_with_cache_writes(prices_025, "0.25").await;
    let table = s::test_prices("openai", "gpt-6-luna", "decisions").unwrap();
    for row in bench.sent_rows() {
        let r = &row.record;
        let old = reservation_amount(r.estimated_input_tokens.unwrap(), 0, 0, &table, false);
        assert!(
            r.cost > old,
            "Ist-Kosten {:?} über der bisherigen Reservierung {old:?}",
            r.cost
        );
    }
}
