// acceptance: independent
//! Unabhängige Abnahmetests zum Fallenwächter (01 CRAWL-153 samt Nachtrag vom 22.12.2026), Teil 1: Er darf keine echten
//! Seiten verlieren. Jede Website dieser Datei ist gewöhnlichen Websites nachgebaut; verglichen wird derselbe Crawl mit
//! und ohne Wächter (Standardschwellen): gleiche Anfragen in gleicher Reihenfolge, gleiche Zeilen, kein Beleg.
//!
//! Der letzte Abschnitt hält fest, wo die Spezifikation einen Verlust in Kauf nimmt, und verlangt dort, dass die Datei
//! ihn vollständig ausweist.

mod acceptance_s45b_support;

use acceptance_s45b_support::*;
use os_model::{CrawlConfig, StoreCrawl};

/// Mit einem Thread: gleiche Anfragen, gleiche Zeilen und Links. Mit 8 Threads: gleiche Menge von Anfragen.
async fn assert_nothing_lost(
    name: &str,
    site: &Site,
    tweak: fn(&mut CrawlConfig),
    at_least: usize,
) {
    let off = crawl(site, with(plain(), tweak)).await;
    let on = crawl(site, with(guard(), tweak)).await;
    let want = off.fetcher.log();
    assert!(
        want.len() >= at_least,
        "{name}: Voraussetzung, nur {} Anfragen",
        want.len()
    );
    assert_eq!(evidence(&on.path), vec![], "{name}: Beleg ohne Falle");
    assert_eq!(trapped(&on.path), Vec::<String>::new(), "{name}");
    assert_eq!(on.fetcher.log(), want, "{name}: Anfragen");
    for key in ["discarded_trap_guard", "trap_patterns", "restricted"] {
        assert_eq!(number(&on.path, key), 0, "{name}: {key}");
    }
    for view in ["q_urls", "q_links"] {
        assert_eq!(
            dump(&on.path, view),
            dump(&off.path, view),
            "{name}: {view}"
        );
    }

    let on = crawl(
        site,
        with(guard(), |c| {
            tweak(c);
            c.speed.threads = 8;
        }),
    )
    .await;
    assert_no_duplicates(&on.fetcher.log());
    assert_eq!(set(&on.fetcher.log()), set(&want), "{name}: 8 Threads");
    assert_eq!(evidence(&on.path), vec![], "{name}: 8 Threads");
}

// ---------------------------------------------------------------------------------------------------------
// Shop mit Filtern und Blätterung
// ---------------------------------------------------------------------------------------------------------

const FILTERS: [&str; 11] = [
    "farbe",
    "groesse",
    "marke",
    "material",
    "preis",
    "saison",
    "muster",
    "passform",
    "laenge",
    "bewertung",
    "angebot",
];

