//! Unabhängige Abnahme K4-106 (Plan-ID M4-F02c), Ausgabeweg App/Kern: „in Release 1.1 keine Platzhalter“.
//!
//! Soll laut Spec (05 UI-004, Nachtrag 01.12.2026, Klärung K4-106; dazu UI-004 Nachträge K4-19, K4-89 und 29.11.2026):
//! * Schalter „KI“ an, Crawl der Fixture-Site → genau vier KI-Tabs („AI“ seit 1.2, INTEG-174; „AI Decisions“, „AI
//!   Suggestions“, „AI Search“); „AI Search“ zeigt nur Filter mit Auswertung – nicht die neun Filter aus AI-122, AI-125 und
//!   AI-126; jeder angebotene KI-Filter liefert eine Gesamtzahl (UI-004, Nachtrag 29.11.2026: kein Platzhalter).
//! * „AI:Embeddings“ ist seit 1.2 angeboten (OUT-069). Kein angebotener Bulk-Export „Alle erzeugten Bilder“, „Alle erzeugten Audiodateien“, kein
//!   Bericht „Maßnahmenplan“, „Zugänglichkeit für KI-Crawler“ (AI-125), „AI-Search-Übersicht“ (AI-127); der gebaute
//!   Bericht „AI Crawler Access“ (AI-121) bleibt angeboten. Schalter aus → kein KI-Tab, kein KI-Export (K4-89).
//! * Ein ausgeblendeter Tab, Filter, Export oder Bericht wird beim direkten Abruf wie ein unbekannter Name abgelehnt; es
//!   entsteht keine Datei (Auslegung: „nicht angeboten“ heißt auch nicht über den Namen erreichbar, OUT-203).
//! * Modellwahl und Teilbudgets: nur Aufgaben mit Funktion in 1.1; ein Profil mit Werten für ausgeblendete Aufgaben wird
//!   unverändert gelesen und geschrieben („nichts wird gelöscht“).
//! * Wächter: rot, sobald ein angebotener KI-Tab/-Filter, Export oder Bericht ein Platzhalter ist, und sobald ein
//!   ausgeblendeter keiner mehr ist.
//!
//! Die Schnittstellen (Commands, öffentliche Funktionen von `os_analyze::tabs` und `os_export::catalog`) wurden im Code
//! nachgeschlagen; Erwartungen nur aus der Spec. Hilfen aus `acceptance_s02_support`/`acceptance_s02b_support`
//! (unverändert benutzt): App mit eigenem Einstellungsordner, Schlüsselspeicher im Arbeitsspeicher, Fixture-Site
//! `tests/fixtures/ai/s02b-acceptance/site/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s02_support;
mod acceptance_s02b_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acceptance_s02_support::*;
use acceptance_s02b_support::*;
use os_app::dto::{CmdError, StartScope};
use os_app::App;
use serde_json::{json, Value};

/// Alle KI-Tabs der Spec (UI-004 [M4]).
const AI_TAB_IDS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];
/// Die angebotenen KI-Tabs in der Reihenfolge der Tab-Leiste aus UI-004; „AI“ seit 1.2 (INTEG-174).
const OFFERED_AI_TABS: [&str; 4] = AI_TAB_IDS;
/// Die neun Filter von „AI Search“ ohne Auswertung in 1.1: AI-122 (4), AI-125 (Issue-Filter), AI-126 (4).
const HIDDEN_SEARCH_FILTERS: [&str; 9] = [
    "Blocked For AI Search Bots",
    "Blocked For AI User Fetchers",
    "Blocked For AI Training Only",
    "AI Search Blocked But Training Allowed",
    "Blocked For AI Crawlers By Server",
    "Low Content Without JavaScript",
    "Links Only Via JavaScript",
    "Headings Only Via JavaScript",
    "Structured Data Only Via JavaScript",
];
/// Seit 1.2 angebotener Bulk-Export (OUT-069).
const VECTOR_EXPORT: &str = "AI:Embeddings";
/// Katalognamen der zwei Bulk-Exporte und drei Berichte ohne Funktion (Kennung im Katalog nachgeschlagen).
const HIDDEN_BULK: [&str; 2] = ["AI:All Generated Images", "AI:All Generated Audio"];
const HIDDEN_REPORTS: [&str; 3] = [
    "AI:Action Plan",
    "AI:AI Crawler Accessibility",
    "AI:AI Search Readiness",
];
/// Gemeinsame Fixture mit dem Vitest der Oberfläche.
const CORE_FIXTURE: &str = "tests/fixtures/ai/k4-106-acceptance/core-1.1.json";

