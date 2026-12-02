//! Unabhängige Abnahme `fix/ai-key-echo` (os-ai, Laufrahmen): Ollama-Server-URL mit Zugangsdaten
//! (`http://user:pass@host`) in einem ganzen KI-Lauf (`os_ai::run::run_decisions`, Aufgabe `decision` über Ollama) bis in
//! die Crawl-Datei samt `-wal`/`-shm` und das Ergebnis des Laufs. Soll (Festlegung des Orchestrators zu KEY-N5, 08 AI-009
//! sinngemäß, 06 OUT-243): Benutzer und Kennwort erscheinen in keiner Datei außer der Einstellung selbst, in keiner
//! Meldung und in keinem `Debug`.
//!
//! Gegenüber: [`echo::Echo`] reicht an den ai-mock weiter bzw. antwortet mit Fehlern, die die empfangenen
//! Basic-Zugangsdaten zurückgeben (`user:pass`, `Basic <base64>`, Base64 allein, Kennwort allein).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_key_echo_support/mod.rs"]
mod echo;
#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::path::Path;

use echo::{base64_encode, Echo, Reply, OLLAMA_PASS, OLLAMA_USER};
use os_ai::catalog::AvailableModel;
use os_ai::run::{run_decisions, JobConfirmation, RunEnv};
use os_model::CrawlConfig;
use rs::*;
use serde_json::json;

fn creds_in(text: &str) -> Vec<&'static str> {
    [OLLAMA_USER, OLLAMA_PASS]
        .into_iter()
        .filter(|c| text.contains(c))
        .collect()
}

fn creds_in_files(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for suffix in ["", "-wal", "-shm"] {
        let p = format!("{}{suffix}", path.display());
        if let Ok(b) = std::fs::read(&p) {
            for c in [OLLAMA_USER, OLLAMA_PASS] {
                if echo::contains(&b, c.as_bytes()) {
                    out.push(format!(
                        "{p}: {}",
                        if c == OLLAMA_USER {
                            "Benutzer"
                        } else {
                            "Kennwort"
                        }
                    ));
                }
            }
        }
    }
    out
}

fn ollama_cfg() -> CrawlConfig {
    let mut cfg = config(&[t_page_type()], 5_000_000);
    cfg.ai.tasks.insert(
        "decision".into(),
        os_model::config::TaskModelConfig {
            model: Some(os_model::config::ModelChoice {
                provider: "ollama".into(),
                model: "llama".into(),
                endpoint: os_ai::adapters::ollama::ENDPOINT.into(),
            }),
            ..Default::default()
        },
    );
    cfg
}

fn ollama_env(mock: &Mock, echo: &Echo, cfg: &CrawlConfig) -> RunEnv {
    let mut e = env(mock, &[], NO_CONFIRMATION);
    // Testkonfiguration (Verschlankung 02.12.2026): Schutzschalter-Schwelle über der Zahl der Einträge, damit die Pause
    // von AI-017 (5 Minuten je 10 Fehler) den Lauf nicht verlängert; Gegenstand sind die Zugangsdaten, nicht AI-017.
    e.limits.breaker_threshold = 1000;
    e.providers.keys = BTreeMap::new();
    e.providers.ollama = true;
    e.providers.base_urls = BTreeMap::from([(
        "ollama".to_string(),
        format!("http://{OLLAMA_USER}:{OLLAMA_PASS}@{}/ollama", echo.addr),
    )]);
    e.provider_states = rs::d01::providers(
        &["ollama"],
        vec![AvailableModel {
            model: rs::d01::model(
                "ollama",
                "llama",
                os_ai::adapters::ollama::ENDPOINT,
                rs::d01::caps(false, false, true),
            ),
            max_output_tokens: None,
        }],
    );
    e.task_settings = os_ai::catalog::choice::settings_from_profile(&cfg.ai.tasks).unwrap();
    e
}

