//! M4-D01b: Systemfragen im KI-Lauf (08 AI-031, Nachtrag 29.11.2026, Klärung K4-63): `run::items::active_questions` löst
//! jede `id` zuerst gegen die eingebettete Systembibliothek (`library::bundled()`) auf, dann gegen `ai.questions`; bei
//! gleicher `id` gewinnt die Systemfrage, der Profileintrag wird nicht verwendet und als Hinweis gemeldet (`notices`,
//! 08 AI-020, Nachtrag 28.11.2026 (d)). Läufe gegen den ai-mock auf der Fixture-Site `tests/fixtures/ai/site/`.
#[path = "run_support.rs"]
mod rs;

use os_ai::decisions::format::QuestionDef;
use os_ai::decisions::library::bundled;
use std::sync::Arc;

use os_ai::run::items::{
    active_questions, resolve_active_questions, PROFILE_ENTRY_SHADOWED_DE,
    PROFILE_ENTRY_SHADOWED_EN,
};
use os_ai::run::job::RunNotice;
use os_ai::run::{run_decisions, DecisionQueue, EnvFactory, JobConfirmation};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueStart, PageAiFields};
use os_model::CrawlConfig;
use rs::*;
use serde_json::Value;

const PAGE_TYPE: &str = "page-type";

fn system(id: &str) -> QuestionDef {
    bundled().unwrap().into_iter().find(|q| q.id == id).unwrap()
}

/// Profil ohne Fragendefinitionen, aktiv nur `ids`.
fn ids_only(ids: &[&str]) -> CrawlConfig {
    let mut cfg = config(&[], 5_000_000);
    cfg.ai.active_questions = ids.iter().map(|s| s.to_string()).collect();
    cfg
}

/// Seiten der Fixture-Site mit extrahierten strukturierten Daten (leere Liste statt „nicht vorhanden“), damit die
/// Seitentyp-Frage (Eingabe `structured_data_types`, AI-050) nicht `Skipped (input unavailable)` erhält.
fn pages() -> Vec<PageAiFields> {
    site_pages("site")
        .into_iter()
        .map(|mut p| {
            p.structured_data_types = Some(Vec::new());
            p
        })
        .collect()
}

/// Gesendete Fragen (Name → instructions) aller Decisions-Requests.
fn sent_instructions(mock: &Mock) -> Vec<(String, String)> {
    mock.bodies(DECISIONS)
        .iter()
        .flat_map(|b| b["questions"].as_array().unwrap().clone())
        .map(|q| {
            (
                q["name"].as_str().unwrap().to_string(),
                q["instructions"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn stored_definitions(path: &std::path::Path, id: &str) -> Vec<(String, String)> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare("SELECT version, definition_json FROM ai_questions WHERE id = ?1")
        .unwrap();
    let rows = stmt
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<(String, String)>, _>>()
        .unwrap();
    rows
}

// spec: AI-031 [M4]
// Nachtrag 29.11.2026 (K4-63): „Profil nur mit `ai.active_questions = ["page-type"]` (ohne Eintrag in `ai.questions`) →
// der KI-Lauf erzeugt Einträge der Systemfrage AI-050, kein Fehler „Frage nicht im Profil“.“
#[tokio::test]
async fn active_id_of_a_system_question_runs_without_profile_entry() {
    let cfg = ids_only(&[PAGE_TYPE]);
    assert!(cfg.ai.questions.is_empty());
    let (active, errors) = active_questions(&cfg, &[]);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].def, system(PAGE_TYPE));

    let mock = Mock::start().await;
    let dir = tmp("d01b-system");
    let pages = pages();
    let path = crawl_file(&dir.0, &pages);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert!(out.notices.is_empty(), "{:?}", out.notices);
    let c = counts(&path, PAGE_TYPE);
    assert_eq!(c.get("Success"), Some(&22), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
    assert_eq!(decisions_posts(&mock), 22);
    let want = system(PAGE_TYPE);
    for (name, instructions) in sent_instructions(&mock) {
        assert_eq!(name, "page_type");
        assert_eq!(instructions, want.instructions);
    }
    let stored = stored_definitions(&path, PAGE_TYPE);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, want.version.to_string());
    assert_eq!(stored[0].1, want.canonical_json());
}

// spec: AI-031 [M4]
// Nachtrag 29.11.2026 (K4-63): „Profil mit einem Eintrag `page-type` in `ai.questions`, dessen Definition abweicht → der
// Lauf verwendet die Systemfrage (gesendeter Fragentext und Version wie in der Bibliothek) und meldet den Profileintrag
// als Hinweis.“ Profileintrag: Seitentyp-Frage der D01-Fixtures (andere `name`, `instructions` und Eingaben).
#[tokio::test]
async fn deviating_profile_entry_is_not_used_and_reported() {
    let entry = question_json(PAGE_TYPE);
    let want = system(PAGE_TYPE);
    assert_ne!(
        entry["instructions"].as_str().unwrap(),
        want.instructions,
        "Fixture weicht ab"
    );
    let cfg = config(std::slice::from_ref(&entry), 5_000_000);
    let (active, errors) = active_questions(&cfg, &[]);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].def, want, "die Systemfrage gilt");
    assert_eq!(
        errors,
        vec![format!("{PAGE_TYPE}: {PROFILE_ENTRY_SHADOWED_DE}")]
    );

    let mock = Mock::start().await;
    let dir = tmp("d01b-shadowed");
    let pages = pages();
    let path = crawl_file(&dir.0, &pages);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert_eq!(
        out.notices,
        vec![RunNotice::ProfileEntryShadowed {
            question: PAGE_TYPE.into()
        }]
    );
    assert_eq!(counts(&path, PAGE_TYPE).get("Success"), Some(&22));
    let sent = sent_instructions(&mock);
    assert_eq!(sent.len(), 22);
    assert!(sent.iter().all(|(_, i)| *i == want.instructions));
    let stored = stored_definitions(&path, PAGE_TYPE);
    assert_eq!(stored.len(), 1, "nur die Systemfassung in ai_questions");
    assert_eq!(stored[0].1, want.canonical_json());
    let stored: Value = serde_json::from_str(&stored[0].1).unwrap();
    assert_eq!(stored["name"], want.name.as_str());
}

