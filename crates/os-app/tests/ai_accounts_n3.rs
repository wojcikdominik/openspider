//! M4-U03-N3 (Befund B-1 der Abnahme): Ein Anbieter spiegelt den gesendeten Schlüssel in seiner Fehlermeldung zurück. Die
//! KI-Konten dürfen ihn auf keinem Weg nach außen geben (Antwort von `ai.accountsTest`/`ai.accountsList`, `Debug`, Dateien
//! und Logs im Einstellungsordner). Dazu: Kann ein gespiegelter Schlüssel im KI-Lauf in der Crawl-Datei landen? (Nur
//! Befund, keine Änderung am Laufrahmen.) Lokaler Echo-Server auf Loopback statt ai-mock, weil ai-mock keine Schlüssel
//! spiegelt; nur erkennbare Testwerte (`sk-TEST-…`).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod run;
#[path = "ai_accounts_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::{account, act, call, connect, files_containing, save_key, Keychain};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Testschlüssel mit Zeichen, die die URL-Kodierung verändert.
const KEY: &str = "sk-TEST-U03N3+/=abcDEF123456789xyz";

fn tail12() -> String {
    let c: Vec<char> = KEY.chars().collect();
    c[c.len() - 12..].iter().collect()
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Alle Formen, in denen der Schlüssel nirgends stehen darf.
fn forms() -> Vec<String> {
    vec![KEY.to_string(), tail12(), encoded(KEY)]
}

fn assert_clean(what: &str, text: &str) {
    for f in forms() {
        assert!(!text.contains(&f), "{what} enthält {f:?}: {text}");
    }
}

/// Fehlermeldung mit dem gespiegelten Schlüssel in allen Formen.
fn echo_message(key: &str) -> String {
    let c: Vec<char> = key.chars().collect();
    let tail: String = c[c.len().saturating_sub(12)..].iter().collect();
    format!(
        "Incorrect API key provided: {key} |   {key}   | Bearer {key} | {} | …{tail}",
        encoded(key)
    )
}

/// Betriebsart des Echo-Servers.
const MODE_ALL_401: u8 = 0;
/// Modelllisten 200, alles andere (OpenRouter `/key`, Anthropic `/v1/messages`) 401 mit Spiegelung.
const MODE_LISTS_OK: u8 = 1;

struct Echo {
    base: String,
    mode: Arc<AtomicU8>,
    /// Pfade der empfangenen Requests (ohne Schlüssel).
    seen: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Echo {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mode = Arc::new(AtomicU8::new(MODE_ALL_401));
        let m = mode.clone();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let m = m.clone();
                let log = log.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let head_end = loop {
                        let Ok(n) = sock.read(&mut chunk).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break p + 4;
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                    let len: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    while buf.len() < head_end + len {
                        let Ok(n) = sock.read(&mut chunk).await else {
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    let path = head
                        .lines()
                        .next()
                        .and_then(|l| l.split(' ').nth(1))
                        .unwrap_or("")
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .to_string();
                    log.lock().unwrap().push(path.clone());
                    let key = head
                        .lines()
                        .find_map(|l| {
                            let lower = l.to_ascii_lowercase();
                            if lower.starts_with("x-api-key:") {
                                Some(l[10..].trim().to_string())
                            } else if lower.starts_with("authorization:") {
                                Some(l[14..].trim().trim_start_matches("Bearer ").to_string())
                            } else {
                                None
                            }
                        })
                        .unwrap_or_default();
                    let lists_ok = m.load(Ordering::SeqCst) == MODE_LISTS_OK;
                    let (status, body) = if lists_ok && path == "/anthropic/v1/models" {
                        (
                            200,
                            json!({"data": [{"id": "mock-claude", "display_name": "A", "max_input_tokens": 200000,
                                "max_tokens": 8192, "capabilities": {"structured_outputs": {"supported": true},
                                "image_input": {"supported": true}, "batch": {"supported": true}}}],
                                "has_more": false}),
                        )
                    } else if lists_ok && path == "/openrouter/api/v1/models" {
                        (200, support::fixture("openrouter-models.json"))
                    } else if path.starts_with("/anthropic") {
                        (
                            401,
                            json!({"type": "error", "error": {"type": "authentication_error", "message": echo_message(&key)}}),
                        )
                    } else {
                        (
                            401,
                            json!({"error": {"message": echo_message(&key), "type": "invalid_request_error", "code": 401}}),
                        )
                    };
                    let body = body.to_string();
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(reply.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        Self { base, mode, seen }
    }
}

fn settings(home: &Path, echo: &Echo) {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(run::NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    for (p, path) in [
        ("anthropic", "/anthropic"),
        ("openai", "/openai/v1"),
        ("openrouter", "/openrouter/api/v1"),
    ] {
        s.ai_app.provider_endpoints.insert(
            p.into(),
            ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: 1,
                base_url: Some(format!("{}{path}", echo.base)),
                ..ProviderEndpoint::default()
            },
        );
    }
    s.save(home).unwrap();
}

// spec: AI-009 [M4]
// Befund B-1: 401 mit gespiegeltem Schlüssel (ganz, mit Leerraum, als `Bearer …`, URL-kodiert, letzte 12 Zeichen) beim
// Verbindungstest aller drei Anbieter mit Schlüssel und bei OpenRouter `/key` → Status `Fehler: 401 <Meldung>` mit maskiertem
// Schlüssel; der Schlüssel steht weder in der Antwort von `ai.accountsTest` noch in `ai.accountsList`, nicht in `Debug` und
// in keiner Datei des Einstellungsordners (Logs eingeschlossen).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_echoed_by_the_provider_never_leaves_the_accounts() {
    let echo = Echo::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    settings(&home, &echo);
    let keychain = Arc::new(Keychain::default());
    let app = support::app_with(&home, keychain);
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    for p in ["anthropic", "openai", "openrouter"] {
        let saved = save_key(&app, p, &format!("  {KEY}  "), true)
            .await
            .unwrap();
        assert_clean("saveKey", &saved.to_string());
        let view = connect(&app, p).await;
        assert_clean("ai.accountsTest", &view.to_string());
        let acc = account(&view, p);
        assert_eq!(acc["state"], "error", "{p}: {acc}");
        assert_eq!(acc["error"]["status"], 401, "{p}: {acc}");
        let message = acc["error"]["message"].as_str().unwrap();
        assert!(
            message.starts_with("Incorrect API key provided: "),
            "{p}: {message}"
        );
        assert!(message.contains(&mask), "{p}: {message}");
    }
    // OpenRouter: Modellliste 200, `/key` 401 mit Spiegelung → Kontostand mit Fehlertext ohne Schlüssel.
    echo.mode.store(MODE_LISTS_OK, Ordering::SeqCst);
    act(
        &app,
        json!({"action": "disconnect", "provider": "openrouter"}),
    )
    .await
    .unwrap();
    let view = connect(&app, "openrouter").await;
    assert_clean("ai.accountsTest (/key)", &view.to_string());
    let balance = &account(&view, "openrouter")["balance"];
    let error = balance["error"].as_str().unwrap();
    assert!(error.contains(&mask), "{balance}");

    let list = call(&app, "ai.accountsList", Value::Null).await.unwrap();
    assert_clean("ai.accountsList", &list.to_string());
    let debug = format!(
        "{:?}",
        os_app::commands::ai_accounts::accounts_view(&app).unwrap()
    );
    assert_clean("Debug", &debug);
    drop(app);
    for f in forms() {
        assert_eq!(files_containing(&home, &f), Vec::<PathBuf>::new(), "{f}");
    }
}

/// Profil mit der Seitentyp-Frage, Aufgabe `decision` auf Anthropic `mock-claude`.
fn profile() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    run::with_questions(&mut cfg, &[run::page_type()]);
    cfg.ai.tasks.insert(
        "decision".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: "anthropic".into(),
                model: "mock-claude".into(),
                endpoint: "messages".into(),
            }),
            ..TaskModelConfig::default()
        },
    );
    cfg
}

