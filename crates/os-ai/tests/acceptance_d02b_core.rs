//! Unabhängige Abnahme M4-D02b (os-ai, Kern): Auswahl der Einträge je Aktion der Laufsteuerung, Voranschlag = Lauf,
//! K4-100 und Pausenhinweis im Register der Laufsteuerung.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`: AI-020 (Statustabelle; „Fehlgeschlagene erneut anfragen sendet nur
//! Einträge mit `Error: …`, `Quota exceeded`, `Budget exceeded`“; Nachtrag K4-13 „offen“/„fertig“; „Pending (batch)“ bleibt
//! in allen Fällen unverändert), AI-013 („Budget erhöhen und fortsetzen sendet nur die Einträge mit `Budget exceeded`“),
//! AI-015 („Refusals erneut versuchen“ umgeht den Cache nur für Refusals), AI-038, AI-012 (Voranschlag zählt die Einträge
//! des Laufs) und AI-010, Klärung K4-100 vom 01.12.2026 (`Skipped (price unknown)` ist kein Endstatus).
//!
//! Prüfstand: Crawl-Datei mit 30 Seiten im Geltungsbereich S und 3 außerhalb, eine Seitenfrage. Ein echter erster Lauf
//! gegen den ai-mock erzeugt zwei echte Refusals (mit Cache-Eintrag) und Erfolge; danach erhalten 24 Einträge je einen der
//! übrigen Statuswerte aus der Tabelle von AI-020, und die Cache-Einträge der Erfolge werden gelöscht – so wird jeder
//! Eintrag, den eine Aktion fälschlich auswählt, im Mock-Log sichtbar (kein stiller Cache-Treffer).
//!
//! Die Cache-Option des Laufs setzt in der App der Laufrahmen (`run::job`); dieser Test setzt sie für „Refusals erneut
//! versuchen“ so, wie AI-015 es verlangt. Den Weg über den Laufrahmen prüft `crates/os-app/tests/acceptance_d02b_app.rs`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_d01_support/mod.rs"]
mod s;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use os_ai::cache::CacheOptions;
use os_ai::decisions::exec::{ActiveQuestion, RunItem, RunOptions, Selection};
use os_ai::limits::{
    Limiter, LimitsConfig, PauseReason, RateLimitSnapshot, TokenRounding, TokioClock,
};
use serde_json::Value;

const Q: &str = "d02b-core";
const IN_SCOPE: i64 = 30;

/// Statuswerte aus der Tabelle von AI-020 (mit den Nachträgen 24.11. und 26.11.2026), die der Test von Hand setzt.
/// `Refusal` entsteht echt (mit Cache-Eintrag), `Skipped (scope)` tragen die drei Seiten außerhalb von S, `Success` die
/// übrigen vier Seiten.
const SET: [&str; 24] = [
    "Success (cached)",
    "Pending",
    "Pending (batch)",
    "Pending (confirmation)",
    "Pending (consent)",
    "Skipped (segment)",
    "Skipped (empty input)",
    "Skipped (policy)",
    "Skipped (no capable model)",
    "Skipped (image too large)",
    "Skipped (unsupported format)",
    "Skipped (no declared language)",
    "Skipped (price unknown)",
    "Skipped (input unavailable)",
    "Budget exceeded",
    "Quota exceeded",
    "Error: Missing API key",
    "Error: Timeout nach 30 s",
    "Error: Invalid output",
    "Error: Missing answer",
    "Error: Batch expired",
    "Error: Connection failed",
    "Error: Output limit reached",
    "Error: 500 Internal Server Error",
];

fn items() -> Vec<RunItem> {
    let mut items: Vec<RunItem> = (1..=IN_SCOPE)
        .map(|i| {
            s::page(
                i,
                &format!("D02b Seite {i}"),
                &format!("Text der Seite {i}."),
            )
        })
        .collect();
    let mut noindex = s::page(31, "Noindex", "Versteckt.");
    noindex.indexable = false;
    let mut missing = s::page(32, "Not found", "Fehlerseite.");
    missing.status_code = Some(404);
    let mut redirect = s::page(33, "", "");
    redirect.status_code = Some(301);
    redirect.content_class = String::new();
    redirect.data.title = None;
    redirect.data.page_text = None;
    items.extend([noindex, missing, redirect]);
    items
}

fn questions() -> Vec<ActiveQuestion> {
    vec![s::active(s::predicate(Q, "D02b Kern", &["url", "title"]))]
}

