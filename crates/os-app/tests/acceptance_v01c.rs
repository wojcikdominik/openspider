//! Unabhängige Abnahme M4-V01c „Vorschläge starten“ (os-app) – Erwartungen nur aus 08 AI-070 (Nachtrag 01.12.2026,
//! Klärung K4-105: Start eines Vorschlagslaufs in der Oberfläche; Eingaben eines Laufs: Elemente, Geltungsbereich,
//! Fokus-Begriff-Datei), AI-012 (Nachtrag K4-50 „Vorschlagsaufgaben ohne Reparaturrunden“, Kriterium `Items = 7` für
//! `/a/` … `/g/`; Nachtrag 01.12.2026 „der Voranschlag schreibt nichts“), AI-018 (ohne Einwilligung kein Request), AI-020
//! (kein KI-Lauf bei laufendem, unterbrochenem oder fremd geführtem Crawl), AI-071 (Vorschläge nicht während eines Crawls)
//! und 05 UI-004 (Schalter „KI“ aus = nichts von der KI, keine KI-Requests).
//!
//! Prüfweg im Kern: Der Dialog plant mit `ai.suggestPlan` (Elemente, Geltungsbereich), der Kostenvoranschlag kommt aus
//! `ai.costEstimate` (nur `AiRunArgs`), gestartet wird mit `ai.suggestRun` und `confirmed: true` – dieselbe Reihenfolge wie
//! in der Oberfläche (Planung → Einwilligung → Voranschlag → Start). Fixture `tests/fixtures/ai/suggest/` (Crawl-Datei aus
//! `pages.json` über die vorhandene Testhilfe `suggest_support.rs`), ai-mock mit `mock-answers.d/v01.json`, nur erfundene
//! Schlüssel im Speicher-Ersatz `MemorySecretStore`, Home je Test in einem Temp-Verzeichnis.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use os_ai::tasks::suggest::Element;
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{CallCtx, CmdError, ErrorCode, WindowId};
use os_model::{CrawlConfig, CrawlState};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

/// Die sieben markierten URLs des Kriteriums aus AI-070/AI-012.
const SEVEN: [&str; 7] = ["/a/", "/b/", "/c/", "/d/", "/e/", "/f/", "/g/"];
/// Indexierbare Seiten der Fixture (alle außer `/noindex/`).
const INDEXABLE: [&str; 12] = [
    "/a/", "/b/", "/c/", "/d/", "/e/", "/f/", "/g/", "/m1/", "/m2/", "/m3/", "/m4/", "/m5/",
];

struct Env {
    _dir: tempfile::TempDir,
    mock: Mock,
    app: os_app::App,
    path: PathBuf,
}

/// Ändert das Profil der Crawl-Datei (vor dem Öffnen in der App).
fn configure(path: &Path, change: impl FnOnce(&mut CrawlConfig)) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let mut cfg = f.config().unwrap();
    change(&mut cfg);
    f.set_config(&cfg).unwrap();
    f.checkpoint_and_truncate().unwrap();
}

/// Frische Crawl-Datei der Fixture (kein Cache), App mit Mock; Reparaturrunden `repair`, Einwilligung wahlweise.
async fn env(repair: u8, consent: bool) -> Env {
    env_with(consent, |c| c.ai.suggestions.repair_rounds = repair).await
}

/// Wie [`env`], mit eigener Änderung des Profils.
async fn env_with(consent: bool, change: impl FnOnce(&mut CrawlConfig)) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    configure(&path, change);
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 4);
    open_in(&app, &path);
    if consent {
        grant(&app, &Element::ALL);
    }
    Env {
        _dir: dir,
        mock,
        app,
        path,
    }
}

/// Dieselbe Sitzung zusätzlich in einem zweiten Hauptfenster (bzw. mit anderem Zustand im Fenster `main`).
fn open_window(app: &os_app::App, path: &Path, window: &str, state: CrawlState) {
    let cfg = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    app.sessions().set_current(
        WindowId(window.into()),
        SessionInfo {
            key: CrawlKey("n01-suggest".into()),
            path: path.to_path_buf(),
            config: Arc::new(cfg),
            state,
            writable: true,
            engine: None,
        },
    );
}

async fn call_in(
    app: &os_app::App,
    window: &str,
    name: &str,
    args: Value,
) -> Result<Value, CmdError> {
    app.dispatch(CallCtx::for_window(window), name, args).await
}

fn ids(paths: &[&str]) -> Vec<i64> {
    paths.iter().map(|p| id_of(p)).collect()
}

fn mock_id(path: &str) -> String {
    format!("MOCK-ID:v01-{}", path.trim_matches('/'))
}

