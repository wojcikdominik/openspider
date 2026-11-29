//! Unabhängige Abnahme M4-S02b (os-app), Teil Tab „AI Search“ und Issues der llms.txt-Prüfung:
//!
//! * 08 AI-123, Nachtrag 29.11.2026 (K4-77): Grundmenge = gecrawlte interne HTML-URLs, Spalten `Address`,
//!   `Status Code`, `Indexability`, vier llms.txt-Filter mit je Host einer Zeile (Startseite, wenn in der Grundmenge,
//!   sonst kleinste Kennung des Origins; ohne solche URL nur im Bereich „llms.txt“); Nachtrag K4-84 (Auslegungen).
//! * 05 UI-064 [M4] mit Nachtrag K4-76: Issues `Invalid llms.txt` (Warning, Low) und `llms.txt With Broken Links`
//!   (Issue, Low) mit richtiger Zahl; fehlende llms.txt kein Issue.
//! * `docs/plan/M4.md` E-2 b: mit Schalter „KI (Vorschau)“ aus nirgends sichtbar (Issues, Übersicht, Filterzähler,
//!   Issues-Export, Panel-Export, Crawl Overview), auch wenn die Crawl-Datei die Marken enthält.
//! * Zusatz K4-91: mehrere interne Hosts in einem Crawl; Weiterleitung der llms.txt im selben Origin.
//!
//! Fixture: `tests/fixtures/ai/s02b-acceptance/site/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s02_support;
mod acceptance_s02b_support;

use acceptance_s02_support::*;
use acceptance_s02b_support::*;
use os_app::dto::StartScope;
use os_app::App;
use serde_json::{json, Value};

async fn llms(app: &App) -> Value {
    search_run(app, json!({"tasks": ["llms"]}))
        .await
        .unwrap_or_else(|e| panic!("ai.searchRun llms: {e:?}"))
}

fn assert_class(rows: &[Value], filter: &str, ty: &str, prio: &str) {
    let row = rows
        .iter()
        .find(|r| r["filter"].as_str() == Some(filter))
        .unwrap_or_else(|| panic!("Issue {filter} fehlt: {rows:?}"));
    assert!(
        row["type"]
            .as_str()
            .is_some_and(|t| t.eq_ignore_ascii_case(ty)),
        "{filter}: Typ {ty}: {row}"
    );
    assert!(
        row["priority"]
            .as_str()
            .is_some_and(|p| p.eq_ignore_ascii_case(prio)),
        "{filter}: Priorität {prio}: {row}"
    );
}

/// Zählwert jedes llms.txt-Filters und von „All“ gleich der Zeilenzahl der View.
async fn assert_counts_match_rows(app: &App) {
    for f in std::iter::once("All").chain(LLMS_FILTERS) {
        let (keys, _, total) = tab_rows(app, f, &["Address"]).await;
        assert_eq!(keys.len() as u64, total, "{f}: Zeilen = total");
        let count = filter_count(app, TAB, f).await;
        assert_eq!(
            count,
            Some(total),
            "{f}: Zählwert {count:?} ≠ Zeilen {total}"
        );
    }
}

