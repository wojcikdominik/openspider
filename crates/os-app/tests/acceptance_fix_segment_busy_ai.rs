//! Unabhängige Abnahme fix-segment-busy (os-app, KI): 08 AI-020 [M4], Nachtrag 28.11.2026, Ergänzung (b) – Voranschlag
//! (`ai.costEstimate`) und Lauf (`ai.decisionsRun`) verwenden die aktuelle Segmentzuordnung – zusammen mit 01 CRAWL-134,
//! Nachtrag 29.11.2026 (Regel (1): die zum Aufruf gespeicherte Regel; Regel (2): die Zuordnung wartet auf die
//! Schreibsperre eines anderen Schreibers). Anlass: in der CI scheiterte der Voranschlag mit „database is locked“.
//!
//! Erwartungen ausschließlich aus der Spec; gelesen wurde nur die öffentliche Schnittstelle. Fixture-Site
//! `tests/fixtures/ai/site/` (Host `ai.test`, Seiten unter `/products/` und `/guides/`), ai-mock aus `os-testsite`.
//! Die Schreibsperre hält eine zweite Verbindung (`BEGIN IMMEDIATE`) 1,5 s lang (innerhalb der Wartezeit von 5 s der
//! App-Verbindung) bzw. bis der Command zurückkehrt; siehe [`hold_write_lock`].
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

const QUESTION: &str = "fix-segment-busy";

fn segment_question() -> Value {
    json!({
        "id": QUESTION,
        "version": "1.0.0",
        "name": "Abnahme fix-segment-busy",
        "type": "predicate",
        "instructions": "Abnahmefrage fix-segment-busy: trifft die Aussage auf die Seite zu?",
        "subject": "page",
        "inputs": ["url", "title"],
        "scope": { "segment": "Wechsel" },
    })
}

fn address_segment(name: &str, contains: &str) -> Value {
    json!({
        "name": name,
        "color": "#3366cc",
        "groups": [{ "conditions": [{ "field": "Address", "op": "contains", "value": contains }] }],
    })
}

