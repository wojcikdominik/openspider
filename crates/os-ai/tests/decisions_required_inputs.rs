//! M4-D01b: Pflichtfelder in `inputs` (08 AI-030, Nachtrag 29.11.2026, Klärung K4-62): Objektform
//! `{"field": …, "required": true}` in Schema und Format, `Skipped (empty input)` bei leerem Pflichtfeld (AI-032,
//! Nachtrag 29.11.2026), Versionsregel (AI-031) und die beiden Bibliotheksfragen AI-054/AI-055 mit Pflichtfeld.
//!
//! Fixtures: `tests/fixtures/ai/decisions/required/` – `no-title.html` (ohne Title, mit Meta Description, H1, Text),
//! `no-description.html` (ohne Meta Description, mit Title, H1, Text), `complete.html` (alle Felder),
//! `title-required.question.json` (Eingaben `title` als Pflichtfeld, `h1`, `page_text`).
#[path = "decisions_support.rs"]
mod support;

use std::collections::BTreeMap;

use os_ai::decisions::exec::{RunControl, RunItem, RunOptions};
use os_ai::decisions::format::{self, InputSpec, QuestionDef, Version};
use os_ai::decisions::input::build_values;
use os_ai::decisions::library::{bundled, change_kind, export, next_version, ChangeKind};
use os_ai::policy::InputField;
use os_ai::AiStatus;
use serde_json::{json, Value};
use support::*;

const REQUIRED: &str = "required";

fn required_text(name: &str) -> String {
    fixture_text(&format!("{REQUIRED}/{name}"))
}

/// Seite aus `tests/fixtures/ai/decisions/required/<name>.html` als Eintrag (indexierbare HTML-Seite mit 200).
fn item(url_id: i64, name: &str) -> RunItem {
    RunItem {
        url_id,
        is_image: false,
        content_class: "html".into(),
        status_code: Some(200),
        indexable: true,
        segments: Vec::new(),
        data: page_data(
            &format!("http://ai.test:8080/d01b/{name}"),
            &required_text(&format!("{name}.html")),
        ),
        params: BTreeMap::new(),
    }
}

fn title_required() -> QuestionDef {
    format::parse(&required_text("title-required.question.json")).expect("Fixture-Frage gültig")
}

fn system(id: &str) -> QuestionDef {
    bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == id)
        .unwrap_or_else(|| panic!("{id} in der Systembibliothek"))
}

/// Lauf einer Frage über `items`; Rückgabe: Status je Eintrag (Kennung → Status) und Zahl der Decisions-Requests.
async fn run_one(q: &QuestionDef, items: &[RunItem]) -> (BTreeMap<i64, String>, usize) {
    let env = Env::new(&["openai"]).await;
    let dir = TempDir::new("d01b-required");
    let (file, run) = crawl_file(&dir.0, items);
    let ledger = support::ledger(file.conn(), 5_000_000);
    let qs = [active(q.clone())];
    env.run(
        file.conn(),
        run,
        &qs,
        items,
        &ledger,
        RunControl::new(),
        RunOptions::default(),
    )
    .run()
    .await
    .unwrap();
    let statuses = items
        .iter()
        .map(|i| {
            let row = os_store::ai::answers::get(
                file.conn(),
                i.url_id,
                &q.id,
                &q.version.to_string(),
                "",
            )
            .unwrap()
            .unwrap_or_else(|| panic!("Eintrag für {}", i.url_id));
            (i.url_id, row.status)
        })
        .collect();
    (statuses, env.mock.posts(DECISIONS).len())
}

// spec: AI-030 [M4]
// Nachtrag 29.11.2026 (K4-62): „Frage mit Eingaben `title` (Pflicht), `h1`, `page_text` auf einer Seite ohne Title mit H1
// und Text → `Skipped (empty input)`, Mock-Log 0 Requests; dieselbe Frage ohne `required` → 1 Request.“
#[tokio::test]
async fn required_title_on_page_without_title_sends_nothing() {
    let q = title_required();
    assert!(q.is_required(InputField::Title));
    let page = item(1, "no-title");
    assert!(page.data.title.is_none(), "Fixture ohne Title");
    assert!(!page.data.h1.is_empty() && page.data.page_text.is_some());

    let (statuses, posts) = run_one(&q, std::slice::from_ref(&page)).await;
    assert_eq!(statuses[&1], "Skipped (empty input)");
    assert_eq!(posts, 0, "Mock-Log: kein Request");

    let mut optional = q.clone();
    optional.required_inputs.clear();
    let (statuses, posts) = run_one(&optional, std::slice::from_ref(&page)).await;
    assert_eq!(statuses[&1], "Success");
    assert_eq!(posts, 1, "ohne Pflichtfeld: 1 Request");
}

