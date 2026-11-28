//! M4-N01 Teil 3, Auflage F1: Text des Inhaltsbereichs im Rendering-Modus aus dem gerenderten HTML (08 AI-032,
//! Beschreibung und Nachtrag K4-24 Punkt 1; Nachtrag 28.11.2026, N01 E18, ergänzt in der zweiten Runde).
//!
//! Fixture `tests/fixtures/ai/render`: Der Inhaltsbereich der Startseite entsteht erst per JavaScript (abgerufen nur
//! `RAW-PLACEHOLDER`, gerendert `RENDER-TEXT`); der Test-Renderer liefert das gerenderte DOM aus `dom.html`.
//!
//! Die Engine übergibt der KI-Warteschlange je Seite die Eingabefelder (`PageAiFields`); aus genau diesen Feldern
//! entstehen in `os_ai::run` die gespeicherten KI-Eingaben (`queue::stored_inputs`) und die gesendete Eingabe
//! (`items::run_item`). Die aufzeichnende Warteschlange steht hier an der Stelle von `os_ai::run` (die Engine kennt nur
//! `os_model::ai::hook`).
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_engine::ai_input::load_pages;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_engine::{EngineDeps, Renderer};
use os_model::ai::hook::{
    AiQueue, AiQueueDone, AiQueueEnd, AiQueueSession, AiQueueStart, InputSource, PageAiFields,
};
use os_model::{CrawlConfig, CrawlState, RenderingMode};
use os_render::{RenderError, RenderOpts, RenderedPage};

const DOM: &str = include_str!("../../../tests/fixtures/ai/render/dom.html");
const SCENARIO: &str = "ai/render";
const RENDERED: &str = "RENDER-TEXT";
const RAW: &str = "RAW-PLACEHOLDER";

/// Test-Renderer: liefert das gerenderte DOM der Fixture und zählt die Aufrufe.
#[derive(Default)]
struct DomRenderer {
    calls: Mutex<usize>,
}

impl Renderer for DomRenderer {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _opts: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        Box::pin(async move {
            *self.calls.lock().unwrap() += 1;
            Ok(RenderedPage {
                dom_html: DOM.into(),
                final_url: url.into(),
                ..Default::default()
            })
        })
    }
}

/// Aufzeichnende KI-Warteschlange.
#[derive(Default)]
struct Rec {
    pages: Mutex<Vec<PageAiFields>>,
}

struct Queue(Arc<Rec>);
struct Session(Arc<Rec>);

impl AiQueue for Queue {
    fn begin(&self, _start: AiQueueStart) -> Option<Arc<dyn AiQueueSession>> {
        Some(Arc::new(Session(self.0.clone())))
    }
}

impl AiQueueSession for Session {
    fn page(&self, page: PageAiFields) {
        self.0.pages.lock().unwrap().push(page);
    }
    fn end(&self, _end: AiQueueEnd) -> AiQueueDone {
        Box::pin(std::future::ready(()))
    }
}

fn render_cfg() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 0.1;
    cfg.rendering.screenshots.enabled = false;
    cfg.limits.max_depth = Some(0);
    cfg
}

fn plain_cfg() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_depth = Some(0);
    cfg
}

fn deps(renderer: Option<Arc<DomRenderer>>, rec: Option<&Arc<Rec>>) -> EngineDeps {
    let mut deps = test_deps();
    if let Some(r) = renderer {
        deps.renderer = Some(r);
    }
    if let Some(rec) = rec {
        deps.ai_queue = Some(Arc::new(Queue(rec.clone())));
    }
    deps
}

fn start_page(pages: &[PageAiFields], base: &str) -> PageAiFields {
    let want = format!("{base}/");
    pages
        .iter()
        .find(|p| p.url == want)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "keine Eingabefelder für {want}: {:?}",
                pages.iter().map(|p| &p.url).collect::<Vec<_>>()
            )
        })
}

fn text(page: &PageAiFields) -> &str {
    page.page_text.as_deref().unwrap_or_default()
}

