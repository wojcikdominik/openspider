//! Paket social, Teil 1: Bilder ohne `title` (ONPAGE-182), hreflang nur auf sich selbst (TECH-090), hreflang gegen
//! `<html lang>` (TECH-091) und leere Link-Elemente (TECH-147), gegen echte Crawls der Fixtures.

use std::sync::Arc;

use os_analyze::defs::FilterDef;
use os_analyze::details::DetailReq;
use os_analyze::issues::{self, Issues};
use os_analyze::tabs::images::{self, ImageFilter};
use os_analyze::views::{
    filter_counts, query_view, state_of, ColumnSelection, ViewPage, ViewQuery,
};
use os_engine::testing::{crawl_fixture_from, crawl_fixture_with, test_deps, FixtureCrawl};
use os_model::{CrawlConfig, FilterState, IssuePriority, IssueType, StoreCrawl, UrlId, Value};
use os_store::queries::app_support::{selected_link_ids, selected_links, LinkSelection};
use os_store::queries::PageReq;

const BASE: &str = "http://site.test";

fn page(fx: &FixtureCrawl, cfg: &CrawlConfig, tab: &str, filter: &str) -> ViewPage {
    let mut q = ViewQuery::new(tab, filter);
    q.columns = ColumnSelection::All;
    q.limit = 500;
    query_view(&fx.file, cfg, &q).unwrap_or_else(|e| panic!("{tab}:{filter}: {e}"))
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Null => String::new(),
        other => panic!("{other:?}"),
    }
}

/// Letztes Pfadstück der Adressen eines Filters.
fn names(fx: &FixtureCrawl, cfg: &CrawlConfig, tab: &str, filter: &str) -> Vec<String> {
    page(fx, cfg, tab, filter)
        .rows
        .iter()
        .map(|r| text(&r[0]).rsplit('/').next().unwrap().to_string())
        .collect()
}

/// Pfade der Adressen eines Filters.
fn paths(fx: &FixtureCrawl, cfg: &CrawlConfig, tab: &str, filter: &str) -> Vec<String> {
    page(fx, cfg, tab, filter)
        .rows
        .iter()
        .map(|r| text(&r[0]).trim_start_matches(BASE).to_string())
        .collect()
}

fn cell(page: &ViewPage, address: &str, column: &str) -> String {
    let col = page.columns.iter().position(|c| c == column).unwrap();
    let row = page
        .rows
        .iter()
        .find(|r| text(&r[0]).ends_with(address))
        .unwrap_or_else(|| panic!("{address} fehlt"));
    text(&row[col])
}

fn filter(tab: &str, id: &str) -> FilterDef {
    os_analyze::tabs::all()
        .into_iter()
        .find(|t| t.id == tab)
        .unwrap()
        .filters
        .into_iter()
        .find(|f| f.id == id)
        .unwrap()
}

fn hreflang_cfg(sitemap: Option<&str>) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.spider.hreflang = StoreCrawl {
        store: true,
        crawl: true,
    };
    if let Some(s) = sitemap {
        cfg.sitemaps.urls = vec![format!("{BASE}/{s}")];
    }
    cfg
}

// spec: TECH-090
#[tokio::test]
async fn self_reference_only_needs_a_self_reference_and_no_alternate_from_any_source() {
    const FILTER: &str = "Self Reference Only";
    let cfg = hreflang_cfg(Some("sitemap-selfonly.xml"));
    let start = format!("{BASE}/selfonly/index.html");
    let fx = crawl_fixture_from("tech/hreflang", &start, cfg.clone()).await;
    let selfonly = paths(&fx, &cfg, "Hreflang", FILTER);
    // Auch der Rest der Fixture zählt: `/fr/` und `/badcode/` annotieren nur sich selbst, das PDF per Link-Header.
    let mut expected = vec![
        "/badcode/",
        "/fr/",
        "/pdf-en.pdf",
        "/selfonly/a.html",
        "/selfonly/b.html",
    ];
    assert_eq!(selfonly, expected);
    // Disjunkt zu TECH-082: `d` hat ein Alternate, aber keine Selbstreferenz.
    let noself = paths(&fx, &cfg, "Hreflang", "Missing Self Reference");
    assert!(
        noself.contains(&"/selfonly/d.html".to_string()),
        "{noself:?}"
    );
    assert!(selfonly.iter().all(|n| !noself.contains(n)));

    // Ohne die Sitemap fehlt `e` das Alternate.
    let cfg = hreflang_cfg(None);
    let fx = crawl_fixture_from("tech/hreflang", &start, cfg.clone()).await;
    expected.push("/selfonly/e.html");
    assert_eq!(paths(&fx, &cfg, "Hreflang", FILTER), expected);
    let entry = issues::entry_for("Hreflang", FILTER).unwrap();
    assert_eq!(
        (entry.issue_type, entry.priority),
        (IssueType::Warning, IssuePriority::Low)
    );
}

