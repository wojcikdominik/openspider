//! M4-N01 (Auflagen C2, C13, C8): `ai.suggestRun` in der App über den Laufrahmen `os_ai::run` (M4-D05) gegen den ai-mock –
//! Kostenbestätigung, Einwilligung aus dem App-Speicher, Besitz (`RunOwner`) in jedem Ende-Pfad, `RunControl` im Register
//! der Crawl-Datei (Stoppen, Schließen), Meldung „unterbrochen“, Nachlauf an den Ende-Pfaden (08 AI-071, Nachträge
//! K4-32/K4-33) und übernommene URLs außen vor (auch im Voranschlag). Szenario `hold` des ai-mock; nur erfundene Schlüssel.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use std::time::{Duration, Instant};

use os_ai::tasks::suggest::Element;
use os_app::{ErrorCode, WindowId};
use os_store::ai::suggestions::ReviewStatus;
use serde_json::{json, Value};
use support::*;

const LIGHT: &str = "Leichte Wanderschuhe für Damen und Herren";
const PACKS: &str = "Rucksäcke für Wanderungen im großen Vergleich";

fn dup(path: &str) -> String {
    format!("duplicate_candidate:{BASE}{path}")
}

struct Setup {
    _dir: tempfile::TempDir,
    mock: Mock,
    app: os_app::App,
    path: std::path::PathBuf,
}

async fn setup(threshold: u64, concurrency: u16, consent: bool) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggest.ospider");
    crawl(&path, Inputs::Stored);
    let mock = Mock::start().await;
    let app = app(&dir.path().join("home"), &mock, threshold, concurrency);
    open_in(&app, &path);
    if consent {
        grant(&app, &Element::ALL);
    }
    Setup {
        _dir: dir,
        mock,
        app,
        path,
    }
}

fn a_and_b() -> Value {
    json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}, "confirmed": true})
}

/// Ergebnis des Kriteriums „Stoppen“ aus AI-071 (Nachtrag K4-32).
fn assert_stop_result(path: &std::path::Path) {
    let a = record(path, "/a/", Element::Title).unwrap();
    let b = record(path, "/b/", Element::Title).unwrap();
    assert_eq!(first(&a), LIGHT, "{a:?}");
    assert_eq!(violations_of(&b, LIGHT), [dup("/a/")]);
    assert_eq!(first(&b), PACKS, "{b:?}");
    assert!(!a.provisional && !b.provisional, "nicht vorläufig");
}

