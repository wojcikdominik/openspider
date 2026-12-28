//! Unabhängige Abnahme der vier neuen Prüfungen: Bild-Filter „Missing Title Attribute“ (02 ONPAGE-182), Hreflang
//! „Self Reference Only“ (03 TECH-090) und „Hreflang Language Differs From HTML Lang“ (TECH-091), Links „Pages With Empty
//! Anchor Tags“ (TECH-147); dazu die Einstufungen aller neuen Einträge (05 UI-063). Erwartungen ausschließlich aus der Spec.
// acceptance: independent

#[path = "acceptance_social_support/mod.rs"]
mod support;

use std::collections::BTreeSet;

use os_analyze::details::{detail_source, DetailKind, DetailReq};
use os_analyze::issues::{entry_for, raw_texts, Issues, Lang};
use os_analyze::views::filter_counts;
use os_model::{CrawlConfig, IssuePriority, IssueType, UrlId};
use os_store::queries::app_support::{selected_links, LinkSelection};
use os_store::queries::PageReq;
use support::*;

const TITLE: &str = "Missing Title Attribute";
const SELF_ONLY: &str = "Self Reference Only";
const NO_SELF: &str = "Missing Self Reference";
const LANG: &str = "Hreflang Language Differs From HTML Lang";
const EMPTY: &str = "Pages With Empty Anchor Tags";

fn id_of(c: &Crawled, address: &str) -> UrlId {
    UrlId(
        c.file()
            .conn()
            .query_row("SELECT id FROM urls WHERE url = ?1", [address], |r| {
                r.get(0)
            })
            .unwrap_or_else(|e| panic!("{address}: {e}")),
    )
}

// ---------------------------------------------------------------------------------------------------
// ONPAGE-182

