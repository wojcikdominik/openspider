//! Unabhängige Abnahme `fix/ai-key-echo` (os-ai, Laufrahmen): Klärung K4-54 (08 AI-020, Nachtrag 01.12.2026) – HTTP 401
//! beendet den KI-Lauf für den Anbieter. Der Lauf geht über `os_ai::run::run_decisions` (KI-Analyse nach dem Crawl) gegen
//! einen Gegenüber auf Loopback ([`echo::Echo`]), der einzelne Anfragen stört (401/403 mit gespiegeltem Schlüssel) und
//! alle anderen an den ai-mock weiterreicht.
//!
//! Soll: genau 1 Request, die übrigen Einträge `Error: 401 <maskierte Meldung>` ohne Request und ohne Protokollzeile,
//! kein `Pending`, der Lauf endet regulär, die Meldung nennt den Anbieter (de/en) und nicht den Schlüssel;
//! „Fehlgeschlagene erneut anfragen“ sendet wieder genau 1 Request; für 403 gilt das nicht. K4-102: die Meldung im
//! Status ist maskiert; die Crawl-Datei samt `-wal`/`-shm` enthält den Schlüssel in keiner Form.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_key_echo_support/mod.rs"]
mod echo;
#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use echo::{spec_leak, spec_leak_bytes, Echo, Reply, KEY_ANTHROPIC, KEY_OPENAI, KEY_OPENROUTER};
use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::{RunEnd, Selection};
use os_ai::run::job::RunNotice;
use os_ai::run::{run_decisions, JobConfirmation, JobOutcome, RunEnv};
use os_model::CrawlConfig;
use rs::*;
use serde_json::json;

/// Ein Weg der KI-Analyse.
#[derive(Debug, Clone, Copy)]
struct Route {
    provider: &'static str,
    name: &'static str,
    key: &'static str,
    /// Pfad der Anfragen, die gestört werden.
    post: &'static str,
    /// Modell und Endpunkt der Aufgabe `decision`; `None` = Standard (OpenAI Decisions).
    model: Option<(&'static str, &'static str)>,
}

const OPENAI_DECISIONS: Route = Route {
    provider: "openai",
    name: "OpenAI",
    key: KEY_OPENAI,
    post: "/openai/v1/decisions",
    model: None,
};
const OPENAI_RESPONSES: Route = Route {
    provider: "openai",
    name: "OpenAI",
    key: KEY_OPENAI,
    post: "/openai/v1/responses",
    model: Some(("gpt-6-luna", "responses")),
};
const ANTHROPIC: Route = Route {
    provider: "anthropic",
    name: "Anthropic",
    key: KEY_ANTHROPIC,
    post: "/anthropic/v1/messages",
    model: Some(("claude-haiku-5-5", "messages")),
};
const OPENROUTER: Route = Route {
    provider: "openrouter",
    name: "OpenRouter",
    key: KEY_OPENROUTER,
    post: "/openrouter/api/v1/chat/completions",
    model: Some(("openai/gpt-6-luna", "chat-completions")),
};

const ROUTES: [Route; 4] = [OPENAI_DECISIONS, OPENAI_RESPONSES, ANTHROPIC, OPENROUTER];

fn reflect_401(route: Route, status: u16) -> Reply {
    let message = format!("Incorrect API key provided: {}", route.key);
    let body = if route.provider == "anthropic" {
        json!({"type": "error", "error": {"type": "authentication_error", "message": message}})
    } else {
        json!({"error": {"message": message, "type": "invalid_request_error", "code": "invalid_api_key"}})
    };
    Reply::json(status, &body.to_string())
}

fn profile(route: Route) -> CrawlConfig {
    let mut cfg = config(&[t_page_type()], 5_000_000);
    if let Some((model, endpoint)) = route.model {
        cfg.ai.tasks.insert(
            "decision".into(),
            os_model::config::TaskModelConfig {
                model: Some(os_model::config::ModelChoice {
                    provider: route.provider.into(),
                    model: model.into(),
                    endpoint: endpoint.into(),
                }),
                ..Default::default()
            },
        );
    }
    cfg
}

