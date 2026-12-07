//! Unabhängige Abnahme A407 (M4-A11): Datenflussübersicht und Einwilligung für **mitgelieferte Systemfragen** und für
//! eigene Fragen mit `inputs` in Objektform – nur aus `docs/spec/08-ai.md` abgeleitet (AI-018, AI-020, AI-030, AI-031,
//! AI-032 mit ihren Nachträgen).
//!
//! Gearbeitet wird ausschließlich über die Commands der App, wie die Oberfläche: `ai.questionsActivate` (Bibliotheksdialog
//! „Aktivieren“), `config.get`/`config.set` (Profil), `ai.consentStatus`/`ai.consentGrant` (Dialog „Datenfluss
//! bestätigen“ und Übersicht „KI-Datenfluss“), `ai.decisionsRun` („KI-Analyse starten“). Der Test meldet keine eigene
//! Feldquelle an und schreibt keine Einwilligung direkt ins Gate.
//!
//! Fixtures: die mitgelieferte Fragenbibliothek `resources/ai/questions/library/*.question.json` (die erwarteten Felder
//! werden aus deren `inputs` abgeleitet), die KI-Fixture-Site `tests/fixtures/ai/site` und der ai-mock.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_run_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use os_app::App;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

/// Ort der mitgelieferten Fragenbibliothek (AI-031: „OpenSpider liefert eine Fragenbibliothek unter
/// `resources/ai/questions/`“).
const LIBRARY: &str = "resources/ai/questions/library";

/// Definition einer mitgelieferten Systemfrage aus der Bibliotheksdatei (Fixture).
fn library_question(id: &str) -> Value {
    question(&format!("{LIBRARY}/{id}.question.json"))
}

/// Felder (Kennungen nach AI-032) und Zeichengrenze von `page_text` aus `inputs`: Jedes Element ist ein Feldname oder
/// ein Objekt `{"field": …, "max_chars": n, "required": …}` (AI-030, Nachträge 26.11.2026 und 29.11.2026 K4-62).
fn inputs_of(q: &Value) -> (BTreeSet<String>, Option<u64>) {
    let mut fields = BTreeSet::new();
    let mut max_chars = None;
    for item in q["inputs"].as_array().expect("inputs ist eine Liste") {
        let field = match item {
            Value::String(s) => s.clone(),
            Value::Object(o) => {
                if let Some(n) = o.get("max_chars").and_then(Value::as_u64) {
                    max_chars = Some(n);
                }
                o.get("field")
                    .and_then(Value::as_str)
                    .expect("Objektform mit `field`")
                    .to_string()
            }
            other => panic!("unerwartetes Element in inputs: {other}"),
        };
        fields.insert(field);
    }
    (fields, max_chars)
}

