use os_engine::host_pace::{HostPacer, NetworkNotice};
use os_fetch::{FetchOutcome, FetchResult, HttpResponse};
use os_model::{Clock, CrawlConfig, Timestamp};
use std::time::Duration;
struct TestClock(tokio::time::Instant);
impl Clock for TestClock {
    fn now(&self) -> Timestamp {
        Timestamp::UNIX_EPOCH.plus(self.monotonic())
    }
    fn monotonic(&self) -> Duration {
        self.0.elapsed()
    }
}
fn result(status: u16, ms: u32, after: Option<&str>) -> FetchResult {
    FetchResult {
        url: "http://site.test/".parse().unwrap(),
        started_at: Timestamp::UNIX_EPOCH,
        outcome: FetchOutcome::Response(HttpResponse {
            status,
            request_headers: vec![],
            set_cookies: vec![],
            content_length: None,
            untruncated_bytes: None,
            synthetic: None,
            attempts: 1,
            reason_phrase: None,
            status_text: String::new(),
            http_version: "HTTP/1.1".into(),
            headers: after
                .map(|v| vec![("retry-after".into(), v.into())])
                .unwrap_or_default(),
            body: Default::default(),
            size_bytes: 0,
            transferred_bytes: 0,
            response_time_ms: ms,
            truncated: false,
            decode_error: None,
            md5_hex: String::new(),
        }),
    }
}
// spec: CRAWL-145
#[tokio::test(start_paused = true)]
async fn crawl_delay_is_per_host_capped_and_can_be_disabled() {
    let clock = TestClock(tokio::time::Instant::now());
    let mut cfg = CrawlConfig::default();
    // K2-63/K2-76: this test explicitly exercises the opt-in delay policy.
    cfg.robots.respect_crawl_delay = true;
    let p = HostPacer::new(Some(3));
    let u = "http://site.test/".parse().unwrap();
    p.before_fetch(&u, Some(0.5), &cfg, &clock).await;
    p.before_fetch(&u, Some(0.5), &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_millis(500));
    p.before_fetch(
        &"http://other.test/".parse().unwrap(),
        Some(5.0),
        &cfg,
        &clock,
    )
    .await;
    assert_eq!(clock.monotonic(), Duration::from_millis(500));
    p.before_fetch(&u, Some(999.0), &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_millis(60500));
    cfg.robots.respect_crawl_delay = false;
    p.before_fetch(&u, Some(20.0), &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_millis(60500));
}
// spec: CRAWL-146
// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn overload_pauses_then_recovers_after_twenty_successes() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(Some(3));
    let u = "http://site.test/".parse().unwrap();
    p.before_fetch(&u, None, &cfg, &clock).await;
    p.on_result(&u, &result(503, 1, Some("999")), &cfg, &clock);
    assert!(p.status(&u, &clock).1);
    assert_eq!(p.notices().lock().unwrap().len(), 1);
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_secs(300));
    p.on_result(&u, &result(503, 1, None), &cfg, &clock);
    p.on_result(&u, &result(503, 1, None), &cfg, &clock);
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_secs(301));
    for _ in 0..40 {
        p.on_result(&u, &result(200, 1, None), &cfg, &clock);
    }
    assert!(!p.status(&u, &clock).1);
}
// spec: CRAWL-147
#[tokio::test(start_paused = true)]
async fn aimd_rises_halves_and_is_disabled_by_explicit_rate() {
    let clock = TestClock(tokio::time::Instant::now());
    let mut cfg = CrawlConfig::default();
    cfg.speed.auto = true;
    let p = HostPacer::new(Some(4));
    let u = "http://site.test/".parse().unwrap();
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(p.status(&u, &clock).0, 1);
    for _ in 0..30 {
        p.on_result(&u, &result(200, 100, None), &cfg, &clock);
    }
    assert_eq!(p.status(&u, &clock).0, 4);
    p.on_result(&u, &result(200, 400, None), &cfg, &clock);
    assert_eq!(p.status(&u, &clock).0, 2);
    p.on_result(&u, &result(429, 100, None), &cfg, &clock);
    assert_eq!(p.status(&u, &clock).0, 1);
    cfg.speed.max_urls_per_sec = Some(1.0);
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(p.status(&u, &clock).0, 4);
}

// spec: CRAWL-146
// spec: CRAWL-145
#[tokio::test(start_paused = true)]
async fn pause_cancels_host_wait_without_advancing_the_clock() {
    let clock = TestClock(tokio::time::Instant::now());
    // K2-63/K2-76: a robots delay wait now requires explicit opt-in.
    let mut cfg = CrawlConfig::default();
    cfg.robots.respect_crawl_delay = true;
    let p = HostPacer::new(Some(1));
    let u = "http://site.test/".parse().unwrap();
    let first = p.acquire(&u).await;
    p.before_fetch(&u, Some(60.0), &cfg, &clock).await;
    let waiting = p.before_fetch(&u, Some(60.0), &cfg, &clock);
    tokio::pin!(waiting);
    assert!(futures_util::poll!(waiting.as_mut()).is_pending());
    p.cancellation().cancel();
    waiting.await;
    let _cancelled = p.acquire(&u).await;
    drop(first);
    assert_eq!(clock.monotonic(), Duration::ZERO);
}

// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn rate_limit_retry_after_applies_without_adaptive_spacing() {
    let clock = TestClock(tokio::time::Instant::now());
    let mut cfg = CrawlConfig::default();
    cfg.speed.adaptive_throttle = false;
    let p = HostPacer::new(Some(2));
    let u = "http://site.test/".parse().unwrap();
    p.before_fetch(&u, None, &cfg, &clock).await;
    p.on_result(&u, &result(429, 1, Some("15")), &cfg, &clock);
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_secs(15));
    assert!(p.status(&u, &clock).1);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn isolated_503_does_not_throttle_but_bursts_and_429_do() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    let u = "http://site.test/".parse().unwrap();
    p.before_fetch(&u, None, &cfg, &clock).await;
    p.on_result(&u, &result(503, 1, None), &cfg, &clock);
    assert!(!p.status(&u, &clock).1);
    for _ in 0..20 {
        p.on_result(&u, &result(200, 1, None), &cfg, &clock);
    }
    p.on_result(&u, &result(503, 1, None), &cfg, &clock);
    assert!(!p.status(&u, &clock).1);
    tokio::time::advance(Duration::from_secs(11)).await;
    p.on_result(&u, &result(503, 1, None), &cfg, &clock);
    assert!(!p.status(&u, &clock).1);
    p.on_result(&u, &result(503, 1, None), &cfg, &clock);
    assert!(p.status(&u, &clock).1);
    p.before_fetch(&u, None, &cfg, &clock).await;
    let start = clock.monotonic();
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(clock.monotonic() - start, Duration::from_secs(1));
    for _ in 0..20 {
        p.on_result(&u, &result(200, 1, None), &cfg, &clock);
    }
    assert!(!p.status(&u, &clock).1);
    p.on_result(&u, &result(429, 1, None), &cfg, &clock);
    assert!(p.status(&u, &clock).1);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn adapter_retry_after_is_a_capped_one_shot_pause() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    let u = "http://site.test/".parse().unwrap();
    p.on_response(&u, 503, Some(Duration::from_secs(999)));
    assert!(p.status(&u, &clock).1);
    p.before_fetch(&u, None, &cfg, &clock).await;
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_secs(300));
    assert!(!p.status(&u, &clock).1);
    p.on_response(&u, 503, None);
    assert!(!p.status(&u, &clock).1);
    p.on_response(&u, 429, None);
    p.before_fetch(&u, None, &cfg, &clock).await;
    assert_eq!(clock.monotonic(), Duration::from_secs(301));
}

// spec: CRAWL-147
#[tokio::test(start_paused = true)]
async fn first_acquisitions_obey_config_before_any_fetch_or_robots() {
    for (cap, auto, rate, expected) in [
        (Some(3), false, None, 3),
        (None, false, None, 8),
        (Some(3), true, None, 1),
        (None, true, Some(2.0), 8),
    ] {
        let p = HostPacer::new(cap);
        let mut cfg = CrawlConfig::default();
        cfg.speed.auto = auto;
        cfg.speed.max_urls_per_sec = rate;
        p.configure(&cfg);
        let u = "http://site.test/".parse().unwrap();
        let mut permits = Vec::new();
        for _ in 0..expected {
            let next = p.acquire(&u);
            tokio::pin!(next);
            let std::task::Poll::Ready(permit) = futures_util::poll!(next.as_mut()) else {
                panic!("initial concurrency must be available without before_fetch");
            };
            permits.push(permit);
        }
        if cap.is_some() {
            let next = p.acquire(&u);
            tokio::pin!(next);
            assert!(futures_util::poll!(next.as_mut()).is_pending());
        }
    }
}

fn take(p: &HostPacer) -> Vec<NetworkNotice> {
    std::mem::take(&mut *p.notices().lock().unwrap())
}
fn throttled(host: &str) -> NetworkNotice {
    NetworkNotice::Throttled { host: host.into() }
}
fn cleared(host: &str) -> NetworkNotice {
    NetworkNotice::ThrottleCleared { host: host.into() }
}

// spec: CRAWL-146
// spec: CRAWL-097
// Nachtrag 11.12.2026: 429 ohne Retry-After meldet den Beginn mit dem Host; das Ende erst, wenn der Mindestabstand 0
// ist und die 60-s-Drosselung abgelaufen ist (simulierte Uhr).
#[tokio::test(start_paused = true)]
async fn throttle_start_and_end_are_reported_once_per_host() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    let u = "https://site.test/".parse().unwrap();
    p.before_fetch(&u, None, &cfg, &clock).await;
    p.on_result(&u, &result(429, 1, None), &cfg, &clock);
    assert_eq!(take(&p), vec![throttled("site.test")]);
    p.on_result(&u, &result(429, 1, None), &cfg, &clock);
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![], "no second start while still throttled");
    for _ in 0..40 {
        p.on_result(&u, &result(200, 1, None), &cfg, &clock);
    }
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![], "the 60 s throttle after a 429 still runs");
    tokio::time::advance(Duration::from_secs(59)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![]);
    tokio::time::advance(Duration::from_secs(1)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![cleared("site.test")]);
    assert!(!p.status(&u, &clock).1);
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![], "the end is reported once");
}

