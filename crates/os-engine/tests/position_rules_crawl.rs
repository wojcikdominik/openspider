//! Links nach Position nicht verfolgen (INTEG-085) gegen die Shop-Fixture: Abrufe (Request-Log), Tabellen,
//! gespeicherte Regelnamen, Fortsetzen und gerendertes HTML.
use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use os_engine::testing::{crawl_fixture_with, site_fetcher, test_deps, FixtureCrawl};
use os_engine::{resume_crawl, start_crawl, CrawlRequest, CrawlSource, EngineError, Renderer};
use os_model::{
    CrawlConfig, LinkPositionExclude, LinkPositionRule, LinkPositionScope, RenderingMode, UrlId,
};
use os_render::{RenderError, RenderOpts, RenderedPage};
use os_store::{position_rules, CrawlFile, OpenMode};
use os_testsite::TestSite;

const SHOP: &str = "integ-link-positions/shop";
const START: &str = "http://shop.test/";

fn base() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg
}

fn footer() -> LinkPositionExclude {
    LinkPositionExclude {
        name: "Fußbereich".into(),
        positions: vec!["Footer".into()],
        ..Default::default()
    }
}

/// Eigene Position `Facets` (INTEG-082) vor den Standardregeln, dazu eine Regel darauf.
fn facets(allow_url: &str) -> CrawlConfig {
    let mut cfg = base();
    cfg.link_positions.rules.insert(
        0,
        LinkPositionRule {
            position: "Facets".into(),
            contains: vec!["facets".into()],
        },
    );
    cfg.link_positions.exclude = vec![LinkPositionExclude {
        name: "Filterleiste".into(),
        positions: vec!["Facets".into()],
        allow_url: allow_url.into(),
        ..Default::default()
    }];
    cfg
}

async fn crawl(cfg: CrawlConfig) -> FixtureCrawl {
    crawl_fixture_with(SHOP, START, cfg, test_deps()).await
}

/// Abgerufene Adressen ohne robots.txt, je Host mit Pfad und Query.
fn requested(site: &TestSite) -> BTreeSet<String> {
    site.requests()
        .iter()
        .filter(|r| r.path() != "/robots.txt")
        .map(|r| format!("{}{}", r.host, r.path_and_query))
        .collect()
}

fn asked(fx: &FixtureCrawl, target: &str) -> bool {
    requested(&fx.site).contains(target)
}

