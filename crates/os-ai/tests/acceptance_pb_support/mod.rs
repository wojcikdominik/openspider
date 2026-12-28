//! Hilfen der unabhängigen Abnahme „Prompt-Bibliothek und Prompt-Tester“: Umgebung mit allen vier Anbietern gegen den ai-mock,
//! Segmentzuordnung und Auswertung der gesendeten Anfragen. Seiten, Crawl-Datei und Läufe aus `acceptance_p02a_support`.
// acceptance: independent
#![allow(
    dead_code,
    unused_imports,
    clippy::disallowed_types,
    clippy::disallowed_methods
)]
#[path = "../acceptance_p02a_support/mod.rs"]
pub mod p02a;

use std::path::Path;
use std::sync::Arc;

use os_ai::catalog::{AvailableModel, ProviderState};
use os_ai::cost::{PriceSource, Rates};
use os_ai::decisions::exec::PriceLookup;
use os_ai::provider::Capabilities;
use os_ai::run::RunEnv;
use os_model::ai::prompts::{read_prompts, PromptDef};
use os_model::config::PromptProvider;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::RequestRecord;
pub use p02a::*;
use serde_json::{json, Value};

pub const EMPTY: &str = "Skipped (empty input)";
pub const SEGMENT: &str = "Skipped (segment)";
pub const SUCCESS: &str = "Success";
/// Anbieter mit einem Chat-Modell der Testumgebung.
pub const PROVIDERS: [(&str, &str); 4] = [
    ("openai", "m-chat"),
    ("anthropic", "m-claude"),
    ("gemini", "gemini-3.5-flash-lite"),
    ("ollama", "m-llama"),
];
pub const GEMINI_KEY: &str = "TEST-PB-gemini-0123456789";

/// Jedes Modell der bezahlten Anbieter: 1 USD je 1 Mio. Tokens; Ollama hat keinen Eintrag.
struct Flat;
impl PriceLookup for Flat {
    fn rates(&self, provider: &str, _model: &str, _endpoint: &str) -> Option<Rates> {
        (provider != "ollama")
            .then(|| Rates::per_million("1", "1", PriceSource::Table).expect("Preis"))
    }
}

pub fn available(provider: &str, id: &str, embeddings: bool) -> AvailableModel {
    let endpoint = match (embeddings, provider) {
        (true, _) => "embeddings",
        (false, "openai") => "responses",
        (false, "anthropic") => "messages",
        _ => "chat-completions",
    };
    let caps = Capabilities {
        text: !embeddings,
        structured_output: !embeddings,
        embeddings,
        ..d01::caps(false, !embeddings, provider == "ollama")
    };
    AvailableModel {
        model: d01::model(provider, id, endpoint, caps),
        max_output_tokens: None,
    }
}

/// Alle vier Anbieter gegen den Mock, Einwilligung erteilt, Schwärzung aus; dazu die Modelle in `defs`.
pub fn env4(mock: &Mock, defs: &[PromptDef]) -> RunEnv {
    let mut env = p02a::env(mock);
    env.providers
        .keys
        .insert("gemini".into(), GEMINI_KEY.into());
    env.providers
        .base_urls
        .insert("gemini".into(), mock.url("/gemini/v1beta"));
    for (provider, model) in PROVIDERS {
        let mut models = vec![available(provider, model, false)];
        for def in defs.iter().filter(|d| d.provider == provider) {
            let m = available(provider, &def.model, def.category == "embeddings");
            if models.iter().all(|x| x.model.id != m.model.id) {
                models.push(m);
            }
        }
        env.provider_states.insert(
            provider.into(),
            ProviderState {
                has_key: true,
                models,
            },
        );
    }
    env.prices = Arc::new(Flat);
    env
}

