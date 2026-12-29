//! Unabhängige Abnahme G01 (Gemini in CLI und MCP): KI-Fragen im Crawl, Einwilligung, Schalter „KI“ aus, Schlüssel in
//! keiner Ausgabe und keiner Datei.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-007, AI-009 mit Nachtrag 22.12.2026, AI-018, AI-022), `docs/spec/05-ui.md` UI-004 und
//! `docs/spec/04-custom-integrations.md` INTEG-002. Das Binary läuft als eigener Prozess; Schlüssel nur aus
//! `OPENSPIDER_AI_KEY_GEMINI`, Gegenstelle ist der eigene Testserver
//! (`crates/os-ai/tests/acceptance_g01_support/mod.rs`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;
#[path = "../../os-ai/tests/acceptance_g01_support/mod.rs"]
mod g01;

use std::io::{BufRead, BufReader, Read, Write};
use std::process::Stdio;
use std::sync::Arc;

use common::{Env, Run};
use g01::{
    answer, generate_violations, invalid_key, leak, leaking_files, Reply, Seen, Server, KEY,
};
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::{fixtures_root, SiteOptions, TestSite};
use serde_json::{json, Value};

const MODEL: &str = "gemini-3.1-flash-lite";
const QUESTION: &str = "g01-cli";

struct Setup {
    env: Env,
    server: Server,
    _site: TestSite,
}

/// Home mit Schalter, Einwilligung und einer Frage über Gemini; Fixture-Site als Ziel.
async fn setup(
    switch: bool,
    consent: bool,
    handler: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static,
) -> Setup {
    let env = Env::new();
    let server = Server::start(handler).await;
    let site = TestSite::start_dir_with(
        fixtures_root().join("ai").join("site"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap();
    let home = env.home.path();
    let mut settings = AppSettings::load(home).unwrap_or_default();
    settings.ai_app.preview_enabled = switch;
    settings.ai_app.confirmation_threshold = MicroUsd(u64::MAX);
    settings.ai_app.provider_endpoints.insert(
        "gemini".into(),
        ProviderEndpoint {
            base_url: Some(server.base()),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(home).unwrap();
    if consent {
        let store = Arc::new(FileConsentStore::new(home.join(CONSENT_FILE)));
        ConsentGate::with_store(store)
            .unwrap()
            .grant(
                ConsentKey::new(
                    "gemini",
                    "decision",
                    FieldSet::from_ids(["url", "title"]).unwrap(),
                ),
                1,
                None,
            )
            .unwrap();
    }
    let mut config = CrawlConfig::default();
    config.analysis.auto_at_end = false;
    config.speed.threads = 1;
    config.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
    config.ai.enabled = true;
    config.ai.questions = vec![json!({
        "id": QUESTION,
        "version": "1.0.0",
        "name": "G01 CLI",
        "type": "predicate",
        "instructions": "Abnahmefrage G01: trifft die Aussage auf die Seite zu?",
        "subject": "page",
        "inputs": ["url", "title"],
    })];
    config.ai.active_questions = vec![QUESTION.into()];
    config.ai.tasks.insert(
        "decision".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: "gemini".into(),
                model: MODEL.into(),
                endpoint: "chat-completions".into(),
            }),
            ..Default::default()
        },
    );
    config.save_default(home).unwrap();
    Setup {
        env,
        server,
        _site: site,
    }
}

impl Setup {
    async fn crawl(&self) -> Run {
        let mut cmd = self.env.command();
        cmd.env("OPENSPIDER_AI_KEY_GEMINI", KEY)
            .env("OPENSPIDER_LOG", "debug")
            .args(["--crawl", "http://ai.test/"]);
        tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
            .await
            .unwrap()
    }

    fn statuses(&self) -> Vec<(String, u64)> {
        let files = self.env.crawl_files();
        assert_eq!(files.len(), 1);
        let file = CrawlFile::open(&files[0], OpenMode::ReadOnly).unwrap();
        os_store::ai::answers::status_counts(file.conn(), QUESTION, "1.0.0")
            .unwrap()
            .into_iter()
            .filter(|(s, _)| !s.starts_with("Skipped"))
            .collect()
    }

    fn assert_no_key(&self, run: &Run) {
        assert_eq!(leak(&run.dump()), None, "Ausgabe der CLI");
        assert_eq!(leaking_files(self.env.home.path()), Vec::<String>::new());
        assert_eq!(leaking_files(self.env.work.path()), Vec::<String>::new());
    }
}

// spec: AI-007
// spec: AI-009
// spec: AI-022
// spec: INTEG-002
// Crawl mit Schalter an und Einwilligung: Die Frage läuft über Gemini in dokumentierter Form; der Schlüssel aus der
// Umgebung steht in keiner Ausgabe, keinem Log (Stufe `debug`), nicht in Crawl-Datei, Einstellungen oder Profil.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cli_crawl_asks_gemini_and_never_writes_the_key() {
    let setup = setup(true, true, |seen, _| answer(seen)).await;
    let run = setup.crawl().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let seen = setup.server.seen();
    assert!(!seen.is_empty(), "{}", run.dump());
    for s in &seen {
        assert_eq!(generate_violations(s, MODEL), Vec::<String>::new());
    }
    assert_eq!(
        setup.statuses(),
        [("Success".to_string(), seen.len() as u64)]
    );
    setup.assert_no_key(&run);
}

