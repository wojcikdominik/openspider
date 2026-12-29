//! Unabhängige Abnahme M4-P02a: Embedding- und Moderations-Prompts (04 INTEG-166, INTEG-161 (14) und (16), INTEG-177, INTEG-180;
//! 08 AI-008). Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_p02a_support/mod.rs"]
mod support;

use os_ai::run::RunEnv;
use os_model::ai::prompts::PromptPage;
use os_testsite::mocks::ai::embedding;
use serde_json::{json, Value};
use support::*;

const SUCCESS: &str = "Success";
const INVALID: &str = "Error: Invalid output";

fn close(stored: &[f32], expected: &[f64]) -> bool {
    let norm = expected.iter().map(|x| x * x).sum::<f64>().sqrt();
    stored.len() == expected.len()
        && stored
            .iter()
            .zip(expected)
            .all(|(a, b)| (f64::from(*a) - b / norm).abs() < 1e-5)
}

/// Eigener Endpunkt auf dem Raw-Server mit einem Embedding-Modell.
fn custom(mock: &Mock, raw: &Raw) -> RunEnv {
    let ep = cs::endpoint(
        "test",
        &format!("http://127.0.0.1:{}/v1", raw.addr.port()),
        vec![cs::embedding_model("emb")],
    );
    env_with(
        mock,
        &[ep],
        cs::Names::new(&[("127.0.0.1", &["127.0.0.1"])]),
    )
}

fn custom_prompt() -> Value {
    embed_prompt("v", json!({"provider": "custom:test", "model": "emb"}))
}

// spec: AI-008
// spec: INTEG-180
// spec: INTEG-177
// acceptance: independent
// 130 Seiten → 3 Requests (64, 64, 2); jede Seite erhält den Vektor ihres Texts mit Länge 1; ohne System-Prompt; ein zweiter Lauf
// sendet nichts.
#[tokio::test]
async fn pages_are_bundled_and_keep_their_own_vector() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-bundle");
    let ps = pages(130);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[embed_prompt("v", json!({"systemPrompt": "NICHT SENDEN"}))]);
    run(&env, &path, &cfg, &ps).await;
    let bodies = mock.bodies(EMBEDDINGS);
    let sizes: Vec<usize> = bodies.iter().map(|b| embedding_texts(b).len()).collect();
    assert_eq!(sizes, [64, 64, 2]);
    assert!(bodies
        .iter()
        .all(|b| !b.to_string().contains("NICHT SENDEN")));
    let stored = vectors(&path, "v");
    assert_eq!(stored.len(), 130);
    for (id, v) in &stored {
        assert!(
            close(v, &embedding(&format!("MARK-TEXT-{id}"), 768)),
            "Seite {id}"
        );
        let norm = v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt();
        assert!((norm - 1.0).abs() < 1e-6, "Länge {norm}");
    }
    assert!(statuses(&path, &cfg, "v").iter().all(|s| s == SUCCESS));
    assert_eq!(logged(&path).len(), 3);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(mock.posts(EMBEDDINGS).len(), 3);
}

// spec: AI-008
// spec: INTEG-180
// acceptance: independent
// Gleicher Text geht einmal hinaus, im selben Bündel und über Bündel hinweg; jede Seite hat ihren Vektor.
#[tokio::test]
async fn equal_texts_are_sent_once() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-equal");
    let ps: Vec<PromptPage> = (1..=100)
        .map(|i| text_page(i, &format!("Text {}", i % 7)))
        .collect();
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[embed_prompt("v", json!({}))]);
    let estimate = estimated(&env, &path, &cfg, &ps)["prompt:v"];
    run(&env, &path, &cfg, &ps).await;
    let mut sent: Vec<String> = mock
        .bodies(EMBEDDINGS)
        .iter()
        .flat_map(embedding_texts)
        .collect();
    sent.sort();
    let expected: Vec<String> = (0..7).map(|i| format!("Text {i}")).collect();
    assert_eq!(sent, expected);
    assert_eq!(estimate, mock.posts(EMBEDDINGS).len() as u64, "Voranschlag");
    let stored = vectors(&path, "v");
    assert_eq!(stored.len(), 100);
    for (id, v) in stored {
        assert!(
            close(&v, &embedding(&format!("Text {}", id % 7), 768)),
            "Seite {id}"
        );
    }
    assert!(statuses(&path, &cfg, "v")
        .iter()
        .all(|s| s.starts_with(SUCCESS)));
}