fn image_site() -> Site {
    let mut s = Site::new();
    for name in [
        "ohne", "mit", "leer", "leerraum", "gemischt", "nur-link", "srcset", "source", "bild",
        "am-link",
    ] {
        s.file(&format!("{name}.png"), &png(10, 10));
    }
    s.page("eins", "", concat!(
        r#"<img src="/ohne.png" alt="A">"#,
        r#"<img src="/mit.png" alt="A" title="Quelle: X">"#,
        r#"<img src="/leer.png" alt="A" title="">"#,
        r#"<img src="/leerraum.png" alt="A" title="   ">"#,
        r#"<img src="/gemischt.png" alt="A" title="Mit Titel">"#,
        r#"<a href="/nur-link.png">Bild</a>"#,
        r#"<picture><source srcset="/source.png" type="image/png"><img src="/bild.png" alt="P" title="Titel" srcset="/srcset.png 2x"></picture>"#,
        r#"<a href="/zwei.html" title="Titel am Link"><img src="/am-link.png" alt="A"></a>"#,
    ))
    .page("zwei", "", r#"<img src="/gemischt.png" alt="B">"#);
    s
}

// spec: ONPAGE-182
// acceptance: independent
#[tokio::test]
async fn images_without_title_are_found_per_instance_and_listed_per_url() {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.srcset = true;
    let c = image_site().crawl(&cfg).await;
    let all = c.hits("Images", "All");
    for name in ["nur-link.png", "srcset.png", "source.png"] {
        assert!(all.contains(name), "{name} ist als Bild bekannt: {all:?}");
    }
    let expected = set(&[
        "am-link.png",
        "gemischt.png",
        "leer.png",
        "leerraum.png",
        "ohne.png",
    ]);
    assert_eq!(c.hits("Images", TITLE), expected);

    let table = c.bulk("Images:Images Missing Title Attribute");
    let reference = c.bulk("Images:Images Missing Alt Text Inlinks");
    assert_eq!(table[0], reference[0], "Instanzspalten aus ONPAGE-181");
    let at = |name: &str| table[0].iter().position(|h| h == name).unwrap();
    let (from, to) = (at("From"), at("To"));
    let rows: Vec<(String, String)> = table[1..]
        .iter()
        .map(|r| (r[from].clone(), r[to].clone()))
        .collect();
    assert_eq!(rows.len(), 5, "{rows:?}");
    let mixed: Vec<&str> = rows
        .iter()
        .filter(|(_, to)| to.ends_with("/gemischt.png"))
        .map(|(from, _)| from.as_str())
        .collect();
    assert_eq!(mixed, ["http://site.test/zwei.html"]);
}

// spec: ONPAGE-182
// spec: ONPAGE-172
// acceptance: independent
#[tokio::test]
async fn image_details_show_the_title_of_the_instance() {
    let c = image_site().crawl(&CrawlConfig::default()).await;
    let (_, details) = detail_source(DetailKind::ImageInstances);
    let ids = [id_of(&c, "http://site.test/eins.html")];
    let params = serde_json::json!({ "title": true });
    let rows = details(
        c.file(),
        &c.cfg,
        &DetailReq {
            url_ids: &ids,
            params: &params,
            sort: &[],
            offset: 0,
            limit: 500,
        },
    )
    .unwrap();
    let at = |name: &str| {
        rows.columns
            .iter()
            .position(|(c, _)| c == name)
            .unwrap_or_else(|| panic!("Spalte {name} fehlt: {:?}", rows.columns))
    };
    let (to, title) = (at("To"), at("Title Attribute"));
    let titles = |name: &str| -> Vec<String> {
        rows.rows
            .iter()
            .filter(|r| display(&r[to]).ends_with(name))
            .map(|r| display(&r[title]))
            .collect()
    };
    assert_eq!(titles("/mit.png"), ["Quelle: X"]);
    assert_eq!(titles("/ohne.png"), [""]);
}

// spec: ONPAGE-182
// spec: UI-151
// acceptance: independent
#[tokio::test]
async fn the_title_finding_is_off_by_default_but_its_filter_works() {
    let c = image_site().crawl(&CrawlConfig::default()).await;
    let entry = entry_for("Images", TITLE).expect("Katalogeintrag");
    assert!(!entry.default_enabled);
    let issues = Issues::new(&c.cfg).from_counts(&filter_counts(c.file(), &c.cfg).unwrap());
    assert!(!issues.is_empty());
    assert!(
        !issues.iter().any(|i| i.id == entry.id),
        "nicht im Issues-Tab"
    );
    assert_eq!(count_of(c.file(), &c.cfg, "Images", TITLE).count, Some(5));

    let out = tempfile::tempdir().unwrap();
    let files = os_export::export_bulk(
        c.file(),
        &c.cfg,
        "Issues:All Issues",
        out.path(),
        os_export::Format::Csv,
    )
    .unwrap();
    for f in &files {
        let text = std::fs::read_to_string(&f.path).unwrap();
        assert!(
            !f.path.to_string_lossy().contains("missing_title_attribute") && !text.contains(TITLE),
            "{}",
            f.path.display()
        );
    }
}

// ---------------------------------------------------------------------------------------------------
// TECH-090 und TECH-091

fn alternate(code: &str, href: &str) -> String {
    format!("<link rel=\"alternate\" hreflang=\"{code}\" href=\"{href}\">")
}

fn own(name: &str) -> String {
    format!("http://site.test/{name}.html")
}

fn hreflang_config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.spider.hreflang.store = true;
    cfg
}

// spec: TECH-090
// spec: TECH-002
// acceptance: independent
#[tokio::test]
async fn self_reference_only_needs_a_self_reference_and_no_alternate() {
    let other = "http://site.test/de.html";
    let mut s = Site::new();
    s.page("self", &alternate("en", &own("self")), "")
        .page(
            "self-default",
            &(alternate("en", &own("self-default"))
                + &alternate("x-default", &own("self-default"))),
            "",
        )
        .page(
            "default-only",
            &alternate("x-default", &own("default-only")),
            "",
        )
        // Vergleich nach TECH-002: Groß-/Kleinschreibung des Hosts, Standardport, Fragment, relativ, leer.
        .page(
            "spelling",
            &alternate("en", "HTTP://SITE.test:80/spelling.html#oben"),
            "",
        )
        .page("relative", &alternate("en", "relative.html"), "")
        .page("empty-href", &alternate("en", ""), "")
        .page(
            "pair",
            &(alternate("en", &own("pair")) + &alternate("de", other)),
            "",
        )
        .page("alternate-only", &alternate("de", other), "")
        // `/x.html` und `/x.html?a=1` sind verschieden, also ein Alternate.
        .page(
            "query",
            &(alternate("en", &own("query")) + &alternate("de", "http://site.test/query.html?a=1")),
            "",
        )
        .page("none", "", "")
        .page("de", "", "");
    let c = s.crawl(&hreflang_config()).await;
    let only = c.pages("Hreflang", SELF_ONLY);
    assert_eq!(
        only,
        set(&[
            "default-only",
            "empty-href",
            "relative",
            "self",
            "self-default",
            "spelling"
        ])
    );
    let without = c.pages("Hreflang", NO_SELF);
    assert!(
        only.is_disjoint(&without),
        "TECH-082 und TECH-090 sind disjunkt"
    );
    assert!(without.contains("alternate-only"));
    assert!(!without.contains("none"));
}

