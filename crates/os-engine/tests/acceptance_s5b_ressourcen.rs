// acceptance: independent
//! Unabhängige Abnahmetests zu den Grenzen je Ressourcentyp (01 CRAWL-157, Klärungen 2, 4, 8 und 13 vor dem Bau von S4 und
//! S5; Zusammenspiel mit dem Budget aus CRAWL-156 und den Zählern aus CRAWL-154).

mod acceptance_s45b_support;

use acceptance_s45b_support::*;
use os_model::{CrawlConfig, NetworkEntry};

const KEYS: [&str; 4] = [
    "skipped_images",
    "skipped_css",
    "skipped_javascript",
    "skipped_media",
];

fn limits(images: u64, css: u64, js: u64, media: u64) -> CrawlConfig {
    with(plain(), |c| {
        c.limits.max_image_urls = images;
        c.limits.max_css_urls = css;
        c.limits.max_javascript_urls = js;
        c.limits.max_media_urls = media;
    })
}

fn skipped(c: &Crawl) -> [i64; 4] {
    KEYS.map(|k| number(&c.path, k))
}

fn over_limit(c: &Crawl) -> Vec<String> {
    rejected(&c.path, "resource_limit")
}

/// CRAWL-157: Zähler gleich Zeilen, Zeilen ohne Statuscode in den Tabellen, nie abgerufen, Crawl nicht eingeschränkt.
fn assert_limits_consistent(c: &Crawl) {
    let rows = over_limit(c);
    assert_eq!(
        skipped(c).iter().sum::<i64>(),
        rows.len() as i64,
        "{rows:#?}"
    );
    for r in &rows {
        assert_eq!(c.fetcher.count(r), 0, "{r}");
        assert_eq!(
            int(
                &c.path,
                &format!(
                    "SELECT count(*) FROM q_urls WHERE address = '{r}' AND crawled = 0 AND status_code IS NULL"
                )
            ),
            1,
            "Klärung 13: Zeile ohne Statuscode für {r}"
        );
        assert!(
            int(
                &c.path,
                &format!("SELECT count(*) FROM q_links WHERE target_address = '{r}'")
            ) > 0,
            "Verweis auf {r} bleibt gespeichert"
        );
    }
    assert_eq!(number(&c.path, "restricted"), 0);
    assert_eq!(
        text_key(&c.path, "completeness").as_deref(),
        Some("complete")
    );
    assert_eq!(
        text_key(&c.path, "end_reason").as_deref(),
        Some("queue_empty")
    );
    assert_no_duplicates(&c.fetcher.log());
}

fn img(p: &str) -> String {
    format!("<img src=\"{p}\" alt=\"\">")
}
fn css(p: &str) -> String {
    format!("<link rel=\"stylesheet\" href=\"{p}\">")
}
fn js(p: &str) -> String {
    format!("<script src=\"{p}\"></script>")
}
fn video(p: &str) -> String {
    format!("<video src=\"{p}\"></video>")
}

/// Seite, deren Kopf und Inhalt aus diesen Elementen bestehen (`link` in den Kopf).
fn made_of<S: AsRef<str>>(name: &str, parts: &[S]) -> Reply {
    let (head, body): (Vec<&str>, Vec<&str>) = parts
        .iter()
        .map(AsRef::as_ref)
        .partition(|p| p.starts_with("<link") || p.starts_with("<style"));
    page_with(name, &head.concat(), &body.concat())
}

/// Antwortet auf Dateien nach Endung; alles andere ist eine Seite mit eigenem Text.
fn assets(a: &Ask) -> Reply {
    let kind = match a.path.rsplit('.').next().unwrap_or_default() {
        "png" => "image/png",
        "css" => "text/css",
        "js" => "application/javascript",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "woff2" => "font/woff2",
        "vtt" => "text/vtt",
        "swf" | "bin" => "application/octet-stream",
        _ => return page::<&str>(&a.target, &[]),
    };
    file(kind, "")
}

/// Feste Seiten, sonst [`assets`].
fn with_assets(pages: &[(&str, Reply)]) -> Site {
    site(|a| Some(assets(a))).over(pages)
}

