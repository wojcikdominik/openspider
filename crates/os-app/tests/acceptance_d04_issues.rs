//! Unabhängige Abnahme M4-D04 (os-app): Issues und Segmente aus Antworten in der Seitenleiste – 08 AI-040, AI-041, 05
//! UI-062/UI-064, 01 CRAWL-134. Echter Crawl der Fixture-Site `tests/fixtures/ai/site/`, KI-Lauf gegen den ai-mock.
//!
//! Sollwerte aus den Mock-Antworten (`mock-answers.d/d03.json`) und den Schwellwerten aus AI-037: Soft 404 auf `/gone` und
//! `/placeholder`, unpassender Title auf `/wrong-title`, unpassende Meta Description auf `/wrong-description`; Seitentyp
//! `product` auf 5, `category` auf 3 Seiten. Technik: `acceptance_d05_support`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use os_app::App;
use os_model::CrawlConfig;
use os_testsite::TestSite;
use serde_json::{json, Value};

const SOFT404: &str = "Soft 404 / Placeholder (AI)";
const TITLE: &str = "Title Not Matching Content (AI)";
const META: &str = "Meta Description Not Matching Content (AI)";

fn cfg(site: &TestSite, questions: &[Value], active: &[&str]) -> CrawlConfig {
    let mut c = profile(site, questions);
    c.ai.enabled = true;
    c.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    c.ai.auto_run.0 = false;
    c
}

async fn patch(app: &App, f: impl FnOnce(&mut Value)) {
    let mut dto = call(app, "config.get", Value::Null).await;
    f(&mut dto["config"]);
    call(app, "config.set", dto).await;
}

/// Issue-Zeilen der Seitenleiste, getrennt nach Kennzeichen: (mit „AI“, ohne) als Name → Anzahl.
async fn issues(app: &App) -> (BTreeMap<String, u64>, BTreeMap<String, u64>) {
    let rows = call(app, "sidebar.issues", json!({})).await;
    let (mut ai, mut other) = (BTreeMap::new(), BTreeMap::new());
    for r in rows.as_array().unwrap() {
        let count = r["count"].as_u64().unwrap();
        match r.get("detection").and_then(Value::as_str) {
            Some("AI") => ai.insert(r["filter"].as_str().unwrap().into(), count),
            None => other.insert(format!("{}: {}", r["tab"], r["filter"]), count),
            Some(x) => panic!("unbekanntes Kennzeichen {x}"),
        };
    }
    (ai, other)
}

fn expected(list: &[(&str, u64)]) -> BTreeMap<String, u64> {
    list.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

/// Zähler der Segmente in der Seitenleiste.
async fn segments(app: &App) -> BTreeMap<String, u64> {
    let rows = call(app, "sidebar.segments", json!({ "view": "indexability" })).await;
    rows.as_array()
        .unwrap()
        .iter()
        .filter_map(|r| Some((r["name"].as_str()?.to_string(), r["urls"].as_u64()?)))
        .collect()
}

/// Wartet bis zu 10 s darauf, dass die Seitenleiste nachzieht (Wartepunkt, kein Zeitbudget).
async fn segments_become(app: &App, want: &[(&str, u64)]) {
    let want = expected(want);
    let start = Instant::now();
    loop {
        // Ein Segment ohne URLs darf in der Liste fehlen; das legt die Spec nicht fest.
        let mut have = segments(app).await;
        for name in want.keys() {
            have.entry(name.clone()).or_insert(0);
        }
        if have == want {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "Segmente {have:?}, erwartet {want:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn segment(order: u64, name: &str, column: &str, op: &str, value: &str) -> Value {
    json!({
        "id": format!("s{order}"), "name": name, "color": "#336699", "order": order,
        "rules": { "kind": "cond", "column": column, "op": op, "value": value }
    })
}

// spec: AI-041 [M4]
// spec: UI-062 [M4]
// spec: UI-064 [M4]
// acceptance: independent
// Vor dem KI-Lauf gibt es trotz aktiver Fragen kein KI-Issue; danach genau die drei mit richtigen Zählern und Kennzeichen,
// und alle bisherigen Issues sind unverändert. Eine Schwellwertänderung ändert die Zähler ohne Request; ohne aktive Frage
// verschwindet das Issue.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sidebar_issues_follow_the_answers() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, Mock::start().await);
    let h = home(&mock, Opts::default());
    let active = [
        "soft-404",
        "title-matches-content",
        "meta-description-matches-content",
    ];
    h.profile(&cfg(&site, &[], &active));
    crawl_to_end(&h.app, START).await;
    let (ai, base) = issues(&h.app).await;
    assert_eq!(ai, BTreeMap::new(), "vor dem Lauf");
    assert!(!base.is_empty(), "die Site hat Issues ohne KI");

    run_ai(&h.app, true).await.expect("KI-Lauf");
    let (ai, other) = issues(&h.app).await;
    assert_eq!(ai, expected(&[(SOFT404, 2), (TITLE, 1), (META, 1)]));
    assert_eq!(other, base, "bisherige Issues");

    let sent = mock.provider_requests();
    // 0,08 und 0,1 gelten danach als `true`; Soft 404 nur noch ab 0,9 (0,91 ja, 0,88 nein).
    patch(&h.app, |c| {
        c["ai"]["thresholds"] = json!({
            "soft-404": { "true_at": 0.9 },
            "title-matches-content": { "true_at": 0.05 }
        });
    })
    .await;
    let (ai, other) = issues(&h.app).await;
    assert_eq!(ai, expected(&[(SOFT404, 1), (META, 1)]));
    assert_eq!(other, base);

    patch(&h.app, |c| c["ai"]["active_questions"] = json!([])).await;
    assert_eq!(issues(&h.app).await, (BTreeMap::new(), base));
    assert_eq!(mock.provider_requests(), sent, "ohne Request");
}

// spec: AI-041 [M4]
// spec: UI-065 [M4]
// acceptance: independent
// Der Erklärungsbereich funktioniert auch für KI-Issues und nennt die Regelcodes der Tabelle.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_ai_issue_has_an_explanation() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, Mock::start().await);
    let h = home(&mock, Opts::default());
    h.profile(&cfg(&site, &[], &["soft-404"]));
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let rows = call(&h.app, "sidebar.issues", json!({})).await;
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["filter"] == json!(SOFT404))
        .expect("Issue in der Liste");
    assert_eq!(
        (&row["type"], &row["priority"]),
        (&json!("warning"), &json!("high"))
    );
    for lang in ["de", "en"] {
        let text = call(
            &h.app,
            "sidebar.issueExplain",
            json!({ "issueId": row["id"], "lang": lang }),
        )
        .await;
        for part in ["what", "why", "fix"] {
            assert!(!text[part].as_str().unwrap().trim().is_empty(), "{lang}");
        }
        let rule = text["rule"].as_str().unwrap();
        assert!(rule.contains("T-W2") && rule.contains("P-H1"), "{rule}");
    }
}

