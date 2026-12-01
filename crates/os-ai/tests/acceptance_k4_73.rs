//! Unabhängige Abnahme der Klärung K4-73 im Laufrahmen `os_ai::run` (Lauf nach dem Crawl und Kostenvoranschlag) gegen
//! den ai-mock.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`: AI-032 „Nachtrag 01.12.2026 (Klärung K4-73 …) – nicht erhobene
//! Opt-in-Felder werden weggelassen“ samt Kriterien und Auslegung aus dem Bau, das angepasste K4-26-Kriterium im Nachtrag
//! K4-24/K4-26, der Nachtrag K4-62 (Pflichtfelder), AI-050 (Bibliotheksfrage `page-type`) und AI-012 „Nachtrag
//! 01.12.2026 … der Voranschlag schreibt nichts“. Der Produktcode wurde nur gelesen, um die öffentliche Schnittstelle zu
//! finden; die Hilfen kommen aus `run_support.rs` (unverändert eingebunden).
//!
//! Eingabefelder der Fixture-Site `tests/fixtures/ai/site/` (|G| = 25, |S| = 22) als gespeicherte KI-Eingaben
//! (`InputSource::Stored`). „Extraktion strukturierter Daten aus“ heißt nach K4-26: `structured_data_types = None` (NULL),
//! „an, nichts gefunden“: leere Liste.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::path::Path;

use os_ai::decisions::exec::{RunEstimate, Selection};
use os_ai::run::{estimate_decisions, run_decisions, DecisionsJob, JobConfirmation, RunEnv};
use os_model::ai::hook::{InputSource, PageAiFields};
use os_model::CrawlConfig;
use rs::*;
use serde_json::{json, Value};

/// Kennung der Bibliotheksfrage Seitentyp (AI-050).
const PAGE_TYPE: &str = "page-type";
/// Beschriftung des Felds im gesendeten Textblock (AI-032: beschrifteter Textblock).
const SD_LABEL: &str = "Structured Data Types";
/// Budget, das nie greift (µUSD).
const BUDGET: u64 = 100_000_000;

/// Seiten der Fixture-Site mit `structured_data_types` je Seite (`sd(url_id)`).
fn pages_with(sd: impl Fn(i64) -> Option<Vec<String>>) -> Vec<PageAiFields> {
    let mut pages = site_pages("site");
    for p in &mut pages {
        p.structured_data_types = sd(p.url_id);
    }
    pages
}

/// Standardprofil: Extraktion strukturierter Daten aus (K4-26) → `None` auf jeder Seite.
fn standard_pages() -> Vec<PageAiFields> {
    pages_with(|_| None)
}

/// Profil mit den aktiven Fragen `ids`; eigene Fragen stehen in `own`.
fn cfg_with(ids: &[&str], own: &[Value]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = own.to_vec();
    cfg.ai.active_questions = ids.iter().map(|s| s.to_string()).collect();
    cfg.ai.budget.crawl = os_model::budget::MicroUsd(BUDGET);
    cfg
}

/// Eigene Seitenfrage (`predicate`) mit den Eingaben `inputs` (Dateiform aus AI-030 samt `required`, K4-62).
fn own_question(id: &str, inputs: Value) -> Value {
    json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("K4-73 {id}"),
        "type": "predicate",
        "instructions": format!("Abnahmefrage {id}: trifft die Aussage auf die Seite zu?"),
        "subject": "page",
        "inputs": inputs,
    })
}

fn job_of(
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PageAiFields],
    selection: Selection,
) -> DecisionsJob {
    let mut j = job(path, cfg, pages, JobConfirmation::Confirmed);
    j.selection = selection;
    j
}

/// Summe (Einträge, Requests, alle Aufgaben ausführbar) eines Voranschlags.
fn estimate_numbers(e: &RunEstimate) -> (u64, u64, bool) {
    let items = e.tasks.iter().map(|t| t.estimate.items).sum();
    let requests = e.tasks.iter().map(|t| t.requests).sum();
    let executable = e.tasks.iter().all(|t| t.estimate.executable.is_yes());
    (items, requests, executable)
}