/// Laufoptionen einer Auswahl; „Refusals erneut versuchen“ umgeht den Cache nur für Refusals (AI-015).
fn options(selection: Selection) -> RunOptions {
    RunOptions {
        selection,
        cache: CacheOptions {
            retry_refusals: selection == Selection::Refusals,
            ..CacheOptions::default()
        },
        ..RunOptions::default()
    }
}

/// Soll aus der Spec: sendet die Aktion `selection` einen Eintrag mit Status `status`?
fn soll(selection: Selection, status: &str) -> bool {
    match selection {
        // „KI-Analyse starten“: offene Einträge (AI-020 K4-13: `Pending`; wartende werden nach erteilter Bestätigung bzw.
        // Einwilligung gesendet, Nachtrag 26.11.2026) und `Skipped (price unknown)` bei bekanntem Preis (K4-100).
        // `Pending (batch)` bleibt in allen Fällen unverändert; fertige Einträge werden nicht erneut gesendet.
        Selection::Open => matches!(
            status,
            "Pending" | "Pending (confirmation)" | "Pending (consent)" | "Skipped (price unknown)"
        ),
        // AI-020: „sendet nur Einträge mit `Error: …`, `Quota exceeded`, `Budget exceeded`“.
        Selection::Failed => {
            status.starts_with("Error: ")
                || status == "Quota exceeded"
                || status == "Budget exceeded"
        }
        // AI-013: „sendet nur die Einträge mit `Budget exceeded`“.
        Selection::BudgetExceeded => status == "Budget exceeded",
        // AI-015/AI-038: nur Refusals.
        Selection::Refusals => status == "Refusal",
        other => panic!("keine Aktion dieses Pakets: {other:?}"),
    }
}

