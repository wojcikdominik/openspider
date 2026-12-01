//! Unabhängige Abnahme M4-D03 (1.1-Etappe, os-app): die mitgelieferten Fragen AI-050, AI-051, AI-053, AI-054, AI-055 in
//! einem Entscheidungslauf über `ai.decisionsRun` gegen den ai-mock und die Fixture-Site `tests/fixtures/ai/site/`
//! (Host `ai.test`, |G| = 25, |S| = 22, interne HTML-200 = 23) bzw. die eigene Grenzfall-Site
//! `tests/fixtures/ai/d03-acceptance/site/`.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (Abschnitt C, Konventionen, AI-030, AI-032 mit Nachtrag K4-24/K4-26,
//! AI-033, AI-036, AI-037) und 04 INTEG-173. Die Fragen kommen unverändert aus `resources/ai/questions/library/` in das
//! Profil (`ai.questions`); einen anderen Weg, Bibliotheksfragen in 1.1 zu aktivieren, bietet die App nicht.
//!
//! Filter (AI-037) und Issues (AI-041) sind in diesem Stand nicht gebaut (`decisions::results`/`issues` sind Stubs von
//! D02/D04); Filterzähler werden hier nach der Definition aus AI-037 aus den Antworten der Crawl-Datei gezählt (`<Q>:
//! <value>` = gewählter Wert, `<Q>: True` = Wahrscheinlichkeit ≥ `true_at` 0,5, `<Q>: Low Confidence` = Confidence <
//! `low_confidence_below` 0,6).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use acceptance_d05_support::*;
use os_model::CrawlConfig;
use os_testsite::{SiteOptions, TestSite};
use serde_json::Value;

const HOST: &str = "http://ai.test";

/// Seiten, die nicht im Standard-Geltungsbereich S liegen (08 Konventionen, Fixture-Tabelle).
const NOINDEX: &str = "http://ai.test/noindex";
const NOT_FOUND: &str = "http://ai.test/error";
const REDIRECT: &str = "http://ai.test/redirect";

/// Bibliotheksfrage als JSON aus `resources/ai/questions/library/<id>.question.json`.
fn library(id: &str) -> Value {
    let p = repo_file(&format!(
        "resources/ai/questions/library/{id}.question.json"
    ));
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// Gesendeter Fragenname (AI-030: aus der `id`, `-` → `_`).
fn wire(id: &str) -> String {
    id.replace('-', "_")
}

fn addr(path: &str) -> String {
    format!("{HOST}{path}")
}

/// Profil mit den Bibliotheksfragen `ids`, automatische Ausführung aus (Lauf über „KI-Analyse starten“).
fn lib_profile(site: &TestSite, ids: &[&str], json_ld: bool) -> CrawlConfig {
    let questions: Vec<Value> = ids.iter().map(|id| library(id)).collect();
    let mut cfg = profile(site, &questions);
    cfg.ai.auto_run.0 = false;
    cfg.extraction.structured_data.json_ld = json_ld;
    cfg
}

/// Crawl bis „Fertig“, dann KI-Lauf (bestätigt) bis zum Ende; Rückgabe: Pfad der Crawl-Datei.
async fn crawl_and_run(h: &Home, cfg: &CrawlConfig) -> PathBuf {
    h.profile(cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    crawl_path(&h.app)
}

/// Einträge einer Frage: Adresse → (Status, answer_json).
fn answers(path: &Path, question: &str) -> BTreeMap<String, (String, Option<Value>)> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.status, a.answer_json FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1",
        )
        .unwrap();
    let rows = stmt
        .query_map([question], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .unwrap()
        .map(|r| {
            let (a, s, j) = r.unwrap();
            (a, (s, j.map(|t| serde_json::from_str(&t).unwrap())))
        })
        .collect();
    rows
}

/// `<Q>` einer `choice`-Frage je Adresse (nur `Success`/`Success (cached)`).
fn choices(path: &Path, question: &str) -> BTreeMap<String, String> {
    answers(path, question)
        .into_iter()
        .filter(|(_, (s, _))| s.starts_with("Success"))
        .map(|(a, (_, j))| {
            let j = j.expect("Antwort bei Success");
            (a, j["choice"].as_str().expect("choice").to_string())
        })
        .collect()
}

/// `<Q> Probability` einer `predicate`-Frage je Adresse (nur Erfolg).
fn probabilities(path: &Path, question: &str) -> BTreeMap<String, f64> {
    answers(path, question)
        .into_iter()
        .filter(|(_, (s, _))| s.starts_with("Success"))
        .map(|(a, (_, j))| {
            let j = j.expect("Antwort bei Success");
            (a, j["probability"].as_f64().expect("probability"))
        })
        .collect()
}

/// Filterzähler `<Q>: <value>` (AI-037) aus den Antworten.
fn value_counts(map: &BTreeMap<String, String>) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for v in map.values() {
        *out.entry(v.clone()).or_insert(0) += 1;
    }
    out
}

