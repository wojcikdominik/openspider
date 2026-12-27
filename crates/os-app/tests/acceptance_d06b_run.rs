//! Unabhängige Abnahme M4-D06b: Wirkung der Ausführung je Frage im KI-Lauf (während und nach dem Crawl) und an der Sperre
//! der Einwilligung, gegen den ai-mock.
//! acceptance: independent
//!
//! Soll aus `docs/spec/08-ai.md` AI-018, AI-032 (Bündelung je Eingabe und Weg) und AI-035. Dazu die Festlegung des
//! Orchestrators vom 27.12.2026 (steht nicht in der Spec): Ablage unter `ai.routing.<Frage-ID>`, ohne Eintrag „automatisch“.
//! Technik (Mock, Fixture-Site, Crawl): `acceptance_d05_support`. Die Antworten des Mocks an Anthropic und Responses passen für
//! die Fixture-Site nicht zum Antwortschema; geprüft wird dort, wohin was gesendet wurde. Den Erfolg mit `Source` und
//! `Model` prüft der Test der Systemfrage mit einer eigenen Site.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use acceptance_d05_support::*;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{
    DefaultOn, ModelChoice, ProviderEndpoint, QuestionRouting, QuestionRoutingMode,
};
use os_model::CrawlConfig;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const HAIKU: &str = "claude-haiku-5-5";
const DECISIONS: &str = "/v1/decisions";
const MESSAGES: &str = "/anthropic/v1/messages";
const RESPONSES: &str = "/v1/responses";

fn structured(provider: &str, model: &str, endpoint: &str) -> QuestionRouting {
    QuestionRouting {
        mode: QuestionRoutingMode::StructuredOutput,
        model: Some(ModelChoice {
            provider: provider.into(),
            model: model.into(),
            endpoint: endpoint.into(),
        }),
    }
}

fn haiku() -> QuestionRouting {
    structured("anthropic", HAIKU, "messages")
}

fn always_decisions() -> QuestionRouting {
    QuestionRouting {
        mode: QuestionRoutingMode::DecisionsApi,
        model: None,
    }
}

