//! Fix `fix/ai-key-echo` (K4-102, K4-54 (a)), Adapterebene: Ein Anbieter spiegelt den gesendeten Schlüssel in jedem Feld
//! seiner Fehlerantwort (Meldung, `type`/`code`, Request-ID-Header und -Feld). Kein Ergebnis eines Adapters – Fehler,
//! Antwort, `Debug` des Adapters samt Sperrgrund – enthält danach den Schlüssel, in keiner Form (ganz, URL-kodiert, letzte
//! 12 Zeichen). Geprüft für Anthropic, OpenAI (HTTP-Schicht von Responses, Decisions und Embeddings) und OpenRouter (Chat,
//! `/models`, `/key`, Embeddings), je HTTP 401, 403, 429 und 500 sowie Refusal-Text, Weiterleitung auf eine URL mit dem
//! Schlüssel, abgebrochene Antwort und Zeitüberschreitung. Dazu K4-54 (a): Nach HTTP 401 geht an diesen Anbieter kein
//! weiterer Request hinaus; nach 403 schon (engste Lesart). Lokaler Echo-Server auf Loopback (der ai-mock spiegelt keine
//! Schlüssel); nur erkennbare Testwerte `sk-TEST-…`.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig};
use os_ai::adapters::openai_responses::{OpenAiAccount, OpenAiConfig, OpenAiHttp, OpenAiResponses};
use os_ai::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig};
use os_ai::embeddings::openai::{OpenAiEmbeddings, OpenRouterEmbeddings};
use os_ai::embeddings::EmbeddingProvider;
use os_ai::provider::{AiProvider, Capabilities, CapabilitySource, Input, Model, Request};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Testschlüssel mit Zeichen, die die URL-Kodierung verändert.
const KEY: &str = "sk-TEST-FIXKEY+/=echo0123456789abcXYZ";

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

/// Alle Formen, in denen der Schlüssel nirgends stehen darf.
fn forms() -> Vec<String> {
    vec![KEY.to_string(), tail12(), encoded(KEY)]
}

fn assert_clean(what: &str, text: &str) {
    for f in forms() {
        assert!(!text.contains(&f), "{what} enthält {f:?}: {text}");
    }
}

/// Meldung mit dem gespiegelten Schlüssel in allen Formen.
fn echo_message(key: &str) -> String {
    let c: Vec<char> = key.chars().collect();
    let tail: String = c[c.len().saturating_sub(12)..].iter().collect();
    format!(
        "Incorrect API key provided: {key} |   {key}   | Bearer {key} | {} | …{tail}",
        encoded(key)
    )
}

/// Antwortart des Echo-Servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Fehlerantwort mit diesem Status; jedes Feld spiegelt den Schlüssel.
    Status(u16),
    /// OpenRouter-Refusal (403, `error.type = "refusal"`) mit gespiegeltem Schlüssel im Text.
    Refusal,
    /// 307 auf eine nicht erreichbare URL, die den Schlüssel im Pfad und in der Query trägt.
    Redirect,
    /// 200 mit `content-length` größer als der Körper, dann Verbindungsende.
    Truncated,
    /// Antwortet nie (Zeitüberschreitung des Clients).
    Hang,
    /// HTTP 200 ohne Request-ID-Header; jedes Begleitfeld der Antwort (Refusal, Grund, `id`, Modell, `provider`, …)
    /// spiegelt den Schlüssel (KEY-N2). Variante 0: Refusal, Variante 1: Abbruch mit Grund.
    Success(u8),
}

