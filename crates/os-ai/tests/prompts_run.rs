//! Lauf eigener Prompts gegen den ai-mock (04 INTEG-162, -163, -164, -166, -172, -173; 08 AI-012, -013, -015, -018 bis -020).
mod prompts_support;

use os_ai::decisions::exec::{RunEnd, Selection};
use os_ai::decisions::routing::RoutingPolicy;
use os_ai::policy::{ConsentBook, ConsentGate, ConsentKey};
use os_ai::run::JobConfirmation;
use os_ai::tasks::prompts::run::{estimate_prompts, run_prompts, PromptsError};
use os_model::ai::prompts::PromptIssue;
use os_model::budget::MicroUsd;
use prompts_support::cs::rs::d01::{MESSAGES, RESPONSES};
use prompts_support::cs::{self, Names};
use prompts_support::*;
use serde_json::json;

// spec: INTEG-162 [M4]
#[tokio::test]
async fn chat_requests_carry_the_output_limit_and_no_reasoning() {
    let b = Bench::new(vec![page(1, "Eins", "Text", "")]).await;
    let claude = |id, model| prompt(id, json!({"provider": "anthropic", "model": model}));
    let cfg = config(&[
        prompt("luna", json!({})),
        claude("a", "mock-claude"),
        claude("b", "mock-claude-b"),
        prompt(
            "own",
            json!({"parameters": [{"name": "max_tokens", "value": 300}, {"name": "temperature", "value": 0.2}]}),
        ),
    ]);
    b.run(&b.env(), &cfg).await;
    let openai = b.mock.bodies(RESPONSES);
    assert_eq!(openai.len(), 2);
    assert_eq!(openai[0]["max_output_tokens"], 6144);
    assert!(openai[0].get("reasoning").is_none() && openai[0].get("temperature").is_none());
    assert_eq!(openai[1]["max_output_tokens"], 300);
    assert_eq!(openai[1]["temperature"], 0.2);
    let claude = b.mock.bodies(MESSAGES);
    assert_eq!(claude.len(), 2);
    for (body, limit) in claude.iter().zip([6144, 4000]) {
        assert_eq!(body["max_tokens"], limit);
        assert!(body.get("thinking").is_none() && body.get("output_config").is_none());
    }
    let raw = &b.mock.posts(RESPONSES)[1].body;
    assert_eq!(raw.matches("max_output_tokens").count(), 1);
}

// spec: INTEG-162 [M4]
// spec: AI-020
#[tokio::test]
async fn an_answer_cut_at_the_output_limit_is_an_error_without_result() {
    let b = Bench::new(vec![page(1, "", "MOCK-SCENARIO:output-limit", "")]).await;
    let cfg = config(&[prompt("p", json!({}))]);
    let outcome = b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Error: Output limit reached"]);
    assert_eq!(b.results(&cfg, 0)[0].result, None);
    assert_eq!((outcome.requests, b.mock.log().len()), (1, 1));
}

// spec: INTEG-163
// spec: INTEG-164
// spec: INTEG-162
#[tokio::test]
async fn the_request_holds_prompt_content_and_system_prompt() {
    let b = Bench::new(vec![page(7, "Schuhe", "Seitentext", "")]).await;
    let cfg = config(&[
        prompt(
            "a",
            json!({"prompt": "Titel: {{title}} / URL: {{url}}", "systemPrompt": "Kurz."}),
        ),
        prompt(
            "b",
            json!({"input": {"type": "none"}, "prompt": "Nur {{title}}"}),
        ),
    ]);
    b.run(&b.env(), &cfg).await;
    let bodies = b.mock.bodies(RESPONSES);
    let content = |i: usize| bodies[i]["input"][0]["content"].clone();
    assert_eq!(bodies[0]["instructions"], "Kurz.");
    assert_eq!(
        content(0),
        json!([
            {"type": "input_text", "text": "Titel: Schuhe / URL: http://ai.test:8080/7"},
            {"type": "input_text", "text": "Seitentext"},
        ])
    );
    assert!(bodies[1].get("instructions").is_none());
    assert_eq!(
        content(1),
        json!([{"type": "input_text", "text": "Nur Schuhe"}])
    );
    let row = &b.results(&cfg, 0)[0];
    assert!(row.result.as_ref().unwrap().is_string());
    assert_eq!(row.model.as_deref(), Some("gpt-6-luna"));
    assert_eq!(row.request_id, Some(b.log()[0].id));
}

