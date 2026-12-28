//! Einstellungen eines Prompts gegen den ai-mock: leere Eingabe (04 INTEG-190), Segment (INTEG-165), Modellparameter (INTEG-175).
mod prompts_support;

use std::collections::BTreeMap;
use std::sync::Arc;

use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::{RunControl, RunEnd};
use os_ai::provider::Capabilities;
use os_ai::run::job::set_segment_gate;
use os_ai::run::RunEnv;
use os_ai::tasks::prompts::run::{estimate_prompts, run_prompts_with};
use os_ai::tasks::prompts::tester::{run as test_prompt, EmptyInput, PromptTest};
use os_model::ai::hook::{ImageAiFields, ImageBytes, ImageLoad, ImageLoader, RunImages};
use os_model::ai::prompts::PromptIssue;
use os_model::budget::{BudgetLimits, CrawlBudgetLedger, MicroUsd};
use os_model::config::{PromptProvider, SegmentConfig};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use prompts_support::cs::rs::d01::{self, MESSAGES, RESPONSES};
use prompts_support::*;
use serde_json::{json, Value};

const EMPTY: &str = "Skipped (empty input)";
const OUTSIDE: &str = "Skipped (segment)";

/// Prompt über den Extraktor `Preis`, den die dritte Seite nicht hat.
fn price(id: &str, send: &str) -> Value {
    prompt(
        id,
        json!({"prompt": "Preis von {{url}}:", "input": {"type": "customExtraction", "extractor": "Preis"}, "sendEmptyInput": send}),
    )
}

fn provider_sends(cfg: &mut CrawlConfig) {
    let on = PromptProvider {
        send_empty_input: true,
    };
    cfg.ai.prompt_providers.insert("openai".into(), on);
}

fn estimated(b: &Bench, cfg: &CrawlConfig) -> Vec<u64> {
    let rows = estimate_prompts(&b.env(), &b.job(cfg)).unwrap();
    rows.iter().map(|r| r.requests).collect()
}

// spec: INTEG-190
// spec: INTEG-173
#[tokio::test]
async fn an_empty_input_is_sent_when_the_provider_is_set_to() {
    let b = Bench::new(three()).await;
    let mut cfg = config(&[price("a", "inherit")]);
    assert_eq!(estimated(&b, &cfg), [2]);
    provider_sends(&mut cfg);
    assert_eq!(estimated(&b, &cfg), [3]);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
    let sent = b.mock.bodies(RESPONSES);
    assert_eq!(sent.len(), 3);
    let parts: Vec<_> = sent.iter().map(|s| &s["input"][0]["content"]).collect();
    assert_eq!(parts[0].as_array().unwrap().len(), 2);
    let only_prompt = json!([{"type": "input_text", "text": format!("Preis von {}:", address(3))}]);
    assert_eq!(parts[2], &only_prompt, "ohne Inhaltsblock");
}

// spec: INTEG-190
#[tokio::test]
async fn the_choice_of_a_prompt_comes_before_the_provider() {
    let b = Bench::new(three()).await;
    let mut cfg = config(&[price("a", "skip")]);
    provider_sends(&mut cfg);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success", "Success", EMPTY]);
    assert_eq!(b.mock.bodies(RESPONSES).len(), 2);

    let b = Bench::new(three()).await;
    let cfg = config(&[price("a", "send"), price("b", "inherit")]);
    assert_eq!(estimated(&b, &cfg), [3, 2]);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
    assert_eq!(b.statuses(&cfg, 1), ["Success", "Success", EMPTY]);
    assert_eq!(b.mock.bodies(RESPONSES).len(), 5);
    // Eine übersprungene Seite läuft nach dem Umstellen, die fertigen nicht noch einmal.
    let cfg = config(&[price("a", "send"), price("b", "send")]);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 1), ["Success"; 3]);
    assert_eq!(b.mock.bodies(RESPONSES).len(), 6);
}

// spec: INTEG-190
// spec: INTEG-164
#[tokio::test]
async fn an_empty_placeholder_changes_nothing_else() {
    let b = Bench::new(vec![page(1, "Zelt", "Text", ""), page(2, "", "Text", "")]).await;
    let cfg = config(&[prompt(
        "a",
        json!({"prompt": "Titel <{{title}}>", "sendEmptyInput": "send"}),
    )]);
    b.run(&b.env(), &cfg).await;
    let sent = b.mock.bodies(RESPONSES);
    assert_eq!(sent.len(), 2);
    let without_title = sent[0].to_string().replace("<Zelt>", "<>");
    assert_eq!(sent[1].to_string(), without_title);
}

