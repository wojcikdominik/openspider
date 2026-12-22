//! fix-ai-weiterleitung (04 INTEG-161, INTEG-001): „Verbinden“ eines KI-Kontos folgt keiner Weiterleitung. Der Mock der
//! Kontentests steht als zweiter Server bereit und erhält keine Anfrage; das Konto zeigt den Fehler ohne Schlüssel.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_accounts_support.rs"]
mod support;

use serde_json::json;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Server, der jede (körperlose) Anfrage mit `status` auf denselben Pfad unter `target` verweist.
async fn redirector(status: u16, target: String) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut data = Vec::new();
            let mut chunk = [0u8; 4096];
            while !data.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk).await {
                    Ok(n) if n > 0 => data.extend_from_slice(&chunk[..n]),
                    _ => break,
                }
            }
            let head = String::from_utf8_lossy(&data);
            let path = head.split(' ').nth(1).unwrap_or("/");
            let answer = format!(
                "HTTP/1.1 {status} Redirect\r\nlocation: {target}{path}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    base
}

// spec: INTEG-161
// spec: INTEG-001 [M4]
#[tokio::test]
async fn connecting_an_account_does_not_follow_a_redirect() {
    for status in [301, 302, 307, 308] {
        let mock = Mock::start().await;
        let source = redirector(status, mock.url("")).await;
        let home = tempfile::tempdir().unwrap();
        write_settings(home.path(), &mock, true);
        let mut settings = os_model::settings::AppSettings::load(home.path()).unwrap();
        for (provider, path) in [
            ("anthropic", "/anthropic"),
            ("openai", "/openai/v1"),
            ("openrouter", "/openrouter/api/v1"),
            ("ollama", "/ollama"),
        ] {
            settings
                .ai_app
                .provider_endpoints
                .entry(provider.into())
                .or_default()
                .base_url = Some(format!("{source}{path}"));
        }
        settings.save(home.path()).unwrap();
        let app = app_with(home.path(), Default::default());
        for provider in ["anthropic", "openai", "openrouter", "ollama"] {
            if provider != "ollama" {
                save_key(&app, provider, KEY, true).await.unwrap();
            }
            let view = act(&app, json!({"action": "connect", "provider": provider}))
                .await
                .unwrap();
            let account = account(&view, provider);
            assert_eq!(account["state"], "error", "{provider} {status}: {account}");
            let text = account["error"].to_string();
            assert!(
                text.contains("Weiterleitung nicht erlaubt") && !text.contains(KEY),
                "{provider} {status}: {text}"
            );
            assert_eq!(mock.count(provider), 0, "{provider} {status}");
        }
    }
}
