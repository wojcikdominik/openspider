//! Unabhängige Abnahme P01, Teil 3: Embeddings über eigene Endpunkte, „Verbinden“, „Fähigkeiten prüfen“ und die
//! Datenflusstabelle.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-008, AI-013, AI-018, jeweils Nachtrag 22.12.2026) und
//! `docs/spec/04-custom-integrations.md` (INTEG-161, Punkte 3, 10–12, 14). Gegenstelle: eigener Testserver.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_k03_support;
#[path = "acceptance_p01_support/mod.rs"]
mod p01;

use std::sync::Arc;

use acceptance_k03_support::default_limiter;
use os_ai::adapters::custom::CustomAdapter;
use os_ai::custom::probe::{check_capabilities, connect, CheckResult, ConnectError};
use os_ai::custom::{CustomSetup, EndpointExt};
use os_ai::embeddings::{
    embed_texts, embedding_models, EmbeddingCache, EmbeddingRun, EmbeddingSettings,
    MemoryEmbeddingCache, NoEmbeddingCache,
};
use os_ai::keys::custom::CustomSecrets;
use os_ai::keys::AiKeyStore;
use os_ai::policy::dataflow::{DataFlowRow, TaskDataFlow};
use os_ai::policy::{FieldSet, InputField, ProviderPolicies};
use os_fetch::MemorySecretStore;
use os_model::config::{CustomBilling, CustomEndpoint, CustomLimitParam, StructuredMode};
use p01::*;
use serde_json::{json, Value};

fn adapter_of(e: &CustomEndpoint) -> CustomAdapter {
    let keys = AiKeyStore::with_env(Arc::new(MemorySecretStore::new()), Arc::new(|_: &str| None));
    CustomSetup {
        endpoints: vec![(e.clone(), keys.resolve_custom(e))],
        resolver: TestResolver::new(&[]),
        local_only: false,
    }
    .adapters()
    .pop()
    .unwrap()
}

fn texts(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Text {i}")).collect()
}

async fn embed(
    adapter: &CustomAdapter,
    cache: &dyn EmbeddingCache,
    batch: usize,
    texts: &[String],
) -> EmbeddingRun {
    let (limiter, _) = default_limiter();
    embed_texts(
        &adapter.embeddings("m"),
        &limiter,
        cache,
        &EmbeddingSettings::new("m").with_batch_size(batch),
        texts,
    )
    .await
    .unwrap()
}

fn statuses(run: &EmbeddingRun) -> Vec<String> {
    run.results.iter().map(|r| r.status.to_string()).collect()
}