// spec: AI-009 [M4]
// Befund B-1, Teil 3 (nur Befund, keine Änderung am Laufrahmen): Im KI-Lauf antwortet der Anbieter auf jeden Request mit 401
// und spiegelt den Schlüssel. Geprüft wird, ob er in Crawl-Datei (samt WAL: `ai_answers`, Protokoll `ai_requests`, Status
// der Einträge) oder im Einstellungsordner landet. Ergebnis 01.12.2026: **ja** – der Status der Einträge lautet
// `Error: 401 <Meldung des Anbieters>` mit dem Schlüssel im Klartext; außerdem endet der Lauf nicht (nach zehn 401 bleiben
// die übrigen Einträge `Pending`). Bericht M4-U03 (N3). Der Test prüft das Soll und ist bis zur Entscheidung ignoriert;
// der Lauf wird nach höchstens 60 s abgebrochen (Wartepunkt, kein Zeitbudget).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Klärung K4-101 (vorgeschlagen, Befund U03-N3 Teil 3): Anbietermeldung mit Schlüssel im Status der Crawl-Datei; Laufrahmen außerhalb U03"]
async fn a_key_echoed_during_an_ai_run_does_not_reach_the_crawl_file() {
    let echo = Echo::start().await;
    echo.mode.store(MODE_LISTS_OK, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let path = run::crawled(dir.path(), &profile()).await;
    let home = dir.path().join("home");
    settings(&home, &echo);
    let app = support::app_with(&home, Arc::new(Keychain::default()));
    run::open_in(&app, &path);
    let gate = os_app::commands::ai_consent::consent_gate(&app).unwrap();
    let def = os_ai::decisions::format::parse(&run::page_type().to_string()).unwrap();
    gate.grant(
        os_ai::policy::ConsentKey::new("anthropic", "decision", def.field_set()),
        1_764_000_000_000,
        None,
    )
    .unwrap();
    save_key(&app, "anthropic", KEY, true).await.unwrap();
    assert_eq!(
        account(&connect(&app, "anthropic").await, "anthropic")["state"],
        "connected"
    );
    act(
        &app,
        json!({"action": "setPrice", "provider": "anthropic", "model": "mock-claude", "endpoint": "messages",
               "price": {"inputPerMillion": "1", "outputPerMillion": "2"}}),
    )
    .await
    .unwrap();
    let handle = call(
        &app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await
    .unwrap();
    let id = handle["opId"].as_str().unwrap().to_string();
    if tokio::time::timeout(std::time::Duration::from_secs(60), app.ops().wait(&id))
        .await
        .is_err()
    {
        app.ops().cancel(&id);
        let _ = app.ops().wait(&id).await;
    }
    assert!(!echo.seen.lock().unwrap().is_empty());
    let counts = run::counts(&path);
    assert!(
        counts.keys().any(|k| k.starts_with("Error: 401")),
        "der Anbieter hat abgelehnt: {counts:?}"
    );
    drop(app);
    let mut leaks = Vec::new();
    for f in forms() {
        leaks.extend(
            files_containing(dir.path(), &f)
                .into_iter()
                .map(|p| (f.clone(), p)),
        );
    }
    assert_eq!(
        leaks,
        Vec::<(String, PathBuf)>::new(),
        "Schlüssel in Dateien"
    );
}
