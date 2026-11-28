//! M4-N01 Teil 4: Budget und kostenlose Einträge (08 AI-013, Entscheidung K4-60 (a) vom 28.11.2026) sowie doppelte
//! Seiten im Teil-Lauf (08 AI-020, Nachtrag 28.11.2026; AI-015). Prüfstand der D01-Abnahme (`acceptance_d01_support`):
//! Fixture-Seiten, ai-mock mit Anthropic (bezahlt, Preis aus der Testtabelle) und Ollama (Preis 0).
//!
//! K4-60 (a): Einträge mit Reservierung 0 (lokaler Anbieter bzw. Modell mit Preis 0) und Cache-Treffer laufen in allen
//! Fällen weiter – bei Budget 0, bei im Lauf erschöpftem Budget und nach der Sperre wegen überschrittener Reservierung.
//! `Budget exceeded` bekommen nur offene Einträge mit Reservierung > 0.
mod acceptance_d01_support;

use acceptance_d01_support as s;
use os_ai::catalog::Endpoint;
use os_ai::decisions::exec::{ActiveQuestion, RunItem, RunOptions, Selection};
use os_model::budget::{BudgetLedger, BudgetScope, MicroUsd, AREA_AI};

const CLOUD: &str = "d01t-fb-q";
const LOCAL: &str = "d01t-eq-choice";

fn questions() -> (ActiveQuestion, ActiveQuestion) {
    let values = ["product", "category", "other", "article"];
    let cloud = s::active_with(
        s::choice(CLOUD, "Fallback Q", &values, &["page_text"]),
        s::structured("anthropic", "mock-claude", Endpoint::Messages),
    );
    let local = s::active_with(
        s::choice(LOCAL, "Eq Choice", &values, &["title"]),
        s::structured("ollama", "mock-llama", Endpoint::ChatCompletions),
    );
    (cloud, local)
}

fn page(i: i64) -> RunItem {
    s::page(
        i,
        &format!("Local {i} MOCK-ID:d01t-eq"),
        &format!("Text {i} MOCK-ID:d01t-fb-choice"),
    )
}

fn pages(n: i64) -> Vec<RunItem> {
    (1..=n).map(page).collect()
}

fn again() -> RunOptions {
    RunOptions {
        selection: Selection::All,
        ..RunOptions::default()
    }
}

/// Prüfstand, in dem die bezahlte Frage für Seite 3 schon einmal erfolgreich lief (Cache-Eintrag in der Datei).
async fn bench_with_cached_page_3() -> s::Bench {
    let (cloud, _) = questions();
    let bench = s::Bench::new(&["anthropic", "ollama"], 1).await;
    bench
        .run(std::slice::from_ref(&cloud), &[page(3)], s::options())
        .await;
    assert_eq!(bench.status(3, CLOUD), "Success");
    bench
}

fn anthropic_rows(bench: &s::Bench) -> Vec<os_store::ai::requests::LoggedRequest> {
    bench
        .sent_rows()
        .into_iter()
        .filter(|r| r.record.provider == "anthropic")
        .collect()
}

/// Gemeinsame Erwartung: Ollama-Einträge aller Seiten `Success`, ein Ollama-Request je Seite; Seite 3 der bezahlten Frage
/// aus dem Cache ohne Request.
fn assert_free_entries_ran(bench: &s::Bench, n: usize) {
    assert_eq!(
        bench.count(LOCAL, "Success"),
        n,
        "Ollama-Einträge laufen weiter: {:?}",
        bench.status_counts(LOCAL)
    );
    assert_eq!(bench.mock.posts(s::OLLAMA_CHAT).len(), n);
    assert_eq!(
        bench.status(3, CLOUD),
        "Success (cached)",
        "Cache-Treffer läuft weiter: {:?}",
        bench.status_counts(CLOUD)
    );
}

// spec: AI-013 [M4]
// K4-60 (a), Fall 1 – Budget 0: die bezahlten offenen Einträge erhalten `Budget exceeded` (kein bezahlter Request), die
// Ollama-Einträge und der Cache-Treffer laufen.
#[tokio::test]
async fn budget_zero_keeps_free_entries_and_cache_hits() {
    let mut bench = bench_with_cached_page_3().await;
    let paid_before = bench.mock.posts(s::MESSAGES).len();
    bench.set_budget(0);
    let (cloud, local) = questions();
    bench.run(&[cloud, local], &pages(3), again()).await;
    assert_eq!(
        bench.mock.posts(s::MESSAGES).len(),
        paid_before,
        "kein bezahlter Request"
    );
    assert_eq!(bench.status(1, CLOUD), "Budget exceeded");
    assert_eq!(bench.status(2, CLOUD), "Budget exceeded");
    assert_free_entries_ran(&bench, 3);
}

