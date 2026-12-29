//! Generator für Crawler-Fallen (Fixture `crawl-trap`, CRAWL-152 und CRAWL-153): `trap = true` in der `scenario.toml`.
//!
//! Jede Antwort ist eine reine Funktion von Host, Pfad und Query; endlose Bereiche kosten nichts. Alle Hosts liefern
//! dieselbe Website. `/` verlinkt alle Startseiten und den zweiten Host [`SECOND_HOST`]; `/start/<bereich>` verlinkt nur den
//! einen Bereich, dazu immer die [`ORDINARY_PAGES`] gewöhnlichen Seiten `/seite-1` … (kein Platzhalter im Musterschlüssel).
//!
//! | Startseite | Inhalt | Ende |
//! |---|---|---|
//! | `liste` | `/liste/1` … `/liste/500`, jede verlinkt die nächsten fünf | 500 Seiten |
//! | `calendar` | `/kalender?monat=<n>`, `/archiv/<jahr>/<monat>/`, `/termine?ansicht=<n>` (Name steht in keiner Liste) | endlos |
//! | `filter` | `/filter/<farbe>/`, je Farbe `/filter/<farbe>/gross?x=<n>` | 60 Farben, je 2 Seiten |
//! | `static` | `/a/<wort>` ohne Ziffern | 300 Seiten |
//! | `redirects` | `/weiter/1` … über 8 Weiterleitungen (302) bis `/weiter/9` | 9 Schritte |
//! | `refresh` | `/frisch/1` … dieselbe Kette aus Meta-Refresh-Seiten | 9 Schritte |
//! | `resources` | `/galerie` mit 120 Bildern `/bild/<n>` und 120 Bildern `/img/<n>.jpg` | 241 URLs |
//! | `repeat` | `/a/b/` → `/a/b/a/b/` …, `/x/` → `/x/x/` …, `/vor/a/b/` → `/vor/a/b/a/b/` … | endlos |
//! | `digits` | `/2025/2025/2025/`, `/archiv/2024/12/`, `/liste/3/7/` als Blätter: kein Signal `repeat` | 3 Seiten |
//! | `depth` | `/t/a1/` → `/t/a1/b2/` …: je Schritt ein anderes Segment | endlos |
//! | `params` | `/suche` mit allen 63 Kombinationen aus [`PARAM_NAMES`]; jede verlinkt den nächsten Wert | endlos |
//! | `same-content` | `/gleich/<n>`, überall derselbe Body mit mehr als zehn Wörtern, über 20 Übersichten zu je 10 Links gefunden | 200 Seiten |
//! | `different-content` | `/anders/<n>`, je Seite ein eigener Body, ebenso gefunden | 200 Seiten |
//! | `same-404` | `/fehlt/<n>`, überall dieselbe Fehlerseite (404), ebenso gefunden | 200 Seiten |
//! | `empty` | `/leer/<n>`, 200 mit leerem Body, ebenso gefunden | 200 Seiten |
//! | `level` | Tiefe 1 und 2 je eine Kettenseite, Tiefe 3: 100 Seiten, Tiefe 4: 900 `/ebene/artikel/<n>` und 100 andere | 1 102 Seiten |
//!
//! Nur über die Sitemap erreichbar: `/sitemap-karten.xml` mit `/karte/1` … `/karte/200`.

use std::fmt::Write as _;

/// Zweiter Host derselben Website.
pub const SECOND_HOST: &str = "zwei.site.test";
/// Zahl der gewöhnlichen Seiten neben den Fallen.
pub const ORDINARY_PAGES: u64 = 20;
/// Zahl der Seiten im Bereich `liste`.
pub const LIST_PAGES: u64 = 500;
/// Zahl der Seiten im Bereich `static`.
pub const STATIC_PAGES: u64 = 300;
/// Zahl der URLs in `/sitemap-karten.xml`.
pub const SITEMAP_PAGES: u64 = 200;
/// Zahl der Weiterleitungen in den Ketten `redirects` und `refresh`.
pub const CHAIN_STEPS: u64 = 8;
/// Parameternamen des Bereichs `params`.
pub const PARAM_NAMES: [&str; 6] = ["farbe", "form", "groesse", "marke", "material", "preis"];
/// Bereiche mit einer eigenen Startseite `/start/<bereich>`.
pub const AREAS: [&str; 16] = [
    "liste",
    "calendar",
    "filter",
    "static",
    "redirects",
    "refresh",
    "resources",
    "repeat",
    "digits",
    "depth",
    "params",
    "same-content",
    "different-content",
    "same-404",
    "empty",
    "level",
];

