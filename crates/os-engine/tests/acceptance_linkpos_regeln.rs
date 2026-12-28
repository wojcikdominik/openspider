//! Unabhängige Abnahme INTEG-085, Teil 1: welche Links eine Regel „Nicht verfolgen“ trifft und welche Anfragen dadurch ausbleiben.
//! Geprüft am Request-Log der Testsite und an den gespeicherten Links. Erwartungen nur aus `docs/spec/04-custom-integrations.md`
//! (INTEG-080 … 085 mit Klarstellung vom 29.12.2026) und `docs/spec/01-crawl.md` (CRAWL-038, 045, 056, 109, 110).
// acceptance: independent

mod acceptance_linkpos_support;

use std::collections::{BTreeMap, BTreeSet};

use acceptance_linkpos_support::*;
use os_model::CrawlConfig;

const START: &str = "http://shop.test/";
const SITE: &str = "http://site.test/";
/// Seiten des Shops, die ohne Filter- und Footer-Links erreichbar sind.
const PAGES: [&str; 8] = [
    "shop.test/",
    "shop.test/schuhe",
    "shop.test/hosen",
    "shop.test/sale?farbe=rot",
    "shop.test/sale?farbe=rot&groesse=m",
    "shop.test/ratgeber",
    "shop.test/mega/1",
    "shop.test/mega/2",
];
const FOOTER_ONLY: [&str; 3] = [
    "shop.test/nur-footer",
    "shop.test/land/at",
    "shop.test/land/ch",
];
const PARTNER: &str = "extern.test/partner";

async fn shop(cfg: &CrawlConfig) -> (Site, Crawl) {
    let site = shop_site().await;
    let crawl = site.spider(cfg, START).await;
    (site, crawl)
}

/// Angefragte Filter-URLs: (nur Farbe, Farbe und Größe).
fn facets(asked: &BTreeSet<String>) -> (usize, usize) {
    let all: Vec<&String> = asked
        .iter()
        .filter(|u| u.starts_with("shop.test/schuhe?") || u.starts_with("shop.test/hosen?"))
        .collect();
    let combined = all.iter().filter(|u| u.contains("groesse")).count();
    (all.len() - combined, combined)
}

fn facet_rule() -> os_model::LinkPositionExclude {
    by_position("Keine Filter", &["Facets"])
}

// spec: INTEG-085
// acceptance: independent
// Vergleichsgrundlage: Ohne Regel wird jede Adresse der Fixture angefragt.
#[tokio::test]
async fn without_rules_everything_is_requested() {
    let (site, crawl) = shop(&config(vec![])).await;
    let asked = site.asked();
    for u in PAGES.iter().chain(&FOOTER_ONLY).chain([&PARTNER]) {
        assert!(asked.contains(*u), "{u}");
    }
    assert_eq!(facets(&asked), (16, 64));
    assert!(crawl.rows().iter().all(|r| r.rule.is_none()));
    assert_eq!(crawl.total(), 0);
}

// spec: INTEG-085
// spec: CRAWL-056
// acceptance: independent
// Kriterien 1 und 5: nur im Footer verlinkt → nicht angefragt und nicht in den Tabellen; Footer und Content → gecrawlt. Jeder
// interne Footer-Link nennt die Regel, `Follow` bleibt wahr, Pfad und Position bleiben gespeichert.
#[tokio::test]
async fn targets_only_in_the_footer_are_neither_requested_nor_listed() {
    let (site, crawl) = shop(&config(vec![footer()])).await;
    let asked = site.asked();
    let tables = crawl.tables();
    for u in FOOTER_ONLY {
        assert!(!asked.contains(u), "{u}");
        assert!(!tables.contains_key(&format!("http://{u}")), "{u}");
    }
    assert!(asked.contains("shop.test/beides"));
    assert_eq!(tables["http://shop.test/beides"], Some(200));
    for u in PAGES {
        assert!(asked.contains(u), "{u}");
    }

    let rows = crawl.rows();
    let (mut hit, mut external) = (0, 0);
    for r in rows.iter().filter(|r| r.kind == "Hyperlink") {
        let in_footer = r.path.as_deref().unwrap().contains("/footer[1]/");
        assert_eq!(
            r.position.as_deref() == Some("Footer"),
            in_footer,
            "Voraussetzung: {r:?}"
        );
        let internal = r.target.starts_with("http://shop.test/");
        let want = (in_footer && internal).then(|| "Kein Footer".to_string());
        assert_eq!(r.rule, want, "{r:?}");
        assert!(r.follow, "{r:?}");
        hit += u64::from(r.rule.is_some());
        external += u64::from(in_footer && !internal);
    }
    // Je Seite mit Footer vier interne und ein externer Footer-Link; alle Links bleiben gespeichert.
    assert_eq!(hit, 4 * external);
    assert_eq!(crawl.total(), hit);
}