// spec: INTEG-161
// spec: AI-008
// acceptance: independent
// Zugeordnet wird nach `index`, nicht nach der Reihenfolge der Antwort.
#[tokio::test]
async fn answers_are_assigned_by_index() {
    let mock = Mock::start().await;
    let raw = Raw::start(|_, body, _| {
        let mut rows: Vec<(usize, Vec<f64>)> = embedding_texts(body)
            .iter()
            .map(|t| embedding(t, 8))
            .enumerate()
            .collect();
        rows.reverse();
        (200, embedding_reply(&rows))
    })
    .await;
    let ps = pages(5);
    for (env, p) in [
        (raw.as_openai(env(&mock)), embed_prompt("v", json!({}))),
        (custom(&mock, &raw), custom_prompt()),
    ] {
        let dir = tmp("p02a-index");
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[p]);
        run(&env, &path, &cfg, &ps).await;
        let stored = vectors(&path, "v");
        assert_eq!(stored.len(), 5);
        for (id, v) in stored {
            assert!(
                close(&v, &embedding(&format!("MARK-TEXT-{id}"), 8)),
                "Seite {id}"
            );
        }
    }
}

// spec: INTEG-161
// acceptance: independent
// Falsche Anzahl, doppelter oder fremder Index, wechselnde Dimension: `Error: Invalid output` für den ganzen Request; aus diesen
// Antworten wird kein Vektor gespeichert.
#[tokio::test]
async fn unusable_embedding_answers_store_no_vector() {
    type Bad = fn(Vec<(usize, Vec<f64>)>) -> Vec<(usize, Vec<f64>)>;
    let cases: [(&str, Bad); 6] = [
        ("Anzahl", |mut r| {
            r.pop();
            r
        }),
        ("doppelter Index", |mut r| {
            r[1].0 = 0;
            r
        }),
        ("Index außerhalb", |mut r| {
            r[1].0 = 99;
            r
        }),
        ("Index fehlt", |mut r| {
            r[1].0 = NO_INDEX;
            r
        }),
        ("wechselnde Dimension", |mut r| {
            r[1].1.truncate(4);
            r
        }),
        ("leerer Vektor", |mut r| {
            r[1].1.clear();
            r
        }),
    ];
    let mock = Mock::start().await;
    let mut accepted = Vec::new();
    for (name, bad) in cases {
        let raw = Raw::start(move |_, body, _| {
            let rows: Vec<(usize, Vec<f64>)> = embedding_texts(body)
                .iter()
                .map(|t| embedding(t, 8))
                .enumerate()
                .collect();
            // Einzelne Texte (Einzelwiederholung) bleiben ebenso unbrauchbar.
            let rows = if rows.len() > 1 {
                bad(rows)
            } else {
                Vec::new()
            };
            (200, embedding_reply(&rows))
        })
        .await;
        let env = custom(&mock, &raw);
        let dir = tmp("p02a-bad");
        let ps = pages(3);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[custom_prompt()]);
        run(&env, &path, &cfg, &ps).await;
        let got = statuses(&path, &cfg, "v");
        if got != [INVALID; 3] || !vectors(&path, "v").is_empty() {
            accepted.push((name, got));
        }
    }
    assert!(accepted.is_empty(), "übernommen: {accepted:#?}");
}

// spec: INTEG-180
// spec: AI-008
// acceptance: independent
// Eingestellte Dimension geht als Zahl hinaus; liefert der Anbieter eine andere, wird nichts gespeichert. Eine andere Dimension ist
// ein neuer Satz.
#[tokio::test]
async fn a_wrong_dimension_is_an_error() {
    let mock = Mock::start().await;
    let with = |n: u32| {
        config(&[embed_prompt(
            "v",
            json!({"parameters": [{"name": "dimensions", "value": n}]}),
        )])
    };
    let ps = pages(2);
    let dir = tmp("p02a-dim");
    let path = crawl(&dir.0, &ps);
    let ok = env(&mock);
    run(&ok, &path, &with(16), &ps).await;
    assert_eq!(mock.bodies(EMBEDDINGS)[0]["dimensions"], json!(16));
    let found = results(&path, &with(16), "v");
    assert_eq!(found[&1], (SUCCESS.into(), Some(json!({"dimensions": 16}))));
    run(&ok, &path, &with(32), &ps).await;
    assert_eq!(mock.posts(EMBEDDINGS).len(), 2);
    assert_eq!(
        results(&path, &with(32), "v")[&2].1,
        Some(json!({"dimensions": 32}))
    );

    let raw = Raw::start(|_, body, _| {
        let rows: Vec<_> = embedding_texts(body)
            .iter()
            .map(|t| embedding(t, 8))
            .enumerate()
            .collect();
        (200, embedding_reply(&rows))
    })
    .await;
    let dir = tmp("p02a-dim-bad");
    let path = crawl(&dir.0, &ps);
    run(&raw.as_openai(env(&mock)), &path, &with(16), &ps).await;
    assert_eq!(statuses(&path, &with(16), "v"), [INVALID; 2]);
    assert!(vectors(&path, "v").is_empty());
}

