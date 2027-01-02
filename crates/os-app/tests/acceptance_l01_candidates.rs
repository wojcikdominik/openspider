//! Unabhängige Abnahme M4-L01, Teil 1: Ziele, Kandidaten und Regeln.
//!
//! Soll nur aus `docs/spec/08-ai.md` AI-090 und AI-093, dazu `03-tabs-technical.md` TECH-138 und TECH-145.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_e_support/mod.rs"]
mod e;
#[path = "acceptance_l01_support/mod.rs"]
mod l01;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::collections::{BTreeMap, BTreeSet};

use l01::*;
use serde_json::{json, Value};

fn route(path: &str, status: u16, location: Option<&str>) -> String {
    let location = location.map_or(String::new(), |l| format!("location = \"{l}\"\n"));
    format!("[[route]]\nhost = \"e.test\"\npath = \"{path}\"\nstatus = {status}\n{location}\n")
}

fn set(pairs: &[(&str, &str)]) -> BTreeSet<Pair> {
    pairs.iter().map(|(a, b)| pair(a, b)).collect()
}

fn targets(w: &World) -> BTreeSet<String> {
    w.asked().into_iter().map(|p| p.1).collect()
}

fn with_head(mut p: e::Page, head: &str) -> e::Page {
    p.head.push_str(head);
    p
}

// spec: AI-090
// acceptance: independent
// Eine Quelle, die das Ziel schon verlinkt, ist nie Kandidat: direkt, mit nofollow, über eine 301-URL, über eine Kette
// von Weiterleitungen oder über eine Seite, deren Canonical das Ziel ist. Ebenso wenig nicht indexierbare Quellen, Quellen
// ohne Status 200 und das Ziel selbst.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn linked_and_unusable_sources_are_no_candidates() {
    const WORDS: &[&str] = &[
        "ZIEL", "DIREKT", "NOFOLLOW", "ALT", "KETTE", "VARIANTE", "UEBERVAR", "NOINDEX", "KANON",
        "FEHLER", "FREI",
    ];
    let canonical = |to: &str| format!("<link rel=\"canonical\" href=\"{}\">", e::url(to));
    let pages = vec![
        doc("/ziel.html", "ZIEL", "Alles über Zelte."),
        source("/direkt.html", "DIREKT").links(&["/ziel.html"]),
        doc(
            "/nofollow.html",
            "NOFOLLOW",
            &format!(
                "{} <a rel=\"nofollow\" href=\"/ziel.html\">Hierhin</a>",
                sentence("NOFOLLOW")
            ),
        ),
        source("/quelle-alt.html", "ALT").links(&["/alt.html"]),
        source("/quelle-kette.html", "KETTE").links(&["/alt2.html"]),
        with_head(
            source("/variante.html", "VARIANTE"),
            &canonical("/ziel.html"),
        ),
        source("/quelle-variante.html", "UEBERVAR").links(&["/variante.html"]),
        with_head(
            source("/noindex.html", "NOINDEX"),
            "<meta name=\"robots\" content=\"noindex\">",
        ),
        with_head(source("/kanon.html", "KANON"), &canonical("/frei.html")),
        source("/fehler.html", "FEHLER"),
        source("/frei.html", "FREI"),
    ];
    let mut setup = Setup::new(pages, same(WORDS), |a| good(a, 0.9));
    setup.scenario = [
        route("/alt.html", 301, Some("/ziel.html")),
        route("/alt2.html", 302, Some("/alt.html")),
        route("/fehler.html", 404, None),
    ]
    .concat();
    let w = setup.ready().await;
    let r = w.run(json!({"candidates": 50, "maxPerTarget": 50})).await;
    assert_eq!(w.asked(), set(&[("FREI", "ZIEL")]));
    assert_eq!(r["pairs"], 1, "{r}");
    assert_eq!(w.count("SELECT COUNT(*) FROM ai_link_suggestions"), 1);
    assert_eq!(w.pairs().await, set(&[("/frei.html", "/ziel.html")]));
}

