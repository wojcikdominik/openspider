//! Unabhängige Abnahme M4-L01, Teil 3: Ansicht, Prüfen und Export.
//!
//! Soll nur aus `docs/spec/08-ai.md` AI-092 mit AI-076 und `06-output-ops.md` OUT-003.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_e_support/mod.rs"]
mod e;
#[path = "acceptance_l01_support/mod.rs"]
mod l01;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::collections::BTreeSet;
use std::io::Read;

use l01::*;
use serde_json::{json, Value};

const TRICKY: &str = "Zelte, „Größe M“ und \"XL\"; für 2 Personen – 50 € inkl. MwSt.!";

fn text_of(word: &str) -> String {
    if word == "QA" {
        TRICKY.to_string()
    } else {
        sentence(word)
    }
}

/// Zwei Ziele, drei Quellen; Passung je Quelle 0,9 / 0,8 / 0,5.
async fn world() -> World {
    let mut pages = vec![
        doc("/ziel-a.html", "ZIELA", "Alles über das Ziel."),
        doc("/ziel-b.html", "ZIELB", "Alles über das Ziel."),
    ];
    for word in ["QA", "QB", "QC"] {
        pages.push(doc(
            &format!("/{}.html", word.to_lowercase()),
            word,
            &text_of(word),
        ));
    }
    let w = Setup::new(pages, same(&["ZIELA", "ZIELB", "QA", "QB", "QC"]), |a| {
        let (word, anchor) = (a.source(), "Zelte");
        match word.as_str() {
            "QA" => pick(&text_of(&word), anchor, 0.9),
            "QB" => pick(&text_of(&word), anchor, 0.8),
            "QC" => pick(&text_of(&word), anchor, 0.5),
            _ => json!({"sentence": "", "anchor": "", "fit": 0, "abstain": true}),
        }
    })
    .ready()
    .await;
    w.run(json!({})).await;
    w
}

// spec: AI-092
// acceptance: independent
// Export mit genau den Spalten der Spec. Jede Zeile trägt dieselben Werte wie die Ansicht, der Kontextsatz ist der Satz des
// Quelltexts samt Satzzeichen, je Ziel absteigend nach Passung × Rang.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn export_matches_the_view_and_the_page() {
    let w = world().await;
    let (header, lines) = w.export().await;
    assert_eq!(
        header,
        [
            "Source Address",
            "Target Address",
            "Anchor Text",
            "Context Sentence",
            "Semantic Similarity",
            "Fit",
            "Source Link Score",
            "Target Link Score",
            "Target Unique Inlinks",
            "Review Status",
        ]
    );
    let rows = w.rows().await;
    assert_eq!(rows.len(), 4);
    let shown: Vec<&Vec<String>> = lines
        .iter()
        .filter(|l| !l[0].ends_with("/qc.html"))
        .collect();
    assert_eq!(shown.len(), rows.len());
    for r in &rows {
        let line = shown
            .iter()
            .find(|l| r["sourceAddress"] == l[0].as_str() && r["targetAddress"] == l[1].as_str())
            .unwrap_or_else(|| panic!("{r} fehlt im Export"));
        let word = pair_of(r).0[1..3].to_uppercase();
        assert_eq!(line[3], text_of(&word));
        assert_eq!(
            (&r["sentence"], &r["anchor"]),
            (&json!(line[3]), &json!(line[2]))
        );
        for (column, key) in [
            (4, "similarity"),
            (5, "fit"),
            (6, "sourceLinkScore"),
            (7, "targetLinkScore"),
            (8, "targetUniqueInlinks"),
        ] {
            let exported: f64 = line[column].parse().unwrap();
            assert!(
                (exported - r[key].as_f64().unwrap()).abs() < 1e-3,
                "{key}: {line:?} {r}"
            );
        }
        assert_eq!(line[9], "Open");
        assert_eq!(r["targetUniqueInlinks"], 1);
    }
    for target in ["/ziel-a.html", "/ziel-b.html"] {
        let order: Vec<&str> = shown
            .iter()
            .filter(|l| l[1].ends_with(target))
            .map(|l| l[0].as_str())
            .collect();
        assert_eq!(
            order,
            ["http://e.test/qa.html", "http://e.test/qb.html"],
            "{target}"
        );
    }
}

