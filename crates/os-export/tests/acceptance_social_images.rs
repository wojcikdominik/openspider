//! Unabhängige Abnahme „Social-Bilder: Abruf, Status und Maße“ (03 TECH-323), Bulk-Export (TECH-320), Zielschutz
//! (06 OUT-275), Fortsetzen (01 CRAWL-125/126), Neu crawlen (CRAWL-131) und Determinismus (CRAWL-124).
//! Erwartungen ausschließlich aus der Spec.
// acceptance: independent

#[path = "acceptance_social_support/mod.rs"]
mod support;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use os_engine::testing::{coalescing_sink_factory, site_fetcher, test_deps};
use os_engine::{
    recrawl_urls, resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, EngineDeps,
};
use os_fetch::guard::{AllowList, GuardRule, PrivateTargets, ProtectedFetcher};
use os_fetch::{Fetch, FetchConfig, HttpFetcher};
use os_model::{
    CrawlConfig, CrawlState, FilterState, FixedClock, HeaderEntry, SeededIds, Timestamp, UrlId,
};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use support::*;

const TAB: &str = "Social";
const NOT_200: &str = "Social Image Not 200";
const FORMAT: &str = "Social Image Unsupported Format";
const MINIMUM: &str = "Social Image Below Minimum Size";
const RECOMMENDED: &str = "Social Image Below Recommended Size";
const OVER_5: &str = "Social Image Over 5 MB";
const IMAGE_FILTERS: [&str; 5] = [NOT_200, FORMAT, MINIMUM, RECOMMENDED, OVER_5];
const HOST: &str = "site.test";

fn image(name: &str) -> String {
    format!("http://{HOST}/{name}")
}

