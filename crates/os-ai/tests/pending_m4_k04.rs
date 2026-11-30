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

// spec: AI-010
// Modell ohne Preis: Kostenschätzung zeigt „Preis unbekannt“, ein Lauf mit Budget startet die Aufgabe erst nach Eingabe
// eines Preises; Hinweis „Preis möglicherweise veraltet“ im Kostenvoranschlag. Daten: `PriceCatalog::resolve` = `None`,
// `ResolvedPrice::possibly_stale` (geprüft).
#[test]
#[ignore = "wartet auf M4-U03: Eingabe eines Preises im Dialog KI-Anbieter › Preise (AI-010, Nachtrag 28.11.2026)"]
fn unknown_and_stale_prices_in_the_estimate() {
    panic!("Kostenvoranschlag mit unbekanntem und veraltetem Preis");
}

// spec: AI-010
// Ein gewähltes Modell, das in der Live-Liste fehlt, wird wie in INTEG-160 gemeldet („nicht mehr verfügbar“). Daten:
// `choice::availability` (geprüft).
#[test]
#[ignore = "wartet auf M4-U01: Modellwahl mit Meldung nicht mehr verfügbar"]
fn missing_model_is_reported_like_integ_160() {
    panic!("Oberfläche der Modellwahl (AI-010, INTEG-160)");
}

// Platzhalter zu AI-011 gelöscht von M4-D02a (Plan M4 E4, Rumpf `panic!`): `<Q> Model`/`<Q> Source` und der Endpunkt der Protokollzeile prüft
// `os-app` `commands::ai_decisions::tests::fixture_site_with_the_five_questions` (Lauf gegen den ai-mock, Tab „AI
// Decisions“); den Ersatzweg (`self-reported`) prüfen `acceptance_d01_fallback` bzw. die Spalten
// `os_analyze::tabs::ai_decisions` (Bericht `docs/plan/M4-reports/d02a.md`).

// spec: INTEG-162 [M4]
// Chat-Prompt über den Anthropic-Mock → `max_tokens = 6144` ohne `thinking`; über OpenAI Responses
// `max_output_tokens = 6144` ohne `reasoning`; Modell mit Grenze 4.000 → 4.000 (Mock-Log). Die Regel
// `chat_prompt_max_tokens` ist geprüft.
#[test]
#[ignore = "wartet auf M4-P02: Ausführung der Chat-Prompts aus 04"]
fn chat_prompt_requests_carry_the_output_limit() {
    panic!("Mock-Log eines Chat-Prompts (INTEG-162, Nachtrag)");
}