// spec: AI-008
// spec: INTEG-180
// acceptance: independent
// Ein Text über dem Kontextlimit verdirbt das Bündel nicht: Einzelversuche, nur er trägt den Fehler und hat keinen Vektor. Mit
// Begrenzung und „Fehlgeschlagene neu anfordern“ erhält auch er einen.
#[tokio::test]
async fn one_text_over_the_context_limit_fails_alone() {
    let mock = Mock::start().await;
    let raw = Raw::start(|_, body, _| {
        let texts = embedding_texts(body);
        if texts.iter().any(|t| t.chars().count() > 8_000) {
            let e = json!({"error": {"type": "invalid_request_error", "message": "maximum context length is 8000"}});
            return (400, e.to_string());
        }
        let rows: Vec<_> = texts.iter().map(|t| embedding(t, 8)).enumerate().collect();
        (200, embedding_reply(&rows))
    })
    .await;
    let env = raw.as_openai(env(&mock));
    let mut ps = pages(4);
    ps[2].page_text = Some("ä".repeat(12_000));
    let dir = tmp("p02a-ctx");
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[embed_prompt("v", json!({}))]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(
        raw.requests().len(),
        1 + 4,
        "Bündel und vier Einzelversuche"
    );
    assert_eq!(
        embedding_texts(&raw.requests()[0].1)[2].chars().count(),
        12_000,
        "ohne Begrenzung ungekürzt"
    );
    let got = statuses(&path, &cfg, "v");
    assert_eq!(
        got,
        [
            SUCCESS,
            SUCCESS,
            "Error: 400 maximum context length is 8000",
            SUCCESS
        ]
    );
    assert_eq!(
        vectors(&path, "v").into_keys().collect::<Vec<_>>(),
        [1, 2, 4]
    );

    let dir = tmp("p02a-ctx-limit");
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[embed_prompt("v", json!({"limitContent": true}))]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "v"), [SUCCESS; 4]);
    let last = raw.requests().pop().unwrap().1;
    assert_eq!(embedding_texts(&last)[2], "ä".repeat(5_000));
}

// spec: AI-008
// acceptance: independent
// Ein Endpunkt, der nur einen Text je Request annimmt: 1 + 10 Requests, 10 Vektoren.
#[tokio::test]
async fn an_endpoint_without_bundles_gets_single_texts() {
    let mock = Mock::start().await;
    let ep = cs::endpoint(
        "test",
        &cs::base(&mock, "compat.mock.test"),
        vec![cs::embedding_model("embed-single")],
    );
    let env = env_with(&mock, &[ep], cs::Names::mock());
    let dir = tmp("p02a-single");
    let ps = pages(10);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[embed_prompt(
        "v",
        json!({"provider": "custom:test", "model": "embed-single"}),
    )]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(cs::compat(&mock).len(), 11);
    assert_eq!(vectors(&path, "v").len(), 10);
}

// spec: AI-013
// spec: AI-008
// acceptance: independent
// Budget bei Bündeln: Reservierung = ⌈Tokens × 1,25⌉ × Preis. Passt das Bündel genau, geht es hinaus; 1 µUSD weniger → nichts,
// auch keine Einzeltexte.
#[tokio::test]
async fn a_bundle_is_reserved_as_a_whole() {
    // Zwei Texte mit zusammen 700 Zeichen: 200 Tokens, reserviert 250 µUSD bei 1 USD je 1 Mio.
    let ps = vec![
        text_page(1, &"a".repeat(350)),
        text_page(2, &"b".repeat(350)),
    ];
    for (limit, sent) in [(250, 1), (249, 0)] {
        let mock = Mock::start().await;
        let dir = tmp("p02a-embed-budget");
        let path = crawl(&dir.0, &ps);
        let cfg = budget(config(&[embed_prompt("v", json!({}))]), limit);
        run_confirmed(
            &env(&mock),
            &path,
            &cfg,
            &ps,
            os_ai::decisions::exec::Selection::Open,
        )
        .await;
        assert_eq!(mock.posts(EMBEDDINGS).len(), sent, "Budget {limit}");
        let status = if sent == 1 {
            SUCCESS
        } else {
            "Budget exceeded"
        };
        assert_eq!(statuses(&path, &cfg, "v"), [status; 2]);
    }
}