// spec: TECH-090
// acceptance: independent
#[tokio::test]
async fn self_reference_only_joins_html_header_and_sitemap() {
    let mut s = Site::new();
    s.page("header-pair", &alternate("en", &own("header-pair")), "")
        .route(concat!(
            "path = \"/header-pair.html\"\n[route.headers]\n",
            "Link = '<http://site.test/de.html>; rel=\"alternate\"; hreflang=\"de\"'"
        ))
        .page("header-self", "", "")
        .route(concat!(
            "path = \"/header-self.html\"\n[route.headers]\n",
            "Link = '<http://site.test/header-self.html>; rel=\"alternate\"; hreflang=\"en\"'"
        ))
        .page("sitemap-pair", &alternate("en", &own("sitemap-pair")), "")
        .page("html-only", &alternate("en", &own("html-only")), "")
        .page("de", "", "")
        .file(
            "sitemap.xml",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
<url><loc>http://site.test/sitemap-pair.html</loc>
<xhtml:link rel="alternate" hreflang="de" href="http://site.test/de.html"/></url>
</urlset>"#,
        );
    let mut cfg = hreflang_config();
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.urls = vec!["http://site.test/sitemap.xml".into()];
    let c = s.crawl(&cfg).await;
    assert_eq!(
        c.pages("Hreflang", SELF_ONLY),
        set(&["header-self", "html-only"])
    );
}

