//! M4-D02b: `ai.runStatus` – Zustand der KI-Läufe auf der Crawl-Datei des Fensters für die Laufsteuerung der Oberfläche:
//! `running` (Schaltfläche „Stoppen“, solange ein KI-Lauf auf dem abgeschlossenen Crawl läuft; E14 (2)),
//! `awaitingConfirmation` (Bestätigung des Kostenvoranschlags während des Crawls über `ai.decisionsRun` mit
//! `confirmed: true`; E14 (1)), nur mit Schalter „KI (Vorschau)“. ai-mock, nur erfundene Schlüssel.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use os_app::dto::{OpState, StartRequest, StartScope, StartSource};
use os_app::{App, ErrorCode, WindowId};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::*;

async fn status(app: &App) -> Value {
    call(app, "ai.runStatus", Value::Null).await.unwrap()
}

// spec: AI-020 [M4]
// spec: UI-004 [M4]
// Lauf auf dem abgeschlossenen Crawl mit gehaltenem Request: `running = true`, nach dem Ende `false`. Ohne Schalter
// „KI (Vorschau)“ antwortet der Command mit einem Fehler (E-2 b).
#[tokio::test]
async fn running_follows_an_ai_run_and_needs_the_switch() {
    let (_dir, mock, app, _path) = setup(NO_CONFIRMATION).await;
    assert_eq!(status(&app).await["running"], false);
    let op = held_run(&app, &mock).await;
    assert_eq!(status(&app).await["running"], true);
    assert_eq!(status(&app).await["awaitingConfirmation"], false);
    mock.hold(0).await;
    mock.release(100).await;
    let done = wait_op(&app, &op).await;
    assert_eq!(done.state, OpState::Done, "{done:?}");
    assert_eq!(status(&app).await["running"], false);

    let off = tempfile::tempdir().unwrap();
    let app_off = app_with(off.path(), &mock, false, NO_CONFIRMATION);
    let err = call(&app_off, "ai.runStatus", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
    assert_eq!(err.message_key, "err-ai-preview-off");
}

fn path_of(app: &App) -> PathBuf {
    app.sessions()
        .current(&WindowId("main".into()))
        .unwrap()
        .path
}

// spec: AI-012 [M4]
// spec: AI-039 [M4]
// E14 (1): Während des Crawls wartet die automatische Ausführung über der Schwelle auf die Kostenbestätigung →
// `awaitingConfirmation = true`; `ai.decisionsRun` mit `confirmed: true` (wie `startAiRun` ihn sendet) gibt die Einträge frei
// (`{"end": "Confirmed"}`), danach wartet nichts mehr.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn awaiting_confirmation_during_the_crawl_until_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let src = os_testsite::fixtures_root().join("ai/site/scenario.toml");
    let toml = std::fs::read_to_string(src)
        .unwrap()
        .replace("[[route]]", "[[route]]\ndelay_ms = 300");
    std::fs::write(dir.path().join("scenario.toml"), toml).unwrap();
    let site = os_testsite::TestSite::start_dir(dir.path(), 0)
        .await
        .unwrap();
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_with(home.path(), &mock, true, 1);
    grant(&app, &[page_type()]);
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.analysis.auto_at_end = false;
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    with_questions(&mut cfg, &[page_type()]);
    cfg.save_default(&app.config().paths.settings).unwrap();
    let req = StartRequest {
        source: StartSource::Spider {
            url: "http://ai.test/".into(),
        },
        scope: StartScope::Domain,
        profile: None,
    };
    call(&app, "crawl.start", serde_json::to_value(req).unwrap())
        .await
        .expect("crawl.start");
    let path = path_of(&app);
    let t0 = Instant::now();
    while status(&app).await["awaitingConfirmation"] != true {
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "{:?}",
            counts(&path)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(mock.decisions(), 0, "kein Request vor der Bestätigung");
    let answer = call(
        &app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await
    .expect("Antwort auf den Kostenvoranschlag");
    assert_eq!(answer, json!({"end": "Confirmed"}));
    mock.until("Requests nach der Bestätigung", |m| m.decisions() >= 1)
        .await;
    assert_eq!(status(&app).await["awaitingConfirmation"], false);
    call(&app, "crawl.stop", Value::Null).await.unwrap();
}
