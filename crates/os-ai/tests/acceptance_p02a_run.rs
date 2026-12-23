//! Unabhängige Abnahme M4-P02a: Läufe eigener Prompts gegen Mocks (04 INTEG-162, -164, -172, -173; 08 AI-012 bis AI-020, AI-024).
//! Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_p02a_support/mod.rs"]
mod support;

use std::collections::BTreeMap;

use os_ai::cost::estimate::Executable;
use os_ai::decisions::exec::{RunEnd, Selection};
use os_ai::policy::{ConsentBook, ConsentGate, ConsentKey, FieldSet, RedactionSettings};
use os_ai::run::{controls, JobConfirmation};
use os_ai::tasks::prompts::run::{estimate_prompts, run_prompts, PromptsError};
use os_model::budget::{MicroUsd, AREA_AI};
use serde_json::{json, Value};
use support::*;

const SUCCESS: &str = "Success";
const CACHED: &str = "Success (cached)";
const BUDGET: &str = "Budget exceeded";
const PENDING: &str = "Pending";
const CONSENT: &str = "Pending (consent)";

fn count(statuses: &[String], wanted: &str) -> usize {
    statuses.iter().filter(|s| *s == wanted).count()
}

fn fields(ids: &[&str]) -> FieldSet {
    FieldSet::from_ids(ids.iter().copied()).unwrap()
}

// spec: INTEG-162
// spec: AI-070
// acceptance: independent
// Request eines Chat-Prompts: Ausgabegrenze 6.144 bzw. Grenze des Modells, kein Reasoning-Parameter, `store: false`; Anweisung und
// Eingabe getrennt; Antwort als Text gespeichert, Protokoll `model-default`.
#[tokio::test]
async fn a_chat_request_has_the_fixed_limit_and_no_reasoning_parameter() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-chat");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let system = json!({"parameters": [], "systemPrompt": "Antworte auf Deutsch."});
    let mut small = system.clone();
    small["model"] = json!("m-small");
    let mut claude = system.clone();
    claude["provider"] = json!("anthropic");
    claude["model"] = json!("mock-claude");
    let cfg = config(&[prompt("a", system), prompt("b", small), prompt("c", claude)]);
    let out = run(&env, &path, &cfg, &ps).await;
    assert_eq!((out.end, out.requests), (RunEnd::Completed, 3));

    let bodies = mock.bodies(RESPONSES);
    let limits: Vec<_> = bodies
        .iter()
        .map(|b| {
            (
                b["model"].as_str().unwrap(),
                b["max_output_tokens"].as_u64(),
            )
        })
        .collect();
    assert_eq!(limits, [("m-chat", Some(6_144)), ("m-small", Some(4_000))]);
    for b in &bodies {
        assert!(b.get("reasoning").is_none(), "{b}");
        assert_eq!(b["store"], json!(false));
        assert_eq!(input_texts(b), ["Fasse zusammen.", "MARK-TEXT-1"]);
        let mut rest = b.clone();
        rest["input"] = Value::Null;
        assert!(rest.to_string().contains("Antworte auf Deutsch."));
        assert!(!rest.to_string().contains("MARK-"), "{rest}");
    }
    let b = &mock.bodies(MESSAGES)[0];
    assert_eq!(b["max_tokens"], json!(6_144));
    assert!(b.get("thinking").is_none() && b.get("output_config").is_none());
    assert!(b["system"].to_string().contains("Antworte auf Deutsch."));
    assert!(!b["system"].to_string().contains("MARK-"));
    assert!(b["messages"].to_string().contains("MARK-TEXT-1"));

    for id in ["a", "b", "c"] {
        assert_eq!(
            results(&path, &cfg, id)[&1],
            (SUCCESS.into(), Some(json!("{\"ok\":true}"))),
            "{id}"
        );
    }
    for row in logged(&path) {
        assert_eq!(
            row.details.reasoning_level.as_deref(),
            Some("model-default")
        );
    }
}

// spec: INTEG-162
// spec: INTEG-175
// acceptance: independent
// Der Nutzerwert ersetzt die Ausgabegrenze (kein doppelter Schlüssel) und geht als Zahl hinaus.
#[tokio::test]
async fn user_parameters_replace_the_default_once() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-param");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let params =
        json!([{"name": "max_tokens", "value": 300}, {"name": "temperature", "value": 0.2}]);
    let cfg = config(&[
        prompt("a", json!({"parameters": params})),
        prompt(
            "c",
            json!({"parameters": params, "provider": "anthropic", "model": "mock-claude"}),
        ),
    ]);
    run(&env, &path, &cfg, &ps).await;
    let raw = &mock.posts(MESSAGES)[0].body;
    assert_eq!(raw.matches("\"max_tokens\"").count(), 1);
    assert_eq!(mock.bodies(MESSAGES)[0]["max_tokens"], json!(300));
    let raw = &mock.posts(RESPONSES)[0].body;
    assert_eq!(
        raw.matches("max_output_tokens").count() + raw.matches("\"max_tokens\"").count(),
        1
    );
    assert_eq!(mock.bodies(RESPONSES)[0]["max_output_tokens"], json!(300));
    assert_eq!(mock.bodies(RESPONSES)[0]["temperature"], json!(0.2));
}

// spec: INTEG-162
// spec: AI-020
// acceptance: independent
// Abbruch an der Ausgabegrenze: kein Teiltext, keine Wiederholung, Kosten verbucht; „Fehlgeschlagene erneut“ sendet wieder.
#[tokio::test]
async fn output_limit_is_an_error_without_partial_text_or_retry() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-limit");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    mock.scenario("openai", "output-limit", 1).await;
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(
        results(&path, &cfg, "a")[&1],
        ("Error: Output limit reached".into(), None)
    );
    assert_eq!(mock.posts(RESPONSES).len(), 1);
    let row = &logged(&path)[0].record;
    assert_eq!(row.http_status, Some(200));
    assert_eq!(row.error_code.as_deref(), Some("max_output_tokens"));
    assert!(row.cost.0 > 0);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(
        mock.posts(RESPONSES).len(),
        1,
        "Fehler ist kein offener Eintrag"
    );
    select(&env, &path, &cfg, &ps, Selection::Failed).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS]);
    assert_eq!(mock.posts(RESPONSES).len(), 2);
}

