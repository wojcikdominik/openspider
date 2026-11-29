//! Report `AI:AI Crawler Access` (08 AI-121) und seine Voraussetzung (06 OUT-194, Nachtrag 29.11.2026, Klärung K4-79;
//! M4-S02b): ohne gespeicherte Auswertung Warnung, Datei nur mit Kopfzeile, kein Abbruch; mit Auswertung ist der Report
//! verfügbar. Crawl der Fixture `tests/fixtures/ai/robots/` (Host `ai-mixed.test`), kein Request an einen KI-Anbieter.

#[path = "reports_common.rs"]
mod common;

use common::{base_config, Table};
use os_analyze::ai_search::access::{self, StoredAccess, REPORT_NAME};
use os_analyze::ai_search::robots::REPORT_COLUMNS;
use os_engine::testing::crawl_fixture_from;
use os_export::catalog::reports::ReportRequirement;
use os_export::reports::prereq::{
    ai_crawler_access_evaluated, ai_crawler_access_warning, availability, requirement_warnings,
};
use os_export::{save_report, Format};

const WARNING: &str = "report 'AI:AI Crawler Access' requires the AI crawler access evaluation (AI Search analysis step in the app)";

fn requires() -> &'static [ReportRequirement] {
    os_export::reports::report_tables()
        .into_iter()
        .find(|e| e.name == REPORT_NAME)
        .expect("Report registriert")
        .requires
}

/// Leere gespeicherte Auswertung (keine Zeile) – genügt als „Auswertung vorhanden“.
fn empty_evaluation() -> StoredAccess {
    StoredAccess {
        schema: access::SCHEMA,
        evaluated_at: "2026-11-29T00:00:00Z".into(),
        default_selection: true,
        tokens: Vec::new(),
        unreachable_policy: "block_host".into(),
        rows: Vec::new(),
    }
}

// spec: OUT-194 [M4]
// Ohne Auswertung: `--save-report "AI:AI Crawler Access"` (derselbe Aufruf wie die Kommandozeile,
// `os_export::save_report`) → Warnung im Wortlaut des Nachtrags, Datei `ai_ai_crawler_access.csv` nur mit der
// Kopfzeile, kein Fehler.
#[tokio::test]
async fn without_evaluation_the_report_warns_and_writes_only_the_header() {
    let cfg = base_config();
    let fx = crawl_fixture_from("ai/robots", "http://ai-mixed.test/", cfg.clone()).await;
    let tmp = tempfile::tempdir().unwrap();
    assert!(!ai_crawler_access_evaluated(&fx.file));
    let r = save_report(&fx.file, &cfg, REPORT_NAME, tmp.path(), Format::Csv)
        .expect("Report trotz fehlender Voraussetzung");
    assert_eq!(r.warnings, vec![WARNING.to_string()]);
    assert_eq!(r.files.len(), 1);
    assert!(r.files[0].path.ends_with("ai_ai_crawler_access.csv"));
    let t = Table::read(&r.files[0].path);
    assert_eq!(t.header, REPORT_COLUMNS);
    assert!(t.rows.is_empty());
    assert_eq!(ai_crawler_access_warning(REPORT_NAME), WARNING);
}

// spec: OUT-194 [M4]
// Voraussetzung an der Crawl-Datei (Menü der App, Exportstapel): ohne Auswertung nicht verfügbar mit der Warnung, mit
// gespeicherter Auswertung verfügbar.
#[tokio::test]
async fn availability_follows_the_stored_evaluation() {
    let cfg = base_config();
    let fx = crawl_fixture_from("ai/robots", "http://ai-mixed.test/", cfg.clone()).await;
    assert_eq!(requires(), [ReportRequirement::AiCrawlerAccessEvaluated]);
    let before = availability(REPORT_NAME, requires(), &fx.file, &cfg);
    assert!(!before.enabled);
    assert_eq!(before.reason.as_deref(), Some(WARNING));
    access::save(fx.file.conn(), &empty_evaluation(), &[]).unwrap();
    assert!(ai_crawler_access_evaluated(&fx.file));
    let after = availability(REPORT_NAME, requires(), &fx.file, &cfg);
    assert!(after.enabled, "{:?}", after.reason);
    // Ohne Datei ist die Voraussetzung nicht prüfbar und meldet nichts (K4-88).
    assert!(requirement_warnings(REPORT_NAME, requires(), &cfg, &[]).is_empty());
    // Andere Reports bleiben unberührt.
    assert!(availability("Redirects:All Redirects", &[], &fx.file, &cfg).enabled);
}

// spec: OUT-194 [M4]
// Nachtrag 29.11.2026 (K4-88): Datei mit gespeicherter Auswertung → `--save-report` (Aufruf der Kommandozeile) schreibt
// die Zeilen ohne Warnung.
#[tokio::test]
async fn with_a_stored_evaluation_the_report_has_rows_and_no_warning() {
    let cfg = base_config();
    let fx = crawl_fixture_from("ai/robots", "http://ai-mixed.test/", cfg.clone()).await;
    let mut stored = empty_evaluation();
    stored.rows.push(access::StoredRow {
        host: "http://ai-mixed.test".into(),
        token: "GPTBot".into(),
        operator: "OpenAI".into(),
        category: os_analyze::ai_search::catalog::Category::Training,
        matched_group: "GPTBot".into(),
        homepage_allowed: false,
        blocked_urls: 3,
        total_urls: 3,
        blocked_pct: "100.00".into(),
        access: "Blocked".into(),
        matched_rule: "Disallow: /".into(),
        matched_rule_line: Some(2),
        note: String::new(),
        note_kind: String::new(),
    });
    access::save(fx.file.conn(), &stored, &[]).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let r = save_report(&fx.file, &cfg, REPORT_NAME, tmp.path(), Format::Csv).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(r.files[0].warnings.is_empty(), "{:?}", r.files[0].warnings);
    let t = Table::read(&r.files[0].path);
    assert_eq!(t.rows.len(), 1);
    assert_eq!(t.rows[0][t.col("Token")], "GPTBot");
    assert_eq!(t.rows[0][t.col("Blocked %")], "100.00");
}
