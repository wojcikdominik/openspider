//! Abweisungszähler und Einschränkungen im Manifest (01 CRAWL-154) in echten Crawls gegen die Fixtures
//! `tests/fixtures/crawl-limits/*` (je Grund ein kleines Szenario): je Schlüssel mit „setzt restricted“ eine bekannte
//! Zahl, Zählung verschiedener interner URLs, externe URLs, Listenmodus, URL-Grenze, Pause und Fortsetzen, robots.txt,
//! Zielschutz und ein fortgesetzter pausierter Crawl einer älteren Version.
//!
//! Alle Hosts liegen unter `.test` und werden auf die lokale Testsite aufgelöst.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use os_engine::testing::{
    crawl_fixture_from, crawl_fixture_with, test_deps, FixtureCrawl, SimFetcher, SimSite,
};
use os_engine::{resume_crawl, start_crawl, CrawlRequest, CrawlSource};
use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, CrawlState, EndReason};
use os_store::restrictions::{self, KEYS};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use support::*;

const START: &str = "http://site.test/";

async fn crawl(scenario: &str, cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from(&format!("crawl-limits/{scenario}"), START, cfg).await
}

fn manifest_of(file: &CrawlFile) -> BTreeMap<String, Option<String>> {
    file.manifest().unwrap().into_iter().collect()
}

/// Die CRAWL-154-Schlüssel als Zahlen (`None` = NULL).
fn counters_of(file: &CrawlFile) -> BTreeMap<String, Option<i64>> {
    let m = manifest_of(file);
    KEYS.iter()
        .map(|k| {
            let v = m
                .get(*k)
                .unwrap_or_else(|| panic!("Schlüssel {k} fehlt im Manifest"));
            (
                (*k).to_string(),
                v.as_deref().map(|s| s.parse::<i64>().unwrap()),
            )
        })
        .collect()
}

/// Erwartung: die genannten Schlüssel mit ihrem Wert, alle übrigen `0`, `hosts_given_up` NULL, `restricted` wie angegeben.
fn expected(values: &[(&str, i64)], restricted: bool) -> BTreeMap<String, Option<i64>> {
    KEYS.iter()
        .map(|k| {
            let v = match *k {
                "hosts_given_up" => None,
                "restricted" => Some(i64::from(restricted)),
                _ => Some(values.iter().find(|(n, _)| n == k).map_or(0, |(_, v)| *v)),
            };
            ((*k).to_string(), v)
        })
        .collect()
}

fn assert_counters(file: &CrawlFile, values: &[(&str, i64)], restricted: bool) {
    assert_eq!(counters_of(file), expected(values, restricted));
}

fn completeness(file: &CrawlFile) -> Option<String> {
    manifest_of(file)["completeness"].clone()
}

fn sql(file: &CrawlFile, query: &str) -> i64 {
    file.conn().query_row(query, [], |r| r.get(0)).unwrap()
}

fn counter(file: &CrawlFile, key: &str) -> i64 {
    file.conn()
        .query_row(
            "SELECT COALESCE((SELECT value FROM crawl_counters WHERE key = ?1), 0)",
            [key],
            |r| r.get(0),
        )
        .unwrap()
}

/// Abweisungsgrund der Zeile zur URL (kodierte Form) und ob sie intern ist.
fn reason_of(file: &CrawlFile, url: &str) -> (Option<String>, bool) {
    file.conn()
        .query_row(
            "SELECT not_crawled_reason, is_internal FROM urls WHERE url = ?1",
            [url],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? == 1)),
        )
        .unwrap_or_else(|e| panic!("{url}: {e}"))
}

// ---------------------------------------------------------------------------------------------------
// Ohne Grenze, URL-Grenze

// spec: CRAWL-154
#[tokio::test]
async fn a_crawl_without_any_limit_has_all_counters_0_and_is_not_restricted() {
    let fx = crawl("ohne-grenzen", CrawlConfig::default()).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::QueueEmpty));
    assert_counters(&fx.file, &[], false);
    assert_eq!(completeness(&fx.file).as_deref(), Some("complete"));
    // Bis S4 (CRAWL-152/153) gibt es keine Belege des Fallenwächters: gesetzt, 0.
    assert_eq!(counters_of(&fx.file)["trap_patterns"], Some(0));
}