/// Umgebung gegen den Gegenüber: Basis-URLs auf `echo`, Testschlüssel dieser Abnahme, nur der Anbieter der Route,
/// `concurrency` gleichzeitige Anfragen.
fn run_env(mock: &Mock, echo: &Echo, route: Route, cfg: &CrawlConfig, concurrency: u32) -> RunEnv {
    let mut e = env(mock, &[route.provider], NO_CONFIRMATION);
    e.providers.keys = BTreeMap::from([(route.provider.to_string(), route.key.to_string())]);
    e.providers.base_urls = BTreeMap::from([
        ("openai".to_string(), echo.url("/openai/v1")),
        ("anthropic".to_string(), echo.url("/anthropic")),
        ("openrouter".to_string(), echo.url("/openrouter/api/v1")),
        ("ollama".to_string(), echo.url("/ollama")),
    ]);
    let extra = if route.post.ends_with("/responses") {
        vec![AvailableModel {
            model: rs::d01::model(
                "openai",
                "gpt-6-luna",
                "responses",
                rs::d01::caps(false, true, false),
            ),
            max_output_tokens: None,
        }]
    } else {
        Vec::new()
    };
    e.provider_states = rs::d01::providers(&[route.provider], extra);
    e.task_settings = os_ai::catalog::choice::settings_from_profile(&cfg.ai.tasks).unwrap();
    e.concurrency = concurrency as usize;
    for limits in e.limits.providers.values_mut() {
        limits.concurrent_requests = concurrency;
    }
    e.limits.default_provider.concurrent_requests = concurrency;
    e
}

fn failed_job(
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[os_model::ai::hook::PageAiFields],
) -> os_ai::run::DecisionsJob {
    let mut j = job(path, cfg, pages, JobConfirmation::Confirmed);
    j.selection = Selection::Failed;
    j
}

/// Bytes der Crawl-Datei samt `-wal` und `-shm`.
fn file_bytes(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for suffix in ["", "-wal", "-shm"] {
        let p = format!("{}{suffix}", path.display());
        if let Ok(b) = std::fs::read(&p) {
            out.push((p, b));
        }
    }
    out
}

fn file_leaks(path: &Path, key: &str) -> Vec<String> {
    file_bytes(path)
        .into_iter()
        .filter_map(|(p, b)| spec_leak_bytes(&b, key).map(|w| format!("{p}: {w:?}")))
        .collect()
}

fn rejection_notice(outcome: &JobOutcome) -> Option<&RunNotice> {
    outcome
        .notices
        .iter()
        .find(|n| matches!(n, RunNotice::ProviderRejected { .. }))
}

fn not_skipped(counts: &BTreeMap<String, u64>) -> BTreeMap<String, u64> {
    counts
        .iter()
        .filter(|(k, _)| !k.starts_with("Skipped"))
        .map(|(k, v)| (k.clone(), *v))
        .collect()
}

/// Prüft das Ergebnis eines Laufs nach einer Ablehnung: alle Einträge im Geltungsbereich `Error: 401 …` (maskiert), kein
/// `Pending`, Lauf regulär beendet, Meldung de/en mit dem Anbieter und ohne Schlüssel.
fn assert_rejected(route: Route, outcome: &JobOutcome, counts: &BTreeMap<String, u64>, what: &str) {
    let scoped = not_skipped(counts);
    let total: u64 = scoped.values().sum();
    assert_eq!(total, 22, "{what}: {counts:?}");
    for (status, n) in &scoped {
        assert!(
            status.starts_with("Error: 401"),
            "{what}: Status {status:?} ({n}×) statt `Error: 401 …`; {counts:?}"
        );
        assert!(
            spec_leak(status, route.key).is_none(),
            "{what}: Schlüssel im Status {status:?}"
        );
        assert!(!status.starts_with("Pending"), "{what}: Pending");
    }
    assert_eq!(outcome.end, RunEnd::Completed, "{what}: Lauf endet regulär");
    let notice = rejection_notice(outcome).unwrap_or_else(|| {
        panic!(
            "{what}: keine Meldung zur Ablehnung; notices {:?}",
            outcome.notices
        )
    });
    assert_eq!(
        notice.message_de(),
        format!(
            "{} hat den API-Schlüssel abgelehnt (HTTP 401); weitere Einträge dieses Anbieters wurden in diesem Lauf nicht gesendet.",
            route.name
        ),
        "{what}"
    );
    assert_eq!(
        notice.message_en(),
        format!(
            "{} rejected the API key (HTTP 401); further entries for this provider were not sent in this run.",
            route.name
        ),
        "{what}"
    );
    let all = format!("{outcome:?}");
    assert!(
        spec_leak(&all, route.key).is_none(),
        "{what}: Schlüssel im Ergebnis des Laufs"
    );
}

