//! M4-N01 Teil 3, Auflage F2: Fragen mit Segment-Bereich in der App (08 AI-020, Nachtrag 28.11.2026, N01 E19, mit K4-56
//! (b); AI-030, Nachtrag 28.11.2026; AI-039, Nachtrag 28.11.2026) gegen den ai-mock – Crawl der KI-Fixture-Site mit der
//! KI-Warteschlange der App, Segmentzuordnung durch `os-analyze` (CRAWL-134), danach „KI-Analyse starten“
//! (`ai.decisionsRun`).
//!
//! Den Leser der ausstehenden Segmentbedingungen meldet die App selbst an (`os_app::commands::ai_run::ensure_registered`,
//! M4-N01 Teil 4, B1); der Test meldet keinen eigenen an.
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
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[page_type(), segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[page_type(), segment_question()]);
    cfg.segments.list = vec![segment("Address", SegmentOp::Contains, "/products/")];
    let path = crawl(&app, dir.path(), &cfg).await;

    let c = counts_of(&path, "t-page-type");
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
    let notices = result["notices"].as_array().cloned().unwrap_or_default();
    assert_eq!(notices.len(), 1, "{result}");
    assert_eq!(notices[0]["question"], QUESTION, "{result}");
    assert!(
        notices[0]["de"]
            .as_str()
            .is_some_and(|m| m.contains(os_ai::run::job::SEGMENT_AFTER_CRAWL_DE)),
        "{result}"
    );
    assert!(
        notices[0]["en"]
            .as_str()
            .is_some_and(|m| m.contains(os_ai::run::job::SEGMENT_AFTER_CRAWL_EN)),
        "{result}"
    );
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

// spec: AI-020 [M4]
// Entscheidung 28.11.2026: Vor „KI-Analyse starten“ ordnet die App eine veraltete Segmentzuordnung (CRAWL-134) neu zu.
// Crawl mit einer Frage mit Segment-Bereich, danach keine Zuordnung (weder Analyse noch Speichern der Segmente) →
// „KI-Analyse starten“ liest dennoch die aktuelle Zuordnung: im Segment gesendet, außerhalb `Skipped (segment)`.
#[tokio::test]
async fn stale_segment_assignment_is_refreshed_before_the_run() {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[segment_question()]);
    cfg.segments.list = vec![segment("Address", SegmentOp::Contains, "/products/")];
    let path = crawl(&app, dir.path(), &cfg).await;
    {
        let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
        assert_eq!(
            f.get_meta("segments.assignment_fingerprint").unwrap(),
            None,
            "nach dem Crawl noch keine Zuordnung"
        );
    }
    open_in(&app, &path);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    let c = counts_of(&path, QUESTION);
    assert_eq!(c.get("Success"), Some(&5), "{c:?}");
    assert_eq!(c.get("Skipped (segment)"), Some(&17), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
    assert_eq!(requests_naming(&mock, QUESTION), 5);
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert!(
        f.get_meta("segments.assignment_fingerprint")
            .unwrap()
            .is_some(),
        "Zuordnung vor dem Lauf geschrieben"
    );
}

// spec: AI-020 [M4]
// Segment auf einen Analysewert (Link Score): erster Lauf hält die Frage zurück (Analyse ausstehend); nach der
// abgeschlossenen Crawl-Analyse ist die gespeicherte Zuordnung veraltet – „KI-Analyse starten“ ordnet ohne eigenes
// Neuzuordnen neu zu und sendet die URLs des Segments.
#[tokio::test]
async fn assignment_after_the_crawl_analysis_is_refreshed_before_the_run() {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[segment_question()]);
    cfg.segments.list = vec![segment("Link Score", SegmentOp::GreaterThan, "0")];
    let path = crawl(&app, dir.path(), &cfg).await;
    open_in(&app, &path);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(mock.decisions(), 0, "zurückgehalten: {result}");
    assert_eq!(result["notices"][0]["question"], QUESTION, "{result}");
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let outcome =
            os_analyze::analysis::trigger::run_manual(&f, &cfg, &CancelToken::new(), &|_, _| {})
                .unwrap();
        assert!(outcome.complete, "{:?}", outcome.steps);
        f.checkpoint_and_truncate().unwrap();
    }
    open_in(&app, &path);
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(result["notices"], json!([]), "{result}");
    let c = counts_of(&path, QUESTION);
    assert_eq!(c.values().sum::<u64>(), 25, "{c:?}");
    let sent = c.get("Success").copied().unwrap_or_default();
    assert!(sent > 0, "im Segment gesendet: {c:?}");
    assert_eq!(requests_naming(&mock, QUESTION) as u64, sent);
}

