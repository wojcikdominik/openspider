//! fix-k4-73: 08 AI-032, Nachtrag 01.12.2026 (Klärung K4-73, Variante (b)) – nicht erhobene Opt-in-Felder werden
//! weggelassen. `structured_data_types` ist „nicht vorhanden“ (`None`), wenn die Extraktion strukturierter Daten im Crawl
//! aus war (Standard); die Frage läuft dann mit ihren übrigen Feldern. Als Pflichtfeld (K4-62) bleibt es bei
//! `Skipped (input unavailable)`; als einziges Feld wird nichts gesendet (`Skipped (empty input)`). Lauf nach dem Crawl,
//! Warteschlange während des Crawls und Kostenvoranschlag treffen dieselbe Entscheidung (AI-012).
//!
//! Läufe gegen den ai-mock über die Seiten der Fixture-Site `tests/fixtures/ai/site/` (|G| = 25, |S| = 22), so wie die
//! Engine sie übergibt (gespeicherte bzw. geparste Eingaben; ohne Extraktion `structured_data_types = None`).
#[path = "run_support.rs"]
mod rs;

use std::sync::Arc;

use os_ai::decisions::format;
use os_ai::run::items::input_unavailable;
use os_ai::run::{estimate_decisions, run_decisions, DecisionQueue, EnvFactory, JobConfirmation};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueStart, InputSource, PageAiFields};
use os_model::CrawlConfig;
use rs::*;
use serde_json::{json, Value};

const PAGE_TYPE: &str = "page-type";
const LABEL: &str = "Structured Data Types";

/// Profil ohne Fragendefinitionen, aktiv nur die Systemfrage `page-type` (AI-050, K4-63).
fn page_type_profile() -> CrawlConfig {
    let mut cfg = config(&[], 5_000_000);
    cfg.ai.active_questions = vec![PAGE_TYPE.to_string()];
    cfg
}

/// Eigene Seitenfrage mit den Eingaben `inputs` (Feldnamen oder Objektform).
fn own_question(id: &str, inputs: Value) -> Value {
    json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("K4-73 {id}"),
        "type": "predicate",
        "instructions": format!("Testfrage {id}: trifft die Aussage auf die Seite zu?"),
        "subject": "page",
        "inputs": inputs,
    })
}

/// Text unter `input` eines Decisions-Requests (serialisiert; genügt für Teilstring-Prüfungen).
fn input_of(body: &Value) -> String {
    body["input"].to_string()
}

/// (ausführbare Einträge, Requests) des Voranschlags.
fn executable(estimate: &os_ai::decisions::exec::RunEstimate) -> (u64, u64) {
    estimate
        .tasks
        .iter()
        .filter(|t| t.estimate.executable.is_yes())
        .fold((0, 0), |(i, r), t| (i + t.estimate.items, r + t.requests))
}

