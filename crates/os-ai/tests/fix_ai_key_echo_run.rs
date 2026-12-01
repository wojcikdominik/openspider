//! Fix `fix/ai-key-echo`, K4-54 (a) im Laufrahmen: Ein ungültiger Schlüssel (HTTP 401) beendet den KI-Lauf für diesen
//! Anbieter – nach dem Lauf nach dem Crawl (`run_decisions`, Weg von App/CLI/MCP) und in der Warteschlange während des
//! Crawls (`DecisionQueue`, Weg der CLI und der App). Gegen den ai-mock (Szenario `401`), Seitentyp-Frage auf der
//! Fixture-Site (22 Einträge im Geltungsbereich, 3 × `Skipped (scope)`), eine gleichzeitige Anfrage. Die Wartepunkte haben
//! großzügige Obergrenzen und messen keine Dauer (kein Zeitbudget).
#[path = "run_support.rs"]
mod rs;

use std::sync::Arc;
use std::time::Duration;

use os_ai::decisions::exec::RunEnd;
use os_ai::run::job::RunNotice;
use os_ai::run::{DecisionQueue, EnvFactory, JobConfirmation, RunEnv};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueStart, InputSource, PageAiFields};
use rs::*;

/// Endpunkt der Seitentyp-Frage je Anbieter (OpenAI über die Decisions API, die anderen im Ersatzweg).
fn endpoint(provider: &str) -> &'static str {
    match provider {
        "openai" => DECISIONS,
        "anthropic" => rs::d01::MESSAGES,
        _ => rs::d01::COMPLETIONS,
    }
}

fn status_401(c: &std::collections::BTreeMap<String, u64>) -> u64 {
    c.iter()
        .filter(|(s, _)| s.starts_with("Error: 401 "))
        .map(|(_, n)| *n)
        .sum()
}

// spec: AI-020 [M4]
// K4-54 (a): Lauf nach dem Crawl mit ungültigem Schlüssel (alle Requests 401) je Anbieter → der Lauf endet (`Completed`)
// mit genau 1 Request an den Anbieter und 1 Protokollzeile; alle 22 Einträge tragen `Error: 401 <Meldung>` (Status aus
// AI-020), keiner bleibt `Pending`; die Meldung des Laufs nennt den Anbieter.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_key_ends_the_run_after_one_request() {
    for provider in ["openai", "anthropic", "openrouter"] {
        let mock = Mock::start().await;
        let dir = tmp(&format!("fix-key-echo-run-{provider}"));
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        let cfg = config(&[t_page_type()], 5_000_000);
        mock.scenario(provider, "401", 1_000).await;
        let env = env(&mock, &[provider], NO_CONFIRMATION);
        let job = job(&path, &cfg, &pages, JobConfirmation::Confirmed);
        let run = tokio::task::spawn_blocking(move || os_ai::run::run_decisions_blocking(env, job));
        // Wartepunkt mit großzügiger Obergrenze: Vor dem Fix wartete der Lauf auf den Schutzschalter (5 min).
        let outcome = tokio::time::timeout(Duration::from_secs(120), run)
            .await
            .expect("der Lauf endet")
            .unwrap()
            .unwrap();
        assert_eq!(outcome.end, RunEnd::Completed, "{provider}");
        assert_eq!(
            mock.posts(endpoint(provider)).len(),
            1,
            "{provider}: kein weiterer Request nach 401"
        );
        assert_eq!(
            logged(&path),
            1,
            "{provider}: Protokollzeile nur mit Request"
        );
        let c = counts(&path, "t-page-type");
        assert_eq!(status_401(&c), 22, "{provider}: {c:?}");
        assert_eq!(c.get("Skipped (scope)"), Some(&3), "{provider}: {c:?}");
        assert_eq!(c.get("Pending"), None, "{provider}: {c:?}");
        let rejected: Vec<&RunNotice> = outcome
            .notices
            .iter()
            .filter(|n| matches!(n, RunNotice::ProviderRejected { .. }))
            .collect();
        assert_eq!(
            rejected,
            vec![&RunNotice::ProviderRejected {
                provider: provider.to_string(),
                http_status: 401
            }],
            "{provider}"
        );
        let name = match provider {
            "openai" => "OpenAI",
            "anthropic" => "Anthropic",
            _ => "OpenRouter",
        };
        assert!(rejected[0].message_de().starts_with(name), "{provider}");
        assert!(rejected[0].message_en().starts_with(name), "{provider}");
        // Ein neuer Lauf versucht es wieder (Sperre je KI-Lauf, AI-017 Nachtrag 28.11.2026) – wieder genau 1 Request.
        let env = rs::env(&mock, &[provider], NO_CONFIRMATION);
        let mut again = rs::job(&path, &cfg, &pages, JobConfirmation::Confirmed);
        again.selection = os_ai::decisions::exec::Selection::Failed;
        let second =
            tokio::task::spawn_blocking(move || os_ai::run::run_decisions_blocking(env, again));
        let second = tokio::time::timeout(Duration::from_secs(120), second)
            .await
            .expect("der zweite Lauf endet")
            .unwrap()
            .unwrap();
        assert_eq!(second.end, RunEnd::Completed, "{provider}");
        assert_eq!(mock.posts(endpoint(provider)).len(), 2, "{provider}");
    }
}