// spec: AI-123
// acceptance: independent
// Nachtrag 29.11.2026 (K4-77): Grundmenge = gecrawlte interne HTML-URLs – Startseite und zwei Seiten; nicht die
// Weiterleitung `/alt.html` (301), das Bild, die Textdatei und der externe Link. Spalten `Address`, `Status Code`,
// `Indexability`. Ohne Prüfung keine Treffer in den vier Filtern; nach der Prüfung (`b-pop.test` ohne llms.txt, 404)
// genau eine Zeile in `Missing llms.txt`: die Startseite. Zählwerte = Zeilen.
#[tokio::test]
async fn population_columns_and_missing_row_is_the_homepage() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-pop.test/",
        true,
        StartScope::Domain,
    )
    .await;
    assert!(
        gets(&site, "b-pop.test", "/bild.png") >= 1,
        "Vorbedingung: Bild gecrawlt"
    );
    assert!(
        gets(&site, "b-pop.test", "/alt.html") >= 1,
        "Vorbedingung: Weiterleitung gecrawlt"
    );

    let cols = call(&h.app, "catalog.columns", json!({"tab": TAB})).await;
    let keys: Vec<String> = cols
        .as_array()
        .unwrap_or_else(|| panic!("catalog.columns: {cols}"))
        .iter()
        .filter_map(|c| c["key"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        keys,
        ["Address", "Status Code", "Indexability"],
        "Spalten des Tabs"
    );

    assert_eq!(
        addresses(&h.app, "All").await,
        [
            "http://b-pop.test/",
            "http://b-pop.test/p1.html",
            "http://b-pop.test/p2.html"
        ],
        "Grundmenge"
    );
    let (_, cells, _) = tab_rows(&h.app, "All", &["Address", "Status Code", "Indexability"]).await;
    for r in &cells {
        assert_eq!(r.get(1), Some(&json!(200)), "Status Code: {r:?}");
        assert!(
            r.get(2)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            "Indexability gefüllt: {r:?}"
        );
    }
    for f in LLMS_FILTERS {
        let (_, _, total) = tab_rows(&h.app, f, &["Address"]).await;
        assert_eq!(total, 0, "{f} ohne Prüfung");
        assert!(
            filter_count(&h.app, TAB, f).await.unwrap_or(0) == 0,
            "{f}: Zählwert ohne Prüfung"
        );
    }
    assert!(
        ai_issues(&h.app).await.is_empty(),
        "keine Issues ohne Prüfung"
    );

    let result = llms(&h.app).await;
    assert_eq!(
        llms_file(&result, "b-pop.test", "llms.txt")["statusCode"],
        json!(404)
    );
    assert_eq!(
        addresses(&h.app, "Missing llms.txt").await,
        ["http://b-pop.test/"]
    );
    for f in &LLMS_FILTERS[1..] {
        assert!(addresses(&h.app, f).await.is_empty(), "{f}");
    }
    assert_counts_match_rows(&h.app).await;
    let rows = ai_issues(&h.app).await;
    assert!(
        rows.is_empty(),
        "fehlende llms.txt ist kein Issue: {rows:?}"
    );
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Nachtrag 29.11.2026 (K4-77), Kriterium: Startseite leitet mit 301 weiter, llms.txt ungültig (keine H1) → genau eine
// Zeile in `Invalid llms.txt`, nicht die Startseite, sondern die URL der Grundmenge des Origins mit der kleinsten
// Kennung; Issue `Invalid llms.txt` (Warning, Low) mit 1 URL.
#[tokio::test]
async fn redirecting_homepage_gives_one_invalid_row_that_is_not_the_homepage() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-redir.test/",
        true,
        StartScope::Domain,
    )
    .await;
    let result = llms(&h.app).await;
    let f = llms_file(&result, "b-redir.test", "llms.txt");
    assert_eq!(f["valid"], json!(false), "{f}");
    assert!(codes(&f).iter().any(|(c, _)| c == "missing_h1"), "{f}");

    let (all_keys, all_cells, _) = tab_rows(&h.app, "All", &["Address"]).await;
    let all: Vec<&str> = all_cells.iter().filter_map(|r| r[0].as_str()).collect();
    assert!(
        !all.contains(&"http://b-redir.test/"),
        "301-Startseite nicht in der Grundmenge: {all:?}"
    );
    let (keys, cells, total) = tab_rows(&h.app, "Invalid llms.txt", &["Address"]).await;
    assert_eq!(total, 1, "genau eine Zeile: {cells:?}");
    assert_ne!(
        cells[0][0],
        json!("http://b-redir.test/"),
        "nicht die Startseite"
    );
    assert_eq!(
        keys[0],
        *all_keys.iter().min().unwrap(),
        "kleinste Kennung der Grundmenge des Origins: {cells:?} / {all:?}"
    );
    assert_counts_match_rows(&h.app).await;
    let rows = ai_issues(&h.app).await;
    assert_eq!(issue_count(&rows, "Invalid llms.txt"), Some(1), "{rows:?}");
    assert_class(&rows, "Invalid llms.txt", "Warning", "Low");
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// AI-123 Kriterium 4 mit Nachträgen K4-77/K4-84/K4-85: verlinkte interne URL mit 404 (nicht im Crawl, einzeln
// abgerufen) → `llms.txt With Broken Links` mit der Host-Zeile (Startseite), Issue (Issue, Low) mit 1 URL; verlinkte
// `noindex`-Seite → `llms.txt Links To Non-Indexable` mit der Host-Zeile, kein Issue (nicht im Katalog). Gültige
// Struktur → `Invalid llms.txt` leer.
#[tokio::test]
async fn broken_and_non_indexable_links_give_host_rows_and_one_issue() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-links.test/",
        true,
        StartScope::Domain,
    )
    .await;
    let result = llms(&h.app).await;
    let f = llms_file(&result, "b-links.test", "llms.txt");
    assert_eq!(f["valid"], json!(true), "{f}");
    assert_eq!(f["brokenLinks"], json!(1), "{f}");
    assert_eq!(f["nonIndexableLinks"], json!(1), "{f}");
    assert_eq!(
        addresses(&h.app, "llms.txt With Broken Links").await,
        ["http://b-links.test/"]
    );
    assert_eq!(
        addresses(&h.app, "llms.txt Links To Non-Indexable").await,
        ["http://b-links.test/"]
    );
    assert!(addresses(&h.app, "Invalid llms.txt").await.is_empty());
    assert!(addresses(&h.app, "Missing llms.txt").await.is_empty());
    assert!(
        !addresses(&h.app, "All")
            .await
            .iter()
            .any(|a| a.ends_with("/fehlt.html")),
        "Einzelabruf wird nicht Teil des Crawls (K4-85)"
    );
    assert_counts_match_rows(&h.app).await;
    let rows = ai_issues(&h.app).await;
    assert_eq!(
        issue_count(&rows, "llms.txt With Broken Links"),
        Some(1),
        "{rows:?}"
    );
    assert_class(&rows, "llms.txt With Broken Links", "Issue", "Low");
    assert_eq!(rows.len(), 1, "nur dieses Issue: {rows:?}");
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Gültige llms.txt mit erreichbaren, indexierbaren Links → alle vier Filter leer, keine Issues; Filter „All“ = Grundmenge.
#[tokio::test]
async fn valid_file_gives_no_hits() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-valid.test/",
        true,
        StartScope::Domain,
    )
    .await;
    let result = llms(&h.app).await;
    assert_eq!(
        llms_file(&result, "b-valid.test", "llms.txt")["valid"],
        json!(true)
    );
    for f in LLMS_FILTERS {
        assert!(addresses(&h.app, f).await.is_empty(), "{f}");
    }
    assert_eq!(
        addresses(&h.app, "All").await,
        ["http://b-valid.test/", "http://b-valid.test/a.html"]
    );
    assert_counts_match_rows(&h.app).await;
    assert!(ai_issues(&h.app).await.is_empty());
}