// spec: AI-092
// spec: OUT-003
// acceptance: independent
// XLSX: Der Satz einer Seite, der wie eine Formel beginnt, steht als Text in der Zelle, nie als Formel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workbook_has_text_and_no_formulas() {
    const FORMULA: &str = "=HYPERLINK(1) ist kein Satz über Zelte.";
    let pages = vec![
        doc("/ziel.html", "ZIEL", "Alles über das Ziel."),
        doc("/a.html", "QA", FORMULA),
    ];
    let w = Setup::new(pages, same(&["ZIEL", "QA"]), |_| {
        pick(FORMULA, "=HYPERLINK(1) ist", 0.9)
    })
    .ready()
    .await;
    w.run(json!({})).await;
    assert_eq!(w.rows().await.len(), 1);
    let dir = tempfile::tempdir().unwrap();
    let r = w.bench.try_bulk(EXPORT, dir.path(), "xlsx").await.unwrap();
    let file = std::fs::File::open(r["path"].as_str().unwrap()).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut all = String::new();
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let mut xml = String::new();
        if part.read_to_string(&mut xml).is_ok() {
            all.push_str(&xml);
        }
    }
    assert!(all.contains(FORMULA), "Satz fehlt");
    assert!(
        !all.contains("<f>") && !all.contains("<f "),
        "Formel in der Datei"
    );
}

// spec: AI-092
// spec: AI-076
// acceptance: independent
// Übernehmen, Ablehnen und Zurücksetzen ändern Filter, Zähler und Export; ein weiterer Lauf lässt Entscheidungen stehen und
// fragt nicht erneut.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_moves_rows_between_filters() {
    let w = world().await;
    let rows = w.rows().await;
    let id = |i: usize| rows[i]["id"].as_i64().unwrap();
    let ids = |rows: Vec<Value>| -> BTreeSet<i64> {
        rows.iter().map(|r| r["id"].as_i64().unwrap()).collect()
    };
    assert_eq!(w.review(&[id(0), id(1)], "accept").await["changed"], 2);
    w.review(&[id(2)], "reject").await;
    let asked = w.asks().len();
    w.run(json!({})).await;
    assert_eq!(w.asks().len(), asked);
    assert_eq!(
        ids(w.filtered(json!("accepted")).await),
        BTreeSet::from([id(0), id(1)])
    );
    assert_eq!(
        ids(w.filtered(json!("rejected")).await),
        BTreeSet::from([id(2)])
    );
    assert_eq!(
        ids(w.filtered(json!("open")).await),
        BTreeSet::from([id(3)])
    );
    let counts = w.list(Value::Null, "target").await["counts"].clone();
    assert_eq!(
        (
            &counts["accepted"],
            &counts["rejected"],
            &counts["open"],
            &counts["lowFit"]
        ),
        (&json!(2), &json!(1), &json!(1), &json!(2)),
        "{counts}"
    );
    let (_, lines) = w.export().await;
    let status = |s: &str| lines.iter().filter(|l| l[9] == s).count();
    assert_eq!(
        (status("Accepted"), status("Rejected")),
        (2, 1),
        "{lines:?}"
    );
    w.review(&[id(0), id(1), id(2)], "reset").await;
    assert_eq!(w.filtered(json!("open")).await.len(), 4);
    assert_eq!(w.filtered(json!("accepted")).await.len(), 0);
    assert_eq!(w.asks().len(), asked);
}

// spec: AI-092
// acceptance: independent
// Gruppierung nach Ziel oder Quelle: gleiche Zeilen, jede Gruppe zusammenhängend.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grouping_by_target_or_source() {
    let w = world().await;
    let mut seen = Vec::new();
    for (group, key) in [("target", "targetAddress"), ("source", "sourceAddress")] {
        let list = w.list(Value::Null, group).await;
        let rows = list["rows"].as_array().unwrap();
        let mut keys: Vec<&str> = rows.iter().map(|r| r[key].as_str().unwrap()).collect();
        keys.dedup();
        assert_eq!(keys.len(), 2, "{group}: {keys:?}");
        seen.push(rows.iter().map(pair_of).collect::<BTreeSet<_>>());
    }
    assert_eq!(seen[0], seen[1]);
    assert_eq!(seen[0].len(), 4);
}
