//! Unabhängige Abnahme G01 (Gemini-Embeddings und Preise): Bündel, Dimensionen, Teilmengen, Cache, Kosten.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-007 mit Preis-Nachtrag, AI-008, AI-010, AI-014, AI-015, AI-020). Gegenstelle: eigener
//! Testserver nach der Dokumentation der Gemini API (Quellen und Datum in `acceptance_g01_support/mod.rs`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_g01_support;
mod acceptance_k03_support;

use acceptance_g01_support::*;
use acceptance_k03_support::{default_limiter, norm};
use os_ai::adapters::gemini::{ApiKey, GeminiConfig};
use os_ai::catalog::{Endpoint, PriceCatalog, PriceKey, PriceTable};
use os_ai::cost::{
    cost_of, request_record, FeeCounts, LogContext, PriceSource, Rates, TokenCounts,
};
use os_ai::embeddings::gemini::GeminiEmbeddings;
use os_ai::embeddings::{
    embed_texts, EmbeddingCache, EmbeddingRun, EmbeddingSettings, MemoryEmbeddingCache,
    NoEmbeddingCache,
};
use os_model::budget::MicroUsd;
use serde_json::{json, Value};

const M1: &str = "gemini-embedding-001";
const M2: &str = "gemini-embedding-2";

fn provider(server: &Server) -> GeminiEmbeddings {
    GeminiEmbeddings::new(
        reqwest::Client::builder().no_proxy().build().unwrap(),
        GeminiConfig::new(ApiKey::new(KEY)).with_base_url(server.base()),
    )
}

fn texts(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Text Nummer {i}")).collect()
}

/// Nicht normierter Vektor, der den Text kennzeichnet: (Nummer + 1, 2, 0, …).
fn raw(text: &str, dimensions: usize) -> Vec<f64> {
    let n: f64 = text
        .rsplit(' ')
        .next()
        .and_then(|t| t.parse().ok())
        .unwrap_or(0.0);
    let mut v = vec![0.0; dimensions];
    v[0] = n + 1.0;
    v[1] = 2.0;
    v
}

