//! Unabhängige Abnahme E01/E02, Teil 3: Tab, Filter, Übersicht, Detailansicht, Suche und Exporte nennen dieselben Seiten und Werte, mit
//! und ohne Vektoren.
//!
//! Soll nur aus `docs/spec/04-custom-integrations.md` INTEG-180 bis INTEG-185, `05-ui.md` UI-044, UI-072 und `06-output-ops.md`
//! OUT-016, OUT-025, OUT-052, OUT-069.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_e_support;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use acceptance_e_support::*;
use os_model::config::{EmbeddingPairRule, EmbeddingRule, EmbeddingRuleMode};
use p01::Server;
use serde_json::{json, Value};

async fn ready(pages: &[Page], vectors: BTreeMap<String, Vec<f64>>) -> (Server, Site, Bench) {
    let server = provider(&book(vectors)).await;
    let site = Site::new(pages).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    bench.run().await;
    (server, site, bench)
}

/// (Partner, Score) der Detailansicht in ihrer Reihenfolge und die ganze Antwort.
async fn partners(bench: &Bench, path: &str) -> (Vec<(String, f64)>, Value) {
    let d = call(
        &bench.app,
        "detail.duplicates",
        json!({"urlId": bench.id(path), "kind": "semantic", "limit": 500}),
    )
    .await;
    let list = d["partners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (text(&p["address"]), p["similarity"].as_f64().unwrap()))
        .collect();
    (list, d)
}

fn overview_count(overview: &Value, filter: &str) -> Option<u64> {
    overview["tabs"]
        .as_array()?
        .iter()
        .find(|t| t["tab"] == "Content")?["filters"]
        .as_array()?
        .iter()
        .find(|f| f["id"] == filter || f["filter"]["id"] == filter)
        .and_then(|f| {
            f["count"]
                .as_u64()
                .or_else(|| f["filter"]["count"].as_u64())
        })
}

fn rule(mode: EmbeddingRuleMode, regex: &str) -> EmbeddingRule {
    EmbeddingRule {
        mode,
        regex: regex.into(),
    }
}

/// Inhalt einer Excel-Datei: (Texte, Zahl der Formeln).
fn workbook(path: &Path) -> (String, usize) {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let (mut strings, mut formulas) = (String::new(), 0);
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut xml = String::new();
        if !name.ends_with(".xml") || f.read_to_string(&mut xml).is_err() {
            continue;
        }
        if name.starts_with("xl/worksheets/") {
            formulas += xml.matches("<f>").count() + xml.matches("<f ").count();
        }
        if name.starts_with("xl/worksheets/") || name.contains("sharedStrings") {
            strings.push_str(&xml);
        }
    }
    (strings, formulas)
}