// spec: INTEG-172
// acceptance: independent
// Der Mock empfängt genau 5.000 Zeichen Inhalt; ein Kontextfehler steht in der Form aus 08 und lässt sich neu anfordern.
#[tokio::test]
async fn the_mock_receives_exactly_the_limit_and_context_errors_are_stored() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-context");
    let long: String = (0..20_000)
        .map(|i| {
            if (4_998..5_002).contains(&i) {
                'ü'
            } else {
                'x'
            }
        })
        .collect();
    let ps = vec![text_page(1, &long)];
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    mock.scenario("openai", "context-length", 1).await;
    run(&env, &path, &cfg, &ps).await;
    let sent = input_texts(&mock.bodies(RESPONSES)[0]);
    assert_eq!(sent[1].chars().count(), 5_000);
    assert!(long.starts_with(&sent[1]) && sent[1].ends_with("üü"));
    let (status, result) = results(&path, &cfg, "a")[&1].clone();
    assert_eq!(status, "Error: 400 maximum context length exceeded");
    assert_eq!(result, None);
    assert_eq!(mock.posts(RESPONSES).len(), 1, "400 wird nicht wiederholt");
    select(&env, &path, &cfg, &ps, Selection::Failed).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS]);
}

// spec: INTEG-164
// acceptance: independent
// Steuerzeichen, Anführungszeichen und sehr lange Werte kommen unverändert als gültiges JSON an.
#[tokio::test]
async fn control_characters_and_long_values_arrive_intact() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-control");
    let odd = "A\u{0}B\u{1b}[31m\"C\\\u{2028}\u{202e}\r\n{{url}}\u{7f}Z";
    let ps = vec![text_page(1, odd), text_page(2, &"é😀".repeat(100_000))];
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({"limitContent": false}))]);
    run(&env, &path, &cfg, &ps).await;
    let bodies = mock.bodies(RESPONSES);
    assert_eq!(input_texts(&bodies[0])[1], odd);
    assert_eq!(input_texts(&bodies[1])[1], "é😀".repeat(100_000));
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, SUCCESS]);
}

// spec: INTEG-173
// spec: AI-012
// acceptance: independent
// 3 Seiten, 1 ohne Extraktionswert → 2 Requests, `Skipped (empty input)`, keine Protokollzeile und keine Kosten dafür; der
// Voranschlag zählt dieselben Requests. Alles leer → 0 Requests, 0 Kosten.
#[tokio::test]
async fn empty_inputs_cost_nothing() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-empty");
    let mut ps = pages(3);
    ps[1].extractions.insert("Preis".into(), String::new());
    let path = crawl(&dir.0, &ps);
    let extraction = json!({"type": "customExtraction", "extractor": "Preis"});
    let cfg = config(&[prompt("a", json!({"input": extraction}))]);
    assert_eq!(
        estimated(&env, &path, &cfg, &ps),
        BTreeMap::from([("prompt:a".to_string(), 2)])
    );
    assert_eq!(mock.log().len(), 0, "der Voranschlag sendet nichts");
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(mock.posts(RESPONSES).len(), 2);
    assert_eq!(
        statuses(&path, &cfg, "a"),
        [SUCCESS, "Skipped (empty input)", SUCCESS]
    );
    assert_eq!(logged(&path).len(), 2);

    let dir = tmp("p02a-all-empty");
    let ps: Vec<_> = (1..=3).map(|i| text_page(i, " ")).collect();
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("a", json!({})),
        embed_prompt("e", json!({})),
        moderation_prompt("m"),
    ]);
    let before = mock.log().len();
    let mut asks = env.clone();
    asks.threshold = MicroUsd(0);
    let out = run(&asks, &path, &cfg, &ps).await;
    assert_eq!(out.end, RunEnd::Completed, "nichts zu bestätigen");
    assert_eq!(mock.log().len(), before);
    for id in ["a", "e", "m"] {
        assert_eq!(
            count(&statuses(&path, &cfg, id), "Skipped (empty input)"),
            3,
            "{id}"
        );
    }
    assert_eq!(logged(&path).len(), 0);
}

// spec: INTEG-162
// acceptance: independent
// Prompts laufen nur für interne HTML-URLs mit Status 200, auch wenn sie nicht indexierbar sind; je URL und Prompt ein Request,
// ein zweiter Lauf sendet nichts.
#[tokio::test]
async fn only_internal_html_pages_with_status_200_and_only_once() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-scope");
    let ps = pages(7);
    let path = crawl(&dir.0, &ps);
    open(&path)
        .conn()
        .execute_batch(
            "UPDATE urls SET is_internal = 0 WHERE id = 2; UPDATE urls SET status_code = 404 WHERE id = 3; \
             UPDATE urls SET status_code = 301 WHERE id = 4; UPDATE urls SET content_class = 'Images' WHERE id = 5; \
             UPDATE urls SET status_code = NULL WHERE id = 6; UPDATE urls SET indexability = 'Non-Indexable' WHERE id = 7;",
        )
        .unwrap();
    let cfg = config(&[
        prompt("a", json!({})),
        prompt("b", json!({"prompt": "Anders."})),
    ]);
    run(&env, &path, &cfg, &ps).await;
    run(&env, &path, &cfg, &ps).await;
    let mut sent: Vec<Vec<String>> = mock.bodies(RESPONSES).iter().map(input_texts).collect();
    sent.sort();
    assert_eq!(
        sent,
        [
            ["Anders.", "MARK-TEXT-1"],
            ["Anders.", "MARK-TEXT-7"],
            ["Fasse zusammen.", "MARK-TEXT-1"],
            ["Fasse zusammen.", "MARK-TEXT-7"]
        ]
    );
}

// spec: AI-024
// spec: AI-014
// acceptance: independent
// Schwärzung im Request und Zahl der Ersetzungen im Protokoll; der Cache rechnet mit dem geschwärzten Text.
#[tokio::test]
async fn redactions_are_logged_and_the_cache_uses_the_redacted_text() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    env.redaction = RedactionSettings::default();
    let dir = tmp("p02a-redact");
    let ps = vec![
        text_page(
            1,
            "Mail max@example.com, Tel. +49 30 1234567, DE89370400440532013000",
        ),
        text_page(
            2,
            "Mail eva@example.org, Tel. +49 40 7654321, DE89370400440532013000",
        ),
    ];
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    run(&env, &path, &cfg, &ps).await;
    let posts = mock.posts(RESPONSES);
    assert_eq!(posts.len(), 1, "gleicher geschwärzter Text");
    for secret in ["max@", "eva@", "1234567", "DE89"] {
        assert!(!posts[0].body.contains(secret), "{secret}");
    }
    for mark in ["[EMAIL]", "[PHONE]", "[IBAN]"] {
        assert!(posts[0].body.contains(mark), "{mark}");
    }
    assert_eq!(logged(&path)[0].record.redactions, 3);
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, CACHED]);
}