fn next(p: &str) -> String {
    format!("<a href=\"{p}\">weiter</a>")
}

// ---------------------------------------------------------------------------------------------------------
// 1 Grenze genau am Wert
// ---------------------------------------------------------------------------------------------------------

/// 50 Seiten mit je zehn eigenen Bildern, zwei CSS-, zwei Skript- und zwei Mediendateien.
fn rich(a: &Ask) -> Option<Reply> {
    let i: u32 = match a.segments().as_slice() {
        [] => 0,
        ["seite", n] => n.parse().ok()?,
        _ => return Some(assets(a)),
    };
    let mut parts = Vec::new();
    for k in 0..10 {
        parts.push(img(&format!("/b/{}.png", i * 10 + k)));
    }
    for k in 0..2 {
        parts.push(css(&format!("/c/{}.css", i * 2 + k)));
        parts.push(js(&format!("/j/{}.js", i * 2 + k)));
        parts.push(video(&format!("/m/{}.mp4", i * 2 + k)));
    }
    if i < 49 {
        parts.push(next(&format!("/seite/{}", i + 1)));
    }
    Some(made_of(&a.target, &parts))
}

const FOLDERS: [&str; 4] = ["/b/", "/c/", "/j/", "/m/"];

fn counts(c: &Crawl) -> [usize; 4] {
    FOLDERS.map(|f| c.fetched(f).len())
}

fn pages(c: &Crawl) -> usize {
    c.fetched("/seite/").len() + c.fetcher.count("/")
}

// spec: CRAWL-157
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_limit_is_exact_and_touches_only_its_type() {
    // 500 Bilder, je 100 CSS-, Skript- und Mediendateien, 50 Seiten.
    let all = [500usize, 100, 100, 100];
    for (cfg, want) in [
        (limits(100, 0, 0, 0), [100, 100, 100, 100]),
        (limits(0, 40, 0, 0), [500, 40, 100, 100]),
        (limits(0, 0, 1, 0), [500, 100, 1, 100]),
        (limits(0, 0, 0, 99), [500, 100, 100, 99]),
        // genau so viele, wie es gibt, und eine mehr
        (limits(500, 100, 101, 100), all),
        (limits(499, 99, 99, 99), [499, 99, 99, 99]),
    ] {
        for threads in [1, 10] {
            let c = crawl(
                &site(rich),
                with(cfg.clone(), |c| c.speed.threads = threads),
            )
            .await;
            assert_eq!(counts(&c), want, "{threads} Threads");
            assert_eq!(pages(&c), 50, "interne Seiten bleiben unberührt");
            let left: Vec<i64> = all.iter().zip(want).map(|(a, w)| (*a - w) as i64).collect();
            assert_eq!(skipped(&c).to_vec(), left);
            assert_limits_consistent(&c);
        }
    }
}