const FILTER_COLOURS: u64 = 60;
const GALLERY_IMAGES: u64 = 120;
/// Bereiche mit Übersichten: (Bereich, Pfad); je Übersicht 10 Links, 20 Übersichten.
const STAGED: [(&str, &str); 4] = [
    ("same-content", "gleich"),
    ("different-content", "anders"),
    ("same-404", "fehlt"),
    ("empty", "leer"),
];
const STAGES: u64 = 20;
const PER_STAGE: u64 = 10;
const LEVEL_GROUPS: u64 = 100;
/// Text der Seiten in den Bereichen aus [`STAGED`]: Für das Signal `content` zählen erst Seiten ab zehn Wörtern.
const STAGED_TEXT: &str =
    "<p>Dieser Absatz steht auf jeder Seite des Bereichs und hat mehr als zehn Wörter.</p>";

/// Antwort des Generators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrapReply {
    /// Statuscode.
    pub status: u16,
    /// Wert des Content-Type-Headers.
    pub content_type: &'static str,
    /// Ziel einer Weiterleitung.
    pub location: Option<String>,
    /// Body.
    pub body: String,
}

/// Wort aus Kleinbuchstaben zu einer Zahl, eindeutig und ohne Ziffern (`qaa`, `qab`, …); nie eine Hexfolge.
pub fn word(n: u64) -> String {
    let letter = |v: u64| char::from(b'a' + (v % 26) as u8);
    ['q', letter(n / 26), letter(n)].iter().collect()
}

fn word_index(word: &str, below: u64) -> Option<u64> {
    (0..below).find(|n| self::word(*n) == word)
}

/// Segment `k` (ab 1) der Kette `depth`: `a1`, `b2`, …
fn depth_segment(k: usize) -> String {
    format!("{}{k}", char::from(b'a' + ((k - 1) % 26) as u8))
}

fn html(title: &str, head: &str, body: &str) -> TrapReply {
    TrapReply {
        status: 200,
        content_type: "text/html; charset=utf-8",
        location: None,
        body: format!(
            "<!doctype html><html lang=\"de\"><head><title>{title}</title>{head}</head><body><h1>{title}</h1>{body}</body></html>"
        ),
    }
}

fn page(title: &str, links: impl IntoIterator<Item = String>) -> TrapReply {
    let mut body = String::new();
    for link in links {
        let href = link.replace('&', "&amp;");
        let _ = write!(body, "<p><a href=\"{href}\">{href}</a></p>");
    }
    html(title, "", &body)
}

/// Nummer eines Pfadsegments in `1..=max`, nur in der Schreibweise ohne führende Nullen.
fn number(segment: &str, max: u64) -> Option<u64> {
    let n: u64 = segment.parse().ok()?;
    ((1..=max).contains(&n) && n.to_string() == segment).then_some(n)
}

