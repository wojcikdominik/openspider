//! Spalten `Render Wait (ms)`, `Render Wait Result` und Filter „Render Wait Limit Reached“ (CRAWL-150) an Crawls
//! mit eingesetztem Renderer: Optionen, gespeicherte Fakten und Tab JavaScript.
use std::sync::{Arc, Mutex};

use os_analyze::views::{self, ViewQuery};
use os_engine::render_glue::{IdleOpts, RenderError, RenderOpts, RenderedPage, WaitResult};
use os_engine::testing::{crawl_fixture_with, test_deps, FixtureCrawl};
use os_engine::Renderer;
use os_model::{CrawlConfig, FilterState, RenderWaitStrategy, RenderingMode, Value};

type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

const FILTER: &str = "Render Wait Limit Reached";

/// `polling.html` erreicht die Obergrenze, jede andere Seite ist nach 612 ms ruhig.
/// Mit `no_load` feuert `load` auf `polling.html` nie.
#[derive(Default)]
struct Mock {
    seen: Mutex<Vec<RenderOpts>>,
    no_load: bool,
}
impl Renderer for Mock {
    fn render<'a>(
        &'a self,
        url: &'a str,
        opts: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(opts.clone());
            let mut page = RenderedPage {
                dom_html: include_str!("../../../tests/fixtures/render-r01/wait.html").into(),
                navigation_url: Some(url.into()),
                load_timed_out: self.no_load && url.ends_with("/polling.html"),
                ..Default::default()
            };
            (page.wait_result, page.timings.wait_ms) = match opts.idle {
                None => (WaitResult::Fixed, opts.ajax_timeout_ms),
                Some(idle) if url.ends_with("/polling.html") => {
                    (WaitResult::MaxReached, idle.max_ms)
                }
                Some(_) => (WaitResult::Idle, 612),
            };
            Ok(page)
        })
    }
}

async fn crawl(f: impl FnOnce(&mut CrawlConfig)) -> (FixtureCrawl, Vec<RenderOpts>) {
    crawl_with(Mock::default(), f).await
}

async fn crawl_with(
    mock: Mock,
    f: impl FnOnce(&mut CrawlConfig),
) -> (FixtureCrawl, Vec<RenderOpts>) {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 1.5;
    cfg.rendering.screenshots.enabled = false;
    f(&mut cfg);
    let mock = Arc::new(mock);
    let mut deps = test_deps();
    deps.renderer = Some(mock.clone());
    let fx = crawl_fixture_with("render-r01", "/wait.html", cfg, deps).await;
    let seen = mock.seen.lock().unwrap().clone();
    (fx, seen)
}

/// Seite → (`Render Wait (ms)`, `Render Wait Result`).
fn rows(fx: &FixtureCrawl, filter: &str) -> Vec<(String, Value, Value)> {
    let cfg = fx.file.config().unwrap();
    let page = views::query_view(&fx.file, &cfg, &ViewQuery::new("JavaScript", filter)).unwrap();
    let col = |name: &str| page.columns.iter().position(|c| c == name).unwrap();
    let (wait, result) = (col("Render Wait (ms)"), col("Render Wait Result"));
    let mut rows: Vec<_> = page
        .rows
        .iter()
        .map(|r| {
            let Value::Text(address) = &r[0] else {
                panic!("Address")
            };
            let name = address.rsplit('/').next().unwrap().to_string();
            (name, r[wait].clone(), r[result].clone())
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn row(name: &str, wait: i64, result: &str) -> (String, Value, Value) {
    (name.into(), Value::Int(wait), Value::Text(result.into()))
}

// spec: CRAWL-150, TECH-101
#[tokio::test]
async fn network_idle_reaches_the_renderer_and_its_outcome_the_javascript_tab() {
    let (fx, seen) = crawl(|c| {
        c.rendering.wait_strategy = RenderWaitStrategy::NetworkIdle;
        c.rendering.idle_window_ms = 700;
        c.rendering.idle_max_s = 4;
        c.rendering.idle_ignore_open_s = 3;
    })
    .await;
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|o| o.idle
        == Some(IdleOpts {
            window_ms: 700,
            max_ms: 4_000,
            ignore_open_ms: 3_000
        })));
    assert_eq!(
        rows(&fx, "All"),
        [
            row("polling.html", 4_000, "Max Reached"),
            row("static.html", 612, "Idle"),
            row("wait.html", 612, "Idle"),
        ]
    );
    assert_eq!(
        rows(&fx, FILTER),
        [row("polling.html", 4_000, "Max Reached")]
    );
}

// spec: CRAWL-150, CRAWL-080, CRAWL-124
#[tokio::test]
async fn the_fixed_wait_is_the_default_and_adds_nothing_to_the_crawl_file() {
    let (fx, seen) = crawl(|_| {}).await;
    assert!(seen.iter().all(|o| o.idle.is_none()));
    assert_eq!(
        rows(&fx, "All"),
        [
            row("polling.html", 1_500, "Fixed"),
            row("static.html", 1_500, "Fixed"),
            row("wait.html", 1_500, "Fixed"),
        ]
    );
    assert!(rows(&fx, FILTER).is_empty());
    assert_eq!(
        views::state_of(&fx.file, &fx.file.config().unwrap(), "JavaScript", FILTER).unwrap(),
        FilterState::Ready
    );
    let keys: i64 = fx
        .file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM ext_keys WHERE key='render.wait_result'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(keys, 0);
}

// spec: CRAWL-150, CRAWL-080
#[tokio::test]
async fn a_page_without_load_is_listed_with_the_limit_reached() {
    let no_load = || Mock {
        no_load: true,
        ..Mock::default()
    };
    let (fx, _) = crawl_with(no_load(), |c| {
        c.rendering.wait_strategy = RenderWaitStrategy::NetworkIdle;
        c.rendering.idle_max_s = 2;
        c.advanced.response_timeout_s = 2;
    })
    .await;
    let limited = row("polling.html", 2_000, "Max Reached");
    assert_eq!(rows(&fx, "All")[0], limited);
    assert_eq!(rows(&fx, FILTER), [limited]);
    // Feste Wartezeit: unverändert, die Seite gilt als nicht gerendert.
    let (fx, _) = crawl_with(no_load(), |_| {}).await;
    assert_eq!(rows(&fx, "All").len(), 2);
}

// spec: CRAWL-150, UI-062
#[test]
fn the_wait_limit_filter_is_not_an_issue() {
    assert!(!os_analyze::issues::catalog()
        .iter()
        .any(|i| format!("{i:?}").contains(FILTER)));
}
