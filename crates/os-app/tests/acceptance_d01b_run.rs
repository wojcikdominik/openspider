//! Unabhängige Abnahme M4-D01b (os-app): Pflichtfelder (08 AI-030, AI-032, AI-054, AI-055, Nachträge 29.11.2026, K4-62),
//! Systemfragen im KI-Lauf (AI-031, Nachtrag 29.11.2026, K4-63; Meldungen AI-020, Nachtrag 28.11.2026 (d)) und
//! `Title 1` / `Meta Description 1` (AI-054/AI-055, K4-71 Punkt 4) – über „KI-Analyse starten“ (`ai.decisionsRun`) nach
//! dem Crawl und über die KI-Warteschlange während des Crawls (automatische Ausführung), gegen den ai-mock.
//!
//! Fixture-Site: `tests/fixtures/ai/d01b-acceptance/site/` (Host `ai.test`, 11 Seiten, alle im Standard-Geltungsbereich;
//! Tabelle in der `scenario.toml`). Profileinträge: `tests/fixtures/ai/d01b-acceptance/profile/`, Fragen:
//! `tests/fixtures/ai/d01b-acceptance/questions/`. Erwartungen ausschließlich aus der Spec; der Code wurde nur gelesen,
//! um die öffentliche Schnittstelle zu finden. Technik (App, Mock, Profil): `acceptance_d05_support`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use os_model::CrawlConfig;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const HOST: &str = "http://ai.test";
const MARKER: &str = "D01B-PROFIL-MARKER";

/// Alle Seiten der Fixture-Site (|G| = 11).
const PAGES: [&str; 11] = [
    "/",
    "/no-title",
    "/blank-title",
    "/empty-first-title",
    "/two-titles",
    "/no-description",
    "/blank-description",
    "/empty-first-description",
    "/two-descriptions",
    "/title-only",
    "/nothing",
];

/// Seiten, deren `Title 1` leer ist (fehlend, nur Leerraum, erster von zwei leer, gar kein Inhalt).
const NO_TITLE_1: [&str; 4] = [
    "/no-title",
    "/blank-title",
    "/empty-first-title",
    "/nothing",
];
/// Seiten, deren `Meta Description 1` leer ist.
const NO_DESCRIPTION_1: [&str; 5] = [
    "/no-description",
    "/blank-description",
    "/empty-first-description",
    "/title-only",
    "/nothing",
];

fn addr(path: &str) -> String {
    format!("{HOST}{path}")
}

fn wire(id: &str) -> String {
    id.replace('-', "_")
}