// spec: INTEG-190
// spec: INTEG-162
#[tokio::test]
async fn a_missing_prerequisite_is_never_sent() {
    let mut pages = three();
    for p in &mut pages {
        (p.page_text, p.html) = (None, None);
    }
    let b = Bench::new(pages).await;
    let mut cfg = config(&[prompt("a", json!({"sendEmptyInput": "send"}))]);
    cfg.extraction.store_html = false;
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Skipped (input unavailable)"; 3]);
    assert!(b.mock.log().is_empty());
}

// spec: INTEG-190
// spec: INTEG-170
#[tokio::test]
async fn the_tester_says_what_happens_to_an_empty_input_and_why() {
    let b = Bench::new(three()).await;
    let ledger = CrawlBudgetLedger::new(BudgetLimits {
        crawl: MicroUsd(500_000),
        ..BudgetLimits::default()
    });
    let mut on = config(&[]);
    provider_sends(&mut on);
    for (cfg, send, url_id, sends, by_prompt) in [
        (config(&[]), "inherit", 3, false, false),
        (config(&[]), "send", 3, true, true),
        (on.clone(), "inherit", 3, true, false),
        (on, "skip", 3, false, true),
    ] {
        let def = serde_json::from_value(price("a", send)).unwrap();
        let before = b.mock.log().len();
        let test = |url_id| {
            let (env, cfg, def, b, ledger) = (b.env(), &cfg, &def, &b, &ledger);
            async move {
                test_prompt(&PromptTest {
                    env: &env,
                    ledger,
                    crawl_path: &b.path,
                    config: cfg,
                    prompt: def,
                    pages: reader(b.pages.clone()),
                    images: None,
                    url_id,
                    control: &RunControl::new(),
                })
                .await
                .unwrap()
            }
        };
        let r = test(url_id).await;
        assert_eq!(r.empty, Some(EmptyInput { sends, by_prompt }), "{send}");
        assert_eq!(r.status == EMPTY, !sends, "{}", r.status);
        assert!(sends || b.mock.log().len() == before);
        assert_eq!(test(1).await.empty, None);
    }
}

/// Segment „Auswahl“ mit den URLs `ids`.
fn segment(b: &Bench, cfg: &mut CrawlConfig, ids: &[i64]) {
    cfg.segments.list = vec![SegmentConfig {
        name: "Auswahl".into(),
        ..SegmentConfig::default()
    }];
    let file = CrawlFile::open(&b.path, OpenMode::ReadWrite).unwrap();
    file.conn().execute("DELETE FROM url_segments", []).unwrap();
    for id in ids {
        file.conn()
            .execute(
                "INSERT INTO url_segments(url_id, segment_id) VALUES(?1, 0)",
                [id],
            )
            .unwrap();
    }
}

// spec: INTEG-165
#[tokio::test]
async fn a_prompt_runs_only_for_the_urls_of_its_segment() {
    let b = Bench::new(three()).await;
    let mut cfg = config(&[
        prompt("a", json!({"segment": "Auswahl"})),
        prompt("b", json!({"prompt": "Alle:"})),
    ]);
    segment(&b, &mut cfg, &[1, 3]);
    assert_eq!(estimated(&b, &cfg), [2, 3]);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success", OUTSIDE, "Success"]);
    assert!(b.results(&cfg, 0)[1].result.is_none(), "leere Zelle");
    assert_eq!(b.statuses(&cfg, 1), ["Success"; 3]);
    assert_eq!(b.mock.bodies(RESPONSES).len(), 5);
    // Die Seite liegt nach einer neuen Zuordnung im Segment.
    segment(&b, &mut cfg, &[1, 2]);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
    assert_eq!(b.mock.bodies(RESPONSES).len(), 6);
}

/// Leser der Segmente ohne fertige Zuordnung; hier eine Angabe der Crawl-Datei.
fn register_gate() {
    set_segment_gate(Some(Arc::new(|file, _| {
        let pending = file.get_meta("test.pending").map_err(|e| e.to_string())?;
        Ok(pending.into_iter().collect())
    })));
}

