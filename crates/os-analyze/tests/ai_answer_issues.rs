//! Issues und Segmente aus KI-Antworten (08 AI-040, AI-041) auf einer synthetischen Crawl-Datei: zehn Seiten, die
//! Systemfragen Soft-404 und Title sowie eine eigene Frage mit Issue-Regel.
#[path = "framework_common.rs"]
mod fixture;

use os_analyze::issues::{Issues, DETECTION_AI};
use os_analyze::{segments, views};
use os_model::config::QuestionThresholds;
use os_model::{
    CrawlConfig, IssuePriority, IssueType, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp,
};
use os_store::CrawlFile;
use serde_json::{json, Value};

const OWN: &str = "own-check";

fn own_question() -> Value {
    json!({"id": OWN, "version": "1.0.0", "name": "Own Check", "type": "predicate", "subject": "page",
           "instructions": "Decide whether the page is complete.", "inputs": ["url"],
           "issues": [{"filter": "False", "type": "Warning", "priority": "Low"}]})
}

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
    cfg.ai.questions = vec![own_question()];
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg
}

fn answer(file: &CrawlFile, url: i64, q: &Value, status: &str, probability: Option<f64>) {
    file.conn()
        .execute(
            "INSERT OR REPLACE INTO ai_answers(url_id, question_id, question_version, answer_json, source, model, status) \
             VALUES(?1, ?2, ?3, ?4, 'decisions-api', 'mock-model', ?5)",
            rusqlite::params![
                url,
                q["id"].as_str().unwrap(),
                q["version"].as_str().unwrap(),
                probability.map(|p| json!({"type": "predicate", "probability": p}).to_string()),
                status
            ],
        )
        .unwrap();
}

/// Zehn Seiten. Title: 1–3 `false`, 4 `false` mit 0,45, 5–7 `true`, 8 Refusal, 9 Fehler, 10 ausstehend.
fn world(dir: &std::path::Path) -> CrawlFile {
    let (_, file) = fixture::create(dir, "issues.ospider", 41);
    let rows: Vec<_> = (1..=10)
        .map(|i| {
            fixture::row(i, &format!("https://site.test/p{i:02}"))
                .int("status_code", 200)
                .text("content_class", "HTML")
                .text("indexability", "Indexable")
        })
        .collect();
    fixture::insert(&file, &rows);
    let title = system("title-matches-content");
    for q in [&title, &system("soft-404"), &own_question()] {
        file.conn()
            .execute(
                "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, ?2, ?3)",
                rusqlite::params![
                    q["id"].as_str().unwrap(),
                    q["version"].as_str().unwrap(),
                    q.to_string()
                ],
            )
            .unwrap();
    }
    for (url, p) in [
        (1, 0.1),
        (2, 0.1),
        (3, 0.2),
        (4, 0.45),
        (5, 0.9),
        (6, 0.9),
        (7, 0.9),
    ] {
        answer(&file, url, &title, "Success", Some(p));
    }
    answer(&file, 8, &title, "Refusal", None);
    answer(&file, 9, &title, "Error: 500 Internal Server Error", None);
    answer(&file, 10, &title, "Pending", None);
    file
}

fn issues(file: &CrawlFile, cfg: &CrawlConfig) -> Vec<os_analyze::issues::IssueRow> {
    let counts = views::filter_counts(file, cfg).unwrap();
    Issues::new(cfg)
        .from_counts(&counts)
        .into_iter()
        .filter(|r| r.tab == "AI Decisions")
        .collect()
}

fn title_issue(file: &CrawlFile, cfg: &CrawlConfig) -> Option<u64> {
    issues(file, cfg)
        .iter()
        .find(|r| r.id == "ai-decisions-title-not-matching-content-ai")
        .map(|r| r.count)
}

// spec: AI-041 [M4]
// Refusal, Fehler und ausstehende Einträge zählen nicht; der Schwellwert des Profils wirkt sofort.
#[test]
fn issues_follow_the_current_threshold_and_ignore_refusals_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    let mut cfg = cfg(&["title-matches-content"]);
    assert_eq!(title_issue(&file, &cfg), Some(4));
    assert_eq!(
        Issues::new(&cfg).detection("ai-decisions-title-not-matching-content-ai"),
        Some(DETECTION_AI)
    );
    cfg.ai.thresholds.insert(
        "title-matches-content".into(),
        QuestionThresholds {
            true_at: Some(0.4),
            ..Default::default()
        },
    );
    assert_eq!(title_issue(&file, &cfg), Some(3));
}