// spec: AI-018
// acceptance: independent
// Einwilligung je Anbieter, Aufgabe und Feldmenge: Ohne sie `Pending (consent)` und 0 Requests; eine für eine andere Aufgabe,
// einen anderen Anbieter oder weniger Felder reicht nicht; nach der Erteilung gehen genau die wartenden Einträge hinaus.
#[tokio::test]
async fn consent_is_checked_per_provider_task_and_fields() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    env.consent = ConsentGate::dialog(ConsentBook::new());
    let grant = |provider: &str, task: &str, ids: &[&str]| {
        env.consent
            .grant(ConsentKey::new(provider, task, fields(ids)), 1, None)
            .unwrap();
    };
    let dir = tmp("p02a-consent");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("a", json!({})),
        prompt("t", json!({"prompt": "Zu {{title}}"})),
        embed_prompt("e", json!({})),
        moderation_prompt("m"),
        prompt(
            "c",
            json!({"provider": "anthropic", "model": "mock-claude"}),
        ),
    ]);
    grant("openai", "decision", &["page_text", "title"]);
    grant("gemini", "prompt", &["page_text", "title"]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(mock.log().len(), 0);
    for id in ["a", "t", "e", "m", "c"] {
        assert_eq!(statuses(&path, &cfg, id), [CONSENT, CONSENT], "{id}");
    }
    assert_eq!(logged(&path).len(), 0);

    grant("openai", "prompt", &["page_text"]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, SUCCESS]);
    assert_eq!(
        statuses(&path, &cfg, "t"),
        [CONSENT, CONSENT],
        "Feld title fehlt"
    );
    for id in ["e", "m", "c"] {
        assert_eq!(statuses(&path, &cfg, id), [CONSENT, CONSENT], "{id}");
    }
    assert_eq!(mock.log().len(), 2);

    grant("openai", "prompt", &["page_text", "title"]);
    grant("openai", "embedding", &["page_text"]);
    grant("openai", "moderation", &["page_text"]);
    grant("anthropic", "prompt", &["page_text"]);
    run(&env, &path, &cfg, &ps).await;
    for id in ["a", "t", "e", "m", "c"] {
        assert_eq!(statuses(&path, &cfg, id), [SUCCESS, SUCCESS], "{id}");
    }
    assert_eq!(
        (
            mock.posts(RESPONSES).len(),
            mock.posts(EMBEDDINGS).len(),
            mock.posts(MODERATIONS).len(),
            mock.posts(MESSAGES).len()
        ),
        (4, 1, 2, 2)
    );
}

// spec: AI-018
// acceptance: independent
// Widerruf während des Laufs: Der laufende Request wird übernommen, danach geht nichts mehr an diesen Anbieter.
#[tokio::test]
async fn revoking_consent_stops_the_open_entries_of_the_provider() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    env.consent = ConsentGate::dialog(ConsentBook::new());
    for p in ["openai", "ollama"] {
        env.consent
            .grant(
                ConsentKey::new(p, "prompt", fields(&["page_text"])),
                1,
                None,
            )
            .unwrap();
    }
    let dir = tmp("p02a-revoke");
    let ps = pages(3);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({})), ollama_prompt("o")]);
    mock.hold("openai", 1).await;
    tokio::join!(run(&env, &path, &cfg, &ps), async {
        mock.until("Request 1", |_| mock.held(RESPONSES) == 1).await;
        env.consent.revoke_provider("openai").unwrap();
        mock.release("openai", 1).await;
    });
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, CONSENT, CONSENT]);
    assert_eq!(statuses(&path, &cfg, "o"), [SUCCESS, SUCCESS, SUCCESS]);
    assert_eq!(mock.posts(RESPONSES).len(), 1);
}

// spec: AI-018
// spec: INTEG-161
// acceptance: independent
// Eigener Endpunkt: Die Einwilligung hängt am Ursprung; nach einer Adressänderung geht ohne neue Einwilligung nichts hinaus.
#[tokio::test]
async fn consent_of_a_custom_endpoint_is_bound_to_its_address() {
    let mock = Mock::start().await;
    let dir = tmp("p02a-origin");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt(
        "x",
        json!({"provider": "custom:test", "model": "full"}),
    )]);
    let gate = ConsentGate::dialog(ConsentBook::new());
    let make = |host: &str| {
        let ep = cs::endpoint(
            "test",
            &cs::base(&mock, host),
            vec![cs::model("full", os_model::config::StructuredMode::Schema)],
        );
        let mut e = env_with(&mock, &[ep], cs::Names::mock());
        e.consent = gate.clone();
        e
    };
    let origin = |host: &str| Some(format!("http://{host}:{}", mock.addr().port()));
    let key = |host: &str| {
        ConsentKey::new("custom:test", "prompt", fields(&["page_text"])).with_origin(origin(host))
    };
    gate.grant(key("a.compat.mock.test"), 1, None).unwrap();
    run(&make("b.compat.mock.test"), &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "x"), [CONSENT]);
    assert_eq!(mock.log().len(), 0);
    gate.grant(key("b.compat.mock.test"), 2, None).unwrap();
    run(&make("b.compat.mock.test"), &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "x"), [SUCCESS]);
    assert_eq!(cs::compat(&mock).len(), 1);
}