// spec: AI-070 [M4]
// spec: AI-071 [M4]
// spec: AI-072 [M4]
// Ersatz des Platzhalters `pending_m4_v01::app_run_against_the_mock`: Ausführung von `ai.suggestRun` in der App gegen den
// ai-mock (Anbieter und Schlüssel aus der Modellwahl, Basis-URL aus den App-Einstellungen), Standard-Geltungsbereich beider
// Elemente → je URL und Element ein Request mit dem Seitentext der URL, Ergebnisse in der Crawl-Datei (Tab „AI
// Suggestions“), Laufzeile bestätigt und abgeschlossen, Besitz danach frei.
#[tokio::test]
async fn confirmed_run_against_the_mock_fills_the_suggestions() {
    let s = setup(NO_CONFIRMATION, 2, true).await;
    let op = call(
        &s.app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title", "suggest-meta"], "confirmed": true}),
    )
    .await
    .unwrap();
    assert_eq!(op["labelKey"], "op-ai-suggest");
    let result = result_of(&s.app, &op).await;
    assert_eq!(result["end"], "Completed", "{result}");
    let titles = &result["elements"][0];
    assert_eq!(
        (titles["element"].as_str(), titles["entries"].as_u64()),
        (Some("title"), Some(7))
    );
    assert_eq!(result["elements"][1]["entries"], 5);
    let requests = s.mock.responses();
    assert_eq!(requests.len() as u64, result["requests"].as_u64().unwrap());
    assert!(
        requests.len() >= 12,
        "je URL und Element mindestens ein Request"
    );
    let bodies: Vec<String> = requests.iter().map(|r| r.body.clone()).collect();
    assert_eq!(
        bodies
            .iter()
            .filter(|b| b.contains("MOCK-ID:v01-a"))
            .count(),
        1,
        "/a/ genau einmal (Title)"
    );
    let a = record(&s.path, "/a/", Element::Title).unwrap();
    assert_eq!((a.status.as_str(), first(&a)), ("Valid", LIGHT));
    assert!(!a.provisional);
    let m4 = record(&s.path, "/m4/", Element::MetaDescription).unwrap();
    assert_eq!(m4.status, "Valid");
    let f = os_store::CrawlFile::open(&s.path, os_store::OpenMode::ReadOnly).unwrap();
    let run_id = result["runId"].as_i64().unwrap();
    assert!(os_store::ai::answers::confirmed_at(f.conn(), run_id)
        .unwrap()
        .is_some());
    let ended: Option<String> = f
        .conn()
        .query_row(
            "SELECT ended_at FROM ai_runs WHERE id = ?1",
            [run_id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(ended.is_some(), "Laufzeile abgeschlossen");
    assert_eq!(meta(&s.path, "owner_pid"), "", "Besitz frei");
}

// spec: AI-070 [M4]
// spec: AI-012 [M4]
// Ersatz des Platzhalters `pending_m4_v01::app_run_asks_for_cost_confirmation` (Kernteil; Dialog: Vitest `run.test.tsx`,
// Playwright `suggestions.spec.ts`): Ohne Bestätigung sendet `ai.suggestRun` nichts, die Einträge warten mit
// `Pending (confirmation)`; `ai.costEstimate` zeigt die Zeile der Vorschlagsaufgabe mit den Requests des Laufs (Dialog
// „Kostenvoranschlag“); mit `confirmed` läuft der Lauf.
#[tokio::test]
async fn no_request_before_confirmation_then_the_run() {
    let s = setup(0, 2, true).await;
    let op = call(
        &s.app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}}),
    )
    .await
    .unwrap();
    let result = result_of(&s.app, &op).await;
    assert_eq!(result["state"], "pendingConfirmation");
    assert_eq!(s.mock.responses().len(), 0, "kein Request vor „Starten“");
    let a = record(&s.path, "/a/", Element::Title).unwrap();
    assert_eq!(a.status, "Pending (confirmation)");
    let view = call(
        &s.app,
        "ai.costEstimate",
        json!({"tasks": ["suggest-title"]}),
    )
    .await
    .unwrap();
    assert_eq!(view["confirmationRequired"], true, "{view}");
    let text = view.to_string();
    assert!(
        text.contains("suggest-title"),
        "Zeile der Vorschlagsaufgabe: {view}"
    );
    let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
    let result = result_of(&s.app, &op).await;
    assert_eq!(result["end"], "Completed");
    assert_eq!(s.mock.responses().len(), 2);
}

// spec: AI-018 [M4]
// Ersatz des Platzhalters `pending_m4_v01::app_run_uses_the_stored_consent`: Einwilligung aus dem Speicher der App
// (je Installation). Ohne Einwilligung enden die Einträge mit `Pending (consent)`, der ai-mock zählt 0 Requests; nach der
// Einwilligung (gespeichert über `ai_consent::consent_gate`) sendet derselbe Lauf.
#[tokio::test]
async fn consent_comes_from_the_app_store() {
    let s = setup(NO_CONFIRMATION, 2, false).await;
    let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
    result_of(&s.app, &op).await;
    assert_eq!(s.mock.responses().len(), 0);
    let a = record(&s.path, "/a/", Element::Title).unwrap();
    assert_eq!(a.status, "Pending (consent)");
    grant(&s.app, &[Element::Title]);
    let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
    result_of(&s.app, &op).await;
    assert_eq!(s.mock.responses().len(), 2);
    assert_stop_result(&s.path);
}

// spec: AI-020 [M4]
// Lauf über den Laufrahmen: Ein unterbrochener Crawl (gespeichert `Running`, Heartbeat 11 s alt) wird mit „Crawl ist
// unterbrochen – zuerst fortsetzen oder stoppen“ abgelehnt (Datei byte-gleich, 0 Requests); ein fremd geführter mit `busy`.
#[tokio::test]
async fn interrupted_and_foreign_crawls_are_rejected() {
    let s = setup(NO_CONFIRMATION, 2, true).await;
    let set = |pairs: &[(&str, String)]| {
        let f = os_store::CrawlFile::open(&s.path, os_store::OpenMode::ReadWrite).unwrap();
        for (k, v) in pairs {
            f.set_meta(k, v).unwrap();
        }
        f.checkpoint_and_truncate().unwrap();
    };
    let iso = |offset: i64| {
        os_model::Timestamp::from_unix_millis(
            os_model::Clock::now(&os_model::SystemClock).unix_millis() + offset,
        )
        .to_db()
    };
    set(&[
        ("state", "Running".into()),
        ("owner_kind", "app".into()),
        ("owner_pid", "424242".into()),
        ("heartbeat_at", iso(-11_000)),
    ]);
    let before = std::fs::read(&s.path).unwrap();
    let err = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap_err();
    assert_eq!(err.message_key, "err-ai-run-interrupted");
    assert_eq!(
        err.args.get("en"),
        Some(&json!("Crawl was interrupted – resume or stop it first"))
    );
    assert_eq!(std::fs::read(&s.path).unwrap(), before, "Datei byte-gleich");
    set(&[
        ("state", "Completed".into()),
        ("owner_kind", "cli".into()),
        ("heartbeat_at", iso(0)),
    ]);
    let err = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Busy);
    assert_eq!(err.message_key, "err-ai-run-foreign");
    assert_eq!(s.mock.responses().len(), 0);
}

