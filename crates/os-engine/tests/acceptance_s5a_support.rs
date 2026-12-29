// acceptance: independent
//! Gemeinsame Hilfen der Abnahmetests `acceptance_s5a_*` der Engine (per `#[path]` eingebunden, selbst ohne Tests):
//! Website mit Startordner `/blog/`, deren Prüfungen außerhalb des Ordners nie ausgewertet werden dürfen (CRAWL-010,
//! CRAWL-156).
#![allow(dead_code)]

use std::path::Path;

use os_engine::{start_crawl, CrawlHandle, CrawlRequest, CrawlSource};
use os_model::CrawlConfig;
use os_testsite::TestSite;

#[path = "lifecycle_support.rs"]
pub mod lifecycle;

use lifecycle::{deps, http_fetcher, open_ro, url};

/// Seiten je Gruppe (`/blog/N`, `/shop/N`, `/blog/spaet-N`, `ext.test/N`).
pub const N: usize = 30;

fn route(host: &str, path: &str, links: &[String]) -> String {
    let body: String = links
        .iter()
        .map(|l| format!("<a href='{l}'>x</a>"))
        .collect();
    format!(
        "[[route]]\nhost = \"{host}\"\npath = \"{path}\"\nbody = \"<!doctype html><title>Titel {path}</title>{body}\"\n\n"
    )
}

/// `/blog/` verlinkt abwechselnd `/shop/N` (außerhalb), `/blog/N` (Seite) und `ext.test/N`. `/shop/N` verlinkt eine
/// Adresse im Ordner und eine außerhalb, die nie gefunden werden dürfen; `/blog/N` verlinkt `/blog/spaet-N`.
pub async fn folder_site() -> (TestSite, tempfile::TempDir) {
    let mut toml = String::new();
    let mut start = Vec::new();
    for n in 0..N {
        start.push(format!("/shop/{n}"));
        start.push(format!("/blog/{n}"));
        start.push(format!("http://ext.test/{n}"));
        toml.push_str(&route(
            "site.test",
            &format!("/shop/{n}"),
            &[format!("/shop/nie-{n}"), format!("/blog/nie-{n}")],
        ));
        toml.push_str(&route(
            "site.test",
            &format!("/blog/{n}"),
            &[format!("/blog/spaet-{n}"), format!("/shop/{n}")],
        ));
        toml.push_str(&route("site.test", &format!("/blog/spaet-{n}"), &[]));
        toml.push_str(&route("ext.test", &format!("/{n}"), &[]));
    }
    toml.push_str(&route("site.test", "/blog/", &start));
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("scenario.toml"), toml).unwrap();
    (TestSite::start_dir(dir.path(), 0).await.unwrap(), dir)
}

pub fn folder_config(site: &TestSite, threads: u32) -> CrawlConfig {
    let mut cfg = lifecycle::config_for(site, threads);
    cfg.scope.subfolder_only = true;
    cfg
}

pub async fn start_folder(cfg: CrawlConfig, file: &Path) -> CrawlHandle {
    let deps = deps();
    let fetcher = http_fetcher(&cfg, &deps);
    start_crawl(
        fetcher,
        CrawlRequest {
            config: cfg,
            source: CrawlSource::Spider {
                start_url: url("/blog/"),
            },
            file: file.to_path_buf(),
            project: "s5a".to_string(),
            name: "s5a".to_string(),
        },
        deps,
    )
    .await
    .unwrap()
}

/// Anfragen an einen Host ohne robots.txt, sortiert.
pub fn asked(site: &TestSite, host: &str) -> Vec<String> {
    let mut v: Vec<String> = site
        .requests()
        .into_iter()
        .filter(|r| r.host == host && r.path() != "/robots.txt")
        .map(|r| r.path_and_query)
        .collect();
    v.sort();
    v
}

/// (abgerufen, Titel, gespeicherte Links) einer URL.
pub fn facts(file: &Path, address: &str) -> (bool, Option<String>, i64) {
    open_ro(file)
        .conn()
        .query_row(
            "SELECT q.crawled, q.title_1, (SELECT count(*) FROM links l WHERE l.source_id = q.url_id) \
             FROM q_urls q WHERE q.address = ?1",
            [address],
            |r| Ok((r.get::<_, i64>(0)? == 1, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or_else(|e| panic!("{address}: {e}"))
}

pub fn manifest_key(file: &Path, key: &str) -> Option<String> {
    open_ro(file)
        .conn()
        .query_row("SELECT value FROM q_manifest WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .unwrap_or_else(|e| panic!("{key}: {e}"))
}

/// Prüfungen abgerufen und nicht ausgewertet, Seiten ausgewertet, kein Link einer Prüfung in der Datei.
#[track_caller]
pub fn assert_evaluation(file: &Path) {
    for n in 0..N {
        assert_eq!(
            facts(file, &url(&format!("/shop/{n}"))),
            (true, None, 0),
            "/shop/{n} wurde ausgewertet"
        );
        for p in [format!("/blog/{n}"), format!("/blog/spaet-{n}")] {
            let (crawled, title, _) = facts(file, &url(&p));
            assert!(crawled, "{p}");
            assert_eq!(title, Some(format!("Titel {p}")));
        }
    }
    let never: i64 = open_ro(file)
        .conn()
        .query_row(
            "SELECT count(*) FROM urls WHERE url LIKE '%/nie-%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(never, 0, "Links externer Prüfungen in der Datei");
}
