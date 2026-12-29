// acceptance: independent
//! Unabhängige Abnahme zum Nachtrag 11.12.2026 zu CRAWL-146 „Anzeige der Drosselung“ (App-Schicht).
//!
//! Erwartungen allein aus der Spec (`docs/spec/01-crawl.md`, CRAWL-097, CRAWL-145, CRAWL-146):
//! - Der Kern meldet Beginn und Ende der Drosselung je Host als Notice im Tick: `crawl-throttled` und
//!   `crawl-throttle-cleared`, jeweils mit dem Argument `host`.
//! - „Ende“ heißt: Mindestabstand 0 und keine laufende Pause oder 60-s-Drosselung (CRAWL-097) mehr.
//! - Der Hinweis zum begrenzten Crawl-delay (CRAWL-145) bleibt unverändert.
//!
//! Testfixture nach Spec: lokale Host-Antworten (simulierte Website im Speicher) mit simulierter Uhr
//! (tokio `start_paused`). Die Ticks holt der Test wie die App alle 100 ms über `App::assemble_tick` ab.
#[path = "runtime_common.rs"]
mod common;
use common::*;
use os_app::dto::{Notice, NoticeLevel};
use os_engine::testing::{sim_deps, MemorySink, SimFetcher, SimPage, SimSite};
use os_model::{CrawlConfig, CrawlState};
use std::sync::Arc;
use std::time::Duration;

fn status_page(status: u16, headers: Vec<(String, String)>) -> SimPage {
    SimPage {
        synthetic: None,
        untruncated_bytes: None,
        set_cookies: vec![],
        status,
        headers,
        body: String::new(),
        delay: None,
    }
}

