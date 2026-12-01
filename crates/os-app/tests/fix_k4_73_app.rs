//! fix-k4-73 (os-app): 08 AI-032, Nachtrag 01.12.2026 (Klärung K4-73, Variante (b)) – nicht erhobene Opt-in-Felder
//! werden weggelassen. Crawl der Fixture-Site `tests/fixtures/ai/site/` (Host `ai.test`, |G| = 25, |S| = 22) über die
//! App gegen den ai-mock, Bibliotheksfrage `page-type` (AI-050) als Systemfrage aktiv (`ai.active_questions`, K4-63):
//! im Standardprofil (Extraktion strukturierter Daten aus) laufen Voranschlag (`ai.costEstimate`), Lauf nach dem Crawl
//! (`ai.decisionsRun`) und automatische Ausführung während des Crawls mit denselben 22 Einträgen, ohne
//! `structured_data_types` im gesendeten Inhalt; mit Extraktion wird das Feld wie bisher gesendet.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use acceptance_d05_support::*;
use os_model::CrawlConfig;
use os_testsite::TestSite;
use serde_json::{json, Value};
use std::time::Duration;

const PAGE_TYPE: &str = "page-type";
const LABEL: &str = "Structured Data Types";

/// Profil für die Fixture-Site mit der Systemfrage `page-type`; sonst Standard (Extraktion strukturierter Daten aus).
fn page_type_profile(site: &TestSite, auto_run: bool) -> CrawlConfig {
    let mut c = profile(site, &[]);
    c.ai.enabled = true;
    c.ai.active_questions = vec![PAGE_TYPE.to_string()];
    c.ai.auto_run.0 = auto_run;
    c
}

/// Decisions-Requests mit der Frage `page-type` (gesendeter Name `page_type`, AI-030).
fn page_type_requests(mock: &Mock) -> Vec<Value> {
    mock.decisions()
        .iter()
        .map(body)
        .filter(|b| question_names(b).iter().any(|n| n == "page_type"))
        .collect()
}

