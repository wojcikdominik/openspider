//! M4-D02b: Auswahl der Einträge eines KI-Laufs im Laufrahmen `os_ai::run` gegen den ai-mock – „Budget erhöhen und
//! fortsetzen“ (nur `Budget exceeded`, 08 AI-013), „Refusals erneut versuchen“ (nur `Refusal`, umgeht den Cache nur für
//! Refusals, AI-015, AI-038), `Skipped (price unknown)` ist kein Endstatus (AI-010, Klärung K4-100). Voranschlag und Lauf
//! zählen dieselben Einträge (AI-012); der Voranschlag lässt die gewählten Zeilen unverändert.
#[path = "run_support.rs"]
mod rs;

use std::sync::Arc;

use os_ai::decisions::exec::{PriceLookup, RunEnd, Selection};
use os_ai::run::{estimate_decisions, run_decisions, DecisionsJob, JobConfirmation};
use os_model::budget::{BudgetLedger, BudgetLimits, MicroUsd};
use rs::*;

/// Neuer, bestätigter Lauf mit Auswahl `selection` über die Fragen `questions` (leer = alle aktiven).
fn selected(
    path: &std::path::Path,
    cfg: &os_model::CrawlConfig,
    pages: &[os_model::ai::hook::PageAiFields],
    questions: &[&str],
    selection: Selection,
) -> DecisionsJob {
    DecisionsJob {
        crawl_path: path.to_path_buf(),
        config: cfg.clone(),
        questions: questions.iter().map(|q| q.to_string()).collect(),
        pages: pages.to_vec(),
        confirmation: JobConfirmation::Confirmed,
        selection,
    }
}

fn count(path: &std::path::Path, id: &str, status: &str) -> u64 {
    counts(path, id).get(status).copied().unwrap_or(0)
}

fn estimated_items(estimate: &os_ai::decisions::exec::RunEstimate) -> u64 {
    estimate.tasks.iter().map(|t| t.estimate.items).sum()
}

fn spent(path: &std::path::Path) -> MicroUsd {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let ledger = os_store::ai::budget::open_ledger(f.conn(), BudgetLimits::default(), &[]).unwrap();
    ledger.snapshot().unwrap().spent
}

fn save_limits(path: &std::path::Path, crawl: MicroUsd) {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadWrite).unwrap();
    os_store::ai::budget::save_limits(
        f.conn(),
        &BudgetLimits {
            crawl,
            ..BudgetLimits::default()
        },
    )
    .unwrap();
}