// spec: AI-031 [M4]
// Auflösung in der Reihenfolge von `ai.active_questions`: Systemfragen ohne Profileintrag, Benutzerfragen aus
// `ai.questions`, unbekannte `id`s weiter mit „Frage nicht im Profil“; `only` schränkt ein. Ein Profileintrag mit der
// `id` einer nicht aktiven Systemfrage bleibt ohne Hinweis (er ist ohnehin nicht aktiv).
#[test]
fn ids_resolve_against_system_then_profile_in_order() {
    let mut user = question_json("soft-404");
    user["id"] = Value::from("d01b-user-question");
    user["name"] = Value::from("D01b User Question");
    let mut cfg = config(&[user, question_json(PAGE_TYPE)], 5_000_000);
    cfg.ai.active_questions = vec![
        "title-matches-content".into(),
        "d01b-user-question".into(),
        "d01b-unknown".into(),
        "soft-404".into(),
    ];
    let (active, errors) = active_questions(&cfg, &[]);
    let ids: Vec<&str> = active.iter().map(|q| q.def.id.as_str()).collect();
    assert_eq!(
        ids,
        ["title-matches-content", "d01b-user-question", "soft-404"]
    );
    assert_eq!(active[0].def, system("title-matches-content"));
    assert_eq!(active[2].def, system("soft-404"));
    assert_eq!(
        errors,
        vec!["d01b-unknown: Frage nicht im Profil".to_string()]
    );

    let (active, errors) = active_questions(&cfg, &["d01b-user-question".to_string()]);
    assert_eq!(active.len(), 1);
    assert!(errors.is_empty());

    let mut off = cfg.clone();
    off.ai.enabled = false;
    assert!(active_questions(&off, &[]).0.is_empty());
}

// spec: AI-020 [M4]
// spec: AI-031 [M4]
// Nachtrag 28.11.2026 (d) zu AI-020: „je Meldung die Frage und der Text de/en“. Der nicht verwendete Profileintrag
// (AI-031, Nachtrag 29.11.2026, K4-63) ist eine eigene Meldungsart: Sie trägt die Frage-ID, de und en unterscheiden sich
// und entsprechen den Konstanten; `resolve_active_questions` liefert ihn typisiert (nicht als Fehlertext); die
// KI-Warteschlange meldet ihn ohne „nicht ausführbar“, weil die Frage (als Systemfrage) läuft.
#[tokio::test]
async fn shadowed_profile_entry_is_its_own_notice_kind() {
    let notice = RunNotice::ProfileEntryShadowed {
        question: PAGE_TYPE.into(),
    };
    assert_eq!(notice.question(), PAGE_TYPE);
    assert_eq!(notice.message_de(), PROFILE_ENTRY_SHADOWED_DE);
    assert_eq!(notice.message_en(), PROFILE_ENTRY_SHADOWED_EN);
    assert_ne!(notice.message_de(), notice.message_en());
    assert_eq!(
        notice.diagnostic_de(),
        format!("{PAGE_TYPE}: {PROFILE_ENTRY_SHADOWED_DE}")
    );

    let cfg = config(&[question_json(PAGE_TYPE)], 5_000_000);
    let resolved = resolve_active_questions(&cfg, &[]);
    assert_eq!(resolved.shadowed, vec![PAGE_TYPE.to_string()]);
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
    assert_eq!(resolved.questions.len(), 1);

    let mock = Mock::start().await;
    let dir = tmp("d01b-queue-shadowed");
    let pages = pages();
    let path = crawl_file(&dir.0, &pages);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    let start = AiQueueStart {
        crawl_file: path.clone(),
        config: cfg.clone(),
        resumed: false,
        owner_kind: "app",
        existing: None,
    };
    if let Some(session) = DecisionQueue::new(factory).begin(start) {
        session.end(AiQueueEnd::Drain).await;
    }
    let notes = os_ai::run::notes();
    let line = format!("{PAGE_TYPE}: {PROFILE_ENTRY_SHADOWED_DE}");
    assert!(notes.iter().any(|n| *n == line), "{notes:?}");
    assert!(
        !notes
            .iter()
            .any(|n| n.contains("nicht ausführbar") && n.contains(PROFILE_ENTRY_SHADOWED_DE)),
        "{notes:?}"
    );
}
