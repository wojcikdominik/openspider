//! Platzhalter M4-K05 (Plan M4 E4): Kriterien von AI-012 – AI-014, die einen Crawl-Lauf mit KI-Ausführung, den
//! Dialog „Kostenvoranschlag“ oder das Statusleistenfeld brauchen. Die Bibliotheksteile sind in den `cost_*`-Tests
//! geprüft; hier steht je Kriterium der Ende-zu-Ende-Test gegen ai-mock.
//!
//! Aufgelöst durch M4-N01 (Teil 2, Auflagen D1, D2/D6, D3; Regel M4.md E4, Nachtrag 28.11.2026): Platzhalter mit Rumpf
//! `unimplemented!`, deren Verhalten ein anderer Test mit derselben Spec-ID prüft, sind gelöscht (Ersatztests im Bericht
//! `docs/plan/M4-reports/n01.md`); die übrigen sind durch echte Läufe über `DecisionRun` gegen ai-mock ersetzt
//! (Prüfstand der D01-Abnahme, `acceptance_d01_support`). Zwei Platzhalter warten auf ungebaute Pakete.
mod acceptance_d01_support;

use acceptance_d01_support as s;
use os_ai::cache::CacheOptions;
use os_ai::catalog::Endpoint;
use os_ai::decisions::exec::{RunItem, RunOptions, Selection};

fn again() -> RunOptions {
    RunOptions {
        selection: Selection::All,
        ..RunOptions::default()
    }
}

/// `n` Seiten im Geltungsbereich mit gleich langem Titel (gleiche Token-Zahl je Request).
fn equal_pages(n: i64, prefix: &str) -> Vec<RunItem> {
    (1..=n)
        .map(|i| s::page(i, &format!("{prefix} {i:02}"), "Text."))
        .collect()
}

fn within(estimate: u64, actual: u64, percent: u64) -> bool {
    estimate.abs_diff(actual) * 100 <= actual * percent
}

// spec: AI-012 [M4]
// Kriterium: „Für die Fixture-Site (|G| = 25), Frage „Seitentyp" über Decisions (`gpt-6-luna`, 0,10 USD/1M) zeigt der
// Voranschlag `Items = 22` (|S|; die 3 URLs außerhalb des Geltungsbereichs erscheinen nicht als Einträge) und weicht in der
// erwarteten Schätzung höchstens ±25 % von den später protokollierten Ist-Kosten der 22 Requests ab; nach Kalibrierung
// (20 Requests) höchstens ±5 % (Mock-Tokenzählung deterministisch).“ Fixture-Site wie in der D01-Abnahme nachgebildet.
#[tokio::test]
async fn estimate_for_the_page_type_question_is_within_25_then_5_percent_of_logged_cost() {
    let bench = s::Bench::new(&["openai"], 1).await;
    let items = s::site(|i| format!("Page {i} of the fixture site."));
    let questions = [s::active(s::page_type(&["title"]))];
    let before = bench.estimate(&questions, &items, s::options());
    assert_eq!(before.tasks.len(), 1, "{before:?}");
    assert_eq!(before.tasks[0].estimate.items, 22, "Items = 22");
    let expected = before.totals.expected.0;
    bench.run(&questions, &items, s::options()).await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 22);
    let logged = bench.logged_cost();
    assert!(logged > 0, "Ist-Kosten protokolliert");
    assert!(
        within(expected, logged, 25),
        "unkalibriert: Voranschlag {expected} µUSD, Ist {logged} µUSD"
    );
    // Nach 22 protokollierten Requests (≥ 20) gilt der Voranschlag als kalibriert; ohne Cache schätzt er dieselben 22.
    let no_cache = RunOptions {
        selection: Selection::All,
        cache: CacheOptions {
            use_cache: false,
            ..CacheOptions::default()
        },
        ..RunOptions::default()
    };
    let after = bench.estimate(&questions, &items, no_cache);
    assert_eq!(after.tasks[0].estimate.items, 22);
    assert!(
        after.tasks[0].estimate.calibrated,
        "Voranschlag nach 22 protokollierten Requests kalibriert: {after:?}"
    );
    let calibrated = after.totals.expected.0;
    assert!(
        within(calibrated, logged, 5),
        "kalibriert: Voranschlag {calibrated} µUSD, Ist {logged} µUSD"
    );
}