/// Körper einer 2xx-Antwort je Pfad (KEY-N2).
fn success_body(path: &str, key: &str, variant: u8) -> serde_json::Value {
    let echo = echo_message(key);
    let kind = format!("type-{key}");
    match path {
        "/openai/v1/responses" if variant == 1 => json!({
            "id": key, "model": key, "status": "incomplete",
            "incomplete_details": {"reason": kind}, "output": []}),
        "/openai/v1/responses" => json!({
            "id": key, "model": key, "status": "completed", "system_fingerprint": key,
            "output": [{"type": "message", "content": [{"type": "refusal", "refusal": echo}]}]}),
        "/openai/v1/decisions" => json!({
            "id": key, "model": key,
            "answers": [{"name": "q_refusal", "type": "refusal", "refusal": echo},
                        {"name": "q_kind", "type": kind}]}),
        "/openrouter/api/v1/chat/completions" => json!({
            "id": key, "model": key, "provider": key, "system_fingerprint": key,
            "choices": [{"finish_reason": kind, "native_finish_reason": key,
                         "message": {"role": "assistant", "content": null, "refusal": echo}}]}),
        "/openrouter/api/v1/key" => {
            json!({"data": {"label": key, "limit": 10, "limit_remaining": 5,
                                                     "limit_reset": echo, "usage": 1}})
        }
        "/anthropic/v1/messages" => json!({
            "id": key, "request_id": key, "model": key, "type": "message", "role": "assistant",
            "stop_reason": "refusal", "stop_details": {"category": echo}, "content": []}),
        // KEY-N3: Modelllisten mit einem sauberen Eintrag (Name mit Schlüssel) und einem mit Schlüssel in der ID.
        "/anthropic/v1/models" => json!({"has_more": false, "data": [
            {"id": "clean-claude", "display_name": format!("Clean {key}")},
            {"id": format!("claude-{key}"), "display_name": "Poisoned"}]}),
        "/openrouter/api/v1/models" => json!({"data": [
            {"id": "fx/clean", "name": format!("Clean {key}"), "pricing": {"prompt": "0.000001", "completion": "0.000002"}},
            {"id": format!("fx/{}", encoded(key)), "name": "Poisoned", "pricing": {"prompt": "0", "completion": "0"}}]}),
        "/openai/v1/models" => json!({"object": "list", "data": [
            {"id": "gpt-clean", "object": "model"},
            {"id": format!("gpt-{}", &key[key.len() - 9..]), "object": "model"}]}),
        _ => json!({"id": key, "model": key}),
    }
}

struct Echo {
    base: String,
    mode: Arc<Mutex<Mode>>,
    hits: Arc<AtomicUsize>,
}

