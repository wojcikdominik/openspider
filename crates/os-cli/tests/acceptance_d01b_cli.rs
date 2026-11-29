//! Unabhängige Abnahme M4-D01b (os-cli): Systemfragen und Pflichtfeld über die CLI (08 AI-031, Nachtrag 29.11.2026,
//! K4-63; AI-030/AI-054, Nachträge 29.11.2026, K4-62; AI-054 `Title 1`, K4-71 Punkt 4). Die CLI hat in 1.1 keinen
//! KI-Lauf nach dem Crawl (AI-020, Nachtrag 28.11.2026); die Fragen laufen über die KI-Warteschlange während des Crawls
//! (automatische Ausführung, AI-039), mit `--config` als Profil.
//!
//! Fixture-Site `tests/fixtures/ai/d01b-acceptance/site/` (Host `ai.test`, 11 Seiten), Profileintrag
//! `tests/fixtures/ai/d01b-acceptance/profile/title-matches-content-deviating.json`. Schlüssel nur erfunden
//! (`OPENSPIDER_AI_KEY_OPENAI`), OpenAI auf den ai-mock gelenkt; Erwartungen ausschließlich aus der Spec.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use common::{Env, Run};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::Value;

const ID: &str = "title-matches-content";
const MARKER: &str = "D01B-PROFIL-MARKER";

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn read_json(rel: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(repo(rel)).unwrap()).unwrap()
}

struct Mock {
    mock: AiMock,
    server: MockServer,
}

impl Mock {
    async fn start() -> Self {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Self { mock, server }
    }
    fn decisions(&self) -> Vec<Value> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r: &RequestRecord| r.method == "POST" && r.path.ends_with("/v1/decisions"))
            .map(|r| serde_json::from_str(&r.body).unwrap_or(Value::Null))
            .collect()
    }
}