// spec: CRAWL-154
#[tokio::test]
async fn ending_at_the_url_limit_names_the_waiting_internal_urls() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_urls = 2;
    cfg.speed.threads = 1;
    let fx = crawl("ohne-grenzen", cfg).await;
    assert_eq!(fx.summary.end_reason, Some(EndReason::LimitReached));
    assert_eq!(completeness(&fx.file).as_deref(), Some("limited"));
    let waiting = sql(
        &fx.file,
        "SELECT COUNT(*) FROM urls WHERE is_internal = 1 AND state = 'queued'",
    );
    assert!(
        waiting > 0,
        "die Fixture lässt wartende interne URLs zurück"
    );
    assert_counters(&fx.file, &[("queue_remaining", waiting)], true);
}

// ---------------------------------------------------------------------------------------------------
// Je Grund mit „setzt restricted“

// spec: CRAWL-154
#[tokio::test]
async fn the_depth_limit_counts_one_url_linked_from_100_pages_once() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_depth = Some(1);
    let fx = crawl("tiefe", cfg).await;
    assert_eq!(
        sql(
            &fx.file,
            "SELECT COUNT(*) FROM links l JOIN urls u ON u.id = l.target_id WHERE u.url = 'http://site.test/tief'"
        ),
        100
    );
    assert_eq!(
        reason_of(&fx.file, "http://site.test/tief").0.as_deref(),
        Some("depth_limit")
    );
    assert_counters(&fx.file, &[("discarded_depth_limit", 1)], true);
    assert_eq!(completeness(&fx.file).as_deref(), Some("complete"));
}

// spec: CRAWL-154
#[tokio::test]
async fn a_url_first_beyond_the_depth_limit_and_then_fetched_over_a_shorter_path_does_not_count() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_depth = Some(2);
    cfg.speed.threads = 2;
    let fx = crawl("tiefe-kuerzer", cfg).await;
    // Erst über / → /a → /b auf Tiefe 3 gefunden und abgewiesen (das Ereignis zählt die Übersicht) …
    assert_eq!(counter(&fx.file, "skipped_depth_limit"), 1);
    // … dann über /langsam auf Tiefe 2 erreicht und abgerufen.
    assert_eq!(
        sql(
            &fx.file,
            "SELECT status_code FROM urls WHERE url = 'http://site.test/ziel'"
        ),
        200
    );
    assert_counters(&fx.file, &[], false);
}