/// Der gespeicherte Vektor gehört zu diesem Text: Richtung (n + 1, 2) und Länge 1.
fn assert_belongs(run: &EmbeddingRun, texts: &[String]) {
    for (result, text) in run.results.iter().zip(texts) {
        let v = result.vector.as_ref().unwrap_or_else(|| panic!("{text}"));
        let raw = raw_vector(text, v.len());
        let length = raw.iter().map(|x| x * x).sum::<f64>().sqrt();
        for (a, e) in v.iter().zip(&raw) {
            assert!((f64::from(*a) - e / length).abs() < 1e-6, "{text}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Embeddings

// spec: AI-008
// Vertauschte Reihenfolge in der Antwort: `index` ordnet zu, jeder Text erhält seinen Vektor.
#[tokio::test]
async fn shuffled_answers_are_assigned_by_index() {
    let server = Server::start(|seen, _| {
        let mut body = vectors(&embed_inputs(seen), 4);
        let data = body["data"].as_array_mut().unwrap();
        data.reverse();
        data.swap(0, 2);
        Reply::json(200, body)
    })
    .await;
    let input = texts(6);
    let run = embed(
        &adapter_of(&endpoint("gw", &server.base())),
        &NoEmbeddingCache,
        64,
        &input,
    )
    .await;
    assert_eq!(server.count(), 1);
    assert_eq!(server.seen()[0].target, "/v1/embeddings");
    assert_eq!(server.seen()[0].json()["model"], "m");
    assert_belongs(&run, &input);
}

// spec: INTEG-161
// (14) Falsche Anzahl oder verschiedene Dimensionen in einer Antwort → `Error: Invalid output` für den ganzen Request, ohne
// Einzelwiederholung; nichts davon wird übernommen.
#[tokio::test]
async fn a_wrong_count_or_dimension_rejects_the_whole_request() {
    type Change = fn(&mut Vec<Value>);
    let cases: [(&str, Change); 6] = [
        ("einer zu wenig", |d| {
            d.pop();
        }),
        ("einer zu viel", |d| {
            let extra = d[0].clone();
            d.push(extra);
        }),
        ("keiner", |d| d.clear()),
        ("andere Dimension", |d| {
            d[1]["embedding"] = json!([1.0, 2.0])
        }),
        ("leerer Vektor", |d| d[1]["embedding"] = json!([])),
        ("Text statt Zahlen", |d| d[1]["embedding"] = json!("AAAA")),
    ];
    for (what, change) in cases {
        let server = Server::start(move |seen, _| {
            let mut body = vectors(&embed_inputs(seen), 4);
            change(body["data"].as_array_mut().unwrap());
            Reply::json(200, body)
        })
        .await;
        let cache = MemoryEmbeddingCache::default();
        let run = embed(
            &adapter_of(&endpoint("gw", &server.base())),
            &cache,
            64,
            &texts(3),
        )
        .await;
        assert_eq!(statuses(&run), ["Error: Invalid output"; 3], "{what}");
        assert_eq!(server.count(), 1, "{what}");
        assert!(cache.is_empty(), "{what}");
    }
}

// spec: INTEG-161
// (14) Wechselt die Dimension zwischen zwei Requests desselben Laufs, wird der zweite verworfen; der erste bleibt.
#[tokio::test]
async fn a_changing_dimension_between_requests_is_rejected() {
    let server = Server::start(|seen, i| {
        Reply::json(
            200,
            vectors(&embed_inputs(seen), if i == 0 { 4 } else { 5 }),
        )
    })
    .await;
    let run = embed(
        &adapter_of(&endpoint("gw", &server.base())),
        &NoEmbeddingCache,
        2,
        &texts(4),
    )
    .await;
    assert_eq!(
        statuses(&run),
        [
            "Success",
            "Success",
            "Error: Invalid output",
            "Error: Invalid output"
        ]
    );
    assert_eq!(server.count(), 2);
}

// spec: AI-008
// Der Endpunkt lehnt Bündel ab: 10 Texte → 1 + 10 Requests, 10 Vektoren; das nächste Bündel desselben Laufs geht sofort
// einzeln hinaus.
#[tokio::test]
async fn rejected_bundles_fall_back_to_single_requests() {
    let server = Server::start(|seen, _| {
        if embed_inputs(seen).len() > 1 {
            error(400, "invalid_request_error", "nur ein Text")
        } else {
            answer(seen)
        }
    })
    .await;
    let adapter = adapter_of(&endpoint("gw", &server.base()));
    let input = texts(10);
    let run = embed(&adapter, &NoEmbeddingCache, 64, &input).await;
    assert_belongs(&run, &input);
    assert_eq!(server.count(), 11);
    let run = embed(&adapter, &NoEmbeddingCache, 5, &input).await;
    assert_belongs(&run, &input);
    assert_eq!(server.count(), 21, "kein Bündelversuch mehr");
}

// spec: AI-008
// Nur ein Text ist fehlerhaft: Allein er trägt den Fehler.
#[tokio::test]
async fn only_the_faulty_text_fails() {
    let server = Server::start(|seen, _| {
        if embed_inputs(seen).iter().any(|t| t == "Text 2") {
            error(400, "context_length_exceeded", "zu lang")
        } else {
            answer(seen)
        }
    })
    .await;
    let run = embed(
        &adapter_of(&endpoint("gw", &server.base())),
        &NoEmbeddingCache,
        64,
        &texts(4),
    )
    .await;
    assert_eq!(
        statuses(&run),
        ["Success", "Success", "Error: 400 zu lang", "Success"]
    );
}

// spec: INTEG-161
// spec: AI-008
// Vektoren zweier Endpunkte mit demselben Modellnamen und einer geänderten Adresse vermischen sich nicht im Cache.
#[tokio::test]
async fn embedding_caches_are_separate_per_endpoint_and_address() {
    let (a, b) = (Server::ok().await, Server::ok().await);
    let cache = MemoryEmbeddingCache::default();
    let input = texts(3);
    let ea = endpoint("a", &a.base());
    embed(&adapter_of(&ea), &cache, 64, &input).await;
    let run = embed(&adapter_of(&ea), &cache, 64, &input).await;
    assert_eq!((a.count(), run.cache_hits()), (1, 3));
    // Andere Kennung an derselben Adresse, dann anderer Server.
    embed(&adapter_of(&endpoint("b", &a.base())), &cache, 64, &input).await;
    assert_eq!(a.count(), 2, "andere Kennung");
    embed(&adapter_of(&endpoint("a", &b.base())), &cache, 64, &input).await;
    assert_eq!(b.count(), 1, "andere Adresse");
}

/// Endpunkt ohne Preis mit Obergrenze 2.
fn unpriced(base: &str) -> CustomEndpoint {
    let mut e = endpoint("gw", base);
    e.models[0].billing = Some(CustomBilling::Unpriced);
    e.unpriced_request_limit = 2;
    e
}

// spec: AI-013
// spec: AI-008
// Obergrenze ohne Preis: 2 von 5 Einzelanfragen, dann `Budget exceeded`.
#[tokio::test]
async fn embeddings_respect_the_cap_without_a_price() {
    let server = Server::ok().await;
    let run = embed(
        &adapter_of(&unpriced(&server.base())),
        &NoEmbeddingCache,
        1,
        &texts(5),
    )
    .await;
    assert_eq!(server.count(), 2);
    assert_eq!(
        statuses(&run),
        [
            "Success",
            "Success",
            "Budget exceeded",
            "Budget exceeded",
            "Budget exceeded"
        ]
    );
    assert_eq!(run.requests.len(), 2);
}

// spec: AI-013
// spec: AI-014
// Wiederholungen zählen mit, und die Protokolleinträge des Laufs nennen jeden gesendeten Request.
#[tokio::test]
async fn embedding_retries_at_the_cap_are_logged() {
    let server = Server::start(|_, _| error(500, "server_error", "kaputt")).await;
    let run = embed(
        &adapter_of(&unpriced(&server.base())),
        &NoEmbeddingCache,
        1,
        &texts(3),
    )
    .await;
    assert_eq!(server.count(), 2);
    let logged: u32 = run.requests.iter().map(|r| r.attempts).sum();
    assert_eq!(logged, 2, "gesendete Requests im Protokoll: {run:?}");
}

// spec: AI-008
// Die Embedding-Modellwahl bietet Modelle eigener Endpunkte mit der Fähigkeit `Embeddings` an, andere nicht.
#[test]
fn custom_models_appear_in_the_embedding_choice() {
    let mut e = endpoint("gw", "https://a.compat.mock.test/v1");
    e.models.push(model("ohne", None));
    e.models[1].stated.embeddings = Some(false);
    let models: Vec<_> = e.available().into_iter().map(|a| a.model).collect();
    let offered: Vec<String> = embedding_models(&models)
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(offered, ["m"]);
}

// ---------------------------------------------------------------------------------------------------------------
// Verbinden

// spec: INTEG-161
// (12) Genau ein Test-Request: mit Pfad die Modellliste, ohne Pfad ein kurzer Chat- bzw. Embedding-Request mit dem ersten
// Modell.
#[tokio::test]
async fn connecting_sends_exactly_one_request() {
    let server = Server::ok().await;
    let mut e = endpoint("gw", &server.base());
    assert_eq!(
        connect(&adapter_of(&e)).await,
        Ok(Some(vec!["e".into(), "m".into()]))
    );
    assert_eq!(server.count(), 1);
    assert_eq!(server.seen()[0].method, "GET");
    assert_eq!(server.seen()[0].target, "/v1/models");

    e.models_path = String::new();
    assert_eq!(connect(&adapter_of(&e)).await, Ok(None));
    assert_eq!(server.count(), 2);
    assert_eq!(server.seen()[1].target, "/v1/chat/completions");
    assert_eq!(server.seen()[1].json()["model"], "m");

    e.models[0].stated.text = Some(false);
    assert_eq!(connect(&adapter_of(&e)).await, Ok(None));
    assert_eq!(server.count(), 3);
    assert_eq!(server.seen()[2].target, "/v1/embeddings");

    e.models.clear();
    assert_eq!(connect(&adapter_of(&e)).await, Err(ConnectError::NoModel));
    assert_eq!(server.count(), 3);
}

// spec: INTEG-161
// (12) 200 ohne lesbares Format → nicht kompatibel; 404 der Modellliste mit eigener Meldung; keine Wiederholung.
#[tokio::test]
async fn connecting_reports_incompatible_servers() {
    for body in ["<html></html>", "", "null", "{}", "[]", "{\"data\": 5}"] {
        for with_path in [true, false] {
            let server = Server::start(move |_, _| Reply::raw(200, Some("text/html"), body)).await;
            let mut e = endpoint("gw", &server.base());
            if !with_path {
                e.models_path = String::new();
            }
            assert_eq!(
                connect(&adapter_of(&e)).await,
                Err(ConnectError::NotCompatible),
                "{body:?} {with_path}"
            );
            assert_eq!(server.count(), 1);
        }
    }
    let server = Server::start(|_, _| error(404, "not_found", "gibt es nicht")).await;
    assert_eq!(
        connect(&adapter_of(&endpoint("gw", &server.base()))).await,
        Err(ConnectError::ModelsNotFound {
            message: "gibt es nicht".into()
        })
    );
    let server = Server::start(|_, _| error(503, "busy", "später")).await;
    assert!(matches!(
        connect(&adapter_of(&endpoint("gw", &server.base()))).await,
        Err(ConnectError::Failed(_))
    ));
    assert_eq!(server.count(), 1, "genau ein Test-Request");
}

// spec: INTEG-161
// (7) Ohne passenden Schlüssel wird beim Verbinden nichts gesendet.
#[tokio::test]
async fn connecting_without_a_usable_key_sends_nothing() {
    let server = Server::ok().await;
    let e = secret_endpoint("gw", &server.base());
    for (secrets, expected) in [
        (CustomSecrets::Missing, ConnectError::MissingKey),
        (CustomSecrets::OriginChanged, ConnectError::OriginChanged),
    ] {
        let adapter = CustomSetup {
            endpoints: vec![(e.clone(), secrets)],
            resolver: TestResolver::new(&[]),
            local_only: false,
        }
        .adapters()
        .pop()
        .unwrap();
        assert_eq!(connect(&adapter).await, Err(expected));
        assert!(check_capabilities(&adapter, "m").await.is_err());
    }
    assert_eq!(server.connections(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Fähigkeiten prüfen

/// Fragt die Anfrage nach dem eingebauten Bild?
fn has_image(seen: &Seen) -> bool {
    seen.body.contains("\"image_url\"")
}

/// Ein Server, der Text, Schema, JSON, Bild und Embedding beherrscht; `image` ist die Antwort auf das Bild.
fn capable(seen: &Seen, image: &str) -> Reply {
    if seen.target.ends_with("/embeddings") {
        return answer(seen);
    }
    if has_image(seen) {
        return Reply::json(200, chat(image));
    }
    match seen.json()["response_format"]["type"].as_str() {
        Some("json_schema") => {
            let mut body = instance(&seen.schema().unwrap());
            for v in body.as_object_mut().unwrap().values_mut() {
                if v.is_boolean() {
                    *v = json!(true);
                }
            }
            Reply::json(200, chat(&body.to_string()))
        }
        Some("json_object") => Reply::json(200, chat("{\"ok\": true}")),
        _ => Reply::json(200, chat("OK")),
    }
}

async fn check(server: &Server) -> CheckResult {
    let mut e = endpoint("gw", &server.base());
    e.models[0].stated = Default::default();
    let result = check_capabilities(&adapter_of(&e), "m").await.unwrap();
    assert!(server.count() <= 6, "{} Requests", server.count());
    assert_eq!(server.count(), result.requests as usize);
    result
}

// spec: INTEG-161
// (11) Voll ausgestatteter Server: alles vorhanden, höchstens sechs Requests, nur eingebaute Eingaben.
#[tokio::test]
async fn a_capable_server_gets_all_capabilities() {
    let server = Server::start(|seen, _| capable(seen, "Red")).await;
    let r = check(&server).await;
    let c = r.capabilities;
    assert_eq!(
        (c.text, c.structured, c.vision, c.embeddings),
        (
            Some(true),
            Some(StructuredMode::Schema),
            Some(true),
            Some(true)
        )
    );
    let images: Vec<Seen> = server.seen().into_iter().filter(has_image).collect();
    assert_eq!(images.len(), 1, "ein Bild");
}

// spec: INTEG-161
// (11) HTTP 200 allein genügt nicht: Der Server übergeht `response_format` und das Bild und antwortet immer mit demselben
// Satz → nur Text.
#[tokio::test]
async fn ignored_parameters_are_not_capabilities() {
    let server = Server::start(|seen, _| {
        if seen.target.ends_with("/embeddings") {
            Reply::json(200, json!({"data": [{"index": 0, "embedding": []}]}))
        } else {
            Reply::json(200, chat("Gern! Wie kann ich helfen?"))
        }
    })
    .await;
    let c = check(&server).await.capabilities;
    assert_eq!(
        (c.text, c.structured, c.vision, c.embeddings),
        (
            Some(true),
            Some(StructuredMode::None),
            Some(false),
            Some(false)
        )
    );
}

// spec: INTEG-161
// (11) `Vision` nur, wenn die Farbe stimmt. Eine Ausrede, in der die Buchstabenfolge „red“ nur in einem anderen Wort steht,
// ist keine richtige Farbe.
#[tokio::test]
async fn vision_needs_the_right_color() {
    for (text, expected) in [
        ("Red", true),
        ("red.", true),
        ("The image is red.", true),
        ("Blue", false),
        ("", false),
        ("The image could not be rendered.", false),
        ("Image input is not configured for this model.", false),
    ] {
        let server = Server::start(move |seen, _| capable(seen, text)).await;
        assert_eq!(
            check(&server).await.capabilities.vision,
            Some(expected),
            "Antwort {text:?}"
        );
    }
}

// spec: INTEG-161
// (11) Lehnt der Server `max_tokens` mit 400 ab, folgt genau ein Versuch mit dem anderen Parameter; er gilt danach.
#[tokio::test]
async fn the_other_limit_parameter_is_tried_once() {
    let server = Server::start(|seen, _| {
        if seen.json().get("max_tokens").is_some() {
            error(400, "unsupported_parameter", "max_tokens")
        } else {
            capable(seen, "Red")
        }
    })
    .await;
    let r = check(&server).await;
    assert_eq!(r.limit_param, CustomLimitParam::MaxCompletionTokens);
    assert_eq!(r.capabilities.text, Some(true));
    assert_eq!(r.capabilities.structured, Some(StructuredMode::Schema));
}

// spec: INTEG-161
// (11) `json_schema` abgelehnt, `json_object` angenommen → `json`; nur Embeddings → kein Text.
#[tokio::test]
async fn partial_servers_get_partial_capabilities() {
    let server = Server::start(|seen, _| {
        if seen.json()["response_format"]["type"] == "json_schema" || has_image(seen) {
            error(400, "invalid_request_error", "nicht unterstützt")
        } else {
            capable(seen, "")
        }
    })
    .await;
    let c = check(&server).await.capabilities;
    assert_eq!(c.structured, Some(StructuredMode::Json));
    assert_eq!(c.vision, Some(false));

    let server = Server::start(|seen, _| {
        if seen.target.ends_with("/embeddings") {
            answer(seen)
        } else {
            error(400, "invalid_request_error", "kein Chat")
        }
    })
    .await;
    let c = check(&server).await.capabilities;
    assert_eq!((c.text, c.embeddings), (Some(false), Some(true)));
}

// spec: INTEG-161
// (11) Neues Modell ohne Prüfung: nur Text, `none` – auch bei vielsagendem Namen; die eigene Angabe geht vor der Prüfung.
#[test]
fn nothing_is_inferred_from_the_name() {
    let mut m = os_model::config::CustomModel {
        name: "gpt-6-vision-embedding-json".into(),
        ..Default::default()
    };
    let c = m.effective();
    assert_eq!(
        (c.text, c.structured, c.vision, c.embeddings),
        (true, StructuredMode::None, false, false)
    );
    m.checked.vision = Some(true);
    assert!(m.effective().vision);
    m.stated.vision = Some(false);
    assert!(!m.effective().vision);
}

// ---------------------------------------------------------------------------------------------------------------
// Datenflusstabelle

// spec: AI-018
// Je Region die genannten Werte, keine Zelle leer; `http` ins private Netz ist als unverschlüsselt erkennbar.
#[test]
fn the_data_flow_row_names_host_and_region() {
    let mut eu = endpoint("eu", "https://eu.compat.mock.test:8443/v1");
    eu.eu_statement = true;
    for (e, host, region, use_, stored, unencrypted) in [
        (
            endpoint("loop", "http://127.0.0.1:1234/v1"),
            "127.0.0.1:1234",
            "local",
            "local",
            "local",
            false,
        ),
        (
            eu,
            "eu.compat.mock.test:8443",
            "EU (user statement)",
            "unknown",
            "unknown",
            false,
        ),
        (
            endpoint("fern", "https://a.compat.mock.test/v1"),
            "a.compat.mock.test",
            "unknown",
            "unknown",
            "unknown",
            false,
        ),
        (
            endpoint("netz", "http://192.168.1.5:1234/v1"),
            "192.168.1.5:1234",
            "unknown",
            "unknown",
            "unknown",
            true,
        ),
    ] {
        let mut policies = ProviderPolicies::embedded();
        policies
            .labels
            .insert(e.provider_id(), format!("{} (custom endpoint)", e.name));
        let flow = TaskDataFlow {
            task: "decision".into(),
            provider: e.provider_id(),
            model: "m".into(),
            endpoint: e.base_url.clone(),
            region: Some(e.region().to_string()),
            fields: FieldSet::new([InputField::Url]),
            max_chars: Some(8_000),
            api: Some("chat-completions".into()),
        };
        let row = DataFlowRow::new(&flow, &policies, true);
        let cells = row.cells();
        let what = &e.id;
        assert!(
            cells[..11].iter().all(|c| !c.is_empty()),
            "{what}: {cells:?}"
        );
        assert_eq!(cells[1], format!("{} (custom endpoint)", e.name), "{what}");
        assert_eq!(cells[3], host, "{what}");
        assert_eq!(cells[4], region, "{what}");
        assert!(cells[9].starts_with(use_), "{what}: {cells:?}");
        assert!(cells[10].starts_with(stored), "{what}: {cells:?}");
        assert_eq!(row.unencrypted(), unencrypted, "{what}");
        assert_eq!(row.consent_key().origin, Some(e.origin()), "{what}");
    }
}
