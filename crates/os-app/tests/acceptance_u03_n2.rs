//! Unabhängige Abnahme M4-U03, Nacharbeit N2 (AI-009, Vorrang der Quellen: der Sitzungsschlüssel gilt wie ein Schlüssel
//! aus dem Schlüsselbund): Einwilligungsprüfung (`ai.consentStatus`) und Vorschlagsplan (`ai.suggestPlan`) sehen einen
//! nur für die Sitzung hinterlegten Schlüssel. Gleichwertigkeitsprobe: dieselbe Crawl-Datei, drei Apps – Schlüssel im
//! Schlüsselbund, nur in der Sitzung, kein Schlüssel. Die Antwort mit Sitzungsschlüssel muss der mit Schlüsselbund gleichen;
//! die ohne Schlüssel muss sich unterscheiden (sonst trennt die Probe nicht).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "ai_run_support.rs"]
mod run;
#[path = "acceptance_u03_support/run.rs"]
mod runu;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::path::Path;
use std::sync::Arc;

use base::Keychain;
use os_fetch::SecretStoreMut;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Keys {
    Keychain,
    Session,
    None,
}

async fn answers(dir: &Path, crawl: &Path, mock: &run::Mock, keys: Keys) -> (Value, Value) {
    let home = dir.join(format!("home-{keys:?}"));
    let kc = Arc::new(Keychain::default());
    let app = runu::app(&home, mock, kc.clone());
    // Nur OpenAI bekommt einen Schlüssel; die Aufgabe `decision` steht auf Anthropic mit OpenAI als Ersatz – mit nutzbarem
    // OpenAI-Schlüssel greift der Ersatz (AI-011), ohne Schlüssel bleibt es beim geplanten Modell.
    for p in ["openai"] {
        let k = format!("sk-TEST-U03-N2-{p}");
        match keys {
            Keys::Keychain => SecretStoreMut::set(&kc.inner, &format!("ai.{p}"), &k).unwrap(),
            Keys::Session => {
                base::save_key(&app, p, &k, false).await.unwrap();
            }
            Keys::None => {}
        }
    }
    run::open_in(&app, crawl);
    let consent = run::call(&app, "ai.consentStatus", Value::Null)
        .await
        .unwrap_or_else(|e| json!({"error": format!("{e:?}")}));
    let plan = run::call(&app, "ai.suggestPlan", json!({"elements": ["title"]}))
        .await
        .unwrap_or_else(|e| json!({"error": format!("{e:?}")}));
    (consent, plan)
}

// spec: AI-009 [M4]
#[tokio::test]
async fn consent_check_and_suggestion_plan_see_the_session_key() {
    let dir = tempfile::tempdir().unwrap();
    let mock = run::Mock::start().await;
    let mut cfg = runu::cfg_with_model("anthropic", "claude-haiku-5-5", "messages");
    if let Some(t) = cfg.ai.tasks.get_mut("decision") {
        t.fallback = vec![os_model::config::ModelChoice {
            provider: "openai".into(),
            model: "gpt-6-luna".into(),
            endpoint: "decisions".into(),
        }];
    }
    let crawl = run::crawled(dir.path(), &cfg).await;
    let (c_kc, p_kc) = answers(dir.path(), &crawl, &mock, Keys::Keychain).await;
    let (c_s, p_s) = answers(dir.path(), &crawl, &mock, Keys::Session).await;
    let (c_none, p_none) = answers(dir.path(), &crawl, &mock, Keys::None).await;

    assert_ne!(
        c_kc, c_none,
        "Probe trennt nicht (Einwilligung ohne Schlüssel gleich): {c_kc}"
    );
    assert_eq!(
        c_s, c_kc,
        "Einwilligungsprüfung mit Sitzungsschlüssel wie mit Schlüsselbund"
    );
    // Der Vorschlagsplan trennt nur, wenn er vom Schlüssel abhängt; sonst ist die Probe für ihn ohne Aussage.
    if p_kc != p_none {
        assert_eq!(
            p_s, p_kc,
            "Vorschlagsplan mit Sitzungsschlüssel wie mit Schlüsselbund"
        );
    } else {
        eprintln!(
            "U03-N2: Vorschlagsplan hängt in dieser Konfiguration nicht vom Schlüssel ab: {p_kc}"
        );
        assert_eq!(p_s, p_kc);
    }
    for v in [&c_s, &p_s] {
        assert!(
            !v.to_string().contains("sk-TEST-U03-N2"),
            "kein Schlüssel in der Antwort"
        );
    }
}