impl Echo {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mode = Arc::new(Mutex::new(Mode::Status(401)));
        let hits = Arc::new(AtomicUsize::new(0));
        let (m, h) = (mode.clone(), hits.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let (m, h) = (m.clone(), h.clone());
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
                    h.fetch_add(1, Ordering::SeqCst);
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
                    let mode = *m.lock().unwrap();
                    let reply = match mode {
                        Mode::Hang => {
                            tokio::time::sleep(Duration::from_secs(30)).await;
                            return;
                        }
                        Mode::Redirect => format!(
                            "HTTP/1.1 307 X\r\nlocation: http://127.0.0.1:1/{}/x?key={}&raw={key}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                            encoded(&key),
                            encoded(&key)
                        ),
                        Mode::Truncated => format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 4096\r\nrequest-id: {key}\r\nx-request-id: {key}\r\nx-generation-id: {key}\r\nconnection: close\r\n\r\n{{\"id\": \"{key}\", \"output\": [{{\"text\": \"{key}"
                        ),
                        Mode::Success(variant) => {
                            let path = head
                                .lines()
                                .next()
                                .and_then(|l| l.split(' ').nth(1))
                                .unwrap_or("")
                                .split('?')
                                .next()
                                .unwrap_or("")
                                .to_string();
                            let body = success_body(&path, &key, variant).to_string();
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            )
                        }
                        Mode::Status(_) | Mode::Refusal => {
                            let (status, kind) = match mode {
                                Mode::Refusal => (403, "refusal".to_string()),
                                Mode::Status(s) => (s, format!("type-{key}")),
                                _ => unreachable!(),
                            };
                            let body = json!({
                                "type": "error",
                                "request_id": key,
                                "id": key,
                                "error": {"type": kind, "code": key, "message": echo_message(&key),
                                          "details": {"error_code": key}},
                            })
                            .to_string();
                            format!(
                                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nrequest-id: {key}\r\nx-request-id: {key}\r\nx-generation-id: {key}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            )
                        }
                    };
                    let _ = sock.write_all(reply.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        Self { base, mode, hits }
    }

    fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap()
}

fn model(provider: &str, endpoint: &str) -> Model {
    Model {
        provider: provider.into(),
        id: "mock-model".into(),
        endpoint: endpoint.into(),
        capabilities: Capabilities {
            text: true,
            structured_output: true,
            ..Capabilities::default()
        },
        capability_source: CapabilitySource::ModelCatalog,
        reasoning_levels: Vec::new(),
    }
}

fn request(provider: &str, endpoint: &str) -> Request {
    Request {
        model: model(provider, endpoint),
        required: Capabilities {
            text: true,
            ..Capabilities::default()
        },
        input: vec![Input::Text {
            text: "Seite".into(),
        }],
        instructions: "Antworte knapp.".into(),
        questions: Vec::new(),
        response_schema: None,
        max_tokens: Some(64),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    }
}

fn anthropic(echo: &Echo) -> AnthropicAdapter {
    AnthropicAdapter::new(
        client(),
        AnthropicConfig::new(os_ai::adapters::anthropic::ApiKey::new(KEY))
            .with_base_url(format!("{}/anthropic", echo.base)),
    )
}

fn openrouter_config(echo: &Echo) -> OpenRouterConfig {
    OpenRouterConfig::new(os_ai::adapters::openrouter::ApiKey::new(KEY))
        .with_base_url(format!("{}/openrouter/api/v1", echo.base))
}

fn openai_http(echo: &Echo) -> OpenAiHttp {
    OpenAiHttp::new(
        client(),
        OpenAiConfig::new(os_ai::adapters::openai_responses::ApiKey::new(KEY))
            .with_base_url(format!("{}/openai/v1", echo.base)),
        OpenAiAccount::new(),
    )
}

/// Alle Wege eines Anbieters einmal im aktuellen Modus; liefert die Texte aller Ergebnisse (`Debug`).
async fn all_paths(echo: &Echo) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // Anthropic: Messages, Modellliste, Tokenzählung.
    let a = anthropic(echo);
    let r = request("anthropic", "messages");
    out.push((
        "anthropic send".into(),
        format!("{:?}", a.send(&r, None).await),
    ));
    out.push((
        "anthropic execute_detailed".into(),
        format!("{:?}", a.execute_detailed(r.clone()).await),
    ));
    out.push((
        "anthropic models".into(),
        format!("{:?}", a.list_models().await),
    ));
    out.push((
        "anthropic count".into(),
        format!("{:?}", a.count_tokens(&r).await),
    ));
    out.push(("anthropic Debug".into(), format!("{a:?}")));
    // OpenRouter: Chat, Modellliste, Kontostand, Embeddings.
    let o = OpenRouterAdapter::new(client(), openrouter_config(echo));
    let r = request("openrouter", "chat-completions");
    out.push((
        "openrouter send".into(),
        format!("{:?}", o.send(&r, None).await),
    ));
    out.push((
        "openrouter execute_detailed".into(),
        format!("{:?}", o.execute_detailed(r.clone()).await),
    ));
    out.push((
        "openrouter models".into(),
        format!("{:?}", o.list_models().await),
    ));
    out.push((
        "openrouter key".into(),
        format!("{:?}", o.key_balance().await),
    ));
    out.push(("openrouter Debug".into(), format!("{o:?}")));
    let oe = OpenRouterEmbeddings::new(client(), openrouter_config(echo));
    let texts = vec!["a".to_string()];
    out.push((
        "openrouter embeddings".into(),
        format!("{:?}", oe.embed("mock-embed", &texts, None).await),
    ));
    out.push(("openrouter embeddings Debug".into(), format!("{oe:?}")));
    // OpenAI: Responses (gemeinsame HTTP-Schicht mit Decisions), Modelllisten beider Adapter, Embeddings.
    let http = openai_http(echo);
    let resp = OpenAiResponses::new(http.clone());
    let r = request("openai", "responses");
    out.push((
        "openai responses send".into(),
        format!("{:?}", resp.send(&r, None, None).await),
    ));
    out.push((
        "openai responses execute_detailed".into(),
        format!("{:?}", resp.execute_detailed(r.clone()).await),
    ));
    out.push((
        "openai responses models".into(),
        format!("{:?}", resp.list_models().await),
    ));
    let dec = os_ai::adapters::openai_decisions::OpenAiDecisions::new(openai_http(echo));
    out.push((
        "openai decisions models".into(),
        format!("{:?}", dec.list_models().await),
    ));
    let emb = OpenAiEmbeddings::new(openai_http(echo));
    out.push((
        "openai embeddings".into(),
        format!("{:?}", emb.embed("mock-embed", &texts, None).await),
    ));
    out.push(("openai http Debug".into(), format!("{http:?}")));
    out.push(("openai embeddings Debug".into(), format!("{emb:?}")));
    out
}