// spec: TECH-091
#[tokio::test]
async fn the_self_code_is_compared_with_the_html_language_by_primary_subtag() {
    const FILTER: &str = "Hreflang Language Differs From HTML Lang";
    let cfg = hreflang_cfg(None);
    let start = format!("{BASE}/lang/index.html");
    let fx = crawl_fixture_from("tech/hreflang", &start, cfg.clone()).await;
    // `/de/` und `/fr/` tragen in der Fixture `lang="en"`; `/badcode/` hat einen ungültigen Selbstcode.
    assert_eq!(
        paths(&fx, &cfg, "Hreflang", FILTER),
        ["/de/", "/fr/", "/lang/de-at.html", "/lang/english.html"]
    );
    let all = page(&fx, &cfg, "Hreflang", "All");
    for (name, lang, code) in [
        ("en-gb.html", "en-US", "en-GB"),
        ("de-at.html", "en", "de-AT"),
        ("xml-lang.html", "fr", "fr"),
        ("no-lang.html", "", "de"),
        ("english.html", "english", "en"),
        ("empty-lang.html", " ", "de"),
        ("no-self.html", "en", ""),
        ("x-default.html", "en", "x-default"),
        ("invalid-code.html", "en", "deutsch"),
        ("two-self.html", "FR_ca", "fr"),
        ("xml-lang-second.html", "de", "de"),
    ] {
        assert_eq!(cell(&all, name, "HTML Lang"), lang, "{name}");
        assert_eq!(cell(&all, name, "Hreflang Self Code"), code, "{name}");
    }
    let entry = issues::entry_for("Hreflang", FILTER).unwrap();
    assert_eq!(
        (entry.issue_type, entry.priority),
        (IssueType::Warning, IssuePriority::Medium)
    );
    // Eine Datei aus der Zeit vor der Auswertung meldet „Neu crawlen“ statt 0.
    fx.file
        .conn()
        .execute_batch("DELETE FROM url_ext WHERE key = 'link.empty_anchors'")
        .unwrap();
    assert_eq!(
        state_of(&fx.file, &cfg, "Hreflang", FILTER).unwrap(),
        FilterState::NeedsRecrawl
    );
}

// spec: TECH-147
#[tokio::test]
async fn empty_link_elements_are_counted_per_page_and_listed_in_the_outlinks() {
    const FILTER: &str = "Pages With Empty Anchor Tags";
    let cfg = CrawlConfig::default();
    let fx = crawl_fixture_from(
        "tech/links",
        &format!("{BASE}/empty-anchors.html"),
        cfg.clone(),
    )
    .await;
    assert_eq!(
        names(&fx, &cfg, "Links", FILTER),
        [
            "anchor-alt-empty.html",
            "anchor-aria.html",
            "anchor-empty.html",
            "empty-anchors-external.html",
            "empty-anchors.html"
        ]
    );
    let all = page(&fx, &cfg, "Links", "All");
    let count = |name: &str| cell(&all, name, "Empty Anchor Tags");
    assert_eq!(count("/empty-anchors.html"), "9");
    assert_eq!(count("/empty-anchors-external.html"), "1");
    assert_eq!(count("/empty-anchors-none.html"), "0");
    // TECH-135 sieht den nur externen leeren Link nicht.
    assert_eq!(
        names(&fx, &cfg, "Links", "Internal Outlinks With No Anchor Text"),
        [
            "anchor-alt-empty.html",
            "anchor-area.html",
            "anchor-aria.html",
            "anchor-empty.html",
            "empty-anchors.html"
        ]
    );
    let entry = issues::entry_for("Links", FILTER).unwrap();
    assert_eq!(
        (entry.issue_type, entry.priority),
        (IssueType::Opportunity, IssuePriority::Low)
    );

    // Untere Outlinks: „Leeres Link-Element“ zeigt genau die neun Elemente, ohne `<area>`.
    let id: i64 = fx
        .file
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE address LIKE '%/empty-anchors.html'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut selection = LinkSelection {
        url_ids: vec![UrlId(id)],
        exclude_resources: true,
        empty_anchor: true,
        ..Default::default()
    };
    let req = PageReq::new(0, 500);
    let empty = selected_links(fx.file.conn(), &selection, &req).unwrap();
    assert_eq!(empty.total, 9);
    let ids = selected_link_ids(fx.file.conn(), &selection, &req).unwrap();
    assert_eq!(ids, empty.keys);
    selection.empty_anchor = false;
    let every = selected_links(fx.file.conn(), &selection, &req).unwrap();
    assert_eq!(every.total, 14);

    fx.file
        .conn()
        .execute_batch("DELETE FROM url_ext WHERE key = 'link.empty_anchors'")
        .unwrap();
    assert_eq!(
        state_of(&fx.file, &cfg, "Links", FILTER).unwrap(),
        FilterState::NeedsRecrawl
    );
}