fn texts_of(body: &Value) -> Vec<String> {
    body["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["content"]["parts"][0]["text"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

fn dimensions_of(entry: &Value) -> Option<u64> {
    entry["embedContentConfig"]["outputDimensionality"]
        .as_u64()
        .or_else(|| entry["outputDimensionality"].as_u64())
}

fn vectors(texts: &[String], dimensions: usize, usage: Option<u64>) -> Reply {
    let mut body = json!({"embeddings": texts
        .iter()
        .map(|t| json!({"values": raw(t, dimensions)}))
        .collect::<Vec<_>>()});
    if let Some(tokens) = usage {
        body["usageMetadata"] = json!({"promptTokenCount": tokens});
    }
    Reply::new(200, body)
}

/// Antwortet auf jede Anfrage mit den verlangten Dimensionen (ohne Angabe 3.072, wie dokumentiert).
fn normal(seen: &Seen) -> Reply {
    let body = seen.json();
    let dimensions = dimensions_of(&body["requests"][0]).unwrap_or(3_072);
    vectors(&texts_of(&body), dimensions as usize, Some(1_000))
}

async fn embed(
    server: &Server,
    cache: &dyn EmbeddingCache,
    settings: &EmbeddingSettings,
    texts: &[String],
) -> EmbeddingRun {
    let (limiter, _) = default_limiter();
    embed_texts(&provider(server), &limiter, cache, settings, texts)
        .await
        .unwrap()
}

fn assert_vector(actual: &[f32], text: &str, dimensions: usize) {
    assert_eq!(actual.len(), dimensions, "{text}");
    assert!((norm(actual) - 1.0).abs() <= 1e-6, "{text}: Norm");
    let expected = raw(text, dimensions);
    let length = expected.iter().map(|x| x * x).sum::<f64>().sqrt();
    for (a, e) in actual.iter().zip(&expected).take(2) {
        assert!((f64::from(*a) - e / length).abs() <= 1e-6, "{text}: {a}");
    }
}

// spec: AI-008
// spec: AI-007
// spec: AI-009
// 130 Texte bei Bündelgröße 64 → 3 Requests (64, 64, 2); je Text ein eigener Eintrag mit genau einem Teil (mehrere Teile
// ergäben einen gemeinsamen Vektor), nur dokumentierte Felder, Vektoren in Eingabereihenfolge und normiert.
#[tokio::test]
async fn bundles_carry_one_entry_per_text_and_vectors_are_normalized() {
    for model in [M1, M2] {
        let server = Server::start(|seen, _| normal(seen)).await;
        let input = texts(130);
        let run = embed(
            &server,
            &NoEmbeddingCache,
            &EmbeddingSettings::new(model),
            &input,
        )
        .await;
        let mut sent = Vec::new();
        let mut sizes = Vec::new();
        for seen in server.seen() {
            assert_eq!(seen.method, "POST");
            assert_eq!(
                seen.target,
                format!("/v1beta/models/{model}:batchEmbedContents")
            );
            assert_eq!(transport_violations(&seen), Vec::<String>::new());
            let body = seen.json();
            assert_eq!(body.as_object().unwrap().len(), 1, "nur `requests`");
            for entry in body["requests"].as_array().unwrap() {
                assert_eq!(entry["model"], format!("models/{model}"));
                assert_eq!(entry["content"]["parts"].as_array().unwrap().len(), 1);
                assert_eq!(dimensions_of(entry), None, "keine Dimensionen eingestellt");
                for key in entry.as_object().unwrap().keys() {
                    assert!(
                        ["model", "content", "embedContentConfig", "taskType"]
                            .contains(&key.as_str()),
                        "unbekanntes Feld {key}"
                    );
                }
            }
            let part = texts_of(&body);
            sizes.push(part.len());
            sent.extend(part);
        }
        assert_eq!(sizes, [64, 64, 2], "{model}");
        assert_eq!(sent, input, "{model}");
        for (result, text) in run.results.iter().zip(&input) {
            assert_eq!(result.status.to_string(), "Success");
            assert_vector(result.vector.as_ref().unwrap(), text, 3_072);
        }
    }
}

// spec: AI-008
// Eingestellte Dimensionen stehen in jedem Eintrag des Bündels; der gekürzte, nicht normierte Vektor wird normiert.
#[tokio::test]
async fn requested_dimensions_are_sent_for_every_text() {
    for dimensions in [128u32, 768, 1_536] {
        let server = Server::start(|seen, _| normal(seen)).await;
        let input = texts(3);
        let settings = EmbeddingSettings::new(M1).with_dimensions(dimensions);
        let run = embed(&server, &NoEmbeddingCache, &settings, &input).await;
        let body = server.seen()[0].json();
        for entry in body["requests"].as_array().unwrap() {
            assert_eq!(dimensions_of(entry), Some(u64::from(dimensions)));
        }
        for (result, text) in run.results.iter().zip(&input) {
            assert_vector(result.vector.as_ref().unwrap(), text, dimensions as usize);
        }
    }
}

// spec: AI-008
// spec: AI-015
// Cache: gleicher Text, gleiches Modell, gleiche Dimensionen → kein Request; nur die fehlende Teilmenge wird gesendet.
// Andere Dimensionen oder ein anderes Modell sind andere Vektoren.
#[tokio::test]
async fn only_the_missing_subset_is_sent() {
    let server = Server::start(|seen, _| normal(seen)).await;
    let cache = MemoryEmbeddingCache::default();
    let small = EmbeddingSettings::new(M1).with_dimensions(768);
    let all = texts(5);
    let some = vec![all[1].clone(), all[3].clone()];
    embed(&server, &cache, &small, &some).await;
    let run = embed(&server, &cache, &small, &all).await;
    assert_eq!(server.count(), 2);
    assert_eq!(
        texts_of(&server.seen()[1].json()),
        [all[0].clone(), all[2].clone(), all[4].clone()]
    );
    assert_eq!(run.cache_hits(), 2);
    for (i, (result, text)) in run.results.iter().zip(&all).enumerate() {
        let status = if some.contains(text) {
            "Success (cached)"
        } else {
            "Success"
        };
        assert_eq!(result.status.to_string(), status, "{i}");
        assert_vector(result.vector.as_ref().unwrap(), text, 768);
    }
    embed(&server, &cache, &small, &all).await;
    assert_eq!(server.count(), 2, "alles im Cache");
    embed(
        &server,
        &cache,
        &EmbeddingSettings::new(M1).with_dimensions(1_536),
        &all,
    )
    .await;
    embed(
        &server,
        &cache,
        &EmbeddingSettings::new(M2).with_dimensions(768),
        &all,
    )
    .await;
    assert_eq!(server.count(), 4, "andere Dimensionen, anderes Modell");
}

// spec: AI-008
// spec: AI-020
// Ein Text über dem Kontextlimit: Bündel mit 400 abgelehnt → Texte einzeln, nur der fehlerhafte trägt den Fehler.
#[tokio::test]
async fn one_text_over_the_limit_does_not_fail_the_bundle() {
    let server = Server::start(|seen, _| {
        if texts_of(&seen.json()).iter().any(|t| t == "Text Nummer 2") {
            error(
                400,
                "INVALID_ARGUMENT",
                "The input token count exceeds the maximum",
                json!([]),
            )
        } else {
            normal(seen)
        }
    })
    .await;
    let input = texts(5);
    let run = embed(
        &server,
        &NoEmbeddingCache,
        &EmbeddingSettings::new(M1),
        &input,
    )
    .await;
    assert_eq!(server.count(), 1 + 5);
    for (i, result) in run.results.iter().enumerate() {
        if i == 2 {
            assert_eq!(
                result.status.to_string(),
                "Error: 400 The input token count exceeds the maximum"
            );
            assert_eq!(result.vector, None);
        } else {
            assert_eq!(result.status.to_string(), "Success", "{i}");
            assert_vector(result.vector.as_ref().unwrap(), &input[i], 3_072);
        }
    }
}

// spec: AI-008
// spec: AI-020
// Weniger oder unbrauchbare Vektoren: kein Text erhält den Vektor eines anderen.
#[tokio::test]
async fn an_incomplete_answer_never_shifts_vectors() {
    for broken in ["zu wenige", "zu viele", "ohne values", "leer"] {
        let server = Server::start(move |seen, _| {
            let body = seen.json();
            let input = texts_of(&body);
            if input.len() == 1 {
                return normal(seen);
            }
            let mut list: Vec<Value> = input
                .iter()
                .map(|t| json!({"values": raw(t, 3_072)}))
                .collect();
            match broken {
                "zu wenige" => {
                    list.remove(0);
                }
                "zu viele" => list.insert(0, json!({"values": raw("x 99", 3_072)})),
                "ohne values" => list[1] = json!({}),
                _ => list[1] = json!({"values": []}),
            }
            Reply::new(200, json!({"embeddings": list}))
        })
        .await;
        let input = texts(4);
        let run = embed(
            &server,
            &NoEmbeddingCache,
            &EmbeddingSettings::new(M1),
            &input,
        )
        .await;
        for (result, text) in run.results.iter().zip(&input) {
            match &result.vector {
                Some(v) => assert_vector(v, text, 3_072),
                None => assert_eq!(
                    result.status.to_string(),
                    "Error: Invalid output",
                    "{broken}"
                ),
            }
        }
    }
}

// spec: AI-020
// spec: AI-009
// Abgelehnter Schlüssel (HTTP 400 mit `API_KEY_INVALID` bzw. 401): Das liegt nicht an einem Text. Ein Bündel ergibt einen
// Request, keine Einzelversuche je Text (K4-54, INTEG-005); der gespiegelte Schlüssel steht in keinem Status.
#[tokio::test]
async fn a_rejected_key_is_not_retried_text_by_text() {
    for code in [400u16, 401] {
        let server = Server::start(move |_, _| {
            let message = format!("API key not valid: {KEY}");
            if code == 400 {
                invalid_key(&message)
            } else {
                error(401, "UNAUTHENTICATED", &message, json!([]))
            }
        })
        .await;
        let run = embed(
            &server,
            &NoEmbeddingCache,
            &EmbeddingSettings::new(M1),
            // Unter 10 Fehlern, damit der Schutzschalter (AI-017) den Test nicht anhält.
            &texts(5),
        )
        .await;
        assert_eq!(server.count(), 1, "HTTP {code}");
        for result in &run.results {
            let status = result.status.to_string();
            assert!(status.starts_with(&format!("Error: {code} ")), "{status}");
            assert_eq!(leak(&format!("{result:?}")), None);
        }
    }
}

fn rates(model: &str, endpoint: Endpoint) -> Rates {
    PriceTable::bundled()
        .unwrap()
        .get(&PriceKey::new("gemini", model, endpoint))
        .unwrap_or_else(|| panic!("{model} fehlt in der Preistabelle"))
        .rates(None)
        .unwrap()
}

fn context(model: &str) -> LogContext {
    LogContext {
        run_id: 1,
        timestamp: "2026-12-22T12:00:00Z".into(),
        task: "embedding".into(),
        provider: "gemini".into(),
        model: model.into(),
        endpoint: "embeddings".into(),
        url_id: None,
        definition_version: None,
        batch_id: None,
        redactions: 0,
    }
}

// spec: AI-014
// spec: AI-007
// Kosten eines Embedding-Requests aus den gemeldeten Tokens: 1.000 Tokens → 150 bzw. 200 µUSD.
#[tokio::test]
async fn embedding_requests_cost_the_reported_tokens() {
    for (model, expected) in [(M1, 150), (M2, 200)] {
        let server = Server::start(|seen, _| normal(seen)).await;
        let run = embed(
            &server,
            &NoEmbeddingCache,
            &EmbeddingSettings::new(model),
            &texts(2),
        )
        .await;
        let record = request_record(
            &context(model),
            &rates(model, Endpoint::Embeddings),
            MicroUsd(1_000_000),
            &run.requests[0].outcome(),
        );
        assert_eq!(record.input_tokens, Some(1_000));
        assert_eq!(record.cost, MicroUsd(expected), "{model}");
        assert_eq!(record.price_source, PriceSource::Table);
    }
}

// spec: AI-014
// Meldet der Anbieter keine `usage` (für `batchEmbedContents` nicht dokumentiert), kommen die Kosten aus der Schätzung
// (`Price Source = estimate`); sie sind nicht 0.
#[tokio::test]
async fn embedding_requests_without_usage_are_estimated_not_free() {
    let server = Server::start(|seen, _| vectors(&texts_of(&seen.json()), 3_072, None)).await;
    let long = vec!["Wort ".repeat(2_000), "Text ".repeat(2_000)];
    let run = embed(
        &server,
        &NoEmbeddingCache,
        &EmbeddingSettings::new(M1),
        &long,
    )
    .await;
    assert_eq!(run.results[0].status.to_string(), "Success");
    let record = request_record(
        &context(M1),
        &rates(M1, Endpoint::Embeddings),
        MicroUsd(1_000_000),
        &run.requests[0].outcome(),
    );
    assert!(
        record.price_source == PriceSource::Estimate && record.cost > MicroUsd(0),
        "Price Source {:?}, Kosten {:?}",
        record.price_source,
        record.cost
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Preise

// spec: AI-007
// spec: AI-010
// Die Tabelle des Nachtrags vom 22.12.2026: fünf Gemini-Einträge, elf insgesamt, ohne Aufpreis für langen Kontext oder EU.
// Prüfwerte mit 1.000.000 Eingabe-Tokens (davon 400.000 aus dem Cache) und 100.000 Ausgabe-Tokens, von Hand gerechnet.
#[test]
fn text_model_prices_are_exact_with_cache_and_batch() {
    let table = PriceTable::bundled().unwrap();
    assert_eq!(table.entries().len(), 11);
    assert_eq!(
        table
            .entries()
            .iter()
            .filter(|e| e.provider == "gemini")
            .count(),
        5
    );
    let tokens = TokenCounts {
        input_tokens: 1_000_000,
        cached_input_tokens: 400_000,
        cache_write_tokens: 0,
        output_tokens: 100_000,
    };
    for (model, sync, batch) in [
        ("gemini-3.8-flash", 1_710_000, 855_000),
        ("gemini-3.5-flash-lite", 442_000, 221_000),
        ("gemini-3.1-flash-lite", 310_000, 155_000),
    ] {
        let entry = table
            .get(&PriceKey::new("gemini", model, Endpoint::ChatCompletions))
            .unwrap();
        for region in [None, Some("eu")] {
            let rates = entry.rates(region).unwrap();
            assert_eq!(rates.long_context, None, "{model}");
            let cost = |batch| cost_of(&tokens, FeeCounts::one_request(1), &rates, batch).cost;
            assert_eq!(cost(false), MicroUsd(sync), "{model} {region:?}");
            assert_eq!(cost(true), MicroUsd(batch), "{model} {region:?} Batch");
        }
    }
    // Kleine Anfrage: 1.000 Eingabe, 200 Ausgabe → 1.500 + 1.500 µUSD.
    let small = cost_of(
        &TokenCounts::plain(1_000, 200),
        FeeCounts::one_request(0),
        &rates("gemini-3.8-flash", Endpoint::ChatCompletions),
        false,
    );
    assert_eq!(small.cost, MicroUsd(3_000));
}

// spec: AI-007
// spec: AI-010
#[test]
fn embedding_prices_are_exact_with_batch() {
    for (model, sync, batch) in [(M1, 150_000, 75_000), (M2, 200_000, 100_000)] {
        let rates = rates(model, Endpoint::Embeddings);
        let tokens = TokenCounts::plain(1_000_000, 0);
        let cost = |batch| cost_of(&tokens, FeeCounts::one_request(0), &rates, batch).cost;
        assert_eq!(cost(false), MicroUsd(sync), "{model}");
        assert_eq!(cost(true), MicroUsd(batch), "{model} Batch");
    }
}

// spec: AI-007
// spec: AI-010
// `gemini-3.8-flash` rechnet schon vor dem 01.01.2027 mit dem vollen Preis („damit die Schätzung nie zu niedrig ist“);
// jeder Eintrag hat Quelle und Prüfdatum. Kein Rückgriff auf einen anderen Endpunkt.
#[test]
fn prices_resolve_before_2027_and_only_for_their_endpoint() {
    let table = PriceTable::bundled().unwrap();
    for entry in table.entries().iter().filter(|e| e.provider == "gemini") {
        assert_eq!(entry.verified_at, "2026-12-22", "{}", entry.model);
        assert!(entry.source_url.starts_with("https://"), "{}", entry.model);
    }
    let catalog = PriceCatalog::new(table);
    let price = |endpoint| {
        catalog
            .resolve(&PriceKey::new("gemini", "gemini-3.8-flash", endpoint), None)
            .unwrap()
    };
    let resolved = price(Endpoint::ChatCompletions).expect("Preis bekannt");
    assert_eq!(resolved.source, PriceSource::Table);
    assert_eq!(
        resolved.rates.input_pico,
        Rates::per_million("1.50", "7.50", PriceSource::Table)
            .unwrap()
            .input_pico
    );
    assert_eq!(price(Endpoint::Embeddings), None);
    assert_eq!(price(Endpoint::Responses), None);
}