// spec: INTEG-165
// Klärung CRAWL-134: Ohne fertige Zuordnung stünden Seiten zu Unrecht auf „Skipped (segment)“.
#[tokio::test]
async fn a_segment_without_its_assignment_holds_the_prompt() {
    register_gate();
    let b = Bench::new(three()).await;
    let mut cfg = config(&[
        prompt("a", json!({"segment": "Auswahl"})),
        prompt("b", json!({"prompt": "Alle:"})),
    ]);
    segment(&b, &mut cfg, &[1]);
    let set = |key: &str, value: &str| {
        let file = CrawlFile::open(&b.path, OpenMode::ReadWrite).unwrap();
        file.set_meta(key, value).unwrap();
    };
    set("test.pending", "Auswahl");
    let out = b.run(&b.env(), &cfg).await;
    let issues: Vec<_> = out.notices.iter().map(|n| n.issue.clone()).collect();
    assert_eq!(issues, [PromptIssue::SegmentPending("Auswahl".into())]);
    assert!(b.results(&cfg, 0).is_empty());
    assert_eq!(b.statuses(&cfg, 1), ["Success"; 3]);
    set("analysis_state", "completed");
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success", OUTSIDE, OUTSIDE]);
}

struct Loader;

impl ImageLoader for Loader {
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a> {
        // Jede Adresse ein anderes Bild, sonst käme die zweite Antwort aus dem Cache.
        let shade = url.bytes().fold(0, u8::wrapping_add);
        Box::pin(async move {
            let pixels = image::RgbImage::from_pixel(64, 64, image::Rgb([shade, 90, 30]));
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(pixels)
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            Ok(ImageBytes(out.into_inner()))
        })
    }
}

// spec: INTEG-165
// spec: INTEG-163
// Kriterium „Bilder ohne Alt-Text“: zwei von drei Bildern liegen im Segment.
#[tokio::test]
async fn an_image_prompt_runs_only_for_the_images_of_its_segment() {
    let b = Bench::new(vec![page(1, "Eins", "Text", "")]).await;
    let mut cfg = config(&[prompt(
        "alt",
        json!({"model": "seher", "input": {"type": "image"}, "segment": "Auswahl"}),
    )]);
    let mut entries = Vec::new();
    for id in 101..=103 {
        let url = format!("http://ai.test:8080/images/{id}.png");
        let file = CrawlFile::open(&b.path, OpenMode::ReadWrite).unwrap();
        file.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) \
                 VALUES(?1,?2,?2,'http://ai.test:8080',1,'Done','Link',1,?3,'Images',200)",
                (id, &url, url.len() as i64),
            )
            .unwrap();
        entries.push(ImageAiFields {
            url_id: id,
            url,
            internal: true,
            status_code: Some(200),
            content_type: Some("image/png".into()),
            size_bytes: Some(500),
            dimensions: Some((64, 64)),
            ..ImageAiFields::default()
        });
    }
    segment(&b, &mut cfg, &[101, 103]);
    let images = RunImages {
        entries,
        include_external: false,
        loader: Some(Arc::new(Loader)),
    };
    let mut env = b.env();
    let seer = AvailableModel {
        model: d01::model(
            "openai",
            "seher",
            "responses",
            d01::caps(false, true, false),
        ),
        max_output_tokens: None,
    };
    env.provider_states = d01::providers(&["openai"], vec![seer]);
    let out = run_prompts_with(&env, &b.job(&cfg), Some(&images))
        .await
        .unwrap();
    assert_eq!(out.end, RunEnd::Completed);
    assert_eq!(b.statuses(&cfg, 0), ["Success", OUTSIDE, "Success"]);
    assert_eq!(b.mock.bodies(RESPONSES).len(), 2);
}

fn parameters(values: &[(&str, Value)]) -> Value {
    let list = values
        .iter()
        .map(|(name, value)| json!({"name": name, "value": value}));
    Value::Array(list.collect())
}

/// Umgebung mit allen Anbietern der Tests.
fn wide(b: &Bench) -> RunEnv {
    let mut env = b.env();
    let gemini = ("gemini".to_string(), "gemini-TEST".to_string());
    env.providers.keys.insert(gemini.0, gemini.1);
    let base = b.mock.url("/gemini/v1beta");
    env.providers.base_urls.insert("gemini".into(), base);
    env.providers.ollama = true;
    let vectors = Capabilities {
        embeddings: true,
        ..Capabilities::default()
    };
    let local = Capabilities {
        local: true,
        ..d01::caps(false, false, false)
    };
    let text = d01::caps(false, false, false);
    let models = [
        ("openai", "gpt-6-luna", "responses", text),
        ("openai", "embed", "embeddings", vectors),
        ("anthropic", "mock-claude", "messages", text),
        ("gemini", "gemini-3.5-flash-lite", "chat-completions", text),
        ("gemini", "gemini-embedding-001", "embeddings", vectors),
        ("ollama", "llama", "chat-completions", local),
    ];
    let models = models.map(|(p, m, e, c)| AvailableModel {
        model: d01::model(p, m, e, c),
        max_output_tokens: None,
    });
    let keys = ["openai", "anthropic", "gemini", "ollama"];
    env.provider_states = d01::providers(&keys, models.to_vec());
    env
}

