//! Zeitbudget 08 AI-037 / PERF-004 (fix-ai037-zeitbudget, Befund Q11-01): „Eine Schwellwertänderung aktualisiert Spalten und
//! Filterzähler bei 100.000 Zeilen in < 3 s ohne Request (Mock-Zähler unverändert).“
//!
//! Weg der App: `config.set` mit geändertem `ai.thresholds.<id>` (wie der Bereich „KI-Entscheidungen“), danach was die
//! Oberfläche neu abruft – `catalog.columns` und `view.open` (erste Seite) des Tabs „AI Decisions“ sowie
//! `catalog.filterCounts` (Zähler aller Filter; dieselbe Zählung speist die rechte Übersicht). Fixture
//! `synthetic:n=100000` mit vorbefülltem Cache: 100.000 interne URLs, je URL drei gespeicherte Antworten (`Success (cached)`).
//! Ein ai-mock ist als Anbieter eingetragen; sein Zähler bleibt 0.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_app::dto::{CrawlConfigDto, OpState};
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_model::config::QuestionThresholds;
use os_model::{CrawlConfig, CrawlState, IdSource, SeededIds, Timestamp};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

/// `synthetic:n=100000`.
const N: i64 = 100_000;
/// Grenze aus AI-037.
const BUDGET: Duration = Duration::from_secs(3);
const TAB: &str = "AI Decisions";

fn questions() -> Vec<Value> {
    vec![
        json!({"id": "q-pred", "version": "1.0.0", "name": "Q Pred", "type": "predicate", "subject": "page",
               "instructions": "x", "inputs": ["url"]}),
        json!({"id": "q-choice", "version": "1.0.0", "name": "Q Choice", "type": "choice", "subject": "page",
               "instructions": "x", "inputs": ["url"], "choices": [{"value": "a", "description": "A"},
               {"value": "b", "description": "B"}, {"value": "c", "description": "C"}]}),
        json!({"id": "q-score", "version": "1.0.0", "name": "Q Score", "type": "score", "subject": "page",
               "instructions": "x", "inputs": ["url"], "levels": [{"label": "low", "description": "L"},
               {"label": "mid", "description": "M"}, {"label": "high", "description": "H"}],
               "thresholds": {"below": 1.5}}),
    ]
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.auto_run.0 = false;
    cfg.ai.questions = questions();
    cfg.ai.active_questions = vec!["q-pred".into(), "q-choice".into(), "q-score".into()];
    cfg
}

/// Crawl-Datei `synthetic:n=100000` mit drei gespeicherten Antworten je URL (Wahrscheinlichkeiten 0,000 … 0,999).
fn synthetic(path: &Path, cfg: &CrawlConfig) {
    let at = Timestamp::UNIX_EPOCH;
    let file = os_store::CrawlFile::create(
        path,
        &os_store::CrawlInit {
            config: cfg.clone(),
            crawl_id: SeededIds::new(37).new_crawl_id(at),
            mode: os_model::CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "fixture".into(),
            name: "ai037".into(),
            created_at: at,
        },
        os_store::StorageProfile::Balanced,
    )
    .unwrap();
    let c = file.conn();
    c.execute_batch("BEGIN").unwrap();
    for q in questions() {
        c.execute(
            "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', ?2)",
            rusqlite::params![q["id"].as_str().unwrap(), q.to_string()],
        )
        .unwrap();
    }
    {
        let mut url = c
            .prepare(
                "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,\
                 url_length,status_code,content_class,indexability) VALUES(?1,?2,?2,'https://site.test',1,1,'done',\
                 'link',0,24,200,'HTML','Indexable')",
            )
            .unwrap();
        let mut ans = c
            .prepare(
                "INSERT INTO ai_answers(url_id, question_id, question_version, answer_json, source, model, status) \
                 VALUES(?1, ?2, '1.0.0', ?3, 'decisions-api', 'mock-model', 'Success (cached)')",
            )
            .unwrap();
        for id in 1..=N {
            url.execute(rusqlite::params![id, format!("https://site.test/p{id:06}")])
                .unwrap();
            let p = (id % 1000) as f64 / 1000.0;
            let choice = ["a", "b", "c"][(id % 3) as usize];
            let level = (id % 3) as u64;
            let label = ["low", "mid", "high"][level as usize];
            for (q, a) in [
                ("q-pred", json!({"type": "predicate", "probability": p})),
                (
                    "q-choice",
                    json!({"type": "choice", "choice": choice, "confidence": p,
                           "probabilities": [{"value": choice, "probability": p}]}),
                ),
                (
                    "q-score",
                    json!({"type": "score", "score": level as f64 + p / 2.0, "level_index": level,
                           "level": label, "confidence": p,
                           "probabilities": [{"value": level, "label": label, "probability": p}]}),
                ),
            ] {
                ans.execute(rusqlite::params![id, q, a.to_string()])
                    .unwrap();
            }
        }
    }
    c.execute_batch("COMMIT").unwrap();
    file.checkpoint_and_truncate().unwrap();
}

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