// spec: AI-030 [M4]
// Nachtrag 29.11.2026 (K4-62): „`required` mit einem anderen Wert als `true`/`false` oder ein unbekanntes Feld im Objekt
// → Speicherfehler mit Feldangabe.“
#[test]
fn required_must_be_boolean_and_object_keys_known() {
    let base: Value = serde_json::from_str(&required_text("title-required.question.json")).unwrap();
    for bad in [
        json!({ "field": "title", "required": "yes" }),
        json!({ "field": "title", "required": 1 }),
        json!({ "field": "title", "required": null }),
        json!({ "field": "title", "mandatory": true }),
    ] {
        let mut v = base.clone();
        v["inputs"][0] = bad.clone();
        let errors = format::parse(&v.to_string()).expect_err(&bad.to_string());
        assert!(
            errors.iter().any(|e| e.field.starts_with("/inputs/0")),
            "{bad}: Feldangabe fehlt in {errors:?}"
        );
    }
    // Zulässig: `required` an jedem Feld, `false`, und zusammen mit `max_chars` an `page_text`.
    for good in [
        json!({ "field": "h1", "required": true }),
        json!({ "field": "title", "required": false }),
        json!({ "field": "page_text", "max_chars": 3000, "required": true }),
    ] {
        let mut v = base.clone();
        v["inputs"][0] = good.clone();
        v["inputs"].as_array_mut().unwrap().truncate(1);
        assert!(format::parse(&v.to_string()).is_ok(), "{good}");
    }
    // `max_chars` bleibt nur für `page_text` zulässig, auch mit `required`.
    let mut v = base.clone();
    v["inputs"][0] = json!({ "field": "title", "required": true, "max_chars": 10 });
    let errors = format::parse(&v.to_string()).unwrap_err();
    assert!(
        errors.iter().any(|e| e.field == "/inputs/0/max_chars"),
        "{errors:?}"
    );
}

// spec: AI-030 [M4]
// Die Objektform bleibt über Export und Import erhalten (AI-031 „Export → Import ergibt eine identische Definition“);
// `required: false` ist gleichbedeutend mit dem bloßen Feldnamen.
#[test]
fn required_survives_export_and_import() {
    let q = title_required();
    let text = export(&q);
    let exported: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        exported["inputs"][0],
        json!({ "field": "title", "required": true })
    );
    assert_eq!(
        exported["inputs"][2],
        json!({ "field": "page_text", "max_chars": 3000 })
    );
    assert_eq!(format::parse(&text).unwrap(), q);
    assert!(q.canonical_json().contains("\"required\":true"));

    let mut v: Value =
        serde_json::from_str(&required_text("title-required.question.json")).unwrap();
    v["inputs"][0] = json!({ "field": "title", "required": false });
    let plain = format::parse(&v.to_string()).unwrap();
    assert!(!plain.is_required(InputField::Title));
    let exported: Value = serde_json::from_str(&export(&plain)).unwrap();
    assert_eq!(exported["inputs"][0], json!("title"));
}

// spec: AI-031 [M4]
// Nachtrag 29.11.2026 zu AI-030 (K4-62): „Hinzufügen oder Entfernen von `required` ist eine Änderung von `inputs` (AI-031,
// Minor-Erhöhung).“
#[test]
fn adding_or_removing_required_is_a_minor_change() {
    let with = title_required();
    let mut without = with.clone();
    without.required_inputs.clear();
    assert_eq!(change_kind(&without, &with), ChangeKind::Content);
    assert_eq!(change_kind(&with, &without), ChangeKind::Content);
    assert_eq!(next_version(&without, &with), Version::new(1, 1, 0));
    assert_eq!(next_version(&with, &without), Version::new(1, 1, 0));
    assert_eq!(change_kind(&with, &with.clone()), ChangeKind::None);
}