// spec: AI-013 [M4]
// Kriterium: „Crawl-Budget 0,010 USD, jeder Request kostet laut Mock 0,004 USD, Reservierung ≤ 0,004 USD → genau 2
// Requests werden gesendet; alle weiteren Einträge erhalten `Budget exceeded` (Mock-Zähler = 2).“ Kosten und Reservierung
// je Request liest der Test aus einem Vorlauf; das Budget deckt genau zwei Requests (2 × Kosten + Reservierung − 1).
#[tokio::test]
async fn budget_limits_the_mock_counter_to_two_requests() {
    let questions = [s::active(s::page_type(&["title"]))];
    let probe = s::Bench::new(&["openai"], 1).await;
    probe
        .run(&questions, &equal_pages(3, "Budget page"), s::options())
        .await;
    let rows = probe.sent_rows();
    assert_eq!(rows.len(), 3);
    let cost = rows[0].record.cost.0;
    let reservation = rows[0].record.reservation.0;
    assert!(cost > 0 && reservation >= cost, "{cost} / {reservation}");
    assert!(
        rows.iter()
            .all(|r| r.record.cost.0 == cost && r.record.reservation.0 == reservation),
        "gleiche Kosten je Request"
    );
    let mut bench = s::Bench::new(&["openai"], 1).await;
    bench.set_budget(2 * cost + reservation - 1);
    bench
        .run(&questions, &equal_pages(10, "Budget page"), s::options())
        .await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 2, "Mock-Zähler = 2");
    assert_eq!(bench.count("page-type", "Success"), 2);
    assert_eq!(bench.count("page-type", "Budget exceeded"), 8);
    assert!(bench.logged_cost() < 2 * cost + reservation);
}

// spec: AI-013
// Ohne Ersatzweg: „Budget erhöhen und fortsetzen“ ist nicht gebaut – `ai.settingsSet {raiseBudget}` (U01) hebt nur die
// Grenze, `ai.decisionsRun` (D05) sendet nur offene Einträge (`Selection::Open`); die Schaltfläche und der Weg, der nur
// `Budget exceeded` neu sendet, gehören M4-D02b (prompt_notes, w5-offene-fragen.md Abschnitt H). Befund im Bericht.
#[test]
#[ignore = "wartet auf M4-D02b: Schaltfläche „Budget erhöhen und fortsetzen“ sendet nur Budget exceeded neu"]
fn raising_the_budget_resends_only_budget_exceeded_entries() {
    // Nur Einträge mit `Budget exceeded` werden erneut angefragt; erfolgreiche nicht (Mock-Zähler).
    unimplemented!("M4-U01");
}

// spec: AI-013 [M4]
// Kriterium: „Bei Budget 0 werden ausschließlich Ollama-Aufgaben (Kosten 0) und Cache-Treffer ausgeführt.“
// Teil 1: Crawl-Datei ohne Verbrauch, Budget 0 von Anfang an, eine bezahlte (Anthropic) und eine Ollama-Frage je Seite.
// Teil 2: Cache-Treffer eines früheren bezahlten Laufs derselben Datei nach Senken des Budgets auf 0.
#[tokio::test]
async fn budget_zero_runs_only_ollama_and_cache_hits_against_ai_mock() {
    let values = ["product", "category", "other", "article"];
    let cloud = s::active_with(
        s::choice("d01t-fb-q", "Fallback Q", &values, &["page_text"]),
        s::structured("anthropic", "mock-claude", Endpoint::Messages),
    );
    let local = s::active_with(
        s::choice("d01t-eq-choice", "Eq Choice", &values, &["title"]),
        s::structured("ollama", "mock-llama", Endpoint::ChatCompletions),
    );
    let page = |i: i64| {
        s::page(
            i,
            &format!("Local {i} MOCK-ID:d01t-eq"),
            &format!("Text {i} MOCK-ID:d01t-fb-choice"),
        )
    };

    let mut fresh = s::Bench::new(&["anthropic", "ollama"], 1).await;
    fresh.set_budget(0);
    fresh
        .run(
            &[cloud.clone(), local.clone()],
            &[page(1), page(2)],
            s::options(),
        )
        .await;
    assert_eq!(
        fresh.mock.posts(s::MESSAGES).len(),
        0,
        "kein bezahlter Request"
    );
    assert_eq!(fresh.count("d01t-fb-q", "Budget exceeded"), 2);
    assert_eq!(
        fresh
            .status_counts("d01t-eq-choice")
            .get("Success")
            .copied(),
        Some(2),
        "Ollama-Einträge laufen bei Budget 0: {:?}",
        fresh.status_counts("d01t-eq-choice")
    );
    assert_eq!(fresh.mock.posts(s::OLLAMA_CHAT).len(), 2);

    let mut cached = s::Bench::new(&["anthropic"], 1).await;
    cached
        .run(std::slice::from_ref(&cloud), &[page(1)], s::options())
        .await;
    assert_eq!(cached.status(1, "d01t-fb-q"), "Success");
    let posts = cached.mock.posts(s::MESSAGES).len();
    cached.set_budget(0);
    cached
        .run(std::slice::from_ref(&cloud), &[page(1), page(2)], again())
        .await;
    assert_eq!(cached.status(1, "d01t-fb-q"), "Success (cached)");
    assert_eq!(cached.status(2, "d01t-fb-q"), "Budget exceeded");
    assert_eq!(
        cached.mock.posts(s::MESSAGES).len(),
        posts,
        "Cache-Treffer ohne Request"
    );
}

