//! Budget und Body-Grenze der externen Prüfungen (01 CRAWL-156 `limits.*`, Klärungen 1 bis 6 und 13 zu S4/S5) in echten
//! Crawls gegen die Fixtures `crawl-external/*`, auch über Pause und Absturz hinweg.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::Path;

use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_model::{CrawlConfig, CrawlState, EndReason};
use os_testsite::TestSite;
use support::*;

const START: &str = "http://site.test/";

fn config(f: impl FnOnce(&mut CrawlConfig)) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    f(&mut cfg);
    cfg
}

async fn crawl(name: &str, cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from(&format!("crawl-external/{name}"), START, cfg).await
}

/// Anfragen je fremdem Host, ohne robots.txt.
fn per_host(site: &TestSite) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for r in site.requests() {
        if r.host.starts_with("fremd") && r.path_and_query != "/robots.txt" {
            assert_eq!(r.method, "GET");
            *out.entry(r.host).or_default() += 1;
        }
    }
    out
}

fn total(site: &TestSite) -> usize {
    per_host(site).values().sum()
}

/// `external_urls_checked`, `external_urls_skipped`, `restricted`.
fn manifest(file: &os_store::CrawlFile) -> [String; 3] {
    let m: BTreeMap<_, _> = file.manifest().unwrap().into_iter().collect();
    [
        "external_urls_checked",
        "external_urls_skipped",
        "restricted",
    ]
    .map(|k| m[k].clone().unwrap_or_else(|| "NULL".to_string()))
}

/// Übersprungene Zeilen: im Budget abgewiesen, ohne Statuscode, in den Tabellen.
fn skipped_rows(file: &os_store::CrawlFile) -> i64 {
    scalar(
        file,
        "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'external_budget' AND state = 'discovered' \
           AND status_code IS NULL AND in_tables = 1",
    )
}

// spec: CRAWL-156, CRAWL-154
#[tokio::test]
async fn the_total_budget_limits_the_checks_of_all_hosts_together() {
    let fx = crawl("budget", config(|c| c.limits.max_external_urls = 100)).await;
    assert_eq!(total(&fx.site), 100);
    assert_eq!(manifest(&fx.file), ["100", "200", "0"]);
    assert_eq!(skipped_rows(&fx.file), 200);
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    // Die eigene Website läuft weiter, die Verweise bleiben gespeichert.
    assert_eq!(fx.site.count("site.test", "/seite"), 1);
    let links = "SELECT COUNT(*) FROM links WHERE link_type = 'Hyperlink'";
    assert_eq!(scalar(&fx.file, links), 331);

    // „Crawlen: aus“ trägt einen anderen Grund und zählt nicht als übersprungen.
    let off = crawl(
        "budget",
        config(|c| {
            c.limits.max_external_urls = 100;
            c.spider.external.crawl = false;
        }),
    )
    .await;
    assert_eq!(total(&off.site), 0);
    assert_eq!(manifest(&off.file), ["0", "0", "0"]);
    assert_eq!(skipped_rows(&off.file), 0);
}

// spec: CRAWL-156
#[tokio::test]
async fn the_host_budget_limits_each_host_with_many_threads() {
    let cfg = config(|c| {
        c.speed.threads = 10;
        c.limits.max_external_urls_per_host = 20;
    });
    let fx = crawl("budget", cfg).await;
    let hosts = per_host(&fx.site);
    assert_eq!(hosts.len(), 3);
    assert!(hosts.values().all(|n| *n == 20), "{hosts:?}");
    assert_eq!(manifest(&fx.file), ["60", "240", "0"]);
}