fn tasks_of(elements: &[&str]) -> Vec<&'static str> {
    elements
        .iter()
        .map(|e| match *e {
            "title" => "suggest-title",
            "meta_description" => "suggest-meta",
            other => panic!("{other}"),
        })
        .collect()
}

/// Argumente wie der Dialog (`tasks`, `elements`, `scope`).
fn plan_args(elements: &[&str], scope: &Value) -> Value {
    json!({"tasks": tasks_of(elements), "elements": elements, "scope": scope})
}

/// Zeilen der Vorschlagsaufgaben im Abschnitt „KI“ des Voranschlags (Argumente wie `startAiRun`: nur `AiRunArgs`).
async fn estimate_rows(app: &os_app::App, window: &str, elements: &[&str]) -> Vec<Value> {
    let view = call_in(
        app,
        window,
        "ai.costEstimate",
        json!({"tasks": tasks_of(elements), "sample": null, "budgetMicroUsd": null, "selection": null, "model": null}),
    )
    .await
    .expect("ai.costEstimate");
    view["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .filter(|r| {
            r["task"]
                .as_str()
                .is_some_and(|t| t.starts_with("suggest-"))
        })
        .collect()
}

fn sum(rows: &[Value], key: &str) -> u64 {
    rows.iter().map(|r| r[key].as_u64().unwrap_or(0)).sum()
}

fn items_of(rows: &[Value], task: &str) -> Option<u64> {
    rows.iter()
        .find(|r| r["task"] == task)
        .and_then(|r| r["items"].as_u64())
}

/// Einträge der Planung (Summe über die Elemente) und URLs (Vereinigung).
fn plan_counts(plan: &Value) -> (u64, usize) {
    let els = plan["elements"].as_array().cloned().unwrap_or_default();
    let entries = els.iter().map(|e| e["entries"].as_u64().unwrap_or(0)).sum();
    let mut urls: Vec<i64> = els
        .iter()
        .flat_map(|e| {
            e["urlIds"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|v| v.as_i64())
        })
        .collect();
    urls.sort();
    urls.dedup();
    (entries, urls.len())
}

async fn wait_done(app: &os_app::App, handle: &Value) -> os_app::dto::OpStatus {
    let id = handle["opId"].as_str().expect("OpHandle").to_string();
    tokio::time::timeout(Duration::from_secs(120), app.ops().wait(&id))
        .await
        .expect("Operation endet")
        .expect("Operation bekannt")
}

/// Segment 0 „V01C“ mit `/a/` und `/m1/` (Adresse), danach neu zugeordnet (CRAWL-134).
async fn segment_a_m1(app: &os_app::App) {
    call(
        app,
        "segment.save",
        json!({"segments":[{"id":"v01c","name":"V01C","color":"#336699","order":0,
            "rules":{"kind":"cond","column":"Address","op":"regex","value":"/(a|m1)/$"}}]}),
    )
    .await
    .expect("segment.save");
    let handle = call(app, "segment.reassign", Value::Null)
        .await
        .expect("segment.reassign");
    assert_eq!(wait_done(app, &handle).await.state, OpState::Done);
}