/// Startet einen Crawl auf der simulierten Website, hängt ihn als laufende Sitzung an die App und sammelt alle
/// Meldungen der Ticks (alle 100 ms simulierter Zeit) zusammen mit dem Crawl-Zustand direkt nach dem Tick.
async fn crawl_and_collect(site: SimSite, cfg: CrawlConfig) -> Vec<(Notice, CrawlState)> {
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path());
    let file = dir.path().join("crawl.ospider");
    let handle = os_engine::start_crawl(
        SimFetcher::new(site),
        os_engine::CrawlRequest {
            config: cfg.clone(),
            source: os_engine::CrawlSource::Spider {
                start_url: "https://site.test/".into(),
            },
            file: file.clone(),
            project: String::new(),
            name: String::new(),
        },
        sim_deps(&MemorySink::new()),
    )
    .await
    .unwrap();
    let progress = handle.watch();
    let engine = Arc::new(os_app::runtime::sessions::EngineControl {
        handle: std::sync::Mutex::new(Some(handle)),
    });
    app.sessions().set_current(
        ctx().window,
        os_app::runtime::sessions::SessionInfo {
            key: os_app::pool::CrawlKey("independent-1211".into()),
            path: file,
            config: Arc::new(cfg),
            state: CrawlState::Running,
            writable: true,
            engine: Some(engine.clone()),
        },
    );
    let mut seen = Vec::new();
    let mut after_end = 0;
    // Obergrenze in simulierter Zeit (30 min), damit ein Fehler nicht endlos wartet.
    for _ in 0..18_000 {
        let tick = app.assemble_tick();
        let state = progress.borrow().state;
        if let Some(tick) = tick {
            seen.extend(tick.notices.into_iter().map(|n| (n, state)));
        }
        if state != CrawlState::Running {
            after_end += 1;
            if after_end > 5 {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_ne!(
        progress.borrow().state,
        CrawlState::Running,
        "der Crawl muss in der simulierten Zeit enden"
    );
    let handle = engine.handle.lock().unwrap().take().unwrap();
    handle.wait().await.unwrap();
    seen
}

fn host_arg(n: &Notice) -> Option<&str> {
    n.args.get("host").and_then(|v| v.as_str())
}

/// Website mit 200 Seiten; Seite 40 (ein Blatt) antwortet mit 429 ohne `Retry-After`. Danach bleiben weit mehr als
/// 60 Abrufe übrig, sodass die 60-s-Drosselung nach CRAWL-097 noch während des Laufs endet.
///
/// Antwortzeit 100 ms wie im 503-Test: Ohne Antwortzeit laufen die rund 100 Abrufe nach dem Ende der Drosselung im
/// selben simulierten Augenblick ab; ob der nächste Tick sie noch „Running“ sieht, hinge dann von der echten
/// Laufzeit ab (CI macOS 11.12.2026: Ende erst bei „Completed“ gesehen).
fn site_with_one_429() -> SimSite {
    SimSite::tree("site.test", 200)
        .delay(Duration::from_millis(100))
        .with("https://site.test/page-40.html", status_page(429, vec![]))
}

fn cfg() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    cfg
}

// spec: CRAWL-146
// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn throttle_begin_reaches_the_tick_as_crawl_throttled_with_host() {
    let seen = crawl_and_collect(site_with_one_429(), cfg()).await;
    let begins: Vec<_> = seen
        .iter()
        .filter(|(n, _)| n.code == "crawl-throttled")
        .collect();
    assert_eq!(
        begins.len(),
        1,
        "genau ein Beginn für den einen gedrosselten Host: {seen:?}"
    );
    let (notice, state) = begins[0];
    assert_eq!(
        host_arg(notice),
        Some("site.test"),
        "Argument host: {notice:?}"
    );
    assert_eq!(
        *state,
        CrawlState::Running,
        "Beginn kommt während des Laufs"
    );
    assert!(
        !seen.iter().any(|(n, _)| n.code == "network-throttled"),
        "das interne Kürzel aus 1.1.0 darf nicht mehr gemeldet werden: {seen:?}"
    );
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn throttle_end_reaches_the_tick_as_crawl_throttle_cleared_while_running() {
    let seen = crawl_and_collect(site_with_one_429(), cfg()).await;
    let begin = seen
        .iter()
        .position(|(n, _)| n.code == "crawl-throttled")
        .expect("Beginn der Drosselung");
    let ends: Vec<_> = seen
        .iter()
        .enumerate()
        .filter(|(_, (n, _))| n.code == "crawl-throttle-cleared")
        .collect();
    assert!(!ends.is_empty(), "Ende der Drosselung fehlt: {seen:?}");
    let (index, (notice, state)) = ends[0];
    assert!(index > begin, "Ende nach dem Beginn");
    assert_eq!(
        host_arg(notice),
        Some("site.test"),
        "Argument host: {notice:?}"
    );
    assert_eq!(
        *state,
        CrawlState::Running,
        "Sobald der Host nicht mehr gedrosselt ist (Mindestabstand 0, 60-s-Drosselung vorbei), meldet der Kern das \
         Ende – hier noch während des Laufs: {seen:?}"
    );
    // Für einen Host, der danach nicht erneut gedrosselt wurde, kein weiterer Beginn und kein doppeltes Ende.
    assert_eq!(ends.len(), 1, "{seen:?}");
    assert!(seen[index..]
        .iter()
        .all(|(n, _)| n.code != "crawl-throttled"));
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn retry_after_pause_on_503_is_reported_as_begin_and_end_with_host() {
    // Antwortzeit 100 ms: Nach der 5-s-Pause laufen noch rund 150 Abrufe, der Crawl dauert also deutlich über die
    // Pause hinaus (ohne Antwortzeit endete er im selben simulierten Augenblick wie die Pause).
    let site = SimSite::tree("site.test", 200)
        .delay(Duration::from_millis(100))
        .with(
            "https://site.test/page-40.html",
            status_page(503, vec![("retry-after".into(), "5".into())]),
        );
    let seen = crawl_and_collect(site, cfg()).await;
    let codes: Vec<_> = seen
        .iter()
        .filter(|(n, _)| n.code.starts_with("crawl-throttle"))
        .map(|(n, s)| (n.code.as_str(), host_arg(n), *s))
        .collect();
    assert_eq!(
        codes,
        vec![
            ("crawl-throttled", Some("site.test"), CrawlState::Running),
            (
                "crawl-throttle-cleared",
                Some("site.test"),
                CrawlState::Running
            ),
        ],
        "{seen:?}"
    );
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn a_crawl_without_overload_reports_no_throttle_notice() {
    let seen = crawl_and_collect(SimSite::tree("site.test", 30), cfg()).await;
    assert!(
        !seen
            .iter()
            .any(|(n, _)| n.code.starts_with("crawl-throttle")),
        "ohne 429/503 ist kein Host gedrosselt: {seen:?}"
    );
}

// spec: CRAWL-146
// spec: CRAWL-145
#[tokio::test(start_paused = true)]
async fn capped_crawl_delay_notice_is_unchanged_and_is_no_throttle() {
    let site = SimSite::tree("site.test", 3).asset(
        "https://site.test/robots.txt",
        "text/plain",
        "User-agent: *\nCrawl-delay: 120\n",
    );
    let mut cfg = cfg();
    cfg.robots.respect_crawl_delay = true;
    let seen = crawl_and_collect(site, cfg).await;
    let capped: Vec<_> = seen
        .iter()
        .filter(|(n, _)| n.code == "crawl-delay-capped")
        .collect();
    assert_eq!(capped.len(), 1, "{seen:?}");
    let (notice, _) = capped[0];
    // Unverändert gegenüber dem Stand vor dem Nachtrag: Warnung mit dem Argument `message`.
    assert_eq!(notice.level, NoticeLevel::Warning);
    assert_eq!(
        notice.args,
        std::collections::BTreeMap::from([(
            "message".to_string(),
            serde_json::Value::from("Crawl-delay auf 60 s begrenzt: site.test")
        )])
    );
    assert!(
        !seen
            .iter()
            .any(|(n, _)| n.code.starts_with("crawl-throttle")),
        "ein (gekappter) Crawl-delay ist keine Drosselung nach CRAWL-146/097: {seen:?}"
    );
}
