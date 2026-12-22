//! fix-ai-weiterleitung (04 INTEG-161, 08 AI-009): Kein KI-Request folgt einer Weiterleitung. `reqwest` nimmt bei einem
//! fremden Host nur `Authorization` und Cookies weg, nicht `x-api-key`; bei 307/308 ginge auch der Inhalt mit. Je
//! Anbieter zeigt ein Testserver mit 301, 302, 307 und 308 auf einen zweiten; dieser darf keine Anfrage erhalten. Der
//! Client kommt wie im Produkt aus `ProviderSetup::from_store`. Fixture-Site und Frage aus `tests/fixtures/ai/decisions`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "run_support.rs"]
mod rs;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use os_ai::adapters::openrouter::{ApiKey, OpenRouterConfig};
use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::RunEnd;
use os_ai::embeddings::openai::{OpenAiEmbeddings, OpenRouterEmbeddings};
use os_ai::embeddings::EmbeddingProvider;
use os_ai::keys::AiKeyStore;
use os_ai::limits::AttemptFailure;
use os_ai::provider::{AiProvider, Input, ProviderError, Request};
use os_ai::run::{run_decisions, JobConfirmation, ProviderSetup};
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{AiAppSettings, ModelChoice, TaskModelConfig};
use rs::*;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const KEY: &str = "sk-TEST-REDIRECT-0123456789";
const STATUSES: [u16; 4] = [301, 302, 307, 308];
/// Anbieter, Pfad der Basis-URL, Modell und Endpunkt der Aufgabe `decision`.
const PROVIDERS: [(&str, &str, &str, &str); 4] = [
    ("openai", "/v1", "gpt-6-luna", "decisions"),
    ("anthropic", "", "claude-haiku-5-5", "messages"),
    (
        "openrouter",
        "/api/v1",
        "openai/gpt-6-luna",
        "chat-completions",
    ),
    ("ollama", "", "mock-llama", "chat-completions"),
];

/// HTTP-Server, der jede Anfrage zählt: mit `redirect` antwortet er 3xx auf den zweiten Server (der Text spiegelt den
/// Schlüssel), sonst 200 mit leerem Objekt.
struct Server {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn start(redirect: Option<(u16, String)>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (log, redirect) = (log.clone(), redirect.clone());
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let complete = |data: &[u8]| {
                        let text = String::from_utf8_lossy(data).to_ascii_lowercase();
                        text.split_once("\r\n\r\n").is_some_and(|(head, _)| {
                            let length: usize = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(0);
                            data.len() >= head.len() + 4 + length
                        })
                    };
                    while !complete(&data) {
                        match stream.read(&mut chunk).await {
                            Ok(n) if n > 0 => data.extend_from_slice(&chunk[..n]),
                            _ => return,
                        }
                    }
                    let line = String::from_utf8_lossy(&data);
                    let line = line.lines().next().unwrap_or("").to_string();
                    let path = line.split(' ').nth(1).unwrap_or("/").to_string();
                    log.lock().unwrap().push(line);
                    let (head, body) = match &redirect {
                        Some((status, target)) => (
                            format!("{status} Redirect\r\nlocation: {target}{path}"),
                            json!({"error": {"message": format!("moved, key {KEY}")}}).to_string(),
                        ),
                        None => ("200 OK".to_string(), "{}".to_string()),
                    };
                    let _ = stream
                        .write_all(
                            format!(
                                "HTTP/1.1 {head}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        Self { base, requests }
    }

    fn count(&self, method: &str) -> usize {
        let log = self.requests.lock().unwrap();
        log.iter().filter(|l| l.starts_with(method)).count()
    }
}

/// Zugang wie im Produkt: Schlüssel aus dem Speicher, Basis-URLs aus den App-Einstellungen.
fn setup(server: &Server) -> ProviderSetup {
    let secrets = Arc::new(MemorySecretStore::new());
    let mut settings = AiAppSettings::default();
    for (provider, path, ..) in PROVIDERS {
        secrets.set(&format!("ai.{provider}"), KEY);
        settings
            .provider_endpoints
            .entry(provider.into())
            .or_default()
            .base_url = Some(format!("{}{path}", server.base));
    }
    ProviderSetup::from_store(&AiKeyStore::new(secrets), &settings)
}

fn request(provider: &str, model: &str, endpoint: &str) -> Request {
    let decisions = endpoint == "decisions";
    Request {
        model: d01::model(
            provider,
            model,
            endpoint,
            d01::caps(decisions, true, provider == "ollama"),
        ),
        required: Default::default(),
        input: vec![Input::Text {
            text: "Seitentext".into(),
        }],
        instructions: "Test".into(),
        questions: if decisions {
            vec![d01::question("page-type").wire_json()]
        } else {
            Vec::new()
        },
        response_schema: None,
        max_tokens: Some(64),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    }
}

type Call<'a> = Pin<Box<dyn Future<Output = Option<ProviderError>> + 'a>>;

fn attempt<'a, T>(f: impl Future<Output = Result<T, AttemptFailure>> + 'a) -> Call<'a> {
    Box::pin(async move {
        f.await.err().map(|failure| {
            assert!(!failure.is_transient(), "keine Wiederholung: {failure:?}");
            assert!(!format!("{failure:?}").contains(KEY), "{failure:?}");
            failure.error
        })
    })
}