// spec: AI-009 [M4]
// K4-102: HTTP 401, 403, 429 und 500 mit dem Schlüssel in Meldung, `error.type`, `error.code`, Request-ID-Header und -Feld
// → kein Adapterergebnis und kein `Debug` (auch nicht der Sperrgrund) enthält den Schlüssel in irgendeiner Form.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn provider_errors_never_carry_the_key() {
    let echo = Echo::start().await;
    for status in [401, 403, 429, 500, 402] {
        echo.set(Mode::Status(status));
        for (what, text) in all_paths(&echo).await {
            assert_clean(&format!("{status} {what}"), &text);
        }
    }
    // Die Meldung des Anbieters bleibt lesbar, nur der Schlüssel ist maskiert (INTEG-001: `Fehler: 401 <Meldung>`).
    echo.set(Mode::Status(401));
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    let failure = anthropic(&echo)
        .send(&request("anthropic", "messages"), None)
        .await
        .unwrap_err();
    let status = failure.error.status().unwrap().to_string();
    assert!(
        status.starts_with("Error: 401 Incorrect API key provided: "),
        "{status}"
    );
    assert!(status.contains(&mask), "{status}");
    assert!(echo.hits() > 0, "der Echo-Server wurde gefragt");
}

// spec: AI-009 [M4]
// K4-102: Refusal-Text (OpenRouter Form b), Weiterleitung auf eine URL mit dem Schlüssel, abgebrochene Antwort und
// Zeitüberschreitung → kein Ergebnis enthält den Schlüssel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refusal_redirect_truncation_and_timeout_never_carry_the_key() {
    let echo = Echo::start().await;
    for mode in [Mode::Refusal, Mode::Redirect, Mode::Truncated, Mode::Hang] {
        echo.set(mode);
        for (what, text) in all_paths(&echo).await {
            assert_clean(&format!("{mode:?} {what}"), &text);
        }
    }
}

// spec: AI-020 [M4]
// K4-54 (a): Nach HTTP 401 merkt sich der Adapter die Kontoablehnung mit der maskierten Meldung (Status
// `Error: 401 <Meldung>` für den Laufrahmen, der danach nichts mehr sendet); OpenAI teilt sie über das Konto zwischen
// Responses und Decisions. Nach 403 (ohne Refusal) gilt das in der engsten Lesart nicht. Ein neuer Lauf (`reset`) beginnt
// ohne Ablehnung. Der Adapter selbst sperrt nicht (bestehende Adaptertests senden nach einem 401 weiter).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_401_is_recorded_as_account_rejection() {
    let echo = Echo::start().await;
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    echo.set(Mode::Status(401));
    let a = anthropic(&echo);
    let _ = a.send(&request("anthropic", "messages"), None).await;
    let rejection = a.quota().rejection().expect("401 gemerkt");
    let status = rejection.status().to_string();
    assert!(
        status.starts_with("Error: 401 Incorrect API key provided: "),
        "{status}"
    );
    assert!(status.contains(&mask), "{status}");
    assert_clean("Rejection", &format!("{rejection:?}"));
    a.quota().reset();
    assert!(a.quota().rejection().is_none(), "neuer Lauf ohne Ablehnung");

    let o = OpenRouterAdapter::new(client(), openrouter_config(&echo));
    let _ = o
        .send(&request("openrouter", "chat-completions"), None)
        .await;
    assert!(o.quota().rejection().is_some());

    let resp = OpenAiResponses::new(openai_http(&echo));
    let dec = os_ai::adapters::openai_decisions::OpenAiDecisions::new(resp.http().clone());
    let _ = resp.send(&request("openai", "responses"), None, None).await;
    assert!(
        dec.http().account().rejection().is_some(),
        "Konto gemeinsam"
    );

    for status in [403, 429, 500] {
        echo.set(Mode::Status(status));
        let a = anthropic(&echo);
        let _ = a.send(&request("anthropic", "messages"), None).await;
        assert!(
            a.quota().rejection().is_none(),
            "{status} ist keine Kontoablehnung"
        );
    }
}

