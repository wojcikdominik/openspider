//! Unabhängige Abnahme E02 (Content-Cluster-Diagramm) über die Commands der App: Legende, Punkte und CSV mit denselben Zahlen,
//! Segment, Links, Satzwechsel, kleine und leere Mengen, Abbruch, Voreinstellungen.
//!
//! Soll nur aus `docs/spec/04-custom-integrations.md` INTEG-186, INTEG-188, INTEG-189 und `05-ui.md` UI-101. Der Rechenkern mit
//! vielen Punkten steht in `crates/os-analyze/tests/acceptance_e02_cluster.rs`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_e_support;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::collections::BTreeMap;
use std::time::Duration;

use acceptance_e_support::*;
use os_model::{SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp};
use p01::Server;
use serde_json::{json, Value};

/// Laufschuh-Seite A mit vier internen Inlinks (zwei aus dem Laufschuh-Cluster, zwei andere) und drei Outlinks; Blog-Seiten.
fn linked_pages() -> Vec<Page> {
    let mut pages = shoe_pages();
    for p in &mut pages {
        let links: &[&str] = match p.path.as_str() {
            "/schuh-a.html" => &[
                "/schuh-b.html",
                "/steuer.html",
                "/lauf-3.html",
                "/schuh-a.html",
            ],
            // Doppelte Links zählen einmal.
            "/schuh-b.html" => &["/schuh-a.html", "/schuh-a.html"],
            "/schuh-c.html" | "/steuer.html" => &["/schuh-a.html"],
            _ => &[],
        };
        p.links = links.iter().map(|l| l.to_string()).collect();
    }
    pages.push(page("/abgaben.html", "STEUER Abgaben").links(&["/schuh-a.html"]));
    pages.push(page("/blog/eins.html", "LAUF1 Blog eins"));
    pages.push(page("/blog/zwei.html", "SCHUHB Blog zwei"));
    pages
}

async fn ready(pages: &[Page]) -> (Server, Site, Bench) {
    let server = provider(&book(shoes())).await;
    let site = Site::new(pages).await;
    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    cfg.segments.list = vec![SegmentConfig {
        name: "Blog".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "/blog/".into(),
            }],
        }],
    }];
    bench.crawl(&cfg).await;
    bench.consent().await;
    if !pages.is_empty() {
        bench.run().await;
    }
    (server, site, bench)
}

async fn open(bench: &Bench) -> Value {
    call(
        &bench.app,
        "viz.open",
        json!({"kind": "contentCluster", "rootUrlId": null}),
    )
    .await["snapshotId"]
        .clone()
}

/// Rechnet ein Diagramm: (Ergebnis, CSV).
async fn draw(bench: &Bench, id: &Value, options: Value) -> (Value, String) {
    let args = json!({"snapshotId": id, "options": options});
    outcome(&bench.app, "viz.cluster", args)
        .await
        .unwrap_or_else(|e| panic!("viz.cluster {options}: {e:?}"));
    let r = call(&bench.app, "viz.clusterResult", json!({"snapshotId": id})).await;
    let csv = call(&bench.app, "viz.clusterCsv", json!({"snapshotId": id})).await;
    (r, csv.as_str().unwrap().to_string())
}

/// Punkte der CSV (Adresse, x, y, Cluster) und ihre Kopfzeile mit den Einstellungen.
fn points(csv: &str) -> (String, Vec<(String, f64, f64, i64)>) {
    let (settings, rest) = csv.split_once('\n').unwrap();
    let (header, rows) = table(rest);
    assert_eq!(
        header,
        ["Address", "x", "y", "Cluster"],
        "genau diese Spalten"
    );
    let rows = rows
        .iter()
        .map(|r| {
            (
                r[0].clone(),
                r[1].parse().unwrap(),
                r[2].parse().unwrap(),
                r[3].parse().unwrap(),
            )
        })
        .collect();
    (settings.trim().to_string(), rows)
}