// spec: AI-019
// acceptance: independent
// „Nur lokal“ und „EU erzwingen“ gelten für Chat, Embeddings und Moderation: `Skipped (policy)`, 0 Requests; Ollama läuft.
#[tokio::test]
async fn policies_apply_to_all_categories() {
    use os_ai::decisions::routing::RoutingPolicy;
    use os_model::config::AiPolicy;
    for policy in [AiPolicy::LocalOnly, AiPolicy::EuOnly] {
        let mock = Mock::start().await;
        let mut env = env(&mock);
        env.policy = RoutingPolicy::from_config(&policy);
        let env = env.with_policy();
        let dir = tmp("p02a-policy");
        let ps = pages(2);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[
            prompt("a", json!({})),
            embed_prompt("e", json!({})),
            moderation_prompt("m"),
            prompt(
                "c",
                json!({"provider": "anthropic", "model": "mock-claude"}),
            ),
            ollama_prompt("o"),
        ]);
        run(&env, &path, &cfg, &ps).await;
        for id in ["a", "e", "m", "c"] {
            assert_eq!(
                statuses(&path, &cfg, id),
                ["Skipped (policy)", "Skipped (policy)"],
                "{id} {policy:?}"
            );
        }
        assert_eq!(statuses(&path, &cfg, "o"), [SUCCESS, SUCCESS], "{policy:?}");
        assert_eq!(mock.log().len(), 2, "nur Ollama");
    }
}

// spec: AI-013
// acceptance: independent
// Budget genau am Rand. Reservierung je Request 1.000 µUSD, Ist-Kosten 3 µUSD (3 Ausgabe-Tokens): Ein Request geht hinaus,
// solange Verbrauch + Reservierung höchstens das Budget ist.
#[tokio::test]
async fn the_budget_is_exact_at_the_edge() {
    for (limit, expected) in [
        (0, 0),
        (999, 0),
        (1_000, 1),
        (1_002, 1),
        (1_003, 2),
        (1_006, 3),
    ] {
        let mock = Mock::start().await;
        let env = env(&mock);
        let dir = tmp("p02a-edge");
        let ps = pages(5);
        let path = crawl(&dir.0, &ps);
        let cfg = budget(config(&[prompt("a", json!({}))]), limit);
        run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
        let got = statuses(&path, &cfg, "a");
        assert_eq!(
            (
                mock.posts(RESPONSES).len(),
                count(&got, SUCCESS),
                count(&got, BUDGET)
            ),
            (expected, expected, 5 - expected),
            "Budget {limit}"
        );
        assert_eq!(cost(&path), 3 * expected as u64);
        assert_eq!(logged(&path).len(), expected);
    }
}

// spec: AI-013
// acceptance: independent
// Vier gleichzeitige Anfragen überschreiten das Budget nicht: höchstens so viele Reservierungen, wie hineinpassen.
#[tokio::test]
async fn parallel_requests_stay_within_the_budget() {
    let mock = Mock::start().await;
    let env = parallel(env(&mock), 4);
    let dir = tmp("p02a-parallel");
    let ps = pages(80);
    let path = crawl(&dir.0, &ps);
    let cfg = budget(config(&[prompt("a", json!({}))]), 2_100);
    mock.hold("openai", 2).await;
    tokio::join!(
        run_confirmed(&env, &path, &cfg, &ps, Selection::Open),
        async {
            mock.until("zwei gleichzeitige", |_| mock.held(RESPONSES) == 2)
                .await;
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            assert_eq!(
                mock.posts(RESPONSES).len(),
                2,
                "zwei Reservierungen füllen das Budget"
            );
            mock.release("openai", 2).await;
        }
    );
    assert!(cost(&path) <= 2_100);
    assert_eq!(logged(&path).len(), mock.posts(RESPONSES).len());
    let got = statuses(&path, &cfg, "a");
    assert_eq!(count(&got, SUCCESS) + count(&got, BUDGET), 80, "{got:?}");
}

// spec: AI-013
// acceptance: independent
// „Budget erhöhen und fortsetzen“ sendet genau die Einträge mit `Budget exceeded`.
#[tokio::test]
async fn raising_the_budget_sends_only_the_stopped_entries() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-raise");
    let ps = pages(4);
    let path = crawl(&dir.0, &ps);
    let cfg = budget(config(&[prompt("a", json!({}))]), 1_000);
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(mock.posts(RESPONSES).len(), 1);
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(mock.posts(RESPONSES).len(), 1, "fertige Einträge bleiben");
    let mut limits = cfg.ai.budget.clone();
    limits.crawl = MicroUsd(1_000_000);
    os_store::ai::budget::save_limits(open(&path).conn(), &limits).unwrap();
    run_confirmed(&env, &path, &cfg, &ps, Selection::BudgetExceeded).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 4]);
    let mut texts: Vec<String> = mock
        .bodies(RESPONSES)
        .iter()
        .map(|b| input_texts(b)[1].clone())
        .collect();
    texts.sort();
    assert_eq!(
        texts,
        ["MARK-TEXT-1", "MARK-TEXT-2", "MARK-TEXT-3", "MARK-TEXT-4"]
    );
    assert_eq!(cost(&path), 12);
}

// spec: AI-013
// spec: AI-020
// acceptance: independent
// Kostenlose Einträge laufen auch bei erreichtem Budget (Nachtrag K4-60): Moderation und Ollama enden mit `Success`, obwohl der
// bezahlte Prompt das Budget nach dem ersten Request erreicht.
#[tokio::test]
async fn free_prompts_continue_when_the_budget_is_reached() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-free");
    let ps = pages(4);
    let path = crawl(&dir.0, &ps);
    let cfg = budget(
        config(&[
            prompt("a", json!({})),
            moderation_prompt("m"),
            ollama_prompt("o"),
        ]),
        1_000,
    );
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(
        statuses(&path, &cfg, "a"),
        [SUCCESS, BUDGET, BUDGET, BUDGET]
    );
    assert_eq!(
        statuses(&path, &cfg, "m"),
        [SUCCESS; 4],
        "Moderation ist kostenlos"
    );
    assert_eq!(
        statuses(&path, &cfg, "o"),
        [SUCCESS; 4],
        "Ollama ist kostenlos"
    );
}

// spec: AI-013
// acceptance: independent
// Budget 0: nur Einträge mit Reservierung 0.
#[tokio::test]
async fn with_budget_zero_only_free_prompts_run() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-zero");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = budget(
        config(&[
            moderation_prompt("m"),
            ollama_prompt("o"),
            prompt("a", json!({})),
            embed_prompt("e", json!({})),
        ]),
        0,
    );
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(statuses(&path, &cfg, "a"), [BUDGET; 2]);
    assert_eq!(statuses(&path, &cfg, "e"), [BUDGET; 2]);
    assert_eq!(statuses(&path, &cfg, "o"), [SUCCESS; 2]);
    assert_eq!(statuses(&path, &cfg, "m"), [SUCCESS; 2]);
}