fn url_id_of(body: &Value) -> Option<i64> {
    let text = s::decision_input_text(body);
    let at = text.find("/d01t/page-")? + "/d01t/page-".len();
    let digits: String = text[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// URL-IDs der Decisions-Requests ab Position `from` des Mock-Logs (je Request eine Seite, eine Frage).
fn sent_ids(bench: &s::Bench, from: usize) -> Vec<i64> {
    bench
        .mock
        .bodies(s::DECISIONS)
        .iter()
        .skip(from)
        .map(|b| url_id_of(b).unwrap_or_else(|| panic!("URL im Request: {b}")))
        .collect()
}

fn decisions_posts(bench: &s::Bench) -> usize {
    bench.mock.posts(s::DECISIONS).len()
}

/// Alle Zeilen von `ai_answers` (für „unverändert“).
fn snapshot(bench: &s::Bench) -> Vec<(i64, String, String, String, String)> {
    let mut stmt = bench
        .conn()
        .prepare(
            "SELECT url_id, question_version, status, IFNULL(answer_json, ''), IFNULL(model, '') \
             FROM ai_answers ORDER BY url_id, question_id, question_version",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

struct Prepared {
    bench: s::Bench,
    items: Vec<RunItem>,
    qs: Vec<ActiveQuestion>,
    /// Status je URL-ID vor der Aktion.
    status: BTreeMap<i64, String>,
}

/// Crawl-Datei mit Einträgen in allen Statuswerten der Tabelle aus AI-020.
async fn prepared() -> Prepared {
    let bench = s::Bench::new(&["openai"], 1).await;
    let items = items();
    let qs = questions();
    bench.mock.scenario("openai", "refusal", 2).await;
    bench.run(&qs, &items, options(Selection::Open)).await;
    let refused: Vec<i64> = (1..=IN_SCOPE)
        .filter(|&i| bench.status(i, Q) == "Refusal")
        .collect();
    assert_eq!(
        refused.len(),
        2,
        "Vorbedingung: zwei echte Refusals ({:?})",
        bench.status_counts(Q)
    );
    let rest: Vec<i64> = (1..=IN_SCOPE).filter(|i| !refused.contains(i)).collect();
    let mut sql = String::new();
    for (id, st) in rest.iter().zip(SET.iter()) {
        sql.push_str(&format!(
            "UPDATE ai_answers SET status = '{st}' WHERE url_id = {id} AND question_id = '{Q}';\n"
        ));
    }
    sql.push_str("DELETE FROM ai_cache WHERE status <> 'Refusal';\n");
    bench.conn().execute_batch(&sql).unwrap();
    assert_eq!(
        bench.cache_rows(),
        2,
        "Vorbedingung: nur die Refusals im Cache"
    );
    let status: BTreeMap<i64, String> = (1..=33).map(|i| (i, bench.status(i, Q))).collect();
    let values: BTreeSet<&str> = status.values().map(String::as_str).collect();
    assert_eq!(
        values.len(),
        24 + 3,
        "alle Statuswerte vertreten: {values:?}"
    );
    Prepared {
        bench,
        items,
        qs,
        status,
    }
}

/// Führt die Aktion aus und vergleicht Soll und Ist je Status; Ausgabe der Matrix im Log (`MATRIX …`).
async fn selection_matrix(selection: Selection) {
    let p = prepared().await;
    let mark = decisions_posts(&p.bench);
    p.bench.run(&p.qs, &p.items, options(selection)).await;
    let sent = sent_ids(&p.bench, mark);
    let sent_set: BTreeSet<i64> = sent.iter().copied().collect();
    let want: BTreeSet<i64> = p
        .status
        .iter()
        .filter(|(_, st)| soll(selection, st))
        .map(|(i, _)| *i)
        .collect();
    let mut failures = Vec::new();
    for (id, st) in &p.status {
        let soll = want.contains(id);
        let ist = sent_set.contains(id);
        eprintln!("MATRIX core {selection:?} | {st} | soll {soll} | ist {ist}");
        if soll != ist {
            failures.push(format!("{st}: soll gesendet = {soll}, ist = {ist}"));
        }
        let after = p.bench.status(*id, Q);
        if soll && ist && after != "Success" {
            failures.push(format!(
                "{st}: nach dem erneuten Senden {after} statt Success"
            ));
        }
        if !soll && after != *st {
            failures.push(format!("{st}: nicht ausgewählt, aber verändert zu {after}"));
        }
    }
    if sent.len() != sent_set.len() {
        failures.push(format!("Eintrag mehrfach gesendet: {sent:?}"));
    }
    assert!(
        failures.is_empty(),
        "{selection:?}:\n{}",
        failures.join("\n")
    );
}

// spec: AI-039 [M4]
// spec: AI-020 [M4]
// spec: AI-010 [M4]
// acceptance: independent
// „KI-Analyse starten“ sendet nur offene Einträge (K4-13), wartende nach erteilter Bestätigung/Einwilligung und
// `Skipped (price unknown)` bei bekanntem Preis (K4-100); kein fertiger Eintrag, kein `Pending (batch)`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn matrix_start_sends_only_open_entries() {
    selection_matrix(Selection::Open).await;
}

// spec: AI-020 [M4]
// acceptance: independent
// „KI → Fehlgeschlagene erneut anfragen“: nur `Error: …`, `Quota exceeded`, `Budget exceeded` (Mock-Zähler = deren Anzahl).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn matrix_retry_failed_sends_only_errors_quota_and_budget() {
    selection_matrix(Selection::Failed).await;
}

// spec: AI-013 [M4]
// acceptance: independent
// „Budget erhöhen und fortsetzen“ sendet nur `Budget exceeded`; `Quota exceeded`, Fehler und Erfolge nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn matrix_raise_budget_sends_only_budget_exceeded() {
    selection_matrix(Selection::BudgetExceeded).await;
}

// spec: AI-015 [M4]
// spec: AI-038 [M4]
// acceptance: independent
// „Refusals erneut versuchen“ sendet genau die Refusals – trotz Cache-Eintrag (der Cache wird für Refusals umgangen) –
// und sonst nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn matrix_retry_refusals_bypasses_the_cache_only_for_refusals() {
    selection_matrix(Selection::Refusals).await;
}