fn read_json(rel: &str) -> Value {
    let p = repo_file(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn library(id: &str) -> Value {
    read_json(&format!(
        "resources/ai/questions/library/{id}.question.json"
    ))
}

fn profile_entry(name: &str) -> Value {
    read_json(&format!("tests/fixtures/ai/d01b-acceptance/profile/{name}"))
}

fn own_question(name: &str) -> Value {
    read_json(&format!(
        "tests/fixtures/ai/d01b-acceptance/questions/valid/{name}.question.json"
    ))
}

async fn site() -> TestSite {
    TestSite::start_dir_with(
        repo_file("tests/fixtures/ai/d01b-acceptance/site"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("D01b-Site startet")
}

/// Profil: Fragen in `ai.questions`, `active` in `ai.active_questions`; automatische Ausführung nach `auto`.
fn cfg(site: &TestSite, questions: Vec<Value>, active: &[&str], auto: bool) -> CrawlConfig {
    let mut c = profile(site, &[]);
    c.ai.enabled = true;
    c.ai.questions = questions;
    c.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    c.ai.auto_run.0 = auto;
    c
}

/// Crawl bis „Fertig“, dann „KI-Analyse starten“ (bestätigt) mit `tasks`; Rückgabe: Antwort des Laufs, Crawl-Datei.
async fn crawl_and_run(h: &Home, c: &CrawlConfig, tasks: &[&str]) -> (Value, PathBuf) {
    h.profile(c);
    crawl_to_end(&h.app, START).await;
    let out = outcome(
        &h.app,
        "ai.decisionsRun",
        json!({ "confirmed": true, "tasks": tasks }),
    )
    .await
    .expect("KI-Lauf");
    (out, crawl_path(&h.app))
}

/// Statuswerte einer Frage je Adresse.
fn status_map(path: &Path, question: &str) -> BTreeMap<String, String> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.status FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1",
        )
        .unwrap();
    let rows = stmt
        .query_map([question], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    rows
}

/// Versionen einer Frage in `ai_questions` (Version, Definition).
fn stored_versions(path: &Path, id: &str) -> Vec<(String, Value)> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare("SELECT version, definition_json FROM ai_questions WHERE id = ?1")
        .unwrap();
    let rows = stmt
        .query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
        .map(|r| {
            let (v, d) = r.unwrap();
            (v, serde_json::from_str(&d).unwrap())
        })
        .collect();
    rows
}

/// Kennung `MOCK-ID:<id>` im Eingabetext eines Requests.
fn mock_id(body: &Value) -> Option<String> {
    let text = input_text(body);
    let i = text.find("MOCK-ID:")?;
    Some(
        text[i + 8..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect(),
    )
}

/// Decisions-Requests, die die Frage `id` enthalten.
fn requests_with(mock: &Mock, id: &str) -> Vec<Value> {
    let name = wire(id);
    mock.decisions()
        .iter()
        .map(body)
        .filter(|b| question_names(b).contains(&name))
        .collect()
}

/// Gesendete Anweisung der Frage `id` in einem Request.
fn sent_instructions(b: &Value, id: &str) -> Option<String> {
    let name = wire(id);
    b["questions"].as_array()?.iter().find_map(|q| {
        (q["name"].as_str() == Some(name.as_str()))
            .then(|| q["instructions"].as_str().unwrap_or_default().to_string())
    })
}

/// Requests der Frage `id` für die Seite mit `MOCK-ID:d01b-<page>`.
fn requests_for_page(mock: &Mock, id: &str, page: &str) -> Vec<Value> {
    let mid = format!("d01b-{}", page.trim_start_matches('/'));
    requests_with(mock, id)
        .into_iter()
        .filter(|b| mock_id(b).as_deref() == Some(mid.as_str()))
        .collect()
}

fn notices(out: &Value) -> Vec<Value> {
    out["notices"].as_array().cloned().unwrap_or_default()
}

/// Wartet, bis die Frage für alle `n` Seiten einen fertigen Eintrag hat (kein `Pending…`), höchstens 60 s.
async fn wait_finished(path: &Path, question: &str, n: usize) {
    let start = Instant::now();
    loop {
        let m = status_map(path, question);
        if m.len() == n && m.values().all(|s| !s.starts_with("Pending")) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{question}: Einträge nicht fertig: {m:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Prüft die Wirkung der Systemfrage `title-matches-content` auf der Fixture-Site: `Title 1` leer → `Skipped (empty
/// input)` ohne Request, sonst gesendet mit der Anweisung der Bibliotheksdatei und mit `Title 1`.
fn assert_title_question_effect(mock: &Mock, path: &Path) {
    let id = "title-matches-content";
    let statuses = status_map(path, id);
    assert_eq!(
        statuses.len(),
        PAGES.len(),
        "ein Eintrag je URL: {statuses:?}"
    );
    for p in PAGES {
        let s = statuses.get(&addr(p)).map(String::as_str);
        if NO_TITLE_1.contains(&p) {
            assert_eq!(s, Some("Skipped (empty input)"), "{p}: {statuses:?}");
        } else {
            assert_eq!(s, Some("Success"), "{p}: {statuses:?}");
        }
    }
    let sent = requests_with(mock, id);
    assert_eq!(
        sent.len(),
        PAGES.len() - NO_TITLE_1.len(),
        "ein Request je Seite mit Title 1"
    );
    let lib = library(id);
    for b in &sent {
        let t = labelled(&input_text(b), "Title").unwrap_or_default();
        assert!(!t.trim().is_empty(), "kein Request ohne Title: {b}");
        assert_eq!(
            sent_instructions(b, id).as_deref(),
            lib["instructions"].as_str(),
            "gesendet wird die Systemfrage"
        );
        assert!(
            !b.to_string().contains(MARKER),
            "Profileintrag nicht gesendet"
        );
    }
    for p in ["/no-title", "/blank-title", "/empty-first-title"] {
        assert!(
            requests_for_page(mock, id, p).is_empty(),
            "{p}: kein Request"
        );
    }
    // K4-71 Punkt 4: `Title 1`.
    let two = requests_for_page(mock, id, "/two-titles");
    assert_eq!(two.len(), 1);
    assert_eq!(
        labelled(&input_text(&two[0]), "Title").as_deref(),
        Some("Erster Titel D01b")
    );
    assert!(!input_text(&two[0]).contains("Zweiter Titel D01b"));
}

// ---------------------------------------------------------------------------------------------------------------
// K4-62: Pflichtfelder im Lauf

// spec: AI-030 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// Kriterium (K4-62): „Frage mit Eingaben `title` (Pflicht), `h1`, `page_text` auf einer Seite ohne Title mit H1 und Text
// → `Skipped (empty input)`, Mock-Log 0 Requests; dieselbe Frage ohne `required` → 1 Request.“ Dazu `required: false`
// (wie ohne `required`), Title nur aus Leerraum und eine Seite ganz ohne Inhalt (alle gewählten Felder leer → auch ohne
// Pflichtfeld `Skipped (empty input)`, AI-032 unverändert).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn required_title_skips_page_without_title_without_required_one_request() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let qs = vec![
        own_question("required-title"),
        own_question("no-required"),
        own_question("required-false"),
    ];
    let ids = [
        "d01b-required-title",
        "d01b-no-required",
        "d01b-required-false",
    ];
    let (_, path) = crawl_and_run(&h, &cfg(&site, qs, &ids, false), &[]).await;

    for p in ["/no-title", "/blank-title"] {
        assert_eq!(
            status_map(&path, ids[0]).get(&addr(p)).map(String::as_str),
            Some("Skipped (empty input)"),
            "{p}"
        );
        assert_eq!(
            requests_for_page(&mock, ids[0], p).len(),
            0,
            "{p}: 0 Requests der Pflichtfeld-Frage"
        );
        for id in &ids[1..] {
            assert_eq!(
                status_map(&path, id).get(&addr(p)).map(String::as_str),
                Some("Success"),
                "{id} {p}"
            );
            assert_eq!(
                requests_for_page(&mock, id, p).len(),
                1,
                "{id} {p}: genau 1 Request"
            );
        }
    }
    // Seite ganz ohne Inhalt: alle drei übersprungen (alle gewählten Felder leer).
    for id in ids {
        assert_eq!(
            status_map(&path, id)
                .get(&addr("/nothing"))
                .map(String::as_str),
            Some("Skipped (empty input)"),
            "{id} /nothing"
        );
    }
    // Seite mit Title: alle drei gesendet.
    for id in ids {
        assert_eq!(
            status_map(&path, id).get(&addr("/")).map(String::as_str),
            Some("Success"),
            "{id} /"
        );
    }
    assert_spec_statuses(&path);
}

// spec: AI-030 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// Pflichtfeld `page_text` mit `max_chars` 40 (beide zusammen erlaubt): Seiten ohne Text (`/title-only`, `/nothing`) →
// `Skipped (empty input)`, auch wenn der Title einen Wert hat; sonst gesendet, Seitentext höchstens 40 Zeichen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn required_page_text_with_max_chars_in_a_run() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let id = "d01b-required-page-text";
    let (_, path) = crawl_and_run(
        &h,
        &cfg(
            &site,
            vec![own_question("required-page-text-max")],
            &[id],
            false,
        ),
        &[],
    )
    .await;
    let statuses = status_map(&path, id);
    for p in ["/title-only", "/nothing"] {
        assert_eq!(
            statuses.get(&addr(p)).map(String::as_str),
            Some("Skipped (empty input)"),
            "{p}: {statuses:?}"
        );
    }
    let sent = requests_with(&mock, id);
    assert_eq!(sent.len(), PAGES.len() - 2, "{statuses:?}");
    for b in &sent {
        let t = labelled(&input_text(b), "Page Text").expect("Zeile „Page Text: …“");
        assert!(!t.trim().is_empty());
        assert!(t.chars().count() <= 40, "max_chars 40: {t:?}");
        assert!(
            !labelled(&input_text(b), "Title")
                .unwrap_or_default()
                .contains("Nur Titel D01b"),
            "kein Request für /title-only"
        );
    }
}

// spec: AI-054 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// AI-054 mit Nachtrag K4-62: „Seite ohne Title → `Skipped (empty input)` (kein Request)“ „auch, wenn die Seite H1 oder
// Text hat“; Grenzfälle Title nur aus Leerraum und leerer erster Title (`Title 1` leer, ONPAGE-098: „die ersten zwei
// Vorkommen in Dokumentreihenfolge“, 02). „Bei mehreren Titles wird `Title 1` verwendet“ (K4-71 Punkt 4). Die Frage
// ist nur über ihre `id` aktiv (K4-63).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn system_title_question_by_id_skips_empty_title_1() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let (out, path) = crawl_and_run(
        &h,
        &cfg(&site, Vec::new(), &["title-matches-content"], false),
        &[],
    )
    .await;
    assert!(notices(&out).is_empty(), "keine Meldung: {out}");
    assert_title_question_effect(&mock, &path);
    assert_spec_statuses(&path);
}

// spec: AI-055 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// AI-055 mit Nachtrag K4-62: „Seite ohne Meta Description → `Skipped (empty input)` auch, wenn die Seite Title, H1 oder
// Text hat“; Grenzfälle nur Leerraum und leere erste Meta Description. Title ist kein Pflichtfeld: Seiten ohne Title,
// mit Meta Description werden gesendet. „Bei mehreren Meta Descriptions wird `Meta Description 1` verwendet.“
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn system_meta_description_question_by_id_skips_empty_description_1() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let id = "meta-description-matches-content";
    let (_, path) = crawl_and_run(&h, &cfg(&site, Vec::new(), &[id], false), &[]).await;
    let statuses = status_map(&path, id);
    assert_eq!(statuses.len(), PAGES.len(), "{statuses:?}");
    for p in PAGES {
        let s = statuses.get(&addr(p)).map(String::as_str);
        if NO_DESCRIPTION_1.contains(&p) {
            assert_eq!(s, Some("Skipped (empty input)"), "{p}: {statuses:?}");
        } else {
            assert_eq!(s, Some("Success"), "{p}: {statuses:?}");
        }
    }
    let sent = requests_with(&mock, id);
    assert_eq!(sent.len(), PAGES.len() - NO_DESCRIPTION_1.len());
    let lib = library(id);
    for b in &sent {
        assert_eq!(
            sent_instructions(b, id).as_deref(),
            lib["instructions"].as_str()
        );
        let m = labelled(&input_text(b), "Meta Description").unwrap_or_default();
        assert!(!m.trim().is_empty(), "kein Request ohne Meta Description");
    }
    for p in ["/no-title", "/blank-title", "/empty-first-title"] {
        assert_eq!(
            requests_for_page(&mock, id, p).len(),
            1,
            "{p}: Title ist kein Pflichtfeld"
        );
    }
    let two = requests_for_page(&mock, id, "/two-descriptions");
    assert_eq!(two.len(), 1);
    assert_eq!(
        labelled(&input_text(&two[0]), "Meta Description").as_deref(),
        Some("Erste Beschreibung D01b")
    );
    assert!(!input_text(&two[0]).contains("Zweite Beschreibung D01b"));
    assert!(
        requests_for_page(&mock, id, "/empty-first-description").is_empty(),
        "leere erste Meta Description → kein Request (nicht die zweite)"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// K4-63: Systemfragen im KI-Lauf

// spec: AI-031 [M4]
// spec: AI-050 [M4]
// acceptance: independent
// Kriterium: „Profil nur mit `ai.active_questions = ["page-type"]` (ohne Eintrag in `ai.questions`) → der KI-Lauf
// erzeugt Einträge der Systemfrage AI-050, kein Fehler ‚Frage nicht im Profil‘.“ Mit JSON-LD-Extraktion (sonst nach
// K4-26 `Skipped (input unavailable)`, Klärung K4-73 offen). `ai_questions` hält die Bibliotheksversion.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn page_type_by_id_only_creates_entries_of_the_system_question() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut c = cfg(&site, Vec::new(), &["page-type"], false);
    c.extraction.structured_data.json_ld = true;
    let (out, path) = crawl_and_run(&h, &c, &[]).await;
    assert!(notices(&out).is_empty(), "kein Fehler/Hinweis: {out}");
    let statuses = status_map(&path, "page-type");
    assert_eq!(statuses.len(), PAGES.len(), "{statuses:?}");
    let success = statuses
        .values()
        .filter(|s| s.starts_with("Success"))
        .count();
    assert!(success >= PAGES.len() - 1, "{statuses:?}");
    let lib = library("page-type");
    let sent = requests_with(&mock, "page-type");
    assert_eq!(sent.len(), success);
    for b in &sent {
        assert_eq!(
            sent_instructions(b, "page-type").as_deref(),
            lib["instructions"].as_str()
        );
    }
    let stored = stored_versions(&path, "page-type");
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert_eq!(stored[0].0, lib["version"].as_str().unwrap());
    assert_eq!(stored[0].1["instructions"], lib["instructions"]);
    assert_eq!(stored[0].1["choices"], lib["choices"]);
}

// spec: AI-031 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Kriterium: „Profil mit einem Eintrag `page-type` in `ai.questions`, dessen Definition abweicht → der Lauf verwendet die
// Systemfrage (gesendeter Fragentext und Version wie in der Bibliothek) und meldet den Profileintrag als Hinweis.“
// Meldung in `notices` (AI-020 (d): „je Meldung die Frage und der Text de/en“) als eigene Meldungsart: deutsch und
// englisch verschieden, nicht wie die Meldungen „nicht unterstützt“/„zurückgehalten“ und nicht als „nicht ausführbar“
// bzw. „ohne Einträge“ formuliert (die Frage läuft). Eine Benutzerfrage mit eigener `id` läuft daneben unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deviating_profile_entry_is_shadowed_by_the_system_question() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut c = cfg(
        &site,
        vec![
            profile_entry("page-type-deviating.json"),
            profile_entry("user-question.json"),
        ],
        &["page-type", "d01b-user-question"],
        false,
    );
    c.extraction.structured_data.json_ld = true;
    let (out, path) = crawl_and_run(&h, &c, &[]).await;

    // Systemfrage läuft mit Text, Werten und Version der Bibliothek.
    let lib = library("page-type");
    let sent = requests_with(&mock, "page-type");
    assert!(!sent.is_empty(), "die Frage läuft");
    for b in &sent {
        assert_eq!(
            sent_instructions(b, "page-type").as_deref(),
            lib["instructions"].as_str()
        );
        assert!(
            !b.to_string().contains(MARKER),
            "Profileintrag nicht gesendet"
        );
    }
    let stored = stored_versions(&path, "page-type");
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert_eq!(stored[0].0, lib["version"].as_str().unwrap(), "nicht 7.3.0");
    assert!(!stored[0].1.to_string().contains(MARKER));
    let statuses = status_map(&path, "page-type");
    assert_eq!(statuses.len(), PAGES.len());

    // Benutzerfrage unverändert.
    let user = profile_entry("user-question.json");
    let user_sent = requests_with(&mock, "d01b-user-question");
    assert!(!user_sent.is_empty());
    for b in &user_sent {
        assert_eq!(
            sent_instructions(b, "d01b-user-question").as_deref(),
            user["instructions"].as_str()
        );
    }

    // Hinweis.
    let n = notices(&out);
    let shadow: Vec<&Value> = n.iter().filter(|x| x["question"] == "page-type").collect();
    assert_eq!(shadow.len(), 1, "genau ein Hinweis zu page-type: {n:?}");
    assert!(
        n.iter().all(|x| x["question"] != "d01b-user-question"),
        "kein Hinweis zur Benutzerfrage: {n:?}"
    );
    let de = shadow[0]["de"].as_str().unwrap_or_default();
    let en = shadow[0]["en"].as_str().unwrap_or_default();
    assert!(!de.trim().is_empty() && !en.trim().is_empty(), "{n:?}");
    assert_ne!(de, en, "de und en verschieden");
    for other in [
        "Bildfragen werden in dieser Version nicht unterstützt",
        "Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).",
    ] {
        assert_ne!(de, other, "eigene Meldungsart");
    }
    let de_l = de.to_lowercase();
    let en_l = en.to_lowercase();
    for bad in [
        "nicht ausführbar",
        "ohne einträge",
        "nicht unterstützt",
        "zurückgehalten",
    ] {
        assert!(!de_l.contains(bad), "de {de:?} enthält {bad:?}");
    }
    for bad in [
        "not executable",
        "cannot run",
        "can't run",
        "no entries",
        "without entries",
        "not supported",
    ] {
        assert!(!en_l.contains(bad), "en {en:?} enthält {bad:?}");
    }
}

