//! Unabhängige Abnahme M4-S02 (os-app), Teil AI-123: llms.txt / llms-full.txt über `ai.searchRun` (`tasks: ["llms"]`)
//! – Abruf je Host, Befundcodes mit Zeilennummer, Linkabgleich, Größenwarnung, Speicherschutz, robots.txt-Modus, Filter
//! des Tabs „AI Search“ und Issues (UI-064 [M4], Kategorie „AI Search“, 1.1-Anteil AI-123), Schalter „KI (Vorschau)“.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (AI-123, Offene Punkte 5) und `05-ui.md` (UI-064 [M4]).
//! Fixture: `tests/fixtures/ai/s02-acceptance/llms-site/` (virtuelle Hosts `l-*.test`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s02_support;

use acceptance_s02_support::*;
use os_app::App;
use os_testsite::TestSite;
use serde_json::{json, Value};

const SITE: &str = "llms-site";
const TAB: &str = "AI Search";

/// Crawlt `host` der llms-Site; Rückgabe Site und App (Schalter wie angegeben).
async fn crawled_host(host: &str, preview: bool) -> (TestSite, Home) {
    let site = static_site(SITE).await;
    let cfg = profile(&site);
    let h = crawled(&site, &cfg, &format!("http://{host}/"), preview).await;
    (site, h)
}

async fn llms_run(app: &App, llms: Option<Value>) -> Value {
    let mut args = json!({"tasks": ["llms"]});
    if let Some(o) = llms {
        args["llms"] = o;
    }
    search_run(app, args)
        .await
        .unwrap_or_else(|e| panic!("ai.searchRun: {e:?}"))
}

fn n(v: &Value, key: &str) -> Option<u64> {
    v[key].as_u64()
}

fn link_url(file: &Value, href: &str) -> String {
    file["linkChecks"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|l| l["href"].as_str() == Some(href))
        .and_then(|l| l["url"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("kein Linkeintrag {href}: {file}"))
}

/// Issue-Zeilen des Tabs „AI Search“.
async fn ai_search_issues(app: &App) -> Vec<Value> {
    issues(app)
        .await
        .into_iter()
        .filter(|r| r["tab"].as_str() == Some(TAB))
        .collect()
}

fn issue<'a>(rows: &'a [Value], filter: &str) -> Option<&'a Value> {
    rows.iter().find(|r| r["filter"].as_str() == Some(filter))
}

fn assert_class(row: &Value, ty: &str, prio: &str) {
    assert!(
        row["type"]
            .as_str()
            .is_some_and(|t| t.eq_ignore_ascii_case(ty)),
        "Typ {ty}: {row}"
    );
    assert!(
        row["priority"]
            .as_str()
            .is_some_and(|p| p.eq_ignore_ascii_case(prio)),
        "Priorität {prio}: {row}"
    );
}

// spec: AI-123
// acceptance: independent
// Gültige Datei (H1, Blockzitat, Fließtext, 2 H2-Abschnitte, `## Optional`, 6 Links) → `Valid = true`, `Sections = 3`,
// `Links = 6`; ein externer Link in `External Links`; Statuscode, Content Type, Größe und Kodierung gefüllt;
// `llms-full.txt` geprüft (Erreichbarkeit, Größe, Kodierung).
#[tokio::test]
async fn valid_llms_txt_counts_sections_and_links() {
    let _g = serial().await;
    let host = "l-valid.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(n(&f, "statusCode"), Some(200), "{f}");
    assert_eq!(f["valid"].as_bool(), Some(true), "{f}");
    assert_eq!(n(&f, "errors"), Some(0), "{f}");
    assert_eq!(n(&f, "sections"), Some(3), "{f}");
    assert_eq!(n(&f, "links"), Some(6), "{f}");
    assert_eq!(n(&f, "externalLinks"), Some(1), "{f}");
    assert_eq!(n(&f, "brokenLinks"), Some(0), "{f}");
    assert_eq!(n(&f, "nonIndexableLinks"), Some(0), "{f}");
    assert!(
        f["contentType"]
            .as_str()
            .is_some_and(|c| c.contains("text/plain")),
        "{f}"
    );
    assert!(n(&f, "size").is_some_and(|s| s > 0), "{f}");
    assert!(
        f["encoding"]
            .as_str()
            .is_some_and(|e| e.to_ascii_lowercase().contains("utf-8")),
        "{f}"
    );
    let full = llms_file(&result, host, "llms-full.txt");
    assert_eq!(n(&full, "statusCode"), Some(200), "{full}");
    assert!(n(&full, "size").is_some_and(|s| s > 0), "{full}");
    assert!(
        full["encoding"]
            .as_str()
            .is_some_and(|e| e.to_ascii_lowercase().contains("utf-8")),
        "{full}"
    );
    assert_ne!(full["valid"].as_bool(), Some(false), "{full}");
}

