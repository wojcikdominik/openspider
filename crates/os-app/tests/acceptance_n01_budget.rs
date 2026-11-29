//! Unabhängige Abnahme M4-N01 (Kern über die öffentliche Schnittstelle von `os_ai::decisions::exec`): kostenlose
//! Einträge bei erreichtem Budget (08 AI-013, Nachtrag 28.11.2026, Klärung K4-60 (a)).
//!
//! Aufbau wie in 08 AI-013: Aufgabe A über das Mock-Modell der Decisions API mit 0,004 USD je Request (Gebühr je Request,
//! Tokenpreise 0 – Reservierung = Ist-Kosten = 4.000 µUSD), Aufgabe B auf Ollama (Reservierung 0). Der Lauf wird direkt
//! über `DecisionRun` gebaut, weil die automatische Ausführung jeder Seitenfrage denselben Aufgabentyp gibt; die Frage B
//! erhält die Einstellung „Ausführung“ = strukturierte Ausgabe auf Ollama (AI-035). Crawl und Eingabefelder kommen aus
//! der App (Fixture-Site `tests/fixtures/ai/site/`); alle Requests gehen an den ai-mock.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use acceptance_d05_support::*;
use os_ai::catalog::{AvailableModel, Endpoint, ModelRef};
use os_ai::cost::{PriceSource, Rates};
use os_ai::decisions::exec::{
    ActiveQuestion, DecisionRun, RunControl, RunItem, RunOptions, Selection,
};
use os_ai::decisions::routing::RoutingSetting;
use os_ai::keys::AiKeyStore;
use os_ai::policy::ConsentGate;
use os_ai::provider::{Capabilities, CapabilitySource, Model};
use os_ai::run::RunEnv;
use os_model::budget::{BudgetLimits, MicroUsd};
use os_model::config::ProviderEndpoint;
use os_model::{CrawlConfig, SystemClock, Timestamp};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

const PAID: &str = "n01-paid";
const FREE: &str = "n01-free";
/// 0,004 USD je Request in Pikodollar (1 µUSD = 10⁶ pUSD).
const FEE_PICO: u64 = 4_000 * 1_000_000;

fn question(id: &str) -> Value {
    json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("N01 {id}"),
        "type": "predicate",
        "instructions": "Abnahmefrage N01 (Budget): trifft die Aussage auf die Seite zu?",
        "subject": "page",
        "inputs": ["url", "title"],
    })
}

/// Preise: Decisions-Modell 0,004 USD je Request (Tokenpreise 0), Ollama kostenlos, alles andere unbekannt.
fn prices(provider: &str, _model: &str, endpoint: &str) -> Option<Rates> {
    match (provider, endpoint) {
        ("openai", "decisions") => Some(Rates {
            per_request_pico: FEE_PICO,
            ..Rates::free(PriceSource::Table)
        }),
        ("ollama", _) => Some(Rates::free(PriceSource::Table)),
        _ => None,
    }
}

struct Crawl {
    path: std::path::PathBuf,
    cfg: CrawlConfig,
}

/// Crawl der Fixture-Site mit beiden Fragen (automatische Ausführung aus); die Datei ist danach geschlossen.
async fn crawl(h: &Home, site: &os_testsite::TestSite) -> Crawl {
    let mut cfg = profile(site, &[question(PAID), question(FREE)]);
    cfg.ai.auto_run.0 = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    close(&h.app).await;
    Crawl { cfg, path }
}