/// Alle Tabellen der Crawl-Datei als Text (Vorher-/Nachher-Vergleich).
fn dump(path: &Path) -> Vec<(String, Vec<String>)> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let conn = f.conn();
    let mut names: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    names.retain(|n| !n.ends_with("_fts") && !n.contains("_fts_"));
    names
        .into_iter()
        .map(|name| {
            let mut stmt = conn.prepare(&format!("SELECT * FROM \"{name}\"")).unwrap();
            let n = stmt.column_count();
            let mut rows: Vec<String> = stmt
                .query_map([], |r| {
                    let mut cells = Vec::with_capacity(n);
                    for i in 0..n {
                        cells.push(format!("{:?}", r.get::<_, rusqlite::types::Value>(i)?));
                    }
                    Ok(cells.join("|"))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows.sort();
            (name, rows)
        })
        .collect()
}

fn dump_ai(path: &Path) -> Vec<(String, Vec<String>)> {
    dump(path)
        .into_iter()
        .filter(|(n, _)| n.starts_with("ai_") || n == "api_budget")
        .collect()
}

/// Ein Fall der Matrix: Planung → Voranschlag → bestätigter Lauf; Rückgabe (Einträge der Planung, URLs der Planung,
/// `Items` des Voranschlags, Requests des Voranschlags, gesendete Requests, gesendete MOCK-IDs).
struct Case {
    entries: u64,
    urls: usize,
    items: u64,
    requests: u64,
    sent: usize,
    sent_ids: Vec<String>,
}

async fn run_case(scope: Value, elements: &[&str]) -> Case {
    let e = env(0, true).await;
    if scope["kind"] == "segment" {
        segment_a_m1(&e.app).await;
    }
    let plan = call(&e.app, "ai.suggestPlan", plan_args(elements, &scope))
        .await
        .expect("ai.suggestPlan");
    let (entries, urls) = plan_counts(&plan);
    let rows = estimate_rows(&e.app, "main", elements).await;
    assert_eq!(
        rows.len(),
        elements.len(),
        "eine Zeile je gewähltem Element: {rows:?}"
    );
    assert_eq!(
        e.mock.responses().len(),
        0,
        "Planung und Voranschlag senden nichts"
    );
    let mut args = plan_args(elements, &scope);
    args["confirmed"] = json!(true);
    let handle = call(&e.app, "ai.suggestRun", args)
        .await
        .expect("ai.suggestRun");
    let done = wait_done(&e.app, &handle).await;
    assert_eq!(done.state, OpState::Done, "{done:?}");
    let bodies: Vec<String> = e.mock.responses().into_iter().map(|r| r.body).collect();
    let sent_ids = INDEXABLE
        .iter()
        .chain(["/noindex/"].iter())
        .filter(|p| bodies.iter().any(|b| b.contains(&mock_id(p))))
        .map(|p| p.to_string())
        .collect();
    Case {
        entries,
        urls,
        items: sum(&rows, "items"),
        requests: sum(&rows, "requests"),
        sent: bodies.len(),
        sent_ids,
    }
}

fn scopes() -> Vec<(&'static str, Value)> {
    vec![
        ("Standard", json!({"kind": "default"})),
        (
            "markierte URLs",
            json!({"kind": "selected", "urlIds": ids(&SEVEN)}),
        ),
        ("Segment", json!({"kind": "segment", "segmentId": 0})),
        ("alle indexierbaren", json!({"kind": "all"})),
    ]
}

const ELEMENT_SETS: [&[&str]; 3] = [
    &["title"],
    &["meta_description"],
    &["title", "meta_description"],
];

// spec: AI-070 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// Nachtrag K4-105: „der Voranschlag rechnet mit dem im Dialog gewählten Geltungsbereich“; AI-012 (Nachträge K4-50 und
// 01.12.2026): je Eintrag genau ein Request, Voranschlag und Lauf nennen dieselbe Zahl von Einträgen und Requests. Für jeden
// der vier Geltungsbereiche und jede Elementwahl: Einträge der Planung = `Items` des Voranschlags = Requests des
// Voranschlags = Requests des Laufs (Mock-Zähler, Reparaturrunden 0).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn estimate_items_equal_requests_of_the_run_for_every_scope_and_element_choice() {
    let mut report = Vec::new();
    let mut failures = Vec::new();
    for (name, scope) in scopes() {
        for elements in ELEMENT_SETS {
            let c = run_case(scope.clone(), elements).await;
            let line = format!(
                "{name} {elements:?}: Planung {} Einträge/{} URLs, Voranschlag Items {} Requests {}, Lauf {} Requests",
                c.entries, c.urls, c.items, c.requests, c.sent
            );
            if !(c.entries == c.items && c.items == c.requests && c.requests == c.sent as u64) {
                failures.push(line.clone());
            }
            report.push(line);
        }
    }
    assert!(
        failures.is_empty(),
        "Abweichungen:\n{}\n\nAlle Fälle:\n{}",
        failures.join("\n"),
        report.join("\n")
    );
}

// spec: AI-070 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// Kriterium K4-105: sieben markierte URLs `/a/` … `/g/` → „7 URLs“; Title allein 7 Einträge und `Items = 7`, Title und
// Meta Description 14; der Lauf sendet Requests nur für diese sieben (Mock-Zähler).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn seven_selected_urls_give_seven_items_and_requests_only_for_them() {
    let scope = json!({"kind": "selected", "urlIds": ids(&SEVEN)});
    let title = run_case(scope.clone(), &["title"]).await;
    assert_eq!((title.urls, title.entries), (7, 7), "7 URLs, 7 Einträge");
    assert_eq!(title.items, 7, "Kostenvoranschlag Items = 7");
    assert_eq!(title.sent, 7, "Mock-Zähler");
    assert_eq!(
        title.sent_ids,
        SEVEN.map(String::from).to_vec(),
        "nur die sieben"
    );

    let both = run_case(scope, &["title", "meta_description"]).await;
    assert_eq!((both.urls, both.entries), (7, 14), "7 URLs, 14 Einträge");
    assert_eq!(both.items, 14);
    assert_eq!(both.sent, 14, "Mock-Zähler");
    assert_eq!(
        both.sent_ids,
        SEVEN.map(String::from).to_vec(),
        "nur die sieben"
    );
}