// spec: AI-040 [M4]
// spec: AI-037 [M4]
// spec: CRAWL-134
// acceptance: independent
// Segmente auf der Seitentyp-Spalte: Zähler wie die Filterzähler (`product` 5, `category` 3); steht das Nutzersegment „Shop“
// davor, bleibt dessen Seite dort. Ohne neuen Abruf der Website.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn page_type_segments_match_the_filters_and_respect_the_user_segment() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, Mock::start().await);
    let h = home(&mock, Opts::default());
    h.profile(&cfg(&site, &[], &["page-type"]));
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let fetched = page_fetches(&site);
    let counts = call(
        &h.app,
        "catalog.filterCounts",
        json!({ "segment": null, "compare": null }),
    )
    .await;
    let filter = |id: &str| -> u64 {
        counts["filters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tab"] == json!("AI Decisions") && c["filter"]["id"] == json!(id))
            .and_then(|c| c["filter"]["count"].as_u64())
            .unwrap_or_else(|| panic!("Filter {id}"))
    };
    assert_eq!(filter("AI Page Type: product"), 5);
    assert_eq!(filter("AI Page Type: category"), 3);

    let (product, category) = ("AI Page Type: product", "AI Page Type: category");
    let ai = |at: u64| {
        vec![
            segment(at, product, "AI Page Type", "equals", "product"),
            segment(at + 1, category, "AI Page Type", "equals", "category"),
        ]
    };
    call(&h.app, "segment.save", json!({ "segments": ai(0) })).await;
    segments_become(&h.app, &[(product, 5), (category, 3)]).await;

    let mut list = vec![segment(0, "Shop", "Address", "endsWith", "/products/1")];
    list.extend(ai(1));
    call(&h.app, "segment.save", json!({ "segments": list })).await;
    segments_become(&h.app, &[("Shop", 1), (product, 4), (category, 3)]).await;
    assert_eq!(page_fetches(&site), fetched, "ohne Recrawl");
}

// spec: AI-040 [M4]
// spec: CRAWL-134
// acceptance: independent
// „Ändert sich eine Antwort (Neuanalyse), aktualisiert sich die Segmentzugehörigkeit ohne Recrawl.“ Der Mock wählt bei
// unbekannten Fragen den ersten Wert; die neue Fragenversion dreht die Reihenfolge, also ändert sich jede der 22 Antworten.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn membership_follows_a_new_analysis_without_a_recrawl() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, Mock::start().await);
    let h = home(&mock, Opts::default());
    let question = |version: &str, values: [&str; 2]| {
        json!({
            "id": "d04-kind", "version": version, "name": "D04 Kind", "type": "choice",
            "instructions": format!("Abnahmefrage D04 in Version {version}: welche Art?"),
            "subject": "page", "inputs": ["url", "title", "page_text"],
            "choices": values.map(|v| json!({ "value": v, "description": format!("Wert {v}") }))
        })
    };
    h.profile(&cfg(
        &site,
        &[question("1.0.0", ["alpha", "beta"])],
        &["d04-kind"],
    ));
    crawl_to_end(&h.app, START).await;
    let list = json!([
        segment(0, "Alpha", "D04 Kind", "equals", "alpha"),
        segment(1, "Beta", "D04 Kind", "equals", "beta"),
    ]);
    call(&h.app, "segment.save", json!({ "segments": list })).await;
    segments_become(&h.app, &[("Alpha", 0), ("Beta", 0)]).await;
    run_ai(&h.app, true).await.expect("erster Lauf");
    segments_become(&h.app, &[("Alpha", 22), ("Beta", 0)]).await;
    let fetched = page_fetches(&site);

    patch(&h.app, |c| {
        c["ai"]["questions"] = json!([question("1.1.0", ["beta", "alpha"])]);
    })
    .await;
    run_ai(&h.app, true).await.expect("Neuanalyse");
    segments_become(&h.app, &[("Alpha", 0), ("Beta", 22)]).await;
    assert_eq!(page_fetches(&site), fetched, "ohne Recrawl");
}
