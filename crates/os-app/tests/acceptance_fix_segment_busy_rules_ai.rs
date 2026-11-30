//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-app, KI): 08 AI-020 [M4], Nachtrag 28.11.2026, Ergänzung (b)
//! („Voranschlag (AI-012) und Lauf verwenden dieselbe Zuordnung“, die aktuelle) mit 01 CRAWL-134, Nachtrag 29.11.2026,
//! Regel (1) und (2): Schreibt eine zweite Verbindung, während Voranschlag bzw. Lauf an der Schreibsperre warten, eine
//! neue Segmentregel fest, verwenden beide diese Regel, und die Konfiguration enthält danach die neue Regel.
//!
//! Fixture-Site `tests/fixtures/ai/site/` (Host `ai.test`), ai-mock aus `os-testsite`. Tor (Busy-Handler) auf der
//! Verbindung der Schreibwarteschlange über `acceptance_fix_segment_busy_rules_gate`: Entfernt die App das Tor vor dem
//! Aufruf (Speichern von View-Fakten), ist das nachgewiesen und der Versuch wird mit frischem Crawl wiederholt (höchstens
//! drei Versuche); ein Fehler bei sitzendem Tor bleibt ein Fehler.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
mod acceptance_fix_segment_busy_rules_gate;
#[path = "../../os-analyze/tests/acceptance_fix_segment_busy_rules_support/mod.rs"]
mod support;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use acceptance_fix_segment_busy_rules_gate::{gated, Attempt};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::{assert_rules, hold_timed, segment, snapshot, write_rules, Gate, Writer};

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

/// Höchstzahl der Versuche, falls die App das Tor vor dem Aufruf entfernt (siehe `acceptance_fix_segment_busy_rules_gate`).
const ATTEMPTS: usize = 3;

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
    for attempt in 1..=ATTEMPTS {
        let mock = Mock::start().await;
        let (h, path, _site) = crawled(&mock, Questions::Segment).await;
        assert_rules(&path, &[("Wechsel", "/products/")], "Ausgangslage");
        let key = h.app.sessions().current(&window()).unwrap().key;

        let estimate = match gated(
            &h.app,
            &key,
            &path,
            new_rule(),
            try_call(&h.app, "ai.costEstimate", Value::Null),
        )
        .await
        {
            Attempt::GateLost => {
                println!(
                    "Versuch {attempt}: Tor vor dem Aufruf von der App entfernt, Versuch ungültig"
                );
                continue;
            }
            Attempt::Valid(result, _) => {
                result.unwrap_or_else(|e| panic!("ai.costEstimate: {e:?}"))
            }
        };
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
        return;
    }
    panic!("in {ATTEMPTS} Versuchen hat die App das Tor jedes Mal vor dem Aufruf entfernt");
}

// spec: AI-020 [M4]
// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_uses_the_rule_committed_while_it_waited() {
    let _s = serial().await;
    for attempt in 1..=ATTEMPTS {
        let mock = Mock::start().await;
        let (h, path, _site) = crawled(&mock, Questions::Segment).await;
        let key = h.app.sessions().current(&window()).unwrap().key;

        let before = mock.decisions().len();
        match gated(&h.app, &key, &path, new_rule(), run_ai(&h.app, true)).await {
            Attempt::GateLost => {
                println!(
                    "Versuch {attempt}: Tor vor dem Aufruf von der App entfernt, Versuch ungültig"
                );
                continue;
            }
            Attempt::Valid(result, _) => {
                result.unwrap_or_else(|e| panic!("ai.decisionsRun: {e:?}"));
            }
        }
        assert_rules(&path, &[("Wechsel", "/guides/")], "Lauf nach dem Warten");
        assert_eq!(
            sent_urls(&mock, before),
            guides_in_scope(&path),
            "gesendet werden die Seiten des Segments nach der neuen Regel"
        );
        return;
    }
    panic!("in {ATTEMPTS} Versuchen hat die App das Tor jedes Mal vor dem Aufruf entfernt");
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