/// Kennung `MOCK-ID:<id>` im Eingabetext eines Requests.
fn mock_id(body: &Value) -> Option<String> {
    let text = input_text(body);
    let i = text.find("MOCK-ID:")?;
    Some(
        text[i + 8..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect(),
    )
}

/// Decisions-Requests, die die Frage `id` enthalten.
fn requests_with(mock: &Mock, id: &str) -> Vec<Value> {
    let name = wire(id);
    mock.decisions()
        .iter()
        .map(body)
        .filter(|b| question_names(b).contains(&name))
        .collect()
}

/// Decisions-Requests der Frage `id` für die Seite mit `MOCK-ID:<mid>`.
fn requests_for_page(mock: &Mock, id: &str, mid: &str) -> Vec<Value> {
    requests_with(mock, id)
        .into_iter()
        .filter(|b| mock_id(b).as_deref() == Some(mid))
        .collect()
}

/// Eigene Grenzfall-Site (`tests/fixtures/ai/d03-acceptance/site/`).
async fn edge_site() -> TestSite {
    TestSite::start_dir_with(
        repo_file("tests/fixtures/ai/d03-acceptance/site"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Grenzfall-Site startet")
}

const APPROX: f64 = 1e-9;

// ---------------------------------------------------------------------------------------------------------------
// AI-050 Seitentyp

// spec: AI-050 [M4]
// acceptance: independent
// „Auf der Fixture ergibt der Mock die erwarteten Werte; die Filterzähler entsprechen … (u. a. 1 × homepage, 3 ×
// category, 5 × product, 1 × contact, 1 × legal, 1 × search-results); die Summe aller Wert-Filterzähler ist 22 (= |S|).“
// Dazu „Die noindex-Seite, die 404-Seite und die 301-Weiterleitung erhalten Skipped (scope) (0 Requests für diese 3
// URLs).“ Die Frage nutzt `structured_data_types`; ohne Extraktion strukturierter Daten wäre das Feld nach K4-26 nicht
// vorhanden – der Lauf hier hat JSON-LD eingeschaltet (Fall ohne Extraktion: eigener Test unten).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn page_type_values_and_scope_on_the_fixture_site() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["page-type"], true)).await;

    let all = answers(&path, "page-type");
    assert_eq!(all.len(), 25, "ein Eintrag je URL aus G: {all:?}");
    let values = choices(&path, "page-type");
    assert_eq!(values.len(), 22, "{:?}", statuses(&path, "page-type"));

    // Erwartete Werte je Gruppe (08 Konventionen, Fixture-Tabelle; AI-050 Beschreibung der Werte).
    assert_eq!(values.get(&addr("/")).map(String::as_str), Some("homepage"));
    for i in 1..=3 {
        assert_eq!(
            values
                .get(&addr(&format!("/categories/{i}")))
                .map(String::as_str),
            Some("category"),
            "Kategorie {i}"
        );
    }
    for i in 1..=5 {
        assert_eq!(
            values
                .get(&addr(&format!("/products/{i}")))
                .map(String::as_str),
            Some("product"),
            "Produkt {i}"
        );
    }
    assert_eq!(
        values.get(&addr("/contact")).map(String::as_str),
        Some("contact")
    );
    assert_eq!(
        values.get(&addr("/legal")).map(String::as_str),
        Some("legal")
    );
    assert_eq!(
        values.get(&addr("/search")).map(String::as_str),
        Some("search-results")
    );

    // Filterzähler je Wert.
    let counts = value_counts(&values);
    for (v, n) in [
        ("homepage", 1),
        ("category", 3),
        ("product", 5),
        ("contact", 1),
        ("legal", 1),
        ("search-results", 1),
    ] {
        assert_eq!(counts.get(v).copied().unwrap_or(0), n, "{v}: {counts:?}");
    }
    assert_eq!(counts.values().sum::<usize>(), 22, "Summe = |S|");
    let allowed: BTreeSet<&str> = [
        "homepage",
        "category",
        "product",
        "article",
        "landing",
        "local",
        "contact",
        "about",
        "legal",
        "search-results",
        "account",
        "media",
        "error",
        "other",
    ]
    .into_iter()
    .collect();
    for v in counts.keys() {
        assert!(allowed.contains(v.as_str()), "Wert außerhalb der 14: {v}");
    }

    // Probabilities mit den 14 Werten, Confidence = höchste Einzelwahrscheinlichkeit (AI-033). Die Reihenfolge der
    // Schlüssel in der Spalte `<Q> Probabilities` (AI-036) bildet D02a; `answer_json` übernimmt die Antwort unverändert
    // (AI-033) und wird hier nur als Menge geprüft.
    for (a, (s, j)) in &all {
        if !s.starts_with("Success") {
            continue;
        }
        let j = j.as_ref().unwrap();
        let ps = j["probabilities"].as_array().expect("probabilities");
        assert_eq!(ps.len(), 14, "{a}");
        let keys: BTreeSet<&str> = ps.iter().map(|p| p["value"].as_str().unwrap()).collect();
        assert_eq!(keys, allowed, "{a}: genau die 14 Werte");
        let max = ps
            .iter()
            .map(|p| p["probability"].as_f64().unwrap())
            .fold(f64::MIN, f64::max);
        assert!(
            (j["confidence"].as_f64().unwrap() - max).abs() < APPROX,
            "{a}"
        );
    }

    // Geltungsbereich: noindex, 404, 301 → Skipped (scope), Wertespalten leer, 0 Requests.
    for a in [NOINDEX, NOT_FOUND, REDIRECT] {
        let (s, j) = all.get(a).unwrap_or_else(|| panic!("Eintrag für {a}"));
        assert_eq!(s, "Skipped (scope)", "{a}");
        assert!(j.is_none(), "{a}: Wertespalten leer (AI-036)");
    }
    let sent = requests_with(&mock, "page-type");
    assert_eq!(sent.len(), 22, "ein Request je URL aus S");
    let urls: BTreeSet<String> = sent.iter().filter_map(request_url).collect();
    for a in [NOINDEX, NOT_FOUND, REDIRECT] {
        assert!(!urls.contains(a), "kein Request für {a}");
    }
    for id in ["noindex", "error", "redirect"] {
        assert!(
            sent.iter().all(|b| mock_id(b).as_deref() != Some(id)),
            "kein Request mit MOCK-ID:{id}"
        );
    }
    assert_spec_statuses(&path);
}

// spec: AI-050 [M4]
// acceptance: independent
// „`structured_data_types` wird als kommagetrennte Liste der erkannten Typen übergeben (z. B. `Product,
// BreadcrumbList`).“ Grenzfall-Site, Seite `/structured` mit JSON-LD `Product` und `BreadcrumbList`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn page_type_sends_structured_data_types_as_comma_separated_list() {
    let _s = serial().await;
    let site = edge_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["page-type"], true)).await;
    assert_eq!(
        status_of(&path, "http://ai.test/structured", "page-type").as_deref(),
        Some("Success"),
        "{:?}",
        statuses(&path, "page-type")
    );
    let reqs = requests_for_page(&mock, "page-type", "d03-structured");
    assert_eq!(reqs.len(), 1, "ein Request für /structured");
    let line = labelled(&input_text(&reqs[0]), "Structured Data Types")
        .expect("Zeile „Structured Data Types: …“ im Eingabeblock");
    let parts: Vec<&str> = line.split(", ").collect();
    let types: BTreeSet<&str> = parts.iter().copied().collect();
    assert_eq!(
        types,
        BTreeSet::from(["Product", "BreadcrumbList"]),
        "kommagetrennte Liste der erkannten Typen: {line:?}"
    );
    assert_eq!(parts.len(), 2, "jeder Typ einmal: {line:?}");
}