// spec: CRAWL-157
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_default_values_requests_and_rows_stay_the_same() {
    let reference = crawl(&site(rich), plain()).await;
    assert_eq!(counts(&reference), [500, 100, 100, 100]);
    assert_eq!(skipped(&reference), [0; 4]);
    for cfg in [limits(0, 0, 0, 0), limits(500, 100, 100, 100)] {
        let c = crawl(&site(rich), cfg).await;
        assert_eq!(c.fetcher.all(), reference.fetcher.all());
        for v in ["q_urls", "q_links"] {
            assert_eq!(dump(&c.path, v), dump(&reference.path, v), "{v}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// 2 Welche Verweise zu welchem Typ gehören
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-157
// spec: CRAWL-038
#[tokio::test]
async fn every_way_of_embedding_counts_for_its_switch() {
    // Je Zeile: Element mit einer neuen Adresse und der Typ, dessen Grenze (1, schon belegt) sie überspringt.
    let table: [(&str, &str, usize); 17] = [
        ("img", "<img src=\"/z.png\" alt=\"\">", 0),
        (
            "picture",
            "<picture><source srcset=\"/z.png\"><img src=\"/a.png\" alt=\"\"></picture>",
            0,
        ),
        (
            "input type=image",
            "<input type=\"image\" src=\"/z.png\" alt=\"\">",
            0,
        ),
        ("poster", "<video poster=\"/z.png\"></video>", 0),
        (
            "url() im style-Block",
            "<style>p{background:url(/z.png)}</style>",
            0,
        ),
        (
            "preload as=image",
            "<link rel=\"preload\" as=\"image\" href=\"/z.png\">",
            0,
        ),
        ("stylesheet", "<link rel=\"stylesheet\" href=\"/z.css\">", 1),
        (
            "Schrift im style-Block",
            "<style>@font-face{font-family:z;src:url(/z.woff2)}</style>",
            1,
        ),
        ("object", "<object data=\"/z.bin\"></object>", 1),
        ("embed", "<embed src=\"/z.bin\">", 1),
        (
            "preload ohne as",
            "<link rel=\"preload\" href=\"/z.bin\">",
            1,
        ),
        (
            "preload mit unbekanntem as",
            "<link rel=\"preload\" as=\"fetch\" href=\"/z.bin\">",
            1,
        ),
        ("script", "<script src=\"/z.js\"></script>", 2),
        (
            "modulepreload",
            "<link rel=\"modulepreload\" href=\"/z.js\">",
            2,
        ),
        ("audio", "<audio src=\"/z.mp3\"></audio>", 3),
        (
            "source in video",
            "<video><source src=\"/z.mp4\"></video>",
            3,
        ),
        ("track", "<video><track src=\"/z.vtt\"></video>", 3),
    ];
    let mut bad = Vec::new();
    for (name, element, kind) in table {
        // `/` belegt jede Grenze, `/n` bringt das Element.
        let site = with_assets(&[
            (
                "/",
                made_of(
                    "Start",
                    &[
                        img("/a.png"),
                        css("/a.css"),
                        js("/a.js"),
                        video("/a.mp4"),
                        next("/n"),
                    ],
                ),
            ),
            ("/n", made_of("N", &[element])),
        ]);
        // `srcset` wird nur mit eigenem Schalter gelesen (CRAWL-055).
        let srcset = |c| with(c, |c: &mut CrawlConfig| c.extraction.srcset = true);
        let open = crawl(&site, srcset(plain())).await;
        if open.fetched("/z").len() != 1 {
            bad.push(format!(
                "{name}: ohne Grenze {} Abrufe",
                open.fetched("/z").len()
            ));
            continue;
        }
        let c = crawl(&site, srcset(limits(1, 1, 1, 1))).await;
        let mut want = [0; 4];
        want[kind] = 1;
        if skipped(&c) != want || !c.fetched("/z").is_empty() {
            bad.push(format!("{name}: {:?} statt {want:?}", skipped(&c)));
        } else {
            assert_limits_consistent(&c);
        }
        // Gegenprobe: Mit den Grenzen der drei anderen Typen wird sie abgerufen.
        let l: Vec<u64> = (0..4).map(|i| u64::from(i != kind)).collect();
        let c = crawl(&site, srcset(limits(l[0], l[1], l[2], l[3]))).await;
        if c.fetched("/z").len() != 1 || skipped(&c) != [0; 4] {
            bad.push(format!("{name}, Gegenprobe: {:?}", skipped(&c)));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// spec: CRAWL-157
// spec: CRAWL-040
#[tokio::test]
async fn files_named_in_a_stylesheet_count_for_their_own_type() {
    // `a.css` nennt zwei Schriften, ein weiteres Stylesheet und ein Bild. CSS-Grenze 3: a.css, erste und zweite Schrift; das
    // importierte Stylesheet steht im Quelltext zuerst, also: a.css, b.css, s1 – s2 übersprungen, oder in anderer
    // Reihenfolge; genau eine der vier fehlt.
    let sheet = "@import url(\"b.css\"); @font-face{font-family:a;src:url(s1.woff2)} \
                 @font-face{font-family:b;src:url(s2.woff2)} p{background:url(hg.png)}";
    let site = with_assets(&[
        ("/", made_of("Start", &[css("/f/a.css")])),
        ("/f/a.css", file("text/css", sheet)),
    ]);
    let c = crawl(&site, limits(0, 3, 0, 0)).await;
    assert_eq!(skipped(&c), [0, 1, 0, 0]);
    assert_eq!(
        c.fetched("/f/").len(),
        4,
        "drei der CSS-Grenze und das Bild"
    );
    assert_eq!(c.fetcher.count("/f/hg.png"), 1);
    assert_limits_consistent(&c);
    let c = crawl(&site, limits(0, 4, 0, 0)).await;
    assert_eq!(skipped(&c), [0; 4]);
}

// spec: CRAWL-157
#[tokio::test]
async fn frames_belong_to_no_type() {
    let l: Vec<String> = (1..=5)
        .map(|i| format!("<iframe src=\"/rahmen/{i}\"></iframe>"))
        .collect();
    let site = with_assets(&[
        (
            "/",
            made_of(
                "Start",
                &[
                    img("/a.png"),
                    css("/a.css"),
                    js("/a.js"),
                    video("/a.mp4"),
                    next("/n"),
                ],
            ),
        ),
        ("/n", made_of("N", &l)),
    ]);
    let c = crawl(&site, limits(1, 1, 1, 1)).await;
    assert_eq!(c.fetched("/rahmen/").len(), 5, "Klärung 8");
    assert_eq!(skipped(&c), [0; 4]);
}

// spec: CRAWL-157
#[tokio::test]
async fn a_switched_off_type_is_not_skipped_by_its_limit() {
    // Bilder werden gar nicht abgerufen: Das ist „bewusst nicht gelesen“ und kein Überspringen wegen der Grenze.
    let c = crawl(
        &site(rich),
        with(limits(1, 0, 0, 0), |c| c.spider.images.crawl = false),
    )
    .await;
    assert_eq!(counts(&c), [0, 100, 100, 100]);
    assert_eq!(skipped(&c), [0; 4]);
}

// ---------------------------------------------------------------------------------------------------------
// 3 Was zählt
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-157
#[tokio::test]
async fn an_image_on_many_pages_counts_once() {
    // 100 Seiten mit demselben Bild und einem eigenen; Grenze 51 → das gemeinsame und 50 eigene.
    let site = site(|a| {
        let i: u32 = match a.segments().as_slice() {
            [] => 1,
            ["seite", n] => n.parse().ok()?,
            _ => return Some(assets(a)),
        };
        let mut parts = vec![img("/b/logo.png"), img(&format!("/b/{i}.png"))];
        if i < 100 {
            parts.push(next(&format!("/seite/{}", i + 1)));
        }
        Some(made_of(&a.target, &parts))
    });
    let c = crawl(&site, limits(51, 0, 0, 0)).await;
    assert_eq!(pages(&c), 100);
    assert_eq!(c.fetched("/b/").len(), 51);
    assert_eq!(skipped(&c), [50, 0, 0, 0]);
    // Auch das übersprungene Bild zählt einmal.
    let c = crawl(&site, limits(1, 0, 0, 0)).await;
    assert_eq!(c.fetched("/b/"), full(&["/b/logo.png"]));
    assert_eq!(skipped(&c), [100, 0, 0, 0]);
    assert_limits_consistent(&c);
}

/// `/` bindet `/w1` ein (→ `/w2` → `/ziel.png`), dann über `/n` das Bild `/spaet.png`. `slow_ms` verzögert `/w1`.
fn chain(element: fn(&str) -> String, slow_ms: u64) -> Site {
    with_assets(&[
        ("/", made_of("Start", &[element("/w1"), next("/m")])),
        ("/w1", redirect("/w2").slow(slow_ms)),
        ("/w2", redirect("/ziel.png")),
        ("/m", made_of("M", &[next("/n")])),
        ("/n", made_of("N", &[next("/o")])),
        ("/o", made_of("O", &[next("/p")])),
        ("/p", made_of("P", &[element("/spaet.png")])),
    ])
}

// spec: CRAWL-157
// spec: CRAWL-072
#[tokio::test]
async fn redirects_keep_the_type_and_take_a_place_each() {
    // Ein Bild mit zwei Weiterleitungen davor zählt dreimal. Der Typ ist der des Verweises, nicht der der Antwort: Dieselbe
    // Kette zählt als Skript oder CSS, obwohl am Ende ein Bild steht.
    type Element = fn(&str) -> String;
    let types: [(Element, usize); 4] = [(img, 0), (css, 1), (js, 2), (video, 3)];
    for (element, kind) in types {
        for (n, want) in [
            // Grenze 1: Die Kette endet am ersten Ziel (Klärung 4).
            (1u64, (vec!["/w1"], 2)),
            (2, (vec!["/w1", "/w2"], 2)),
            (3, (vec!["/w1", "/w2", "/ziel.png"], 1)),
            (4, (vec!["/w1", "/w2", "/ziel.png", "/spaet.png"], 0)),
        ] {
            let mut l = [0u64; 4];
            l[kind] = n;
            let c = crawl(&chain(element, 0), limits(l[0], l[1], l[2], l[3])).await;
            let got: Vec<String> = c
                .fetcher
                .log()
                .into_iter()
                .filter(|x| x.contains("/w") || x.ends_with(".png"))
                .collect();
            assert_eq!(got, full(&want.0), "Typ {kind}, Grenze {n}");
            let mut left = [0i64; 4];
            left[kind] = want.1;
            assert_eq!(skipped(&c), left, "Typ {kind}, Grenze {n}");
            assert_limits_consistent(&c);
        }
    }
}

// spec: CRAWL-157
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_type_of_a_redirect_survives_a_pause() {
    // Pause, während `/w1` läuft: `/w2` wird erst nach dem Fortsetzen abgerufen und bleibt ein Bild. Grenze 3 ist mit dem
    // Ziel erschöpft, `/spaet.png` wird übersprungen.
    for (n, left) in [(1u64, 2), (2, 2), (3, 1), (4, 0)] {
        let c = paused(&chain(img, 700), limits(n, 0, 0, 0), |f| {
            f.count("/w1") == 1
        })
        .await;
        assert_eq!(c.fetcher.count("/w2"), 0, "Voraussetzung");
        let c = c.resume(&chain(img, 0), |_| {}).await;
        assert_eq!(skipped(&c), [left, 0, 0, 0], "Grenze {n}");
        assert_limits_consistent(&c);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 4 Dieselbe Datei als Ressource und als Link
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-157
#[tokio::test]
async fn a_skipped_image_found_later_by_a_link_is_fetched() {
    let site = with_assets(&[
        (
            "/",
            made_of(
                "Start",
                &[img("/a.png"), img("/b.png"), img("/c.png"), next("/n")],
            ),
        ),
        ("/n", made_of("N", &[next("/b.png"), img("/d.png")])),
    ]);
    let c = crawl(&site, limits(1, 0, 0, 0)).await;
    assert_eq!(c.fetcher.count("/b.png"), 1);
    // `/b.png` ist jetzt Seitenkandidat: weder übersprungen noch gezählt.
    assert_eq!(over_limit(&c), full(&["/c.png", "/d.png"]));
    assert_eq!(skipped(&c), [2, 0, 0, 0]);
    assert_limits_consistent(&c);
}

// spec: CRAWL-157
#[tokio::test]
async fn the_first_way_of_finding_a_url_decides_its_class() {
    // Zuerst Link, dann Bild: `/x.png` ist Seitenkandidat und belegt keinen Platz; `/y.png` passt noch.
    let site = with_assets(&[
        ("/", made_of("Start", &[next("/x.png"), next("/n")])),
        (
            "/n",
            made_of("N", &[img("/x.png"), img("/y.png"), img("/z.png")]),
        ),
    ]);
    let c = crawl(&site, limits(1, 0, 0, 0)).await;
    assert_eq!(
        (c.fetcher.count("/x.png"), c.fetcher.count("/y.png")),
        (1, 1)
    );
    assert_eq!(over_limit(&c), full(&["/z.png"]));

    // Zuerst Bild, dann Link: `/x.png` ist als Bild abgerufen und belegt den Platz.
    let site = with_assets(&[
        ("/", made_of("Start", &[img("/x.png"), next("/n")])),
        ("/n", made_of("N", &[next("/x.png"), img("/y.png")])),
    ]);
    let c = crawl(&site, limits(1, 0, 0, 0)).await;
    assert_eq!(over_limit(&c), full(&["/y.png"]));
    assert_eq!(c.fetcher.count("/x.png"), 1);

    // Zuerst Bild (übersprungen), dann Skript ohne Grenze: Die Klasse bleibt „Bild“, die Datei bleibt übersprungen.
    let site = with_assets(&[
        (
            "/",
            made_of("Start", &[img("/a.png"), img("/x.png"), next("/n")]),
        ),
        ("/n", made_of("N", &[js("/x.png")])),
    ]);
    let c = crawl(&site, limits(1, 0, 0, 0)).await;
    assert_eq!(over_limit(&c), full(&["/x.png"]));
    assert_eq!(skipped(&c), [1, 0, 0, 0]);
}

// spec: CRAWL-157
#[tokio::test]
async fn an_image_wrapped_in_a_link_to_itself_is_always_fetched() {
    // Bildergalerie: `<a href="gross.png"><img src="gross.png"></a>`, 20 Bilder, Grenze 5. Verlinkt sind alle, also werden alle
    // abgerufen, gleich in welcher Reihenfolge Link und Bild stehen.
    for flip in [false, true] {
        let l: Vec<String> = (1..=20)
            .map(|i| {
                let p = format!("/g/{i}.png");
                if flip {
                    format!("{}<a href=\"{p}\">groß</a>", img(&p))
                } else {
                    format!("<a href=\"{p}\">{}</a>", img(&p))
                }
            })
            .collect();
        let c = crawl(
            &with_assets(&[("/", made_of("Galerie", &l))]),
            limits(5, 0, 0, 0),
        )
        .await;
        assert_eq!(c.fetched("/g/").len(), 20, "Bild vor Link: {flip}");
        assert_eq!(skipped(&c), [0; 4]);
        assert_limits_consistent(&c);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 5 Externe Ressourcen, Startordner, andere Grenzen
// ---------------------------------------------------------------------------------------------------------

fn foreign(n: u32) -> String {
    img(&format!("https://bilder.example/{n}.png"))
}

// spec: CRAWL-157
// spec: CRAWL-156
#[tokio::test]
async fn external_images_use_the_external_budget_and_internal_ones_the_image_limit() {
    let mut l: Vec<String> = (1..=5).map(foreign).collect();
    l.extend((1..=4).map(|i| img(&format!("/b/{i}.png"))));
    let site = with_assets(&[("/", made_of("Start", &l))]);
    for (images, external, want) in [
        // (Bilder, externe) abgerufen; (skipped_images, external_urls_skipped)
        (2u64, 0u64, (2, 5, 2, 0)),
        (0, 3, (4, 3, 0, 2)),
        (1, 2, (1, 2, 3, 3)),
        (4, 5, (4, 5, 0, 0)),
    ] {
        let c = crawl(
            &site,
            with(limits(images, 0, 0, 0), |c| {
                c.limits.max_external_urls = external
            }),
        )
        .await;
        assert_eq!(
            (
                c.fetched("/b/").len(),
                c.fetched("https://bilder.example/").len(),
                number(&c.path, "skipped_images"),
                number(&c.path, "external_urls_skipped"),
            ),
            want,
            "Bilder {images}, extern {external}"
        );
        assert_eq!(number(&c.path, "external_urls_checked"), want.1 as i64);
        assert_eq!(number(&c.path, "restricted"), 0);
    }
}

// spec: CRAWL-157
// spec: CRAWL-156
#[tokio::test]
async fn redirects_between_own_and_foreign_hosts_are_charged_where_the_target_lies() {
    // `/b/1.png` leitet nach außen: ein Bildplatz und ein Platz im externen Budget. `bilder.example/9.png` leitet nach innen
    // auf `/b/9.png`: ein externer Platz und, als Bild, ein Bildplatz.
    let site = with_assets(&[
        (
            "/",
            made_of("Start", &[img("/b/1.png"), foreign(9), next("/m")]),
        ),
        ("/b/1.png", redirect("https://bilder.example/2.png")),
        (
            "https://bilder.example/9.png",
            redirect("https://site.test/b/9.png"),
        ),
        ("/m", made_of("M", &[next("/n")])),
        ("/n", made_of("N", &[next("/o")])),
        ("/o", made_of("O", &[img("/b/5.png"), foreign(5)])),
    ]);
    let c = crawl(
        &site,
        with(limits(2, 0, 0, 0), |c| c.limits.max_external_urls = 2),
    )
    .await;
    assert_eq!(sorted(c.fetched("/b/")), full(&["/b/1.png", "/b/9.png"]));
    assert_eq!(c.fetched("https://bilder.example/").len(), 2);
    assert_eq!(over_limit(&c), full(&["/b/5.png"]));
    assert_eq!(number(&c.path, "external_urls_skipped"), 1);
}

// spec: CRAWL-157
// spec: CRAWL-010
#[tokio::test]
async fn resources_of_the_own_host_outside_the_start_folder_count_as_internal() {
    // Klärung 2: Bildgrenze 2, externes Budget 1; das Budget bleibt für die eine externe Prüfung frei.
    let mut l: Vec<String> = (1..=5).map(|i| img(&format!("/assets/{i}.png"))).collect();
    l.push(next("/andere"));
    let site = with_assets(&[("/shop/", made_of("Shop", &l))]);
    let cfg = with(limits(2, 0, 0, 0), |c| {
        c.scope.subfolder_only = true;
        c.limits.max_external_urls = 1;
    });
    let c = crawl_from(&site, cfg, spider("/shop/")).await;
    assert_eq!(c.fetched("/assets/").len(), 2);
    assert_eq!(c.fetcher.count("/andere"), 1);
    assert_eq!(skipped(&c), [3, 0, 0, 0]);
    assert_eq!(number(&c.path, "external_urls_skipped"), 0);
}

// spec: CRAWL-157
// spec: CRAWL-153
// spec: CRAWL-152
#[tokio::test]
async fn trap_guard_and_pattern_cap_do_not_change_resource_limits() {
    let c = crawl(
        &site(rich),
        with(limits(30, 0, 0, 0), |c| {
            c.trap_guard.enabled = true;
            c.trap_guard.content_min_pages = 2;
            c.limits.max_urls_per_pattern = 60;
        }),
    )
    .await;
    assert_eq!(pages(&c), 50);
    assert_eq!(counts(&c), [30, 100, 100, 100]);
    assert_eq!(skipped(&c), [470, 0, 0, 0]);
    assert!(brakes(&c.path).is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// 6 Pausieren, geänderte Grenzen, „Neu crawlen“
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-157
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pauses_do_not_reset_the_limits() {
    let cfg = |threads| with(limits(120, 30, 10, 5), |c| c.speed.threads = threads);
    for threads in [1, 8] {
        let slow = site(rich).delay(2 * u64::from(threads));
        let mut c = paused(&slow, cfg(threads), |f| f.log().len() >= 30).await;
        let mut all = c.fetcher.log();
        for _ in 0..3 {
            c = c
                .resume_live(&slow, |_| {})
                .await
                .pause_when(|f| f.log().len() >= 25)
                .await;
            all.extend(c.fetcher.log());
        }
        let c = c.resume(&site(rich), |_| {}).await;
        all.extend(c.fetcher.log());
        assert_no_duplicates(&all);
        let n = FOLDERS.map(|f| all.iter().filter(|x| x.starts_with(&u(f))).count());
        assert_eq!(n, [120, 30, 10, 5], "{threads} Threads");
        assert_eq!(skipped(&c), [380, 70, 90, 95], "{threads} Threads");
        assert_eq!(number(&c.path, "restricted"), 0);
    }
}

// spec: CRAWL-157
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_raised_in_the_pause_applies_to_new_finds() {
    // Grundsatz des Nachtrags: Bereits abgewiesene URLs werden nicht nachgeholt.
    let four = |from: u32| -> Vec<String> {
        (from..from + 4)
            .map(|i| img(&format!("/b/{i}.png")))
            .collect()
    };
    let mut first = four(1);
    first.push(next("/warte"));
    let mut late = four(3);
    late.extend(four(7));
    let site = with_assets(&[
        ("/", made_of("Start", &first)),
        ("/warte", made_of("Warte", &[next("/h")]).slow(1_500)),
        ("/h", made_of("H", &late)),
    ]);
    let start = || async {
        let c = paused(&site, limits(2, 0, 0, 0), |f| f.count("/warte") == 1).await;
        assert_eq!(c.fetched("/b/").len(), 2, "Voraussetzung");
        assert_eq!(skipped(&c), [2, 0, 0, 0], "Stand der Pause");
        c
    };
    // 2 → 5: 3 und 4 bleiben übersprungen, 5 bis 7 kommen hinzu, 8 bis 10 nicht.
    let c = start()
        .await
        .resume(&site, |c| c.limits.max_image_urls = 5)
        .await;
    assert_eq!(
        c.fetched("/b/"),
        full(&["/b/5.png", "/b/6.png", "/b/7.png"])
    );
    assert_eq!(skipped(&c), [5, 0, 0, 0]);
    // Grenze aufgehoben: alle neuen, die alten beiden nicht.
    let c = start()
        .await
        .resume(&site, |c| c.limits.max_image_urls = 0)
        .await;
    assert_eq!(c.fetched("/b/").len(), 6);
    assert_eq!(skipped(&c), [2, 0, 0, 0]);
}

// spec: CRAWL-157
// spec: CRAWL-131
#[tokio::test]
async fn recrawling_fetches_a_skipped_resource_and_updates_the_counter() {
    let site = with_assets(&[(
        "/",
        made_of(
            "Start",
            &[
                img("/a.png"),
                img("/b.png"),
                img("/c.png"),
                css("/a.css"),
                css("/b.css"),
            ],
        ),
    )]);
    let c = crawl(&site, limits(1, 1, 0, 0)).await;
    assert_eq!(skipped(&c), [2, 1, 0, 0]);
    assert_eq!(c.recrawl(&site, &["/b.png", "/a.css"]).await.len(), 2);
    assert_eq!(over_limit(&c), full(&["/b.css", "/c.png"]));
    assert_eq!(skipped(&c), [1, 1, 0, 0]);
    assert_eq!(number(&c.path, "restricted"), 0);
    // Die Seite selbst neu gecrawlt: Die übersprungenen bleiben übersprungen.
    let log = c.recrawl(&site, &["/"]).await;
    assert!(!log.contains(&u("/c.png")), "{log:?}");
    assert_eq!(skipped(&c), [1, 1, 0, 0]);
}

// ---------------------------------------------------------------------------------------------------------
// 7 JavaScript-Rendering
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-157
// spec: CRAWL-041
#[tokio::test]
async fn with_rendering_the_limit_holds_for_the_crawler_and_not_for_the_browser() {
    // Drei Skripte im Quelltext, ein viertes lädt der Browser nach. Der Browser meldet alle vier als geladen.
    let page = made_of("Start", &[js("/a.js"), js("/b.js"), js("/c.js")]);
    let site = with_assets(&[("/", page.clone())]);
    let run = |cfg: CrawlConfig| {
        let (site, html) = (site.clone(), page.body.clone());
        async move {
            crawl_rendered(&site, cfg, move |_| {
                let mut p = dom(html.replace("</body>", "<script src=\"/d.js\"></script></body>"));
                p.network = ["/a.js", "/b.js", "/c.js", "/d.js"]
                    .iter()
                    .map(|s| NetworkEntry {
                        url: u(s),
                        status: 200,
                        resource_type: "script".into(),
                        bytes: 10,
                        duration_ms: Some(1),
                    })
                    .collect();
                Some(p)
            })
            .await
        }
    };
    let rows = |c: &Crawl| {
        strings(
            &c.path,
            "SELECT address FROM q_urls WHERE address LIKE '%.js' ORDER BY address",
        )
    };
    let open = run(limits(0, 0, 0, 0)).await;
    assert_eq!(rows(&open), full(&["/a.js", "/b.js", "/c.js", "/d.js"]));
    let c = run(limits(0, 0, 1, 0)).await;
    let n = c
        .fetcher
        .log()
        .iter()
        .filter(|x| x.ends_with(".js"))
        .count();
    assert_eq!(n, 1, "der Crawler ruft höchstens ein Skript selbst ab");
    assert_eq!(rows(&c), rows(&open));
    assert_eq!(number(&c.path, "restricted"), 0);
}