// spec: INTEG-175
#[tokio::test]
async fn parameters_reach_the_body_with_their_type() {
    let b = Bench::new(vec![page(1, "Eins", "Text eins", "")]).await;
    let object = json!({"team": "seo", "tags": [1, true]});
    let chat = |id: &str, provider: &str, model: &str, values: &[(&str, Value)]| {
        prompt(
            id,
            json!({"provider": provider, "model": model, "parameters": parameters(values)}),
        )
    };
    let vectors = |id: &str, provider: &str, model: &str, values: &[(&str, Value)]| {
        let mut p = chat(id, provider, model, values);
        p["category"] = json!("embeddings");
        p
    };
    let cfg = config(&[
        chat(
            "a",
            "openai",
            "gpt-6-luna",
            &[
                ("temperature", json!(0.2)),
                ("metadata", object.clone()),
                ("parallel_tool_calls", json!(false)),
                ("max_completion_tokens", json!(300)),
            ],
        ),
        chat("b", "anthropic", "mock-claude", &[("top_k", json!(5))]),
        chat(
            "c",
            "gemini",
            "gemini-3.5-flash-lite",
            &[
                ("topK", json!(5)),
                ("maxOutputTokens", json!(300)),
                ("labels", object.clone()),
            ],
        ),
        chat(
            "d",
            "ollama",
            "llama",
            &[
                ("top_k", json!(5)),
                ("num_predict", json!(300)),
                ("think", json!(false)),
            ],
        ),
        vectors("e", "openai", "embed", &[("user", json!("team"))]),
        vectors(
            "f",
            "gemini",
            "gemini-embedding-001",
            &[("taskType", json!("CLUSTERING"))],
        ),
    ]);
    let out = b.run(&wide(&b), &cfg).await;
    assert_eq!(out.commit_errors, Vec::<String>::new());
    for i in 0..6 {
        assert_eq!(b.statuses(&cfg, i), ["Success"], "{i}");
    }
    let sent: BTreeMap<String, Value> = b
        .mock
        .mock
        .requests()
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| (r.path.clone(), body(r)))
        .collect();
    let of = |end: &str| sent.iter().find(|(path, _)| path.ends_with(end)).unwrap().1;
    let openai = of(RESPONSES);
    assert_eq!(openai["temperature"].as_f64(), Some(0.2));
    assert_eq!(openai["metadata"], object, "als Objekt eingefügt");
    assert_eq!(openai["parallel_tool_calls"], false);
    // Die Ausgabegrenze steht nur einmal und unter dem Namen des Endpunkts.
    assert_eq!(openai["max_output_tokens"], 300);
    assert!(openai.get("max_completion_tokens").is_none());
    assert_eq!(of(MESSAGES)["top_k"], 5);
    let gemini = of(":generateContent");
    assert_eq!(
        gemini["generationConfig"],
        json!({"topK": 5, "maxOutputTokens": 300})
    );
    assert_eq!(gemini["labels"], object);
    let ollama = of("/api/chat");
    assert_eq!(ollama["options"], json!({"top_k": 5, "num_predict": 300}));
    assert_eq!(ollama["think"], false);
    assert_eq!(of(EMBEDDINGS)["user"], "team");
    let config = &of(":batchEmbedContents")["requests"][0]["embedContentConfig"];
    assert_eq!(config["taskType"], "CLUSTERING");
}

// spec: INTEG-175
// spec: AI-013
#[tokio::test]
async fn the_output_limit_counts_for_the_reservation_under_every_name() {
    let b = Bench::new(vec![page(1, "Eins", "Text eins", "")]).await;
    let of = |name: &str| {
        let limit = parameters(&[(name, json!(100))]);
        config(&[prompt(name, json!({"id": "p", "parameters": limit}))])
    };
    let mut reserved = Vec::new();
    for name in ["max_tokens", "max_completion_tokens"] {
        b.run(&b.env(), &of(name)).await;
        let log = b.log();
        reserved.push(log.last().unwrap().record.reservation);
    }
    assert_eq!(reserved[0], reserved[1]);
}
