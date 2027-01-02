//! Platzhalter M4-K06 (Plan M4 E4): Kriterien aus AI-015, AI-017, AI-020 (K4-15) und AI-021, die erst mit späteren
//! Paketen auf Lauf-, Adapter-, Protokoll- oder Oberflächenebene prüfbar sind. Die Bibliotheksteile sind in
//! `cache_*.rs`, `limits_*.rs` und `schema_*.rs` geprüft.
//!
//! Aufgelöst durch M4-N01 (Teil 2, Auflage D3; Regel M4.md E4, Nachtrag 28.11.2026): Platzhalter, deren Verhalten ein
//! anderer Test mit derselben Spec-ID prüft, sind gelöscht (Ersatztests im Bericht `docs/plan/M4-reports/n01.md`); die
//! übrigen sind durch echte Tests ersetzt (Läufe über `DecisionRun` gegen ai-mock, Prüfstand der D01-Abnahme). Den
//! Platzhalter zu AI-057 ersetzt M4-D03 (zweite Etappe); den Rate-Limit-Hinweis (AI-017) prüft M4-D02b in os-app
//! `ai_decisions_run_status.rs` und `ApiProgress` (Platzhalter nach E4 gelöscht).
mod acceptance_d01_support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use acceptance_d01_support as s;
use os_ai::decisions::exec::{RunOptions, Selection};
use os_ai::decisions::fallback::{answer_schema, bundle_schema};
use os_ai::decisions::format::QuestionDef;
use os_ai::decisions::library::load_dir;
use os_ai::limits::{BackoffPolicy, Limiter, LimitsConfig, ProviderLimits, TokioClock};
use os_ai::schema::strict_violations;

// spec: AI-015 [M4]
// Kriterium: „Erster Lauf der Seitentyp-Frage auf der Fixture-Site → 22 Requests (Mock-Log); zweiter Lauf → 0 Requests,
// 22 × `Success (cached)`, 3 × `Skipped (scope)`, Kosten 0.“ Fixture-Site wie in der D01-Abnahme nachgebildet.
#[tokio::test]
async fn cache_second_run_of_page_type_question_sends_no_request() {
    let bench = s::Bench::new(&["openai"], 1).await;
    let items = s::site(|i| format!("Page {i}."));
    let questions = [s::active(s::page_type(&["title"]))];
    bench.run(&questions, &items, s::options()).await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 22, "erster Lauf");
    assert_eq!(bench.count("page-type", "Success"), 22);
    let cost_first = bench.logged_cost();
    let again = RunOptions {
        selection: Selection::All,
        ..RunOptions::default()
    };
    bench.run(&questions, &items, again).await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 22, "zweiter Lauf: 0");
    assert_eq!(bench.count("page-type", "Success (cached)"), 22);
    assert_eq!(bench.count("page-type", "Skipped (scope)"), 3);
    assert_eq!(
        bench.logged_cost(),
        cost_first,
        "Kosten des zweiten Laufs 0"
    );
}

// spec: AI-015
// Parametrisierte Systemfrage AI-057 (lokale Vorprüfung aus), zwei Seiten mit gleichem Text und `lang="de"` bzw.
// `lang="en"` → 2 Cache-Einträge; erneuter Lauf → 0 Requests.
#[tokio::test]
async fn cache_parameterised_language_question_keeps_one_entry_per_code() {
    let bench = s::Bench::new(&["openai"], 1).await;
    let page = |id: i64, code: &str| {
        let mut item = s::page(id, "Same page", "Same text.");
        item.data.html_lang = Some(code.into());
        item
    };
    let items = [page(1, "de"), page(2, "en")];
    let def = os_ai::decisions::library::bundled()
        .expect("eingebettete Systembibliothek")
        .into_iter()
        .find(|q| q.id == "language-matches-html-lang")
        .expect("Systemfrage AI-057");
    let questions = [s::active(def)];
    let without_check = || RunOptions {
        local_language: None,
        ..s::options()
    };
    bench.run(&questions, &items, without_check()).await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 2, "erster Lauf");
    assert_eq!(bench.cache_rows(), 2, "ein Cache-Eintrag je Code");
    let again = RunOptions {
        selection: Selection::All,
        ..without_check()
    };
    bench.run(&questions, &items, again).await;
    assert_eq!(bench.mock.posts(s::DECISIONS).len(), 2, "zweiter Lauf: 0");
    assert_eq!(bench.cache_rows(), 2);
}

