//! Fix `fix/ai-key-echo`, Nacharbeit KEY-N5: (1) Befund B-4 der Abnahme – OpenAI Responses mit `status: "incomplete"`:
//! Der Abbruchgrund aus `incomplete_details.reason` geht maskiert in `run_structured` (`response incomplete (<grund>)`).
//! (2) Ollama-Server-URL mit Zugangsdaten (`http://user:pass@host`): Die Zugangsdaten erreichen weder den Cache-Schlüssel
//! (`ai_cache.endpoint` in der Crawl-Datei samt `-wal`/`-shm`) noch `Debug` noch Fehlertexte – auch nicht, wenn ein Proxy
//! sie zurückgibt (`user:pass`, Passwort allein, `Basic <base64>`, Base64 allein). Ohne Benutzerinfo bleibt der
//! Cache-Schlüssel wie bisher. Lokaler Echo-Server auf Loopback; nur Testwerte.
use std::path::Path;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;

use os_ai::adapters::ollama::{OllamaAdapter, OllamaConfig};
use os_ai::adapters::openai_responses::{OpenAiAccount, OpenAiConfig, OpenAiHttp, OpenAiResponses};
use os_ai::cache::{CacheOptions, ResultCache};
use os_ai::embeddings::{
    embed_texts, EmbeddingKey, EmbeddingProvider, EmbeddingSettings, StoredEmbeddingCache,
};
use os_ai::limits::{Limiter, LimitsConfig, TokioClock};
use os_ai::provider::{AiProvider, Capabilities, CapabilitySource, Input, Model, Request};
use os_ai::schema::{RepairAttempts, ResponseSchema};
use os_model::time::{IdSource, SeededIds};
use os_model::{CrawlConfig, CrawlMode, Timestamp};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const USER: &str = "olluser";
const PASS: &str = "S3cretPw0rd77";
const KEY: &str = "sk-TEST-FIXN5+/=incomplete0123456789";

fn b64(text: &str) -> String {
    os_ai::adapters::shared::base64_encode(text.as_bytes())
}

/// Formen, in denen die Zugangsdaten nirgends stehen dürfen.
fn forms() -> Vec<String> {
    vec![
        PASS.to_string(),
        format!("{USER}:{PASS}"),
        b64(&format!("{USER}:{PASS}")),
    ]
}

fn assert_clean(what: &str, text: &str) {
    for f in forms() {
        assert!(!text.contains(&f), "{what} enthält {f:?}: {text}");
    }
}

