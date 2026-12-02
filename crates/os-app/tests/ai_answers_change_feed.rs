//! fix-acc-ai037-k4107-n1, Befund A-1: Antworten eines KI-Laufs erneuern Filterzähler, rechte Übersicht und die Zeilen der
//! Filteransichten des Tabs „AI Decisions“ wie jede andere Datenänderung (08 AI-039 „live“, AI-037; 05 UI-018). Die
//! Sitzung zählt den Tab vor und mitten im Lauf (ein Request im ai-mock gehalten); nach dem Lauf zeigt sie ohne
//! Schwellwertänderung den Stand der Datei. ai-mock, erfundener Schlüssel im Speicher-Ersatz, isoliertes Home.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::Path;

use os_app::dto::OpState;
use os_model::CrawlConfig;
use serde_json::json;
use support::*;

const TAB: &str = "AI Decisions";
const PENDING: &str = "Pending";

/// Wie `support::setup`, aber über `crawl.open` geöffnet (Sitzung mit Änderungsfeed wie in der App).
async fn setup_opened() -> (tempfile::TempDir, Mock, os_app::App, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    with_questions(&mut cfg, &[page_type()]);
    let path = crawled(dir.path(), &cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    call(&app, "crawl.open", json!({"kind": "path", "path": path}))
        .await
        .expect("crawl.open");
    grant(&app, &[page_type()]);
    (dir, mock, app, path)
}

fn pending_in_file(path: &Path) -> u64 {
    counts(path).get(PENDING).copied().unwrap_or(0)
}

/// Zähler `AI Decisions / Pending` aus `catalog.filterCounts` und aus `sidebar.overview`.
async fn pending_counts(app: &os_app::App) -> (Option<u64>, Option<u64>) {
    let counts = call(app, "catalog.filterCounts", json!({})).await.unwrap();
    let catalog = counts["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["tab"] == TAB && f["filter"]["id"] == PENDING)
        .and_then(|f| f["filter"]["count"].as_u64());
    let overview = call(
        app,
        "sidebar.overview",
        json!({"segment": null, "compare": null}),
    )
    .await
    .unwrap();
    let side = overview["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["tab"] == TAB)
        .flat_map(|t| t["filters"].as_array().cloned().unwrap_or_default())
        .find(|f| f["id"] == PENDING)
        .and_then(|f| f["count"].as_u64());
    (catalog, side)
}

/// Zeilenzahl einer neu geöffneten Ansicht `AI Decisions / Pending` (ein Aufbau als Operation wird abgewartet).
async fn pending_rows(app: &os_app::App) -> u64 {
    let args = json!({
        "spec": {"kind": "tab", "tab": TAB, "filter": PENDING, "search": null, "sort": [], "segment": null, "compare": null},
        "columns": ["Address"],
    });
    let mut h = call(app, "view.open", args.clone()).await.unwrap();
    for _ in 0..5 {
        if h["state"] != "building" {
            break;
        }
        if h["op"]["opId"].is_string() {
            let s = wait_op(app, &h["op"]).await;
            let v = serde_json::to_value(s.result).unwrap();
            if v.get("viewId").is_some() && v["state"] != "building" {
                h = v;
                break;
            }
        }
        h = call(app, "view.open", args.clone()).await.unwrap();
    }
    assert_ne!(h["state"], "building", "view.open bleibt im Aufbau: {h}");
    let total = h["total"].as_u64().expect("total");
    call(app, "view.close", json!({"viewId": h["viewId"]}))
        .await
        .unwrap();
    total
}

async fn assert_counts(app: &os_app::App, path: &Path, when: &str) -> u64 {
    let expected = pending_in_file(path);
    assert_eq!(
        pending_counts(app).await,
        (Some(expected), Some(expected)),
        "{when}: Filterzähler und rechte Übersicht = Stand der Datei"
    );
    assert_eq!(
        pending_rows(app).await,
        expected,
        "{when}: Zeilen der Filteransicht = Stand der Datei"
    );
    expected
}

// spec: AI-039 [M4]
// spec: AI-037 [M4]
// spec: UI-018
// Befund A-1: Zählung vor dem Lauf und mitten im Lauf (Einträge `Pending` angelegt), danach Ende des Laufs → Zähler,
// Übersicht und Filterzeilen folgen den Antworten ohne Schwellwertänderung und ohne Neustart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answers_of_a_run_renew_counts_and_filter_rows() {
    let (_dir, mock, app, path) = setup_opened().await;
    assert_eq!(assert_counts(&app, &path, "vor dem Lauf").await, 0);

    let op = held_run(&app, &mock).await;
    let mid = assert_counts(&app, &path, "mitten im Lauf").await;
    assert!(mid > 0, "Vorbedingung: Einträge Pending angelegt");

    mock.release(1).await;
    let status = wait_op(&app, &op).await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    let after = assert_counts(&app, &path, "nach dem Lauf").await;
    assert!(
        after < mid,
        "Vorbedingung: der Lauf hat Antworten geschrieben"
    );
    let answered: u64 = counts(&path)
        .iter()
        .filter(|(s, _)| s.starts_with("Success"))
        .map(|(_, n)| n)
        .sum();
    assert!(answered > 0, "Vorbedingung: Antworten vorhanden");
}
