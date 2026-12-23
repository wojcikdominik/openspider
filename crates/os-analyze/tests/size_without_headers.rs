//! `Size (bytes)` von Ressourcen (ONPAGE-012) in der Grundeinstellung: Der Wert von `Content-Length` hängt nicht davon ab, ob
//! „HTTP-Header“ gespeichert wird; `q_urls` liefert dieselben Werte. Dateien älterer Versionen ohne diese Angabe behaupten keine 0.

use std::collections::BTreeMap;

use os_analyze::views::{self, ColumnSelection, ViewQuery};
use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_model::{CrawlConfig, Value};

async fn crawl(cfg: &CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from("onpage-size", "http://site.test/", cfg.clone()).await
}

fn stored() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.http_headers = true;
    cfg
}

/// Pfad → `Size (bytes)` im Tab „Internal“.
fn tab(fx: &FixtureCrawl, cfg: &CrawlConfig) -> BTreeMap<String, Value> {
    let mut q = ViewQuery::new("Internal", "All");
    q.columns = ColumnSelection::Named(vec!["Address".into(), "Size (bytes)".into()]);
    q.limit = 100;
    let view = q_urls(fx);
    let page = views::query_view(&fx.file, cfg, &q).expect("Ansicht");
    let col = |name: &str| page.columns.iter().position(|c| c == name).unwrap();
    let (address, size) = (col("Address"), col("Size (bytes)"));
    let tab: BTreeMap<String, Value> = page
        .rows
        .iter()
        .map(|r| {
            let Value::Text(address) = &r[address] else {
                panic!("Address: {:?}", r[address]);
            };
            let path = address.trim_start_matches("http://site.test");
            (path.to_string(), r[size].clone())
        })
        .collect();
    assert_eq!(tab, view, "q_urls zeigt dieselben Werte");
    tab
}

/// Pfad → `q_urls.size_bytes` der internen URLs.
fn q_urls(fx: &FixtureCrawl) -> BTreeMap<String, Value> {
    let mut stmt = fx
        .file
        .conn()
        .prepare("SELECT address, size_bytes FROM q_urls WHERE is_internal = 1")
        .unwrap();
    let rows = stmt.query_map([], |r| {
        let address: String = r.get(0)?;
        let size: Option<i64> = r.get(1)?;
        let path = address.trim_start_matches("http://site.test").to_string();
        Ok((path, size.map_or(Value::Null, Value::Int)))
    });
    rows.unwrap().collect::<Result<_, _>>().unwrap()
}

fn count(fx: &FixtureCrawl, sql: &str) -> i64 {
    fx.file.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Übertragene Bytes: bei `/gzip.css` die komprimierte Länge.
fn transferred(fx: &FixtureCrawl, path: &str) -> i64 {
    let sql = format!("SELECT transferred_bytes FROM urls WHERE url LIKE '%{path}'");
    count(fx, &sql)
}

// spec: ONPAGE-012
#[tokio::test]
async fn resources_show_their_content_length_whether_or_not_headers_are_stored() {
    let cfg = CrawlConfig::default();
    assert!(!cfg.extraction.http_headers, "Grundeinstellung");
    let fx = crawl(&cfg).await;
    let sizes = tab(&fx, &cfg);
    assert_eq!(sizes["/style.css"], Value::Int(65));
    let compressed = transferred(&fx, "/gzip.css");
    assert!(compressed > 0 && compressed < 5000);
    assert_eq!(sizes["/gzip.css"], Value::Int(compressed));
    assert_eq!(sizes["/chunked.pdf"], Value::Int(0), "Header fehlt");
    assert_eq!(sizes["/video.mp4"], Value::Int(200_000), "abgeschnitten");
    // Es entstehen keine halben Header-Listen.
    assert_eq!(count(&fx, "SELECT COUNT(*) FROM http_headers"), 0);

    let cfg = stored();
    assert_eq!(tab(&crawl(&cfg).await, &cfg), sizes);
}

// spec: ONPAGE-012
#[tokio::test]
async fn files_of_older_versions_do_not_claim_a_size_of_zero() {
    let forget = "DELETE FROM url_ext_data \
                  WHERE key_id = (SELECT id FROM ext_keys WHERE key = 'http.content_length')";
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    fx.file.conn().execute_batch(forget).unwrap();
    let sizes = tab(&fx, &cfg);
    assert_eq!(sizes["/style.css"], Value::Int(65));
    assert_eq!(
        sizes["/gzip.css"],
        Value::Int(transferred(&fx, "/gzip.css"))
    );
    // Ob der Header fehlte, weiß eine solche Datei nicht.
    assert_eq!(sizes["/chunked.pdf"], Value::Int(36));
    assert_eq!(sizes["/video.mp4"], Value::Int(200_000));
    fx.file
        .conn()
        .execute_batch("UPDATE urls SET transferred_bytes = NULL WHERE url LIKE '%.css'")
        .unwrap();
    assert_eq!(tab(&fx, &cfg)["/style.css"], Value::Null, "unbekannt");

    // Mit gespeicherten Headern ist bekannt, dass er fehlte.
    let cfg = stored();
    let fx = crawl(&cfg).await;
    let before = tab(&fx, &cfg);
    fx.file.conn().execute_batch(forget).unwrap();
    assert_eq!(tab(&fx, &cfg), before);
    assert_eq!(before["/chunked.pdf"], Value::Int(0));
}
