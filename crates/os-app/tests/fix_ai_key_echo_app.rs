//! Fix `fix/ai-key-echo` (K4-102, K4-54 (a)) über die App: Ein Anbieter spiegelt den gesendeten Schlüssel in jeder
//! Fehlerantwort (Meldung, `error.type`/`code`, Request-ID-Header und -Feld). Nach einem KI-Lauf (`ai.decisionsRun`) bzw.
//! einem Vorschlagslauf (`ai.suggestRun`) steht der Schlüssel in keiner Form (ganz, URL-kodiert, letzte 12 Zeichen) in
//! Crawl-Datei samt `-wal`/`-shm`, Einstellungsordner (Profil, Einstellungen, Logs, Einwilligung), den Exporten
//! `AI:Request Log` und `AI Decisions:All Answers` und im Diagnosepaket (entpackt). Je Anbieter (Anthropic, OpenAI über die
//! Decisions API, OpenRouter) und HTTP 401, 403, 429, 500. Dazu K4-54 (a) über `ai.decisionsRun`: Bei 401 endet der Lauf
//! von selbst nach genau einem Request an den Anbieter, alle Einträge tragen `Error: 401 <Meldung>`, die Meldung des Laufs
//! nennt den Anbieter. Lokaler Echo-Server auf Loopback (der ai-mock spiegelt keine Schlüssel); nur Testwerte `sk-TEST-…`;
//! Schlüsselbund nur als Ersatz im Speicher.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod run;
#[path = "suggest_support.rs"]
mod suggest;
#[path = "ai_accounts_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_app::App;
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::{account, act, call, connect, files_containing, save_key, Keychain};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Testschlüssel mit Zeichen, die die URL-Kodierung verändert.
const KEY: &str = "sk-TEST-FIXAPP+/=echo9876543210mnoPQR";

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

fn tail12() -> String {
    let c: Vec<char> = KEY.chars().collect();
    c[c.len() - 12..].iter().collect()
}

fn forms() -> Vec<String> {
    vec![KEY.to_string(), tail12(), encoded(KEY)]
}

fn echo_message(key: &str) -> String {
    let c: Vec<char> = key.chars().collect();
    let tail: String = c[c.len().saturating_sub(12)..].iter().collect();
    format!(
        "Incorrect API key provided: {key} |   {key}   | Bearer {key} | {} | …{tail}",
        encoded(key)
    )
}

/// Echo-Server: Modelllisten 200 (Fixtures der Konten), jeder andere Request `status` mit gespiegeltem Schlüssel;
/// `retry-after: 0`, damit Wiederholungen nach INTEG-005 ohne Wartezeit laufen.
struct Echo {
    base: String,
    status: Arc<AtomicU16>,
    /// KEY-N3: Modelllisten mit einem Eintrag, dessen ID den Schlüssel enthält, und einem Namen mit Schlüssel.
    poison: Arc<std::sync::atomic::AtomicBool>,
    /// Pfade der empfangenen Requests (ohne Query).
    seen: Arc<Mutex<Vec<String>>>,
}

impl Echo {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let status = Arc::new(AtomicU16::new(401));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let poison = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (st, log, po) = (status.clone(), seen.clone(), poison.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let (st, log, po) = (st.clone(), log.clone(), po.clone());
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
                    let list = match path.as_str() {
                        "/anthropic/v1/models" => Some("anthropic-models.json"),
                        "/openai/v1/models" => Some("openai-models.json"),
                        "/openrouter/api/v1/models" => Some("openrouter-models.json"),
                        "/openrouter/api/v1/key" => Some("openrouter-key-unlimited.json"),
                        _ => None,
                    };
                    let (status, body) = match list {
                        Some(f) if po.load(Ordering::SeqCst) => (200, poisoned(f, &key)),
                        Some(f) => (200, support::fixture(f)),
                        None => (
                            st.load(Ordering::SeqCst),
                            json!({"type": "error", "request_id": key, "id": key,
                                   "error": {"type": format!("type-{key}"), "code": key,
                                             "message": echo_message(&key)}}),
                        ),
                    };
                    let body = body.to_string();
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nretry-after: 0\r\nrequest-id: {key}\r\nx-request-id: {key}\r\nx-generation-id: {key}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(reply.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        Self {
            base,
            status,
            poison,
            seen,
        }
    }

    fn posts_to(&self, path: &str) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.as_str() == path)
            .count()
    }
}

