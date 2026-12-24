//! Content-Cluster-Diagramm über die Commands (INTEG-186, INTEG-188, INTEG-189, UI-101): Crawl der Fixture
//! `integ-embed/cluster` (Laufschuh-Seite A mit vier eingehenden und drei ausgehenden Links, Segment „Blog“) mit den Vektoren aus
//! `integ-embed/site/vectors.json`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_app::{App, CallCtx, ErrorCode, WindowId};
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::config::{PAGE_EMBEDDING_PROMPT, PAGE_EMBEDDING_VERSION};
use os_model::{
    CancelToken, CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp,
};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

fn source(model: &str, dimensions: usize) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: PAGE_EMBEDDING_PROMPT.into(),
        prompt_version: PAGE_EMBEDDING_VERSION.into(),
        provider: "openai".into(),
        model: model.into(),
        dimensions: dimensions as u32,
    }
}

/// Vektor je Seitenname aus der gemeinsamen Fixture.
fn vectors() -> Vec<(String, Vec<f32>)> {
    let text = std::fs::read_to_string(repo("tests/fixtures/integ-embed/site/vectors.json"));
    let doc: Value = serde_json::from_str(&text.unwrap()).unwrap();
    let pages = doc["pages"].as_array().unwrap().iter();
    pages
        .map(|p| {
            let name = p["address"].as_str().unwrap().rsplit('/').next().unwrap();
            let vector = serde_json::from_value(p["vector"].clone()).unwrap();
            (name.to_string(), vector)
        })
        .collect()
}

/// Gecrawlte Site mit zwei Embedding-Sätzen; im zweiten haben alle Seiten bis auf eine dieselbe Richtung.
async fn site(dir: &Path) -> PathBuf {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg.ai.auto_run = os_model::config::DefaultOn(false);
    cfg.segments.list = vec![SegmentConfig {
        name: "Blog".into(),
        color: "#3366cc".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "/blog/".into(),
            }],
        }],
    }];
    let fx = crawl_fixture_with("integ-embed/cluster", "/", cfg.clone(), test_deps()).await;
    os_analyze::segments::reassign(&fx.file, &cfg, &CancelToken::new()).unwrap();
    let conn = fx.file.conn();
    let mut inputs = Vec::new();
    for (name, vector) in vectors() {
        let id: i64 = conn
            .query_row(
                "SELECT id FROM urls WHERE address LIKE '%/' || ?1 || '.html'",
                [&name],
                |r| r.get(0),
            )
            .unwrap();
        inputs.push((id, name.clone()));
        let other: Vec<f32> = if name == "dehnen" {
            vec![0.0, 1.0]
        } else {
            vec![1.0, 0.1]
        };
        for (set, vector) in [("klein", &vector), ("anders", &other)] {
            let row = NewEmbedding {
                url_id: id,
                input_hash: &name,
                vector,
            };
            embeddings::put(conn, &source(set, vector.len()), &[row]).unwrap();
        }
    }
    embeddings::set_current_inputs(conn, &inputs).unwrap();
    embeddings::select(conn, "", &source("klein", 8)).unwrap();
    fx.file.checkpoint_and_truncate().unwrap();
    let target = dir.join("cluster.ospider");
    std::fs::copy(fx.file.path(), &target).unwrap();
    target
}

struct Window {
    app: App,
    path: PathBuf,
    snapshot: String,
    label: String,
    _home: tempfile::TempDir,
}

async fn window() -> Window {
    let home = tempfile::tempdir().unwrap();
    let mut s = os_model::settings::AppSettings::load(home.path()).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.save(home.path()).unwrap();
    let app = app(home.path());
    let path = site(home.path()).await;
    open_in(&app, &path);
    let opened = call(&app, "viz.open", json!({"kind": "contentCluster"}))
        .await
        .unwrap();
    Window {
        app,
        path,
        snapshot: opened["snapshotId"].as_str().unwrap().into(),
        label: opened["window"].as_str().unwrap().into(),
        _home: home,
    }
}

