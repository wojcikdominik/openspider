//! Vorschlagslauf: Antwort ohne `usage` steht mit `Price Source = estimate` und Kosten > 0 im Protokoll (AI-014).
#[path = "suggest_support.rs"]
mod support;

use std::collections::BTreeMap;

use os_ai::cost::PriceSource;
use os_ai::tasks::suggest::Element;
use os_model::budget::MicroUsd;
use support::*;

// spec: AI-014
// spec: AI-071
#[tokio::test]
async fn a_suggestion_without_usage_is_logged_as_estimate() {
    let dir = TempDir::new("usage-missing");
    let fixture = pages();
    let file = crawl_file(&dir.0, &fixture);
    let kit = Kit::new(file, Element::Title, &fixture, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    let page: Vec<_> = inputs(&fixture, &BTreeMap::new())
        .into_iter()
        .filter(|p| p.address == format!("{BASE}/a/"))
        .collect();
    mock.scenario("missing-usage", 1).await;
    kit.engine(&provider)
        .run(&kit.job(Element::Title, &page))
        .await
        .unwrap();
    let rows = kit.log("suggest-title");
    assert_eq!(rows.len(), 1);
    let r = &rows[0].record;
    assert_eq!(r.price_source, PriceSource::Estimate);
    assert!(r.cost > MicroUsd(0));
    assert_eq!((r.input_tokens, r.output_tokens), (None, None));
}