/// (ausführbare Einträge, Requests) des Abschnitts „KI“ im Voranschlag.
fn executable(estimate: &Value) -> (u64, u64) {
    estimate["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .filter(|r| r["executable"] == json!(true))
        .fold((0, 0), |(i, n), r| {
            (
                i + r["items"].as_u64().unwrap_or(0),
                n + r["requests"].as_u64().unwrap_or(0),
            )
        })
}

fn assert_without_structured_data_types(requests: &[Value]) {
    for b in requests {
        let text = input_text(b);
        assert!(labelled(&text, LABEL).is_none(), "{text}");
        assert!(!text.contains(LABEL), "{text}");
        assert!(!b.to_string().contains("structured_data_types"), "{b}");
        assert!(request_url(b).is_some(), "übrige Felder gesendet: {text}");
    }
}

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// spec: AI-012 [M4]
// Kriterium 1 (K4-73): Crawl der Fixture-Site im Standardprofil (Extraktion aus), `page-type` aktiv → jede der 22 Seiten
// von S erhält ein Ergebnis (22 Requests am Mock, kein `Skipped (input unavailable)`); der gesendete Inhalt enthält kein
// Feld `structured_data_types`; der Voranschlag nennt 22 Einträge als ausführbar (Voranschlag = Lauf).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn standard_profile_page_type_estimate_and_run_cover_22_pages() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let cfg = page_type_profile(&site, false);
    assert!(
        !cfg.extraction.structured_data.json_ld
            && !cfg.extraction.structured_data.microdata
            && !cfg.extraction.structured_data.rdfa,
        "Standard: Extraktion strukturierter Daten aus"
    );
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    assert_eq!(
        q_i64(
            &path,
            "SELECT COUNT(*) FROM page_ai_inputs WHERE structured_data_types IS NOT NULL"
        ),
        0,
        "ohne Extraktion NULL (K4-26)"
    );
    assert_eq!(
        count_status(&path, PAGE_TYPE, "Skipped (input unavailable)"),
        0,
        "{:?}",
        statuses(&path, PAGE_TYPE)
    );

    let estimate = call(&h.app, "ai.costEstimate", json!({ "tasks": [PAGE_TYPE] })).await;
    assert_eq!(executable(&estimate), (22, 22), "{estimate}");
    assert_eq!(mock.provider_requests(), 0, "der Voranschlag sendet nichts");

    let out = run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_eq!(
        count_status(&path, PAGE_TYPE, "Success"),
        22,
        "{:?}",
        statuses(&path, PAGE_TYPE)
    );
    assert_eq!(count_status(&path, PAGE_TYPE, "Skipped (scope)"), 3);
    assert_eq!(
        count_status(&path, PAGE_TYPE, "Skipped (input unavailable)"),
        0
    );
    assert_eq!(find_key(&out, "unavailable"), Some(&json!(0)), "{out}");
    let sent = page_type_requests(&mock);
    assert_eq!(sent.len(), 22, "Lauf = Voranschlag");
    assert_without_structured_data_types(&sent);
    assert_spec_statuses(&path);
}

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// Kriterium 1 (K4-73), automatische Ausführung während des Crawls (Standard an): dieselbe Entscheidung in der
// Warteschlange – 22 Ergebnisse, 22 Requests ohne `structured_data_types`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn standard_profile_page_type_runs_during_the_crawl() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let cfg = page_type_profile(&site, true);
    assert!(cfg.ai.auto_run.get());
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    // Die Sitzung meldet `Completed`, sobald der Crawl endet; die Warteschlange der automatischen Ausführung läuft danach
    // noch leer (AI-020, Nachtrag 28.11.2026). Wartepunkt wie in der D05-Abnahme, kein Zeitbudget.
    wait_until("KI-Warteschlange leer", Duration::from_secs(60), || {
        q_i64(&path, "SELECT COUNT(*) FROM ai_runs") > 0
            && q_i64(&path, "SELECT COUNT(*) FROM ai_runs WHERE ended_at IS NULL") == 0
    })
    .await;
    assert_eq!(
        count_status(&path, PAGE_TYPE, "Success"),
        22,
        "{:?}",
        statuses(&path, PAGE_TYPE)
    );
    assert_eq!(
        count_status(&path, PAGE_TYPE, "Skipped (input unavailable)"),
        0
    );
    let sent = page_type_requests(&mock);
    assert_eq!(sent.len(), 22);
    assert_without_structured_data_types(&sent);
}

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// Kriterium 2 (K4-73): Derselbe Crawl mit eingeschalteter Extraktion → der gesendete Inhalt enthält
// `structured_data_types` wie bisher (Seite `/fields` der Fixture mit JSON-LD `Product`); die Startseite ohne
// strukturierte Daten (leere Liste) läuft ohne das Feld.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_extraction_page_type_sends_structured_data_types() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = fields_site(dir.path()).await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut cfg = page_type_profile(&site, false);
    cfg.extraction.structured_data.json_ld = true;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_eq!(
        status_of(&path, "http://ai.test/fields", PAGE_TYPE).as_deref(),
        Some("Success"),
        "{:?}",
        statuses(&path, PAGE_TYPE)
    );
    assert_eq!(
        status_of(&path, "http://ai.test/", PAGE_TYPE).as_deref(),
        Some("Success")
    );
    let sent = page_type_requests(&mock);
    let fields: Vec<&Value> = sent
        .iter()
        .filter(|b| request_url(b).as_deref() == Some("http://ai.test/fields"))
        .collect();
    assert_eq!(fields.len(), 1, "ein Request für /fields");
    let line = labelled(&input_text(fields[0]), LABEL).expect("Zeile „Structured Data Types: …“");
    assert!(line.split(", ").any(|t| t == "Product"), "{line:?}");
    let start: Vec<&Value> = sent
        .iter()
        .filter(|b| request_url(b).as_deref() == Some("http://ai.test/"))
        .collect();
    assert_eq!(start.len(), 1, "ein Request für die Startseite");
    assert!(labelled(&input_text(start[0]), LABEL).is_none());
}
