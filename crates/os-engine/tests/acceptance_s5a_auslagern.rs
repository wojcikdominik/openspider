// acceptance: independent
//! Unabhängige Abnahmetests: Externe Prüfungen bleiben beim Auslagern der Warteschlange extern (CRAWL-156,
//! Nachtrag 22.12.2026 Punkt 3; Klärung 1 vor dem Bau von S4 und S5).
//!
//! Das RAM-Fenster der Warteschlange ist prozessweit einstellbar; die Tests dieser Datei laufen deshalb nacheinander.

#[path = "acceptance_s5a_support.rs"]
mod support;

use os_engine::queue::set_window_override;
use os_engine::resume_crawl;
use os_model::CrawlState;
use support::lifecycle::{crawl_file_in, deps, http_fetcher, run_to_end, snapshot, until_crawled};
use support::*;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Setzt das Fenster beim Verlassen des Tests zurück, auch nach einem Fehlschlag.
struct Window;

impl Window {
    fn set(w: Option<usize>) -> Window {
        set_window_override(w);
        os_engine::diag::reset();
        Window
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        set_window_override(None);
    }
}

#[track_caller]
fn assert_spilled() {
    let counters: std::collections::BTreeMap<_, _> =
        os_engine::diag::snapshot().into_iter().collect();
    let spilled: u64 = counters
        .iter()
        .filter(|(k, _)| k.starts_with("q_spill"))
        .map(|(_, v)| *v)
        .sum();
    assert!(spilled > 0, "Voraussetzung: ausgelagert: {counters:?}");
}

// spec: CRAWL-156
// spec: CRAWL-010
#[tokio::test]
async fn spilling_the_queue_keeps_checks_external_and_the_result_unchanged() {
    let _serial = SERIAL.lock().await;
    let mut results = Vec::new();
    for window in [None, Some(3)] {
        let (site, _dir) = folder_site().await;
        let work = tempfile::tempdir().unwrap();
        let file = crawl_file_in(&work, "crawl.ospider");
        let _window = Window::set(window);
        run_to_end(start_folder(folder_config(&site, 1), &file).await).await;
        if window.is_some() {
            assert_spilled();
        }
        assert_evaluation(&file);
        assert_eq!(asked(&site, "site.test").len(), 1 + 3 * N);
        assert_eq!(
            manifest_key(&file, "external_urls_checked"),
            Some((2 * N).to_string())
        );
        results.push(snapshot(&file));
    }
    assert_eq!(results[0], results[1]);
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test]
async fn pausing_and_resuming_a_spilled_queue_keeps_checks_external() {
    let _serial = SERIAL.lock().await;
    for threads in [1, 4] {
        let (site, _dir) = folder_site().await;
        let work = tempfile::tempdir().unwrap();
        let file = crawl_file_in(&work, "crawl.ospider");
        let cfg = folder_config(&site, threads);
        let _window = Window::set(Some(3));
        let handle = start_folder(cfg.clone(), &file).await;
        until_crawled(&handle, 10).await;
        handle.pause();
        assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);

        let deps = deps();
        let fetcher = http_fetcher(&cfg, &deps);
        let handle = resume_crawl(fetcher, file.clone(), Some(cfg), deps)
            .await
            .unwrap();
        assert_eq!(run_to_end(handle).await.state, CrawlState::Completed);
        assert_spilled();
        assert_evaluation(&file);
        // Keine Anfrage doppelt, keine verloren.
        assert_eq!(asked(&site, "site.test").len(), 1 + 3 * N);
        assert_eq!(asked(&site, "ext.test").len(), N);
        assert_eq!(
            manifest_key(&file, "external_urls_checked"),
            Some((2 * N).to_string())
        );
    }
}

// spec: CRAWL-156
#[tokio::test]
async fn the_budget_is_exact_with_a_spilled_queue() {
    let _serial = SERIAL.lock().await;
    let (site, _dir) = folder_site().await;
    let work = tempfile::tempdir().unwrap();
    let file = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = folder_config(&site, 1);
    // `/shop/0`, `ext/0`, … abwechselnd: 25 Plätze sind 13 des eigenen und 12 des fremden Hosts.
    cfg.limits.max_external_urls = 25;
    let _window = Window::set(Some(3));
    run_to_end(start_folder(cfg, &file).await).await;
    assert_spilled();
    assert_eq!(asked(&site, "ext.test").len(), 12);
    assert_eq!(asked(&site, "site.test").len(), 1 + 2 * N + 13);
    for (key, want) in [
        ("external_urls_checked", 25),
        ("external_urls_skipped", 2 * N - 25),
        ("restricted", 0),
        ("queue_remaining", 0),
    ] {
        assert_eq!(manifest_key(&file, key), Some(want.to_string()), "{key}");
    }
}