/// KEY-N3: Fixture-Modellliste plus ein Eintrag mit dem Schlüssel in der ID und ein Eintrag mit dem Schlüssel im Namen.
fn poisoned(fixture: &str, key: &str) -> Value {
    let mut list = support::fixture(fixture);
    let extra = match fixture {
        "anthropic-models.json" => vec![
            json!({"id": format!("claude-{key}"), "display_name": "Poisoned"}),
            json!({"id": "clean-named", "display_name": format!("Named {key}")}),
        ],
        "openrouter-models.json" => vec![
            json!({"id": format!("fx/{}", encoded(key)), "name": "Poisoned",
                   "pricing": {"prompt": "0", "completion": "0"}}),
            json!({"id": "fx/clean-named", "name": format!("Named {key}"),
                   "pricing": {"prompt": "0.000001", "completion": "0.000002"}}),
        ],
        "openai-models.json" => vec![json!({"id": format!("gpt-{key}"), "object": "model"})],
        _ => Vec::new(),
    };
    if let Some(data) = list["data"].as_array_mut() {
        data.extend(extra);
    }
    list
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

/// Modell der Aufgabe `decision` je Anbieter (OpenAI: Standard der Aufgabe = Decisions API).
fn decision_model(provider: &str) -> Option<ModelChoice> {
    let (model, endpoint) = match provider {
        "anthropic" => ("fx-claude", "messages"),
        "openrouter" => ("fx/priced", "chat-completions"),
        _ => return None,
    };
    Some(ModelChoice {
        provider: provider.into(),
        model: model.into(),
        endpoint: endpoint.into(),
    })
}

/// Endpunkt der Seitentyp-Frage je Anbieter.
fn endpoint(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "/anthropic/v1/messages",
        "openrouter" => "/openrouter/api/v1/chat/completions",
        _ => "/openai/v1/decisions",
    }
}

fn profile(provider: &str) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    run::with_questions(&mut cfg, &[run::page_type()]);
    if let Some(model) = decision_model(provider) {
        cfg.ai.tasks.insert(
            "decision".into(),
            TaskModelConfig {
                model: Some(model),
                ..TaskModelConfig::default()
            },
        );
    }
    cfg
}

/// App mit Schlüssel, verbundenem Anbieter (Modellliste 200), Einwilligung und – bei Anthropic – Preis des Modells.
async fn prepared_app(
    home: &Path,
    echo: &Echo,
    provider: &str,
    task: &str,
    fields: os_ai::policy::FieldSet,
) -> App {
    settings(home, echo);
    let app = support::app_with(home, Arc::new(Keychain::default()));
    let gate = os_app::commands::ai_consent::consent_gate(&app).unwrap();
    gate.grant(
        os_ai::policy::ConsentKey::new(provider, task, fields),
        1_764_000_000_000,
        None,
    )
    .unwrap();
    save_key(&app, provider, KEY, true).await.unwrap();
    let view = connect(&app, provider).await;
    assert_eq!(account(&view, provider)["state"], "connected", "{view}");
    if provider == "anthropic" {
        act(
            &app,
            json!({"action": "setPrice", "provider": "anthropic", "model": "fx-claude", "endpoint": "messages",
                   "price": {"inputPerMillion": "1", "outputPerMillion": "2"}}),
        )
        .await
        .unwrap();
    }
    app
}

/// Wartet auf das Ende der Operation; endet sie nicht von selbst (429/500: Schutzschalter nach zehn endgültigen
/// Fehlern), wird sie abgebrochen, sobald `enough` gilt bzw. nach der Obergrenze. Liefert, ob sie von selbst endete,
/// und ihr Ergebnis. Wartepunkt ohne Zeitbudget.
async fn finish_or_cancel(app: &App, handle: &Value, enough: impl Fn() -> bool) -> (bool, Value) {
    let id = handle["opId"].as_str().unwrap().to_string();
    let wait = app.ops().wait(&id);
    tokio::pin!(wait);
    for _ in 0..1_200 {
        tokio::select! {
            status = &mut wait => {
                let status = status.expect("Operation bekannt");
                return (true, status.result.unwrap_or(Value::Null));
            }
            _ = tokio::time::sleep(Duration::from_millis(100)) => {
                if enough() {
                    break;
                }
            }
        }
    }
    app.ops().cancel(&id);
    let _ = wait.await;
    (false, Value::Null)
}

async fn op(app: &App, name: &str, args: Value) -> Value {
    let handle = call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let id = handle["opId"].as_str().expect("OpHandle").to_string();
    let status = tokio::time::timeout(Duration::from_secs(120), app.ops().wait(&id))
        .await
        .expect("Operation endet")
        .expect("Operation bekannt");
    assert!(status.error.is_none(), "{name}: {:?}", status.error);
    status.result.unwrap_or(Value::Null)
}

