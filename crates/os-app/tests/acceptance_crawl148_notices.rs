// acceptance: independent
//! Unabhängige Abnahme CRAWL-148 (App-Schicht): Verworfene Einträge aus „Diese Sitemaps crawlen“ erreichen die Oberfläche
//! als Meldung im Tick, damit die Statusleiste sie nennen kann. Simulierte Website und simulierte Uhr.
#[path = "runtime_common.rs"]
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use os_app::dto::Notice;
use os_app::runtime::sessions::{EngineControl, SessionInfo};
use os_engine::testing::{sim_deps, MemorySink, SimFetcher, SimSite};
use os_engine::CrawlSource;
use os_model::{CrawlConfig, CrawlState};

const SECRET: &str = "geheim-148-app";

/// Führt den Crawl als laufende Sitzung der App aus und sammelt alle Meldungen der Ticks.
async fn notices(source: CrawlSource, entries: &[String]) -> Vec<Notice> {
    let dir = tempfile::tempdir().unwrap();
    let app = new_app(dir.path());
    let file = dir.path().join("crawl.ospider");
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    cfg.sitemaps.auto_discover_robots = false;
    cfg.sitemaps.urls = entries.to_vec();
    let handle = os_engine::start_crawl(
        SimFetcher::new(SimSite::tree("site.test", 20).delay(Duration::from_millis(50))),
        os_engine::CrawlRequest {
            config: cfg.clone(),
            source,
            file: file.clone(),
            project: String::new(),
            name: String::new(),
        },
        sim_deps(&MemorySink::new()),
    )
    .await
    .unwrap();
    let progress = handle.watch();
    let engine = Arc::new(EngineControl {
        handle: std::sync::Mutex::new(Some(handle)),
    });
    app.sessions().set_current(
        ctx().window,
        SessionInfo {
            key: os_app::pool::CrawlKey("acceptance-crawl148".into()),
            path: file,
            config: Arc::new(cfg),
            state: CrawlState::Running,
            writable: true,
            engine: Some(engine.clone()),
        },
    );
    let mut seen = Vec::new();
    let mut after_end = 0;
    // Obergrenze in simulierter Zeit (10 min), damit ein Fehler nicht endlos wartet.
    for _ in 0..6_000 {
        if let Some(tick) = app.assemble_tick() {
            seen.extend(tick.notices);
        }
        if progress.borrow().state != CrawlState::Running {
            after_end += 1;
            if after_end > 5 {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(progress.borrow().state, CrawlState::Completed);
    let handle = engine.handle.lock().unwrap().take().unwrap();
    handle.wait().await.unwrap();
    seen
}

fn naming<'a>(all: &'a [Notice], entry: &str) -> Vec<&'a Notice> {
    all.iter()
        .filter(|n| n.args.values().any(|v| v.as_str() == Some(entry)))
        .collect()
}

fn list() -> CrawlSource {
    CrawlSource::List {
        items: vec!["https://site.test/".into()],
        label: "liste.txt".into(),
    }
}

// spec: CRAWL-148
#[tokio::test(start_paused = true)]
async fn list_mode_sends_one_notice_per_relative_entry() {
    let entries = ["/sitemap.xml".to_string(), "sitemaps/news.xml".to_string()];
    let seen = notices(list(), &entries).await;
    for entry in &entries {
        assert_eq!(naming(&seen, entry).len(), 1, "{entry}: {seen:?}");
    }
}

// spec: CRAWL-148
#[tokio::test(start_paused = true)]
async fn spider_mode_reports_only_the_unusable_lines() {
    let entries = ["/sitemap.xml", "ftp://site.test/s.xml", "http://[kaputt"].map(String::from);
    let source = CrawlSource::Spider {
        start_url: "https://site.test/".into(),
    };
    let seen = notices(source, &entries).await;
    assert!(naming(&seen, "/sitemap.xml").is_empty(), "{seen:?}");
    for entry in &entries[1..] {
        assert_eq!(naming(&seen, entry).len(), 1, "{entry}: {seen:?}");
    }
}

// spec: CRAWL-148
// spec: OUT-225
#[tokio::test(start_paused = true)]
async fn notices_carry_no_credentials() {
    let entries = [
        format!("//nutzer:{SECRET}@cdn.test/karte.xml"),
        format!("ftp://nutzer:{SECRET}@cdn.test/karte.xml"),
    ];
    let seen = format!("{:?}", notices(list(), &entries).await);
    assert_eq!(seen.matches("cdn.test/karte.xml").count(), 2, "{seen}");
    assert!(!seen.contains(SECRET), "{seen}");
}