/// Antwort zu einer Anfrage; `None` = nicht Teil des Generators.
pub fn render(host: &str, path: &str, query: Option<&str>) -> Option<TrapReply> {
    if path == "/" {
        let links = AREAS
            .iter()
            .map(|a| format!("/start/{a}"))
            .chain((host != SECOND_HOST).then(|| format!("http://{SECOND_HOST}/")))
            .chain(ordinary());
        return Some(page("Fallen", links));
    }
    if path == "/sitemap-karten.xml" {
        return Some(sitemap(host));
    }
    let trimmed = path.trim_matches('/');
    let segments: Vec<&str> = trimmed.split('/').collect();
    let slash = path.ends_with('/');
    match (segments.as_slice(), slash) {
        (["start", area], false) => start(area),
        ([one], false) if one.starts_with("seite-") => {
            let n = number(&one["seite-".len()..], ORDINARY_PAGES)?;
            Some(page(&format!("Seite {n}"), []))
        }
        (["liste", n], false) => {
            let n = number(n, LIST_PAGES)?;
            let next = (n + 1..=n + 5).filter(|m| *m <= LIST_PAGES);
            Some(page(
                &format!("Liste {n}"),
                next.map(|m| format!("/liste/{m}")),
            ))
        }
        (["kalender"], false) => {
            counter("Monat", "/kalender?monat=", query?.strip_prefix("monat=")?)
        }
        (["termine"], false) => counter(
            "Ansicht",
            "/termine?ansicht=",
            query?.strip_prefix("ansicht=")?,
        ),
        // Blatt des Bereichs `digits`; das Archiv des Kalenders beginnt 2025.
        (["archiv", "2024", "12"] | ["liste", "3", "7"] | ["2025", "2025", "2025"], true) => {
            Some(page("Ziffern", []))
        }
        (["archiv", year, month], true) => {
            let (year, month) = (number(year, 999_999)?, number(month, 12)?);
            let next = if month == 12 {
                (year + 1, 1)
            } else {
                (year, month + 1)
            };
            Some(page(
                &format!("Archiv {year}/{month}"),
                [
                    format!("/archiv/{}/{}/", next.0, next.1),
                    format!("/archiv/{}/1/", year + 1),
                ],
            ))
        }
        (["filter", colour], true) => {
            let n = word_index(colour, FILTER_COLOURS)?;
            Some(page(
                &format!("Farbe {n}"),
                [format!("/filter/{colour}/gross?x={n}")],
            ))
        }
        (["filter", colour, "gross"], false) => {
            let n = word_index(colour, FILTER_COLOURS)?;
            Some(page(&format!("Farbe {n}, groß"), []))
        }
        (["a", w], false) => {
            let n = word_index(w, STATIC_PAGES)?;
            Some(page(&format!("Wort {n}"), []))
        }
        (["weiter", n], false) => {
            let n = number(n, CHAIN_STEPS + 1)?;
            if n > CHAIN_STEPS {
                return Some(page("Ende der Weiterleitungen", []));
            }
            Some(TrapReply {
                status: 302,
                location: Some(format!("/weiter/{}", n + 1)),
                ..html("Weiter", "", "")
            })
        }
        (["frisch", n], false) => {
            let n = number(n, CHAIN_STEPS + 1)?;
            let head = if n > CHAIN_STEPS {
                String::new()
            } else {
                format!(
                    "<meta http-equiv=\"refresh\" content=\"0; url=/frisch/{}\">",
                    n + 1
                )
            };
            Some(html(&format!("Frisch {n}"), &head, ""))
        }
        (["galerie"], false) => {
            let mut body = String::new();
            for n in 1..=GALLERY_IMAGES {
                let _ = write!(
                    body,
                    "<img src=\"/bild/{n}\" alt=\"\"><img src=\"/img/{n}.jpg\" alt=\"\">"
                );
            }
            Some(html("Galerie", "", &body))
        }
        (["bild", n], false) => image(n),
        (["img", file], false) => image(file.strip_suffix(".jpg")?),
        (["karte", n], false) => {
            let n = number(n, SITEMAP_PAGES)?;
            Some(page(&format!("Karte {n}"), []))
        }
        (["suche"], false) => search(query),
        (["ebene", rest @ ..], false) => level(rest),
        ([area, rest @ ..], false) if STAGED.iter().any(|(_, p)| p == area) => staged(area, rest),
        (["t", rest @ ..], true) => {
            let ok = !rest.is_empty()
                && rest
                    .iter()
                    .enumerate()
                    .all(|(i, s)| *s == depth_segment(i + 1));
            ok.then(|| {
                page(
                    &format!("Tiefe {}", rest.len()),
                    [format!("{path}{}/", depth_segment(rest.len() + 1))],
                )
            })
        }
        (["x", rest @ ..], true) if rest.iter().all(|s| *s == "x") => Some(page(
            &format!("Kette {}", segments.len()),
            [format!("{path}x/")],
        )),
        (["vor", rest @ ..], true) => pairs(path, rest),
        (all, true) => pairs(path, all),
        _ => None,
    }
}

/// Kette aus dem wiederholten Block `a/b`.
fn pairs(path: &str, segments: &[&str]) -> Option<TrapReply> {
    let ok = !segments.is_empty()
        && segments.len().is_multiple_of(2)
        && segments.chunks(2).all(|p| p == ["a", "b"]);
    ok.then(|| {
        page(
            &format!("Kette {}", segments.len() / 2),
            [format!("{path}a/b/")],
        )
    })
}

fn ordinary() -> impl Iterator<Item = String> {
    (1..=ORDINARY_PAGES).map(|n| format!("/seite-{n}"))
}

fn start(area: &str) -> Option<TrapReply> {
    let own: Vec<String> = match area {
        "liste" => vec!["/liste/1".into()],
        "calendar" => vec![
            "/kalender?monat=1".into(),
            "/archiv/2025/1/".into(),
            "/termine?ansicht=1".into(),
        ],
        "filter" => (0..FILTER_COLOURS)
            .map(|n| format!("/filter/{}/", word(n)))
            .collect(),
        "static" => (0..STATIC_PAGES)
            .map(|n| format!("/a/{}", word(n)))
            .collect(),
        "redirects" => vec!["/weiter/1".into()],
        "refresh" => vec!["/frisch/1".into()],
        "resources" => vec!["/galerie".into()],
        "repeat" => vec!["/a/b/".into(), "/x/".into(), "/vor/a/b/".into()],
        "digits" => vec![
            "/2025/2025/2025/".into(),
            "/archiv/2024/12/".into(),
            "/liste/3/7/".into(),
        ],
        "depth" => vec!["/t/a1/".into()],
        "params" => vec!["/suche".into()],
        "level" => vec!["/ebene/eins".into()],
        _ => {
            let (_, path) = STAGED.iter().find(|(a, _)| *a == area)?;
            vec![format!("/{path}/uebersicht-{}", word(0))]
        }
    };
    Some(page(
        &format!("Bereich {area}"),
        own.into_iter().chain(ordinary()),
    ))
}