// spec: AI-012 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// AI-012, Nachtrag K4-50: Title-Vorschläge für `/a/` … `/g/` (frische Crawl-Datei, kein Cache) → `Items = 7`;
// `Est. Input Tokens`, `Est. Output Tokens` und `Est. Cost (low/expected/high)` mit Reparaturrunden 0 und 3 identisch.
// Hier über die Planung des Dialogs (markierte URLs), nicht über den Standard-Geltungsbereich.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn items_seven_and_estimate_identical_with_zero_and_three_repair_rounds() {
    let scope = json!({"kind": "selected", "urlIds": ids(&SEVEN)});
    let mut seen = Vec::new();
    for repair in [0u8, 3] {
        let e = env(repair, true).await;
        call(&e.app, "ai.suggestPlan", plan_args(&["title"], &scope))
            .await
            .unwrap();
        let rows = estimate_rows(&e.app, "main", &["title"]).await;
        assert_eq!(rows.len(), 1, "{rows:?}");
        let r = &rows[0];
        assert_eq!(r["items"], 7, "Items = 7 bei Reparaturrunden {repair}: {r}");
        assert_eq!(r["cached"], 0, "frische Datei, kein Cache: {r}");
        seen.push(json!({
            "in": r["estInputTokens"], "out": r["estOutputTokens"],
            "low": r["lowMicroUsd"], "exp": r["expectedMicroUsd"], "high": r["highMicroUsd"],
        }));
        assert_eq!(e.mock.responses().len(), 0);
    }
    assert!(seen[0]["in"].as_u64().unwrap_or(0) > 0, "{seen:?}");
    assert_eq!(seen[0], seen[1], "Reparaturrunden 0 und 3");
}

// spec: AI-070 [M4]
// acceptance: independent
// Geltungsbereich „alle indexierbaren“ (AI-070): alle 12 indexierbaren Seiten der Fixture, nicht `/noindex/`; er
// unterscheidet sich vom Standard-Geltungsbereich (Problemfilter), und der Voranschlag folgt der Wahl.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn all_indexable_differs_from_the_default_scope() {
    let e = env(0, true).await;
    let all = call(
        &e.app,
        "ai.suggestPlan",
        plan_args(&["title"], &json!({"kind": "all"})),
    )
    .await
    .unwrap();
    let all_ids: Vec<i64> = all["elements"][0]["urlIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert_eq!(
        all_ids,
        ids(&INDEXABLE),
        "alle indexierbaren, ohne /noindex/"
    );
    let est_all = items_of(
        &estimate_rows(&e.app, "main", &["title"]).await,
        "suggest-title",
    );
    let default = call(
        &e.app,
        "ai.suggestPlan",
        plan_args(&["title"], &json!({"kind": "default"})),
    )
    .await
    .unwrap();
    let (default_entries, _) = plan_counts(&default);
    let est_default = items_of(
        &estimate_rows(&e.app, "main", &["title"]).await,
        "suggest-title",
    );
    assert_ne!(
        default_entries, 12,
        "Fixture: Standard ≠ alle indexierbaren"
    );
    assert_eq!(
        est_all,
        Some(12),
        "Voranschlag nach Planung „alle indexierbaren“"
    );
    assert_eq!(
        est_default,
        Some(default_entries),
        "Voranschlag nach Planung „Standard“"
    );
}

// spec: AI-070 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// Nachtrag K4-105: „Der Voranschlag rechnet mit dem Geltungsbereich der unmittelbar vorangehenden Planung desselben
// Fensters.“ Zwei Hauptfenster mit derselben Crawl-Datei planen nacheinander verschieden; jedes Fenster bekommt den
// Voranschlag seiner eigenen letzten Planung, und eine neue Planung im selben Fenster ersetzt die frühere.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn estimate_follows_the_last_planning_of_the_same_window() {
    let e = env(0, true).await;
    open_window(&e.app, &e.path, "second", CrawlState::Completed);
    let seven = json!({"kind": "selected", "urlIds": ids(&SEVEN)});
    let two = json!({"kind": "selected", "urlIds": ids(&["/a/", "/m2/"])});
    call_in(
        &e.app,
        "main",
        "ai.suggestPlan",
        plan_args(&["title"], &seven),
    )
    .await
    .unwrap();
    call_in(
        &e.app,
        "second",
        "ai.suggestPlan",
        plan_args(&["title"], &json!({"kind": "all"})),
    )
    .await
    .unwrap();
    let main = items_of(
        &estimate_rows(&e.app, "main", &["title"]).await,
        "suggest-title",
    );
    let second = items_of(
        &estimate_rows(&e.app, "second", &["title"]).await,
        "suggest-title",
    );
    assert_eq!(main, Some(7), "Fenster main: eigene Planung (7 markierte)");
    assert_eq!(
        second,
        Some(12),
        "Fenster second: eigene Planung (alle indexierbaren)"
    );

    call_in(
        &e.app,
        "main",
        "ai.suggestPlan",
        plan_args(&["title"], &two),
    )
    .await
    .unwrap();
    let main = items_of(
        &estimate_rows(&e.app, "main", &["title"]).await,
        "suggest-title",
    );
    let second = items_of(
        &estimate_rows(&e.app, "second", &["title"]).await,
        "suggest-title",
    );
    assert_eq!(
        main,
        Some(2),
        "Fenster main: jetzt die letzte Planung (2 markierte)"
    );
    assert_eq!(second, Some(12), "Fenster second unverändert");
    assert_eq!(e.mock.responses().len(), 0);
}

