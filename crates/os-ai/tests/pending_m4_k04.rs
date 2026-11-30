//! Platzhalter M4-K04 (Plan M4 E4): Teilkriterien aus AI-009, AI-010, AI-011 und INTEG-162, die erst mit späteren
//! Paketen prüfbar sind. Die Datenseite (Schlüsselablage, Preisauflösung, Modellwahl, effektive Stufe, `max_tokens`)
//! ist in `keys.rs`, `catalog_pricing.rs`, `catalog_resources.rs` und `model_choice.rs` geprüft. Aufgelöst durch
//! M4-N01 (Teil 2, Auflage D3: gelöschte Platzhalter mit Ersatztest im Bericht `docs/plan/M4-reports/n01.md`) bzw.
//! durch das im Grund genannte Paket.

// spec: AI-009
// Dialog „KI-Anbieter“: OpenRouter läuft durch denselben INTEG-001-Testsatz (fünf KI-Einträge), Anzeige „aus
// Umgebungsvariable“, nach `Verbunden` Anzahl Modelle und (nur OpenRouter) Kontostand. Daten: `AiKeyStore::status`
// mit `KeySource::Environment` (geprüft).
#[test]
#[ignore = "wartet auf M4-U03: Dialog KI-Anbieter mit Schlüsselfeldern und Verbinden (K4-58)"]
fn provider_dialog_runs_integ_001_suite_for_openrouter_and_shows_env_source() {
    panic!("Oberfläche des Dialogs KI-Anbieter (AI-009, INTEG-001)");
}

// spec: AI-009
// Dateisystem-Scan nach `sk-TEST-AI-009` über Crawl-Datei, Profil, Protokoll (AI-014), Exporte, Logs und
// Absturzberichte nach einem KI-Lauf → 0 Treffer. Geprüft sind bisher Debug-Ausgaben, Status, Fehlertexte und das
// exportierte Aufgabenprofil.
#[test]
#[ignore = "wartet auf M4-U03: Schlüssel in der App hinterlegen, danach Dateisystem-Scan nach einem KI-Lauf"]
fn no_key_in_any_file_after_an_ai_run() {
    panic!("Volltextsuche nach sk-TEST-AI-009 im Datenverzeichnis nach einem Lauf");
}

// spec: AI-010 [M4]
// Modell ohne Preis: Kostenschätzung zeigt „Preis unbekannt“, ein Lauf mit Budget startet die Aufgabe erst nach Eingabe
// eines Preises; Hinweis „Preis möglicherweise veraltet“ im Kostenvoranschlag. M4-U03 (K4-59 (a)) baut Eingabe und
// Hinweis (os-app `ai_accounts.rs`: `user_override_wins_persists_and_reset_removes_it`,
// `stale_table_prices_are_marked_in_the_estimate_rows`); der Lauf der App übernimmt die Eingabe erst, wenn
// `ai_run::run_env` die Preise aus `ai_accounts::price_lookup` nimmt (Datei außerhalb von U03, Bericht M4-U03).
#[test]
#[ignore = "wartet auf M4-U03: Lauf der App mit den Preisen aus dem Dialog KI-Anbieter › Preise (ai_run::run_env, Klärung beim Planer)"]
fn unknown_and_stale_prices_in_the_estimate() {
    panic!("Kostenvoranschlag mit unbekanntem und veraltetem Preis");
}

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

// spec: AI-011
// Spalte `<Q> Model` zeigt das tatsächlich verwendete Modell, `<Q> Source = self-reported` im Ersatzweg; die
// Kostenspalte verwendet den Preis des genutzten Endpunkts (Protokoll `Endpoint = decisions` bzw. `responses`). Daten:
// `TaskPlan::model_ref`, `uses_decisions_api` (geprüft).
#[test]
#[ignore = "wartet auf M4-D02a: Ergebnisspalten <Q> Model und <Q> Source (AI-036)"]
fn result_columns_show_the_used_model_and_endpoint_price() {
    panic!("Lauf mit gpt-6-luna in decision und suggest-title gegen ai-mock");
}

// spec: INTEG-162 [M4]
// Chat-Prompt über den Anthropic-Mock → `max_tokens = 6144` ohne `thinking`; über OpenAI Responses
// `max_output_tokens = 6144` ohne `reasoning`; Modell mit Grenze 4.000 → 4.000 (Mock-Log). Die Regel
// `chat_prompt_max_tokens` ist geprüft.
#[test]
#[ignore = "wartet auf M4-P02: Ausführung der Chat-Prompts aus 04"]
fn chat_prompt_requests_carry_the_output_limit() {
    panic!("Mock-Log eines Chat-Prompts (INTEG-162, Nachtrag)");
}