// spec: AI-090
// spec: AI-092
// acceptance: independent
// Rang = Ähnlichkeit × (0,5 + 0,5 × normierter Link Score der Quelle), Reihenfolge nach Passung × Rang. Bei gleicher
// Ähnlichkeit steht die Quelle mit höherem Link Score vorn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn order_follows_similarity_link_score_and_fit() {
    let mut pages = vec![
        doc("/ziel.html", "ZIEL", "Alles über Zelte."),
        source("/stark.html", "STARK"),
        source("/nah.html", "NAH"),
        source("/gleich-a.html", "GLEICHA"),
        source("/gleich-b.html", "GLEICHB"),
        source("/schwach.html", "SCHWACH"),
    ];
    for i in 0..8 {
        pages.push(
            doc(
                &format!("/fuell-{i}.html"),
                &format!("FUELL{i}"),
                "Etwas anderes.",
            )
            .links(&["/stark.html", "/gleich-b.html"]),
        );
    }
    let vectors = BTreeMap::from([
        ("ZIEL".to_string(), at_cos(1.0, 1)),
        ("STARK".to_string(), at_cos(0.8, 2)),
        ("NAH".to_string(), at_cos(0.9, 3)),
        ("GLEICHA".to_string(), at_cos(0.85, 4)),
        ("GLEICHB".to_string(), at_cos(0.85, 4)),
        ("SCHWACH".to_string(), at_cos(0.99, 5)),
    ]);
    let w = Setup::new(pages, vectors, |a| {
        good(a, if a.from("SCHWACH") { 0.65 } else { 0.9 })
    })
    .ready()
    .await;
    w.run(json!({})).await;
    let rows = w.rows().await;
    let names: Vec<String> = rows.iter().map(|r| pair_of(r).0).collect();
    let row = |path: &str| &rows[names.iter().position(|n| n == path).unwrap()];
    let score = |path: &str| row(path)["sourceLinkScore"].as_f64().unwrap();
    // Voraussetzungen des Aufbaus.
    assert!(
        score("/stark.html") > 30.0 && score("/nah.html") < 20.0,
        "{rows:?}"
    );
    assert!(
        score("/gleich-b.html") > score("/gleich-a.html"),
        "{rows:?}"
    );
    assert!((row("/stark.html")["similarity"].as_f64().unwrap() - 0.8).abs() < 1e-4);
    assert!((row("/nah.html")["similarity"].as_f64().unwrap() - 0.9).abs() < 1e-4);
    let weight = |r: &Value| {
        let n = |k: &str| r[k].as_f64().unwrap();
        n("fit") * n("similarity") * (0.5 + 0.5 * n("sourceLinkScore") / 100.0)
    };
    let mut expected = rows.clone();
    expected.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    let expected: Vec<String> = expected.iter().map(|r| pair_of(r).0).collect();
    assert_eq!(names, expected);
    let at = |path: &str| names.iter().position(|n| n == path).unwrap();
    assert!(at("/stark.html") < at("/nah.html"), "{names:?}");
    assert!(at("/gleich-b.html") < at("/gleich-a.html"), "{names:?}");
    assert_eq!(names.last().unwrap(), "/schwach.html");
}

// spec: AI-090
// acceptance: independent
// Je Ziel höchstens k Kandidaten, die ähnlichsten zuerst; unter der Mindestähnlichkeit (Standard 0,6) keiner.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn top_k_and_minimum_similarity() {
    let words = ["Q95", "Q90", "Q61", "Q59"];
    let mut pages = vec![doc("/ziel.html", "ZIEL", "Alles über Zelte.")];
    let mut vectors = BTreeMap::from([("ZIEL".to_string(), at_cos(1.0, 1))]);
    for (i, word) in words.iter().enumerate() {
        pages.push(source(&format!("/quelle-{i}.html"), word));
        let cos = word[1..].parse::<f64>().unwrap() / 100.0;
        vectors.insert(word.to_string(), at_cos(cos, i + 1));
    }
    let w = Setup::new(pages, vectors, |a| good(a, 0.9)).ready().await;
    w.run(json!({"candidates": 2})).await;
    assert_eq!(w.asked(), set(&[("Q95", "ZIEL"), ("Q90", "ZIEL")]));
    w.run(json!({})).await;
    assert_eq!(
        w.asked(),
        set(&[("Q95", "ZIEL"), ("Q90", "ZIEL"), ("Q61", "ZIEL")])
    );
    w.run(json!({"minSimilarity": 0.5})).await;
    assert_eq!(w.asked().len(), 4);
}

