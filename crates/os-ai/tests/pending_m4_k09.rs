//! Platzhalter für Kriterien der Nachträge 24.11.2026 (Q00) zu AI-001 … AI-006, die erst spätere Pakete prüfbar machen
//! (M4-K09). Die Adapterseite ist umgesetzt und in `adapter_q00.rs` bzw. `contract_q00.rs` getestet. Die Platzhalter
//! für M4-K10 sind aufgelöst (`status_values_q00.rs`, `cost_q00.rs`).
//!
//! Aufgelöst durch M4-N01 (Teil 2, Auflage D3): der Hinweis im Aufgabendialog ist gelöscht (Ersatztest im Bericht
//! `docs/plan/M4-reports/n01.md`), die Volltextsuche nach einem KI-Lauf ist durch einen Lauf über `DecisionRun` gegen
//! ai-mock ersetzt (Prüfstand der D01-Abnahme). Die Batch-Zeilen folgen nach 1.1 (K4-18).
mod acceptance_d01_support;

use acceptance_d01_support as s;
use os_ai::catalog::Endpoint;

// spec: AI-003 [M4]
// Jede JSONL-Zeile eines Batch-Auftrags mit Ziel `/v1/responses` enthält `"store": false` (Teil des Property-Tests
// „jeder Request an /openai/v1/responses“; der synchrone Teil steht in adapter_q00.rs).
#[test]
#[ignore = "Klärung K4-18: Batch-Zeilen der Responses API (Batch-Modus AI-016 nach 1.1)"]
fn responses_batch_lines_send_store_false() {
    unimplemented!("M4-K06");
}

// spec: AI-005 [M4]
// Die Modellauswahl zeigt für `M-LC` `Long Context From 1000` (Wert: `OpenRouterModel::long_context_from`). Aufgelöst
// durch M4-U03 (K4-59 (a)): Datenteil hier (Mock-Liste aus 08 und Fixture `tests/fixtures/ai/accounts`), die Sicht der
// App in `os-app/tests/ai_accounts.rs` (`long_context_from_of_the_mock_list`), die Spalte der Modellauswahl in
// `features/ai/settings/accounts/accounts-u03.test.tsx`.
#[test]
fn openrouter_long_context_from_column() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/accounts/openrouter-models.json");
    let list: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let models: Vec<os_ai::adapters::openrouter::OpenRouterModel> = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(os_ai::adapters::openrouter::OpenRouterModel::from_json)
        .collect();
    let lc = models.iter().find(|m| m.id == "fx/m-lc").unwrap();
    assert_eq!(lc.long_context_from(), Some(1000));
    assert!(models
        .iter()
        .filter(|m| m.id != "fx/m-lc")
        .all(|m| m.long_context_from().is_none()));
}

const MARKERS: [&str; 3] = ["MOCK-REASONING-TEXT", "MOCK-ENCRYPTED", "MOCK-SIGNATURE"];

fn file_contains(path: &std::path::Path, needle: &str) -> bool {
    std::fs::read(path)
        .map(|bytes| bytes.windows(needle.len()).any(|w| w == needle.as_bytes()))
        .unwrap_or(false)
}

// spec: AI-001 [M4]
// Kriterium: „Volltextsuche nach `MOCK-REASONING-TEXT`, `MOCK-ENCRYPTED` und `MOCK-SIGNATURE` in Crawl-Datei,
// `ai_requests`, `ai_cache` und Anwendungslogs nach einem Lauf mit Szenario `reasoning=40` für Anthropic, OpenAI
// Responses und OpenRouter → 0 Treffer; die geparsten Ergebnisse sind dieselben wie ohne Szenario.“ Hier der KI-Lauf über
// den Ersatzweg (Anthropic, OpenRouter); Suche in der Crawl-Datei samt WAL (enthält `ai_requests`, `ai_cache`,
// `ai_answers`). OpenAI Responses ist kein Weg des Decision-Laufs; die Ergebnisgleichheit je Adapter prüft
// `contract_q00::reasoning_40_gives_the_same_result_on_every_adapter`.
#[tokio::test]
async fn reasoning_content_never_reaches_crawl_file_or_logs() {
    let values = ["product", "category", "other", "article"];
    for (provider, model, endpoint, path) in [
        ("anthropic", "mock-claude", Endpoint::Messages, s::MESSAGES),
        (
            "openrouter",
            "mock/text-small",
            Endpoint::ChatCompletions,
            s::COMPLETIONS,
        ),
    ] {
        let bench = s::Bench::new(&[provider], 1).await;
        bench.mock.scenario(provider, "reasoning=40", 100).await;
        let question = s::active_with(
            s::choice("d01t-fb-q", "Fallback Q", &values, &["page_text"]),
            s::structured(provider, model, endpoint),
        );
        let items: Vec<_> = (1..=3)
            .map(|i| {
                s::page(
                    i,
                    &format!("Reasoning {i}"),
                    &format!("Text {i} MOCK-ID:d01t-fb-choice"),
                )
            })
            .collect();
        bench.run(&[question], &items, s::options()).await;
        assert_eq!(bench.mock.posts(path).len(), 3, "{provider}");
        assert_eq!(bench.count("d01t-fb-q", "Success"), 3, "{provider}");
        assert!(bench.cache_rows() > 0, "{provider}: Ergebnisse im Cache");
        // Dass der Mock mit `reasoning=40` die Inhalte liefert, prüft `contract_q00` (Antworten der Adapter).
        let wal = bench.path.with_extension("ospider-wal");
        for file in [bench.path.clone(), wal] {
            for marker in MARKERS {
                assert!(
                    !file_contains(&file, marker),
                    "{provider}: {marker} in {}",
                    file.display()
                );
            }
        }
    }
}