// spec: CRAWL-146
// Nachtrag 11.12.2026: Eine Pause nach Retry-After endet allein durch Zeitablauf; der Tick des Kerns meldet das Ende.
#[tokio::test(start_paused = true)]
async fn retry_after_pause_reports_its_end_when_the_time_has_passed() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    let u = "https://site.test/".parse().unwrap();
    p.on_result(&u, &result(503, 1, Some("5")), &cfg, &clock);
    assert_eq!(take(&p), vec![throttled("site.test")]);
    tokio::time::advance(Duration::from_secs(4)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![]);
    tokio::time::advance(Duration::from_secs(1)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![cleared("site.test")]);
}

// spec: CRAWL-146
// Nachtrag 11.12.2026: zwei gedrosselte Hosts; endet die Drosselung des einen, bleibt der andere gemeldet.
#[tokio::test(start_paused = true)]
async fn two_throttled_hosts_end_independently() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    let a = "https://a.site.test/".parse().unwrap();
    let b = "https://b.site.test/".parse().unwrap();
    p.on_result(&a, &result(429, 1, None), &cfg, &clock);
    p.on_result(&b, &result(429, 1, None), &cfg, &clock);
    assert_eq!(
        take(&p),
        vec![throttled("a.site.test"), throttled("b.site.test")]
    );
    for _ in 0..20 {
        p.on_result(&a, &result(200, 1, None), &cfg, &clock);
    }
    tokio::time::advance(Duration::from_secs(60)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![cleared("a.site.test")]);
    assert!(p.status(&b, &clock).1, "b keeps its minimum spacing of 1 s");
    for _ in 0..20 {
        p.on_result(&b, &result(200, 1, None), &cfg, &clock);
    }
    assert_eq!(take(&p), vec![cleared("b.site.test")]);
}

// spec: CRAWL-146
// spec: CRAWL-145
// http und https desselben Hosts werden als ein Host gemeldet: Ende erst, wenn keiner der beiden mehr gedrosselt ist.
#[tokio::test(start_paused = true)]
async fn http_and_https_of_one_host_are_reported_as_one_host() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    let http = "http://site.test/".parse().unwrap();
    let https = "https://site.test/".parse().unwrap();
    p.on_result(&http, &result(503, 1, Some("10")), &cfg, &clock);
    p.on_result(&https, &result(503, 1, Some("20")), &cfg, &clock);
    assert_eq!(take(&p), vec![throttled("site.test")]);
    tokio::time::advance(Duration::from_secs(10)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![]);
    tokio::time::advance(Duration::from_secs(10)).await;
    p.report_throttle_changes(&clock);
    assert_eq!(take(&p), vec![cleared("site.test")]);
}

// spec: CRAWL-146
// Mit dem Lauf endet jede Drosselung (ein fortgesetzter Lauf beginnt mit neuer Host-Steuerung); nur gemeldete Hosts.
#[tokio::test(start_paused = true)]
async fn run_end_clears_every_reported_throttle() {
    let clock = TestClock(tokio::time::Instant::now());
    let cfg = CrawlConfig::default();
    let p = HostPacer::new(None);
    p.on_result(
        &"https://a.site.test/".parse().unwrap(),
        &result(429, 1, None),
        &cfg,
        &clock,
    );
    p.on_result(
        &"https://b.site.test/".parse().unwrap(),
        &result(200, 1, None),
        &cfg,
        &clock,
    );
    assert_eq!(take(&p), vec![throttled("a.site.test")]);
    p.report_run_end();
    assert_eq!(take(&p), vec![cleared("a.site.test")]);
    p.report_run_end();
    assert_eq!(take(&p), vec![]);
}

// spec: CRAWL-145
// Nachtrag 11.12.2026 zu CRAWL-146: Der Hinweis zum begrenzten Crawl-delay bleibt unverändert (einmal je Host).
#[tokio::test(start_paused = true)]
async fn capped_crawl_delay_notice_is_unchanged() {
    let clock = TestClock(tokio::time::Instant::now());
    let mut cfg = CrawlConfig::default();
    cfg.robots.respect_crawl_delay = true;
    let p = HostPacer::new(None);
    let u = "https://site.test/".parse().unwrap();
    p.before_fetch(&u, Some(120.0), &cfg, &clock).await;
    p.before_fetch(&u, Some(120.0), &cfg, &clock).await;
    assert_eq!(
        take(&p),
        vec![NetworkNotice::CrawlDelayCapped {
            host: "site.test".into()
        }]
    );
}
