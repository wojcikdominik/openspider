//! Unabhängige Abnahme M4-N01 (CLI): Warnzeile für Fragen mit Segment-Bereich (08 AI-020, Nachtrag 28.11.2026, N01 E19,
//! „CLI in 1.1“, Kriterium „CLI-Crawl mit einer aktiven Frage mit Segment-Bereich → stderr enthält die Warnzeile, die
//! Frage hat keine Einträge, Exit-Code und Exporte wie ohne die Frage“, und bestätigte Auslegung (c) 7: nur mit Schalter
//! „KI (Vorschau)“, `--quiet` unterdrückt sie).
//!
//! Das Binary `openspider` läuft als eigener Prozess gegen den ai-mock; Einstellungen, Einwilligung und Standardprofil
//! liegen in `OPENSPIDER_HOME`, der Testschlüssel kommt aus `OPENSPIDER_AI_KEY_OPENAI` (AI-009).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{Env, Run};
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{fixtures_root, SiteOptions, TestSite};
use serde_json::{json, Value};

const TEST_KEY: &str = "sk-TEST-N01-cli-0000000000";
const PLAIN: &str = "n01-cli-plain";
const SEGMENT: &str = "n01-cli-seg";
/// Text der Warnzeile (Auslegung (c) 7) bis zur Liste der Kennungen.
const WARNING: &str =
    "Warnung: Fragen mit Segment-Bereich laufen in der CLI in dieser Version nicht und bleiben ohne Einträge:";

fn question(id: &str, segment: Option<&str>) -> Value {
    let mut q = json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("N01 {id}"),
        "type": "predicate",
        "instructions": "Abnahmefrage N01 (CLI): trifft die Aussage auf die Seite zu?",
        "subject": "page",
        "inputs": ["url", "title"],
    });
    if let Some(s) = segment {
        q["scope"] = json!({ "segment": s });
    }
    q
}

async fn ai_site() -> TestSite {
    TestSite::start_dir_with(
        fixtures_root().join("ai").join("site"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

/// Einstellungen (Schalter `preview`), Einwilligung und Standardprofil mit den Fragen `questions`.
fn prepare(env: &Env, server: &MockServer, site: &TestSite, preview: bool, questions: &[Value]) {
    let dir = env.home.path();
    let mut s = AppSettings::load(dir).unwrap_or_default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = preview;
    s.ai_app.confirmation_threshold = MicroUsd(1_000_000);
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            base_url: Some(format!("{}/v1", server.base_url("openai"))),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    s.save(dir).unwrap();
    let gate =
        ConsentGate::with_store(Arc::new(FileConsentStore::new(dir.join(CONSENT_FILE)))).unwrap();
    gate.grant(
        ConsentKey::new(
            "openai",
            "decision",
            FieldSet::from_ids(["url", "title"]).unwrap(),
        ),
        1,
        None,
    )
    .unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.analysis.auto_at_end = false;
    cfg.speed.threads = 1;
    cfg.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
    cfg.ai.enabled = true;
    cfg.ai.questions = questions.to_vec();
    cfg.ai.active_questions = questions
        .iter()
        .map(|q| q["id"].as_str().unwrap().to_string())
        .collect();
    let mut v = serde_json::to_value(&cfg).unwrap();
    v["segments"] = json!({ "list": [{
        "name": "Produkte",
        "color": "#3366cc",
        "groups": [{ "conditions": [{ "field": "Address", "op": "contains", "value": "/products/" }] }],
    }] });
    let cfg: CrawlConfig = serde_json::from_value(v).unwrap();
    cfg.save_default(dir).unwrap();
}

async fn crawl(env: &Env, extra: &[&str]) -> Run {
    let mut cmd = env.command();
    cmd.env("OPENSPIDER_AI_KEY_OPENAI", TEST_KEY)
        .args(["--crawl", "http://ai.test/"])
        .args(extra);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
        .await
        .unwrap()
}

fn only_file(env: &Env) -> std::path::PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

fn rows(path: &Path, question: &str) -> i64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = ?1",
            [question],
            |r| r.get(0),
        )
        .unwrap()
}

fn warning_lines(run: &Run) -> Vec<&str> {
    run.stderr
        .lines()
        .filter(|l| l.contains("Segment-Bereich"))
        .collect()
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_cli_crawl_warns_about_segment_questions_and_leaves_them_without_entries() {
    let mock = AiMock::fixtures().unwrap();
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let site = ai_site().await;

    // Referenz: derselbe Crawl ohne die Frage mit Segment-Bereich.
    let reference = Env::new();
    prepare(&reference, &server, &site, true, &[question(PLAIN, None)]);
    let without = crawl(&reference, &[]).await;
    assert!(
        warning_lines(&without).is_empty(),
        "ohne Segment-Frage keine Warnzeile: {}",
        without.dump()
    );

    let env = Env::new();
    prepare(
        &env,
        &server,
        &site,
        true,
        &[question(PLAIN, None), question(SEGMENT, Some("Produkte"))],
    );
    let run = crawl(&env, &[]).await;
    let lines = warning_lines(&run);
    assert!(
        lines
            .iter()
            .any(|l| l.contains(WARNING) && l.contains(SEGMENT) && !l.contains(PLAIN)),
        "stderr enthält die Warnzeile mit der Kennung: {}",
        run.dump()
    );
    assert_eq!(run.code, without.code, "Exit-Code wie ohne die Frage");
    let path = only_file(&env);
    assert_eq!(rows(&path, SEGMENT), 0, "die Frage hat keine Einträge");
    assert!(rows(&path, PLAIN) > 0, "die übrige Frage läuft");
    assert_eq!(rows(&path, PLAIN), rows(&only_file(&reference), PLAIN));

    // `--quiet` unterdrückt die Zeile.
    let quiet_env = Env::new();
    prepare(
        &quiet_env,
        &server,
        &site,
        true,
        &[question(PLAIN, None), question(SEGMENT, Some("Produkte"))],
    );
    let quiet = crawl(&quiet_env, &["--quiet"]).await;
    assert!(
        warning_lines(&quiet).is_empty(),
        "--quiet unterdrückt die Warnzeile: {}",
        quiet.dump()
    );
    assert_eq!(quiet.code, without.code);
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_cli_without_preview_switch_behaves_like_1_0() {
    let mock = AiMock::fixtures().unwrap();
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let site = ai_site().await;
    let env = Env::new();
    prepare(
        &env,
        &server,
        &site,
        false,
        &[question(PLAIN, None), question(SEGMENT, Some("Produkte"))],
    );
    let run = crawl(&env, &[]).await;
    assert!(
        warning_lines(&run).is_empty(),
        "ohne Schalter keine Warnzeile: {}",
        run.dump()
    );
    assert_eq!(run.code, 0, "{}", run.dump());
}