// spec: AI-013 [M4]
// spec: AI-012 [M4]
// Kriterium: „„Budget erhöhen und fortsetzen“ sendet nur die Einträge mit `Budget exceeded`; bereits erfolgreiche Einträge
// werden nicht erneut angefragt.“ Fixture `site-partial/`: Frage 1 (Seitentyp, Seitentext) mit 19 `Success`, 2 `Error: 500 …`,
// 1 `Refusal`; Frage 2 (Titel) danach mit erschöpftem Budget → 22 × `Budget exceeded`. Nach dem Erhöhen zählt der Voranschlag
// genau diese 22 (und lässt sie unverändert), der Lauf sendet genau 22 Requests; Fehler, Refusal und Erfolge bleiben.
#[tokio::test]
async fn raising_the_budget_resends_only_budget_exceeded_entries() {
    let mock = Mock::start().await;
    let dir = tmp("d02b-budget");
    let pages = site_pages("site-partial");
    let path = crawl_file(&dir.0, &pages);
    let cfg = config(&[t_page_type(), run_question("title-only")], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);

    let first = run_decisions(
        &env,
        selected(&path, &cfg, &pages, &["t-page-type"], Selection::Open),
    )
    .await
    .unwrap();
    assert_eq!(first.end, RunEnd::Completed);
    assert_eq!(count(&path, "t-page-type", "Success"), 19);
    assert_eq!(count(&path, "t-page-type", "Refusal"), 1);
    let errors: u64 = counts(&path, "t-page-type")
        .iter()
        .filter(|(s, _)| s.starts_with("Error: "))
        .map(|(_, n)| n)
        .sum();
    assert_eq!(errors, 2, "{:?}", counts(&path, "t-page-type"));
    let before_q1 = counts(&path, "t-page-type");

    // Budget erschöpft: die zweite Frage erhält nur `Budget exceeded`.
    save_limits(&path, spent(&path));
    run_decisions(
        &env,
        selected(&path, &cfg, &pages, &["title-only"], Selection::Open),
    )
    .await
    .unwrap();
    assert_eq!(
        count(&path, "title-only", "Budget exceeded"),
        22,
        "{:?}",
        counts(&path, "title-only")
    );
    let posts = decisions_posts(&mock);
    let rows = logged(&path);

    // „Budget erhöhen“ (Grenze der Crawl-Datei) und Voranschlag derselben Auswahl: 22 Einträge, Zeilen unverändert.
    save_limits(&path, MicroUsd(5_000_000));
    let estimate = estimate_decisions(
        &env,
        &selected(&path, &cfg, &pages, &[], Selection::BudgetExceeded),
    )
    .unwrap();
    assert_eq!(estimated_items(&estimate), 22, "{estimate:?}");
    assert_eq!(
        count(&path, "title-only", "Budget exceeded"),
        22,
        "Voranschlag ändert nichts"
    );
    assert_eq!(decisions_posts(&mock), posts, "Voranschlag sendet nichts");

    let outcome = run_decisions(
        &env,
        selected(&path, &cfg, &pages, &[], Selection::BudgetExceeded),
    )
    .await
    .unwrap();
    assert_eq!(outcome.end, RunEnd::Completed);
    assert_eq!(
        decisions_posts(&mock) - posts,
        22,
        "nur die Einträge mit Budget exceeded"
    );
    assert_eq!(logged(&path) - rows, 22);
    assert_eq!(count(&path, "title-only", "Success"), 22);
    assert_eq!(
        counts(&path, "t-page-type"),
        before_q1,
        "Fehler, Refusal und Erfolge unverändert"
    );
}

