//! Unabhängige Abnahme „Tab Social“: Erfassung, Population und Spalten (03 TECH-320), Open-Graph-Filter (TECH-321) und
//! Card-Filter (TECH-322). Erwartungen ausschließlich aus `docs/spec/03-tabs-technical.md`, Abschnitt „Social“, dazu
//! TECH-002 (Auflösung) und TECH-003 (Zugehörigkeit zum Kopf).
// acceptance: independent

#[path = "acceptance_social_support/mod.rs"]
mod support;

use os_model::{CrawlConfig, FilterState};
use support::*;

const TAB: &str = "Social";
const MISSING: &str = "Open Graph Missing";
const INCOMPLETE: &str = "Open Graph Incomplete";
const RELATIVE: &str = "Open Graph Relative URL";
const CARD_MISSING: &str = "Twitter Card Missing";
const CARD_INVALID: &str = "Twitter Card Invalid Type";
const CARD_INCOMPLETE: &str = "Twitter Card Incomplete";

/// Ohne Bildabrufe; die Bilder prüft `acceptance_social_images.rs`.
fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.social_images = false;
    cfg
}

// spec: TECH-320
// acceptance: independent
#[tokio::test]
async fn property_and_name_are_equal_for_both_prefixes_and_attribute_names_ignore_case() {
    let mut s = Site::new();
    s.page(
        "property",
        r#"<meta property="og:title" content="A"><meta property="twitter:card" content="summary">"#,
        "",
    )
    .page(
        "name",
        r#"<meta name="og:title" content="A"><meta name="twitter:card" content="summary">"#,
        "",
    )
    .page(
        "upper",
        r#"<META PROPERTY="og:title" CONTENT="A"><META NAME="twitter:card" CONTENT="summary">"#,
        "",
    );
    let c = s.crawl(&config()).await;
    for page in ["property", "name", "upper"] {
        assert_eq!(c.text(TAB, page, "OG Title"), "A", "{page}");
        assert_eq!(c.text(TAB, page, "Twitter Card"), "summary", "{page}");
    }
}

// spec: TECH-320
// acceptance: independent
#[tokio::test]
async fn first_value_wins_and_structured_properties_belong_to_the_preceding_image() {
    let a = "http://site.test/a.png";
    let b = "http://site.test/b.png";
    let mut s = Site::new();
    s.page(
        "titles",
        &(og("title", "Erster") + &og("title", "Zweiter")),
        "",
    )
    .page(
        "width-of-first",
        &(og("image", a)
            + &og("image:width", "800")
            + &og("image:height", "420")
            + &og("image", b)
            + &og("image:width", "1200")
            + &og("image:height", "630")),
        "",
    )
    .page(
        "width-of-second",
        &(og("image", a)
            + &og("image", b)
            + &og("image:width", "1200")
            + &og("image:height", "630")),
        "",
    )
    .page(
        "empty-first",
        &(og("title", "") + &og("title", "   ") + &og("title", "Gefüllt")),
        "",
    );
    let c = s.crawl(&config()).await;
    assert_eq!(c.text(TAB, "titles", "OG Title"), "Erster");
    for page in ["width-of-first", "width-of-second"] {
        assert_eq!(c.text(TAB, page, "OG Image"), a, "{page}");
    }
    assert_eq!(c.text(TAB, "width-of-first", "OG Image Width"), "800");
    assert_eq!(c.text(TAB, "width-of-first", "OG Image Height"), "420");
    assert_eq!(c.text(TAB, "width-of-second", "OG Image Width"), "");
    assert_eq!(c.text(TAB, "width-of-second", "OG Image Height"), "");
    // Leere `content`-Werte gelten als nicht vorhanden, der erste vorhandene Wert zählt also.
    assert_eq!(c.text(TAB, "empty-first", "OG Title"), "Gefüllt");
}

