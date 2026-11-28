//! M4-N01 Teil 3, Auflage F2: Fragen mit Segment-Bereich in der App (08 AI-020, Nachtrag 28.11.2026, N01 E19, mit K4-56
//! (b); AI-030, Nachtrag 28.11.2026; AI-039, Nachtrag 28.11.2026) gegen den ai-mock – Crawl der KI-Fixture-Site mit der
//! KI-Warteschlange der App, Segmentzuordnung durch `os-analyze` (CRAWL-134), danach „KI-Analyse starten“
//! (`ai.decisionsRun`).
//!
//! Der Leser der ausstehenden Segmentbedingungen ([`segment_gate`]) ist hier im Test angemeldet, genau wie ihn der
//! Diff-Vorschlag im Bericht `docs/plan/M4-reports/n01-teil3.md` (Blocker B1) für `os_app::commands::ai_run` vorsieht.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::config::{SegmentCondition, SegmentConfig, SegmentGroup};
use os_model::{CancelToken, CrawlConfig, SegmentOp, SystemClock};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const SEGMENT: &str = "Produkte";
const QUESTION: &str = "page-type-products";

/// Vorgeschlagener Leser für `os_ai::run::job::set_segment_gate` (Bericht, Blocker B1): Namen der Segmente mit
/// ausstehenden Bedingungen nach `os_analyze::segments::pending_conditions` (Pfade `segments.<s>.groups.<g>.…`).
fn segment_gate() -> os_ai::run::job::SegmentGateFn {
    Arc::new(|file, cfg| {
        let pending =
            os_analyze::segments::pending_conditions(file, cfg).map_err(|e| e.to_string())?;
        Ok(pending
            .iter()
            .filter_map(|p| {
                let index: usize = p
                    .strip_prefix("segments.")?
                    .split('.')
                    .next()?
                    .parse()
                    .ok()?;
                cfg.segments.list.get(index).map(|s| s.name.clone())
            })
            .collect())
    })
}

fn deps(app: &App) -> os_engine::EngineDeps {
    let mut d = test_deps();
    d.clock = Arc::new(SystemClock);
    d.owner_kind = "app";
    d.ai_queue = os_app::commands::ai_run::app_queue(app);
    d
}

fn segment_question() -> Value {
    let mut q = page_type();
    q["id"] = json!(QUESTION);
    q["name"] = json!("Page Type Products");
    q["scope"] = json!({ "segment": SEGMENT });
    q
}

fn segment(field: &str, op: SegmentOp, value: &str) -> SegmentConfig {
    SegmentConfig {
        name: SEGMENT.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: field.into(),
                op,
                value: value.into(),
            }],
        }],
    }
}

fn requests_naming(mock: &Mock, id: &str) -> usize {
    let name = id.replace('-', "_");
    mock.log()
        .iter()
        .filter(|r| r.path == DECISIONS && r.body.contains(&name))
        .count()
}

fn counts_of(path: &Path, id: &str) -> std::collections::BTreeMap<String, u64> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), id, "1.0.0").unwrap()
}

fn status_of(path: &Path, address: &str, id: &str) -> Option<String> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let url_id: i64 = f
        .conn()
        .query_row("SELECT id FROM urls WHERE address = ?1", [address], |r| {
            r.get(0)
        })
        .unwrap();
    os_store::ai::answers::get(f.conn(), url_id, id, "1.0.0", "")
        .unwrap()
        .map(|r| r.status)
}

/// Segmentzuordnung wie nach der Crawl-Analyse bzw. dem Speichern der Segmente (CRAWL-134).
fn reassign(path: &Path, cfg: &CrawlConfig) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    os_analyze::segments::reassign(&f, cfg, &CancelToken::new()).unwrap();
    f.checkpoint_and_truncate().unwrap();
}

/// Crawl der Fixture-Site mit der KI-Warteschlange der App; Kopie der Datei, in der App geöffnet.
async fn crawl(app: &App, dir: &Path, cfg: &CrawlConfig) -> PathBuf {
    let fx = crawl_fixture_with("ai/site", "http://ai.test/", cfg.clone(), deps(app)).await;
    let path = dir.join("crawl.ospider");
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    path
}

async fn start_ai_run(app: &App, tasks: &[&str]) -> Value {
    let op = call(
        app,
        "ai.decisionsRun",
        json!({"tasks": tasks, "confirmed": true}),
    )
    .await
    .unwrap();
    let status = wait_op(app, &op).await;
    match status.result.clone() {
        Some(result) => result,
        None => panic!("kein Ergebnis: {status:?}; {:?}", os_ai::run::notes()),
    }
}