// spec: INTEG-181
// spec: INTEG-182
// spec: INTEG-183
// spec: OUT-052
// spec: UI-044
// Laufschuhe mit 0,970 / 0,965 / 0,960 und Steuerrecht: Spalten, Filterzähler, Übersicht, Issues, Detailansicht und beide
// Bulk-Exporte stimmen überein.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_place_shows_the_same_pages_and_scores() {
    let (_server, _site, bench) = ready(&shoe_pages(), shoes()).await;
    let scores = bench.scores().await;
    let (a, b, c) = (
        url("/schuh-a.html"),
        url("/schuh-b.html"),
        url("/schuh-c.html"),
    );
    for (address, closest, score) in [(&a, &b, 0.970), (&b, &a, 0.970), (&c, &a, 0.965)] {
        let s = &scores[address];
        assert_eq!((&s.closest, s.similar), (closest, Some(2)), "{address}");
        assert!((s.score.unwrap() - score).abs() < 1e-3, "{address}: {s:?}");
    }
    // Ohne Partner über der Schwelle steht trotzdem der nächste.
    let lauf = &scores[&url("/lauf-0.html")];
    assert_eq!((lauf.similar, lauf.closest.as_str()), (Some(0), a.as_str()));
    assert!((lauf.score.unwrap() - 0.7).abs() < 1e-3);

    let low: Vec<String> = scores
        .iter()
        .filter(|(_, s)| s.relevance.is_some_and(|r| r < 0.4))
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(low, [url("/steuer.html")]);
    let overview = call(
        &bench.app,
        "sidebar.overview",
        json!({"segment": null, "compare": null}),
    )
    .await;
    let issues = call(&bench.app, "sidebar.issues", json!({})).await;
    for (filter, expected) in [(SIMILAR, vec![a.clone(), b.clone(), c.clone()]), (LOW, low)] {
        assert_eq!(bench.addresses(filter).await, expected, "{filter}");
        let n = expected.len() as u64;
        let info = bench.filter(filter).await;
        assert_eq!(
            (info["state"]["kind"].as_str(), info["count"].as_u64()),
            (Some("ready"), Some(n)),
            "{info}"
        );
        assert_eq!(
            overview_count(&overview, filter),
            Some(n),
            "Übersicht {filter}"
        );
        let issue = issues
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["filter"] == filter);
        assert_eq!(
            issue.and_then(|i| i["count"].as_u64()),
            Some(n),
            "Issue {filter}"
        );
    }

    let (header, rows) = bench.bulk("Content:Semantically Similar").await;
    assert_eq!(
        header,
        [
            "Address",
            "Closest Semantically Similar Address",
            "Semantic Similarity Score"
        ]
    );
    let mut detail = Vec::new();
    for (path, address) in [
        ("/schuh-a.html", &a),
        ("/schuh-b.html", &b),
        ("/schuh-c.html", &c),
    ] {
        let (list, d) = partners(&bench, path).await;
        assert_eq!(list.len() as u64, scores[address].similar.unwrap());
        assert_eq!(d["similarTotal"].as_u64(), Some(2));
        assert_eq!(
            (&list[0].0, shown(scores[address].score.unwrap(), list[0].1)),
            (&scores[address].closest, true)
        );
        detail.extend(list.into_iter().map(|(p, s)| (address.clone(), p, s)));
    }
    let exported: Vec<(String, String, f64)> = rows
        .iter()
        .map(|r| (r[0].clone(), r[1].clone(), r[2].parse().unwrap()))
        .collect();
    assert_eq!(exported.len(), detail.len());
    for (e, d) in exported.iter().zip(&detail) {
        assert_eq!((&e.0, &e.1), (&d.0, &d.1));
        assert!(near(e.2, d.2), "{e:?} {d:?}");
    }
    assert!(
        rows.iter()
            .all(|r| r[2].split('.').nth(1).is_some_and(|d| d.len() >= 6)),
        "ungerundet: {rows:?}"
    );
    let (header, rows) = bench.bulk("Content:Low Relevance Content").await;
    assert_eq!(header, ["Address", "Semantic Relevance Score"]);
    assert_eq!(rows.len(), 1);
    assert!(shown(
        scores[&url("/steuer.html")].relevance.unwrap(),
        rows[0][1].parse().unwrap()
    ));
}