/// Ein Name, der einen der fünf ausgeblendeten Exporte/Berichte meint – auch in anderer Schreibweise.
fn is_hidden_export(name: &str) -> bool {
    let n = name.to_lowercase();
    HIDDEN_BULK
        .iter()
        .chain(HIDDEN_REPORTS.iter())
        .any(|h| h.to_lowercase() == n)
        || [
            "generated image",
            "generated audio",
            "action plan",
            "crawler accessibility",
            "search readiness",
            "maßnahmenplan",
            "zugänglichkeit",
        ]
        .iter()
        .any(|k| n.contains(k))
}

/// Gehört der Name `<Tab>:<…>` (oder der Tab selbst) zu einem KI-Tab bzw. zur KI-Gruppe „AI“?
fn is_ai_name(name: &str) -> bool {
    let head = name.split_once(':').map_or(name, |(t, _)| t).trim();
    AI_TAB_IDS.contains(&head)
}

fn tab_ids(tabs: &Value) -> Vec<String> {
    tabs.as_array()
        .unwrap_or_else(|| panic!("catalog.tabs: {tabs}"))
        .iter()
        .filter_map(|t| t["id"].as_str().map(str::to_string))
        .collect()
}

fn tab_filters(tabs: &Value, tab: &str) -> Vec<String> {
    tabs.as_array()
        .into_iter()
        .flatten()
        .find(|t| t["id"].as_str() == Some(tab))
        .unwrap_or_else(|| panic!("Tab {tab} fehlt in catalog.tabs"))["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["id"].as_str().map(str::to_string))
        .collect()
}

/// Namen des Exportkatalogs (`export.catalog`): (Bulk, Berichte).
async fn export_names(app: &App) -> (Vec<String>, Vec<String>) {
    let catalog = call(app, "export.catalog", Value::Null).await;
    let names = |key: &str| -> Vec<String> {
        catalog[key]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|g| g["items"].as_array().cloned().unwrap_or_default())
            .filter_map(|i| i["name"].as_str().map(str::to_string))
            .collect()
    };
    (names("bulk"), names("reports"))
}

/// Zeilen von `catalog.filterCounts` als (Tab, Filter, Zahl).
async fn count_rows(app: &App) -> Vec<(String, String, Option<u64>)> {
    let counts = call(app, "catalog.filterCounts", json!({})).await;
    counts["filters"]
        .as_array()
        .unwrap_or_else(|| panic!("catalog.filterCounts: {counts}"))
        .iter()
        .map(|r| {
            (
                r["tab"].as_str().unwrap_or("").to_string(),
                r["filter"]["id"].as_str().unwrap_or("").to_string(),
                r["filter"]["count"].as_u64(),
            )
        })
        .collect()
}

/// App mit Schalter `on`, Crawl von `b-pop.test` (ohne llms.txt) bis „Fertig“.
async fn crawled_home(on: bool) -> (os_testsite::TestSite, Home) {
    let site = site().await;
    let h = crawl_with(
        &cfg(&site, false),
        "http://b-pop.test/",
        on,
        StartScope::Domain,
    )
    .await;
    (site, h)
}

/// Fehler eines Commands; Operationen werden abgewartet (eine gebaute Ansicht wird einmal neu geöffnet, wie
/// `tab_rows`). `None`, wenn der Command gelingt.
async fn rejection(app: &App, name: &str, args: Value) -> Option<CmdError> {
    for _ in 0..2 {
        match app.dispatch(ctx(), name, args.clone()).await {
            Err(e) => return Some(e),
            Ok(v) => {
                let op = v
                    .get("opId")
                    .and_then(Value::as_str)
                    .or_else(|| v["op"]["opId"].as_str())
                    .map(str::to_string);
                match op {
                    Some(op) => {
                        if let Err(e) = wait_op(app, &op).await {
                            return Some(e);
                        }
                    }
                    None => return None,
                }
            }
        }
    }
    None
}

/// Klasse einer Ablehnung zum Vergleich mit der eines unbekannten Namens: Fehlerklasse, Schlüssel, Feld.
fn class(e: &CmdError) -> (String, String, Option<String>) {
    (
        format!("{:?}", e.code),
        e.message_key.clone(),
        e.field.clone(),
    )
}