async fn ok(app: &App, name: &str, args: Value) -> Value {
    call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// App mit Testschlüssel (nur im Arbeitsspeicher) und eingeschaltetem KI-Schalter (`aiApp.previewEnabled`).
async fn ui_app(home: &Path) -> App {
    let app = app(home);
    ok(
        &app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
    )
    .await;
    app
}

/// „Aktivieren“ bzw. „Deaktivieren“ im Bibliotheksdialog (AI-031).
async fn activate(app: &App, id: &str, active: bool) {
    let out = ok(
        app,
        "ai.questionsActivate",
        json!({ "id": id, "active": active }),
    )
    .await;
    assert_eq!(out["ok"], true, "Aktivieren von {id} ({active}): {out}");
}

/// Eigene Frage ins Profil des Fensters schreiben und aktivieren (Nutzerfragen liegen im Konfigurationsprofil, AI-031).
async fn add_profile_question(app: &App, q: Value) {
    let id = q["id"].as_str().expect("id").to_string();
    let mut dto = ok(app, "config.get", Value::Null).await;
    let ai = &mut dto["config"]["ai"];
    ai["enabled"] = json!(true);
    if !ai["questions"].is_array() {
        ai["questions"] = json!([]);
    }
    ai["questions"].as_array_mut().unwrap().push(q);
    if !ai["active_questions"].is_array() {
        ai["active_questions"] = json!([]);
    }
    let active = ai["active_questions"].as_array_mut().unwrap();
    if !active.iter().any(|a| a == id.as_str()) {
        active.push(json!(id));
    }
    ok(app, "config.set", dto).await;
}

async fn active_questions(app: &App) -> Vec<String> {
    let dto = ok(app, "config.get", Value::Null).await;
    dto["config"]["ai"]["active_questions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

async fn consent(app: &App) -> Value {
    ok(app, "ai.consentStatus", Value::Null).await
}

fn list<'a>(view: &'a Value, key: &str) -> &'a Vec<Value> {
    view[key]
        .as_array()
        .unwrap_or_else(|| panic!("`{key}` fehlt: {view}"))
}

/// Offene Anfragen des Dialogs „Datenfluss bestätigen“ für die Aufgabe `decision`.
fn decision_requests(view: &Value) -> Vec<&Value> {
    list(view, "requests")
        .iter()
        .filter(|r| r["row"]["key"]["task"] == "decision")
        .collect()
}

/// Genau eine offene Anfrage für `decision`.
fn the_decision_request(view: &Value) -> &Value {
    let reqs = decision_requests(view);
    assert_eq!(
        reqs.len(),
        1,
        "genau eine offene Anfrage für `decision`: {view}"
    );
    reqs[0]
}

fn key_fields(row: &Value) -> BTreeSet<String> {
    row["key"]["fields"]
        .as_array()
        .unwrap_or_else(|| panic!("Feldliste fehlt: {row}"))
        .iter()
        .map(|f| f.as_str().expect("Feldkennung").to_string())
        .collect()
}

/// Zelle `column` einer Zeile (Spalten laut `columns` der Antwort, AI-018 „Ausgabe“).
fn cell(view: &Value, row: &Value, column: &str) -> String {
    let i = list(view, "columns")
        .iter()
        .position(|c| c == column)
        .unwrap_or_else(|| panic!("Spalte {column} fehlt: {view}"));
    row["cells"][i].as_str().unwrap_or_default().to_string()
}

/// Ziffern einer Zelle (die Spec legt die Zahlendarstellung von `Max Chars` nicht fest).
fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// Bestätigt alle offenen Anfragen mit genau den Schlüsseln, die der Dialog zeigt.
async fn grant_shown(app: &App) -> Value {
    let view = consent(app).await;
    let keys: Vec<Value> = list(&view, "requests")
        .iter()
        .map(|r| r["row"]["key"].clone())
        .collect();
    assert!(!keys.is_empty(), "keine offene Anfrage: {view}");
    ok(app, "ai.consentGrant", json!({ "grant": keys })).await
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

// spec: AI-018 [M4]
// spec: AI-031 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// AI-018: „Vor dem ersten Lauf einer KI-Aufgabe zeigt OpenSpider, welche Daten an wen gehen: je Aufgabe Anbieter, Modell,
// Endpunkt-Host, …, übertragene Felder (z. B. „URL, Title, …, Seitentext bis 8.000 Zeichen“)“, Spalten `Fields Sent` und
// `Max Chars`; Kriterium „Die angezeigten Felder entsprechen exakt den gesendeten“. AI-031 Nachtrag 29.11.2026 (K4-63):
// „Aktivieren“ einer Systemfrage schreibt nur ihre `id` nach `ai.active_questions`; Systemfragen werden über ihre `id`
// aufgelöst. Also muss die Übersicht die Felder der Systemfrage aus der Bibliothek kennen. AI-033: Seitenfragen laufen
// als Aufgabe `decision`. Die Felder stammen aus `inputs` der Bibliotheksdatei (AI-030 Nachtrag 26.11.2026: Objektform
// `{"field": "page_text", "max_chars": n}`).
#[tokio::test]
async fn a407_systemfrage_aktiviert_zeigt_ihre_felder_mit_zeichengrenze() {
    let home = tempfile::tempdir().unwrap();
    let app = ui_app(home.path()).await;
    activate(&app, "soft-404", true).await;
    assert!(
        active_questions(&app).await.iter().any(|a| a == "soft-404"),
        "Aktivieren schreibt die id nach ai.active_questions (AI-031, K4-63)"
    );

    let view = consent(&app).await;
    let rows = list(&view, "rows");
    assert!(!rows.is_empty(), "Übersicht nennt die Aufgabe: {view}");
    let row = rows
        .iter()
        .find(|r| r["key"]["task"] == "decision")
        .unwrap_or_else(|| panic!("Zeile `decision` in der Übersicht: {view}"));
    assert_eq!(
        row["consentGiven"], false,
        "noch keine Einwilligung erteilt: {row}"
    );

    let (expected, max_chars) = inputs_of(&library_question("soft-404"));
    assert!(
        expected.contains("page_text"),
        "Fixture: soft-404 sendet Seitentext"
    );
    let req = the_decision_request(&view);
    assert_eq!(
        key_fields(&req["row"]),
        expected,
        "angezeigte Felder = Felder der Systemfrage laut Bibliothek (AI-018 „exakt“): {req}"
    );
    let limit = max_chars.expect("Fixture: soft-404 begrenzt page_text");
    assert_eq!(
        digits(&cell(&view, &req["row"], "Max Chars")),
        limit.to_string(),
        "Seitentext mit Zeichengrenze der Frage (AI-018 „Seitentext bis … Zeichen“, Spalte `Max Chars`): {req}"
    );
    assert!(
        !cell(&view, &req["row"], "Provider").is_empty()
            && !cell(&view, &req["row"], "Model").is_empty()
            && !cell(&view, &req["row"], "Host").is_empty(),
        "Anbieter, Modell und Host angegeben (AI-018): {req}"
    );
    assert!(
        !cell(&view, &req["row"], "Fields Sent").is_empty(),
        "Spalte `Fields Sent` gefüllt: {req}"
    );
}

// spec: AI-018 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// AI-018: „Die Einwilligung gilt je (Anbieter, Aufgabentyp, Feldmenge)“ – mehrere aktive Seitenfragen gehören zur selben
// Aufgabe `decision` und ergeben eine Anfrage, deren Feldmenge alle gesendeten Felder enthält (AI-018 „Die angezeigten
// Felder entsprechen exakt den gesendeten“; gesendet wird je Frage, was ihre `inputs` nennen, AI-032 „Aus den in `inputs`
// gewählten Feldern wird je URL … eine Eingabe gebaut“). Alle drei Fragen begrenzen `page_text` auf denselben Wert.
#[tokio::test]
async fn a407_mehrere_systemfragen_eine_anfrage_mit_vereinigung_der_felder() {
    let home = tempfile::tempdir().unwrap();
    let app = ui_app(home.path()).await;
    let ids = ["page-type", "soft-404", "title-matches-content"];
    let mut union = BTreeSet::new();
    let mut limits = BTreeSet::new();
    for id in ids {
        activate(&app, id, true).await;
        let (fields, max_chars) = inputs_of(&library_question(id));
        union.extend(fields);
        limits.extend(max_chars);
    }
    let active = active_questions(&app).await;
    for id in ids {
        assert!(active.iter().any(|a| a == id), "{id} aktiv: {active:?}");
    }

    let view = consent(&app).await;
    let req = the_decision_request(&view);
    assert_eq!(
        key_fields(&req["row"]),
        union,
        "Vereinigung der Felder der aktiven Systemfragen: {req}"
    );
    if limits.len() == 1 {
        let limit = limits.first().unwrap();
        assert_eq!(
            digits(&cell(&view, &req["row"], "Max Chars")),
            limit.to_string(),
            "gemeinsame Zeichengrenze des Seitentexts: {req}"
        );
    }
}

// spec: AI-018 [M4]
// acceptance: independent
// AI-018 „Ausgabe“: Datenflusstabelle mit `Consent Given At`; Einwilligung je (Anbieter, Aufgabentyp, Feldmenge). Nach der
// Bestätigung der gezeigten Schlüssel ist keine Anfrage mehr offen, die Zeile ist als eingewilligt gekennzeichnet; die
// Einwilligung gilt je Installation (Nachtrag 26.11.2026), also auch für den nächsten Abruf der Übersicht.
#[tokio::test]
async fn a407_einwilligung_mit_gezeigten_schluesseln_schliesst_die_anfrage() {
    let home = tempfile::tempdir().unwrap();
    let app = ui_app(home.path()).await;
    activate(&app, "soft-404", true).await;
    assert!(
        !decision_requests(&consent(&app).await).is_empty(),
        "vorher offene Anfrage"
    );

    let granted = grant_shown(&app).await;
    assert!(
        list(&granted, "requests").is_empty(),
        "keine offene Anfrage mehr: {granted}"
    );
    let view = consent(&app).await;
    assert!(
        list(&view, "requests").is_empty(),
        "auch beim nächsten Abruf keine Anfrage: {view}"
    );
    let row = list(&view, "rows")
        .iter()
        .find(|r| r["key"]["task"] == "decision")
        .unwrap_or_else(|| panic!("Zeile `decision`: {view}"));
    assert_eq!(row["consentGiven"], true, "{row}");
    assert!(
        !cell(&view, row, "Consent Given At").is_empty(),
        "`Consent Given At` gesetzt: {row}"
    );
    assert!(
        list(&view, "consentedProviders")
            .iter()
            .any(|p| row["key"]["provider"] == *p),
        "Anbieter der Zeile hat eine Einwilligung: {view}"
    );
}

/// Eigene Seitenfrage mit `inputs` in Objektform (AI-030, Nachträge 26.11.2026 und 29.11.2026 K4-62/K4-92): Feldname,
/// Objekt mit `required: true`, Objekt mit `required: false`, `page_text` mit `max_chars` und `required` zusammen.
fn own_question() -> Value {
    json!({
        "id": "a407-eigene-frage",
        "version": "1.0.0",
        "name": "A407 Eigene Frage",
        "type": "predicate",
        "instructions": "Answer true if the page describes a single product.",
        "subject": "page",
        "inputs": [
            "url",
            { "field": "meta_description", "required": true },
            { "field": "h2", "required": false },
            { "field": "page_text", "max_chars": 6000, "required": true }
        ]
    })
}

// spec: AI-018 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// AI-030 Nachtrag 26.11.2026: „`inputs` ist eine Liste; jedes Element ist ein Feldname aus AI-032 oder ein Objekt
// `{"field": "page_text", "max_chars": <n>}`“; Nachtrag 29.11.2026 (K4-62): „Ein Element von `inputs` darf als Objekt
// `{"field": "<feld>", "required": true}` angegeben werden; … beide zusammen sind erlaubt“. Auch diese Felder werden
// gesendet, also nennt sie die Anfrage (AI-018 „exakt den gesendeten“), samt Zeichengrenze des Seitentexts. Zusammen mit
// einer aktiven Systemfrage enthält die eine Anfrage für `decision` die Felder beider Fragen.
#[tokio::test]
async fn a407_eigene_frage_mit_objektform_in_inputs_nennt_alle_felder() {
    let home = tempfile::tempdir().unwrap();
    let app = ui_app(home.path()).await;
    let own = own_question();
    let (own_fields, own_limit) = inputs_of(&own);
    assert_eq!(
        own_fields,
        set(&["url", "meta_description", "h2", "page_text"])
    );
    add_profile_question(&app, own).await;

    let view = consent(&app).await;
    let req = the_decision_request(&view);
    assert_eq!(
        key_fields(&req["row"]),
        own_fields,
        "Felder in Objektform werden mitgezählt: {req}"
    );
    assert_eq!(
        digits(&cell(&view, &req["row"], "Max Chars")),
        own_limit.unwrap().to_string(),
        "`max_chars` der Objektform: {req}"
    );

    activate(&app, "soft-404", true).await;
    let (sys_fields, _) = inputs_of(&library_question("soft-404"));
    let union: BTreeSet<String> = own_fields.union(&sys_fields).cloned().collect();
    let view = consent(&app).await;
    let req = the_decision_request(&view);
    assert_eq!(
        key_fields(&req["row"]),
        union,
        "eigene Frage und Systemfrage: Vereinigung der Felder: {req}"
    );
}

// spec: AI-018 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// AI-018: Die Übersicht „KI-Datenfluss“ zeigt die Aufgaben der Konfiguration (Nachtrag 26.11.2026); ohne aktive Frage ist
// `decision` keine konfigurierte Aufgabe, also gibt es dafür keine Anfrage. Nach Deaktivieren der letzten Frage (AI-031
// Nachtrag 30.11.2026: `ai.active_questions` leer, `ai.enabled` bleibt `true`) ebenfalls nicht.
#[tokio::test]
async fn a407_ohne_aktive_frage_keine_anfrage_fuer_decision() {
    let home = tempfile::tempdir().unwrap();
    let app = ui_app(home.path()).await;
    assert!(
        active_questions(&app).await.is_empty(),
        "Ausgangslage: Standardprofil ohne aktive Fragen"
    );
    let view = consent(&app).await;
    assert!(
        decision_requests(&view).is_empty(),
        "keine Anfrage für decision ohne aktive Frage: {view}"
    );

    activate(&app, "soft-404", true).await;
    assert_eq!(decision_requests(&consent(&app).await).len(), 1);
    activate(&app, "soft-404", false).await;
    assert!(active_questions(&app).await.is_empty());
    let view = consent(&app).await;
    assert!(
        decision_requests(&view).is_empty(),
        "nach Deaktivieren keine Anfrage für decision: {view}"
    );
}

/// Pfade der Requests am ai-mock (ohne Steueraufrufe und Modelllisten).
fn paths(mock: &Mock) -> Vec<String> {
    mock.log().into_iter().map(|r| r.path).collect()
}

fn answer_counts(path: &Path, id: &str, version: &str) -> BTreeMap<String, u64> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), id, version).unwrap()
}