// spec: INTEG-085
// spec: INTEG-082
// acceptance: independent
// Kriterium 2: eigene Position `Facets`.
#[tokio::test]
async fn a_custom_position_keeps_all_forty_filter_urls_away() {
    let (site, crawl) = shop(&with_facets(config(vec![facet_rule()]))).await;
    let asked = site.asked();
    assert_eq!(facets(&asked), (0, 0));
    for u in PAGES.iter().chain(&FOOTER_ONLY) {
        assert!(asked.contains(*u), "{u}");
    }
    let per_page = |page: &str| {
        crawl
            .rows()
            .iter()
            .filter(|r| r.source == page && r.rule.as_deref() == Some("Keine Filter"))
            .count()
    };
    assert_eq!(per_page("http://shop.test/schuhe"), 40);
    assert_eq!(per_page("http://shop.test/hosen"), 40);
    assert_eq!(crawl.total(), 80);
}

// spec: INTEG-085
// spec: CRAWL-109
// acceptance: independent
// Kriterium 3 und die Abgleichsemantik von CRAWL-109: Das Muster deckt die ganze Adresse ab; erst `scope.regex_partial_match`
// lässt Teilstücke genügen.
#[tokio::test]
async fn allow_url_follows_the_matching_semantics_of_include() {
    for (pattern, partial, want) in [
        (r".*\?farbe=[a-z]+", false, (16, 0)),
        (r"\?farbe=[a-z]+", false, (0, 0)),
        (r"\?farbe=[a-z]+", true, (16, 64)),
        (r"\?farbe=[a-z]+$", true, (16, 0)),
        (r".*\?FARBE=[a-z]+", false, (0, 0)),
        (r"(?i).*\?FARBE=[a-z]+", false, (16, 0)),
        (r".*/schuhe\?.*", false, (8, 32)),
        ("", false, (0, 0)),
        ("", true, (0, 0)),
    ] {
        let mut cfg = with_facets(config(vec![allowing(facet_rule(), pattern)]));
        cfg.scope.regex_partial_match = partial;
        let (site, crawl) = shop(&cfg).await;
        let asked = site.asked();
        assert_eq!(facets(&asked), want, "{pattern:?}, Teil: {partial}");
        // Ein erlaubtes Ziel nennt keine Regel.
        for r in crawl.rows().iter().filter(|r| r.rule.is_some()) {
            let followed = asked.contains(r.target.trim_start_matches("http://"));
            assert!(!followed, "{pattern:?}: {r:?}");
        }
    }
}

// spec: INTEG-085
// spec: CRAWL-109
// acceptance: independent
// „Abgeglichen wird gegen die vollständige, prozentkodierte URL.“
#[tokio::test]
async fn allow_url_sees_the_encoded_address() {
    let web = Web::default().page("/", "", &footer_links(&["/über", "/a b", "/c"]));
    for (pattern, want) in [
        (".*%C3%BC.*", vec!["site.test/%C3%BCber"]),
        (".*ü.*", vec![]),
        (".*%20.*", vec!["site.test/a%20b"]),
        (r"http://site\.test/c", vec!["site.test/c"]),
        ("/c", vec![]),
    ] {
        let site = web.start().await;
        site.spider(&config(vec![allowing(footer(), pattern)]), SITE)
            .await;
        let mut expected = set(&want);
        expected.insert("site.test/".into());
        assert_eq!(site.asked(), expected, "{pattern}");
    }
}