// spec: INTEG-180
// spec: UI-072
// spec: OUT-025
// spec: OUT-052
// spec: OUT-069
// Ohne Vektoren: Filter mit Grund statt 0, Exporte nur mit Kopfzeile, Suche und Diagramm mit Hinweis. Ohne Crawl-Analyse
// `NEEDS_CRAWL_ANALYSIS`; mit ausgeschalteter Teilfunktion `FEATURE_DISABLED`; ohne die Funktion ist der Vektor-Export ausgegraut.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_vectors_every_place_says_so() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.analyse().await;
    for filter in [SIMILAR, LOW] {
        let info = bench.filter(filter).await;
        assert_ne!(info["state"]["kind"], "ready", "{info}");
        assert_eq!(info["count"].as_u64().unwrap_or(0), 0, "{info}");
        assert!(bench.addresses(filter).await.is_empty());
    }
    let scores = bench.scores().await;
    assert!(
        scores
            .values()
            .all(|s| s.score.is_none() && s.similar.is_none() && s.relevance.is_none()),
        "{scores:?}"
    );
    bench.consent().await;
    assert!(bench
        .try_search(json!({"query": "FRAGE1", "confirmed": true}))
        .await
        .is_err());
    assert!(bench.try_search(json!({"view": "nearest"})).await.is_err());
    assert_eq!(server.connections(), 0);
    let export = outcome(
        &bench.app,
        "export.sidebar",
        json!({"which": "semanticSearch", "path": bench.home.path().join("s.csv"), "format": "csv"}),
    )
    .await;
    assert!(export.is_err(), "ohne Abfrage kein Export");
    let id = call(
        &bench.app,
        "viz.open",
        json!({"kind": "contentCluster", "rootUrlId": null}),
    )
    .await["snapshotId"]
        .clone();
    assert!(
        !call(&bench.app, "viz.clusterInfo", json!({"snapshotId": id})).await["missing"].is_null()
    );

    // Vektoren da, Analyse noch nicht gelaufen: Die Datei trägt sie, aber keine Rechnung.
    let r = outcome(
        &bench.app,
        "ai.semanticRun",
        json!({"tasks": ["embedding"], "confirmed": true}),
    )
    .await
    .unwrap();
    wait_op(&bench.app, r["analysis"]["opId"].as_str().unwrap())
        .await
        .unwrap();
    bench
        .edit(|c| c.embeddings.similarity_enabled = false)
        .await;
    bench.analyse().await;
    let off = bench.filter(SIMILAR).await;
    assert_eq!(off["state"]["kind"], "needsConfig", "{off}");
    assert_eq!(bench.filter(LOW).await["count"], 1);
    assert!(
        bench.scores().await.values().all(|s| s.score.is_none()),
        "Ähnlichkeit ist ausgeschaltet"
    );

    let entry = |catalog: &Value| {
        catalog["bulk"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["items"].as_array().unwrap().clone())
            .find(|i| i["name"] == "AI:Embeddings")
            .expect("AI:Embeddings im Katalog")
    };
    assert_eq!(
        entry(&call(&bench.app, "export.catalog", Value::Null).await)["enabled"],
        true
    );
    bench.edit(|c| c.embeddings.enabled = false).await;
    let item = entry(&call(&bench.app, "export.catalog", Value::Null).await);
    assert_eq!(item["enabled"], false, "{item}");
    assert!(!item["disabledReason"].is_null());
}

// spec: INTEG-180
// spec: OUT-052
// spec: OUT-069
// Exporte ohne Vektoren nach vollständiger Crawl-Analyse.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exports_without_vectors_name_the_real_reason() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    // Die Crawl-Analyse ist vollständig gelaufen. Ein Export ist leer oder nennt den wahren Grund: Es fehlen Vektoren, nicht die Analyse.
    outcome(&bench.app, "analysis.start", json!({"steps": null}))
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "AI:Embeddings",
        "Content:Semantically Similar",
        "Content:Low Relevance Content",
    ] {
        match bench.try_bulk(name, dir.path(), "csv").await {
            Ok(r) => {
                let (header, rows) =
                    table(&std::fs::read_to_string(r["path"].as_str().unwrap()).unwrap());
                assert!(!header.is_empty() && rows.is_empty(), "{name}: {rows:?}");
            }
            Err(e) => {
                let shown = format!("{e:?}");
                assert!(
                    !shown.contains("run the crawl analysis first"),
                    "{name}: Hinweis hilft nicht: {shown}"
                );
            }
        }
    }
}

// spec: INTEG-181
// spec: UI-044
// Schwelle 0,98 → Filter leer, 0,965 → B und C mit A; ohne eine Anfrage. Der nächste Partner bleibt sichtbar. Werte außerhalb von
// 0,50–1,00 werden abgelehnt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_threshold_needs_only_the_analysis() {
    let (server, _site, bench) = ready(&shoe_pages(), shoes()).await;
    bench
        .edit(|c| c.embeddings.similarity_threshold = 0.98)
        .await;
    let stale = bench.filter(SIMILAR).await;
    assert_ne!(
        stale["state"]["kind"], "ready",
        "Ergebnis der alten Schwelle als aktuell gezeigt: {stale}"
    );
    bench.analyse().await;
    assert!(bench.addresses(SIMILAR).await.is_empty());
    assert_eq!(
        bench.scores().await[&url("/schuh-a.html")].closest,
        url("/schuh-b.html")
    );
    bench
        .edit(|c| c.embeddings.similarity_threshold = 0.965)
        .await;
    bench.analyse().await;
    let s = bench.scores().await;
    let counts: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|x| s[&url(&format!("/schuh-{x}.html"))].similar.unwrap())
        .collect();
    assert_eq!(counts, [2, 1, 1], "0,965 zählt, 0,960 nicht");
    assert_eq!(requests(&server).len(), 1);
    for bad in [0.49, 1.01] {
        assert!(
            bench
                .try_edit(|c| c.embeddings.similarity_threshold = bad)
                .await
                .is_err(),
            "{bad}"
        );
    }
    assert!(bench
        .try_edit(|c| c.embeddings.rules = vec![rule(EmbeddingRuleMode::Include, "(")])
        .await
        .is_err());
}