// spec: AI-123
// spec: AI-121
// spec: UI-064 [M4]
// acceptance: independent
// Zusatz K4-91 (1), mehrere interne Hosts in einem Crawl (Bereich „Subdomains“): je Host eine eigene llms.txt-Prüfung
// und eine eigene Host-Zeile (beide llms.txt ungültig → zwei Zeilen in `Invalid llms.txt`, je die Startseite; Issue
// mit 2 URLs); ein interner Host nur mit einem Bild hat keine URL der Grundmenge und erscheint nur im Bereich
// „llms.txt“ (dort 404), nicht in `Missing llms.txt`. Report „AI Crawler Access“ mit Zeilen je Host und Token.
#[tokio::test]
async fn several_internal_hosts_get_their_own_check_rows_and_report_rows() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-multi.test/",
        true,
        StartScope::Subdomains,
    )
    .await;
    assert!(
        gets(&site, "sub.b-multi.test", "/") >= 1,
        "Vorbedingung: Subdomain gecrawlt"
    );
    let result = search_run(&h.app, json!({}))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    for host in ["b-multi.test", "sub.b-multi.test"] {
        let f = llms_file(&result, host, "llms.txt");
        assert_eq!(f["valid"], json!(false), "{host}: {f}");
        assert_eq!(
            gets(&site, host, "/llms.txt"),
            1,
            "{host}: einmal abgerufen"
        );
    }
    assert!(codes(&llms_file(&result, "b-multi.test", "llms.txt"))
        .iter()
        .any(|(c, _)| c == "missing_h1"));
    assert!(codes(&llms_file(&result, "sub.b-multi.test", "llms.txt"))
        .iter()
        .any(|(c, _)| c == "multiple_h1"));
    assert_eq!(
        addresses(&h.app, "Invalid llms.txt").await,
        ["http://b-multi.test/", "http://sub.b-multi.test/"]
    );
    let img = llms_file(&result, "img.b-multi.test", "llms.txt");
    assert_eq!(
        img["statusCode"],
        json!(404),
        "Host ohne HTML-URL im Bereich llms.txt: {img}"
    );
    assert!(
        addresses(&h.app, "Missing llms.txt").await.is_empty(),
        "ohne Host-Zeile kein Treffer"
    );
    assert_counts_match_rows(&h.app).await;
    let rows = ai_issues(&h.app).await;
    assert_eq!(issue_count(&rows, "Invalid llms.txt"), Some(2), "{rows:?}");

    for host in ["b-multi.test", "sub.b-multi.test"] {
        for (token, _) in NON_DEPRECATED {
            let r = access_row(&result, host, token);
            assert_eq!(text(&r, "access"), "No robots.txt", "{r}");
        }
    }
    let out = tempfile::tempdir().unwrap();
    let (header, body) = export_access(&h.app, out.path()).await;
    let recs = records(&header, &body);
    for host in ["b-multi.test", "sub.b-multi.test"] {
        let n = recs
            .iter()
            .filter(|r| host_matches(&r["Host"], host))
            .count();
        assert_eq!(n, NON_DEPRECATED.len(), "{host}: Zeilen je Token im Report");
    }
}

