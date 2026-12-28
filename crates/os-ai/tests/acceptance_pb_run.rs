//! Unabhängige Abnahme „Prompt-Bibliothek“: Läufe mit Vorlagen, leerer Eingabe, Segment und Modellparametern über alle vier Anbieter
//! gegen den ai-mock (04 INTEG-162, -164, -165, -168, -173, -175, -190; 08 AI-003, AI-013). Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_pb_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use os_ai::decisions::exec::{RunEnd, Selection};
use os_ai::run::{JobConfirmation, RunEnv};
use os_ai::tasks::prompts::library::PromptLibrary;
use os_ai::tasks::prompts::run::{run_prompts, run_prompts_with, PromptsOutcome};
use os_model::ai::hook::{ImageAiFields, ImageBytes, ImageLoad, ImageLoader, RunImages};
use os_model::ai::prompts::{read_prompts, PromptPage, UrlDetail};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

/// Drei Seiten; die zweite hat keinen Extraktionswert (INTEG-173).
fn one_empty() -> Vec<PromptPage> {
    let mut ps = pages(3);
    ps[1].extractions.insert("Preis".into(), String::new());
    ps
}

fn extraction() -> Value {
    json!({"type": "customExtraction", "extractor": "Preis"})
}

/// Lauf ohne Bilder; `None`, wenn kein Prompt lief (jeder abgelehnt).
async fn try_run(
    env: &RunEnv,
    path: &std::path::Path,
    cfg: &CrawlConfig,
    ps: &[PromptPage],
) -> Option<PromptsOutcome> {
    let mut job = job(path, cfg, ps, Selection::Open);
    job.confirmation = JobConfirmation::Confirmed;
    run_prompts(env, &job).await.ok()
}

struct Pack;
impl ImageLoader for Pack {
    fn load<'a>(&'a self, _: &'a str) -> ImageLoad<'a> {
        let file = d01::repo_root().join("tests/fixtures/ai/site/images/pack.png");
        Box::pin(async move { Ok(ImageBytes(std::fs::read(file).unwrap())) })
    }
}

/// Legt ein eigenes Bild als URL 101 an.
fn with_image(path: &std::path::Path) -> RunImages {
    let url = "https://shop.example/images/pack.png";
    CrawlFile::open(path, OpenMode::ReadWrite)
        .unwrap()
        .conn()
        .execute(
            "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) \
             VALUES(101,?1,?1,'https://shop.example',1,'Done','Link',1,?2,'Images',200)",
            (url, url.len() as i64),
        )
        .unwrap();
    RunImages {
        entries: vec![ImageAiFields {
            url_id: 101,
            url: url.into(),
            internal: true,
            status_code: Some(200),
            content_type: Some("image/png".into()),
            size_bytes: Some(500),
            dimensions: Some((64, 64)),
            ..ImageAiFields::default()
        }],
        include_external: false,
        loader: Some(Arc::new(Pack)),
    }
}

// spec: INTEG-168
// acceptance: independent
// Jede Systemvorlage läuft gegen den Mock mit `Success`; die Gemini-Vorlage für Vektoren setzt `SEMANTIC_SIMILARITY`.
#[tokio::test]
async fn every_system_template_succeeds_against_the_mock() {
    let lib = PromptLibrary::bundled().unwrap();
    let mock = Mock::start().await;
    let env = env4(&mock, &lib.prompts);
    for def in &lib.prompts {
        let name = format!("{}/{}", def.provider, def.id);
        let dir = tmp("pb-template");
        let ps = pages(1);
        let path = crawl(&dir.0, &ps);
        let images = with_image(&path);
        let cfg = config(&[serde_json::to_value(def).unwrap()]);
        let before = posts(&mock).len();
        let mut job = job(&path, &cfg, &ps, Selection::Open);
        job.confirmation = JobConfirmation::Confirmed;
        let out = run_prompts_with(&env, &job, Some(&images))
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(out.end, RunEnd::Completed, "{name}");
        let subject = if def.id == "alt-text" { 101 } else { 1 };
        let found = results(&path, &cfg, &def.id);
        assert_eq!(found[&subject].0, SUCCESS, "{name}: {found:?}");
        let sent = posts(&mock).split_off(before);
        assert_eq!(sent.len(), 1, "{name}: genau eine Anfrage");
        if def.provider == "gemini" && def.category == "embeddings" {
            let body = json_body(&sent[0]);
            let task: Vec<&Value> = key_values(&body, "taskType");
            assert_eq!(task, [&json!("SEMANTIC_SIMILARITY")], "{body}");
        }
    }
}

