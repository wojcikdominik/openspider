//! Unabhängige Abnahme M4-D02b (os-app): Stopp-Kriterium aus 08 AI-071 (Nachtrag K4-32) über die App – „Stoppen“ in 1.1
//! über die Leiste im Tab, die `crawl.stop` aufruft, während nur noch die KI läuft (Crawl `Completed`, keine Engine).
//!
//! Prüfaufbau laut Nachtrag K4-32: Fixture `tests/fixtures/ai/suggest/` mit den Mock-Antworten aus
//! `tests/fixtures/ai/mock-answers.d/v01.json`, Title-Vorschläge, Geltungsbereich die markierten URLs `/a/` und `/b/`,
//! gleichzeitige Anfragen = 2, ai-mock-Szenario `hold` mit `count = 2`; Stoppen, während beide Requests gehalten werden;
//! danach beide freigeben → beide Antworten übernommen, Mock-Log 2 Requests; `/a/`: Kandidat 1 „Leichte Wanderschuhe für
//! Damen und Herren“; `/b/`: dieser Kandidat mit Verstoß `duplicate_candidate:http://ai.test:8080/a/`, Kandidat 1
//! „Rucksäcke für Wanderungen im großen Vergleich“; bei beiden `Title Suggestion Provisional = false`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use std::time::Duration;

use os_ai::tasks::suggest::Element;
use serde_json::{json, Value};
use support::*;

const LIGHT: &str = "Leichte Wanderschuhe für Damen und Herren";
const PACKS: &str = "Rucksäcke für Wanderungen im großen Vergleich";

// spec: AI-071 [M4]
// spec: AI-020 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_from_the_app_while_both_suggestion_requests_are_held() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 2);
    open_in(&app, &path);
    grant(&app, &Element::ALL);

    mock.hold(2).await;
    let op = call(
        &app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}, "confirmed": true}),
    )
    .await
    .expect("Vorschlagslauf startet");
    until("beide Requests gehalten", || mock.held() == 2).await;
    let status = call(&app, "ai.runStatus", Value::Null).await;
    assert_eq!(
        status.as_ref().map(|s| s["running"].clone()).ok(),
        Some(json!(true)),
        "ai.runStatus meldet den laufenden KI-Lauf (Schaltfläche „Stoppen“): {status:?}"
    );

    // „Stoppen“ der Leiste = `crawl.stop`; ob der Aufruf bis zur Freigabe wartet, ist offen – daher nebenläufig.
    let app2 = app.clone();
    let stop = tokio::spawn(async move { app2.dispatch(ctx(), "crawl.stop", Value::Null).await });
    tokio::time::sleep(Duration::from_millis(1000)).await;
    mock.release(2).await;
    let stopped = tokio::time::timeout(Duration::from_secs(30), stop)
        .await
        .expect("Stoppen endet")
        .unwrap();
    assert!(stopped.is_ok(), "Stoppen ohne Engine: {stopped:?}");
    wait_op(&app, &op).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(mock.responses().len(), 2, "Mock-Log 2 Requests");

    let a = record(&path, "/a/", Element::Title).expect("/a/");
    let b = record(&path, "/b/", Element::Title).expect("/b/");
    assert_eq!(first(&a), LIGHT, "{a:?}");
    assert_eq!(
        violations_of(&b, LIGHT),
        [format!("duplicate_candidate:{BASE}/a/")],
        "{b:?}"
    );
    assert_eq!(first(&b), PACKS, "{b:?}");
    assert!(
        !a.provisional && !b.provisional,
        "nicht vorläufig: {a:?} {b:?}"
    );
}
