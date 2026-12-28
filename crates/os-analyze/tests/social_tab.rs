//! Tab „Social“ (TECH-320 bis TECH-323) gegen echte Crawls der Fixture `tech/social`.

use std::collections::BTreeSet;

use os_analyze::issues;
use os_analyze::tabs::social;
use os_analyze::views::{query_view, state_of, ColumnSelection, ViewPage, ViewQuery};
use os_engine::testing::{
    crawl_dir_with, crawl_fixture_from, crawl_fixture_with, fixture_browser, test_deps,
    FixtureCrawl,
};
use os_model::{
    CrawlConfig, FilterState, IssuePriority, IssueType, RenderingMode, StoreCrawl, Value,
};

const START: &str = "http://site.test/index.html";
const IMAGE_FILTERS: [&str; 5] = [
    "Social Image Not 200",
    "Social Image Unsupported Format",
    "Social Image Below Minimum Size",
    "Social Image Below Recommended Size",
    "Social Image Over 5 MB",
];

async fn crawl(cfg: &CrawlConfig) -> FixtureCrawl {
    crawl_fixture_from("tech/social", START, cfg.clone()).await
}

fn page(fx: &FixtureCrawl, cfg: &CrawlConfig, filter: &str) -> ViewPage {
    let mut q = ViewQuery::new("Social", filter);
    q.columns = ColumnSelection::All;
    q.limit = 500;
    query_view(&fx.file, cfg, &q).unwrap_or_else(|e| panic!("{filter}: {e}"))
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Null => String::new(),
        other => panic!("{other:?}"),
    }
}

/// Dateinamen (ohne Endung) eines Filters, die mit `prefix` beginnen.
fn names(fx: &FixtureCrawl, cfg: &CrawlConfig, filter: &str, prefix: &str) -> BTreeSet<String> {
    page(fx, cfg, filter)
        .rows
        .iter()
        .map(|r| {
            let url = text(&r[0]);
            let file = url.rsplit('/').next().unwrap();
            file.trim_end_matches(".html").to_string()
        })
        .filter(|n| n.starts_with(prefix))
        .collect()
}

fn set<const N: usize>(items: [&str; N]) -> BTreeSet<String> {
    items.into_iter().map(String::from).collect()
}

/// Zellen einer Seite in der Reihenfolge von `columns`.
fn cells<const N: usize>(view: &ViewPage, name: &str, columns: [&str; N]) -> [String; N] {
    let row = view
        .rows
        .iter()
        .find(|r| text(&r[0]).ends_with(&format!("/{name}.html")))
        .unwrap_or_else(|| panic!("{name} fehlt"));
    columns.map(|c| {
        let i = view.columns.iter().position(|k| k == c).expect(c);
        text(&row[i])
    })
}

fn total(fx: &FixtureCrawl, cfg: &CrawlConfig, tab: &str) -> u64 {
    query_view(&fx.file, cfg, &ViewQuery::new(tab, "All"))
        .unwrap()
        .total
}