// spec: INTEG-184
// Regeln, nachträglich gesetzt: Ausgeschlossene Seiten haben keine Werte und erscheinen in keinem Filter, nicht in der Suche und nicht
// im Diagramm („wirkt auf INTEG-181 … INTEG-186“), obwohl ihre Vektoren noch in der Datei liegen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exclusion_added_later_works_everywhere() {
    let pages = [
        page("/blog/a.html", "SCHUHA eins"),
        page("/blog/b.html", "SCHUHB zwei"),
        page("/tag/x.html", "SCHUHC drei"),
        page("/blog/c.html", "LAUF1 vier"),
    ];
    let (server, _site, bench) = ready(&pages, shoes()).await;
    assert_eq!(bench.scores().await[&url("/blog/a.html")].similar, Some(2));
    bench
        .edit(|c| c.embeddings.rules = vec![rule(EmbeddingRuleMode::Exclude, "/tag/")])
        .await;
    bench.run().await;
    assert_eq!(requests(&server).len(), 1);
    let s = bench.scores().await;
    let tag = &s[&url("/tag/x.html")];
    assert_eq!(
        (tag.score, tag.relevance, tag.closest.as_str()),
        (None, None, "")
    );
    assert_eq!(s[&url("/blog/a.html")].similar, Some(1));
    assert_eq!(
        bench.addresses(SIMILAR).await,
        [url("/blog/a.html"), url("/blog/b.html")]
    );

    let id = call(
        &bench.app,
        "viz.open",
        json!({"kind": "contentCluster", "rootUrlId": null}),
    )
    .await["snapshotId"]
        .clone();
    outcome(&bench.app, "viz.cluster", json!({"snapshotId": id}))
        .await
        .unwrap();
    let r = call(&bench.app, "viz.clusterResult", json!({"snapshotId": id})).await;
    assert_eq!(
        r["addresses"],
        json!([
            url("/blog/a.html"),
            url("/blog/b.html"),
            url("/blog/c.html")
        ])
    );

    let nearest = hits(&bench.try_search(json!({"view": "nearest"})).await.unwrap());
    assert!(
        nearest.iter().all(|h| !h.0.contains("/tag/")),
        "Zentroid: {nearest:?}"
    );
    let found = bench.search("FRAGE1", Some(0.0)).await;
    assert!(
        found.iter().all(|h| !h.0.contains("/tag/")),
        "Suche: {found:?}"
    );
}