struct FilledByScript;
impl os_engine::Renderer for FilledByScript {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _: &'a os_engine::render_glue::RenderOpts,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        os_engine::render_glue::RenderedPage,
                        os_engine::render_glue::RenderError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            Ok(os_engine::render_glue::RenderedPage {
                dom_html: include_str!(
                    "../../../tests/fixtures/tech/links/empty-anchors-js-rendered.html"
                )
                .into(),
                navigation_url: Some(url.into()),
                ..Default::default()
            })
        })
    }
}

// spec: TECH-147
#[tokio::test]
async fn a_link_that_gets_its_text_by_script_is_empty_only_without_rendering() {
    let start = format!("{BASE}/empty-anchors-js.html");
    let cfg = CrawlConfig::default();
    let fx = crawl_fixture_from("tech/links", &start, cfg.clone()).await;
    let all = page(&fx, &cfg, "Links", "All");
    assert_eq!(
        cell(&all, "/empty-anchors-js.html", "Empty Anchor Tags"),
        "1"
    );

    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = os_model::RenderingMode::JavaScript;
    let mut deps = test_deps();
    deps.renderer = Some(Arc::new(FilledByScript));
    let fx = crawl_fixture_with("tech/links", &start, cfg.clone(), deps).await;
    let all = page(&fx, &cfg, "Links", "All");
    assert_eq!(
        cell(&all, "/empty-anchors-js.html", "Empty Anchor Tags"),
        "0"
    );
}

// spec: ONPAGE-182
#[tokio::test]
async fn images_without_a_title_are_listed_per_instance_and_the_notice_is_off_by_default() {
    const FILTER: &str = "Missing Title Attribute";
    let cfg = CrawlConfig::default();
    let fx = crawl_fixture_from("onpage-images", "/title-index.html", cfg.clone()).await;
    assert_eq!(
        names(&fx, &cfg, "Images", FILTER),
        [
            "title-empty.png",
            "title-mixed.png",
            "title-on-link.png",
            "title-spaces.png",
            "title-without.png",
        ]
    );
    // Auch die nur verlinkten bzw. nur aus `srcset` bekannten Bilder stehen im Tab.
    let all = names(&fx, &cfg, "Images", "All");
    for known in [
        "title-only-link.jpg",
        "title-only-srcset.png",
        "title-picture.png",
    ] {
        assert!(all.contains(&known.to_string()), "{known}: {all:?}");
    }

    // Instanzen: vom gemischten Bild nur die auf Seite 2.
    let params = serde_json::json!({ "title": true });
    let req = DetailReq {
        url_ids: &[],
        params: &params,
        sort: &[],
        offset: 0,
        limit: 500,
    };
    let rows = images::instance_rows(&fx.file, &cfg, &req, ImageFilter::MissingTitle).unwrap();
    let from: Vec<String> = rows
        .rows
        .iter()
        .filter(|r| text(&r[1]).ends_with("title-mixed.png"))
        .map(|r| text(&r[0]).rsplit('/').next().unwrap().to_string())
        .collect();
    assert_eq!(from, ["title-mixed-2.html"]);
    assert_eq!(rows.total, 5);

    // Image Details: Wert der Instanz, leer wenn er fehlt.
    let id: i64 = fx
        .file
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE address LIKE '%/img/title-mixed.png'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let ids = [UrlId(id)];
    let detail = images::detail_rows(
        &fx.file,
        &cfg,
        &DetailReq {
            url_ids: &ids,
            ..req
        },
    )
    .unwrap();
    assert_eq!(detail.columns.last().unwrap().0, "Title Attribute");
    let titles: Vec<String> = detail
        .rows
        .iter()
        .map(|r| text(r.last().unwrap()))
        .collect();
    assert_eq!(titles, ["Quelle: Y", ""]);

    // Ab Werk aus (UI-151): gezählt wird der Filter, eine Issue-Zeile gibt es nicht.
    let counts = filter_counts(&fx.file, &cfg).unwrap();
    let counted = counts
        .iter()
        .find(|c| c.tab == "Images" && c.filter == FILTER)
        .unwrap();
    assert_eq!(counted.count, Some(5));
    let catalog = Issues::new(&cfg);
    assert!(catalog.entry_for("Images", FILTER).is_none());
    let listed = catalog.from_counts(&counts);
    assert!(listed.iter().any(|r| r.tab == "Images"));
    assert!(listed.iter().all(|r| r.filter != FILTER));
    let entry = issues::entry_for("Images", FILTER).unwrap();
    assert!(!entry.default_enabled);
    assert_eq!(
        (entry.issue_type, entry.priority),
        (IssueType::Opportunity, IssuePriority::Low)
    );

    // Eine ältere Crawl-Datei kennt das Attribut nicht: Hinweis statt Treffer.
    assert!(!filter("Images", FILTER).requires.is_empty());
    fx.file
        .conn()
        .execute_batch("UPDATE image_instances SET title_present = NULL, title = NULL")
        .unwrap();
    assert_eq!(
        state_of(&fx.file, &cfg, "Images", FILTER).unwrap(),
        FilterState::NeedsRecrawl
    );
}