/// Exporte `AI:Request Log` und `AI Decisions:All Answers` (CSV) und Diagnosepaket (entpackt) unter `out`.
async fn exports_and_diagnostics(app: &App, out: &Path, decisions: bool) {
    let bulk = out.join("exports");
    std::fs::create_dir_all(&bulk).unwrap();
    let mut names = vec!["AI:Request Log"];
    if decisions {
        names.push("AI Decisions:All Answers");
    }
    for name in names {
        op(
            app,
            "export.bulk",
            json!({"name": name, "dir": bulk, "format": "csv", "singleWorkbook": false}),
        )
        .await;
    }
    let exported: Vec<PathBuf> = std::fs::read_dir(&bulk)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert!(!exported.is_empty(), "Exporte geschrieben");
    let zip_path = out.join("diagnostics.zip");
    op(app, "diag.bundle", json!({"dest": zip_path})).await;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let unpacked = out.join("diagnostics");
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let target = unpacked.join(format!("{i}.entry"));
        std::fs::create_dir_all(&unpacked).unwrap();
        std::fs::write(target, bytes).unwrap();
    }
}

/// Volltextsuche über alle Dateien unter `dir` (Crawl-Datei samt `-wal`/`-shm`, Einstellungsordner mit Logs, Exporte,
/// entpacktes Diagnosepaket; das gepackte Archiv selbst ist komprimiert und wird entpackt geprüft).
fn leaks(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for f in forms() {
        out.extend(
            files_containing(dir, &f)
                .into_iter()
                .filter(|p| p.extension().is_none_or(|e| e != "zip"))
                .map(|p| (f.clone(), p)),
        );
    }
    out
}

fn status_counts(path: &Path) -> BTreeMap<String, u64> {
    run::counts(path)
}

fn errors(c: &BTreeMap<String, u64>) -> u64 {
    c.iter()
        .filter(|(s, _)| s.starts_with("Error: "))
        .map(|(_, n)| *n)
        .sum()
}

// spec: AI-009 [M4]
// spec: AI-020 [M4]
// K4-102 im KI-Lauf (`ai.decisionsRun`) je Anbieter und Fehlerstatus: kein Schlüssel in Crawl-Datei, `-wal`/`-shm`,
// Einstellungsordner, Exporten und Diagnosepaket; die Einträge tragen `Error: <Code> …` mit maskierter Meldung. K4-54 (a)
// bei 401: Der Lauf endet von selbst, genau 1 Request an den Anbieter, alle Einträge `Error: 401 …`, kein `Pending`, die
// Meldung des Laufs nennt den Anbieter.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decisions_run_echo_never_reaches_any_file() {
    let echo = Echo::start().await;
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    let def = os_ai::decisions::format::parse(&run::page_type().to_string()).unwrap();
    for provider in ["anthropic", "openai", "openrouter"] {
        for status in [401, 403, 429, 500] {
            echo.status.store(status, Ordering::SeqCst);
            let before = echo.posts_to(endpoint(provider));
            let dir = tempfile::tempdir().unwrap();
            let path = run::crawled(dir.path(), &profile(provider)).await;
            let home = dir.path().join("home");
            let app = prepared_app(&home, &echo, provider, "decision", def.field_set()).await;
            run::open_in(&app, &path);
            let handle = call(
                &app,
                "ai.decisionsRun",
                json!({"tasks": [], "confirmed": true}),
            )
            .await
            .unwrap();
            let (ended, result) =
                // KEY-N4: Bei 401 endet der Lauf von selbst (K4-54) – auf das Ende warten, nie abbrechen (sonst Rennen
                // zwischen den 22 Statuszeilen des Laufs und der Abbruchbedingung). Abbrechen nur bei 403/429/500, wo der
                // Lauf sonst am Schutzschalter lange liefe.
                finish_or_cancel(&app, &handle, || {
                    status != 401 && errors(&status_counts(&path)) >= 2
                })
                .await;
            let c = status_counts(&path);
            let what = format!("{provider} {status}");
            assert!(errors(&c) >= 1, "{what}: {c:?}");
            let code = format!("Error: {status} ");
            for (s, _) in c.iter().filter(|(s, _)| s.starts_with("Error: ")) {
                if status != 429 {
                    assert!(s.starts_with(&code), "{what}: {s}");
                }
                assert!(!s.contains(KEY), "{what}: {s}");
            }
            if status == 401 || status == 403 {
                let echoed = c
                    .keys()
                    .find(|s| s.starts_with(&code))
                    .unwrap_or_else(|| panic!("{what}: {c:?}"));
                assert!(
                    echoed.contains(&mask),
                    "{what}: Meldung mit Maske: {echoed}"
                );
            }
            if status == 401 {
                assert!(ended, "{what}: der Lauf endet von selbst (K4-54)");
                assert_eq!(result["end"], "Completed", "{what}: {result}");
                assert_eq!(
                    echo.posts_to(endpoint(provider)) - before,
                    1,
                    "{what}: kein weiterer Request nach 401"
                );
                assert_eq!(errors(&c), 22, "{what}: {c:?}");
                assert_eq!(c.get("Pending"), None, "{what}: {c:?}");
                assert_eq!(result["requests"], 1, "{what}: {result}");
                let notices = result["notices"].as_array().unwrap();
                let name = match provider {
                    "anthropic" => "Anthropic",
                    "openai" => "OpenAI",
                    _ => "OpenRouter",
                };
                assert!(
                    notices
                        .iter()
                        .any(|n| n["de"].as_str().is_some_and(|t| t.starts_with(&format!(
                            "{name} hat den API-Schlüssel abgelehnt (HTTP 401)"
                        ))) && n["en"].as_str().is_some_and(|t| t.starts_with(name))),
                    "{what}: {result}"
                );
                assert_clean_value(&what, &result);
            }
            exports_and_diagnostics(&app, dir.path(), true).await;
            drop(app);
            assert_eq!(leaks(dir.path()), Vec::<(String, PathBuf)>::new(), "{what}");
        }
    }
}