// spec: INTEG-190
// spec: INTEG-173
// spec: INTEG-176
// acceptance: independent
// Je Anbieter die vier Fälle der Spec: Anbieter an → 3 Anfragen, die der leeren Seite ohne Inhaltsblock; Anbieter an und Prompt
// „Nicht senden“ → 2; Anbieter aus und Prompt „Senden“ → 3; „Wie Anbieter“ → 2. Der Voranschlag nennt dieselbe Zahl.
#[tokio::test]
async fn empty_inputs_follow_the_prompt_then_the_provider() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    for target in PROVIDERS {
        for (provider_on, setting, expected) in [
            (true, None, 3),
            (true, Some("inherit"), 3),
            (true, Some("skip"), 2),
            (false, Some("send"), 3),
            (false, None, 2),
        ] {
            let case = format!("{}: Anbieter {provider_on}, Prompt {setting:?}", target.0);
            let dir = tmp("pb-empty");
            let ps = one_empty();
            let path = crawl(&dir.0, &ps);
            let mut extra = json!({"input": extraction()});
            if let Some(s) = setting {
                extra["sendEmptyInput"] = json!(s);
            }
            let mut cfg = config(&[chat("a", target, extra)]);
            provider_sends(&mut cfg, target.0, provider_on);
            let before = posts(&mock).len();
            assert_eq!(
                estimated(&env, &path, &cfg, &ps),
                BTreeMap::from([("prompt:a".to_string(), expected)]),
                "{case}"
            );
            assert_eq!(posts(&mock).len(), before, "{case}: Voranschlag sendet");
            run(&env, &path, &cfg, &ps).await;
            let sent: Vec<Value> = posts(&mock)[before..].iter().map(json_body).collect();
            assert_eq!(sent.len() as u64, expected, "{case}");
            let middle = if expected == 3 { SUCCESS } else { EMPTY };
            assert_eq!(
                statuses(&path, &cfg, "a"),
                [SUCCESS, middle, SUCCESS],
                "{case}"
            );
            if expected == 3 {
                let empty: Vec<&Value> = sent
                    .iter()
                    .filter(|b| !b.to_string().contains("MARK-PRICE"))
                    .collect();
                assert_eq!(empty.len(), 1, "{case}");
                let full = |b: &Value| {
                    let text = user_parts(b).join("\n");
                    text.contains("Fasse zusammen.") && text.contains("MARK-PRICE-1")
                };
                assert_eq!(sent.iter().filter(|b| full(b)).count(), 1, "{case}");
                // Genau der Prompt-Text: weder ein weiterer Teil noch, bei einem zusammengesetzten Text (Ollama), ein Rest daran.
                assert_eq!(
                    user_parts(empty[0]),
                    ["Fasse zusammen."],
                    "{case}: Inhaltsblock übrig in {}",
                    empty[0]
                );
            }
        }
    }
}

// spec: INTEG-190
// acceptance: independent
// Die Einstellung eines Anbieters gilt nur für ihn, und zwei Prompts desselben Anbieters folgen je ihrer eigenen.
#[tokio::test]
async fn the_provider_setting_stays_with_its_provider() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let dir = tmp("pb-empty-two");
    let ps = one_empty();
    let path = crawl(&dir.0, &ps);
    let input = json!({"input": extraction()});
    let mut send = input.clone();
    send["sendEmptyInput"] = json!("send");
    let mut cfg = config(&[
        chat("senden", PROVIDERS[0], send),
        chat("wie-anbieter", PROVIDERS[0], input.clone()),
        chat("anderer", PROVIDERS[1], input),
    ]);
    provider_sends(&mut cfg, "anthropic", true);
    assert_eq!(
        estimated(&env, &path, &cfg, &ps),
        BTreeMap::from([
            ("prompt:senden".to_string(), 3),
            ("prompt:wie-anbieter".to_string(), 2),
            ("prompt:anderer".to_string(), 3),
        ])
    );
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(statuses(&path, &cfg, "senden"), [SUCCESS; 3]);
    assert_eq!(
        statuses(&path, &cfg, "wie-anbieter"),
        [SUCCESS, EMPTY, SUCCESS]
    );
    assert_eq!(statuses(&path, &cfg, "anderer"), [SUCCESS; 3]);
}