// spec: AI-071 [M4]
// spec: AI-020 [M4]
// Nachtrag K4-32 „Stoppen“ (Weg der App: `os_ai::run::controls().stop`, die Schaltfläche baut M4-D02): `hold` mit
// `count = 2`, gleichzeitige Anfragen = 2; Stoppen, während beide gehalten werden; beide freigeben → beide übernommen,
// Mock-Log 2 Requests, Nachlauf: `/a/` Kandidat 1 „Leichte …“, `/b/` dieser Kandidat mit `duplicate_candidate:…/a/`,
// Kandidat 1 „Rucksäcke …“, beide nicht vorläufig. Besitz während des Laufs bei der App, danach frei.
#[tokio::test]
async fn stop_takes_over_held_requests_and_runs_the_post_pass() {
    let s = setup(NO_CONFIRMATION, 2, true).await;
    s.mock.hold(2).await;
    let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
    until("zwei gehalten", || s.mock.held() == 2).await;
    assert_eq!(meta(&s.path, "owner_kind"), "app");
    assert_eq!(meta(&s.path, "owner_pid"), std::process::id().to_string());
    os_ai::run::controls().stop(&s.path);
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.mock.release(2).await;
    let result = result_of(&s.app, &op).await;
    assert_eq!(result["end"], "Stopped", "{result}");
    assert_eq!(s.mock.responses().len(), 2);
    assert_stop_result(&s.path);
    assert_eq!(meta(&s.path, "owner_pid"), "", "Besitz frei");
}

/// Zeitbudget-Spur: Wanduhr-Budgets laufen getrennt und ohne parallele Last
/// (`cargo test -- zeitbudget:: --test-threads=1`); der Hauptlauf überspringt sie mit `--skip zeitbudget::`.
mod zeitbudget {
    use super::*;

