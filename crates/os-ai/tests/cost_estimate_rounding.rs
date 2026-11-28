//! Rundung von niedrig/hoch im Kostenvoranschlag (AI-012, Nachtrag 26.11.2026; M4-N01 Auflage B9): × 0,75/× 1,25
//! (unkalibriert) bzw. × 0,9/× 1,1 (kalibriert), kaufmännisch auf ganze µUSD gerundet.
use os_ai::cost::{
    estimate_task, Calibration, EstimateItem, Executable, NoCache, PriceSource, Rates,
    TaskEstimateInput,
};
use os_model::budget::MicroUsd;

/// Sätze, bei denen jeder Request genau 3 µUSD kostet (feste Gebühr je Request, keine Tokenpreise).
fn three_micro_usd_per_request() -> Rates {
    Rates {
        per_request_pico: 3_000_000,
        ..Rates::free(PriceSource::Table)
    }
}

// spec: AI-012 [M4]
// Kriterium (Nachtrag 26.11.2026): Erwartet 3 µUSD, unkalibriert → niedrig 2 µUSD (2,25 gerundet), hoch 4 µUSD (3,75
// gerundet).
#[test]
fn low_and_high_are_rounded_half_up_to_whole_micro_usd() {
    let rates = three_micro_usd_per_request();
    let items = [EstimateItem {
        cache_key: None,
        input_chars: 0,
        images: 0,
    }];
    let input = TaskEstimateInput {
        task: "decision".into(),
        model: "gpt-6-luna".into(),
        items: &items,
        instruction_tokens: 0,
        expected_output_tokens: 0,
        rates: Some(&rates),
        api_key_present: true,
        calibration: Calibration::UNCALIBRATED,
        batch_capable: false,
    };
    let estimate = estimate_task(&input, &NoCache);
    assert_eq!(estimate.executable, Executable::Yes);
    assert!(!estimate.calibrated);
    assert_eq!(estimate.expected, Some(MicroUsd(3)));
    assert_eq!(estimate.low, Some(MicroUsd(2)), "2,25 → 2");
    assert_eq!(estimate.high, Some(MicroUsd(4)), "3,75 → 4");
}