// spec: TECH-320
// spec: TECH-002
// acceptance: independent
#[tokio::test]
async fn values_are_decoded_trimmed_and_urls_resolved_against_the_base() {
    let mut s = Site::new();
    s.page(
        "text",
        &(og("title", "  Caf&eacute; &amp; Bar&#33; ") + &card("title", " &lt;Neu&gt; ")),
        "",
    )
    .page(
        "document",
        &(og("url", "ziel.html?a=1") + &og("image", "/img/share.jpg")),
        "",
    )
    .page(
        "base",
        &(String::from(r#"<base href="http://cdn.test/assets/">"#)
            + &og("url", "../ziel.html")
            + &og("image", "share.jpg")),
        "",
    );
    let c = s.crawl(&config()).await;
    assert_eq!(c.text(TAB, "text", "OG Title"), "Café & Bar!");
    assert_eq!(c.text(TAB, "text", "Twitter Title"), "<Neu>");
    for (page, column, expected) in [
        ("document", "OG URL", "http://site.test/ziel.html?a=1"),
        ("document", "OG Image", "http://site.test/img/share.jpg"),
        ("base", "OG URL", "http://cdn.test/ziel.html"),
        ("base", "OG Image", "http://cdn.test/assets/share.jpg"),
    ] {
        assert_eq!(c.text(TAB, page, column), expected, "{page}/{column}");
    }
    // Der Rohwert bleibt für TECH-321 erhalten.
    assert_eq!(c.pages(TAB, RELATIVE), set(&["base", "document"]));
}

// spec: TECH-320
// spec: TECH-003
// acceptance: independent
#[tokio::test]
async fn only_meta_elements_that_end_up_in_the_head_count() {
    let mut s = Site::new();
    s.page(
        "body",
        "",
        &(og("title", "Rumpf") + &card("card", "summary")),
    )
    // Ein `<img>` im Kopf schließt ihn; alles danach liegt im Rumpf.
    .page(
        "closed-head",
        &(String::from("<img src=\"data:,\">") + &og("title", "Zu spät")),
        "",
    )
    .page(
        "both",
        &og("title", "Kopf"),
        &(og("title", "Rumpf") + &og("type", "website")),
    );
    let c = s.crawl(&config()).await;
    assert_eq!(c.text(TAB, "body", "OG Title"), "");
    assert_eq!(c.text(TAB, "body", "Twitter Card"), "");
    assert_eq!(c.text(TAB, "closed-head", "OG Title"), "");
    assert_eq!(c.text(TAB, "both", "OG Title"), "Kopf");
    assert_eq!(c.text(TAB, "both", "OG Type"), "");
    assert_eq!(c.pages(TAB, MISSING), set(&["body", "closed-head"]));
}

// spec: TECH-320
// acceptance: independent
#[tokio::test]
async fn population_is_internal_html_with_status_200() {
    let meta = og("title", "A");
    let html = format!("<!doctype html><title>x</title>{meta}");
    let mut s = Site::new();
    s.page("ok", &meta, "")
        .page(
            "noindex",
            &(meta.clone() + r#"<meta name="robots" content="noindex">"#),
            "",
        )
        .page(
            "canonicalised",
            &(meta.clone() + r#"<link rel="canonical" href="http://site.test/ok.html">"#),
            "",
        )
        .raw_page("gone", &html)
        .raw_page("error", &html)
        .raw_page("moved", &html)
        .raw_page("plain", &html)
        .route("path = \"/gone.html\"\nstatus = 404")
        .route("path = \"/error.html\"\nstatus = 500")
        .route("path = \"/moved.html\"\nstatus = 301\nlocation = \"/ok.html\"")
        .route("path = \"/plain.html\"\ncontent_type = \"text/plain\"")
        .file("extern.html", html.as_bytes())
        .start("", r#"<a href="http://cdn.test/extern.html">extern</a>"#);
    let c = s.crawl(&config()).await;
    assert_eq!(
        c.hits(TAB, "All"),
        set(&["/", "canonicalised", "noindex", "ok"])
    );
    // Die Filter bleiben in der Grundmenge: nur die Startseite hat keine Angaben.
    assert_eq!(c.hits(TAB, MISSING), set(&["/"]));
    assert_eq!(
        c.text(TAB, "noindex", "Indexability"),
        "Non-Indexable",
        "Spalte Indexability"
    );
}

// spec: TECH-320
// spec: UI-006
// acceptance: independent
#[tokio::test]
async fn without_capture_the_tab_is_empty_and_names_the_missing_requirement() {
    let mut s = Site::new();
    s.page("full", &og_full("http://site.test/share.png"), "")
        .file("share.png", &png(1200, 630));
    let mut cfg = CrawlConfig::default();
    assert!(
        cfg.extraction.social && cfg.extraction.social_images,
        "Standard an"
    );
    cfg.extraction.social = false;
    let c = s.crawl(&cfg).await;
    for filter in [
        "All",
        MISSING,
        INCOMPLETE,
        RELATIVE,
        CARD_MISSING,
        CARD_INVALID,
        CARD_INCOMPLETE,
    ] {
        assert_eq!(
            c.state(TAB, filter),
            FilterState::NeedsConfig("extraction.social".into()),
            "{filter}"
        );
        assert!(c.hits(TAB, filter).is_empty(), "{filter}");
        assert_eq!(
            count_of(c.file(), &c.cfg, TAB, filter).count,
            None,
            "{filter}"
        );
    }
    assert_eq!(
        c.requests("site.test", "/share.png"),
        0,
        "ohne Angaben kein Abruf"
    );
}

// spec: TECH-320
// spec: TECH-321
// spec: TECH-322
// spec: TECH-323
// acceptance: independent
#[test]
fn tab_columns_and_filters_match_the_spec_and_follow_structured_data() {
    let tabs = os_analyze::tabs::configured(&CrawlConfig::default());
    let ids: Vec<&str> = tabs.iter().map(|t| t.id).collect();
    let at = ids.iter().position(|id| *id == TAB).expect("Tab Social");
    assert_eq!(ids[at - 1], "Structured Data");

    let columns: Vec<&str> = tabs[at].columns.iter().map(|c| c.key).collect();
    let expected = [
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
    ];
    // Die Lage der beiden Spalten aus TECH-321/322 nennt die Spec nicht; geprüft wird nur, dass es sie gibt.
    let extra = ["Missing OG Properties", "Missing Card Properties"];
    let main: Vec<&str> = columns
        .iter()
        .copied()
        .filter(|c| !extra.contains(c))
        .collect();
    assert_eq!(main, expected);
    assert!(extra.iter().all(|c| columns.contains(c)), "{columns:?}");
}

// spec: TECH-320
// acceptance: independent
#[tokio::test]
async fn every_text_column_shows_its_own_property() {
    let mut s = Site::new();
    s.page(
        "full",
        &(og_full("http://site.test/og.png")
            + &og("description", "OG-Text")
            + &og("site_name", "Beispiel")
            + &og("locale", "de_DE")
            + &card("card", "summary_large_image")
            + &card("title", "Karte")
            + &card("description", "Kartentext")
            + &card("image", "http://site.test/tw.png")
            + &card("site", "@beispiel")),
        "",
    );
    let c = s.crawl(&config()).await;
    for (column, value) in [
        ("OG Title", "Titel"),
        ("OG Description", "OG-Text"),
        ("OG Type", "website"),
        ("OG URL", "http://site.test/"),
        ("OG Image", "http://site.test/og.png"),
        ("OG Site Name", "Beispiel"),
        ("OG Locale", "de_DE"),
        ("Twitter Card", "summary_large_image"),
        ("Twitter Title", "Karte"),
        ("Twitter Description", "Kartentext"),
        ("Twitter Image", "http://site.test/tw.png"),
        ("Twitter Site", "@beispiel"),
        ("Missing OG Properties", ""),
        ("Missing Card Properties", ""),
    ] {
        assert_eq!(c.text(TAB, "full", column), value, "{column}");
    }
    for filter in [
        MISSING,
        INCOMPLETE,
        RELATIVE,
        CARD_MISSING,
        CARD_INVALID,
        CARD_INCOMPLETE,
    ] {
        assert!(c.pages(TAB, filter).is_empty(), "{filter}");
    }
}

// spec: TECH-321
// acceptance: independent
#[tokio::test]
async fn open_graph_missing_and_incomplete_exclude_each_other_and_name_what_is_missing() {
    let img = "http://site.test/a.png";
    let (t, y, i, u) = (
        og("title", "T"),
        og("type", "website"),
        og("image", img),
        og("url", HOME),
    );
    // (Seite, Kopf, fehlende Angaben)
    let incomplete = [
        ("title-image", format!("{t}{i}"), "type, url"),
        ("no-title", format!("{y}{i}{u}"), "title"),
        ("no-type", format!("{t}{i}{u}"), "type"),
        ("no-image", format!("{t}{y}{u}"), "image"),
        ("no-url", format!("{t}{y}{i}"), "url"),
        // Eine einzige beliebige `og:`-Angabe genügt für „mindestens eine“.
        (
            "site-name-only",
            og("site_name", "Beispiel"),
            "title, type, image, url",
        ),
        // Ein leerer Wert gilt als nicht vorhanden.
        (
            "empty-title",
            format!("{}{y}{i}{u}", og("title", " ")),
            "title",
        ),
    ];
    let mut s = Site::new();
    s.page("none", "", "")
        .page("card-only", &card("card", "summary"), "")
        .page("empty-only", &(og("title", "") + &og("type", " ")), "")
        .page("full", &format!("{u}{i}{y}{t}"), "");
    for (name, head, _) in &incomplete {
        s.page(name, head, "");
    }
    let c = s.crawl(&config()).await;
    let missing = c.pages(TAB, MISSING);
    let partial = c.pages(TAB, INCOMPLETE);
    assert_eq!(missing, set(&["card-only", "empty-only", "none"]));
    assert_eq!(
        partial,
        incomplete.iter().map(|p| p.0.to_string()).collect()
    );
    assert!(missing.is_disjoint(&partial));
    assert!(c.pages(TAB, RELATIVE).is_empty());
    for (name, _, expected) in &incomplete {
        assert_eq!(
            c.text(TAB, name, "Missing OG Properties"),
            *expected,
            "{name}"
        );
    }
    assert_eq!(c.text(TAB, "full", "Missing OG Properties"), "");
}

// spec: TECH-321
// acceptance: independent
#[tokio::test]
async fn relative_url_means_not_http_or_https_with_a_host() {
    let head = |url: &str, image: &str| {
        og("title", "T") + &og("type", "website") + &og("url", url) + &og("image", image)
    };
    let abs = "http://site.test/a.png";
    let mut s = Site::new();
    s.page("absolute", &head("https://site.test/x", abs), "")
        .page("upper-scheme", &head("HTTPS://SITE.test/x", abs), "")
        .page("image-path", &head(HOME, "/img/share.jpg"), "")
        .page("image-name", &head(HOME, "share.jpg"), "")
        .page(
            "image-protocol-relative",
            &head(HOME, "//cdn.test/a.jpg"),
            "",
        )
        .page(
            "image-other-scheme",
            &head(HOME, "ftp://cdn.test/a.jpg"),
            "",
        )
        .page("url-path", &head("/x", abs), "")
        .page("url-query", &head("?a=1", abs), "")
        // Bei mehreren Angaben gilt die erste.
        .page(
            "second-relative",
            &(head(HOME, abs) + &og("image", "/b.png")),
            "",
        )
        // Der Filter betrachtet nur `og:url` und `og:image`.
        .page(
            "twitter-relative",
            &(head(HOME, abs) + &card("image", "/b.png")),
            "",
        );
    let c = s.crawl(&config()).await;
    assert_eq!(
        c.pages(TAB, RELATIVE),
        set(&[
            "image-name",
            "image-other-scheme",
            "image-path",
            "image-protocol-relative",
            "url-path",
            "url-query",
        ])
    );
    assert!(
        c.pages(TAB, INCOMPLETE).is_empty(),
        "relativ ist nicht unvollständig"
    );
    assert_eq!(
        c.text(TAB, "image-protocol-relative", "OG Image"),
        "http://cdn.test/a.jpg"
    );
}

// spec: TECH-322
// acceptance: independent
#[tokio::test]
async fn card_requirements_per_type_use_effective_values() {
    let img = "http://site.test/a.png";
    let player = |skip: &str| -> String {
        [
            ("title", "T"),
            ("player", "https://site.test/player"),
            ("player:width", "640"),
            ("player:height", "360"),
        ]
        .iter()
        .filter(|(name, _)| *name != skip)
        .map(|(name, value)| card(name, value))
        .collect::<String>()
            + &card("card", "player")
    };
    let complete = [
        ("summary", card("card", "summary") + &card("title", "T")),
        ("summary-og", card("card", "summary") + &og("title", "T")),
        (
            "large",
            card("card", "summary_large_image") + &card("title", "T") + &card("image", img),
        ),
        (
            "large-og",
            card("card", "summary_large_image") + &og("title", "T") + &og("image", img),
        ),
        // Leeres `twitter:title` gilt als nicht vorhanden, also greift der Open-Graph-Wert.
        (
            "large-empty-own",
            card("card", "summary_large_image")
                + &card("title", "")
                + &card("image", " ")
                + &og("title", "T")
                + &og("image", img),
        ),
        ("player", player("")),
        ("app", card("card", "app") + &card("app:id:iphone", "123")),
        (
            "app-play",
            card("card", "app") + &card("app:id:googleplay", "test.app"),
        ),
        (
            "case",
            card("card", "Summary_Large_Image") + &og("title", "T") + &og("image", img),
        ),
    ];
    let incomplete = [
        ("summary-bare", card("card", "summary")),
        (
            "summary-image",
            card("card", "summary") + &card("image", img),
        ),
        (
            "large-no-image",
            card("card", "summary_large_image") + &og("title", "T"),
        ),
        (
            "large-no-title",
            card("card", "summary_large_image") + &og("image", img),
        ),
        ("player-no-title", player("title")),
        ("player-no-player", player("player")),
        ("player-no-width", player("player:width")),
        ("player-no-height", player("player:height")),
        (
            "app-bare",
            card("card", "app") + &og("title", "T") + &og("image", img),
        ),
        (
            "app-name-only",
            card("card", "app") + &card("app:name:iphone", "App"),
        ),
        (
            "app-empty-id",
            card("card", "app") + &card("app:id:iphone", ""),
        ),
    ];
    let mut s = Site::new();
    for (name, head) in complete.iter().chain(&incomplete) {
        s.page(name, head, "");
    }
    let c = s.crawl(&config()).await;
    assert_eq!(
        c.pages(TAB, CARD_INCOMPLETE),
        incomplete.iter().map(|p| p.0.to_string()).collect()
    );
    assert!(c.pages(TAB, CARD_MISSING).is_empty());
    assert!(
        c.pages(TAB, CARD_INVALID).is_empty(),
        "Vergleich ohne Groß-/Kleinschreibung"
    );
    for (name, _) in &complete {
        assert_eq!(c.text(TAB, name, "Missing Card Properties"), "", "{name}");
    }
    for (name, _) in &incomplete {
        assert_ne!(c.text(TAB, name, "Missing Card Properties"), "", "{name}");
    }
    assert_eq!(
        c.text(TAB, "large-no-image", "Missing Card Properties"),
        "image"
    );
}

// spec: TECH-322
// acceptance: independent
#[tokio::test]
async fn missing_and_invalid_card_types_are_not_rated_for_completeness() {
    let mut s = Site::new();
    s.page("none", &og_full("http://site.test/a.png"), "")
        .page("empty", &(card("card", "") + &og("title", "T")), "")
        .page("large", &card("card", "large"), "")
        .page(
            "gallery",
            &(card("card", "gallery") + &og("title", "T")),
            "",
        )
        // Der erste Wert gilt, auch wenn der zweite gültig wäre.
        .page(
            "first-invalid",
            &(card("card", "photo") + &card("card", "summary")),
            "",
        );
    let c = s.crawl(&config()).await;
    assert_eq!(c.pages(TAB, CARD_MISSING), set(&["empty", "none"]));
    assert_eq!(
        c.pages(TAB, CARD_INVALID),
        set(&["first-invalid", "gallery", "large"])
    );
    assert!(c.pages(TAB, CARD_INCOMPLETE).is_empty());
    assert_eq!(c.text(TAB, "large", "Missing Card Properties"), "");
}