fn assert_clean_value(what: &str, v: &Value) {
    let text = v.to_string();
    for f in forms() {
        assert!(!text.contains(&f), "{what} enthält {f:?}: {text}");
    }
}

// spec: AI-009 [M4]
// K4-102 im Vorschlagslauf (`ai.suggestRun`, Title-Vorschläge über OpenAI Responses): Echo bei 401, 403, 429, 500 →
// kein Schlüssel in Crawl-Datei samt `-wal`/`-shm`, Einstellungsordner, `AI:Request Log` und Diagnosepaket; das Ergebnis
// der Operation enthält ihn nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suggestion_run_echo_never_reaches_any_file() {
    let echo = Echo::start().await;
    for status in [401, 403, 429, 500] {
        echo.status.store(status, Ordering::SeqCst);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("suggest.ospider");
        suggest::crawl(&path, suggest::Inputs::Stored);
        let home = dir.path().join("home");
        let element = os_ai::tasks::suggest::Element::Title;
        let app = prepared_app(
            &home,
            &echo,
            "openai",
            element.task().as_str(),
            element.fields(),
        )
        .await;
        suggest::open_in(&app, &path);
        let before = echo.posts_to("/openai/v1/responses");
        let handle = call(
            &app,
            "ai.suggestRun",
            json!({"tasks": ["suggest-title"], "confirmed": true}),
        )
        .await
        .unwrap();
        // KEY-N4: Bei 401 endet der Lauf von selbst (K4-54); abbrechen nur bei 403/429/500.
        let (_, result) = finish_or_cancel(&app, &handle, || {
            status != 401 && echo.posts_to("/openai/v1/responses") >= before + 2
        })
        .await;
        let what = format!("suggest {status}");
        assert!(
            echo.posts_to("/openai/v1/responses") > before,
            "{what}: der Anbieter wurde gefragt"
        );
        assert_clean_value(&what, &result);
        exports_and_diagnostics(&app, dir.path(), false).await;
        drop(app);
        assert_eq!(leaks(dir.path()), Vec::<(String, PathBuf)>::new(), "{what}");
    }
}