// spec: AI-020 [M4]
// spec: AI-014 [M4]
// spec: AI-009 [M4]
// K4-54, Kriterium 1 je Anbieter und Weg (OpenAI Decisions, OpenAI Responses im Ersatzweg, Anthropic, OpenRouter):
// KI-Analyse mit 22 Einträgen, jede Anfrage → 401 mit gespiegeltem Schlüssel → genau 1 Request, 22 × `Error: 401 …`
// (maskiert), genau 1 Protokollzeile, kein `Pending`, Lauf endet, Meldung nennt den Anbieter; „Fehlgeschlagene erneut
// anfragen“ sendet wieder genau 1 Request. Danach Crawl-Datei samt `-wal`/`-shm` ohne Schlüssel (K4-102).
#[tokio::test]
async fn k4_54_ki_analyse_401_genau_ein_request_je_anbieter() {
    let mock = Mock::start().await;
    for route in ROUTES {
        let echo = Echo::start().await;
        let fwd = mock.url("");
        let post = route.post;
        echo.set(move |seen, _| {
            if seen.is_post() && seen.path.starts_with(post) {
                reflect_401(route, 401)
            } else {
                Reply::Forward(fwd.clone())
            }
        });
        let dir = tmp(&format!("key-echo-401-{}", route.post.replace('/', "-")));
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        let cfg = profile(route);
        let what = format!("{} über {}", route.name, route.post);

        let env = run_env(&mock, &echo, route, &cfg, 1);
        let outcome = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
            .await
            .unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!(echo.posts(post), 1, "{what}: genau 1 Request");
        assert!(
            echo.seen()
                .iter()
                .any(|s| s.key().as_deref() == Some(route.key)),
            "{what}: Schlüssel nicht gesendet"
        );
        assert_rejected(route, &outcome, &counts(&path, "t-page-type"), &what);
        assert_eq!(logged(&path), 1, "{what}: genau 1 Protokollzeile");
        assert_eq!(outcome.requests, 1, "{what}: JobOutcome.requests");

        // „Fehlgeschlagene erneut anfragen“: neuer Lauf, wieder genau 1 Request.
        let env = run_env(&mock, &echo, route, &cfg, 1);
        let again = run_decisions(&env, failed_job(&path, &cfg, &pages))
            .await
            .unwrap_or_else(|e| panic!("{what} (erneut): {e:?}"));
        assert_eq!(echo.posts(post), 2, "{what}: erneut genau 1 Request");
        assert_rejected(
            route,
            &again,
            &counts(&path, "t-page-type"),
            &format!("{what} (erneut)"),
        );
        assert_eq!(logged(&path), 2, "{what}: insgesamt 2 Protokollzeilen");

        let leaks = file_leaks(&path, route.key);
        assert!(
            leaks.is_empty(),
            "{what}: Schlüssel in der Crawl-Datei: {leaks:?}"
        );
        // Nach Checkpoint und Schließen.
        {
            let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
            f.checkpoint_and_truncate().unwrap();
        }
        let leaks = file_leaks(&path, route.key);
        assert!(
            leaks.is_empty(),
            "{what}: Schlüssel nach Checkpoint: {leaks:?}"
        );
    }
}

// spec: AI-020 [M4]
// K4-54: 401 erst beim dritten Request (OpenAI Decisions) → 3 Requests, 2 `Success`, 20 `Error: 401 …`, kein `Pending`,
// Lauf endet, Meldung.
#[tokio::test]
async fn k4_54_401_erst_beim_dritten_request() {
    let mock = Mock::start().await;
    let echo = Echo::start().await;
    let route = OPENAI_DECISIONS;
    let fwd = mock.url("");
    let n = Arc::new(AtomicUsize::new(0));
    let c = n.clone();
    echo.set(move |seen, _| {
        if seen.is_post() && seen.path.starts_with(route.post) {
            let i = c.fetch_add(1, Ordering::SeqCst);
            if i >= 2 {
                return reflect_401(route, 401);
            }
        }
        Reply::Forward(fwd.clone())
    });
    let dir = tmp("key-echo-401-third");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    let cfg = profile(route);
    let env = run_env(&mock, &echo, route, &cfg, 1);
    let outcome = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let counts = counts(&path, "t-page-type");
    assert_eq!(echo.posts(route.post), 3, "{counts:?}");
    assert_eq!(counts.get("Success"), Some(&2), "{counts:?}");
    let errors: u64 = counts
        .iter()
        .filter(|(k, _)| k.starts_with("Error: 401"))
        .map(|(_, v)| *v)
        .sum();
    assert_eq!(errors, 20, "{counts:?}");
    assert!(
        counts.keys().all(|k| !k.starts_with("Pending")),
        "{counts:?}"
    );
    assert_eq!(outcome.end, RunEnd::Completed);
    assert!(
        rejection_notice(&outcome).is_some(),
        "{:?}",
        outcome.notices
    );
    assert!(counts.keys().all(|k| spec_leak(k, route.key).is_none()));
}

