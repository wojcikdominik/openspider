//! Interne Linkvorschläge in der App vom Crawl bis zum Export (08 AI-090 bis AI-093): Website mit 20 Seiten
//! (`tests/fixtures/ai/links`), Vektoren und Antworten aus `mock-answers.d/l01.json`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::PathBuf;

use os_app::dto::OpState;
use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::config::{SegmentCondition, SegmentConfig, SegmentGroup};
use os_model::{CrawlConfig, SegmentOp};
use serde_json::{json, Value};
use support::*;

const SITE: &str = "http://www.links.test";

fn segment(name: &str, folder: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: folder.into(),
            }],
        }],
    }
}

struct Bench {
    dir: tempfile::TempDir,
    mock: Mock,
    app: App,
    path: PathBuf,
}

/// Gecrawlte und geöffnete Website; mit `embeddings` haben die Seiten Vektoren.
async fn bench(embeddings: bool) -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    cfg.embeddings.enabled = embeddings;
    cfg.segments.list = vec![segment("Blog", "/blog/"), segment("Shop", "/shop/")];
    let fx = crawl_fixture_with("ai/links", &format!("{SITE}/"), cfg, test_deps()).await;
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    let path = dir.path().join("links.ospider");
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    let bench = Bench {
        dir,
        mock,
        app,
        path,
    };
    // Link Score (TECH-145), wie ihn die Crawl-Analyse nach jedem Crawl berechnet.
    bench.op("analysis.start", json!({"steps": null})).await;
    if embeddings {
        bench.grant().await;
        bench
            .op(
                "ai.semanticRun",
                json!({"tasks": ["embedding"], "confirmed": true}),
            )
            .await;
    }
    bench
}

