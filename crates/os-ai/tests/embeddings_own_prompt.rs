//! Eigener Prompt als Embedding-Quelle (04 INTEG-180, INTEG-187, INTEG-188) gegen den ai-mock: Eingabe, Begrenzung, Modell und
//! Dimension des Prompts, gemeinsame Vektoren mit dem Prompt-Lauf, Regeln, Suchanfrage und Ablehnung ohne stillen Wechsel.
mod prompts_support;

use os_ai::decisions::exec::{RunControl, RunEnd, Selection};
use os_ai::embeddings::run::{
    embed_query, estimate_embeddings, run_embeddings, EmbeddingJob, EmbeddingJobError,
    EmbeddingOutcome, QueryError,
};
use os_ai::policy::ConsentGate;
use os_ai::run::{JobConfirmation, RunEnv};
use os_model::ai::AiStatus;
use os_model::config::{EmbeddingRule, EmbeddingRuleMode};
use os_model::CrawlConfig;
use os_store::ai::embeddings as store;
use os_store::{CrawlFile, OpenMode};
use prompts_support::*;
use serde_json::{json, Value};

fn own(patch: Value) -> Value {
    let mut p = json!({"category": "embeddings", "model": "embed", "prompt": "Thema:",
        "input": {"type": "pageText"}, "parameters": [{"name": "dimensions", "value": 8}]});
    for (k, v) in patch.as_object().unwrap() {
        p[k] = v.clone();
    }
    prompt("thema", p)
}

fn with_source(prompts: &[Value]) -> CrawlConfig {
    let mut cfg = config(prompts);
    cfg.embeddings.enabled = true;
    cfg.embeddings.source_prompt = Some("thema".into());
    cfg
}

async fn bench() -> Bench {
    let b = Bench::new(three()).await;
    CrawlFile::open(&b.path, OpenMode::ReadWrite)
        .unwrap()
        .conn()
        .execute(
            "UPDATE urls SET in_tables = 1, indexability = 'Indexable'",
            [],
        )
        .unwrap();
    b
}

fn job(b: &Bench, cfg: &CrawlConfig) -> EmbeddingJob {
    EmbeddingJob {
        crawl_path: b.path.clone(),
        config: cfg.clone(),
        texts: std::sync::Arc::new(|_, _, _| panic!("der Seitentext des mitgelieferten Prompts")),
        pages: Some(reader(b.pages.clone())),
        confirmation: JobConfirmation::Confirmed,
        selection: Selection::Open,
    }
}

async fn run(b: &Bench, env: &RunEnv, cfg: &CrawlConfig) -> EmbeddingOutcome {
    run_embeddings(env, &job(b, cfg), RunControl::new())
        .await
        .unwrap()
}

// spec: INTEG-180
// spec: INTEG-187
#[tokio::test]
async fn the_own_prompt_sets_input_limit_model_and_dimensions() {
    let b = bench().await;
    // Der Schalter des Prompts zählt nicht: Die Quelle ist ausdrücklich gewählt.
    let cfg = with_source(&[own(
        json!({"enabled": false, "limitContent": true, "maxContentChars": 6}),
    )]);
    let env = b.env();
    let estimate = estimate_embeddings(&env, &job(&b, &cfg)).unwrap();
    assert_eq!(
        (estimate.requests, estimate.estimate.model.as_str()),
        (1, "embed")
    );
    let done = run(&b, &env, &cfg).await;
    assert_eq!(
        (done.end, done.requests, done.vectors),
        (RunEnd::Completed, 1, 3)
    );
    let body = &b.mock.bodies(EMBEDDINGS)[0];
    assert_eq!(body["input"][0], "Thema:\n\nText e");
    assert_eq!(
        (&body["model"], &body["dimensions"]),
        (&json!("embed"), &json!(8))
    );

    let file = b.file();
    let sets = store::current_sets(file.conn(), &cfg).unwrap();
    assert_eq!(sets.len(), 1);
    let source = &sets[0].source;
    assert_eq!((source.prompt_id.as_str(), source.dimensions), ("thema", 8));
    assert_eq!(
        store::selected(file.conn(), "prompt:thema")
            .unwrap()
            .as_ref(),
        Some(source)
    );
    let (_, sent) = store::sent_text(file.conn(), source, 1).unwrap().unwrap();
    assert!(sent.unwrap().truncated);
    // Der Tab „AI“ zeigt dieselben Ergebnisse.
    assert_eq!(b.results(&cfg, 0)[0].result, Some(json!({"dimensions": 8})));
    assert_eq!(run(&b, &env, &cfg).await.requests, 0, "unveränderter Text");
}