/// Kategorie mit elf einzelnen Filtern (je drei Werte, je vier Blätterseiten), 100 Blätterseiten, Sortierung und wenigen
/// Kombinationen; Produkte mit Varianten und Warenkorb-Adresse.
fn shop(a: &Ask) -> Option<Reply> {
    let mut l: Vec<String> = Vec::new();
    match a.segments().as_slice() {
        [] => l.extend(["/kategorie/schuhe".into(), "/hilfe/versand".into()]),
        ["hilfe", _] => {}
        ["kategorie", "schuhe"] => {
            let page = a.num("page").unwrap_or(1);
            let first = a.query.first().map(|(k, _)| k.as_str());
            if a.query.is_empty() {
                for f in FILTERS {
                    l.extend((1..=3).map(|v| format!("{}?{f}={v}", a.path)));
                }
                for combo in [
                    "sort=preis&richtung=auf",
                    "sort=preis&richtung=ab",
                    "sort=name&richtung=auf&page=2",
                    "farbe=1&groesse=2",
                    "farbe=1&marke=2",
                    "farbe=2&groesse=1&marke=3",
                    "preis_von=10&preis_bis=50",
                    "preis_von=50&preis_bis=90&page=2",
                    "farbe=1&sort=preis&richtung=auf",
                ] {
                    l.push(format!("{}?{combo}", a.path));
                }
            }
            if matches!(first, None | Some("page")) {
                if page < 100 {
                    l.push(format!("{}?page={}", a.path, page + 1));
                }
                l.extend((1..=3).map(|i| format!("/produkt/{}", (page - 1) * 3 + i)));
            } else if let (Some(f), true) = (first, a.query.len() <= 2) {
                if FILTERS.contains(&f)
                    && page < 4
                    && (a.query.len() == 1 || a.get("page").is_some())
                {
                    l.push(format!("{}?{f}={}&page={}", a.path, a.query[0].1, page + 1));
                }
            }
        }
        ["produkt", n] => {
            if a.query.is_empty() {
                l.push(format!("/warenkorb?artikel={n}"));
                l.extend((1..=2).map(|v| format!("/produkt/{n}?variante={v}")));
            }
        }
        ["warenkorb"] => {}
        _ => return None,
    }
    Some(page(&format!("Shop {}", a.target), &l))
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_shop_with_filters_and_paging_is_crawled_completely() {
    // 100 Blätterseiten, 300 Produkte mit je drei Folgeadressen, 33 Filter mit je vier Seiten.
    assert_nothing_lost("Shop", &site(shop), |_| {}, 1_400).await;
}

// ---------------------------------------------------------------------------------------------------------
// Shop hinter einem einzigen Skript
// ---------------------------------------------------------------------------------------------------------

/// Fünfzehn Kombinationen aus zwei bis vier Namen, alle unter `/index.php`, wie bei verbreiteten Shopsystemen.
const COMBOS: [&str; 15] = [
    "route=kategorie&path=1",
    "route=kategorie&path=1&page=2",
    "route=kategorie&path=1&sort=preis",
    "route=kategorie&path=1&sort=preis&order=auf",
    "route=kategorie&path=1&limit=50",
    "route=kategorie&path=1&filter=7",
    "route=produkt&product_id=1",
    "route=produkt&path=1&product_id=2",
    "route=hersteller&manufacturer_id=3",
    "route=info&information_id=4",
    "route=suche&search=schuh",
    "route=suche&search=schuh&category_id=1",
    "route=suche&tag=sommer",
    "route=blog&article_id=5",
    "route=konto&redirect=start",
];

fn one_script(a: &Ask) -> Option<Reply> {
    let mut l: Vec<String> = Vec::new();
    match a.segments().as_slice() {
        [] => l.push("/index.php".into()),
        ["index.php"] => {
            if a.query.is_empty() {
                l.extend(COMBOS.iter().map(|c| format!("/index.php?{c}")));
                l.push("/index.php?route=sitemap".into());
            }
            if a.get("route") == Some("kategorie") && a.query.len() <= 3 {
                let p = a.num("page").unwrap_or(1);
                if p < 30 && (a.query.len() == 2 || a.get("page").is_some()) {
                    l.push(format!("/index.php?route=kategorie&path=1&page={}", p + 1));
                    l.extend((1..=10).map(|i| {
                        format!("/index.php?route=produkt&product_id={}", (p - 1) * 10 + i)
                    }));
                }
            }
        }
        _ => return None,
    }
    Some(page(&format!("Skript {}", a.target), &l))
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_shop_behind_a_single_script_keeps_all_products() {
    let sets: std::collections::BTreeSet<Vec<&str>> = COMBOS
        .iter()
        .map(|c| {
            let mut v: Vec<&str> = c.split('&').map(|p| p.split('=').next().unwrap()).collect();
            v.sort_unstable();
            v
        })
        .collect();
    assert_eq!(sets.len(), 15, "Voraussetzung: 15 Kombinationen");
    assert_nothing_lost("Shop hinter einem Skript", &site(one_script), |_| {}, 320).await;
}

// ---------------------------------------------------------------------------------------------------------
// Blog mit Datumsarchiven
// ---------------------------------------------------------------------------------------------------------

/// Jahres-, Monats- und Tagesarchive über drei Jahre, Beiträge mit Datum im Pfad, blätternde Archive, Antwortlinks.
/// Der 2. Februar und der 20. eines Monats ergeben Pfade mit sich wiederholenden Zahlen (`/2022/02/02/`, `/20/20/`).
fn blog(a: &Ask) -> Option<Reply> {
    let mut l: Vec<String> = Vec::new();
    match a.segments().as_slice() {
        [] => {
            l.extend((2022..=2024).map(|y| format!("/{y}/")));
            l.extend([
                "/kategorie/reisen/".into(),
                "/autor/anna/".into(),
                "/20/20/20/".into(),
            ]);
        }
        ["20", "20", "20"] => {}
        ["kategorie", _] | ["autor", _] => l.push(format!("{}page/2/", a.path)),
        ["kategorie", k, "page", n] | ["autor", k, "page", n] => {
            let n: u32 = n.parse().ok()?;
            if n < 25 {
                l.push(format!("/{}/{k}/page/{}/", a.segments()[0], n + 1));
            }
        }
        [y] if y.parse::<u32>().is_ok() => {
            l.extend((1..=12).map(|m| format!("/{y}/{m:02}/")));
        }
        [y, m] => {
            let m: u32 = m.parse().ok()?;
            l.push(format!("/{y}/{m:02}/{m:02}/"));
            l.extend((1..=3).map(|d| format!("/{y}/{m:02}/{:02}/beitrag-{d}/", d * 7)));
            l.push(format!("/{y}/{m:02}/page/2/"));
        }
        [_, _, "page", _] | [_, _, _] => {}
        [y, m, d, slug] => {
            if a.query.is_empty() {
                l.push(format!("/{y}/{m}/{d}/{slug}/amp/"));
                l.extend((1..=2).map(|c| format!("{}?replytocom={c}", a.path)));
            }
        }
        [_, _, _, _, "amp"] => {}
        _ => return None,
    }
    Some(page(&format!("Blog {}", a.target), &l))
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_blog_with_date_archives_is_crawled_completely() {
    // 36 Monate mit je drei Beiträgen (je vier Adressen), Tages- und Blätterarchiven.
    assert_nothing_lost("Blog", &site(blog), |_| {}, 550).await;
}

// ---------------------------------------------------------------------------------------------------------
// Forum
// ---------------------------------------------------------------------------------------------------------

/// Foren und Themen über Parameter, Blätterung mit `start`, Sprung zum Beitrag, Druckansicht, Mitgliederprofile.
fn forum(a: &Ask) -> Option<Reply> {
    let mut l: Vec<String> = Vec::new();
    let start = a.num("start").unwrap_or(0);
    match a.path.as_str() {
        "/" => l.extend((1..=4).map(|f| format!("/viewforum.php?f={f}"))),
        "/viewforum.php" => {
            let f = a.num("f")?;
            l.extend((1..=5).map(|i| format!("/viewtopic.php?f={f}&t={}", f * 1000 + start + i)));
            if start < 100 {
                l.push(format!("/viewforum.php?f={f}&start={}", start + 25));
            }
            if start == 0 {
                l.push(format!("/viewforum.php?f={f}&sk=t&sd=a&st=0"));
            }
        }
        "/viewtopic.php" => {
            if let (Some(f), Some(t), 2) = (a.num("f"), a.num("t"), a.query.len()) {
                l.push(format!("/viewtopic.php?f={f}&t={t}&start=10"));
                l.push(format!("/viewtopic.php?f={f}&t={t}&view=print"));
                l.push(format!("/viewtopic.php?p={t}7"));
                l.push(format!("/memberlist.php?mode=viewprofile&u={}", t % 50));
            }
        }
        "/memberlist.php" => {}
        _ => return None,
    }
    Some(page(&format!("Forum {}", a.target), &l))
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_forum_is_crawled_completely() {
    // Start, 4 Foren mit 5 Seiten und einer sortierten Ansicht, 100 Themen mit je vier Adressen, 10 Profile.
    assert_nothing_lost("Forum", &site(forum), |_| {}, 435).await;
}

// ---------------------------------------------------------------------------------------------------------
// Mehrsprachige Website
// ---------------------------------------------------------------------------------------------------------

const MARKETS: [&str; 5] = ["/de/de", "/ch/de", "/ch/fr", "/fr/fr", "/be/nl"];

/// Land und Sprache im Pfad (`/de/de/`, `/fr/fr/`), hreflang zwischen den Märkten; jede vierte Produktseite zeigt in allen
/// Märkten denselben Hinweis, dass sie noch nicht übersetzt ist (Anteil gleicher Inhalte also 25 %).
fn multilingual(a: &Ask) -> Option<Reply> {
    let seg = a.segments();
    if seg.is_empty() {
        let l: Vec<String> = MARKETS.iter().map(|m| format!("{m}/")).collect();
        return Some(page("Auswahl", &l));
    }
    let (market, rest) = (format!("/{}/{}", seg[0], seg.get(1)?), &seg[2..]);
    if !MARKETS.contains(&market.as_str()) {
        return None;
    }
    let mut l: Vec<String> = Vec::new();
    match rest {
        [] => {
            l.extend((1..=40).map(|n| format!("{market}/produkte/{n}")));
            l.push(format!("{market}/kontakt?lang={}", seg[1]));
        }
        ["produkte", n] => {
            if n.parse::<u32>().ok()? % 4 == 0 {
                return Some(page::<&str>("Diese Seite ist noch nicht übersetzt", &[]));
            }
        }
        ["kontakt"] => {}
        _ => return None,
    }
    let head: String = MARKETS
        .iter()
        .map(|m| {
            let p = m.trim_start_matches('/').replace('/', "-");
            format!(
                "<link rel=\"alternate\" hreflang=\"{p}\" href=\"{m}/{}\">",
                rest.join("/")
            )
        })
        .collect();
    Some(page_with(
        &format!("Markt {}", a.target),
        &head,
        &anchors(&l),
    ))
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_multilingual_site_with_untranslated_pages_is_crawled_completely() {
    assert_nothing_lost(
        "Mehrsprachig",
        &site(multilingual),
        |c| c.spider.hreflang = StoreCrawl::ON,
        210,
    )
    .await;
}

// ---------------------------------------------------------------------------------------------------------
// Dokumentation mit tiefen Pfaden
// ---------------------------------------------------------------------------------------------------------

/// Pfade mit genau zehn Segmenten (Standard von `max_path_segments`), zwölf Seiten je Ordner, Modul- und Paketnamen, die
/// sich einmal wiederholen (`numpy/numpy`), und Blöcke, die sich mit Abstand wiederholen.
fn docs(a: &Ask) -> Option<Reply> {
    const DEEP: &str = "/docs/v2/referenz/api/core/net/http/client/optionen";
    let mut l: Vec<String> = Vec::new();
    match a.path.as_str() {
        "/" => {
            for v in ["v1", "v2", "latest"] {
                l.push(format!("/docs/{v}/"));
            }
            l.push(format!("{DEEP}/"));
        }
        "/docs/v1/" | "/docs/v2/" | "/docs/latest/" => {
            for m in [
                "numpy/numpy",
                "react/react",
                "api/v1/guide/api/v1",
                "a/b/c/d/a/b/c",
            ] {
                l.extend((b'a'..=b'h').map(|c| format!("{}{m}/{}", a.path, char::from(c))));
            }
            l.extend((1..=30).map(|i| format!("{}kapitel/{i}/{i}/", a.path)));
        }
        p if p == format!("{DEEP}/") => {
            l.extend((b'a'..=b'l').map(|c| format!("{DEEP}/thema-{}/", char::from(c))));
        }
        p if p.starts_with(DEEP) => assert_eq!(a.segments().len(), 10),
        p if p.starts_with("/docs/") => {}
        _ => return None,
    }
    Some(page(&format!("Handbuch {}", a.target), &l))
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn documentation_with_deep_paths_is_crawled_completely() {
    assert_nothing_lost("Dokumentation", &site(docs), |_| {}, 200).await;
}

// ---------------------------------------------------------------------------------------------------------
// App, die ihren Inhalt erst im Browser lädt
// ---------------------------------------------------------------------------------------------------------

/// Grundgerüste, die Baukästen für Browser-Apps ausliefern: Der Inhalt fehlt im Quelltext.
const SHELLS: [(&str, &str); 5] = [
    (
        "Menü und Fußzeile im Gerüst",
        "<header><nav><a href=\"/\">Start</a> <a href=\"/\">Unsere Produkte im Überblick</a> <a href=\"/\">Über uns und \
         unser Team</a></nav></header><div id=\"app\"></div><footer>Impressum, Datenschutz und alle Angaben zum \
         Versand unserer Waren</footer>",
    ),
    ("nur ein leeres Element", "<div id=\"app\"></div>"),
    (
        "Ladehinweis",
        "<div id=\"app\">Bitte warten, die Seite wird geladen …</div>",
    ),
    (
        // Hinweis für Browser ohne JavaScript, 15 Wörter: im Browser nie sichtbar.
        "noscript",
        "<noscript><strong>We're sorry but shop doesn't work properly without JavaScript enabled. \
         Please enable it to continue.</strong></noscript><div id=\"app\"></div>",
    ),
    (
        "eingebettete Daten",
        "<div id=\"app\"></div><script type=\"application/json\">{\"text\": \"hier stehen viele Wörter als Daten \
         für das Skript und keines davon ist auf der Seite zu sehen\"}</script>",
    ),
];

fn app(shell: &'static str) -> Site {
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>App</title><script src=\"/app.js\"></script></head>\
         <body>{shell}</body></html>"
    );
    site(move |a| match a.segments().as_slice() {
        [] => Some(page("Start", &range("/produkt/", 1..=60))),
        ["produkt", _] => Some(raw_html(html.clone())),
        ["app.js"] => Some(file("application/javascript", "start()")),
        _ => None,
    })
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_app_that_loads_its_content_in_the_browser_is_crawled_completely() {
    // Die 60 Adressen kommen in Zehnergruppen, damit eine Sperre nach 20 Seiten auffiele.
    let grouped = |shell: &'static str| {
        app(shell).over(&[("/", page("Start", &["/teil/a"]))]).over(
            &(0u32..6)
                .map(|g| {
                    let mut l = range("/produkt/", g * 10 + 1..=g * 10 + 10);
                    l.push(format!("/teil/{}", char::from(b'b' + g as u8)));
                    let name: &'static str = [
                        "/teil/a", "/teil/b", "/teil/c", "/teil/d", "/teil/e", "/teil/f",
                    ][g as usize];
                    (name, page(name, &l))
                })
                .collect::<Vec<_>>(),
        )
    };
    let mut bad = Vec::new();
    for (name, shell) in SHELLS {
        let site = grouped(shell);
        let c = crawl(&site, guard()).await;
        let n = c.fetched("/produkt/").len();
        if n != 60 || !evidence(&c.path).is_empty() {
            bad.push(format!(
                "ohne Rendering, {name}: {n} von 60, {:?}",
                evidence(&c.path)
            ));
        }

        // Mit Rendering hat jede Produktseite ihren eigenen Text; der Quelltext bleibt gleich.
        let c = crawl_rendered(&site, guard(), |url| {
            if url.contains("/produkt/") {
                return Some(dom(page::<&str>(url, &[]).body));
            }
            let at = url.trim_start_matches("https://site.test");
            let l: Vec<String> = match at {
                "/" => vec!["/teil/a".into()],
                _ => {
                    let g = u32::from(at.as_bytes()[at.len() - 1] - b'a');
                    let mut l = range("/produkt/", g * 10 + 1..=g * 10 + 10);
                    l.push(format!("/teil/{}", char::from(b'b' + g as u8)));
                    l
                }
            };
            (!at.ends_with('g')).then(|| dom(page(at, &l).body))
        })
        .await;
        let n = c.fetched("/produkt/").len();
        if n != 60 || !evidence(&c.path).is_empty() {
            bad.push(format!(
                "mit Rendering, {name}: {n} von 60, {:?}",
                evidence(&c.path)
            ));
        }
    }
    assert!(bad.is_empty(), "echte Seiten verloren:\n{}", bad.join("\n"));
}

// ---------------------------------------------------------------------------------------------------------
// Wo die Spezifikation einen Verlust in Kauf nimmt: Er steht vollständig in der Datei
// ---------------------------------------------------------------------------------------------------------

/// Alle nicht abgerufenen Linkziele sind als abgewiesen ausgewiesen, der Crawl gilt als eingeschränkt.
async fn assert_loss_is_reported(
    name: &str,
    site: &Site,
    signal: &str,
    pattern: &str,
    lost: usize,
) {
    let off = crawl(site, plain()).await;
    let on = crawl(site, guard()).await;
    let missing: Vec<String> = set(&off.fetcher.log())
        .difference(&set(&on.fetcher.log()))
        .cloned()
        .collect();
    assert_eq!(missing.len(), lost, "{name}: verlorene Seiten");
    assert_eq!(trapped(&on.path), missing, "{name}");
    let e = only(&on.path);
    assert_eq!(
        (
            e.signal.as_str(),
            e.pattern.trim_end_matches('/'),
            e.rejected
        ),
        (signal, pattern, lost as i64),
        "{name}"
    );
    assert_consistent(&on);
    assert_eq!(number(&on.path, "restricted"), 1);
    assert_eq!(
        text_key(&on.path, "completeness").as_deref(),
        Some("complete")
    );
}

// spec: CRAWL-153
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn documentation_below_ten_segments_loses_pages_and_says_so() {
    // Zwölf Seiten mit elf Segmenten unter demselben Anfang: drei werden abgerufen, neun nicht.
    const DIR: &str = "/a/b/c/d/e/f/g/h/i/j";
    let l: Vec<String> = (b'a'..=b'l')
        .map(|c| format!("{DIR}/seite-{}", char::from(c)))
        .collect();
    let site = site(move |a| match a.path.as_str() {
        "/" => Some(page("Start", &l)),
        p => Some(page::<&str>(p, &[])),
    });
    assert_loss_is_reported(
        "tiefe Pfade",
        &site,
        "depth",
        "site.test/a/b/c/d/e/f/g/h/i/j",
        9,
    )
    .await;
}

// spec: CRAWL-153
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_system_behind_one_script_with_thirty_combinations_loses_pages_and_says_so() {
    // 30 Kombinationen aus je zwei Namen, danach 300 Produkte mit zwei Namen. Mit der 30. Kombination beginnt die
    // Bremse: 29 + 50 Adressen werden aufgenommen, also 49 von 300 Produkten.
    let mut l: Vec<String> = (1..=30)
        .map(|i| format!("/index.php?modul=x&feld_{i}=1"))
        .collect();
    l.extend((1..=300).map(|i| format!("/index.php?modul=x&feld_1=9{i}")));
    let site = site(move |a| match a.target.as_str() {
        "/" => Some(page("Start", &l)),
        t => Some(page::<&str>(t, &[])),
    });
    assert_loss_is_reported("ein Skript", &site, "params", "site.test/index.php", 251).await;
}

// spec: CRAWL-153
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn twenty_identical_placeholders_first_cost_the_real_pages_behind_them_and_say_so() {
    // Stellenmarkt: Die ältesten 20 Anzeigen zeigen alle „nicht mehr verfügbar“ (Status 200), die 80 neueren sind echt. Je
    // zehn Anzeigen auf einer Übersichtsseite. Nach der Regel des Signals wird das Muster mit der 20. Seite gesperrt.
    let web = site(|a| {
        Some(match a.segments().as_slice() {
            [] => page("Stellen", &["/blatt/a"]),
            ["blatt", c] => {
                let i = u32::from(c.as_bytes()[0] - b'a');
                let mut l = range("/stelle/", i * 10 + 1..=i * 10 + 10);
                if i < 9 {
                    l.push(format!("/blatt/{}", char::from(b'b' + i as u8)));
                }
                page(&a.target, &l)
            }
            ["stelle", n] if n.parse::<u32>().ok()? <= 20 => {
                page::<&str>("Diese Stelle ist nicht mehr verfügbar", &[])
            }
            _ => page::<&str>(&a.target, &[]),
        })
    });
    assert_loss_is_reported("Stellenmarkt", &web, "content", "site.test/stelle/{n}", 80).await;
}
