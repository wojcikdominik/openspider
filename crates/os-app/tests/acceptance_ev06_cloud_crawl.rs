//! Unabhängige Abnahme EV-06, App-Kern: „Cloud Crawl“ beim Start (12-evnxt.md CLOUD-018), gegen den evnxt-Mock und eine
//! Fixture-Site.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_ev06_support;

use acceptance_ev06_support::*;
use os_model::{CrawlConfig, RobotsMode};
use os_testsite::mocks::evnxt::*;
use serde_json::{json, Value};

/// Alle sieben Einstellungen aus CLOUD-018 weichen vom Gewünschten ab.
fn plain(site: &os_testsite::TestSite) -> CrawlConfig {
    let mut c = config(site, false);
    c.sitemaps.crawl_linked = false;
    c.sitemaps.auto_discover_robots = false;
    c.robots.show_blocked_internal = false;
    c.advanced.always_follow_redirects = false;
    c.http.retries_5xx = 0;
    c
}

fn values(c: &CrawlConfig) -> (bool, bool, bool, bool, bool, bool, u32) {
    (
        c.extraction.store_html,
        c.extraction.http_headers,
        c.sitemaps.crawl_linked,
        c.sitemaps.auto_discover_robots,
        c.robots.show_blocked_internal,
        c.advanced.always_follow_redirects,
        c.http.retries_5xx,
    )
}
const PLAIN: (bool, bool, bool, bool, bool, bool, u32) =
    (false, false, false, false, false, false, 0);
const CLOUD: (bool, bool, bool, bool, bool, bool, u32) = (true, true, true, true, true, true, 2);

fn cloud(url: &str) -> Value {
    let mut v = spider(url);
    v["cloudCrawl"] = json!(true);
    v
}

