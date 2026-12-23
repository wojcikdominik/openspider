//! Platzhalter M4-K04 (Plan M4 E4): Teilkriterien aus AI-009, AI-010, AI-011 und INTEG-162, die erst mit späteren
//! Paketen prüfbar sind. Die Datenseite (Schlüsselablage, Preisauflösung, Modellwahl, effektive Stufe, `max_tokens`)
//! ist in `keys.rs`, `catalog_pricing.rs`, `catalog_resources.rs` und `model_choice.rs` geprüft. Aufgelöst durch
//! M4-N01 (Teil 2, Auflage D3: gelöschte Platzhalter mit Ersatztest im Bericht `docs/plan/M4-reports/n01.md`) bzw.
//! durch das im Grund genannte Paket.
//! M4-U03-N1 (01.12.2026): drei Platzhalter mit Grund U03 gelöscht (Dialog, Dateisystem-Scan nach einem Lauf, Preis im
//! Lauf), Ersatztests im Bericht `docs/plan/M4-reports/u03.md`.

// spec: AI-010 [M4]
// Ein gewähltes Modell, das in der Live-Liste fehlt, wird wie in INTEG-160 gemeldet („nicht mehr verfügbar“). Aufgelöst
// durch M4-U03 (K4-59 (a)): Entscheidung über `choice::availability` hier; Meldung „Modell <name> ist beim Anbieter nicht
// mehr verfügbar“ mit Auswahlliste in der Modellwahl: `features/ai/settings/accounts/accounts-u03.test.tsx`.
#[test]
fn missing_model_is_reported_like_integ_160() {
    use os_ai::catalog::choice::{availability, ModelAvailability};
    use os_ai::catalog::{AvailableModel, Endpoint, ModelRef, ProviderState};
    use os_ai::provider::{Capabilities, CapabilitySource, Model};
    let live = |ids: &[&str]| ProviderState {
        has_key: true,
        models: ids
            .iter()
            .map(|id| AvailableModel {
                model: Model {
                    provider: "openrouter".into(),
                    id: (*id).into(),
                    endpoint: "chat-completions".into(),
                    capabilities: Capabilities::default(),
                    capability_source: CapabilitySource::OpenRouterModels,
                    reasoning_levels: Vec::new(),
                },
                max_output_tokens: None,
            })
            .collect(),
    };
    let chosen = ModelRef::new("openrouter", "retired-model-1", Endpoint::ChatCompletions);
    let mut providers = std::collections::BTreeMap::new();
    providers.insert(
        "openrouter".to_string(),
        live(&["mock/text", "mock/vision"]),
    );
    assert_eq!(
        availability(&chosen, &providers),
        ModelAvailability::NoLongerAvailable
    );
    providers.insert("openrouter".to_string(), live(&["retired-model-1"]));
    assert_eq!(
        availability(&chosen, &providers),
        ModelAvailability::Available
    );
    providers.insert("openrouter".to_string(), ProviderState::default());
    assert_eq!(
        availability(&chosen, &providers),
        ModelAvailability::ProviderNotConnected
    );
}

// Platzhalter zu AI-011 gelöscht von M4-D02a (Plan M4 E4, Rumpf `panic!`): `<Q> Model`/`<Q> Source` und der Endpunkt der Protokollzeile prüft
// `os-app` `commands::ai_decisions::tests::fixture_site_with_the_five_questions` (Lauf gegen den ai-mock, Tab „AI
// Decisions“); den Ersatzweg (`self-reported`) prüfen `acceptance_d01_fallback` bzw. die Spalten
// `os_analyze::tabs::ai_decisions` (Bericht `docs/plan/M4-reports/d02a.md`).

// Platzhalter zu INTEG-162 gelöscht von M4-P02a (Rumpf `panic!`): Die Ausgabegrenze der Chat-Prompts prüft `prompts_run`,
// `chat_requests_carry_the_output_limit_and_no_reasoning`.
