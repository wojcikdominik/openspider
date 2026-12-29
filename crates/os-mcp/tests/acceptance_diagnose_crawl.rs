//! Unabhängige Abnahme AGENT-022 gegen echte Crawls: eigene Fixture `acceptance-diagnose` (drei Hosts, Zahlen aus dem
//! Fixture-Text der Spec), Negativfall `out-basic-site`, Grenzen mit Restwarteschlange, Positionsregeln.
// acceptance: independent

#[path = "acceptance_diagnose_support.rs"]
mod support;

use os_model::{CrawlConfig, LinkPositionExclude, RenderingMode};
use os_store::{CrawlFile, OpenMode};
use serde_json::json;
use support::*;

const START: &str = "http://a.diag.test/";

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg.advanced.response_timeout_s = 3;
    // Die Drosselung selbst ist nicht Gegenstand; ohne sie wartet der Crawl nicht auf den 429-Host.
    cfg.speed.adaptive_throttle = false;
    cfg
}

// spec: AGENT-022
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fixture_yields_exactly_the_six_findings_with_their_numbers() {
    let world = World::new();
    let stored = world.add("acceptance-diagnose", START, config(), 1).await;
    let env = Env::over(world);
    // Zwei Seiten, deren Rendering abbricht, ohne Chromium.
    {
        let file = CrawlFile::open(&env.path(&stored.id), OpenMode::ReadWrite).unwrap();
        let mut cfg = file.config().unwrap();
        cfg.rendering.mode = RenderingMode::JavaScript;
        file.set_config(&cfg).unwrap();
        for path in ["ziel/1", "ziel/2"] {
            let id: i64 = file
                .conn()
                .query_row(
                    "SELECT id FROM urls WHERE url = ?1",
                    [format!("{START}{path}")],
                    |r| r.get(0),
                )
                .unwrap();
            file.conn()
                .execute_batch(&render_sql(id, "failed"))
                .unwrap();
        }
        file.checkpoint_and_truncate().unwrap();
    }
    // `total_requests()` zählt nur mit `log_requests`; das Protokoll läuft immer.
    let requests = stored.fx.site.requests().len();
    assert!(requests > 80, "{requests}");
    let bytes = std::fs::read(env.path(&stored.id)).unwrap();

    let diag = env.diagnose(&stored.id, json!({}));
    let mut codes = diag.codes();
    codes.sort_unstable();
    assert_eq!(
        codes,
        [
            "host_error_rate",
            "redirect_chains",
            "render_failures",
            "robots_blocked",
            "throttled",
            "timeouts"
        ]
    );
    assert_eq!(diag.summary["state"], "Completed");
    assert_eq!(diag.summary["omitted"], 0);
    diag.assert_sorted();
    env.check(&stored.id, &diag, false);
    assert_eq!(diag.urls("robots_blocked"), 30);
    assert_eq!(diag.severity("robots_blocked"), "high");
    // 10 Seiten mit 500 und 3 Zeitüberschreitungen auf b.diag.test; c.diag.test hat unter 20 Abrufe.
    assert_eq!(diag.urls("host_error_rate"), 13);
    assert_eq!(diag.urls("timeouts"), 3);
    assert_eq!(diag.urls("throttled"), 4);
    assert_eq!(diag.urls("render_failures"), 2);
    // 12 Ketten und die zwei URLs der Schleife (beide stehen auch im Filter der Ketten, ONPAGE-060).
    assert_eq!(diag.urls("redirect_chains"), 14);

    // Nur ein Host, auch in anderer Schreibweise.
    for host in ["b.diag.test", "B.Diag.TEST"] {
        let only = env.diagnose(&stored.id, json!({"host": host, "max_findings": 20}));
        let mut codes = only.codes();
        codes.sort_unstable();
        assert_eq!(codes, ["host_error_rate", "timeouts"], "{host}");
        assert_eq!(only.urls("host_error_rate"), 13);
        assert_eq!(only.urls("timeouts"), 3);
        assert_eq!(only.summary["summary"]["urls_failed"], 13);
        for code in only.codes() {
            for e in only.examples(code) {
                assert!(e.starts_with("http://b.diag.test/"), "{e}");
            }
        }
        env.check(&stored.id, &only, true);
    }
    let c = env.diagnose(&stored.id, json!({"host": "c.diag.test"}));
    assert_eq!(c.codes(), ["throttled"]);
    env.check(&stored.id, &c, true);

    assert_eq!(stored.fx.site.requests().len(), requests, "kein Abruf");
    assert!(
        std::fs::read(env.path(&stored.id)).unwrap() == bytes,
        "Crawl-Datei verändert"
    );
}

// spec: AGENT-022
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clean_crawl_has_no_findings_but_a_summary() {
    let world = World::new();
    let start = "http://out-basic-site.test/";
    let stored = world
        .add("out-basic-site", start, CrawlConfig::default(), 2)
        .await;
    let env = Env::over(world);
    let diag = env.all(&stored.id);
    assert_eq!(diag.codes(), Vec::<&str>::new());
    assert_eq!(diag.summary["omitted"], 0);
    let summary = &diag.summary["summary"];
    assert!(summary["urls_crawled"].as_u64().unwrap() > 0);
    assert_eq!(summary["end_reason"], "queue_empty");
    assert!(summary["duration_s"].is_number(), "{summary}");
}

// Endgrund URL- bzw. Tiefenlimit, Größe der Restwarteschlange über den Report „Queued URLs“ (Rundreise).
// spec: AGENT-022
// spec: CRAWL-154
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn url_and_depth_limits_are_reported() {
    let start = "http://out-basic-site.test/";
    let world = World::new();
    let mut urls = CrawlConfig::default();
    urls.limits.max_urls = 5;
    let by_urls = world.add("out-basic-site", start, urls, 3).await;
    let mut depth = CrawlConfig::default();
    depth.limits.max_depth = Some(1);
    let by_depth = world.add("out-basic-site", start, depth, 4).await;
    let skipped: i64 = by_depth
        .fx
        .file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'depth_limit'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(skipped > 0, "die Fixture ist tiefer als 1");
    let env = Env::over(world);
    for (stored, name) in [(&by_urls, "URL-Limit"), (&by_depth, "Tiefenlimit")] {
        let diag = env.all(&stored.id);
        assert!(diag.has("limit_reached"), "{name}: {:?}", diag.codes());
        env.check(&stored.id, &diag, false);
    }
}

// Klarstellung: Auch Ziele, die nur über Links einer Positionsregel erreichbar waren, zählen.
// spec: AGENT-022
// spec: INTEG-085
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn targets_behind_a_position_rule_count_as_excluded() {
    let mut cfg = CrawlConfig::default();
    cfg.link_positions.exclude = vec![LinkPositionExclude {
        name: "Filter".into(),
        path_contains: vec!["div[@class='facets']".into()],
        ..Default::default()
    }];
    let world = World::new();
    let stored = world
        .add(
            "acceptance-link-positions/shop",
            "http://shop.test/",
            cfg,
            5,
        )
        .await;
    let count = |filter: &str| -> u64 {
        stored
            .fx
            .file
            .conn()
            .query_row(&format!("SELECT COUNT(*) FROM urls {filter}"), [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap() as u64
    };
    let hidden = count("WHERE not_crawled_reason = 'position_rule'");
    assert!(hidden * 5 >= count(""), "über 20 % der Ziele: {hidden}");
    let env = Env::over(world);
    let diag = env.all(&stored.id);
    assert_eq!(diag.urls("scope_excluded"), hidden);
    env.check(&stored.id, &diag, false);
}
