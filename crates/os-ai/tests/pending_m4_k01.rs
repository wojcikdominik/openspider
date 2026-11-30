//! Platzhalter M4-K01 (Plan M4 E4): Teilkriterien aus AI-002 und AI-005, die erst mit späteren Paketen bzw. einer
//! Mock-Erweiterung prüfbar sind. Die Adapterteile sind in `adapter_anthropic.rs` und `adapter_openrouter.rs` geprüft.
//! Aufgelöst durch M4-N01 (Teil 2, Auflage D3): gelöschte Platzhalter mit Ersatztest im Bericht
//! `docs/plan/M4-reports/n01.md`; die übrigen warten auf das genannte Paket bzw. sind dort als Befund gemeldet.

// spec: AI-002
// Im Batch-Modus (AI-016) laufen Aufgaben mit Modell C synchron. Daten: `AnthropicModel::runs_in_batch` (geprüft);
// der Batch-Weg ist in 1.1 nicht gebaut (K4-18).
#[test]
#[ignore = "Klärung K4-18: Batch-Modus AI-016 nach 1.1"]
fn tasks_with_model_c_run_synchronously_in_batch_mode() {
    panic!("Batch-Ausführung über os-ai::batch mit Modell C");
}

// spec: AI-005 [M4]
// Modellauswahl mit `Model`, `Context`, `Input $/1M`, `Output $/1M`, `Per Request $`, `Per Image $`, `Structured
// Output`, `Vision`; Schema-Aufgaben ausgegraut mit Hinweis. Aufgelöst durch M4-U03 (K4-59 (a)): die Werte der Spalten
// aus der Fixture `tests/fixtures/ai/accounts/openrouter-models.json` (8 Modelle, 3 ohne Structured Output, 2 mit
// Vision); die Sicht der App prüft `os-app/tests/ai_accounts.rs`, die Oberfläche (Suche, Ausgrauen mit Hinweis)
// `features/ai/settings/accounts/accounts-u03.test.tsx` und `e2e/ai-accounts`.
#[test]
fn model_picker_shows_price_columns_and_greys_out_models_without_structured_output() {
    use os_ai::adapters::anthropic::Selectability;
    use os_ai::adapters::openrouter::OpenRouterModel;
    use os_ai::provider::Capabilities;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/accounts/openrouter-models.json");
    let list: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let models: Vec<OpenRouterModel> = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(OpenRouterModel::from_json)
        .collect();
    assert_eq!(models.len(), 8);
    let priced = models.iter().find(|m| m.id == "fx/priced").unwrap();
    assert_eq!(priced.input_per_million(), "3.00");
    assert_eq!(priced.output_per_million(), "15.00");
    assert_eq!(priced.context_length, Some(128_000));
    let fees = models.iter().find(|m| m.id == "fx/fees-vision").unwrap();
    assert_eq!(fees.per_request(), "0.0010");
    assert_eq!(fees.per_image(), "0.0020");
    let schema = Capabilities {
        text: true,
        structured_output: true,
        ..Capabilities::default()
    };
    let greyed: Vec<&str> = models
        .iter()
        .filter(|m| m.selectable_for(schema) != Selectability::Selectable)
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(greyed, ["fx/plain-1", "fx/plain-2", "fx/plain-3"]);
    assert_eq!(models.iter().filter(|m| m.vision()).count(), 2);
}

// spec: AI-005
// Kontostand im Dialog „KI-Anbieter“: `Limit Remaining 5.80`, `Limit Reset monthly`, Variante `Limit Remaining:
// unbegrenzt`; nach einem endgültigen Kontingentfehler neu geladen. Daten: `KeyBalance`, `last_balance` (geprüft).
#[test]
#[ignore = "wartet auf M4-U03: Anzeige des Kontostands (Dialog API-Zugriff › KI, K4-58)"]
fn balance_display_shows_limit_remaining_and_unlimited() {
    panic!("Oberfläche des Kontostands (AI-009)");
}
