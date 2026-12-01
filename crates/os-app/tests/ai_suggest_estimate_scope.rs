//! M4-V01c (K4-105): Der Kostenvoranschlag eines Vorschlagslaufs rechnet mit dem Geltungsbereich, mit dem der Lauf startet
//! (`ai.suggestPlan` unmittelbar vor `ai.costEstimate`, wie `startSuggestRun`), nicht mit dem Standard-Geltungsbereich.
//! Fixture `tests/fixtures/ai/suggest/`, ai-mock (`mock-answers.d/v01.json`), nur erfundene Schlüssel.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use os_ai::tasks::suggest::Element;
use serde_json::{json, Value};
use support::*;

const ABC: [&str; 7] = ["/a/", "/b/", "/c/", "/d/", "/e/", "/f/", "/g/"];

fn selected() -> Value {
    json!({"kind": "selected", "urlIds": ABC.iter().map(|p| id_of(p)).collect::<Vec<_>>()})
}

/// Zeile `suggest-title` des Voranschlags (Abschnitt KI).
fn title_row(view: &Value) -> Value {
    view["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .find(|r| r["task"] == "suggest-title")
        .unwrap_or_else(|| panic!("keine Zeile suggest-title: {view}"))
}

/// Planung wie `startSuggestRun` (Vorbereitung), danach der Voranschlag (`ai.costEstimate`).
async fn estimate_for(app: &os_app::App, scope: Value) -> Value {
    let plan = call(
        app,
        "ai.suggestPlan",
        json!({"tasks": ["suggest-title"], "elements": [], "scope": scope}),
    )
    .await
    .unwrap();
    assert!(plan["elements"].is_array(), "{plan}");
    let view = call(
        app,
        "ai.costEstimate",
        json!({"tasks": ["suggest-title"], "sample": null, "budgetMicroUsd": null}),
    )
    .await
    .unwrap();
    title_row(&view)
}

async fn set_repair_rounds(app: &os_app::App, rounds: u8) {
    let mut dto = call(app, "config.get", Value::Null).await.unwrap();
    dto["config"]["ai"]["suggestions"]["repair_rounds"] = json!(rounds);
    call(app, "config.set", dto).await.unwrap();
}

fn file_bytes(path: &std::path::Path) -> Vec<u8> {
    let mut b = std::fs::read(path).unwrap();
    for ext in ["ospider-wal", "ospider-shm"] {
        if let Ok(x) = std::fs::read(path.with_extension(ext)) {
            b.extend(x);
        }
    }
    b
}

// spec: AI-012 [M4]
// spec: AI-070 [M4]
// Kriterium AI-012: „Title-Vorschläge für die markierten URLs `/a/` … `/g/` … → `Items = 7`; `Est. Input Tokens`,
// `Est. Output Tokens` und `Est. Cost (low/expected/high)` sind mit Reparaturrunden 0 und 3 (AI-075) identisch.“ Dazu:
// „alle indexierbaren“ zählt anders als der Standard-Geltungsbereich; der Voranschlag schreibt nichts in die Crawl-Datei;
// der Lauf mit dem gewählten Bereich sendet so viele Requests, wie der Voranschlag nennt, nur für die sieben URLs.
#[tokio::test]
async fn estimate_uses_the_scope_of_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 1);
    open_in(&app, &path);
    grant(&app, &Element::ALL);

    let before = file_bytes(&path);
    let zero = estimate_for(&app, selected()).await;
    assert_eq!(zero["items"], json!(7), "Items = 7: {zero}");
    assert_eq!(
        file_bytes(&path),
        before,
        "Voranschlag schreibt nichts in die Crawl-Datei"
    );

    let all = estimate_for(&app, json!({"kind": "all"})).await;
    let default = estimate_for(&app, json!({"kind": "default"})).await;
    assert_eq!(all["items"], json!(12), "alle indexierbaren: {all}");
    assert_ne!(
        all["items"], default["items"],
        "alle indexierbaren ≠ Standard: {default}"
    );

    set_repair_rounds(&app, 3).await;
    let three = estimate_for(&app, selected()).await;
    for k in [
        "items",
        "estInputTokens",
        "estOutputTokens",
        "lowMicroUsd",
        "expectedMicroUsd",
        "highMicroUsd",
    ] {
        assert_eq!(three[k], zero[k], "{k} mit Reparaturrunden 0 und 3");
    }
    set_repair_rounds(&app, 0).await;

    // Voranschlag = Lauf: Planung und Voranschlag mit „markierte URLs“, dann der bestätigte Lauf mit demselben Bereich.
    let est = estimate_for(&app, selected()).await;
    let op = call(
        &app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "elements": [], "scope": selected(), "confirmed": true}),
    )
    .await
    .unwrap();
    wait_op(&app, &op).await;
    let sent = mock.responses();
    assert_eq!(
        Some(sent.len() as u64),
        est["requests"].as_u64(),
        "Mock-Zähler = Requests im Voranschlag: {est}"
    );
    for p in ["/m1/", "/m2/", "/m3/", "/m4/", "/m5/", "/noindex/"] {
        assert!(
            record(&path, p, Element::Title).is_none_or(|r| r.candidates.is_empty()),
            "{p} nicht gesendet"
        );
    }
    for p in ABC {
        assert!(
            record(&path, p, Element::Title).is_some(),
            "{p} hat einen Eintrag"
        );
    }
}