fn count(file: &CrawlFile, sql: &str) -> i64 {
    file.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn in_tables(fx: &FixtureCrawl, url: &str) -> bool {
    count(
        &fx.file,
        &format!("SELECT COUNT(*) FROM urls WHERE url = '{url}' AND in_tables = 1"),
    ) == 1
}

fn id(file: &CrawlFile, url: &str) -> UrlId {
    UrlId(count(
        file,
        &format!("SELECT id FROM urls WHERE url = '{url}'"),
    ))
}

/// Die Filteradressen der Fixture, die abgerufen wurden (die Farbe der Navigation gehört nicht dazu).
fn filters(site: &TestSite) -> BTreeSet<String> {
    requested(site)
        .into_iter()
        .filter(|u| u.contains("?farbe=") && !u.ends_with("farbe=weiss"))
        .collect()
}

// spec: INTEG-085
#[tokio::test]
async fn a_footer_rule_drops_targets_that_only_the_footer_reaches() {
    let all = crawl(base()).await;
    assert!(asked(&all, "shop.test/nur-footer.html"));
    assert!(asked(&all, "shop.test/land/at.html"));

    let mut cfg = base();
    cfg.link_positions.exclude = vec![footer()];
    let fx = crawl(cfg).await;
    for only in ["/nur-footer.html", "/land/at.html", "/land/ch.html"] {
        assert!(!asked(&fx, &format!("shop.test{only}")), "{only}");
        assert!(
            !in_tables(&fx, &format!("http://shop.test{only}")),
            "{only}"
        );
    }
    // Im Footer jeder Seite, dazu später im Inhalt einer Kategorie: Die Reihenfolge ist gleich.
    assert!(asked(&fx, "shop.test/versand.html"));
    assert!(in_tables(&fx, "http://shop.test/versand.html"));
    let reason: String = fx
        .file
        .conn()
        .query_row(
            "SELECT not_crawled_reason FROM urls WHERE url = 'http://shop.test/nur-footer.html'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reason, "position_rule");
}

// spec: INTEG-085, INTEG-082
#[tokio::test]
async fn a_custom_facets_position_keeps_all_forty_filter_links_out() {
    let all = crawl(base()).await;
    assert_eq!(filters(&all.site).len(), 40);

    let fx = crawl(facets("")).await;
    assert_eq!(filters(&fx.site), BTreeSet::new());
    // Dieselbe URL-Form aus der Navigation wird gecrawlt.
    for page in ["/schuhe.html", "/hosen.html", "/schuhe.html?farbe=weiss"] {
        assert!(asked(&fx, &format!("shop.test{page}")), "{page}");
    }
}

// spec: INTEG-085, CRAWL-109
#[tokio::test]
async fn allow_url_follows_the_first_filter_level_only() {
    let fx = crawl(facets(r".*\?farbe=[a-z]+")).await;
    let followed = filters(&fx.site);
    assert_eq!(followed.len(), 8, "{followed:?}");
    assert!(followed.iter().all(|u| !u.contains("groesse")));
    assert!(!in_tables(
        &fx,
        "http://shop.test/schuhe.html?farbe=rot&groesse=m"
    ));
    // Teilabgleich wie bei Include: Dasselbe Muster trifft dann auch die Kombinationen.
    let mut partial = facets(r"\?farbe=[a-z]+");
    partial.scope.regex_partial_match = true;
    assert_eq!(filters(&crawl(partial).await.site).len(), 40);
}

// spec: INTEG-085
#[tokio::test]
async fn a_path_substring_works_without_a_custom_position() {
    let mut cfg = base();
    cfg.link_positions.exclude = vec![LinkPositionExclude {
        name: "Mega-Menü".into(),
        path_contains: vec!["div[@id='mega-menu']".into()],
        ..Default::default()
    }];
    let fx = crawl(cfg).await;
    assert!(!requested(&fx.site)
        .iter()
        .any(|u| u.starts_with("shop.test/marken/")));
    assert!(asked(&fx, "shop.test/hosen.html"));
}

// spec: INTEG-085
#[tokio::test]
async fn unfollowed_links_keep_their_row_with_the_rule_name_and_the_follow_value() {
    let mut cfg = base();
    cfg.link_positions.exclude = vec![footer()];
    let fx = crawl(cfg).await;
    let start = id(&fx.file, START);
    let rules = position_rules::of_source(fx.file.conn(), start).unwrap();
    let raw: Vec<_> = rules.iter().map(|(raw, _)| raw.as_str()).collect();
    assert_eq!(
        raw,
        [
            "/land/at.html",
            "/land/ch.html",
            "/impressum.html",
            "/nur-footer.html",
            "/versand.html"
        ]
    );
    assert!(rules.iter().all(|(_, name)| name == "Fußbereich"));
    // `Follow` beschreibt weiter das rel-Attribut.
    let follow = |raw: &str| {
        count(
            &fx.file,
            &format!(
                "SELECT follow FROM links WHERE source_id = {} AND target_raw = '{raw}' LIMIT 1",
                start.0
            ),
        )
    };
    assert_eq!(follow("/land/at.html"), 1);
    assert_eq!(follow("/impressum.html"), 0);
    let total = position_rules::total(fx.file.conn()).unwrap() as i64;
    let rows = count(
        &fx.file,
        "SELECT COUNT(*) FROM links WHERE link_type = 'Hyperlink' AND link_position = 'Footer' AND target_raw LIKE '/%'",
    );
    assert_eq!(total, rows);
}

// spec: INTEG-085, INTEG-083
#[tokio::test]
async fn the_rule_works_and_is_recorded_without_stored_positions() {
    let mut cfg = facets("");
    cfg.link_positions.exclude.push(footer());
    let on = crawl(cfg.clone()).await;
    cfg.link_positions.store = false;
    let off = crawl(cfg).await;
    assert_eq!(requested(&on.site), requested(&off.site));
    assert_eq!(
        count(
            &off.file,
            "SELECT COUNT(*) FROM links WHERE link_path IS NOT NULL OR link_position IS NOT NULL"
        ),
        0
    );
    let page = "http://shop.test/schuhe.html";
    let named =
        |fx: &FixtureCrawl| position_rules::of_source(fx.file.conn(), id(&fx.file, page)).unwrap();
    assert_eq!(named(&off).len(), 45);
    assert_eq!(named(&on), named(&off));
    // Ohne Pfade gibt es keine Vorschau, mit Pfaden stimmt sie mit dem Crawl überein.
    let cancel = os_model::CancelToken::new();
    let preview = |fx: &FixtureCrawl| {
        os_engine::position_rules::preview(&fx.file, &fx.file.config().unwrap(), &cancel).unwrap()
    };
    assert_eq!(preview(&off), None);
    let hits = preview(&on).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(
        hits.iter().sum::<u64>(),
        position_rules::total(on.file.conn()).unwrap()
    );
}

// spec: INTEG-085, CRAWL-045
#[tokio::test]
async fn external_footer_links_are_only_dropped_with_scope_all() {
    let partner = "extern.test/partner.html";
    let mut cfg = base();
    cfg.link_positions.exclude = vec![footer()];
    let internal = crawl(cfg.clone()).await;
    assert!(asked(&internal, partner));
    cfg.link_positions.exclude[0].scope = LinkPositionScope::All;
    let all = crawl(cfg).await;
    assert!(!asked(&all, partner));
    assert!(!in_tables(&all, "http://extern.test/partner.html"));
}

// spec: INTEG-085, CRAWL-110
#[tokio::test]
async fn an_excluded_target_stays_excluded_when_allow_url_matches() {
    let mut cfg = facets(r".*\?farbe=[a-z]+");
    cfg.scope.exclude = vec![r".*farbe=rot.*".into()];
    let fx = crawl(cfg).await;
    assert_eq!(filters(&fx.site).len(), 7);
    assert!(!asked(&fx, "shop.test/schuhe.html?farbe=rot"));
}

// spec: INTEG-085, CRAWL-109, CRAWL-110, CRAWL-038
// Hat ein anderer Grund Vorrang, nennt der Link keine Regel; Spalte, Zähler und Vorschau meinen dieselben Links.
#[tokio::test]
async fn links_dropped_for_another_reason_name_no_rule_and_do_not_count() {
    let ruled = || {
        let mut cfg = base();
        cfg.link_positions.exclude = vec![footer()];
        cfg
    };
    let area = "http://shop.test/bereich/start.html";
    let mut exclude = ruled();
    exclude.scope.exclude = vec![".*/land/.*".into()];
    let mut include = ruled();
    include.scope.include = vec![".*/(schuhe|hosen|versand|impressum)[.]html".into()];
    let mut length = ruled();
    length.limits.max_url_length = "http://shop.test/impressum.html".len() as u32;
    let mut switch = ruled();
    switch.spider.internal.crawl = false;
    let mut folder = ruled();
    folder.scope.subfolder_only = true;
    folder.scope.crawl_outside_start_folder = false;
    // Je Seite fünf interne Footer-Links; `left` davon entscheidet die Regel.
    for (what, cfg, start, left) in [
        ("ohne", ruled(), START, 5),
        ("Exclude", exclude, START, 3),
        ("Include", include, START, 2),
        ("URL-Länge", length, START, 4),
        ("Schalter", switch, START, 0),
        ("Startordner", folder, area, 0),
    ] {
        let fx = crawl_fixture_with(SHOP, start, cfg.clone(), test_deps()).await;
        let conn = fx.file.conn();
        let pages = count(
            &fx.file,
            "SELECT COUNT(DISTINCT source_id) FROM links WHERE link_position = 'Footer'",
        );
        assert!(pages > 0, "{what}");
        let total = position_rules::total(conn).unwrap();
        assert_eq!(total, (left * pages) as u64, "{what}");
        let named = count(
            &fx.file,
            &format!(
                "SELECT COUNT(*) FROM links l WHERE ({}) IS NOT NULL",
                position_rules::RULE_SQL
            ),
        );
        assert_eq!(named as u64, total, "{what}");
        let other = count(
            &fx.file,
            &format!(
                "SELECT COUNT(*) FROM links l JOIN urls t ON t.id = l.target_id \
                 WHERE ({}) IS NOT NULL AND t.not_crawled_reason NOT IN ('position_rule', 'nofollow')",
                position_rules::RULE_SQL
            ),
        );
        assert_eq!(other, 0, "{what}");
        let preview =
            os_engine::position_rules::preview(&fx.file, &cfg, &os_model::CancelToken::new());
        assert_eq!(preview.unwrap(), Some(vec![total]), "{what}");
    }
}

// spec: INTEG-085, CRAWL-124
#[tokio::test]
async fn without_rules_nothing_is_added_to_the_crawl_file() {
    let fx = crawl(base()).await;
    assert!(!position_rules::relevant(&fx.file).unwrap());
    assert_eq!(
        count(
            &fx.file,
            "SELECT COUNT(*) FROM ext_keys WHERE key LIKE 'linkpos.excluded%'"
        ),
        0
    );
    let config: String = fx
        .file
        .conn()
        .query_row("SELECT osconfig FROM crawl_config", [], |r| r.get(0))
        .unwrap();
    let section = config.split("[link_positions]").nth(1).unwrap();
    assert!(!section.split("\n[").next().unwrap().contains("exclude"));
    assert!(!config.contains("[[link_positions.exclude]]"));
}

/// Startet auf einer eigenen Site mit höchstens `limit` Abrufen und setzt mit `then` bis zum Ende fort.
async fn interrupted(
    limit: u64,
    first: CrawlConfig,
    then: impl FnOnce(&mut CrawlConfig),
) -> (TestSite, CrawlFile, BTreeSet<String>, tempfile::TempDir) {
    let site = TestSite::start(SHOP).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shop.ospider");
    let deps = test_deps();
    let mut cfg = first;
    cfg.limits.max_urls = limit;
    start_crawl(
        site_fetcher(&site, &cfg, &deps),
        CrawlRequest {
            config: cfg.clone(),
            source: CrawlSource::Spider {
                start_url: START.into(),
            },
            file: path.clone(),
            project: "test".into(),
            name: "shop".into(),
        },
        deps.clone(),
    )
    .await
    .unwrap()
    .wait()
    .await
    .unwrap();
    let before = requested(&site);
    cfg.limits.max_urls = CrawlConfig::default().limits.max_urls;
    then(&mut cfg);
    resume_crawl(
        site_fetcher(&site, &cfg, &deps),
        path.clone(),
        Some(cfg),
        deps,
    )
    .await
    .unwrap()
    .wait()
    .await
    .unwrap();
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    (site, file, before, dir)
}

// spec: INTEG-085, CRAWL-125
#[tokio::test]
async fn a_resumed_crawl_requests_the_same_pages_as_an_uninterrupted_one() {
    let mut cfg = facets("");
    cfg.link_positions.exclude.push(footer());
    let whole = crawl(cfg.clone()).await;
    for limit in [1, 3] {
        let (site, file, before, _dir) = interrupted(limit, cfg.clone(), |_| {}).await;
        assert!(before.len() < requested(&site).len());
        assert_eq!(requested(&site), requested(&whole.site), "Limit {limit}");
        assert_eq!(
            position_rules::total(file.conn()).unwrap(),
            position_rules::total(whole.file.conn()).unwrap()
        );
    }
}

// spec: INTEG-085, CRAWL-126
#[tokio::test]
async fn rules_added_during_a_pause_apply_to_pages_parsed_afterwards() {
    // Die Startseite reiht die Footer-Ziele ein, bevor es die Regel gibt; sie bleiben in der Warteschlange.
    let (site, file, before, _dir) = interrupted(1, base(), |cfg| {
        *cfg = facets("");
        cfg.link_positions.exclude.push(footer());
    })
    .await;
    assert_eq!(before.len(), 1);
    assert!(requested(&site).contains("shop.test/nur-footer.html"));
    assert_eq!(filters(&site), BTreeSet::new());
    let of = |url: &str| position_rules::of_source(file.conn(), id(&file, url)).unwrap();
    assert!(of(START).is_empty());
    assert_eq!(of("http://shop.test/schuhe.html").len(), 45);
}

// spec: INTEG-085
#[tokio::test]
async fn an_invalid_pattern_is_refused_before_the_crawl_starts() {
    let site = TestSite::start(SHOP).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let deps = test_deps();
    let cfg = facets("(");
    assert!(cfg
        .validate()
        .errors
        .iter()
        .any(|e| e.path == "link_positions.exclude[0].allow_url"));
    let refused = start_crawl(
        site_fetcher(&site, &base(), &deps),
        CrawlRequest {
            config: cfg,
            source: CrawlSource::Spider {
                start_url: START.into(),
            },
            file: dir.path().join("shop.ospider"),
            project: "test".into(),
            name: "shop".into(),
        },
        deps,
    )
    .await;
    assert!(matches!(refused, Err(EngineError::Invalid(_))));
    assert_eq!(requested(&site), BTreeSet::new());
}

/// Liefert für die Startseite das gerenderte DOM der Fixture, sonst leere Seiten.
struct ShopDom;

impl Renderer for ShopDom {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _opts: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        const DOM: &str =
            include_str!("../../../tests/fixtures/integ-link-positions/shop/gerendert.html");
        const EMPTY: &str =
            "<!doctype html><html><head><title>x</title></head><body></body></html>";
        Box::pin(async move {
            Ok(RenderedPage {
                dom_html: if url == START { DOM } else { EMPTY }.into(),
                navigation_url: Some(url.into()),
                ..Default::default()
            })
        })
    }
}

// spec: INTEG-085, CRAWL-079
#[tokio::test]
async fn the_position_in_the_rendered_dom_decides() {
    let mut cfg = facets("");
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 0.0;
    cfg.rendering.screenshots.enabled = false;
    cfg.limits.max_depth = Some(1);
    cfg.link_positions.exclude.push(footer());
    let mut deps = test_deps();
    deps.renderer = Some(Arc::new(ShopDom));
    let fx = crawl_fixture_with(SHOP, START, cfg, deps).await;
    // Erst das Rendern erzeugt die Filterleiste auf der Startseite.
    assert!(!asked(&fx, "shop.test/hosen.html?farbe=rot"));
    // Im Quelltext nur im Footer, im gerenderten DOM auch im Inhalt.
    assert!(asked(&fx, "shop.test/versand.html"));
    assert!(!asked(&fx, "shop.test/nur-footer.html"));
    let rules = position_rules::of_source(fx.file.conn(), id(&fx.file, START)).unwrap();
    assert!(rules.contains(&("/hosen.html?farbe=rot".into(), "Filterleiste".into())));
    assert!(rules.contains(&("/nur-footer.html".into(), "Fußbereich".into())));
}
