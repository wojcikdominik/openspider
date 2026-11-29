//! Unabhängige Abnahme M4-S02 (os-app), Teil AI-121: robots.txt-Auswertung je AI-Crawler über `ai.searchRun`
//! (`tasks: ["robots"]`), Report „AI Crawler Access“ (Ergebnis und CSV-Export, OUT-194 [M4]), Auswahl der Tokens,
//! keine zusätzlichen HTTP-Requests, Gruppenauswahl und Vorrang nach CRAWL-098, Fehlerfälle nach CRAWL-100.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (AI-120, AI-121 mit Nachträgen 25.11. und 28.11.2026),
//! `01-crawl.md` (CRAWL-098, CRAWL-100), `06-output-ops.md` (OUT-194, Schalter E-2 b). Ohne Internal-Spalten (späteres
//! Paket). Fixtures: `tests/fixtures/ai/s02-acceptance/` (`site40`, `rules`, `small`, `robots/*`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s02_support;

use std::collections::BTreeSet;

use acceptance_s02_support::*;
use os_model::RobotsUnreachablePolicy;
use os_testsite::TestSite;
use serde_json::{json, Value};

/// Crawlt `host` (Vorlage `template`, robots.txt `robots`) und führt die Auswertung AI-121 aus.
async fn evaluated(
    host: &str,
    template: &str,
    robots: Option<&[u8]>,
    scenario: Option<&str>,
    tune: impl FnOnce(&mut os_model::CrawlConfig),
    args: Value,
) -> (tempfile::TempDir, TestSite, Home, Value) {
    let dir = tempfile::tempdir().unwrap();
    let site = site_for(dir.path(), host, template, robots, scenario).await;
    let mut cfg = profile(&site);
    tune(&mut cfg);
    let h = crawled(&site, &cfg, &format!("http://{host}/"), true).await;
    let result = search_run(&h.app, args)
        .await
        .unwrap_or_else(|e| panic!("ai.searchRun: {e:?}"));
    (dir, site, h, result)
}