fn alt_fits() -> Value {
    question("tests/fixtures/ai/decisions/questions/valid/alt-fits.question.json")
}

// spec: AI-030 [M4]
// spec: AI-020 [M4]
// spec: AI-026
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Seiten- und Bildfrage im Profil: „KI-Analyse starten“ führt beide aus, die Ergebnisse der Bildfrage stehen an den
// Bildern; ein Profil nur mit der Bildfrage läuft ebenso. Ohne bildfähiges Modell `Skipped (no capable model)`, ohne
// Abruf der Website und ohne Request.
#[tokio::test]
async fn image_question_runs_with_a_capable_model_and_is_refused_with_a_reason_otherwise() {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[page_type()]);
    let def = os_ai::decisions::format::parse(&alt_fits().to_string()).unwrap();
    os_app::commands::ai_consent::consent_gate(&app)
        .unwrap()
        .grant(
            os_ai::policy::ConsentKey::new("openai", "decision-vision", def.field_set()),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[page_type(), alt_fits()]);
    cfg.extraction.store_html = true;
    let mut only = CrawlConfig::default();
    with_questions(&mut only, &[alt_fits()]);
    let mut blind = only.clone();
    blind
        .ai
        .tasks
        .entry("decision-vision".into())
        .or_default()
        .model = Some(os_model::config::ModelChoice {
        provider: "openai".into(),
        model: "text-embedding-3-small".into(),
        endpoint: "embeddings".into(),
    });
    for (name, cfg) in [
        ("beide", cfg),
        ("nur Bild", only),
        ("ohne Bildfähigkeit", blind),
    ] {
        let fx = crawl_fixture_with("ai/site", "http://ai.test/", cfg.clone(), test_deps()).await;
        fx.file.checkpoint_and_truncate().unwrap();
        let path = dir.path().join(format!("{}.ospider", name.len()));
        std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
        fx.site.reset_request_log();
        let before = requests_naming(&mock, "alt-fits");
        open_in(&app, &path);
        let result = start_ai_run(&app, &[]).await;
        assert_eq!(result["end"], "Completed", "{name}: {result}");
        let c = counts_of(&path, "alt-fits");
        let sent = requests_naming(&mock, "alt-fits") - before;
        if name == "ohne Bildfähigkeit" {
            assert_eq!(c.get("Skipped (no capable model)"), Some(&5), "{c:?}");
            assert_eq!((sent, fx.site.total_requests()), (0, 0));
            continue;
        }
        // Vier Bilder ab 10 px (auch das ohne Alt-Attribut: `alt` ist hier kein Pflichtfeld), Zählpixel und SVG.
        assert_eq!(c.get("Success"), Some(&4), "{name}: {c:?}");
        assert_eq!(c.get("Skipped (image too small)"), Some(&1), "{c:?}");
        assert_eq!(c.get("Skipped (unsupported format)"), Some(&1), "{c:?}");
        assert_eq!(sent, 4, "{name}");
        assert_eq!(
            counts_of(&path, "t-page-type").contains_key("Success"),
            name == "beide"
        );
        let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
        let pages: i64 = f
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM ai_answers a JOIN urls u ON u.id = a.url_id \
                 WHERE a.question_id = 'alt-fits' AND u.url NOT LIKE '%/images/%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pages, 0, "Einträge an der Bild-URL");
    }
}

/// Summe `items` aller Zeilen des Voranschlags (`ai.costEstimate`, AI-012).
fn estimate_items(view: &Value) -> u64 {
    view["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .map(|r| r["items"].as_u64().unwrap_or(0))
        .sum()
}

// spec: AI-012 [M4]
// spec: AI-020 [M4]
// M4-N01 Teil 5, Befund A1: Erster Lauf nach dem Crawl, die Frage mit Segment-Bereich hat noch keine Einträge und die
// Datei noch keine Segmentzuordnung. `ai.costEstimate` zählt die Einträge, die der Lauf sendet (dieselbe Zuordnung,
// Nachtrag 28.11.2026 (b), (c) 5): 5 Produktseiten; der Voranschlag sendet nichts; der Lauf danach sendet genau 5.
#[tokio::test]
async fn estimate_counts_segment_entries_of_the_first_run_after_the_crawl() {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[segment_question()]);
    cfg.segments.list = vec![segment("Address", SegmentOp::Contains, "/products/")];
    let path = crawl(&app, dir.path(), &cfg).await;
    assert!(
        counts_of(&path, QUESTION).is_empty(),
        "Vorbedingung: keine Einträge nach dem Crawl"
    );
    open_in(&app, &path);

    let estimate = call(&app, "ai.costEstimate", json!({ "tasks": [QUESTION] }))
        .await
        .unwrap();
    assert_eq!(estimate_items(&estimate), 5, "{estimate}");
    assert_eq!(
        requests_naming(&mock, QUESTION),
        0,
        "Voranschlag sendet nichts"
    );

    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(requests_naming(&mock, QUESTION), 5);
    assert_eq!(
        estimate_items(&estimate),
        requests_naming(&mock, QUESTION) as u64,
        "Voranschlag und Lauf zählen dieselben Einträge"
    );
    let c = counts_of(&path, QUESTION);
    assert_eq!(c.get("Success"), Some(&5), "{c:?}");
    assert_eq!(c.get("Skipped (segment)"), Some(&17), "{c:?}");
}