// spec: INTEG-173
#[tokio::test]
async fn an_empty_extraction_sends_nothing() {
    let b = Bench::new(three()).await;
    let input = json!({"input": {"type": "customExtraction", "extractor": "Preis"}});
    let cfg = config(&[prompt("p", input)]);
    let env = b.env();
    let estimate = estimate_prompts(&env, &b.job(&cfg)).unwrap();
    assert_eq!((estimate[0].requests, estimate[0].estimate.items), (2, 2));
    b.run(&env, &cfg).await;
    assert_eq!(b.mock.log().len(), 2);
    assert_eq!(
        b.statuses(&cfg, 0),
        ["Success", "Success", "Skipped (empty input)"]
    );
}

// spec: INTEG-172
#[tokio::test]
async fn failed_entries_are_sent_again_on_request_only() {
    let mut pages = three();
    pages[1].page_text = Some("MOCK-SCENARIO:context-length".into());
    let mut b = Bench::new(pages).await;
    let cfg = config(&[prompt("p", json!({}))]);
    let env = b.env();
    b.run(&env, &cfg).await;
    let failed = "Error: 400 maximum context length exceeded";
    assert_eq!(b.statuses(&cfg, 0), ["Success", failed, "Success"]);
    b.run(&env, &cfg).await;
    assert_eq!(b.mock.log().len(), 3, "ohne Auftrag keine Wiederholung");
    b.pages = three();
    let mut job = b.job(&cfg);
    job.selection = Selection::Failed;
    assert_eq!(run_prompts(&env, &job).await.unwrap().requests, 1);
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
}

// spec: INTEG-166
#[tokio::test]
async fn moderation_reports_flag_and_categories() {
    let b = Bench::new(vec![
        page(1, "", "harmlos", ""),
        page(2, "", "MOCK-FLAG:violence MOCK-FLAG:hate", ""),
    ])
    .await;
    let moderation = json!({"category": "moderation", "model": "omni-moderation-latest", "prompt": "", "systemPrompt": "S"});
    let cfg = config(&[prompt("m", moderation)]);
    b.run(&b.env(), &cfg).await;
    let results: Vec<_> = b
        .results(&cfg, 0)
        .into_iter()
        .map(|r| r.result.unwrap())
        .collect();
    assert_eq!(
        results,
        [
            json!({"flagged": false, "categories": []}),
            json!({"flagged": true, "categories": ["hate", "violence"]}),
        ]
    );
    let bodies = b.mock.bodies(MODERATIONS);
    assert_eq!(
        bodies[0],
        json!({"model": "omni-moderation-latest", "input": "harmlos"})
    );
    let log = b.log();
    assert_eq!(log[0].record.task, "moderation");
    assert_eq!(log[0].record.cost, MicroUsd(0));
}

// spec: INTEG-166
#[tokio::test]
async fn a_dropped_category_is_reported_and_the_other_prompts_run() {
    let b = Bench::new(vec![page(1, "", "Text", "")]).await;
    let cfg = config(&[
        prompt(
            "bild",
            json!({"name": "Bild", "category": "imageGeneration"}),
        ),
        prompt("text", json!({})),
    ]);
    let outcome = b.run(&b.env(), &cfg).await;
    assert_eq!(b.mock.log().len(), 1);
    assert_eq!(outcome.notices.len(), 1);
    assert_eq!(outcome.notices[0].name, "Bild");
    assert_eq!(
        outcome.notices[0].issue,
        PromptIssue::CategoryUnavailable("imageGeneration".into())
    );
    assert_eq!(b.statuses(&cfg, 1), ["Success"]);
}

// spec: INTEG-166
// spec: AI-008
#[tokio::test]
async fn embeddings_go_out_in_one_bundle_and_equal_texts_once() {
    let mut pages = three();
    pages[2].page_text = pages[0].page_text.clone();
    let b = Bench::new(pages).await;
    let embed = json!({"category": "embeddings", "model": "embed", "prompt": "",
        "parameters": [{"name": "dimensions", "value": 8}]});
    let cfg = config(&[prompt("e", embed)]);
    let env = b.env();
    let estimate = estimate_prompts(&env, &b.job(&cfg)).unwrap();
    assert_eq!((estimate[0].requests, estimate[0].estimate.cached), (1, 1));
    b.run(&env, &cfg).await;
    let bodies = b.mock.bodies(EMBEDDINGS);
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["input"], json!(["Text eins", "Text zwei"]));
    assert_eq!(bodies[0]["dimensions"], 8);
    let rows = b.results(&cfg, 0);
    assert!(rows
        .iter()
        .all(|r| r.result == Some(json!({"dimensions": 8}))));
    let statuses = b.statuses(&cfg, 0);
    assert_eq!(statuses, ["Success", "Success", "Success (cached)"]);
    let sets = os_store::ai::embeddings::sets(b.file().conn()).unwrap();
    assert_eq!((sets.len(), sets[0].vectors), (1, 3));
    // Erneut über alle Einträge: Der Text ist unverändert, also keine Anfrage.
    let mut job = b.job(&cfg);
    job.selection = Selection::All;
    assert_eq!(run_prompts(&env, &job).await.unwrap().requests, 0);
    assert_eq!(b.statuses(&cfg, 0), ["Success (cached)"; 3]);
}