// spec: AI-123
// acceptance: independent
// Zusatz K4-91 (2): `/llms.txt` leitet mit 301 im selben Origin auf `/docs/llms-datei.txt` weiter → die Prüfung folgt
// der Weiterleitung (Datei gültig, 2 Links). Gegen welche URL relative Links aufgelöst werden (angefragte oder
// endgültige), legt die Spec nicht fest: geprüft wird nur, dass es eine der beiden ist; die Lieferung wird
// protokolliert (Bericht, Unklarheit).
#[tokio::test]
async fn redirected_llms_txt_is_followed() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-llmsredir.test/",
        true,
        StartScope::Domain,
    )
    .await;
    let result = llms(&h.app).await;
    let f = llms_file(&result, "b-llmsredir.test", "llms.txt");
    assert!(
        gets(&site, "b-llmsredir.test", "/docs/llms-datei.txt") >= 1,
        "Weiterleitung gefolgt"
    );
    assert_eq!(f["valid"], json!(true), "{f}");
    assert_eq!(f["links"], json!(2), "{f}");
    let url = f["linkChecks"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|l| l["href"] == json!("seite.html"))
        .and_then(|l| l["url"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("Linkeintrag seite.html fehlt: {f}"));
    eprintln!(
        "BEOBACHTUNG K4-91 (2): seite.html → {url}; statusCode = {}",
        f["statusCode"]
    );
    assert!(
        url == "http://b-llmsredir.test/docs/seite.html"
            || url == "http://b-llmsredir.test/seite.html",
        "aufgelöst gegen angefragte oder endgültige Datei-URL: {url}"
    );
    assert_eq!(f["brokenLinks"], json!(0), "{f}");
}

