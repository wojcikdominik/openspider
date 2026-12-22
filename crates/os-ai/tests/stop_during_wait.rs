//! Stoppen bzw. Pausieren während einer Wartezeit (08 AI-020: „ab dann kein neuer Request“; 04 INTEG-005): `Retry-After`
//! von einer Stunde bzw. ein Backoff von einer Stunde enden sofort, keine Wiederholung geht mehr hinaus, der Eintrag bleibt
//! `Pending`. Die genannte Stunde vergeht nie: Hängt der Lauf, endet der Wartepunkt [`HANG`] mit einem Fehler.
#[path = "decisions_support.rs"]
mod support;

use std::sync::Arc;
use std::time::Duration;

use os_ai::decisions::exec::{RunControl, RunEnd, RunItem, RunOptions};
use os_ai::limits::{BackoffPolicy, Limiter, LimitsConfig, ProviderLimits, TokioClock};
use os_model::budget::{BudgetLedger, MicroUsd};
use support::*;

/// Obergrenze gegen Hänger (kein Zeitbudget).
const HANG: Duration = Duration::from_secs(20);
const HOUR: Duration = Duration::from_secs(3_600);

/// Backoff ohne Angabe des Anbieters: eine Stunde.
fn slow_backoff() -> Limiter {
    let config = LimitsConfig {
        backoff: BackoffPolicy {
            base: HOUR,
            factor: 1.0,
            cap: HOUR,
            jitter: 0.0,
        },
        // Ein Platz: Der zweite Eintrag wartet auf den Platz bzw. die Anbieterpause, statt gleichzeitig zu senden.
        default_provider: ProviderLimits {
            concurrent_requests: 1,
            timeout: HANG,
        },
        ..LimitsConfig::default()
    };
    Limiter::new(config, Arc::new(TokioClock::new()))
}

fn items(n: i64, text: &str) -> Vec<RunItem> {
    (1..=n).map(|i| text_item(i, text)).collect()
}

/// Startet den Lauf und stoppt bzw. pausiert ihn, sobald der erste Request beim Anbieter ist.
async fn run_and_halt(
    env: &Env,
    file: &os_store::CrawlFile,
    run_id: i64,
    items: &[RunItem],
    path: &str,
    (pause, held): (bool, bool),
) -> RunEnd {
    let questions = [active(question("page-type"))];
    let ledger = support::ledger(file.conn(), 5_000_000);
    let control = RunControl::new();
    let options = RunOptions {
        concurrency: 2,
        ..RunOptions::default()
    };
    let run = env.run(
        file.conn(),
        run_id,
        &questions,
        items,
        &ledger,
        control.clone(),
        options,
    );
    let halt = async {
        env.mock
            .until("erster Request", |_| {
                !env.mock.posts(path).is_empty() && (!held || env.mock.held(path) > 0)
            })
            .await;
        if pause {
            control.pause();
        } else {
            control.stop();
        }
        if held {
            env.mock.release("anthropic", 1).await;
        }
    };
    let both = async { tokio::join!(run.run(), halt) };
    let (report, ()) = tokio::time::timeout(HANG, both)
        .await
        .expect("der Lauf hängt in der Wartezeit");
    assert_eq!(
        ledger.snapshot().unwrap().reserved,
        MicroUsd(0),
        "keine Reservierung"
    );
    report.unwrap().end
}

// spec: AI-020 [M4]
// spec: INTEG-005
// Drosselung mit `Retry-After: 3600` bzw. Serverfehler mit Backoff von einer Stunde, dann Stoppen bzw. Pause, über die
// Decisions API und den Ersatzweg: Der Lauf endet sofort nach genau 1 Request; alle Einträge bleiben `Pending`; der
// gelaufene Versuch steht mit seiner Fehlerantwort und Kosten 0 im Protokoll. Ein neuer Lauf sendet die Einträge.
#[tokio::test]
async fn a_long_wait_ends_at_once_and_entries_stay_open() {
    for (provider, path, text) in [
        ("openai", DECISIONS, "Seite"),
        ("anthropic", MESSAGES, "MOCK-ID:d01-fb-choice Seite"),
    ] {
        // `Retry-After` hält den ganzen Anbieter an (3 Einträge, 1 Request); der Backoff nur den einen Eintrag.
        for (scenario, code, pause, n) in [
            ("429-retry-after-3600", 429u16, false, 3u64),
            ("500-always", 500, true, 1),
        ] {
            let what = format!("{provider} {scenario}");
            let mut env = Env::new(&[provider]).await;
            env.limiter = slow_backoff();
            env.mock.scenario(provider, scenario, 1).await;
            let items = items(i64::try_from(n).unwrap(), text);
            let dir = TempDir::new("stop-wait");
            let (file, run_id) = crawl_file(&dir.0, &items);
            let end = run_and_halt(&env, &file, run_id, &items, path, (pause, false)).await;
            let expected = if pause {
                RunEnd::Paused
            } else {
                RunEnd::Stopped
            };
            assert_eq!(end, expected, "{what}");
            assert_eq!(env.mock.posts(path).len(), 1, "{what}: keine Wiederholung");
            let q = question("page-type");
            let c = counts(file.conn(), &q);
            assert_eq!(count(&c, "Pending"), n, "{what}: {c:?}");
            let rows = logged(file.conn());
            assert_eq!(rows.len(), 1, "{what}");
            let r = &rows[0].record;
            assert!(
                r.status.starts_with(&format!("Error: {code}")),
                "{what}: {}",
                r.status
            );
            assert_eq!(
                (r.http_status, r.cost, r.retries),
                (Some(code), MicroUsd(0), 0)
            );

            // Fortsetzen: dieselben Einträge werden gesendet.
            env.limiter = limiter();
            let questions = [active(q.clone())];
            let ledger = support::ledger(file.conn(), 5_000_000);
            env.run(
                file.conn(),
                run_id,
                &questions,
                &items,
                &ledger,
                RunControl::new(),
                RunOptions::default(),
            )
            .run()
            .await
            .unwrap();
            let c = counts(file.conn(), &q);
            assert_eq!(count(&c, "Success"), n, "{what}: {c:?}");
            assert_eq!(env.mock.posts(path).len() as u64, n + 1, "{what}");
        }
    }
}

// spec: AI-020 [M4]
// spec: AI-021
// Ein Request ist beim Stoppen unterwegs: Er läuft zu Ende und wird verbucht. Ist die Antwort schemawidrig, geht der
// Reparaturversuch (ein neuer Request) nicht mehr hinaus; der Eintrag bleibt offen.
#[tokio::test]
async fn a_running_request_is_kept_but_no_repair_follows() {
    let env = Env::new(&["anthropic"]).await;
    env.mock.hold("anthropic", 1).await;
    let items = items(1, "MOCK-SCENARIO:schema-violation Seite");
    let dir = TempDir::new("stop-repair");
    let (file, run_id) = crawl_file(&dir.0, &items);
    let end = run_and_halt(&env, &file, run_id, &items, MESSAGES, (false, true)).await;
    assert_eq!(end, RunEnd::Stopped);
    assert_eq!(env.mock.posts(MESSAGES).len(), 1);
    let c = counts(file.conn(), &question("page-type"));
    assert_eq!(count(&c, "Pending"), 1, "{c:?}");
    let rows = logged(file.conn());
    assert_eq!(rows.len(), 1);
    assert!(rows[0].record.cost > MicroUsd(0), "Antwort verbucht");
}