// spec: AI-032 [M4]
// Crawl im Rendering-Modus → die Eingabefelder der Seite (Quelle der gespeicherten und der gesendeten KI-Eingaben)
// tragen den Text des gerenderten Inhaltsbereichs; derselbe Crawl ohne Rendering-Modus → unverändert der Text aus dem
// abgerufenen HTML.
#[tokio::test]
async fn page_text_comes_from_the_rendered_dom_in_rendering_mode() {
    let rec = Arc::new(Rec::default());
    let renderer = Arc::new(DomRenderer::default());
    let fx = crawl_fixture_with(
        SCENARIO,
        "/",
        render_cfg(),
        deps(Some(renderer.clone()), Some(&rec)),
    )
    .await;
    assert_eq!(fx.summary.state, CrawlState::Completed);
    assert_eq!(
        *renderer.calls.lock().unwrap(),
        1,
        "die Seite wurde gerendert"
    );
    let page = start_page(&rec.pages.lock().unwrap(), &fx.site.base_url());
    assert_eq!(page.source, InputSource::Parsed);
    assert!(
        text(&page).contains(RENDERED),
        "gerenderter Text erwartet: {:?}",
        page.page_text
    );
    assert!(
        !text(&page).contains(RAW),
        "kein Platzhalter aus dem abgerufenen HTML"
    );
    assert_eq!(page.h2, ["Gerendert"], "Felder aus dem gerenderten DOM");

    // Ohne Rendering-Modus: Text aus dem abgerufenen HTML wie bisher.
    let rec = Arc::new(Rec::default());
    let fx = crawl_fixture_with(SCENARIO, "/", plain_cfg(), deps(None, Some(&rec))).await;
    assert_eq!(fx.summary.state, CrawlState::Completed);
    let page = start_page(&rec.pages.lock().unwrap(), &fx.site.base_url());
    assert!(
        text(&page).contains(RAW),
        "Text aus dem abgerufenen HTML erwartet: {:?}",
        page.page_text
    );
    assert!(!text(&page).contains(RENDERED));
    assert!(page.h2.is_empty());
}

// spec: AI-032 [M4]
// Crawl im Rendering-Modus mit gespeichertem gerendertem DOM (OUT-045) und gespeichertem HTML, ohne gespeicherte
// KI-Eingaben → die Ableitung für einen KI-Lauf nach dem Crawl nimmt das gerenderte DOM (gerenderter Text), ohne
// Seitenabruf. Fehlt das gerenderte DOM, wird aus `page_html` abgeleitet; ohne Rendering-Modus gilt `page_html`
// unverändert.
#[tokio::test]
async fn derivation_after_the_crawl_prefers_the_stored_rendered_dom() {
    let mut cfg = render_cfg();
    cfg.extraction.store_html = true;
    cfg.extraction.store_rendered_html = true;
    let renderer = Arc::new(DomRenderer::default());
    let fx = crawl_fixture_with(SCENARIO, "/", cfg.clone(), deps(Some(renderer), None)).await;
    assert_eq!(fx.summary.state, CrawlState::Completed);
    let base = fx.site.base_url();
    let path = fx.dir.path().join("crawl.ospider");
    assert_eq!(
        os_store::ai::inputs::size(fx.file.conn()).unwrap().entries,
        0,
        "keine gespeicherten KI-Eingaben"
    );
    let requests = fx.site.requests().len();
    let page = start_page(&load_pages(&path, &cfg).unwrap(), &base);
    assert_eq!(page.source, InputSource::Derived);
    assert!(
        text(&page).contains(RENDERED),
        "aus dem gerenderten DOM abgeleitet: {:?}",
        page.page_text
    );
    assert!(!text(&page).contains(RAW));
    assert_eq!(fx.site.requests().len(), requests, "kein Seitenabruf");

    // Dieselbe Datei ohne Rendering-Modus gelesen → `page_html` wie bisher.
    let page = start_page(&load_pages(&path, &plain_cfg()).unwrap(), &base);
    assert_eq!(page.source, InputSource::Derived);
    assert!(text(&page).contains(RAW), "{:?}", page.page_text);
    assert!(!text(&page).contains(RENDERED));

    // Rendering-Modus ohne gespeichertes gerendertes DOM → Ableitung aus `page_html`.
    let mut cfg = render_cfg();
    cfg.extraction.store_html = true;
    cfg.extraction.store_rendered_html = false;
    let renderer = Arc::new(DomRenderer::default());
    let fx = crawl_fixture_with(SCENARIO, "/", cfg.clone(), deps(Some(renderer), None)).await;
    let page = start_page(
        &load_pages(&fx.dir.path().join("crawl.ospider"), &cfg).unwrap(),
        &fx.site.base_url(),
    );
    assert_eq!(page.source, InputSource::Derived);
    assert!(text(&page).contains(RAW), "{:?}", page.page_text);
}