/// Echo-Server: `status` 200 → Ollama-Antworten bzw. OpenAI-Responses `incomplete` mit Schlüssel im Grund; sonst Status
/// mit einem Körper, der wie ein Proxy die Zugangsdaten in allen Formen zurückgibt.
async fn echo(status: Arc<AtomicU16>) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let status = status.clone();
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
                    .to_string();
                let auth = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .starts_with("authorization:")
                            .then(|| l[14..].trim().to_string())
                    })
                    .unwrap_or_default();
                let code = status.load(Ordering::SeqCst);
                let body = if code != 200 {
                    let creds = format!("{USER}:{PASS}");
                    json!({"error": format!(
                        "proxy rejected {auth} | Basic {} | {} | {creds} | password {PASS}",
                        b64(&creds), b64(&creds)
                    )})
                } else if path.starts_with("/openai/v1/responses") {
                    json!({"id": "resp_1", "status": "incomplete",
                           "incomplete_details": {"reason": format!("content_filter {KEY}")}, "output": []})
                } else if path.starts_with("/api/embed") {
                    json!({"embeddings": [[1.0, 0.0, 0.0, 0.0]], "prompt_eval_count": 3})
                } else if path.starts_with("/api/tags") {
                    json!({"models": [{"name": "mock-embed", "model": "mock-embed"}]})
                } else {
                    json!({"message": {"role": "assistant", "content": "{}"}, "done": true})
                };
                let body = body.to_string();
                let reply = format!(
                    "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    base
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

fn now() -> Timestamp {
    Timestamp::from_db("2026-12-01T06:00:00.000Z").unwrap()
}

fn crawl(dir: &Path) -> CrawlFile {
    let init = CrawlInit {
        crawl_id: SeededIds::new(5).new_crawl_id(now()),
        mode: CrawlMode::Spider,
        start_url: Some("http://ai.test:8080/".into()),
        list_source: None,
        project: "KEY-N5".into(),
        name: "n5".into(),
        config: CrawlConfig::default(),
        created_at: now(),
    };
    CrawlFile::create(&dir.join("n5.ospider"), &init, StorageProfile::default()).unwrap()
}

fn files_containing(dir: &Path, needle: &str) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_file()
            && std::fs::read(&p)
                .map(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
                .unwrap_or(false)
        {
            out.push(p);
        }
    }
    out
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "fix-key-echo-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn request(provider: &str, endpoint: &str) -> Request {
    Request {
        model: Model {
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
        },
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

fn limiter() -> Limiter {
    Limiter::new(LimitsConfig::default(), Arc::new(TokioClock::new()))
}

// spec: AI-009 [M4]
// KEY-N5 (1), Befund B-4: OpenAI Responses `status: "incomplete"` mit dem Schlüssel in `incomplete_details.reason` →
// `run_structured` liefert den Grund nur maskiert (Fehler, Protokolldaten, `Debug`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incomplete_reason_is_masked_in_run_structured() {
    let status = Arc::new(AtomicU16::new(200));
    let base = echo(status).await;
    let http = OpenAiHttp::new(
        client(),
        OpenAiConfig::new(os_ai::adapters::openai_responses::ApiKey::new(KEY))
            .with_base_url(format!("http://{base}/openai/v1")),
        OpenAiAccount::new(),
    );
    let resp = OpenAiResponses::new(http);
    let schema = ResponseSchema::new(
        json!({"type": "object", "properties": {"ok": {"type": "boolean"}},
        "required": ["ok"], "additionalProperties": false}),
    )
    .unwrap();
    let run = resp
        .run_structured(
            &limiter(),
            &request("openai", "responses"),
            &schema,
            RepairAttempts::new(1).unwrap(),
            10,
        )
        .await;
    let text = format!("{run:?}");
    let mask = os_ai::keys::ApiKeySecret::new(KEY).unwrap().masked();
    assert!(!text.contains(KEY), "{text}");
    assert!(!text.contains("incomplete0123456789"), "{text}");
    assert!(text.contains(&format!("content_filter {mask}")), "{text}");
}

// spec: AI-009 [M4]
// KEY-N5 (2): Embeddings über Ollama mit `http://user:pass@host` in die Crawl-Datei (`ai_cache`) → der Cache-Schlüssel
// trägt die URL ohne Benutzerinfo; Crawl-Datei samt `-wal`/`-shm` und `Debug` enthalten weder Passwort noch `user:pass`
// noch die Base64-Form. Ohne Benutzerinfo ist der Schlüssel unverändert (gleich `endpoint_url`, bestehender Cache bleibt).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ollama_credentials_never_reach_the_crawl_file() {
    let status = Arc::new(AtomicU16::new(200));
    let host = echo(status).await;
    let with_creds = OllamaAdapter::new(
        client(),
        OllamaConfig::new().with_base_url(format!("http://{USER}:{PASS}@{host}")),
    );
    let plain = OllamaAdapter::new(
        client(),
        OllamaConfig::new().with_base_url(format!("http://{host}")),
    );
    let settings = EmbeddingSettings::new("mock-embed");
    let key = EmbeddingKey::new(&with_creds, &settings, "Seite");
    assert_eq!(key.endpoint, format!("http://{host}/api/embed"));
    let unchanged = EmbeddingKey::new(&plain, &settings, "Seite");
    assert_eq!(
        unchanged.endpoint,
        plain.endpoint_url(),
        "Schlüssel ohne Benutzerinfo wie bisher"
    );
    assert_eq!(unchanged.endpoint, format!("http://{host}/api/embed"));
    assert_eq!(
        key, unchanged,
        "gleicher Cache-Eintrag mit und ohne Zugangsdaten"
    );

    let dir = tmp("n5-cache");
    {
        let file = crawl(&dir);
        let results = ResultCache::new(file.conn(), CacheOptions::default());
        let cache = StoredEmbeddingCache::new(&results, "embedding-prompt-1", "1", now());
        let run = embed_texts(
            &with_creds,
            &limiter(),
            &cache,
            &settings,
            &["Seite mit Text".to_string()],
        )
        .await
        .unwrap();
        assert_eq!(run.results[0].status, os_ai::AiStatus::Success);
        assert_eq!(results.stats().unwrap().entries, 1);
        assert_clean(
            "Debug",
            &format!("{with_creds:?} {:?}", with_creds.config()),
        );
        // Datei offen lassen, damit `-wal`/`-shm` beim Scan bestehen.
        for f in forms() {
            assert_eq!(
                files_containing(&dir, &f),
                Vec::<std::path::PathBuf>::new(),
                "{f}"
            );
        }
    }
    for f in forms() {
        assert_eq!(
            files_containing(&dir, &f),
            Vec::<std::path::PathBuf>::new(),
            "{f}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// spec: AI-009 [M4]
// KEY-N5 (2): Ein Proxy gibt bei 401 bzw. 407 die empfangenen Zugangsdaten zurück (`Basic <base64>`, Base64 allein,
// `user:pass`, Passwort allein) → Modellliste, Chat und Embeddings von Ollama liefern Fehler ohne Zugangsdaten; die
// Meldung bleibt sonst lesbar.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ollama_proxy_echo_never_carries_credentials() {
    let status = Arc::new(AtomicU16::new(401));
    let host = echo(status.clone()).await;
    let a = OllamaAdapter::new(
        client(),
        OllamaConfig::new().with_base_url(format!("http://{USER}:{PASS}@{host}")),
    );
    for code in [401u16, 407] {
        status.store(code, Ordering::SeqCst);
        let texts = [
            format!("{:?}", a.list_models().await),
            format!("{:?}", a.connect().await),
            format!("{:?}", a.send(&request("ollama", "chat"), None).await),
            format!("{:?}", a.execute_detailed(request("ollama", "chat")).await),
            format!(
                "{:?}",
                a.embed("mock-embed", &["x".to_string()], None).await
            ),
            format!("{a:?}"),
        ];
        for t in &texts {
            assert_clean(&format!("{code}"), t);
        }
        assert!(texts[0].contains("proxy rejected"), "{}", texts[0]);
    }
}
