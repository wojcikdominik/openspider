//! Lesesichten für robots.txt und Sitemap-Dateien (06 OUT-277) gegen echte Crawls der Testsite
//! (`tests/fixtures/out-site-files`): vier robots.txt-Fälle, Sitemap-Index mit fehlendem Kind, Weiterleitung der Sitemap,
//! Rohwerte der Einträge. Gelesen wird nur über die `q_`-Sichten der Crawl-Datei.

use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_model::CrawlConfig;
use serde_json::{json, Value};

/// Zeilen einer Abfrage über die Sichten; `columns` sind SQL-Ausdrücke, jede Zeile kommt als JSON-Array.
fn rows(fx: &FixtureCrawl, columns: &str, from: &str) -> Value {
    let mut stmt = fx
        .file
        .conn()
        .prepare(&format!("SELECT json_array({columns}) FROM {from}"))
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(|row| serde_json::from_str::<Value>(&row.unwrap()).unwrap())
        .collect()
}

async fn crawl(host: &str, change: impl FnOnce(&mut CrawlConfig)) -> FixtureCrawl {
    let mut cfg = CrawlConfig::default();
    cfg.robots.retries = 0;
    cfg.sitemaps.crawl_linked = true;
    // Eine genaue Regel geht `*.test` vor: An Port 1 hört niemand zu, der Host ist nicht erreichbar.
    cfg.network.resolve.push("tot.test=127.0.0.1:1".into());
    change(&mut cfg);
    crawl_fixture_from("out-site-files", &format!("http://{host}/"), cfg).await
}

/// Text der robots.txt von `host` in der Fixture.
fn robots_body(host: &str) -> String {
    let path = os_testsite::fixtures_root().join("out-site-files/scenario.toml");
    let scenario = os_testsite::Scenario::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    scenario
        .routes
        .into_iter()
        .find(|r| r.path == "/robots.txt" && r.host.as_deref() == Some(host))
        .and_then(|r| r.body)
        .unwrap()
}

// spec: OUT-277
#[tokio::test]
async fn each_checked_origin_has_one_robots_row_with_its_result() {
    let fx = crawl("site.test", |_| {}).await;
    let served = robots_body("site.test");
    assert!(served.contains("Größe"), "mit Nicht-ASCII-Zeichen");
    assert_eq!(
        rows(
            &fx,
            "origin, robots_url, fetch_status, status_code, attempts, body",
            "q_robots_files ORDER BY origin"
        ),
        json!([
            [
                "http://fehlt.test",
                "http://fehlt.test/robots.txt",
                "not_found",
                404,
                1,
                null,
            ],
            [
                "http://site.test",
                "http://site.test/robots.txt",
                "ok",
                200,
                1,
                served,
            ],
            [
                "http://stoerung.test",
                "http://stoerung.test/robots.txt",
                "unreachable",
                503,
                1,
                null,
            ],
            [
                "http://tot.test",
                "http://tot.test/robots.txt",
                "unreachable",
                null,
                1,
                null,
            ],
        ])
    );
    // Zeitpunkte wie in den übrigen Sichten: ISO 8601 mit Offset.
    assert_eq!(
        rows(
            &fx,
            "COUNT(*)",
            "q_robots_files WHERE fetched_at LIKE '____-__-__T__:__:__+00:00'"
        ),
        json!([[4]])
    );
}

// spec: OUT-277
#[tokio::test]
async fn an_own_robots_txt_from_the_configuration_has_no_http_status() {
    let own = "User-agent: *\nAllow: /\n";
    let fx = crawl("umzug.test", |cfg| {
        cfg.robots
            .custom_files
            .insert("umzug.test".into(), own.into());
    })
    .await;
    assert_eq!(fx.site.count("umzug.test", "/robots.txt"), 0);
    assert_eq!(
        rows(
            &fx,
            "fetch_status, status_code, attempts, body",
            "q_robots_files"
        ),
        json!([["custom", null, 0, own]])
    );
}

// spec: OUT-277
#[tokio::test]
async fn an_index_with_two_children_has_three_rows_and_the_missing_child_its_status() {
    let fx = crawl("index.test", |_| {}).await;
    assert_eq!(
        rows(
            &fx,
            "s.sitemap_url, s.final_url, s.kind, p.sitemap_url, s.depth, s.found_via, s.status_code, \
             s.error, s.entries, s.invalid_entries, s.size_bytes > 0",
            "q_sitemaps s LEFT JOIN q_sitemaps p ON p.sitemap_id = s.parent_sitemap_id ORDER BY s.sitemap_url"
        ),
        json!([
            [
                "http://index.test/index.xml",
                "http://index.test/index.xml",
                "index",
                null,
                0,
                "robots",
                200,
                null,
                2,
                0,
                1,
            ],
            [
                "http://index.test/kind-1.xml",
                "http://index.test/kind-1.xml",
                "urlset",
                "http://index.test/index.xml",
                1,
                "robots",
                200,
                null,
                2,
                0,
                1,
            ],
            [
                "http://index.test/kind-2.xml",
                "http://index.test/kind-2.xml",
                "invalid",
                "http://index.test/index.xml",
                1,
                "robots",
                404,
                null,
                0,
                0,
                0,
            ],
        ])
    );
    // Einträge: Rohwerte wie in der Datei, `sitemap_id` verweist auf die Datei in `q_sitemaps`.
    assert_eq!(
        rows(
            &fx,
            "s.sitemap_url, e.sitemap_url, e.address, e.loc_raw, e.lastmod, e.changefreq, e.priority",
            "q_sitemap_urls e JOIN q_sitemaps s ON s.sitemap_id = e.sitemap_id ORDER BY e.address"
        ),
        json!([
            [
                "http://index.test/kind-1.xml",
                "http://index.test/kind-1.xml",
                "http://index.test/a",
                "HTTP://INDEX.test:80/a",
                "2026-12-01",
                "weekly",
                0.8,
            ],
            [
                "http://index.test/kind-1.xml",
                "http://index.test/kind-1.xml",
                "http://index.test/b",
                "http://index.test/b",
                null,
                null,
                null,
            ],
        ])
    );
}

// spec: OUT-277
#[tokio::test]
async fn a_redirected_sitemap_is_one_row_with_both_addresses() {
    let fx = crawl("umzug.test", |_| {}).await;
    assert_eq!(
        rows(
            &fx,
            "sitemap_url, final_url, kind, parent_sitemap_id, status_code, entries",
            "q_sitemaps"
        ),
        json!([[
            "http://umzug.test/sitemap.xml",
            "http://umzug.test/sitemap-1.xml",
            "urlset",
            null,
            200,
            1,
        ]])
    );
    // Kein zusätzlicher Abruf: jede Adresse der Kette genau einmal.
    for path in ["/robots.txt", "/sitemap.xml", "/sitemap-1.xml"] {
        assert_eq!(fx.site.count("umzug.test", path), 1, "{path}");
    }
}