    // spec: AI-071 [M4]
    // spec: AI-020 [M4]
    // Nachtrag K4-32 „Absturz“, Variante „die App wird geordnet beendet“ (Schließen der Crawl-Datei bricht den Lauf ab):
    // `hold` mit `count = 1` (ein Request gehalten, der andere beantwortet) → Abbruch in ≤ 3 s, kein Nachlauf: der beantwortete
    // Eintrag hat Kandidaten und ist vorläufig, der andere ist `Pending`, Besitz frei. Ein neuer Lauf mit demselben
    // Geltungsbereich sendet genau 1 Request und endet mit dem Ergebnis des Kriteriums „Stoppen“.
    #[tokio::test]
    async fn closing_the_file_aborts_without_post_pass_and_the_next_run_repeats_it() {
        let s = setup(NO_CONFIRMATION, 2, true).await;
        s.mock.hold(1).await;
        let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
        let answered = || {
            ["/a/", "/b/"]
                .iter()
                .filter(|p| record(&s.path, p, Element::Title).is_some_and(|r| r.status == "Valid"))
                .count()
        };
        until("einer gehalten, einer beantwortet", || {
            s.mock.held() == 1 && answered() == 1
        })
        .await;
        let started = Instant::now();
        os_app::session::close(&s.app, &WindowId("main".into()), false);
        let result = result_of(&s.app, &op).await;
        assert!(
            started.elapsed() <= Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(result["end"], "Aborted", "{result}");
        let rows: Vec<_> = ["/a/", "/b/"]
            .iter()
            .map(|p| record(&s.path, p, Element::Title).unwrap())
            .collect();
        let done: Vec<_> = rows.iter().filter(|r| r.status == "Valid").collect();
        let open: Vec<_> = rows.iter().filter(|r| r.status == "Pending").collect();
        assert_eq!((done.len(), open.len()), (1, 1), "{rows:?}");
        assert!(
            done[0].provisional && !done[0].candidates.is_empty(),
            "vorläufig"
        );
        assert_eq!(meta(&s.path, "owner_pid"), "", "Besitz frei");
        open_in(&s.app, &s.path);
        let before = s.mock.responses().len();
        let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
        let result = result_of(&s.app, &op).await;
        assert_eq!(result["end"], "Completed");
        assert_eq!(s.mock.responses().len(), before + 1, "genau 1 Request");
        assert_stop_result(&s.path);
    }

    // spec: AI-020 [M4]
    // spec: AI-071 [M4]
    // Nachtrag K4-13 (gleiche Regel wie beim Entscheidungslauf, M4-N01 Teil 4 C5): Der Command `crawl.clear` wird während
    // eines Vorschlagslaufs nicht mit `busy` abgewiesen, sondern bricht ihn ab (≤ 3 s): kein Nachlauf, der gehaltene Eintrag
    // bleibt `Pending`, Besitz frei. Ein neuer Lauf sendet genau den offenen Eintrag.
    #[tokio::test]
    async fn crawl_clear_aborts_a_suggestion_run_instead_of_busy() {
        let s = setup(NO_CONFIRMATION, 2, true).await;
        s.mock.hold(1).await;
        let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
        let answered = || {
            ["/a/", "/b/"]
                .iter()
                .filter(|p| record(&s.path, p, Element::Title).is_some_and(|r| r.status == "Valid"))
                .count()
        };
        until("einer gehalten, einer beantwortet", || {
            s.mock.held() == 1 && answered() == 1
        })
        .await;
        let started = Instant::now();
        call(&s.app, "crawl.clear", Value::Null)
            .await
            .expect("Schließen während des Vorschlagslaufs");
        let result = result_of(&s.app, &op).await;
        assert!(
            started.elapsed() <= Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(result["end"], "Aborted", "{result}");
        let open: Vec<_> = ["/a/", "/b/"]
            .iter()
            .map(|p| record(&s.path, p, Element::Title).unwrap())
            .filter(|r| r.status == "Pending")
            .collect();
        assert_eq!(open.len(), 1, "{open:?}");
        assert_eq!(meta(&s.path, "owner_pid"), "", "Besitz frei");
        open_in(&s.app, &s.path);
        let before = s.mock.responses().len();
        let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
        assert_eq!(result_of(&s.app, &op).await["end"], "Completed");
        assert_eq!(s.mock.responses().len(), before + 1, "genau 1 Request");
        assert_stop_result(&s.path);
    }
}

// spec: AI-071 [M4]
// spec: AI-076 [M4]
// Nachtrag K4-33 (ergänzt 28.11.2026) und AI-076 „Zurücksetzen“: Nach „Übernehmen“ bei `/a/` zählt `ai.suggestPlan` für
// `/a/` keinen Eintrag mehr (Voranschlag), ein Lauf über `/a/` und `/b/` sendet nichts für `/a/` und lässt `/a/`
// unverändert `Accepted`; nach „Zurücksetzen“ ist `/a/` wieder Eintrag des Voranschlags.
#[tokio::test]
async fn accepted_urls_are_left_out_of_estimate_and_run() {
    let s = setup(NO_CONFIRMATION, 2, true).await;
    let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
    result_of(&s.app, &op).await;
    let review =
        |action: &str| json!({"urlIds": [id_of("/a/")], "element": "title", "action": action});
    call(&s.app, "ai.suggestReview", review("accept"))
        .await
        .unwrap();
    let scope = json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/"), id_of("/b/")]}});
    let plan = call(&s.app, "ai.suggestPlan", scope.clone()).await.unwrap();
    assert_eq!(
        plan["elements"][0]["urlIds"],
        json!([id_of("/b/")]),
        "{plan}"
    );
    let a_before = record(&s.path, "/a/", Element::Title).unwrap();
    let before = s.mock.responses().len();
    let op = call(&s.app, "ai.suggestRun", a_and_b()).await.unwrap();
    let result = result_of(&s.app, &op).await;
    assert_eq!(result["elements"][0]["entries"], 1);
    assert!(s.mock.responses()[before..]
        .iter()
        .all(|r| !r.body.contains("MOCK-ID:v01-a")));
    let a = record(&s.path, "/a/", Element::Title).unwrap();
    assert_eq!(a, a_before);
    assert_eq!(a.review, ReviewStatus::Accepted);
    call(&s.app, "ai.suggestReview", review("reset"))
        .await
        .unwrap();
    let plan = call(&s.app, "ai.suggestPlan", scope).await.unwrap();
    assert_eq!(plan["elements"][0]["entries"], 2, "{plan}");
}