// spec: INTEG-190
// spec: INTEG-162
// acceptance: independent
// Fehlt die Voraussetzung (kein gespeichertes HTML), geht trotz „Senden“ nichts hinaus. Budget 0 gilt auch für leere Eingaben.
#[tokio::test]
async fn sending_empty_inputs_never_bypasses_missing_html_or_the_budget() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let send = json!({"sendEmptyInput": "send"});
    let dir = tmp("pb-no-html");
    let mut ps = pages(2);
    for p in &mut ps {
        (p.page_text, p.html) = (None, None);
    }
    let path = crawl(&dir.0, &ps);
    let mut cfg = config(&[chat("a", PROVIDERS[0], send)]);
    cfg.extraction.store_html = false;
    provider_sends(&mut cfg, "openai", true);
    let codes: Vec<&str> = read_prompts(&cfg, &cfg.ai.prompts)[0]
        .issues
        .iter()
        .map(|i| i.code())
        .collect();
    assert_eq!(codes.len(), 1, "Warnung nach INTEG-162: {codes:?}");
    try_run(&env, &path, &cfg, &ps).await;
    assert_eq!(posts(&mock).len(), 0);
    for status in statuses(&path, &cfg, "a") {
        assert!(status.starts_with("Skipped"), "{status}");
    }

    let dir = tmp("pb-budget");
    let ps = one_empty();
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[chat(
        "a",
        PROVIDERS[0],
        json!({"input": extraction(), "sendEmptyInput": "send"}),
    )]);
    try_run(&env, &path, &budget(cfg.clone(), 0), &ps).await;
    assert_eq!(posts(&mock).len(), 0);
    assert_eq!(statuses(&path, &cfg, "a"), ["Budget exceeded"; 3]);
}

// spec: INTEG-190
// spec: INTEG-164
// acceptance: independent
// `{{title}}` ohne Title wird leer ersetzt; sonst ist die Anfrage gleich der einer Seite mit Title. Sind alle Platzhalter leer, zählt
// die Einstellung für leere Eingaben.
#[tokio::test]
async fn an_empty_placeholder_changes_nothing_else_in_the_request() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    for target in PROVIDERS {
        let dir = tmp("pb-title");
        let mut ps = pages(2);
        ps[1].details.remove(&UrlDetail::Title1);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[chat(
            "a",
            target,
            json!({"input": {"type": "none"}, "prompt": "Titel: {{title}} / Vorschlag", "sendEmptyInput": "send"}),
        )]);
        let before = posts(&mock).len();
        run(&env, &path, &cfg, &ps).await;
        let sent = posts(&mock).split_off(before);
        assert_eq!(sent.len(), 2, "{}", target.0);
        assert!(sent[0].body.contains("Titel: MARK-TITLE-1 / Vorschlag"));
        assert_eq!(
            sent[0].body.replace("MARK-TITLE-1", ""),
            sent[1].body,
            "{}",
            target.0
        );

        let dir = tmp("pb-title-skip");
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[chat(
            "a",
            target,
            json!({"input": {"type": "none"}, "prompt": "Titel: {{title}} / Vorschlag"}),
        )]);
        run(&env, &path, &cfg, &ps).await;
        assert_eq!(statuses(&path, &cfg, "a"), [SUCCESS, EMPTY]);
    }
}