// spec: INTEG-180
// spec: INTEG-184
#[tokio::test]
async fn vectors_of_a_prompt_run_are_used_and_rules_still_apply() {
    let b = bench().await;
    let mut cfg = with_source(&[own(json!({}))]);
    let env = b.env();
    b.run(&env, &cfg).await;
    assert_eq!(b.mock.bodies(EMBEDDINGS).len(), 1);
    // Schon nach dem Prompt-Lauf sind die Vektoren aktuell.
    let inputs = store::inputs_of(b.file().conn(), "thema").unwrap();
    assert_eq!(inputs.len(), 3);
    cfg.embeddings.rules = vec![EmbeddingRule {
        mode: EmbeddingRuleMode::Exclude,
        regex: "/3$".into(),
    }];
    let done = run(&b, &env, &cfg).await;
    assert_eq!((done.requests, done.vectors), (0, 0));
    assert_eq!(done.statuses["Skipped (scope)"], 1);
    assert_eq!(b.mock.bodies(EMBEDDINGS).len(), 1);
}

// spec: INTEG-180
#[tokio::test]
async fn unknown_and_broken_prompts_never_fall_back_to_the_bundled_one() {
    let b = bench().await;
    let env = b.env();
    let refused = |cfg: CrawlConfig| {
        let (b, env) = (&b, &env);
        async move {
            run_embeddings(env, &job(b, &cfg), RunControl::new())
                .await
                .unwrap_err()
        }
    };
    let chat = prompt("thema", json!({"category": "chat"}));
    for cfg in [with_source(&[]), with_source(&[chat])] {
        assert_eq!(
            refused(cfg).await,
            EmbeddingJobError::UnknownPrompt("thema".into())
        );
    }
    let error = refused(with_source(&[own(json!({"model": ""}))])).await;
    assert!(
        matches!(error, EmbeddingJobError::UnusablePrompt { .. }),
        "{error}"
    );
    assert!(b.mock.bodies(EMBEDDINGS).is_empty());
}

// spec: INTEG-185
// spec: INTEG-188
// spec: AI-018
#[tokio::test]
async fn a_query_uses_the_model_dimensions_and_consent_of_the_set() {
    let b = bench().await;
    let cfg = with_source(&[own(
        json!({"input": {"type": "urlDetails", "fields": ["Title 1"]}}),
    )]);
    let env = b.env();
    run(&b, &env, &cfg).await;
    let source = store::current_sets(b.file().conn(), &cfg)
        .unwrap()
        .remove(0)
        .source;
    let found = embed_query(&env, &b.path, &cfg, &source, "Laufschuhe", true)
        .await
        .unwrap();
    assert_eq!(found.vector.len(), 8);
    let body = b.mock.bodies(EMBEDDINGS).pop().unwrap();
    assert_eq!(
        (&body["input"], &body["dimensions"]),
        (&json!(["Laufschuhe"]), &json!(8))
    );
    let strict = RunEnv {
        consent: ConsentGate::cli(false),
        ..env
    };
    let error = embed_query(&strict, &b.path, &cfg, &source, "Noch eine", true).await;
    assert_eq!(error, Err(QueryError::Status(AiStatus::PendingConsent)));
}