/// App mit Testschlüsseln für `keys` und Einwilligung über alle Felder für `consented`; OpenAI und Anthropic auf dem Mock.
fn app_for(mock: &Mock, keys: &[&str], consented: &[&str]) -> Home {
    // Die Standardliste des Mocks kennt Modell X nicht.
    let models = repo_file("tests/fixtures/ai/k4-20-acceptance/anthropic-models.json");
    let models = std::fs::read_to_string(models).unwrap();
    mock.mock
        .set_models("anthropic", serde_json::from_str(&models).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    for k in keys {
        secrets.set(&format!("ai.{k}"), &format!("sk-TEST-D06B-{k}-000000"));
    }
    let config = AppConfig::new(dir.path());
    let mut settings = app_settings(mock, Opts::default());
    settings.ai_app.provider_endpoints.insert(
        "anthropic".into(),
        ProviderEndpoint {
            base_url: Some(mock.server.base_url("anthropic")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(&config.paths.settings).unwrap();
    let gate = ConsentGate::with_store(Arc::new(FileConsentStore::new(
        config.paths.settings.join(CONSENT_FILE),
    )))
    .unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for p in consented {
        gate.grant(ConsentKey::new(*p, "decision", fields.clone()), 1, None)
            .unwrap();
    }
    let app =
        App::new(AppConfig::new(dir.path()).with_secrets(secrets.clone())).expect("App startet");
    Home { dir, secrets, app }
}

/// Profil mit Fragen und Ausführung; die Fragen laufen erst mit „KI-Analyse starten“.
fn config(
    site: &TestSite,
    questions: &[Value],
    routing: &[(&str, QuestionRouting)],
) -> CrawlConfig {
    let mut cfg = profile(site, questions);
    cfg.ai.auto_run = DefaultOn(false);
    for (id, r) in routing {
        cfg.ai.routing.insert((*id).to_string(), r.clone());
    }
    cfg
}

/// Crawl der Site, dann „KI-Analyse starten“ bis zum Ende.
async fn crawl_and_run(h: &Home, cfg: &CrawlConfig) -> std::path::PathBuf {
    h.profile(cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    run_ai(&h.app, true).await.expect("KI-Lauf");
    path
}

/// Alle Texte eines Request-Bodys.
fn texts(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
        Value::Object(o) => o.values().for_each(|x| texts(x, out)),
        _ => {}
    }
}

/// Requests an `suffix`, die die Anweisung der Frage `id` enthalten: Adressen der Seiten.
fn pages_sent(mock: &Mock, suffix: &str, id: &str) -> BTreeSet<String> {
    let marker = format!("Abnahmefrage {id}:");
    mock.log()
        .iter()
        .filter(|r| r.method == "POST" && r.path.ends_with(suffix) && r.body.contains(&marker))
        .filter_map(|r| {
            let mut all = Vec::new();
            texts(&body(r), &mut all);
            labelled(&all.join("\n"), "URL")
        })
        .collect()
}

fn posts(mock: &Mock, suffix: &str) -> usize {
    mock.log()
        .iter()
        .filter(|r| r.method == "POST" && r.path.ends_with(suffix))
        .count()
}

// spec: AI-035
// spec: AI-032
// acceptance: independent
// Drei Fragen mit denselben Feldern, beide Schlüssel vorhanden. `fix-a` und `fix-b` fest auf Modell X: jede Seite geht für sie
// nur an Anthropic, gebündelt in einem Request je Seite (gleiche Eingabe, gleicher Weg). `auto` ohne Eintrag: nur Decisions API.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn structured_output_goes_only_to_model_x_and_other_questions_stay_automatic() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai", "anthropic"], &["openai", "anthropic"]);
    let fields = ["url", "title"];
    let questions = [
        question("fix-a", &fields),
        question("auto", &fields),
        question("fix-b", &fields),
    ];
    let cfg = config(&site, &questions, &[("fix-a", haiku()), ("fix-b", haiku())]);
    let path = crawl_and_run(&h, &cfg).await;

    let scope = in_scope_addresses(&path);
    assert_eq!(scope.len(), 22, "Fixture-Site: |S| = 22");
    for id in ["fix-a", "fix-b"] {
        assert_eq!(pages_sent(&mock, MESSAGES, id), scope, "{id} an Anthropic");
        assert!(pages_sent(&mock, DECISIONS, id).is_empty(), "{id}");
    }
    assert_eq!(pages_sent(&mock, DECISIONS, "auto"), scope);
    assert!(pages_sent(&mock, MESSAGES, "auto").is_empty());
    // Der erste Request je Seite enthält beide Fragen (spätere können Reparaturversuche für einzelne Fragen sein).
    let mut seen = BTreeSet::new();
    for r in mock.log().iter().filter(|r| r.path.ends_with(MESSAGES)) {
        assert_eq!(body(r)["model"], json!(HAIKU), "Modell X");
        let mut all = Vec::new();
        texts(&body(r), &mut all);
        if seen.insert(labelled(&all.join("\n"), "URL")) {
            assert!(
                r.body.contains("Abnahmefrage fix-a:") && r.body.contains("Abnahmefrage fix-b:"),
                "gleiche Eingabe und gleicher Weg: ein Request für beide Fragen"
            );
        }
    }
}

// spec: AI-035
// spec: AI-018
// acceptance: independent
// Modell X darf auch ein OpenAI-Modell mit strukturierter Ausgabe sein: Die Frage läuft über Responses statt über die Decisions
// API, jeder Request mit `store: false`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn structured_output_at_openai_uses_responses_instead_of_decisions() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai"], &["openai"]);
    let routing = [("fix", structured("openai", "gpt-6-luna", "responses"))];
    let cfg = config(&site, &[question("fix", &["url", "title"])], &routing);
    let path = crawl_and_run(&h, &cfg).await;
    assert_eq!(
        pages_sent(&mock, RESPONSES, "fix"),
        in_scope_addresses(&path)
    );
    assert_eq!(posts(&mock, DECISIONS), 0);
    for r in mock.log().iter().filter(|r| r.path.ends_with(RESPONSES)) {
        assert_eq!(body(r)["store"], json!(false));
    }
}

// spec: AI-035
// acceptance: independent
// Kriterium: „immer Decisions API“ ohne OpenAI-Schlüssel → `Error: Missing API key`, kein stiller Wechsel. Die zweite Frage
// ohne Eintrag zeigt, dass der Ersatzweg über Anthropic bereitsteht („automatisch“).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn always_decisions_without_openai_key_is_missing_api_key() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["anthropic"], &["openai", "anthropic"]);
    let questions = [
        question("fix", &["url", "title"]),
        question("auto", &["url", "title"]),
    ];
    let cfg = config(&site, &questions, &[("fix", always_decisions())]);
    let path = crawl_and_run(&h, &cfg).await;
    assert_eq!(
        count_status(&path, "fix", "Error: Missing API key"),
        22,
        "{:?}",
        statuses(&path, "fix")
    );
    assert!(pages_sent(&mock, MESSAGES, "fix").is_empty());
    assert_eq!(posts(&mock, DECISIONS), 0);
    assert_eq!(
        pages_sent(&mock, MESSAGES, "auto"),
        in_scope_addresses(&path)
    );
}

// spec: AI-035
// acceptance: independent
// Dasselbe für „immer strukturierte Ausgabe mit Modell X“: Fehlt der Schlüssel des gewählten Anbieters, geht nichts an OpenAI,
// obwohl dessen Schlüssel vorhanden ist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn structured_output_without_key_of_model_x_does_not_switch() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai"], &["openai", "anthropic"]);
    let cfg = config(
        &site,
        &[question("fix", &["url", "title"])],
        &[("fix", haiku())],
    );
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    // Ohne nutzbaren Anbieter darf der Start auch abgelehnt werden; die Einträge tragen den Status in jedem Fall.
    let _ = run_ai(&h.app, true).await;
    assert_eq!(mock.provider_requests(), 0);
    assert_eq!(
        count_status(&path, "fix", "Error: Missing API key"),
        22,
        "{:?}",
        statuses(&path, "fix")
    );
}