// spec: INTEG-184
// Paarregel `/alt/` → `/neu/`: nur gerichtete Paare; `/neu/` ist keine Quelle. Die Relevanz ändert sich nicht. „Nur innerhalb gleicher
// Regel“: Blog nie mit Shop.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pair_rules_and_groups_limit_the_partners() {
    let pages = [
        page("/alt/a.html", "SCHUHA eins"),
        page("/alt/b.html", "SCHUHB zwei"),
        page("/neu/c.html", "SCHUHC drei"),
        page("/neu/d.html", "LAUF1 vier"),
    ];
    let (_server, _site, bench) = ready(&pages, shoes()).await;
    let before = bench.scores().await;
    bench
        .edit(|c| {
            c.embeddings.pair_rules = vec![EmbeddingPairRule {
                source_regex: "^.*/alt/".into(),
                target_regex: "^.*/neu/".into(),
            }]
        })
        .await;
    bench.analyse().await;
    let s = bench.scores().await;
    for path in ["/alt/a.html", "/alt/b.html"] {
        assert_eq!(
            (s[&url(path)].closest.clone(), s[&url(path)].similar),
            (url("/neu/c.html"), Some(1)),
            "{path}"
        );
    }
    assert_eq!(
        (
            s[&url("/neu/c.html")].closest.as_str(),
            s[&url("/neu/c.html")].similar
        ),
        ("", Some(0))
    );
    assert!(before.iter().all(|(k, b)| b.relevance == s[k].relevance));
    let (_, rows) = bench.bulk("Content:Semantically Similar").await;
    let pairs: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r[0].as_str(), r[1].as_str()))
        .collect();
    let (a, b, c) = (url("/alt/a.html"), url("/alt/b.html"), url("/neu/c.html"));
    assert_eq!(pairs, [(a.as_str(), c.as_str()), (b.as_str(), c.as_str())]);

    bench
        .edit(|c| {
            c.embeddings.pair_rules.clear();
            c.embeddings.rules = vec![
                rule(EmbeddingRuleMode::Include, "/alt/"),
                rule(EmbeddingRuleMode::Include, "/neu/"),
            ];
            c.embeddings.compare_within_rule = true;
        })
        .await;
    bench.analyse().await;
    let s = bench.scores().await;
    assert_eq!(s[&a].closest, b);
    assert_eq!(
        (s[&c].closest.clone(), s[&c].similar),
        (url("/neu/d.html"), Some(0))
    );
}

// spec: INTEG-185
// spec: UI-072
// spec: OUT-025
// Suche: eine Anfrage, absteigend, Mindestscore 0,5 als Vorgabe und einschließlich, 0,0 zeigt alle Seiten mit Vektor, auch mit
// negativem Wert. „Zentroid“ sortiert nach `Semantic Relevance Score` und sendet nichts. Der Export hat dieselben Zeilen und Werte.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_search_lists_and_exports_the_same_hits() {
    let mut vectors = shoes();
    let mut against = vec![0.0; DIM];
    against[0] = -1.0;
    vectors.insert("GEGEN".into(), against);
    let mut pages = shoe_pages();
    pages.push(page("/gegen.html", "GEGEN Das Gegenteil"));
    let (server, _site, bench) = ready(&pages, vectors).await;
    assert_eq!(bench.status().await["minScore"], 0.5);
    let n = requests(&server).len();
    let found = bench.search("FRAGE1 Laufschuhe für Marathon", None).await;
    assert_eq!(requests(&server).len(), n + 1);
    assert!(
        found[..3].iter().all(|h| h.0.contains("/schuh-")),
        "{found:?}"
    );
    assert!(found.windows(2).all(|w| w[0].1 >= w[1].1) && found.iter().all(|h| h.1 >= 0.5));

    // FRAGE2 hat zu A genau 0,5 und zu B 0,485.
    let found = bench.search("FRAGE2", Some(0.5)).await;
    assert_eq!(
        found.iter().map(|h| h.0.clone()).collect::<Vec<_>>(),
        [url("/schuh-a.html")]
    );
    let all = bench.search("FRAGE2", Some(0.0)).await;
    assert_eq!(all.len(), 11, "alle Seiten mit Vektor");
    assert!(near(all.last().unwrap().1, -0.5), "{all:?}");
    for bad in [-0.1, 1.1] {
        assert!(bench
            .try_search(json!({"query": "x", "minScore": bad, "confirmed": true}))
            .await
            .is_err());
    }

    let dir = tempfile::tempdir().unwrap();
    let export = |name: &str, format: &str| {
        let path = dir.path().join(name);
        let args = json!({"which": "semanticSearch", "path": path, "format": format});
        let app = bench.app.clone();
        async move {
            outcome(&app, "export.sidebar", args)
                .await
                .unwrap_or_else(|e| panic!("export.sidebar: {e:?}"));
            path
        }
    };
    let (header, rows) = table(&std::fs::read_to_string(export("a.csv", "csv").await).unwrap());
    assert_eq!(
        header,
        ["Query", "Rank", "Address", "Score", "Embedding Model"]
    );
    assert_eq!(rows.len(), all.len());
    for (i, (row, hit)) in rows.iter().zip(&all).enumerate() {
        assert_eq!(
            (&row[0][..], row[1].clone(), &row[2]),
            ("FRAGE2", (i + 1).to_string(), &hit.0)
        );
        assert!(near(row[3].parse().unwrap(), hit.1), "{row:?}");
        assert!(row[4].contains("text-embedding-3-small"));
    }

    let before = requests(&server).len();
    let scores = bench.scores().await;
    for (view, first) in [("nearest", None), ("farthest", Some("/gegen.html"))] {
        let found = hits(&bench.try_search(json!({"view": view})).await.unwrap());
        assert_eq!(found.len(), 11, "{view}");
        let ordered = |w: &[(String, f64)]| {
            if view == "nearest" {
                w[0].1 >= w[1].1
            } else {
                w[0].1 <= w[1].1
            }
        };
        assert!(found.windows(2).all(ordered), "{view}: {found:?}");
        for (address, score) in &found {
            assert!(
                shown(scores[address].relevance.unwrap(), *score),
                "{address}"
            );
        }
        if let Some(path) = first {
            assert_eq!(found[0].0, url(path));
        }
        let (header, rows) = table(&std::fs::read_to_string(export("z.csv", "csv").await).unwrap());
        assert_eq!(header, ["Address", "Semantic Relevance Score"]);
        assert_eq!(
            rows.iter().map(|r| &r[0]).collect::<Vec<_>>(),
            found.iter().map(|h| &h.0).collect::<Vec<_>>()
        );
    }
    assert_eq!(requests(&server).len(), before, "Zentroid ohne Anfrage");
}

