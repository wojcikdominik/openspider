//! K4-19 (05 UI-004, Nachtrag 01.12.2026): Schalter „KI“ ab Release 1.1 standardmäßig an – Kommandozeile.
//!
//! * Viertes Kriterium: `openspider` ohne Oberfläche folgt derselben Einstellung und demselben Standard (Datenordner
//!   ohne gespeicherten Schalter bzw. 1.0.x-Datei → an; gespeichertes „aus“ → aus).
//! * Sicherheitsnetz (erstes Kriterium und Auftrag K4-19): Schalter an (Standard), aber ohne Einwilligung (AI-018) oder
//!   ohne Schlüssel (AI-009) → ein Crawl der KI-Fixture-Site sendet keinen Request an einen KI-Anbieter, keine Kosten.
//!   Netzwerk-Wächter: alle vier Anbieter zeigen in den App-Einstellungen auf den ai-mock; dessen Log bleibt leer. Die
//!   Gegenprobe mit Schlüssel und Einwilligung erreicht den Mock (der Wächter sieht also, was hinausginge).
//!   Schlüssel nur erfunden (`OPENSPIDER_AI_KEY_OPENAI`), nie der Schlüsselbund des Systems.
mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{Env, Run};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::Value;

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS: [&str; 3] = ["AI Decisions", "AI Suggestions", "AI Search"];
const TEST_KEY: &str = "sk-TEST-K4-19-0000000000";

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// Zeilen einer Namensliste, die zu einem KI-Tab gehören (`<Tab>:<Name>` oder nur `<Tab>`).
fn ai_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| AI_TABS.contains(&l.split_once(':').map_or(*l, |(t, _)| t).trim()))
        .map(str::to_string)
        .collect()
}

/// Datenordner ohne die Testumgebung „aus“ von `Env::new`: `settings.toml` fehlt (`None`) oder ist eine Fixture.
fn env_with_settings(fixture: Option<&str>) -> Env {
    let env = Env::new();
    let target = env.home.path().join("settings.toml");
    match fixture {
        None => std::fs::remove_file(&target).unwrap(),
        Some(name) => {
            std::fs::copy(repo(&format!("tests/fixtures/ai/k4-19/{name}")), &target).unwrap();
        }
    }
    env
}

// spec: UI-004 [M4]
// spec: OUT-203
// Nachtrag 01.12.2026 (K4-19), viertes Kriterium: `--list-exports`, `--list-reports` und `--help export-tabs` nennen die
// KI-Tabs beim Standard (ohne Datei, 1.0.x-Datei ohne den Schlüssel); mit gespeichertem „aus“ keinen.
#[test]
fn the_cli_follows_the_switch_default_and_a_stored_off() {
    for (case, fixture, on) in [
        ("neue Installation", None, true),
        ("1.0.x ohne Schlüssel", Some("settings-1.0.x.toml"), true),
        ("gespeichertes aus", Some("settings-stored-off.toml"), false),
    ] {
        let env = env_with_settings(fixture);
        let mut all = String::new();
        for args in [
            vec!["--list-exports"],
            vec!["--list-reports"],
            vec!["--help", "export-tabs"],
        ] {
            let run = env.run(&args);
            assert_eq!(run.code, 0, "{case} {args:?}: {}", run.dump());
            all.push_str(&run.stdout);
        }
        let found = ai_lines(&all);
        if on {
            for tab in AI_TABS {
                assert!(
                    found.iter().any(|l| l.starts_with(&format!("{tab}:"))),
                    "{case}: KI-Tab {tab} fehlt: {found:?}"
                );
            }
        } else {
            assert!(found.is_empty(), "{case}: KI-Einträge bei „aus“: {found:?}");
        }
    }
}

// spec: UI-004 [M4]
// SCHALTER-N1 (Entscheidung des Orchestrators 01.12.2026, K4-19): unlesbare `settings.toml` → die Wahl ist unbekannt, die
// CLI behandelt den Schalter als aus (keine KI-Einträge in den Namenslisten und der Gesamthilfe).
#[test]
fn an_unreadable_settings_file_turns_the_switch_off_in_the_cli() {
    let env = env_with_settings(None);
    std::fs::write(
        env.home.path().join("settings.toml"),
        "[ai_app\npreview_enabled = true\n",
    )
    .unwrap();
    let mut all = String::new();
    for args in [
        vec!["--list-exports"],
        vec!["--list-reports"],
        vec!["--help", "export-tabs"],
    ] {
        let run = env.run(&args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.dump());
        all.push_str(&run.stdout);
    }
    let found = ai_lines(&all);
    assert!(
        found.is_empty(),
        "KI-Einträge bei unlesbarer Datei: {found:?}"
    );
}