// spec: AI-012 [M4]
// spec: AI-020 [M4]
// M4-N01 Teil 5, Befunde A1 und B1: Segment auf einen Analysewert (Link Score), Crawl-Analyse nicht abgeschlossen. Der
// Voranschlag folgt der Ausnahme des Laufs (0 Einträge für die Frage, keine Zeile geschrieben); der Lauf meldet die
// Frage in `notices` mit `question` = Frage und `de`/`en` = wörtlich dem Hinweis (ohne Frage-ID); die Diagnosezeile
// der KI-Warteschlange nennt die Frage weiter.
#[tokio::test]
async fn estimate_and_notice_follow_the_pending_conditions_exception() {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[segment_question()]);
    cfg.segments.list = vec![segment("Link Score", SegmentOp::GreaterThan, "0")];
    let path = crawl(&app, dir.path(), &cfg).await;
    open_in(&app, &path);

    let estimate = call(&app, "ai.costEstimate", json!({ "tasks": [QUESTION] }))
        .await
        .unwrap();
    assert_eq!(estimate_items(&estimate), 0, "{estimate}");
    assert!(
        counts_of(&path, QUESTION).is_empty(),
        "Voranschlag schreibt für die zurückgehaltene Frage nichts: {:?}",
        counts_of(&path, QUESTION)
    );

    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(mock.decisions(), 0, "kein Request");
    assert_eq!(
        result["notices"],
        json!([{
            "question": QUESTION,
            "de": os_ai::run::job::SEGMENT_AFTER_CRAWL_DE,
            "en": os_ai::run::job::SEGMENT_AFTER_CRAWL_EN,
        }]),
        "{result}"
    );
    assert!(
        os_ai::run::notes()
            .iter()
            .any(|n| n.contains(QUESTION) && n.contains(os_ai::run::job::SEGMENT_AFTER_CRAWL_DE)),
        "{:?}",
        os_ai::run::notes()
    );
}

// spec: AI-012 [M4]
// spec: AI-020 [M4]
// M4-N01 Teil 5b: Zustand direkt nach einer Regeländerung per `config.set`, bevor die Live-Zuordnung läuft – die
// Konfiguration der Datei hat die neue Regel („/guides/“), Zuordnung und `segments.definitions` noch die alte
// („/products/“). Voranschlag und Lauf verwenden die zum Aufruf gültige Regel: 3 Einträge, 3 Requests an `/guides/`;
// die Regel der Datei bleibt die neue.
#[tokio::test]
async fn estimate_and_run_use_the_rule_valid_at_the_call() {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, &[segment_question()]);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, &[segment_question()]);
    cfg.segments.list = vec![segment("Address", SegmentOp::Contains, "/products/")];
    let path = crawl(&app, dir.path(), &cfg).await;
    reassign(&path, &cfg);
    let mut changed = cfg.clone();
    changed.segments.list = vec![segment("Address", SegmentOp::Contains, "/guides/")];
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.set_config(&changed).unwrap();
        assert_eq!(
            os_analyze::segments::saved_config(&f).unwrap().segments,
            cfg.segments,
            "Vorbedingung: Zuordnung mit der alten Regel"
        );
        f.checkpoint_and_truncate().unwrap();
    }
    open_in(&app, &path);

    let estimate = call(&app, "ai.costEstimate", json!({ "tasks": [QUESTION] }))
        .await
        .unwrap();
    let result = start_ai_run(&app, &[QUESTION]).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(requests_naming(&mock, QUESTION), 3, "{result}");
    assert_eq!(estimate_items(&estimate), 3, "{estimate}");
    assert_eq!(
        status_of(&path, "http://ai.test/guides/1", QUESTION).as_deref(),
        Some("Success")
    );
    assert_eq!(
        status_of(&path, "http://ai.test/products/1", QUESTION).as_deref(),
        Some("Skipped (segment)")
    );
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(
        f.config().unwrap().segments,
        changed.segments,
        "Regel der Datei bleibt die neue"
    );
}
