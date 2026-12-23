//! Gemini im KI-Lauf (AI-007, AI-034): Entscheidungsfrage über den Ersatzweg mit Antwortschema, Schlüsselablehnung
//! beendet den Lauf für den Anbieter (AI-020, K4-54), Schlüssel und Basis-URL über `ProviderSetup`.
#[path = "decisions_support.rs"]
mod support;

use std::collections::BTreeMap;

use os_ai::adapters::gemini::{GeminiAdapter, GeminiConfig};
use os_ai::adapters::shared::ApiKey;
use os_ai::catalog::{AvailableModel, Endpoint, ModelRef, PriceKey, PriceTable};
use os_ai::cost::{PriceSource, Rates};
use os_ai::decisions::exec::{ActiveQuestion, RunControl, RunEnd, RunItem, RunOptions};
use os_ai::decisions::input::{ImageData, SubjectData};
use os_ai::decisions::routing::RoutingSetting;
use os_ai::run::ProviderSetup;
use support::*;

const MODEL: &str = "gemini-3.5-flash-lite";
const GENERATE: &str = "/gemini/v1beta/models/gemini-3.5-flash-lite:generateContent";
const KEY: &str = "TEST-AI-007-run";

fn prices(provider: &str, model: &str, endpoint: &str) -> Option<Rates> {
    let key = PriceKey::new(provider, model, Endpoint::parse(endpoint)?);
    PriceTable::bundled().ok()?.get(&key)?.rates(None).ok()
}

async fn run(env: &mut Env, items: &[RunItem]) -> (TempDir, os_store::CrawlFile, GeminiAdapter) {
    let table = PriceTable::bundled().unwrap();
    let gemini = GeminiAdapter::new(
        client(),
        GeminiConfig::new(ApiKey::new(KEY)).with_base_url(env.mock.url("/gemini/v1beta")),
    )
    .with_capabilities(table.capability_lookup("gemini", Endpoint::ChatCompletions))
    .with_reasoning_levels(table.reasoning_lookup("gemini", Endpoint::ChatCompletions));
    let models = gemini
        .list_models()
        .await
        .unwrap()
        .iter()
        .map(|m| AvailableModel {
            model: gemini.to_model(m),
            max_output_tokens: m.output_token_limit,
        })
        .collect();
    env.providers = providers(&["gemini"], models);
    let questions = [ActiveQuestion {
        def: question("page-type"),
        routing: RoutingSetting::StructuredOutput {
            model: ModelRef::new("gemini", MODEL, Endpoint::ChatCompletions),
        },
    }];
    let dir = TempDir::new("gemini");
    let (file, run_id) = crawl_file(&dir.0, items);
    let ledger = support::ledger(file.conn(), 5_000_000);
    let mut decision_run = env.run(
        file.conn(),
        run_id,
        &questions,
        items,
        &ledger,
        RunControl::new(),
        RunOptions::default(),
    );
    decision_run.adapters.gemini = Some(&gemini);
    decision_run.prices = &prices;
    let report = decision_run.run().await.unwrap();
    assert_eq!(report.end, RunEnd::Completed);
    (dir, file, gemini)
}

// spec: AI-007
// spec: AI-034
#[tokio::test]
async fn a_decision_question_runs_over_gemini_and_is_logged_with_costs() {
    let mut env = Env::new(&[]).await;
    let items = [text_item(1, "MOCK-ID:d01-fb-choice Seite")];
    let (_dir, file, _) = run(&mut env, &items).await;
    let q = question("page-type");
    let row = os_store::ai::answers::get(file.conn(), 1, &q.id, &q.version.to_string(), "")
        .unwrap()
        .unwrap();
    assert_eq!(row.status, "Success");
    assert_eq!(row.source.as_deref(), Some("self-reported"));
    assert_eq!(row.model.as_deref(), Some(MODEL));
    let log = logged(file.conn());
    assert_eq!(log.len(), 1);
    let record = format!("{:?}", log[0]);
    assert!(record.contains("gemini") && !record.contains(KEY));
    let bodies = env.mock.bodies(GENERATE);
    assert_eq!(bodies.len(), 1);
    // Standardstufe „aus“ gibt es nicht → niedrigste Stufe des Modells.
    assert_eq!(
        bodies[0]["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "MINIMAL"
    );
}

// spec: AI-020
// spec: AI-007
#[tokio::test]
async fn an_invalid_key_ends_the_run_for_gemini_after_one_request() {
    let mut env = Env::new(&[]).await;
    let items: Vec<RunItem> = (1..=30)
        .map(|i| text_item(i, "MOCK-SCENARIO:key-invalid Seite"))
        .collect();
    let (_dir, file, gemini) = run(&mut env, &items).await;
    let sent = env.mock.posts(GENERATE).len();
    assert!(sent < 30, "{sent} Requests nach der Ablehnung");
    assert_eq!(logged(file.conn()).len(), sent);
    let c = counts(file.conn(), &question("page-type"));
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c
        .keys()
        .all(|s| s.starts_with("Error: 400 API key not valid")));
    assert_eq!(gemini.quota().rejection().unwrap().http_status, 400);
}

