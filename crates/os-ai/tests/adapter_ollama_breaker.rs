//! Ollama und Schutzschalter (AI-017, Nachtrag 26.11.2026; M4-N01 Auflage B1): `OllamaAdapter::run` läuft über
//! `Limiter::run_classified` – ein Abbruch an der Ausgabegrenze zählt nicht und setzt die Zählung nicht zurück, wie bei
//! den übrigen Adaptern. Gegen den ai-mock (`/ollama/api/chat`, Szenario `output-limit` → `done_reason: "length"`).
#[path = "adapter_anthropic_support.rs"]
mod support;

use os_ai::adapters::ollama::{self, OllamaAdapter, OllamaConfig};
use os_ai::limits::{AttemptFailure, Limiter, ProviderLimits, RequestSpec};
use os_ai::provider::{Model, ProviderError};
use support::*;

const CHAT: &str = "/ollama/api/chat";

fn adapter(mock: &Mock) -> OllamaAdapter {
    OllamaAdapter::new(
        reqwest::Client::new(),
        OllamaConfig::new().with_base_url(mock.server.base_url("ollama")),
    )
}

fn ollama_model() -> Model {
    Model {
        provider: "ollama".into(),
        id: "mock-llama".into(),
        endpoint: ollama::ENDPOINT.into(),
        capabilities: ollama::default_capabilities(),
        capability_source: os_ai::provider::CapabilitySource::ModelCatalog,
        reasoning_levels: Vec::new(),
    }
}

fn ollama_limiter() -> std::sync::Arc<Limiter> {
    limiter_with(LONG_TIMEOUT, 1, |config| {
        config.breaker_threshold = 10;
        config.providers.insert(
            "ollama".into(),
            ProviderLimits {
                concurrent_requests: 1,
                timeout: LONG_TIMEOUT,
            },
        );
    })
}

/// `n` endgültige Fehler (HTTP 400, zählen für den Schutzschalter) für Ollama.
async fn final_errors(limiter: &Limiter, n: usize) {
    let spec = RequestSpec::new("ollama", "mock-llama", 10);
    for _ in 0..n {
        let exec = limiter
            .run(&spec, |_| async {
                Err::<(), _>(AttemptFailure::from(ProviderError::Http {
                    status: 400,
                    message: "bad".into(),
                }))
            })
            .await;
        assert!(exec.result.is_err());
    }
}

// spec: AI-017 [M4]
// spec: AI-006 [M4]
// Kriterium (AI-017, Nachtrag 26.11.2026) für Ollama: 9 endgültige Fehler, dann ein Abbruch an der Ausgabegrenze, dann
// 1 endgültiger Fehler → der Schutzschalter öffnet (Zählung 10); dieselbe Folge mit einer Antwort mit Inhalt an der
// Stelle des Abbruchs → er öffnet nicht.
#[tokio::test]
async fn ollama_output_limit_neither_counts_nor_resets_the_breaker() {
    let mock = Mock::start().await;
    for success_instead in [false, true] {
        let adapter = adapter(&mock);
        let limiter = ollama_limiter();
        final_errors(&limiter, 9).await;
        let text = if success_instead {
            "N01 B1 ollama success"
        } else {
            "N01 B1 ollama MOCK-SCENARIO:output-limit"
        };
        let request = text_request(ollama_model(), text);
        let exec = adapter.run(&limiter, &request, None, 10).await;
        assert_eq!(exec.attempts, 1, "{text}");
        let reply = exec.result.expect("Antwort des Mocks");
        assert_eq!(reply.is_output_limit(), !success_instead, "{text}");
        assert!(
            !limiter.breaker_open("ollama"),
            "{text}: nach 9 Fehlern noch zu"
        );
        final_errors(&limiter, 1).await;
        assert_eq!(
            limiter.breaker_open("ollama"),
            !success_instead,
            "Antwort mit Inhalt statt Abbruch: {success_instead}"
        );
    }
    assert_eq!(mock.bodies(CHAT).len(), 2);
}
