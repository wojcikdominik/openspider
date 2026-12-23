// acceptance: independent
//! Unabhängige Abnahmetests zum Fallenwächter (01 CRAWL-153 samt Nachtrag vom 22.12.2026 und Klärungen 7 bis 14 vor dem
//! Bau von S4 und S5), Teil 2: jede Falle greift, Schwellen am Rand, Belege, Zähler, Ausnahmen je Fundweg.
//!
//! Erwartungswerte sind am Test aus der Spezifikation vorgerechnet. `evidence_pages = 0` weist ab der ersten URL ab;
//! damit lässt sich von außen ablesen, welche Adresse ein Signal trägt und welches Muster sie hat.

mod acceptance_s45b_support;

use std::collections::BTreeMap;

use acceptance_s45b_support::*;
use os_model::{CrawlConfig, StoreCrawl, TrapGuardSignal};

fn signals(c: &mut CrawlConfig, s: &[TrapGuardSignal]) {
    c.trap_guard.signals = s.to_vec();
}

/// Wächter mit nur einem Signal.
fn one(s: TrapGuardSignal) -> CrawlConfig {
    with(guard(), |c| signals(c, &[s]))
}

/// Startseite mit diesen Links; jede andere Adresse ist eine Seite mit eigenem Text ohne Links.
fn star<S: AsRef<str>>(links: &[S]) -> Site {
    let start = page("Start", links);
    site(move |a| match a.target.as_str() {
        "/" if a.host == "site.test" => Some(start.clone()),
        t => Some(page::<&str>(&format!("{}{t}", a.host), &[])),
    })
}

