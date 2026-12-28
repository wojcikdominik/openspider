//! Prompt-Tester (04 INTEG-170) gegen den ai-mock.
mod prompts_support;

use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::RunControl;
use os_ai::provider::Capabilities;
use os_ai::run::RunEnv;
use os_ai::tasks::prompts::tester::{run, PromptTest, PromptTestResult};
use os_model::budget::{BudgetLimits, CrawlBudgetLedger, MicroUsd};
use os_model::CrawlConfig;
use prompts_support::cs::rs::d01::{self, MESSAGES, RESPONSES};
use prompts_support::cs::{self, Names};
use prompts_support::*;
use serde_json::json;

fn ledger(micro: u64) -> CrawlBudgetLedger {
    CrawlBudgetLedger::new(BudgetLimits {
        crawl: MicroUsd(micro),
        ..BudgetLimits::default()
    })
}

async fn test_with(
    b: &Bench,
    env: &RunEnv,
    cfg: &CrawlConfig,
    url_id: i64,
    budget: &CrawlBudgetLedger,
) -> PromptTestResult {
    let prompt = serde_json::from_value(cfg.ai.prompts[0].clone()).unwrap();
    run(&PromptTest {
        env,
        ledger: budget,
        crawl_path: &b.path,
        config: cfg,
        prompt: &prompt,
        pages: reader(b.pages.clone()),
        images: None,
        url_id,
        control: &RunControl::new(),
    })
    .await
    .unwrap()
}

async fn test(b: &Bench, cfg: &CrawlConfig, url_id: i64) -> PromptTestResult {
    test_with(b, &b.env(), cfg, url_id, &ledger(500_000)).await
}

// spec: INTEG-170
// spec: INTEG-172
// spec: INTEG-177
// Die angezeigte Eingabe ist Byte für Byte, was der Anbieter bekommt: nach Platzhaltern und Kürzung, mit System-Prompt.
#[tokio::test]
async fn the_shown_input_is_what_the_provider_receives() {
    let text = "Grüße aus Köln – ".repeat(400);
    let b = Bench::new(vec![page(1, "Zelt „Löwe“", &text, "")]).await;
    let cfg = config(&[prompt(
        "a",
        json!({"prompt": "Titel: {{title}}\n{{url}}", "systemPrompt": "Antworte kurz."}),
    )]);
    let r = test(&b, &cfg, 1).await;
    assert_eq!(r.status, "Success");
    let sent = &b.mock.bodies(RESPONSES)[0];
    let content = sent["input"][0]["content"].as_array().unwrap();
    let received: Vec<_> = content
        .iter()
        .map(|c| c["text"].as_str().unwrap())
        .collect();
    assert_eq!(r.input, received);
    assert_eq!(r.input[0], format!("Titel: Zelt „Löwe“\n{}", address(1)));
    assert_eq!(r.input[1].chars().count(), 5_000);
    assert!(r.truncated);
    assert_eq!(sent["instructions"], r.system.as_str());
    assert_eq!(&r.exchanges[0].body, sent);
    assert!(r.answer.is_some() && r.exchanges[0].reply.is_some());
    let log = &r.requests[0].record;
    assert!(log.input_tokens.is_some() && log.output_tokens.is_some());
}

// spec: INTEG-170
// Andere Anbieter und Kategorien: Moderation und Embeddings bekommen einen Text, Anthropic Teile.
#[tokio::test]
async fn every_category_shows_its_own_input() {
    let b = Bench::new(three()).await;
    let moderation =
        json!({"category": "moderation", "model": "omni-moderation-latest", "prompt": "Prüfe:"});
    let r = test(&b, &config(&[prompt("m", moderation)]), 1).await;
    assert_eq!(r.input, ["Prüfe:\n\nText eins"]);
    assert_eq!(b.mock.bodies(MODERATIONS)[0]["input"], r.input[0].as_str());
    assert!(r.answer.unwrap()["flagged"].is_boolean());
    let vectors = json!({"category": "embeddings", "model": "embed", "prompt": ""});
    let r = test(&b, &config(&[prompt("e", vectors)]), 2).await;
    assert_eq!(
        b.mock.bodies(EMBEDDINGS)[0]["input"][0],
        r.input[0].as_str()
    );
    assert!(r.answer.unwrap()["dimensions"].is_u64());
    let claude = json!({"provider": "anthropic", "model": "mock-claude"});
    let r = test(&b, &config(&[prompt("c", claude)]), 1).await;
    let sent = &b.mock.bodies(MESSAGES)[0]["messages"][0]["content"];
    assert_eq!(sent[0]["text"], r.input[0].as_str());
    assert_eq!(sent[1]["text"], r.input[1].as_str());
}