// spec: CRAWL-156, CRAWL-010
#[tokio::test]
async fn urls_of_the_own_host_outside_the_folder_use_the_budget_and_resources_do_not() {
    let folder = |limit: u64| {
        config(|c| {
            c.scope.subfolder_only = true;
            c.scope.crawl_outside_start_folder = true;
            c.limits.max_external_urls = limit;
        })
    };
    let run = |limit| async move {
        crawl_fixture_from(
            "crawl-external/ordner",
            "http://site.test/blog/",
            folder(limit),
        )
        .await
    };
    let shop = |fx: &FixtureCrawl| {
        fx.site
            .requests()
            .iter()
            .filter(|r| r.path_and_query.starts_with("/shop/"))
            .count()
    };
    let fx = run(4).await;
    assert_eq!(shop(&fx), 4);
    assert_eq!(manifest(&fx.file), ["4", "5", "0"]);
    assert_eq!(skipped_rows(&fx.file), 5);
    assert_eq!(fx.site.count("site.test", "/bilder/logo.png"), 1);
    assert_eq!(fx.site.count("site.test", "/blog/c"), 1);
    // Ohne Budget: neun verlinkte URLs und das Weiterleitungsziel.
    let fx = run(0).await;
    assert_eq!(shop(&fx), 10);
    assert_eq!(manifest(&fx.file), ["10", "0", "0"]);
}

// spec: CRAWL-156, CRAWL-030
#[tokio::test]
async fn an_exhausted_budget_ends_a_followed_redirect_chain() {
    for follow in [false, true] {
        let cfg = config(|c| {
            c.advanced.always_follow_redirects = follow;
            c.limits.max_external_urls = 2;
        });
        let fx = crawl("kette", cfg).await;
        assert_eq!(total(&fx.site), 2, "follow = {follow}");
        assert_eq!(fx.site.count("fremd3.test", "/c"), 0);
        assert_eq!(manifest(&fx.file), ["2", "1", "0"], "follow = {follow}");
        // Die Kette nennt ihr Ziel weiterhin.
        let target = "SELECT COUNT(*) FROM urls a JOIN urls b ON b.id = a.redirect_target_id \
                      WHERE a.url LIKE '%/b' AND b.not_crawled_reason = 'external_budget'";
        assert_eq!(scalar(&fx.file, target), 1);
    }
}

// spec: CRAWL-156, CRAWL-098
#[tokio::test]
async fn a_url_blocked_by_robots_uses_the_budget_but_is_not_checked() {
    let fx = crawl("robots", config(|c| c.limits.max_external_urls = 2)).await;
    assert_eq!(fx.site.count("fremd1.test", "/gesperrt"), 0);
    assert_eq!(fx.site.count("fremd1.test", "/frei"), 1);
    assert_eq!(fx.site.count("fremd2.test", "/x"), 0);
    assert_eq!(manifest(&fx.file), ["1", "1", "0"]);
}

/// Pausiert mitten in den externen Prüfungen und setzt fort; mit `crash` sieht die Datei dazwischen aus wie nach einem
/// Absturz (Zustand „Running“, alter Heartbeat).
async fn interrupted(crash: bool) {
    let site = TestSite::start("crawl-external/budget").await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.limits.max_external_urls = 60;
    cfg.limits.max_external_urls_per_host = 25;
    cfg.speed.max_urls_per_sec = Some(50.0);
    let fetcher = http_fetcher(&cfg, &deps());
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: START.to_string(),
        },
        file: path.clone(),
        project: "budget".to_string(),
        name: "budget".to_string(),
    };
    let handle = start_crawl(fetcher, request, deps()).await.unwrap();
    until_crawled(&handle, 5).await;
    handle.pause();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);
    let before = total(&site);
    assert!(before < 60, "{before}");
    // Der Stand der Pause: geprüft ist, was abgerufen wurde; übersprungen, was nie eingereiht wird.
    let paused = manifest(&open_ro(&path));
    assert_eq!(paused[0], before.to_string());
    assert_eq!(paused[1], "240");
    if crash {
        edit(
            &path,
            "UPDATE crawl_meta SET value = 'Running' WHERE key = 'state';
             UPDATE crawl_meta SET value = '2025-01-01T00:00:00.000Z' WHERE key = 'heartbeat_at';",
        );
    }
    let cfg = resume_config(&path, &site, |c| c.speed.max_urls_per_sec = None);
    let end = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(end.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(total(&site), 60);
    assert!(per_host(&site).values().all(|n| *n <= 25));
    assert_eq!(duplicate_requests(&site), vec![]);
    // /seite wird nach der Pause gelesen und verlinkt 30 bekannte Ziele: kein Platz wird doppelt vergeben.
    assert_eq!(manifest(&open_ro(&path)), ["60", "240", "0"]);
}

fn edit(path: &Path, text: &str) {
    let file = os_store::CrawlFile::open(path, os_store::OpenMode::ReadWrite).unwrap();
    file.conn().execute_batch(text).unwrap();
}