// spec: AI-012 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// AI-012, Nachtrag 01.12.2026: Ein Kostenvoranschlag verändert die Crawl-Datei nicht (keine Einträge, kein Status, kein
// Budget, kein Protokoll). Crawl-Datei mit fertigen (`/a/`, `/b/` Title) und wartenden Einträgen (`/c/` Title
// `Pending (confirmation)`); Planung des Dialogs und Voranschlag für jeden Geltungsbereich → KI-Tabellen (und die ganze
// Datei) vorher und nachher gleich.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn planning_and_estimate_write_nothing() {
    let e = env(0, true).await;
    let mut args = plan_args(
        &["title"],
        &json!({"kind": "selected", "urlIds": ids(&["/a/", "/b/"])}),
    );
    args["confirmed"] = json!(true);
    let handle = call(&e.app, "ai.suggestRun", args).await.unwrap();
    assert_eq!(wait_done(&e.app, &handle).await.state, OpState::Done);
    let pending = call(
        &e.app,
        "ai.suggestRun",
        plan_args(
            &["title"],
            &json!({"kind": "selected", "urlIds": ids(&["/c/"])}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(wait_done(&e.app, &pending).await.state, OpState::Done);
    let sent = e.mock.responses().len();
    // Stand nach den Schreibvorgängen der Läufe (Warteschlange leer).
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before_ai = dump_ai(&e.path);
    let before = dump(&e.path);
    assert!(
        before_ai
            .iter()
            .any(|(n, rows)| n == "ai_suggestions" && !rows.is_empty()),
        "Ausgangslage mit Einträgen"
    );
    for (_, scope) in scopes().into_iter().filter(|(n, _)| *n != "Segment") {
        for elements in ELEMENT_SETS {
            call(&e.app, "ai.suggestPlan", plan_args(elements, &scope))
                .await
                .unwrap();
            estimate_rows(&e.app, "main", elements).await;
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(dump_ai(&e.path), before_ai, "KI-Tabellen unverändert");
    assert_eq!(dump(&e.path), before, "Crawl-Datei unverändert");
    assert_eq!(e.mock.responses().len(), sent, "kein Request");
}

// spec: AI-018 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// Kriterium K4-105 „Einwilligung abgelehnt → kein Request“ (AI-018: ohne Bestätigung kein Request, Mock-Zähler 0): ohne
// erteilte Einwilligung sendet auch ein bestätigter Lauf nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_consent_no_request() {
    let e = env(0, false).await;
    let scope = json!({"kind": "selected", "urlIds": ids(&SEVEN)});
    call(&e.app, "ai.suggestPlan", plan_args(&["title"], &scope))
        .await
        .unwrap();
    let mut args = plan_args(&["title"], &scope);
    args["confirmed"] = json!(true);
    if let Ok(handle) = call(&e.app, "ai.suggestRun", args).await {
        wait_done(&e.app, &handle).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        e.mock.responses().len(),
        0,
        "ohne Einwilligung kein Request"
    );
}

// spec: AI-012 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// Kriterium K4-105 „Kostenvoranschlag abgelehnt → kein Request“: Planung und Voranschlag allein senden nichts; ein Lauf
// ohne Bestätigung (`confirmed` fehlt) sendet nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn declined_estimate_sends_nothing() {
    let e = env(0, true).await;
    let scope = json!({"kind": "all"});
    call(
        &e.app,
        "ai.suggestPlan",
        plan_args(&["title", "meta_description"], &scope),
    )
    .await
    .unwrap();
    let rows = estimate_rows(&e.app, "main", &["title", "meta_description"]).await;
    assert_eq!(sum(&rows, "items"), 24, "{rows:?}");
    let handle = call(
        &e.app,
        "ai.suggestRun",
        plan_args(&["title", "meta_description"], &scope),
    )
    .await
    .unwrap();
    wait_done(&e.app, &handle).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.mock.responses().len(), 0, "ohne „Starten“ kein Request");
}

fn set_meta(path: &Path, pairs: &[(&str, String)]) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    for (k, v) in pairs {
        f.set_meta(k, v).unwrap();
    }
    f.checkpoint_and_truncate().unwrap();
}