async fn call(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(ctx(), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Was die Oberfläche nach einer Schwellwertänderung abruft: Spalten und erste Seite des Tabs, Filterzähler.
async fn refresh(app: &App) -> (Value, Value) {
    let t = Instant::now();
    let columns = call(app, "catalog.columns", json!({"tab": TAB})).await;
    let keys: Vec<Value> = columns
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].clone())
        .collect();
    let mut handle = call(
        app,
        "view.open",
        json!({"spec": {"kind": "tab", "tab": TAB, "filter": "All", "search": null, "sort": []}, "columns": keys}),
    )
    .await;
    if handle["state"] == "building" {
        let op = app
            .ops()
            .wait(handle["op"]["opId"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(op.state, OpState::Done, "{op:?}");
        handle = op.result.unwrap();
    }
    let rows = call(
        app,
        "view.rows",
        json!({"viewId": handle["viewId"], "version": handle["version"], "offset": 0, "limit": 100,
               "columns": keys}),
    )
    .await;
    let t_view = t.elapsed();
    let counts = call(app, "catalog.filterCounts", json!({})).await;
    eprintln!(
        "AI037   Spalten + erste Seite {:.3} s, Filterzähler (alle Tabs) {:.3} s",
        t_view.as_secs_f64(),
        (t.elapsed() - t_view).as_secs_f64()
    );
    (rows, counts)
}

fn count(counts: &Value, filter: &str) -> u64 {
    counts["filters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["tab"] == TAB && f["filter"]["id"] == filter)
        .and_then(|f| f["filter"]["count"].as_u64())
        .unwrap_or_else(|| panic!("Zähler {filter}: {counts}"))
}

/// Ergebnis eines Durchgangs: Dauer vom Absenden von `config.set` bis Spalten, erste Seite und Filterzähler stehen.
struct Outcome {
    elapsed: Duration,
}

/// Fixture, App, Stand vor der Änderung, dann die gemessene Schwellwertänderung samt Prüfung der Ergebnisse (Zähler
/// 50.000 → 64.000, 100 Zeilen, ai-mock 0 Requests).
async fn scenario() -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ai037.ospider");
    let cfg = config();
    let t = Instant::now();
    synthetic(&path, &cfg);
    eprintln!(
        "AI037 Fixture: {N} URLs, {} Antworten in {:.3} s",
        3 * N,
        t.elapsed().as_secs_f64()
    );

    let mock = AiMock::fixtures().unwrap();
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut s = os_model::settings::AppSettings::load(&home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        os_model::config::ProviderEndpoint {
            base_url: Some(format!("http://{}/openai/v1", server.addr())),
            ..Default::default()
        },
    );
    s.save(&home).unwrap();
    let app = App::new(AppConfig::new(&home)).unwrap();
    let key = CrawlKey("ai037".into());
    app.register_crawl(key.clone(), path.clone());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.clone(),
            config: Arc::new(cfg.clone()),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );

    // Stand vor der Änderung (die Oberfläche zeigt den Tab bereits).
    let t = Instant::now();
    let (_, before) = refresh(&app).await;
    eprintln!("AI037 vorher (kalt): {:.3} s", t.elapsed().as_secs_f64());
    let true_before = count(&before, "Q Pred: True");
    assert_eq!(true_before, 50_000);

    let dto = call(&app, "config.get", Value::Null).await;
    let mut changed: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
    changed.ai.thresholds.insert(
        "q-pred".into(),
        QuestionThresholds {
            true_at: Some(0.36),
            ..Default::default()
        },
    );
    let dto = serde_json::to_value(CrawlConfigDto {
        schema_version: changed.schema_version,
        generator: changed.generator.clone(),
        config: serde_json::to_value(&changed).unwrap(),
    })
    .unwrap();

    let start = Instant::now();
    call(&app, "config.set", dto).await;
    let t_set = start.elapsed();
    let (rows, after) = refresh(&app).await;
    let elapsed = start.elapsed();
    eprintln!(
        "AI037 Schwellwertänderung: config.set {:.3} s, gesamt bis Spalten + erste Seite + Filterzähler {:.3} s",
        t_set.as_secs_f64(),
        elapsed.as_secs_f64()
    );

    assert_eq!(count(&after, "Q Pred: True"), 64_000, "neuer Stand");
    assert!(
        rows["cells"].as_array().is_some_and(|c| c.len() == 100),
        "{rows}"
    );
    assert_eq!(
        mock.requests()
            .iter()
            .filter(|r| !r.path.starts_with("/__mock"))
            .count(),
        0,
        "kein Request"
    );
    Outcome { elapsed }
}

// spec: AI-037 [M4]
// 08 AI-037: Ergebnis einer Schwellwertänderung bei 100.000 Zeilen über den Weg der App – Spalten und Filterzähler des neuen
// Stands, kein Request (Mock-Zähler unverändert). Ohne Zeitgrenze; die Grenze prüft das Zeitbudget unten im Release-Profil.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threshold_change_updates_columns_and_counts_of_100000_rows() {
    let outcome = scenario().await;
    eprintln!(
        "AI037 Ergebnis geprüft ({:.3} s)",
        outcome.elapsed.as_secs_f64()
    );
}