// spec: AI-020 [M4]
// K4-54 gilt nicht für 403 („dort bleibt es beim bisherigen Verhalten“): jede Anfrage → 403 mit gespiegeltem Schlüssel →
// der Lauf sendet weiter (mehr als 1 Request), keine Meldung „hat den API-Schlüssel abgelehnt“; Statustexte maskiert.
// (Schutzschalter-Schwelle angehoben, damit die Pause von AI-017 den Test nicht verlängert.)
#[tokio::test]
async fn k4_54_403_beendet_den_lauf_nicht() {
    let mock = Mock::start().await;
    for route in [OPENAI_DECISIONS, ANTHROPIC, OPENROUTER] {
        let echo = Echo::start().await;
        let post = route.post;
        let fwd = mock.url("");
        echo.set(move |seen, _| {
            if seen.is_post() && seen.path.starts_with(post) {
                reflect_401(route, 403)
            } else {
                Reply::Forward(fwd.clone())
            }
        });
        let dir = tmp(&format!("key-echo-403-{}", route.provider));
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        let cfg = profile(route);
        let mut env = run_env(&mock, &echo, route, &cfg, 1);
        env.limits.breaker_threshold = 1000;
        let outcome = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
            .await
            .unwrap();
        let counts = counts(&path, "t-page-type");
        assert!(
            echo.posts(post) > 1,
            "{}: 403 darf den Lauf nicht nach 1 Request beenden; {counts:?}",
            route.name
        );
        assert!(
            rejection_notice(&outcome).is_none(),
            "{:?}",
            outcome.notices
        );
        assert!(
            counts.keys().all(|k| spec_leak(k, route.key).is_none()),
            "{counts:?}"
        );
        let leaks = file_leaks(&path, route.key);
        assert!(leaks.is_empty(), "{}: {leaks:?}", route.name);
    }
}

// Unklarheit U-2: Das Kriterium „genau 1 Request“ nennt keine Zahl gleichzeitiger Anfragen (anders als das
// Kontingent-Kriterium in AI-020 „gleichzeitige Anfragen = 1“). Mit der Standardeinstellung (4 gleichzeitige Anfragen)
// wird gemessen, wie viele Requests vor dem Ende hinausgehen.
#[tokio::test]
#[ignore = "Klärung K4-54: gleichzeitige Anfragen (Unklarheit U-2 der Abnahme); Lauf mit --ignored"]
async fn beobachtung_k4_54_mit_vier_gleichzeitigen_anfragen() {
    let mock = Mock::start().await;
    let echo = Echo::start().await;
    let route = OPENAI_DECISIONS;
    let fwd = mock.url("");
    echo.set(move |seen, _| {
        if seen.is_post() && seen.path.starts_with(route.post) {
            reflect_401(route, 401)
        } else {
            Reply::Forward(fwd.clone())
        }
    });
    let dir = tmp("key-echo-401-conc");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    let cfg = profile(route);
    let env = run_env(&mock, &echo, route, &cfg, 4);
    let outcome = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let posts = echo.posts(route.post);
    eprintln!(
        "KEY-ECHO-U2: 4 gleichzeitige Anfragen → {posts} Requests, Protokollzeilen {}, Ende {:?}, Status {:?}",
        logged(&path),
        outcome.end,
        counts(&path, "t-page-type")
    );
    assert_eq!(
        posts, 1,
        "mit 4 gleichzeitigen Anfragen gehen {posts} Requests hinaus"
    );
}