fn iso(offset_ms: i64) -> String {
    os_model::Timestamp::from_unix_millis(
        os_model::Clock::now(&os_model::SystemClock).unix_millis() + offset_ms,
    )
    .to_db()
}

fn confirmed_seven() -> Value {
    let mut args = plan_args(
        &["title"],
        &json!({"kind": "selected", "urlIds": ids(&SEVEN)}),
    );
    args["confirmed"] = json!(true);
    args
}

// spec: AI-020 [M4]
// spec: AI-071 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// K4-105: gesperrt bei laufendem Crawl (AI-071: Vorschläge in 1.1 nicht während eines Crawls; AI-020 „Start während des
// eigenen laufenden Crawls“: Fehler, kein Request).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_is_rejected_while_the_crawl_is_running() {
    let e = env(0, true).await;
    set_meta(
        &e.path,
        &[
            ("state", "Running".into()),
            ("owner_kind", "app".into()),
            ("owner_pid", std::process::id().to_string()),
            ("heartbeat_at", iso(0)),
        ],
    );
    open_window(&e.app, &e.path, "main", CrawlState::Running);
    let err = call(&e.app, "ai.suggestRun", confirmed_seven())
        .await
        .expect_err("laufender Crawl");
    assert_eq!(err.code, ErrorCode::CrawlRunning, "{err:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.mock.responses().len(), 0);
}

// spec: AI-020 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// AI-020 „Kein KI-Lauf auf einem unterbrochenen Crawl“: gespeichert `Running`, Heartbeat 11 s alt → abgelehnt mit
// „Crawl was interrupted – resume or stop it first“, Datei byte-gleich, kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_is_rejected_on_an_interrupted_crawl() {
    let e = env(0, true).await;
    set_meta(
        &e.path,
        &[
            ("state", "Running".into()),
            ("owner_kind", "app".into()),
            ("owner_pid", "424242".into()),
            ("heartbeat_at", iso(-11_000)),
        ],
    );
    let before = std::fs::read(&e.path).unwrap();
    let err = call(&e.app, "ai.suggestRun", confirmed_seven())
        .await
        .expect_err("unterbrochener Crawl");
    assert_eq!(err.message_key, "err-ai-run-interrupted", "{err:?}");
    assert_eq!(std::fs::read(&e.path).unwrap(), before, "Datei byte-gleich");
    assert_eq!(e.mock.responses().len(), 0);
}

// spec: AI-020 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// AI-020 „Crawl in einem fremden Writer-Prozess“ / „Aktiver Besitzer außerhalb von Running“: `Completed` mit fremdem
// `owner_pid` (`cli`) und aktuellem Heartbeat → kein Lauf, kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_is_rejected_on_a_foreign_led_crawl() {
    let e = env(0, true).await;
    set_meta(
        &e.path,
        &[
            ("owner_kind", "cli".into()),
            ("owner_pid", "424242".into()),
            ("heartbeat_at", iso(0)),
        ],
    );
    let err = call(&e.app, "ai.suggestRun", confirmed_seven())
        .await
        .expect_err("fremd geführter Crawl");
    assert_eq!(err.message_key, "err-ai-run-foreign", "{err:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.mock.responses().len(), 0);
}

// spec: AI-070 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// K4-105: gesperrt, solange eine KI-Operation läuft – im Kern: ein zweiter Vorschlagslauf auf derselben Crawl-Datei
// während des ersten (Request gehalten, `hold`) wird abgewiesen und sendet nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn second_run_is_rejected_while_a_suggestion_run_is_in_progress() {
    let e = env(0, true).await;
    e.mock.hold(1).await;
    let mut first = plan_args(
        &["title"],
        &json!({"kind": "selected", "urlIds": ids(&["/a/"])}),
    );
    first["confirmed"] = json!(true);
    let handle = call(&e.app, "ai.suggestRun", first).await.unwrap();
    until("Request gehalten", || e.mock.held() == 1).await;
    let second = call(&e.app, "ai.suggestRun", confirmed_seven()).await;
    let rejected = second.is_err();
    e.mock.release(1).await;
    wait_done(&e.app, &handle).await;
    if let Ok(h) = &second {
        wait_done(&e.app, h).await;
    }
    assert!(rejected, "zweiter Lauf während des ersten: {second:?}");
    assert_eq!(
        e.mock.responses().len(),
        1,
        "nur der Request des ersten Laufs"
    );
}