// spec: AI-015 [M4]
// spec: AI-038 [M4]
// acceptance: independent
// AI-015: „Ein Refusal [wird] nur nach ‚Refusals erneut versuchen‘ [erneut angefragt]“ und „Gleiche Eingabe … erzeugt
// keinen neuen Request“: Neue Seiten, deren Eingabe einem gecachten Erfolg gleicht, kommen auch im Lauf „Refusals erneut
// versuchen“ nicht vor (Auswahl), und ein normaler Lauf danach beantwortet gleiche Eingaben weiter aus dem Cache – die
// Umgehung gilt nur für Refusals.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refusal_retry_does_not_disable_the_cache_for_successes() {
    let bench = s::Bench::new(&["openai"], 1).await;
    let items = items();
    let qs = questions();
    bench.mock.scenario("openai", "refusal", 2).await;
    bench.run(&qs, &items, options(Selection::Open)).await;
    assert_eq!(bench.count(Q, "Refusal"), 2, "{:?}", bench.status_counts(Q));
    assert_eq!(
        bench.count(Q, "Success"),
        28,
        "{:?}",
        bench.status_counts(Q)
    );
    let mark = decisions_posts(&bench);
    bench.run(&qs, &items, options(Selection::Refusals)).await;
    assert_eq!(
        decisions_posts(&bench) - mark,
        2,
        "genau die beiden Refusals werden gesendet"
    );
    assert_eq!(bench.count(Q, "Refusal"), 0, "{:?}", bench.status_counts(Q));
    // Erfolge bleiben aus dem Cache abrufbar: alle Zeilen auf offen zurückgesetzt → 0 Requests, `Success (cached)`.
    bench
        .conn()
        .execute_batch(&format!(
            "UPDATE ai_answers SET status = 'Pending' WHERE question_id = '{Q}' AND url_id <= {IN_SCOPE};"
        ))
        .unwrap();
    let mark = decisions_posts(&bench);
    bench.run(&qs, &items, options(Selection::Open)).await;
    assert_eq!(decisions_posts(&bench) - mark, 0, "gleiche Eingabe → Cache");
    assert_eq!(
        bench.count(Q, "Success (cached)"),
        IN_SCOPE as usize,
        "{:?}",
        bench.status_counts(Q)
    );
}

/// Voranschlag (AI-012) der Auswahl: Einträge und Requests; danach der Lauf. Voranschlag und Lauf zählen dieselben
/// Einträge, und der Voranschlag ändert keine Zeile der Crawl-Datei.
async fn estimate_equals_run(selection: Selection) {
    let p = prepared().await;
    let before = snapshot(&p.bench);
    let est = p.bench.estimate(&p.qs, &p.items, options(selection));
    let after_estimate = snapshot(&p.bench);
    let items: u64 = est.tasks.iter().map(|t| t.estimate.items).sum();
    let requests: u64 = est.tasks.iter().map(|t| t.requests).sum();
    let mark = decisions_posts(&p.bench);
    p.bench.run(&p.qs, &p.items, options(selection)).await;
    let sent = sent_ids(&p.bench, mark);
    let want = p.status.values().filter(|st| soll(selection, st)).count() as u64;
    let mut failures = Vec::new();
    eprintln!(
        "ESTIMATE core {selection:?}: Voranschlag Items {items}, Requests {requests}; Lauf {} Requests; Soll {want}",
        sent.len()
    );
    if items != sent.len() as u64 {
        failures.push(format!(
            "Voranschlag Items {items} ≠ gesendete Einträge {}",
            sent.len()
        ));
    }
    if requests != sent.len() as u64 {
        failures.push(format!(
            "Voranschlag Requests {requests} ≠ Requests des Laufs {}",
            sent.len()
        ));
    }
    if items != want {
        failures.push(format!("Voranschlag Items {items} ≠ Soll {want}"));
    }
    if before != after_estimate {
        let changed: Vec<String> = before
            .iter()
            .zip(after_estimate.iter())
            .filter(|(a, b)| a != b)
            .map(|(a, b)| format!("URL {}: {} → {}", a.0, a.2, b.2))
            .collect();
        failures.push(format!(
            "Voranschlag verändert Zeilen der Crawl-Datei: {changed:?}"
        ));
    }
    assert!(
        failures.is_empty(),
        "{selection:?}:\n{}",
        failures.join("\n")
    );
}

// spec: AI-012 [M4]
// spec: AI-039 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn estimate_equals_run_for_start() {
    estimate_equals_run(Selection::Open).await;
}

// spec: AI-012 [M4]
// spec: AI-020 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn estimate_equals_run_for_retry_failed() {
    estimate_equals_run(Selection::Failed).await;
}

// spec: AI-012 [M4]
// spec: AI-013 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn estimate_equals_run_for_raise_budget() {
    estimate_equals_run(Selection::BudgetExceeded).await;
}

// spec: AI-012 [M4]
// spec: AI-015 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn estimate_equals_run_for_retry_refusals() {
    estimate_equals_run(Selection::Refusals).await;
}