// spec: AI-020 [M4]
// spec: AI-030 [M4]
// spec: AI-039 [M4]
// Crawl mit automatischer Ausführung, einer Seitenfrage ohne und einer mit Segment-Bereich (Segment über die Adresse) →
// nach dem Crawl-Ende hat die zweite Frage keinen Eintrag (kein `Skipped (segment)`, kein Request), die erste wie
// bisher; „KI-Analyse starten“ danach → Einträge aller URLs aus G: im Segment gesendet, außerhalb `Skipped (segment)`
// bzw. `Skipped (scope)`. K4-56 (b): Segmentregel auf „/guides/“ geändert, erneut „KI-Analyse starten“ → `/guides/1`
// wird gesendet, ein `Skipped (scope)` derselben Frage bleibt, das Mock-Log zählt nur die neu offenen Einträge.
#[tokio::test]
async fn segment_question_runs_only_after_the_crawl_with_the_assignment_at_start() {
    os_ai::run::job::set_segment_gate(Some(segment_gate()));
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[page_type(), segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[page_type(), segment_question()]);
    cfg.segments.list = vec![segment("Address", SegmentOp::Contains, "/products/")];
    let path = crawl(&app, dir.path(), &cfg).await;

    let c = counts_of(&path, "page-type");
    assert_eq!(
        c.get("Success"),
        Some(&22),
        "{c:?}; {:?}",
        os_ai::run::notes()
    );
    assert_eq!(c.get("Skipped (scope)"), Some(&3));
    assert!(
        counts_of(&path, QUESTION).is_empty(),
        "{:?}",
        counts_of(&path, QUESTION)
    );
    assert_eq!(
        requests_naming(&mock, QUESTION),
        0,
        "kein Request während des Crawls"
    );

    reassign(&path, &cfg);
    open_in(&app, &path);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    let c = counts_of(&path, QUESTION);
    assert_eq!(c.get("Success"), Some(&5), "{c:?}");
    assert_eq!(c.get("Skipped (segment)"), Some(&17), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
    assert_eq!(requests_naming(&mock, QUESTION), 5);
    assert_eq!(
        status_of(&path, "http://ai.test/guides/1", QUESTION).as_deref(),
        Some("Skipped (segment)")
    );
    let scope_before = status_of(&path, "http://ai.test/error", QUESTION);
    assert_eq!(scope_before.as_deref(), Some("Skipped (scope)"));

    // Segmentregel geändert (gespeichert und neu zugeordnet), erneut „KI-Analyse starten“.
    let mut changed = cfg.clone();
    changed.segments.list = vec![segment("Address", SegmentOp::Contains, "/guides/")];
    reassign(&path, &changed);
    open_in(&app, &path);
    let before = requests_naming(&mock, QUESTION);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(
        status_of(&path, "http://ai.test/guides/1", QUESTION).as_deref(),
        Some("Success"),
        "neu bewertet und gesendet"
    );
    assert_eq!(
        requests_naming(&mock, QUESTION) - before,
        3,
        "nur die drei neu offenen Einträge"
    );
    assert_eq!(
        status_of(&path, "http://ai.test/error", QUESTION),
        scope_before
    );
}

// spec: AI-020 [M4]
// Segment mit einer Bedingung auf einen Analysewert (Link Score), Crawl-Analyse noch nicht abgeschlossen: „KI-Analyse
// starten“ → für die Frage mit diesem Segment keine Einträge, kein Request, Meldung mit dem Hinweis; nach
// abgeschlossener Analyse erneut → Einträge aller URLs aus G.
#[tokio::test]
async fn analysis_dependent_segment_waits_for_the_crawl_analysis() {
    os_ai::run::job::set_segment_gate(Some(segment_gate()));
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[segment_question()]);
    cfg.segments.list = vec![segment("Link Score", SegmentOp::GreaterThan, "0")];
    let path = crawl(&app, dir.path(), &cfg).await;
    assert_eq!(mock.decisions(), 0, "kein Request während des Crawls");
    reassign(&path, &cfg);
    {
        let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
        assert!(
            !os_analyze::segments::pending_conditions(&f, &cfg)
                .unwrap()
                .is_empty(),
            "Bedingung auf Link Score steht aus"
        );
    }
    open_in(&app, &path);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert!(
        counts_of(&path, QUESTION).is_empty(),
        "{:?}",
        counts_of(&path, QUESTION)
    );
    assert_eq!(mock.decisions(), 0, "kein Request");
    assert!(
        os_ai::run::notes()
            .iter()
            .any(|n| n.contains(QUESTION) && n.contains(os_ai::run::job::SEGMENT_AFTER_CRAWL_DE)),
        "{:?}",
        os_ai::run::notes()
    );

    // Crawl-Analyse (CRAWL-141) abgeschlossen, Zuordnung neu → Einträge wie üblich.
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let outcome =
            os_analyze::analysis::trigger::run_manual(&f, &cfg, &CancelToken::new(), &|_, _| {})
                .unwrap();
        assert!(outcome.complete, "{:?}", outcome.steps);
        f.checkpoint_and_truncate().unwrap();
    }
    reassign(&path, &cfg);
    open_in(&app, &path);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    let c = counts_of(&path, QUESTION);
    assert_eq!(
        c.values().sum::<u64>(),
        25,
        "ein Eintrag je URL aus G: {c:?}"
    );
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
    let sent = c.get("Success").copied().unwrap_or_default();
    assert!(sent > 0, "im Segment gesendet: {c:?}");
    assert_eq!(requests_naming(&mock, QUESTION) as u64, sent);
}
