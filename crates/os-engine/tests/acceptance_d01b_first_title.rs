//! Unabhängige Abnahme M4-D01b (os-engine): „Bei mehreren Titles (ONPAGE-098) wird `Title 1` verwendet“ (08 AI-054) und
//! „Bei mehreren Meta Descriptions wird `Meta Description 1` verwendet“ (08 AI-055) – Klärung K4-71 Punkt 4 – über die
//! KI-Eingabe der Engine, während des Crawls (Seitenfelder an die KI-Warteschlange) und nach dem Crawl (`load_pages`).
//! `Title 1` ist das erste Vorkommen in Dokumentreihenfolge (02 „die ersten zwei Vorkommen in Dokumentreihenfolge als
//! eigene Spalten (`Title 1`, `Title 2` …)“), auch wenn es leer ist.
//!
//! Fixture-Site `tests/fixtures/ai/d01b-acceptance/site/` (Host `ai.test`). Die Warteschlange hier ist eine
//! aufzeichnende Testhilfe an der Stelle von `os_ai::run` (Technik wie in den Engine-Tests der KI-Warteschlange).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::sync::{Arc, Mutex};

use os_engine::ai_input::load_pages;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::ai::hook::{
    AiQueue, AiQueueDone, AiQueueEnd, AiQueueSession, AiQueueStart, PageAiFields,
};
use os_model::CrawlConfig;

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

fn find<'a>(pages: &'a [PageAiFields], path: &str) -> &'a PageAiFields {
    let url = format!("http://ai.test{path}");
    pages.iter().find(|p| p.url == url).unwrap_or_else(|| {
        panic!(
            "keine Seitenfelder für {path}: {:?}",
            pages.iter().map(|p| &p.url).collect::<Vec<_>>()
        )
    })
}

fn blank(v: &Option<String>) -> bool {
    v.as_deref().is_none_or(|s| s.trim().is_empty())
}

fn check(pages: &[PageAiFields], when: &str) {
    let two = find(pages, "/two-titles");
    assert_eq!(
        two.title.as_deref(),
        Some("Erster Titel D01b"),
        "{when}: Title 1"
    );
    let two = find(pages, "/two-descriptions");
    assert_eq!(
        two.meta_description.as_deref(),
        Some("Erste Beschreibung D01b"),
        "{when}: Meta Description 1"
    );
    // Erstes Vorkommen leer → Title 1 bzw. Meta Description 1 leer, nicht das zweite Vorkommen.
    let e = find(pages, "/empty-first-title");
    assert!(blank(&e.title), "{when}: Title 1 leer, ist {:?}", e.title);
    let e = find(pages, "/empty-first-description");
    assert!(
        blank(&e.meta_description),
        "{when}: Meta Description 1 leer, ist {:?}",
        e.meta_description
    );
    // Nur Leerraum bzw. fehlend → leer.
    for p in ["/blank-title", "/no-title", "/nothing"] {
        assert!(blank(&find(pages, p).title), "{when} {p}");
    }
    for p in [
        "/blank-description",
        "/no-description",
        "/title-only",
        "/nothing",
    ] {
        assert!(blank(&find(pages, p).meta_description), "{when} {p}");
    }
    assert_eq!(
        find(pages, "/").title.as_deref(),
        Some("D01b Abnahme Start"),
        "{when}"
    );
}

// spec: AI-054 [M4]
// spec: AI-055 [M4]
// acceptance: independent
// K4-71 Punkt 4: KI-Eingabe während des Crawls (Seitenfelder an die KI-Warteschlange) und nach dem Crawl
// (`load_pages`, Lauf nach dem Crawl) nutzt bei mehreren Titles bzw. Meta Descriptions das erste Vorkommen.
#[tokio::test]
async fn ai_input_uses_title_1_and_meta_description_1() {
    let rec = Arc::new(Rec::default());
    let mut deps = test_deps();
    deps.ai_queue = Some(Arc::new(Queue(rec.clone())));
    let cfg = CrawlConfig::default();
    let fx = crawl_fixture_with(
        "ai/d01b-acceptance/site",
        "http://ai.test/",
        cfg.clone(),
        deps,
    )
    .await;
    let during = rec.pages.lock().unwrap().clone();
    assert_eq!(
        during.len(),
        11,
        "11 Seiten: {:?}",
        during.iter().map(|p| &p.url).collect::<Vec<_>>()
    );
    check(&during, "während des Crawls");

    let after = load_pages(&fx.dir.path().join("crawl.ospider"), &cfg).unwrap();
    assert_eq!(after.len(), 11);
    check(&after, "nach dem Crawl");
}