// spec: INTEG-166
// spec: INTEG-177
// acceptance: independent
// Moderation: `flagged` und die markierten Kategorien; gesendet werden nur Modell und Text, auch ohne System-Prompt; Kosten 0.
#[tokio::test]
async fn moderation_stores_flagged_and_the_marked_categories() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-mod");
    let ps = vec![
        text_page(1, "harmlos"),
        text_page(2, "MOCK-FLAG:violence und MOCK-FLAG:hate"),
    ];
    let path = crawl(&dir.0, &ps);
    let mut p = moderation_prompt("m");
    p["systemPrompt"] = json!("NICHT SENDEN");
    let cfg = config(&[p]);
    run(&env, &path, &cfg, &ps).await;
    let found = results(&path, &cfg, "m");
    assert_eq!(
        found[&1],
        (
            SUCCESS.into(),
            Some(json!({"flagged": false, "categories": []}))
        )
    );
    let (status, result) = found[&2].clone();
    let result = result.unwrap();
    assert_eq!(
        (status.as_str(), &result["flagged"]),
        (SUCCESS, &json!(true))
    );
    let mut categories = strings(&result["categories"]);
    categories.sort();
    assert_eq!(categories, ["hate", "violence"]);
    for b in mock.bodies(MODERATIONS) {
        let keys: Vec<&String> = b.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["input", "model"], "{b}");
    }
    assert_eq!(cost(&path), 0);
}

// spec: INTEG-166
// acceptance: independent
// Kategorien, die OpenSpider nicht kennt, erscheinen wie vom Anbieter gemeldet; nicht markierte nicht.
#[tokio::test]
async fn unknown_moderation_categories_are_kept() {
    let mock = Mock::start().await;
    let raw = Raw::start(|_, _, _| {
        let reply = json!({"id": "x", "model": "m", "results": [{"flagged": true,
            "categories": {"illicit/violent": true, "zukunft-2027": true, "hate": false},
            "category_scores": {"illicit/violent": 0.9}, "neues_feld": {"a": 1}}]});
        (200, reply.to_string())
    })
    .await;
    let env = raw.as_openai(env(&mock));
    let dir = tmp("p02a-mod-new");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[moderation_prompt("m")]);
    run(&env, &path, &cfg, &ps).await;
    let (status, result) = results(&path, &cfg, "m")[&1].clone();
    assert_eq!(status, SUCCESS);
    let mut categories = strings(&result.unwrap()["categories"]);
    categories.sort();
    assert_eq!(categories, ["illicit/violent", "zukunft-2027"]);
}

// spec: INTEG-166
// spec: AI-020
// acceptance: independent
// Unlesbare Antworten sind `Error: Invalid output` – nie `flagged = false`; HTTP-Fehler tragen Code und Meldung.
#[tokio::test]
async fn unusable_moderation_answers_are_errors() {
    let mock = Mock::start().await;
    for (status, reply, expected) in [
        (200, "{kaputt".to_string(), INVALID),
        (200, "{}".to_string(), INVALID),
        (200, json!({"results": []}).to_string(), INVALID),
        (
            200,
            json!({"results": [{"categories": {"hate": true}}]}).to_string(),
            INVALID,
        ),
        (
            200,
            json!({"results": [{"flagged": "nein", "categories": {}}]}).to_string(),
            INVALID,
        ),
        (200, "<html>Gateway</html>".to_string(), INVALID),
        (
            400,
            json!({"error": {"type": "invalid_request_error", "message": "Bad input"}}).to_string(),
            "Error: 400 Bad input",
        ),
    ] {
        let answer = reply.clone();
        let raw = Raw::start(move |_, _, _| (status, answer.clone())).await;
        let env = raw.as_openai(env(&mock));
        let dir = tmp("p02a-mod-bad");
        let ps = pages(1);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[moderation_prompt("m")]);
        run(&env, &path, &cfg, &ps).await;
        assert_eq!(
            results(&path, &cfg, "m")[&1],
            (expected.to_string(), None),
            "{status} {reply}"
        );
    }
}