// spec: AI-018
// spec: AI-035
// acceptance: independent
// Einwilligung nur für OpenAI: Die Frage mit fester Ausführung bei Anthropic wartet auf `Pending (consent)` und sendet nichts,
// die automatische Frage läuft.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_consent_for_model_x_nothing_is_sent_there() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai", "anthropic"], &["openai"]);
    let questions = [
        question("fix", &["url", "title"]),
        question("auto", &["url", "title"]),
    ];
    let cfg = config(&site, &questions, &[("fix", haiku())]);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    // Ob der Start mit fehlender Einwilligung gelingt oder abgelehnt wird, legt AI-018 nicht fest; die Einträge schon.
    let _ = run_ai(&h.app, true).await;
    assert_eq!(
        posts(&mock, MESSAGES),
        0,
        "keine Einwilligung für Anthropic"
    );
    assert!(pages_sent(&mock, DECISIONS, "fix").is_empty());
    assert_eq!(
        count_status(&path, "fix", "Pending (consent)"),
        22,
        "{:?}",
        statuses(&path, "fix")
    );
    assert_eq!(
        pages_sent(&mock, DECISIONS, "auto"),
        in_scope_addresses(&path)
    );
}

// spec: AI-035
// acceptance: independent
// Die Ausführung gilt auch für die automatische Ausführung während des Crawls.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn execution_applies_while_crawling() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai", "anthropic"], &["openai", "anthropic"]);
    let questions = [
        question("fix", &["url", "title"]),
        question("auto", &["url", "title"]),
    ];
    let mut cfg = config(&site, &questions, &[("fix", haiku())]);
    cfg.ai.auto_run = DefaultOn(true);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    // Die Warteschlange läuft in Teilen: Auch zwischen zwei Teilen ist kurz kein Eintrag offen.
    wait_until(
        "alle Seiten gesendet, keine offenen Einträge",
        Duration::from_secs(90),
        || {
            let scope = in_scope_addresses(&path);
            pages_sent(&mock, MESSAGES, "fix") == scope
                && pages_sent(&mock, DECISIONS, "auto") == scope
                && q_i64(
                    &path,
                    "SELECT COUNT(*) FROM ai_answers WHERE status LIKE 'Pending%'",
                ) == 0
        },
    )
    .await;
    let scope = in_scope_addresses(&path);
    assert_eq!(pages_sent(&mock, MESSAGES, "fix"), scope);
    assert!(pages_sent(&mock, DECISIONS, "fix").is_empty());
    assert_eq!(pages_sent(&mock, DECISIONS, "auto"), scope);
}

