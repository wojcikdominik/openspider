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

// spec: AI-005
// Modellauswahl mit `Model`, `Context`, `Input $/1M`, `Output $/1M`, `Per Request $`, `Per Image $`, `Structured
// Output`, `Vision`; Schema-Aufgaben ausgegraut mit Hinweis. Daten: `OpenRouterModel` (geprüft).
#[test]
#[ignore = "wartet auf M4-U01: Modellauswahl mit Suche und Preisspalten"]
fn model_picker_shows_price_columns_and_greys_out_models_without_structured_output() {
    panic!("Oberfläche der OpenRouter-Modellauswahl");
}

// spec: AI-005
// Kontostand im Dialog „KI-Anbieter“: `Limit Remaining 5.80`, `Limit Reset monthly`, Variante `Limit Remaining:
// unbegrenzt`; nach einem endgültigen Kontingentfehler neu geladen. Daten: `KeyBalance`, `last_balance` (geprüft).
#[test]
#[ignore = "wartet auf M4-U03: Anzeige des Kontostands (Dialog API-Zugriff › KI, K4-58)"]
fn balance_display_shows_limit_remaining_and_unlimited() {
    panic!("Oberfläche des Kontostands (AI-009)");
}