fn execute<'a>(provider: &'a dyn AiProvider, request: Request) -> Call<'a> {
    Box::pin(async move { provider.execute(request).await.err() })
}

// spec: INTEG-161
// spec: AI-009
// Jeder Aufruf jedes Anbieters (Lauf, Modellliste bzw. Verbindungstest, Kontostand, Tokenzählung, Embeddings) endet nach
// genau einem Request mit `Error: <Code> Weiterleitung nicht erlaubt`; der zweite Server erhält nichts.
#[tokio::test]
async fn no_provider_call_follows_a_redirect() {
    let texts = vec!["Seitentext".to_string()];
    let mut followed = Vec::new();
    for status in STATUSES {
        let target = Server::start(None).await;
        let source = Server::start(Some((status, target.base.clone()))).await;
        let setup = setup(&source);
        let set = setup.adapters();
        let anthropic = set.anthropic.as_ref().unwrap();
        let openrouter = set.openrouter.as_ref().unwrap();
        let ollama = set.ollama.as_ref().unwrap();
        let responses = set.responses.as_ref().unwrap();
        let decisions = set.decisions.as_ref().unwrap();
        let openai_embeddings = OpenAiEmbeddings::new(responses.http().clone());
        let openrouter_embeddings = OpenRouterEmbeddings::new(
            setup.client.clone(),
            OpenRouterConfig::new(ApiKey::new(KEY)).with_base_url(format!("{}/v1", source.base)),
        );
        let claude = request("anthropic", "claude-haiku-5-5", "messages");
        let calls: Vec<(&str, Call<'_>)> = vec![
            ("anthropic models", attempt(anthropic.list_models())),
            ("anthropic count", attempt(anthropic.count_tokens(&claude))),
            ("anthropic run", execute(anthropic, claude.clone())),
            ("openai models", attempt(responses.list_models())),
            (
                "openai responses",
                execute(responses, request("openai", "gpt-6-luna", "responses")),
            ),
            (
                "openai decisions",
                execute(decisions, request("openai", "gpt-6-luna", "decisions")),
            ),
            (
                "openai embeddings",
                attempt(openai_embeddings.embed("m", &texts, None)),
            ),
            ("openrouter models", attempt(openrouter.list_models())),
            ("openrouter balance", attempt(openrouter.key_balance())),
            (
                "openrouter run",
                execute(
                    openrouter,
                    request("openrouter", "openai/gpt-6-luna", "chat-completions"),
                ),
            ),
            (
                "openrouter embeddings",
                attempt(openrouter_embeddings.embed("m", &texts, None)),
            ),
            ("ollama models", attempt(ollama.list_models())),
            (
                "ollama run",
                execute(ollama, request("ollama", "mock-llama", "chat-completions")),
            ),
            (
                "ollama embeddings",
                attempt(ollama.embed("m", &texts, None)),
            ),
        ];
        for (name, call) in calls {
            let (sent, received) = (source.count(""), target.count(""));
            let error = call.await;
            assert_eq!(source.count("") - sent, 1, "{name} {status}: Requests");
            if target.count("") > received {
                followed.push(format!("{name} {status}"));
                continue;
            }
            assert_eq!(
                error.and_then(|e| e.status()).map(|s| s.to_string()),
                Some(format!("Error: {status} Weiterleitung nicht erlaubt")),
                "{name}"
            );
        }
    }
    assert!(
        followed.is_empty(),
        "Weiterleitung verfolgt: {}",
        followed.join(", ")
    );
}

