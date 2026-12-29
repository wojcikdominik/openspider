//! Unabhängige Abnahme INTEG-085 (MCP): Zähler in `crawl_overview`, gesperrte Ziele in `query_urls` und `url_details`.
// acceptance: independent

#[path = "tools_support.rs"]
mod support;

use os_model::{CrawlConfig, LinkPositionExclude};
use os_store::position_rules::{total, COUNTER};
use serde_json::{json, Value};
use support::*;

const SHOP: &str = "acceptance-link-positions/shop";
const START: &str = "http://shop.test/";

fn config(positions: &[&str]) -> CrawlConfig {
    let mut cfg = base_config();
    cfg.scope.exclude = vec![r".*/(schuhe|hosen)\?.*".into()];
    if !positions.is_empty() {
        cfg.link_positions.exclude = vec![LinkPositionExclude {
            name: "Kein Footer".into(),
            positions: positions.iter().map(|p| p.to_string()).collect(),
            ..Default::default()
        }];
    }
    cfg
}

async fn counter(client: &Client, id: &str) -> Option<Value> {
    let reply = client.call("crawl_overview", json!({"crawl_id": id})).await;
    reply.summary()["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["items"].as_array().unwrap())
        .find(|i| i["item"] == COUNTER)
        .map(|i| i["urls"].clone())
}

// spec: INTEG-085
// spec: AGENT-010
// spec: AGENT-011
// spec: AGENT-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn overview_and_url_tools_reflect_the_rule() {
    let world = World::new();
    let ruled = world.add(SHOP, START, config(&["Footer"]), 1).await;
    let idle = world.add(SHOP, START, config(&["Header"]), 2).await;
    let plain = world.add(SHOP, START, config(&[]), 3).await;
    let hits = total(ruled.fx.file.conn()).unwrap();
    assert!(hits > 0);
    let client = world.client().await;
    assert_eq!(counter(&client, &ruled.id).await, Some(json!(hits)));
    assert_eq!(counter(&client, &idle.id).await, Some(json!(0)));
    assert_eq!(counter(&client, &plain.id).await, None);

    for (stored, listed) in [(&ruled, false), (&plain, true)] {
        let reply = client
            .call(
                "query_urls",
                json!({"crawl_id": stored.id, "tab": "Internal", "limit": 500}),
            )
            .await;
        assert!(!reply.is_error, "{:?}", reply.blocks);
        let text = reply.untrusted_text();
        assert_eq!(text.contains("http://shop.test/nur-footer"), listed);
        assert!(text.contains("http://shop.test/beides"));
    }

    // AGENT-012: Für nicht gecrawlte URLs nennt die Antwort den Grund.
    let details = |url: &str| json!({"crawl_id": ruled.id, "url": url});
    let reply = client
        .call("url_details", details("http://shop.test/nur-footer"))
        .await;
    let text = format!("{}{}", reply.trusted_text(), reply.untrusted_text());
    assert!(text.contains("position_rule"), "{text}");
    let reply = client
        .call("url_details", details("http://shop.test/beides"))
        .await;
    let text = format!("{}{}", reply.trusted_text(), reply.untrusted_text());
    assert!(!text.contains("position_rule"), "{text}");
    client.cancel().await;
}