// spec: TECH-091
// acceptance: independent
#[tokio::test]
async fn only_the_primary_language_of_self_code_and_html_lang_is_compared() {
    // (Seite, Attribute am `<html>`, Annotationen, im Filter)
    let own_code = |name: &str, code: &str| alternate(code, &own(name));
    let cases: Vec<(&str, &str, String, bool)> = vec![
        (
            "region",
            r#"lang="en-US""#,
            own_code("region", "en-GB"),
            false,
        ),
        (
            "differs",
            r#"lang="en""#,
            own_code("differs", "de-AT"),
            true,
        ),
        ("same", r#"lang="de""#, own_code("same", "de"), false),
        ("case", r#"lang="DE-at""#, own_code("case", "de-DE"), false),
        (
            "underscore",
            r#"lang="de_AT""#,
            own_code("underscore", "de"),
            false,
        ),
        (
            "underscore-differs",
            r#"lang="en_US""#,
            own_code("underscore-differs", "de"),
            true,
        ),
        (
            "script",
            r#"lang="zh-Hant-TW""#,
            own_code("script", "zh"),
            false,
        ),
        (
            "xml-lang",
            r#"xml:lang="fr""#,
            own_code("xml-lang", "fr"),
            false,
        ),
        (
            "xml-lang-differs",
            r#"xml:lang="de""#,
            own_code("xml-lang-differs", "fr"),
            true,
        ),
        (
            "lang-first",
            r#"lang="fr" xml:lang="de""#,
            own_code("lang-first", "fr"),
            false,
        ),
        (
            "lang-first-differs",
            r#"lang="de" xml:lang="fr""#,
            own_code("lang-first-differs", "fr"),
            true,
        ),
        ("no-lang", "", own_code("no-lang", "en"), false),
        (
            "empty-lang",
            r#"lang="""#,
            own_code("empty-lang", "en"),
            false,
        ),
        (
            "english",
            r#"lang="english""#,
            own_code("english", "en"),
            true,
        ),
        (
            "no-self",
            r#"lang="de""#,
            alternate("en", &own("same")),
            false,
        ),
        (
            "default-only",
            r#"lang="de""#,
            own_code("default-only", "x-default"),
            false,
        ),
        (
            "invalid-code",
            r#"lang="de""#,
            own_code("invalid-code", "qq-QQ1"),
            false,
        ),
        (
            "first-same",
            r#"lang="en""#,
            own_code("first-same", "en") + &own_code("first-same", "de"),
            false,
        ),
        (
            "first-differs",
            r#"lang="de""#,
            own_code("first-differs", "en") + &own_code("first-differs", "de"),
            true,
        ),
        ("no-hreflang", r#"lang="de""#, String::new(), false),
    ];
    let mut s = Site::new();
    for (name, attributes, head, _) in &cases {
        s.raw_page(
            name,
            &format!("<!doctype html><html {attributes}><head><title>{name}</title>{head}</head><body>x</body></html>"),
        );
    }
    let c = s.crawl(&hreflang_config()).await;
    let expected: BTreeSet<String> = cases
        .iter()
        .filter(|x| x.3)
        .map(|x| x.0.to_string())
        .collect();
    assert_eq!(c.pages("Hreflang", LANG), expected);
    for (page, column, value) in [
        ("region", "HTML Lang", "en-US"),
        ("region", "Hreflang Self Code", "en-GB"),
        ("english", "HTML Lang", "english"),
        ("no-lang", "HTML Lang", ""),
        ("no-self", "Hreflang Self Code", ""),
        ("first-differs", "Hreflang Self Code", "en"),
    ] {
        assert_eq!(c.text("Hreflang", page, column), value, "{page}/{column}");
    }
}

// ---------------------------------------------------------------------------------------------------
// TECH-147

// spec: TECH-147
// spec: TECH-135
// acceptance: independent
#[tokio::test]
async fn empty_link_elements_are_counted_per_element() {
    // (Seite, Rumpf, Anzahl leerer Elemente)
    let cases = [
        ("bare", r#"<a href="/x"></a>"#, 1),
        ("space", "<a href=\"/x\"> \n\t </a>", 1),
        (
            "alt-empty",
            r#"<a href="/x"><img src="/i.png" alt=""></a>"#,
            1,
        ),
        ("alt-missing", r#"<a href="/x"><img src="/i.png"></a>"#, 1),
        ("icon", r#"<a href="/x"><span class="icon"></span></a>"#, 1),
        ("comment", "<a href=\"/x\"><!-- Warenkorb --></a>", 1),
        ("aria", r#"<a href="/x" aria-label="Warenkorb"></a>"#, 1),
        ("title", r#"<a href="/x" title="Warenkorb"></a>"#, 1),
        ("external", r#"<a href="http://extern.test/"></a>"#, 1),
        ("nofollow", r#"<a href="/x" rel="nofollow"></a>"#, 1),
        ("excluded", r#"<a href="/ausgeschlossen/x"></a>"#, 1),
        ("twice", r#"<a href="/x"></a><a href="/x"></a>"#, 2),
        (
            "mixed",
            r#"<a href="/x"></a><a href="/x">Mehr</a><a href="http://extern.test/"> </a>"#,
            2,
        ),
        ("text", r#"<a href="/x">Mehr</a>"#, 0),
        (
            "nested-text",
            r#"<a href="/x"><span><b>Mehr</b></span></a>"#,
            0,
        ),
        (
            "alt",
            r#"<a href="/x"><img src="/i.png" alt="Logo"></a>"#,
            0,
        ),
        // Ein Bild mit Alt-Text genügt.
        (
            "alt-second",
            r#"<a href="/x"><img src="/i.png" alt=""><img src="/i.png" alt="Logo"></a>"#,
            0,
        ),
        ("anchor", r#"<a name="oben"></a><a id="unten"></a>"#, 0),
        (
            "area",
            r#"<map name="m"><area shape="default" href="/x"></map>"#,
            0,
        ),
        ("none", "", 0),
    ];
    let mut s = Site::new();
    s.page("target", "", "").file("i.png", &png(10, 10));
    s.route("path = \"/x\"\nbody = \"<!doctype html><title>x</title>\"");
    for (name, body, _) in cases {
        s.page(name, "", body);
    }
    let mut cfg = CrawlConfig::default();
    cfg.scope.exclude = vec![".*/ausgeschlossen/.*".into()];
    let c = s.crawl(&cfg).await;
    let expected: BTreeSet<String> = cases
        .iter()
        .filter(|x| x.2 > 0)
        .map(|x| x.0.to_string())
        .collect();
    assert_eq!(c.hits("Links", EMPTY), expected);
    for (name, _, n) in cases {
        assert_eq!(
            c.text("Links", name, "Empty Anchor Tags"),
            n.to_string(),
            "{name}"
        );
    }

    // Untere Outlinks, Filteroption „Leeres Link-Element“: dieselbe Regel je Link.
    for (page, n) in [
        ("mixed", 2),
        ("twice", 2),
        ("text", 0),
        ("area", 0),
        ("aria", 1),
        ("alt", 0),
    ] {
        let selection = LinkSelection {
            url_ids: vec![id_of(&c, &own(page))],
            empty_anchor: true,
            ..LinkSelection::default()
        };
        let links = selected_links(c.file().conn(), &selection, &PageReq::new(0, 100)).unwrap();
        assert_eq!(links.total, n, "{page}");
    }
}

// ---------------------------------------------------------------------------------------------------
// Einstufungen

// spec: UI-063
// spec: ONPAGE-182
// spec: TECH-090
// spec: TECH-091
// spec: TECH-147
// spec: TECH-321
// spec: TECH-322
// spec: TECH-323
// acceptance: independent
#[test]
fn classifications_rules_and_texts_match_the_spec() {
    use IssuePriority::{Low, Medium};
    use IssueType::{Issue, Opportunity, Warning};
    let over = "Social Image Over {social.image_max_bytes} MB";
    let expected = [
        ("Images", TITLE, Opportunity, Low, "T-O2", "P-L1"),
        ("Hreflang", SELF_ONLY, Warning, Low, "T-W2", "P-L1"),
        ("Hreflang", LANG, Warning, Medium, "T-W2", "P-M1"),
        ("Links", EMPTY, Opportunity, Low, "T-O2", "P-L1"),
        (
            "Social",
            "Open Graph Missing",
            Opportunity,
            Low,
            "T-O2",
            "P-L2",
        ),
        (
            "Social",
            "Open Graph Incomplete",
            Issue,
            Low,
            "T-I2",
            "P-L2",
        ),
        (
            "Social",
            "Open Graph Relative URL",
            Issue,
            Low,
            "T-I2",
            "P-L2",
        ),
        (
            "Social",
            "Twitter Card Missing",
            Warning,
            Low,
            "T-W2",
            "P-L2",
        ),
        (
            "Social",
            "Twitter Card Invalid Type",
            Issue,
            Low,
            "T-I2",
            "P-L2",
        ),
        (
            "Social",
            "Twitter Card Incomplete",
            Issue,
            Low,
            "T-I2",
            "P-L2",
        ),
        ("Social", "Social Image Not 200", Issue, Low, "T-I1", "P-L2"),
        (
            "Social",
            "Social Image Unsupported Format",
            Warning,
            Low,
            "T-W2",
            "P-L2",
        ),
        (
            "Social",
            "Social Image Below Minimum Size",
            Warning,
            Low,
            "T-W2",
            "P-L2",
        ),
        (
            "Social",
            "Social Image Below Recommended Size",
            Opportunity,
            Low,
            "T-O1",
            "P-L2",
        ),
        ("Social", over, Warning, Low, "T-W2", "P-L2"),
    ];
    for (tab, filter, kind, priority, type_rule, priority_rule) in expected {
        let e = entry_for(tab, filter).unwrap_or_else(|| panic!("{tab}:{filter} fehlt"));
        assert_eq!(
            (
                e.issue_type,
                e.priority,
                e.type_rule.as_str(),
                e.priority_rule.as_str()
            ),
            (kind, priority, type_rule, priority_rule),
            "{tab}:{filter}"
        );
        assert_eq!(e.default_enabled, filter != TITLE, "{tab}:{filter}");
        let de = raw_texts(&e.doc_key, Lang::De).unwrap_or_else(|| panic!("{filter}: de"));
        let en = raw_texts(&e.doc_key, Lang::En).unwrap_or_else(|| panic!("{filter}: en"));
        for (d, n) in [(&de.what, &en.what), (&de.why, &en.why), (&de.fix, &en.fix)] {
            assert!(!d.trim().is_empty() && !n.trim().is_empty(), "{filter}");
            assert_ne!(d, n, "{filter}: Text nicht übersetzt");
        }
    }
}