// spec: INTEG-085
// spec: INTEG-080
// acceptance: independent
// Kriterium 4 und Klarstellung: Teilstring des gespeicherten Pfads, case-sensitiv; der Geschwisterindex vor Attributen wird
// übergangen (`div#mega-menu` ist das zweite `div`).
#[tokio::test]
async fn a_path_substring_works_without_a_custom_position() {
    for (part, hit) in [
        ("div[@id='mega-menu']", true),
        ("div[2][@id='mega-menu']", true),
        ("[@id='mega-menu']/ul[1]/li", true),
        ("mega-menu", true),
        ("div[@id='Mega-Menu']", false),
        ("div[@id='mega']", false),
        ("DIV[@id='mega-menu']", false),
    ] {
        let (site, crawl) = shop(&config(vec![by_path("Mega", &[part])])).await;
        let asked = site.asked();
        for u in ["shop.test/mega/1", "shop.test/mega/2"] {
            assert_eq!(!asked.contains(u), hit, "{part}: {u}");
        }
        // Auch im Content der Startseite verlinkt.
        assert!(asked.contains("shop.test/ratgeber"), "{part}");
        assert!(asked.contains("shop.test/nur-footer"), "{part}");
        assert_eq!(crawl.total() > 0, hit, "{part}");
    }
}

// spec: INTEG-085
// acceptance: independent
// Klarstellung: „Bei Elementen mit ID und Klasse stehen beide hintereinander; `[@class='x']` allein trifft auch sie.“
#[tokio::test]
async fn id_and_class_stand_next_to_each_other_in_the_path() {
    let body = format!(
        "<div>x</div><div id=\"a\" class=\"x\">{}</div><div class=\"x\">{}</div><div class=\"x y\">{}</div>",
        links(&["/beide"]),
        links(&["/klasse"]),
        links(&["/zwei"])
    );
    let web = Web::default().page("/", "", &body);
    for (part, blocked) in [
        ("[@class='x']", vec!["/beide", "/klasse"]),
        ("div[@class='x']", vec!["/klasse"]),
        ("div[@id='a'][@class='x']", vec!["/beide"]),
        ("div[@id='a']", vec!["/beide"]),
        ("[@class='x", vec!["/beide", "/klasse", "/zwei"]),
    ] {
        let site = web.start().await;
        let crawl = site
            .spider(&config(vec![by_path("X", &[part])]), SITE)
            .await;
        for u in ["/beide", "/klasse", "/zwei"] {
            let hit = blocked.contains(&u);
            assert_eq!(!site.has(&format!("site.test{u}")), hit, "{part}: {u}");
            assert_eq!(crawl.rule_of("/", u).is_some(), hit, "{part}: {u}");
        }
    }
}

// spec: INTEG-085
// acceptance: independent
// „wenn seine Position in `positions` steht **oder** sein Pfad einen Teilstring enthält“; mehrere Regeln wirken nebeneinander, und die
// Ausnahme einer Regel schützt nicht vor einer anderen.
#[tokio::test]
async fn positions_and_paths_are_alternatives_and_rules_add_up() {
    let mut one = by_position("Beides in einer", &["Footer", "Header"]);
    one.path_contains = strings(&["mega-menu", "gibt-es-nicht"]);
    let (site, _) = shop(&config(vec![one])).await;
    let asked = site.asked();
    for u in FOOTER_ONLY.iter().chain(&["shop.test/mega/1"]) {
        assert!(!asked.contains(*u), "{u}");
    }

    let rules = vec![
        allowing(footer(), ".*/land/.*"),
        by_path("Mega", &["mega-menu"]),
        allowing(by_path("Fuß", &["footer"]), ".*/land/at"),
    ];
    let (site, crawl) = shop(&config(rules)).await;
    let asked = site.asked();
    assert!(asked.contains("shop.test/land/at"), "beide erlauben es");
    for u in [
        "shop.test/land/ch",
        "shop.test/nur-footer",
        "shop.test/mega/2",
    ] {
        assert!(!asked.contains(u), "{u}");
    }
    let name = |target: &str| {
        let hits: BTreeSet<Option<String>> = crawl
            .rows()
            .into_iter()
            .filter(|r| r.target == format!("http://shop.test{target}"))
            .map(|r| r.rule)
            .collect();
        assert_eq!(hits.len(), 1, "{target}: {hits:?}");
        hits.into_iter().next().unwrap()
    };
    assert_eq!(name("/land/ch").as_deref(), Some("Fuß"));
    assert_eq!(name("/mega/2").as_deref(), Some("Mega"));
    assert_eq!(name("/land/at"), None);
}

