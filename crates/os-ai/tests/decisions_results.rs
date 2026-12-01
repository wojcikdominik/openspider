//! M4-D02a: Lesefunktion der Schwellwerte je Frage (08 AI-037 „Teil von Profil und Crawl-Datei“, Klärung K4-72) gegen die
//! Fixture-Fragen `tests/fixtures/ai/decisions/questions/valid/` und die mitgelieferte Bibliothek.
use os_ai::decisions::results::{
    for_question, resolve, true_at, Thresholds, DEFAULT_LOW_CONFIDENCE_BELOW, DEFAULT_TRUE_AT,
};
use os_model::config::QuestionThresholds;
use os_model::CrawlConfig;
use serde_json::Value;

fn fixture(rel: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn cfg_with(questions: Vec<Value>, active: &[&str]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = questions;
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg
}

// spec: AI-037 [M4]
// Profilfrage (Fixture `page-type`, umbenannt): `thresholds.low_confidence_below` der Definition gilt; ein Profileintrag in
// `ai.thresholds` geht vor; ohne Angabe gelten die Standardwerte.
#[test]
fn profile_question_reads_definition_then_profile_entry() {
    let mut q = fixture("tests/fixtures/ai/decisions/questions/valid/page-type.question.json");
    q["id"] = Value::from("t-page-type");
    q["thresholds"] = serde_json::json!({"low_confidence_below": 0.45});
    let mut cfg = cfg_with(vec![q], &["t-page-type"]);
    let t = for_question(&cfg, "t-page-type");
    assert_eq!(t.low_confidence_below, 0.45);
    assert_eq!(t.true_at, DEFAULT_TRUE_AT);
    cfg.ai.thresholds.insert(
        "t-page-type".into(),
        QuestionThresholds {
            low_confidence_below: Some(0.7),
            ..Default::default()
        },
    );
    assert_eq!(for_question(&cfg, "t-page-type").low_confidence_below, 0.7);
    cfg.ai.active_questions.clear();
    assert_eq!(
        for_question(&cfg, "t-page-type").low_confidence_below,
        0.7,
        "nicht aktiv: Profileintrag und Standard"
    );
    cfg.ai.thresholds.clear();
    assert_eq!(
        for_question(&cfg, "t-page-type").low_confidence_below,
        DEFAULT_LOW_CONFIDENCE_BELOW
    );
}

// spec: AI-037 [M4]
// Systemfrage (Bibliothek, nicht im Profil; AI-031 Nachtrag 29.11.2026): `true_at` nur über `ai.thresholds`; ein
// Profileintrag in `ai.questions` mit derselben `id` wird nicht verwendet (K4-63).
#[test]
fn system_question_thresholds_come_only_from_the_profile_entry() {
    let mut shadow = fixture("resources/ai/questions/library/title-matches-content.question.json");
    shadow["thresholds"] = serde_json::json!({"true_at": 0.9});
    let mut cfg = cfg_with(vec![shadow], &["title-matches-content"]);
    assert_eq!(true_at(&cfg, "title-matches-content"), DEFAULT_TRUE_AT);
    cfg.ai.thresholds.insert(
        "title-matches-content".into(),
        QuestionThresholds {
            true_at: Some(0.05),
            uncertain: Some([0.01, 0.1]),
            ..Default::default()
        },
    );
    let t = for_question(&cfg, "title-matches-content");
    assert_eq!(t.true_at, 0.05);
    assert!(t.is_true(0.08), "0,08 ist bei true_at 0,05 true");
    assert!(t.is_uncertain(0.08));
    assert_eq!(
        resolve(None, None),
        Thresholds::default(),
        "Standardwerte AI-037"
    );
}