fn env(h: &Home, mock: &Mock, cfg: &CrawlConfig) -> RunEnv {
    let mut settings = app_settings(mock, Opts::default()).ai_app;
    settings.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(mock.server.base_url("ollama")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    let keys = AiKeyStore::new(h.secrets.clone());
    let mut env = RunEnv::from_settings(
        &settings,
        cfg,
        &keys,
        ConsentGate::cli(true),
        Arc::new(SystemClock),
        "app",
    )
    .expect("RunEnv");
    let ollama = env.provider_states.entry("ollama".into()).or_default();
    assert!(
        ollama.has_key,
        "Vorbedingung: Ollama mit Server-URL verbunden"
    );
    ollama.models.push(AvailableModel {
        model: Model {
            provider: "ollama".into(),
            id: "mock-llama".into(),
            endpoint: Endpoint::ChatCompletions.as_str().into(),
            capabilities: Capabilities {
                text: true,
                structured_output: true,
                local: true,
                ..Capabilities::default()
            },
            capability_source: CapabilitySource::ModelCatalog,
            reasoning_levels: Vec::new(),
        },
        max_output_tokens: None,
    });
    env
}

/// Aktive Fragen; die Frage `FREE` läuft im Ersatzweg auf Ollama (AI-035, „Ausführung“).
fn questions(cfg: &CrawlConfig, only: &[&str]) -> Vec<ActiveQuestion> {
    let (all, errors) = os_ai::run::items::active_questions(cfg, &[]);
    assert!(errors.is_empty(), "{errors:?}");
    all.into_iter()
        .filter(|q| only.contains(&q.def.id.as_str()))
        .map(|mut q| {
            if q.def.id == FREE {
                q.routing = RoutingSetting::StructuredOutput {
                    model: ModelRef::new("ollama", "mock-llama", Endpoint::ChatCompletions),
                };
            }
            q
        })
        .collect()
}

/// Ein KI-Lauf über `only` mit dem Crawl-Budget `budget` (µUSD) und der Auswahl `selection`.
async fn run(h: &Home, mock: &Mock, c: &Crawl, only: &[&str], budget: u64, selection: Selection) {
    let env = env(h, mock, &c.cfg);
    let pages = os_engine::ai_input::load_pages(&c.path, &c.cfg).expect("Eingabefelder");
    let items: Vec<RunItem> = pages.iter().map(os_ai::run::items::run_item).collect();
    let questions = questions(&c.cfg, only);
    assert_eq!(questions.len(), only.len());
    let file = CrawlFile::open(&c.path, OpenMode::ReadWrite).expect("Crawl-Datei");
    let limits = BudgetLimits {
        crawl: MicroUsd(budget),
        ..BudgetLimits::default()
    };
    os_store::ai::budget::save_limits(file.conn(), &limits).unwrap();
    let ledger =
        os_store::ai::budget::open_ledger(file.conn(), limits.clone(), &[]).expect("Ledger");
    let run_id = os_store::ai::answers::begin_run(
        file.conn(),
        &Timestamp::now_utc().to_db(),
        Some(budget),
        "{}",
    )
    .unwrap();
    let limiter = env.limiter();
    let redactor = env.redactor();
    let adapters = env.providers.adapters();
    let lookup = prices;
    let now = Timestamp::now_utc;
    let report = DecisionRun {
        conn: file.conn(),
        run_id,
        questions: &questions,
        items: &items,
        routing: env.routing(),
        adapters: adapters.view(),
        limiter: &limiter,
        ledger: &ledger,
        consent: &env.consent,
        switch: env.switch,
        redactor: &redactor,
        prices: &lookup,
        control: RunControl::new(),
        options: RunOptions {
            concurrency: 1,
            selection,
            ..RunOptions::default()
        },
        now: &now,
        owner: None,
        before_commit: None,
    }
    .run()
    .await
    .expect("Lauf");
    assert!(
        report.commit_errors.is_empty(),
        "{:?}",
        report.commit_errors
    );
}

fn entries(path: &Path, question: &str) -> BTreeMap<String, String> {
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

/// Ollama-Requests (`/api/chat`) mit ihrem Rumpf.
fn ollama_bodies(mock: &Mock) -> Vec<String> {
    mock.log()
        .into_iter()
        .filter(|r| r.method == "POST" && r.path.ends_with("/api/chat"))
        .map(|r| r.body)
        .collect()
}

/// Die Einträge der kostenlosen Frage in S wurden gesendet (je URL mindestens ein Ollama-Request) und tragen weder
/// `Budget exceeded` noch einen offenen Status.
fn assert_free_entries_sent(mock: &Mock, path: &Path) {
    let scope = in_scope_addresses(path);
    let free = entries(path, FREE);
    let bodies = ollama_bodies(mock);
    for a in &scope {
        let status = free.get(a).map(String::as_str);
        assert!(
            !matches!(status, None | Some("Budget exceeded") | Some("Pending")),
            "{FREE} {a}: {status:?} (alle Einträge von B werden gesendet)"
        );
        assert!(
            bodies.iter().any(|b| b.contains(a.as_str())),
            "{FREE} {a}: kein Ollama-Request"
        );
    }
}

// spec: AI-013 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k4_60_budget_reached_in_the_run_stops_only_paid_entries() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let c = crawl(&h, &site).await;
    run(&h, &mock, &c, &[PAID, FREE], 4_000, Selection::Open).await;

    let scope = in_scope_addresses(&c.path);
    assert_eq!(scope.len(), 22, "Vorbedingung |S| = 22");
    let paid = entries(&c.path, PAID);
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for a in &scope {
        *counts.entry(paid[a].as_str()).or_default() += 1;
    }
    assert_eq!(
        mock.decisions().len(),
        1,
        "Mock-Log der bezahlten Anbieter 1"
    );
    assert_eq!(counts.get("Success"), Some(&1), "{counts:?}");
    assert_eq!(
        counts.get("Budget exceeded"),
        Some(&21),
        "die übrigen Einträge von A erhalten `Budget exceeded`: {counts:?}"
    );
    assert_free_entries_sent(&mock, &c.path);
    assert!(
        entries(&c.path, FREE)
            .values()
            .all(|s| s != "Budget exceeded"),
        "{:?}",
        entries(&c.path, FREE)
    );
    assert_spec_statuses(&c.path);
}

// spec: AI-013 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k4_60_budget_zero_runs_free_entries_only() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let c = crawl(&h, &site).await;
    run(&h, &mock, &c, &[PAID, FREE], 0, Selection::Open).await;

    let scope = in_scope_addresses(&c.path);
    let paid = entries(&c.path, PAID);
    assert_eq!(
        mock.decisions().len(),
        0,
        "bei Budget 0 kein bezahlter Request"
    );
    for a in &scope {
        assert_eq!(
            paid.get(a).map(String::as_str),
            Some("Budget exceeded"),
            "{PAID} {a}"
        );
    }
    assert_free_entries_sent(&mock, &c.path);
}