// spec: INTEG-085
// spec: INTEG-083
// acceptance: independent
// Kriterium 6: ohne gespeicherte Positionen dieselben Anfragen; Pfad und Position leer, `Position Rule` gefüllt wie mit Speicherung.
#[tokio::test]
async fn rules_work_the_same_without_stored_positions() {
    let rules = || {
        with_facets(config(vec![
            footer(),
            allowing(facet_rule(), r".*\?farbe=[a-z]+"),
            by_path("Mega", &["div[@id='mega-menu']"]),
        ]))
    };
    let (site, with) = shop(&rules()).await;
    let mut cfg = rules();
    cfg.link_positions.store = false;
    let (other, without) = shop(&cfg).await;
    assert_eq!(site.asked(), other.asked());
    let (stored, bare) = (with.rows(), without.rows());
    assert!(bare
        .iter()
        .all(|r| r.path.is_none() && r.position.is_none()));
    let strip = |rows: &[Row]| -> Vec<Row> {
        rows.iter()
            .cloned()
            .map(|r| Row {
                path: None,
                position: None,
                ..r
            })
            .collect()
    };
    assert_eq!(strip(&stored), bare);
    let names: BTreeSet<&str> = bare.iter().filter_map(|r| r.rule.as_deref()).collect();
    assert_eq!(
        names,
        BTreeSet::from(["Kein Footer", "Keine Filter", "Mega"])
    );
    assert_eq!(with.total(), without.total());
    assert_eq!(with.tables(), without.tables());
}

// spec: INTEG-085
// spec: CRAWL-045
// acceptance: independent
// Kriterium 7.
#[tokio::test]
async fn external_links_are_only_affected_with_scope_all() {
    let (site, crawl) = shop(&config(vec![footer()])).await;
    assert!(site.has(PARTNER));
    assert_eq!(crawl.tables()["http://extern.test/partner"], Some(200));

    let (site, crawl) = shop(&config(vec![everywhere(footer())])).await;
    assert!(site.site.requests().iter().all(|r| r.host == "shop.test"));
    assert!(!crawl.tables().contains_key("http://extern.test/partner"));
    let partner: Vec<Row> = crawl
        .rows()
        .into_iter()
        .filter(|r| r.target == "http://extern.test/partner")
        .collect();
    assert!(!partner.is_empty());
    assert!(partner
        .iter()
        .all(|r| r.follow && r.rule.as_deref() == Some("Kein Footer")));
    for u in FOOTER_ONLY {
        assert!(!site.has(u), "`all` schließt interne Links ein: {u}");
    }

    // `allow_url` gilt auch für externe Ziele.
    let rule = allowing(everywhere(footer()), r"http://extern\.test/.*");
    let (site, _) = shop(&config(vec![rule])).await;
    assert!(site.has(PARTNER));
}

// spec: INTEG-085
// spec: CRAWL-110
// spec: CRAWL-109
// acceptance: independent
// Kriterium 8 und Klarstellung: Exclude und Include gehen vor; ein von ihnen ausgeschlossener Link nennt keine Regel und zählt nicht.
#[tokio::test]
async fn include_and_exclude_come_first() {
    let web = || {
        Web::default().page(
            "/",
            "",
            &(main_links(&["/blog/offen"])
                + &footer_links(&["/blog/zu", "/blog/regel", "/shop/x"])),
        )
    };
    // allow_url passt, Exclude auch.
    let mut cfg = config(vec![allowing(footer(), ".*")]);
    cfg.scope.exclude = strings(&[".*/blog/zu"]);
    let site = web().start().await;
    site.spider(&cfg, SITE).await;
    assert_eq!(
        site.asked(),
        set(&[
            "site.test/",
            "site.test/blog/offen",
            "site.test/blog/regel",
            "site.test/shop/x"
        ])
    );

    // Regel und Exclude treffen beide.
    let mut cfg = config(vec![footer()]);
    cfg.scope.exclude = strings(&[".*/blog/zu"]);
    let site = web().start().await;
    let crawl = site.spider(&cfg, SITE).await;
    assert_eq!(site.asked(), set(&["site.test/", "site.test/blog/offen"]));
    assert_eq!(crawl.rule_of("/", "/blog/zu"), None);
    assert_eq!(
        crawl.rule_of("/", "/blog/regel").as_deref(),
        Some("Kein Footer")
    );
    assert_eq!(crawl.total(), 2);

    // Include lässt nur /blog/ zu.
    let mut cfg = config(vec![footer()]);
    cfg.scope.include = strings(&[".*/blog/.*"]);
    let site = web().start().await;
    let crawl = site.spider(&cfg, SITE).await;
    assert_eq!(site.asked(), set(&["site.test/", "site.test/blog/offen"]));
    assert_eq!(crawl.rule_of("/", "/shop/x"), None);
    assert_eq!(
        crawl.rule_of("/", "/blog/zu").as_deref(),
        Some("Kein Footer")
    );
    assert_eq!(crawl.total(), 2);
}