// spec: AI-013
// spec: AI-015
// acceptance: independent
// Cache-Treffer werden auch nach erreichtem Budget ausgeführt (Nachtrag K4-60).
#[tokio::test]
async fn cache_hits_are_served_after_the_budget_is_reached() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-cache-budget");
    let ps = vec![
        text_page(1, "gleich"),
        text_page(2, "anders"),
        text_page(3, "gleich"),
    ];
    let path = crawl(&dir.0, &ps);
    let cfg = budget(config(&[prompt("a", json!({}))]), 1_000);
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(mock.posts(RESPONSES).len(), 1);
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, BUDGET, CACHED]);
}

// spec: AI-013
// acceptance: independent
// Kostet eine Antwort mehr als reserviert, wird der Mehrbetrag verbucht und kein bezahlter Request mehr gesendet; kostenlose
// laufen weiter.
#[tokio::test]
async fn an_answer_above_its_reservation_stops_paid_requests() {
    let mock = Mock::start().await;
    let raw = Raw::start(|_, _, _| (200, responses_reply("Text", 5_000))).await;
    let env = raw.as_openai(env(&mock));
    let dir = tmp("p02a-over");
    let ps = pages(3);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({})), ollama_prompt("o")]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(raw.requests().len(), 1);
    let rows = logged(&path);
    let over: Vec<_> = rows.iter().filter(|r| r.record.over_reservation).collect();
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].record.cost, MicroUsd(5_000));
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, BUDGET, BUDGET]);
    assert_eq!(statuses(&path, &cfg, "o"), [SUCCESS; 3]);
}

// spec: AI-013
// acceptance: independent
// Teilbudgets: `prompt` stoppt nur Chat-Prompts, „KI gesamt“ alle bezahlten.
#[tokio::test]
async fn sub_budgets_stop_their_scope_only() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let ps = pages(3);
    let prompts = [prompt("a", json!({})), embed_prompt("e", json!({}))];
    let dir = tmp("p02a-task-budget");
    let path = crawl(&dir.0, &ps);
    let mut cfg = config(&prompts);
    cfg.ai.budget.tasks = BTreeMap::from([(
        AREA_AI.to_string(),
        BTreeMap::from([("prompt".to_string(), MicroUsd(1_000))]),
    )]);
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, BUDGET, BUDGET]);
    assert_eq!(statuses(&path, &cfg, "e"), [SUCCESS; 3]);

    let dir = tmp("p02a-area-budget");
    let path = crawl(&dir.0, &ps);
    let mut cfg = config(&prompts);
    cfg.ai.budget.areas = BTreeMap::from([(AREA_AI.to_string(), MicroUsd(999))]);
    let before = mock.posts(RESPONSES).len();
    run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(statuses(&path, &cfg, "a"), [BUDGET; 3]);
    assert_eq!(mock.posts(RESPONSES).len(), before);
}

// spec: AI-012
// spec: AI-020
// acceptance: independent
// Modell ohne Preis: `Skipped (price unknown)`, 0 Requests, im Voranschlag nicht ausführbar mit Grund; andere Prompts laufen.
#[tokio::test]
async fn a_model_without_price_sends_nothing() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-unpriced");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("u", json!({"model": "m-unpriced"})),
        prompt("a", json!({})),
    ]);
    let rows = estimate_prompts(&env, &job(&path, &cfg, &ps, Selection::Open)).unwrap();
    assert_eq!(rows[0].estimate.executable, Executable::PriceUnknown);
    assert_eq!(rows[1].estimate.executable, Executable::Yes);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "u"), ["Skipped (price unknown)"; 2]);
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 2]);
    assert_eq!(mock.posts(RESPONSES).len(), 2);
}

// spec: AI-013
// spec: INTEG-161
// acceptance: independent
// Eigener Endpunkt „ohne Preis ausführen“: Voranschlag immer, danach höchstens die eingestellte Zahl Requests; Wiederholungen
// zählen mit; bei Budget 0 nichts.
#[tokio::test]
async fn unpriced_custom_models_are_confirmed_and_capped() {
    let mock = Mock::start().await;
    let mut model = cs::model("full", os_model::config::StructuredMode::Schema);
    model.billing = Some(os_model::config::CustomBilling::Unpriced);
    let mut ep = cs::endpoint("test", &cs::base(&mock, "compat.mock.test"), vec![model]);
    ep.unpriced_request_limit = 3;
    let env = env_with(&mock, &[ep], cs::Names::mock());
    let ps = pages(5);
    let dir = tmp("p02a-cap");
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt(
        "x",
        json!({"provider": "custom:test", "model": "full"}),
    )]);
    let out = run(&env, &path, &cfg, &ps).await;
    assert_eq!(out.end, RunEnd::NeedsConfirmation);
    assert_eq!(cs::compat(&mock).len(), 0);
    assert_eq!(statuses(&path, &cfg, "x"), ["Pending (confirmation)"; 5]);
    let mut confirmed = job(&path, &cfg, &ps, Selection::Open);
    confirmed.confirmation = JobConfirmation::Confirmed;
    run_prompts(&env, &confirmed).await.unwrap();
    let got = statuses(&path, &cfg, "x");
    assert_eq!(
        (count(&got, SUCCESS), count(&got, BUDGET)),
        (3, 2),
        "{got:?}"
    );
    assert_eq!(cs::compat(&mock).len(), 3);
    assert!(logged(&path).iter().all(|r| r.record.cost.0 == 0));

    let dir = tmp("p02a-cap-retry");
    let path = crawl(&dir.0, &ps);
    let mut confirmed = job(&path, &cfg, &ps, Selection::Open);
    confirmed.confirmation = JobConfirmation::Confirmed;
    mock.scenario("compat", "429x2", 2).await;
    run_prompts(&env, &confirmed).await.unwrap();
    assert_eq!(
        cs::compat(&mock).len(),
        6,
        "Wiederholungen zählen zur Obergrenze"
    );
    assert_eq!(count(&statuses(&path, &cfg, "x"), SUCCESS), 1);

    let dir = tmp("p02a-cap-zero");
    let path = crawl(&dir.0, &ps);
    let cfg = budget(cfg, 0);
    let mut confirmed = job(&path, &cfg, &ps, Selection::Open);
    confirmed.confirmation = JobConfirmation::Confirmed;
    run_prompts(&env, &confirmed).await.unwrap();
    assert_eq!(statuses(&path, &cfg, "x"), [BUDGET; 5]);
    assert_eq!(cs::compat(&mock).len(), 6);
}