// spec: AI-020 [M4]
// KEY-N1 a (08 AI-020, Nachtrag 01.12.2026, K4-54): Vorschlagslauf (Title und Meta Description über OpenAI Responses) mit
// abgelehntem Schlüssel → genau 1 Request am Anbieter über beide Elemente, der Lauf endet von selbst (`Completed`), kein
// Eintrag bleibt `Pending`, gesendete Einträge tragen `Error: 401 …` mit maskierter Meldung, die Meldung des Laufs nennt
// den Anbieter.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suggestion_run_ends_after_a_401() {
    let echo = Echo::start().await;
    echo.status.store(401, Ordering::SeqCst);
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    suggest::crawl(&path, suggest::Inputs::Stored);
    let home = dir.path().join("home");
    use os_ai::tasks::suggest::Element;
    let app = prepared_app(
        &home,
        &echo,
        "openai",
        Element::Title.task().as_str(),
        Element::Title.fields(),
    )
    .await;
    os_app::commands::ai_consent::consent_gate(&app)
        .unwrap()
        .grant(
            os_ai::policy::ConsentKey::new(
                "openai",
                Element::MetaDescription.task().as_str(),
                Element::MetaDescription.fields(),
            ),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    suggest::open_in(&app, &path);
    let before = echo.posts_to("/openai/v1/responses");
    let handle = call(
        &app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title", "suggest-meta"], "confirmed": true}),
    )
    .await
    .unwrap();
    let (ended, result) = finish_or_cancel(&app, &handle, || false).await;
    assert!(ended, "der Lauf endet von selbst");
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(
        echo.posts_to("/openai/v1/responses") - before,
        1,
        "kein weiterer Request nach 401: {result}"
    );
    assert_eq!(result["requests"], 1, "{result}");
    let mut rejected = 0;
    for e in result["elements"].as_array().unwrap() {
        for (status, n) in e["statuses"].as_object().unwrap() {
            assert_ne!(status, "Pending", "{result}");
            if status.starts_with("Error: ") {
                assert!(status.starts_with("Error: 401 "), "{status}");
                assert!(status.contains(&mask), "{status}");
                rejected += n.as_u64().unwrap();
            }
        }
    }
    assert!(
        rejected >= 2,
        "Einträge beider Elemente abgelehnt: {result}"
    );
    let notices = result["notices"].as_array().unwrap();
    assert_eq!(notices.len(), 1, "{result}");
    assert!(
        notices[0]["de"]
            .as_str()
            .unwrap()
            .starts_with("OpenAI hat den API-Schlüssel abgelehnt (HTTP 401)"),
        "{result}"
    );
    assert!(notices[0]["en"]
        .as_str()
        .unwrap()
        .starts_with("OpenAI rejected the API key (HTTP 401)"));
    assert_clean_value("ai.suggestRun", &result);
}

// spec: AI-009 [M4]
// KEY-N1 d: Ollama-Server-URL mit Benutzerinfo → die Fehlermeldung von „Verbinden“ (Konto-Antwort) und das Diagnosepaket
// enthalten weder Benutzer noch Passwort; die Einstellung im Einstellungsordner bleibt unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ollama_userinfo_never_in_messages_or_diagnostics() {
    let secret = "S3cretPw0rd77";
    let base = format!("http://olluser:{secret}@127.0.0.1:1");
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut s = os_model::settings::AppSettings::load(&home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(base.clone()),
            ..ProviderEndpoint::default()
        },
    );
    s.save(&home).unwrap();
    let app = support::app_with(&home, Arc::new(Keychain::default()));
    let view = connect(&app, "ollama").await;
    let acc = account(&view, "ollama");
    assert_eq!(acc["state"], "error", "{acc}");
    let error = acc["error"].to_string();
    assert!(
        !error.contains(secret) && !error.contains("olluser"),
        "{error}"
    );
    let zip_path = dir.path().join("diagnostics.zip");
    op(&app, "diag.bundle", json!({"dest": zip_path})).await;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut text = String::new();
        let _ = entry.read_to_string(&mut text);
        assert!(
            !text.contains(secret) && !text.contains("olluser:"),
            "{i}: {text}"
        );
    }
    drop(app);
    let stored = os_model::settings::AppSettings::load(&home).unwrap();
    assert_eq!(
        stored.ai_app.provider_endpoints["ollama"]
            .base_url
            .as_deref(),
        Some(base.as_str()),
        "gespeichert unverändert"
    );
}

