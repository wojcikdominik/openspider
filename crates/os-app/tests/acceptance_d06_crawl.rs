//! Unabhängige Abnahme M4-D06 (Fragen-Oberfläche) mit Crawl gegen den ai-mock: K4-98 (Aktivieren im Bibliotheksdialog
//! setzt `ai.enabled`, der nächste Crawl führt die Frage aus) und Versionsvergleich mit der in der Crawl-Datei
//! gespeicherten Version (AI-031, Kriterium (5) des Pakets).
//! acceptance: independent
//!
//! Soll ausschließlich aus `docs/spec/08-ai.md` AI-031 (Nachtrag 30.11.2026, K4-98; Beschreibung „unveränderliche Kopie
//! in `ai_questions`“), AI-039 (automatische Ausführung). Technik (App, ai-mock, Fixture-Site |G| = 25, Einwilligung als
//! Vorbedingung): `acceptance_d05_support`. Der Code wurde nur gelesen, um Command-Namen und Antwortformen zu finden.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use acceptance_d05_support::*;
use serde_json::{json, Value};

fn own_q(name: &str) -> String {
    let path: PathBuf = repo_file(&format!(
        "tests/fixtures/ai/questions-ui-acceptance/{name}.question.json"
    ));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

async fn ai(app: &os_app::App) -> Value {
    call(app, "config.get", Value::Null).await["config"]["ai"].clone()
}

fn count(path: &Path, sql: &str, id: &str) -> i64 {
    q_i64(path, &sql.replace("?ID", &format!("'{id}'")))
}

/// Einträge der Frage in `ai_answers` (alle bzw. noch offene).
fn answers(path: &Path, id: &str) -> (i64, i64) {
    (
        count(
            path,
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = ?ID",
            id,
        ),
        count(
            path,
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = ?ID AND status LIKE 'Pending%'",
            id,
        ),
    )
}

/// Statusverteilung der Einträge einer Frage (Diagnose bei Fehlschlag).
fn status_counts(path: &Path, id: &str) -> String {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare("SELECT status, COUNT(*) FROM ai_answers WHERE question_id = ?1 GROUP BY status")
        .unwrap();
    let rows: Vec<String> = stmt
        .query_map([id], |r| {
            Ok(format!(
                "{}={}",
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.join(", ")
}

/// Decisions-Requests des Mocks, die die Frage `id` enthalten (Fragenname aus der `id`, `-` → `_`, AI-030).
fn requests_for(mock: &Mock, id: &str) -> usize {
    let wire = id.replace('-', "_");
    mock.decisions()
        .iter()
        .filter(|r| question_names(&body(r)).contains(&wire))
        .count()
}

// spec: AI-031 [M4]
// acceptance: independent
// K4-98, Kriterien 1 und 2: Profil mit `ai.enabled = false` und ohne aktive Fragen; im Bibliotheksdialog (`ai.questionsActivate`)
// `page-type` aktivieren → Profil mit `ai.active_questions = ["page-type"]` und `ai.enabled = true`; der anschließende
// Crawl der Fixture-Site mit automatischer Ausführung legt Einträge für `page-type` an, das Mock-Log enthält Requests an
// `/v1/decisions`. Danach deaktivieren → `ai.active_questions` leer, `ai.enabled` bleibt `true`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn activating_in_the_dialog_enables_ai_and_the_next_crawl_runs_the_question() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[]);
    // `page-type` liest `structured_data_types`; ohne JSON-LD-Extraktion `Skipped (input unavailable)` (K4-26, K4-73 offen).
    cfg.extraction.structured_data.json_ld = true;
    assert!(!cfg.ai.enabled && cfg.ai.active_questions.is_empty());
    assert!(
        cfg.ai.auto_run.get(),
        "automatische Ausführung (Standard an)"
    );
    h.profile(&cfg);
    let before = ai(&h.app).await;
    assert_eq!(before["enabled"], json!(false));

    call(
        &h.app,
        "ai.questionsActivate",
        json!({ "id": "page-type", "active": true }),
    )
    .await;
    let after = ai(&h.app).await;
    assert_eq!(after["active_questions"], json!(["page-type"]), "{after}");
    assert_eq!(after["enabled"], json!(true), "K4-98: {after}");

    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until("Einträge für page-type", Duration::from_secs(90), || {
        let (all, pending) = answers(&path, "page-type");
        all > 0 && pending == 0
    })
    .await;
    let session_ai = ai(&h.app).await;
    assert!(
        requests_for(&mock, "page-type") > 0,
        "Mock-Log ohne Request für page-type: {} Decisions-Requests; Einträge: {}; ai der Sitzung: enabled={} active={}",
        mock.decisions().len(),
        status_counts(&path, "page-type"),
        session_ai["enabled"],
        session_ai["active_questions"]
    );

    call(
        &h.app,
        "ai.questionsActivate",
        json!({ "id": "page-type", "active": false }),
    )
    .await;
    let off = ai(&h.app).await;
    assert_eq!(off["active_questions"], json!([]), "{off}");
    assert_eq!(off["enabled"], json!(true), "K4-98: bleibt an: {off}");
}

// spec: AI-039
// acceptance: independent
// Vergleichsfall zu K4-98 (Kriterium 1, zweiter Teil): dasselbe Profil (`ai.enabled = true`, `page-type` aktiv) direkt als
// Standardprofil gesetzt, ohne Bibliotheksdialog → der Crawl mit automatischer Ausführung sendet Requests für `page-type`.
// Zeigt, ob ein Fehlschlag des Tests oben am Weg über den Dialog liegt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_profile_set_directly_runs_the_question_during_the_crawl() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[]);
    cfg.extraction.structured_data.json_ld = true;
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec!["page-type".into()];
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until("Einträge für page-type", Duration::from_secs(90), || {
        let (all, pending) = answers(&path, "page-type");
        all > 0 && pending == 0
    })
    .await;
    assert!(
        requests_for(&mock, "page-type") > 0,
        "Mock-Log ohne Request für page-type: {} Decisions-Requests; Einträge: {}",
        mock.decisions().len(),
        status_counts(&path, "page-type")
    );
}

// spec: AI-031 [M4]
// acceptance: independent
// K4-98, Gegenstück: Ein Profil, das auf anderem Weg aktive Fragen bei `ai.enabled = false` enthält, führt sie weiterhin
// nicht aus – kein Request, keine fertigen Einträge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn active_questions_with_ai_disabled_from_elsewhere_do_not_run() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[]);
    cfg.ai.active_questions = vec!["page-type".into()];
    assert!(!cfg.ai.enabled);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(
        mock.decisions().len(),
        0,
        "kein Request bei ai.enabled = false"
    );
    assert_eq!(ai(&h.app).await["enabled"], json!(false));
}

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (5) mit Crawl-Datei: Eine Benutzerfrage 1.2.0 läuft im Crawl (Kopie in `ai_questions`); danach wird ihre
// Anweisung im Editor geändert (→ 1.3.0). Die Liste nennt die gespeicherte Version, der Versionsvergleich gespeicherte
// gegen aktuelle Version zeigt `instructions` als geändert (nicht `name`), und die Kopie in der Crawl-Datei bleibt
// unverändert („dieser wird nie verändert“).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn diff_between_stored_and_current_version_shows_changed_fields() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let alpha: Value = serde_json::from_str(&own_q("alpha")).unwrap();
    let cfg = profile(&site, std::slice::from_ref(&alpha));
    assert!(cfg.ai.enabled);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until("alpha in ai_questions", Duration::from_secs(90), || {
        let (all, pending) = answers(&path, "alpha");
        all > 0
            && pending == 0
            && count(
                &path,
                "SELECT COUNT(*) FROM ai_questions WHERE id = ?ID",
                "alpha",
            ) > 0
    })
    .await;

    let list = call(&h.app, "ai.questionsList", Value::Null).await;
    assert_eq!(list["storedVersions"]["alpha"], json!(["1.2.0"]), "{list}");

    let saved = call(
        &h.app,
        "ai.questionsSave",
        json!({ "text": own_q("alpha-changed"), "previousId": "alpha" }),
    )
    .await;
    assert_eq!(saved["version"], json!("1.3.0"), "{saved}");

    let diff = call(
        &h.app,
        "ai.questionsDiff",
        json!({ "a": { "id": "alpha", "version": "1.2.0" }, "b": { "id": "alpha" } }),
    )
    .await;
    assert_eq!(diff["a"]["version"], json!("1.2.0"), "{diff}");
    assert_eq!(diff["b"]["version"], json!("1.3.0"), "{diff}");
    let fields: Vec<String> = diff["changes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|c| c["field"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(fields.iter().any(|f| f.contains("instructions")), "{diff}");
    assert!(!fields.iter().any(|f| f.ends_with("name")), "{diff}");

    let f = ro(&path);
    let stored: String = f
        .conn()
        .query_row(
            "SELECT definition_json FROM ai_questions WHERE id = 'alpha' AND version = '1.2.0'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let stored: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored["instructions"], alpha["instructions"]);
}