// spec: AI-050 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// Mit dem Standardprofil (Extraktion strukturierter Daten aus, CRAWL-065) ist `structured_data_types` nach AI-032
// (Nachtrag K4-26) „nicht vorhanden“. Umgestellt auf AI-032, Nachtrag 01.12.2026 (K4-73, Variante (b); fix-k4-73): Das
// nicht erhobene Opt-in-Feld wird weggelassen wie ein leeres Feld, die Seitentyp-Frage läuft mit ihren übrigen Feldern –
// 22 × `Success`, 22 Requests ohne Zeile „Structured Data Types“ (früher nach K4-26: 22 × `Skipped (input unavailable)`,
// kein Request).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn page_type_without_structured_data_extraction_runs_without_the_field_k4_73() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["page-type"], false)).await;
    assert_eq!(
        count_status(&path, "page-type", "Success"),
        22,
        "{:?}",
        statuses(&path, "page-type")
    );
    assert_eq!(
        count_status(&path, "page-type", "Skipped (input unavailable)"),
        0
    );
    assert_eq!(count_status(&path, "page-type", "Skipped (scope)"), 3);
    let sent = requests_with(&mock, "page-type");
    assert_eq!(sent.len(), 22);
    for b in &sent {
        assert!(
            labelled(&input_text(b), "Structured Data Types").is_none(),
            "{}",
            input_text(b)
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-051 Suchintention

// spec: AI-051 [M4]
// acceptance: independent
// „Fixture-Erwartung: Produktseiten `transactional`, Ratgeber `informational`, Kontaktseite `navigational` (laut
// Mock)“; „Eine Seite mit `confidence` 0,41 erscheint im Filter `AI Search Intent: Low Confidence`“ (Standard
// `low_confidence_below` 0,6, AI-037). Geltungsbereich Standard: 22 Antworten, 3 × `Skipped (scope)`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn search_intent_values_and_low_confidence_on_the_fixture_site() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["search-intent"], false)).await;

    let values = choices(&path, "search-intent");
    assert_eq!(values.len(), 22, "{:?}", statuses(&path, "search-intent"));
    for a in [NOINDEX, NOT_FOUND, REDIRECT] {
        assert_eq!(
            status_of(&path, a, "search-intent").as_deref(),
            Some("Skipped (scope)"),
            "{a}"
        );
    }
    for i in 1..=5 {
        assert_eq!(
            values
                .get(&addr(&format!("/products/{i}")))
                .map(String::as_str),
            Some("transactional"),
            "Produkt {i}"
        );
    }
    for i in 1..=3 {
        assert_eq!(
            values
                .get(&addr(&format!("/guides/{i}")))
                .map(String::as_str),
            Some("informational"),
            "Ratgeber {i}"
        );
    }
    assert_eq!(
        values.get(&addr("/contact")).map(String::as_str),
        Some("navigational")
    );
    let allowed = BTreeSet::from([
        "informational",
        "navigational",
        "commercial",
        "transactional",
        "unclear",
    ]);
    for v in values.values() {
        assert!(allowed.contains(v.as_str()), "Wert außerhalb der 5: {v}");
    }

    // Low Confidence: Confidence < low_confidence_below (Definition ohne Schwellwerte → Standard 0,6).
    let def = library("search-intent");
    let below = def["thresholds"]["low_confidence_below"]
        .as_f64()
        .unwrap_or(0.6);
    assert!((below - 0.6).abs() < APPROX, "Standard 0,6");
    let conf: BTreeMap<String, f64> = answers(&path, "search-intent")
        .into_iter()
        .filter_map(|(a, (s, j))| {
            s.starts_with("Success")
                .then(|| (a, j.unwrap()["confidence"].as_f64().unwrap()))
        })
        .collect();
    let at_041: Vec<&String> = conf
        .iter()
        .filter(|(_, c)| (**c - 0.41).abs() < APPROX)
        .map(|(a, _)| a)
        .collect();
    assert!(
        !at_041.is_empty(),
        "eine Seite mit confidence 0,41: {conf:?}"
    );
    let low: BTreeSet<&String> = conf
        .iter()
        .filter(|(_, c)| **c < below)
        .map(|(a, _)| a)
        .collect();
    for a in at_041 {
        assert!(low.contains(a), "{a} im Filter Low Confidence");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-053 Soft-404

// spec: AI-053 [M4]
// acceptance: independent
// „Fixture: Soft-404-Seite und Platzhalterseite → `true`; ausverkaufte Produktseite mit Produktinfos → `false` (laut
// Mock); Filterzähler `AI Soft 404: True` = 2.“ „Echte 404-Seite und 301-Weiterleitung → nicht im Geltungsbereich
// (`Skipped (scope)`); die `noindex`-Seite (200) wird gefragt → 23 Requests auf der Fixture-Site.“
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn soft_404_true_for_soft_404_and_placeholder_23_requests() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["soft-404"], false)).await;

    assert_eq!(
        mock.decisions().len(),
        23,
        "23 Requests (nur diese Frage aktiv)"
    );
    assert_eq!(requests_with(&mock, "soft-404").len(), 23);
    let p = probabilities(&path, "soft-404");
    assert_eq!(p.len(), 23, "{:?}", statuses(&path, "soft-404"));
    assert!(p.contains_key(NOINDEX), "die noindex-Seite wird gefragt");
    for a in [NOT_FOUND, REDIRECT] {
        assert_eq!(
            status_of(&path, a, "soft-404").as_deref(),
            Some("Skipped (scope)"),
            "{a}"
        );
    }
    // `<Q> = true` bei Wahrscheinlichkeit ≥ true_at (Standard 0,5, AI-037).
    let truthy: BTreeSet<&str> = p
        .iter()
        .filter(|(_, v)| **v >= 0.5)
        .map(|(a, _)| a.as_str())
        .collect();
    assert_eq!(
        truthy,
        BTreeSet::from(["http://ai.test/gone", "http://ai.test/placeholder"]),
        "AI Soft 404: True = Soft-404- und Platzhalterseite"
    );
    assert!(
        p[&addr("/products/5")] < 0.5,
        "ausverkaufte Produktseite → false"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// AI-054 Title passt zum Inhalt

// spec: AI-054 [M4]
// acceptance: independent
// „Fixture-Seite mit unpassendem Title → `false` (Mock-Wahrscheinlichkeit 0,08) …; alle anderen `true`.“
// Geltungsbereich Standard (22). Das Issue `Title Not Matching Content (AI)` (AI-041, 1.2) ist nicht gebaut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn title_matches_content_false_only_for_the_wrong_title_page() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["title-matches-content"], false)).await;

    let p = probabilities(&path, "title-matches-content");
    assert_eq!(
        p.len(),
        22,
        "{:?}",
        statuses(&path, "title-matches-content")
    );
    let wrong = addr("/wrong-title");
    assert!(
        (p[&wrong] - 0.08).abs() < APPROX,
        "Mock-Wahrscheinlichkeit 0,08"
    );
    for (a, v) in &p {
        if *a == wrong {
            assert!(*v < 0.5, "{a}: false");
        } else {
            assert!(*v >= 0.5, "{a}: true erwartet, Wahrscheinlichkeit {v}");
        }
    }
    for a in [NOINDEX, NOT_FOUND, REDIRECT] {
        assert_eq!(
            status_of(&path, a, "title-matches-content").as_deref(),
            Some("Skipped (scope)"),
            "{a}"
        );
    }
    assert_eq!(requests_with(&mock, "title-matches-content").len(), 22);
}

// spec: AI-054 [M4]
// acceptance: independent
// „Seite ohne Title → `Skipped (empty input)` (kein Request).“ Grenzfall-Site `/no-title` (H1 und Text vorhanden).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn title_matches_content_skips_page_without_title() {
    let _s = serial().await;
    let site = edge_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["title-matches-content"], false)).await;

    let reqs = requests_for_page(&mock, "title-matches-content", "d03-no-title");
    for b in &reqs {
        // Vorbedingung der Fixture: die Seite hat wirklich keinen Title.
        let t = labelled(&input_text(b), "Title").unwrap_or_default();
        assert!(t.trim().is_empty(), "Fixture /no-title trägt Title {t:?}");
    }
    let sent = reqs.len();
    assert_eq!(
        status_of(&path, "http://ai.test/no-title", "title-matches-content").as_deref(),
        Some("Skipped (empty input)"),
        "{:?}; Requests für /no-title: {sent}",
        statuses(&path, "title-matches-content")
    );
    assert_eq!(sent, 0, "kein Request für die Seite ohne Title");
}