// spec: AI-031 [M4]
// acceptance: independent
// Profileintrag mit der `id` einer Systemfrage und ungültiger Definition: Er „wird nicht verwendet“ – der Lauf startet,
// die Systemfrage läuft, gemeldet wird nur der nicht verwendete Eintrag (kein Lauf-Fehler wegen des Eintrags).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_profile_entry_with_system_id_does_not_break_the_run() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let c = cfg(
        &site,
        vec![profile_entry("page-type-invalid.json")],
        &["page-type", "title-matches-content"],
        false,
    );
    let (out, path) = crawl_and_run(&h, &c, &["title-matches-content"]).await;
    assert_title_question_effect(&mock, &path);
    let n = notices(&out);
    assert!(
        n.iter().all(|x| x["question"] != "title-matches-content"),
        "{n:?}"
    );

    // Lauf über alle aktiven Fragen: page-type läuft als Systemfrage.
    let out = outcome(&h.app, "ai.decisionsRun", json!({ "confirmed": true }))
        .await
        .expect("zweiter KI-Lauf");
    // Ohne strukturierte Daten erhält page-type nach K4-26 `Skipped (input unavailable)` (sendet nicht); maßgeblich sind
    // Einträge der Systemfrage und kein Fehler.
    assert_eq!(status_map(&path, "page-type").len(), PAGES.len());
    assert_spec_statuses(&path);
    let n = notices(&out);
    let pt: Vec<&Value> = n.iter().filter(|x| x["question"] == "page-type").collect();
    assert_eq!(pt.len(), 1, "nur der Hinweis „nicht verwendet“: {n:?}");
    assert!(n.iter().all(|x| !x.to_string().contains(MARKER)), "{n:?}");
    assert!(
        n.iter().all(
            |x| !x["de"].as_str().unwrap_or_default().contains("choices")
                && !x["en"].as_str().unwrap_or_default().contains("choices")
        ),
        "kein Prüffehler des nicht verwendeten Eintrags: {n:?}"
    );
}

