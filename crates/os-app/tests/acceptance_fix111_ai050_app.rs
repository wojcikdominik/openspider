// acceptance: independent
//! Unabhängige Abnahme Fix 1.1.1, Befund A4-17 – 08 AI-050, Nachtrag 09.12.2026 „Startseite hat Vorrang“, Kriterium 2, mit
//! AI-031 („Nach einem App-Update mit neuer Bibliotheksversion zeigt ein vorhandener Crawl weiter die alten Ergebnisse mit
//! Hinweis „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“; erst „Neu analysieren“ sendet Requests.“).
//!
//! Aufbau der Crawl-Datei „aus der alten App“: Crawl der Fixture-Site `tests/fixtures/ai/site/` mit der Systemfrage
//! `page-type` und „KI-Analyse starten“ gegen den ai-mock; danach werden die gespeicherte Fragenkopie und die Antworten auf
//! die Fassung 1.0.0 gesetzt (Kopie `tests/fixtures/ai/fix111-acceptance/page-type-1.0.0.question.json`) und der Cache der
//! Datei geleert – so, als hätte 1.1.0 die Datei mit der Frage 1.0.0 analysiert. Die neu gestartete App (Bibliothek 1.1.0)
//! öffnet die Datei. Erwartungen nur aus der Spec; Hilfen aus `acceptance_d05_support` (unverändert benutzt).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeMap;
use std::time::Duration;

use acceptance_d05_support::*;
use os_ai::decisions::format::{self, Version};
use os_ai::decisions::library::{self, record_used, update_notice};
use os_model::CrawlState;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

const Q: &str = "page-type";
const NAME: &str = "AI Page Type";
const VERSION_COL: &str = "AI Page Type Version";
const STATUS_COL: &str = "AI Page Type Status";
/// Eindeutiges Stück des neuen Wortlauts (ohne Anführungszeichen, damit es im JSON-Text unverändert steht).
const NEW_WORDING: &str =
    "First check the address: the entry page of the website, whose address has no path beyond";

/// Zeilen des Tabs „AI Decisions“: Adresse → (Wert, Version, Status).
async fn decisions(app: &os_app::App) -> BTreeMap<String, (Value, Value, Value)> {
    let cols = vec!["Address", NAME, VERSION_COL, STATUS_COL];
    let spec = json!({"kind": "tab", "tab": "AI Decisions", "filter": "All", "search": null,
        "sort": [{"column": "Address", "dir": "asc"}], "segment": null, "compare": null});
    let mut h = call(app, "view.open", json!({"spec": spec, "columns": cols})).await;
    if h["state"] == "building" {
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = wait_op(app, op).await;
        }
        h = call(app, "view.open", json!({"spec": spec, "columns": cols})).await;
    }
    let rows = call(
        app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 500, "columns": cols}),
    )
    .await;
    let _ = try_call(app, "view.close", json!({"viewId": h["viewId"]})).await;
    let names: Vec<String> = rows["columns"]
        .as_array()
        .unwrap_or_else(|| panic!("Spalten: {rows}"))
        .iter()
        .map(|c| c.as_str().unwrap_or_default().to_string())
        .collect();
    let at = |n: &str| {
        names
            .iter()
            .position(|c| c == n)
            .unwrap_or_else(|| panic!("Spalte {n} fehlt: {names:?}"))
    };
    let (a, v, ver, st) = (at("Address"), at(NAME), at(VERSION_COL), at(STATUS_COL));
    rows["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r[a].as_str().unwrap_or_default().to_string(),
                (r[v].clone(), r[ver].clone(), r[st].clone()),
            )
        })
        .collect()
}

/// Erster Wert der Spalte `<Q> Version` aufsteigend bzw. absteigend sortiert (wie die Oberfläche den Hinweis ermittelt).
async fn version_bounds(app: &os_app::App) -> Vec<String> {
    let mut out = Vec::new();
    for dir in ["asc", "desc"] {
        let spec = json!({"kind": "tab", "tab": "AI Decisions", "filter": "All", "search": null,
            "sort": [{"column": VERSION_COL, "dir": dir}], "segment": null, "compare": null});
        let mut h = call(
            app,
            "view.open",
            json!({"spec": spec, "columns": [VERSION_COL]}),
        )
        .await;
        if h["state"] == "building" {
            if let Some(op) = h["op"]["opId"].as_str() {
                let _ = wait_op(app, op).await;
            }
            h = call(
                app,
                "view.open",
                json!({"spec": spec, "columns": [VERSION_COL]}),
            )
            .await;
        }
        let rows = call(
            app,
            "view.rows",
            json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 1, "columns": [VERSION_COL]}),
        )
        .await;
        let _ = try_call(app, "view.close", json!({"viewId": h["viewId"]})).await;
        if let Some(v) = rows["cells"][0][0].as_str() {
            out.push(v.to_string());
        }
    }
    out
}