// spec: AI-054 [M4]
// acceptance: independent
// „Bei mehreren Titles (ONPAGE-098) wird `Title 1` verwendet.“ Grenzfall-Site `/two-titles`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn title_matches_content_uses_title_1() {
    let _s = serial().await;
    let site = edge_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(&h, &lib_profile(&site, &["title-matches-content"], false)).await;
    assert_eq!(
        status_of(&path, "http://ai.test/two-titles", "title-matches-content").as_deref(),
        Some("Success")
    );

    let reqs = requests_for_page(&mock, "title-matches-content", "d03-two-titles");
    assert_eq!(reqs.len(), 1, "ein Request für /two-titles");
    let text = input_text(&reqs[0]);
    assert_eq!(
        labelled(&text, "Title").as_deref(),
        Some("Erster Titel D03"),
        "Title 1: {text}"
    );
    assert!(!text.contains("Zweiter Titel D03"), "nur Title 1");
}

// ---------------------------------------------------------------------------------------------------------------
// AI-055 Meta Description passt zum Inhalt

// spec: AI-055 [M4]
// acceptance: independent
// „Fixture-Seite mit unpassender Meta Description → `false`“. Geltungsbereich Standard (22). Das Issue `Meta
// Description Not Matching Content (AI)` (AI-041, 1.2) ist nicht gebaut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn meta_description_matches_content_false_for_the_wrong_description_page() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(
        &h,
        &lib_profile(&site, &["meta-description-matches-content"], false),
    )
    .await;

    let p = probabilities(&path, "meta-description-matches-content");
    assert_eq!(
        p.len(),
        22,
        "{:?}",
        statuses(&path, "meta-description-matches-content")
    );
    assert!(
        p[&addr("/wrong-description")] < 0.5,
        "unpassende Meta Description → false"
    );
    for a in [NOINDEX, NOT_FOUND, REDIRECT] {
        assert_eq!(
            status_of(&path, a, "meta-description-matches-content").as_deref(),
            Some("Skipped (scope)"),
            "{a}"
        );
    }
}