/// Zeitbudget-Spur: Wanduhr-Budgets laufen getrennt und ohne parallele Last; der Hauptlauf überspringt sie mit
/// `--skip zeitbudget::`. Dieses Budget gilt im Release-Profil (07, Vorbemerkung: Zeitbudgets im Release-Build auf der
/// Referenzhardware; Entscheidung des Orchestrators 02.12.2026) und ist im Dev-Profil ein Benchmark.
mod zeitbudget {
    use super::*;

    // spec: AI-037 [M4]
    // spec: PERF-004
    // 08 AI-037: Eine Schwellwertänderung aktualisiert Spalten und Filterzähler bei 100.000 Zeilen in < 3 s ohne Request
    // (Mock-Zähler unverändert). Gemessen wird der Weg der App von `config.set` bis zu aktualisierten Spalten der sichtbaren
    // Seite und allen Filterzählern, im Release-Profil (07 PERF-004).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[cfg_attr(
        debug_assertions,
        ignore = "Benchmark: Zeitbudget AI-037 gilt im Release-Profil (07 PERF-004)"
    )]
    async fn threshold_change_updates_columns_and_counts_of_100000_rows_within_3_s() {
        let Outcome { elapsed } = scenario().await;
        assert!(
            elapsed < BUDGET,
            "Schwellwertänderung bei {N} Zeilen dauerte {:.3} s (Grenze {:.0} s)",
            elapsed.as_secs_f64(),
            BUDGET.as_secs_f64()
        );
    }
}