// spec: AI-032 [M4]
// Nachtrag 29.11.2026 (K4-62): „bzw. ist ein Pflichtfeld leer“ → `Skipped (empty input)`; „bei mehreren gewählten Feldern
// ohne Pflichtfeld wird gesendet, solange eines einen Wert hat“; ein Pflichtfeld zählt nur, wenn es gewählt ist.
#[test]
fn build_values_skips_only_for_an_empty_required_field() {
    let no_title = item(1, "no-title");
    let complete = item(2, "complete");
    let q = title_required();
    assert_eq!(
        build_values(&q, &no_title.data, None, None, None),
        Err(AiStatus::SkippedEmptyInput)
    );
    let values = build_values(&q, &complete.data, None, None, None).unwrap();
    assert_eq!(
        values.text(InputField::Title),
        Some("Faltbare Trinkflaschen")
    );

    let mut optional = q.clone();
    optional.required_inputs.clear();
    let values = build_values(&optional, &no_title.data, None, None, None).unwrap();
    assert!(values.text(InputField::Title).is_none());
    assert!(values.text(InputField::H1).is_some());

    // Pflichtfeld nicht (mehr) unter den gewählten Feldern: keine Wirkung.
    let mut unselected = q.clone();
    unselected.inputs = vec![InputSpec::field(InputField::H1)];
    assert!(!unselected.is_required(InputField::Title));
    assert!(build_values(&unselected, &no_title.data, None, None, None).is_ok());
}

// spec: AI-054 [M4]
// „Seite ohne Title → `Skipped (empty input)` (kein Request).“ Nachtrag 29.11.2026 (K4-62): Eingaben `title`
// (Pflichtfeld), `h1`, `page_text` – gilt auch, wenn die Seite H1 oder Text hat. Bibliotheksfrage über `bundled()`,
// Version bleibt 1.0.0.
#[tokio::test]
async fn title_matches_content_skips_page_without_title() {
    let q = system("title-matches-content");
    assert_eq!(q.version, Version::new(1, 0, 0));
    assert!(q.is_required(InputField::Title));
    assert_eq!(
        q.inputs.iter().map(|i| i.field).collect::<Vec<_>>(),
        [InputField::Title, InputField::H1, InputField::PageText]
    );
    assert_eq!(q.page_text_max_chars(), Some(3_000));
    let items = [item(1, "no-title"), item(2, "complete")];
    let (statuses, posts) = run_one(&q, &items).await;
    assert_eq!(statuses[&1], "Skipped (empty input)");
    assert_eq!(statuses[&2], "Success");
    assert_eq!(posts, 1, "nur die Seite mit Title wird gefragt");
}

// spec: AI-055 [M4]
// „Seite ohne Meta Description → `Skipped (empty input)`.“ Nachtrag 29.11.2026 (K4-62): Eingaben `meta_description`
// (Pflichtfeld), `title`, `h1`, `page_text` – gilt auch, wenn die Seite Title, H1 oder Text hat.
#[tokio::test]
async fn meta_description_matches_content_skips_page_without_description() {
    let q = system("meta-description-matches-content");
    assert_eq!(q.version, Version::new(1, 0, 0));
    assert!(q.is_required(InputField::MetaDescription));
    assert!(!q.is_required(InputField::Title));
    assert_eq!(
        q.inputs.iter().map(|i| i.field).collect::<Vec<_>>(),
        [
            InputField::MetaDescription,
            InputField::Title,
            InputField::H1,
            InputField::PageText
        ]
    );
    let items = [item(1, "no-description"), item(2, "complete")];
    let (statuses, posts) = run_one(&q, &items).await;
    assert_eq!(statuses[&1], "Skipped (empty input)");
    assert_eq!(statuses[&2], "Success");
    assert_eq!(posts, 1, "nur die Seite mit Meta Description wird gefragt");
}

// spec: AI-030 [M4]
// Von den Systemfragen haben nur AI-054 (`title`), AI-055 (`meta_description`) und seit 1.2 die Bildfrage AI-056 (`image`,
// `alt`) Pflichtfelder (K4-62; Ja des Nutzers vom 22.12.2026, K2-63, Listen in Tests).
#[test]
fn only_the_two_match_questions_have_required_fields() {
    for q in bundled().unwrap() {
        let required: Vec<InputField> = q.required_inputs.iter().copied().collect();
        let want = match q.id.as_str() {
            "title-matches-content" => vec![InputField::Title],
            "meta-description-matches-content" => vec![InputField::MetaDescription],
            "alt-text-describes-image" => vec![InputField::Image, InputField::Alt],
            _ => Vec::new(),
        };
        assert_eq!(required, want, "{}", q.id);
    }
}