// spec: AI-018 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// AI-018 Kriterium: „Ohne Bestätigung wird für die Aufgabe kein Request gesendet; die Einträge stehen auf
// `Pending (consent)` (Mock-Zähler 0).“ AI-020 Nachtrag 26.11.2026: `Pending (consent)` wird gesendet, „nachdem … die
// Einwilligung (AI-018) erteilt ist“. Ablauf wie in der Oberfläche: Systemfrage im Bibliotheksdialog aktivieren, Crawl der
// Fixture-Site mit diesem Profil, „KI-Analyse starten“ (bestätigt) → 0 Requests am Mock; Einwilligung mit den gezeigten
// Schlüsseln, erneuter Lauf → Requests an `/v1/decisions`, kein Eintrag bleibt `Pending (consent)`.
#[tokio::test]
async fn a407_lauf_sendet_erst_nach_einwilligung_der_systemfrage() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);

    activate(&app, "soft-404", true).await;
    let dto = ok(&app, "config.get", Value::Null).await;
    let drafted: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
    assert!(
        drafted.ai.enabled,
        "Aktivieren schaltet ai.enabled ein (AI-031, K4-98)"
    );
    assert!(drafted.ai.active_questions.iter().any(|a| a == "soft-404"));

    let mut cfg = CrawlConfig::default();
    // Seitentext für den Lauf nach dem Crawl aus dem gespeicherten HTML (AI-032, Nachtrag K4-24 Punkt 2).
    cfg.extraction.store_html = true;
    cfg.ai.enabled = drafted.ai.enabled;
    cfg.ai.active_questions = drafted.ai.active_questions.clone();
    cfg.ai.questions = drafted.ai.questions.clone();
    let path = crawled(dir.path(), &cfg).await;
    open_in(&app, &path);
    let version = library_question("soft-404")["version"]
        .as_str()
        .expect("version")
        .to_string();

    // Ohne Einwilligung: kein Request.
    let view = consent(&app).await;
    assert_eq!(decision_requests(&view).len(), 1, "Anfrage offen: {view}");
    let first = call(
        &app,
        "ai.decisionsRun",
        json!({ "tasks": [], "confirmed": true }),
    )
    .await;
    if let Ok(op) = &first {
        wait_op(&app, op).await;
    }
    assert_eq!(
        mock.log().len(),
        0,
        "ohne Einwilligung kein Request (Mock-Zähler 0): {:?}",
        paths(&mock)
    );
    if first.is_ok() {
        let c = answer_counts(&path, "soft-404", &version);
        assert!(
            c.get("Pending (consent)").copied().unwrap_or(0) > 0,
            "Einträge stehen auf `Pending (consent)`: {c:?}"
        );
        assert_eq!(c.get("Success"), None, "{c:?}");
    }

    // Einwilligung wie im Dialog, dann erneut starten.
    let granted = grant_shown(&app).await;
    assert!(decision_requests(&granted).is_empty(), "{granted}");
    let op = ok(
        &app,
        "ai.decisionsRun",
        json!({ "tasks": [], "confirmed": true }),
    )
    .await;
    wait_op(&app, &op).await;
    assert!(
        mock.decisions() > 0,
        "nach der Einwilligung gehen Requests an /v1/decisions: {:?}",
        paths(&mock)
    );
    let c = answer_counts(&path, "soft-404", &version);
    assert_eq!(
        c.get("Pending (consent)").copied().unwrap_or(0),
        0,
        "kein Eintrag bleibt `Pending (consent)`: {c:?}"
    );
}
