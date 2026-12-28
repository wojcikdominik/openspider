//! Exporte des Pakets social: „All Social Images“ (TECH-320), „Images Missing Title Attribute“ (ONPAGE-182) und der
//! Tab-Export „Social“ gegen echte Crawls der Fixtures.

use std::path::Path;

use os_analyze::views::ViewQuery;
use os_engine::testing::{crawl_fixture_from, FixtureCrawl};
use os_export::{export_bulk, export_tab, Format};
use os_model::CrawlConfig;

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.export.utf8_bom = false;
    cfg
}

async fn social(cfg: &CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from("tech/social", "http://site.test/index.html", cfg.clone()).await
}

/// Kopfzeile und Datenzeilen einer Exportdatei.
fn read(path: &Path) -> (Vec<String>, Vec<Vec<String>>) {
    let mut reader = csv::Reader::from_path(path).unwrap();
    let row = |r: &csv::StringRecord| r.iter().map(str::to_string).collect::<Vec<_>>();
    let head = row(reader.headers().unwrap());
    let rows = reader.records().map(|r| row(&r.unwrap())).collect();
    (head, rows)
}

fn bulk(fx: &FixtureCrawl, cfg: &CrawlConfig, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let out = tempfile::tempdir().unwrap();
    let files = export_bulk(&fx.file, cfg, name, out.path(), Format::Csv).unwrap();
    assert_eq!(files.len(), 1, "{name}");
    read(&files[0].path)
}

// spec: TECH-320
#[tokio::test]
async fn all_social_images_lists_page_image_source_and_facts() {
    let cfg = config();
    let fx = social(&cfg).await;
    let (head, rows) = bulk(&fx, &cfg, "Social:All Social Images");
    assert_eq!(
        head,
        [
            "Address",
            "Image URL",
            "Source",
            "Status Code",
            "Content Type",
            "Size",
            "Dimensions (WxH)"
        ]
    );
    let of = |page: &str| -> Vec<Vec<String>> {
        rows.iter()
            .filter(|r| r[0] == format!("http://site.test/{page}.html"))
            .map(|r| r[1..].to_vec())
            .collect()
    };
    assert_eq!(
        of("img-big"),
        [[
            "http://site.test/images/big-6mb.jpg",
            "og",
            "200",
            "image/jpeg",
            "6291456",
            "1600x900"
        ]]
    );
    let sources: Vec<String> = of("full").into_iter().map(|r| r[1].clone()).collect();
    assert_eq!(sources, ["og", "twitter"]);

    // Ohne Erfassung bleibt nur die Kopfzeile.
    let mut off = cfg.clone();
    off.extraction.social = false;
    let (head_off, rows_off) = bulk(&fx, &off, "Social:All Social Images");
    assert_eq!((head_off, rows_off.len()), (head, 0));
}

// spec: TECH-320, TECH-321
#[tokio::test]
async fn the_tab_export_has_the_columns_of_the_tab_and_sizes_in_bytes() {
    let cfg = config();
    let fx = social(&cfg).await;
    let out = tempfile::tempdir().unwrap();
    let file = export_tab(
        &fx.file,
        &cfg,
        &ViewQuery::new("Social", "Open Graph Incomplete"),
        out.path(),
        Format::Csv,
    )
    .unwrap();
    let (head, rows) = read(&file.path);
    assert_eq!(
        head[..4],
        ["Address", "Indexability", "Indexability Status", "OG Title"]
    );
    let column = |name: &str| head.iter().position(|h| h == name).unwrap();
    let row = rows
        .iter()
        .find(|r| r[0].ends_with("/img-big.html"))
        .unwrap();
    assert_eq!(row[column("Social Image Size")], "6291456");
    assert_eq!(row[column("Missing OG Properties")], "title, type, url");
}

// spec: ONPAGE-182
#[tokio::test]
async fn images_missing_title_attribute_lists_the_same_instances_as_the_filter() {
    let cfg = config();
    let fx = social(&cfg).await;
    let (_, rows) = bulk(&fx, &cfg, "Images:Images Missing Title Attribute");
    assert_eq!(rows.len(), 1);
    assert!(rows[0]
        .iter()
        .any(|c| c == "http://site.test/images/crawled-1200x630.png"));
}