/// Chat-Prompt eines Anbieters ohne eigene Parameter; `extra` überschreibt Felder.
pub fn chat(id: &str, (provider, model): (&str, &str), extra: Value) -> Value {
    let mut p = prompt(
        id,
        json!({"provider": provider, "model": model, "parameters": []}),
    );
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

pub fn def(value: &Value) -> PromptDef {
    serde_json::from_value(value.clone()).expect("Prompt lesbar")
}

/// „Prompts auch bei leerer Eingabe senden“ des Anbieters.
pub fn provider_sends(cfg: &mut CrawlConfig, provider: &str, on: bool) {
    cfg.ai.prompt_providers.insert(
        provider.into(),
        PromptProvider {
            send_empty_input: on,
        },
    );
}

/// Inhaltsanfragen an die Anbieter in Eingangsreihenfolge (ohne Modelllisten und Steueraufrufe).
pub fn posts(mock: &Mock) -> Vec<RequestRecord> {
    mock.log()
        .into_iter()
        .filter(|r| r.method == "POST")
        .collect()
}

pub fn json_body(r: &RequestRecord) -> Value {
    serde_json::from_str(&r.body).expect("Body ist JSON")
}

/// Alle Werte unter dem Schlüssel `name`, in beliebiger Tiefe.
pub fn at_key<'a>(v: &'a Value, name: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Array(a) => a.iter().for_each(|v| at_key(v, name, out)),
        Value::Object(o) => {
            for (k, v) in o {
                if k == name {
                    out.push(v);
                }
                at_key(v, name, out);
            }
        }
        _ => {}
    }
}

pub fn key_values<'a>(v: &'a Value, name: &str) -> Vec<&'a Value> {
    let mut out = Vec::new();
    at_key(v, name, &mut out);
    out
}

/// Teile der Nutzernachrichten eines Requests, bei jedem der vier Anbieter: ein zusammengesetzter Text (Ollama) ist ein Teil, ein Teil
/// ohne Text zählt mit seinem JSON.
pub fn user_parts(body: &Value) -> Vec<String> {
    let messages = ["input", "messages", "contents"]
        .iter()
        .find_map(|k| body[*k].as_array())
        .unwrap_or_else(|| panic!("keine Nachrichten: {body}"));
    messages
        .iter()
        .filter(|m| m["role"].as_str().is_none_or(|r| r == "user"))
        .flat_map(|m| match (&m["content"], &m["parts"]) {
            (Value::String(text), _) => vec![text.clone()],
            (Value::Array(parts), _) | (_, Value::Array(parts)) => parts
                .iter()
                .map(|p| p["text"].as_str().map_or_else(|| p.to_string(), Into::into))
                .collect(),
            _ => vec![m.to_string()],
        })
        .collect()
}

/// Schreibt Segmente und ihre Zuordnung so, wie die Crawl-Analyse sie speichert (`segment_id` = Position in der Liste).
pub fn assign(path: &Path, segments: &[(&str, &[i64])], analysis: &str) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    f.conn().execute("DELETE FROM url_segments", []).unwrap();
    let mut list = Vec::new();
    for (i, (name, ids)) in segments.iter().enumerate() {
        list.push(json!({"name": name, "color": "#336699", "groups": []}));
        for id in *ids {
            f.conn()
                .execute(
                    "INSERT INTO url_segments(url_id, segment_id) VALUES (?1, ?2)",
                    [*id, i as i64],
                )
                .unwrap();
        }
    }
    f.set_meta("segments.definitions", &json!({ "list": list }).to_string())
        .unwrap();
    f.set_meta("analysis_state", analysis).unwrap();
}

pub fn with_segments(mut cfg: CrawlConfig, names: &[&str]) -> CrawlConfig {
    cfg.segments = serde_json::from_value(json!({"list": names
        .iter()
        .map(|n| json!({"name": n, "color": "#336699", "groups": []}))
        .collect::<Vec<_>>()}))
    .unwrap();
    cfg
}

/// Zeilen eines Prompts in der Ergebnistabelle, unabhängig vom Status.
pub fn rows(path: &Path, cfg: &CrawlConfig, id: &str) -> usize {
    assert!(read_prompts(cfg, &cfg.ai.prompts)
        .iter()
        .any(|p| p.id == id));
    results(path, cfg, id).len()
}
