//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-app, KI): 08 AI-020 [M4], Nachtrag 28.11.2026, Ergänzung (b)
//! („Voranschlag (AI-012) und Lauf verwenden dieselbe Zuordnung“, die aktuelle) mit 01 CRAWL-134, Nachtrag 29.11.2026,
//! Regel (1) und (2): Schreibt eine zweite Verbindung, während Voranschlag bzw. Lauf an der Schreibsperre warten, eine
//! neue Segmentregel fest, verwenden beide diese Regel, und die Konfiguration enthält danach die neue Regel.
//!
//! Fixture-Site `tests/fixtures/ai/site/` (Host `ai.test`), ai-mock aus `os-testsite`. Busy-Handler auf der Verbindung
//! der Schreibwarteschlange (wie `acceptance_fix_segment_busy_rules.rs`), unmittelbar vor dem Aufruf gesetzt.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
#[path = "../../os-analyze/tests/acceptance_fix_segment_busy_rules_support/mod.rs"]
mod support;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::{
    assert_rules, hold, hold_timed, install_gate, segment, snapshot, write_rules, Gate, Writer,
};

const QUESTION: &str = "fix-segment-busy-rules";

fn segment_question() -> Value {
    json!({
        "id": QUESTION,
        "version": "1.0.0",
        "name": "Abnahme fix-segment-busy Runde 2",
        "type": "predicate",
        "instructions": "Abnahmefrage fix-segment-busy (zweite Runde): trifft die Aussage auf die Seite zu?",
        "subject": "page",
        "inputs": ["url", "title"],
        "scope": { "segment": "Wechsel" },
    })
}

fn with_segments(cfg: &CrawlConfig, contains: &str) -> CrawlConfig {
    let mut v = serde_json::to_value(cfg).unwrap();
    v["segments"] = json!({ "list": [{
        "name": "Wechsel", "color": "#3366cc",
        "groups": [{ "conditions": [{ "field": "Address", "op": "contains", "value": contains }] }],
    }] });
    serde_json::from_value(v).unwrap()
}