fn stored_question_versions(path: &std::path::Path) -> Vec<String> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare("SELECT version FROM ai_questions WHERE id = ?1 ORDER BY version")
        .unwrap();
    let rows = stmt
        .query_map([Q], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

fn old_definition() -> format::QuestionDef {
    let text = std::fs::read_to_string(repo_file(
        "tests/fixtures/ai/fix111-acceptance/page-type-1.0.0.question.json",
    ))
    .unwrap();
    format::parse(&text).expect("Fassung 1.0.0 gültig")
}

/// Setzt die Antworten und die Fragenkopie der Datei auf die Fassung 1.0.0 und leert den Cache (Crawl „aus der alten App“).
fn downgrade_to_1_0_0(path: &std::path::Path) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let conn = f.conn();
    record_used(conn, &old_definition()).expect("Kopie 1.0.0 in ai_questions");
    conn.execute(
        "UPDATE ai_answers SET question_version = '1.0.0' WHERE question_id = ?1",
        [Q],
    )
    .unwrap();
    conn.execute(
        "DELETE FROM ai_questions WHERE id = ?1 AND version <> '1.0.0'",
        [Q],
    )
    .unwrap();
    conn.execute("DELETE FROM ai_cache", []).unwrap();
    drop(f);
}

// spec: AI-050 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// Kriterium 2: Crawl-Datei mit Antworten der Version 1.0.0, App mit Bibliotheksversion 1.1.0 → die alten Ergebnisse bleiben
// sichtbar, der Hinweis nennt `1.0.0 → 1.1.0`, ohne „Neu analysieren“ entsteht kein Request; „Neu analysieren“ (Lauf nur für
// `page-type`) sendet Requests mit dem Wortlaut 1.1.0.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ai050_old_answers_stay_visible_with_update_hint_and_no_request() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![Q.to_string()];
    cfg.ai.auto_run.0 = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let path = crawl_path(&h.app);

    // Vorbedingung: die App analysiert mit der Fassung 1.1.0 und sendet deren Wortlaut.
    let first = decisions(&h.app).await;
    assert!(
        first.values().any(|(_, _, s)| s == "Success"),
        "Vorbedingung: Ergebnisse von page-type: {:?}",
        statuses(&path, Q)
    );
    assert!(
        first
            .values()
            .filter(|(_, _, s)| s == "Success")
            .all(|(_, v, _)| v == "1.1.0"),
        "Version 1.1.0 nach dem Lauf: {first:?}"
    );
    let sent = mock.decisions();
    assert!(!sent.is_empty(), "Decisions-Requests");
    assert!(
        sent.iter()
            .all(|r| body(r).to_string().contains(NEW_WORDING)),
        "jeder Request trägt den Wortlaut 1.1.0"
    );
    assert_eq!(stored_question_versions(&path), vec!["1.1.0".to_string()]);

    close(&h.app).await;
    downgrade_to_1_0_0(&path);
    assert_eq!(stored_question_versions(&path), vec!["1.0.0".to_string()]);

    // „Neue App“ (Bibliothek 1.1.0) öffnet die Datei der alten Analyse.
    let h = h.restart();
    let requests = mock.provider_requests();
    open(&h.app, &path).await;
    wait_state(&h.app, CrawlState::Completed, Duration::from_secs(30)).await;

    let shown = decisions(&h.app).await;
    let expected: BTreeMap<String, (Value, Value, Value)> = first
        .iter()
        .map(|(a, (v, ver, s))| {
            let ver = if ver.is_string() && ver != "" {
                Value::from("1.0.0")
            } else {
                ver.clone()
            };
            (a.clone(), (v.clone(), ver, s.clone()))
        })
        .collect();
    assert_eq!(shown, expected, "alte Ergebnisse sichtbar, Version 1.0.0");
    assert!(
        shown
            .values()
            .any(|(v, _, _)| v.as_str().is_some_and(|s| !s.is_empty())),
        "es gibt sichtbare Werte: {shown:?}"
    );

    // Hinweis: gespeichert 1.0.0, Systemfrage der App 1.1.0 → „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“.
    assert_eq!(version_bounds(&h.app).await, vec!["1.0.0", "1.0.0"]);
    let system = library::bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == Q)
        .expect("Systemfrage page-type");
    assert_eq!(system.version, Version::new(1, 1, 0));
    assert_eq!(
        update_notice(Version::new(1, 0, 0), system.version).as_deref(),
        Some("Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?")
    );

    // Ohne „Neu analysieren“ kein Request – auch nicht nach einer Weile und nach erneutem Lesen der Ansicht.
    for _ in 0..20 {
        let _ = os_app::session::poll(&h.app).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = decisions(&h.app).await;
    assert_eq!(
        mock.provider_requests(),
        requests,
        "kein Request ohne „Neu analysieren“"
    );
    // Die Datei behält die Fassung, mit der sie analysiert wurde.
    assert_eq!(stored_question_versions(&path), vec!["1.0.0".to_string()]);

    // „Neu analysieren“ (Lauf nur für die aktualisierte Frage) sendet Requests mit dem Wortlaut 1.1.0.
    let before = mock.decisions().len();
    outcome(
        &h.app,
        "ai.decisionsRun",
        json!({"confirmed": true, "tasks": [Q], "selection": "open", "sample": null, "budgetMicroUsd": null, "model": null}),
    )
    .await
    .expect("Neu analysieren");
    let after = mock.decisions();
    assert!(after.len() > before, "„Neu analysieren“ sendet Requests");
    assert!(
        after[before..]
            .iter()
            .all(|r| body(r).to_string().contains(NEW_WORDING)),
        "neue Requests mit dem Wortlaut 1.1.0"
    );
    let versions = stored_question_versions(&path);
    assert!(
        versions.contains(&"1.0.0".to_string()) && versions.contains(&"1.1.0".to_string()),
        "Kopie 1.0.0 bleibt, 1.1.0 kommt hinzu: {versions:?}"
    );
    drop(site);
}