// spec: AI-031 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Unbekannte `id` bleibt ein Fehlerhinweis: neben einer laufenden Systemfrage in `notices` (Frage bzw. Text nennt die
// `id`); als einzige aktive Frage → der Lauf startet nicht, kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unknown_id_stays_an_error() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let c = cfg(
        &site,
        Vec::new(),
        &["title-matches-content", "d01b-unknown"],
        false,
    );
    let (out, path) = crawl_and_run(&h, &c, &[]).await;
    assert_title_question_effect(&mock, &path);
    let n = notices(&out);
    assert!(
        n.iter().any(|x| x.to_string().contains("d01b-unknown")),
        "Fehlerhinweis zur unbekannten id: {n:?}"
    );

    let before = mock.decisions().len();
    let r = outcome(
        &h.app,
        "ai.decisionsRun",
        json!({ "confirmed": true, "tasks": ["d01b-unknown"] }),
    )
    .await;
    assert!(r.is_err(), "nur unbekannte id → Fehler: {r:?}");
    assert_eq!(mock.decisions().len(), before, "kein Request");
}

// spec: AI-031 [M4]
// acceptance: independent
// Einschränkung auf eine Systemfrage (`tasks` = `only`): Nur sie sendet; die übrigen aktiven Fragen (Systemfrage nur
// über die `id`, Benutzerfrage) senden in diesem Lauf nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tasks_restrict_the_run_to_one_system_question() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let c = cfg(
        &site,
        vec![profile_entry("user-question.json")],
        &["page-type", "d01b-user-question", "title-matches-content"],
        false,
    );
    let (_, path) = crawl_and_run(&h, &c, &["title-matches-content"]).await;
    assert_title_question_effect(&mock, &path);
    assert!(requests_with(&mock, "page-type").is_empty());
    assert!(requests_with(&mock, "d01b-user-question").is_empty());
    let names: BTreeSet<String> = mock
        .decisions()
        .iter()
        .flat_map(|r| question_names(&body(r)))
        .collect();
    assert_eq!(names, BTreeSet::from([wire("title-matches-content")]));
}