// spec: AI-012
// acceptance: independent
// Über der Schwelle startet ohne „Starten“ kein Request; danach stimmen Voranschlag und tatsächliche Requests überein, auch bei
// Bündeln, leeren Eingaben und Einträgen aus dem Cache.
#[tokio::test]
async fn the_estimate_matches_the_requests_after_confirmation() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    env.threshold = MicroUsd(1);
    let dir = tmp("p02a-estimate");
    let mut ps = pages(130);
    for i in [3, 70, 129] {
        ps[i].page_text = Some(String::new());
    }
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("a", json!({})),
        embed_prompt("e", json!({})),
        moderation_prompt("m"),
    ]);
    let estimate = estimated(&env, &path, &cfg, &ps);
    assert_eq!(estimate["prompt:a"], 127);
    assert_eq!(estimate["prompt:m"], 127);
    let out = run(&env, &path, &cfg, &ps).await;
    assert_eq!((out.end, out.requests), (RunEnd::NeedsConfirmation, 0));
    assert_eq!(mock.log().len(), 0);
    let waiting = statuses(&path, &cfg, "a");
    assert_eq!(count(&waiting, "Pending (confirmation)"), 127);
    assert_eq!(count(&waiting, "Skipped (empty input)"), 3);
    // Der Voranschlag im Dialog „Starten“: Die leeren Einträge sind jetzt entschieden.
    let estimate = estimated(&env, &path, &cfg, &ps);
    let out = run_confirmed(&env, &path, &cfg, &ps, Selection::Open).await;
    assert_eq!(out.end, RunEnd::Completed);
    assert_eq!(mock.posts(RESPONSES).len() as u64, estimate["prompt:a"]);
    assert_eq!(mock.posts(EMBEDDINGS).len() as u64, estimate["prompt:e"]);
    assert_eq!(mock.posts(MODERATIONS).len() as u64, estimate["prompt:m"]);
    assert_eq!(out.requests, estimate.values().sum::<u64>());

    let all = estimate_prompts(&env, &job(&path, &cfg, &ps, Selection::All)).unwrap();
    for row in all {
        assert_eq!(row.requests, 0, "{}: alles im Cache", row.estimate.task);
        assert_eq!(row.estimate.expected, Some(MicroUsd(0)));
    }
}

// spec: AI-012
// acceptance: independent
// Die Schwelle gilt einschließlich (Nachtrag 26.11.2026): erwartete Kosten gleich der Schwelle → Bestätigung, 1 µUSD darunter nicht.
#[tokio::test]
async fn costs_equal_to_the_threshold_need_a_confirmation() {
    let mock = Mock::start().await;
    let ps = pages(2);
    let cfg = config(&[prompt("a", json!({}))]);
    for (above, end) in [(0, RunEnd::NeedsConfirmation), (1, RunEnd::Completed)] {
        let mut env = env(&mock);
        let dir = tmp("p02a-threshold");
        let path = crawl(&dir.0, &ps);
        let rows = estimate_prompts(&env, &job(&path, &cfg, &ps, Selection::Open)).unwrap();
        env.threshold = MicroUsd(rows[0].estimate.expected.unwrap().0 + above);
        assert_eq!(run(&env, &path, &cfg, &ps).await.end, end, "{above}");
    }
}

// spec: AI-014
// spec: AI-017
// acceptance: independent
// Wiederholungen nach 429 sind eine Protokollzeile mit `Retries = 2`, einmal Kosten, ein Eintrag.
#[tokio::test]
async fn retries_are_one_entry_with_one_cost() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-retry");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    mock.scenario("openai", "429x2", 2).await;
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(mock.posts(RESPONSES).len(), 3);
    let rows = logged(&path);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].record.retries, rows[0].record.cost.0), (2, 3));
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS]);

    let dir = tmp("p02a-retry-fail");
    let path = crawl(&dir.0, &ps);
    mock.scenario("openai", "500-always", 6).await;
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(mock.posts(RESPONSES).len(), 3 + 6, "1 + 5 Wiederholungen");
    assert!(statuses(&path, &cfg, "a")[0].starts_with("Error: 500 "));
    assert_eq!(cost(&path), 0);
}

// spec: AI-020
// acceptance: independent
// Kontingent erschöpft bzw. Schlüssel abgelehnt: ein Request, alle Einträge des Anbieters mit diesem Status, andere Anbieter laufen.
#[tokio::test]
async fn quota_and_rejected_keys_stop_only_their_provider() {
    for (scenario, status) in [
        ("insufficient-quota", "Quota exceeded"),
        ("401", "Error: 401 Invalid fixture credentials"),
    ] {
        let mock = Mock::start().await;
        let env = env(&mock);
        let dir = tmp("p02a-quota");
        let ps = pages(70);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[
            prompt("a", json!({})),
            prompt("b", json!({"prompt": "Anders."})),
            ollama_prompt("o"),
        ]);
        mock.scenario("openai", scenario, 1).await;
        let out = run(&env, &path, &cfg, &ps).await;
        assert_eq!(mock.posts(RESPONSES).len(), 1, "{scenario}");
        for id in ["a", "b"] {
            assert_eq!(
                count(&statuses(&path, &cfg, id), status),
                70,
                "{scenario} {id}"
            );
        }
        assert_eq!(count(&statuses(&path, &cfg, "o"), SUCCESS), 70);
        assert_eq!(out.rejected.len(), usize::from(scenario == "401"));
        assert_eq!(logged(&path).len(), 71, "ohne Request keine Protokollzeile");
    }
}

// spec: AI-020
// acceptance: independent
// Verweigerung: Status `Refusal` ohne Text, gecacht; nur „Refusals erneut versuchen“ sendet wieder.
#[tokio::test]
async fn refusals_are_kept_until_they_are_retried() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-refusal");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    mock.scenario("openai", "refusal", 1).await;
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(results(&path, &cfg, "a")[&1], ("Refusal".into(), None));
    run(&env, &path, &cfg, &ps).await;
    select(&env, &path, &cfg, &ps, Selection::Failed).await;
    assert_eq!(mock.posts(RESPONSES).len(), 1);
    select(&env, &path, &cfg, &ps, Selection::Refusals).await;
    assert_eq!(mock.posts(RESPONSES).len(), 2);
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS]);
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    Pause,
    Stop,
    Abort,
}

