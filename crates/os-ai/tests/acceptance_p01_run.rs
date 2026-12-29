//! Unabhängige Abnahme P01, Teil 2: KI-Läufe über eigene Endpunkte – Kosten und Obergrenze ohne bekannten Preis,
//! Einwilligung je Adresse, Richtlinien, keine Vermischung zwischen Endpunkten, eigenwillige Server.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-010, AI-012, AI-013, AI-014, AI-018 – AI-021, jeweils Nachtrag 22.12.2026) und
//! `docs/spec/04-custom-integrations.md` (INTEG-005, INTEG-161, INTEG-179). Gegenstelle: eigener Testserver
//! (`acceptance_p01_support/mod.rs`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_p01_support/mod.rs"]
mod p01;
#[path = "acceptance_p01_support/run.rs"]
mod p01run;
#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use os_ai::decisions::exec::{RunEnd, Selection};
use os_ai::limits::{LimitsConfig, ProviderLimits};
use os_ai::policy::{ConsentBook, ConsentGate, ConsentKey, ConsentRecord, ConsentSource};
use os_ai::run::job::{estimate_decisions, RunNotice};
use os_ai::run::{controls, JobConfirmation};
use os_model::budget::MicroUsd;
use os_model::config::{
    AiAppSettings, AiPolicy, CustomBilling, CustomEndpoint, CustomLimitParam, StructuredMode,
};
use os_store::ai::requests::{logged_flags_cell, PriceSource};
use p01::*;
use p01run::*;
use serde_json::{json, Value};

const HOST: &str = "gw.compat.mock.test";

/// Endpunkt über einen Namen (nicht als Loopback erkennbar) mit der Preiswahl `billing`.
async fn named_bench(server: &Server, billing: Option<CustomBilling>, pages: usize) -> Bench {
    let mut e = endpoint("gw", &server.named(HOST));
    e.models[0].billing = billing;
    let mut bench = Bench::new(vec![e], pages).await;
    bench.resolver = TestResolver::new(&[(HOST, &[&["127.0.0.1"]])]);
    bench
}

/// Modell „ohne Preis ausführen“ mit Obergrenze `limit`.
async fn unpriced_bench(server: &Server, limit: u32, pages: usize) -> Bench {
    let mut bench = named_bench(server, Some(CustomBilling::Unpriced), pages).await;
    bench.endpoint().unpriced_request_limit = limit;
    bench
}

// ---------------------------------------------------------------------------------------------------------------
// Preise

// spec: AI-010
// spec: AI-020
// Modellname wie in der mitgelieferten Preistabelle, aber keine Preiswahl → `Skipped (price unknown)`, 0 Requests.
#[tokio::test]
async fn the_bundled_price_table_never_applies() {
    let server = Server::ok().await;
    let mut bench = named_bench(&server, None, 3).await;
    bench.endpoint().models[0].name = "gpt-6-luna".into();
    bench
        .config
        .ai
        .tasks
        .insert("decision".into(), choice("custom:gw", "gpt-6-luna"));
    bench.run().await;
    assert_eq!(bench.statuses(), all("Skipped (price unknown)", 3));
    assert_eq!(server.connections(), 0);
    assert_eq!(bench.rows().len(), 0);
}

// spec: AI-010
// spec: AI-014
// Eingegebener Preis 1/5 USD je 1 Mio., 1.000/200 Tokens → 2.000 µUSD, `Price Source = user`, kein Kennzeichen.
#[tokio::test]
async fn an_entered_price_is_charged_exactly() {
    let server = Server::ok().await;
    let bench = named_bench(&server, Some(price()), 3).await;
    bench.run().await;
    assert_eq!(bench.statuses(), all("Success", 3));
    let rows = bench.rows();
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert_eq!(row.record.cost, MicroUsd(2_000));
        assert_eq!(row.record.price_source.as_str(), "user");
        assert_eq!(logged_flags_cell(&row), "");
        assert_eq!(
            (row.record.provider.as_str(), row.record.endpoint.as_str()),
            ("custom:gw", "chat-completions")
        );
    }
}