impl Window {
    async fn call(&self, name: &str, mut args: Value) -> Result<Value, os_app::CmdError> {
        args["snapshotId"] = json!(self.snapshot);
        self.app
            .dispatch(CallCtx::for_window(&self.label), name, args)
            .await
    }
    /// Rechnet und liefert das Diagramm.
    async fn draw(&self, args: Value) -> Value {
        let handle = self.call("viz.cluster", args).await.unwrap();
        let op = wait_op(&self.app, &handle).await;
        assert_eq!(op.state, os_app::dto::OpState::Done, "{op:?}");
        self.call("viz.clusterResult", json!({})).await.unwrap()
    }
    async fn links(&self, map: &Value, page: &str, mode: &str) -> (Vec<String>, u64) {
        let at = index(map, page);
        let found = self
            .call(
                "viz.clusterLinks",
                json!({"urlId": map["urlIds"][at], "mode": mode}),
            )
            .await
            .unwrap();
        let ids = found["urlIds"].as_array().unwrap();
        let name = |id: &Value| {
            let all = map["urlIds"].as_array().unwrap();
            let at = all.iter().position(|x| x == id).unwrap();
            let address = map["addresses"][at].as_str().unwrap();
            address.rsplit('/').next().unwrap().replace(".html", "")
        };
        let mut names: Vec<String> = ids.iter().map(name).collect();
        names.sort();
        (names, found["total"].as_u64().unwrap())
    }
}

fn index(map: &Value, page: &str) -> usize {
    let all = map["addresses"].as_array().unwrap();
    let hit = |a: &Value| a.as_str().unwrap().ends_with(&format!("/{page}.html"));
    all.iter().position(hit).unwrap()
}

fn cluster(map: &Value, page: &str) -> i64 {
    map["cluster"][index(map, page)].as_i64().unwrap()
}

// spec: INTEG-186
// spec: UI-101
#[tokio::test(flavor = "multi_thread")]
async fn a_window_draws_the_pages_with_links_and_csv() {
    let w = window().await;
    let info = w.call("viz.clusterInfo", json!({})).await.unwrap();
    assert_eq!(info["missing"], Value::Null);
    assert_eq!(info["segments"][0]["name"], "Blog");
    assert_eq!(info["defaults"]["projection"], "umap");
    assert_eq!(info["defaults"]["preset"], "balanced");
    assert_eq!(info["presets"]["global"]["nNeighbors"], 50);
    assert_eq!(
        w.call("viz.clusterResult", json!({})).await.unwrap(),
        Value::Null
    );

    let map = w.draw(json!({"options": {"k": 8}})).await;
    assert_eq!(map["addresses"].as_array().unwrap().len(), 10);
    let shoes = cluster(&map, "laufschuhe-a");
    assert_eq!(cluster(&map, "laufschuhe-b"), shoes);
    assert_eq!(cluster(&map, "laufschuhe-c"), shoes);
    assert_ne!(cluster(&map, "steuerrecht"), shoes);
    let page = &map["pages"][index(&map, "laufschuhe-a")];
    assert_eq!(
        (&page["title"], &page["statusCode"]),
        (&json!("laufschuhe-a"), &json!(200))
    );
    assert_eq!(page["uniqueInlinks"], 4);

    let a = "laufschuhe-a";
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        w.links(&map, a, "inlinks").await,
        (
            names(&["dehnen", "laufschuhe-b", "laufschuhe-c", "trainingsplan"]),
            4
        )
    );
    assert_eq!(
        w.links(&map, a, "outlinks").await,
        (names(&["dehnen", "laufschuhe-b", "laufschuhe-c"]), 3)
    );
    assert_eq!(
        w.links(&map, a, "inlinksWithinCluster").await,
        (names(&["laufschuhe-b", "laufschuhe-c"]), 2)
    );
    // Die Übersicht hat keinen Vektor: Sie zählt, wird aber nicht gezeichnet.
    assert_eq!(w.links(&map, "steuerrecht", "inlinks").await, (vec![], 1));
    assert_eq!(
        w.links(&map, "steuerrecht", "inlinksWithinCluster").await,
        (vec![], 0)
    );

    let csv = w.call("viz.clusterCsv", json!({})).await.unwrap();
    let csv = csv.as_str().unwrap().to_string();
    assert!(
        csv.starts_with("# Method=UMAP; n_neighbors=10; min_dist=0.1; Preset=Balanced;"),
        "{csv}"
    );
    assert_eq!(csv.lines().nth(1), Some("Address,x,y,Cluster"));
    assert_eq!(csv.lines().count(), 12);
    w.draw(json!({"options": {"k": 8}})).await;
    let again = w.call("viz.clusterCsv", json!({})).await.unwrap();
    assert_eq!(again.as_str(), Some(csv.as_str()));
    w.call("viz.focusInMain", json!({"urlId": map["urlIds"][0]}))
        .await
        .unwrap();
}