fn start(path: &std::path::Path, cfg: &os_model::CrawlConfig) -> AiQueueStart {
    AiQueueStart {
        crawl_file: path.to_path_buf(),
        config: cfg.clone(),
        resumed: false,
        owner_kind: "cli",
        existing: None,
    }
}

fn parsed(mut pages: Vec<PageAiFields>) -> Vec<PageAiFields> {
    for p in &mut pages {
        p.source = InputSource::Parsed;
    }
    pages
}

// spec: AI-020 [M4]
// K4-54 (a): Warteschlange während des Crawls (Weg von CLI und App) – die Seiten kommen in Blöcken; nach der ersten
// 401-Antwort erhalten alle weiteren Einträge dieses Anbieters in allen Seitenblöcken `Error: 401 <Meldung>` ohne Request
// und ohne Protokollzeile; die Warteschlange läuft leer (Crawl-Ende wartet nicht auf den Schutzschalter).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_key_ends_the_queue_during_the_crawl() {
    let mock = Mock::start().await;
    let dir = tmp("fix-key-echo-queue");
    let pages = parsed(site_pages("site"));
    let path = crawl_file(&dir.0, &pages);
    let cfg = config(&[t_page_type()], 5_000_000);
    mock.scenario("openai", "401", 1_000).await;
    let env: RunEnv = env(&mock, &["openai"], NO_CONFIRMATION);
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    let session = DecisionQueue::new(factory)
        .begin(start(&path, &cfg))
        .unwrap();
    let (first, rest) = pages.split_at(5);
    for p in first {
        session.page(p.clone());
    }
    for _ in 0..12_000 {
        if !mock.posts(DECISIONS).is_empty() && status_401(&counts(&path, "t-page-type")) >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    for p in rest {
        session.page(p.clone());
    }
    tokio::time::timeout(Duration::from_secs(120), session.end(AiQueueEnd::Drain))
        .await
        .expect("die Warteschlange läuft leer");
    let c = counts(&path, "t-page-type");
    assert_eq!(status_401(&c), 22, "{c:?}");
    assert_eq!(c.get("Pending"), None, "{c:?}");
    assert_eq!(mock.posts(DECISIONS).len(), 1, "ein Request je KI-Lauf");
    assert_eq!(logged(&path), 1, "keine Protokollzeile ohne Request");
    assert!(
        os_ai::run::notes()
            .iter()
            .any(|n| n.starts_with("OpenAI hat den API-Schlüssel abgelehnt (HTTP 401)")),
        "{:?}",
        os_ai::run::notes()
    );
}