// spec: AI-031 [M4]
// acceptance: independent
// `ai.enabled = false`: Systemfragen in `ai.active_questions` laufen nicht – weder während des Crawls (automatische
// Ausführung an) noch über „KI-Analyse starten“; kein Request, keine Einträge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_disabled_runs_no_system_question() {
    let _s = serial().await;
    let site = site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut c = cfg(
        &site,
        Vec::new(),
        &["title-matches-content", "page-type"],
        true,
    );
    c.ai.enabled = false;
    h.profile(&c);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let _ = outcome(&h.app, "ai.decisionsRun", json!({ "confirmed": true })).await;
    assert_eq!(mock.decisions().len(), 0, "kein Request");
    assert!(status_map(&path, "title-matches-content").is_empty());
    assert!(status_map(&path, "page-type").is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// Warteschlange während des Crawls (automatische Ausführung)

// spec: AI-031 [M4]
// spec: AI-054 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// Während des Crawls (KI-Warteschlange, AI-039 automatische Ausführung) wirkt dasselbe: Systemfrage nur über die `id`
// bzw. mit abweichendem Profileintrag → es läuft die Systemfrage (Anweisung der Bibliothek, Version der Bibliothek in
// `ai_questions`), Seiten mit leerem `Title 1` erhalten `Skipped (empty input)` ohne Request, `Title 1` wird gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn queue_during_crawl_uses_system_question_and_required_title() {
    let _s = serial().await;
    for entries in [
        Vec::new(),
        vec![profile_entry("title-matches-content-deviating.json")],
    ] {
        let site = site().await;
        let mock = Mock::start().await;
        let h = home(&mock, Opts::default());
        let shadowing = !entries.is_empty();
        h.profile(&cfg(&site, entries, &["title-matches-content"], true));
        crawl_to_end(&h.app, START).await;
        let path = crawl_path(&h.app);
        wait_finished(&path, "title-matches-content", PAGES.len()).await;
        assert_title_question_effect(&mock, &path);
        let stored = stored_versions(&path, "title-matches-content");
        assert_eq!(stored.len(), 1, "shadowing={shadowing}: {stored:?}");
        assert_eq!(
            stored[0].0,
            library("title-matches-content")["version"]
                .as_str()
                .unwrap(),
            "shadowing={shadowing}"
        );
        assert!(!stored[0].1.to_string().contains(MARKER));
        assert_spec_statuses(&path);
    }
}
