//! Unabhängige Abnahme M4-S02b (os-app), Teil AI-121 in der Crawl-Analyse und Voraussetzung des Reports:
//!
//! * 08 AI-121, Nachtrag 29.11.2026 (K4-80, AI-121-Teil): Auswertung im Teilschritt „AI Search“ der Crawl-Analyse bei
//!   Schalter an und eingeschaltetem Teilschritt, ohne „Zugriff auswerten“; zuletzt gewählte Tokens, sonst
//!   Standardauswahl; Request-Log gleich einem Crawl mit `analysis.ai_search = false`; Schalter aus → keine
//!   Auswertung; ein späterer Export verwirft eine gespeicherte Auswertung nicht.
//! * 08 AI-121, Nachtrag 29.11.2026 (K4-87): `Blocked %` bei leerer Grundmenge.
//! * 06 OUT-194, Nachträge K4-79/K4-88: Voraussetzung „gespeicherte Auswertung“ des Reports `AI:AI Crawler Access` in
//!   der App (Warnung im Wortlaut, Datei nur mit Kopfzeile, kein Fehler; mit Auswertung Zeilen, keine Warnung).
//!
//! Internal-Spalten (`AI Search Bots Blocked` …) gehören zu M4-D02a und sind hier nicht geprüft.
//! Fixture: `tests/fixtures/ai/s02b-acceptance/site/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s02_support;
mod acceptance_s02b_support;

use std::collections::BTreeSet;
use std::time::Duration;

use acceptance_s02_support::*;
use acceptance_s02b_support::*;
use os_app::dto::StartScope;
use os_app::App;
use os_model::RobotsUnreachablePolicy;
use os_testsite::TestSite;
use serde_json::{json, Value};

const MIXED: &str = "b-mixed.test";

fn tokens(result: &Value) -> BTreeSet<String> {
    access_rows(result)
        .iter()
        .map(|r| text(r, "token"))
        .collect()
}

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn assert_mixed_values(result: &Value) {
    let gpt = access_row(result, MIXED, "GPTBot");
    assert_eq!(text(&gpt, "access"), "Blocked", "{gpt}");
    assert_eq!(gpt["blockedUrls"], json!(4), "{gpt}");
    assert_eq!(text(&gpt, "blockedPct"), "100.00", "{gpt}");
    let claude = access_row(result, MIXED, "ClaudeBot");
    assert_eq!(text(&claude, "access"), "Partially Blocked", "{claude}");
    assert_eq!(claude["blockedUrls"], json!(1), "{claude}");
    assert_eq!(text(&claude, "blockedPct"), "25.00", "{claude}");
    let oai = access_row(result, MIXED, "OAI-SearchBot");
    assert_eq!(text(&oai, "access"), "Allowed", "{oai}");
    assert_eq!(text(&oai, "matchedGroup"), "*", "{oai}");
}

/// Crawl mit automatischer Crawl-Analyse am Ende (Standardprofil bis auf Site-Anbindung); `tune` passt an.
async fn auto_crawl(
    site: &TestSite,
    url: &str,
    preview: bool,
    tune: impl FnOnce(&mut os_model::CrawlConfig),
) -> Home {
    let mut c = cfg(site, true);
    tune(&mut c);
    let h = crawl_with(&c, url, preview, StartScope::Domain).await;
    wait_analysis(&h.app).await;
    h
}

