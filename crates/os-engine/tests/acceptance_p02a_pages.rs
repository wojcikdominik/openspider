//! Unabhängige Abnahme M4-P02a: Angaben je Seite für eigene Prompts aus der Crawl-Datei (04 INTEG-163, INTEG-162, INTEG-180).
//! Erwartungen nur aus der Spec.
use std::sync::Arc;

use futures_util::future::BoxFuture;
use os_engine::prompt_input::load;
use os_engine::testing::{crawl_fixture_with, test_deps, FixtureCrawl};
use os_engine::{EngineDeps, Renderer};
use os_model::ai::prompts::{PromptNeeds, PromptPage, UrlDetail};
use os_model::{CrawlConfig, Extractor, ExtractorMode, RenderingMode};
use os_render::{RenderError, RenderOpts, RenderedPage};

const DOM: &str = include_str!("../../../tests/fixtures/ai/render/dom.html");

struct FixedDom;
impl Renderer for FixedDom {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        Box::pin(async move {
            Ok(RenderedPage {
                dom_html: DOM.into(),
                final_url: url.into(),
                ..Default::default()
            })
        })
    }
}

fn all() -> PromptNeeds {
    PromptNeeds {
        page_text: true,
        html: true,
        extractors: vec!["Preis".into()],
    }
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.custom_extraction.extractors = vec![Extractor {
        name: "Preis".into(),
        mode: ExtractorMode::Css,
        expression: ".preis".into(),
        ..Default::default()
    }];
    cfg
}

fn read(fx: &FixtureCrawl, cfg: &CrawlConfig, needs: &PromptNeeds) -> Vec<PromptPage> {
    let ids: Vec<i64> = (1..=200).collect();
    load(&fx.dir.path().join("crawl.ospider"), cfg, needs, &ids).unwrap()
}

fn ending<'a>(pages: &'a [PromptPage], path: &str) -> &'a PromptPage {
    pages
        .iter()
        .find(|p| p.details[&UrlDetail::Address].ends_with(path))
        .unwrap_or_else(|| panic!("{path}: {pages:?}"))
}

// spec: INTEG-163
// acceptance: independent
// Page Text ohne `<nav>` und `<footer>`, HTML mit allem, alle Werte des Extraktors durch Zeilenumbruch getrennt, Felder der URL.
#[tokio::test]
async fn page_values_follow_the_content_area_and_the_extractor() {
    let cfg = config();
    let fx = crawl_fixture_with("integ-ai/site", "/", cfg.clone(), test_deps()).await;
    let pages = read(&fx, &cfg, &all());
    assert_eq!(pages.len(), 5, "fünf interne HTML-Seiten");
    let zelt = ending(&pages, "/zelt");
    let text = zelt.page_text.as_deref().unwrap();
    assert!(text.contains("Ein leichtes Zelt."), "{text}");
    assert!(
        !text.contains("NAV-TEXT") && !text.contains("FOOTER-TEXT"),
        "{text}"
    );
    let html = zelt.html.as_deref().unwrap();
    assert!(html.contains("<nav>NAV-TEXT") && html.contains("FOOTER-TEXT"));
    assert_eq!(zelt.extractions["Preis"], "199 EUR\n219 EUR");
    assert_eq!(zelt.details[&UrlDetail::Title1], "Zelt");
    assert_eq!(zelt.details[&UrlDetail::H1First], "Zelt");
    assert_eq!(ending(&pages, "/rucksack").extractions["Preis"], "");
    assert_eq!(
        ending(&pages, "/leer").page_text.as_deref().map(str::trim),
        Some("")
    );
}

// spec: INTEG-162
// spec: INTEG-190
// acceptance: independent
// Ohne „HTML speichern“ gibt es weder Seitentext noch HTML; URL-Details und Extraktion bleiben.
#[tokio::test]
async fn without_stored_html_there_is_no_text() {
    let mut cfg = config();
    cfg.extraction.store_html = false;
    let fx = crawl_fixture_with("integ-ai/site", "/", cfg.clone(), test_deps()).await;
    let pages = read(&fx, &cfg, &all());
    assert_eq!(pages.len(), 5);
    assert!(pages
        .iter()
        .all(|p| p.page_text.is_none() && p.html.is_none()));
    assert_eq!(ending(&pages, "/kocher").extractions["Preis"], "49 EUR");
}

// spec: INTEG-163
// spec: INTEG-180
// acceptance: independent
// Rendering-Modus: Text und HTML enthalten per JavaScript eingefügte Inhalte; ohne gespeichertes gerendertes HTML gibt es keinen
// Text (nicht den aus dem rohen HTML).
#[tokio::test]
async fn in_rendering_mode_the_rendered_html_counts() {
    let mut cfg = config();
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 0.1;
    cfg.rendering.screenshots.enabled = false;
    cfg.limits.max_depth = Some(0);
    for stored in [true, false] {
        cfg.extraction.store_rendered_html = stored;
        let deps = EngineDeps {
            renderer: Some(Arc::new(FixedDom)),
            ..test_deps()
        };
        let fx = crawl_fixture_with("ai/render", "/", cfg.clone(), deps).await;
        let pages = read(&fx, &cfg, &all());
        let page = ending(&pages, "/");
        if stored {
            for value in [&page.page_text, &page.html] {
                let value = value.as_deref().unwrap();
                assert!(value.contains("RENDER-TEXT"), "{value}");
                assert!(!value.contains("RAW-PLACEHOLDER"), "{value}");
            }
        } else {
            assert_eq!((&page.page_text, &page.html), (&None, &None));
        }
    }
}