// spec: INTEG-186
// spec: INTEG-188
#[tokio::test(flavor = "multi_thread")]
async fn segment_and_embedding_set_apply_to_this_diagram_only() {
    let w = window().await;
    let blog = w.draw(json!({"options": {"segment": 0}})).await;
    let addresses = blog["addresses"].as_array().unwrap();
    assert_eq!(addresses.len(), 3);
    assert!(addresses
        .iter()
        .all(|a| a.as_str().unwrap().contains("/blog/")));
    // Verlinkende Seiten außerhalb des Segments fehlen, zählen aber.
    let (shown, total) = w.links(&blog, "dehnen", "inlinks").await;
    assert_eq!((shown.len(), total), (0, 2));

    let info = w.call("viz.clusterInfo", json!({})).await.unwrap();
    let sets = info["sets"].as_array().unwrap();
    let set = |model: &str| sets.iter().find(|s| s["model"] == model).unwrap().clone();
    assert_eq!(set("klein")["selected"], true);
    let map = w
        .draw(json!({"options": {"k": 2}, "set": set("anders")}))
        .await;
    assert_eq!(map["set"]["model"], "anders");
    let odd = cluster(&map, "dehnen");
    let same = map["cluster"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| **c == odd);
    assert_eq!(same.count(), 1);
    let conn = CrawlFile::open(&w.path, OpenMode::ReadOnly).unwrap();
    let selected = embeddings::selected(conn.conn(), "").unwrap().unwrap();
    assert_eq!(selected.model, "klein", "die Satzwahl der Datei bleibt");
}

// spec: INTEG-186
#[tokio::test(flavor = "multi_thread")]
async fn wrong_values_missing_vectors_and_a_closed_window_are_reported() {
    let w = window().await;
    let error = w
        .call("viz.cluster", json!({"options": {"sampleSize": 99}}))
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-viz-cluster-range");
    let mut unknown = w.call("viz.clusterInfo", json!({})).await.unwrap()["sets"][0].clone();
    unknown["model"] = json!("fehlt");
    let handle = w
        .call("viz.cluster", json!({"set": unknown}))
        .await
        .unwrap();
    let op = wait_op(&w.app, &handle).await;
    assert_eq!(op.error.unwrap().message_key, "err-embeddings-no-vectors");
    let missing = w
        .call("viz.clusterLinks", json!({"urlId": 1, "mode": "inlinks"}))
        .await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::InvalidInput);
    w.app.window_closed(&WindowId(w.label.clone()));
    let closed = w.call("viz.clusterInfo", json!({})).await.unwrap_err();
    assert_eq!(closed.code, ErrorCode::Stale);
}

// spec: INTEG-186
// Der Schalter „KI“ aus: Das Fenster öffnet nicht.
#[tokio::test(flavor = "multi_thread")]
async fn the_switch_for_ai_covers_the_diagram() {
    let home = tempfile::tempdir().unwrap();
    let mut s = os_model::settings::AppSettings::load(home.path()).unwrap_or_default();
    s.ai_app.preview_enabled = false;
    s.save(home.path()).unwrap();
    let app = app(home.path());
    let error = call(&app, "viz.open", json!({"kind": "contentCluster"})).await;
    assert_eq!(error.unwrap_err().message_key, "err-ai-preview-off");
}