// spec: AI-013 [M4]
// spec: AI-015 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k4_60_cache_hits_run_when_the_budget_is_reached() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let c = crawl(&h, &site).await;
    // Lauf 1 mit ausreichendem Budget: 22 bezahlte Requests, Ergebnisse im Cache.
    run(&h, &mock, &c, &[PAID], 1_000_000, Selection::Open).await;
    assert_eq!(mock.decisions().len(), 22, "Vorbedingung: 22 Requests");
    let consumed = q_i64(
        &c.path,
        "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests",
    ) as u64;
    assert_eq!(
        consumed,
        22 * 4_000,
        "Vorbedingung: Kosten je Request 4.000 µUSD"
    );

    // Lauf 2 „Neu analysieren“ (alle Einträge, Erfolge aus dem Cache) mit erreichtem Budget (Rest 0).
    run(&h, &mock, &c, &[PAID, FREE], consumed, Selection::All).await;
    assert_eq!(
        mock.decisions().len(),
        22,
        "Cache-Treffer ohne Request; kein weiterer bezahlter Request"
    );
    let paid = entries(&c.path, PAID);
    let scope = in_scope_addresses(&c.path);
    let statuses: BTreeSet<&str> = scope.iter().map(|a| paid[a].as_str()).collect();
    assert_eq!(
        statuses,
        BTreeSet::from(["Success (cached)"]),
        "Cache-Treffer laufen bei erreichtem Budget weiter"
    );
    assert_free_entries_sent(&mock, &c.path);
}
