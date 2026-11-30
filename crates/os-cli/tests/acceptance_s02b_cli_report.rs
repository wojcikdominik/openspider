//! Unabhängige Abnahme M4-S02b (Binary `openspider`): `--save-report "AI:AI Crawler Access"` nach einem Crawl der
//! Kommandozeile (06 OUT-194, Nachträge 29.11.2026, K4-79 und K4-88; 08 AI-121, Nachtrag K4-80: in 1.1 wertet nur die
//! App aus).
//!
//! Erwartungen ausschließlich aus der Spec. Fixture: `tests/fixtures/ai/s02b-acceptance/site/` (Host `b-mixed.test`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use common::{read_csv, resolve, site, Env};

const WARNING: &str = "report 'AI:AI Crawler Access' requires the AI crawler access evaluation (AI Search analysis step in the app)";

fn env_on() -> Env {
    let env = Env::new();
    let mut settings = os_model::settings::AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = true;
    settings.save(env.home.path()).unwrap();
    env
}

fn args(site: &os_testsite::TestSite, extra: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = [
        "--crawl",
        "http://b-mixed.test/",
        "--resolve",
        &resolve(site),
        "--set",
        "threads=1",
        "--set",
        "robots.retries=0",
        "--save-report",
        "AI:AI Crawler Access",
        "--output-folder",
        "out",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

// spec: OUT-194 [M4]
// spec: AI-121 [M4]
// acceptance: independent
// K4-88, Kriterium 1 (= K4-79): Kommandozeile, Schalter an, Crawl ohne Auswertung, `--save-report "AI:AI Crawler
// Access"` → Warnung im Wortlaut der Spec, Datei `ai_ai_crawler_access.csv` nur mit Kopfzeile, Exit-Code 0; mit
// `--strict` 4.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_crawl_without_evaluation_warns_and_writes_only_the_header() {
    let site = site("ai/s02b-acceptance/site").await;
    let env = env_on();
    let run = env.run_async(args(&site, &[])).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        run.stderr.contains(WARNING),
        "Warnung im Wortlaut: {}",
        run.dump()
    );
    let file = env.out().join("ai_ai_crawler_access.csv");
    let rows = read_csv(&file);
    assert_eq!(rows.len(), 1, "nur Kopfzeile: {rows:?}");
    assert!(rows[0].iter().any(|h| h == "Token"), "{rows:?}");

    let strict = env_on();
    let run = strict.run_async(args(&site, &["--strict"])).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert!(run.stderr.contains(WARNING), "{}", run.dump());
    assert_eq!(
        read_csv(&strict.out().join("ai_ai_crawler_access.csv")).len(),
        1
    );
}
