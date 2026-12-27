//! M4-D03, zweite Etappe: Die Issues aus AI-041 zu den mitgelieferten Fragen AI-052, AI-057 und AI-058 auf einer
//! synthetischen Crawl-Datei mit fünf Seiten und gespeicherten Antworten.
#[path = "framework_common.rs"]
mod fixture;

use os_analyze::issues::Issues;
use os_analyze::views;
use os_model::CrawlConfig;
use os_store::CrawlFile;
use serde_json::{json, Value};

const QUALITY: &str = "content-quality";
const YMYL: &str = "ymyl";
const HTML_LANG: &str = "language-matches-html-lang";
const HREFLANG: &str = "language-matches-hreflang";

fn system(id: &str) -> Value {
    let path = format!(
        "{}/../../resources/ai/questions/library/{id}.question.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn cfg(active: &[&str]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg
}

fn world(dir: &std::path::Path) -> CrawlFile {
    let (_, file) = fixture::create(dir, "library-issues.ospider", 43);
    let rows: Vec<_> = (1..=5)
        .map(|i| {
            fixture::row(i, &format!("https://site.test/p{i}"))
                .int("status_code", 200)
                .text("content_class", "HTML")
                .text("indexability", "Indexable")
        })
        .collect();
    fixture::insert(&file, &rows);
    for id in [QUALITY, YMYL, HTML_LANG, HREFLANG] {
        file.conn()
            .execute(
                "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', ?2)",
                rusqlite::params![id, system(id).to_string()],
            )
            .unwrap();
    }
    file
}

/// Antwort einer Seite; `code` = eingesetzter Sprachcode einer Vorlage.
fn answer(file: &CrawlFile, url: i64, id: &str, code: &str, source: &str, value: Option<Value>) {
    let (hash, params, status) = match (code, &value) {
        ("", None) => (String::new(), "{}".into(), "Skipped (no declared language)"),
        ("", Some(_)) => (String::new(), "{}".to_string(), "Success"),
        _ => (
            format!("hash-{code}"),
            json!({ "code": code }).to_string(),
            "Success",
        ),
    };
    file.conn()
        .execute(
            "INSERT INTO ai_answers(url_id, question_id, question_version, params_hash, params_json, answer_json, source, status) \
             VALUES(?1, ?2, '1.0.0', ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![url, id, hash, params, value.map(|v| v.to_string()), source, status],
        )
        .unwrap();
}

fn predicate(p: f64) -> Option<Value> {
    Some(json!({"type": "predicate", "probability": p}))
}

fn quality(file: &CrawlFile) {
    for (url, score) in [(1, 0.25), (2, 1.2), (3, 1.5), (4, 2.4)] {
        let value =
            json!({"type": "score", "score": score, "confidence": 0.8, "probabilities": []});
        answer(file, url, QUALITY, "", "decisions-api", Some(value));
    }
}

/// Zähler des Issues `filter`; `None`, wenn es das Issue nicht gibt.
fn issue(file: &CrawlFile, cfg: &CrawlConfig, filter: &str) -> Option<u64> {
    let counts = views::filter_counts(file, cfg).unwrap();
    Issues::new(cfg)
        .from_counts(&counts)
        .into_iter()
        .find(|r| r.tab == "AI Decisions" && r.filter == filter)
        .map(|r| r.count)
}

// spec: AI-041
// spec: AI-057
// `false` einer der beiden Sprachfragen genügt, jede Seite zählt einmal; lokal bestätigte und übersprungene nicht.
#[test]
fn language_mismatch_counts_pages_of_both_language_questions_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    answer(&file, 1, HTML_LANG, "de", "decisions-api", predicate(0.03));
    answer(&file, 1, HREFLANG, "de", "decisions-api", predicate(0.05));
    answer(&file, 2, HTML_LANG, "de", "local-detector", predicate(1.0));
    answer(&file, 2, HREFLANG, "fr", "decisions-api", predicate(0.04));
    answer(&file, 3, HTML_LANG, "en", "local-detector", predicate(1.0));
    answer(&file, 4, HTML_LANG, "", "", None);
    let name = "Language Mismatch (AI)";
    assert_eq!(issue(&file, &cfg(&[HTML_LANG, HREFLANG]), name), Some(2));
    assert_eq!(issue(&file, &cfg(&[HTML_LANG]), name), Some(1));
    assert_eq!(issue(&file, &cfg(&[YMYL]), name), None);
}

// spec: AI-041
// spec: AI-052
// Schwellwert der mitgelieferten Frage: unter 1,5 (1,5 selbst nicht); gleich dem Filter `Below Threshold`.
#[test]
fn low_content_quality_uses_the_threshold_of_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    quality(&file);
    let cfg = cfg(&[QUALITY]);
    assert_eq!(issue(&file, &cfg, "Low Content Quality (AI)"), Some(2));
    let view = views::ViewQuery::new("AI Decisions", "AI Content Quality: Below Threshold");
    assert_eq!(views::query_view(&file, &cfg, &view).unwrap().total, 2);
}

// spec: AI-041
// spec: AI-058
// Nur YMYL-Seiten mit niedriger Qualität; ohne aktive Frage AI-052 gibt es das Issue nicht.
#[test]
fn ymyl_with_low_quality_needs_both_questions() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    quality(&file);
    for (url, p) in [(1, 0.05), (2, 0.95), (4, 0.95), (5, 0.95)] {
        answer(&file, url, YMYL, "", "decisions-api", predicate(p));
    }
    let name = "YMYL With Low Content Quality (AI)";
    assert_eq!(issue(&file, &cfg(&[YMYL, QUALITY]), name), Some(1));
    assert_eq!(issue(&file, &cfg(&[YMYL]), name), None);
}