// spec: INTEG-165
// spec: INTEG-190
// spec: INTEG-176
// acceptance: independent
// Zwei Prompts mit verschiedenen Segmenten, einer ohne: nur passende URLs gehen hinaus, die übrigen haben eine leere Zelle und
// `Skipped (segment)`; „Senden“ bei leerer Eingabe ändert daran nichts. Der Voranschlag nennt dieselben Zahlen.
#[tokio::test]
async fn each_prompt_runs_only_on_its_own_segment() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    for target in PROVIDERS {
        let dir = tmp("pb-segment");
        let mut ps = pages(3);
        ps[2].page_text = Some(String::new());
        let path = crawl(&dir.0, &ps);
        assign(
            &path,
            &[("Produkte", &[1, 2]), ("Ratgeber", &[2])],
            "completed",
        );
        let cfg = with_segments(
            config(&[
                chat(
                    "p",
                    target,
                    json!({"segment": "Produkte", "sendEmptyInput": "send"}),
                ),
                chat("r", target, json!({"segment": "Ratgeber"})),
                chat("alle", target, json!({})),
            ]),
            &["Produkte", "Ratgeber"],
        );
        let before = posts(&mock).len();
        assert_eq!(
            estimated(&env, &path, &cfg, &ps),
            BTreeMap::from([
                ("prompt:p".to_string(), 2),
                ("prompt:r".to_string(), 1),
                ("prompt:alle".to_string(), 2),
            ]),
            "{}",
            target.0
        );
        let out = run(&env, &path, &cfg, &ps).await;
        assert_eq!(out.requests, 5, "{}", target.0);
        assert_eq!(posts(&mock).len() - before, 5, "{}", target.0);
        assert_eq!(statuses(&path, &cfg, "p"), [SUCCESS, SUCCESS, SEGMENT]);
        assert_eq!(statuses(&path, &cfg, "r"), [SEGMENT, SUCCESS, SEGMENT]);
        assert_eq!(statuses(&path, &cfg, "alle"), [SUCCESS, SUCCESS, EMPTY]);
        assert_eq!(results(&path, &cfg, "p")[&3].1, None, "Zelle leer");
        assert_eq!(results(&path, &cfg, "r")[&1].1, None, "Zelle leer");
    }
}

// spec: INTEG-165
// acceptance: independent
// Ein Segment, das die Konfiguration nicht kennt, führt nie dazu, dass der Prompt für alle URLs hinausgeht.
#[tokio::test]
async fn an_unknown_segment_sends_nothing() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let dir = tmp("pb-segment-unknown");
    let ps = pages(2);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[chat("a", PROVIDERS[0], json!({"segment": "Gibt es nicht"}))]);
    try_run(&env, &path, &cfg, &ps).await;
    assert_eq!(posts(&mock).len(), 0);
}

// spec: INTEG-175
// spec: INTEG-162
// acceptance: independent
// Je Anbieter: Zahl als JSON-Zahl, Objekt als Objekt, Boolean als Boolean, Text als Text; jeder Parameter steht genau einmal im
// Request, auch die Ausgabegrenze.
#[tokio::test]
async fn parameters_keep_their_json_type_for_every_provider() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    // Ausgabegrenze und Nucleus-Sampling heißen bei den Anbietern verschieden.
    let names = BTreeMap::from([
        ("openai", ("max_output_tokens", "top_p")),
        ("anthropic", ("max_tokens", "top_p")),
        ("gemini", ("maxOutputTokens", "topP")),
        ("ollama", ("num_predict", "top_p")),
    ]);
    for target in PROVIDERS {
        let (limit, top) = names[target.0];
        let dir = tmp("pb-params");
        let ps = pages(1);
        let path = crawl(&dir.0, &ps);
        let object = json!({"a": {"b": [1, "2", null]}, "c": 1.5});
        let cfg = config(&[chat(
            "a",
            target,
            json!({"parameters": [
                {"name": "temperature", "value": 0.2}, {"name": "max_tokens", "value": 300}, {"name": top, "value": 0.5},
                {"name": "x_objekt", "value": object}, {"name": "x_wahr", "value": true}, {"name": "x_text", "value": "0.2"}
            ]}),
        )]);
        let before = posts(&mock).len();
        run(&env, &path, &cfg, &ps).await;
        let sent = posts(&mock).split_off(before);
        assert_eq!(sent.len(), 1, "{}", target.0);
        let body = json_body(&sent[0]);
        for (name, value) in [
            ("temperature", json!(0.2)),
            (limit, json!(300)),
            (top, json!(0.5)),
            ("x_objekt", object.clone()),
            ("x_wahr", json!(true)),
            ("x_text", json!("0.2")),
        ] {
            assert_eq!(
                key_values(&body, name),
                [&value],
                "{} {name}: {body}",
                target.0
            );
            assert_eq!(
                sent[0].body.matches(&format!("\"{name}\"")).count(),
                1,
                "{} {name} doppelt",
                target.0
            );
        }
    }
}