/// Inhalt aller KI-Tabellen (`ai…`) und der Metadaten der Crawl-Datei als Text (Zeilen sortiert), für den Vergleich
/// vorher/nachher (AI-012, Nachtrag 01.12.2026: Einträge, Status, Budget, Protokoll).
fn ai_tables(path: &Path) -> BTreeMap<String, Vec<String>> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let c = f.conn();
    let mut stmt = c
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND (name LIKE 'ai%' OR name = 'crawl_meta') ORDER BY name",
        )
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut out = BTreeMap::new();
    for t in tables {
        let mut cols_stmt = c.prepare("SELECT name FROM pragma_table_info(?1)").unwrap();
        let cols: Vec<String> = cols_stmt
            .query_map([t.as_str()], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        if cols.is_empty() {
            continue;
        }
        let expr = cols
            .iter()
            .map(|c| format!("quote(\"{c}\")"))
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let mut rows_stmt = c.prepare(&format!("SELECT {expr} FROM \"{t}\"")).unwrap();
        let mut rows: Vec<String> = rows_stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        out.insert(t, rows);
    }
    out
}

/// Status je URL-Kennung einer Frage (alle Versionen).
fn status_by_url(path: &Path, question: &str) -> BTreeMap<i64, String> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT url_id, status FROM ai_answers WHERE question_id = ?1")
        .unwrap();
    let rows = stmt
        .query_map([question], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

/// Statuszählung über die Einträge der Seiten von S (Kennungen 1 … 22).
fn in_scope_counts(path: &Path, question: &str) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for (id, status) in status_by_url(path, question) {
        if (1..=22).contains(&id) {
            *out.entry(status).or_insert(0) += 1;
        }
    }
    out
}