// spec: AI-010
// spec: AI-013
// Loopback ohne Wahl und ein als kostenlos markiertes Modell laufen auch bei Budget 0, Kosten 0; ein Modell mit Preis nicht.
#[tokio::test]
async fn free_models_run_with_a_zero_budget() {
    for (loopback, billing, runs) in [
        (true, None, true),
        (false, Some(CustomBilling::Free), true),
        (false, Some(price()), false),
        (true, Some(price()), false),
        (true, Some(CustomBilling::Unpriced), false),
    ] {
        let server = Server::ok().await;
        let what = format!("Loopback {loopback}, {billing:?}");
        let mut bench = named_bench(&server, billing, 2).await;
        if loopback {
            bench.endpoint().base_url = server.base();
        }
        bench.config.ai.budget.crawl = MicroUsd(0);
        bench.run().await;
        let expected = if runs { "Success" } else { "Budget exceeded" };
        assert_eq!(bench.statuses(), all(expected, 2), "{what}");
        assert_eq!(server.count(), if runs { 2 } else { 0 }, "{what}");
        assert!(bench.rows().iter().all(|r| r.record.cost == MicroUsd(0)));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Ohne bekannten Preis: Bestätigung

// spec: AI-013
// spec: AI-012
// (1) Immer mit Bestätigung, auch bei der höchsten Schwelle und nur einem Eintrag; vorher 0 Requests. Der Voranschlag nennt
// Requests und Tokens, aber keinen Betrag, auch nicht 0. Ein kostenloses Modell braucht keine.
#[tokio::test]
async fn unpriced_runs_always_ask_first() {
    for pages in [1usize, 4] {
        let server = Server::ok().await;
        let bench = unpriced_bench(&server, 1_000, pages).await;
        let env = bench.env();
        assert_eq!(env.threshold, rs::NO_CONFIRMATION);
        let outcome = bench
            .run_as(&env, Selection::Open, JobConfirmation::Unconfirmed)
            .await;
        assert_eq!(outcome.end, RunEnd::NeedsConfirmation);
        assert_eq!(
            bench.statuses(),
            all("Pending (confirmation)", pages as u64)
        );
        assert_eq!(server.connections(), 0);
        let estimate = outcome.estimate.expect("Voranschlag");
        assert_eq!(estimate.tasks.len(), 1);
        let task = &estimate.tasks[0];
        assert_eq!(task.requests, pages as u64);
        assert!(task.estimate.est_input_tokens > 0);
        assert_eq!(
            (
                task.estimate.low,
                task.estimate.expected,
                task.estimate.high
            ),
            (None, None, None),
            "Preis unbekannt statt 0"
        );
        // Nach „Starten“ gehen genau diese Einträge hinaus.
        bench.run().await;
        assert_eq!(server.count(), pages);
        assert_eq!(bench.statuses(), all("Success", pages as u64));
    }
    let server = Server::ok().await;
    let bench = named_bench(&server, Some(CustomBilling::Free), 2).await;
    bench
        .run_as(&bench.env(), Selection::Open, JobConfirmation::Unconfirmed)
        .await;
    assert_eq!(bench.statuses(), all("Success", 2));
}

// spec: AI-012
// Der Voranschlag allein sendet nichts und schreibt nichts.
#[tokio::test]
async fn an_estimate_sends_and_writes_nothing() {
    let server = Server::ok().await;
    let bench = unpriced_bench(&server, 1_000, 2).await;
    let job = rs::job(
        &bench.path,
        &bench.config,
        &bench.pages,
        JobConfirmation::Unconfirmed,
    );
    let estimate = estimate_decisions(&bench.env(), &job).unwrap();
    assert_eq!(estimate.tasks[0].requests, 2);
    assert_eq!(server.connections(), 0);
    assert_eq!(bench.statuses(), BTreeMap::new());
}

// ---------------------------------------------------------------------------------------------------------------
// Ohne bekannten Preis: Obergrenze

// spec: AI-013
// spec: AI-014
// (2) Genau am Rand: Obergrenze 3 bei 5, 3 und 2 Einträgen; (4) Protokollzeilen mit `Cost = 0`, `Price Source = user`,
// `Flags = price_unknown`.
#[tokio::test]
async fn the_request_cap_is_exact() {
    for pages in [5usize, 3, 2] {
        let server = Server::ok().await;
        let bench = unpriced_bench(&server, 3, pages).await;
        bench.run().await;
        let sent = pages.min(3);
        assert_eq!(server.count(), sent);
        let statuses = bench.statuses();
        assert_eq!(of(&statuses, "Success"), sent as u64);
        assert_eq!(of(&statuses, "Budget exceeded"), (pages - sent) as u64);
        let rows = bench.rows();
        assert_eq!(rows.len(), sent);
        for row in &rows {
            assert_eq!(row.record.cost, MicroUsd(0));
            assert_eq!(row.record.price_source, PriceSource::Unpriced);
            assert_eq!(row.record.price_source.as_str(), "user");
            assert_eq!(logged_flags_cell(row), "price_unknown");
            assert_eq!(row.record.input_tokens, Some(1_000));
        }
    }
}

// spec: AI-013
// Vorgabe 1.000: Requests 1 bis 1.000 gehen hinaus, der 1.001. nicht; Chat und Embeddings des Endpunkts zählen zusammen,
// ein Modell mit Preis desselben Endpunkts zählt nicht und bleibt nutzbar.
#[tokio::test]
async fn the_default_cap_is_one_thousand_requests() {
    use os_ai::embeddings::EmbeddingProvider;
    let server = Server::ok().await;
    let mut e = endpoint("gw", &server.base());
    e.models = vec![
        model("m", Some(CustomBilling::Unpriced)),
        model("n", Some(CustomBilling::Unpriced)),
        model("bezahlt", Some(price())),
    ];
    let bench = Bench::new(vec![e], 1).await;
    let set = bench.env().providers.custom.adapters();
    let adapter = &set[0];
    let request = |name: &str| request_for(&adapter.endpoint().available_model(name));
    for i in 0..999 {
        let name = if i % 2 == 0 { "m" } else { "n" };
        adapter.send(&request(name), None).await.unwrap();
    }
    let texts = ["Text 1".to_string()];
    adapter
        .embeddings("m")
        .embed("m", &texts, None)
        .await
        .unwrap();
    assert_eq!(server.count(), 1_000);
    for name in ["m", "n"] {
        let error = adapter.send(&request(name), None).await.unwrap_err();
        assert_eq!(error.error, os_ai::provider::ProviderError::BudgetExceeded);
    }
    assert!(adapter
        .embeddings("m")
        .embed("m", &texts, None)
        .await
        .is_err());
    assert_eq!(server.count(), 1_000);
    adapter.send(&request("bezahlt"), None).await.unwrap();
    assert_eq!(server.count(), 1_001);
}

/// Einfache Textanfrage an ein Modell.
fn request_for(model: &os_ai::provider::Model) -> os_ai::provider::Request {
    os_ai::provider::Request {
        model: model.clone(),
        required: model.capabilities,
        instructions: "Antworte mit OK.".into(),
        input: vec![os_ai::provider::Input::Text {
            text: "Hallo".into(),
        }],
        questions: Vec::new(),
        response_schema: None,
        max_tokens: Some(16),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    }
}

trait AvailableModel {
    fn available_model(&self, name: &str) -> os_ai::provider::Model;
}

impl AvailableModel for CustomEndpoint {
    fn available_model(&self, name: &str) -> os_ai::provider::Model {
        use os_ai::custom::EndpointExt;
        self.available()
            .into_iter()
            .map(|a| a.model)
            .find(|m| m.id == name && m.endpoint == "chat-completions")
            .unwrap()
    }
}

// spec: AI-013
// (2) Wiederholungen zählen mit: lauter 500 → genau so viele Requests wie die Obergrenze, nicht 6 je Eintrag.
#[tokio::test]
async fn retries_count_towards_the_cap() {
    for limit in [1u32, 3, 6, 8] {
        let server = Server::start(|_, _| error(500, "server_error", "kaputt")).await;
        let bench = unpriced_bench(&server, limit, 4).await;
        bench.run().await;
        assert_eq!(server.count(), limit as usize, "Obergrenze {limit}");
        let statuses = bench.statuses();
        assert!(
            of(&statuses, "Budget exceeded") >= u64::from(4 - limit.div_ceil(6)),
            "{statuses:?}"
        );
        assert_eq!(of(&statuses, "Pending"), 0, "{statuses:?}");
    }
}

// spec: AI-013
// spec: AI-014
// Endet eine Wiederholung an der Obergrenze, nennt das Protokoll (1 + `Retries` je Zeile) genau die gesendeten Requests.
#[tokio::test]
async fn the_log_counts_exactly_the_sent_requests_at_the_cap() {
    for limit in [1u32, 3, 8] {
        let server = Server::start(|_, _| error(500, "server_error", "kaputt")).await;
        let bench = unpriced_bench(&server, limit, 4).await;
        bench.run().await;
        assert_eq!(
            bench.logged_requests(),
            server.count() as u64,
            "Obergrenze {limit}"
        );
    }
}

// spec: AI-013
// spec: AI-021
// (2) Reparaturrunden zählen mit: Schemaverstoß → 2 Requests je Eintrag, bei Obergrenze 3 insgesamt genau 3.
#[tokio::test]
async fn repairs_count_towards_the_cap() {
    let server = Server::start(|_, _| Reply::json(200, chat("{\"falsch\": 1}"))).await;
    let bench = unpriced_bench(&server, 3, 5).await;
    bench.run().await;
    assert_eq!(server.count(), 3);
    assert_eq!(bench.logged_requests(), 3);
    let statuses = bench.statuses();
    assert!(of(&statuses, "Budget exceeded") >= 3, "{statuses:?}");
    assert_eq!(statuses.values().sum::<u64>(), 5);
}

// spec: AI-013
// Gleichzeitige Anfragen überschreiten die Obergrenze nicht.
#[tokio::test]
async fn parallel_requests_respect_the_cap() {
    let server = Server::start(|seen, _| Reply {
        delay: Duration::from_millis(20),
        ..answer(seen)
    })
    .await;
    let bench = unpriced_bench(&server, 10, 22).await;
    let mut env = bench.env();
    env.concurrency = 8;
    env.limits.providers.insert(
        "custom:gw".into(),
        ProviderLimits {
            concurrent_requests: 8,
            timeout: Duration::from_secs(20),
        },
    );
    bench
        .run_as(&env, Selection::Open, JobConfirmation::Confirmed)
        .await;
    assert_eq!(server.count(), 10);
    assert_eq!(of(&bench.statuses(), "Success"), 10);
    assert_eq!(of(&bench.statuses(), "Budget exceeded"), 12);
}

// spec: AI-013
// spec: AI-020
// Pause und Fortsetzen setzen denselben Lauf fort: Die Obergrenze gilt über beide Teile, Wiederholungen eingeschlossen; es
// wird nicht erneut nach einer Bestätigung gefragt. Erst ein neuer Lauf beginnt wieder bei 0.
#[tokio::test]
async fn the_cap_survives_pause_and_resume() {
    let path = Arc::new(std::sync::Mutex::new(std::path::PathBuf::new()));
    let shared = path.clone();
    let server = Server::start(move |seen, i| match i {
        0 | 1 => error(500, "server_error", "kaputt"),
        2 => {
            controls().pause(&shared.lock().unwrap());
            answer(seen)
        }
        _ => answer(seen),
    })
    .await;
    let bench = unpriced_bench(&server, 5, 8).await;
    *path.lock().unwrap() = bench.path.clone();
    let first = bench.run().await;
    assert_eq!(first.end, RunEnd::Paused);
    assert_eq!(server.count(), 3);
    assert_eq!(bench.logged_requests(), 3);
    assert_eq!(of(&bench.statuses(), "Pending"), 7);
    let second = bench
        .run_as(&bench.env(), Selection::Open, JobConfirmation::Resume)
        .await;
    assert_eq!(second.run_id, first.run_id, "derselbe Lauf");
    assert_eq!(server.count(), 5, "2 + 1 Requests vor der Pause zählen");
    assert_eq!(of(&bench.statuses(), "Success"), 3);
    assert_eq!(of(&bench.statuses(), "Budget exceeded"), 5);

    // „Budget erhöhen und fortsetzen“ bzw. erneut anfragen ist ein neuer Lauf mit neuer Zählung.
    let third = bench
        .run_as(
            &bench.env(),
            Selection::BudgetExceeded,
            JobConfirmation::Confirmed,
        )
        .await;
    assert_ne!(third.run_id, first.run_id);
    assert_eq!(server.count(), 10);
    assert_eq!(of(&bench.statuses(), "Success"), 8);
}

// spec: AI-013
// spec: AI-020
// Pause während der Wartezeit nach 429: Der gelaufene Versuch steht im Protokoll und zählt nach dem Fortsetzen mit.
#[tokio::test]
async fn a_paused_retry_counts_after_resuming() {
    let server = Server::start(|seen, i| {
        if i == 0 {
            error(429, "rate_limit", "langsamer").header("retry-after", "3600")
        } else {
            answer(seen)
        }
    })
    .await;
    let bench = unpriced_bench(&server, 2, 4).await;
    let env = bench.env();
    let halt = async {
        for _ in 0..1_000 {
            if server.count() > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        controls().pause(&bench.path);
    };
    let (outcome, ()) = tokio::join!(
        bench.run_as(&env, Selection::Open, JobConfirmation::Confirmed),
        halt
    );
    assert_eq!(outcome.end, RunEnd::Paused);
    assert_eq!((server.count(), bench.logged_requests()), (1, 1));
    assert_eq!(of(&bench.statuses(), "Pending"), 4);
    bench
        .run_as(&bench.env(), Selection::Open, JobConfirmation::Resume)
        .await;
    assert_eq!(server.count(), 2);
    assert_eq!(of(&bench.statuses(), "Success"), 1);
    assert_eq!(of(&bench.statuses(), "Budget exceeded"), 3);
}

// spec: AI-013
// spec: AI-020
// Abbruch während eines laufenden Requests (Absturz, Beenden): Der Eintrag gilt als nicht gesendet, die übernommenen zählen
// nach dem Fortsetzen weiter. Mehr als der eine abgebrochene Request geht nicht über die Obergrenze hinaus.
#[tokio::test]
async fn the_cap_survives_an_aborted_run() {
    let path = Arc::new(std::sync::Mutex::new(std::path::PathBuf::new()));
    let shared = path.clone();
    let server = Server::start(move |seen, i| {
        let mut reply = answer(seen);
        if i == 2 {
            controls().abort(&shared.lock().unwrap());
            reply.delay = Duration::from_secs(5);
        }
        reply
    })
    .await;
    let bench = unpriced_bench(&server, 4, 8).await;
    *path.lock().unwrap() = bench.path.clone();
    let first = bench.run().await;
    assert_eq!(first.end, RunEnd::Aborted);
    assert_eq!((server.count(), bench.logged_requests()), (3, 2));
    let second = bench
        .run_as(&bench.env(), Selection::Open, JobConfirmation::Resume)
        .await;
    assert_eq!(second.run_id, first.run_id);
    assert_eq!(bench.logged_requests(), 4);
    assert_eq!(server.count(), 5, "2 übernommen, 1 abgebrochen, 2 neu");
    assert_eq!(of(&bench.statuses(), "Success"), 4);
    assert_eq!(of(&bench.statuses(), "Budget exceeded"), 4);
}

// spec: AI-013
// (3) Budget 0 und „KI gesamt“ 0 sperren Requests ohne Preis; „unbegrenzt“ hebt die Obergrenze nicht auf.
#[tokio::test]
async fn zero_budgets_block_and_unlimited_keeps_the_cap() {
    for (crawl, area, unlimited, sent) in [
        (0u64, None, false, 0usize),
        (5_000_000, Some(0u64), false, 0),
        (0, None, true, 2),
        (5_000_000, None, true, 2),
        (1, None, false, 2),
    ] {
        let server = Server::ok().await;
        let mut bench = unpriced_bench(&server, 2, 4).await;
        let budget = &mut bench.config.ai.budget;
        budget.crawl = MicroUsd(crawl);
        budget.unlimited = unlimited;
        if let Some(limit) = area {
            budget
                .areas
                .insert(os_model::budget::AREA_AI.to_string(), MicroUsd(limit));
        }
        bench.run().await;
        let what = format!("Budget {crawl}, KI {area:?}, unbegrenzt {unlimited}");
        assert_eq!(server.count(), sent, "{what}");
        assert_eq!(
            of(&bench.statuses(), "Budget exceeded"),
            4 - sent as u64,
            "{what}"
        );
    }
}

// spec: AI-013
// spec: AI-010
// (4) Nach Eingabe eines Preises tragen neue Zeilen kein Kennzeichen; alte bleiben unverändert.
#[tokio::test]
async fn old_rows_keep_their_flag_after_a_price_is_entered() {
    let server = Server::ok().await;
    let mut bench = unpriced_bench(&server, 2, 4).await;
    bench.run().await;
    bench.endpoint().models[0].billing = Some(price());
    bench
        .run_as(
            &bench.env(),
            Selection::BudgetExceeded,
            JobConfirmation::Confirmed,
        )
        .await;
    let cells: Vec<(String, u64)> = bench
        .rows()
        .iter()
        .map(|r| (logged_flags_cell(r), r.record.cost.0))
        .collect();
    let count = |cell: (&str, u64)| {
        cells
            .iter()
            .filter(|(f, c)| (f.as_str(), *c) == cell)
            .count()
    };
    assert_eq!(count(("price_unknown", 0)), 2, "{cells:?}");
    assert_eq!(count(("", 2_000)), 2, "{cells:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Einwilligung

fn consent(provider: &str, task: &str, origin: Option<&str>) -> ConsentRecord {
    let def = os_ai::decisions::format::parse(&rs::t_page_type().to_string()).unwrap();
    ConsentRecord {
        key: ConsentKey::new(provider, task, def.field_set())
            .with_origin(origin.map(str::to_string)),
        given_at_ms: 1_764_000_000_000,
        source: ConsentSource::Dialog,
        shown: None,
    }
}

// spec: AI-018
// Die Einwilligung gilt je (Kennung, Ursprung, Aufgabe): andere Kennung an derselben Adresse, andere Aufgabe, anderer Host,
// Port oder kein Ursprung genügen nicht → `Pending (consent)`, 0 Verbindungen. Ein anderer Pfad braucht keine neue.
#[tokio::test]
async fn consent_is_bound_to_identifier_origin_and_task() {
    let server = Server::ok().await;
    let port = server.addr.port();
    let origin = format!("http://{HOST}:{port}");
    let other_port = format!("http://{HOST}:{}", port ^ 1);
    let other_host = format!("http://b.compat.mock.test:{port}");
    let other_scheme = format!("https://{HOST}:{port}");
    let mut bench = named_bench(&server, Some(CustomBilling::Free), 2).await;
    let run = |bench: &Bench, records: Vec<ConsentRecord>| {
        let mut env = bench.env();
        let mut book = ConsentBook::new();
        for r in records {
            book.grant(r);
        }
        env.consent = ConsentGate::dialog(book);
        env
    };
    for records in [
        vec![],
        vec![consent("custom:gw", "decision", None)],
        vec![consent("custom:gw", "decision", Some(&other_port))],
        vec![consent("custom:gw", "decision", Some(&other_host))],
        vec![consent("custom:gw", "decision", Some(&other_scheme))],
        vec![consent("custom:gw", "suggest-title", Some(&origin))],
        vec![consent("custom:zwei", "decision", Some(&origin))],
        vec![consent("openai", "decision", None)],
    ] {
        let what = format!("{records:?}");
        let env = run(&bench, records);
        bench
            .run_as(&env, Selection::Open, JobConfirmation::Confirmed)
            .await;
        assert_eq!(bench.statuses(), all("Pending (consent)", 2), "{what}");
        assert_eq!(server.connections(), 0, "{what}");
    }
    bench.endpoint().base_url = format!("{origin}/anderer/pfad");
    let env = run(
        &bench,
        vec![consent("custom:gw", "decision", Some(&origin))],
    );
    bench
        .run_as(&env, Selection::Open, JobConfirmation::Confirmed)
        .await;
    assert_eq!(bench.statuses(), all("Success", 2));
}

// ---------------------------------------------------------------------------------------------------------------
// Richtlinien

// spec: AI-019
// „Nur lokal“: Es zählt die Auflösung, nicht der Name. Loopback → Requests; privates Netz, gemischte Antwort oder ein Name,
// der erst beim Lauf wechselt → `Skipped (policy)`, 0 Verbindungen.
#[tokio::test]
async fn local_only_follows_the_resolved_address() {
    let local: &[&str] = &["127.0.0.1"];
    let mixed: &[&str] = &["127.0.0.1", "192.168.1.5"];
    let private: &[&str] = &["192.168.1.5"];
    for (sequence, runs) in [
        (&[local][..], true),
        (&[private], false),
        (&[mixed], false),
        (&[local, mixed], false),
        (&[local, local, mixed], false),
    ] {
        let server = Server::ok().await;
        let mut bench = named_bench(&server, Some(CustomBilling::Free), 1).await;
        bench.resolver = TestResolver::new(&[(HOST, sequence)]);
        let env = bench.env_with_policy(AiPolicy::LocalOnly);
        bench
            .run_as(&env, Selection::Open, JobConfirmation::Confirmed)
            .await;
        let expected = if runs { "Success" } else { "Skipped (policy)" };
        assert_eq!(bench.statuses(), all(expected, 1), "{sequence:?}");
        assert_eq!(server.connections(), usize::from(runs), "{sequence:?}");
    }
}

// spec: AI-019
// „EU erzwingen“: nur mit der Angabe des Nutzers oder auf Loopback; ohne Angabe kein Request und kein Regionalzuschlag mit.
#[tokio::test]
async fn eu_only_needs_the_user_statement() {
    for (loopback, stated, runs) in [
        (false, false, false),
        (false, true, true),
        (true, false, true),
    ] {
        let server = Server::ok().await;
        let mut bench = named_bench(&server, Some(price()), 1).await;
        bench.endpoint().eu_statement = stated;
        if loopback {
            bench.endpoint().base_url = server.base();
        } else {
            // Für die Richtlinie ein Rechner im privaten Netz; erst die Verbindung landet beim Testserver.
            bench.resolver = TestResolver::new(&[(HOST, &[&["192.168.1.5"], &["127.0.0.1"]])]);
        }
        let env = bench.env_with_policy(AiPolicy::EuOnly);
        bench
            .run_as(&env, Selection::Open, JobConfirmation::Confirmed)
            .await;
        let what = format!("Loopback {loopback}, Angabe {stated}");
        let expected = if runs { "Success" } else { "Skipped (policy)" };
        assert_eq!(bench.statuses(), all(expected, 1), "{what}");
        assert_eq!(server.count(), usize::from(runs), "{what}");
        for row in bench.rows() {
            assert_eq!(row.record.cost, MicroUsd(2_000), "kein Zuschlag");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Keine Vermischung

// spec: INTEG-161
// spec: AI-021
// Zwei Endpunkte mit demselben Modellnamen: Ergebnisse des einen gelten nie als Cache-Treffer des anderen; auch eine
// geänderte Adresse und ein anderer Weg der strukturierten Ausgabe sind neue Requests. Unverändert → nur Cache.
#[tokio::test]
async fn results_are_never_shared_between_endpoints() {
    let (a, b) = (Server::ok().await, Server::ok().await);
    let mut bench = Bench::new(vec![endpoint("a", &a.base()), endpoint("b", &b.base())], 2).await;
    bench.settings.custom_endpoints[1].models[0].billing = Some(price());
    bench.run().await;
    assert_eq!((a.count(), b.count()), (2, 0));
    let env = bench.env();
    bench
        .run_as(&env, Selection::All, JobConfirmation::Confirmed)
        .await;
    assert_eq!((a.count(), b.count()), (2, 0), "unverändert: Cache");
    assert_eq!(bench.statuses(), all("Success (cached)", 2));

    bench
        .config
        .ai
        .tasks
        .insert("decision".into(), choice("custom:b", "m"));
    let env = bench.env();
    bench
        .run_as(&env, Selection::All, JobConfirmation::Confirmed)
        .await;
    assert_eq!((a.count(), b.count()), (2, 2), "anderer Endpunkt");
    let mut costs: BTreeMap<String, u64> = BTreeMap::new();
    for row in bench.rows() {
        *costs.entry(row.record.provider).or_default() += row.record.cost.0;
    }
    assert_eq!(
        costs,
        BTreeMap::from([("custom:a".into(), 0), ("custom:b".into(), 4_000)])
    );

    bench.settings.custom_endpoints[1].models[0]
        .stated
        .structured = Some(StructuredMode::Json);
    let env = bench.env();
    bench
        .run_as(&env, Selection::All, JobConfirmation::Confirmed)
        .await;
    assert_eq!(b.count(), 4, "anderer Weg der strukturierten Ausgabe");

    bench.settings.custom_endpoints[1].base_url = format!("http://{}/v2", b.addr);
    let env = bench.env();
    bench
        .run_as(&env, Selection::All, JobConfirmation::Confirmed)
        .await;
    assert_eq!((a.count(), b.count()), (2, 6), "andere Adresse");
}

// spec: INTEG-161
// spec: AI-014
// Summen im Protokoll: gleiche Modellnamen verschiedener Anbieter stehen in getrennten Zeilen, Requests ohne Preis nur bei
// ihrem Endpunkt.
#[tokio::test]
async fn log_totals_keep_endpoints_apart() {
    let (a, b) = (Server::ok().await, Server::ok().await);
    let mut bench = Bench::new(vec![endpoint("a", &a.base()), endpoint("b", &b.base())], 2).await;
    bench.settings.custom_endpoints[0].models[0].billing = Some(CustomBilling::Unpriced);
    bench.settings.custom_endpoints[1].models[0].billing = Some(price());
    bench.run().await;
    bench
        .config
        .ai
        .tasks
        .insert("decision".into(), choice("custom:b", "m"));
    bench
        .run_as(&bench.env(), Selection::All, JobConfirmation::Confirmed)
        .await;
    let file = os_store::CrawlFile::open(&bench.path, os_store::OpenMode::ReadOnly).unwrap();
    let mut rows: Vec<(String, String, u64, u64, u64)> = os_store::ai::requests::totals_view(
        file.conn(),
        &os_store::ai::requests::RequestFilter::default(),
    )
    .unwrap()
    .into_iter()
    .map(|t| (t.provider, t.model, t.requests, t.cost.0, t.price_unknown))
    .collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            ("custom:a".into(), "m".into(), 2, 0, 2),
            ("custom:b".into(), "m".into(), 2, 4_000, 0),
        ]
    );
}

// spec: INTEG-161
// (15) Eine Kennung, die auf diesem Rechner nicht eingerichtet ist → `Error: Missing API key`, nichts geht an einen anderen
// Endpunkt.
#[tokio::test]
async fn an_unknown_identifier_sends_nothing() {
    let server = Server::ok().await;
    let mut bench = Bench::new(vec![endpoint("gw", &server.base())], 2).await;
    bench
        .config
        .ai
        .tasks
        .insert("decision".into(), choice("custom:fremd", "m"));
    bench.run().await;
    assert_eq!(bench.statuses(), all("Error: Missing API key", 2));
    assert_eq!(server.connections(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Eigenwillige Server

fn with_body(change: fn(&mut Value)) -> impl Fn(&Seen, usize) -> Reply + Send + Sync {
    move |seen, _| {
        let mut body = chat(&answer_text(seen));
        change(&mut body);
        Reply::json(200, body)
    }
}

/// Lauf mit einem Eintrag: Status und Zahl der Requests.
async fn single(
    handler: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static,
) -> (String, usize, Bench) {
    let server = Server::start(handler).await;
    let bench = Bench::new(vec![endpoint("gw", &server.base())], 1).await;
    bench.run().await;
    let statuses = bench.statuses();
    assert_eq!(statuses.values().sum::<u64>(), 1, "{statuses:?}");
    (statuses.into_keys().next().unwrap(), server.count(), bench)
}

// spec: INTEG-161
// spec: AI-021
// (14) 200 mit nicht lesbarem Körper → `Error: Invalid output` ohne Reparaturversuch, HTTP-Status 200 im Protokoll.
#[tokio::test]
async fn unreadable_answers_are_final() {
    let html = "<!doctype html><html><body>Anmelden</body></html>";
    for (what, kind, body) in [
        ("HTML", Some("text/html"), html),
        ("HTML als JSON ausgegeben", Some("application/json"), html),
        ("leer", Some("application/json"), ""),
        ("leer ohne Typ", None, ""),
        ("abgeschnitten", Some("application/json"), "{\"choices\": ["),
        ("Klartext", Some("text/plain"), "OK"),
        ("leeres Objekt", Some("application/json"), "{}"),
        ("Liste", Some("application/json"), "[]"),
        ("null", Some("application/json"), "null"),
        (
            "keine Antworten",
            Some("application/json"),
            "{\"choices\": []}",
        ),
        (
            "Datenstrom",
            Some("text/event-stream"),
            "data: {\"choices\": []}\n\n",
        ),
    ] {
        let (status, requests, bench) = single(move |_, _| Reply::raw(200, kind, body)).await;
        assert_eq!(status, "Error: Invalid output", "{what}");
        assert_eq!(requests, 1, "{what}");
        let rows = bench.rows();
        assert_eq!(rows.len(), 1, "{what}");
        assert_eq!(rows[0].record.http_status, Some(200), "{what}");
    }
}

// spec: INTEG-161
// Lesbares JSON zählt, gleich welcher Content-Type angegeben ist.
#[tokio::test]
async fn a_wrong_content_type_does_not_matter() {
    for kind in [
        None,
        Some("text/plain"),
        Some("text/html; charset=utf-8"),
        Some("application/octet-stream"),
    ] {
        let (status, requests, _) = single(move |seen, _| Reply {
            content_type: kind,
            ..answer(seen)
        })
        .await;
        assert_eq!((status.as_str(), requests), ("Success", 1), "{kind:?}");
    }
}

// spec: INTEG-161
// spec: AI-020
// Eine Antwort ohne Ende füllt nicht den Speicher und hält den Lauf nicht auf; sie wird nicht als Ergebnis übernommen.
#[tokio::test]
async fn an_endless_answer_ends_the_entry() {
    let (status, _, _) = single(|_, _| Reply {
        endless: true,
        ..Reply::raw(200, Some("application/json"), "")
    })
    .await;
    assert!(
        status == "Error: Invalid output" || status.starts_with("Error: Timeout nach"),
        "{status}"
    );
}

// spec: INTEG-161
// spec: AI-020
// (14) Abbruch an der Ausgabegrenze, Verweigerung über `refusal` oder `content_filter`: je 1 Request, richtiger Status.
#[tokio::test]
async fn finish_reasons_are_mapped() {
    type Case = (&'static str, fn(&mut Value), &'static str);
    let cases: [Case; 5] = [
        (
            "length",
            |b| b["choices"][0]["finish_reason"] = json!("length"),
            "Error: Output limit reached",
        ),
        (
            "length, abgeschnitten",
            |b| {
                b["choices"][0]["finish_reason"] = json!("length");
                b["choices"][0]["message"]["content"] = json!("{\"probab");
            },
            "Error: Output limit reached",
        ),
        (
            "refusal",
            |b| {
                b["choices"][0]["message"] =
                    json!({"role": "assistant", "content": null, "refusal": "Nein."});
            },
            "Refusal",
        ),
        (
            "content_filter",
            |b| {
                b["choices"][0]["finish_reason"] = json!("content_filter");
                b["choices"][0]["message"]["content"] = json!("");
            },
            "Refusal",
        ),
        (
            "content_filter ohne content",
            |b| {
                b["choices"][0]["finish_reason"] = json!("content_filter");
                b["choices"][0]["message"] = json!({"role": "assistant"});
            },
            "Refusal",
        ),
    ];
    for (what, change, expected) in cases {
        let (status, requests, _) = single(with_body(change)).await;
        assert_eq!((status.as_str(), requests), (expected, 1), "{what}");
    }
}

// spec: INTEG-161
// spec: AI-014
// (14) Ohne Verbrauchsangabe (fehlend, `null`, leer): Tokenfelder leer, Kosten aus der Schätzung, `Price Source = estimate`.
#[tokio::test]
async fn missing_usage_is_estimated() {
    type Case = (&'static str, fn(&mut Value));
    let cases: [Case; 3] = [
        ("fehlt", |b| {
            b.as_object_mut().unwrap().remove("usage");
        }),
        ("null", |b| b["usage"] = Value::Null),
        ("leer", |b| b["usage"] = json!({})),
    ];
    for (what, change) in cases {
        let server = Server::start(with_body(change)).await;
        let bench = named_bench(&server, Some(price()), 1).await;
        bench.run().await;
        assert_eq!(bench.statuses(), all("Success", 1), "{what}");
        let r = &bench.rows()[0].record;
        assert_eq!((r.input_tokens, r.output_tokens), (None, None), "{what}");
        assert_eq!(r.price_source, PriceSource::Estimate, "{what}");
        assert!(r.cost > MicroUsd(0), "{what}");

        // Ohne bekannten Preis bleibt das Kennzeichen stehen.
        let server = Server::start(with_body(change)).await;
        let bench = unpriced_bench(&server, 5, 1).await;
        bench.run().await;
        let row = &bench.rows()[0];
        assert_eq!(logged_flags_cell(row), "price_unknown", "{what}");
        assert_eq!(row.record.cost, MicroUsd(0), "{what}");
    }
}

// spec: AI-021
// 400 auf `json_schema`: kein stiller Wechsel des Formats, 1 Request, Hinweis `check the model capabilities`.
#[tokio::test]
async fn a_rejected_schema_is_not_retried_in_another_format() {
    let server = Server::start(|seen, _| {
        if seen.json()["response_format"]["type"] == "json_schema" {
            error(400, "invalid_request_error", "response_format unbekannt")
        } else {
            answer(seen)
        }
    })
    .await;
    let bench = Bench::new(vec![endpoint("gw", &server.base())], 1).await;
    bench.run().await;
    let statuses = bench.statuses();
    let status = statuses.keys().next().unwrap();
    assert!(
        status.starts_with("Error: 400 response_format unbekannt"),
        "{status}"
    );
    assert!(status.contains("check the model capabilities"), "{status}");
    assert_eq!(server.count(), 1);
}

// spec: AI-021
// Je Weg genau das beschriebene `response_format`; bei `json` und `none` steht das vollständige Schema am Ende der
// Systemanweisung. Alle drei Wege liefern gültige Ergebnisse.
#[tokio::test]
async fn each_structured_mode_sends_its_documented_format() {
    let mut schemas = Vec::new();
    for mode in [
        StructuredMode::Schema,
        StructuredMode::Json,
        StructuredMode::None,
    ] {
        let server = Server::ok().await;
        let mut bench = Bench::new(vec![endpoint("gw", &server.base())], 1).await;
        bench.endpoint().models[0].stated.structured = Some(mode);
        bench.run().await;
        assert_eq!(bench.statuses(), all("Success", 1), "{mode:?}");
        let seen = &server.seen()[0];
        let format = seen.json()["response_format"].clone();
        match mode {
            StructuredMode::Schema => {
                assert_eq!(format["type"], "json_schema");
                assert_eq!(format["json_schema"]["strict"], true);
                assert!(!format["json_schema"]["name"].as_str().unwrap().is_empty());
            }
            StructuredMode::Json => assert_eq!(format, json!({"type": "json_object"})),
            StructuredMode::None => assert_eq!(format, Value::Null),
        }
        schemas.push(seen.schema().expect("Schema in der Anfrage"));
    }
    assert_eq!(schemas[0], schemas[1]);
    assert_eq!(schemas[0], schemas[2]);
}

// spec: AI-021
// Bei `json` und `none` fällt nur Leerraum und **eine** Codezaun-Hülle weg; Text davor oder danach ist ein Verstoß (ein
// Reparaturversuch, dann `Error: Invalid output`).
#[tokio::test]
async fn only_one_code_fence_is_removed() {
    type Case = (&'static str, fn(&str) -> String, bool);
    let cases: [Case; 9] = [
        ("Leerraum", |t| format!("\n  {t} \n"), true),
        ("```json", |t| format!("```json\n{t}\n```"), true),
        ("```", |t| format!(" ```\n{t}\n```\n"), true),
        ("davor", |t| format!("Hier: {t}"), false),
        ("danach", |t| format!("{t}\nGern geschehen."), false),
        (
            "davor mit Hülle",
            |t| format!("Hier:\n```json\n{t}\n```"),
            false,
        ),
        (
            "danach mit Hülle",
            |t| format!("```json\n{t}\n```\nFertig."),
            false,
        ),
        (
            "zwei Hüllen",
            |t| format!("```\n```json\n{t}\n```\n```"),
            false,
        ),
        ("offene Hülle", |t| format!("```json\n{t}"), false),
    ];
    for mode in [StructuredMode::Json, StructuredMode::None] {
        for (what, wrap, valid) in cases {
            let server =
                Server::start(move |seen, _| Reply::json(200, chat(&wrap(&answer_text(seen)))))
                    .await;
            let mut bench = Bench::new(vec![endpoint("gw", &server.base())], 1).await;
            bench.endpoint().models[0].stated.structured = Some(mode);
            bench.run().await;
            let (status, requests) = if valid {
                ("Success", 1)
            } else {
                ("Error: Invalid output", 2)
            };
            assert_eq!(bench.statuses(), all(status, 1), "{mode:?} {what}");
            assert_eq!(server.count(), requests, "{mode:?} {what}");
        }
    }
}

// spec: INTEG-161
// (14) Endgültiges Kontingent über `error.type` oder `error.code` → 1 Request, alle Einträge `Quota exceeded`.
#[tokio::test]
async fn an_exhausted_quota_stops_the_endpoint() {
    for field in ["type", "code"] {
        let server = Server::start(move |_, _| {
            let mut e = json!({"error": {"message": "leer", "type": "x", "code": "y"}});
            e["error"][field] = json!("insufficient_quota");
            Reply::json(429, e)
        })
        .await;
        let bench = Bench::new(vec![endpoint("gw", &server.base())], 3).await;
        bench.run().await;
        assert_eq!(server.count(), 1, "{field}");
        assert_eq!(bench.statuses(), all("Quota exceeded", 3), "{field}");
    }
}

// spec: INTEG-161
// spec: INTEG-005
// (14) Jedes andere 429 ist vorübergehend: ohne Angabe mit Backoff, mit `Retry-After` frühestens nach der genannten Zeit;
// dauerhaft → 1 + 5 Requests.
#[tokio::test]
async fn throttling_is_retried_after_the_named_time() {
    for wait in [None, Some(1u64)] {
        let times = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = times.clone();
        let (status, requests, bench) = single(move |seen, i| {
            log.lock().unwrap().push(Instant::now());
            if i > 0 {
                return answer(seen);
            }
            let reply = Reply::json(429, json!({"error": {"message": "langsamer", "code": 429}}));
            match wait {
                Some(s) => reply.header("retry-after", &s.to_string()),
                None => reply,
            }
        })
        .await;
        assert_eq!((status.as_str(), requests), ("Success", 2), "{wait:?}");
        assert_eq!(bench.rows()[0].record.retries, 1);
        let times = times.lock().unwrap();
        // Untergrenze, kein Zeitbudget (50 ms Spielraum für die Uhr).
        let minimum = Duration::from_secs(wait.unwrap_or(0));
        assert!(times[1] - times[0] + Duration::from_millis(50) >= minimum);
    }
    let (status, requests, _) = single(|_, _| error(429, "rate_limit", "langsamer")).await;
    assert!(status.starts_with("Error: 429"), "{status}");
    assert_eq!(requests, 6);
}

// spec: INTEG-161
// spec: AI-020
// (14) 401 beendet den Lauf für diesen Endpunkt: 1 Request, alle Einträge `Error: 401 …`, Meldung mit dem Anzeigenamen.
#[tokio::test]
async fn a_rejected_key_ends_the_run_for_the_endpoint() {
    let server = Server::start(|_, _| error(401, "invalid_api_key", "Schlüssel ungültig")).await;
    let bench = Bench::new(vec![secret_endpoint("gw", &server.base())], 3).await;
    bench.enter_secrets();
    let outcome = bench.run().await;
    assert_eq!(server.count(), 1);
    assert_eq!(bench.statuses(), all("Error: 401 Schlüssel ungültig", 3));
    let notice = outcome
        .notices
        .iter()
        .find(|n| matches!(n, RunNotice::ProviderRejected { .. }))
        .expect("Meldung");
    for text in [notice.message_de(), notice.message_en()] {
        assert!(text.contains("Gateway gw"), "{text}");
        assert!(text.contains("(HTTP 401)"), "{text}");
    }
}

// spec: INTEG-161
// spec: AI-020
// Verbindung bricht mitten in der Antwort ab: vorübergehend, 1 + 5 Requests, dann `Error: Connection failed`.
#[tokio::test]
async fn a_truncated_answer_is_a_connection_error() {
    let (status, requests, bench) = single(|seen, _| {
        let reply = answer(seen);
        Reply {
            claimed_length: Some(reply.body.len() + 500),
            ..reply
        }
    })
    .await;
    assert_eq!(status, "Error: Connection failed");
    assert_eq!(requests, 6);
    let r = &bench.rows()[0].record;
    assert_eq!(r.retries, 5);
    assert!(r.error_code.as_deref().unwrap().starts_with("transport/"));
}

// spec: INTEG-179
// spec: AI-020
// Timeout: 1 + 5 Versuche, dann `Error: Timeout nach <n> s` mit der Einstellung dieses Endpunkts.
#[tokio::test]
async fn a_timeout_is_retried_and_reported() {
    let server = Server::start(|seen, _| Reply {
        delay: Duration::from_secs(20),
        ..answer(seen)
    })
    .await;
    let bench = Bench::new(vec![endpoint("gw", &server.base())], 1).await;
    let mut env = bench.env();
    env.limits.providers.insert(
        "custom:gw".into(),
        ProviderLimits {
            concurrent_requests: 1,
            timeout: Duration::from_secs(1),
        },
    );
    bench
        .run_as(&env, Selection::Open, JobConfirmation::Confirmed)
        .await;
    assert_eq!(bench.statuses(), all("Error: Timeout nach 1 s", 1));
    assert_eq!(server.count(), 6);
}

// spec: INTEG-161
// spec: INTEG-179
// (13) Vorgaben je Endpunkt: gleichzeitige Anfragen 1 bei Loopback, sonst 2; Timeout 300 s bei `http` und Loopback, sonst
// 120 s; eigene Angaben gelten nur für ihren Endpunkt, feste Anbieter bleiben unberührt.
#[test]
fn limits_are_kept_per_endpoint() {
    let mut own = endpoint("eigen", "https://a.compat.mock.test/v1");
    own.concurrent_requests = Some(7);
    own.timeout_seconds = Some(45);
    let settings = AiAppSettings {
        custom_endpoints: vec![
            endpoint("loop", "http://127.0.0.1:1234/v1"),
            endpoint("loops", "https://localhost:1234/v1"),
            endpoint("netz", "http://192.168.1.5:1234/v1"),
            endpoint("fern", "https://a.compat.mock.test/v1"),
            own,
        ],
        ..AiAppSettings::default()
    };
    let limits = LimitsConfig::from_app_settings(&settings);
    let plain = LimitsConfig::from_app_settings(&AiAppSettings::default());
    for (id, concurrent, seconds) in [
        ("loop", 1, 300),
        ("loops", 1, 300),
        ("netz", 2, 300),
        ("fern", 2, 120),
        ("eigen", 7, 45),
    ] {
        let p = &limits.providers[&format!("custom:{id}")];
        assert_eq!(p.concurrent_requests, concurrent, "{id}");
        assert_eq!(p.timeout, Duration::from_secs(seconds), "{id}");
    }
    for p in ["openai", "anthropic", "openrouter", "gemini", "ollama"] {
        assert_eq!(
            limits.concurrent_requests(p),
            plain.concurrent_requests(p),
            "{p}"
        );
    }
}

// spec: INTEG-161
// (10) Die Ausgabegrenze steht nur im gewählten Parameter; eine Reasoning-Stufe wird nie gesendet.
#[tokio::test]
async fn the_output_limit_uses_the_chosen_parameter() {
    for (param, used, unused) in [
        (
            CustomLimitParam::MaxTokens,
            "max_tokens",
            "max_completion_tokens",
        ),
        (
            CustomLimitParam::MaxCompletionTokens,
            "max_completion_tokens",
            "max_tokens",
        ),
    ] {
        let server = Server::ok().await;
        let mut bench = Bench::new(vec![endpoint("gw", &server.base())], 1).await;
        bench.endpoint().models[0].limit_param = param;
        bench.run().await;
        let body = server.seen()[0].json();
        assert!(body[used].as_u64().unwrap() > 0, "{body}");
        assert_eq!(body.get(unused), None);
        for key in ["reasoning", "reasoning_effort", "thinking"] {
            assert_eq!(body.get(key), None, "{key}");
        }
    }
}