/// Legende, Punkte und CSV nennen dieselben Zahlen.
fn assert_consistent(r: &Value, csv: &str) -> BTreeMap<String, i64> {
    let (_, rows) = points(csv);
    let addresses: Vec<String> = r["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect();
    assert_eq!(
        rows.iter().map(|p| p.0.clone()).collect::<Vec<_>>(),
        addresses
    );
    for (i, p) in rows.iter().enumerate() {
        assert_eq!(
            (
                r["x"][i].as_f64(),
                r["y"][i].as_f64(),
                r["cluster"][i].as_i64()
            ),
            (Some(p.1), Some(p.2), Some(p.3))
        );
    }
    let mut counted: BTreeMap<i64, u64> = BTreeMap::new();
    rows.iter()
        .for_each(|p| *counted.entry(p.3).or_default() += 1);
    let legend: BTreeMap<i64, u64> = r["clusters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_i64().unwrap(), c["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(legend, counted, "Legende und Datei");
    rows.into_iter().map(|p| (p.0, p.3)).collect()
}

// spec: INTEG-186
// spec: INTEG-189
// Frische Installation: UMAP, „Ausgewogen“ (15 / 0,1). Laufschuhe in einem Cluster, Steuerrecht in keinem gemeinsamen. Zwei Fenster mit
// denselben Einstellungen: byte-gleiche CSV; die erste Zeile nennt Verfahren, Voreinstellung und Parameter. Kein Anbieter wird gefragt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn legend_points_and_file_agree_and_repeat() {
    let (server, _site, bench) = ready(&shoe_pages()).await;
    let used = server.connections();
    let (one, two) = (open(&bench).await, open(&bench).await);
    let info = call(&bench.app, "viz.clusterInfo", json!({"snapshotId": one})).await;
    let d = &info["defaults"];
    assert_eq!(
        (&d["projection"], &d["preset"], &d["sampleSize"]),
        (&json!("umap"), &json!("balanced"), &json!(5000))
    );
    assert_eq!(
        info["presets"]["balanced"],
        json!({"nNeighbors": 15, "minDist": 0.1, "perplexity": 30.0})
    );
    assert_eq!(
        info["presets"]["local"],
        json!({"nNeighbors": 5, "minDist": 0.0, "perplexity": 5.0})
    );
    assert_eq!(
        info["presets"]["global"],
        json!({"nNeighbors": 50, "minDist": 0.5, "perplexity": 50.0})
    );
    assert_eq!(info["limits"]["sampleSize"], json!([100, 50000]));

    for options in [
        json!({"k": 3}),
        json!({"projection": "tsne", "k": 3}),
        json!({"clustering": "hdbscan", "minClusterSize": 2}),
        json!({"projection": "tsne", "clustering": "hdbscan", "minClusterSize": 2, "preset": "local"}),
    ] {
        let (r, csv) = draw(&bench, &one, options.clone()).await;
        let cluster = assert_consistent(&r, &csv);
        assert_eq!(cluster.len(), 10, "{options}");
        let (_, again) = draw(&bench, &two, options.clone()).await;
        assert_eq!(csv, again, "{options}");
        if options["clustering"].is_null() {
            let of = |p: &str| cluster[&url(p)];
            assert_eq!(
                [of("/schuh-b.html"), of("/schuh-c.html")],
                [of("/schuh-a.html"); 2],
                "{options}"
            );
            assert_ne!(of("/steuer.html"), of("/schuh-a.html"), "{options}");
        }
        let (settings, _) = points(&csv);
        let method = if options["projection"] == "tsne" {
            "t-SNE"
        } else {
            "UMAP"
        };
        assert!(settings.contains(method), "{settings}");
        assert!(
            settings.contains(if method == "UMAP" {
                "n_neighbors"
            } else {
                "perplexity"
            }),
            "{settings}"
        );
        let preset = if options["preset"] == "local" {
            "Local"
        } else {
            "Balanced"
        };
        assert!(settings.contains(preset), "{settings}");
    }
    assert_eq!(server.connections(), used);
}

// spec: INTEG-189
// `perplexity` ≥ Punkte → ⌊(n−1)/3⌋ mit Hinweis (10 Seiten, „Global“ → 3). Werte außerhalb der Bereiche werden abgelehnt, das
// bisherige Diagramm bleibt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parameters_are_limited_with_a_notice() {
    let (_server, _site, bench) = ready(&shoe_pages()).await;
    let id = open(&bench).await;
    let (r, csv) = draw(
        &bench,
        &id,
        json!({"projection": "tsne", "preset": "global"}),
    )
    .await;
    assert_eq!(r["params"]["perplexity"], 3.0);
    assert!(
        r["notices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["code"] == "perplexityLimited" && n["to"] == 3.0),
        "{}",
        r["notices"]
    );
    let custom = |n: u64, d: f64, p: f64| json!({"preset": "custom", "custom": {"nNeighbors": n, "minDist": d, "perplexity": p}});
    for bad in [
        custom(1, 0.1, 30.0),
        custom(201, 0.1, 30.0),
        custom(15, 1.0, 30.0),
        custom(15, 0.1, 1.0),
        custom(15, 0.1, 101.0),
        json!({"sampleSize": 99}),
        json!({"sampleSize": 50001}),
    ] {
        let e = outcome(
            &bench.app,
            "viz.cluster",
            json!({"snapshotId": id, "options": bad}),
        )
        .await;
        assert!(e.is_err(), "{bad}");
    }
    assert_eq!(
        call(&bench.app, "viz.clusterCsv", json!({"snapshotId": id})).await,
        json!(csv)
    );
}

// spec: INTEG-186
// Links der Seite A: vier Quellen, zwei davon im selben Cluster, drei Ziele; doppelte Links und der Link auf sich selbst zählen nicht. Die
// Startseite verlinkt A, hat aber keinen Vektor: Sie fehlt im Diagramm und erscheint nur in der Zahl.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn links_connect_exactly_the_pages_of_the_diagram() {
    let (_server, _site, bench) = ready(&linked_pages()).await;
    let id = open(&bench).await;
    let (r, _) = draw(&bench, &id, json!({"k": 3})).await;
    let cluster: BTreeMap<i64, i64> = r["urlIds"]
        .as_array()
        .unwrap()
        .iter()
        .zip(r["cluster"].as_array().unwrap())
        .map(|(a, b)| (a.as_i64().unwrap(), b.as_i64().unwrap()))
        .collect();
    let a = bench.id("/schuh-a.html");
    let links = |mode: &'static str| {
        let (app, id) = (bench.app.clone(), id.clone());
        async move {
            let v = call(
                &app,
                "viz.clusterLinks",
                json!({"snapshotId": id, "urlId": a, "mode": mode}),
            )
            .await;
            let mut ids: Vec<i64> = v["urlIds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap())
                .collect();
            ids.sort_unstable();
            (ids, v["total"].as_u64().unwrap())
        }
    };
    let ids = |paths: &[&str]| {
        let mut v: Vec<i64> = paths.iter().map(|p| bench.id(p)).collect();
        v.sort_unstable();
        v
    };
    let sources = ids(&[
        "/schuh-b.html",
        "/schuh-c.html",
        "/abgaben.html",
        "/steuer.html",
    ]);
    assert_eq!(
        links("inlinks").await,
        (sources.clone(), 5),
        "dazu die Startseite außerhalb"
    );
    assert_eq!(
        links("outlinks").await,
        (ids(&["/schuh-b.html", "/steuer.html", "/lauf-3.html"]), 3)
    );
    let own: Vec<i64> = sources
        .into_iter()
        .filter(|s| cluster[s] == cluster[&a])
        .collect();
    assert_eq!(own, ids(&["/schuh-b.html", "/schuh-c.html"]));
    assert_eq!(links("inlinksWithinCluster").await.0, own);
}

