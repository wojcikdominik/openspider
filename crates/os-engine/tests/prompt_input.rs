//! Seitenangaben für eigene Prompts aus der Crawl-Datei (04 INTEG-163, INTEG-162): Fixture-Site `integ-ai/site`.
use std::sync::Arc;

use futures_util::future::BoxFuture;
use os_engine::prompt_input::load;
use os_engine::testing::{crawl_fixture_with, test_deps, FixtureCrawl};
use os_engine::Renderer;
use os_model::ai::prompts::{PromptNeeds, PromptPage, UrlDetail};
use os_model::{CrawlConfig, ExtractorMode, RenderingMode};
use os_render::{RenderError, RenderOpts, RenderedPage};
use os_store::ai::prompt_results::page_ids;

const SITE: &str = "integ-ai/site";

fn cfg(store_html: bool) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = store_html;
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Preis".into(),
        mode: ExtractorMode::Css,
        expression: ".preis".into(),
        output: os_model::ExtractorOutput::Text,
        ..Default::default()
    });
    cfg
}

fn pages(fx: &FixtureCrawl, cfg: &CrawlConfig) -> Vec<PromptPage> {
    let needs = PromptNeeds {
        page_text: true,
        html: true,
        extractors: vec!["Preis".into()],
    };
    let ids = page_ids(fx.file.conn()).unwrap();
    load(&fx.dir.path().join("crawl.ospider"), cfg, &needs, &ids).unwrap()
}

fn titled<'a>(pages: &'a [PromptPage], title: &str) -> &'a PromptPage {
    pages
        .iter()
        .find(|p| {
            p.details
                .get(&UrlDetail::Title1)
                .is_some_and(|t| t == title)
        })
        .unwrap_or_else(|| panic!("{title} fehlt"))
}

// spec: INTEG-163
// spec: INTEG-173
#[tokio::test]
async fn page_text_leaves_out_navigation_and_footer_and_extractions_keep_all_values() {
    let cfg = cfg(true);
    let fx = crawl_fixture_with(SITE, "/", cfg.clone(), test_deps()).await;
    let pages = pages(&fx, &cfg);
    assert_eq!(pages.len(), 5);
    let zelt = titled(&pages, "Zelt");
    let text = zelt.page_text.as_deref().unwrap();
    assert!(text.contains("Ein leichtes Zelt."), "{text}");
    assert!(!text.contains("NAV-TEXT") && !text.contains("FOOTER-TEXT"));
    assert!(zelt.html.as_deref().unwrap().contains("FOOTER-TEXT"));
    assert_eq!(zelt.extractions["Preis"], "199 EUR\n219 EUR");
    assert_eq!(titled(&pages, "Rucksack").extractions["Preis"], "");
    let empty = titled(&pages, "Leer").page_text.as_deref();
    assert_eq!(empty.map(str::trim), Some(""));
    assert_eq!(zelt.details[&UrlDetail::H1First], "Zelt");
}

// spec: INTEG-162
// Ohne „HTML speichern“ fehlen Seitentext und HTML, auch wenn die KI-Eingaben aus 08 AI-032 vorliegen.
#[tokio::test]
async fn without_stored_html_text_and_source_are_unavailable() {
    let cfg = cfg(false);
    let fx = crawl_fixture_with(SITE, "/", cfg.clone(), test_deps()).await;
    for page in pages(&fx, &cfg) {
        assert_eq!((page.page_text, page.html), (None, None));
    }
}

struct Dom;

impl Renderer for Dom {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        Box::pin(async move {
            Ok(RenderedPage {
                dom_html:
                    "<html><head><title>JS</title></head><body><main>PER-JS</main></body></html>"
                        .into(),
                final_url: url.into(),
                ..Default::default()
            })
        })
    }
}

// spec: INTEG-163
#[tokio::test]
async fn rendering_mode_uses_the_rendered_html_only() {
    let mut cfg = cfg(true);
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 0.1;
    cfg.rendering.screenshots.enabled = false;
    cfg.limits.max_depth = Some(0);
    for stored in [true, false] {
        cfg.extraction.store_rendered_html = stored;
        let mut deps = test_deps();
        deps.renderer = Some(Arc::new(Dom));
        let fx = crawl_fixture_with(SITE, "/", cfg.clone(), deps).await;
        let page = pages(&fx, &cfg).remove(0);
        assert_eq!(page.html.is_some(), stored);
        assert_eq!(page.page_text.is_some(), stored);
        if stored {
            assert!(page.html.unwrap().contains("PER-JS"));
        }
    }
}