// spec: OUT-016
// spec: OUT-025
// spec: OUT-069
// Formeln: Eine Suchanfrage mit `=`, `+`, `-`, `@` am Anfang ist in der CSV maskiert, in der XLSX unverändert Text und nie eine Formel.
// Adressen mit Komma, Anführungszeichen und Formelzeichen in der Query kommen unverändert zurück.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn formulas_stay_text_in_every_export() {
    let path = "/f.html";
    let mut pages = shoe_pages();
    pages.push(page(path, "SCHUHA =1+1 Formel").title("=HYPERLINK(1)"));
    let (_server, _site, bench) = ready(&pages, shoes()).await;
    let dir = tempfile::tempdir().unwrap();
    for query in [
        "=HYPERLINK(\"http://boese.test\";\"FRAGE1\")",
        "+FRAGE1",
        "-FRAGE1",
        "@FRAGE1",
    ] {
        assert!(!bench.search(query, None).await.is_empty(), "{query}");
        for format in ["csv", "xlsx"] {
            let file = dir.path().join(format!("s.{format}"));
            outcome(
                &bench.app,
                "export.sidebar",
                json!({"which": "semanticSearch", "path": file, "format": format}),
            )
            .await
            .unwrap();
            if format == "csv" {
                let (_, rows) = table(&std::fs::read_to_string(&file).unwrap());
                assert_eq!(rows[0][0], format!("'{query}"));
                assert!(rows[0][2].starts_with("http"), "{rows:?}");
            } else {
                let (strings, formulas) = workbook(&file);
                assert_eq!(formulas, 0, "{query}");
                assert!(
                    strings.contains("FRAGE1")
                        && !strings.contains("&apos;=")
                        && !strings.contains(">'"),
                    "{query}: {strings}"
                );
            }
        }
    }
    let r = bench
        .try_bulk("AI:Embeddings", dir.path(), "xlsx")
        .await
        .unwrap();
    let (strings, formulas) = workbook(Path::new(r["path"].as_str().unwrap()));
    assert_eq!(formulas, 0);
    assert!(strings.contains(&url(path)));
}