// spec: AI-090
// acceptance: independent
// Kandidaten entstehen nur aus gespeicherten Vektoren und dem Linkgraphen: Der Voranschlag sendet nichts; der Lauf sendet
// je Paar eine Anfrage an das Modell, keine Embeddings und nichts an die Website.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn candidates_need_no_request() {
    let pages = vec![
        doc("/ziel.html", "ZIEL", "Alles über Zelte."),
        source("/a.html", "QA"),
        source("/b.html", "QB"),
    ];
    let w = Setup::new(pages, same(&["ZIEL", "QA", "QB"]), |a| good(a, 0.9))
        .ready()
        .await;
    let (provider, website) = (w.server.connections(), w.site.site.total_requests());
    e::call(&w.bench.app, "ai.linksPlan", json!({"segment": "Ziele"})).await;
    e::call(
        &w.bench.app,
        "ai.costEstimate",
        json!({"tasks": ["link-anchor"], "sample": null, "budgetMicroUsd": null}),
    )
    .await;
    assert_eq!(w.server.connections(), provider, "Voranschlag");
    let embeddings = e::requests(&w.server).len();
    let r = w.run(json!({})).await;
    assert_eq!((&r["pairs"], &r["requests"]), (&json!(2), &json!(2)), "{r}");
    assert_eq!(w.asks().len(), 2);
    assert_eq!(e::requests(&w.server).len(), embeddings);
    assert_eq!(w.site.site.total_requests(), website);
}

// spec: AI-090
// acceptance: independent
// Ohne Embeddings wird die Funktion nicht angeboten; ein Lauf endet mit einem Fehler und sendet nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn not_offered_without_embeddings() {
    let pages = vec![
        doc("/ziel.html", "ZIEL", "Alles über Zelte."),
        source("/a.html", "QA"),
    ];
    let mut setup = Setup::new(pages, BTreeMap::new(), |a| good(a, 0.9));
    setup.embeddings = false;
    let w = setup.ready().await;
    let list = w.list(Value::Null, "target").await;
    assert_eq!(list["available"], false, "{list}");
    assert!(w.try_run(json!({})).await.is_err());
    assert_eq!(w.server.connections(), 0);
}

/// Sechs Seiten verlinken `/beliebt.html`; alle Seiten haben denselben Vektor.
fn popular() -> (Vec<e::Page>, Vec<&'static str>) {
    let words = vec!["W0", "W1", "W2", "W3", "W4", "W5"];
    let mut pages = vec![source("/beliebt.html", "BELIEBT")];
    for (i, word) in words.iter().enumerate() {
        pages.push(source(&format!("/seite-{i}.html"), word).links(&["/beliebt.html"]));
    }
    (pages, words)
}

// spec: AI-090
// spec: TECH-145
// acceptance: independent
// Automatische Ziele: jedes der Merkmale „wenige eindeutige Inlinks“ und „niedriger Link Score“ wählt für sich allein die
// schwachen Seiten und nie die oft verlinkte. Diese darf aber Quelle sein.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn weak_pages_become_targets() {
    for (score, inlinks) in [(0, 3), (20, 0)] {
        let (pages, words) = popular();
        let mut all = words.clone();
        all.push("BELIEBT");
        let w = Setup::new(pages, same(&all), |a| good(a, 0.9))
            .ready()
            .await;
        w.run(json!({"segment": null, "maxLinkScore": score, "maxInlinks": inlinks, "orphans": false}))
            .await;
        let expected: BTreeSet<String> = words.iter().map(|w| w.to_string()).collect();
        assert_eq!(
            targets(&w),
            expected,
            "Link Score ≤ {score}, Inlinks ≤ {inlinks}"
        );
        assert!(w.asked().contains(&pair("BELIEBT", "W0")));
    }
}

// spec: AI-090
// acceptance: independent
// Eine nur aus der Sitemap bekannte Seite ist Ziel, wenn sonst kein Merkmal greift.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn orphans_from_sitemaps_become_targets() {
    let (pages, mut words) = popular();
    words.extend(["BELIEBT", "VERWAIST"]);
    let mut setup = Setup::new(pages, same(&words), |a| good(a, 0.9));
    setup.orphans = vec![source("/verwaist.html", "VERWAIST")];
    let w = setup.ready().await;
    w.run(json!({"segment": null, "maxLinkScore": 0, "maxInlinks": 0, "orphans": true}))
        .await;
    assert_eq!(targets(&w), BTreeSet::from(["VERWAIST".to_string()]));
}

