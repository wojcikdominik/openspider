//! Unabhängige Abnahme INTEG-085, Teil 2: Reihenfolge der Links, Threads, Crawl-Tiefe, Linkzähler, Pause mit geänderten Regeln und die
//! nachträgliche Neuberechnung der Positionen (INTEG-082).
// acceptance: independent

mod acceptance_linkpos_support;

use acceptance_linkpos_support::*;
use os_engine::recompute;
use os_model::{CancelToken, CrawlConfig, LinkPositionRule};

const SITE: &str = "http://site.test/";

// spec: INTEG-085
// acceptance: independent
// Ein Ziel mit gesperrtem und freiem Link wird genau einmal angefragt, gleich welcher Link zuerst gefunden wird: auf derselben Seite,
// auf verschiedenen Seiten derselben Ebene und erst Ebenen später; mit einem und mit vielen Threads.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_open_link_is_enough_in_any_order() {
    let blocked = footer_links(&["/ziel"]);
    let open = main_links(&["/ziel"]);
    let two = |a: &str, b: &str| {
        Web::default()
            .page("/", "", &main_links(&["/a", "/b"]))
            .page("/a", "", a)
            .page("/b", "", b)
            .page("/ziel", "", "")
    };
    let sites = [
        (
            "gesperrt zuerst, eine Seite",
            1,
            Web::default()
                .page("/", "", &format!("{blocked}{open}"))
                .page("/ziel", "", ""),
        ),
        (
            "frei zuerst, eine Seite",
            1,
            Web::default()
                .page("/", "", &format!("{open}{blocked}"))
                .page("/ziel", "", ""),
        ),
        ("gesperrt zuerst, zwei Seiten", 2, two(&blocked, &open)),
        ("frei zuerst, zwei Seiten", 2, two(&open, &blocked)),
        (
            "gesperrt auf der Startseite, frei zwei Ebenen später",
            3,
            Web::default()
                .page("/", "", &(main_links(&["/a"]) + &blocked))
                .page("/a", "", &(main_links(&["/b"]) + &blocked))
                .page("/b", "", &open)
                .page("/ziel", "", &blocked),
        ),
    ];
    for (name, depth, web) in sites {
        for threads in [1, 8] {
            let mut cfg = config(vec![footer()]);
            cfg.speed.threads = threads;
            let site = web.start().await;
            let crawl = site.spider(&cfg, SITE).await;
            // `asked` prüft zugleich, dass keine Adresse doppelt angefragt wird.
            assert!(site.asked().contains("site.test/ziel"), "{name}, {threads}");
            assert_eq!(
                crawl.tables().get("http://site.test/ziel"),
                Some(&Some(200)),
                "{name}, {threads}"
            );
            assert_eq!(
                crawl.depth("http://site.test/ziel"),
                Some(depth),
                "Tiefe über gecrawlte Links: {name}, {threads}"
            );
            let rows = crawl.rows();
            for r in rows.iter().filter(|r| r.target.ends_with("/ziel")) {
                let hit = r.position.as_deref() == Some("Footer");
                assert_eq!(r.rule.is_some(), hit, "{name}, {threads}: {r:?}");
            }
        }
    }
}

/// Viele Seiten, die sich gegenseitig im Footer und nur teilweise im Content verlinken: Seite i verlinkt im Content 2i+1 und 2i+2 (bis
/// 60), im Footer alle Seiten bis 90. 61 bis 90 stehen nur im Footer.
fn mesh() -> Web {
    let all: Vec<String> = (0..=90).map(|i| format!("/s{i}")).collect();
    let foot: Vec<&str> = all.iter().map(String::as_str).collect();
    let foot = footer_links(&foot);
    let mut web = Web::default().page("/", "", &(main_links(&["/s0"]) + &foot));
    for i in 0..=90usize {
        let kids: Vec<&str> = [2 * i + 1, 2 * i + 2]
            .into_iter()
            .filter(|k| *k <= 60)
            .map(|k| all[k].as_str())
            .collect();
        // Mal steht der Footer im Quelltext vorn, mal hinten.
        let body = if i % 2 == 0 {
            format!("{foot}{}", main_links(&kids))
        } else {
            format!("{}{foot}", main_links(&kids))
        };
        web = web.page(&all[i], "", &body);
    }
    web
}