// spec: UI-004 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// 05 UI-004 (Nachträge K4-89, K4-19): Schalter „KI“ aus = nichts von der KI und keine KI-Requests. Die Commands des
// Starts (`ai.suggestPlan`, `ai.suggestRun` mit und ohne Bestätigung, `ai.suggestFocusImport`) antworten mit Fehler; der
// Voranschlag nennt keine Vorschlagsaufgabe; der Mock zählt 0.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_off_rejects_the_start_commands_and_sends_nothing() {
    let e = env(0, true).await;
    call(
        &e.app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": false } } }),
    )
    .await
    .expect("settings.set");
    let scope = json!({"kind": "selected", "urlIds": ids(&SEVEN)});
    let before = dump_ai(&e.path);
    assert!(
        call(&e.app, "ai.suggestPlan", plan_args(&["title"], &scope))
            .await
            .is_err(),
        "ai.suggestPlan"
    );
    assert!(
        call(&e.app, "ai.suggestRun", plan_args(&["title"], &scope))
            .await
            .is_err(),
        "ai.suggestRun"
    );
    assert!(
        call(&e.app, "ai.suggestRun", confirmed_seven())
            .await
            .is_err(),
        "ai.suggestRun bestätigt"
    );
    let csv = format!("Address,Keyword\n{BASE}/a/,FOKUS-V01C-AUS\n");
    assert!(
        call(&e.app, "ai.suggestFocusImport", json!({"csv": csv}))
            .await
            .is_err(),
        "ai.suggestFocusImport"
    );
    let rows = estimate_rows(&e.app, "main", &["title"]).await;
    assert!(
        rows.is_empty(),
        "keine Vorschlagsaufgabe im Voranschlag: {rows:?}"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.mock.responses().len(), 0, "keine KI-Requests");
    assert_eq!(dump_ai(&e.path), before, "nichts geschrieben");
}

// spec: AI-070 [M4]
// acceptance: independent
// Fokus-Begriff-Datei (AI-070: CSV-Import `Address,Keyword`; Kriterium: ist ein Fokus-Begriff für eine URL importiert,
// enthält der Request ihn, URLs ohne Eintrag werden ohne ihn angefragt). Gültige Datei mit Kopfzeile: `/a/` übernommen,
// unbekannte Adresse gemeldet; der Lauf über `/a/` und `/b/` sendet den Begriff nur im Request von `/a/`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn valid_focus_file_is_imported_and_sent_only_for_its_url() {
    let e = env(0, true).await;
    let csv =
        format!("Address,Keyword\n{BASE}/a/,FOKUS-V01C-A\n{BASE}/gibt-es-nicht/,FOKUS-V01C-X\n");
    let r = call(&e.app, "ai.suggestFocusImport", json!({"csv": csv}))
        .await
        .expect("gültige Datei");
    assert_eq!(r["imported"], 1, "{r}");
    assert_eq!(
        r["unknown"],
        json!([format!("{BASE}/gibt-es-nicht/")]),
        "{r}"
    );
    let mut args = plan_args(
        &["title"],
        &json!({"kind": "selected", "urlIds": ids(&["/a/", "/b/"])}),
    );
    args["confirmed"] = json!(true);
    let handle = call(&e.app, "ai.suggestRun", args).await.unwrap();
    assert_eq!(wait_done(&e.app, &handle).await.state, OpState::Done);
    let bodies: Vec<String> = e.mock.responses().into_iter().map(|r| r.body).collect();
    assert_eq!(bodies.len(), 2);
    let a = bodies
        .iter()
        .find(|b| b.contains(&mock_id("/a/")))
        .expect("/a/");
    let b = bodies
        .iter()
        .find(|b| b.contains(&mock_id("/b/")))
        .expect("/b/");
    assert!(
        a.contains("FOKUS-V01C-A"),
        "Request von /a/ mit Fokus-Begriff"
    );
    assert!(
        !b.contains("FOKUS-V01C"),
        "Request von /b/ ohne Fokus-Begriff"
    );
}