fn no_size_hits(c: &Crawled, page: &str) {
    for filter in [MINIMUM, RECOMMENDED, OVER_5] {
        assert!(!c.pages(TAB, filter).contains(page), "{page} in {filter}");
    }
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn size_limits_are_exact_for_open_graph_images() {
    // (Breite, Höhe, unter Mindestgröße, unter Empfehlung)
    let cases = [
        (1200, 630, false, false),
        (1199, 630, false, true),
        (1200, 629, false, true),
        (1201, 631, false, false),
        (600, 315, false, true),
        (200, 200, false, true),
        (199, 200, true, false),
        (200, 199, true, false),
        (150, 150, true, false),
        // Eine Kante genügt für „unter der Mindestgröße“, und dann steht die Seite nur dort.
        (5000, 199, true, false),
        (199, 5000, true, false),
    ];
    let mut s = Site::new();
    for (w, h, _, _) in cases {
        let name = format!("i{w}x{h}");
        s.file(&format!("{name}.png"), &png(w, h));
        s.page(&name, &og_full(&image(&format!("{name}.png"))), "");
    }
    let c = s.crawl(&CrawlConfig::default()).await;
    let expect = |pick: fn(&(u32, u32, bool, bool)) -> bool| -> BTreeSet<String> {
        cases
            .iter()
            .filter(|x| pick(x))
            .map(|(w, h, _, _)| format!("i{w}x{h}"))
            .collect()
    };
    assert_eq!(c.pages(TAB, MINIMUM), expect(|x| x.2));
    assert_eq!(c.pages(TAB, RECOMMENDED), expect(|x| x.3));
    for filter in [NOT_200, FORMAT, OVER_5] {
        assert!(c.pages(TAB, filter).is_empty(), "{filter}");
    }
    assert_eq!(
        c.text(TAB, "i600x315", "Social Image Dimensions (WxH)"),
        "600x315"
    );
    assert_eq!(c.text(TAB, "i600x315", "Social Image Status Code"), "200");
    assert_eq!(
        c.text(TAB, "i600x315", "Social Image Content Type"),
        "image/png"
    );
    assert_eq!(
        c.text(TAB, "i600x315", "Social Image Size"),
        png(600, 315).len().to_string()
    );
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn small_summary_card_images_only_need_the_minimum_size() {
    let own = |kind: &str, file: &str| {
        card("card", kind) + &card("title", "T") + &card("image", &image(file))
    };
    let mut s = Site::new();
    s.file("square.png", &png(300, 300))
        .file("edge.png", &png(200, 200))
        .file("tiny.png", &png(199, 199))
        .file("large.png", &png(1200, 630))
        .page("summary", &own("summary", "square.png"), "")
        .page("summary-edge", &own("summary", "edge.png"), "")
        .page("summary-tiny", &own("summary", "tiny.png"), "")
        .page("large-small", &own("summary_large_image", "square.png"), "")
        .page("large-case", &own("Summary_Large_Image", "square.png"), "")
        .page("large-ok", &own("summary_large_image", "large.png"), "");
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.pages(TAB, MINIMUM), set(&["summary-tiny"]));
    assert_eq!(
        c.pages(TAB, RECOMMENDED),
        set(&["large-case", "large-small"])
    );
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn a_deviating_twitter_image_is_a_second_social_image() {
    let mut s = Site::new();
    s.file("good.png", &png(1200, 630))
        .file("tiny.png", &png(150, 150))
        .page(
            "second-bad",
            &(og_full(&image("good.png"))
                + &card("card", "summary")
                + &card("image", &image("tiny.png"))),
            "",
        )
        // Nur das erste `og:image` ist ein Social-Bild.
        .page(
            "second-og",
            &(og_full(&image("good.png")) + &og("image", &image("unused.png"))),
            "",
        );
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.pages(TAB, MINIMUM), set(&["second-bad"]));
    assert!(c.pages(TAB, NOT_200).is_empty());
    assert_eq!(c.requests(HOST, "/unused.png"), 0);
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn file_size_limit_is_exclusive_and_the_filter_name_follows_the_setting() {
    let mib = 1024 * 1024;
    let mut s = Site::new();
    for (name, len) in [("under", mib - 1), ("exact", mib), ("over", mib + 1)] {
        s.file(&format!("{name}.png"), &png_len(1200, 630, len));
        s.page(name, &og_full(&image(&format!("{name}.png"))), "");
    }
    let mut cfg = CrawlConfig::default();
    assert_eq!(cfg.social.image_max_bytes, 5 * mib as u64);
    cfg.social.image_max_bytes = mib as u64;
    let c = s.crawl(&cfg).await;
    assert_eq!(c.pages(TAB, "Social Image Over 1 MB"), set(&["over"]));
    assert_eq!(c.text(TAB, "exact", "Social Image Size"), mib.to_string());
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn a_large_image_without_content_length_is_not_read_to_the_end() {
    let size: u64 = 64 * 1024 * 1024;
    let mut s = Site::new();
    s.file("big.png", &png(1200, 630))
        .route(&format!(
            "path = \"/big.png\"\nbody_size = {size}\nchunked = true"
        ))
        .page("big", &og_full(&image("big.png")), "");
    let mut cfg = CrawlConfig::default();
    cfg.social.image_max_bytes = 100_000;
    let c = s.crawl(&cfg).await;
    let over: Vec<_> = os_analyze::views::filter_counts(c.file(), &c.cfg)
        .unwrap()
        .into_iter()
        .filter(|f| f.tab == TAB && f.label.starts_with("Social Image Over"))
        .collect();
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].count, Some(1));
    // Der Server verbucht die Bytes erst mit dem Ende der Antwort. Was er vor dem Abbruch in die Puffer schreibt, hängt
    // vom Betriebssystem ab; die ganze Datei passt dort nicht hinein.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sent: u64 =
        c.fx.site
            .requests()
            .iter()
            .filter(|r| r.path() == "/big.png")
            .map(|r| r.sent_body_bytes)
            .sum();
    assert!(sent < size, "{sent} Bytes gesendet");
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn formats_follow_the_file_header_and_unsupported_ones_get_no_size_filter() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"></svg>"#;
    let mut s = Site::new();
    s.file("a.jpg", &jpeg(1200, 630))
        .file("a.gif", &gif(1200, 630))
        .file("a.webp", &webp(1200, 630))
        .file("small.jpg", &jpeg(600, 315))
        .file("small.gif", &gif(600, 315))
        .file("small.webp", &webp(600, 315))
        .file("wrong-type.png", &png(1200, 630))
        .route("path = \"/wrong-type.png\"\ncontent_type = \"text/plain\"")
        .file("logo.svg", svg)
        .file("page-as-image", b"<!doctype html><title>x</title>")
        .route("path = \"/page-as-image\"\ncontent_type = \"text/html\"")
        .file("unknown", b"xxxxxxxxxxxxxxxx")
        .route("path = \"/unknown\"\ncontent_type = \"image/x-unknown\"");
    for (page, file) in [
        ("jpeg", "a.jpg"),
        ("gif", "a.gif"),
        ("webp", "a.webp"),
        ("small-jpeg", "small.jpg"),
        ("small-gif", "small.gif"),
        ("small-webp", "small.webp"),
        ("wrong-type", "wrong-type.png"),
        ("svg", "logo.svg"),
        ("html", "page-as-image"),
        ("unknown", "unknown"),
    ] {
        s.page(page, &og_full(&image(file)), "");
    }
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.pages(TAB, FORMAT), set(&["html", "svg", "unknown"]));
    assert_eq!(
        c.pages(TAB, RECOMMENDED),
        set(&["small-gif", "small-jpeg", "small-webp"]),
        "Maße aus den Kopfdaten jedes Formats"
    );
    assert!(c.pages(TAB, NOT_200).is_empty());
    assert_eq!(c.text(TAB, "svg", "Social Image Dimensions (WxH)"), "");
    for page in ["svg", "html", "unknown"] {
        no_size_hits(&c, page);
    }
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn declared_dimensions_never_change_the_result() {
    let declared = |file: &str, w: &str, h: &str| {
        og_full(&image(file)) + &og("image:width", w) + &og("image:height", h)
    };
    let mut s = Site::new();
    s.file("tiny.png", &png(150, 150))
        .file("large.png", &png(1200, 630))
        .page("claims-large", &declared("tiny.png", "1200", "630"), "")
        .page("claims-tiny", &declared("large.png", "50", "50"), "");
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.pages(TAB, MINIMUM), set(&["claims-large"]));
    assert!(c.pages(TAB, RECOMMENDED).is_empty());
    assert_eq!(c.text(TAB, "claims-large", "OG Image Width"), "1200");
    assert_eq!(
        c.text(TAB, "claims-large", "Social Image Dimensions (WxH)"),
        "150x150"
    );
}