// spec: AI-123
// acceptance: independent
// Relative Links werden gegen die Datei-URL aufgelöst (`docs/a.html`, `./docs/b.html`, `/blog/c.html`).
#[tokio::test]
async fn relative_links_are_resolved_against_the_file_url() {
    let _g = serial().await;
    let host = "l-valid.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(
        link_url(&f, "docs/a.html"),
        "http://l-valid.test/docs/a.html"
    );
    assert_eq!(
        link_url(&f, "./docs/b.html"),
        "http://l-valid.test/docs/b.html"
    );
    assert_eq!(
        link_url(&f, "/blog/c.html"),
        "http://l-valid.test/blog/c.html"
    );
}

// spec: AI-123
// acceptance: independent
// Je internem Host werden `/llms.txt` und `/llms-full.txt` genau einmal abgerufen, mit dem Crawl-User-Agent.
// „verlinkte URLs crawlen“ (Standard an) ruft eine nur in der llms.txt verlinkte interne URL ab; externe Links werden
// nicht abgerufen.
#[tokio::test]
async fn files_fetched_once_per_host_with_crawl_user_agent() {
    let _g = serial().await;
    let host = "l-valid.test";
    let (site, h) = crawled_host(host, true).await;
    let before_f = gets(&site, host, "/f.html");
    assert_eq!(before_f, 0, "Vorbedingung: /f.html nicht im Crawl");
    let before = site.requests().len();
    llms_run(&h.app, None).await;
    let log = site.requests();
    let new: Vec<_> = log[before..].to_vec();
    let count = |path: &str| {
        new.iter()
            .filter(|r| r.method == "GET" && r.host == host && r.path_and_query == path)
            .count()
    };
    assert_eq!(count("/llms.txt"), 1, "llms.txt genau einmal");
    assert_eq!(count("/llms-full.txt"), 1, "llms-full.txt genau einmal");
    assert_eq!(count("/f.html"), 1, "verlinkte interne URL abgerufen");
    assert!(
        !new.iter().any(|r| r.host.contains("s2ext")),
        "externer Link abgerufen: {:?}",
        new.iter().map(|r| &r.host).collect::<Vec<_>>()
    );
    let ua = |r: &os_testsite::RequestRecord| {
        r.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
            .map(|(_, v)| v.clone())
    };
    let crawl_ua = log[..before]
        .iter()
        .find(|r| r.host == host && r.path_and_query == "/")
        .and_then(ua)
        .expect("User-Agent des Crawls");
    for r in new.iter().filter(|r| r.path_and_query.starts_with("/llms")) {
        assert_eq!(
            ua(r).as_deref(),
            Some(crawl_ua.as_str()),
            "{}",
            r.path_and_query
        );
    }
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Verlinkte interne URL mit 404 → in `Broken Links` (aus Crawl-Daten und durch Abruf) und im Issue „llms.txt With
// Broken Links“ (Issue, Low); verlinkte `noindex`-URL → `Non-Indexable Links`. Die Filter „llms.txt With Broken Links“
// und „llms.txt Links To Non-Indexable“ des Tabs „AI Search“ haben Treffer.
#[tokio::test]
async fn broken_and_non_indexable_links_reach_columns_filters_and_issue() {
    let _g = serial().await;
    let host = "l-links.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(n(&f, "links"), Some(4), "{f}");
    assert_eq!(n(&f, "brokenLinks"), Some(2), "{f}");
    assert_eq!(n(&f, "nonIndexableLinks"), Some(1), "{f}");
    assert!(
        filter_count(&h.app, TAB, "llms.txt With Broken Links")
            .await
            .is_some_and(|c| c >= 1),
        "Filter „llms.txt With Broken Links“ ohne Treffer"
    );
    assert!(
        filter_count(&h.app, TAB, "llms.txt Links To Non-Indexable")
            .await
            .is_some_and(|c| c >= 1),
        "Filter „llms.txt Links To Non-Indexable“ ohne Treffer"
    );
    let rows = ai_search_issues(&h.app).await;
    let row = issue(&rows, "llms.txt With Broken Links")
        .unwrap_or_else(|| panic!("Issue „llms.txt With Broken Links“ fehlt: {rows:?}"));
    assert_class(row, "Issue", "Low");
}

// spec: AI-123
// acceptance: independent
// „verlinkte URLs crawlen“ aus: keine Abrufe für den Linkabgleich; abgeglichen wird nur mit vorhandenen Crawl-Daten
// (der im Crawl als 404 erfasste Link bleibt defekt, der nur in der llms.txt verlinkte wird nicht abgerufen).
#[tokio::test]
async fn crawl_links_off_fetches_no_linked_url() {
    let _g = serial().await;
    let host = "l-links.test";
    let (site, h) = crawled_host(host, true).await;
    let before = gets(&site, host, "/gone-only.html");
    assert_eq!(before, 0, "Vorbedingung");
    let result = llms_run(&h.app, Some(json!({"crawlLinks": false}))).await;
    assert_eq!(
        gets(&site, host, "/gone-only.html"),
        0,
        "Abruf trotz Option aus"
    );
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(n(&f, "brokenLinks"), Some(1), "{f}");
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Antwort 200 mit HTML-Fehlerseite (Soft-404) → `html_instead_of_markdown`, `Valid = false`; Filter „Invalid llms.txt“
// mit Treffer, „Missing llms.txt“ ohne; Issue „Invalid llms.txt“ (Warning, Low).
#[tokio::test]
async fn soft_404_html_is_invalid_not_missing() {
    let _g = serial().await;
    let host = "l-html.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(n(&f, "statusCode"), Some(200), "{f}");
    assert_eq!(f["valid"].as_bool(), Some(false), "{f}");
    assert!(
        codes(&f)
            .iter()
            .any(|(c, _)| c == "html_instead_of_markdown"),
        "{f}"
    );
    assert!(
        filter_count(&h.app, TAB, "Invalid llms.txt")
            .await
            .is_some_and(|c| c >= 1),
        "Filter „Invalid llms.txt“ ohne Treffer"
    );
    assert_eq!(
        filter_count(&h.app, TAB, "Missing llms.txt").await,
        Some(0),
        "Soft-404 ist nicht „Missing“"
    );
    let rows = ai_search_issues(&h.app).await;
    let row = issue(&rows, "Invalid llms.txt")
        .unwrap_or_else(|| panic!("Issue „Invalid llms.txt“ fehlt: {rows:?}"));
    assert_class(row, "Warning", "Low");
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Antwort 404 → im Filter „Missing llms.txt“, nicht „Invalid“; eine fehlende llms.txt ist kein Issue.
#[tokio::test]
async fn missing_llms_txt_is_filter_only() {
    let _g = serial().await;
    let host = "l-404.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(n(&f, "statusCode"), Some(404), "{f}");
    assert_ne!(
        f["valid"].as_bool(),
        Some(false),
        "404 ist nicht ungültig: {f}"
    );
    assert!(
        filter_count(&h.app, TAB, "Missing llms.txt")
            .await
            .is_some_and(|c| c >= 1),
        "Filter „Missing llms.txt“ ohne Treffer"
    );
    assert_eq!(filter_count(&h.app, TAB, "Invalid llms.txt").await, Some(0));
    let rows = ai_search_issues(&h.app).await;
    assert!(
        !rows.iter().any(|r| r["filter"]
            .as_str()
            .is_some_and(|f| f.to_ascii_lowercase().contains("llms"))),
        "fehlende llms.txt als Issue: {rows:?}"
    );
}

// spec: AI-123
// acceptance: independent
// Detailansicht mit Zeilennummern je Befund: eine Datei mit mehreren Fehlern liefert die Codes an ihren Zeilen.
#[tokio::test]
async fn findings_carry_line_numbers() {
    let _g = serial().await;
    let host = "l-invalid.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let f = llms_file(&result, host, "llms.txt");
    assert_eq!(f["valid"].as_bool(), Some(false), "{f}");
    let found = codes(&f);
    for (code, line) in [
        ("empty_section", 5),
        ("invalid_link_item", 8),
        ("heading_level", 10),
        ("multiple_h1", 12),
    ] {
        assert!(
            found.iter().any(|(c, l)| c == code && *l == line),
            "{code} in Zeile {line} fehlt: {found:?}"
        );
    }
    assert!(
        found
            .iter()
            .any(|(c, l)| c == "h1_not_first" && (*l == 1 || *l == 2)),
        "h1_not_first (Zeile 1 oder 2) fehlt: {found:?}"
    );
    assert!(n(&f, "errors").is_some_and(|e| e >= 5), "{f}");
}

// spec: AI-123
// acceptance: independent
// `llms-full.txt` über 10 MB (hier 60 MiB) → Warnung `large_file`; die Datei wird nur bis 50 MB gelesen. Mit höherer
// Schwelle (Eingabe „Größenwarnung ab“) keine Warnung.
#[tokio::test]
async fn large_llms_full_txt_warns_and_is_read_up_to_50_mb() {
    let _g = serial().await;
    let host = "l-big.test";
    let (_site, h) = crawled_host(host, true).await;
    let result = llms_run(&h.app, None).await;
    let full = llms_file(&result, host, "llms-full.txt");
    assert!(
        codes(&full).iter().any(|(c, _)| c == "large_file"),
        "large_file fehlt: {:?}",
        codes(&full)
    );
    assert!(
        n(&full, "warnings").is_some_and(|w| w >= 1),
        "{}",
        full["warnings"]
    );
    let read = n(&full, "readBytes").expect("gelesene Bytes");
    assert!(read <= 50 * 1024 * 1024, "gelesen: {read}");
    let raised = llms_run(
        &h.app,
        Some(json!({"sizeWarningBytes": 200u64 * 1024 * 1024})),
    )
    .await;
    let full = llms_file(&raised, host, "llms-full.txt");
    assert!(
        !codes(&full).iter().any(|(c, _)| c == "large_file"),
        "Warnung trotz Schwelle 200 MiB: {:?}",
        codes(&full)
    );
}

// spec: AI-123
// acceptance: independent
// Abruf unter Beachtung des robots.txt-Modus: im Modus „Respektieren“ (Standard) werden per robots.txt gesperrte
// `/llms.txt` und `/llms-full.txt` nicht abgerufen.
#[tokio::test]
async fn robots_txt_mode_respect_prevents_fetch() {
    let _g = serial().await;
    let host = "l-robots.test";
    let (site, h) = crawled_host(host, true).await;
    llms_run(&h.app, None).await;
    assert_eq!(gets(&site, host, "/llms.txt"), 0);
    assert_eq!(gets(&site, host, "/llms-full.txt"), 0);
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Ohne die Prüfung erscheinen die AI-Search-Issues nicht im Issues-Tab; ohne Schalter „KI (Vorschau)“ wird nicht
// geprüft (kein Abruf).
#[tokio::test]
async fn no_issues_without_check_and_no_check_without_switch() {
    let _g = serial().await;
    let host = "l-html.test";
    let (site, h) = crawled_host(host, true).await;
    let rows = ai_search_issues(&h.app).await;
    assert!(rows.is_empty(), "AI-Search-Issues ohne Prüfung: {rows:?}");
    let (site_off, off) = crawled_host(host, false).await;
    assert!(
        search_run(&off.app, json!({"tasks": ["llms"]}))
            .await
            .is_err(),
        "ai.searchRun ohne Schalter abgelehnt"
    );
    assert_eq!(gets(&site_off, host, "/llms.txt"), 0);
    drop(site);
}

// spec: AI-123
// spec: UI-064 [M4]
// acceptance: independent
// Filter des Tabs „AI Search“ zu llms.txt stehen im Filterregister (Zähler): `Missing llms.txt`, `Invalid llms.txt`,
// `llms.txt With Broken Links`, `llms.txt Links To Non-Indexable`.
#[tokio::test]
async fn llms_filters_are_listed_in_the_ai_search_tab() {
    let _g = serial().await;
    let (_site, h) = crawled_host("l-valid.test", true).await;
    llms_run(&h.app, None).await;
    for f in [
        "Missing llms.txt",
        "Invalid llms.txt",
        "llms.txt With Broken Links",
        "llms.txt Links To Non-Indexable",
    ] {
        assert!(filter_listed(&h.app, TAB, f).await, "Filter {f} fehlt");
    }
}