fn files_in(dir: &Path) -> Vec<String> {
    fn walk(p: &Path, out: &mut Vec<String>) {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                let path = e.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path.to_string_lossy().into_owned());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out
}

fn view_spec(tab: &str, filter: &str) -> Value {
    json!({"spec": {"kind": "tab", "tab": tab, "filter": filter, "search": null, "sort": [], "segment": null, "compare": null},
           "columns": ["Address"]})
}

// spec: UI-004 [M4]
// spec: AI-123 [M4]
// acceptance: independent
// Schalter an, Crawl der Fixture-Site: genau vier KI-Tabs (seit 1.2 mit „AI“, INTEG-174) in der Reihenfolge der Tab-Leiste; „AI Search“ bietet nur
// „All“ und die vier llms.txt-Filter (AI-123) an, keinen der neun Filter ohne Auswertung; nach der llms.txt-Prüfung
// liefert jeder angebotene Filter eine echte Auswertung (Zählwert = Zeilen der Ansicht, `Missing llms.txt` = Startseite);
// jeder Filter jedes angebotenen KI-Tabs hat eine Gesamtzahl, keinen Platzhalter.
#[tokio::test]
async fn switch_on_shows_four_ai_tabs_and_only_evaluated_ai_search_filters() {
    let _g = serial().await;
    let (_site, h) = crawled_home(true).await;

    let tabs = call(&h.app, "catalog.tabs", Value::Null).await;
    let ai: Vec<String> = tab_ids(&tabs)
        .into_iter()
        .filter(|id| AI_TAB_IDS.contains(&id.as_str()))
        .collect();
    assert_eq!(ai, OFFERED_AI_TABS, "KI-Tabs der Tab-Leiste");

    let mut offered_search: Vec<String> = vec!["All".into()];
    offered_search.extend(LLMS_FILTERS.iter().map(|f| f.to_string()));
    assert_eq!(
        tab_filters(&tabs, TAB),
        offered_search,
        "Filter von „AI Search“ in catalog.tabs"
    );
    for f in HIDDEN_SEARCH_FILTERS {
        assert!(
            !filter_listed(&h.app, TAB, f).await,
            "{f} in catalog.filterCounts angeboten"
        );
    }

    // Echte Auswertung: llms.txt-Prüfung (b-pop.test hat keine llms.txt → 404).
    search_run(&h.app, json!({"tasks": ["llms"]}))
        .await
        .unwrap_or_else(|e| panic!("ai.searchRun llms: {e:?}"));
    for f in std::iter::once("All").chain(LLMS_FILTERS) {
        let count = filter_count(&h.app, TAB, f).await;
        let (_, _, total) = tab_rows(&h.app, f, &["Address"]).await;
        assert_eq!(
            count,
            Some(total),
            "{f}: Zählwert {count:?} statt Auswertung ({total} Zeilen)"
        );
    }
    assert_eq!(
        addresses(&h.app, "Missing llms.txt").await,
        ["http://b-pop.test/"],
        "Missing llms.txt wertet aus"
    );

    let rows = count_rows(&h.app).await;
    let ai_rows: Vec<_> = rows
        .iter()
        .filter(|(t, ..)| AI_TAB_IDS.contains(&t.as_str()))
        .collect();
    assert_eq!(
        tab_filters(&tabs, "AI"),
        ["All", "Errors"],
        "Filter von „AI“ ohne eigene Prompts"
    );
    for (tab, filter, count) in &ai_rows {
        assert!(
            count.is_some(),
            "{tab}:{filter} ohne Gesamtzahl (Platzhalter)"
        );
    }
    for tab in OFFERED_AI_TABS {
        assert!(
            ai_rows.iter().any(|(t, ..)| t == tab),
            "{tab} fehlt in catalog.filterCounts"
        );
    }
}