/// Muster → abgewiesene Adressen (Beispiele) aus Belegen eines Signals.
fn found(c: &Crawl, signal: &str) -> BTreeMap<String, Vec<String>> {
    evidence(&c.path)
        .into_iter()
        .filter(|e| e.signal == signal)
        .map(|e| (e.pattern, sorted(e.examples)))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// 1 repeat
// ---------------------------------------------------------------------------------------------------------

/// Endlose Ketten durch relative Links: `/a/b/`, `/x/`, `/vor/a/b/` und `/a/b/` auf einem zweiten Host, dazu 20
/// gewöhnliche Seiten.
fn endless_repeats(a: &Ask) -> Option<Reply> {
    let mut l: Vec<String> = Vec::new();
    match a.path.as_str() {
        "/" => {
            l.extend((b'a'..b'a' + 20).map(|c| format!("/info/{}", char::from(c))));
            l.extend(
                ["/a/b/", "/x/", "/vor/a/b/", "https://zwei.site.test/a/b/"].map(String::from),
            );
        }
        p if p.starts_with("/a/b/") || p.starts_with("/vor/a/b/") => l.push("a/b/".into()),
        p if p.starts_with("/x/") => l.push("x/".into()),
        p if p.starts_with("/info/") => {}
        _ => return None,
    }
    Some(page(&format!("{}{}", a.host, a.target), &l))
}

// spec: CRAWL-153
#[tokio::test]
async fn endless_repeating_paths_end_after_three_pages_each() {
    let c = crawl(&site(endless_repeats), guard()).await;
    assert_eq!(
        text_key(&c.path, "end_reason").as_deref(),
        Some("queue_empty")
    );
    assert_eq!(c.fetched("/info/").len(), 20);
    // Ohne Signal: `/a/b/`, `/x/`, `/x/x/`. Mit Signal je drei.
    assert_eq!(
        c.fetched("/a/b/"),
        full(&["/a/b/", "/a/b/a/b/", "/a/b/a/b/a/b/", "/a/b/a/b/a/b/a/b/"])
    );
    assert_eq!(
        c.fetched("/x/"),
        full(&["/x/", "/x/x/", "/x/x/x/", "/x/x/x/x/", "/x/x/x/x/x/"])
    );
    assert_eq!(c.fetched("/vor/").len(), 4);
    assert_eq!(c.fetched("https://zwei.site.test/").len(), 4);
    let e = evidence(&c.path);
    let short: Vec<_> = e.iter().map(Evidence::short).collect();
    assert_eq!(
        short,
        [
            ("repeat", "site.test/a/b/", 3, 1),
            ("repeat", "site.test/vor/a/b/", 3, 1),
            ("repeat", "site.test/x/", 3, 1),
            ("repeat", "zwei.site.test/a/b/", 3, 1),
        ]
    );
    assert_eq!(e[0].detail["block_length"], 2);
    assert_eq!(e[2].detail["block_length"], 1);
    assert_eq!(e[0].examples, full(&["/a/b/a/b/a/b/a/b/a/b/"]));
    assert_eq!(number(&c.path, "discarded_trap_guard"), 4);
    // `rejected` = verschiedene Linkziele des Musters abzüglich der abgerufenen.
    assert_eq!(link_targets(&c.path, "/a/b/a/b/").len(), 3 + 1);
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn repeat_finds_the_first_shortest_block_and_ignores_numbers() {
    // (Adresse, Muster laut Tabelle: Anfang bis einschließlich des ersten Vorkommens)
    let carries = [
        ("/k1/k1/k1/", "site.test/k1/"),
        ("/q/k2/k2/k2/seite", "site.test/q/k2/"),
        ("/a3/b3/a3/b3", "site.test/a3/b3/"),
        ("/a4/b4/c4/a4/b4/c4/", "site.test/a4/b4/c4/"),
        // Groß- und Kleinschreibung zählt nicht, das Muster ist kleingeschrieben.
        ("/Shop5/Rot/shop5/ROT/", "site.test/shop5/rot/"),
        // Ein Block mit Ziffern und Text zählt, auf den unveränderten Segmenten.
        ("/blatt6/3/blatt6/3/", "site.test/blatt6/3/"),
        // Bei gleichem Beginn die kürzeste Blocklänge.
        ("/k7/k7/k7/k7/", "site.test/k7/"),
        // Blocklänge 1 erst beim dritten Mal; Blocklänge 3 ab dem ersten Segment.
        ("/k8/k8/m8/k8/k8/m8/", "site.test/k8/k8/m8/"),
        // Zwei Blöcke: der früheste Beginn gewinnt.
        ("/v9/k9/k9/k9/m9/n9/m9/n9/", "site.test/v9/k9/"),
        // Mit Parametern.
        ("/k10/k10/k10?seite=2", "site.test/k10/"),
    ];
    let clean = [
        "/2025/2025/2025/",
        "/archiv/2024/12/",
        "/liste/3/7/",
        "/2024/12/2024/12/",
        "/3/3/3/3/3/",
        "/n1/n1/",
        "/a2/b2/a2/",
        "/a2/b2/x2/a2/b2/",
        "/a3x/b3x/c3x/d3x/a3x/b3x/c3x/d3x/",
        // ähnlich, aber nicht gleich
        "/s1/s2/s3/s4/",
        "/blatt/3/blatt/4/",
        // Wiederholung nur in Parametern
        "/suche?p=/a/a/a/a/",
    ];
    let mut l: Vec<&str> = carries.iter().map(|(a, _)| *a).collect();
    l.extend(clean);
    let c = crawl(
        &star(&l),
        with(guard(), |c| c.trap_guard.evidence_pages = 0),
    )
    .await;
    let want: BTreeMap<String, Vec<String>> = carries
        .iter()
        .map(|(a, p)| ((*p).to_owned(), vec![u(a)]))
        .collect();
    assert_eq!(found(&c, "repeat"), want);
    assert_eq!(c.fetcher.log().len(), 1 + clean.len());
    assert!(evidence(&c.path).iter().all(|e| e.admitted == 0));
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn the_number_of_evidence_pages_is_exact() {
    // Zehn Adressen mit Signal unter einem Muster: 0, 1, 9, 10 aufgenommen; bei 10 und 11 bleibt der Beleg aus.
    let l = range("/x/x/x/s", 1..=10);
    for (n, want) in [(0u32, 0usize), (1, 1), (9, 9), (10, 10), (11, 10)] {
        let c = crawl(
            &star(&l),
            with(guard(), |c| c.trap_guard.evidence_pages = n),
        )
        .await;
        assert_eq!(c.fetched("/x/"), full(&l[..want]), "evidence_pages = {n}");
        let e = evidence(&c.path);
        if want == 10 {
            assert!(
                e.is_empty(),
                "Klärung 10: Beleg erst mit der ersten Abweisung: {e:?}"
            );
        } else {
            assert_eq!(e.len(), 1);
            assert_eq!(
                (e[0].admitted, e[0].rejected),
                (want as i64, 10 - want as i64)
            );
            let first: Vec<String> = l[want..].iter().take(5).map(|p| u(p)).collect();
            assert_eq!(e[0].examples, first, "die ersten abgewiesenen");
        }
        assert_consistent(&c);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 2 depth
// ---------------------------------------------------------------------------------------------------------

/// Hängt bei jedem Schritt ein anderes Segment an.
fn endless_depth(a: &Ask) -> Option<Reply> {
    let n = a.segments().len();
    let l = match a.path.as_str() {
        "/" => vec!["/T/a1/".to_owned(), "/gewöhnlich".into()],
        p if p.starts_with("/T/") => vec![format!("{p}s{n}/")],
        _ => vec![],
    };
    Some(page(&a.target, &l))
}

// spec: CRAWL-153
#[tokio::test]
async fn a_path_growing_by_new_segments_ends_after_three_deep_pages() {
    let c = crawl(&site(endless_depth), guard()).await;
    let depth = |x: &String| x.trim_end_matches('/').split('/').count() - 3;
    let deep: Vec<usize> = c
        .fetched("/T/")
        .iter()
        .map(depth)
        .filter(|d| *d > 10)
        .collect();
    assert_eq!(deep, [11, 12, 13]);
    assert_eq!(c.fetched("/T/").len(), 9 + 3, "zwei bis dreizehn Segmente");
    let e = only(&c.path);
    // Das Muster nennt die ersten zehn Segmente, kleingeschrieben. Ob es auf `/` endet, legt die Spec nur für `repeat` fest.
    assert_eq!(
        (e.signal.as_str(), e.pattern.trim_end_matches('/')),
        ("depth", "site.test/t/a1/s2/s3/s4/s5/s6/s7/s8/s9")
    );
    assert_eq!((e.admitted, e.rejected), (3, 1));
    let measured = e.detail["path_segments"].as_i64().unwrap();
    assert_eq!(
        measured, 14,
        "größte gemessene Tiefe, die abgewiesene Adresse eingeschlossen"
    );
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn depth_starts_above_the_limit_and_counts_per_beginning() {
    // Grenze 3. Drei Segmente sind erlaubt; ein doppelter Schrägstrich am Ende und Parameter ändern die Zahl nicht.
    let l = [
        "/a/b/c",
        "/a/b/d/",
        "/a/b/c?x=1", // je drei
        "/a/b/c/d",
        "/a/b/c/e/",
        "/A/b/C/f/g/h", // vier und mehr unter `/a/b/c`
        "/a/b/d/x",     // eigener Anfang
        "/r/r/r/r/r",   // trägt zuerst `repeat`
    ];
    let cfg = |s: &[TrapGuardSignal]| {
        with(guard(), |c| {
            c.trap_guard.max_path_segments = 3;
            c.trap_guard.evidence_pages = 0;
            signals(c, s);
        })
    };
    let c = crawl(&star(&l), cfg(TrapGuardSignal::ALL)).await;
    assert_eq!(c.fetcher.log().len(), 1 + 3);
    let got: Vec<(String, String, i64)> = evidence(&c.path)
        .into_iter()
        .map(|e| {
            (
                e.signal,
                e.pattern.trim_end_matches('/').to_owned(),
                e.rejected,
            )
        })
        .collect();
    let want = |r: &str, p: &str, n: i64| (r.to_owned(), format!("site.test/{p}"), n);
    assert_eq!(
        got,
        [
            want("depth", "a/b/c", 3),
            want("depth", "a/b/d", 1),
            want("repeat", "r", 1)
        ]
    );
    assert_consistent(&c);

    // Ist `repeat` abgeschaltet, fängt `depth` dieselbe Adresse.
    let c = crawl(&star(&l), cfg(&[TrapGuardSignal::Depth])).await;
    assert_eq!(evidence(&c.path).len(), 3);
    assert!(evidence(&c.path).iter().all(|e| e.signal == "depth"));
}

// ---------------------------------------------------------------------------------------------------------
// 3 params
// ---------------------------------------------------------------------------------------------------------

const NAMES: [&str; 6] = ["farbe", "groesse", "marke", "preis", "material", "sort"];

/// Alle Teilmengen von [`NAMES`] mit mindestens `min` Namen, nach Zahl der Namen geordnet.
fn combos(path: &str, value: &str, min: u32) -> Vec<String> {
    let mut masks: Vec<u32> = (1u32..64).filter(|m| m.count_ones() >= min).collect();
    masks.sort_by_key(|m| (m.count_ones(), *m));
    masks
        .iter()
        .map(|m| {
            let q: Vec<String> = NAMES
                .iter()
                .enumerate()
                .filter(|(i, _)| m & (1 << i) != 0)
                .map(|(_, n)| format!("{n}={value}"))
                .collect();
            format!("{path}?{}", q.join("&"))
        })
        .collect()
}

// spec: CRAWL-153
#[tokio::test]
async fn all_combinations_of_six_parameters_stop_fifty_urls_after_the_thirtieth_set() {
    // `/suche`, 6 einzelne Filter, zweimal 57 Kombinationen, am Ende weitere einzelne Filter und Blätterseiten.
    let mut l = vec!["/suche".to_owned()];
    l.extend(combos("/suche", "1", 1));
    l.extend(combos("/suche", "2", 2));
    let singles = [
        "/suche?farbe=9",
        "/suche?page=3",
        "/suche?farbe=9&Page=2",
        "/suche?seite=2&p=1",
    ];
    l.extend(singles.map(String::from));
    let c = crawl(&star(&l), guard()).await;

    let two: Vec<String> = combos("/suche", "1", 2)
        .into_iter()
        .chain(combos("/suche", "2", 2))
        .collect();
    assert_eq!(two.len(), 114, "Voraussetzung");
    // 29 Kombinationen vor der Schwelle, ab der dreißigsten (eingeschlossen) noch 50.
    let got: Vec<String> = c.fetched("/suche");
    let want: Vec<String> = full(&two[..79]);
    assert_eq!(
        got.iter().filter(|x| want.contains(x)).count(),
        79,
        "{got:#?}"
    );
    assert_eq!(
        got.len(),
        1 + 6 + 79 + 4,
        "ohne oder mit einem übrigen Namen nie abgewiesen"
    );
    assert_eq!(trapped(&c.path), sorted(full(&two[79..])));
    let e = only(&c.path);
    assert_eq!(e.short(), ("params", "site.test/suche", 79, 35));
    assert_eq!(
        e.detail["param_sets"], 30,
        "Klärung 11: Zahl beim Erreichen der Schwelle"
    );
    assert_eq!(e.examples, full(&two[79..84]));
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn the_parameter_threshold_is_exact() {
    // Genau 29 Kombinationen mit je zehn Werten: nie eine Abweisung, auch bei 290 Adressen.
    let sets = combos("/s", "0", 2);
    let twenty_nine: Vec<String> = (0..10)
        .flat_map(|v| {
            sets[..29]
                .iter()
                .map(move |s| s.replace("=0", &format!("={v}")))
        })
        .collect();
    let c = crawl(&star(&twenty_nine), guard()).await;
    assert_eq!(c.fetched("/s?").len(), 290);
    assert!(evidence(&c.path).is_empty());

    // 30 Kombinationen und genau 79 Adressen: alles aufgenommen, kein Beleg. Eine mehr: ein Beleg, eine Abweisung.
    let mut l = sets[..30].to_vec();
    l.extend((1..=50).map(|v| format!("/s?farbe=v{v}&groesse=1")));
    let c = crawl(&star(&l[..79]), guard()).await;
    assert_eq!(c.fetched("/s?").len(), 79);
    assert!(evidence(&c.path).is_empty(), "{:?}", evidence(&c.path));
    let c = crawl(&star(&l), guard()).await;
    assert_eq!(c.fetched("/s?").len(), 79);
    assert_eq!(only(&c.path).short(), ("params", "site.test/s", 79, 1));

    // `param_extra_urls = 0`: schon die Adresse, die die Schwelle erreicht, wird abgewiesen.
    let cfg = with(guard(), |c| {
        c.trap_guard.param_sets = 5;
        c.trap_guard.param_extra_urls = 0;
    });
    let c = crawl(&star(&sets[..6]), cfg).await;
    assert_eq!(c.fetched("/s?"), full(&sets[..4]));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (4, 2));
    assert_eq!(e.detail["param_sets"], 5);
}

// spec: CRAWL-153
#[tokio::test]
async fn sets_ignore_order_values_and_paging_names() {
    // Zwei verschiedene Mengen: {a, b} und {a, c}. Schwelle 3 wird nicht erreicht.
    let l = [
        "/s?a=1&b=2",
        "/s?b=1&a=9",
        "/s?a=1&b=2&a=3",
        "/s?a&b",
        "/s?a=1&b=2&page=4",
        "/s?PAGE=2&a=1&b=2",
        "/s?a=1&c=1&p=1",
        "/s?a=1&c=1&paged=1&seite=2",
        "/s?a=1&c=1&pg=1",
        "/s?a=1&c=1&offset=10",
        "/s?a=1&c=1&Start=10",
        // höchstens ein übriger Name
        "/s?d=1",
        "/s?d=1&page=2",
        "/s?page=1&start=2",
        "/s?e=1&seite=2&offset=3",
        "/s?druck",
    ];
    let cfg = || {
        with(guard(), |c| {
            c.trap_guard.param_sets = 3;
            c.trap_guard.param_extra_urls = 0;
        })
    };
    let c = crawl(&star(&l), cfg()).await;
    assert_eq!(
        c.fetcher.log().len(),
        1 + l.len(),
        "{:#?}",
        trapped(&c.path)
    );
    assert!(evidence(&c.path).is_empty());

    // Die dritte Menge löst aus; `Seite` in einem anderen Pfad zählt für dessen eigenen Stamm.
    let mut more: Vec<&str> = l.to_vec();
    more.extend(["/anders?a=1&d=1", "/s?a=1&d=1", "/s?a=5&b=5", "/s?d=7"]);
    let c = crawl(&star(&more), cfg()).await;
    assert_eq!(trapped(&c.path), full(&["/s?a=1&d=1", "/s?a=5&b=5"]));
    assert_eq!(only(&c.path).pattern, "site.test/s");
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn the_path_stem_uses_placeholders_and_ignores_priority_rules() {
    // Klärung 11: Auch mit einer treffenden Vorrangregel ist der Pfadstamm der des normalen Musterschlüssels.
    let l = [
        "/k/1?a=1&b=1",
        "/k/2?a=1&c=1",
        "/k/3?b=1&c=1",
        "/k/4?a=1&b=1",
    ];
    for rules in [vec![], vec!["https://site\\.test/k/.*".to_owned()]] {
        let c = crawl(
            &star(&l),
            with(guard(), |c| {
                c.trap_guard.param_sets = 3;
                c.trap_guard.param_extra_urls = 1;
                c.limits.pattern_rules = rules;
            }),
        )
        .await;
        assert_eq!(only(&c.path).short(), ("params", "site.test/k/{n}", 3, 1));
        assert_eq!(trapped(&c.path), full(&["/k/4?a=1&b=1"]));
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn a_filter_trap_does_not_cost_the_products() {
    // Shop, dessen Kategorie alle 63 Kombinationen mit je drei Werten verlinkt: Die Kombinationen werden gebremst, Produkte,
    // Blätterseiten und einzelne Filter nicht.
    let mut l: Vec<String> = ["1", "2", "3"]
        .iter()
        .flat_map(|v| combos("/schuhe", v, 1))
        .collect();
    l.extend(range("/schuhe?page=", 2..=100));
    let first = page("Schuhe", &l);
    let shop = site(move |a| {
        Some(match a.target.as_str() {
            "/" => page("Start", &["/schuhe"]),
            "/schuhe" => first.clone(),
            _ if a.path == "/schuhe" => match a.num("page") {
                Some(p) => page(&a.target, &range("/produkt/", p * 3..=p * 3 + 2)),
                None => page::<&str>(&a.target, &[]),
            },
            t => page::<&str>(t, &[]),
        })
    });
    let c = crawl(&shop, guard()).await;
    assert_eq!(c.fetched("/produkt/").len(), 99 * 3);
    assert_eq!(c.fetched("/schuhe?page=").len(), 99);
    let e = only(&c.path);
    assert_eq!(e.short(), ("params", "site.test/schuhe", 79, 3 * 57 - 79));
    assert_consistent(&c);
}

// ---------------------------------------------------------------------------------------------------------
// 4 content
// ---------------------------------------------------------------------------------------------------------

/// Verteiler `/v/<name>` mit je `step` Zielen; der nächste Verteiler steht zuletzt, seine Ziele werden also erst gefunden,
/// wenn alle früheren abgerufen sind. `target` liefert die Antworten der Ziele.
fn drip(
    paths: Vec<String>,
    step: usize,
    target: impl Fn(&Ask) -> Option<Reply> + Send + Sync + 'static,
) -> Site {
    let name = |i: usize| {
        let c = |n: usize| char::from(b'a' + (n % 26) as u8);
        format!("/v/v{}{}{}", c(i / 676), c(i / 26), c(i))
    };
    let mut pages: BTreeMap<String, Reply> = BTreeMap::new();
    let chunks: Vec<&[String]> = paths.chunks(step).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        let mut l = chunk.to_vec();
        if i + 1 < chunks.len() {
            l.push(name(i + 1));
        }
        pages.insert(name(i), page(&name(i), &l));
    }
    pages.insert("/".into(), page("Start", &[name(0)]));
    site(move |a| pages.get(&a.target).cloned().or_else(|| target(a)))
}

fn same() -> Reply {
    page::<&str>("Immer dieselbe Seite", &[])
}

// spec: CRAWL-153
#[tokio::test]
async fn the_same_page_under_many_addresses_locks_the_pattern_after_twenty() {
    let l = range("/gleich/", 1..=200);
    let c = crawl(&drip(l.clone(), 10, |_| Some(same())), guard()).await;
    assert_eq!(c.fetched("/gleich/"), full(&l[..20]));
    let e = only(&c.path);
    assert_eq!(e.short(), ("content", "site.test/gleich/{n}", 20, 180));
    assert_eq!(e.detail["pages"], 20);
    assert_eq!(e.detail["same_pages"], 20);
    assert_eq!(e.detail["share"], 100);
    let hash = strings(
        &c.path,
        "SELECT DISTINCT hash FROM q_urls WHERE address LIKE '%/gleich/%'",
    );
    assert_eq!(
        hash,
        [e.detail["hash"].as_str().unwrap()],
        "Hash wie in Spalte `hash`"
    );
    assert_eq!(e.examples, full(&l[20..25]));
    assert_consistent(&c);
    // 200 verlinkt, 20 abgerufen
    assert_eq!(link_targets(&c.path, "/gleich/").len(), 200);

    // Alle 200 auf einer Seite: Sie stehen schon in der Warteschlange und werden noch abgerufen.
    let mut all = l.clone();
    all.push("/v".into());
    let queued = star(&all).over(
        &l.iter()
            .map(|p| (p.as_str(), same()))
            .chain([("/v", page("spät", &["/gleich/201"]))])
            .collect::<Vec<_>>(),
    );
    let c = crawl(&queued, guard()).await;
    assert_eq!(c.fetched("/gleich/").len(), 200);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (200, 1));
    assert_eq!(e.examples, full(&["/gleich/201"]));
}

// spec: CRAWL-153
#[tokio::test]
async fn content_locks_exactly_at_the_minimum_and_the_share() {
    // Je Verteiler eine Adresse: Nach jeder Seite wird neu entschieden. `different` Seiten sind verschieden, der Rest gleich.
    let l = range("/m/", 1..=60);
    for (different, min, share, want) in [
        // 19 Seiten genügen nicht, 20 schon.
        (0u32, 20u32, 80u32, 20usize),
        (0, 2, 80, 2),
        // 16 von 20 = 80 %.
        (4, 20, 80, 20),
        // 15 von 20 = 75 %; 20 von 25 = 80 %.
        (5, 20, 80, 25),
        // 5 verschiedene: 100 % werden nie erreicht.
        (1, 20, 100, 60),
        (0, 20, 100, 20),
        // Halbe-halbe: 30 von 60.
        (30, 20, 50, 60),
        (29, 20, 50, 58),
    ] {
        let site = drip(l.clone(), 1, move |a| {
            let n: u32 = a.segments()[1].parse().unwrap();
            Some(if n <= different {
                page::<&str>(&a.target, &[])
            } else {
                same()
            })
        });
        let c = crawl(
            &site,
            with(guard(), |c| {
                c.trap_guard.content_min_pages = min;
                c.trap_guard.content_share = share;
            }),
        )
        .await;
        assert_eq!(
            c.fetched("/m/").len(),
            want,
            "{different} verschiedene, mindestens {min}, Anteil {share}"
        );
        assert_consistent(&c);
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn content_recognises_the_share_after_many_different_pages() {
    // Klärung 12 und Nachtrag 3: 200 verschiedene Seiten (mehr als die 128 gemerkten Hashes), dann gleiche. Mit
    // Anteil 50 % ist die Schwelle nach genau 200 gleichen erreicht: nie früher, und sie wird erkannt.
    let l = range("/m/", 1..=450);
    let site = drip(l, 1, |a| {
        let n: u32 = a.segments()[1].parse().unwrap();
        Some(if n <= 200 {
            page::<&str>(&a.target, &[])
        } else {
            same()
        })
    });
    let c = crawl(&site, with(guard(), |c| c.trap_guard.content_share = 50)).await;
    assert_eq!(c.fetched("/m/").len(), 400);
    assert_eq!(only(&c.path).rejected, 50);

    // 450 verschiedene Seiten: nie gesperrt, auch nicht bei Anteil 1 % (je Hash 1 von 101 und mehr).
    let l = range("/m/", 1..=450);
    let site = drip(l, 10, |a| Some(page::<&str>(&a.target, &[])));
    let c = crawl(
        &site,
        with(guard(), |c| c.trap_guard.content_min_pages = 101),
    )
    .await;
    assert_eq!(c.fetched("/m/").len(), 450);
    let c = crawl(
        &site,
        with(guard(), |c| {
            c.trap_guard.content_min_pages = 101;
            c.trap_guard.content_share = 1;
        }),
    )
    .await;
    assert_eq!(c.fetched("/m/").len(), 450);
    assert!(evidence(&c.path).is_empty());
}

// spec: CRAWL-153
#[tokio::test]
async fn errors_other_types_empty_and_nearly_empty_pages_do_not_count_as_same_content() {
    let words = |n: usize| {
        let w: Vec<String> = (0..n)
            .map(|i| format!("wort{}", char::from(b'a' + i as u8)))
            .collect();
        raw_html(format!(
            "<!doctype html><html><head><title>Ein Titel mit einigen Wörtern</title></head><body><p>{}</p>\
             <script>var a = 'diese vielen Wörter im Skript sind auf der Seite nicht zu sehen';</script></body></html>",
            w.join(" ")
        ))
    };
    type Case = (&'static str, Reply, usize);
    let cases: Vec<Case> = vec![
        ("Fehlerseite 404", same().status(404), 60),
        ("Fehlerseite 500", same().status(500), 60),
        (
            "Text statt HTML",
            file("text/plain", &"gleiches Wort ".repeat(20)),
            60,
        ),
        ("leerer Body", raw_html(""), 60),
        ("neun Wörter", words(9), 60),
        ("zehn Wörter", words(10), 20),
        ("Status 203", same().status(203), 20),
    ];
    let mut bad = Vec::new();
    for (name, reply, want) in cases {
        let site = drip(range("/m/", 1..=60), 10, move |_| Some(reply.clone()));
        let c = crawl(&site, guard()).await;
        let n = c.fetched("/m/").len();
        if n != want {
            bad.push(format!("{name}: {n} statt {want}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// spec: CRAWL-153
#[tokio::test]
async fn pages_that_do_not_count_do_not_dilute_the_share() {
    // Zwischen je zwei gleichen Seiten eine Fehlerseite und eine Weiterleitung: Gesperrt wird nach 20 gleichen Seiten.
    let site = drip(range("/m/", 1..=120), 1, |a| {
        let n: u32 = a.segments().get(1)?.parse().ok()?;
        Some(match n % 3 {
            0 => same(),
            1 => page::<&str>(&a.target, &[]).status(404),
            _ => redirect("/ziel"),
        })
    });
    let c = crawl(&site, guard()).await;
    assert_eq!(c.fetched("/m/").len(), 60);
    let e = only(&c.path);
    assert_eq!((e.detail["pages"].as_i64(), e.admitted), (Some(20), 60));
}

// spec: CRAWL-153
#[tokio::test]
async fn only_tracked_patterns_and_the_affected_pattern_are_locked() {
    // Statische Adressen haben kein verfolgtes Muster; dasselbe gilt für ein anderes Muster mit gleichem Inhalt unter der
    // Mindestzahl.
    let mut l: Vec<String> = (0..60)
        .map(|i| {
            format!(
                "/fest/{}{}",
                char::from(b'g' + i / 10),
                char::from(b'g' + i % 10)
            )
        })
        .collect();
    l.extend(range("/neben/", 1..=19));
    l.extend(range("/falle/", 1..=60));
    l.extend(range("/echt/", 1..=60));
    let site = drip(l, 10, |a| {
        Some(if a.path.starts_with("/echt/") {
            page::<&str>(&a.target, &[])
        } else {
            same()
        })
    });
    let c = crawl(&site, guard()).await;
    let n = |p: &str| c.fetched(p).len();
    assert_eq!((n("/fest/"), n("/neben/"), n("/echt/")), (60, 19, 60));
    let e = only(&c.path);
    assert_eq!(
        (e.signal.as_str(), e.pattern.as_str()),
        ("content", "site.test/falle/{n}")
    );
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn with_rendering_the_visible_text_after_rendering_decides() {
    // Gleicher Quelltext, verschiedener Text: alle 60. Verschiedener Quelltext, gleicher sichtbarer Text: gesperrt.
    let distributor = |url: &str, step: u32| -> Option<Vec<String>> {
        let at = url.trim_start_matches("https://site.test");
        let i = match at {
            "/" => return Some(vec!["/v/vaaa".into()]),
            p if p.starts_with("/v/") => u32::from(p.as_bytes()[p.len() - 1] - b'a'),
            _ => return None,
        };
        let mut l = range("/m/", i * step + 1..=i * step + step);
        if i < 5 {
            l.push(format!("/v/vaa{}", char::from(b'b' + i as u8)));
        }
        Some(l)
    };
    let l = range("/m/", 1..=60);

    let c = crawl_rendered(
        &drip(l.clone(), 10, |_| Some(same())),
        guard(),
        move |url| {
            let links = distributor(url, 10).unwrap_or_default();
            Some(dom(page(url, &links).body))
        },
    )
    .await;
    assert_eq!(c.fetched("/m/").len(), 60);
    assert!(evidence(&c.path).is_empty(), "{:?}", evidence(&c.path));

    let different = drip(l, 10, |a| Some(page::<&str>(&a.target, &[])));
    let c = crawl_rendered(&different, guard(), move |url| {
        Some(match distributor(url, 10) {
            Some(links) => dom(page(url, &links).body),
            // Kennung im Markup, die niemand sieht.
            None => dom(same()
                .body
                .replace("<h1>", &format!("<h1 data-id=\"{url}\">"))),
        })
    })
    .await;
    assert_eq!(c.fetched("/m/").len(), 20);
    assert_eq!(
        only(&c.path).short(),
        ("content", "site.test/m/{n}", 20, 40)
    );
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn links_found_only_after_rendering_are_braked_too() {
    let c = crawl_rendered(
        &star(&["/x/x/x/roh"]),
        with(guard(), |c| c.trap_guard.evidence_pages = 1),
        |url| {
            let l: &[&str] = if url.ends_with(".test/") {
                &["/x/x/x/roh", "/x/x/x/neu", "/gut"]
            } else {
                &[]
            };
            Some(dom(page(url, l).body))
        },
    )
    .await;
    assert_eq!(c.fetched("/x/"), full(&["/x/x/x/roh"]));
    assert_eq!(c.fetched("/gut").len(), 1);
    assert_eq!(only(&c.path).short(), ("repeat", "site.test/x/", 1, 1));
}

// spec: CRAWL-153
#[tokio::test]
async fn without_the_stored_hash_content_has_no_effect() {
    let c = crawl(
        &drip(range("/m/", 1..=60), 10, |_| Some(same())),
        with(guard(), |c| c.extraction.hash = false),
    )
    .await;
    assert_eq!(c.fetched("/m/").len(), 60, "Klärung 12");
    assert!(evidence(&c.path).is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// 5 level
// ---------------------------------------------------------------------------------------------------------

/// Tiefe 1: `one` Seiten, Tiefe 2: `two`, davon `patterned` unter `/p/<n>`, der Rest statisch.
fn levels(one: u32, two: u32, patterned: u32) -> Site {
    let letters = |i: u32| {
        let c = |n: u32| char::from(b'g' + (n % 20) as u8);
        format!("{}{}{}", c(i / 400), c(i / 20), c(i))
    };
    let first: Vec<String> = (0..one).map(|i| format!("/eins/{}", letters(i))).collect();
    let mut second = range("/p/", 1..=patterned);
    second.extend((patterned..two).map(|i| format!("/zwei/{}", letters(i))));
    let hub = page("Verteiler", &second);
    let start = page("Start", &first);
    let hub_at = first[0].clone();
    site(move |a| {
        Some(match a.target.as_str() {
            "/" => start.clone(),
            t if t == hub_at => hub.clone(),
            t => page::<&str>(t, &[]),
        })
    })
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_level_growing_tenfold_leaves_evidence_and_loses_nothing() {
    // Zahlen des Kriteriums mit Standardschwellen: 100 Seiten, dann 1 000, davon 900 eines Musters.
    let c = crawl(&levels(100, 1_000, 900), guard()).await;
    assert_eq!(c.fetcher.log().len(), 1 + 100 + 1_000);
    let e: Vec<Evidence> = evidence(&c.path);
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].short(), ("level", "site.test/p/{n}", 900, 0));
    let d = &e[0].detail;
    assert_eq!(
        (
            &d["depth"],
            &d["pages"],
            &d["previous_pages"],
            &d["pattern_pages"]
        ),
        (&2.into(), &1_000.into(), &100.into(), &900.into())
    );
    assert_eq!(e[0].examples, full(&range("/p/", 1..=5)));
    for k in ["discarded_trap_guard", "trap_patterns", "restricted"] {
        assert_eq!(number(&c.path, k), 0, "{k}");
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn level_thresholds_are_exact() {
    // 10 Seiten, dann 100, davon 90 eines Musters.
    let site = levels(10, 100, 90);
    for (factor, min, share, want) in [
        (9.99, 100, 90, true),
        // „mehr als“ das Zehnfache
        (10.0, 100, 90, false),
        (9.99, 101, 90, false),
        (9.99, 100, 91, false),
        (1.01, 1, 1, true),
    ] {
        let c = crawl(
            &site,
            with(guard(), |c| {
                c.trap_guard.level_factor = factor;
                c.trap_guard.level_min_urls = min;
                c.trap_guard.level_share = share;
            }),
        )
        .await;
        let hit = evidence(&c.path)
            .iter()
            .any(|e| e.signal == "level" && e.pattern == "site.test/p/{n}");
        assert_eq!(
            hit, want,
            "Faktor {factor}, mindestens {min}, Anteil {share}"
        );
        assert_eq!(c.fetcher.log().len(), 111);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 6 Signale einzeln, Reihenfolge, Wächter aus
// ---------------------------------------------------------------------------------------------------------

/// Welt mit allen Fallen, zum Teil endlos, und 20 gewöhnlichen Seiten.
fn world(a: &Ask) -> Option<Reply> {
    let letters: Vec<String> = (b'a'..b'a' + 20)
        .map(|c| char::from(c).to_string())
        .collect();
    let mut l: Vec<String> = Vec::new();
    match a.segments().as_slice() {
        [] => {
            l.extend(letters.iter().map(|c| format!("/info/{c}")));
            l.extend(
                [
                    "/a/b/",
                    "/x/",
                    "/T/a1/",
                    "/suche",
                    "/kalender?monat=1",
                    "/verteiler/a",
                    "/baum/1",
                    "/sitzung/1",
                    "https://zwei.site.test/a/b/",
                ]
                .map(String::from),
            );
        }
        ["info", _] => {}
        ["a", "b", ..] => l.push(format!("{}a/b/", a.path)),
        ["x", ..] => l.push(format!("{}x/", a.path)),
        ["T", rest @ ..] => l.push(format!("{}s{}/", a.path, rest.len())),
        ["suche"] if a.query.is_empty() => {
            l.extend(combos("/suche", "1", 1));
            l.extend(combos("/suche", "2", 2));
        }
        ["suche"] => {}
        ["kalender"] => l.push(format!("/kalender?monat={}", a.num("monat")? + 1)),
        ["verteiler", c] => {
            let i = u32::from(c.as_bytes()[0] - b'a');
            if i >= 8 {
                return None;
            }
            l.extend(range("/gleich/", i * 10 + 1..=i * 10 + 10));
            l.extend(range("/fehlt/", i * 10 + 1..=i * 10 + 10));
            l.push(format!("/verteiler/{}", char::from(b'b' + i as u8)));
        }
        ["gleich", _] => return Some(same()),
        ["fehlt", _] => return Some(page::<&str>("Fehler", &[]).status(404)),
        ["baum", n] => {
            let n: u32 = n.parse().ok()?;
            l.extend(range("/baum/", n * 3..=n * 3 + 2));
        }
        // Jede Seite vergibt neue Sitzungskennungen.
        ["sitzung", _] => {
            let sid = a.num("sid").unwrap_or(1).wrapping_mul(31).wrapping_add(7) % 1_000_000;
            l.extend((1..=3).map(|n| format!("/sitzung/{n}?sid={}", sid + n)));
        }
        _ => return None,
    }
    Some(page(&format!("{}{}", a.host, a.target), &l))
}

fn world_config() -> CrawlConfig {
    with(guard(), |c| {
        c.limits.max_urls_per_pattern = 50;
        c.trap_guard.level_factor = 2.0;
        c.trap_guard.level_min_urls = 20;
        c.trap_guard.level_share = 20;
    })
}

// spec: CRAWL-153
// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guard_and_cap_together_end_every_trap_and_keep_the_ordinary_pages() {
    let c = crawl(&site(world), world_config()).await;
    assert_eq!(
        text_key(&c.path, "end_reason").as_deref(),
        Some("queue_empty")
    );
    assert_eq!(
        text_key(&c.path, "completeness").as_deref(),
        Some("complete")
    );
    assert_eq!(c.fetched("/info/").len(), 20);
    let e = evidence(&c.path);
    let got: Vec<(&str, &str, i64)> = e
        .iter()
        .filter(|e| e.signal != "level")
        .map(|e| {
            (
                e.signal.as_str(),
                e.pattern.trim_end_matches('/'),
                e.admitted,
            )
        })
        .collect();
    // `/gleich/<n>` wird nach 20 Seiten vom Wächter gesperrt, nie am Deckel. `/sitzung/<n>?sid` und die Zählfallen fängt der
    // Deckel. `/sitzung/1` ohne Parameter ist ein eigenes Muster mit einer Adresse.
    assert_eq!(
        got,
        [
            ("repeat", "site.test/a/b", 3),
            ("cap", "site.test/baum/{n}", 50),
            ("cap", "site.test/fehlt/{n}", 50),
            ("content", "site.test/gleich/{n}", 20),
            ("cap", "site.test/kalender?monat", 50),
            ("cap", "site.test/sitzung/{n}?sid", 50),
            ("params", "site.test/suche", 79),
            ("depth", "site.test/t/a1/s1/s2/s3/s4/s5/s6/s7/s8", 3),
            ("repeat", "site.test/x", 3),
            ("repeat", "zwei.site.test/a/b", 3),
        ]
    );
    assert_eq!(number(&c.path, "trap_patterns"), 10);
    assert_consistent(&c);

    // Mit 8 Threads gelten die Obergrenzen; gewöhnliche Seiten fehlen nie.
    let c = crawl(&site(world), with(world_config(), |c| c.speed.threads = 8)).await;
    assert_eq!(c.fetched("/info/").len(), 20);
    assert_no_duplicates(&c.fetcher.log());
    for e in evidence(&c.path) {
        let max = match e.signal.as_str() {
            "repeat" | "depth" => 3,
            "params" => 79,
            "level" => continue,
            _ => 50,
        };
        assert!(e.admitted <= max, "{e:?}");
    }
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn each_signal_works_alone() {
    let l = [
        "/r/r/r/r",
        "/1/b/c/d/e/f/g/h/i/j/k",
        "/q?a=1&b=1",
        "/q?a=1&c=1",
        "/q?b=1&c=1",
    ];
    for (s, name) in [
        (TrapGuardSignal::Repeat, "repeat"),
        (TrapGuardSignal::Depth, "depth"),
        (TrapGuardSignal::Params, "params"),
        (TrapGuardSignal::Content, "content"),
    ] {
        let mut start = l.map(String::from).to_vec();
        start.extend(range("/g/", 1..=6));
        start.push("/spaet".into());
        let site = star(&start).over(
            &range("/g/", 1..=6)
                .iter()
                .map(|p| (p.as_str(), same()))
                .chain([("/spaet", page("spät", &["/g/7"]))])
                .collect::<Vec<_>>(),
        );
        let c = crawl(
            &site,
            with(one(s), |c| {
                c.trap_guard.evidence_pages = 0;
                c.trap_guard.param_sets = 3;
                c.trap_guard.param_extra_urls = 0;
                c.trap_guard.content_min_pages = 5;
            }),
        )
        .await;
        assert_eq!(only(&c.path).signal, name);
        assert_eq!(trapped(&c.path).len(), 1);
    }
}

// spec: CRAWL-153
#[tokio::test]
async fn a_url_with_several_signals_counts_only_for_the_first() {
    // `/r/r/r/…` mit zwölf Segmenten trägt `repeat` und `depth`, mit Parametern auch `params`.
    let l = [
        "/r/r/r/a/b/c/d/e/f/g/h/i?a=1&b=1",
        "/r/r/r/a/b/c/d/e/f/g/h/i?a=1&c=1",
        "/k/a/b/c/d/e/f/g/h/i/j/l?a=1&b=1",
        "/k/a/b/c/d/e/f/g/h/i/j/l?a=1&c=1",
    ];
    let c = crawl(
        &star(&l),
        with(guard(), |c| {
            c.trap_guard.evidence_pages = 1;
            c.trap_guard.param_sets = 2;
            c.trap_guard.param_extra_urls = 0;
        }),
    )
    .await;
    let e = evidence(&c.path);
    let got: Vec<_> = e
        .iter()
        .map(|e| (e.signal.as_str(), e.admitted, e.rejected))
        .collect();
    assert_eq!(got, [("depth", 1, 1), ("repeat", 1, 1)]);
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn switched_off_nothing_changes() {
    // Endliche Fassung der Fallen: Der Musterdeckel fehlt, deshalb nur, was von selbst endet.
    let mut l = combos("/suche", "1", 1);
    l.extend(range("/gleich/", 1..=60));
    l.extend(
        [
            "/x/x/x/x/x/1",
            "/x/x/x/x/x/2",
            "/x/x/x/x/x/3",
            "/x/x/x/x/x/4",
        ]
        .map(String::from),
    );
    l.push("/a/b/c/d/e/f/g/h/i/j/k/l".into());
    let site = drip(l, 10, |a| {
        Some(if a.path.starts_with("/gleich/") {
            same()
        } else {
            page::<&str>(&a.target, &[])
        })
    });
    let reference = crawl(&site, plain()).await;
    let off = crawl(
        &site,
        with(guard(), |c| {
            c.trap_guard.enabled = false;
            c.trap_guard.evidence_pages = 0;
            c.trap_guard.max_path_segments = 2;
            c.trap_guard.param_sets = 2;
            c.trap_guard.param_extra_urls = 0;
            c.trap_guard.content_min_pages = 2;
            c.trap_guard.level_factor = 1.01;
            c.trap_guard.level_min_urls = 1;
            c.trap_guard.level_share = 1;
        }),
    )
    .await;
    assert_eq!(off.fetcher.all(), reference.fetcher.all());
    for v in ["q_urls", "q_links"] {
        assert_eq!(dump(&off.path, v), dump(&reference.path, v), "{v}");
    }
    assert!(evidence(&off.path).is_empty());
    assert_eq!(number(&off.path, "restricted"), 0);
    // Gegenprobe: Derselbe Crawl mit Wächter verliert etwas.
    assert!(!trapped(&crawl(&site, guard()).await.path).is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// 7 Fundwege
// ---------------------------------------------------------------------------------------------------------

/// Wächter, der jede Adresse mit Signal sofort abweist.
fn strict() -> CrawlConfig {
    with(guard(), |c| {
        c.trap_guard.evidence_pages = 0;
        c.trap_guard.param_sets = 2;
        c.trap_guard.param_extra_urls = 0;
        c.trap_guard.content_min_pages = 2;
    })
}

/// Je Signal der Anfang einer Adresse, die es trägt; `content` braucht vorher zwei gleiche Seiten.
const CARRIERS: [(&str, &str); 4] = [
    ("repeat", "/x/x/x/"),
    ("depth", "/1a/1b/1c/1d/1e/1f/1g/1h/1i/1j/"),
    ("params", "/q?a=1&c="),
    ("content", "/gleich/"),
];

/// Startseite → `/vorlauf` (macht `params` und `content` scharf) → `/weg/a` … `/weg/c`, deren Antworten `via` liefert.
fn ways(via: impl Fn(&str, u32) -> Reply + Send + Sync + 'static, carrier: &'static str) -> Site {
    site(move |a| {
        Some(match a.target.as_str() {
            "/" => page(
                "Start",
                &["/q?a=1&b=1", "/gleich/1", "/gleich/2", "/weiter"],
            ),
            "/weiter" => page("Weiter", &["/weg/a", "/weg/b", "/weg/c"]),
            t if t.starts_with("/weg/") => {
                let i = u32::from(t.as_bytes()[5] - b'a') + 11;
                via(&format!("{carrier}{i}"), i)
            }
            t if t.starts_with("/gleich/") => same(),
            t if t.ends_with(".png") => file("image/png", "PNG"),
            t => page::<&str>(t, &[]),
        })
    })
}

// spec: CRAWL-153
// spec: CRAWL-030
#[tokio::test]
async fn every_signal_brakes_links_and_everything_treated_like_links() {
    type Via = fn(&str, u32) -> Reply;
    type Tweak = fn(&mut CrawlConfig);
    fn head(h: String) -> Reply {
        page_with(&format!("Weg {h}"), &h.replace("&c", "&amp;c"), "")
    }
    let ways_in: [(&str, Tweak, Via); 9] = [
        ("Link", |_| {}, |t, _| page("Weg", &[t])),
        (
            "Rahmen (Klärung 8)",
            |_| {},
            |t, _| page_with("Weg", "", &format!("<iframe src=\"{}\"></iframe>", esc(t))),
        ),
        (
            "Canonical",
            |_| {},
            |t, _| head(format!("<link rel=\"canonical\" href=\"{t}\">")),
        ),
        (
            "Canonicals immer folgen",
            |c| c.advanced.always_follow_canonicals = true,
            |t, _| head(format!("<link rel=\"canonical\" href=\"{t}\">")),
        ),
        (
            "hreflang",
            |c| c.spider.hreflang = StoreCrawl::ON,
            |t, _| {
                head(format!(
                    "<link rel=\"alternate\" hreflang=\"en\" href=\"{t}\">"
                ))
            },
        ),
        (
            "rel next",
            |c| c.spider.pagination = StoreCrawl::ON,
            |t, _| head(format!("<link rel=\"next\" href=\"{t}\">")),
        ),
        (
            "Meta-Refresh",
            |_| {},
            |t, _| {
                head(format!(
                    "<meta http-equiv=\"refresh\" content=\"0;url={t}\">"
                ))
            },
        ),
        (
            "HTTP-Refresh",
            |_| {},
            |t, _| {
                let mut r = page::<&str>("Weg", &[]);
                r.headers.push(("refresh".into(), format!("0;url={t}")));
                r
            },
        ),
        (
            "Mobile Alternate",
            |c| c.spider.mobile_alternate = StoreCrawl::ON,
            |t, _| {
                head(format!(
                "<link rel=\"alternate\" media=\"only screen and (max-width: 640px)\" href=\"{t}\">"
            ))
            },
        ),
    ];
    let mut bad = Vec::new();
    for (name, tweak, via) in ways_in {
        for (signal, carrier) in CARRIERS {
            let site = ways(via, carrier);
            let targets: Vec<String> = (11..=13).map(|i| u(&format!("{carrier}{i}"))).collect();
            let off = crawl(&site, with(plain(), tweak)).await;
            let open = targets.iter().filter(|t| off.fetcher.count(t) == 1).count();
            let on = crawl(&site, with(strict(), tweak)).await;
            let got = trapped(&on.path);
            if open != 3 || got != targets {
                bad.push(format!(
                    "{name}, {signal}: ohne Wächter {open} von 3; abgewiesen {got:?}"
                ));
            } else {
                assert_consistent(&on);
                // Daneben kann `/gleich/<n>` gesperrt sein, ohne etwas abgewiesen zu haben.
                let by: Vec<(String, i64)> = brakes(&on.path)
                    .into_iter()
                    .filter(|e| e.rejected > 0)
                    .map(|e| (e.signal, e.rejected))
                    .collect();
                assert_eq!(by, [(signal.to_owned(), 3)], "{name}");
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// spec: CRAWL-153
#[tokio::test]
async fn redirect_targets_and_resources_are_never_rejected() {
    type Via = fn(&str, u32) -> Reply;
    let exempt: [(&str, Via); 5] = [
        ("Weiterleitung", |t, _| redirect(t)),
        ("Bild", |t, _| {
            page_with("Weg", "", &format!("<img src=\"{}\" alt=\"\">", esc(t)))
        }),
        ("CSS", |t, _| {
            page_with(
                "Weg",
                &format!("<link rel=\"stylesheet\" href=\"{}\">", esc(t)),
                "",
            )
        }),
        ("Skript", |t, _| {
            page_with("Weg", &format!("<script src=\"{}\"></script>", esc(t)), "")
        }),
        ("Medien", |t, _| {
            page_with("Weg", "", &format!("<video src=\"{}\"></video>", esc(t)))
        }),
    ];
    let mut bad = Vec::new();
    for (signal, carrier) in CARRIERS {
        for (name, via) in exempt {
            let c = crawl(&ways(via, carrier), strict()).await;
            let n = (11..=13)
                .filter(|i| c.fetcher.count(&format!("{carrier}{i}")) == 1)
                .count();
            if n != 3 || !trapped(&c.path).is_empty() {
                bad.push(format!(
                    "{name}, {signal}: {n} von 3, {:?}",
                    trapped(&c.path)
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// spec: CRAWL-153
#[tokio::test]
async fn start_and_list_urls_and_redirect_targets_count_but_resources_do_not() {
    // Drei Plätze: Die Startadresse belegt einen, das Weiterleitungsziel einen, das Bild keinen; danach passt ein Link.
    let site = site(|a| {
        Some(match a.target.as_str() {
            "/x/x/x/start" => page_with(
                "Start",
                "",
                &format!(
                    "<img src=\"/x/x/x/bild\" alt=\"\">{}",
                    anchors(&["/um", "/spaet"])
                ),
            ),
            "/x/x/x/bild" => file("image/png", "PNG"),
            "/um" => redirect("/x/x/x/ziel"),
            "/spaet" => page("Spät", &["/spaeter"]),
            "/spaeter" => page("Später", &["/x/x/x/l1", "/x/x/x/l2"]),
            t => page::<&str>(t, &[]),
        })
    });
    let c = crawl_from(&site, guard(), spider("/x/x/x/start")).await;
    assert_eq!(trapped(&c.path), full(&["/x/x/x/l2"]));
    assert_eq!(only(&c.path).short(), ("repeat", "site.test/x/", 3, 1));

    // Startadresse trotz `evidence_pages = 0`.
    let c = crawl_from(&site, strict(), spider("/x/x/x/start")).await;
    assert_eq!(c.fetched("/x/x/x/start").len(), 1);

    // Liste: alle zehn werden abgerufen, ein Folgelink nicht.
    let l = range("/x/x/x/n", 1..=10);
    let site = star(&[""]).over(&[("/x/x/x/n1", page("Eins", &["/x/x/x/folge", "/frei"]))]);
    let c = crawl_from(
        &site,
        with(guard(), |c| c.limits.max_depth = Some(1)),
        list(&l),
    )
    .await;
    assert_eq!(c.fetched("/x/x/x/n").len(), 10);
    assert_eq!(c.fetched("/frei").len(), 1);
    assert_eq!(trapped(&c.path), full(&["/x/x/x/folge"]));
    assert_eq!(only(&c.path).admitted, 10);
    let c = crawl_from(&site, strict(), list(&l)).await;
    assert_eq!(c.fetcher.log().len(), 10);
    assert!(evidence(&c.path).is_empty());
}

// spec: CRAWL-153
#[tokio::test]
async fn sitemap_urls_are_braked_unless_exempt() {
    let locs: String = range("/x/x/x/n", 1..=8)
        .iter()
        .map(|p| format!("<url><loc>{}</loc></url>", u(p)))
        .collect();
    let map =
        format!("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{locs}</urlset>");
    let site = star(&["/info"]).over(&[("/sitemap.xml", file("application/xml", &map))]);
    for (exempt, want) in [(false, 3), (true, 8)] {
        let c = crawl(
            &site,
            with(guard(), |c| {
                c.sitemaps.urls = vec![u("/sitemap.xml")];
                c.limits.pattern_exempt_sitemap_urls = exempt;
            }),
        )
        .await;
        assert_eq!(c.fetched("/x/").len(), want, "ausgenommen: {exempt}");
        assert_eq!(trapped(&c.path).len(), 8 - want);
        assert_eq!(
            int(
                &c.path,
                "SELECT count(*) FROM q_sitemap_urls WHERE address LIKE '%/x/x/x/%'"
            ),
            8
        );
        assert_consistent(&c);
    }
}

// spec: CRAWL-153
// spec: CRAWL-154
#[tokio::test]
async fn a_rejected_url_reached_by_a_redirect_is_fetched_and_no_longer_counted() {
    let site =
        star(&["/x/x/x/eins", "/x/x/x/zwei", "/um"]).over(&[("/um", redirect("/x/x/x/eins"))]);
    let c = crawl(&site, strict()).await;
    assert_eq!(c.fetched("/x/"), full(&["/x/x/x/eins"]));
    assert_eq!(trapped(&c.path), full(&["/x/x/x/zwei"]));
    assert_eq!(only(&c.path).rejected, 1);
    assert_consistent(&c);
}

// spec: CRAWL-153
// spec: CRAWL-156
#[tokio::test]
async fn external_urls_carry_no_signal() {
    let mut l = range("https://fremd.example/x/x/x/n", 1..=6);
    l.extend(range("/andere/x/x/x/n", 1..=6));
    l.extend(range("/shop/x/x/x/n", 1..=6));
    let start = page("Shop", &l);
    let site = site(move |a| {
        Some(match a.target.as_str() {
            "/shop/" => start.clone(),
            t => page::<&str>(t, &[]),
        })
    });
    let c = crawl_from(
        &site,
        with(guard(), |c| c.scope.subfolder_only = true),
        spider("/shop/"),
    )
    .await;
    assert_eq!(c.fetched("https://fremd.example/").len(), 6);
    assert_eq!(c.fetched("/andere/").len(), 6);
    assert_eq!(c.fetched("/shop/x").len(), 3);
    assert_eq!(only(&c.path).pattern, "site.test/shop/x/");
}

// ---------------------------------------------------------------------------------------------------------
// 8 Zusammenspiel mit anderen Grenzen und dem Musterdeckel
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-153
// spec: CRAWL-152
#[tokio::test]
async fn earlier_checks_win_and_take_no_place() {
    // Ordnertiefe 4: `/x/x/x/d/e/f/<n>` scheitert daran und belegt keinen der drei Plätze des Wächters.
    let mut l = range("/x/x/x/d/e/f/s", 1..=5);
    l.extend(["/x/x/x/aus"].map(String::from));
    l.extend(range("/x/x/x/s", 1..=4));
    let c = crawl(
        &star(&l),
        with(guard(), |c| {
            c.limits.max_folder_depth = Some(4);
            c.scope.exclude = vec![".*/aus".into()];
        }),
    )
    .await;
    assert_eq!(c.fetched("/x/"), full(&range("/x/x/x/s", 1..=3)));
    assert_eq!(number(&c.path, "discarded_folder_depth"), 5);
    assert_eq!(only(&c.path).short(), ("repeat", "site.test/x/", 3, 1));
    assert_consistent(&c);
}

// spec: CRAWL-153
// spec: CRAWL-152
#[tokio::test]
async fn guard_and_cap_do_not_take_places_from_each_other() {
    // Vom Deckel abgewiesene URLs belegen keinen Platz des Wächters: Deckel 2, `evidence_pages` 3, sechs Adressen
    // `/x/x/x/<n>` → 1 und 2 aufgenommen, 3 bis 6 am Deckel; der Wächter hat nur zwei gesehen und weist nichts ab.
    let c = crawl(
        &star(&range("/x/x/x/", 1..=6)),
        with(guard(), |c| c.limits.max_urls_per_pattern = 2),
    )
    .await;
    assert_eq!(c.fetched("/x/").len(), 2);
    assert_eq!(only(&c.path).short(), ("cap", "site.test/x/x/x/{n}", 2, 4));
    assert_consistent(&c);

    // Umgekehrt: Der Wächter prüft zuerst. Vier von ihm abgewiesene URLs belegen keinen der drei Plätze des Deckels, die sie
    // sich über eine Vorrangregel mit `/m/<name>` teilen.
    let mut l = range("/m/x/x/x/s", 1..=4);
    l.extend(range("/m/s", 1..=4));
    let c = crawl(
        &star(&l),
        with(strict(), |c| {
            c.limits.max_urls_per_pattern = 3;
            c.limits.pattern_rules = vec!["https://site\\.test/m/.*".into()];
        }),
    )
    .await;
    assert_eq!(c.fetched("/m/"), full(&range("/m/s", 1..=3)));
    let e = evidence(&c.path);
    let short: Vec<_> = e.iter().map(Evidence::short).collect();
    assert_eq!(
        short,
        [
            ("cap", "https://site\\.test/m/.*", 3, 1),
            ("repeat", "site.test/m/x/", 0, 4),
        ]
    );
    assert_consistent(&c);

    // Beide Gründe an einem Muster: Der Wächter sperrt nach fünf gleichen Seiten, der Deckel griffe erst bei acht.
    let c = crawl(
        &drip(range("/g/", 1..=20), 1, |_| Some(same())),
        with(guard(), |c| {
            c.trap_guard.content_min_pages = 5;
            c.limits.max_urls_per_pattern = 8;
        }),
    )
    .await;
    assert_eq!(only(&c.path).short(), ("content", "site.test/g/{n}", 5, 15));
}

// spec: CRAWL-153
#[tokio::test]
async fn the_newest_reason_counts() {
    // Klärung 7: `/x/x/x/a` steht zuerst als nofollow in der Datei und wird später vom Wächter abgewiesen.
    let site = star(&["/s"]).over(&[
        (
            "/",
            page_with(
                "Start",
                "",
                "<a rel=\"nofollow\" href=\"/x/x/x/a\">a</a><a href=\"/s\">s</a>",
            ),
        ),
        ("/s", page("S", &["/x/x/x/a"])),
    ]);
    let c = crawl(&site, strict()).await;
    assert_eq!(trapped(&c.path), full(&["/x/x/x/a"]));
    assert_eq!(only(&c.path).rejected, 1);
    assert_consistent(&c);
}

// spec: CRAWL-153
#[tokio::test]
async fn a_url_rejected_from_many_pages_and_with_fragments_counts_once() {
    let names: Vec<String> = (b'a'..b'a' + 12)
        .map(|c| format!("/s/{}", char::from(c)))
        .collect();
    let inner = names.clone();
    let site = site(move |a| {
        Some(match a.target.as_str() {
            "/" => page("Start", &inner),
            t if t.starts_with("/s/") => page(t, &["/x/x/x/a", "/x/x/x/a#oben", "/x/x/x/a#unten"]),
            t => page::<&str>(t, &[]),
        })
    });
    for fragments in [false, true] {
        let c = crawl(
            &site,
            with(strict(), |c| c.advanced.crawl_fragments = fragments),
        )
        .await;
        assert_eq!(c.fetched("/x/").len(), 0);
        assert_eq!(only(&c.path).rejected, 1, "Fragmente crawlen: {fragments}");
        assert_eq!(number(&c.path, "discarded_trap_guard"), 1);
    }
}