// spec: AI-010 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// K4-100: „Lauf ohne Preis → Einträge `Skipped (price unknown)`; Preis [bekannt], ‚KI-Analyse starten‘ auf derselben
// Crawl-Datei → dieselben Einträge werden gesendet und tragen danach ein Ergebnis; Einträge mit anderem Status werden
// nicht erneut gesendet.“ Ohne Preis bleiben sie unverändert (0 Requests); die übrigen Aktionen nehmen sie nicht auf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn k4_100_price_unknown_is_reopened_once_a_price_is_known() {
    let mut bench = s::Bench::new(&["openai"], 1).await;
    let items = items();
    let qs = questions();
    // Vier Seiten erhalten vorab ein Ergebnis (mit Preis), damit „andere Status werden nicht erneut gesendet“ prüfbar ist.
    bench.run(&qs, &items[..4], options(Selection::Open)).await;
    assert_eq!(bench.count(Q, "Success"), 4);
    let mark = decisions_posts(&bench);

    bench.prices = s::prices_without_decisions;
    bench.run(&qs, &items, options(Selection::Open)).await;
    assert_eq!(
        bench.count(Q, "Skipped (price unknown)"),
        (IN_SCOPE - 4) as usize,
        "{:?}",
        bench.status_counts(Q)
    );
    assert_eq!(decisions_posts(&bench) - mark, 0, "ohne Preis kein Request");

    // Erneut ohne Preis: unverändert, 0 Requests.
    bench.run(&qs, &items, options(Selection::Open)).await;
    assert_eq!(
        bench.count(Q, "Skipped (price unknown)"),
        (IN_SCOPE - 4) as usize
    );
    assert_eq!(decisions_posts(&bench) - mark, 0);

    // Mit Preis: die übrigen Aktionen nehmen die Einträge nicht auf.
    bench.prices = s::test_prices;
    for selection in [
        Selection::Failed,
        Selection::BudgetExceeded,
        Selection::Refusals,
    ] {
        bench.run(&qs, &items, options(selection)).await;
        assert_eq!(decisions_posts(&bench) - mark, 0, "{selection:?}");
        assert_eq!(
            bench.count(Q, "Skipped (price unknown)"),
            (IN_SCOPE - 4) as usize,
            "{selection:?}"
        );
    }

    // „KI-Analyse starten“ mit Preis: genau diese Einträge werden gesendet und tragen ein Ergebnis.
    bench.run(&qs, &items, options(Selection::Open)).await;
    let sent: BTreeSet<i64> = sent_ids(&bench, mark).into_iter().collect();
    let want: BTreeSet<i64> = (5..=IN_SCOPE).collect();
    assert_eq!(
        sent, want,
        "genau die Einträge mit `Skipped (price unknown)`"
    );
    assert_eq!(decisions_posts(&bench) - mark, want.len());
    assert_eq!(
        bench.count(Q, "Success"),
        IN_SCOPE as usize,
        "{:?}",
        bench.status_counts(Q)
    );
    assert_eq!(bench.count(Q, "Skipped (scope)"), 3);
}

// spec: AI-017 [M4]
// acceptance: independent
// AI-017 Ausgabe „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“: Das Register der Laufsteuerung meldet je Anbieter eine
// eigene Pause mit dem Ende als Wanduhrzeit; nach dem Abmelden des Laufs keine Pause mehr.
#[tokio::test]
async fn ai017_register_reports_one_rate_limit_pause_per_provider() {
    let dir = tempfile_dir();
    let path = dir.join("ai-d02b-tests-pauses.ospider");
    let limiter = Arc::new(Limiter::new(
        LimitsConfig::default(),
        Arc::new(TokioClock::new()),
    ));
    let snapshot = |secs: u64| RateLimitSnapshot {
        requests_remaining: Some(0),
        requests_reset_in: Some(Duration::from_secs(secs)),
        input_tokens_remaining: None,
        input_tokens_reset_in: None,
        rounding: TokenRounding::Exact,
    };
    limiter.observe_rate_limits("openai", &snapshot(60));
    limiter.observe_rate_limits("anthropic", &snapshot(120));
    let now = wall_ms();
    let guard = os_ai::run::controls().register_limiter(&path, limiter.clone());
    let pauses = os_ai::run::controls().pauses(&path);
    assert_eq!(pauses.len(), 2, "je Anbieter ein Hinweis: {pauses:?}");
    let by: BTreeMap<String, i64> = pauses
        .iter()
        .map(|p| {
            assert_eq!(p.reason, PauseReason::RateLimit, "{p:?}");
            (p.provider.clone(), p.until_unix_millis)
        })
        .collect();
    let near = |v: i64, want: i64| (v - want).abs() <= 5_000;
    assert!(near(by["openai"], now + 60_000), "{by:?}");
    assert!(near(by["anthropic"], now + 120_000), "{by:?}");
    drop(guard);
    assert!(
        os_ai::run::controls().pauses(&path).is_empty(),
        "ohne laufenden KI-Lauf kein Hinweis"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn tempfile_dir() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "ai-d02b-tests-core-{}-{}",
        std::process::id(),
        wall_ms()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}