// spec: UI-004 [M4]
// spec: AI-070 [M4]
// acceptance: independent
// Auslegung des Prüfers (Unklarheit U2 im Bericht): Der Grundsatz „zeigt Release 1.1 nur KI-Oberfläche, die in 1.1 gebaut
// ist“ gilt auch für die Element-Filter des Tabs „AI Suggestions“ (AI-070). Ein Element-Filter steht nur dann im Angebot,
// wenn die zugehörige Vorschlagsaufgabe in der Modellwahl angeboten ist (H1 ↔ `suggest-h1`, AI-074; Alt Text ↔
// `suggest-alt`, AI-073) – sonst kann der Filter in 1.1 nie eine Zeile haben.
#[tokio::test]
async fn ai_suggestions_offers_element_filters_only_for_offered_tasks() {
    let _g = serial().await;
    let (_site, h) = crawled_home(true).await;
    let tabs = call(&h.app, "catalog.tabs", Value::Null).await;
    let filters = tab_filters(&tabs, "AI Suggestions");
    let view = call(&h.app, "ai.settingsGet", Value::Null).await;
    let offered: BTreeSet<String> = view["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("ai.settingsGet: {view}"))
        .iter()
        .filter(|r| r["offered"] == json!(true))
        .filter_map(|r| r["task"].as_str().map(str::to_string))
        .collect();
    let mut mismatches = Vec::new();
    for (filter, task) in [
        ("Titles", "suggest-title"),
        ("Meta Descriptions", "suggest-meta"),
        ("H1", "suggest-h1"),
        ("Alt Text", "suggest-alt"),
    ] {
        let listed = filters.iter().any(|f| f == filter);
        if listed != offered.contains(task) {
            mismatches.push(format!(
                "Filter „{filter}“ angeboten = {listed}, Aufgabe {task} angeboten = {}",
                offered.contains(task)
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "AI Suggestions: Element-Filter ohne Funktion in 1.1: {mismatches:?} (Filter {filters:?})"
    );
}

// spec: UI-004 [M4]
// spec: AI-121 [M4]
// acceptance: independent
// Exportkatalog: Schalter an → „AI:Embeddings“ (seit 1.2, OUT-069) und „AI Crawler Access“ angeboten, keiner der fünf
// ausgeblendeten Exporte/Berichte;
// Schalter aus (zur Laufzeit) → kein KI-Tab in catalog.tabs/filterCounts, kein KI-Export, kein KI-Bericht (K4-89).
#[tokio::test]
async fn export_catalog_hides_the_five_placeholders_and_switch_off_hides_all_ai() {
    let _g = serial().await;
    let (_site, h) = crawled_home(true).await;

    let (bulk, reports) = export_names(&h.app).await;
    let hidden: Vec<&String> = bulk
        .iter()
        .chain(reports.iter())
        .filter(|n| is_hidden_export(n))
        .collect();
    assert!(
        hidden.is_empty(),
        "ausgeblendete Einträge im Exportkatalog: {hidden:?}"
    );
    assert!(
        bulk.iter().any(|n| n == VECTOR_EXPORT),
        "{VECTOR_EXPORT} fehlt: {bulk:?}"
    );
    assert!(
        reports.iter().any(|n| is_access_report(n)),
        "„AI Crawler Access“ fehlt: {reports:?}"
    );
    assert!(
        !bulk
            .iter()
            .chain(reports.iter())
            .any(|n| n.starts_with("AI:All") || n.starts_with("AI:Errors")),
        "Namen des Tabs „AI“ im Exportkatalog"
    );

    set_preview(&h.app, false).await;
    let tabs = call(&h.app, "catalog.tabs", Value::Null).await;
    let ai: Vec<String> = tab_ids(&tabs)
        .into_iter()
        .filter(|id| AI_TAB_IDS.contains(&id.as_str()))
        .collect();
    assert!(ai.is_empty(), "Schalter aus: KI-Tabs {ai:?}");
    let rows = count_rows(&h.app).await;
    assert!(
        !rows.iter().any(|(t, ..)| AI_TAB_IDS.contains(&t.as_str())),
        "Schalter aus: KI-Filter in catalog.filterCounts"
    );
    let (bulk, reports) = export_names(&h.app).await;
    let ai: Vec<&String> = bulk
        .iter()
        .chain(reports.iter())
        .filter(|n| is_ai_name(n) || is_hidden_export(n))
        .collect();
    assert!(ai.is_empty(), "Schalter aus: KI-Exporte {ai:?}");
}

// spec: UI-004 [M4]
// spec: OUT-203
// acceptance: independent
// Direkter Abruf per Name (Schalter an): Der Tab „AI“ öffnet sich und „AI:Embeddings“ ist ein bekannter Export (beides
// seit 1.2); die neun Filter von „AI Search“, die zwei übrigen Bulk-Exporte und drei Berichte werden wie ein unbekannter Name abgelehnt (gleiche Fehlerklasse, gleicher Schlüssel, gleiches Feld);
// keine Datei im Zielordner (auch nicht nur mit Kopfzeile), auch nicht über den Sammelexport.
#[tokio::test]
async fn hidden_names_are_rejected_like_unknown_names_and_write_no_file() {
    let _g = serial().await;
    let (_site, h) = crawled_home(true).await;
    let out = tempfile::tempdir().unwrap();
    let dir = out.path().to_string_lossy().into_owned();

    rejection(&h.app, "view.open", view_spec("K4106 Unknown Tab", "All"))
        .await
        .expect("unbekannter Tab abgelehnt");
    for (tab, filter) in [("AI", "All"), ("AI", "Errors")] {
        let e = rejection(&h.app, "view.open", view_spec(tab, filter)).await;
        assert!(e.is_none(), "{tab}:{filter}: {e:?}");
    }
    let unknown_filter = rejection(&h.app, "view.open", view_spec(TAB, "K4106 Unknown Filter"))
        .await
        .expect("unbekannter Filter abgelehnt");
    for f in HIDDEN_SEARCH_FILTERS {
        let e = rejection(&h.app, "view.open", view_spec(TAB, f))
            .await
            .unwrap_or_else(|| panic!("view.open AI Search:{f} gelingt"));
        assert_eq!(class(&e), class(&unknown_filter), "AI Search:{f}: {e:?}");
    }

    let args =
        |name: &str| json!({"name": name, "dir": dir, "format": "csv", "singleWorkbook": false});
    for (command, hidden, unknown) in [
        ("export.bulk", &HIDDEN_BULK[..], "AI:K4106 Unknown Export"),
        (
            "export.report",
            &HIDDEN_REPORTS[..],
            "AI:K4106 Unknown Report",
        ),
    ] {
        let reference = rejection(&h.app, command, args(unknown))
            .await
            .unwrap_or_else(|| panic!("{command} {unknown} gelingt"));
        if command == "export.bulk" {
            // Der Crawl hat keine Embeddings: Der Export nennt den Grund, statt den Namen nicht zu kennen.
            let e = rejection(&h.app, command, args(VECTOR_EXPORT)).await;
            assert_ne!(e.map(|e| class(&e)), Some(class(&reference)));
        }
        for name in hidden {
            let e = rejection(&h.app, command, args(name))
                .await
                .unwrap_or_else(|| panic!("{command} {name} gelingt"));
            assert_eq!(class(&e), class(&reference), "{command} {name}: {e:?}");
            let text = format!("{:?}", e.args);
            for other in HIDDEN_BULK.iter().chain(HIDDEN_REPORTS.iter()) {
                if other != name {
                    assert!(
                        !text.contains(other),
                        "{command} {name}: Vorschlag nennt {other}"
                    );
                }
            }
        }
    }
    let multi = |kind: &str, name: &str| {
        json!({"items": [{"kind": kind, "name": name}], "format": "csv", "dir": dir,
               "singleWorkbook": false, "skipEmpty": false})
    };
    for (kind, hidden, unknown) in [
        ("bulk", &HIDDEN_BULK[..], "AI:K4106 Unknown Export"),
        ("report", &HIDDEN_REPORTS[..], "AI:K4106 Unknown Report"),
    ] {
        let reference = rejection(&h.app, "export.multi", multi(kind, unknown))
            .await
            .map(|e| class(&e));
        for name in hidden {
            let e = rejection(&h.app, "export.multi", multi(kind, name))
                .await
                .map(|e| class(&e));
            assert_eq!(
                e, reference,
                "export.multi {kind} {name} anders als ein unbekannter Name"
            );
        }
    }
    assert_eq!(
        files_in(out.path()),
        Vec::<String>::new(),
        "Dateien im Zielordner"
    );
}

// spec: UI-004 [M4]
// spec: AI-011 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// Modellwahl/Teilbudgets: Die Zeilen der Modellwahl kennzeichnen das Angebot (`offered`); angeboten sind die Aufgaben mit
// Funktion: `decision` (AI-039), `suggest-title` (AI-071), `suggest-meta` (AI-072), seit 1.2 `decision-vision` (AI-056),
// `suggest-h1` (AI-074), `suggest-alt` (AI-073), `redirect-confirm` (AI-082), `link-anchor` (AI-091), `audit-summary` (AI-106) und `embedding` (INTEG-180); nicht angeboten die übrigen zwei. Ein Profil mit Werten für ausgeblendete
// Aufgaben (Modell, Parameter, Teilbudgets, Regel (6)) wird gespeichert, gelesen, geprüft, mit einer Änderung an einer
// angebotenen Aufgabe wieder gespeichert, exportiert, importiert und gelesen – die Werte bleiben unverändert.
#[tokio::test]
async fn task_rows_mark_the_offer_and_profiles_keep_values_of_hidden_tasks() {
    let _g = serial().await;
    let h = home(true);

    let view = call(&h.app, "ai.settingsGet", Value::Null).await;
    let rows = view["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("ai.settingsGet: {view}"));
    assert_eq!(rows.len(), 12, "alle zwölf Aufgaben (AI-011)");
    let offered: BTreeMap<String, bool> = rows
        .iter()
        .map(|r| {
            (
                r["task"].as_str().unwrap_or("").to_string(),
                r["offered"]
                    .as_bool()
                    .unwrap_or_else(|| panic!("Zeile ohne Kennzeichen „offered“: {r}")),
            )
        })
        .collect();
    // `decision-vision` seit 1.2 angeboten (Bildfragen, AI-030 Nachtrag 22.12.2026; umgeschrieben mit Ja des Nutzers vom
    // 22.12.2026, K2-63); Aufgaben ohne Funktion bleiben ausgeblendet.
    for t in [
        "decision",
        "decision-vision",
        "suggest-title",
        "suggest-meta",
        "suggest-h1",
        "suggest-alt",
        "redirect-confirm",
        "link-anchor",
        "audit-summary",
        "embedding",
    ] {
        assert_eq!(offered.get(t), Some(&true), "{t} angeboten: {offered:?}");
    }
    for t in ["ask-sql", "llms-summary"] {
        assert_eq!(
            offered.get(t),
            Some(&false),
            "{t} ausgeblendet: {offered:?}"
        );
    }

    // Profil mit Werten für eine ausgeblendete Aufgabe (`ask-sql`) und für die seit 1.2 angebotenen.
    let dto = call(&h.app, "config.get", Value::Null).await;
    let mut cfg: os_model::CrawlConfig =
        serde_json::from_value(dto["config"].clone()).expect("CrawlConfig aus config.get");
    let ask = os_model::TaskModelConfig {
        model: Some(os_model::ModelChoice {
            provider: "anthropic".into(),
            model: "claude-sonnet-5-5".into(),
            endpoint: "messages".into(),
        }),
        max_tokens: Some(3000),
        effort: Some("low".into()),
        max_input_chars: Some(12_000),
        ..Default::default()
    };
    let alt = os_model::TaskModelConfig {
        max_tokens: Some(900),
        temperature: Some(0.3),
        ..Default::default()
    };
    let embedding = os_model::TaskModelConfig {
        model: Some(os_model::ModelChoice {
            provider: "openai".into(),
            model: "text-embedding-3-small".into(),
            endpoint: "embeddings".into(),
        }),
        ..Default::default()
    };
    let vision = os_model::TaskModelConfig {
        max_tokens: Some(777),
        ..Default::default()
    };
    let hidden_tasks: BTreeMap<String, os_model::TaskModelConfig> = [
        ("ask-sql", ask),
        ("suggest-alt", alt),
        ("embedding", embedding),
        ("decision-vision", vision),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    cfg.ai.tasks.extend(hidden_tasks.clone());
    let hidden_budgets: BTreeMap<String, os_model::budget::MicroUsd> = [
        ("ask-sql", 700_000),
        ("embedding", 300_000),
        ("suggest-h1", 250_000),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), os_model::budget::MicroUsd(v)))
    .collect();
    let ai_budgets = cfg.ai.budget.tasks.entry("ai".into()).or_default();
    ai_budgets.extend(hidden_budgets.clone());
    ai_budgets.insert("decision".into(), os_model::budget::MicroUsd(1_000_000));
    cfg.ai.suggestions.rules.style = os_model::DefaultOn(false);

    let save = |cfg: &os_model::CrawlConfig, name: &str| {
        json!({"name": name, "overwrite": true, "config": {
            "schemaVersion": dto["schemaVersion"], "generator": dto["generator"],
            "config": serde_json::to_value(cfg).unwrap()}})
    };
    let check = |loaded: &Value, step: &str| {
        let c: os_model::CrawlConfig =
            serde_json::from_value(loaded["config"].clone()).expect("CrawlConfig aus profile.load");
        for (task, want) in &hidden_tasks {
            assert_eq!(c.ai.tasks.get(task), Some(want), "{step}: ai.tasks.{task}");
        }
        let budgets = c.ai.budget.tasks.get("ai").cloned().unwrap_or_default();
        for (task, want) in &hidden_budgets {
            assert_eq!(budgets.get(task), Some(want), "{step}: Teilbudget {task}");
        }
        assert_eq!(
            c.ai.suggestions.rules.style,
            os_model::DefaultOn(false),
            "{step}: Regel (6)"
        );
        c
    };

    call(&h.app, "profile.save", save(&cfg, "k4106")).await;
    let loaded = call(&h.app, "profile.load", json!({"name": "k4106"})).await;
    let mut cfg2 = check(&loaded, "gespeichert und gelesen");

    // Prüfung wie die Konfigurationsseite: der Entwurf wird angenommen, die ausgeblendeten Zeilen tragen die Werte.
    let checked = call(
        &h.app,
        "ai.settingsSet",
        json!({"ai": serde_json::to_value(&cfg2.ai).unwrap()}),
    )
    .await;
    let rows = checked["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("ai.settingsSet: {checked}"));
    let ask_row = rows
        .iter()
        .find(|r| r["task"] == json!("ask-sql"))
        .expect("Zeile ask-sql");
    assert_eq!(ask_row["offered"], json!(false), "ask-sql ausgeblendet");
    assert_eq!(
        ask_row["model"]["model"],
        json!("claude-sonnet-5-5"),
        "ask-sql: gespeichertes Modell gelesen"
    );

    // Änderung an einer angebotenen Aufgabe speichern, exportieren, importieren.
    cfg2.ai
        .tasks
        .entry("decision".into())
        .or_default()
        .max_tokens = Some(640);
    cfg2.ai
        .budget
        .tasks
        .entry("ai".into())
        .or_default()
        .insert("decision".into(), os_model::budget::MicroUsd(1_200_000));
    call(&h.app, "profile.save", save(&cfg2, "k4106")).await;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("k4106back.osconfig");
    call(
        &h.app,
        "profile.export",
        json!({"name": "k4106", "path": file.to_string_lossy()}),
    )
    .await;
    call(
        &h.app,
        "profile.import",
        json!({"path": file.to_string_lossy()}),
    )
    .await;
    let back = call(&h.app, "profile.load", json!({"name": "k4106back"})).await;
    let c = check(&back, "exportiert und importiert");
    assert_eq!(
        c.ai.tasks.get("decision").and_then(|t| t.max_tokens),
        Some(640),
        "Änderung an decision"
    );
    assert_eq!(
        c.ai.budget
            .tasks
            .get("ai")
            .and_then(|m| m.get("decision"))
            .copied(),
        Some(os_model::budget::MicroUsd(1_200_000)),
        "Teilbudget decision"
    );
}

// spec: UI-004 [M4]
// acceptance: independent
// Wächter: kein angebotener KI-Tab, KI-Filter, Bulk-Export oder Bericht ist ein Platzhalter (Tab: Grundmenge `0`,
// Filter: Prädikat `0`, Export: schreibt nur die Kopfzeile); die ausgeblendeten sind registriert und noch Platzhalter.
// Wird ein ausgeblendeter gebaut, wird der Test rot (dann gehört er ins Angebot, „Mit dem Bau … erscheint der Eintrag
// wieder“).
#[test]
fn guard_offered_ai_entries_are_built_and_hidden_ones_are_still_placeholders() {
    let offered = os_analyze::tabs::all();
    let registered = os_analyze::tabs::all_registered();
    for t in offered.iter().filter(|t| AI_TAB_IDS.contains(&t.id)) {
        assert!(
            !t.is_stub(),
            "angebotener KI-Tab {} ist ein Platzhalter",
            t.id
        );
        for f in &t.filters {
            assert!(
                !f.is_stub(),
                "angebotener Filter {}:{} ist ein Platzhalter",
                t.id,
                f.id
            );
        }
    }
    let offered_ai: Vec<&str> = offered
        .iter()
        .map(|t| t.id)
        .filter(|id| AI_TAB_IDS.contains(id))
        .collect();
    assert_eq!(offered_ai, OFFERED_AI_TABS, "angebotene KI-Tabs");
    let ai = registered
        .iter()
        .find(|t| t.id == "AI")
        .expect("Tab „AI“ registriert");
    assert!(!ai.is_stub(), "Tab „AI“ ist wieder ein Platzhalter");
    let search = registered
        .iter()
        .find(|t| t.id == TAB)
        .expect("AI Search registriert");
    for f in HIDDEN_SEARCH_FILTERS {
        let def = search
            .filters
            .iter()
            .find(|d| d.id == f)
            .unwrap_or_else(|| panic!("{f} nicht registriert"));
        assert!(def.is_stub(), "{f} ist kein Platzhalter mehr");
    }

    use os_export::catalog::{self, ExportKind};
    for e in catalog::bulk_tables()
        .into_iter()
        .chain(os_export::reports::report_tables())
    {
        assert!(
            !catalog::is_placeholder(e),
            "angebotener Eintrag {} schreibt nur die Kopfzeile",
            e.name
        );
    }
    let placeholders: BTreeSet<&str> = catalog::placeholder_tables()
        .iter()
        .map(|e| e.name)
        .collect();
    let hidden: BTreeSet<&str> = HIDDEN_BULK
        .iter()
        .chain(HIDDEN_REPORTS.iter())
        .copied()
        .collect();
    assert_eq!(placeholders, hidden, "registrierte ausgeblendete Einträge");
    for e in catalog::placeholder_tables() {
        assert!(
            catalog::is_placeholder(e),
            "{} ist kein Platzhalter mehr",
            e.name
        );
    }
    let listed: Vec<String> = catalog::list(ExportKind::Bulk)
        .into_iter()
        .chain(catalog::list(ExportKind::Report))
        .chain(catalog::list(ExportKind::Tab))
        .collect();
    let leaked: Vec<&String> = listed
        .iter()
        .filter(|n| {
            is_hidden_export(n)
                || HIDDEN_SEARCH_FILTERS
                    .iter()
                    .any(|f| n.as_str() == format!("{TAB}:{f}"))
        })
        .collect();
    assert!(
        leaked.is_empty(),
        "Katalog nennt Ausgeblendetes: {leaked:?}"
    );
    assert!(catalog::resolve(ExportKind::Bulk, VECTOR_EXPORT).is_ok());
    for name in ["AI:All", "AI:Errors", VECTOR_EXPORT] {
        assert!(listed.iter().any(|n| n == name), "{name} fehlt: {listed:?}");
    }
    for name in HIDDEN_BULK {
        assert!(
            catalog::resolve(ExportKind::Bulk, name).is_err(),
            "{name} auflösbar"
        );
    }
    for name in HIDDEN_REPORTS {
        assert!(
            catalog::resolve(ExportKind::Report, name).is_err(),
            "{name} auflösbar"
        );
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// Gemeinsame Fixture mit dem Vitest der Oberfläche: Der echte Kern liefert bei Schalter an (Crawl b-pop.test) genau die
// KI-Tabs mit ihren Filtern, die KI-Einträge des Exportkatalogs und die Kennzeichen der Modellwahl aus
// `tests/fixtures/ai/k4-106-acceptance/core-1.1.json`. So prüft der Vitest die Oberfläche mit den Daten des Kerns.
#[tokio::test]
async fn shared_fixture_matches_the_core() {
    let _g = serial().await;
    let (_site, h) = crawled_home(true).await;
    let tabs = call(&h.app, "catalog.tabs", Value::Null).await;
    let ai_tabs: Vec<Value> = tab_ids(&tabs)
        .into_iter()
        .filter(|id| AI_TAB_IDS.contains(&id.as_str()))
        .map(|id| json!({"id": id, "filters": tab_filters(&tabs, &id)}))
        .collect();
    let (bulk, reports) = export_names(&h.app).await;
    let ai = |names: Vec<String>| -> Vec<String> {
        names.into_iter().filter(|n| is_ai_name(n)).collect()
    };
    let view = call(&h.app, "ai.settingsGet", Value::Null).await;
    let tasks: Vec<Value> = view["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("ai.settingsGet: {view}"))
        .iter()
        .map(|r| json!({"task": r["task"], "offered": r["offered"]}))
        .collect();
    let actual = json!({
        "aiTabs": ai_tabs,
        "aiExports": {"bulk": ai(bulk), "reports": ai(reports)},
        "tasks": tasks,
    });
    let mut fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(repo_file(CORE_FIXTURE)).unwrap()).unwrap();
    fixture.as_object_mut().unwrap().remove("_comment");
    assert_eq!(
        fixture,
        actual,
        "Fixture weicht vom Kern ab; Kern liefert:\n{}",
        serde_json::to_string_pretty(&actual).unwrap()
    );
}