// spec: AI-009 [M4]
// KEY-N1 d: Ollama-Server-URL mit Benutzerinfo (`http://user:pass@host`) – Meldung „nicht erreichbar“, Hinweis-URL und
// Transporttext eines Versuchs enthalten weder Benutzer noch Passwort, sondern die Maske; gespeichert bleibt die URL
// (Konfiguration) unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ollama_userinfo_never_appears_in_messages() {
    use os_ai::adapters::ollama::{
        display_url, unreachable_message, ConnectionError, OllamaAdapter, OllamaConfig,
        USERINFO_MASK,
    };
    let secret = "S3cretPw0rd77";
    let base = format!("http://olluser:{secret}@127.0.0.1:1");
    assert_eq!(
        display_url(&base),
        format!("http://{USERINFO_MASK}@127.0.0.1:1")
    );
    assert_eq!(
        display_url("http://127.0.0.1:11434"),
        "http://127.0.0.1:11434"
    );
    assert!(!unreachable_message(&base).contains(secret));
    let a = OllamaAdapter::new(client(), OllamaConfig::new().with_base_url(base.clone()));
    assert_eq!(a.config().base_url, base, "gespeichert unverändert");
    let texts = [
        match a.connect().await {
            Err(ConnectionError::Unreachable { message } | ConnectionError::Failed { message }) => {
                message
            }
            Ok(_) => panic!("Port 1 ist nicht erreichbar"),
        },
        format!("{:?}", a.send(&request("ollama", "chat"), None).await),
        a.unreachable_message(),
    ];
    for t in texts {
        assert!(!t.contains(secret) && !t.contains("olluser"), "{t}");
    }
}

// spec: AI-009 [M4]
// KEY-N2 (Vermutung 1 und 3): OpenAI Responses, HTTP 200 ohne `x-request-id` – Refusal-Text, Abbruchgrund und die
// Ersatz-Request-ID aus der Antwort-`id` tragen den Schlüssel → maskiert (Maske sichtbar, Text nicht verworfen).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn success_openai_responses_never_carry_the_key() {
    let echo = Echo::start().await;
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    for variant in [0u8, 1] {
        echo.set(Mode::Success(variant));
        let resp = OpenAiResponses::new(openai_http(&echo));
        let r = request("openai", "responses");
        let reply = resp.send(&r, None, None).await.expect("200");
        assert_eq!(
            reply.provider_request_id.as_deref(),
            Some(mask.as_str()),
            "Ersatz-id"
        );
        let text = format!("{reply:?}");
        assert_clean(&format!("responses {variant}"), &text);
        let detailed = format!("{:?}", resp.execute_detailed(r).await);
        assert_clean(&format!("responses detailed {variant}"), &detailed);
    }
}

