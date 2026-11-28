//! M4-N01 (Auflage B8): neuer Statuswert `Skipped (price unknown)` (08 AI-020, Nachtrag 26.11.2026), additiv wie
//! `Skipped (input unavailable)`.
use os_ai::AiStatus;

// spec: AI-020 [M4]
// Kanonischer Text, Serde-Name, Rundreise; übersprungen, also weder im Filter „Errors“ noch in „Fehlgeschlagene erneut
// anfragen“.
#[test]
fn price_unknown_is_a_skipped_value_with_its_canonical_text() {
    let status = AiStatus::SkippedPriceUnknown;
    assert_eq!(status.to_string(), "Skipped (price unknown)");
    assert_eq!(
        serde_json::to_value(&status).unwrap(),
        serde_json::Value::String("Skipped (price unknown)".into())
    );
    assert_eq!(
        serde_json::from_str::<AiStatus>("\"Skipped (price unknown)\"").unwrap(),
        status
    );
    assert!(!status.is_error());
}