// spec: AI-055 [M4]
// acceptance: independent
// „Seite ohne Meta Description → `Skipped (empty input)`.“ Grenzfall-Site `/no-description` (Title, H1, Text
// vorhanden). „Kein Request“ folgt aus INTEG-173 („wird keine Anfrage gesendet“).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn meta_description_skips_page_without_description() {
    let _s = serial().await;
    let site = edge_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(
        &h,
        &lib_profile(&site, &["meta-description-matches-content"], false),
    )
    .await;

    let reqs = requests_for_page(
        &mock,
        "meta-description-matches-content",
        "d03-no-description",
    );
    for b in &reqs {
        // Vorbedingung der Fixture: die Seite hat wirklich keine Meta Description.
        let t = labelled(&input_text(b), "Meta Description").unwrap_or_default();
        assert!(t.trim().is_empty(), "Fixture /no-description trägt {t:?}");
    }
    let sent = reqs.len();
    assert_eq!(
        status_of(
            &path,
            "http://ai.test/no-description",
            "meta-description-matches-content"
        )
        .as_deref(),
        Some("Skipped (empty input)"),
        "{:?}; Requests für /no-description: {sent}",
        statuses(&path, "meta-description-matches-content")
    );
    assert_eq!(sent, 0, "kein Request für die Seite ohne Meta Description");
}