// spec: UI-004 [M4]
// SCHALTER-N2 (Entscheidung des Orchestrators 01.12.2026): Hat die App eine unlesbare Datei beiseitegelegt (nur
// `settings.toml.broken`, keine `settings.toml`), ist der Schalter auch in der CLI aus; eine wieder lesbare Datei gilt.
#[test]
fn a_settings_file_set_aside_as_broken_keeps_the_switch_off_in_the_cli() {
    let env = env_with_settings(None);
    std::fs::write(env.home.path().join("settings.toml.broken"), "[ai_app\n").unwrap();
    let lines = |env: &Env| {
        let run = env.run(&["--list-exports"]);
        assert_eq!(run.code, 0, "{}", run.dump());
        ai_lines(&run.stdout)
    };
    let found = lines(&env);
    assert!(
        found.is_empty(),
        "KI-Einträge bei beiseitegelegter Datei: {found:?}"
    );
    std::fs::copy(
        repo("tests/fixtures/ai/k4-19/settings-1.0.x.toml"),
        env.home.path().join("settings.toml"),
    )
    .unwrap();
    assert!(
        !lines(&env).is_empty(),
        "lesbare Datei ohne Schlüssel: Standard an"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Sicherheitsnetz

struct Mock {
    mock: AiMock,
    server: MockServer,
}

impl Mock {
    async fn start() -> Mock {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Mock { mock, server }
    }

    /// Alle Requests, die den Mock erreicht haben (ohne Steueraufrufe).
    fn log(&self) -> Vec<String> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| !r.path.contains("__mock"))
            .map(|r| format!("{} {}", r.method, r.path))
            .collect()
    }
}

/// `settings.toml` ohne den Schlüssel des Schalters (Standard an): nur die Endpunkte aller vier Anbieter auf dem Mock.
fn guarded_env(mock: &Mock) -> Env {
    let env = env_with_settings(None);
    let base = |p: &str| mock.server.base_url(p);
    let text = format!(
        "[ai_app]\nconfirmation_threshold = 1000000000000\nredact_personal_data = false\n\n\
         [ai_app.provider_endpoints.openai]\nbase_url = \"{}/v1\"\n\n\
         [ai_app.provider_endpoints.anthropic]\nbase_url = \"{}/v1\"\n\n\
         [ai_app.provider_endpoints.openrouter]\nbase_url = \"{}/api/v1\"\n\n\
         [ai_app.provider_endpoints.ollama]\nbase_url = \"{}\"\n",
        base("openai"),
        base("anthropic"),
        base("openrouter"),
        base("ollama"),
    );
    std::fs::write(env.home.path().join("settings.toml"), text).unwrap();
    let settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    assert!(settings.ai_app.preview_enabled, "Standard an");
    env
}

fn question(id: &str) -> Value {
    serde_json::json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("K4-19 {id}"),
        "type": "predicate",
        "instructions": "Ist das eine Produktseite?",
        "subject": "page",
        "inputs": ["url", "title"],
    })
}