// spec: INTEG-170
// Ollama und eigene Endpunkte bekommen einen zusammengesetzten Text; der Tester zeigt genau diesen.
#[tokio::test]
async fn a_joined_text_is_shown_as_the_one_text_that_was_sent() {
    let b = Bench::new(three()).await;
    let joined = "Beschreibe:\n\nText eins";
    let mut env = b.env();
    env.providers.ollama = true;
    let local = AvailableModel {
        model: d01::model(
            "ollama",
            "llama",
            "chat-completions",
            Capabilities {
                local: true,
                ..d01::caps(false, false, false)
            },
        ),
        max_output_tokens: None,
    };
    env.provider_states = d01::providers(&["ollama"], vec![local]);
    let ollama = json!({"provider": "ollama", "model": "llama"});
    let cfg = config(&[prompt("o", ollama)]);
    let r = test_with(&b, &env, &cfg, 1, &ledger(500_000)).await;
    assert_eq!(r.status, "Success");
    let requests = b.mock.mock.requests();
    let sent = requests.iter().find(|r| r.path.ends_with("/api/chat"));
    let sent = body(sent.unwrap());
    assert_eq!(r.input, [joined]);
    assert_eq!(sent["messages"][0]["content"], r.input[0].as_str());

    let models = vec![cs::model("full", os_model::config::StructuredMode::None)];
    let endpoint = cs::endpoint("test", &cs::base(&b.mock, "compat.mock.test"), models);
    let keys = cs::keys();
    let env = cs::env(&b.mock, &["openai"], &[endpoint], &keys, Names::mock());
    let own = json!({"provider": "custom:test", "model": "full"});
    let cfg = config(&[prompt("c", own)]);
    let r = test_with(&b, &env, &cfg, 1, &ledger(500_000)).await;
    assert_eq!(r.status, "Success");
    let sent = body(&cs::compat(&b.mock)[0]);
    assert_eq!(r.input, [joined]);
    assert_eq!(sent["messages"][0]["content"], r.input[0].as_str());
}

// spec: INTEG-170
// spec: INTEG-179
#[tokio::test]
async fn provider_errors_are_shown_in_plain_text() {
    let b = Bench::new(vec![
        page(1, "", "MOCK-SCENARIO:context-length", ""),
        page(2, "", "MOCK-SCENARIO:output-limit", ""),
    ])
    .await;
    let cfg = config(&[prompt("a", json!({}))]);
    let r = test(&b, &cfg, 1).await;
    assert_eq!(r.status, "Error: 400 maximum context length exceeded");
    assert!(r.answer.is_none());
    let before = b.mock.bodies(RESPONSES).len();
    let r = test(&b, &cfg, 2).await;
    assert_eq!(r.status, "Error: Output limit reached");
    assert_eq!(
        b.mock.bodies(RESPONSES).len(),
        before + 1,
        "keine Wiederholung"
    );
}

// spec: INTEG-170
// Ein Test ändert die Ergebnisse des Crawls nicht und geht in Protokoll und Cache ein.
#[tokio::test]
async fn a_test_leaves_the_results_of_the_crawl_alone() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("a", json!({}))]);
    assert_eq!(test(&b, &cfg, 1).await.status, "Success");
    assert!(b.results(&cfg, 0).is_empty());
    let again = test(&b, &cfg, 1).await;
    assert_eq!(again.status, "Success (cached)");
    assert!(again.exchanges.is_empty() && again.requests[0].record.cache_hit);
    assert_eq!(b.log().len(), 1);
    let vectors = json!({"category": "embeddings", "model": "embed", "prompt": ""});
    test(&b, &config(&[prompt("e", vectors)]), 1).await;
    let kept: i64 = b
        .file()
        .conn()
        .query_row(
            "SELECT (SELECT count(*) FROM ai_embeddings) + (SELECT count(*) FROM ai_prompt_results)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 0);
}

// spec: INTEG-170
// spec: AI-013
#[tokio::test]
async fn nothing_is_sent_without_budget_consent_or_input() {
    let b = Bench::new(three()).await;
    let cfg = config(&[prompt("a", json!({}))]);
    let r = test_with(&b, &b.env(), &cfg, 1, &ledger(1)).await;
    assert_eq!(r.status, "Budget exceeded");
    let mut env = b.env();
    env.consent = os_ai::policy::ConsentGate::dialog(os_ai::policy::ConsentBook::new());
    let r = test_with(&b, &env, &cfg, 1, &ledger(500_000)).await;
    assert_eq!(r.status, "Pending (consent)");
    let price = json!({"input": {"type": "customExtraction", "extractor": "Preis"}});
    let r = test(&b, &config(&[prompt("p", price)]), 3).await;
    assert_eq!(r.status, "Skipped (empty input)");
    assert!(b.log().is_empty() && b.mock.log().is_empty());
}