// spec: AI-007
// spec: AI-009
// Mit Schlüssel entsteht je Lauf ein Adapter mit der eingestellten Basis-URL, ohne Schlüssel keiner.
#[test]
fn provider_setup_builds_the_adapter_only_with_a_key() {
    let setup = |keys: BTreeMap<String, String>| ProviderSetup {
        client: client(),
        keys,
        base_urls: BTreeMap::from([("gemini".into(), "http://gemini.mock.test/v1beta".into())]),
        ollama: false,
        custom: Default::default(),
    };
    assert!(setup(BTreeMap::new()).adapters().gemini.is_none());
    let with_key = setup(BTreeMap::from([("gemini".into(), KEY.into())]));
    assert!(with_key.has_key("gemini") && !format!("{with_key:?}").contains(KEY));
    let set = with_key.adapters();
    let adapter = set.view().gemini.unwrap();
    assert_eq!(adapter.config().base_url, "http://gemini.mock.test/v1beta");
}

// spec: AI-014
// spec: AI-007
#[tokio::test]
async fn an_answer_without_usage_is_logged_as_estimate() {
    let mut env = Env::new(&[]).await;
    let items = [text_item(
        1,
        "MOCK-ID:d01-fb-choice MOCK-SCENARIO:missing-usage Seite",
    )];
    let (_dir, file, _) = run(&mut env, &items).await;
    let rows = logged(file.conn());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].record.price_source, PriceSource::Estimate);
    assert!(rows[0].record.cost.0 > 0);
}

// spec: AI-007
// spec: AI-014
// GIF an Gemini: Status `Skipped (unsupported format)`, kein Request, keine Protokollzeile, keine Kosten.
#[tokio::test]
async fn a_gif_for_gemini_is_skipped_without_request_or_log_row() {
    let mut env = Env::new(&[]).await;
    let gemini = GeminiAdapter::new(
        client(),
        GeminiConfig::new(ApiKey::new(KEY)).with_base_url(env.mock.url("/gemini/v1beta")),
    );
    env.providers = providers(
        &["gemini"],
        vec![AvailableModel {
            model: model(
                "gemini",
                MODEL,
                "chat-completions",
                caps(false, true, false),
            ),
            max_output_tokens: None,
        }],
    );
    let questions = [ActiveQuestion {
        def: question("alt-fits"),
        routing: RoutingSetting::StructuredOutput {
            model: ModelRef::new("gemini", MODEL, Endpoint::ChatCompletions),
        },
    }];
    let mut item = text_item(1, "");
    item.is_image = true;
    item.content_class = "image".into();
    item.data = SubjectData {
        url: item.data.url.clone(),
        alt: Some("Ein Wald".into()),
        image: Some(ImageData {
            media_type: Some("image/gif".into()),
            bytes: b"GIF89a\x28\x00\x28\x00\x00\x00\x00;".to_vec(),
        }),
        ..SubjectData::default()
    };
    let items = [item];
    let dir = TempDir::new("gif");
    let (file, run_id) = crawl_file(&dir.0, &items);
    let ledger = support::ledger(file.conn(), 5_000_000);
    let mut run = env.run(
        file.conn(),
        run_id,
        &questions,
        &items,
        &ledger,
        RunControl::new(),
        RunOptions::default(),
    );
    run.adapters.gemini = Some(&gemini);
    run.run().await.unwrap();
    let c = counts(file.conn(), &question("alt-fits"));
    assert_eq!(count(&c, "Skipped (unsupported format)"), 1, "{c:?}");
    assert!(env.mock.log().is_empty());
    assert!(logged(file.conn()).is_empty());
}