/// Text unter `input` eines Decisions-Requests (alle Textteile).
fn input_text(body: &Value) -> String {
    fn collect(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(items) => items.iter().for_each(|i| collect(i, out)),
            Value::Object(map) => {
                if map.get("type").and_then(Value::as_str) == Some("input_image") {
                    return;
                }
                for key in ["text", "content"] {
                    if let Some(v) = map.get(key) {
                        collect(v, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    collect(&body["input"], &mut out);
    out.join("\n")
}

/// Enthält der gesendete Inhalt das Feld `structured_data_types` (Beschriftung oder Feldname)?
fn has_sd_field(body: &Value) -> bool {
    let text = input_text(body).to_lowercase();
    text.contains(&SD_LABEL.to_lowercase()) || text.contains("structured_data_types")
}

fn labelled(text: &str, label: &str) -> Option<String> {
    let prefix = format!("{label}: ");
    text.lines()
        .find_map(|l| l.trim_start().strip_prefix(&prefix).map(str::to_string))
}

fn version_of(id: &str) -> String {
    os_ai::decisions::library::bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == id)
        .expect("Bibliotheksfrage vorhanden")
        .version
        .to_string()
}

struct World {
    _dir: TempDir,
    mock: Mock,
    env: RunEnv,
    path: std::path::PathBuf,
}

async fn world(tag: &str, pages: &[PageAiFields]) -> World {
    let dir = tmp(tag);
    let mock = Mock::start().await;
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let path = crawl_file(&dir.0, pages);
    World {
        _dir: dir,
        mock,
        env,
        path,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1: Standardprofil, `page-type` → 22 Ergebnisse, 22 Requests, kein Feld, Voranschlag 22

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn standard_profile_page_type_runs_on_all_22_without_the_field() {
    let pages = standard_pages();
    let w = world("k473-std", &pages).await;
    let cfg = cfg_with(&[PAGE_TYPE], &[]);

    let before = ai_tables(&w.path);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    assert_eq!(
        ai_tables(&w.path),
        before,
        "der Voranschlag schreibt nichts (AI-012, Nachtrag 01.12.2026)"
    );
    let (items, requests, executable) = estimate_numbers(&est);
    assert_eq!(items, 22, "Voranschlag nennt 22 Einträge");
    assert!(executable, "Voranschlag: ausführbar");
    assert_eq!(requests, 22, "Voranschlag: 22 Requests");
    assert_eq!(decisions_posts(&w.mock), 0, "Voranschlag sendet nichts");

    let out = run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    let bodies = w.mock.bodies(DECISIONS);
    assert_eq!(bodies.len(), 22, "22 Requests am Mock");
    assert_eq!(bodies.len() as u64, requests, "Voranschlag = Lauf");
    assert_eq!(out.unavailable, 0, "kein `Skipped (input unavailable)`");
    for b in &bodies {
        assert!(
            !has_sd_field(b),
            "gesendeter Inhalt ohne `structured_data_types`: {}",
            input_text(b)
        );
        assert!(
            labelled(&input_text(b), "Title").is_some(),
            "die übrigen Felder laufen mit: {}",
            input_text(b)
        );
    }
    let counts = in_scope_counts(&w.path, PAGE_TYPE);
    assert_eq!(
        counts.get("Success").copied(),
        Some(22),
        "jede der 22 Seiten von S erhält ein Ergebnis: {counts:?}"
    );
    assert!(!counts.contains_key("Skipped (input unavailable)"));
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 2: Extraktion an → Feld gesendet; Seite ohne strukturierte Daten (leere Liste) → läuft ohne das Feld

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// acceptance: independent
#[tokio::test]
async fn extraction_on_sends_the_types_and_an_empty_list_runs_without_the_field() {
    // Startseite (Kennung 1) mit zwei Typen, alle anderen extrahiert ohne Fund.
    let pages = pages_with(|id| {
        Some(if id == 1 {
            vec!["Product".to_string(), "BreadcrumbList".to_string()]
        } else {
            Vec::new()
        })
    });
    let w = world("k473-on", &pages).await;
    let cfg = cfg_with(&[PAGE_TYPE], &[]);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    let bodies = w.mock.bodies(DECISIONS);
    assert_eq!(bodies.len(), 22);
    assert_eq!(estimate_numbers(&est).1, 22, "Voranschlag = Lauf");
    let home: Vec<&Value> = bodies
        .iter()
        .filter(|b| labelled(&input_text(b), "URL").as_deref() == Some("http://ai.test:8080/"))
        .collect();
    assert_eq!(home.len(), 1, "ein Request für die Startseite");
    assert_eq!(
        labelled(&input_text(home[0]), SD_LABEL).as_deref(),
        Some("Product, BreadcrumbList"),
        "kommagetrennte Liste wie bisher (AI-050): {}",
        input_text(home[0])
    );
    let others = bodies.iter().filter(|b| !has_sd_field(b)).count();
    assert_eq!(others, 21, "leere Liste: Frage läuft ohne das Feld");
    assert_eq!(
        in_scope_counts(&w.path, PAGE_TYPE).get("Success").copied(),
        Some(22)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 3: Pflichtfeld im Standardprofil → `Skipped (input unavailable)`, kein Request

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn required_field_in_the_standard_profile_is_input_unavailable_without_request() {
    let pages = standard_pages();
    let w = world("k473-req", &pages).await;
    let q = own_question(
        "k473-required",
        json!([{ "field": "structured_data_types", "required": true }, "url", "title"]),
    );
    let cfg = cfg_with(&["k473-required"], &[q]);

    let before = ai_tables(&w.path);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    assert_eq!(
        ai_tables(&w.path),
        before,
        "der Voranschlag schreibt nichts"
    );
    let (items, requests, executable) = estimate_numbers(&est);
    assert_eq!(requests, 0, "Voranschlag: kein Request");
    assert!(
        items == 0 || !executable,
        "Voranschlag zählt die Einträge nicht als ausführbar (items {items}, ausführbar {executable})"
    );

    let out = run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    assert_eq!(decisions_posts(&w.mock), 0, "kein Request");
    assert_eq!(out.unavailable, 22);
    let counts = in_scope_counts(&w.path, "k473-required");
    assert_eq!(
        counts.get("Skipped (input unavailable)").copied(),
        Some(22),
        "alle Einträge `Skipped (input unavailable)`: {counts:?}"
    );
}

// Gegenstück zum Pflichtfeld: mit Extraktion an läuft die Pflichtfeld-Frage; leere Liste = leeres Pflichtfeld
// → `Skipped (empty input)` (K4-62), nicht `input unavailable`.
// spec: AI-032 [M4]
// acceptance: independent
#[tokio::test]
async fn required_field_with_extraction_on_runs_or_is_empty_input() {
    let pages = pages_with(|id| {
        Some(if id <= 5 {
            vec!["Product".to_string()]
        } else {
            Vec::new()
        })
    });
    let w = world("k473-req-on", &pages).await;
    let q = own_question(
        "k473-required-on",
        json!([{ "field": "structured_data_types", "required": true }, "url", "title"]),
    );
    let cfg = cfg_with(&["k473-required-on"], &[q]);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    assert_eq!(decisions_posts(&w.mock), 5);
    assert_eq!(estimate_numbers(&est).1, 5, "Voranschlag = Lauf");
    let counts = in_scope_counts(&w.path, "k473-required-on");
    assert_eq!(counts.get("Success").copied(), Some(5), "{counts:?}");
    assert_eq!(
        counts.get("Skipped (empty input)").copied(),
        Some(17),
        "{counts:?}"
    );
    assert!(!counts.contains_key("Skipped (input unavailable)"));
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 4: einziges Feld `structured_data_types` im Standardprofil → `Skipped (empty input)`

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn only_field_in_the_standard_profile_is_empty_input() {
    let pages = standard_pages();
    let w = world("k473-only", &pages).await;
    let q = own_question("k473-only", json!(["structured_data_types"]));
    let cfg = cfg_with(&["k473-only"], &[q]);
    let before = ai_tables(&w.path);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    assert_eq!(
        ai_tables(&w.path),
        before,
        "der Voranschlag schreibt nichts"
    );
    assert_eq!(estimate_numbers(&est).1, 0, "Voranschlag: kein Request");
    let out = run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    assert_eq!(decisions_posts(&w.mock), 0, "nichts wird gesendet");
    assert_eq!(out.unavailable, 0);
    let counts = in_scope_counts(&w.path, "k473-only");
    assert_eq!(
        counts.get("Skipped (empty input)").copied(),
        Some(22),
        "{counts:?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Auslegung aus dem Bau: Seite ganz ohne Eingaben → `Skipped (input unavailable)`; `page_text` unverändert Punkt (3)

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn page_without_any_inputs_stays_input_unavailable_and_page_text_is_unchanged() {
    // Seiten 1 … 4 ohne gespeicherte bzw. ableitbare Eingaben (Punkt 3), Extraktion aus.
    let mut pages = standard_pages();
    for p in pages.iter_mut().filter(|p| p.url_id <= 4) {
        p.source = InputSource::Unavailable;
        p.page_text = None;
        p.h2 = Vec::new();
        p.html_lang = None;
    }
    let w = world("k473-unavail", &pages).await;
    let sd = own_question(
        "k473-sd-title",
        json!(["structured_data_types", "url", "title"]),
    );
    let text = own_question("k473-text", json!(["url", "page_text"]));
    let cfg = cfg_with(&["k473-sd-title", "k473-text"], &[sd, text]);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    let out = run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    let posts = decisions_posts(&w.mock) as u64;
    assert_eq!(estimate_numbers(&est).1, posts, "Voranschlag = Lauf");
    assert_eq!(out.unavailable, 8, "4 Seiten × 2 Fragen");
    for q in ["k473-sd-title", "k473-text"] {
        let by_url = status_by_url(&w.path, q);
        for id in 1..=4 {
            assert_eq!(
                by_url.get(&id).map(String::as_str),
                Some("Skipped (input unavailable)"),
                "{q}, Seite {id}"
            );
        }
        let counts = in_scope_counts(&w.path, q);
        assert_eq!(counts.get("Success").copied(), Some(18), "{q}: {counts:?}");
    }
    for b in w.mock.bodies(DECISIONS) {
        assert!(!has_sd_field(&b), "{}", input_text(&b));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Erneuter Lauf über eine Datei mit Ergebnissen; vorhandene `Skipped (input unavailable)` bleiben

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn existing_input_unavailable_entries_are_not_switched_and_the_estimate_matches() {
    let pages = standard_pages();
    let w = world("k473-old", &pages).await;
    // Stand einer älteren Version: Seiten 2, 3, 4 tragen schon `Skipped (input unavailable)` für `page-type`.
    {
        let f = os_store::CrawlFile::open(&w.path, os_store::OpenMode::ReadWrite).unwrap();
        let version = version_of(PAGE_TYPE);
        let rows: Vec<_> = [2i64, 3, 4]
            .iter()
            .map(|id| {
                os_store::ai::answers::AnswerRow::status_only(
                    *id,
                    PAGE_TYPE,
                    &version,
                    "",
                    "{}",
                    "Skipped (input unavailable)",
                )
            })
            .collect();
        os_store::ai::answers::upsert_all(f.conn(), &rows).unwrap();
    }
    let cfg = cfg_with(&[PAGE_TYPE], &[]);
    let before = ai_tables(&w.path);
    let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, Selection::Open))
        .expect("Voranschlag");
    assert_eq!(
        ai_tables(&w.path),
        before,
        "der Voranschlag schreibt nichts"
    );
    run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("Lauf");
    assert_eq!(decisions_posts(&w.mock), 19);
    assert_eq!(estimate_numbers(&est).1, 19, "Voranschlag = Lauf");
    let by_url = status_by_url(&w.path, PAGE_TYPE);
    for id in [2i64, 3, 4] {
        assert_eq!(
            by_url.get(&id).map(String::as_str),
            Some("Skipped (input unavailable)"),
            "Seite {id} wird nicht nachträglich umgestellt"
        );
    }
    assert_eq!(
        in_scope_counts(&w.path, PAGE_TYPE).get("Success").copied(),
        Some(19)
    );
}

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn rerun_over_a_file_with_results_estimate_equals_run_and_writes_nothing() {
    let pages = standard_pages();
    let w = world("k473-rerun", &pages).await;
    let cfg = cfg_with(&[PAGE_TYPE], &[]);
    run_decisions(&w.env, job_of(&w.path, &cfg, &pages, Selection::Open))
        .await
        .expect("erster Lauf");
    assert_eq!(decisions_posts(&w.mock), 22);
    let first = status_by_url(&w.path, PAGE_TYPE);

    for selection in [Selection::Open, Selection::All, Selection::Failed] {
        let before = ai_tables(&w.path);
        let posts_before = decisions_posts(&w.mock) as u64;
        let est = estimate_decisions(&w.env, &job_of(&w.path, &cfg, &pages, selection))
            .expect("Voranschlag");
        assert_eq!(
            ai_tables(&w.path),
            before,
            "{selection:?}: der Voranschlag schreibt nichts"
        );
        assert_eq!(decisions_posts(&w.mock) as u64, posts_before);
        let out = run_decisions(&w.env, job_of(&w.path, &cfg, &pages, selection))
            .await
            .expect("erneuter Lauf");
        let sent = decisions_posts(&w.mock) as u64 - posts_before;
        assert_eq!(
            estimate_numbers(&est).1,
            sent,
            "{selection:?}: Voranschlag = Lauf"
        );
        assert_eq!(out.unavailable, 0, "{selection:?}");
    }
    let counts = in_scope_counts(&w.path, PAGE_TYPE);
    assert!(
        counts
            .keys()
            .all(|s| s == "Success" || s == "Success (cached)"),
        "nach erneuten Läufen nur Ergebnisse: {counts:?}"
    );
    assert_eq!(status_by_url(&w.path, PAGE_TYPE).len(), first.len());
}