// spec: AI-041 [M4]
// Ohne aktive Frage fehlt das Issue ganz: weder in der Liste noch als Filter mit Zähler 0.
#[test]
fn without_the_active_question_there_is_no_issue() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    let cfg = cfg(&[OWN]);
    assert_eq!(title_issue(&file, &cfg), None);
    let counts = views::filter_counts(&file, &cfg).unwrap();
    assert!(!counts.iter().any(|c| c.filter.ends_with("(AI)")));
    // Auch der Katalog und das Register ohne Konfiguration nennen keinen dieser Einträge.
    assert!(!Issues::new(&cfg).iter().any(|e| e.filter.ends_with("(AI)")));
    for tab in os_analyze::tabs::all() {
        assert!(!tab.filters.iter().any(|f| f.id.ends_with("(AI)")));
    }
}

// spec: AI-041 [M4]
// spec: UI-064 [M4]
#[test]
fn a_rule_of_an_own_question_becomes_an_issue() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    let q = own_question();
    answer(&file, 1, &q, "Success", Some(0.2));
    answer(&file, 2, &q, "Success", Some(0.8));
    let cfg = cfg(&[OWN]);
    let rows = issues(&file, &cfg);
    let row = rows
        .iter()
        .find(|r| r.filter == "Own Check: False")
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert_eq!(
        (row.issue_type, row.priority, row.count),
        (IssueType::Warning, IssuePriority::Low, 1)
    );
    assert_eq!(Issues::new(&cfg).detection(&row.id), Some(DETECTION_AI));
    // Issues ohne KI tragen kein Kennzeichen.
    let plain = Issues::new(&cfg);
    let other = plain
        .iter()
        .find(|e| e.requires.is_empty())
        .expect("Issue ohne Voraussetzung");
    assert_eq!(plain.detection(&other.id), None);
}

fn rule(name: &str, field: &str, value: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: field.into(),
                op: SegmentOp::Equals,
                value: value.into(),
            }],
        }],
    }
}

// spec: AI-040 [M4]
// Regel auf eine KI-Spalte: Zähler gleich dem Filterzähler, vorhandenes Segment behält Vorrang, offene Fragen „ausstehend“,
// neue Antworten ändern die Zuordnung ohne neuen Crawl.
#[test]
fn a_segment_from_an_answer_follows_the_answers() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    let mut cfg = cfg(&["title-matches-content"]);
    let name = "AI Title Matches Content";
    cfg.segments.list = vec![rule(name, name, "true")];
    let a = segments::preview(&file, &cfg, &Default::default()).unwrap();
    let count = views::query_view(
        &file,
        &cfg,
        &views::ViewQuery::new("AI Decisions", "AI Title Matches Content: True"),
    )
    .unwrap()
    .total;
    assert_eq!(a.segments[0].iter().collect::<Vec<_>>(), [5, 6, 7]);
    assert_eq!(a.segments[0].len(), count);
    assert!(!a.pending.is_empty(), "Seite 10 ist nicht beantwortet");

    // Vorrang des vorhandenen Segments am Anfang der Liste.
    cfg.segments
        .list
        .insert(0, rule("Shop", "Address", "https://site.test/p05"));
    let a = segments::preview(&file, &cfg, &Default::default()).unwrap();
    assert_eq!(a.segments[0].iter().collect::<Vec<_>>(), [5]);
    assert_eq!(a.segments[1].iter().collect::<Vec<_>>(), [6, 7]);

    // Neuanalyse: Seite 10 ist jetzt beantwortet, Seite 6 anders.
    let title = system("title-matches-content");
    answer(&file, 10, &title, "Success", Some(0.9));
    answer(&file, 6, &title, "Success", Some(0.1));
    let a = segments::preview(&file, &cfg, &Default::default()).unwrap();
    assert_eq!(a.segments[1].iter().collect::<Vec<_>>(), [7, 10]);
    assert!(a.pending.is_empty(), "{:?}", a.pending);
}