/// Alle Textteile unter `input` eines Requests.
fn input_text(body: &Value) -> String {
    fn collect(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(items) => items.iter().for_each(|i| collect(i, out)),
            Value::Object(map) => {
                for key in ["text", "content"] {
                    if let Some(v) = map.get(key) {
                        collect(v, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    collect(&body["input"], &mut out);
    out.join("\n")
}

fn labelled(text: &str, label: &str) -> Option<String> {
    let prefix = format!("{label}: ");
    text.lines()
        .find_map(|l| l.trim_start().strip_prefix(&prefix).map(str::to_string))
}

fn instructions(body: &Value) -> Option<String> {
    body["questions"].as_array()?.iter().find_map(|q| {
        (q["name"] == "title_matches_content")
            .then(|| q["instructions"].as_str().unwrap_or_default().to_string())
    })
}

/// Test-Home: Schalter an, OpenAI auf den Mock, keine Bestätigung nötig, Einwilligung für alle Felder; Profil mit der
/// Systemfrage nur über die `id` (plus optional Profileinträge).
fn prepare(env: &Env, mock: &Mock, entries: Vec<Value>) -> PathBuf {
    let mut settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    settings.ai_app.preview_enabled = true;
    settings.ai_app.confirmation_threshold = os_model::budget::MicroUsd(u64::MAX);
    settings.ai_app.provider_endpoints.insert(
        "openai".into(),
        os_model::config::ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: 1,
            base_url: Some(format!("http://{}/openai/v1", mock.server.addr())),
            ..Default::default()
        },
    );
    settings.save(env.home.path()).unwrap();
    let gate = os_ai::policy::ConsentGate::with_store(Arc::new(os_ai::run::FileConsentStore::new(
        env.home.path().join(os_ai::run::CONSENT_FILE),
    )))
    .unwrap();
    let fields: os_ai::policy::FieldSet = os_ai::policy::InputField::ALL.into_iter().collect();
    gate.grant(
        os_ai::policy::ConsentKey::new("openai", "decision", fields),
        1_764_000_000_000,
        None,
    )
    .unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = entries;
    cfg.ai.active_questions = vec![ID.into()];
    cfg.speed.threads = 1;
    let profile = env.work.path().join("ai.osconfig");
    std::fs::write(&profile, cfg.to_osconfig_string().unwrap()).unwrap();
    profile
}

async fn site() -> TestSite {
    TestSite::start_dir_with(
        repo("tests/fixtures/ai/d01b-acceptance/site"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

async fn crawl(env: &Env, site: &TestSite, profile: &Path) -> Run {
    let mut cmd = env.command();
    cmd.args([
        "--crawl".to_string(),
        "http://ai.test/".to_string(),
        "--resolve".to_string(),
        format!("*.test=127.0.0.1:{}", site.port()),
        "--config".to_string(),
        profile.display().to_string(),
    ])
    .env("OPENSPIDER_AI_KEY_OPENAI", "sk-TEST-D01b-acceptance")
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn statuses(path: &Path) -> BTreeMap<String, String> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.status FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1",
        )
        .unwrap();
    let rows = stmt
        .query_map([ID], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    rows
}

fn stored_versions(path: &Path) -> Vec<(String, String)> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT version, definition_json FROM ai_questions WHERE id = ?1")
        .unwrap();
    let rows = stmt
        .query_map([ID], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

// spec: AI-031 [M4]
// spec: AI-054 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// CLI-Crawl mit `ai.active_questions = ["title-matches-content"]` ohne Definition im Profil bzw. mit abweichendem
// Profileintrag derselben `id` → es läuft die Systemfrage (gesendete Anweisung und Version der Bibliothek); Seiten mit
// leerem `Title 1` (fehlend, nur Leerraum, leerer erster Title, leere Seite) → `Skipped (empty input)` ohne Request;
// bei zwei Titles wird `Title 1` gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_crawl_runs_system_question_by_id_with_required_title() {
    let lib = read_json("resources/ai/questions/library/title-matches-content.question.json");
    for entries in [
        Vec::new(),
        vec![read_json(
            "tests/fixtures/ai/d01b-acceptance/profile/title-matches-content-deviating.json",
        )],
    ] {
        let shadowing = !entries.is_empty();
        let mock = Mock::start().await;
        let env = Env::new();
        let profile = prepare(&env, &mock, entries);
        let site = site().await;
        let run = crawl(&env, &site, &profile).await;
        assert_eq!(run.code, 0, "shadowing={shadowing}: {}", run.dump());
        let files = env.crawl_files();
        assert_eq!(files.len(), 1, "{}", run.dump());
        let s = statuses(&files[0]);
        assert_eq!(s.len(), 11, "shadowing={shadowing}: {s:?}\n{}", run.dump());
        for p in [
            "/no-title",
            "/blank-title",
            "/empty-first-title",
            "/nothing",
        ] {
            assert_eq!(
                s.get(&format!("http://ai.test{p}")).map(String::as_str),
                Some("Skipped (empty input)"),
                "shadowing={shadowing} {p}: {s:?}"
            );
        }
        for p in [
            "/",
            "/two-titles",
            "/no-description",
            "/blank-description",
            "/empty-first-description",
            "/two-descriptions",
            "/title-only",
        ] {
            assert_eq!(
                s.get(&format!("http://ai.test{p}")).map(String::as_str),
                Some("Success"),
                "shadowing={shadowing} {p}: {s:?}"
            );
        }
        let sent = mock.decisions();
        assert_eq!(sent.len(), 7, "shadowing={shadowing}");
        for b in &sent {
            assert_eq!(
                instructions(b).as_deref(),
                lib["instructions"].as_str(),
                "shadowing={shadowing}: Anweisung der Systemfrage"
            );
            assert!(!b.to_string().contains(MARKER));
            let t = labelled(&input_text(b), "Title").unwrap_or_default();
            assert!(!t.trim().is_empty(), "kein Request ohne Title");
            assert_ne!(t, "Zweiter Titel D01b", "Title 1, nicht Title 2");
        }
        assert!(
            sent.iter()
                .any(|b| labelled(&input_text(b), "Title").as_deref() == Some("Erster Titel D01b")),
            "Title 1 der Seite mit zwei Titles gesendet"
        );
        let stored = stored_versions(&files[0]);
        assert_eq!(stored.len(), 1, "{stored:?}");
        assert_eq!(stored[0].0, lib["version"].as_str().unwrap());
        assert!(!stored[0].1.contains(MARKER));
    }
}