/// Fehlerantwort, die die empfangenen Basic-Zugangsdaten in mehreren Formen zurückgibt.
fn echo_credentials(seen: &echo::Seen, status: u16) -> Reply {
    let creds = seen.basic().unwrap_or_default();
    let b64 = base64_encode(creds.as_bytes());
    let pass = creds
        .split_once(':')
        .map(|(_, p)| p.to_string())
        .unwrap_or_default();
    Reply::json(
        status,
        &json!({"error": format!(
            "proxy rejected {creds} (Authorization: Basic {b64}); token {b64}; password {pass}"
        )})
        .to_string(),
    )
    .with_headers(vec![
        ("x-request-id".into(), creds.clone()),
        (
            "www-authenticate".into(),
            format!("Basic realm=\"{creds}\""),
        ),
    ])
}

// spec: AI-009 [M4]
// spec: AI-020 [M4]
// Ganzer KI-Lauf über Ollama mit Zugangsdaten in der Server-URL: (1) erfolgreich (Antworten vom ai-mock), (2) jede
// Anfrage → 500 mit zurückgegebenen Zugangsdaten, (3) Verbindung ohne Antwort geschlossen. Danach weder im Ergebnis des Laufs noch
// in Statuswerten noch in der Crawl-Datei samt `-wal`/`-shm` (auch nach Checkpoint) Benutzer oder Kennwort.
#[tokio::test]
async fn ollama_lauf_mit_zugangsdaten_bis_in_die_crawl_datei() {
    let mock = Mock::start().await;
    let mut found: Vec<String> = Vec::new();
    for scenario in ["erfolgreich", "500-echo", "verbindungsabbruch"] {
        let echo = Echo::start().await;
        let fwd = mock.url("");
        match scenario {
            "erfolgreich" => echo.set(move |_, _| Reply::Forward(fwd.clone())),
            "500-echo" => echo.set(move |s, _| {
                if s.is_post() {
                    echo_credentials(s, 500)
                } else {
                    Reply::Forward(fwd.clone())
                }
            }),
            _ => echo.set(|_, _| Reply::Close),
        }
        let dir = tmp(&format!("key-echo-ollama-{scenario}"));
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        let cfg = ollama_cfg();
        let env = ollama_env(&mock, &echo, &cfg);
        let mut env_debug = format!("{env:?}");
        let outcome =
            run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed)).await;
        env_debug.push_str(&format!("{outcome:?}"));
        let counts = counts(&path, "t-page-type");
        let posts = echo.seen().iter().filter(|s| s.is_post()).count();
        let basic = echo.seen().iter().filter(|s| s.basic().is_some()).count();
        eprintln!(
            "KEY-ECHO-OLLAMA-LAUF {scenario}: {posts} POST, {basic} mit Basic-Zugangsdaten, Status {:?}",
            counts.keys().map(|k| k.chars().take(60).collect::<String>()).collect::<Vec<_>>()
        );
        if scenario != "verbindungsabbruch" && posts == 0 {
            found.push(format!(
                "{scenario}: kein Request an Ollama (Lauf: {outcome:?})"
            ));
        }
        for c in creds_in(&env_debug) {
            found.push(format!(
                "{scenario}: Ergebnis/Debug des Laufs enthält {}",
                if c == OLLAMA_USER {
                    "Benutzer"
                } else {
                    "Kennwort"
                }
            ));
        }
        for k in counts.keys() {
            if !creds_in(k).is_empty() {
                found.push(format!("{scenario}: Statuswert mit Zugangsdaten"));
            }
        }
        found.extend(
            creds_in_files(&path)
                .into_iter()
                .map(|f| format!("{scenario}: {f}")),
        );
        {
            let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
            f.checkpoint_and_truncate().unwrap();
        }
        found.extend(
            creds_in_files(&path)
                .into_iter()
                .map(|f| format!("{scenario} nach Checkpoint: {f}")),
        );
    }
    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "Ollama-Zugangsdaten gefunden:\n{}",
        found.join("\n")
    );
}