// spec: AI-035
// acceptance: independent
// Nach dem Umstellen der Ausführung bleiben vorhandene Ergebnisse unverändert, bis neu analysiert wird: Ein weiterer Lauf ohne
// offene Einträge sendet nichts. `soft-404`, weil der Mock diese Frage für die Fixture-Site gültig beantwortet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn existing_results_stay_after_changing_the_execution() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai", "anthropic"], &["openai", "anthropic"]);
    let mut cfg = config(&site, &[], &[]);
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec!["soft-404".into()];
    let path = crawl_and_run(&h, &cfg).await;
    let before = statuses(&path, "soft-404");
    assert!(before.contains_key("Success"), "{before:?}");
    let sent = mock.provider_requests();

    let mut dto = call(&h.app, "config.get", Value::Null).await;
    dto["config"]["ai"]["routing"] = json!({ "soft-404": haiku() });
    call(&h.app, "config.set", dto).await;
    // Ohne offene Einträge darf der Start auch abgelehnt werden.
    let _ = run_ai(&h.app, true).await;
    assert_eq!(mock.provider_requests(), sent, "kein neuer Request");
    assert_eq!(statuses(&path, "soft-404"), before);
    let other_source = q_i64(
        &path,
        "SELECT COUNT(*) FROM ai_answers WHERE question_id = 'soft-404' AND source <> 'decisions-api'",
    );
    assert_eq!(other_source, 0, "Source bleibt decisions-api");
}

/// Site mit einer Seite, deren Mock-Antwort (`d01-fb-choice`) zu `page-type` im Ersatzweg passt.
async fn one_page_site(dir: &Path) -> TestSite {
    let page = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Boots</title></head>\
        <body><main><h1>Boots</h1><p>One pair of boots. MOCK-ID:d01-fb-choice</p></main></body></html>";
    std::fs::write(
        dir.join("scenario.toml"),
        format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{page}'''\n"
        ),
    )
    .unwrap();
    let options = SiteOptions {
        port: 0,
        log_requests: true,
    };
    TestSite::start_dir_with(dir, options)
        .await
        .expect("Site startet")
}

// spec: AI-035
// acceptance: independent
// „Je Frage gilt die Routing-Einstellung“, also auch für eine Systemfrage, deren Definition nicht im Profil steht. `Source` und
// `Model` des Ergebnisses nennen den gewählten Weg (AI-036: `self-reported`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn system_question_uses_its_execution_and_names_source_and_model() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = one_page_site(dir.path()).await;
    let mock = Mock::start().await;
    let h = app_for(&mock, &["openai", "anthropic"], &["openai", "anthropic"]);
    let mut cfg = config(&site, &[], &[("page-type", haiku())]);
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec!["page-type".into()];
    let path = crawl_and_run(&h, &cfg).await;

    assert_eq!(posts(&mock, DECISIONS), 0);
    assert!(posts(&mock, MESSAGES) > 0);
    let (status, source, model): (String, Option<String>, Option<String>) = ro(&path)
        .conn()
        .query_row(
            "SELECT status, source, model FROM ai_answers WHERE question_id = 'page-type'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(status, "Success");
    assert_eq!(source.as_deref(), Some("self-reported"));
    assert_eq!(model.as_deref(), Some(HAIKU));
}