// spec: CRAWL-154
#[tokio::test]
async fn the_folder_depth_counts_internal_urls_only() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_folder_depth = Some(1);
    let fx = crawl("ordnertiefe", cfg).await;
    assert_eq!(
        reason_of(&fx.file, "http://other.test/x/y/"),
        (Some("url_limit".to_string()), false),
        "die externe URL scheitert ebenfalls an der Grenze"
    );
    assert_eq!(counter(&fx.file, "skipped_folder_depth"), 3);
    assert_counters(&fx.file, &[("discarded_folder_depth", 2)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn the_query_parameter_limit_counts_internal_urls_only() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_query_params = Some(1);
    let fx = crawl("parameter", cfg).await;
    assert_eq!(
        reason_of(&fx.file, "http://other.test/q?a=1&b=2"),
        (Some("url_limit".to_string()), false)
    );
    assert_eq!(counter(&fx.file, "skipped_query_params"), 3);
    assert_counters(&fx.file, &[("discarded_query_params", 2)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn the_url_length_limit_counts_internal_urls_only() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_url_length = 50;
    let fx = crawl("url-laenge", cfg).await;
    let long = format!("http://other.test/lang-{}", "x".repeat(60));
    assert_eq!(
        reason_of(&fx.file, &long),
        (Some("url_limit".to_string()), false)
    );
    assert_eq!(counter(&fx.file, "skipped_url_length"), 2);
    assert_counters(&fx.file, &[("discarded_url_length", 1)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn the_redirect_limit_counts_the_target_that_was_not_followed() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_redirects = 1;
    let fx = crawl("weiterleitungen", cfg).await;
    assert_eq!(
        reason_of(&fx.file, "http://site.test/r3"),
        (Some("redirect_limit".to_string()), true)
    );
    assert_eq!(
        sql(
            &fx.file,
            "SELECT COUNT(*) FROM urls WHERE url = 'http://site.test/ziel'"
        ),
        0,
        "das Ende der Kette ist nie gefunden"
    );
    assert_counters(&fx.file, &[("discarded_redirect_limit", 1)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn the_session_guard_counts_the_protected_urls() {
    let mut cfg = CrawlConfig::default();
    cfg.auth.form = vec![os_model::config::FormLogin {
        login_url: "http://site.test/login".into(),
        profile: Some("konto".into()),
        captured_at: None,
        cookie_count: 0,
    }];
    cfg.auth.session_guard = vec![".*abmelden.*".into()];
    let secrets = os_fetch::secrets::MemorySecretStore::new();
    secrets.set(
        "form-session/konto",
        r#"{"finalUrl":"http://site.test/","cookies":[],"storage":[]}"#,
    );
    let mut deps = test_deps();
    deps.secrets = Arc::new(secrets);
    let fx = crawl_fixture_with("crawl-limits/sitzungsschutz", START, cfg, deps).await;
    assert_eq!(counter(&fx.file, "session_guard_skipped"), 2);
    assert_counters(&fx.file, &[("discarded_session_guard", 2)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn an_unreachable_robots_txt_is_a_technical_gap() {
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg.robots.retries = 0;
    let fx = crawl("robots-503", cfg).await;
    assert_eq!(
        sql(
            &fx.file,
            "SELECT COUNT(*) FROM urls WHERE url LIKE 'http://kaputt.site.test/_' AND is_internal = 1 \
              AND no_response_reason = 'blocked_by_robots_unreachable'"
        ),
        2
    );
    assert_counters(&fx.file, &[("blocked_robots_unreachable", 2)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn truncated_pages_are_counted() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_page_kb = 1;
    let fx = crawl("abgeschnitten", cfg).await;
    assert_eq!(
        sql(
            &fx.file,
            "SELECT COUNT(*) FROM urls WHERE url = 'http://site.test/hinten'"
        ),
        0,
        "der Link hinter der Schnittstelle fehlt"
    );
    assert_counters(&fx.file, &[("pages_truncated", 1)], true);
}

// spec: CRAWL-154
#[tokio::test]
async fn pages_with_capped_links_are_counted() {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_links_per_url = 3;
    let fx = crawl("linkdeckel", cfg).await;
    assert_eq!(
        sql(
            &fx.file,
            "SELECT COUNT(*) FROM urls WHERE url IN ('http://site.test/v4', 'http://site.test/v5')"
        ),
        0
    );
    assert_counters(&fx.file, &[("pages_links_capped", 1)], true);
}

// ---------------------------------------------------------------------------------------------------
// Bewusst nicht gelesen: robots.txt, Ausschluss, Zielschutz

async fn robots_crawl(show: bool) -> FixtureCrawl {
    let mut cfg = CrawlConfig::default();
    cfg.robots.show_blocked_internal = show;
    cfg.scope.exclude = vec![".*/ausgeschlossen".into()];
    crawl("robots", cfg).await
}

// spec: CRAWL-154
#[tokio::test]
async fn robots_rules_and_exclusions_keep_urls_out_without_restricting_the_crawl() {
    let shown = robots_crawl(true).await;
    assert_eq!(
        sql(
            &shown.file,
            "SELECT COUNT(*) FROM urls WHERE is_internal = 1 AND in_tables = 1 AND status = 'Blocked by Robots.txt'"
        ),
        2,
        "zwei interne Zeilen „Blocked by Robots.txt“"
    );
    assert_eq!(
        reason_of(&shown.file, "http://site.test/ausgeschlossen")
            .0
            .as_deref(),
        Some("excluded")
    );
    assert_counters(&shown.file, &[("blocked_robots", 2)], false);
    assert_eq!(completeness(&shown.file).as_deref(), Some("complete"));

    let hidden = robots_crawl(false).await;
    assert_eq!(
        sql(
            &hidden.file,
            "SELECT COUNT(*) FROM urls WHERE is_internal = 1 AND in_tables = 1 AND status = 'Blocked by Robots.txt'"
        ),
        0,
        "Anzeige aus"
    );
    assert_counters(&hidden.file, &[("blocked_robots", 2)], false);
}

// spec: CRAWL-154
#[tokio::test]
async fn urls_refused_by_the_target_protection_are_counted_without_restricting_the_crawl() {
    let site = TestSite::start("crawl-limits/zielschutz").await.unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg.robots.mode = os_model::RobotsMode::Ignore;
    let port = site.port();
    // Eine genaue Regel geht der Wildcard vor: geheim.site.test liegt auf einer zweiten Loopback-Adresse, die der Test
    // nicht als öffentlich einstuft.
    cfg.network.resolve = vec![
        format!("geheim.site.test=127.0.0.2:{port}"),
        format!("*.test={}", site.addr()),
    ];
    let deps = test_deps();
    let fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let test = TestNetwork::new();
    test.treat_as_public(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let fetcher = ProtectedFetcher::with_test_network(
        HttpFetcher::new(fetch_cfg).unwrap(),
        GuardRule::new(PrivateTargets::Block),
        test,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let handle = start_crawl(
        Arc::new(fetcher),
        CrawlRequest {
            config: cfg,
            source: CrawlSource::Spider {
                start_url: START.into(),
            },
            file: path.clone(),
            project: "s3".into(),
            name: "zielschutz".into(),
        },
        deps,
    )
    .await
    .unwrap();
    let summary = run_to_end(handle).await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    let file = open_ro(&path);
    assert_eq!(
        sql(
            &file,
            "SELECT COUNT(*) FROM urls WHERE is_internal = 1 AND no_response_reason = 'blocked_private_target'"
        ),
        2
    );
    assert_eq!(
        sql(
            &file,
            "SELECT status_code FROM urls WHERE url = 'http://site.test/offen'"
        ),
        200
    );
    assert_counters(&file, &[("blocked_private_target", 2)], false);
}

// ---------------------------------------------------------------------------------------------------
// Listenmodus

async fn list_crawl(depth: u32) -> (tempfile::TempDir, CrawlFile) {
    let site = TestSite::start("crawl-limits/liste").await.unwrap();
    let mut cfg = os_engine::list_input::list_config(CrawlConfig::default());
    cfg.limits.max_depth = Some(depth);
    cfg.speed.threads = 1;
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    let deps = deps();
    let fetcher = http_fetcher(&cfg, &deps);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("liste.ospider");
    let handle = start_crawl(
        fetcher,
        CrawlRequest {
            config: cfg,
            source: CrawlSource::List {
                items: vec!["http://site.test/l1".into(), "http://site.test/l2".into()],
                label: "liste.txt".into(),
            },
            file: path.clone(),
            project: "s3".into(),
            name: "liste".into(),
        },
        deps,
    )
    .await
    .unwrap();
    let summary = run_to_end(handle).await;
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    let file = open_ro(&path);
    (dir, file)
}

// spec: CRAWL-154
#[tokio::test]
async fn list_mode_with_the_default_depth_0_is_not_restricted() {
    let (_dir, file) = list_crawl(0).await;
    assert_eq!(
        sql(
            &file,
            "SELECT COUNT(*) FROM urls WHERE not_crawled_reason = 'list_mode_depth' AND is_internal = 1"
        ),
        2,
        "/k1 und /k2 stehen mit dem Grund des Listenmodus in der Datei"
    );
    assert_counters(&file, &[], false);

    // Mit Tiefe 1 werden die Kinder abgerufen; /e1 liegt jenseits der eingestellten Tiefe und zählt.
    let (_dir1, file) = list_crawl(1).await;
    assert_counters(&file, &[("discarded_depth_limit", 1)], true);
}

// ---------------------------------------------------------------------------------------------------
// Pause und Fortsetzen

fn depth_limited(site: &TestSite) -> CrawlConfig {
    let mut cfg = config_for(site, 1);
    // `crawl-site-100` reicht bis Tiefe 4: die Seiten auf Tiefe 4 scheitern an der Tiefe.
    cfg.limits.max_depth = Some(3);
    cfg
}

// spec: CRAWL-154
#[tokio::test]
async fn a_paused_crawl_carries_the_pause_values_and_resuming_gives_the_uninterrupted_end_values() {
    // Referenz ohne Pause.
    let ref_dir = slow_site_dir(2);
    let ref_site = start_site(ref_dir.path()).await;
    let ref_work = tempfile::tempdir().unwrap();
    let ref_path = crawl_file_in(&ref_work, "ref.ospider");
    let reference = run_to_end(start(depth_limited(&ref_site), &ref_path, deps()).await).await;
    assert_eq!(reference.end_reason, Some(EndReason::QueueEmpty));
    let reference = counters_of(&open_ro(&ref_path));
    assert!(reference["discarded_depth_limit"].unwrap() > 0);
    assert_eq!(reference["restricted"], Some(1));

    let dir = slow_site_dir(2);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let handle = start(depth_limited(&site), &path, deps()).await;
    until_crawled(&handle, 10).await;
    // Ein zweiter Leser sieht während des Laufs NULL.
    let running = counters_of(&open_ro(&path));
    assert!(running.values().all(Option::is_none), "{running:?}");
    handle.pause();
    let paused = run_to_end(handle).await;
    assert_eq!(paused.state, CrawlState::Paused);

    let file = open_ro(&path);
    let at_pause = counters_of(&file);
    let waiting = sql(
        &file,
        "SELECT COUNT(*) FROM queue q JOIN urls u ON u.id = q.url_id WHERE u.is_internal = 1",
    );
    assert!(waiting > 0);
    assert_eq!(at_pause["queue_remaining"], Some(waiting));
    assert_eq!(at_pause["restricted"], Some(1));
    assert_eq!(completeness(&file).as_deref(), Some("paused"));
    drop(file);

    let cfg = resume_config(&path, &site, |_| {});
    let resumed = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(resumed.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(counters_of(&open_ro(&path)), reference);
}

// ---------------------------------------------------------------------------------------------------
// Ältere Version

fn crawl_files() -> std::path::PathBuf {
    os_testsite::fixtures_root().join("crawl-files")
}

// spec: CRAWL-154
#[tokio::test]
async fn a_paused_crawl_of_an_older_version_gets_values_matching_the_file_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alt.ospider");
    // Ein pausierter M1-Crawl (Schema 2): 25 Seiten abgerufen, 15 interne und 2 externe URLs warten.
    std::fs::copy(crawl_files().join("schema-v2.ospider"), &path).unwrap();
    {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        assert!(counters_of(&file).values().all(Option::is_none));
    }
    let fetcher = SimFetcher::new(SimSite::new());
    let summary = resume_crawl(fetcher, path.clone(), None, test_deps())
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();
    assert_eq!(summary.state, CrawlState::Completed);
    let file = open_ro(&path);
    let formed = restrictions::compute(file.conn()).unwrap();
    let stated: BTreeMap<String, Option<String>> = manifest_of(&file)
        .into_iter()
        .filter(|(k, _)| KEYS.contains(&k.as_str()))
        .collect();
    let from_file: BTreeMap<String, Option<String>> = formed
        .entries()
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    assert_eq!(stated, from_file);
    assert_counters(&file, &[], false);
    assert_eq!(sql(&file, "SELECT COUNT(*) FROM queue"), 0);
}

// spec: CRAWL-154
#[test]
fn a_completed_file_of_an_older_version_has_all_keys_null() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alt.ospider");
    std::fs::copy(crawl_files().join("schema-v6-html.ospider"), &path).unwrap();
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    assert_eq!(file.meta().unwrap().state, CrawlState::Completed);
    assert!(counters_of(&file).values().all(Option::is_none));
}