// spec: AI-009
// spec: AI-020
// Der Anbieter lehnt den Schlüssel ab und spiegelt ihn: Der Crawl endet regulär, 1 Request, kein Schlüssel irgendwo.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rejected_key_does_not_break_the_crawl_or_leak() {
    let setup = setup(true, true, |_, _| {
        invalid_key(&format!("API key not valid: {KEY}"))
    })
    .await;
    let run = setup.crawl().await;
    assert_eq!(setup.server.count(), 1, "{}", run.dump());
    for (status, _) in setup.statuses() {
        assert!(
            status.starts_with("Error: 400 API key not valid"),
            "{status}"
        );
    }
    setup.assert_no_key(&run);
}

// spec: UI-004
// spec: AI-018
// Schalter aus bzw. ohne Einwilligung: kein Request an Gemini, der Crawl läuft durch.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_off_or_missing_consent_sends_nothing() {
    for (switch, consent) in [(false, true), (true, false)] {
        let setup = setup(switch, consent, |seen, _| answer(seen)).await;
        let run = setup.crawl().await;
        assert_eq!(run.code, 0, "{}", run.dump());
        assert_eq!(setup.server.count(), 0, "Schalter {switch}");
        assert!(
            setup.statuses().iter().all(|(s, _)| s != "Success"),
            "{:?}",
            setup.statuses()
        );
        setup.assert_no_key(&run);
    }
}

/// `openspider mcp --allow cost`: `initialize`, `tools/list` und ein Aufruf; gesamte Ausgabe (stdout und stderr).
fn mcp(env: &Env, tool: &str) -> (Vec<Value>, String) {
    let mut child = env
        .command()
        .args(["mcp", "--allow", "cost"])
        .env("OPENSPIDER_AI_KEY_GEMINI", KEY)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for message in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "g01-abnahme", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": tool, "arguments": {"crawl_id": "x", "confirm": true}}}),
    ] {
        writeln!(stdin, "{message}").unwrap();
    }
    stdin.flush().unwrap();
    // Eingabe erst schließen, wenn alle drei Antworten da sind (die Reihenfolge ist frei).
    let mut stdout = String::new();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut answers: Vec<Value> = Vec::new();
    while answers.iter().filter(|a| a["id"].is_i64()).count() < 3 {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        answers.extend(serde_json::from_str::<Value>(&line).ok());
        stdout.push_str(&line);
    }
    drop(stdin);
    reader.read_to_string(&mut stdout).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        answers,
        format!("{stdout}{}", String::from_utf8_lossy(&out.stderr)),
    )
}

// spec: UI-004
// spec: AI-009
// MCP mit Schalter aus: Die Werkzeugliste nennt Gemini nicht, ein KI-Werkzeug wird abgelehnt, nichts geht hinaus, der
// Schlüssel aus der Umgebung steht in keiner Ausgabe.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mcp_with_the_switch_off_never_touches_gemini() {
    let setup = setup(false, true, |seen, _| answer(seen)).await;
    let (answers, output) = tokio::task::block_in_place(|| mcp(&setup.env, "run_decisions"));
    let by_id = |id: i64| {
        answers
            .iter()
            .find(|a| a["id"] == id)
            .unwrap_or_else(|| panic!("Antwort {id} fehlt: {output}"))
    };
    let tools = by_id(2)["result"]["tools"].to_string();
    assert!(!tools.to_lowercase().contains("gemini"), "{tools}");
    let call = by_id(3);
    assert!(
        call.get("error").is_some() || call["result"]["isError"] == json!(true),
        "{call}"
    );
    assert_eq!(setup.server.count(), 0);
    assert_eq!(leak(&output), None);
    assert_eq!(leaking_files(setup.env.home.path()), Vec::<String>::new());
}