async fn setup(
    cfg: impl Fn(&os_testsite::TestSite) -> CrawlConfig,
) -> (os_testsite::TestSite, Service, Home, Ui, Vec<u8>) {
    let (site, service, home) = (site().await, Service::start().await, Home::new());
    let profile = home.save_default(&cfg(&site));
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    ui.agree().await;
    (site, service, home, ui, profile)
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_choice_changes_only_this_crawl_and_never_sends_by_itself() {
    let (_site, service, home, ui, profile) = setup(plain).await;
    let (id, file) = ui.crawl(cloud(START)).await;
    assert_eq!(
        values(&embedded(&file)),
        CLOUD,
        "wirksame Werte in der Datei"
    );
    assert_eq!(manifest(&file, "html_stored").as_deref(), Some("1"));
    assert_eq!(
        manifest(&file, "response_headers_stored").as_deref(),
        Some("1")
    );
    assert_eq!(
        home.default_profile(),
        profile,
        "Standardprofil byte-gleich"
    );
    let p = ui.prepare(&id).await;
    assert!(p["notSendable"].is_null(), "danach sendbar: {p}");
    ui.time.advance(std::time::Duration::from_secs(600)).await;
    assert_eq!(service.writes(), 0, "nie von selbst");

    let (_, next) = ui.crawl(spider(START)).await;
    assert_eq!(values(&embedded(&next)), PLAIN, "der nächste Crawl");
    assert_eq!(home.default_profile(), profile);
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn after_a_restart_the_profile_applies_until_a_stored_cloud_crawl_is_opened() {
    let (_site, service, home, ui, profile) = setup(plain).await;
    let (id, _) = ui.crawl(cloud(START)).await;
    ui.quit().await;
    let ui = home.start(&service);
    let (_, next) = ui.crawl(spider(START)).await;
    assert_eq!(values(&embedded(&next)), PLAIN, "ohne geöffneten Crawl");
    // Ein geöffneter gespeicherter Crawl bringt seine Konfiguration mit, auch ein Cloud Crawl.
    ui.call("crawl.open", json!({"kind": "id", "crawlId": id}))
        .await;
    let (_, next) = ui.crawl(spider(START)).await;
    assert_eq!(values(&embedded(&next)), CLOUD, "nach dem Öffnen");
    assert_eq!(
        home.default_profile(),
        profile,
        "Standardprofil byte-gleich"
    );
    assert_eq!(service.writes(), 0);
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_preview_names_exactly_what_differs() {
    let (site, service, home, ui, _) = setup(|s| {
        let mut c = plain(s);
        c.http.retries_5xx = 5;
        c.sitemaps.crawl_linked = true;
        c.robots.mode = RobotsMode::Ignore;
        c
    })
    .await;
    let crawled = site.total_requests();
    let p = ui.call("evnxt.cloudCrawlPreview", json!({})).await;
    let mut paths: Vec<&str> = p["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap())
        .collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "advanced.always_follow_redirects",
            "extraction.http_headers",
            "extraction.store_html",
            "robots.show_blocked_internal",
            "sitemaps.auto_discover_robots",
        ],
        "fünf Wiederholungen sind mindestens zwei, Sitemaps sind schon an"
    );
    assert_eq!(p["robotsNotRespected"], true);
    assert_eq!(site.total_requests(), crawled, "die Vorschau crawlt nicht");
    let (_, file) = ui.crawl(cloud(START)).await;
    let c = embedded(&file);
    assert_eq!(c.robots.mode, RobotsMode::Ignore, "robots.mode bleibt");
    assert_eq!(c.http.retries_5xx, 5);
    assert_eq!(service.writes(), 0);
    drop(home);
}

/// Inhalt der geschlossenen Datei, sobald die App ihre Nacharbeit (Ansichts-Cache, Zusammenführen des WAL) beendet hat:
/// kein WAL mit Inhalt und eine Sekunde lang keine Änderung.
async fn resting(file: &std::path::Path) -> Vec<u8> {
    let wal = std::path::PathBuf::from(format!("{}-wal", file.display()));
    let start = std::time::Instant::now();
    let mut last = std::fs::read(file).unwrap();
    let mut since = std::time::Instant::now();
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let now = std::fs::read(file).unwrap();
        let pending = std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0);
        if now != last || pending {
            last = now;
            since = std::time::Instant::now();
        } else if since.elapsed().as_secs() >= 1 {
            return last;
        }
        assert!(start.elapsed().as_secs() < 30, "Datei kommt nicht zur Ruhe");
    }
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restarting_an_old_crawl_takes_its_configuration_and_leaves_it_alone() {
    let (site, service, home, ui, _) = setup(|s| {
        let mut c = plain(s);
        c.limits.max_depth = Some(1);
        c.user_agent.http = Some("EV06-Alt/1.0".into());
        c
    })
    .await;
    let (old, old_file) = ui.crawl(spider(START)).await;
    ui.call("crawl.clear", Value::Null).await;
    let old_bytes = resting(&old_file).await;
    // Inzwischen gilt ein anderes Standardprofil.
    let profile = home.save_default(&plain(&site));

    let before = site.total_requests();
    let p = ui
        .call("evnxt.cloudCrawlPreview", json!({ "configFromCrawl": old }))
        .await;
    assert_eq!(p["startUrl"], START);
    assert_eq!(p["changes"].as_array().unwrap().len(), 7, "{p}");
    assert_eq!(site.total_requests(), before, "vor dem Start 0 Anfragen");

    let mut args = cloud(p["startUrl"].as_str().unwrap());
    args["scope"] = p["scope"].clone();
    args["configFromCrawl"] = json!(old);
    let (new, new_file) = ui.crawl(args).await;
    assert_ne!(new, old);
    let mut expected = embedded(&old_file);
    expected.extraction.store_html = true;
    expected.extraction.http_headers = true;
    expected.sitemaps.crawl_linked = true;
    expected.sitemaps.auto_discover_robots = true;
    expected.robots.show_blocked_internal = true;
    expected.advanced.always_follow_redirects = true;
    expected.http.retries_5xx = 2;
    assert_eq!(embedded(&new_file), expected);
    assert_eq!(std::fs::read(&old_file).unwrap(), old_bytes);
    assert_eq!(home.default_profile(), profile);
    ui.call(
        "evnxt.send",
        Ui::send_args(&new, ACCOUNT_GOOD, SITE_EXAMPLE),
    )
    .await;
    assert_eq!(ui.send_ended(&new).await["state"], "sent");
    assert_eq!(service.mock.uploads().len(), 1);
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_choice_exists_only_in_spider_mode() {
    let (site, _service, _home, ui, _) = setup(plain).await;
    let before = site.total_requests();
    let e = ui
        .try_call(
            "crawl.start",
            json!({"source": {"kind": "list", "items": [START], "label": "x"}, "scope": "domain", "cloudCrawl": true}),
        )
        .await;
    assert!(e.is_err());
    assert_eq!(site.total_requests(), before);
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_file_is_recognised_by_its_stored_data() {
    let (_site, service, home, ui, _) = setup(plain).await;
    let fixture = os_testsite::fixtures_root().join("crawl-files/schema-v6-html.ospider");
    let (has_html, has_headers) = {
        // Auf einer Kopie, damit die Fixture unverändert bleibt.
        let copy = home.path().join("probe.ospider");
        std::fs::copy(&fixture, &copy).unwrap();
        let f = os_store::CrawlFile::open(&copy, os_store::OpenMode::ReadWrite).unwrap();
        let count = |view: &str| -> i64 {
            f.conn()
                .query_row(&format!("SELECT count(*) FROM {view}"), [], |r| r.get(0))
                .unwrap()
        };
        (count("q_page_html") > 0, count("q_response_headers") > 0)
    };
    let given = home.path().join("alt.ospider");
    std::fs::copy(&fixture, &given).unwrap();
    ui.operation("crawls.import", json!({ "paths": [given] }))
        .await;
    let list = ui.call("crawls.list", json!({"show": "all"})).await;
    let file = std::path::PathBuf::from(list[0]["crawl"]["file"].as_str().unwrap());
    let bytes = std::fs::read(&file).unwrap();
    let id = list[0]["crawl"]["crawlId"].as_str().unwrap().to_string();
    let p = ui.prepare(&id).await;
    let expected = match (has_html, has_headers) {
        (true, true) => Value::Null,
        (true, false) => json!("headersNotStored"),
        _ => json!("sourceNotStored"),
    };
    assert_eq!(p["notSendable"], expected, "{p}");
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "Original unverändert");
    assert_eq!(service.writes(), 0);
}