// spec: INTEG-186
// spec: INTEG-188
// Segment „Blog“: nur seine Seiten, auch in der CSV. Ein anderer Embedding-Satz ändert nur das Diagramm: Punkte und Name des Satzes
// wechseln, die Satzwahl des Tabs bleibt, 0 Anfragen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segment_and_embedding_set_select_the_points() {
    let first = provider(&book(shoes())).await;
    let second = provider(&book(shoes())).await;
    let site = Site::new(&linked_pages()).await;
    let bench = start(
        &settings(|s| {
            at(s, "openai", first.base());
            s.ai_app.custom_endpoints = vec![custom("test", &second)];
        }),
        &["openai"],
    );
    let mut cfg = config(&site);
    cfg.segments.list = vec![SegmentConfig {
        name: "Blog".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "/blog/".into(),
            }],
        }],
    }];
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    // Der zweite Satz entsteht ohne die Blog-Seiten.
    bench
        .edit(|c| {
            choose(c, "custom:test", "e");
            c.embeddings.rules = vec![os_model::config::EmbeddingRule {
                mode: os_model::config::EmbeddingRuleMode::Exclude,
                regex: "/blog/".into(),
            }];
        })
        .await;
    bench.consent().await;
    bench.run().await;
    bench.edit(|c| c.embeddings.rules.clear()).await;
    let used = (first.connections(), second.connections());

    let id = open(&bench).await;
    let info = call(&bench.app, "viz.clusterInfo", json!({"snapshotId": id})).await;
    assert_eq!(info["segments"][0]["name"], "Blog");
    let sets = info["sets"].as_array().unwrap().clone();
    assert_eq!(sets.len(), 2);
    let openai_set = sets
        .iter()
        .find(|s| s["provider"] == "openai")
        .unwrap()
        .clone();
    let run = |set: Option<Value>, options: Value| {
        let (app, id) = (bench.app.clone(), id.clone());
        async move {
            let mut args = json!({"snapshotId": id, "options": options});
            if let Some(s) = set {
                args["set"] = s;
            }
            outcome(&app, "viz.cluster", args).await.unwrap();
            let r = call(&app, "viz.clusterResult", json!({"snapshotId": id})).await;
            let csv = call(&app, "viz.clusterCsv", json!({"snapshotId": id})).await;
            (r, csv.as_str().unwrap().to_string())
        }
    };
    let (r, csv) = run(None, json!({})).await;
    assert_eq!(r["set"]["provider"], "custom:test", "gewählter Satz");
    assert_eq!(assert_consistent(&r, &csv).len(), 11);
    let (r, csv) = run(Some(openai_set.clone()), json!({})).await;
    assert_eq!(r["set"]["provider"], "openai");
    assert_eq!(assert_consistent(&r, &csv).len(), 13);
    let (r, csv) = run(Some(openai_set), json!({"segment": 0})).await;
    let shown = assert_consistent(&r, &csv);
    assert_eq!(
        shown.keys().cloned().collect::<Vec<_>>(),
        [url("/blog/eins.html"), url("/blog/zwei.html")]
    );
    let selected = bench.status().await["sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["selected"] == true)
        .unwrap()["provider"]
        .clone();
    assert_eq!(selected, "custom:test", "die Wahl des Tabs bleibt");
    assert_eq!((first.connections(), second.connections()), used);
}

