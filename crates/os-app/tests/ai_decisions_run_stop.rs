//! M4-D02b: „Stoppen“ in der App, während nur noch die KI-Warteschlange läuft (08 AI-071, Nachtrag K4-32, Weg über die App;
//! E14 (2)). Die Schaltfläche „Stoppen“ der Laufsteuerung ruft `crawl.stop`; der Crawl ist schon `Completed`, eine Engine
//! gibt es nicht mehr – der Command erreicht den Vorschlagslauf über die Laufsteuerung der Crawl-Datei. Fixture
//! `tests/fixtures/ai/suggest/`, ai-mock (`mock-answers.d/v01.json`), nur erfundene Schlüssel.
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
// Kriterium „Stoppen“ (Nachtrag K4-32) über die App: `hold` mit `count = 2`, gleichzeitige Anfragen 2, Geltungsbereich `/a/`
// und `/b/`; „Stoppen“ (`crawl.stop`), während beide Requests gehalten werden; nach der Freigabe beide übernommen, Mock-Log 2,
// `/a/` Kandidat 1 „Leichte Wanderschuhe für Damen und Herren“, `/b/` dieser Kandidat mit
// `duplicate_candidate:http://ai.test:8080/a/` und Kandidat 1 „Rucksäcke für Wanderungen im großen Vergleich“, beide
// `Title Suggestion Provisional = false`; der Crawl bleibt `Completed`.
#[tokio::test]
async fn stop_button_path_takes_over_held_suggestion_requests() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 2);
    open_in(&app, &path);
    grant(&app, &Element::ALL);
    mock.hold(2).await;
    let args = json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}, "confirmed": true});
    let op = call(&app, "ai.suggestRun", args).await.unwrap();
    until("zwei gehalten", || mock.held() == 2).await;
    call(&app, "crawl.stop", Value::Null)
        .await
        .expect("Stoppen ohne Engine erreicht den KI-Lauf");
    tokio::time::sleep(Duration::from_millis(100)).await;
    mock.release(2).await;
    let result = result_of(&app, &op).await;
    assert_eq!(result["end"], "Stopped", "{result}");
    assert_eq!(mock.responses().len(), 2, "Mock-Log 2");
    let a = record(&path, "/a/", Element::Title).unwrap();
    let b = record(&path, "/b/", Element::Title).unwrap();
    assert_eq!(first(&a), LIGHT, "{a:?}");
    assert_eq!(
        violations_of(&b, LIGHT),
        [format!("duplicate_candidate:{BASE}/a/")]
    );
    assert_eq!(first(&b), PACKS, "{b:?}");
    assert!(!a.provisional && !b.provisional, "nicht vorläufig");
    assert_eq!(meta(&path, "state"), "Completed");
}