// spec: AI-055 [M4]
// acceptance: independent
// „Bei mehreren Meta Descriptions wird `Meta Description 1` verwendet.“ Grenzfall-Site `/two-descriptions`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn meta_description_uses_description_1() {
    let _s = serial().await;
    let site = edge_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_run(
        &h,
        &lib_profile(&site, &["meta-description-matches-content"], false),
    )
    .await;
    assert_eq!(
        status_of(
            &path,
            "http://ai.test/two-descriptions",
            "meta-description-matches-content"
        )
        .as_deref(),
        Some("Success")
    );

    let reqs = requests_for_page(
        &mock,
        "meta-description-matches-content",
        "d03-two-descriptions",
    );
    assert_eq!(reqs.len(), 1, "ein Request für /two-descriptions");
    let text = input_text(&reqs[0]);
    assert_eq!(
        labelled(&text, "Meta Description").as_deref(),
        Some("Erste Beschreibung D03"),
        "Meta Description 1: {text}"
    );
    assert!(
        !text.contains("Zweite Beschreibung D03"),
        "nur Meta Description 1"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Alle fünf zusammen (AI-036, AI-031)

// spec: AI-050 [M4]
// spec: AI-051 [M4]
// spec: AI-053 [M4]
// spec: AI-054 [M4]
// spec: AI-055 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// Alle fünf P0-Fragen aktiv: Einträge 25 je Frage, im Geltungsbereich 22 + 22 + 23 + 22 + 22 = 111 (AI-039, Prüfwert
// der Fixture-Site); `ai_questions` enthält je verwendeter Fragenversion genau einen Eintrag mit der Definition der
// Bibliotheksdatei (AI-031); nur Statuswerte aus AI-020.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn all_five_library_questions_together() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let ids = [
        "page-type",
        "search-intent",
        "soft-404",
        "title-matches-content",
        "meta-description-matches-content",
    ];
    let path = crawl_and_run(&h, &lib_profile(&site, &ids, true)).await;

    let mut in_scope = 0;
    for id in ids {
        let all = answers(&path, id);
        assert_eq!(all.len(), 25, "{id}: Einträge je URL aus G");
        let scoped = all.values().filter(|(s, _)| s != "Skipped (scope)").count();
        let want = if id == "soft-404" { 23 } else { 22 };
        assert_eq!(scoped, want, "{id}: {:?}", statuses(&path, id));
        assert_eq!(
            all.values()
                .filter(|(s, _)| s.starts_with("Success"))
                .count(),
            want,
            "{id}: alle im Geltungsbereich beantwortet"
        );
        in_scope += scoped;
    }
    assert_eq!(in_scope, 111);
    assert_spec_statuses(&path);

    let f = ro(&path);
    for id in ids {
        let lib = library(id);
        let rows: Vec<(String, String)> = {
            let mut stmt = f
                .conn()
                .prepare("SELECT version, definition_json FROM ai_questions WHERE id = ?1")
                .unwrap();
            let r = stmt
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            r
        };
        assert_eq!(rows.len(), 1, "{id}: genau eine Version in ai_questions");
        assert_eq!(rows[0].0, lib["version"].as_str().unwrap(), "{id}");
        let stored: Value = serde_json::from_str(&rows[0].1).unwrap();
        for key in ["id", "version", "name", "type", "instructions", "subject"] {
            assert_eq!(stored[key], lib[key], "{id}: {key}");
        }
        if lib.get("choices").is_some() {
            assert_eq!(stored["choices"], lib["choices"], "{id}: choices");
        }
    }
}