fn limiter_with_timeout(timeout: Duration) -> Limiter {
    let mut config = LimitsConfig {
        backoff: BackoffPolicy {
            base: Duration::from_millis(2),
            factor: 2.0,
            cap: Duration::from_millis(20),
            jitter: 0.0,
        },
        ..LimitsConfig::default()
    };
    let limits = ProviderLimits {
        concurrent_requests: 1,
        timeout,
    };
    config.default_provider = limits;
    for provider in ["openai", "anthropic", "openrouter", "ollama"] {
        config.providers.insert(provider.into(), limits);
    }
    Limiter::new(config, Arc::new(TokioClock::new()))
}

// spec: AI-017 [M4]
// Kriterium: „Bei einem Request mit mehreren Decision-Fragen gilt ein Timeout für alle Fragen dieses Requests.“ Im Test
// 1 s statt 30 s (Statuswert `Error: Timeout nach <n> s` wie INTEG-179).
#[tokio::test]
async fn limits_multi_question_request_shares_one_timeout() {
    let mut bench = s::Bench::new(&["openai"], 1).await;
    bench.limiter = limiter_with_timeout(Duration::from_secs(1));
    bench.mock.scenario("openai", "hang", 100).await;
    let questions = [
        s::active(s::predicate("t-q1", "Timeout Q1", &["title"])),
        s::active(s::predicate("t-q2", "Timeout Q2", &["title"])),
        s::active(s::predicate("t-q3", "Timeout Q3", &["title"])),
    ];
    bench
        .run(
            &questions,
            &[s::page(1, "Hanging page", "Text.")],
            s::options(),
        )
        .await;
    let posts = bench.mock.bodies(s::DECISIONS);
    assert!(!posts.is_empty());
    for body in &posts {
        assert_eq!(
            s::decision_names(body).len(),
            3,
            "ein Request für alle Fragen"
        );
    }
    for q in ["t-q1", "t-q2", "t-q3"] {
        assert_eq!(bench.status(1, q), "Error: Timeout nach 1 s", "{q}");
    }
    assert_eq!(
        bench.log_rows().len(),
        1,
        "eine Protokollzeile für den Request"
    );
}

fn library_questions() -> Vec<QuestionDef> {
    let root = s::repo_root();
    // Ausgelieferte Fragen: die eingebettete Systembibliothek (K4-64, über `library::bundled()`, K4-63).
    let mut out = os_ai::decisions::library::bundled().expect("eingebettete Systembibliothek");
    for dir in [
        "tests/fixtures/ai/decisions/lib-v1",
        "tests/fixtures/ai/decisions/lib-v2",
        "tests/fixtures/ai/decisions/questions/valid",
    ] {
        let path = root.join(Path::new(dir));
        if path.is_dir() {
            out.extend(load_dir(&path).unwrap_or_else(|e| panic!("{dir}: {e:?}")));
        }
    }
    out
}

// spec: AI-021 [M4]
// Kriterium: „Alle Aufgabenschemas sind mit dem strikten Modus der Anbieter verträglich: … Ein CI-Test prüft das für alle
// Schemas unter `resources/ai/schemas/` und für alle automatisch erzeugten Fallback-Schemas (AI-034) der
// Fragenbibliothek.“ (Teil `resources/ai/schemas/`: `schema_strict.rs`.) Bibliothek: ausgelieferte Fragen
// (`resources/ai/questions`) und die Fragen-Fixtures; je Frage das Antwortschema und das Bündelschema aller Fragen.
#[test]
fn schema_generated_fallback_schemas_are_strict() {
    let questions = library_questions();
    assert!(!questions.is_empty(), "Fragenbibliothek leer");
    for q in &questions {
        let schema = answer_schema(q);
        let violations = strict_violations(&schema);
        assert!(violations.is_empty(), "{}: {violations:?}", q.id);
    }
    let refs: Vec<&QuestionDef> = questions.iter().collect();
    for chunk in refs.chunks(10) {
        let bundle = bundle_schema(chunk);
        let violations = strict_violations(&bundle);
        assert!(violations.is_empty(), "Bündel: {violations:?}");
    }
}