// spec: AI-020
// acceptance: independent
// Pause, Stopp und Abbruch während Request 3 von 6 gehalten wird; danach sendet ein neuer Lauf genau die offenen Einträge. Pause und
// Stopp übernehmen den laufenden Request, der Abbruch nicht (`Pending`, keine Protokollzeile, einmal neu gesendet).
#[tokio::test]
async fn interrupted_runs_continue_without_duplicate_requests() {
    for end in [End::Pause, End::Stop, End::Abort] {
        let mock = Mock::start().await;
        let env = env(&mock);
        let dir = tmp("p02a-end");
        let ps = pages(6);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[prompt("a", json!({}))]);
        mock.hold("openai", 6).await;
        let (out, ()) = tokio::join!(run(&env, &path, &cfg, &ps), async {
            for n in 1..=2 {
                mock.until("Request", |_| mock.posts(RESPONSES).len() == n)
                    .await;
                mock.release("openai", 1).await;
            }
            mock.until("Request 3", |_| mock.posts(RESPONSES).len() == 3)
                .await;
            match end {
                End::Pause => controls().pause(&path),
                End::Stop => controls().stop(&path),
                End::Abort => controls().abort(&path),
            }
            if end != End::Abort {
                mock.release("openai", 1).await;
            }
        });
        let done = if end == End::Abort { 2 } else { 3 };
        let expected = match end {
            End::Pause => RunEnd::Paused,
            End::Stop => RunEnd::Stopped,
            End::Abort => RunEnd::Aborted,
        };
        assert_eq!(out.end, expected);
        assert_eq!(mock.posts(RESPONSES).len(), 3, "{end:?}: nichts Neues");
        let got = statuses(&path, &cfg, "a");
        assert_eq!(
            (count(&got, SUCCESS), count(&got, PENDING)),
            (done, 6 - done),
            "{end:?}"
        );
        assert_eq!(logged(&path).len(), done);
        assert_eq!(cost(&path), 3 * done as u64);

        mock.hold("openai", 0).await;
        run(&env, &path, &cfg, &ps).await;
        assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 6], "{end:?}");
        assert_eq!(
            logged(&path).len(),
            6,
            "{end:?}: je Eintrag eine Zeile mit Kosten"
        );
        let mut per_page: BTreeMap<String, usize> = BTreeMap::new();
        for b in mock.bodies(RESPONSES) {
            *per_page.entry(input_texts(&b)[1].clone()).or_default() += 1;
        }
        for (text, n) in per_page {
            let twice = end == End::Abort && text == "MARK-TEXT-3";
            assert_eq!(n, 1 + usize::from(twice), "{end:?} {text}");
        }
    }
}

// spec: AI-020
// acceptance: independent
// Eine Pause während der Wartezeit vor einer Wiederholung beendet die Wartezeit sofort; der Eintrag bleibt offen.
#[tokio::test]
async fn a_pause_does_not_wait_for_retry_after() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-wait");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[prompt("a", json!({}))]);
    mock.scenario("openai", "429-retry-after-3600", 1).await;
    let (out, ()) = tokio::join!(run(&env, &path, &cfg, &ps), async {
        mock.until("Request 1", |_| mock.posts(RESPONSES).len() == 1)
            .await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        controls().pause(&path);
    });
    assert_eq!(out.end, RunEnd::Paused);
    assert_eq!(statuses(&path, &cfg, "a"), [PENDING; 2]);
    let rows = logged(&path);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].record.status.starts_with("Error: 429"), "{rows:?}");
    assert_eq!(rows[0].record.cost.0, 0);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 2]);
    assert_eq!(mock.posts(RESPONSES).len(), 3);
}

// spec: AI-015
// spec: INTEG-162
// acceptance: independent
// Änderungen am Prompt: neuer Text sendet neu, zurück auf den alten Text sendet nichts; Umbenennen, Ausschalten, Umsortieren,
// Löschen und Wiederanlegen lösen keinen Request aus.
#[tokio::test]
async fn only_changes_of_the_request_cause_new_requests() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-change");
    let ps = pages(3);
    let path = crawl(&dir.0, &ps);
    let a = prompt("a", json!({}));
    let b = prompt("b", json!({"prompt": "Zweiter."}));
    let sent = || mock.posts(RESPONSES).len();
    let first = config(&[a.clone(), b.clone()]);
    run(&env, &path, &first, &ps).await;
    assert_eq!(sent(), 6);

    let mut renamed = a.clone();
    renamed["name"] = json!("Ganz anderer Name");
    let cfg = config(&[b.clone(), renamed]);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(sent(), 6, "umbenannt und umsortiert");
    assert_eq!(
        statuses(&path, &cfg, "a"),
        [SUCCESS; 3],
        "Ergebnisse bleiben"
    );

    run(&env, &path, &config(std::slice::from_ref(&b)), &ps).await;
    run(&env, &path, &first, &ps).await;
    assert_eq!(sent(), 6, "gelöscht und wieder angelegt");

    for (extra, new) in [
        (json!({"prompt": "Neuer Text."}), 3),
        (json!({"model": "m-chat-b"}), 3),
        (
            json!({"parameters": [{"name": "max_tokens", "value": 1000}, {"name": "temperature", "value": 0.5}]}),
            3,
        ),
        (json!({"systemPrompt": "Kurz."}), 3),
    ] {
        let before = sent();
        let changed = config(&[prompt("a", extra.clone())]);
        run(&env, &path, &changed, &ps).await;
        assert_eq!(sent() - before, new, "{extra}");
        assert_eq!(statuses(&path, &changed, "a"), [SUCCESS; 3]);
        run(&env, &path, &first, &ps).await;
        assert_eq!(sent() - before, new, "zurück auf den alten Stand");
    }
    // Das Ergebnis des alten Stands steht nie unter dem neuen.
    let unseen = config(&[prompt("a", json!({"prompt": "Nie gelaufen."}))]);
    assert!(results(&path, &unseen, "a").is_empty());
}