// spec: INTEG-085
// spec: CRAWL-005
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_threads_give_the_same_crawl_as_one() {
    let mut results = Vec::new();
    for threads in [1, 10, 10] {
        let mut cfg = config(vec![footer()]);
        cfg.speed.threads = threads;
        let site = mesh().start().await;
        let crawl = site.spider(&cfg, SITE).await;
        let asked = site.asked();
        assert_eq!(asked.len(), 62, "Start und /s0 bis /s60");
        for i in 61..=90 {
            assert!(!asked.contains(&format!("site.test/s{i}")), "/s{i}");
        }
        for i in 0..=60i64 {
            // Tiefe im Binärbaum plus eins für die Startseite.
            let depth = i64::from(63 - ((i + 1) as u64).leading_zeros()) + 1;
            assert_eq!(
                crawl.depth(&format!("http://site.test/s{i}")),
                Some(depth),
                "/s{i} mit {threads} Threads"
            );
        }
        assert_eq!(crawl.total(), 62 * 91);
        results.push((crawl.rows(), crawl.numbers(), crawl.tables()));
    }
    assert!(results[0] == results[1] && results[0] == results[2]);
}

// spec: INTEG-085
// spec: CRAWL-056
// spec: ONPAGE-015
// spec: TECH-130
// acceptance: independent
// „Ein betroffener Link wird wie ein nicht verfolgter nofollow-Link behandelt“: gleiche Anfragen, Tabellen, Tiefen und Linkzähler wie
// dieselbe Site mit `rel="nofollow"` an den Footer-Links; nur `Follow` und `Position Rule` unterscheiden sich.
#[tokio::test]
async fn a_blocked_link_counts_like_an_unfollowed_nofollow_link() {
    let web = |rel: &str| {
        let foot = format!(
            "<footer><a href=\"/ziel\"{rel}>1</a><a href=\"/ziel\"{rel}>2</a><a href=\"/nur\"{rel}>3</a><a href=\"/\"{rel}>4</a></footer>"
        );
        Web::default()
            .page("/", "", &(main_links(&["/a"]) + &foot))
            .page("/a", "", &(foot.clone() + &main_links(&["/b", "/b"])))
            .page("/b", "", &(main_links(&["/ziel"]) + &foot))
            .page("/ziel", "", "")
            .page("/nur", "", "")
    };
    for max_depth in [None, Some(3), Some(2)] {
        let mut rule = config(vec![footer()]);
        rule.limits.max_depth = max_depth;
        let mut plain = config(vec![]);
        plain.limits.max_depth = max_depth;
        let with_rule = web("").start().await;
        let by_rule = with_rule.spider(&rule, SITE).await;
        let with_rel = web(" rel=\"nofollow\"").start().await;
        let by_rel = with_rel.spider(&plain, SITE).await;
        assert_eq!(with_rule.asked(), with_rel.asked(), "{max_depth:?}");
        assert_eq!(by_rule.tables(), by_rel.tables(), "{max_depth:?}");
        assert_eq!(by_rule.numbers(), by_rel.numbers(), "{max_depth:?}");
        assert_eq!(
            with_rule.has("site.test/ziel"),
            max_depth != Some(2),
            "Tiefe 3 über /a und /b, nicht 1 über den Footer"
        );
        assert!(!with_rule.has("site.test/nur"));
        assert!(!by_rule.tables().contains_key("http://site.test/nur"));
        if max_depth.is_none() {
            // Je zwei Footer-Links von drei Seiten und ein Content-Link.
            let (depth, counts) = by_rule.numbers()["http://site.test/ziel"];
            assert_eq!(depth, Some(3));
            assert_eq!(counts[..2], [7, 3]);
        }
    }
}

/// `/` → /langsam und /zweite im Content, /wartet und /spaeter im Footer. /langsam hält den einzigen Thread, bis die Pause da ist.
fn phases() -> Web {
    Web::default()
        .page(
            "/",
            "",
            &(main_links(&["/langsam", "/zweite"]) + &footer_links(&["/wartet", "/spaeter"])),
        )
        .slow_page("/langsam", "", "", 700)
        .page(
            "/zweite",
            "",
            &(main_links(&["/dritte"]) + &footer_links(&["/neu", "/spaeter"])),
        )
        .page("/dritte", "", &footer_links(&["/neu", "/ganz-neu"]))
        .page("/wartet", "", "")
        .page("/spaeter", "", "")
        .page("/neu", "", "")
        .page("/ganz-neu", "", "")
}