// spec: INTEG-161
// spec: AI-020 [M4]
// Ein KI-Lauf je Anbieter: genau ein Request, der Eintrag endet mit der Meldung; eine eingestellte Ersatzliste wird nicht
// benutzt, der zweite Server erhält nichts.
#[tokio::test]
async fn a_run_ends_with_the_message_after_one_request() {
    for (provider, _, model, endpoint) in PROVIDERS {
        let target = Server::start(None).await;
        let source = Server::start(Some((307, target.base.clone()))).await;
        let choice = |provider: &str, model: &str, endpoint: &str| ModelChoice {
            provider: provider.into(),
            model: model.into(),
            endpoint: endpoint.into(),
        };
        let mut cfg = config(&[t_page_type()], 5_000_000);
        cfg.ai.tasks.insert(
            "decision".into(),
            TaskModelConfig {
                model: Some(choice(provider, model, endpoint)),
                fallback: PROVIDERS
                    .iter()
                    .filter(|p| p.0 != provider)
                    .map(|p| choice(p.0, p.2, p.3))
                    .collect(),
                ..Default::default()
            },
        );
        let mock = Mock::start().await;
        let ids: Vec<&str> = PROVIDERS.iter().map(|p| p.0).collect();
        let mut env = env(&mock, &ids, NO_CONFIRMATION);
        env.providers = setup(&source);
        let ollama = AvailableModel {
            model: d01::model(
                "ollama",
                "mock-llama",
                "chat-completions",
                d01::caps(false, true, true),
            ),
            max_output_tokens: None,
        };
        env.provider_states = d01::providers(&ids, vec![ollama]);
        env.task_settings = os_ai::catalog::choice::settings_from_profile(&cfg.ai.tasks).unwrap();
        let dir = tmp("redirect");
        let pages = &site_pages("site")[..1];
        let path = crawl_file(&dir.0, pages);
        let outcome = run_decisions(&env, job(&path, &cfg, pages, JobConfirmation::Confirmed))
            .await
            .unwrap();
        assert_eq!(outcome.end, RunEnd::Completed, "{provider}");
        assert_eq!(source.count("POST"), 1, "{provider}: ein Request");
        assert_eq!(target.count(""), 0, "{provider}: zweiter Server");
        let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly).unwrap();
        let status: String = file
            .conn()
            .query_row("SELECT status FROM ai_answers", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            status, "Error: 307 Weiterleitung nicht erlaubt",
            "{provider}"
        );
    }
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Stellen in `text`, an denen `needle` als eigenes Wort beginnt (`DriveClient::new` zählt nicht als `Client::new`).
fn words<'a>(text: &'a str, needle: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(needle).map(|(i, _)| i).filter(|i| {
        !text[..*i]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

// spec: INTEG-161
// Wächter über den Produktcode aller Crates und der App-Hülle: Ein HTTP-Client entsteht nur in `os_ai::http` (KI-Anbieter)
// und über `os_fetch::net::client_builder*`; wer Letzteres benutzt, nennt seine Weiterleitungsregel ausdrücklich. In os-ai
// gibt es keinen anderen Weg als `os_ai::http::client`.
#[test]
fn every_http_client_states_its_redirect_rule() {
    let root = d01::repo_root();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    sources(&root.join("apps/desktop/src-tauri/src"), &mut files);
    let (mut raw, mut open, mut builders) = (Vec::new(), Vec::new(), 0);
    for file in files {
        let rel = file
            .strip_prefix(&root)
            .unwrap()
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let text = std::fs::read_to_string(&file).unwrap();
        // Testcode am Dateiende baut eigene Clients gegen lokale Server.
        let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
        for needle in [
            "Client::builder(",
            "Client::new(",
            "Client::default(",
            "ClientBuilder::new(",
            "ClientBuilder::default(",
            "reqwest::get(",
        ] {
            for at in words(code, needle) {
                raw.push(rel.clone());
                let end = code[at..].find(".build()").map_or(code.len(), |e| at + e);
                // `net.rs` überlässt die Regel seinen Benutzern (unten geprüft).
                if rel != "crates/os-fetch/src/net.rs" && !code[at..end].contains(".redirect(") {
                    open.push(rel.clone());
                }
            }
        }
        if rel == "crates/os-fetch/src/net.rs" {
            // Definition; die Benutzung in derselben Datei steht unten im Muster `.redirect(`.
            assert!(code.contains(".redirect("), "{rel}");
            continue;
        }
        for needle in ["client_builder(", "client_builder_with_password("] {
            for at in words(code, needle) {
                if code[..at].ends_with("fn ") {
                    continue;
                }
                builders += 1;
                let end = code[at..].find(".build()").map_or(code.len(), |e| at + e);
                // Die App-Hülle bekommt den Builder des Updaters fertig aus `os_app::update::download`.
                if !code[at..end].contains(".redirect(") && !code[..at].ends_with("download::") {
                    open.push(rel.clone());
                }
            }
        }
    }
    raw.sort();
    raw.dedup();
    assert_eq!(
        raw,
        [
            "crates/os-ai/src/http.rs",
            // Nur in 1.1: `build_pinned` des Crawl-Abrufers (AGENT-020) baut den Client selbst, mit eigener Regel.
            "crates/os-fetch/src/client.rs",
            "crates/os-fetch/src/net.rs"
        ],
        "HTTP-Client am gemeinsamen Weg vorbei"
    );
    assert!(builders >= 6, "Suche greift nicht mehr: {builders}");
    assert!(open.is_empty(), "ohne Weiterleitungsregel: {open:?}");
    let http = std::fs::read_to_string(root.join("crates/os-ai/src/http.rs")).unwrap();
    assert!(http.contains(".redirect(reqwest::redirect::Policy::none())"));
}