fn with_segments(cfg: &CrawlConfig, list: Vec<Value>) -> CrawlConfig {
    let mut v = serde_json::to_value(cfg).unwrap();
    v["segments"] = json!({ "list": list });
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

/// Adressen der Decisions-Requests (ab `from`) für die Frage.
fn sent_urls(mock: &Mock, from: usize) -> Vec<String> {
    let name = QUESTION.replace('-', "_");
    mock.decisions()
        .iter()
        .skip(from)
        .map(body)
        .filter(|b| question_names(b).contains(&name))
        .filter_map(|b| request_url(&b))
        .collect()
}

/// Gespeicherte Zuordnung: Adressen im Segment „Wechsel“ (Position 0 der Definitionen); Definitionen und Zuordnung aus
/// einem Schnappschuss (eine Lesetransaktion), damit eine gleichzeitige Live-Zuordnung keine Mischung zweier Stände zeigt.
fn in_segment(path: &Path) -> BTreeSet<String> {
    let f = ro(path);
    f.conn().execute_batch("BEGIN DEFERRED").unwrap();
    let saved = os_analyze::segments::saved_config(&f).unwrap();
    assert_eq!(
        saved
            .segments
            .list
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Wechsel"]
    );
    let mut stmt = f
        .conn()
        .prepare("SELECT u.address FROM url_segments sg JOIN urls u ON u.id = sg.url_id WHERE sg.segment_id = 0")
        .unwrap();
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<BTreeSet<_>, _>>()
        .unwrap();
    drop(stmt);
    f.conn().execute_batch("ROLLBACK").unwrap();
    rows
}

fn internal_containing(path: &Path, needle: &str) -> BTreeSet<String> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare("SELECT address FROM urls WHERE is_internal = 1 AND instr(address, ?1) > 0")
        .unwrap();
    let rows = stmt
        .query_map([needle], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<BTreeSet<_>, _>>()
        .unwrap();
    rows
}

fn stored_rules(path: &Path) -> String {
    serde_json::to_string(&ro(path).config().unwrap().segments).unwrap()
}

// --- Schreibsperre ---------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Gate {
    done: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    fn finish(&self) {
        *self.done.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

/// Zweite Verbindung: `BEGIN IMMEDIATE`, ein Schreibvorgang, Freigabe nach `hold` (innerhalb der Wartezeit von 5 s der
/// Verbindung der App) oder sobald der Aufruf beendet ist. Rückgabe: Zeitpunkt der Freigabe.
///
/// Hier ohne eigenen Busy-Handler auf der Verbindung der App: Die App setzt nach dem Crawl den Busy-Timeout ihrer
/// Verbindung beim Speichern von View-Caches zurück (`PRAGMA busy_timeout` lesen, auf 0, zurück), was einen fremden
/// Handler entfernt (im ersten Lauf dieses Tests beobachtet). Die Haltezeit ist kein Beweis: geprüft wird, dass der Aufruf
/// unter der gehaltenen Sperre ohne Fehler endet und nicht vor der Freigabe.
fn hold_write_lock(
    path: &Path,
    before_lock: impl FnOnce(&CrawlFile) + Send + 'static,
    hold: Duration,
    gate: Arc<Gate>,
) -> JoinHandle<Instant> {
    let (locked, is_locked) = mpsc::channel();
    let path = path.to_path_buf();
    let holder = std::thread::spawn(move || {
        let other = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        // Unmittelbar vor der Sperre (z. B. Regeländerung): die Live-Zuordnung hat praktisch kein Zeitfenster, vorher
        // zuzuordnen; ordnet sie unter der Sperre zu, wartet auch sie, und der Command steht hinter ihr in der
        // Schreibwarteschlange.
        before_lock(&other);
        other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        other
            .conn()
            .execute_batch(
                "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES ('acceptance.fix_segment_busy', 'gehalten')",
            )
            .unwrap();
        locked.send(()).unwrap();
        let _ = gate
            .cv
            .wait_timeout_while(gate.done.lock().unwrap(), hold, |done| !*done)
            .unwrap();
        other.conn().execute_batch("COMMIT").unwrap();
        Instant::now()
    });
    is_locked
        .recv()
        .expect("zweite Verbindung hält die Schreibsperre");
    holder
}

// ---------------------------------------------------------------------------------------------------------------

// spec: AI-020 [M4]
// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn estimate_under_a_foreign_write_lock_waits_and_uses_the_current_rule_like_the_run() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = with_segments(
        &profile(&site, &[segment_question()]),
        vec![address_segment("Wechsel", "/products/")],
    );
    cfg.ai.auto_run.0 = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let guides = internal_containing(&path, "/guides/");
    assert!(!guides.is_empty(), "Fixture hat Seiten unter /guides/");

    // Regel nach dem Crawl in der Konfiguration der Crawl-Datei geändert, danach sofort der Voranschlag – während ein
    // anderer Schreiber die Crawl-Datei gesperrt hält.
    let gate = Arc::new(Gate::default());
    let holder = hold_write_lock(
        &path,
        |f| {
            let current = f.config().unwrap();
            f.set_config(&with_segments(
                &current,
                vec![address_segment("Wechsel", "/guides/")],
            ))
            .unwrap();
        },
        Duration::from_millis(1500),
        gate.clone(),
    );
    let estimate = try_call(&h.app, "ai.costEstimate", Value::Null).await;
    let returned = Instant::now();
    gate.finish();
    let released = holder.join().unwrap();

    let estimate = estimate
        .unwrap_or_else(|e| panic!("Voranschlag unter fremder Schreibsperre scheitert: {e:?}"));
    assert!(
        returned >= released,
        "Voranschlag endete vor der Freigabe der Sperre, obwohl die Zuordnung zu diesem Zeitpunkt veraltet war"
    );
    assert_eq!(
        in_segment(&path),
        guides,
        "Zuordnung nach der zum Aufruf gespeicherten Regel"
    );
    let rules = stored_rules(&path);
    assert!(
        rules.contains("/guides/") && !rules.contains("/products/"),
        "Segmentregel der Datei: {rules}"
    );

    // Der Lauf verwendet dieselbe Zuordnung: gesendet werden genau die Seiten des Segments im Geltungsbereich, und der
    // Voranschlag zählt dieselben Einträge.
    let before = mock.decisions().len();
    run_ai(&h.app, true).await.expect("Lauf");
    let sent: BTreeSet<String> = sent_urls(&mock, before).into_iter().collect();
    let expected: BTreeSet<String> = in_scope_addresses(&path)
        .into_iter()
        .filter(|a| guides.contains(a))
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(
        sent, expected,
        "gesendet: Seiten des Segments nach der neuen Regel"
    );
    assert_eq!(
        estimate_items(&estimate),
        sent.len() as u64,
        "Voranschlag und Lauf zählen dieselben Einträge: {estimate}"
    );
    let rules = stored_rules(&path);
    assert!(
        rules.contains("/guides/") && !rules.contains("/products/"),
        "Segmentregel der Datei nach dem Lauf: {rules}"
    );
}
