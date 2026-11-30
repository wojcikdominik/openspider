//! `--save-report "AI:AI Crawler Access"` auf der Kommandozeile (06 OUT-194, Nachtrag 29.11.2026, Klärungen K4-79 und
//! K4-88; M4-S02b) mit Schalter „KI (Vorschau)“ an: ohne gespeicherte Auswertung nach AI-121 Warnung, Datei nur mit
//! Kopfzeile, Exit-Code 0 (4 mit `--strict`); eine ausgewertete Crawl-Datei über `--load-crawl` → Zeilen ohne Warnung,
//! Exit-Code 0 auch mit `--strict`.
//!
//! Fixture `tests/fixtures/ai/robots/` (Host `ai-mixed.test`), lokale Testsite, kein KI-Anbieter. Die CLI wertet in 1.1
//! nicht aus; die Auswertung der zweiten Datei entsteht im Test mit denselben Bausteinen wie in der App
//! (`os_analyze::ai_search::robots::access_report` mit dem robots.txt-Parser des Crawls, `access::save`).
mod common;

use std::path::{Path, PathBuf};

use common::{read_csv, resolve, site, Env};
use os_analyze::ai_search::access::{self, StoredAccess, REPORT_NAME};
use os_analyze::ai_search::catalog::Catalog;
use os_analyze::ai_search::robots::{
    access_report, selected_entries, AccessOptions, GroupMatch, RobotsRules, RuleHit,
    REPORT_COLUMNS,
};
use os_store::{CrawlFile, OpenMode};

const WARNING: &str = "report 'AI:AI Crawler Access' requires the AI crawler access evaluation (AI Search analysis step in the app)";
const FILE: &str = "ai_ai_crawler_access.csv";

/// Umgebung mit Schalter „KI (Vorschau)“ an.
fn env_on() -> Env {
    let env = Env::new();
    let mut s = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    s.ai_app.preview_enabled = true;
    s.save(env.home.path()).unwrap();
    env
}

fn crawl_args(site: &os_testsite::TestSite, extra: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = [
        "--crawl",
        "http://ai-mixed.test/",
        "--resolve",
        &resolve(site),
        "--set",
        "threads=1",
        "--set",
        "robots.retries=0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

fn report_args(env: &Env, source: Vec<String>, extra: &[&str]) -> Vec<String> {
    let mut v = source;
    v.extend(
        [
            "--save-report",
            REPORT_NAME,
            "--output-folder",
            &env.out().to_string_lossy(),
            "--overwrite",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

/// Adapter des robots.txt-Parsers des Crawls (wie `os-app` `CrawlRobots`).
struct Parsed(os_fetch::robots::RobotsTxt);

impl RobotsRules for Parsed {
    fn group_match(&self, token: &str) -> GroupMatch {
        match self.0.group_for(token) {
            Some("*") => GroupMatch::Wildcard,
            Some(_) => GroupMatch::Specific,
            None => GroupMatch::None,
        }
    }

    fn evaluate(&self, token: &str, path_and_query: &str) -> Option<RuleHit> {
        self.0.evaluate(token, path_and_query).map(|m| RuleHit {
            allowed: m.allowed,
            line_no: m.line_no,
            rule: m.line,
        })
    }
}

fn parse(body: &str) -> Box<dyn RobotsRules> {
    Box::new(Parsed(os_fetch::robots::parse(body)))
}

/// Wertet die Crawl-Datei nach AI-121 aus (Standardauswahl) und speichert das Ergebnis; Rückgabe Anzahl Zeilen.
fn evaluate(path: &Path) -> usize {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let cfg = file.config().unwrap();
    let opts = AccessOptions::from_config(&cfg);
    let tokens: Vec<String> = selected_entries(Catalog::builtin(), &opts.tokens)
        .into_iter()
        .map(|e| e.token.clone())
        .collect();
    let report = access_report(&file, Catalog::builtin(), &parse, &opts).unwrap();
    let stored = StoredAccess::from_report(
        &report,
        tokens,
        true,
        opts.unreachable_policy,
        "2026-11-29T00:00:00Z".into(),
    );
    access::save(file.conn(), &stored, &report.urls).unwrap();
    stored.rows.len()
}

fn only_crawl(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

// spec: OUT-194 [M4]
// Ohne Auswertung: Warnung, `ai_ai_crawler_access.csv` nur mit Kopfzeile, Exit-Code 0; mit `--strict` 4.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_evaluation_the_cli_warns_and_writes_only_the_header() {
    let site = site("ai/robots").await;
    let env = env_on();
    let run = env
        .run_async(report_args(&env, crawl_args(&site, &[]), &[]))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(run.stderr.contains(WARNING), "{}", run.dump());
    let rows = read_csv(&env.out().join(FILE));
    assert_eq!(rows.len(), 1, "nur Kopfzeile: {rows:?}");
    assert_eq!(rows[0], REPORT_COLUMNS);

    let path = only_crawl(&env);
    let load = vec![
        "--load-crawl".to_string(),
        path.to_string_lossy().into_owned(),
    ];
    let strict = env.run_async(report_args(&env, load, &["--strict"])).await;
    assert_eq!(strict.code, 4, "{}", strict.dump());
    assert!(strict.stderr.contains(WARNING), "{}", strict.dump());
    assert_eq!(read_csv(&env.out().join(FILE)).len(), 1);
}

// spec: OUT-194 [M4]
// Nachtrag 29.11.2026 (K4-88): Eine ausgewertete Crawl-Datei über `--load-crawl` → Zeilen, keine Warnung, Exit-Code 0
// auch mit `--strict`; kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_evaluated_crawl_file_exports_rows_without_warning() {
    let site = site("ai/robots").await;
    let env = env_on();
    let run = env.run_async(crawl_args(&site, &[])).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let path = only_crawl(&env);
    let expected = evaluate(&path);
    assert!(expected > 0);
    let before = site.total_requests();
    let load = vec![
        "--load-crawl".to_string(),
        path.to_string_lossy().into_owned(),
    ];
    let run = env.run_async(report_args(&env, load, &["--strict"])).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(!run.stderr.contains("requires"), "{}", run.dump());
    assert_eq!(site.total_requests(), before, "kein Request");
    let rows = read_csv(&env.out().join(FILE));
    assert_eq!(rows[0], REPORT_COLUMNS);
    assert_eq!(rows.len(), 1 + expected);
    let token = rows[0].iter().position(|c| c == "Token").unwrap();
    let access_col = rows[0].iter().position(|c| c == "Access").unwrap();
    let gpt = rows.iter().find(|r| r[token] == "GPTBot").unwrap();
    assert_eq!(gpt[access_col], "Blocked");
}