fn per<'a>(rows: &'a [Value], key: &str) -> BTreeMap<&'a str, usize> {
    let mut out = BTreeMap::new();
    for r in rows {
        *out.entry(r[key].as_str().unwrap()).or_default() += 1;
    }
    out
}

// spec: AI-093
// spec: AI-092
// acceptance: independent
// Höchstens 5 Vorschläge je Ziel, und zwar die besten; eine andere Zahl gilt sofort und ohne Anfrage.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn at_most_five_per_target() {
    let words: Vec<String> = (0..7).map(|i| format!("Q{i}")).collect();
    let mut all: Vec<&str> = words.iter().map(String::as_str).collect();
    let mut pages = vec![doc("/ziel.html", "ZIEL", "Alles über Zelte.")];
    for (i, word) in words.iter().enumerate() {
        pages.push(source(&format!("/quelle-{i}.html"), word));
    }
    all.push("ZIEL");
    // Q6 hat die höchste Passung.
    let w = Setup::new(pages, same(&all), |a| {
        let i: f64 = a.source()[1..].parse().unwrap();
        good(a, 0.65 + i * 0.05)
    })
    .ready()
    .await;
    w.run(json!({})).await;
    let names = |rows: Vec<Value>| rows.iter().map(|r| pair_of(r).0).collect::<Vec<_>>();
    let best = |n: usize| {
        (0..7)
            .rev()
            .take(n)
            .map(|i| format!("/quelle-{i}.html"))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(w.rows().await), best(5));
    let asked = w.asks().len();
    w.limits(0.6, 2, 3).await;
    assert_eq!(names(w.rows().await), best(2));
    w.limits(0.6, 7, 3).await;
    assert_eq!(names(w.rows().await), best(7));
    assert_eq!(w.asks().len(), asked);
}

// spec: AI-093
// acceptance: independent
// Je Quelle höchstens 3 übernehmbare Vorschläge über alle Ziele, auch wenn alle gespeicherten auf einmal übernommen
// werden sollen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn at_most_three_per_source() {
    let mut words = Vec::new();
    let mut pages = Vec::new();
    for i in 0..5 {
        words.push(format!("ZIEL{i}"));
        pages.push(doc(
            &format!("/ziel-{i}.html"),
            &words[i],
            "Alles über Zelte.",
        ));
    }
    for i in 0..2 {
        words.push(format!("Q{i}"));
        pages.push(source(&format!("/quelle-{i}.html"), &format!("Q{i}")));
    }
    let all: Vec<&str> = words.iter().map(String::as_str).collect();
    let w = Setup::new(pages, same(&all), |a| {
        if !a.source().starts_with('Q') {
            return json!({"sentence": "", "anchor": "", "fit": 0, "abstain": true});
        }
        let i: f64 = a.target()[4..].parse().unwrap();
        good(a, 0.7 + i * 0.05)
    })
    .ready()
    .await;
    w.run(json!({})).await;
    let rows = w.rows().await;
    let expected = BTreeMap::from([
        ("http://e.test/quelle-0.html", 3),
        ("http://e.test/quelle-1.html", 3),
    ]);
    assert_eq!(per(&rows, "sourceAddress"), expected);
    // Die besten drei: Ziele 4, 3 und 2.
    let to: BTreeSet<String> = rows.iter().map(|r| pair_of(r).1).collect();
    assert_eq!(
        to,
        BTreeSet::from(["/ziel-2.html", "/ziel-3.html", "/ziel-4.html"].map(String::from))
    );
    let ids: Vec<i64> = {
        let f = w.bench.file();
        let mut q = f
            .conn()
            .prepare("SELECT id FROM ai_link_suggestions")
            .unwrap();
        let ids = q.query_map([], |r| r.get(0)).unwrap();
        ids.collect::<Result<_, _>>().unwrap()
    };
    w.review(&ids, "accept").await;
    let accepted = w.filtered(json!("accepted")).await;
    assert!(!accepted.is_empty());
    assert!(
        per(&accepted, "sourceAddress").values().all(|n| *n <= 3),
        "{accepted:?}"
    );
}