impl Bench {
    /// Stimmt allem zu, was die Datenflussübersicht nennt (wie der Dialog).
    async fn grant(&self) {
        // Wie die Oberfläche: Der erste Aufruf meldet die Quellen des Datenflusses an.
        self.call("ai.costBudget", Value::Null).await;
        let status = self.call("ai.consentStatus", Value::Null).await;
        let keys: Vec<Value> = status["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        self.call("ai.consentGrant", json!({ "grant": keys })).await;
    }
    async fn call(&self, name: &str, args: Value) -> Value {
        call(&self.app, name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    async fn error(&self, name: &str, args: Value) -> os_app::dto::CmdError {
        call(&self.app, name, args).await.expect_err(name)
    }
    async fn op(&self, name: &str, args: Value) -> Value {
        let handle = self.call(name, args).await;
        let op = wait_op(&self.app, &handle).await;
        assert_eq!(op.state, OpState::Done, "{name}: {op:?}");
        serde_json::to_value(op.result).unwrap()
    }
    /// Plant, stimmt zu und läuft.
    async fn suggest(&self, settings: Value) -> Value {
        self.call("ai.linksPlan", settings).await;
        self.grant().await;
        self.op(
            "ai.linksRun",
            json!({"tasks": ["link-anchor"], "confirmed": true}),
        )
        .await
    }
    async fn list(&self, args: Value) -> Value {
        self.call("ai.linksList", args).await
    }
    fn requests(&self) -> usize {
        self.mock.log().len()
    }
    async fn export(&self) -> String {
        let args = json!({"name": "AI Suggestions:AI Link Suggestions", "dir": self.dir.path(), "format": "csv", "singleWorkbook": false});
        let result = self.op("export.bulk", args).await;
        let path = result["path"]
            .as_str()
            .or_else(|| result["files"][0]["path"].as_str())
            .unwrap_or_else(|| panic!("{result}"))
            .to_string();
        std::fs::read_to_string(path)
            .unwrap()
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
    }
}

/// (Quelle, Ziel, Anker) der Zeilen.
fn links(list: &Value) -> Vec<(String, String, String)> {
    let path = |v: &Value| v.as_str().unwrap().trim_start_matches(SITE).to_string();
    list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                path(&r["sourceAddress"]),
                path(&r["targetAddress"]),
                r["anchor"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn link(source: &str, target: &str, anchor: &str) -> (String, String, String) {
    (
        format!("/blog/{source}.html"),
        format!("/shop/{target}.html"),
        anchor.into(),
    )
}

// spec: AI-090, AI-091, AI-092, AI-015, AI-018
#[tokio::test]
async fn weak_pages_get_checked_suggestions_and_a_second_run_sends_nothing() {
    let b = bench(true).await;
    let before = b.requests();
    assert_eq!(b.list(Value::Null).await["available"], true);
    b.call("ai.linksPlan", json!({})).await;
    let estimate = b
        .call("ai.costEstimate", json!({"tasks": ["link-anchor"]}))
        .await;
    assert!(estimate.to_string().contains("link-anchor"), "{estimate}");
    assert_eq!(
        b.requests(),
        before,
        "Kandidaten und Voranschlag senden nichts"
    );

    let result = b.suggest(json!({})).await;
    assert_eq!(result["end"], "Completed", "{result}");
    // Kandidaten: drei je Zelt und Schlafsack, einer für den Kocher. Quellen, die ihr Ziel direkt, über eine Weiterleitung oder
    // ein Canonical verlinken, und die Seite mit noindex sind keine. Eine Antwort nennt „hier klicken“: ein zweiter Versuch.
    assert_eq!(result["pairs"], 7, "{result}");
    assert_eq!(result["requests"], 8, "{result}");
    assert_eq!(
        result["statuses"],
        json!({"Valid": 5, "No valid suggestion": 1, "No suggestion": 1})
    );
    let list = b.list(Value::Null).await;
    assert_eq!(
        list["counts"],
        json!({"all": 4, "open": 4, "accepted": 0, "rejected": 0, "lowFit": 1})
    );
    let mut shown = links(&list);
    shown.sort();
    assert_eq!(
        shown,
        [
            link("ausruestung", "schlafsack", "Zelt und Schlafsack"),
            link("ausruestung", "zelt", "Zelt und Schlafsack"),
            link("fruehling", "zelt", "dichtes Zelt"),
            link("schlafen", "schlafsack", "warmer Schlafsack"),
        ]
    );
    let low = b.list(json!({"filter": "lowFit"})).await;
    assert_eq!(
        links(&low),
        [link("winter", "schlafsack", "Nacht im Freien")]
    );
    // Gruppierung: Alle Zeilen eines Ziels bzw. einer Quelle stehen beieinander.
    for (group, column) in [("target", "targetAddress"), ("source", "sourceAddress")] {
        let list = b.list(json!({ "group": group })).await;
        let mut keys: Vec<&Value> = list["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| &r[column])
            .collect();
        keys.dedup();
        let distinct: std::collections::BTreeSet<String> =
            keys.iter().map(|k| k.to_string()).collect();
        assert_eq!(keys.len(), distinct.len(), "{group}");
    }
    let sent = b.requests();
    let again = b.suggest(json!({})).await;
    assert_eq!(
        (again["end"].as_str(), again["requests"].as_u64()),
        (Some("Completed"), Some(0))
    );
    assert_eq!(b.requests(), sent);
}

// spec: AI-092, AI-093, AI-076
#[tokio::test]
async fn review_limits_and_export_follow_the_stored_rows() {
    let b = bench(true).await;
    b.suggest(json!({})).await;
    let list = b.list(Value::Null).await;
    let id = |anchor: &str| {
        list["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["anchor"] == anchor)
            .unwrap()["id"]
            .clone()
    };
    let review = |ids: Value, decision: &'static str| {
        b.call("ai.linksReview", json!({"ids": ids, "decision": decision}))
    };
    let first = id("dichtes Zelt");
    assert_eq!(
        review(json!([first]), "accept").await,
        json!({"changed": 1, "overLimit": 0})
    );
    review(json!([id("warmer Schlafsack")]), "reject").await;
    let sent = b.requests();
    let csv = b.export().await;
    os_testsite::golden::assert_golden(repo("tests/golden/ai/link-suggestions.csv"), &csv);
    let sentence = "Wer im Frühling zeltet, braucht ein dichtes Zelt – auch bei gutem Wetter!";
    let html =
        std::fs::read_to_string(repo("tests/fixtures/ai/links/blog/fruehling.html")).unwrap();
    assert!(html.contains(sentence) && csv.contains(&format!("\"{sentence}\"")));

    // Ein Vorschlag je Quelle: Die Seite mit zwei Zielen behält nur den besseren.
    let limits = |source: usize| json!({"minFit": 0.6, "maxPerTarget": 5, "maxPerSource": source});
    b.call("ai.linksSet", limits(1)).await;
    let few = links(&b.list(Value::Null).await);
    let of = |rows: &[(String, String, String)]| {
        rows.iter().filter(|r| r.0.contains("ausruestung")).count()
    };
    assert_eq!(of(&few), 1);
    b.call("ai.linksSet", limits(3)).await;
    assert_eq!(of(&links(&b.list(Value::Null).await)), 2);
    let e = b
        .error(
            "ai.linksSet",
            json!({"minFit": 2, "maxPerTarget": 5, "maxPerSource": 3}),
        )
        .await;
    assert_eq!(
        (e.message_key.as_str(), e.field.as_deref()),
        ("err-ai-links-setting", Some("minFit"))
    );

    // Entscheidungen überstehen einen neuen Lauf; Zurücksetzen öffnet den Vorschlag wieder.
    b.suggest(json!({})).await;
    assert_eq!(b.requests(), sent);
    let counts = b.list(Value::Null).await["counts"].clone();
    assert_eq!(
        (&counts["accepted"], &counts["rejected"]),
        (&json!(1), &json!(1))
    );
    review(json!([first]), "reset").await;
    assert_eq!(b.list(Value::Null).await["counts"]["accepted"], 0);
}

// spec: AI-090, AI-093
#[tokio::test]
async fn segments_select_targets_and_restrict_sources() {
    let b = bench(true).await;
    assert_eq!(
        b.list(Value::Null).await["segments"],
        json!(["Blog", "Shop"])
    );
    let sent = b.requests();
    let same = json!({"segment": "Shop", "segmentRule": {"kind": "same"}});
    let result = b.suggest(same).await;
    assert_eq!(
        (&result["pairs"], &result["runId"]),
        (&json!(0), &Value::Null)
    );
    assert_eq!(b.requests(), sent, "kein Vorschlag von /blog/ nach /shop/");
    let pairs = json!({"segment": "Shop", "exclude": ["/aufbau"], "segmentRule": {"kind": "pairs", "pairs": [{"from": "Blog", "to": "Shop"}]}});
    let result = b.suggest(pairs).await;
    assert_eq!(result["pairs"], 6, "{result}");
    b.call("ai.linksPlan", json!({"segment": "Unbekannt"}))
        .await;
    let handle = b.call("ai.linksRun", json!({"confirmed": true})).await;
    let op = wait_op(&b.app, &handle).await;
    assert_eq!(op.error.unwrap().message_key, "err-ai-links-settings");
}

// spec: AI-091
// Die Stellen der Links stammen aus dem gespeicherten HTML und gehören zum selben Text, der ans Modell geht.
#[tokio::test]
async fn link_positions_belong_to_the_text_of_the_page() {
    let b = bench(false).await;
    let cfg = CrawlConfig::default();
    let pages = os_engine::ai_input::load_pages(&b.path, &cfg).unwrap();
    let page = pages
        .iter()
        .find(|p| p.url.ends_with("/campingplatz.html"))
        .unwrap();
    let (text, links) = os_engine::ai_input::linked_text(&b.path, &cfg, page.url_id)
        .unwrap()
        .unwrap();
    assert_eq!(Some(&text), page.page_text.as_ref());
    let linked: Vec<&str> = links.into_iter().map(|l| &text[l]).collect();
    assert_eq!(linked, ["das Zelt"]);
}

// spec: AI-090, AI-012
// Die Paarsuche vor dem Voranschlag ist eine eigene Operation; ihr Abbruch beendet den Voranschlag, gesendet wird nichts.
#[tokio::test]
async fn the_search_before_the_estimate_is_an_operation_and_can_be_cancelled() {
    let b = bench(true).await;
    b.call("ai.linksPlan", json!({})).await;
    b.grant().await;
    let before = b.requests();
    let args = json!({"tasks": ["link-anchor"]});
    let estimate = b.error("ai.costEstimate", args.clone());
    let cancel = async {
        loop {
            let ops = b.app.ops().active_statuses();
            if let Some(op) = ops.iter().find(|o| o.label_key == "op-ai-links-search") {
                return b.app.ops().cancel(&op.op_id);
            }
            tokio::task::yield_now().await;
        }
    };
    // Ein Thread: Der Abbruch kommt, bevor die eben angemeldete Operation zu rechnen beginnt.
    let (error, cancelled) = tokio::join!(estimate, cancel);
    assert!(cancelled);
    assert_eq!(error.code, os_app::dto::ErrorCode::Cancelled);
    let view = b.call("ai.costEstimate", args).await;
    assert!(view.to_string().contains("link-anchor"), "{view}");
    assert_eq!(b.requests(), before);
}

// spec: AI-090
#[tokio::test]
async fn without_embeddings_the_function_is_not_available() {
    let b = bench(false).await;
    let list = b.list(Value::Null).await;
    assert_eq!(
        (&list["available"], &list["settings"]),
        (&json!(false), &Value::Null)
    );
    let handle = b.call("ai.linksRun", json!({"confirmed": true})).await;
    let op = wait_op(&b.app, &handle).await;
    assert_eq!(op.state, OpState::Failed);
    assert_eq!(op.error.unwrap().message_key, "err-ai-links-no-embeddings");
    assert_eq!(b.requests(), 0);
    let file = os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadOnly).unwrap();
    assert!(os_store::ai::link_suggestions::all(file.conn())
        .unwrap()
        .is_empty());
}