// spec: AI-013 [M4]
// K4-60 (a), Fall 2 – im Lauf erschöpftes Budget: Das Budget deckt genau einen weiteren bezahlten Request (Kosten und
// Reservierung aus dem Vorlauf); die nächste bezahlte Reservierung scheitert. Danach erhalten nur bezahlte Einträge
// `Budget exceeded`; Ollama-Einträge und der Cache-Treffer laufen weiter.
#[tokio::test]
async fn budget_exhausted_during_the_run_keeps_free_entries_and_cache_hits() {
    let mut bench = bench_with_cached_page_3().await;
    let rows = anthropic_rows(&bench);
    assert_eq!(rows.len(), 1);
    let (cost, reservation) = (rows[0].record.cost.0, rows[0].record.reservation.0);
    assert!(cost > 0 && reservation >= cost, "{cost} / {reservation}");
    let spent = bench.logged_cost();
    bench.set_budget(spent + cost + reservation - 1);
    let paid_before = bench.mock.posts(s::MESSAGES).len();
    let (cloud, local) = questions();
    bench.run(&[cloud, local], &pages(3), again()).await;
    assert_eq!(
        bench.mock.posts(s::MESSAGES).len(),
        paid_before + 1,
        "genau ein weiterer bezahlter Request"
    );
    assert_eq!(
        bench.count(CLOUD, "Budget exceeded"),
        1,
        "{:?}",
        bench.status_counts(CLOUD)
    );
    assert_eq!(
        bench.count(CLOUD, "Success"),
        1,
        "{:?}",
        bench.status_counts(CLOUD)
    );
    assert_free_entries_ran(&bench, 3);
}

// spec: AI-013 [M4]
// K4-60 (a), Fall 3 – Sperre nach überschrittener Reservierung (gemeldete Kosten über der Reservierung, der Ledger sperrt
// weitere bezahlte Reservierungen): bezahlte Einträge `Budget exceeded` ohne Request, Ollama-Einträge und Cache-Treffer
// laufen weiter.
#[tokio::test]
async fn halted_budget_keeps_free_entries_and_cache_hits() {
    let bench = bench_with_cached_page_3().await;
    let r = bench
        .ledger
        .reserve(BudgetScope::task(AREA_AI, "decision"), MicroUsd(1))
        .unwrap();
    assert!(
        bench
            .ledger
            .settle(r.id, MicroUsd(2))
            .unwrap()
            .over_reservation
    );
    let paid_before = bench.mock.posts(s::MESSAGES).len();
    let (cloud, local) = questions();
    bench.run(&[cloud, local], &pages(3), again()).await;
    assert_eq!(
        bench.mock.posts(s::MESSAGES).len(),
        paid_before,
        "nach der Sperre kein bezahlter Request"
    );
    assert_eq!(bench.status(1, CLOUD), "Budget exceeded");
    assert_eq!(bench.status(2, CLOUD), "Budget exceeded");
    assert_free_entries_ran(&bench, 3);
}

// spec: AI-020 [M4]
// spec: AI-015 [M4]
// G (Nachtrag 28.11.2026 „Fortsetzen legt ihn an und sendet ihn genau einmal“): Steht dieselbe Seite zweimal in einem
// Teil-Lauf (aus der Datei gelesen und frisch gemeldet), entsteht je (URL, Frage) ein Eintrag: genau ein Request, ein
// `Success` (kein `Success (cached)`), eine Protokollzeile.
#[tokio::test]
async fn duplicate_page_in_a_partial_run_is_sent_once() {
    let bench = s::Bench::new(&["openai"], 4).await;
    let questions = [s::active(s::page_type(&["title"]))];
    let items = vec![
        s::page(1, "Fixture page 1", "Text."),
        s::page(2, "Fixture page 2", "Text."),
        s::page(1, "Fixture page 1", "Text."),
    ];
    bench
        .run(&questions, &items, s::options_concurrent(4))
        .await;
    let for_page_1: Vec<_> = bench
        .mock
        .bodies(s::DECISIONS)
        .into_iter()
        .filter(|b| s::decision_input_text(b).contains("Fixture page 1"))
        .collect();
    assert_eq!(
        for_page_1.len(),
        1,
        "genau ein Request für die doppelte Seite"
    );
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 2);
    assert_eq!(bench.status(1, "page-type"), "Success");
    assert_eq!(bench.count("page-type", "Success"), 2);
    assert_eq!(bench.count("page-type", "Success (cached)"), 0);
    let rows: Vec<_> = bench
        .log_rows()
        .into_iter()
        .filter(|r| r.record.url_id == Some(1))
        .collect();
    assert_eq!(rows.len(), 1, "eine Protokollzeile: {rows:?}");
    assert!(!rows[0].record.cache_hit);
}