// spec: AI-014 [M4]
// Kriterium: „Cache-Treffer erzeugen eine Zeile mit `Cache Hit = true`, `Cost = 0` und ohne HTTP-Request (Mock-Log
// unverändert).“
#[tokio::test]
async fn cache_hit_rows_do_not_touch_the_mock_log() {
    let bench = s::Bench::new(&["openai"], 1).await;
    let questions = [s::active(s::page_type(&["title"]))];
    let items = equal_pages(3, "Cached page");
    bench.run(&questions, &items, s::options()).await;
    let log_before = bench.mock.log().len();
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 3);
    bench.run(&questions, &items, again()).await;
    assert_eq!(bench.mock.log().len(), log_before, "Mock-Log unverändert");
    let hits: Vec<_> = bench
        .log_rows()
        .into_iter()
        .filter(|r| r.record.cache_hit)
        .collect();
    assert_eq!(hits.len(), 3, "eine Zeile je Cache-Treffer");
    for row in &hits {
        assert_eq!(row.record.cost.0, 0, "{row:?}");
        assert_eq!(row.record.http_status, None, "{row:?}");
    }
}

// spec: AI-014 [M4]
// Kriterium: „Wiederholte Versuche (INTEG-005) erscheinen als eine Zeile mit `Retries = n`; Kosten fehlgeschlagener
// Versuche ohne `usage` sind 0.“ Szenario `429x2`.
#[tokio::test]
async fn scenario_429x2_logs_one_row_with_retries_2() {
    let bench = s::Bench::new(&["openai"], 1).await;
    bench.mock.scenario("openai", "429x2", 3).await;
    let items = [s::page(1, "Retried page", "Text.")];
    bench
        .run(&[s::active(s::page_type(&["title"]))], &items, s::options())
        .await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 3, "1 + 2 Versuche");
    assert_eq!(bench.status(1, "page-type"), "Success");
    let rows = bench.log_rows();
    assert_eq!(rows.len(), 1, "eine Zeile");
    assert_eq!(rows[0].record.retries, 2);
    assert_eq!(rows[0].record.http_status, Some(200));
    let probe = s::Bench::new(&["openai"], 1).await;
    probe
        .run(&[s::active(s::page_type(&["title"]))], &items, s::options())
        .await;
    assert_eq!(
        rows[0].record.cost.0,
        probe.log_rows()[0].record.cost.0,
        "fehlgeschlagene Versuche kosten 0"
    );
}

// spec: AI-014
// Die Summenzeile entsteht mit der Ansicht „KI-Protokoll“ (M4-U02, Entscheidung 28.11.2026); die Gleichheit von Ledger und
// Protokollsumme prüfen `cost_log::the_log_holds_no_page_content_and_its_sum_matches_the_budget_display` und
// `acceptance_v01_core::tight_budget_sends_exactly_what_fits_and_marks_the_rest`.
#[test]
#[ignore = "wartet auf M4-U02: Summenzeile der Ansicht KI-Protokoll gegen den Tooltip des Statusleistenfelds Kosten"]
fn log_sum_and_status_bar_tooltip_agree_to_one_micro_usd() {
    // Bibliotheksteil: cost_log::the_log_holds_no_page_content_and_its_sum_matches_the_budget_display.
    unimplemented!("M4-U01");
}