// spec: CRAWL-156, CRAWL-126
#[tokio::test]
async fn the_budget_continues_after_a_pause() {
    interrupted(false).await;
}

// spec: CRAWL-156, CRAWL-125
#[tokio::test]
async fn the_budget_continues_after_a_crash() {
    interrupted(true).await;
}

/// Gesendete Body-Bytes einer Anfrage; der Server verbucht sie, wenn er das Ende der Verbindung bemerkt.
async fn sent_body(site: &TestSite, path: &str) -> u64 {
    for _ in 0..3_000 {
        let sent = site
            .requests()
            .iter()
            .find(|r| r.path_and_query == path)
            .map_or(0, |r| r.sent_body_bytes);
        if sent > 0 {
            return sent;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("{path}: der Server hat die Antwort nicht beendet");
}

// spec: CRAWL-156, CRAWL-075
#[tokio::test]
async fn the_body_limit_ends_external_responses_and_leaves_internal_pages_alone() {
    let fx = crawl("body", config(|c| c.limits.external_body_kb = 64)).await;
    let row = |path: &str| -> (i64, i64, i64) {
        fx.file
            .conn()
            .query_row(
                "SELECT status_code, size_bytes, transferred_bytes FROM urls WHERE url LIKE '%' || ?1",
                [path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
    };
    // Statuscode wie immer, Größe aus Content-Length.
    let (status, size, _) = row("/gross");
    assert_eq!((status, size), (200, 10 * 1024 * 1024));
    let sent = sent_body(&fx.site, "/gross").await;
    assert!(sent < 5 * 1024 * 1024, "{sent} von 10 MB gesendet");
    // Komprimiert und mit kleiner angekündigter Länge: Die Grenze gilt für den entpackten Body und beendet den Empfang.
    let (status, _, transferred) = row("/gzip");
    assert_eq!(status, 200);
    let sent = sent_body(&fx.site, "/gzip").await;
    assert!(
        sent < 10 * 1024 && transferred < 10 * 1024,
        "{sent} {transferred}"
    );
    // Die interne Seite ist größer als die Grenze und wird ganz gelesen.
    let (status, size, _) = row("/intern");
    assert_eq!((status, size), (200, 200 * 1024));
    assert_eq!(fx.site.count("site.test", "/ziel"), 1);
    let m: BTreeMap<_, _> = fx.file.manifest().unwrap().into_iter().collect();
    assert_eq!(m["pages_truncated"].as_deref(), Some("0"));
}

/// Abrufe unter einem Pfad des eigenen Hosts.
fn under(site: &TestSite, prefix: &str) -> usize {
    site.requests()
        .iter()
        .filter(|r| r.path_and_query.starts_with(prefix))
        .count()
}

/// Startet die Fixture `crawl-external/muster` im Unterordner-Modus und pausiert nach der Startseite.
async fn paused_patterns(path: &Path, f: impl FnOnce(&mut CrawlConfig)) -> TestSite {
    let site = TestSite::start("crawl-external/muster").await.unwrap();
    let mut cfg = config_for(&site, 1);
    cfg.scope.subfolder_only = true;
    cfg.scope.crawl_outside_start_folder = true;
    cfg.speed.max_urls_per_sec = Some(20.0);
    f(&mut cfg);
    let request = CrawlRequest {
        config: cfg.clone(),
        source: CrawlSource::Spider {
            start_url: url("/blog/"),
        },
        file: path.to_path_buf(),
        project: "muster".to_string(),
        name: "muster".to_string(),
    };
    let handle = start_crawl(http_fetcher(&cfg, &deps()), request, deps())
        .await
        .unwrap();
    until_crawled(&handle, 1).await;
    handle.pause();
    assert_eq!(run_to_end(handle).await.state, CrawlState::Paused);
    site
}

// spec: CRAWL-152, CRAWL-156, CRAWL-126
#[tokio::test]
async fn checks_on_the_own_host_use_the_budget_and_no_pattern_slot() {
    let work = tempfile::tempdir().unwrap();
    // (Musterdeckel, Budget) → Abrufe unter /blog/eintrag/ und /shop/ (dort gibt es mit /shop/9 neun URLs)
    for (cap, budget, entries, checks) in [(3, 5, 3, 5), (3, 0, 3, 9), (0, 5, 6, 5)] {
        let path = crawl_file_in(&work, &format!("m-{cap}-{budget}.ospider"));
        let site = paused_patterns(&path, |c| {
            c.limits.max_urls_per_pattern = cap;
            c.limits.max_external_urls = budget;
        })
        .await;
        let cfg = resume_config(&path, &site, |c| c.speed.max_urls_per_sec = None);
        run_to_end(resume(cfg, &path, deps()).await).await;
        let name = format!("Deckel {cap}, Budget {budget}");
        assert_eq!(under(&site, "/blog/eintrag/"), entries, "{name}");
        assert_eq!(under(&site, "/shop/"), checks, "{name}");
        assert_eq!(site.count(HOST, "/blog/spaeter"), 1, "{name}");
        let file = open_ro(&path);
        let restricted = if cap == 0 { "0" } else { "1" };
        assert_eq!(
            manifest(&file),
            [
                checks.to_string(),
                (9 - checks).to_string(),
                restricted.to_string()
            ],
            "{name}"
        );
        let capped = "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'pattern_cap'";
        assert_eq!(scalar(&file, capped), 6 - entries as i64, "{name}");
        // Der einzige Beleg gehört den Seiten im Ordner.
        let foreign =
            "SELECT COUNT(*) FROM q_trap_evidence WHERE pattern NOT LIKE '%/blog/eintrag/%'";
        assert_eq!(scalar(&file, foreign), 0, "{name}");
    }
}

// spec: CRAWL-156, CRAWL-126
#[tokio::test]
async fn a_higher_budget_checks_new_urls_but_not_the_skipped_ones() {
    let work = tempfile::tempdir().unwrap();
    for raised in [0, 50] {
        let path = crawl_file_in(&work, &format!("hoeher-{raised}.ospider"));
        let site = paused_patterns(&path, |c| c.limits.max_external_urls = 5).await;
        let cfg = resume_config(&path, &site, |c| {
            c.speed.max_urls_per_sec = None;
            c.limits.max_external_urls = raised;
        });
        run_to_end(resume(cfg, &path, deps()).await).await;
        assert_eq!(under(&site, "/shop/"), 6, "Budget {raised}");
        assert_eq!(site.count(HOST, "/shop/8"), 0);
        assert_eq!(site.count(HOST, "/shop/9"), 1);
        assert_eq!(manifest(&open_ro(&path)), ["6", "3", "0"]);
    }
}

// spec: CRAWL-156, CRAWL-157, CRAWL-131
#[tokio::test]
async fn recrawling_moves_a_skipped_url_to_the_checked_ones() {
    let work = tempfile::tempdir().unwrap();
    let site = TestSite::start("crawl-external/budget").await.unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.limits.max_external_urls = 3;
    run_to_end(start(cfg.clone(), &path, deps()).await).await;
    assert_eq!(manifest(&open_ro(&path)), ["3", "297", "0"]);
    let ids = |sql: &str| -> Vec<os_model::UrlId> {
        let file = open_ro(&path);
        let mut stmt = file.conn().prepare(sql).unwrap();
        let rows = stmt
            .query_map([], |r| r.get(0).map(os_model::UrlId))
            .unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let recrawl = |ids: Vec<os_model::UrlId>| {
        let (cfg, path) = (cfg.clone(), path.clone());
        async move {
            let deps = deps();
            os_engine::recrawl_urls(http_fetcher(&cfg, &deps), &path, &ids, deps)
                .await
                .unwrap();
        }
    };
    let skipped =
        "SELECT id FROM urls WHERE not_crawled_reason = 'external_budget' ORDER BY id LIMIT 2";
    let two = ids(skipped);
    recrawl(two.clone()).await;
    assert_eq!(manifest(&open_ro(&path)), ["5", "295", "0"]);
    // Noch einmal dieselben: Sie zählen weiter einmal.
    recrawl(two.clone()).await;
    assert_eq!(manifest(&open_ro(&path)), ["5", "295", "0"]);
    // Auch das Entfernen zählt nach.
    os_engine::remove_urls(&path, &two).unwrap();
    assert_eq!(manifest(&open_ro(&path)), ["3", "295", "0"]);
}