/// Je zwei Seiten in `/blog/` und `/shop/`, eine ohne Segment.
async fn blog_and_shop() -> World {
    let pages = vec![
        source("/blog/a.html", "BLOGA"),
        source("/blog/b.html", "BLOGB"),
        source("/shop/a.html", "SHOPA"),
        source("/shop/b.html", "SHOPB"),
        source("/frei.html", "FREI"),
    ];
    let words = ["BLOGA", "BLOGB", "SHOPA", "SHOPB", "FREI"];
    Setup::new(pages, same(&words), |a| good(a, 0.9))
        .config(|c| {
            c.segments.list = vec![segment("Blog", "/blog/"), segment("Shop", "/shop/")];
        })
        .ready()
        .await
}

// spec: AI-093
// acceptance: independent
// „Nur innerhalb desselben Segments“: kein Vorschlag von `/blog/` nach `/shop/` oder zurück, und keiner für Seiten ohne Segment.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_segment_only() {
    let w = blog_and_shop().await;
    w.run(json!({"segment": null, "segmentRule": {"kind": "same"}}))
        .await;
    let expected = set(&[
        ("BLOGA", "BLOGB"),
        ("BLOGB", "BLOGA"),
        ("SHOPA", "SHOPB"),
        ("SHOPB", "SHOPA"),
    ]);
    assert_eq!(w.asked(), expected);
    assert_eq!(w.rows().await.len(), 4);
}

// spec: AI-093
// acceptance: independent
// Erlaubte Segmentpaare gelten von Quelle nach Ziel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allowed_segment_pairs() {
    let w = blog_and_shop().await;
    let rule = json!({"kind": "pairs", "pairs": [{"from": "Blog", "to": "Shop"}]});
    w.run(json!({"segment": null, "segmentRule": rule})).await;
    let expected = set(&[
        ("BLOGA", "SHOPA"),
        ("BLOGA", "SHOPB"),
        ("BLOGB", "SHOPA"),
        ("BLOGB", "SHOPB"),
    ]);
    assert_eq!(w.asked(), expected);
}

// spec: AI-093
// spec: TECH-138
// acceptance: independent
// Schwelle 5: Eine Quelle mit genau 5 verfolgten internen Links (nicht eindeutig gezählt) fällt weg, eine mit 4 bleibt, auch
// mit weiteren nofollow-Links.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sources_with_too_many_links_are_left_out() {
    let nofollow = "<a rel=\"nofollow\" href=\"/fuell.html\">Mehr dazu</a> ".repeat(3);
    let pages = vec![
        doc("/ziel.html", "ZIEL", "Alles über Zelte."),
        doc("/fuell.html", "FUELL", "Etwas anderes."),
        source("/fuenf.html", "FUENF").links(&["/fuell.html"; 5]),
        source("/vier.html", "VIER").links(&["/fuell.html"; 4]),
        doc(
            "/nofollow.html",
            "NOFOLLOW",
            &format!("{} {nofollow}", sentence("NOFOLLOW")),
        )
        .links(&["/fuell.html"; 4]),
    ];
    let w = Setup::new(pages, same(&["ZIEL", "FUENF", "VIER", "NOFOLLOW"]), |a| {
        good(a, 0.9)
    })
    .config(|c| c.links.high_internal_outlinks = 5)
    .ready()
    .await;
    w.run(json!({})).await;
    assert_eq!(w.asked(), set(&[("VIER", "ZIEL"), ("NOFOLLOW", "ZIEL")]));
}

// spec: AI-093
// acceptance: independent
// Ausschluss per Regex für Quellen und Ziele; ein ungültiger Ausdruck wird abgelehnt, ohne etwas zu senden.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn excluded_addresses() {
    let pages = vec![
        doc("/ziel-a.html", "ZIELA", "Alles über Zelte."),
        doc("/ziel-b.html", "ZIELB", "Alles über Zelte."),
        source("/intern/a.html", "INTERN"),
        source("/offen.html", "OFFEN"),
    ];
    let w = Setup::new(pages, same(&["ZIELA", "ZIELB", "INTERN", "OFFEN"]), |a| {
        if a.source() == "OFFEN" {
            good(a, 0.9)
        } else {
            json!({"sentence": "", "anchor": "", "fit": 0, "abstain": true})
        }
    })
    .ready()
    .await;
    assert!(w.try_run(json!({"exclude": ["("]})).await.is_err());
    assert_eq!(w.asks().len(), 0);
    w.run(json!({"exclude": ["/intern/", "ziel-b\\.html$"]}))
        .await;
    assert_eq!(w.asked(), set(&[("OFFEN", "ZIELA")]));
}
