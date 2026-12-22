//! Fallenwächter (01 CRAWL-153) in echten Crawls: die Signale gegen die Fixture `crawl-trap`, Fortsetzen und Absturz,
//! Zusammenspiel mit dem Musterdeckel (CRAWL-152) – und gewöhnliche Websites, an denen nichts abgewiesen werden darf.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use os_engine::testing::{
    crawl_fixture, crawl_fixture_from, test_deps, FixtureCrawl, SimFetcher, SimSite,
};
use os_engine::{list_input, start_crawl, CrawlRequest, CrawlSource};
use os_fetch::{Fetch, FetchOutcome, FetchRequest, FetchResult};
use os_model::{CrawlConfig, CrawlState, EndReason, TrapGuardSignal};
use os_store::CrawlFile;
use os_testsite::trap::SECOND_HOST;
use os_testsite::TestSite;
use support::*;

fn guarded() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.trap_guard.enabled = true;
    cfg
}

async fn crawl(area: &str, cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from("crawl-trap", &url(&format!("/start/{area}")), cfg).await
}

/// Abgerufene Adressen eines Hosts mit diesem Anfang; keine kommt zweimal vor.
fn fetched_at(site: &TestSite, host: &str, prefix: &str) -> BTreeSet<String> {
    let all: Vec<String> = site
        .requests()
        .iter()
        .filter(|r| r.host == host && r.path_and_query.starts_with(prefix))
        .map(|r| r.path_and_query.clone())
        .collect();
    let distinct: BTreeSet<String> = all.iter().cloned().collect();
    assert_eq!(all.len(), distinct.len(), "doppelte Abrufe unter {prefix}");
    distinct
}

fn fetched(site: &TestSite, prefix: &str) -> BTreeSet<String> {
    fetched_at(site, HOST, prefix)
}

#[derive(Debug, Clone, PartialEq)]
struct Evidence {
    signal: String,
    pattern: String,
    braked: i64,
    admitted: i64,
    rejected: i64,
    detail: serde_json::Value,
    examples: Vec<String>,
}