// spec: AI-121 [M4]
// spec: OUT-194 [M4]
// acceptance: independent
// K4-80, Kriterium 1: Schalter an, Standardprofil (Crawl-Analyse am Ende, Teilschritt an) → nach der Crawl-Analyse
// enthält der Report „AI Crawler Access“ die Werte, ohne „Zugriff auswerten“; Standardauswahl (alle nicht veralteten
// Tokens); Report im Exportkatalog ohne Warnung, Datei mit Zeilen. Request-Log gleich einem Crawl mit
// `analysis.ai_search = false`.
#[tokio::test]
async fn crawl_analysis_evaluates_access_without_button_and_without_requests() {
    let _g = serial().await;
    let site = site().await;
    let before = site.requests().len();
    let h = auto_crawl(&site, "http://b-mixed.test/", true, |_| {}).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let with_step = request_set(&site, before, MIXED);

    let result = results(&h.app).await;
    assert!(
        !result["access"].is_null(),
        "keine Auswertung nach der Crawl-Analyse: {result}"
    );
    assert_mixed_values(&result);
    let want: BTreeSet<String> = NON_DEPRECATED.iter().map(|(t, _)| t.to_string()).collect();
    assert_eq!(tokens(&result), want, "Standardauswahl");

    let item = report_item(&h.app, REPORT)
        .await
        .expect("Report im Exportkatalog");
    assert_eq!(item["enabled"], json!(true), "{item}");
    assert!(item["disabledReason"].is_null(), "keine Warnung: {item}");
    let out = tempfile::tempdir().unwrap();
    let (header, rows) = export_access(&h.app, out.path()).await;
    assert_eq!(rows.len(), NON_DEPRECATED.len(), "Zeilen je Token");
    let recs = records(&header, &rows);
    let gpt = recs
        .iter()
        .find(|r| r["Token"] == "GPTBot")
        .expect("GPTBot im Report");
    assert_eq!(gpt["Blocked %"], "100.00");
    assert_eq!(gpt["Access"], "Blocked");

    let before = site.requests().len();
    let off = auto_crawl(&site, "http://b-mixed.test/", true, |c| {
        c.analysis.ai_search = false
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let without_step = request_set(&site, before, MIXED);
    assert_eq!(with_step, without_step, "Request-Log mit/ohne Teilschritt");
    assert!(
        results(&off.app).await["access"].is_null(),
        "Teilschritt aus → keine Auswertung"
    );
}

// spec: AI-121 [M4]
// spec: OUT-194 [M4]
// acceptance: independent
// K4-80, Kriterium 2 erster Teil: Schalter aus → keine Auswertung (geprüft nach dem Einschalten über das gespeicherte
// Ergebnis). Teilschritt aus (`analysis.ai_search = false`) → keine Auswertung; OUT-194 (K4-79): Report im
// Exportkatalog mit der Warnung im Wortlaut der Spec; ein direkter Export liefert keine Datenzeile (Kopfzeile oder
// Abweisung mit dem Wortlaut, OUT-112).
#[tokio::test]
async fn switch_off_or_step_off_gives_no_evaluation_and_the_report_warns() {
    let _g = serial().await;
    let site = site().await;
    let off = auto_crawl(&site, "http://b-mixed.test/", false, |_| {}).await;
    set_preview(&off.app, true).await;
    assert!(
        results(&off.app).await["access"].is_null(),
        "Schalter aus → keine Auswertung"
    );

    let step_off = auto_crawl(&site, "http://b-mixed.test/", true, |c| {
        c.analysis.ai_search = false
    })
    .await;
    assert!(results(&step_off.app).await["access"].is_null());
    let item = report_item(&step_off.app, REPORT)
        .await
        .expect("Report im Exportkatalog");
    let reason = item["disabledReason"].as_str().unwrap_or("");
    assert!(reason.contains(WARNING), "Warnung im Wortlaut: {item}");
    // Direkter Export: OUT-194 (Voraussetzungsregel: Datei nur mit Kopfzeile) bzw. OUT-112 (App: Hinweis statt
    // kommentarlos leerer Datei) – die Spec legt die Form in der App nicht fest (Bericht, Unklarheit U-1). Verlangt:
    // keine Datenzeile, und ein Abweisen nennt die Warnung im Wortlaut.
    let out = tempfile::tempdir().unwrap();
    match outcome(
        &step_off.app,
        "export.report",
        json!({"name": REPORT, "dir": out.path(), "format": "csv", "singleWorkbook": false}),
    )
    .await
    {
        Ok(result) => {
            let path = result["path"].as_str().expect("Pfad");
            let body = std::fs::read_to_string(path).unwrap();
            let lines: Vec<&str> = body
                .trim_start_matches('\u{feff}')
                .lines()
                .filter(|l| !l.is_empty())
                .collect();
            assert_eq!(lines.len(), 1, "nur Kopfzeile: {body}");
            assert!(
                lines[0].contains("Token") && lines[0].contains("Host"),
                "Kopfzeile: {body}"
            );
        }
        Err(e) => {
            eprintln!("BEOBACHTUNG U-1: export.report ohne Auswertung abgewiesen: {e:?}");
            assert!(
                format!("{e:?}").contains(WARNING),
                "Abweisung ohne den Wortlaut der Warnung: {e:?}"
            );
        }
    }
}

// spec: AI-121 [M4]
// acceptance: independent
// K4-80, Kriterium 2 zweiter Teil: eine gespeicherte Auswertung überlebt das Ausschalten des Schalters und spätere
// Exporte (Crawl Overview, Issues-Export, Bulk-Export) vor erneuter Analyse; nach dem Wiedereinschalten ist sie
// unverändert da (gleicher Zeitpunkt, gleiche Zeilen).
#[tokio::test]
async fn stored_evaluation_survives_switch_off_and_exports() {
    let _g = serial().await;
    let site = site().await;
    let h = auto_crawl(&site, "http://b-mixed.test/", true, |_| {}).await;
    let first = results(&h.app).await;
    assert!(!first["access"].is_null());
    set_preview(&h.app, false).await;
    let out = tempfile::tempdir().unwrap();
    export_report_text(&h.app, "Crawl Overview", out.path()).await;
    let bulk = out.path().join("bulk");
    std::fs::create_dir_all(&bulk).unwrap();
    outcome(
        &h.app,
        "export.bulk",
        json!({"name": "Issues:All Issues", "dir": bulk, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    outcome(
        &h.app,
        "export.issues",
        json!({"which": "issues", "path": out.path().join("i.csv"), "format": "csv"}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    set_preview(&h.app, true).await;
    let after = results(&h.app).await;
    assert_eq!(
        after["access"], first["access"],
        "gespeicherte Auswertung unverändert"
    );
}

// spec: AI-121 [M4]
// acceptance: independent
// K4-80: ausgewertet werden die zuletzt gewählten Tokens (gespeichert mit dem Ergebnis). Eigene Auswahl über
// „Zugriff auswerten“ → die Crawl-Analyse wertet mit derselben Auswahl neu aus; nach geänderter Auswahl folgt eine
// erneute Analyse der neuen Auswahl; nach Rückkehr zur Standardauswahl wieder alle nicht veralteten Tokens.
#[tokio::test]
async fn crawl_analysis_uses_the_last_saved_token_selection() {
    let _g = serial().await;
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-mixed.test/",
        true,
        StartScope::Domain,
    )
    .await;
    let own = search_run(
        &h.app,
        json!({"tasks": ["robots"], "tokens": ["GPTBot", "ClaudeBot"]}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(tokens(&own), set(&["GPTBot", "ClaudeBot"]));
    let at0 = text(&own["access"], "evaluatedAt");

    tokio::time::sleep(Duration::from_millis(1100)).await;
    analyse(&h.app, None).await;
    let r1 = results(&h.app).await;
    assert_eq!(
        tokens(&r1),
        set(&["GPTBot", "ClaudeBot"]),
        "gespeicherte Auswahl gilt"
    );
    assert_ne!(
        text(&r1["access"], "evaluatedAt"),
        at0,
        "Crawl-Analyse hat neu ausgewertet"
    );
    assert_eq!(
        text(&access_row(&r1, MIXED, "GPTBot"), "blockedPct"),
        "100.00"
    );

    search_run(
        &h.app,
        json!({"tasks": ["robots"], "tokens": ["OAI-SearchBot"]}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let at1 = text(&results(&h.app).await["access"], "evaluatedAt");
    tokio::time::sleep(Duration::from_millis(1100)).await;
    analyse(&h.app, Some(vec!["ai_search"])).await;
    let r2 = results(&h.app).await;
    assert_eq!(tokens(&r2), set(&["OAI-SearchBot"]), "neue Auswahl gilt");
    assert_ne!(
        text(&r2["access"], "evaluatedAt"),
        at1,
        "erneut ausgewertet"
    );

    search_run(&h.app, json!({"tasks": ["robots"]}))
        .await
        .unwrap();
    analyse(&h.app, Some(vec!["ai_search"])).await;
    assert_eq!(
        tokens(&results(&h.app).await).len(),
        NON_DEPRECATED.len(),
        "Standardauswahl"
    );
}

async fn assert_all_tokens(
    app: &App,
    host: &str,
    access: &str,
    homepage: bool,
    pct: &str,
) -> Value {
    let result = results(app).await;
    assert!(!result["access"].is_null(), "{host}: keine Auswertung");
    for (token, _) in NON_DEPRECATED {
        let r = access_row(&result, host, token);
        assert_eq!(text(&r, "access"), access, "{token}: {r}");
        assert_eq!(r["homepageAllowed"], json!(homepage), "{token}: {r}");
        assert_eq!(r["blockedUrls"], json!(0), "{token}: {r}");
        assert_eq!(text(&r, "blockedPct"), pct, "{token}: {r}");
    }
    result
}

// spec: AI-121 [M4]
// spec: OUT-194 [M4]
// acceptance: independent
// K4-87, Kriterium: `ai-5xx`-Fall, „Host als gesperrt behandeln“, kein Abruf außer robots.txt → je Token
// `robots.txt Error`, `Homepage Allowed = false`, `Blocked URLs = 0`, `Blocked % = 100.00` – über den automatischen
// Weg (Crawl-Analyse), im Report und über „Zugriff auswerten“.
#[tokio::test]
async fn robots_error_with_block_host_is_100_percent_on_every_path() {
    let _g = serial().await;
    let site = site().await;
    let before = site.requests().len();
    let h = auto_crawl(&site, "http://b-5xx.test/", true, |c| {
        c.robots.unreachable_policy = RobotsUnreachablePolicy::BlockHost
    })
    .await;
    let paths = request_set(&site, before, "b-5xx.test");
    assert!(
        paths.iter().all(|p| p == "GET /robots.txt"),
        "kein Abruf außer robots.txt: {paths:?}"
    );
    assert_all_tokens(&h.app, "b-5xx.test", "robots.txt Error", false, "100.00").await;
    let out = tempfile::tempdir().unwrap();
    let (header, rows) = export_access(&h.app, out.path()).await;
    let recs = records(&header, &rows);
    assert_eq!(recs.len(), NON_DEPRECATED.len());
    for r in &recs {
        assert_eq!(r["Blocked %"], "100.00", "{r:?}");
        assert_eq!(r["Blocked URLs"], "0", "{r:?}");
        assert_eq!(r["Access"], "robots.txt Error", "{r:?}");
    }
    search_run(&h.app, json!({"tasks": ["robots"]}))
        .await
        .unwrap();
    assert_all_tokens(&h.app, "b-5xx.test", "robots.txt Error", false, "100.00").await;
}

// spec: AI-121 [M4]
// acceptance: independent
// K4-87: bei „Alles erlauben“ bleibt es bei `0.00` (mit Grundmenge `b-5xx.test`, ohne Grundmenge `b-5xx-leer.test`,
// Startseite 404 text/plain); automatischer Weg.
#[tokio::test]
async fn robots_error_with_allow_all_is_zero_percent() {
    let _g = serial().await;
    let site = site().await;
    for host in ["b-5xx.test", "b-5xx-leer.test"] {
        let h = auto_crawl(&site, &format!("http://{host}/"), true, |c| {
            c.robots.unreachable_policy = RobotsUnreachablePolicy::AllowAll
        })
        .await;
        let result = results(&h.app).await;
        for (token, _) in NON_DEPRECATED {
            let r = access_row(&result, host, token);
            assert_eq!(
                text(&r, "access"),
                "robots.txt Error",
                "{host} {token}: {r}"
            );
            assert_eq!(r["homepageAllowed"], json!(true), "{host} {token}: {r}");
            assert_eq!(r["blockedUrls"], json!(0), "{host} {token}: {r}");
            assert_eq!(text(&r, "blockedPct"), "0.00", "{host} {token}: {r}");
        }
    }
}

// spec: AI-121 [M4]
// acceptance: independent
// K4-87: in allen anderen Fällen ist `Blocked %` ohne URL in der Grundmenge `0.00` – robots.txt `User-agent: *` /
// `Disallow: /` (nichts gecrawlt; `Access = Blocked`, Startseite gesperrt) und Host ohne robots.txt mit Startseite
// 404 text/plain (`No robots.txt`); automatischer Weg.
#[tokio::test]
async fn empty_base_set_is_zero_percent_in_all_other_cases() {
    let _g = serial().await;
    let site = site().await;
    let h = auto_crawl(&site, "http://b-stern.test/", true, |_| {}).await;
    let result = results(&h.app).await;
    for (token, _) in NON_DEPRECATED {
        let r = access_row(&result, "b-stern.test", token);
        assert_eq!(text(&r, "access"), "Blocked", "{token}: {r}");
        assert_eq!(r["homepageAllowed"], json!(false), "{token}: {r}");
        assert_eq!(r["blockedUrls"], json!(0), "{token}: {r}");
        assert_eq!(text(&r, "blockedPct"), "0.00", "{token}: {r}");
    }
    let h = auto_crawl(&site, "http://b-ohne-leer.test/", true, |_| {}).await;
    assert_all_tokens(&h.app, "b-ohne-leer.test", "No robots.txt", true, "0.00").await;
}