// spec: AI-070 [M4]
// acceptance: independent
// Fehlerhafte Fokus-Begriff-Datei: Zeilen ohne `Address,Keyword` (kein Trenner), leere Begriffe und unbekannte Adressen
// werden nicht übernommen – die Antwort meldet keinen übernommenen Begriff (bzw. einen Fehler), und kein Request enthält
// Text aus der Datei. (Ob eine solche Datei als Ganzes abzulehnen ist, legt die Spec nicht fest – siehe Bericht.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn malformed_focus_file_imports_nothing() {
    let e = env(0, true).await;
    let csv = format!(
        "das ist keine CSV-Datei FOKUS-V01C-KAPUTT\n{BASE}/a/\n{BASE}/b/,\n{BASE}/fehlt/,FOKUS-V01C-UNBEKANNT\n"
    );
    match call(&e.app, "ai.suggestFocusImport", json!({"csv": csv})).await {
        Ok(r) => assert_eq!(r["imported"], 0, "nichts übernommen: {r}"),
        Err(err) => assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}"),
    }
    let mut args = plan_args(
        &["title"],
        &json!({"kind": "selected", "urlIds": ids(&["/a/", "/b/"])}),
    );
    args["confirmed"] = json!(true);
    let handle = call(&e.app, "ai.suggestRun", args).await.unwrap();
    assert_eq!(wait_done(&e.app, &handle).await.state, OpState::Done);
    let bodies: Vec<String> = e.mock.responses().into_iter().map(|r| r.body).collect();
    assert_eq!(bodies.len(), 2);
    assert!(
        bodies
            .iter()
            .all(|b| !b.contains("FOKUS-V01C") && !b.contains("keine CSV")),
        "kein Text der fehlerhaften Datei im Request"
    );
}

/// Aufgaben der offenen Einwilligungsanfragen (`ai.consentStatus`, Dialog „Datenfluss bestätigen“).
async fn consent_tasks(app: &os_app::App) -> Vec<String> {
    let view = call(app, "ai.consentStatus", Value::Null)
        .await
        .expect("ai.consentStatus");
    let mut tasks: Vec<String> = view["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["row"]["key"]["task"].as_str().map(String::from))
        .collect();
    tasks.sort();
    tasks.dedup();
    tasks
}

// spec: AI-018 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// K4-105: „Weiter“ führt über die Einwilligung (AI-018) zum Start; die Elemente wählt der Nutzer im Dialog (Vorbelegung aus
// dem Profil). AI-018: Vor dem ersten Lauf einer KI-Aufgabe zeigt OpenSpider, welche Daten an wen gehen; die Einwilligung
// gilt je (Anbieter, Aufgabentyp, Feldmenge). Wählt der Dialog ein Element, das im Profil nicht als Vorschlagsaufgabe aktiv
// ist (Profil ohne Title/Meta-Vorschläge, Element Title; bzw. Profil nur Title, Element Meta Description), muss die
// Einwilligung für genau diese Aufgabe nach der Planung angefragt werden – sonst kann der Nutzer sie im Dialog nicht
// erteilen, und der Lauf kann nie senden.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn consent_is_requested_for_the_elements_chosen_in_the_dialog() {
    let none = env_with(false, |c| {
        c.ai.suggestions.title = false;
        c.ai.suggestions.meta = false;
    })
    .await;
    call(
        &none.app,
        "ai.suggestPlan",
        plan_args(
            &["title"],
            &json!({"kind": "selected", "urlIds": ids(&SEVEN)}),
        ),
    )
    .await
    .expect("ai.suggestPlan");
    let only_meta = env_with(false, |c| {
        c.ai.suggestions.title = true;
        c.ai.suggestions.meta = false;
    })
    .await;
    call(
        &only_meta.app,
        "ai.suggestPlan",
        plan_args(&["meta_description"], &json!({"kind": "all"})),
    )
    .await
    .expect("ai.suggestPlan");
    let a = consent_tasks(&none.app).await;
    let b = consent_tasks(&only_meta.app).await;
    assert!(
        a.iter().any(|t| t == "suggest-title") && b.iter().any(|t| t == "suggest-meta"),
        "Einwilligung für die im Dialog gewählte Aufgabe angefragt: Profil ohne Vorschläge + Title → {a:?}; \
         Profil nur Title + Meta Description → {b:?}"
    );
}

// spec: AI-018 [M4]
// acceptance: independent
// Gegenstück (Kontrolle des Prüfwegs): Profil mit Title- und Meta-Vorschlägen, ohne Einwilligung → nach der Planung fragt
// die Übersicht die Einwilligung für beide Aufgaben an.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn consent_is_requested_for_the_profile_elements() {
    let e = env(0, false).await;
    call(
        &e.app,
        "ai.suggestPlan",
        plan_args(&["title"], &json!({"kind": "all"})),
    )
    .await
    .expect("ai.suggestPlan");
    let tasks = consent_tasks(&e.app).await;
    assert!(tasks.iter().any(|t| t == "suggest-title"), "{tasks:?}");
}