fn estimate_items(v: &Value) -> u64 {
    v["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .map(|r| r["items"].as_u64().unwrap_or(0))
        .sum()
}

fn sent_urls(mock: &Mock, from: usize) -> BTreeSet<String> {
    let name = QUESTION.replace('-', "_");
    mock.decisions()
        .iter()
        .skip(from)
        .map(body)
        .filter(|b| question_names(b).contains(&name))
        .filter_map(|b| request_url(&b))
        .collect()
}

/// Fragen des Profils.
#[derive(Clone, Copy, Debug)]
enum Questions {
    /// Eine Frage mit Segment-Bereich „Wechsel“.
    Segment,
    /// Dieselbe Frage ohne Segment-Bereich.
    Plain,
}

/// Gecrawlte Fixture-Site; Segment „Wechsel“ = `/products/`; Fragen nach `questions` (ohne automatische Ausführung).
async fn crawled(mock: &Mock, questions: Questions) -> (Home, PathBuf, os_testsite::TestSite) {
    let site = ai_site().await;
    let h = home(mock, Opts::default());
    let questions = match questions {
        Questions::Segment => vec![segment_question()],
        Questions::Plain => {
            let mut q = segment_question();
            q.as_object_mut().unwrap().remove("scope");
            vec![q]
        }
    };
    let mut cfg = with_segments(&profile(&site, &questions), "/products/");
    cfg.ai.auto_run.0 = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    settled(&path).await;
    (h, path, site)
}

/// Wartet, bis die Live-Zuordnung nach dem Crawl fertig ist (Zuordnung nach der Regel der Konfiguration, 600 ms
/// unverändert; Hängeschutz 30 s). Erst danach beginnt der eigentliche Test.
async fn settled(path: &std::path::Path) {
    let start = Instant::now();
    let mut stable_since: Option<Instant> = None;
    loop {
        let s = snapshot(path);
        if s.definitions == s.config && s.assignment == s.expected {
            let since = *stable_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(600) {
                return;
            }
        } else {
            stable_since = None;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Zuordnung nach dem Crawl kommt nicht zur Ruhe"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn gate_on_write_queue(h: &Home) -> Arc<Gate> {
    let key = h.app.sessions().current(&window()).unwrap().key;
    // Vorher alle Aufträge der Schreibwarteschlange abarbeiten (das Speichern von View-Caches setzt den Busy-Handler der
    // Verbindung zurück, siehe Bericht erste Runde).
    h.app
        .write_queue()
        .submit_file(&key, |_| Ok(()))
        .await
        .unwrap();
    h.app
        .write_queue()
        .submit_file(&key, |f| Ok(install_gate(f.conn())))
        .await
        .unwrap()
}

async fn join<T: Send + 'static>(handle: std::thread::JoinHandle<T>) -> T {
    tokio::task::spawn_blocking(move || handle.join().unwrap())
        .await
        .unwrap()
}

fn new_rule() -> Writer {
    Writer::in_lock(|f| write_rules(f, vec![segment("Wechsel", "/guides/")]))
}

fn guides_in_scope(path: &std::path::Path) -> BTreeSet<String> {
    in_scope_addresses(path)
        .into_iter()
        .filter(|a| a.contains("/guides/"))
        .collect()
}

// spec: AI-020 [M4]
// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn estimate_uses_the_rule_committed_while_it_waited() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let (h, path, _site) = crawled(&mock, Questions::Segment).await;
    assert_rules(&path, &[("Wechsel", "/products/")], "Ausgangslage");

    let gate = gate_on_write_queue(&h).await;
    let holder = hold(&path, new_rule(), gate.clone());
    let estimate = try_call(&h.app, "ai.costEstimate", Value::Null).await;
    gate.finish();
    join(holder).await;

    let estimate = estimate.unwrap_or_else(|e| panic!("ai.costEstimate: {e:?}"));
    assert_rules(
        &path,
        &[("Wechsel", "/guides/")],
        "Voranschlag nach dem Warten",
    );
    let expected = guides_in_scope(&path);
    assert!(!expected.is_empty());
    assert_eq!(
        estimate_items(&estimate),
        expected.len() as u64,
        "Voranschlag zählt die Seiten des Segments nach der neuen Regel: {estimate}"
    );
}

// spec: AI-020 [M4]
// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_uses_the_rule_committed_while_it_waited() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let (h, path, _site) = crawled(&mock, Questions::Segment).await;

    let before = mock.decisions().len();
    let gate = gate_on_write_queue(&h).await;
    let holder = hold(&path, new_rule(), gate.clone());
    let result = run_ai(&h.app, true).await;
    gate.finish();
    join(holder).await;

    result.unwrap_or_else(|e| panic!("ai.decisionsRun: {e:?}"));
    assert_rules(&path, &[("Wechsel", "/guides/")], "Lauf nach dem Warten");
    assert_eq!(
        sent_urls(&mock, before),
        guides_in_scope(&path),
        "gesendet werden die Seiten des Segments nach der neuen Regel"
    );
}

/// Messung zu Punkt 4 des Auftrags (keine Spec-Erwartung, daher `#[ignore]`): Voranschlag mit einer Frage ohne bzw. mit
/// Segment-Bereich bei
/// aktueller Zuordnung, während eine fremde Verbindung die Sperre 8 s hält (länger als die Wartezeit von 5 s).
// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Benchmark: Messung der Wartezeit unter fremder Schreibsperre, keine Spec-Erwartung"]
async fn probe_estimate_with_nothing_to_do_under_a_long_foreign_lock() {
    let _s = serial().await;
    for questions in [Questions::Plain, Questions::Segment] {
        let mock = Mock::start().await;
        let (h, path, _site) = crawled(&mock, questions).await;
        let gate = Arc::new(Gate::default());
        let holder = hold_timed(
            &path,
            Writer::in_lock(|f| {
                f.set_meta("acceptance.fix_segment_busy", "gehalten")
                    .unwrap()
            }),
            Duration::from_secs(8),
            gate.clone(),
        );
        let started = Instant::now();
        let result = try_call(&h.app, "ai.costEstimate", Value::Null).await;
        let elapsed = started.elapsed();
        gate.finish();
        join(holder).await;
        println!(
            "PROBE ai.costEstimate (Fragen: {questions:?}, Zuordnung aktuell, fremde Sperre 8 s): {} nach {elapsed:?}",
            match &result {
                Ok(_) => "Ok".to_string(),
                Err(e) => format!("Err {:?}", e.detail),
            }
        );
    }
}