// spec: TECH-320
#[tokio::test]
async fn columns_show_the_first_values_decoded_trimmed_and_resolved() {
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    let all = page(&fx, &cfg, "All");
    assert_eq!(
        all.columns,
        [
            "Address",
            "Indexability",
            "Indexability Status",
            "OG Title",
            "OG Description",
            "OG Type",
            "OG URL",
            "OG Image",
            "OG Image Width",
            "OG Image Height",
            "OG Site Name",
            "OG Locale",
            "Twitter Card",
            "Twitter Title",
            "Twitter Description",
            "Twitter Image",
            "Twitter Site",
            "Social Image Status Code",
            "Social Image Content Type",
            "Social Image Size",
            "Social Image Dimensions (WxH)",
            "Missing OG Properties",
            "Missing Card Properties",
        ]
    );
    let ok = "http://site.test/images/ok-1200x630.png";
    let row = all
        .rows
        .iter()
        .find(|r| text(&r[0]).ends_with("/full.html"))
        .unwrap();
    let full: Vec<String> = row.iter().map(text).collect();
    let size =
        std::fs::metadata(os_testsite::fixtures_root().join("tech/social/images/ok-1200x630.png"))
            .unwrap()
            .len()
            .to_string();
    assert_eq!(
        full,
        [
            "http://site.test/full.html",
            "Indexable",
            "",
            "Tisch & Stuhl",
            "Beschreibung",
            "website",
            "http://site.test/full.html",
            ok,
            "1200",
            "630",
            "Beispiel",
            "de_DE",
            "summary_large_image",
            "Kartentitel",
            "Kartentext",
            "http://site.test/images/square-300x300.png",
            "@beispiel",
            "200",
            "image/png",
            &size,
            "1200x630",
            "",
            "",
        ]
    );
    // `property` und `name` gelten für beide Präfixe; Attributnamen in Großschreibung; leere Werte fehlen.
    assert_eq!(
        cells(
            &all,
            "name-attr",
            ["OG Title", "OG Type", "OG Locale", "Twitter Card"]
        ),
        ["A", "article", "", "summary"]
    );
    // Der erste Wert gilt; Breite und Höhe gehören zum Bild davor (nicht zum zweiten Bild).
    assert_eq!(
        cells(
            &all,
            "multiple",
            ["OG Title", "OG Image", "OG Image Width", "OG Image Height"]
        ),
        ["Erster", ok, "800", ""]
    );
    assert_eq!(
        cells(&all, "relative", ["OG URL", "OG Image"]),
        ["http://site.test/relative.html", ok]
    );
    assert_eq!(
        cells(&all, "body-meta", ["OG Title", "Twitter Card"]),
        ["", ""]
    );
    // TECH-182 bleibt unverändert: `og:`-Angaben stehen nicht in den strukturierten Daten.
    let items: i64 = fx
        .file
        .conn()
        .query_row("SELECT COUNT(*) FROM sd_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(items, 0);
    // Population: nur interne HTML-Seiten mit Status 200.
    assert_eq!(
        all.total,
        total(&fx, &cfg, "Page Titles"),
        "alle HTML-Seiten mit 200"
    );
}

// spec: TECH-320
#[tokio::test]
async fn without_capture_the_tab_is_empty_and_names_the_setting() {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.social = false;
    let fx = crawl(&cfg).await;
    for filter in ["All", "Open Graph Missing", "Social Image Not 200"] {
        assert_eq!(page(&fx, &cfg, filter).total, 0, "{filter}");
        assert_eq!(
            state_of(&fx.file, &cfg, "Social", filter).unwrap(),
            FilterState::NeedsConfig("extraction.social".into()),
            "{filter}"
        );
    }
    let tags: i64 = fx
        .file
        .conn()
        .query_row("SELECT COUNT(*) FROM social_tags", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tags, 0);
    assert_eq!(fx.site.count("cdn.social.test", "/share-1200x630.png"), 0);
    // Nachträglich eingeschaltet: Die Datei enthält nichts, das braucht einen neuen Crawl.
    assert_eq!(
        state_of(
            &fx.file,
            &CrawlConfig::default(),
            "Social",
            "Open Graph Missing"
        )
        .unwrap(),
        FilterState::NeedsRecrawl
    );
}

// spec: TECH-320
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_rendering_reads_the_rendered_head() {
    let browser = fixture_browser(60_000).await;
    let mut deps = test_deps();
    deps.renderer = Some(browser.clone());
    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 1.0;
    cfg.rendering.page_timeout_s = 60;
    cfg.rendering.screenshots.enabled = false;
    let fx = crawl_fixture_with(
        "tech/social",
        "http://site.test/rendered.html",
        cfg.clone(),
        deps,
    )
    .await;
    assert_eq!(
        cells(
            &page(&fx, &cfg, "All"),
            "rendered",
            ["OG Title", "OG Type", "Missing OG Properties"]
        ),
        ["Aus dem Skript", "website", "image, url"]
    );
    browser.close().await;
}

// spec: TECH-321
#[tokio::test]
async fn open_graph_filters_separate_missing_incomplete_and_relative() {
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    let og = |filter: &str| names(&fx, &cfg, filter, "og-");
    assert_eq!(og("Open Graph Missing"), set(["og-none"]));
    assert_eq!(og("Open Graph Incomplete"), set(["og-partial"]));
    assert_eq!(
        og("Open Graph Relative URL"),
        set(["og-protocol-relative", "og-relative"])
    );
    let all = page(&fx, &cfg, "All");
    for (name, missing) in [
        ("og-partial", "type, url"),
        ("og-full", ""),
        ("og-none", "title, type, image, url"),
    ] {
        assert_eq!(cells(&all, name, ["Missing OG Properties"]), [missing]);
    }
    assert_eq!(
        cells(&all, "og-protocol-relative", ["OG Image"]),
        ["http://cdn.social.test/share-1200x630.png"]
    );
}

// spec: TECH-322
#[tokio::test]
async fn card_filters_use_the_effective_values() {
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    let card = |filter: &str| names(&fx, &cfg, filter, "card-");
    assert_eq!(card("Twitter Card Missing"), set(["card-missing"]));
    assert_eq!(card("Twitter Card Invalid Type"), set(["card-invalid"]));
    assert_eq!(
        card("Twitter Card Incomplete"),
        set([
            "card-app-incomplete",
            "card-large-no-image",
            "card-player-incomplete",
            "card-summary-incomplete"
        ])
    );
    let all = page(&fx, &cfg, "All");
    for (name, missing) in [
        ("card-summary", ""),
        ("card-summary-incomplete", "title"),
        ("card-large-fallback", ""),
        ("card-large-no-image", "image"),
        ("card-player", ""),
        (
            "card-player-incomplete",
            "title, player:width, player:height",
        ),
        ("card-app", ""),
        ("card-app-incomplete", "app:id"),
        ("card-invalid", ""),
        ("card-missing", ""),
    ] {
        assert_eq!(
            cells(&all, name, ["Missing Card Properties"]),
            [missing],
            "{name}"
        );
    }
}

// spec: TECH-323
#[tokio::test]
async fn image_filters_follow_status_format_dimensions_and_size() {
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    let img = |filter: &str| names(&fx, &cfg, filter, "img-");
    assert_eq!(img(IMAGE_FILTERS[0]), set(["img-missing", "img-private"]));
    assert_eq!(img(IMAGE_FILTERS[1]), set(["img-svg"]));
    // `big-chunked.jpg` ist ein 1x1-PNG mit 6 MiB.
    assert_eq!(
        img(IMAGE_FILTERS[2]),
        set(["img-big-chunked", "img-declared", "img-tiny"])
    );
    assert_eq!(
        img(IMAGE_FILTERS[3]),
        set(["img-small", "img-square-large"])
    );
    assert_eq!(img(IMAGE_FILTERS[4]), set(["img-big", "img-big-chunked"]));

    let all = page(&fx, &cfg, "All");
    let facts = |name: &str| {
        cells(
            &all,
            name,
            [
                "Social Image Status Code",
                "Social Image Content Type",
                "Social Image Size",
                "Social Image Dimensions (WxH)",
            ],
        )
    };
    assert_eq!(facts("img-moved")[0], "200");
    assert_eq!(facts("img-moved")[3], "1200x630");
    assert_eq!(facts("img-missing")[0], "404");
    assert_eq!(facts("img-svg")[1], "image/svg+xml");
    assert_eq!(facts("img-svg")[3], "");
    assert_eq!(facts("img-declared")[3], "150x150");
    assert_eq!(facts("img-external")[3], "1200x630");
    assert_eq!(
        facts("img-big"),
        ["200", "image/jpeg", "6291456", "1600x900"]
    );
    // Ohne `Content-Length` steht nur fest, dass die Grenze überschritten ist.
    assert_eq!(facts("img-big-chunked")[2], "5242881");

    let private: (Option<i64>, String) = fx
        .file
        .conn()
        .query_row(
            "SELECT status_code, status FROM social_images WHERE url = 'http://site.test/private/share.jpg'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(private, (Some(0), "Blocked by Robots.txt".to_string()));
    assert_eq!(fx.site.count("site.test", "/private/share.jpg"), 0);

    // Jede Adresse höchstens einmal, auch das Ziel der Weiterleitung und das schon gecrawlte Bild.
    for path in [
        "/images/ok-1200x630.png",
        "/images/crawled-1200x630.png",
        "/images/tiny-150x150.png",
        "/moved.jpg",
        "/missing.jpg",
    ] {
        assert_eq!(fx.site.count("site.test", path), 1, "{path}");
    }
    assert_eq!(fx.site.count("cdn.social.test", "/share-1200x630.png"), 1);

    // Der Name des Größenfilters folgt der Einstellung, ohne neuen Crawl.
    let mut small = cfg.clone();
    small.social.image_max_bytes = 6 * 1024 * 1024;
    small.social.image_recommended_width = 600;
    small.social.image_recommended_height = 315;
    assert_eq!(
        names(&fx, &small, "Social Image Over 6 MB", "img-"),
        set([])
    );
    assert_eq!(
        names(&fx, &small, IMAGE_FILTERS[3], "img-"),
        set(["img-square-large"])
    );
}

// spec: TECH-323
#[tokio::test]
async fn image_checks_change_no_count_and_can_be_switched_off() {
    let cfg = CrawlConfig::default();
    let mut off = cfg.clone();
    off.extraction.social_images = false;
    let (with, without) = (crawl(&cfg).await, crawl(&off).await);
    let encountered = |fx: &FixtureCrawl| os_store::counters::encountered(fx.file.conn()).unwrap();
    assert_eq!(encountered(&with), encountered(&without));
    for tab in ["Internal", "External", "Images"] {
        assert_eq!(total(&with, &cfg, tab), total(&without, &off, tab), "{tab}");
    }
    let rows: i64 = with
        .file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM urls WHERE url LIKE '%share-1200x630.png' OR url LIKE '%/moved.jpg'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0, "kein Eintrag für geprüfte Bilder");

    assert_eq!(without.site.count("site.test", "/moved.jpg"), 0);
    assert_eq!(
        without.site.count("cdn.social.test", "/share-1200x630.png"),
        0
    );
    for filter in IMAGE_FILTERS {
        assert_eq!(
            state_of(&without.file, &off, "Social", filter).unwrap(),
            FilterState::NeedsConfig("extraction.social_images".into()),
            "{filter}"
        );
    }
    assert_eq!(
        state_of(&without.file, &off, "Social", "Open Graph Missing").unwrap(),
        FilterState::Ready
    );
}

// spec: TECH-323
#[tokio::test]
async fn one_image_on_a_hundred_pages_is_fetched_once() {
    let dir = tempfile::tempdir().unwrap();
    let html = |body: &str| {
        format!(
            "<!doctype html><html><head><title>t</title>\
             <meta property=\"og:image\" content=\"/share.png\"></head><body>{body}</body></html>"
        )
    };
    let links: String = (1..100)
        .map(|n| format!("<a href=\"/p{n}.html\">p</a>"))
        .collect();
    std::fs::write(dir.path().join("index.html"), html(&links)).unwrap();
    for n in 1..100 {
        std::fs::write(dir.path().join(format!("p{n}.html")), html("")).unwrap();
    }
    std::fs::write(
        dir.path().join("scenario.toml"),
        "[[route]]\npath = \"/share.png\"\npng_size = 500\n",
    )
    .unwrap();
    let cfg = CrawlConfig::default();
    let fx = crawl_dir_with(dir.path(), "http://site.test/", cfg.clone(), test_deps()).await;
    assert_eq!(page(&fx, &cfg, IMAGE_FILTERS[2]).total, 100);
    assert_eq!(fx.site.count("site.test", "/share.png"), 1);
}

// spec: TECH-323
#[tokio::test]
async fn an_image_the_crawl_did_not_fetch_is_checked_even_when_image_crawling_is_off() {
    let mut cfg = CrawlConfig::default();
    cfg.spider.images = StoreCrawl {
        store: true,
        crawl: false,
    };
    let fx = crawl(&cfg).await;
    assert_eq!(
        cells(
            &page(&fx, &cfg, "All"),
            "img-crawled",
            ["Social Image Dimensions (WxH)"]
        ),
        ["1200x630"]
    );
    assert_eq!(
        fx.site.count("site.test", "/images/crawled-1200x630.png"),
        1
    );
}

// spec: TECH-320
#[tokio::test]
async fn the_image_export_lists_each_social_image_with_its_source() {
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    let mut rows: Vec<Vec<String>> = Vec::new();
    social::stream_images(&fx.file, |row| -> Result<(), os_analyze::ViewError> {
        rows.push(row.iter().map(text).collect());
        Ok(())
    })
    .unwrap();
    let of = |name: &str| -> Vec<&[String]> {
        rows.iter()
            .filter(|r| r[0].ends_with(&format!("/{name}.html")))
            .map(|r| &r[1..])
            .collect()
    };
    let full = of("full");
    assert_eq!(full.len(), 2);
    assert_eq!(
        full[0][..3],
        ["http://site.test/images/ok-1200x630.png", "og", "200"]
    );
    assert_eq!(
        full[1][..3],
        [
            "http://site.test/images/square-300x300.png",
            "twitter",
            "200"
        ]
    );
    assert_eq!(full[1][3], "image/png");
    assert_eq!(full[1][5], "300x300");
    assert_eq!(of("img-square")[0][1], "twitter");
    assert!(of("og-none").is_empty());
}

// spec: TECH-321, TECH-322, TECH-323, UI-063
#[tokio::test]
async fn issues_carry_the_classification_of_the_spec() {
    use IssueType::{Issue, Opportunity, Warning};
    let cfg = CrawlConfig::default();
    let fx = crawl(&cfg).await;
    let expected = [
        ("social-open-graph-missing", Opportunity),
        ("social-open-graph-incomplete", Issue),
        ("social-open-graph-relative-url", Issue),
        ("social-twitter-card-missing", Warning),
        ("social-twitter-card-invalid-type", Issue),
        ("social-twitter-card-incomplete", Issue),
        ("social-social-image-not-200", Issue),
        ("social-social-image-unsupported-format", Warning),
        ("social-social-image-below-minimum-size", Warning),
        ("social-social-image-below-recommended-size", Opportunity),
        ("social-social-image-over-max-mb", Warning),
    ];
    let entries: Vec<_> = issues::catalog()
        .iter()
        .filter(|e| e.tab == "Social")
        .map(|e| (e.id.as_str(), e.issue_type))
        .collect();
    assert_eq!(entries, expected);
    for entry in issues::catalog().iter().filter(|e| e.tab == "Social") {
        assert_eq!(entry.priority, IssuePriority::Low, "{}", entry.id);
        let filter = os_analyze::names::label(&entry.filter, &cfg);
        assert!(page(&fx, &cfg, &filter).total > 0, "{filter}");
    }
}