// spec: INTEG-085
// spec: CRAWL-056
// acceptance: independent
// „Bei `nofollow` nennt die Spalte trotzdem die Regel.“ `Follow` beschreibt weiter das `rel`-Attribut; „nofollow folgen“ hebt die Regel
// nicht auf.
#[tokio::test]
async fn nofollow_and_rule_together() {
    let body = "<main><a href=\"/nf-main\" rel=\"nofollow\">1</a></main>\
                <footer><a href=\"/nf-fuss\" rel=\"nofollow\">2</a><a href=\"/fuss\">3</a></footer>";
    let web = Web::default().page("/", "", body);
    for follow in [false, true] {
        let mut cfg = config(vec![footer()]);
        cfg.spider.follow_internal_nofollow = follow;
        let site = web.start().await;
        let crawl = site.spider(&cfg, SITE).await;
        let want: &[&str] = if follow {
            &["site.test/", "site.test/nf-main"]
        } else {
            &["site.test/"]
        };
        assert_eq!(site.asked(), set(want), "Folgen: {follow}");
        let seen: BTreeMap<String, (bool, Option<String>)> = crawl
            .rows()
            .into_iter()
            .map(|r| (r.target, (r.follow, r.rule)))
            .collect();
        let rule = Some("Kein Footer".to_string());
        assert_eq!(seen["http://site.test/nf-main"], (false, None));
        assert_eq!(seen["http://site.test/nf-fuss"], (false, rule.clone()));
        assert_eq!(seen["http://site.test/fuss"], (true, rule));
    }
}

// spec: INTEG-085
// spec: CRAWL-038
// spec: CRAWL-045
// acceptance: independent
// Klarstellung: Ein Schalter „Crawlen aus“ behält Vorrang: Das Ziel steht wie ohne Regel ohne Statuscode in den Tabellen, der Link
// nennt keine Regel.
#[tokio::test]
async fn crawl_switches_keep_their_precedence() {
    let web = Web::default().page(
        "/",
        "",
        &footer_links(&["/fuss", "http://extern.test/partner"]),
    );
    let mut cfg = config(vec![everywhere(footer())]);
    cfg.spider.external = STORE_ONLY;
    let site = web.start().await;
    let crawl = site.spider(&cfg, SITE).await;
    assert_eq!(site.asked(), set(&["site.test/"]));
    assert_eq!(crawl.rule_of("/", "http://extern.test/partner"), None);
    assert_eq!(crawl.rule_of("/", "/fuss").as_deref(), Some("Kein Footer"));
    assert_eq!(
        crawl.tables(),
        BTreeMap::from([
            (SITE.to_string(), Some(200)),
            ("http://extern.test/partner".to_string(), None)
        ])
    );

    let mut cfg = config(vec![footer()]);
    cfg.spider.internal = STORE_ONLY;
    let site = web.start().await;
    let crawl = site.spider(&cfg, SITE).await;
    assert_eq!(crawl.rule_of("/", "/fuss"), None);
    assert_eq!(crawl.tables()["http://site.test/fuss"], None);
    assert_eq!(crawl.total(), 0);
}