// spec: TECH-323
// spec: CRAWL-072
// acceptance: independent
#[tokio::test]
async fn the_final_status_after_redirects_decides_and_the_redirect_limit_holds() {
    let mut s = Site::new();
    s.file("ok.png", &png(1200, 630))
        .route("path = \"/moved.png\"\nstatus = 301\nlocation = \"/ok.png\"")
        .route("path = \"/to-missing.png\"\nstatus = 302\nlocation = \"/missing.png\"")
        .route("path = \"/failing.png\"\nstatus = 500")
        .route("path = \"/hop1.png\"\nstatus = 301\nlocation = \"/hop2.png\"")
        .route("path = \"/hop2.png\"\nstatus = 301\nlocation = \"/hop3.png\"")
        .file("hop3.png", &png(1200, 630));
    for (page, file) in [
        ("ok", "ok.png"),
        ("moved", "moved.png"),
        ("missing", "missing.png"),
        ("to-missing", "to-missing.png"),
        ("failing", "failing.png"),
        ("chain", "hop1.png"),
    ] {
        s.page(page, &og_full(&image(file)), "");
    }
    let mut cfg = CrawlConfig::default();
    cfg.limits.max_redirects = 1;
    let c = s.crawl(&cfg).await;
    assert_eq!(
        c.pages(TAB, NOT_200),
        set(&["chain", "failing", "missing", "to-missing"])
    );
    assert_eq!(c.text(TAB, "missing", "Social Image Status Code"), "404");
    assert_eq!(c.text(TAB, "moved", "Social Image Status Code"), "200");
    assert_eq!(c.requests(HOST, "/hop2.png"), 1);
    assert_eq!(
        c.requests(HOST, "/hop3.png"),
        0,
        "Grenze der Weiterleitungen"
    );
    for page in ["chain", "failing", "missing", "to-missing"] {
        no_size_hits(&c, page);
        assert!(
            !c.pages(TAB, FORMAT).contains(page),
            "{page}: nur mit Status 200"
        );
    }
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn an_image_without_any_answer_is_not_200() {
    // Ein eben freigegebener Port: Dort nimmt niemand Verbindungen an.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut s = Site::new();
    s.page(
        "silent",
        &og_full(&format!("http://127.0.0.1:{port}/share.png")),
        "",
    );
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    let c = s.crawl(&cfg).await;
    assert_eq!(c.fx.summary.state, CrawlState::Completed);
    assert_eq!(c.pages(TAB, NOT_200), set(&["silent"]));
}

// spec: TECH-323
// spec: CRAWL-101
// acceptance: independent
#[tokio::test]
async fn robots_txt_keeps_the_crawler_from_blocked_images_even_after_redirects() {
    let mut s = Site::new();
    s.file("robots.txt", b"User-agent: *\nDisallow: /private/\n")
        .file("private/share.png", &png(1200, 630))
        .route("path = \"/go.png\"\nstatus = 302\nlocation = \"/private/after.png\"")
        .file("private/after.png", &png(1200, 630))
        .page("blocked", &og_full(&image("private/share.png")), "")
        .page("redirected", &og_full(&image("go.png")), "");
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.pages(TAB, NOT_200), set(&["blocked", "redirected"]));
    assert_eq!(c.requests(HOST, "/private/share.png"), 0);
    assert_eq!(c.requests(HOST, "/private/after.png"), 0);
    let status: String = c
        .file()
        .conn()
        .query_row(
            "SELECT status FROM social_images WHERE url = 'http://site.test/private/share.png'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "Blocked by Robots.txt");

    // Ohne robots.txt-Regeln des Crawls gibt es auch hier keine Sperre.
    let mut cfg = CrawlConfig::default();
    cfg.robots.mode = os_model::RobotsMode::Ignore;
    let c = s.crawl(&cfg).await;
    assert!(c.pages(TAB, NOT_200).is_empty());
    assert_eq!(c.requests(HOST, "/private/share.png"), 1);
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn external_images_are_fetched_under_the_robots_rules_of_their_host() {
    let mut s = Site::new();
    s.file("share.png", &png(600, 315))
        .route("path = \"/robots.txt\"\nhost = \"cdn.test\"\ncontent_type = \"text/plain\"\nbody = \"User-agent: *\\nDisallow: /closed/\\n\"")
        .file("closed/share.png", &png(1200, 630))
        .page("open", &og_full("http://cdn.test/share.png"), "")
        .page("closed", &og_full("http://cdn.test/closed/share.png"), "");
    // Social-Bilder hängen nicht daran, ob der Crawl externe Links prüft.
    let mut cfg = CrawlConfig::default();
    cfg.spider.external.crawl = false;
    let c = s.crawl(&cfg).await;
    assert_eq!(c.requests("cdn.test", "/share.png"), 1);
    assert_eq!(c.requests("cdn.test", "/closed/share.png"), 0);
    assert_eq!(c.pages(TAB, RECOMMENDED), set(&["open"]));
    assert_eq!(c.pages(TAB, NOT_200), set(&["closed"]));
    assert!(
        c.hits("External", "All").is_empty(),
        "Hilfsabruf ohne Zeile"
    );
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn relative_image_addresses_are_fetched_resolved() {
    let mut s = Site::new();
    s.file("img/share.png", &png(600, 315))
        .file("cdn.png", &png(600, 315))
        .page("path", &og_full("/img/share.png"), "")
        .page("protocol", &og_full("//cdn.test/cdn.png"), "");
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.requests(HOST, "/img/share.png"), 1);
    assert_eq!(c.requests("cdn.test", "/cdn.png"), 1);
    assert_eq!(c.pages(TAB, RECOMMENDED), set(&["path", "protocol"]));
}

// spec: TECH-323
// spec: TECH-002
// acceptance: independent
#[tokio::test]
async fn an_unparsable_image_address_never_stops_the_crawl() {
    let mut s = Site::new();
    s.file("ok.png", &png(600, 315))
        .page("broken", &og_full("http://[bad"), "")
        .page("fine", &og_full(&image("ok.png")), "");
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.fx.summary.state, CrawlState::Completed);
    assert_eq!(
        c.text(TAB, "broken", "Missing OG Properties"),
        "",
        "die Angabe ist vorhanden"
    );
    no_size_hits(&c, "broken");
    assert_eq!(c.pages(TAB, RECOMMENDED), set(&["fine"]));
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn one_hundred_pages_with_the_same_image_cause_one_request() {
    let mut s = Site::new();
    s.file("share.png", &png(600, 315));
    let mut expected = BTreeSet::new();
    for n in 0..100 {
        // Auch als `twitter:image` und mit relativer Schreibweise bleibt es dieselbe Bild-URL.
        let head = match n % 3 {
            0 => og_full(&image("share.png")),
            1 => og_full("/share.png"),
            _ => {
                card("card", "summary_large_image")
                    + &card("title", "T")
                    + &card("image", &image("share.png"))
            }
        };
        s.page(&format!("p{n}"), &head, "");
        expected.insert(format!("p{n}"));
    }
    let c = s.crawl(&CrawlConfig::default()).await;
    assert_eq!(c.requests(HOST, "/share.png"), 1);
    assert_eq!(c.pages(TAB, RECOMMENDED), expected);
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn an_image_of_the_crawl_is_reused_whichever_side_sees_it_first() {
    let mut s = Site::new();
    // `early.png` steht schon auf der Startseite als Bild, `late.png` ist dort Social-Bild und erst tiefer ein Bild.
    s.file("early.png", &png(600, 315))
        .file("late.png", &png(150, 150))
        .start(
            &og_full(&image("late.png")),
            r#"<img src="/early.png" alt="früh"><img src="/lost.png" alt="fehlt">"#,
        )
        .page("social", &og_full(&image("early.png")), "")
        .page("social-lost", &og_full(&image("lost.png")), "")
        .page("deep", "", r#"<img src="/late.png" alt="spät">"#);
    let c = s.crawl(&CrawlConfig::default()).await;
    for path in ["/early.png", "/late.png", "/lost.png"] {
        assert_eq!(
            c.requests(HOST, path),
            1,
            "{path}: je Crawl höchstens ein Abruf"
        );
    }
    assert_eq!(c.pages(TAB, RECOMMENDED), set(&["social"]));
    assert_eq!(
        c.text(TAB, "social", "Social Image Dimensions (WxH)"),
        "600x315"
    );
    assert_eq!(c.hits(TAB, MINIMUM), set(&["/"]));
    assert_eq!(c.pages(TAB, NOT_200), set(&["social-lost"]));
    // Als Bild der Seiten stehen sie weiter in den Bild-Ansichten.
    assert_eq!(
        c.hits("Images", "All"),
        set(&["early.png", "late.png", "lost.png"])
    );
}

fn two_images() -> Site {
    let mut s = Site::new();
    s.file("own.png", &png(600, 315))
        .file("cdn.png", &png(600, 315))
        .page("own", &og_full(&image("own.png")), "")
        .page("cdn", &og_full("http://cdn.test/cdn.png"), "");
    s
}

// spec: TECH-323
// spec: UI-061
// acceptance: independent
#[tokio::test]
async fn image_checks_are_auxiliary_requests_and_change_no_url_count() {
    let s = two_images();
    let on = s.crawl(&CrawlConfig::default()).await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.social_images = false;
    let off = s.crawl(&cfg).await;
    let summary =
        |c: &Crawled| os_store::queries::app_support::overview_summary(c.file().conn()).unwrap();
    assert_eq!(summary(&on), summary(&off));
    let expected = [("Total URLs Encountered", 3), ("Total URLs Crawled", 3)];
    for (name, n) in expected {
        let found = summary(&on).into_iter().find(|(k, _)| k == name).unwrap();
        assert_eq!(found.1, n, "{name}: Startseite und zwei Seiten");
    }
    assert_eq!(on.fx.summary.crawled, off.fx.summary.crawled);
    for tab in ["Internal", "External", "Images"] {
        assert_eq!(on.hits(tab, "All"), off.hits(tab, "All"), "{tab}");
    }
    assert!(on.hits("Images", "All").is_empty());
    assert!(on.hits("External", "All").is_empty());
}

// spec: TECH-323
// spec: UI-006
// acceptance: independent
#[tokio::test]
async fn with_the_option_off_no_image_is_requested_and_five_filters_name_the_reason() {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.social_images = false;
    let c = two_images().crawl(&cfg).await;
    assert_eq!(c.requests(HOST, "/own.png"), 0);
    assert_eq!(c.requests("cdn.test", "/cdn.png"), 0);
    for filter in IMAGE_FILTERS {
        assert_eq!(
            c.state(TAB, &count_of(c.file(), &c.cfg, TAB, filter).filter),
            FilterState::NeedsConfig("extraction.social_images".into()),
            "{filter}"
        );
    }
    for filter in [
        "All",
        "Open Graph Missing",
        "Open Graph Incomplete",
        "Open Graph Relative URL",
        "Twitter Card Missing",
        "Twitter Card Invalid Type",
        "Twitter Card Incomplete",
    ] {
        assert_eq!(c.state(TAB, filter), FilterState::Ready, "{filter}");
    }
    assert_eq!(c.text(TAB, "own", "OG Title"), "Titel");
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn image_requests_use_the_user_agent_and_headers_of_the_crawl() {
    let mut cfg = CrawlConfig::default();
    cfg.user_agent.http = Some("Beispielbot/1.0".into());
    cfg.http.headers = vec![HeaderEntry {
        name: "X-Beispiel".into(),
        value: "ja".into(),
        ..HeaderEntry::default()
    }];
    let c = two_images().crawl(&cfg).await;
    let requests = c.fx.site.requests();
    let header = |host: &str, path: &str, name: &str| {
        let r = requests
            .iter()
            .find(|r| r.host == host && r.path() == path)
            .unwrap_or_else(|| panic!("{host}{path} nicht abgerufen"));
        r.header(name).map(str::to_owned)
    };
    for (host, path) in [
        (HOST, "/own.html"),
        (HOST, "/own.png"),
        ("cdn.test", "/cdn.png"),
    ] {
        assert_eq!(
            header(host, path, "User-Agent").as_deref(),
            Some("Beispielbot/1.0")
        );
    }
    assert_eq!(
        header(HOST, "/own.html", "X-Beispiel").as_deref(),
        Some("ja")
    );
    assert_eq!(
        header(HOST, "/own.png", "X-Beispiel").as_deref(),
        Some("ja")
    );
    // Eigene Header ohne Host-Angabe gehen nie an fremde Hosts.
    assert_eq!(header("cdn.test", "/cdn.png", "X-Beispiel"), None);
}

// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn thresholds_come_from_the_settings() {
    let mut s = Site::new();
    for (name, side) in [("s99", 99), ("s100", 100), ("s299", 299), ("s300", 300)] {
        s.file(&format!("{name}.png"), &png(side, side));
        s.page(name, &og_full(&image(&format!("{name}.png"))), "");
    }
    let mut cfg = CrawlConfig::default();
    let d = &cfg.social;
    assert_eq!(
        (
            d.image_min_px,
            d.image_recommended_width,
            d.image_recommended_height
        ),
        (200, 1200, 630)
    );
    cfg.social.image_min_px = 100;
    cfg.social.image_recommended_width = 300;
    cfg.social.image_recommended_height = 300;
    let c = s.crawl(&cfg).await;
    assert_eq!(c.pages(TAB, MINIMUM), set(&["s99"]));
    assert_eq!(c.pages(TAB, RECOMMENDED), set(&["s100", "s299"]));
}

// spec: TECH-320
// acceptance: independent
#[tokio::test]
async fn bulk_export_lists_each_social_image_of_each_page() {
    let mut s = Site::new();
    s.file("og.png", &png(1200, 630))
        .file("tw.png", &png(300, 300))
        .page(
            "both",
            &(og_full(&image("og.png"))
                + &card("card", "summary")
                + &card("image", &image("tw.png"))),
            "",
        )
        .page(
            "same",
            &(og_full(&image("og.png"))
                + &card("card", "summary")
                + &card("image", &image("og.png"))),
            "",
        )
        .page(
            "twitter",
            &(card("card", "summary") + &card("image", &image("tw.png"))),
            "",
        )
        .page("lost", &og_full(&image("lost.png")), "")
        .page("none", "", "");
    let c = s.crawl(&CrawlConfig::default()).await;
    let table = c.bulk("Social:All Social Images");
    assert_eq!(
        table[0],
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
    let og_size = png(1200, 630).len().to_string();
    let tw_size = png(300, 300).len().to_string();
    let rows: BTreeSet<Vec<String>> = table[1..].iter().cloned().collect();
    assert_eq!(rows.len(), table.len() - 1, "keine doppelte Zeile");
    let row = |page: &str, file: &str, source: &str, size: &str, dims: &str| {
        vec![
            image(&format!("{page}.html")),
            image(file),
            source.into(),
            "200".into(),
            "image/png".into(),
            size.into(),
            dims.into(),
        ]
    };
    for expected in [
        row("both", "og.png", "og", &og_size, "1200x630"),
        row("both", "tw.png", "twitter", &tw_size, "300x300"),
        row("same", "og.png", "og", &og_size, "1200x630"),
        row("twitter", "tw.png", "twitter", &tw_size, "300x300"),
    ] {
        assert!(rows.contains(&expected), "{expected:?} fehlt in {rows:?}");
    }
    let lost = rows.iter().find(|r| r[0].ends_with("/lost.html")).unwrap();
    assert_eq!((lost[3].as_str(), lost[6].as_str()), ("404", ""));
    assert_eq!(rows.len(), 5);
}

// ---------------------------------------------------------------------------------------------------
// Zielschutz, Fortsetzen, Neu crawlen, Determinismus

fn request(cfg: &CrawlConfig, file: &Path) -> CrawlRequest {
    CrawlRequest {
        config: cfg.clone(),
        source: CrawlSource::Spider {
            start_url: HOME.into(),
        },
        file: file.to_path_buf(),
        project: "social".into(),
        name: "social".into(),
    }
}

async fn run<F: Fetch>(fetcher: Arc<F>, cfg: &CrawlConfig, file: &Path, deps: EngineDeps) {
    let handle = start_crawl(fetcher, request(cfg, file), deps)
        .await
        .unwrap();
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Completed);
}

fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap()
}

// spec: TECH-323
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn target_protection_covers_social_images_directly_and_after_a_redirect() {
    let mut s = Site::new();
    s.file("direct.png", &png(1200, 630))
        .file("after.png", &png(1200, 630))
        .route("path = \"/go.png\"\nstatus = 302\nlocation = \"http://intern.test/after.png\"")
        .page("direct", &og_full("http://intern.test/direct.png"), "")
        .page("redirected", &og_full(&image("go.png")), "");
    let site = TestSite::start_dir(s.write(), 0).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    cfg.http.retries_network = 0;

    // Gegenprobe ohne Schutz: Beide Bilder sind erreichbar.
    let open_file = work.path().join("offen.ospider");
    run(
        site_fetcher(&site, &cfg, &test_deps()),
        &cfg,
        &open_file,
        test_deps(),
    )
    .await;
    assert_eq!(site.count("intern.test", "/direct.png"), 1);
    assert_eq!(site.count("intern.test", "/after.png"), 1);
    assert!(hits(&open(&open_file), &cfg, TAB, NOT_200).is_empty());

    // Mit Schutz ist nur `site.test` freigegeben; `intern.test` löst auf eine gesperrte Adresse auf.
    site.reset_request_log();
    let deps = test_deps();
    let fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    // Ein Eintrag ohne Port erlaubt nur 80 und 443 (OUT-275); die Testsite lauscht auf einem anderen.
    let allowed = AllowList::parse([HOST.to_string(), format!("{HOST}:{}", site.port())]).unwrap();
    let rule = GuardRule::new(PrivateTargets::Block).with_allow_list(allowed);
    let guarded =
        ProtectedFetcher::from_fetcher(HttpFetcher::new(fetch_cfg).unwrap(), rule).unwrap();
    let file = work.path().join("geschuetzt.ospider");
    run(Arc::new(guarded), &cfg, &file, deps).await;
    for page in ["/", "/direct.html", "/redirected.html"] {
        assert_eq!(site.count(HOST, page), 1, "Seite {page} abgerufen");
    }
    assert_eq!(
        site.count(HOST, "/go.png"),
        1,
        "der freigegebene Host wird gefragt"
    );
    let intern = site
        .requests()
        .iter()
        .filter(|r| r.host == "intern.test")
        .count();
    assert_eq!(intern, 0, "auch keine robots.txt");
    assert_eq!(
        hits(&open(&file), &cfg, TAB, NOT_200),
        set(&["direct", "redirected"])
    );
}

async fn until_crawled(handle: &CrawlHandle, n: u64) {
    for _ in 0..4_000 {
        if handle.progress().crawled >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("der Crawl erreicht {n} URLs nicht");
}

// spec: TECH-323
// spec: CRAWL-126
// acceptance: independent
#[tokio::test]
async fn a_resumed_crawl_checks_every_image_exactly_once() {
    let mut s = Site::new();
    s.file("shared.png", &png(600, 315));
    let mut expected = BTreeSet::new();
    for n in 0..12 {
        let name = format!("p{n}");
        s.file(&format!("{name}.png"), &png(600, 315));
        s.route(&format!("path = \"/{name}.html\"\ndelay_ms = 40"));
        let head = og_full(&image("shared.png"))
            + &card("card", "summary_large_image")
            + &card("image", &image(&format!("{name}.png")));
        s.page(&name, &head, "");
        expected.insert(name);
    }
    let site = TestSite::start_dir(s.write(), 0).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("crawl.ospider");
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    let handle = start_crawl(
        site_fetcher(&site, &cfg, &test_deps()),
        request(&cfg, &path),
        test_deps(),
    )
    .await
    .unwrap();
    until_crawled(&handle, 4).await;
    handle.pause();
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Paused);
    let before = hits(&open(&path), &cfg, TAB, "All").len();
    assert!(before < 13, "die Pause liegt mitten im Crawl");

    let handle = resume_crawl(
        site_fetcher(&site, &cfg, &test_deps()),
        path.clone(),
        None,
        test_deps(),
    )
    .await
    .unwrap();
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Completed);
    let file = open(&path);
    assert_eq!(hits(&file, &cfg, TAB, RECOMMENDED), expected);
    assert_eq!(hits(&file, &cfg, TAB, NOT_200), BTreeSet::new());
    assert_eq!(site.count(HOST, "/shared.png"), 1);
    for n in 0..12 {
        assert_eq!(site.count(HOST, &format!("/p{n}.png")), 1, "p{n}.png");
    }
}

// spec: TECH-320
// spec: CRAWL-131
// acceptance: independent
#[tokio::test]
async fn recrawling_a_page_replaces_its_metadata_and_checks_a_new_image() {
    let mut s = Site::new();
    s.file("new.png", &png(150, 150)).page(
        "p",
        &(og_full(&image("lost.png")) + &og("site_name", "Alt")),
        "",
    );
    let site = TestSite::start_dir(s.write(), 0).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("crawl.ospider");
    let cfg = CrawlConfig::default();
    let deps = test_deps();
    run(site_fetcher(&site, &cfg, &deps), &cfg, &path, deps).await;
    assert_eq!(hits(&open(&path), &cfg, TAB, NOT_200), set(&["p"]));

    let html = format!(
        "<!doctype html><title>p</title>{}",
        og("title", "Neu") + &og("image", &image("new.png"))
    );
    s.file("p.html", html.as_bytes());
    let id: i64 = open(&path)
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE url = 'http://site.test/p.html'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let deps = test_deps();
    recrawl_urls(site_fetcher(&site, &cfg, &deps), &path, &[UrlId(id)], deps)
        .await
        .unwrap();
    let file = open(&path);
    assert_eq!(cell(&file, &cfg, TAB, "p", "OG Title"), "Neu");
    assert_eq!(cell(&file, &cfg, TAB, "p", "OG Site Name"), "");
    assert_eq!(
        cell(&file, &cfg, TAB, "p", "Missing OG Properties"),
        "type, url"
    );
    assert_eq!(hits(&file, &cfg, TAB, MINIMUM), set(&["p"]));
    assert!(hits(&file, &cfg, TAB, NOT_200).is_empty());
}

// spec: CRAWL-124
// spec: TECH-323
// acceptance: independent
#[tokio::test]
async fn two_crawls_with_social_images_are_byte_identical() {
    let mut s = Site::new();
    s.start(
        &og_full(&image("i0.png")),
        r#"<img src="/i1.png" alt="Bild"><a href="/leer"></a>"#,
    );
    for n in 0..8 {
        s.file(&format!("i{n}.png"), &png(600 + n, 315));
        s.page(
            &format!("p{n}"),
            &(og_full(&image(&format!("i{}.png", n % 5)))
                + &card("image", &image(&format!("i{n}.png")))),
            "",
        );
    }
    let site = TestSite::start_dir(s.write(), 0).await.unwrap();
    let work = tempfile::tempdir().unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    // Die Antwortzeit kommt von der Uhr des Servers und gehört nicht zur Zusage.
    cfg.extraction.response_time = false;
    let mut bytes = Vec::new();
    for name in ["a.ospider", "b.ospider"] {
        let mut deps = test_deps();
        let at = Timestamp::from_db("2026-03-04T05:06:07.000Z").unwrap();
        deps.clock = Arc::new(FixedClock::new(at, Duration::ZERO));
        deps.ids = Arc::new(SeededIds::new(7));
        deps.sink_factory = Some(coalescing_sink_factory(deps.clock.clone()));
        let path = work.path().join(name);
        run(site_fetcher(&site, &cfg, &deps), &cfg, &path, deps).await;
        // Beide Dateien enthalten die Daten, die verglichen werden sollen.
        assert_eq!(hits(&open(&path), &cfg, TAB, RECOMMENDED).len(), 9);
        bytes.push(std::fs::read(&path).unwrap());
    }
    assert!(bytes[0] == bytes[1], "die Dateien unterscheiden sich");
}