fn s(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(t) => t.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn assert_row(
    result: &Value,
    host: &str,
    token: &str,
    access: &str,
    group: &str,
    homepage: bool,
    blocked: u64,
    pct: Option<&str>,
) {
    let r = access_row(result, host, token);
    assert_eq!(s(&r, "access"), access, "{token}: Access in {r}");
    assert_eq!(
        s(&r, "matchedGroup"),
        group,
        "{token}: Matched Group in {r}"
    );
    assert_eq!(
        r["homepageAllowed"].as_bool(),
        Some(homepage),
        "{token}: Homepage Allowed in {r}"
    );
    assert_eq!(
        r["blockedUrls"].as_u64(),
        Some(blocked),
        "{token}: Blocked URLs in {r}"
    );
    if let Some(p) = pct {
        assert_eq!(s(&r, "blockedPct"), p, "{token}: Blocked % in {r}");
    }
}

const MIXED: &str = "s2-mixed.test";

async fn mixed(args: Value) -> (tempfile::TempDir, TestSite, Home, Value) {
    let robots = robots_fixture("mixed40.txt");
    evaluated(MIXED, "site40", Some(&robots), None, |_| {}, args).await
}

// spec: AI-121
// acceptance: independent
// Kriterium 1: `User-agent: GPTBot` / `Disallow: /` und `User-agent: *` / `Allow: /` → GPTBot `Blocked` mit
// `Matched Group = GPTBot`, OAI-SearchBot `Allowed` mit `Matched Group = *`. `Matched Rule` (bei Startseite) nennt die
// greifende Regel.
#[tokio::test]
async fn gptbot_blocked_by_own_group_oai_searchbot_allowed_by_star() {
    let _g = serial().await;
    let (_d, _site, _h, result) = mixed(json!({"tasks": ["robots"]})).await;
    assert_row(
        &result,
        MIXED,
        "GPTBot",
        "Blocked",
        "GPTBot",
        false,
        40,
        Some("100.00"),
    );
    assert_row(
        &result,
        MIXED,
        "OAI-SearchBot",
        "Allowed",
        "*",
        true,
        0,
        Some("0.00"),
    );
    let gpt = access_row(&result, MIXED, "GPTBot");
    assert!(
        s(&gpt, "matchedRule").contains("Disallow: /"),
        "Matched Rule der Startseite: {gpt}"
    );
    let gpt_row = access_row(&result, MIXED, "GPTBot");
    assert_eq!(s(&gpt_row, "operator"), "OpenAI");
    assert_eq!(s(&gpt_row, "category"), "training");
}

// spec: AI-121
// acceptance: independent
// Kriterium 2: `Disallow: /intern/` für ClaudeBot, 10 von 40 gecrawlten HTML-URLs unter `/intern/` → `Partially
// Blocked`, `Blocked % = 25.00`. Nachtrag 25.11.2026: ein unter `/intern/` gesperrtes Bild und ein externer Link ändern
// `Blocked URLs` nicht (Grundmenge = gecrawlte interne HTML-URLs).
#[tokio::test]
async fn claudebot_partially_blocked_25_percent_images_and_external_not_counted() {
    let _g = serial().await;
    let (_d, site, _h, result) = mixed(json!({"tasks": ["robots"]})).await;
    assert!(
        gets(&site, MIXED, "/intern/bild.png") >= 1,
        "Vorbedingung: das Bild unter /intern/ wurde gecrawlt"
    );
    assert_row(
        &result,
        MIXED,
        "ClaudeBot",
        "Partially Blocked",
        "ClaudeBot",
        true,
        10,
        Some("25.00"),
    );
}

// spec: AI-121
// acceptance: independent
// Nachtrag 25.11.2026: Startseite gesperrt, übrige 39 von 40 erlaubt → `Partially Blocked`; Startseite erlaubt, alle
// anderen gesperrt → `Partially Blocked`; Startseite und alle 40 gesperrt → `Blocked`.
#[tokio::test]
async fn access_value_follows_homepage_and_base_set() {
    let _g = serial().await;
    let (_d, _site, _h, result) = mixed(json!({"tasks": ["robots"]})).await;
    // `Disallow: /$` – nur die Startseite.
    assert_row(
        &result,
        MIXED,
        "PerplexityBot",
        "Partially Blocked",
        "PerplexityBot",
        false,
        1,
        Some("2.50"),
    );
    // `Allow: /$` + `Disallow: /` – alles außer der Startseite.
    assert_row(
        &result,
        MIXED,
        "CCBot",
        "Partially Blocked",
        "CCBot",
        true,
        39,
        Some("97.50"),
    );
    assert_row(
        &result,
        MIXED,
        "GPTBot",
        "Blocked",
        "GPTBot",
        false,
        40,
        Some("100.00"),
    );
}

// spec: AI-121
// acceptance: independent
// Nachtrag 25.11.2026: Host ohne gecrawlte HTML-URL, Startseite gesperrt → `Blocked` (es entscheidet allein die
// Startseite). `User-agent: *` / `Disallow: /` sperrt auch den Crawl selbst.
#[tokio::test]
async fn host_without_crawled_html_and_blocked_homepage_is_blocked() {
    let _g = serial().await;
    let robots = robots_fixture("star-all.txt");
    let (_d, _site, _h, result) = evaluated(
        "s2-star.test",
        "small",
        Some(&robots),
        None,
        |_| {},
        json!({"tasks": ["robots"]}),
    )
    .await;
    assert_row(
        &result,
        "s2-star.test",
        "GPTBot",
        "Blocked",
        "*",
        false,
        0,
        None,
    );
}

// spec: AI-121
// acceptance: independent
// Die Auswertung erzeugt keine zusätzlichen HTTP-Requests: Request-Log der Fixture nach der Auswertung unverändert
// gegenüber dem Stand nach dem Crawl.
#[tokio::test]
async fn evaluation_sends_no_http_request() {
    let _g = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let robots = robots_fixture("mixed40.txt");
    let site = site_for(dir.path(), MIXED, "site40", Some(&robots), None).await;
    let h = crawled(&site, &profile(&site), &format!("http://{MIXED}/"), true).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let before = site.requests().len();
    assert!(before > 40, "Vorbedingung: Crawl hat Requests im Log");
    let result = search_run(&h.app, json!({"tasks": ["robots"]}))
        .await
        .unwrap();
    assert!(!access_rows(&result).is_empty());
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let after = site.requests();
    assert_eq!(
        after.len(),
        before,
        "zusätzliche Requests: {:?}",
        after[before.min(after.len())..]
            .iter()
            .map(|r| format!("{} {}{}", r.method, r.host, r.path_and_query))
            .collect::<Vec<_>>()
    );
}

// spec: AI-121
// acceptance: independent
// Kriterium 3, erster Teil: Host ohne robots.txt (404) → alle Tokens `No robots.txt`.
#[tokio::test]
async fn host_without_robots_txt_is_no_robots_txt_for_all_tokens() {
    let _g = serial().await;
    let (_d, _site, _h, result) = evaluated(
        "s2-none.test",
        "small",
        None,
        None,
        |_| {},
        json!({"tasks": ["robots"]}),
    )
    .await;
    let rows = access_rows(&result);
    assert!(rows.len() >= NON_DEPRECATED.len(), "{rows:?}");
    for r in rows {
        assert_eq!(s(&r, "access"), "No robots.txt", "{r}");
    }
}

const SCENARIO_5XX: &str =
    "[[route]]\nhost = \"s2-5xx.test\"\npath = \"/robots.txt\"\nstatus = 503\n\
     content_type = \"text/plain\"\nbody = \"Service Unavailable\"\n";

// spec: AI-121
// spec: CRAWL-100
// acceptance: independent
// Kriterium 3, zweiter Teil, und Nachtrag 25.11.2026: robots.txt mit 5xx, Einstellung „Host als gesperrt behandeln“ →
// `Access = robots.txt Error`, Startseite gesperrt, `Blocked % = 100.00`.
#[tokio::test]
async fn robots_5xx_with_block_host_policy_is_error_and_fully_blocked() {
    let _g = serial().await;
    let (_d, _site, _h, result) = evaluated(
        "s2-5xx.test",
        "small",
        None,
        Some(SCENARIO_5XX),
        |c| c.robots.unreachable_policy = RobotsUnreachablePolicy::BlockHost,
        json!({"tasks": ["robots"]}),
    )
    .await;
    for (token, _) in NON_DEPRECATED {
        let r = access_row(&result, "s2-5xx.test", token);
        assert_eq!(s(&r, "access"), "robots.txt Error", "{r}");
        assert_eq!(r["homepageAllowed"].as_bool(), Some(false), "{r}");
        assert_eq!(s(&r, "blockedPct"), "100.00", "{r}");
    }
}

// spec: AI-121
// spec: CRAWL-100
// acceptance: independent
// Nachtrag 25.11.2026: `ai-5xx`-Fall mit „Alles erlauben“ → `Access = robots.txt Error`, Startseite erlaubt,
// `Blocked % = 0.00`, keine URL gesperrt.
#[tokio::test]
async fn robots_5xx_with_allow_all_policy_is_error_and_nothing_blocked() {
    let _g = serial().await;
    let (_d, _site, _h, result) = evaluated(
        "s2-5xx.test",
        "small",
        None,
        Some(SCENARIO_5XX),
        |c| c.robots.unreachable_policy = RobotsUnreachablePolicy::AllowAll,
        json!({"tasks": ["robots"]}),
    )
    .await;
    for (token, _) in NON_DEPRECATED {
        let r = access_row(&result, "s2-5xx.test", token);
        assert_eq!(s(&r, "access"), "robots.txt Error", "{r}");
        assert_eq!(r["homepageAllowed"].as_bool(), Some(true), "{r}");
        assert_eq!(r["blockedUrls"].as_u64(), Some(0), "{r}");
        assert_eq!(s(&r, "blockedPct"), "0.00", "{r}");
    }
}

// spec: AI-121
// spec: CRAWL-098
// acceptance: independent
// Kriterium 4: Gruppenauswahl- und Vorrangregeln aus CRAWL-098 mit KI-Tokens (Fixture `rules`, 7 HTML-URLs):
// Token-Vergleich case-insensitiv, gleichnamige Gruppen zusammengeführt, Gruppengrenze über `Sitemap:` hinweg,
// längste Regel gewinnt, Gleichstand → Allow, `*` und `$`, Vergleich inklusive Query, `Disallow:` leer erlaubt alles,
// `*` nur ohne spezifische Gruppe.
#[tokio::test]
async fn crawl_098_group_and_precedence_rules_apply_to_ai_tokens() {
    let _g = serial().await;
    let robots = robots_fixture("rules.txt");
    let host = "s2-rules.test";
    let (_d, site, _h, result) = evaluated(
        host,
        "rules",
        Some(&robots),
        None,
        |_| {},
        json!({"tasks": ["robots"]}),
    )
    .await;
    assert!(
        gets(&site, host, "/q.html?sessionid=1") >= 1,
        "Vorbedingung: URL mit Query gecrawlt"
    );
    // (Token, erwartete Matched Group, gesperrte URLs von 7)
    let cases: [(&str, &str, u64); 9] = [
        ("GPTBot", "GPTBot", 1), // `user-agent: gptbot`, Allow /privat/oeffentlich länger als Disallow /privat/
        ("ClaudeBot", "ClaudeBot", 4), // zwei Gruppen zusammengeführt: /privat/ + /seite
        ("PerplexityBot", "PerplexityBot", 1), // Gruppe mit CCBot über die Sitemap-Zeile hinweg
        ("CCBot", "CCBot", 1),
        ("Applebot", "Applebot", 1), // Gleichstand /seite.html → Allow; /frei sperrt /frei.html
        ("Amazonbot", "Amazonbot", 5), // /*.html$ – nicht die URL mit Query, nicht /
        ("DuckAssistBot", "DuckAssistBot", 1), // /*?sessionid=
        ("YouBot", "YouBot", 0),     // `Disallow:` leer
        ("OAI-SearchBot", "*", 0),   // keine spezifische Gruppe
    ];
    for (token, group, blocked) in cases {
        let r = access_row(&result, host, token);
        assert!(
            s(&r, "matchedGroup").eq_ignore_ascii_case(group),
            "{token}: Matched Group in {r}"
        );
        assert_eq!(r["blockedUrls"].as_u64(), Some(blocked), "{token}: {r}");
        assert_eq!(r["homepageAllowed"].as_bool(), Some(true), "{token}: {r}");
        let want = if blocked == 0 {
            "Allowed"
        } else {
            "Partially Blocked"
        };
        assert_eq!(s(&r, "access"), want, "{token}: {r}");
    }
}

// spec: AI-121
// spec: CRAWL-098
// acceptance: independent
// Kriterium 4 (CRAWL-098: BOM, CRLF, Kommentare, Leerzeichen vor dem Doppelpunkt) und Matched Group `none`: ohne
// spezifische Gruppe und ohne `*` greift keine Gruppe; `Blocked %` mit zwei Nachkommastellen (1 von 3 → 33.33).
#[tokio::test]
async fn bom_crlf_comments_and_no_matching_group() {
    let _g = serial().await;
    let robots: &[u8] =
        b"\xEF\xBB\xBFUser-agent: GPTBot\r\nDisallow: / # alles\r\n\r\n# Kommentar\r\n\
        User-agent : ClaudeBot\r\nDisallow : /a.html\r\n";
    let host = "s2-bom.test";
    let (_d, _site, _h, result) = evaluated(
        host,
        "small",
        Some(robots),
        None,
        |_| {},
        json!({"tasks": ["robots"]}),
    )
    .await;
    assert_row(
        &result,
        host,
        "GPTBot",
        "Blocked",
        "GPTBot",
        false,
        3,
        Some("100.00"),
    );
    assert_row(
        &result,
        host,
        "ClaudeBot",
        "Partially Blocked",
        "ClaudeBot",
        true,
        1,
        Some("33.33"),
    );
    assert_row(
        &result,
        host,
        "OAI-SearchBot",
        "Allowed",
        "none",
        true,
        0,
        Some("0.00"),
    );
}

// spec: AI-121
// acceptance: independent
// Kriterium 5: Kontroll-Tokens (`Google-Extended`, `Applebot-Extended`) werden wie Crawler ausgewertet; die Spalte
// `Note` erklärt bei ihnen, dass sie nur die Verwendung steuern – ein Hinweis, den Crawler-Tokens nicht tragen.
#[tokio::test]
async fn control_tokens_are_evaluated_and_carry_a_note() {
    let _g = serial().await;
    let (_d, _site, _h, result) = mixed(json!({"tasks": ["robots"]})).await;
    let gpt_note = s(&access_row(&result, MIXED, "GPTBot"), "note");
    for token in ["Google-Extended", "Applebot-Extended"] {
        let r = access_row(&result, MIXED, token);
        assert_eq!(s(&r, "category"), "control-token", "{r}");
        assert_eq!(
            s(&r, "access"),
            "Allowed",
            "{token}: wie Crawler (Gruppe *): {r}"
        );
        assert_eq!(s(&r, "matchedGroup"), "*", "{r}");
        let note = s(&r, "note");
        assert!(!note.trim().is_empty(), "{token}: Note leer: {r}");
        assert_ne!(note, gpt_note, "{token}: Note gleich der eines Crawlers");
    }
}

// spec: AI-121
// spec: AI-120
// acceptance: independent
// Auswahl der Tokens, Standard: alle nicht veralteten Tokens des mitgelieferten Katalogs – je Host eine Zeile je Token;
// `anthropic-ai` und `Google-NotebookLM` (veraltet) fehlen. Kategorie und Betreiber wie im Katalog.
#[tokio::test]
async fn default_selection_is_all_non_deprecated_catalog_tokens() {
    let _g = serial().await;
    let (_d, _site, _h, result) = mixed(json!({"tasks": ["robots"]})).await;
    let rows = access_rows(&result);
    let tokens: BTreeSet<String> = rows.iter().map(|r| s(r, "token")).collect();
    assert_eq!(tokens.len(), rows.len(), "eine Zeile je Token: {tokens:?}");
    for (token, category) in NON_DEPRECATED {
        assert!(tokens.contains(token), "{token} fehlt: {tokens:?}");
        assert_eq!(s(&access_row(&result, MIXED, token), "category"), category);
    }
    for token in DEPRECATED {
        assert!(
            !tokens.contains(token),
            "veraltet, nicht in der Standardauswahl: {token}"
        );
    }
    let catalog_defaults: BTreeSet<String> = result["catalog"]
        .as_array()
        .expect("Katalog im Ergebnis")
        .iter()
        .filter(|e| e["deprecated"].as_bool() != Some(true))
        .map(|e| s(e, "token"))
        .collect();
    assert_eq!(tokens, catalog_defaults, "Standard = alle nicht veralteten");
    for (token, operator) in [
        ("Claude-SearchBot", "Anthropic"),
        ("Google-Agent", "Google"),
        ("Amazonbot", "Amazon"),
    ] {
        assert_eq!(s(&access_row(&result, MIXED, token), "operator"), operator);
    }
}

// spec: AI-121
// acceptance: independent
// Auswahl der Tokens (Eingaben/Konfiguration; Nachtrag 28.11.2026: in 1.1 vollständig): eine eigene Auswahl liefert
// genau diese Tokens; auch ein veraltetes Token ist ausdrücklich wählbar.
#[tokio::test]
async fn own_token_selection_limits_the_report() {
    let _g = serial().await;
    let (_d, _site, h, result) = mixed(json!({
        "tasks": ["robots"],
        "tokens": ["GPTBot", "Google-Extended", "anthropic-ai"],
    }))
    .await;
    let tokens: BTreeSet<String> = access_rows(&result).iter().map(|r| s(r, "token")).collect();
    let want: BTreeSet<String> = ["GPTBot", "Google-Extended", "anthropic-ai"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(tokens, want);
    // anthropic-ai hat keine eigene Gruppe → `*`.
    assert_row(
        &result,
        MIXED,
        "anthropic-ai",
        "Allowed",
        "*",
        true,
        0,
        Some("0.00"),
    );
    // Eine neue Auswertung mit Standardauswahl ersetzt die eigene Auswahl.
    let again = search_run(&h.app, json!({"tasks": ["robots"]}))
        .await
        .unwrap();
    assert!(access_rows(&again).len() >= NON_DEPRECATED.len());
}

// spec: OUT-194 [M4]
// spec: AI-121
// acceptance: independent
// Report „AI Crawler Access“ im Exportkatalog und als Datei: Spalten aus AI-121 „Ausgabe“ (ohne Internal-Spalten) plus
// `Note`; Werte wie im Ergebnis (`Blocked %` mit zwei Nachkommastellen).
#[tokio::test]
async fn report_export_has_columns_and_values() {
    let _g = serial().await;
    let (_d, _site, h, result) = mixed(json!({"tasks": ["robots"]})).await;
    let out = tempfile::tempdir().unwrap();
    let (header, rows) = export_access(&h.app, out.path()).await;
    for col in [
        "Host",
        "Token",
        "Operator",
        "Category",
        "Matched Group",
        "Homepage Allowed",
        "Blocked URLs",
        "Blocked %",
        "Access",
        "Matched Rule",
        "Note",
    ] {
        assert!(
            header.iter().any(|h| h == col),
            "Spalte {col} fehlt: {header:?}"
        );
    }
    assert_eq!(
        rows.len(),
        access_rows(&result).len(),
        "eine Zeile je (Host, Token)"
    );
    let recs = records(&header, &rows);
    let find = |token: &str| {
        recs.iter()
            .find(|r| r["Token"] == token && host_matches(&r["Host"], MIXED))
            .unwrap_or_else(|| panic!("Exportzeile {token} fehlt: {recs:?}"))
            .clone()
    };
    let gpt = find("GPTBot");
    assert_eq!(gpt["Access"], "Blocked");
    assert_eq!(gpt["Matched Group"], "GPTBot");
    assert_eq!(gpt["Blocked URLs"], "40");
    assert_eq!(gpt["Blocked %"], "100.00");
    assert!(gpt["Matched Rule"].contains("Disallow: /"), "{gpt:?}");
    let claude = find("ClaudeBot");
    assert_eq!(claude["Access"], "Partially Blocked");
    assert_eq!(claude["Blocked URLs"], "10");
    assert_eq!(claude["Blocked %"], "25.00");
    let oai = find("OAI-SearchBot");
    assert_eq!(oai["Matched Group"], "*");
    assert_eq!(oai["Access"], "Allowed");
    assert_eq!(oai["Blocked %"], "0.00");
    assert!(!find("Google-Extended")["Note"].trim().is_empty());
}

// spec: AI-121
// spec: OUT-194 [M4]
// acceptance: independent
// Schalter „KI (Vorschau)“ (Standard aus, E-2 b): ohne Schalter weder Auswertung noch Report im Exportkatalog; mit
// Schalter beides.
#[tokio::test]
async fn switch_off_hides_evaluation_and_report() {
    let _g = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let robots = robots_fixture("mixed40.txt");
    let site = site_for(dir.path(), MIXED, "site40", Some(&robots), None).await;
    let off = crawled(&site, &profile(&site), &format!("http://{MIXED}/"), false).await;
    assert!(
        search_run(&off.app, json!({"tasks": ["robots"]}))
            .await
            .is_err(),
        "ai.searchRun ohne Schalter abgelehnt"
    );
    let names = report_names(&off.app).await;
    assert!(
        !names.iter().any(|n| is_access_report(n)),
        "Report ohne Schalter gelistet: {names:?}"
    );
    let on = crawled(&site, &profile(&site), &format!("http://{MIXED}/"), true).await;
    let names = report_names(&on.app).await;
    assert!(
        names.iter().any(|n| is_access_report(n)),
        "Report mit Schalter nicht gelistet: {names:?}"
    );
}
