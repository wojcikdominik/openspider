//! Stoppen eines Vorschlagslaufs während einer Wartezeit von einer Stunde (08 AI-020, AI-070): endet sofort, keine
//! Wiederholung, der Eintrag bleibt `Pending`. [`HANG`] greift nur bei einem Hänger.
#[path = "suggest_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use os_ai::tasks::suggest::Element;
use os_model::budget::MicroUsd;
use support::*;

const HANG: Duration = Duration::from_secs(20);

// spec: AI-020 [M4]
// spec: AI-070 [M4]
#[tokio::test]
async fn stopping_a_suggestion_run_ends_the_wait_at_once() {
    let dir = TempDir::new("stop-suggest");
    let fixture = pages();
    let file = crawl_file(&dir.0, &fixture);
    let kit = Kit::new(file, Element::Title, &fixture, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    let page: Vec<_> = inputs(&fixture, &BTreeMap::new())
        .into_iter()
        .filter(|p| p.address == format!("{BASE}/a/"))
        .collect();
    mock.scenario("429-retry-after-3600", 1).await;
    let engine = kit.engine(&provider);
    let job = kit.job(Element::Title, &page);
    let stop = async {
        while mock.responses().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        kit.control.stop();
    };
    let both = async { tokio::join!(engine.run(&job), stop) };
    let (summary, ()) = tokio::time::timeout(HANG, both)
        .await
        .expect("der Vorschlagslauf hängt in der Wartezeit");
    let summary = summary.unwrap();
    assert!(summary.stopped);
    assert_eq!(summary.statuses.get("Pending"), Some(&1), "{summary:?}");
    assert_eq!(mock.responses().len(), 1, "keine Wiederholung");
    let rows = kit.log("suggest-title");
    assert_eq!(rows.len(), 1);
    assert!(rows[0].record.status.starts_with("Error: 429"));
    assert_eq!(rows[0].record.cost, MicroUsd(0));
}
