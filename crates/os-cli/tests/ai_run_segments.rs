//! M4-N01 Teil 3, Auflage F2 Punkt (4): CLI-Crawl mit einer aktiven Frage mit Segment-Bereich (08 AI-020, Nachtrag
//! 28.11.2026, N01 E19, „CLI in 1.1“). Die CLI hat in 1.1 keinen KI-Lauf nach dem Crawl: stderr enthält eine Warnzeile,
//! die Frage hat keine Einträge, Exit-Code und Exporte sind wie ohne die Frage. Kein KI-Request (die Frage ohne
//! Segment-Bereich fehlt in diesem Test absichtlich; ohne aktive Fragen außerhalb des Segments braucht der Lauf keinen
//! Anbieter).
mod common;

use std::path::{Path, PathBuf};

use common::{resolve, site, Env, Run};
use os_model::config::{SegmentCondition, SegmentConfig, SegmentGroup};
use os_model::{CrawlConfig, SegmentOp};
use serde_json::{json, Value};

const QUESTION: &str = "page-type-products";

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn segment_question() -> Value {
    let mut q: Value = serde_json::from_str(
        &std::fs::read_to_string(repo(
            "tests/fixtures/ai/decisions/questions/valid/page-type.question.json",
        ))
        .unwrap(),
    )
    .unwrap();
    q["id"] = json!(QUESTION);
    q["name"] = json!("Page Type Products");
    q["scope"] = json!({"segment": "Produkte"});
    q
}

/// Test-Home mit Schalter „KI (Vorschau)“ an; Profil mit der Frage (`with_question`) bzw. ohne.
fn profile(env: &Env, with_question: bool) -> PathBuf {
    let mut settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    settings.ai_app.preview_enabled = true;
    settings.save(env.home.path()).unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.segments.list = vec![SegmentConfig {
        name: "Produkte".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "/products/".into(),
            }],
        }],
    }];
    if with_question {
        cfg.ai.enabled = true;
        cfg.ai.questions = vec![segment_question()];
        cfg.ai.active_questions = vec![QUESTION.into()];
    }
    let path = env.work.path().join("ai.osconfig");
    std::fs::write(&path, cfg.to_osconfig_string().unwrap()).unwrap();
    path
}

fn args(env: &Env, site: &os_testsite::TestSite, profile: &Path) -> Vec<String> {
    vec![
        "--crawl".into(),
        "http://ai.test/".into(),
        "--resolve".into(),
        resolve(site),
        "--config".into(),
        profile.display().to_string(),
        "--output-folder".into(),
        env.out().display().to_string(),
        "--export-tabs".into(),
        "Internal:All".into(),
    ]
}

fn rows_of(path: &Path) -> i64 {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    f.conn()
        .query_row(
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = ?1",
            [QUESTION],
            |r| r.get(0),
        )
        .unwrap()
}

fn exported(env: &Env) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(env.out())
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Zeilen je CSV-Export (sortiert); andere Formate zählen nur als Datei.
fn csv_rows(env: &Env) -> Vec<usize> {
    let mut rows: Vec<usize> = std::fs::read_dir(env.out())
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "csv"))
                .map(|p| common::read_csv(&p).len())
                .collect()
        })
        .unwrap_or_default();
    rows.sort_unstable();
    rows
}

fn warning_lines(run: &Run) -> Vec<&str> {
    run.stderr
        .lines()
        // Die Zeile selbst; das Protokoll (`os_cli::task`) wiederholt sie mit Zeitstempel.
        .filter(|l| {
            l.starts_with("Warnung: ") && l.contains("Segment-Bereich") && l.contains(QUESTION)
        })
        .collect()
}

// spec: AI-020 [M4]
// CLI-Crawl mit einer aktiven Frage mit Segment-Bereich → stderr enthält die Warnzeile (genau eine), die Frage hat
// keine Einträge, Exit-Code und Exporte wie ohne die Frage.
#[tokio::test]
async fn cli_warns_and_leaves_segment_questions_without_entries() {
    let site = site("ai/site").await;

    let with = Env::new();
    let profile_with = profile(&with, true);
    let run_with = with.run_async(args(&with, &site, &profile_with)).await;
    assert_eq!(run_with.code, 0, "{}", run_with.dump());
    let lines = warning_lines(&run_with);
    assert_eq!(lines.len(), 1, "{}", run_with.dump());
    assert!(lines[0].starts_with("Warnung: "), "{}", lines[0]);
    assert!(lines[0].contains("CLI"), "{}", lines[0]);
    let files = with.crawl_files();
    assert_eq!(files.len(), 1);
    assert_eq!(rows_of(&files[0]), 0, "keine Einträge für die Frage");

    let without = Env::new();
    let profile_without = profile(&without, false);
    let run_without = without
        .run_async(args(&without, &site, &profile_without))
        .await;
    assert_eq!(run_without.code, run_with.code, "{}", run_without.dump());
    assert!(warning_lines(&run_without).is_empty());
    assert!(!exported(&with).is_empty(), "Export liegt vor");
    assert_eq!(
        exported(&with).len(),
        exported(&without).len(),
        "gleich viele Exportdateien: {:?} / {:?}",
        exported(&with),
        exported(&without)
    );
    assert_eq!(csv_rows(&with), csv_rows(&without), "dieselben Zeilen");
}
