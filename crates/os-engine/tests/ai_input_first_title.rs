//! M4-D01b (Klärung K4-71 Punkt 4): Bei mehreren Titles bzw. mehreren Meta Descriptions (ONPAGE-098) verwendet die
//! KI-Eingabe (`os_engine::ai_input`) jeweils die erste Angabe (`Title 1`, `Meta Description 1`; 08 AI-054, AI-055) –
//! während des Crawls aus der geparsten Seite (`from_page`) und nach dem Crawl aus der Crawl-Datei (`load_pages`).
//! Fixture-Site `tests/fixtures/ai/decisions/required/site/`: `/two-titles`, `/two-descriptions`.
use os_engine::ai_input::{from_page, load_pages};
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::ai::hook::PageAiFields;
use os_model::{CrawlConfig, UrlId};
use os_parse::{parse_html, ParseConfig, ParseInput};
use url::Url;

const SITE: &str = "ai/decisions/required/site";

fn find<'a>(pages: &'a [PageAiFields], base: &str, path: &str) -> &'a PageAiFields {
    pages
        .iter()
        .find(|p| p.url == format!("{base}{path}"))
        .unwrap_or_else(|| panic!("{path} fehlt"))
}

/// Eingabefelder während des Crawls: gespeichertes HTML der Seite geparst und über `from_page` aufbereitet.
fn during_crawl(
    file: &os_store::CrawlFile,
    page: &PageAiFields,
    cfg: &CrawlConfig,
) -> PageAiFields {
    let html = os_store::queries::stored_html(file, UrlId(page.url_id))
        .unwrap()
        .expect("HTML gespeichert");
    let url = Url::parse(&page.url).unwrap();
    let pcfg = ParseConfig::from_crawl_config(cfg);
    let content_type = html
        .charset
        .as_deref()
        .map(|c| format!("text/html; charset={c}"));
    let parsed = parse_html(&ParseInput {
        status: 200,
        url: &url,
        body: &html.bytes,
        content_type: content_type.as_deref(),
        headers: &[],
        cfg: &pcfg,
    });
    let text = String::from_utf8(html.bytes.clone()).unwrap();
    from_page(page.url_id, &url, 200, true, &text, &parsed, &pcfg, false)
}

// spec: AI-054 [M4]
// „Bei mehreren Titles (ONPAGE-098) wird `Title 1` verwendet.“
#[tokio::test]
async fn ai_input_uses_title_1() {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    let fx = crawl_fixture_with(SITE, "/", cfg.clone(), test_deps()).await;
    let base = fx.site.base_url();
    let pages = load_pages(&fx.dir.path().join("crawl.ospider"), &cfg).unwrap();
    let page = find(&pages, &base, "/two-titles");
    assert_eq!(page.title.as_deref(), Some("Erster Title FIRST-TITLE"));
    let crawled = during_crawl(&fx.file, page, &cfg);
    assert_eq!(crawled.title.as_deref(), Some("Erster Title FIRST-TITLE"));
    for p in [page, &crawled] {
        assert!(!p.title.as_deref().unwrap().contains("SECOND-TITLE"));
    }
}

// spec: AI-055 [M4]
// „Bei mehreren Meta Descriptions wird `Meta Description 1` verwendet.“
#[tokio::test]
async fn ai_input_uses_meta_description_1() {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    let fx = crawl_fixture_with(SITE, "/", cfg.clone(), test_deps()).await;
    let base = fx.site.base_url();
    let pages = load_pages(&fx.dir.path().join("crawl.ospider"), &cfg).unwrap();
    let page = find(&pages, &base, "/two-descriptions");
    assert_eq!(
        page.meta_description.as_deref(),
        Some("Erste Beschreibung FIRST-DESCRIPTION")
    );
    let crawled = during_crawl(&fx.file, page, &cfg);
    assert_eq!(
        crawled.meta_description.as_deref(),
        Some("Erste Beschreibung FIRST-DESCRIPTION")
    );
}
