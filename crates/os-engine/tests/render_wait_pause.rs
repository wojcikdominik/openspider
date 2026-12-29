//! Wechsel der Warte-Strategie des Renderings während der Pause (CRAWL-150).
use os_engine::lifecycle::check_config_change;
use os_model::{CrawlConfig, RenderWaitStrategy, RenderingMode};

// spec: CRAWL-150, CRAWL-126
#[test]
fn the_wait_strategy_may_change_while_paused_the_mode_may_not() {
    let mut base = CrawlConfig::default();
    base.rendering.mode = RenderingMode::JavaScript;
    let mut changed = base.clone();
    changed.rendering.wait_strategy = RenderWaitStrategy::NetworkIdle;
    changed.rendering.idle_window_ms = 1_000;
    changed.rendering.idle_max_s = 30;
    check_config_change(&base, &changed).unwrap();
    changed.rendering.mode = RenderingMode::Text;
    assert!(check_config_change(&base, &changed).is_err());
}