fn evidence(file: &CrawlFile) -> Vec<Evidence> {
    file.conn()
        .prepare(
            "SELECT signal, pattern, braked, admitted, rejected, detail, examples FROM q_trap_evidence \
             ORDER BY signal, pattern",
        )
        .unwrap()
        .query_map([], |r| {
            Ok(Evidence {
                signal: r.get(0)?,
                pattern: r.get(1)?,
                braked: r.get(2)?,
                admitted: r.get(3)?,
                rejected: r.get(4)?,
                detail: serde_json::from_str(&r.get::<_, String>(5)?).unwrap(),
                examples: serde_json::from_str(&r.get::<_, String>(6)?).unwrap(),
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Signal, Muster, aufgenommen, abgewiesen.
fn counts(file: &CrawlFile) -> Vec<(String, String, i64, i64)> {
    evidence(file)
        .into_iter()
        .map(|e| (e.signal, e.pattern, e.admitted, e.rejected))
        .collect()
}

fn row(signal: &str, pattern: &str, admitted: i64, rejected: i64) -> (String, String, i64, i64) {
    (signal.into(), pattern.into(), admitted, rejected)
}

fn manifest(file: &CrawlFile, key: &str) -> Option<String> {
    let all = file.manifest().unwrap();
    all.into_iter().find(|(k, _)| k == key).unwrap().1
}

fn request_log(site: &TestSite) -> Vec<String> {
    site.requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.path_and_query))
        .collect()
}

fn blocks(prefix: &str, block: &str, times: std::ops::RangeInclusive<usize>) -> Vec<String> {
    times
        .map(|n| format!("{prefix}{}", block.repeat(n)))
        .collect()
}

// spec: CRAWL-153, CRAWL-154
#[tokio::test]
async fn repeated_blocks_end_after_three_pages_per_chain() {
    let fx = crawl("repeat", guarded()).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    // `/a/b/` und `/x/`, `/x/x/` tragen das Signal nicht.
    let expected = |list: Vec<String>| list.into_iter().collect::<BTreeSet<_>>();
    assert_eq!(
        fetched(&fx.site, "/a/"),
        expected(blocks("/", "a/b/", 1..=4))
    );
    assert_eq!(fetched(&fx.site, "/x/"), expected(blocks("/", "x/", 1..=5)));
    assert_eq!(
        fetched(&fx.site, "/vor/"),
        expected(blocks("/vor/", "a/b/", 1..=4))
    );
    assert_eq!(
        counts(&fx.file),
        [
            row("repeat", "site.test/a/b/", 3, 1),
            row("repeat", "site.test/vor/a/b/", 3, 1),
            row("repeat", "site.test/x/", 3, 1),
        ]
    );
    let all = evidence(&fx.file);
    assert_eq!(all[0].detail, serde_json::json!({"block_length": 2}));
    assert_eq!(all[0].examples, [url("/a/b/a/b/a/b/a/b/a/b/")]);
    assert_eq!(all[2].detail, serde_json::json!({"block_length": 1}));
    assert_eq!(fetched(&fx.site, "/seite-").len(), 20);
    for (key, value) in [
        ("discarded_trap_guard", "3"),
        ("discarded_pattern_cap", "0"),
        ("trap_patterns", "3"),
        ("restricted", "1"),
        ("completeness", "complete"),
    ] {
        assert_eq!(manifest(&fx.file, key).as_deref(), Some(value), "{key}");
    }
    // Abgewiesene URLs stehen mit Grund in der Datei, aber nicht in den Tabellen; ihr Link bleibt.
    let hidden = "SELECT COUNT(*) FROM urls u JOIN links l ON l.target_id = u.id \
                  WHERE u.not_crawled_reason = 'trap_guard' AND u.in_tables = 0 AND u.state = 'discovered'";
    assert_eq!(scalar(&fx.file, hidden), 3);
}

// spec: CRAWL-153
#[tokio::test]
async fn evidence_pages_sets_the_number_of_admitted_urls() {
    for pages in [0, 1] {
        let mut cfg = guarded();
        cfg.trap_guard.evidence_pages = pages;
        let fx = crawl("repeat", cfg.clone()).await;
        assert_eq!(fetched(&fx.site, "/a/").len(), 1 + pages as usize);
        assert_eq!(fetched(&fx.site, "/x/").len(), 2 + pages as usize);
        let fx = crawl("depth", cfg).await;
        assert_eq!(fetched(&fx.site, "/t/").len(), 9 + pages as usize);
        assert_eq!(evidence(&fx.file)[0].admitted, i64::from(pages));
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn numeric_segments_do_not_repeat() {
    let mut cfg = guarded();
    cfg.trap_guard.evidence_pages = 0;
    let fx = crawl("digits", cfg).await;
    for path in ["/2025/2025/2025/", "/archiv/2024/12/", "/liste/3/7/"] {
        assert_eq!(fetched(&fx.site, path).len(), 1, "{path}");
    }
    assert!(evidence(&fx.file).is_empty());
}

// spec: CRAWL-153
#[tokio::test]
async fn deep_paths_share_the_pattern_of_their_first_segments() {
    let fx = crawl("depth", guarded()).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    // `/t/a1/` hat zwei Segmente; bis zehn sind es neun Seiten, dazu drei tiefere.
    assert_eq!(fetched(&fx.site, "/t/").len(), 12);
    let all = evidence(&fx.file);
    assert_eq!(
        counts(&fx.file),
        [row("depth", "site.test/t/a1/b2/c3/d4/e5/f6/g7/h8/i9", 3, 1)]
    );
    assert_eq!(all[0].detail, serde_json::json!({"path_segments": 14}));
    assert_eq!(fetched(&fx.site, "/seite-").len(), 20);
}

// spec: CRAWL-153
#[tokio::test]
async fn a_url_with_two_signals_is_rejected_under_the_first() {
    let mut cfg = guarded();
    cfg.trap_guard.max_path_segments = 4;
    let fx = crawl("repeat", cfg).await;
    let signals: BTreeSet<String> = evidence(&fx.file).into_iter().map(|e| e.signal).collect();
    assert_eq!(signals, BTreeSet::from(["repeat".to_string()]));
    assert_eq!(fetched(&fx.site, "/x/").len(), 5);
    let deepest = "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'trap_guard'";
    assert_eq!(scalar(&fx.file, deepest), 3);
}

// spec: CRAWL-153
#[tokio::test]
async fn filter_combinations_get_fifty_more_urls() {
    let fx = crawl("params", guarded()).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    // `/suche` selbst, neun Mengen vor der Schwelle und fünfzig URLs ab ihr.
    assert_eq!(fetched(&fx.site, "/suche").len(), 1 + 9 + 50);
    // Abgewiesen: vier Kombinationen und der nächste Wert jeder der 59 Seiten.
    assert_eq!(
        counts(&fx.file),
        [row("params", "site.test/suche", 59, 4 + 59)]
    );
    let all = evidence(&fx.file);
    assert_eq!(all[0].detail, serde_json::json!({"param_sets": 10}));
    assert_eq!(all[0].examples.len(), 5);

    let mut cfg = guarded();
    cfg.trap_guard.param_sets = 3;
    cfg.trap_guard.param_extra_urls = 0;
    let fx = crawl("params", cfg).await;
    assert_eq!(fetched(&fx.site, "/suche").len(), 1 + 2);
}

// spec: CRAWL-153
#[tokio::test]
async fn equal_pages_lock_their_pattern_after_twenty() {
    let fx = crawl("same-content", guarded()).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    let got = fetched(&fx.site, "/gleich/");
    // Zwanzig Übersichten und zwanzig Seiten.
    assert_eq!(got.len(), 20 + 20);
    assert_eq!(
        counts(&fx.file),
        [row("content", "site.test/gleich/{n}", 20, 180)]
    );
    let hash: String = fx
        .file
        .conn()
        .query_row(
            "SELECT hash FROM q_urls WHERE address = 'http://site.test/gleich/1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let detail = serde_json::json!({"pages": 20, "same_pages": 20, "share": 100, "hash": hash});
    assert_eq!(evidence(&fx.file)[0].detail, detail);
    assert_eq!(evidence(&fx.file)[0].examples[0], url("/gleich/21"));

    let mut cfg = guarded();
    cfg.trap_guard.content_min_pages = 45;
    let fx = crawl("same-content", cfg).await;
    // Die Übersicht der Tiefe hat ihre zehn Links schon eingereiht: Sie werden noch abgerufen.
    assert_eq!(evidence(&fx.file)[0].admitted, 50);
    assert_eq!(fetched(&fx.site, "/gleich/").len(), 20 + 50);
}

// spec: CRAWL-153
#[tokio::test]
async fn different_pages_errors_and_empty_bodies_do_not_lock() {
    for (area, path) in [
        ("different-content", "/anders/"),
        ("same-404", "/fehlt/"),
        ("empty", "/leer/"),
    ] {
        let fx = crawl(area, guarded()).await;
        assert_eq!(fetched(&fx.site, path).len(), 20 + 200, "{area}");
        assert!(evidence(&fx.file).is_empty(), "{area}");
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn without_a_stored_hash_content_has_no_effect() {
    let mut cfg = guarded();
    cfg.extraction.hash = false;
    let fx = crawl("same-content", cfg).await;
    assert_eq!(fetched(&fx.site, "/gleich/").len(), 20 + 200);
    assert!(evidence(&fx.file).is_empty());
}

// spec: CRAWL-153
#[tokio::test]
async fn a_level_ruled_by_one_pattern_is_noted_but_not_braked() {
    let fx = crawl("level", guarded()).await;
    assert_eq!(fetched(&fx.site, "/ebene/").len(), 2 + 100 + 1_000);
    let all = evidence(&fx.file);
    assert_eq!(all.len(), 1);
    let e = &all[0];
    assert_eq!((e.signal.as_str(), e.braked), ("level", 0));
    assert_eq!(e.pattern, "site.test/ebene/artikel/{n}");
    assert_eq!((e.admitted, e.rejected), (900, 0));
    let detail = serde_json::json!({
        "depth": 4, "pages": 1_000, "previous_pages": 100, "pattern_pages": 900, "share": 90
    });
    assert_eq!(e.detail, detail);
    let first: Vec<String> = (1..=5)
        .map(|n| url(&format!("/ebene/artikel/{n}")))
        .collect();
    assert_eq!(e.examples, first);
    assert_eq!(manifest(&fx.file, "trap_patterns").as_deref(), Some("0"));
    assert_eq!(manifest(&fx.file, "restricted").as_deref(), Some("0"));

    // Jede Schwelle für sich verhindert den Beleg.
    let changes: [fn(&mut CrawlConfig); 4] = [
        |c| c.trap_guard.level_min_urls = 1_001,
        |c| c.trap_guard.level_factor = 10.0,
        |c| c.trap_guard.level_share = 91,
        |c| c.trap_guard.signals = vec![TrapGuardSignal::Repeat],
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut cfg = guarded();
        change(&mut cfg);
        let fx = crawl("level", cfg).await;
        assert!(evidence(&fx.file).is_empty(), "Schwelle {i}");
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn the_guard_alone_does_not_brake_counters() {
    let mut cfg = guarded();
    cfg.limits.max_urls = 300;
    let fx = crawl("calendar", cfg).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::LimitReached));
    assert!(evidence(&fx.file).is_empty());
}

// spec: CRAWL-153, CRAWL-152, CRAWL-154
#[tokio::test]
async fn guard_and_cap_end_the_whole_site_on_both_hosts() {
    let mut cfg = guarded();
    cfg.limits.max_urls_per_pattern = 50;
    cfg.scope.all_subdomains = true;
    let fx = crawl_fixture_from("crawl-trap", &url("/"), cfg).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    for host in [HOST, SECOND_HOST] {
        assert_eq!(fetched_at(&fx.site, host, "/seite-").len(), 20, "{host}");
        assert_eq!(fetched_at(&fx.site, host, "/a/q").len(), 300, "{host}");
        assert_eq!(fetched_at(&fx.site, host, "/liste/").len(), 51, "{host}");
    }
    let all = evidence(&fx.file);
    // Jeder Host hat eigene Belege: dieselben Muster, dieselben Zahlen.
    let of = |host: &str| -> Vec<_> {
        let own = all
            .iter()
            .filter(|e| e.pattern.starts_with(&format!("{host}/")));
        own.map(|e| {
            let pattern = e.pattern[host.len()..].to_string();
            (e.signal.clone(), pattern, e.admitted, e.rejected)
        })
        .collect()
    };
    assert_eq!(of(HOST).len() + of(SECOND_HOST).len(), all.len());
    assert_eq!(of(HOST), of(SECOND_HOST));
    let expected = [
        row("cap", "/anders/{n}", 50, 150),
        row("cap", "/archiv/{n}/{n}", 50, 0),
        row("cap", "/ebene/artikel/{n}", 50, 850),
        row("cap", "/fehlt/{n}", 50, 150),
        row("cap", "/kalender?monat", 50, 2),
        row("cap", "/leer/{n}", 50, 150),
        row("cap", "/liste/{n}", 50, 5),
        row("cap", "/termine?ansicht", 50, 2),
        row("content", "/gleich/{n}", 20, 180),
        row("depth", "/t/a1/b2/c3/d4/e5/f6/g7/h8/i9", 3, 1),
        row("params", "/suche", 59, 63),
        row("repeat", "/a/b/", 3, 1),
        row("repeat", "/vor/a/b/", 3, 1),
        row("repeat", "/x/", 3, 1),
    ];
    let mut got = of(HOST);
    // Wie viele Archivmonate neben dem Deckel liegen, zählt die nächste Prüfung an den Links.
    got[1].3 = 0;
    assert_eq!(got, expected);
    // `rejected` ist die Zahl der verschiedenen Linkziele des Musters, die nicht abgerufen sind.
    let mut by_pattern: BTreeMap<String, i64> = BTreeMap::new();
    let mut stmt = fx
        .file
        .conn()
        .prepare(
            "SELECT DISTINCT u.url FROM links l JOIN urls u ON u.id = l.target_id \
             WHERE u.state = 'discovered' AND u.is_internal = 1",
        )
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    let keyer = os_url::PatternKeyer::new(&[], 20).unwrap();
    for target in rows {
        let target = target.unwrap();
        let parsed = url::Url::parse(&target).unwrap();
        *by_pattern
            .entry(keyer.key(&parsed, &target).text)
            .or_default() += 1;
    }
    for e in all
        .iter()
        .filter(|e| e.signal == "cap" || e.signal == "content")
    {
        assert_eq!(by_pattern[&e.pattern], e.rejected, "{}", e.pattern);
    }
    let sum = |cap: bool| -> i64 {
        let of_kind = all.iter().filter(|e| (e.signal == "cap") == cap);
        of_kind.map(|e| e.rejected).sum()
    };
    for (key, value) in [
        ("discarded_trap_guard", sum(false)),
        ("discarded_pattern_cap", sum(true)),
        ("trap_patterns", all.len() as i64),
    ] {
        assert_eq!(manifest(&fx.file, key), Some(value.to_string()), "{key}");
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn with_ten_threads_the_limits_hold() {
    let ten = || {
        let mut cfg = guarded();
        cfg.speed.threads = 10;
        cfg
    };
    let fx = crawl("repeat", ten()).await;
    assert_eq!(fetched(&fx.site, "/x/").len(), 5);
    let fx = crawl("depth", ten()).await;
    assert_eq!(fetched(&fx.site, "/t/").len(), 12);
    let fx = crawl("params", ten()).await;
    assert_eq!(fetched(&fx.site, "/suche").len(), 60);
    let fx = crawl("same-content", ten()).await;
    let pages = fetched(&fx.site, "/gleich/").len() - 20;
    assert!((20..=60).contains(&pages), "{pages}");
    assert_eq!(evidence(&fx.file).len(), 1);
}

// spec: CRAWL-153, CRAWL-152
#[tokio::test]
async fn switched_off_nothing_changes() {
    let mut plain = CrawlConfig::default();
    plain.speed.threads = 1;
    plain.limits.max_urls = 200;
    let mut off = plain.clone();
    off.trap_guard.enabled = false;
    off.trap_guard.evidence_pages = 0;
    off.trap_guard.max_path_segments = 2;
    for area in ["repeat", "params", "same-content"] {
        let (a, b) = (
            crawl(area, plain.clone()).await,
            crawl(area, off.clone()).await,
        );
        assert_eq!(request_log(&a.site), request_log(&b.site), "{area}");
        assert!(evidence(&b.file).is_empty());
        assert_eq!(snapshot(a.file.path()), snapshot(b.file.path()));
    }
}

/// Crawlt einen Bereich bis zur URL-Grenze `cut` und danach zu Ende; `crash` macht daraus einen beendeten Prozess.
async fn in_two_runs(
    area: &str,
    cfg: &CrawlConfig,
    cut: u64,
    crash: bool,
    f: impl FnOnce(&mut CrawlConfig),
) -> FixtureCrawl {
    let mut first = cfg.clone();
    first.limits.max_urls = cut;
    let fx = crawl(area, first).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::LimitReached));
    if crash {
        for (key, value) in [
            ("state", "Running"),
            ("end_reason", ""),
            ("heartbeat_at", "2025-12-31T00:00:00.000Z"),
        ] {
            fx.file.set_meta(key, value).unwrap();
        }
    }
    let path = fx.file.path().to_path_buf();
    let cfg = resume_config(&path, &fx.site, |c| {
        c.limits.max_urls = 0;
        f(c);
    });
    let done = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(done.state, CrawlState::Completed);
    assert_eq!(done.end_reason, Some(EndReason::QueueEmpty));
    fx
}

// spec: CRAWL-153, CRAWL-125, CRAWL-126
#[tokio::test]
async fn resuming_inside_a_trap_ends_like_a_crawl_without_a_pause() {
    // Startseite und 20 gewöhnliche Seiten, dann die Falle; die Schnitte liegen vor, an und hinter ihrer Schwelle.
    for (area, prefix, cuts) in [
        ("repeat", "/", vec![24, 27, 30, 33]),
        ("depth", "/t/", vec![25, 31, 32]),
        ("params", "/suche", vec![23, 40, 79]),
        ("same-content", "/gleich/", vec![30, 42, 44, 50]),
    ] {
        let whole = crawl(area, guarded()).await;
        for cut in cuts {
            for crash in [false, true] {
                let fx = in_two_runs(area, &guarded(), cut, crash, |_| {}).await;
                assert_eq!(
                    fetched(&fx.site, prefix),
                    fetched(&whole.site, prefix),
                    "{area} {cut} {crash}"
                );
                assert_eq!(
                    evidence(&fx.file),
                    evidence(&whole.file),
                    "{area} {cut} {crash}"
                );
            }
        }
    }
}

// spec: CRAWL-153, CRAWL-126
#[tokio::test]
async fn new_thresholds_apply_to_new_urls_after_a_pause() {
    // Ausgeschaltet: Die Kette `/x/` läuft bis zur Ordnertiefe weiter, was abgewiesen war, bleibt es.
    let fx = in_two_runs("repeat", &guarded(), 33, false, |c| {
        c.trap_guard.enabled = false;
        c.limits.max_folder_depth = Some(12);
    })
    .await;
    assert_eq!(fetched(&fx.site, "/x/").len(), 12);
    assert_eq!(fetched(&fx.site, "/a/").len(), 4);
    let kept = [("site.test/a/b/", 1), ("site.test/vor/a/b/", 1)];
    assert_eq!(
        counts(&fx.file),
        kept.map(|(pattern, rejected)| row("repeat", pattern, 3, rejected))
    );

    // Eine höhere Schwelle hebt die Sperre auf; die abgewiesenen Seiten werden nicht nachgeholt.
    let cut = 1 + 20 + 3 + 20;
    let fx = in_two_runs("same-content", &guarded(), cut, false, |c| {
        c.trap_guard.content_min_pages = 100;
    })
    .await;
    let e = &evidence(&fx.file)[0];
    let got = fetched(&fx.site, "/gleich/");
    assert_eq!(evidence(&fx.file).len(), 1);
    assert!(
        !got.contains("/gleich/21") && got.contains("/gleich/31"),
        "{e:?}"
    );
    assert!((100..=110).contains(&e.admitted), "{e:?}");
    assert_eq!(e.detail["pages"], 100);
}

// spec: CRAWL-153
#[tokio::test]
async fn a_later_end_replaces_the_level_evidence() {
    let mut cfg = guarded();
    cfg.trap_guard.level_min_urls = 300;
    cfg.trap_guard.level_factor = 2.0;
    let whole = crawl("level", cfg.clone()).await;
    let mut first = cfg.clone();
    first.limits.max_urls = 1 + 20 + 2 + 100 + 500;
    let fx = crawl("level", first).await;
    let early = evidence(&fx.file);
    assert_eq!((early.len(), &early[0].detail["pages"]), (1, &500.into()));
    let fx = in_two_runs("level", &cfg, 1 + 20 + 2 + 100 + 500, false, |_| {}).await;
    assert_eq!(evidence(&fx.file), evidence(&whole.file));
    // Trifft die Bedingung am neuen Ende nicht mehr zu, bleibt kein alter Beleg stehen.
    let fx = in_two_runs("level", &cfg, 1 + 20 + 2 + 100 + 500, false, |c| {
        c.trap_guard.level_share = 95
    })
    .await;
    assert!(evidence(&fx.file).is_empty());
}

/// Setzt den Inhalts-Hash, den [`SimFetcher`] nicht bildet.
struct Hashing(Arc<SimFetcher>);

impl Fetch for Hashing {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            let mut result = self.0.fetch(req).await;
            if let FetchOutcome::Response(r) = &mut result.outcome {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                r.body.hash(&mut h);
                r.md5_hex = format!("{0:016x}{0:016x}", h.finish());
            }
            result
        })
    }
}

/// Crawl einer simulierten Website; liefert die Datei (mit ihrem Verzeichnis) und die abgerufenen Adressen.
async fn crawl_sim(
    site: SimSite,
    cfg: CrawlConfig,
    source: CrawlSource,
    deps: os_engine::EngineDeps,
) -> (tempfile::TempDir, CrawlFile, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&dir, "sim.ospider");
    let sim = SimFetcher::new(site);
    let request = CrawlRequest {
        config: cfg,
        source,
        file: path.clone(),
        project: "sim".to_string(),
        name: "sim".to_string(),
    };
    let handle = start_crawl(Arc::new(Hashing(sim.clone())), request, deps)
        .await
        .unwrap();
    run_to_end(handle).await;
    let requests = sim.page_requests().into_iter().map(|r| r.url).collect();
    (dir, open_ro(&path), requests)
}

fn spider() -> CrawlSource {
    CrawlSource::Spider {
        start_url: start_url(),
    }
}

// spec: CRAWL-153, CRAWL-028
#[tokio::test]
async fn start_list_redirect_and_resource_urls_are_never_rejected() {
    let mut cfg = guarded();
    cfg.trap_guard.evidence_pages = 0;
    let deep = "/x/x/x/";
    let site = SimSite::new()
        .page(
            &url(deep),
            "<a href=\"/um\">um</a><a href=\"/x/x/x/x/\">ab</a>",
        )
        .redirect(&url("/um"), 301, "/y/y/y/")
        .page(&url("/y/y/y/"), "<img src=\"/z/z/z/bild.png\" alt=\"\">")
        .asset(&url("/z/z/z/bild.png"), "image/png", "png")
        .page(&url("/x/x/x/x/"), "nie");
    let start = CrawlSource::Spider {
        start_url: url(deep),
    };
    let (_dir, file, got) = crawl_sim(site, cfg.clone(), start, test_deps()).await;
    let expected = [deep, "/um", "/y/y/y/", "/z/z/z/bild.png"].map(url);
    assert_eq!(got, expected);
    assert_eq!(counts(&file), [row("repeat", "site.test/x/", 1, 1)]);

    let items: Vec<String> = (3..=30).map(|n| url(&"/x".repeat(n))).collect();
    let site = items.iter().fold(SimSite::new(), |s, u| s.page(u, "Seite"));
    let mut list = list_input::list_config(cfg);
    list.trap_guard.content_min_pages = 2;
    let source = CrawlSource::List {
        items: items.clone(),
        label: "liste".to_string(),
    };
    let (_dir, _file, got) = crawl_sim(site, list, source, test_deps()).await;
    assert_eq!(got.len(), items.len());
}

/// Eine gewöhnliche Website: drei Sprachen, Blog mit Blätterung und Datumsarchiven, Shop mit Filtern, Blätterung und
/// Varianten, Produkte mit Nummern, gleichnamige Ebenen und eine tiefe Kategorie. Jede Seite hat eigenen Inhalt.
fn ordinary_site() -> (SimSite, usize) {
    let mut pages: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut add = |path: String, links: Vec<String>| {
        pages.entry(path).or_default().extend(links);
    };
    let languages = ["de", "en", "fr"];
    add("/".into(), languages.map(|l| format!("/{l}/")).to_vec());
    for l in languages {
        let mut home = vec![format!("/{l}/blog/"), format!("/{l}/produkte/")];
        // Ebenen, die wie ihre Kategorie heißen, und ein Pfad mit genau zehn Segmenten.
        home.push(format!("/{l}/marke/nike/nike/"));
        home.push(format!("/{l}/{l}/"));
        home.push(format!("/{l}/a/b/c/d/e/f/g/h/i/"));
        home.extend((1..=12).map(|c| format!("/{l}/shop/kategorie-{c}/")));
        add(format!("/{l}/"), home);
        let blog = |p: usize| match p {
            1 => format!("/{l}/blog/"),
            p => format!("/{l}/blog/?page={p}"),
        };
        for p in 1..=30 {
            let (year, month, day) = (2000 + p, p % 12 + 1, p % 28 + 1);
            let mut links = vec![
                format!("/{l}/blog/{year}/"),
                format!("/{l}/blog/{year}/{month:02}/"),
                format!("/{l}/blog/{year}/{month:02}/{day:02}/"),
                format!("/{l}/blog/12/12/12/"),
            ];
            links.extend((0..5).map(|n| format!("/{l}/blog/{year}/{month:02}/beitrag-{p}-{n}/")));
            links.push(blog(p % 30 + 1));
            add(blog(p), links);
        }
        for c in 1..=12 {
            let base = format!("/{l}/shop/kategorie-{c}/");
            let mut links = vec![];
            for p in 2..=12 {
                links.push(format!("{base}?page={p}"));
                links.push(format!("{base}?page={p}&sort=preis"));
            }
            for colour in ["rot", "blau", "gelb"] {
                links.push(format!("{base}?farbe={colour}"));
                links.push(format!("{base}?farbe={colour}&sort=preis"));
                for size in ["s", "m", "l"] {
                    links.push(format!("{base}?groesse={size}"));
                    links.push(format!("{base}?farbe={colour}&groesse={size}"));
                    links.push(format!("{base}?farbe={colour}&groesse={size}&page=2"));
                    // Variante eines Produkts
                    links.push(format!("{base}schuh/?farbe={colour}&groesse={size}"));
                }
            }
            links.push(format!("{base}schuh/"));
            add(base, links);
        }
        let numbers = (1..=300).map(|n| format!("/{l}/produkte/{n}/")).collect();
        add(format!("/{l}/produkte/"), numbers);
    }
    let targets: BTreeSet<String> = pages.values().flatten().cloned().collect();
    for target in targets {
        pages.entry(target).or_default();
    }
    let count = pages.len();
    let site = pages.iter().fold(SimSite::new(), |site, (path, links)| {
        let mut body = format!("<h1>{}</h1>", path.replace('&', "&amp;"));
        for link in links {
            let href = link.replace('&', "&amp;");
            body.push_str(&format!("<a href=\"{href}\">Link</a>"));
        }
        site.page(&url(path), &body)
    });
    (site, count)
}

// spec: CRAWL-153
#[tokio::test]
async fn an_ordinary_site_loses_nothing() {
    let (site, count) = ordinary_site();
    assert!(count > 3_000, "{count}");
    for threads in [1, 8] {
        let mut cfg = guarded();
        cfg.speed.threads = threads;
        let (_dir, file, got) = crawl_sim(site.clone(), cfg, spider(), test_deps()).await;
        assert_eq!(got.len(), count);
        let braking: Vec<_> = evidence(&file)
            .into_iter()
            .filter(|e| e.braked == 1)
            .collect();
        assert_eq!(braking, []);
        assert_eq!(manifest(&file, "restricted").as_deref(), Some("0"));
    }
}

/// Gewöhnliche Websites unter den Fixtures: Der Wächter ändert weder Anfragen noch Zeilen.
// spec: CRAWL-153
#[tokio::test]
async fn the_ordinary_fixtures_lose_nothing() {
    let mut requests = 0;
    for name in [
        "crawl-canonicals",
        "crawl-depth",
        "crawl-include-exclude",
        "crawl-link-sources",
        "crawl-links-basic",
        "crawl-nofollow",
        "crawl-redirect-chains",
        "crawl-redirects",
        "crawl-refresh",
        "crawl-resources",
        "crawl-robots",
        "crawl-scope-basic",
        "crawl-scope-folder",
        "crawl-scope-subdomains",
        "crawl-site-100",
        "crawl-sitemaps",
        "crawl-store-crawl-matrix",
        "crawl-url-resolve",
        "n09-technical",
        "n10-links",
        "n10-threshold",
        "onpage-content",
        "onpage-content-dupes",
        "onpage-duplicates",
        "onpage-images",
        "onpage-internal",
        "onpage-m2-content",
        "onpage-meta",
        "onpage-titles",
        "onpage-url",
        "out-basic-site",
        "out-issues",
        "out-links",
        "out-response-codes",
        "out-site-files",
        "out-sitemap-gen",
        "parity-m2-links",
        "parity-m2-onpage",
        "parity-m2-technical",
        "parity-onpage",
        "parity-technical",
        "tech-m2-canonicals",
        "tech-m2-directives",
        "tech-m2-links",
        "tech-m2-mobile",
        "tech-m2-pagination",
    ] {
        // Ohne Wiederholungen: Die Wartezeiten an Fehlerseiten tragen hier nichts bei.
        let mut on = guarded();
        on.http.retries_5xx = 0;
        on.http.retries_network = 0;
        let mut plain = on.clone();
        plain.trap_guard.enabled = false;
        let started = Instant::now();
        let (a, b) = (
            crawl_fixture(name, plain).await,
            crawl_fixture(name, on).await,
        );
        println!("{name}: {:?}", started.elapsed());
        assert_eq!(request_log(&a.site), request_log(&b.site), "{name}");
        assert_eq!(evidence(&b.file), [], "{name}");
        requests += request_log(&b.site).len();
    }
    assert!(requests > 500, "{requests}");
}

/// Zwei Bauarten, bei denen der Wächter mit seinen Standardwerten echte Seiten verliert, wie es die Spec festlegt; der Test
/// hält fest, mit welcher Einstellung sie vollständig bleiben.
// spec: CRAWL-153
#[tokio::test]
async fn many_filters_and_client_rendered_sites_need_other_thresholds() {
    // Elf Filter (je eine Namensmenge) und eine Blätterung mit 100 Seiten auf demselben Pfad.
    let next = |p: usize| format!("<h1>{p}</h1><a href=\"/schuhe?page={}\">weiter</a>", p + 1);
    let filters: String = (0..11)
        .map(|f| format!("<a href=\"/schuhe?filter{f}=1\">f</a>"))
        .collect();
    let mut shop = SimSite::new()
        .page(&start_url(), "<a href=\"/schuhe\">Schuhe</a>")
        .page(&url("/schuhe"), &format!("{filters}{}", next(0)));
    for f in 0..11 {
        shop = shop.page(
            &url(&format!("/schuhe?filter{f}=1")),
            &format!("Filter {f}"),
        );
    }
    for p in 1..=100 {
        let body = if p < 100 { next(p) } else { "Ende".into() };
        shop = shop.page(&url(&format!("/schuhe?page={p}")), &body);
    }
    // Dieselbe leere Hülle für jedes Produkt, der Inhalt entsteht erst im Browser.
    let links: String = (0..30)
        .map(|o| format!("<a href=\"/liste/teil-{o}\">Teil {o}</a>"))
        .collect();
    let mut shell = SimSite::new().page(&start_url(), &links);
    for o in 0..30 {
        let products: String = (0..10)
            .map(|p| format!("<a href=\"/produkt/{}\">Produkt</a>", o * 10 + p + 1))
            .collect();
        shell = shell.page(&url(&format!("/liste/teil-{o}")), &products);
    }
    for p in 1..=300 {
        shell = shell.page(&url(&format!("/produkt/{p}")), "<div id=\"app\"></div>");
    }
    let found = |got: &[String], prefix: &str| {
        let prefix = url(prefix);
        got.iter().filter(|u| u.starts_with(&prefix)).count()
    };
    let run = |site: &SimSite, cfg| crawl_sim(site.clone(), cfg, spider(), test_deps());

    let (_dir, _file, got) = run(&shop, guarded()).await;
    assert!(found(&got, "/schuhe?page=") < 60);
    let mut cfg = guarded();
    cfg.trap_guard.param_sets = 20;
    let (_dir, _file, got) = run(&shop, cfg).await;
    assert_eq!(found(&got, "/schuhe?page="), 100);

    let mut deep = guarded();
    deep.speed.threads = 1;
    // Die Übersichten verlinken alle Produkte, bevor das erste abgerufen ist: nichts geht verloren, der Beleg nennt es aber.
    let (_dir, file, got) = run(&shell, deep).await;
    assert_eq!(found(&got, "/produkt/"), 300);
    assert_eq!(evidence(&file)[0].signal, "content");
}

/// Browser, der jeder Adresse eigenen Inhalt gibt.
struct Browser;

impl os_engine::Renderer for Browser {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _: &'a os_render::RenderOpts,
    ) -> futures_util::future::BoxFuture<'a, Result<os_render::RenderedPage, os_render::RenderError>>
    {
        Box::pin(async move {
            let n: usize = url.rsplit('/').next().unwrap().parse().unwrap_or(0);
            let next = if n < 60 {
                format!("<a href=\"/produkt/{}\">weiter</a>", n + 1)
            } else {
                String::new()
            };
            Ok(os_render::RenderedPage {
                dom_html: format!("<html><body><h1>Produkt {n}</h1>{next}</body></html>"),
                navigation_url: Some(url.into()),
                ..Default::default()
            })
        })
    }
}

// spec: CRAWL-153, CRAWL-078
#[tokio::test]
async fn with_rendering_the_raw_source_decides() {
    let site = (1..=60).fold(
        SimSite::new().page(&start_url(), "<div id=\"app\"></div>"),
        |s, p| s.page(&url(&format!("/produkt/{p}")), "<div id=\"app\"></div>"),
    );
    let mut cfg = guarded();
    cfg.rendering.mode = os_model::RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 0.1;
    cfg.rendering.screenshots.enabled = false;
    for (content, expected) in [(true, 20), (false, 60)] {
        let mut cfg = cfg.clone();
        if !content {
            cfg.trap_guard
                .signals
                .retain(|s| *s != TrapGuardSignal::Content);
        }
        let mut deps = test_deps();
        deps.renderer = Some(Arc::new(Browser));
        let (_dir, file, got) = crawl_sim(site.clone(), cfg, spider(), deps).await;
        let products = got.iter().filter(|u| u.contains("/produkt/")).count();
        assert_eq!(products, expected);
        assert_eq!(evidence(&file).len(), usize::from(content));
    }
}

/// Durchsatz ganzer Crawls mit und ohne Fallenwächter.
// spec: CRAWL-153, CRAWL-124
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Benchmark: 20 000 Seiten in 20 000 Mustern, je dreimal mit und ohne Fallenwächter"]
async fn crawl_throughput_with_and_without_the_guard() {
    const OVERVIEWS: usize = 200;
    const PER_OVERVIEW: usize = 100;
    let overviews: String = (0..OVERVIEWS)
        .map(|o| format!("<a href=\"/uebersicht-{o}\">o</a>"))
        .collect();
    let mut site = SimSite::new().page(&start_url(), &overviews);
    for o in 0..OVERVIEWS {
        let mut links = String::new();
        for p in 0..PER_OVERVIEW {
            let path = format!("/artikel-{}/{p}?farbe=rot", o * PER_OVERVIEW + p);
            links.push_str(&format!("<a href=\"{path}\">p</a>"));
            site = site.page(&url(&path), &format!("<h1>Artikel {o} {p}</h1>"));
        }
        site = site.page(&url(&format!("/uebersicht-{o}")), &links);
    }
    for round in 1..=3 {
        for guard in [false, true] {
            let mut cfg = guarded();
            cfg.trap_guard.enabled = guard;
            cfg.speed.threads = 8;
            let started = Instant::now();
            let (_dir, _file, got) = crawl_sim(site.clone(), cfg, spider(), test_deps()).await;
            let seconds = started.elapsed().as_secs_f64();
            println!(
                "Runde {round}, Wächter {guard}: {} Seiten in {seconds:.2} s = {:.0} Seiten/s",
                got.len(),
                got.len() as f64 / seconds
            );
        }
    }
}