// spec: INTEG-161
// spec: INTEG-162
#[tokio::test]
async fn prompts_on_a_custom_endpoint_reach_no_other_provider() {
    let b = Bench::new(three()).await;
    let models = vec![
        cs::model("full", os_model::config::StructuredMode::None),
        cs::embedding_model("embed-single"),
    ];
    let endpoint = cs::endpoint("test", &cs::base(&b.mock, "compat.mock.test"), models);
    let keys = cs::keys();
    let env = cs::env(&b.mock, &["openai"], &[endpoint], &keys, Names::mock());
    let own = |id, model, category| {
        prompt(
            id,
            json!({"provider": "custom:test", "model": model, "category": category, "systemPrompt": "S"}),
        )
    };
    let cfg = config(&[
        own("c", "full", "chat"),
        own("e", "embed-single", "embeddings"),
    ]);
    b.run(&env, &cfg).await;
    assert_eq!(cs::others(&b.mock), 0);
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
    // Der Server nimmt nur einen Text je Request: erst das Bündel, dann einzeln.
    assert_eq!(b.statuses(&cfg, 1), ["Success"; 3]);
    let sent = cs::compat(&b.mock);
    let chat: Vec<_> = sent.iter().filter(|r| r.path.contains("/chat/")).collect();
    assert_eq!((chat.len(), sent.len()), (3, 3 + 1 + 3));
    assert_eq!(
        body(chat[0])["messages"][0],
        json!({"role": "system", "content": "S"})
    );
    for r in sent.iter().filter(|r| r.path.contains("/embeddings")) {
        assert!(!r.body.contains("system"));
    }
    assert_eq!(b.log().len(), 7);
}

// spec: AI-018
#[tokio::test]
async fn without_consent_for_every_field_nothing_is_sent() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("p", json!({"prompt": "{{title}}"}))]);
    let mut env = b.env();
    env.consent = ConsentGate::dialog(ConsentBook::new());
    b.run(&env, &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Pending (consent)"; 3]);
    let grant = |ids: &[&str]| {
        let fields = os_ai::policy::FieldSet::from_ids(ids.iter().copied()).unwrap();
        env.consent
            .grant(ConsentKey::new("openai", "prompt", fields), 1, None)
            .unwrap();
    };
    grant(&["page_text"]);
    b.run(&env, &cfg).await;
    assert_eq!(b.mock.log().len(), 0);
    grant(&["page_text", "title"]);
    b.run(&env, &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Success"; 3]);
}

// spec: AI-012
#[tokio::test]
async fn above_the_threshold_entries_wait_for_confirmation() {
    let b = Bench::new(three()).await;
    let input = json!({"input": {"type": "customExtraction", "extractor": "Preis"}});
    let cfg = config(&[prompt("p", input)]);
    let mut env = b.env();
    env.threshold = MicroUsd(1);
    let mut job = b.job(&cfg);
    job.confirmation = JobConfirmation::Unconfirmed;
    let outcome = run_prompts(&env, &job).await.unwrap();
    assert_eq!(outcome.end, RunEnd::NeedsConfirmation);
    let waiting = "Pending (confirmation)";
    assert_eq!(
        b.statuses(&cfg, 0),
        [waiting, waiting, "Skipped (empty input)"]
    );
    assert_eq!(b.mock.log().len(), 0);
    assert_eq!(b.run(&env, &cfg).await.requests, 2);
}

// spec: AI-013
#[tokio::test]
async fn an_exhausted_budget_stops_the_prompts() {
    let b = Bench::new(three()).await;
    let mut cfg = config(&[prompt("p", json!({}))]);
    cfg.ai.budget.crawl = MicroUsd(1);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Budget exceeded"; 3]);
    assert_eq!(b.mock.log().len(), 0);
}

// spec: AI-013
#[tokio::test]
async fn the_ledger_holds_no_reservation_after_the_run() {
    let mut pages = three();
    pages[0].page_text = Some("MOCK-SCENARIO:refusal".into());
    pages[1].page_text = Some("MOCK-SCENARIO:context-length".into());
    let b = Bench::new(pages).await;
    let cfg = config(&[prompt("p", json!({}))]);
    b.run(&b.env(), &cfg).await;
    let ledger =
        os_store::ai::budget::open_ledger(b.file().conn(), cfg.ai.budget.clone(), &[]).unwrap();
    let state = os_model::budget::BudgetLedger::snapshot(&ledger).unwrap();
    let logged: u64 = b.log().iter().map(|r| r.record.cost.0).sum();
    assert_eq!((state.reserved.0, state.spent.0), (0, logged));
    assert!(logged > 0);
    assert_eq!(b.statuses(&cfg, 0)[0], "Refusal");
    assert_eq!(b.results(&cfg, 0)[0].result, None);
}

// spec: AI-020
#[tokio::test]
async fn a_rejected_key_stops_the_provider_but_not_the_others() {
    let b = Bench::new(three()).await;
    let cfg = config(&[
        prompt("o", json!({})),
        prompt(
            "a",
            json!({"provider": "anthropic", "model": "mock-claude"}),
        ),
    ]);
    b.mock.scenario("openai", "401", 100).await;
    let outcome = b.run(&b.env(), &cfg).await;
    assert_eq!(b.mock.posts(RESPONSES).len(), 1);
    assert_eq!(
        b.statuses(&cfg, 0),
        ["Error: 401 Invalid fixture credentials"; 3]
    );
    assert_eq!(b.statuses(&cfg, 1), ["Success"; 3]);
    assert_eq!(outcome.rejected.len(), 1);
}

// spec: AI-020
#[tokio::test]
async fn an_exhausted_quota_is_asked_once() {
    let b = Bench::new(three()).await;
    let cfg = config(&[
        prompt("p", json!({})),
        prompt("e", json!({"category": "embeddings", "model": "embed"})),
    ]);
    b.mock.scenario("openai", "insufficient-quota", 100).await;
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.mock.log().len(), 1);
    for i in 0..2 {
        assert_eq!(b.statuses(&cfg, i), ["Quota exceeded"; 3]);
    }
    assert_eq!(b.log().len(), 1);
}