// spec: OUT-069
// spec: INTEG-187
// Vektor-Export: Spalten, eine Zeile je Seite mit Vektor, Dimension = Länge, JSON ohne Leerzeichen, bitgleich wieder einlesbar. Passt ein
// Vektor nicht in eine Excel-Zelle, entsteht keine Datei, die Meldung nennt CSV.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_vector_export_reads_back_bit_for_bit() {
    let mut vectors = shoes();
    // Krumme Werte und sehr kleine Beträge.
    vectors.insert(
        "SCHUHA".into(),
        (0..DIM)
            .map(|i| ((i as f64 + 1.0) * 0.377).sin() * 10f64.powi(-(i as i32)))
            .collect(),
    );
    let (_server, _site, bench) = ready(&shoe_pages(), vectors).await;
    let (header, rows) = bench.bulk("AI:Embeddings").await;
    assert_eq!(
        header,
        [
            "Address",
            "Prompt",
            "Embedding Model",
            "Dimensions",
            "Embedding"
        ]
    );
    assert_eq!(rows.len(), 10);
    let source = bench.sets()[0].0.clone();
    let file = bench.file();
    for row in &rows {
        let id = bench.id(row[0].strip_prefix(HOST).unwrap());
        let stored = os_store::ai::prompt_results::vector(file.conn(), &source, id)
            .unwrap()
            .unwrap();
        assert!(!row[4].contains(' '), "{}", row[4]);
        let read: Vec<f32> = serde_json::from_str(&row[4]).unwrap();
        assert_eq!(row[3], read.len().to_string());
        assert_eq!(row[2], "text-embedding-3-small");
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&read), bits(&stored), "{}", row[0]);
    }

    let wide = Server::start(|seen, _| {
        let n = inputs(seen).len();
        let v: Vec<f64> = (0..4_096).map(|i| f64::from(i + 1).sqrt().sin()).collect();
        p01::Reply::json(200, json!({"data": (0..n).map(|i| json!({"index": i, "embedding": v})).collect::<Vec<_>>(), "usage": {"prompt_tokens": 1}}))
    })
    .await;
    let site = Site::new(&[page("/a.html", "eins"), page("/b.html", "zwei")]).await;
    let bench = start(&openai(&wide), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    bench.run().await;
    let dir = tempfile::tempdir().unwrap();
    let e = bench
        .try_bulk("AI:Embeddings", dir.path(), "xlsx")
        .await
        .unwrap_err();
    assert!(format!("{e:?}").contains("CSV"), "{e:?}");
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "keine halbe Datei"
    );
    let (_, rows) = bench.bulk("AI:Embeddings").await;
    assert_eq!(
        serde_json::from_str::<Vec<f32>>(&rows[1][4]).unwrap().len(),
        4_096
    );
}

// spec: INTEG-183
// spec: INTEG-181
// spec: OUT-052
// 151 bzw. 101 gleiche Vektoren mit verschiedenen Texten: `No. Semantically Similar` nennt alle, Detailansicht und Export zeigen die 100
// ähnlichsten; die volle Zahl steht daneben. Bei genau 100 Partnern kein Hinweis.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn more_than_100_partners_are_capped_but_counted() {
    for n in [151usize, 101] {
        let pages: Vec<Page> = (0..n)
            .map(|i| page(&format!("/g{i:03}.html"), &format!("SCHUHA Variante {i}")))
            .collect();
        let (_server, _site, bench) = ready(&pages, shoes()).await;
        let partners_all = (n - 1) as u64;
        assert_eq!(
            bench.scores().await[&url("/g050.html")].similar,
            Some(partners_all)
        );
        assert_eq!(bench.filter(SIMILAR).await["count"], n);
        let (list, d) = partners(&bench, "/g050.html").await;
        assert_eq!(
            (list.len(), d["total"].as_u64(), d["similarTotal"].as_u64()),
            (100, Some(100), Some(partners_all))
        );
        let mut sorted: Vec<&String> = list.iter().map(|p| &p.0).collect();
        assert_eq!(list[0].0, url("/g000.html"));
        sorted.sort();
        assert_eq!(
            sorted,
            list.iter().map(|p| &p.0).collect::<Vec<_>>(),
            "Gleichstand nach Adresse"
        );
        let (_, rows) = bench.bulk("Content:Semantically Similar").await;
        assert_eq!(
            rows.iter().filter(|r| r[0] == url("/g050.html")).count(),
            100
        );
        assert_eq!(rows.len(), 100 * n);
    }
}