// spec: AI-009 [M4]
// KEY-N3: Verbinden je Anbieter mit einer Modellliste, die einen Eintrag mit dem Schlüssel in der ID und einen mit dem
// Schlüssel im Anzeigenamen enthält → der vergiftete Eintrag fehlt (Modellzahl = Fixture + sauberer Zusatz), die Liste ist
// sonst vollständig; der Schlüssel steht in keiner Command-Antwort (`ai.accountsTest`, `ai.accountsList`), nicht im
// `Debug` der Konto-Ansicht, in keiner Diagnosenotiz und in keiner Datei des Einstellungsordners (Logs, Einstellungen).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn poisoned_model_lists_never_expose_the_key() {
    let echo = Echo::start().await;
    echo.poison.store(true, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    settings(&home, &echo);
    let app = support::app_with(&home, Arc::new(Keychain::default()));
    for (provider, fixture, extra) in [
        ("anthropic", "anthropic-models.json", 1),
        ("openai", "openai-models.json", 0),
        ("openrouter", "openrouter-models.json", 1),
    ] {
        save_key(&app, provider, KEY, true).await.unwrap();
        let view = connect(&app, provider).await;
        let acc = account(&view, provider);
        assert_eq!(acc["state"], "connected", "{acc}");
        let clean = support::fixture(fixture)["data"].as_array().unwrap().len() as u64;
        assert_eq!(acc["modelCount"], clean + extra, "{provider}: {acc}");
        assert_clean_value(&format!("ai.accountsTest {provider}"), &view);
    }
    let list = call(&app, "ai.accountsList", Value::Null).await.unwrap();
    assert_clean_value("ai.accountsList", &list);
    let debug = format!(
        "{:?}",
        os_app::commands::ai_accounts::accounts_view(&app).unwrap()
    );
    for f in forms() {
        assert!(!debug.contains(&f), "Debug enthält {f:?}");
    }
    let notes = os_ai::run::notes();
    for f in forms() {
        assert!(!notes.iter().any(|n| n.contains(&f)), "Notiz enthält {f:?}");
    }
    drop(app);
    assert_eq!(leaks(dir.path()), Vec::<(String, PathBuf)>::new());
}

// spec: AI-009 [M4]
// KEY-N5: Ollama-Server-URL mit Zugangsdaten hinter einem Proxy, der bei 401 die empfangenen Basic-Zugangsdaten
// zurückgibt → die Konto-Antworten (`ai.accountsTest`, `ai.accountsList`), `Debug`, Notizen und das entpackte
// Diagnosepaket enthalten weder Passwort noch `user:pass` noch die Base64-Form; die Einstellung bleibt unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ollama_proxy_echo_never_reaches_answers_or_diagnostics() {
    let (user, pass) = ("olluser", "S3cretPw0rd77");
    let creds = format!("{user}:{pass}");
    let b64 = os_ai::adapters::shared::base64_encode(creds.as_bytes());
    let echo = Echo::start().await;
    echo.status.store(401, Ordering::SeqCst);
    let host = echo.base.trim_start_matches("http://").to_string();
    let base = format!("http://{creds}@{host}/ollama");
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut s = os_model::settings::AppSettings::load(&home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(base.clone()),
            ..ProviderEndpoint::default()
        },
    );
    s.save(&home).unwrap();
    let app = support::app_with(&home, Arc::new(Keychain::default()));
    let view = connect(&app, "ollama").await;
    assert_eq!(account(&view, "ollama")["state"], "error", "{view}");
    let error = account(&view, "ollama")["error"].to_string();
    let list = call(&app, "ai.accountsList", Value::Null).await.unwrap();
    let debug = format!(
        "{:?}",
        os_app::commands::ai_accounts::accounts_view(&app).unwrap()
    );
    let zip_path = dir.path().join("diagnostics.zip");
    op(&app, "diag.bundle", json!({"dest": zip_path})).await;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let mut bundle = String::new();
    for i in 0..zip.len() {
        let _ = zip.by_index(i).unwrap().read_to_string(&mut bundle);
    }
    let notes = os_ai::run::notes().join("\n");
    for (what, text) in [
        ("Fehler", error.as_str()),
        ("Diagnosepaket", bundle.as_str()),
        ("Notizen", notes.as_str()),
    ] {
        for f in [pass, creds.as_str(), b64.as_str()] {
            assert!(!text.contains(f), "{what} enthält {f:?}: {text}");
        }
    }
    // Antwort und `Debug` der Konto-Ansicht: nur der Eingabewert `serverUrl` trägt die gespeicherte URL (offene Frage
    // KEY-N1 d); sonst kommen die Zugangsdaten nicht vor.
    for (what, text) in [("ai.accountsList", list.to_string()), ("Debug", debug)] {
        let without_setting = text.replace(&base, "");
        for f in [pass, creds.as_str(), b64.as_str()] {
            assert!(!without_setting.contains(f), "{what} enthält {f:?}: {text}");
        }
    }
    drop(app);
    let stored = os_model::settings::AppSettings::load(&home).unwrap();
    assert_eq!(
        stored.ai_app.provider_endpoints["ollama"]
            .base_url
            .as_deref(),
        Some(base.as_str())
    );
}