/// Alles, was die App zu Issues und Filtern zeigt oder exportiert, als ein Text.
async fn visible_text(app: &App, out: &std::path::Path) -> String {
    let mut t = String::new();
    t.push_str(&call(app, "sidebar.issues", json!({})).await.to_string());
    t.push_str(
        &call(
            app,
            "sidebar.overview",
            json!({"segment": null, "compare": null}),
        )
        .await
        .to_string(),
    );
    t.push_str(
        &call(app, "catalog.filterCounts", json!({}))
            .await
            .to_string(),
    );
    let dir = tempfile::tempdir_in(out).unwrap();
    let issues_file = dir.path().join("issues.csv");
    outcome(
        app,
        "export.issues",
        json!({"which": "issues", "path": issues_file, "format": "csv"}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.issues: {e:?}"));
    let overview_file = dir.path().join("overview.csv");
    outcome(
        app,
        "export.sidebar",
        json!({"which": "overview", "path": overview_file, "format": "csv"}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.sidebar: {e:?}"));
    let bulk = dir.path().join("bulk");
    std::fs::create_dir_all(&bulk).unwrap();
    outcome(
        app,
        "export.bulk",
        json!({"name": "Issues:All Issues", "dir": bulk, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.bulk Issues: {e:?}"));
    let rep = dir.path().join("report");
    std::fs::create_dir_all(&rep).unwrap();
    t.push_str(&export_report_text(app, "Crawl Overview", &rep).await);
    t.push_str(&all_text(dir.path()));
    t
}

fn parts(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    [
        "invalid llms.txt",
        "llms.txt with broken links",
        "missing llms.txt",
        "llms.txt links to non-indexable",
    ]
    .into_iter()
    .filter(|p| lower.contains(p))
    .collect()
}

// spec: UI-064 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// E-2 b: mit Schalter „KI (Vorschau)“ aus erscheinen die AI-Search-Issues und -Filter nirgends – Issues-Seitenleiste,
// Übersicht, Filterzähler, Issues-Export, Panel-Export (Übersicht), Bulk-Export „Issues:All Issues“, Report „Crawl
// Overview“ –, obwohl die Crawl-Datei die Marken der Prüfung enthält; nach dem Wiedereinschalten sind sie wieder da.
#[tokio::test]
async fn switch_off_hides_ai_search_issues_everywhere_and_on_brings_them_back() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-links.test/",
        true,
        StartScope::Domain,
    )
    .await;
    llms(&h.app).await;
    analyse(&h.app, None).await;
    let out = tempfile::tempdir().unwrap();
    let on = visible_text(&h.app, out.path()).await;
    let seen = parts(&on);
    assert!(
        seen.contains(&"llms.txt with broken links"),
        "Schalter an: Issue sichtbar ({seen:?})"
    );
    let rows = ai_issues(&h.app).await;
    assert_eq!(issue_count(&rows, "llms.txt With Broken Links"), Some(1));

    set_preview(&h.app, false).await;
    let off = visible_text(&h.app, out.path()).await;
    assert!(
        parts(&off).is_empty(),
        "Schalter aus, sichtbar: {:?}",
        parts(&off)
    );
    assert!(issues(&h.app).await.iter().all(|r| r["tab"] != json!(TAB)));

    set_preview(&h.app, true).await;
    let again = visible_text(&h.app, out.path()).await;
    assert_eq!(parts(&again), seen, "nach Wiedereinschalten wie vorher");
    assert_eq!(
        issue_count(&ai_issues(&h.app).await, "llms.txt With Broken Links"),
        Some(1)
    );
}