fn parsed(mut pages: Vec<PageAiFields>) -> Vec<PageAiFields> {
    for p in &mut pages {
        p.source = InputSource::Parsed;
    }
    pages
}

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// Kriterium 1 (K4-73): Standardprofil (Extraktion aus), Bibliotheksfrage `page-type` aktiv → jede der 22 Seiten von S
// erhält ein Ergebnis (22 Requests, kein `Skipped (input unavailable)`); der gesendete Inhalt enthält kein Feld
// `structured_data_types`; der Voranschlag nennt 22 Einträge als ausführbar (Voranschlag = Lauf, AI-012).
#[tokio::test]
async fn page_type_runs_without_structured_data_types_when_extraction_was_off() {
    let mock = Mock::start().await;
    let dir = tmp("k4-73-page-type");
    let pages = site_pages("site");
    assert!(pages.iter().all(|p| p.structured_data_types.is_none()));
    let path = crawl_file(&dir.0, &pages);
    let cfg = page_type_profile();
    let env = env(&mock, &["openai"], NO_CONFIRMATION);

    let estimate =
        estimate_decisions(&env, &job(&path, &cfg, &pages, JobConfirmation::Confirmed)).unwrap();
    assert_eq!(executable(&estimate), (22, 22), "{estimate:?}");
    assert_eq!(decisions_posts(&mock), 0, "der Voranschlag sendet nichts");
    assert_eq!(
        counts(&path, PAGE_TYPE).get("Skipped (input unavailable)"),
        None
    );

    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert_eq!(out.unavailable, 0);
    let c = counts(&path, PAGE_TYPE);
    assert_eq!(c.get("Success"), Some(&22), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
    assert_eq!(c.get("Skipped (input unavailable)"), None, "{c:?}");
    assert_eq!(decisions_posts(&mock), 22);
    assert_eq!(out.requests, 22, "Lauf = Voranschlag");
    for body in mock.bodies(DECISIONS) {
        assert!(!input_of(&body).contains(LABEL), "{body}");
        assert!(
            !body.to_string().contains("structured_data_types"),
            "{body}"
        );
        // Die übrigen Felder werden gesendet.
        assert!(input_of(&body).contains("URL: "), "{body}");
    }
}

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// Kriterium 1 (K4-73), Warteschlange während des Crawls (automatische Ausführung, Standard an): dieselbe Entscheidung –
// 22 `Success`, 22 Requests ohne `structured_data_types`, kein `Skipped (input unavailable)`.
#[tokio::test]
async fn page_type_runs_in_the_queue_during_the_crawl_without_extraction() {
    let mock = Mock::start().await;
    let dir = tmp("k4-73-queue");
    let pages = parsed(site_pages("site"));
    let path = crawl_file(&dir.0, &pages);
    let cfg = page_type_profile();
    assert!(
        cfg.ai.auto_run.get(),
        "Standard: automatische Ausführung an"
    );
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    let session = DecisionQueue::new(factory)
        .begin(AiQueueStart {
            crawl_file: path.clone(),
            config: cfg,
            resumed: false,
            owner_kind: "app",
            existing: None,
        })
        .expect("Sitzung");
    for p in &pages {
        session.page(p.clone());
    }
    session.end(AiQueueEnd::Drain).await;
    let c = counts(&path, PAGE_TYPE);
    assert_eq!(c.get("Success"), Some(&22), "{c:?}");
    assert_eq!(c.get("Skipped (input unavailable)"), None, "{c:?}");
    assert_eq!(decisions_posts(&mock), 22);
    for body in mock.bodies(DECISIONS) {
        assert!(!input_of(&body).contains(LABEL), "{body}");
    }
}

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// Kriterium 2 (K4-73): Mit eingeschalteter Extraktion enthält der gesendete Inhalt `structured_data_types` wie bisher
// (kommagetrennt, AI-050); eine Seite ohne strukturierte Daten (leere Liste) sendet das Feld nicht, die Frage läuft.
#[tokio::test]
async fn page_type_with_extraction_sends_structured_data_types() {
    let mock = Mock::start().await;
    let dir = tmp("k4-73-extraction");
    let mut pages = site_pages("site");
    for p in &mut pages {
        p.structured_data_types = Some(if p.url.ends_with("/products/1") {
            vec!["Product".into(), "BreadcrumbList".into()]
        } else {
            Vec::new()
        });
    }
    let path = crawl_file(&dir.0, &pages);
    let cfg = page_type_profile();
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let c = counts(&path, PAGE_TYPE);
    assert_eq!(c.get("Success"), Some(&22), "{c:?}");
    let bodies = mock.bodies(DECISIONS);
    assert_eq!(bodies.len(), 22);
    let with: Vec<&Value> = bodies
        .iter()
        .filter(|b| input_of(b).contains(LABEL))
        .collect();
    assert_eq!(with.len(), 1, "nur die Seite mit strukturierten Daten");
    let text = input_of(with[0]);
    assert!(text.contains("/products/1"), "{text}");
    assert!(
        text.contains("Structured Data Types: Product, BreadcrumbList"),
        "{text}"
    );
}

// spec: AI-032 [M4]
// Kriterium 3 (K4-73): Eigene Frage mit `structured_data_types` als Pflichtfeld im Standardprofil →
// `Skipped (input unavailable)` für alle Einträge, kein Request. Der Voranschlag vor dem Lauf zählt nichts und schreibt
// nichts in die Crawl-Datei (AI-012, Nachtrag 01.12.2026; vorher prüfte dieser Test, dass der Voranschlag den Status
// schon schreibt); der Lauf danach vergibt `Skipped (input unavailable)`, nicht `Skipped (empty input)`.
// spec: AI-012 [M4]
#[tokio::test]
async fn required_structured_data_types_stays_input_unavailable() {
    let mock = Mock::start().await;
    let dir = tmp("k4-73-required");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    let q = own_question(
        "k4-73-required",
        json!(["url", "title", { "field": "structured_data_types", "required": true }]),
    );
    let cfg = config(&[q], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);

    let estimate =
        estimate_decisions(&env, &job(&path, &cfg, &pages, JobConfirmation::Confirmed)).unwrap();
    assert_eq!(executable(&estimate).0, 0, "{estimate:?}");
    let c = counts(&path, "k4-73-required");
    assert!(c.is_empty(), "der Voranschlag schreibt nichts: {c:?}");

    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let c = counts(&path, "k4-73-required");
    assert_eq!(c.get("Skipped (input unavailable)"), Some(&22), "{c:?}");
    assert_eq!(c.get("Skipped (empty input)"), None, "{c:?}");
    assert_eq!(c.get("Success"), None, "{c:?}");
    assert_eq!(decisions_posts(&mock), 0, "kein Request");
    assert_eq!(out.requests, 0);
}

// spec: AI-032 [M4]
// Kriterium 4 (K4-73): Frage, deren einziges gewähltes Feld `structured_data_types` ist, im Standardprofil → nichts
// wird gesendet, `Skipped (empty input)` wie bei leeren Feldern (INTEG-173); der Voranschlag zählt nichts.
#[tokio::test]
async fn only_structured_data_types_is_empty_input_without_extraction() {
    let mock = Mock::start().await;
    let dir = tmp("k4-73-only");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    let cfg = config(
        &[own_question("k4-73-only", json!(["structured_data_types"]))],
        5_000_000,
    );
    let env = env(&mock, &["openai"], NO_CONFIRMATION);

    let estimate =
        estimate_decisions(&env, &job(&path, &cfg, &pages, JobConfirmation::Confirmed)).unwrap();
    assert_eq!(executable(&estimate).0, 0, "{estimate:?}");

    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let c = counts(&path, "k4-73-only");
    assert_eq!(c.get("Skipped (empty input)"), Some(&22), "{c:?}");
    assert_eq!(c.get("Skipped (input unavailable)"), None, "{c:?}");
    assert_eq!(decisions_posts(&mock), 0, "nichts gesendet");
    assert_eq!(out.requests, 0);
    assert_eq!(out.unavailable, 0);
}

// spec: AI-032 [M4]
// Die eine Entscheidung (`run::items::input_unavailable`), die Lauf, Warteschlange und Voranschlag teilen: `None` bei
// gespeicherten, abgeleiteten oder geparsten Eingaben = Extraktion war aus → weggelassen, außer als Pflichtfeld; ohne
// gespeicherte bzw. ableitbare Eingaben gilt unverändert Punkt (3) von K4-24 (Bericht fix-k4-73, offene Frage); die
// übrigen Felder (`page_text`, `h2`, `html_lang`, `image_context`) bleiben unverändert.
#[test]
fn shared_decision_follows_k4_73() {
    let parse = |v: Value| format::parse(&v.to_string()).unwrap();
    let optional = parse(own_question(
        "k4-73-opt",
        json!(["url", "structured_data_types"]),
    ));
    let required = parse(own_question(
        "k4-73-req",
        json!(["url", { "field": "structured_data_types", "required": true }]),
    ));
    let text = parse(own_question("k4-73-text", json!(["url", "page_text"])));
    let page = |source: InputSource, sd: Option<Vec<String>>| PageAiFields {
        url_id: 1,
        url: "http://ai.test/".into(),
        content_class: "html".into(),
        status_code: Some(200),
        indexable: true,
        structured_data_types: sd,
        source,
        ..PageAiFields::default()
    };
    for source in [
        InputSource::Parsed,
        InputSource::Stored,
        InputSource::Derived,
    ] {
        assert!(
            !input_unavailable(&optional, &page(source, None)),
            "{source:?}"
        );
        assert!(
            input_unavailable(&required, &page(source, None)),
            "{source:?}"
        );
        assert!(!input_unavailable(
            &required,
            &page(source, Some(Vec::new()))
        ));
        assert!(!input_unavailable(
            &optional,
            &page(source, Some(vec!["Product".into()]))
        ));
        assert!(!input_unavailable(&text, &page(source, None)));
    }
    assert!(input_unavailable(
        &optional,
        &page(InputSource::Unavailable, None)
    ));
    assert!(input_unavailable(
        &required,
        &page(InputSource::Unavailable, None)
    ));
    assert!(input_unavailable(
        &text,
        &page(InputSource::Unavailable, None)
    ));
}