// spec: AI-009 [M4]
// KEY-N2 (Vermutung 2 und 3): OpenAI Decisions, HTTP 200 ohne `x-request-id` – Refusal-Grund, Lesefehler mit
// unbekanntem `type` (Anbietertext) und Ersatz-Request-ID tragen den Schlüssel → maskiert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn success_openai_decisions_never_carry_the_key() {
    use os_ai::adapters::openai_decisions::{DecisionInput, OpenAiDecisions, Question};
    let echo = Echo::start().await;
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    echo.set(Mode::Success(0));
    let dec = OpenAiDecisions::new(openai_http(&echo));
    let reply = dec
        .send(
            "gpt-6-luna",
            &DecisionInput::text("Seite"),
            &[
                Question::predicate("q_refusal", "Ist das eine Produktseite?"),
                Question::predicate("q_kind", "Ist sie lieferbar?"),
            ],
            None,
        )
        .await
        .expect("200");
    assert_eq!(
        reply.provider_request_id.as_deref(),
        Some(mask.as_str()),
        "Ersatz-id"
    );
    let text = format!("{reply:?}");
    assert_clean("decisions", &text);
    assert!(
        text.contains("Incorrect API key provided: "),
        "Grund bleibt lesbar: {text}"
    );
}

// spec: AI-009 [M4]
// KEY-N2 (systematisch): OpenRouter (Refusal, `finish_reason`, Ersatz-`id`, `model`/`provider`/`system_fingerprint`,
// `limit_reset` und `label` von `/key`) und Anthropic (Refusal-Kategorie, `request_id` im Körper, `model`) bei HTTP 200.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn success_openrouter_and_anthropic_never_carry_the_key() {
    let echo = Echo::start().await;
    echo.set(Mode::Success(0));
    let o = OpenRouterAdapter::new(client(), openrouter_config(&echo));
    let reply = o
        .send(&request("openrouter", "chat-completions"), None)
        .await;
    assert_clean("openrouter", &format!("{reply:?}"));
    assert_clean("openrouter key", &format!("{:?}", o.key_balance().await));
    let a = anthropic(&echo);
    let reply = a.send(&request("anthropic", "messages"), None).await;
    assert_clean("anthropic", &format!("{reply:?}"));
}

// spec: AI-009 [M4]
// KEY-N3: Modelllisten je Anbieter mit einem sauberen Eintrag (Anzeigename mit Schlüssel) und einem Eintrag, dessen ID den
// Schlüssel enthält (Anthropic ganz, OpenRouter URL-kodiert, OpenAI als Teilstück aus 9 Zeichen) → sauberer Eintrag da, Name
// maskiert, vergifteter Eintrag verworfen (auch im Modell-Cache des Adapters); Ergebnisse, `Debug` und Diagnosenotizen
// ohne Schlüssel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn model_lists_drop_ids_with_the_key_and_mask_names() {
    use os_ai::adapters::openai_decisions::OpenAiDecisions;
    let echo = Echo::start().await;
    echo.set(Mode::Success(2));
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();

    let a = anthropic(&echo);
    let models = a.list_models().await.expect("Liste");
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["clean-claude"]);
    assert_eq!(
        models[0].display_name.as_deref(),
        Some(format!("Clean {mask}").as_str())
    );
    assert!(a.cached_model(&format!("claude-{KEY}")).is_none());
    assert_clean("anthropic models", &format!("{models:?} {a:?}"));

    let o = OpenRouterAdapter::new(client(), openrouter_config(&echo));
    let models = o.list_models().await.expect("Liste");
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fx/clean"]);
    assert_eq!(
        models[0].name.as_deref(),
        Some(format!("Clean {mask}").as_str())
    );
    assert_clean("openrouter models", &format!("{models:?}"));

    let resp = OpenAiResponses::new(openai_http(&echo));
    let dec = OpenAiDecisions::new(openai_http(&echo));
    for list in [resp.list_models().await, dec.list_models().await] {
        let list = list.expect("Liste");
        let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["gpt-clean"]);
    }
    let notes = os_ai::run::notes();
    assert_clean("Notizen", &format!("{notes:?}"));
    for provider in ["anthropic", "openrouter", "openai"] {
        assert!(
            notes
                .iter()
                .any(|n| n.starts_with(&format!("Modellliste {provider}: 1 "))),
            "{notes:?}"
        );
    }
}