/// Einwilligung je Installation (AI-018) für die Frage bei allen Anbietern mit Schlüssel.
fn grant_consent(env: &Env, q: &Value) {
    let def = os_ai::decisions::format::parse(&q.to_string()).unwrap();
    let gate = os_ai::policy::ConsentGate::with_store(Arc::new(os_ai::run::FileConsentStore::new(
        env.home.path().join(os_ai::run::CONSENT_FILE),
    )))
    .unwrap();
    for provider in ["openai", "anthropic", "openrouter"] {
        gate.grant(
            os_ai::policy::ConsentKey::new(provider, "decision", def.field_set()),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    }
}

/// Profil: Standard (Crawl-Analyse am Ende an), ein Thread; optional mit einer aktiven Frage.
fn profile(env: &Env, q: Option<&Value>) -> PathBuf {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    if let Some(q) = q {
        cfg.ai.enabled = true;
        cfg.ai.questions = vec![q.clone()];
        cfg.ai.active_questions = vec![q["id"].as_str().unwrap().to_string()];
    }
    let path = env.work.path().join("k4-19.osconfig");
    std::fs::write(&path, cfg.to_osconfig_string().unwrap()).unwrap();
    path
}

async fn ai_site() -> TestSite {
    TestSite::start_dir_with(
        repo("tests/fixtures/ai/site"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("KI-Fixture-Site startet")
}

/// Crawl der KI-Fixture-Site mit dem Profil; `key` setzt den erfundenen OpenAI-Schlüssel über die Umgebung.
async fn crawl(env: &Env, site: &TestSite, profile: &Path, key: bool) -> Run {
    let mut cmd = env.command();
    cmd.args(["--crawl", "http://ai.test/", "--resolve"])
        .arg(format!("*.test=127.0.0.1:{}", site.port()))
        .arg("--config")
        .arg(profile);
    if key {
        cmd.env("OPENSPIDER_AI_KEY_OPENAI", TEST_KEY);
    } else {
        cmd.env_remove("OPENSPIDER_AI_KEY_OPENAI");
    }
    for p in ["ANTHROPIC", "OPENROUTER", "OLLAMA"] {
        cmd.env_remove(format!("OPENSPIDER_AI_KEY_{p}"));
    }
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

/// Kosten der Crawl-Datei: Summe der protokollierten Kosten.
fn logged_cost(env: &Env) -> i64 {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    let f = CrawlFile::open(&files[0], OpenMode::ReadOnly).unwrap();
    f.conn()
        .query_row(
            "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

async fn assert_no_ai_request(case: &str, q: Option<Value>, key: bool, consent: bool) {
    let mock = Mock::start().await;
    let site = ai_site().await;
    let env = guarded_env(&mock);
    if let (Some(q), true) = (&q, consent) {
        grant_consent(&env, q);
    }
    let path = profile(&env, q.as_ref());
    let run = crawl(&env, &site, &path, key).await;
    assert_eq!(run.code, 0, "{case}: {}", run.dump());
    assert!(!site.requests().is_empty(), "{case}: Site nicht gecrawlt");
    assert!(
        mock.log().is_empty(),
        "{case}: Requests an KI-Anbieter: {:?}",
        mock.log()
    );
    assert_eq!(logged_cost(&env), 0, "{case}: Kosten");
}

// spec: UI-004 [M4]
// spec: AI-009
// spec: AI-018
// Nachtrag 01.12.2026 (K4-19), Sicherheitsnetz über die Kommandozeile: frische Installation (Standard an, kein
// Schlüssel, keine Einwilligung) + Crawl der Fixture-Site mit dem Standardprofil → 0 Requests, keine Kosten.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fresh_installation_crawl_sends_no_ai_request() {
    assert_no_ai_request("frische Installation", None, false, false).await;
}

// spec: UI-004 [M4]
// spec: AI-009
// Nachtrag 01.12.2026 (K4-19), Sicherheitsnetz: Profil mit aktiver Frage und Einwilligung, aber ohne Schlüssel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn active_questions_without_a_key_send_no_ai_request() {
    assert_no_ai_request(
        "aktive Frage ohne Schlüssel",
        Some(question("k419-no-key")),
        false,
        true,
    )
    .await;
}

// spec: UI-004 [M4]
// spec: AI-018
// Nachtrag 01.12.2026 (K4-19), Sicherheitsnetz: Profil mit aktiver Frage und Schlüssel, aber ohne Einwilligung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_without_consent_sends_no_ai_request() {
    assert_no_ai_request(
        "Schlüssel ohne Einwilligung",
        Some(question("k419-no-consent")),
        true,
        false,
    )
    .await;
}

// spec: UI-004 [M4]
// Gegenprobe zum Netzwerk-Wächter: derselbe Aufbau mit Schlüssel und Einwilligung erreicht den ai-mock – ein Request,
// der hinausginge, stünde also im Log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_key_and_consent_the_same_setup_reaches_the_mock() {
    let mock = Mock::start().await;
    let site = ai_site().await;
    let env = guarded_env(&mock);
    let q = question("k419-control");
    grant_consent(&env, &q);
    let path = profile(&env, Some(&q));
    let run = crawl(&env, &site, &path, true).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        mock.log().iter().any(|l| l.starts_with("POST ")),
        "Gegenprobe: kein Request am Mock: {:?}\n{}",
        mock.log(),
        run.dump()
    );
}