// spec: INTEG-186
// Kein, ein und zwei Punkte: kein Fehler, Legende und Datei stimmen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tiny_diagrams_do_not_fail() {
    for n in [1usize, 2] {
        let pages: Vec<Page> = shoe_pages().into_iter().take(n).collect();
        let (_server, _site, bench) = ready(&pages).await;
        let id = open(&bench).await;
        for options in [
            json!({}),
            json!({"projection": "tsne"}),
            json!({"clustering": "hdbscan", "minClusterSize": 2}),
        ] {
            let (r, csv) = draw(&bench, &id, options.clone()).await;
            assert_eq!(assert_consistent(&r, &csv).len(), n, "{options}");
        }
        // Segment ohne Seiten.
        let (r, csv) = draw(&bench, &id, json!({"segment": 0})).await;
        assert_eq!(assert_consistent(&r, &csv).len(), 0);
    }
}

// spec: INTEG-186
// Abbruch: Die Operation endet, ein neues Diagramm lässt sich danach rechnen, das alte bleibt bis dahin stehen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_diagram_leaves_the_last_one() {
    let pages: Vec<Page> = (0..300)
        .map(|i| {
            page(
                &format!("/v{i:03}.html"),
                &format!("LAUF{} Variante {i}", i % 6),
            )
        })
        .collect();
    let (_server, _site, bench) = ready(&pages).await;
    let id = open(&bench).await;
    let (_, before) = draw(&bench, &id, json!({"k": 6})).await;
    let op = call(
        &bench.app,
        "viz.cluster",
        json!({"snapshotId": id, "options": {"projection": "tsne", "k": 6, "seed": 9}}),
    )
    .await;
    call(&bench.app, "op.cancel", json!({"opId": op["opId"]})).await;
    let status = tokio::time::timeout(
        Duration::from_secs(30),
        bench.app.ops().wait(op["opId"].as_str().unwrap()),
    )
    .await
    .expect("Abbruch hängt")
    .unwrap();
    if status.state != os_app::dto::OpState::Done {
        let now = call(&bench.app, "viz.clusterCsv", json!({"snapshotId": id})).await;
        assert_eq!(now, json!(before));
    }
    let (r, csv) = draw(
        &bench,
        &id,
        json!({"projection": "tsne", "k": 6, "seed": 9}),
    )
    .await;
    assert_eq!(assert_consistent(&r, &csv).len(), 300);
    assert_ne!(csv, before);
}