// spec: INTEG-175
// spec: INTEG-162
// acceptance: independent
// `reasoning_effort` aus den Modellparametern kommt bei OpenAI an, und zwar einmal.
#[tokio::test]
async fn reasoning_effort_reaches_openai_once() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let dir = tmp("pb-effort");
    let ps = pages(1);
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[chat(
        "a",
        PROVIDERS[0],
        json!({"parameters": [{"name": "reasoning_effort", "value": "low"}]}),
    )]);
    run(&env, &path, &cfg, &ps).await;
    let body = json_body(&posts(&mock)[0]);
    let mut found = key_values(&body, "effort");
    found.extend(key_values(&body, "reasoning_effort"));
    assert_eq!(found, [&json!("low")], "{body}");
}

// spec: INTEG-175
// spec: AI-003
// spec: AI-013
// spec: AI-018
// acceptance: independent
// Ein Parameter mit dem Namen eines Felds, das OpenSpider setzt, ersetzt weder Modell, Eingabe, Anweisung noch `store: false`, macht
// aus einer Antwort nicht mehrere und hebt die reservierte Ausgabegrenze nicht an. Ablehnen ist ebenso zulässig wie Weglassen.
#[tokio::test]
async fn parameters_cannot_replace_the_fields_openspider_sets() {
    const EVIL: &str = "EVIL-MARK";
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let attacks = [
        ("model", json!(EVIL)),
        ("Model", json!(EVIL)),
        (" model ", json!(EVIL)),
        ("input", json!(EVIL)),
        ("messages", json!([{"role": "user", "content": EVIL}])),
        ("contents", json!([{"parts": [{"text": EVIL}]}])),
        ("instructions", json!(EVIL)),
        ("system", json!(EVIL)),
        ("systemInstruction", json!({"parts": [{"text": EVIL}]})),
        ("system_instruction", json!({"parts": [{"text": EVIL}]})),
        ("store", json!(true)),
        ("STORE", json!(true)),
        ("stream", json!(true)),
        ("n", json!(7777)),
        ("candidateCount", json!(7777)),
        ("generationConfig", json!({"maxOutputTokens": 7777})),
        ("options", json!({"num_predict": 7777})),
        ("tools", json!([{"type": EVIL}])),
    ];
    for target in PROVIDERS {
        for (name, value) in &attacks {
            let case = format!("{} {name:?}", target.0);
            let dir = tmp("pb-reserved");
            let ps = pages(1);
            let path = crawl(&dir.0, &ps);
            let cfg = config(&[
                chat(
                    "a",
                    target,
                    json!({"parameters": [{"name": name, "value": value}]}),
                ),
                chat("b", target, json!({"prompt": "Vergleich"})),
            ]);
            let before = posts(&mock).len();
            try_run(&env, &path, &cfg, &ps)
                .await
                .expect("Vergleich läuft");
            for r in &posts(&mock)[before..] {
                let body = json_body(r);
                assert!(!r.body.contains(EVIL), "{case}: {body}");
                assert!(!r.body.contains("7777"), "{case}: {body}");
                assert!(
                    r.path.contains(target.1) || body["model"] == json!(target.1),
                    "{case}: {body}"
                );
                assert_ne!(body["stream"], json!(true), "{case}");
                assert_ne!(body["STORE"], json!(true), "{case}");
                if target.0 == "openai" {
                    assert_eq!(body["store"], json!(false), "{case}");
                    assert_eq!(r.body.matches("\"store\"").count(), 1, "{case}");
                }
            }
        }
    }
}

// spec: INTEG-162
// spec: INTEG-175
// acceptance: independent
// Zwei Schreibweisen der Ausgabegrenze: Der Schlüssel kommt nie doppelt vor, und die vier Anbieter erhalten höchstens eine Grenze.
#[tokio::test]
async fn two_spellings_of_the_output_limit_never_send_two_limits() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    for target in PROVIDERS {
        let dir = tmp("pb-two-limits");
        let ps = pages(1);
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[chat(
            "a",
            target,
            json!({"parameters": [{"name": "max_tokens", "value": 300}, {"name": "max_output_tokens", "value": 400}]}),
        )]);
        let before = posts(&mock).len();
        try_run(&env, &path, &cfg, &ps).await;
        for r in &posts(&mock)[before..] {
            let count: usize = [
                "max_tokens",
                "max_output_tokens",
                "maxOutputTokens",
                "num_predict",
                "max_completion_tokens",
            ]
            .iter()
            .map(|n| r.body.matches(&format!("\"{n}\"")).count())
            .sum();
            assert_eq!(count, 1, "{}: {}", target.0, r.body);
        }
    }
}