// spec: AI-019
// spec: AI-011
#[tokio::test]
async fn policy_missing_key_and_unknown_model_send_nothing() {
    let b = Bench::new(vec![page(1, "", "Text", "")]).await;
    let cfg = config(&[
        prompt("p", json!({})),
        prompt(
            "m",
            json!({"category": "moderation", "model": "omni-moderation-latest"}),
        ),
        prompt("e", json!({"category": "embeddings", "model": "embed"})),
        prompt("x", json!({"model": "retired-model-1"})),
        prompt(
            "g",
            json!({"provider": "gemini", "model": "gemini-3.8-flash"}),
        ),
    ]);
    let mut env = b.env();
    env.policy = RoutingPolicy {
        local_only: true,
        decisions_forbidden: true,
        eu_only: false,
    };
    b.run(&env, &cfg).await;
    for i in 0..5 {
        assert_eq!(b.statuses(&cfg, i), ["Skipped (policy)"], "{i}");
    }
    let b = Bench::new(vec![page(1, "", "Text", "")]).await;
    let cfg = config(&cfg.ai.prompts[3..]);
    b.run(&b.env(), &cfg).await;
    assert_eq!(b.statuses(&cfg, 0), ["Skipped (no capable model)"]);
    assert_eq!(b.statuses(&cfg, 1), ["Error: Missing API key"]);
    assert_eq!(b.mock.log().len(), 0);
}

// spec: AI-015
#[tokio::test]
async fn equal_requests_come_from_the_cache() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt(
        "p",
        json!({"input": {"type": "none"}, "prompt": "Konstant"}),
    )]);
    let env = b.env();
    let outcome = b.run(&env, &cfg).await;
    assert_eq!(outcome.requests, 1);
    let cached = "Success (cached)";
    assert_eq!(b.statuses(&cfg, 0), ["Success", cached, cached]);
    let rows = b.results(&cfg, 0);
    assert_eq!(rows[0].result, rows[2].result);
}

// spec: INTEG-162
#[tokio::test]
async fn a_run_without_a_runnable_prompt_does_not_start() {
    let b = Bench::new(three()).await;
    let cfg = config(&[
        prompt("p", json!({"segment": "Blog"})),
        prompt("q", json!({"enabled": false})),
    ]);
    let before = std::fs::read(&b.path).unwrap();
    let error = run_prompts(&b.env(), &b.job(&cfg)).await.unwrap_err();
    let PromptsError::NoPrompts(notices) = error else {
        panic!("anderer Fehler");
    };
    assert_eq!(notices[0].issue, PromptIssue::UnknownSegment("Blog".into()));
    assert_eq!(std::fs::read(&b.path).unwrap(), before);
}