/// Seite einer endlosen Zählfalle: verlinkt die beiden nächsten Werte.
fn counter(title: &str, prefix: &str, value: &str) -> Option<TrapReply> {
    let n = number(value, u64::MAX - 2)?;
    Some(page(
        &format!("{title} {n}"),
        [n + 1, n + 2].map(|m| format!("{prefix}{m}")),
    ))
}

fn image(n: &str) -> Option<TrapReply> {
    number(n, GALLERY_IMAGES)?;
    Some(TrapReply {
        status: 200,
        content_type: "image/svg+xml",
        location: None,
        body: "<svg xmlns=\"http://www.w3.org/2000/svg\"/>".into(),
    })
}

/// `/suche` verlinkt alle nicht leeren Kombinationen der Parameternamen mit dem Wert 1, jede davon sich selbst mit dem
/// nächsten Wert.
fn search(query: Option<&str>) -> Option<TrapReply> {
    let url = |names: &[&str], value: u64| {
        let pairs: Vec<String> = names.iter().map(|n| format!("{n}={value}")).collect();
        format!("/suche?{}", pairs.join("&"))
    };
    let Some(query) = query.filter(|q| !q.is_empty()) else {
        let links = (1u32..1 << PARAM_NAMES.len()).map(|set| {
            let names: Vec<&str> = PARAM_NAMES
                .iter()
                .enumerate()
                .filter_map(|(i, n)| (set >> i & 1 == 1).then_some(*n))
                .collect();
            url(&names, 1)
        });
        return Some(page("Suche", links));
    };
    let pairs: Vec<(&str, &str)> = query.split('&').filter_map(|p| p.split_once('=')).collect();
    let names: Vec<&str> = pairs.iter().map(|(n, _)| *n).collect();
    let value = number(pairs.first()?.1, u64::MAX - 1)?;
    (names.iter().all(|n| PARAM_NAMES.contains(n)) && pairs.iter().all(|(_, v)| *v == pairs[0].1))
        .then(|| {
            page(
                &format!("Suche {}, Wert {value}", names.join(" ")),
                [url(&names, value + 1)],
            )
        })
}

/// Übersichten und Seiten der Bereiche aus [`STAGED`].
fn staged(area: &str, rest: &[&str]) -> Option<TrapReply> {
    let [name] = rest else { return None };
    if let Some(stage) = name.strip_prefix("uebersicht-") {
        let k = word_index(stage, STAGES)?;
        let first = k * PER_STAGE + 1;
        let next = (k + 1 < STAGES).then(|| format!("/{area}/uebersicht-{}", word(k + 1)));
        let links = (first..first + PER_STAGE).map(|n| format!("/{area}/{n}"));
        return Some(page(&format!("Übersicht {}", k + 1), links.chain(next)));
    }
    let n = number(name, STAGES * PER_STAGE)?;
    Some(match area {
        "anders" => html(&format!("Anders {n}"), "", STAGED_TEXT),
        "fehlt" => TrapReply {
            status: 404,
            ..html("Nicht gefunden", "", STAGED_TEXT)
        },
        "leer" => TrapReply {
            body: String::new(),
            ..page("", [])
        },
        _ => html("Immer gleich", "", STAGED_TEXT),
    })
}

fn level(rest: &[&str]) -> Option<TrapReply> {
    let articles = LEVEL_GROUPS * 9;
    match rest {
        ["eins"] => Some(page("Ebene 1", ["/ebene/zwei".to_string()])),
        ["zwei"] => Some(page(
            "Ebene 2",
            (0..LEVEL_GROUPS).map(|n| format!("/ebene/gruppe/{}", word(n))),
        )),
        ["gruppe", w] => {
            let n = word_index(w, LEVEL_GROUPS)?;
            let links = (n * 9 + 1..=n * 9 + 9).map(|m| format!("/ebene/artikel/{m}"));
            Some(page(
                &format!("Gruppe {n}"),
                links.chain([format!("/ebene/notiz/{w}")]),
            ))
        }
        ["artikel", n] => {
            let n = number(n, articles)?;
            Some(page(&format!("Artikel {n}"), []))
        }
        ["notiz", w] => {
            let n = word_index(w, LEVEL_GROUPS)?;
            Some(page(&format!("Notiz {n}"), []))
        }
        _ => None,
    }
}

fn sitemap(host: &str) -> TrapReply {
    let mut body = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
    );
    for n in 1..=SITEMAP_PAGES {
        let _ = write!(body, "<url><loc>http://{host}/karte/{n}</loc></url>");
    }
    body.push_str("</urlset>");
    TrapReply {
        status: 200,
        content_type: "application/xml",
        location: None,
        body,
    }
}