// spec: INTEG-166
// acceptance: independent
// Profil mit einem Prompt der Kategorie Bildgenerierung: 0 Requests für ihn, Meldung mit Promptname, die übrigen laufen.
#[tokio::test]
async fn a_removed_category_is_reported_and_the_rest_runs() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-removed");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    for category in ["imageGeneration", "image", "textToSpeech", "tts"] {
        let cfg = config(&[
            prompt(
                "bild",
                json!({"category": category, "name": "Mein Bild-Prompt"}),
            ),
            prompt("a", json!({"prompt": format!("Text {category}")})),
        ]);
        let before = mock.log().len();
        let out = run(&env, &path, &cfg, &ps).await;
        assert_eq!(mock.log().len() - before, 2);
        assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 2]);
        let messages: Vec<String> = out.notices.iter().map(|n| n.message_de()).collect();
        assert!(
            messages.iter().any(|m| m.contains("Mein Bild-Prompt")),
            "{messages:?}"
        );
    }
    let only = config(&[prompt(
        "bild",
        json!({"category": "imageGeneration", "name": "Mein Bild-Prompt"}),
    )]);
    match run_prompts(&env, &job(&path, &only, &ps, Selection::Open)).await {
        Err(PromptsError::NoPrompts(notices)) => {
            assert!(notices[0].message_de().contains("Mein Bild-Prompt"));
        }
        other => panic!("{other:?}"),
    }
}

// spec: INTEG-161
// acceptance: independent
// Profil von einem anderen Rechner: Der Prompt nennt einen hier nicht eingerichteten Endpunkt → `Error: Missing API key`,
// 0 Requests (kein Wechsel auf einen anderen Anbieter), die übrigen Prompts laufen, die Angabe im Profil bleibt.
#[tokio::test]
async fn an_unknown_endpoint_is_a_missing_key() {
    let mock = Mock::start().await;
    let env = env(&mock);
    let dir = tmp("p02a-foreign");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("x", json!({"provider": "custom:fremd", "model": "llm"})),
        embed_prompt("v", json!({"provider": "custom:fremd", "model": "emb"})),
        prompt("a", json!({})),
    ]);
    let rows = estimate_prompts(&env, &job(&path, &cfg, &ps, Selection::Open)).unwrap();
    // Festlegung des Orchestrators vom 23.12.2026 zu INTEG-161 (15): Der Voranschlag nennt den wahren Grund, nicht `Price unknown`.
    assert_eq!(rows[0].estimate.executable, Executable::MissingApiKey);
    assert_eq!(rows[1].estimate.executable, Executable::MissingApiKey);
    run(&env, &path, &cfg, &ps).await;
    for id in ["x", "v"] {
        assert_eq!(
            statuses(&path, &cfg, id),
            ["Error: Missing API key"; 2],
            "{id}"
        );
    }
    assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS; 2]);
    assert_eq!(mock.log().len(), 2);
}

// spec: AI-020
// acceptance: independent
#[tokio::test]
async fn a_missing_key_sends_nothing() {
    let mock = Mock::start().await;
    let mut env = env(&mock);
    env.providers.keys.remove("openai");
    env.provider_states.get_mut("openai").unwrap().has_key = false;
    let dir = tmp("p02a-nokey");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("a", json!({})),
        embed_prompt("e", json!({})),
        moderation_prompt("m"),
    ]);
    run(&env, &path, &cfg, &ps).await;
    for id in ["a", "e", "m"] {
        assert_eq!(
            statuses(&path, &cfg, id),
            ["Error: Missing API key"; 2],
            "{id}"
        );
    }
    assert_eq!((mock.log().len(), logged(&path).len()), (0, 0));
}

// spec: AI-014
// spec: AI-009
// spec: AI-020
// acceptance: independent
// Weder Seiteninhalt noch Antworttext stehen im Protokoll; der Schlüssel steht in keiner Datei, auch wenn der Anbieter ihn und die
// ganze Eingabe in seinem Fehlertext zurückgibt.
#[tokio::test]
async fn the_log_holds_no_content_and_no_file_holds_the_key() {
    let mock = Mock::start().await;
    let ok = env(&mock);
    let dir = tmp("p02a-leak");
    let body = format!("GEHEIM-ANFANG {} GEHEIM-ENDE", "Seiteninhalt ".repeat(200));
    let ps = vec![text_page(1, &body)];
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[
        prompt("a", json!({"prompt": "Zu {{title}}"})),
        embed_prompt("e", json!({})),
        moderation_prompt("m"),
    ]);
    run(&ok, &path, &cfg, &ps).await;
    let log = log_text(&path);
    for needle in [
        "GEHEIM",
        "Seiteninhalt",
        "MARK-TITLE",
        "{\\\"ok\\\"",
        "ok\\\\\\\":true",
    ] {
        assert!(!log.contains(needle), "{needle} im Protokoll: {log}");
    }

    let mut leaks = Vec::new();
    for status in [400, 401, 403] {
        let echo = Raw::start(move |_, body, _| {
            let message = format!(
                "Rejected key {} (Bearer {}) for input {}",
                d01::OPENAI_KEY,
                d01::OPENAI_KEY,
                strings(&body["input"]).join(" ")
            );
            (
                status,
                json!({"error": {"type": "invalid_request_error", "code": "bad", "message": message}}).to_string(),
            )
        })
        .await;
        let env = echo.as_openai(env(&mock));
        let dir = tmp("p02a-echo");
        let path = crawl(&dir.0, &ps);
        let out = run(&env, &path, &cfg, &ps).await;
        assert!(statuses(&path, &cfg, "a")[0].starts_with(&format!("Error: {status} ")));
        assert_eq!(
            files_contain(&dir.0, d01::OPENAI_KEY),
            Vec::<std::path::PathBuf>::new()
        );
        let text = format!("{out:?} {:?} {env:?}", os_ai::run::notes());
        assert!(!text.contains(d01::OPENAI_KEY));
        let log = log_text(&path);
        if log.contains("GEHEIM-ANFANG") && log.contains("GEHEIM-ENDE") {
            leaks.push(status);
        }
    }
    assert!(
        leaks.is_empty(),
        "vollständiger Seiteninhalt im Protokoll bei HTTP {leaks:?}"
    );
}