// spec: INTEG-085
// acceptance: independent
// „Betroffen sind nur Hyperlinks (`<a>`, `<area>`)“: Ressourcen, Canonicals, hreflang, Paginierung, Weiterleitungen und Sitemap-Einträge
// führen weiter zu ihren Zielen, auch wenn dieselben Adressen im Footer verlinkt sind.
#[tokio::test]
async fn only_hyperlinks_are_affected() {
    let head = "<link rel=\"canonical\" href=\"/kanon\"><link rel=\"next\" href=\"/seite-2\">\
                <link rel=\"alternate\" hreflang=\"en\" href=\"/en\">";
    let body = main_links(&["/weiter"])
        + "<footer><img src=\"/logo.png\" alt=\"\"><iframe src=\"/rahmen\"></iframe><script src=\"/f.js\"></script>"
        + &links(&[
            "/kanon", "/seite-2", "/en", "/ziel", "/karte", "/rahmen", "/logo.png", "/nur-link",
        ])
        + "<map name=\"m\"><area href=\"/area\" alt=\"A\"></map></footer>";
    let web = Web::default()
        .text(
            "site.test",
            "/robots.txt",
            "text/plain",
            "User-agent: *\nDisallow:\nSitemap: http://site.test/sitemap.xml\n",
        )
        .text(
            "site.test",
            "/sitemap.xml",
            "application/xml",
            "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\"><url><loc>http://site.test/karte</loc></url></urlset>",
        )
        .page("/", head, &body)
        .route("site.test", "/weiter", "status = 301\nlocation = \"/ziel\"")
        .route("site.test", "/logo.png", "png_size = 200")
        .text("site.test", "/f.js", "text/javascript", "1;")
        .page("/ziel", "", "")
        .page("/kanon", "", "")
        .page("/seite-2", "", "")
        .page("/en", "", "")
        .page("/karte", "", "")
        .page("/rahmen", "", "")
        .page("/nur-link", "", "")
        .page("/area", "", "");
    let site = web.start().await;
    let mut cfg = config(vec![by_path("Alles im Fuß", &["footer"])]);
    cfg.spider.hreflang = ON;
    cfg.spider.pagination = ON;
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.auto_discover_robots = true;
    let crawl = site.spider(&cfg, SITE).await;
    let asked = site.asked();
    for u in [
        "/kanon",
        "/seite-2",
        "/en",
        "/weiter",
        "/ziel",
        "/karte",
        "/rahmen",
        "/logo.png",
        "/f.js",
    ] {
        assert!(asked.contains(&format!("site.test{u}")), "{u}: {asked:?}");
    }
    for u in ["/nur-link", "/area"] {
        assert!(!asked.contains(&format!("site.test{u}")), "{u}");
        assert_eq!(
            crawl.rule_of("/", u).as_deref(),
            Some("Alles im Fuß"),
            "{u}"
        );
    }
    for r in crawl.rows() {
        assert!(r.rule.is_none() || r.kind == "Hyperlink", "{r:?}");
    }
    assert_eq!(crawl.total(), 9, "acht `<a>` und ein `<area>`");
}

// spec: INTEG-085
// spec: CRAWL-028
// acceptance: independent
// Die Start-URL und die Einträge einer Liste bleiben unberührt; für die Links der Listenseiten gilt die Regel.
#[tokio::test]
async fn start_and_list_urls_are_never_affected() {
    let web = Web::default()
        .page("/", "", &footer_links(&["/", "/a", "/b", "/fuss"]))
        .page(
            "/a",
            "",
            &(main_links(&["/inhalt"]) + &footer_links(&["/", "/b", "/fuss"])),
        )
        .page("/b", "", "")
        .page("/inhalt", "", "")
        .page("/fuss", "", "");
    let site = web.start().await;
    let crawl = site.spider(&config(vec![footer()]), SITE).await;
    assert_eq!(site.asked(), set(&["site.test/"]));
    assert_eq!(
        crawl.tables(),
        BTreeMap::from([(SITE.to_string(), Some(200))])
    );

    for depth in [0, 1] {
        let mut cfg = os_engine::list_input::list_config(config(vec![footer()]));
        cfg.limits.max_depth = Some(depth);
        let site = web.start().await;
        let source = os_engine::CrawlSource::List {
            items: strings(&["http://site.test/a", "http://site.test/b"]),
            label: "liste".into(),
        };
        let crawl = site.run(&cfg, source).await;
        let want: &[&str] = if depth == 0 {
            &["site.test/a", "site.test/b"]
        } else {
            &["site.test/a", "site.test/b", "site.test/inhalt"]
        };
        assert_eq!(site.asked(), set(want), "Tiefe {depth}");
        assert_eq!(crawl.depth("http://site.test/b"), Some(0));
        assert!(!crawl.tables().contains_key("http://site.test/fuss"));
    }
}