// spec: INTEG-085
// spec: CRAWL-126
// acceptance: independent
// Regel in der Pause ergänzt: Bereits eingereihte URLs bleiben in der Warteschlange, danach geparste Seiten folgen der neuen Regel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rule_added_in_the_pause_applies_to_pages_parsed_afterwards() {
    let site = phases().start().await;
    let crawl = site.paused_at(&config(vec![]), "site.test/langsam").await;
    assert!(!site.has("site.test/zweite"), "Voraussetzung");
    let crawl = site
        .resumed(crawl, |c| c.link_positions.exclude = vec![footer()])
        .await;
    assert_eq!(
        site.asked(),
        set(&[
            "site.test/",
            "site.test/langsam",
            "site.test/zweite",
            "site.test/dritte",
            "site.test/wartet",
            "site.test/spaeter",
        ])
    );
    assert_eq!(crawl.rule_of("/", "/wartet"), None, "vor der Regel geparst");
    for (source, target) in [
        ("/zweite", "/neu"),
        ("/zweite", "/spaeter"),
        ("/dritte", "/neu"),
    ] {
        assert_eq!(
            crawl.rule_of(source, target).as_deref(),
            Some("Kein Footer"),
            "{source} -> {target}"
        );
    }
    assert_eq!(crawl.total(), 4);
}

// spec: INTEG-085
// spec: CRAWL-126
// acceptance: independent
// Gegenrichtung: Regel in der Pause entfernt. Vorher gesperrte Ziele kommen nur dazu, wenn eine später geparste Seite sie verlinkt; die
// Angabe an den alten Links bleibt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rule_removed_in_the_pause_frees_later_links_only() {
    let site = phases().start().await;
    let crawl = site
        .paused_at(&config(vec![footer()]), "site.test/langsam")
        .await;
    let crawl = site
        .resumed(crawl, |c| c.link_positions.exclude.clear())
        .await;
    let asked = site.asked();
    assert!(!asked.contains("site.test/wartet"), "nur auf / verlinkt");
    for u in ["/spaeter", "/neu", "/ganz-neu"] {
        assert!(asked.contains(&format!("site.test{u}")), "{u}");
    }
    assert_eq!(
        crawl.rule_of("/", "/spaeter").as_deref(),
        Some("Kein Footer")
    );
    assert_eq!(crawl.rule_of("/zweite", "/spaeter"), None);
    assert_eq!(
        crawl.tables().get("http://site.test/spaeter"),
        Some(&Some(200))
    );
}

// spec: INTEG-085
// spec: CRAWL-126
// acceptance: independent
// Eine Pause ohne Änderung ändert nichts am Ergebnis.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plain_pause_keeps_the_rules() {
    let whole = phases().start().await;
    let reference = whole.spider(&config(vec![footer()]), SITE).await;
    let site = phases().start().await;
    let crawl = site
        .paused_at(&config(vec![footer()]), "site.test/langsam")
        .await;
    let crawl = site.resumed(crawl, |_| {}).await;
    assert_eq!(site.asked(), whole.asked());
    assert_eq!(crawl.rows(), reference.rows());
    assert_eq!(crawl.numbers(), reference.numbers());
}

// spec: INTEG-085
// spec: INTEG-082
// acceptance: independent
// „Die nachträgliche Neuberechnung der Positionen ohne Neucrawl ändert keine Crawl-Entscheidung.“
#[tokio::test]
async fn recalculating_positions_changes_no_crawl_decision() {
    let web = Web::default()
        .page(
            "/",
            "",
            &(main_links(&["/inhalt"]) + &footer_links(&["/fuss"])),
        )
        .page("/inhalt", "", "");
    let site = web.start().await;
    let crawl = site.spider(&config(vec![footer()]), SITE).await;
    let before = (crawl.tables(), crawl.total());
    let mut cfg: CrawlConfig = crawl.open().config().unwrap();
    cfg.link_positions.rules = vec![
        LinkPositionRule {
            position: "Footer".into(),
            contains: strings(&["main"]),
        },
        LinkPositionRule {
            position: "Content".into(),
            contains: vec![],
        },
    ];
    let mut file = crawl.open();
    let old = file.config().unwrap();
    recompute::run_triggered(&mut file, &old, &cfg, &CancelToken::new()).unwrap();
    drop(file);
    let at = |target: &str| {
        let row = crawl
            .rows()
            .into_iter()
            .find(|r| r.target.ends_with(target));
        let row = row.unwrap();
        (row.position.unwrap(), row.rule)
    };
    assert_eq!(at("/inhalt"), ("Footer".to_string(), None));
    assert_eq!(
        at("/fuss"),
        ("Content".to_string(), Some("Kein Footer".to_string()))
    );
    assert_eq!((crawl.tables(), crawl.total()), before);
    assert_eq!(site.log().len(), 2, "kein neuer Abruf");
}
