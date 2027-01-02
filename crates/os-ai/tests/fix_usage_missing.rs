//! Antwort ohne `usage` (AI-014): Kosten aus der Schätzung mit `Price Source = estimate`, Tokenfelder leer – bei jedem
//! Anbieter in der KI-Analyse und bei Embeddings. Vorher stand dort `table` mit Kosten 0, auch das Budget zählte 0.
#[path = "decisions_support.rs"]
mod support;

use os_ai::adapters::openai_responses::RequestMeta;
use os_ai::adapters::shared::ReportedCost;
use os_ai::catalog::{AvailableModel, Endpoint, ModelRef};
use os_ai::cost::log::{
    detailed_request_record, request_record, LogContext, OutcomeDetails, UsageReport,
};
use os_ai::cost::{PriceSource, Rates};
use os_ai::decisions::exec::{ActiveQuestion, RunControl, RunOptions};
use os_ai::decisions::routing::RoutingSetting;
use os_ai::embeddings::{EmbeddingReplyMeta, EmbeddingRequestLog};
use os_ai::provider::Usage;
use os_ai::AiStatus;
use os_model::budget::MicroUsd;
use support::*;

fn structured(provider: &str, model: &str, endpoint: Endpoint) -> ActiveQuestion {
    ActiveQuestion {
        def: question("page-type"),
        routing: RoutingSetting::StructuredOutput {
            model: ModelRef::new(provider, model, endpoint),
        },
    }
}

fn context() -> LogContext {
    LogContext {
        run_id: 1,
        timestamp: "2026-12-22T12:00:00Z".into(),
        task: "decision".into(),
        provider: "p".into(),
        model: "m".into(),
        endpoint: "e".into(),
        url_id: None,
        definition_version: None,
        batch_id: None,
        redactions: 0,
    }
}

fn rates() -> Rates {
    Rates::per_million("1", "5", PriceSource::Table).unwrap()
}

// spec: AI-014
// spec: AI-013
#[tokio::test]
async fn every_provider_logs_an_answer_without_usage_as_estimate() {
    for (provider, id, endpoint) in [
        ("anthropic", "claude-haiku-5-5", Endpoint::Messages),
        ("openrouter", "openai/gpt-6-luna", Endpoint::ChatCompletions),
        ("openai", "gpt-6-luna", Endpoint::Responses),
    ] {
        let mut env = Env::new(&[]).await;
        env.providers = providers(
            &[provider],
            vec![AvailableModel {
                model: model(provider, id, endpoint.as_str(), caps(false, false, false)),
                max_output_tokens: None,
            }],
        );
        let questions = [structured(provider, id, endpoint)];
        let items = [text_item(
            1,
            "MOCK-ID:d01-fb-choice MOCK-SCENARIO:missing-usage Seite",
        )];
        let dir = TempDir::new("usage");
        let (file, run_id) = crawl_file(&dir.0, &items);
        let ledger = support::ledger(file.conn(), 5_000_000);
        let run = env.run(
            file.conn(),
            run_id,
            &questions,
            &items,
            &ledger,
            RunControl::new(),
            RunOptions::default(),
        );
        run.run().await.unwrap();
        let rows = logged(file.conn());
        assert_eq!(rows.len(), 1, "{provider}");
        let r = &rows[0].record;
        assert_eq!(r.status, "Success", "{provider}");
        assert_eq!(r.price_source, PriceSource::Estimate, "{provider}");
        assert!(r.cost > MicroUsd(0), "{provider}");
        assert_eq!(
            (r.input_tokens, r.output_tokens),
            (None, None),
            "{provider}"
        );
    }
}

// spec: AI-014
// Grenzfälle: Ein genanntes Feld genügt als `usage`; gemeldete Ist-Kosten ohne Tokens bleiben `reported`; eine
// Verweigerung mit HTTP-Fehlerstatus (OpenRouter) kostet weiter nichts.
#[test]
fn only_a_fully_missing_usage_is_estimated() {
    let meta = |status: u16, usage: Usage| RequestMeta {
        attempts: 1,
        http_status: Some(status),
        usage: Some(usage),
        response_received: true,
        ..RequestMeta::default()
    };
    let missing = UsageReport::Missing {
        estimated_input_tokens: 1_000,
        estimated_output_tokens: 200,
    };
    assert_eq!(
        meta(200, Usage::default()).usage_report(1_000, 200),
        missing
    );
    let partial = Usage {
        input_tokens: Some(7),
        ..Usage::default()
    };
    assert_eq!(
        meta(200, partial.clone()).usage_report(1_000, 200),
        UsageReport::Reported(partial)
    );
    let refused = meta(403, Usage::default()).request_outcome(AiStatus::Refusal, 1_000, 200, 0);
    let row = request_record(&context(), &rates(), MicroUsd(0), &refused);
    assert_eq!(
        (row.cost, row.price_source),
        (MicroUsd(0), PriceSource::Table)
    );

    let answered = meta(200, Usage::default()).request_outcome(AiStatus::Success, 1_000, 200, 0);
    let row = request_record(&context(), &rates(), MicroUsd(0), &answered);
    assert_eq!(
        (row.cost, row.price_source),
        (MicroUsd(2_000), PriceSource::Estimate)
    );
    let reported_cost = Some(ReportedCost {
        cost_micro_usd: Some(42),
        upstream_inference_cost_micro_usd: None,
        is_byok: None,
    });
    let details = OutcomeDetails {
        reported_cost,
        ..OutcomeDetails::default()
    };
    let answered = answered.with_reported_cost(reported_cost);
    let row = detailed_request_record(&context(), &rates(), MicroUsd(0), &answered, &details);
    assert_eq!(
        (row.record.cost, row.record.price_source),
        (MicroUsd(42), PriceSource::Reported)
    );
}

// spec: AI-014
// spec: AI-008
#[test]
fn embeddings_without_usage_are_estimated() {
    let log = |usage: Usage| EmbeddingRequestLog {
        texts: vec![0],
        single_retry: false,
        attempts: 1,
        duration_ms: 1,
        estimated_input_tokens: 1_000,
        result: Ok(EmbeddingReplyMeta {
            usage,
            provider_request_id: None,
            http_status: 200,
        }),
    };
    let row = |usage| request_record(&context(), &rates(), MicroUsd(0), &log(usage).outcome());
    let missing = row(Usage::default());
    assert_eq!(
        (missing.cost, missing.price_source, missing.input_tokens),
        (MicroUsd(1_000), PriceSource::Estimate, None)
    );
    let reported = row(Usage {
        input_tokens: Some(10),
        ..Usage::default()
    });
    assert_eq!(
        (reported.cost, reported.price_source),
        (MicroUsd(10), PriceSource::Table)
    );
}