// spec: AI-015 [M4]
// spec: AI-038 [M4]
// Kriterien: „Ein Eintrag mit Fehlerstatus wird beim nächsten Lauf erneut angefragt; ein Refusal nur nach „Refusals erneut
// versuchen“.“ und „Erneuter Lauf ohne Änderung → 0 Requests für die verweigerte Frage (Cache)“. Fixture `site-partial/`
// (1 × `MOCK-SCENARIO:refusal`): ein neuer Lauf sendet für den Refusal nichts; die Auswahl „Refusals“ umgeht den Cache nur
// für ihn – Voranschlag 1 Eintrag ohne Cache-Treffer, genau 1 Request; Erfolge kommen nicht erneut.
#[tokio::test]
async fn retrying_refusals_bypasses_the_cache_only_for_refusals() {
    let mock = Mock::start().await;
    let dir = tmp("d02b-refusal");
    let pages = site_pages("site-partial");
    let path = crawl_file(&dir.0, &pages);
    let cfg = config(&[t_page_type()], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    run_decisions(&env, selected(&path, &cfg, &pages, &[], Selection::Open))
        .await
        .unwrap();
    assert_eq!(count(&path, "t-page-type", "Refusal"), 1);
    let posts = decisions_posts(&mock);

    // Neuer Lauf ohne Änderung: nichts offen, der Refusal kommt aus dem Cache bzw. bleibt fertig.
    run_decisions(&env, selected(&path, &cfg, &pages, &[], Selection::Open))
        .await
        .unwrap();
    assert_eq!(
        decisions_posts(&mock),
        posts,
        "0 Requests ohne „Refusals erneut versuchen“"
    );

    let estimate = estimate_decisions(
        &env,
        &selected(&path, &cfg, &pages, &[], Selection::Refusals),
    )
    .unwrap();
    assert_eq!(estimated_items(&estimate), 1, "{estimate:?}");
    assert_eq!(
        estimate
            .tasks
            .iter()
            .map(|t| t.estimate.cached)
            .sum::<u64>(),
        0,
        "der Refusal gilt nicht als Cache-Treffer"
    );
    assert_eq!(
        count(&path, "t-page-type", "Refusal"),
        1,
        "Voranschlag ändert nichts"
    );

    let rows = logged(&path);
    run_decisions(
        &env,
        selected(&path, &cfg, &pages, &[], Selection::Refusals),
    )
    .await
    .unwrap();
    assert_eq!(decisions_posts(&mock) - posts, 1, "genau 1 Request");
    assert_eq!(logged(&path) - rows, 1);
    // Das Szenario verweigert weiterhin; Erfolge sind unverändert.
    assert_eq!(count(&path, "t-page-type", "Refusal"), 1);
    assert_eq!(count(&path, "t-page-type", "Success"), 19);
}

/// Preise ohne den Decisions-Endpunkt (Modell ohne bekannten Preis, AI-020 Nachtrag 26.11.2026).
struct NoDecisionsPrice;
impl PriceLookup for NoDecisionsPrice {
    fn rates(&self, provider: &str, model: &str, endpoint: &str) -> Option<os_ai::cost::Rates> {
        (endpoint != "decisions")
            .then(|| d01::TestPrices.rates(provider, model, endpoint))
            .flatten()
    }
}

// spec: AI-010 [M4]
// Klärung K4-100: „Lauf ohne Preis → Einträge `Skipped (price unknown)`; Preis eingeben, „KI-Analyse starten“ auf derselben
// Crawl-Datei → dieselben Einträge werden gesendet und tragen danach ein Ergebnis; Einträge mit anderem Status werden nicht
// erneut gesendet.“ Ohne Preis bleiben sie bei einem weiteren Lauf unverändert (0 Requests). Fixture `site/`.
#[tokio::test]
async fn price_unknown_entries_are_taken_up_again_once_a_price_is_known() {
    let mock = Mock::start().await;
    let dir = tmp("d02b-price");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    let cfg = config(&[t_page_type()], 5_000_000);
    let unpriced = os_ai::run::RunEnv {
        prices: Arc::new(NoDecisionsPrice),
        ..env(&mock, &["openai"], NO_CONFIRMATION)
    };
    run_decisions(
        &unpriced,
        selected(&path, &cfg, &pages, &[], Selection::Open),
    )
    .await
    .unwrap();
    assert_eq!(count(&path, "t-page-type", "Skipped (price unknown)"), 22);
    assert_eq!(count(&path, "t-page-type", "Skipped (scope)"), 3);
    assert_eq!(decisions_posts(&mock), 0);

    // Weiterhin ohne Preis: unverändert, kein Request.
    run_decisions(
        &unpriced,
        selected(&path, &cfg, &pages, &[], Selection::Open),
    )
    .await
    .unwrap();
    assert_eq!(count(&path, "t-page-type", "Skipped (price unknown)"), 22);
    assert_eq!(decisions_posts(&mock), 0);

    // Preis bekannt: der Voranschlag zählt die 22, der Lauf sendet genau sie.
    let priced = env(&mock, &["openai"], NO_CONFIRMATION);
    let estimate = estimate_decisions(
        &priced,
        &selected(&path, &cfg, &pages, &[], Selection::Open),
    )
    .unwrap();
    assert_eq!(estimated_items(&estimate), 22, "{estimate:?}");
    run_decisions(&priced, selected(&path, &cfg, &pages, &[], Selection::Open))
        .await
        .unwrap();
    assert_eq!(decisions_posts(&mock), 22);
    assert_eq!(count(&path, "t-page-type", "Success"), 22);
    assert_eq!(
        count(&path, "t-page-type", "Skipped (scope)"),
        3,
        "andere Status unverändert"
    );

    // Ein weiterer Lauf sendet nichts erneut.
    run_decisions(&priced, selected(&path, &cfg, &pages, &[], Selection::Open))
        .await
        .unwrap();
    assert_eq!(decisions_posts(&mock), 22);
}
