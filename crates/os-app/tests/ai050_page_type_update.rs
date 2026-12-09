//! Fix 1.1.1, Befund A4-17 (08 AI-050, Nachtrag 09.12.2026 „Startseite hat Vorrang“, Kriterium 2; AI-031): Eine
//! Crawl-Datei mit Antworten der Systemfrage `page-type` in Version 1.0.0 wird in einer App mit der Bibliotheksversion
//! 1.1.0 geöffnet. Die alten Ergebnisse bleiben sichtbar (Tab „AI Decisions“, `<Q> Version` = 1.0.0), die Angaben für den
//! Hinweis „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“ liegen vor (gespeicherte Version 1.0.0, Systemfrage
//! 1.1.0), und ohne „Neu analysieren“ entsteht kein Request an den ai-mock.
//!
//! Fixtures: Crawl-Datei aus `tests/fixtures/ai/d02a-acceptance/states.rs` (Host `d2a.test`), ergänzt um die Kopie der
//! Frage 1.0.0 aus `tests/fixtures/ai/library-1.0.0/page-type.question.json` und zwei Antworten dieser Version. Den
//! Hinweistext selbst zeigt die Oberfläche (Vitest `decisions.test.tsx`, gleiche Eingaben).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
#[path = "../../../tests/fixtures/ai/d02a-acceptance/states.rs"]
mod states;

use std::collections::BTreeMap;

use acceptance_d05_support::*;
use os_ai::decisions::format::{self, Version};
use os_ai::decisions::library::{record_used, update_notice};
use os_store::ai::answers::{upsert, AnswerRow};
use serde_json::{json, Value};

const PAGE_TYPE: &str = "page-type";
const COLS: [&str; 5] = [
    "Address",
    "AI Page Type",
    "AI Page Type Confidence",
    "AI Page Type Version",
    "AI Page Type Status",
];

fn choice(value: &str, confidence: f64) -> String {
    json!({
        "type": "choice", "choice": value, "confidence": confidence,
        "probabilities": [
            {"value": value, "probability": confidence},
            {"value": "other", "probability": ((1.0 - confidence) * 100.0).round() / 100.0}
        ]
    })
    .to_string()
}

fn answer(path: &str, value: &str, confidence: f64) -> AnswerRow {
    AnswerRow {
        answer_json: Some(choice(value, confidence)),
        raw_confidence: Some(confidence),
        source: Some("decisions-api".into()),
        model: Some(states::MODEL.into()),
        ..AnswerRow::status_only(states::id(path), PAGE_TYPE, "1.0.0", "", "{}", "Success")
    }
}

/// Zeilen der Ansicht „AI Decisions“ (Spalten [`COLS`]) je Adresse.
async fn rows(app: &os_app::App) -> BTreeMap<String, Vec<Value>> {
    let cols: Vec<&str> = COLS.to_vec();
    let spec = json!({"kind": "tab", "tab": "AI Decisions", "filter": "All", "search": null,
        "sort": [{"column": "Address", "dir": "asc"}], "segment": null, "compare": null});
    let mut h = call(app, "view.open", json!({"spec": spec, "columns": cols})).await;
    if h["state"] == "building" {
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = wait_op(app, op).await;
        }
        h = call(app, "view.open", json!({"spec": spec, "columns": cols})).await;
    }
    let r = call(
        app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 100, "columns": cols}),
    )
    .await;
    let _ = try_call(app, "view.close", json!({"viewId": h["viewId"]})).await;
    let got: Vec<String> = serde_json::from_value(r["columns"].clone()).unwrap();
    assert_eq!(got, COLS, "{r}");
    r["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let row = row.as_array().unwrap().clone();
            (row[0].as_str().unwrap().to_string(), row)
        })
        .collect()
}

// spec: AI-050 [M4]
// spec: AI-031 [M4]
// Nachtrag 09.12.2026, Kriterium 2: „Crawl-Datei mit Antworten der Version 1.0.0, App mit Bibliotheksversion 1.1.0 → die
// alten Ergebnisse bleiben sichtbar, der Hinweis nennt `1.0.0 → 1.1.0`, ohne ‚Neu analysieren‘ entsteht kein Request
// (AI-031).“
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crawl_with_page_type_1_0_0_keeps_results_and_names_the_update() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let work = tempfile::tempdir().unwrap();
    let f = states::create(
        work.path(),
        "a4-17.ospider",
        states::config_with(&[PAGE_TYPE]),
    );
    let old = format::parse(
        &std::fs::read_to_string(repo_file(
            "tests/fixtures/ai/library-1.0.0/page-type.question.json",
        ))
        .unwrap(),
    )
    .expect("Fixture 1.0.0 gültig");
    assert_eq!(old.version, Version::new(1, 0, 0));
    assert!(record_used(f.conn(), &old).unwrap());
    // Befund A4-17: die Startseite als `category` (0,98) aus 1.0.0; eine zweite Seite als `product`.
    upsert(f.conn(), &answer("/", "category", 0.98)).unwrap();
    upsert(f.conn(), &answer("/p0350", "product", 0.9)).unwrap();
    let path = f.path().to_path_buf();
    drop(f);
    open(&h.app, &path).await;

    // Die alten Ergebnisse bleiben sichtbar, mit ihrer Version.
    let by_address = rows(&h.app).await;
    let home_row = &by_address[&states::address("/")];
    assert_eq!(home_row[1], json!("category"), "{home_row:?}");
    assert_eq!(home_row[3], json!("1.0.0"), "{home_row:?}");
    assert_eq!(home_row[4], json!("Success"), "{home_row:?}");
    let product = &by_address[&states::address("/p0350")];
    assert_eq!(product[1], json!("product"), "{product:?}");
    assert_eq!(product[3], json!("1.0.0"), "{product:?}");

    // Hinweis: gespeicherte Version 1.0.0, Systemfrage der App 1.1.0 → „1.0.0 → 1.1.0“.
    let list = call(&h.app, "ai.questionsList", Value::Null).await;
    assert_eq!(
        list["storedVersions"][PAGE_TYPE],
        json!(["1.0.0"]),
        "{list}"
    );
    let system = list["system"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["id"] == PAGE_TYPE)
        .unwrap_or_else(|| panic!("Systemfrage page-type: {list}"));
    assert_eq!(system["version"], json!("1.1.0"), "{system}");
    let current: Version = system["version"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        update_notice(old.version, current).as_deref(),
        Some("Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?")
    );

    // Ohne „Neu analysieren“ kein Request und keine Einträge der Version 1.1.0.
    for _ in 0..20 {
        let _ = os_app::session::poll(&h.app).await;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(mock.provider_requests(), 0, "kein Request ohne Neuanalyse");
    assert_eq!(
        q_i64(
            &path,
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = 'page-type' AND question_version <> '1.0.0'"
        ),
        0
    );
    assert_eq!(
        q_i64(
            &path,
            "SELECT COUNT(*) FROM ai_questions WHERE id = 'page-type'"
        ),
        1,
        "nur die Kopie 1.0.0"
    );
}
