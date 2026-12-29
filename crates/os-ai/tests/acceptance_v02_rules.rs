//! Unabhängige Abnahme M4-V02: Prüfung der Alt-Text- und H1-Kandidaten und Umsetzungsstatus (08 AI-073, AI-074, AI-075,
//! AI-078). Erwartungen nur aus `docs/spec/08-ai.md` und den Grenzwerten aus 02 (ONPAGE-123, ONPAGE-177).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_v01_support/mod.rs"]
mod support;

use std::collections::BTreeSet;

use os_ai::tasks::suggest::recrawl::{status_of, Implementation};
use os_ai::tasks::suggest::{Checked, Checker, Element, ElementLimits, NoStyleRules, RuleSet};
use os_ai::tasks::suggest::{PixelMeter, SiteIndex};
use os_model::CrawlConfig;
use support::text_of;

const IMAGE: &str = "http://ai.test:8080/images/Rotes%20Zelt-01.JPG?v=2";
const ID: i64 = 7;

/// Jede Breite läge über jeder Pixelgrenze: eine Pixelregel fiele sofort auf.
fn huge(_: &str, _: f64) -> u32 {
    50_000
}

fn index() -> SiteIndex {
    let mut index = SiteIndex::default();
    index.add_addresses([(ID, IMAGE.to_string())]);
    index
}

fn check_with(element: Element, cfg: &CrawlConfig, lang: Option<&str>, text: &str) -> Checked {
    let index = index();
    let meter: &dyn PixelMeter = &huge;
    Checker {
        element,
        limits: ElementLimits::from_config(element, cfg),
        rules: RuleSet::default(),
        meter,
        index: &index,
        style: &NoStyleRules,
    }
    .check(ID, lang, text)
}

fn alt(text: &str) -> Checked {
    check_with(Element::Alt, &CrawlConfig::default(), None, text)
}

fn chars(fill: char, n: usize) -> String {
    std::iter::repeat_n(fill, n).collect()
}

// spec: AI-073
// spec: AI-075
// acceptance: independent
// Alt ≤ 100 Zeichen (ONPAGE-177: Codepoints): 100 gültig, 101 ungültig, auch außerhalb des Grundalphabets und bei Emoji.
#[test]
fn alt_length_limit_counts_code_points_at_the_edge() {
    for fill in ['e', 'ß', 'Ж', '木', '⛺', '🏕', '𝒜'] {
        let ok = alt(&chars(fill, 100));
        assert_eq!(ok.length, 100, "{fill}");
        assert!(
            ok.valid(),
            "{fill}: 100 Zeichen gültig, {:?}",
            ok.violations
        );
        let long = alt(&chars(fill, 101));
        assert_eq!(long.length, 101, "{fill}");
        assert!(!long.valid(), "{fill}: 101 Zeichen ungültig");
    }
    // Zusammengesetztes Emoji: 7 Codepoints je Familie; 14 Familien und 2 Zeichen sind genau 100.
    let family = "👨\u{200d}👩\u{200d}👧\u{200d}👦";
    assert_eq!(family.chars().count(), 7);
    let text = format!("{}ab", family.repeat(14));
    assert!(alt(&text).valid());
    assert!(!alt(&format!("{text}c")).valid());
}

// spec: AI-073
// acceptance: independent
// Die Höchstlänge folgt `image.alt_max_chars` (ONPAGE-177); keine Mindestlänge.
#[test]
fn alt_limit_follows_the_preference_and_has_no_minimum() {
    let mut cfg = CrawlConfig::default();
    cfg.image.alt_max_chars = 50;
    assert!(check_with(Element::Alt, &cfg, None, &text_of("Zelt ", 50)).valid());
    assert!(!check_with(Element::Alt, &cfg, None, &text_of("Zelt ", 51)).valid());
    assert!(alt("Zelt").valid());
}

// spec: AI-073
// acceptance: independent
// Regeln (2) Pixelbreite und (3) Dubletten gelten für Alt-Texte nicht: 50.000 px breit und trotzdem gültig.
#[test]
fn alt_has_no_pixel_rule() {
    let c = alt("Zwei Wanderer vor einem roten Zelt am See");
    assert!(c.valid(), "{:?}", c.violations);
}

// spec: AI-073
// acceptance: independent
// „Bild von“, „Foto von“, „image of“ am Anfang sind Verstöße; Regelliste je Sprache.
#[test]
fn alt_prefixes_are_violations_in_several_languages() {
    for bad in [
        "Bild von einem roten Zelt",
        "bild von einem roten Zelt",
        "BILD VON einem roten Zelt",
        "  Foto von zwei Wanderern",
        "Foto\u{a0}von zwei Wanderern",
        "Image of a red tent",
        "image of a red tent",
        "Photo de deux randonneurs",
        "Imagen de una tienda roja",
        "Immagine di una tenda rossa",
        "Afbeelding van een rode tent",
    ] {
        assert!(!alt(bad).valid(), "{bad:?} ist ein Verstoß");
    }
    for good in [
        "Bildschirm mit einer Wetterkarte",
        "Fotovoltaik auf einem Hüttendach",
        "Wanderer hält ein Bild von Rom in der Hand",
        "Imagery satellite dish on a roof",
    ] {
        let c = alt(good);
        assert!(c.valid(), "{good:?}: {:?}", c.violations);
    }
}

// spec: AI-073
// acceptance: independent
// Verstoß `filename`: gleich dem Dateinamen mit oder ohne Endung, ohne Beachtung der Schreibung; ein Teil davon nicht.
#[test]
fn alt_equal_to_the_file_name_is_a_violation() {
    for bad in [
        "Rotes Zelt-01.JPG",
        "rotes zelt-01.jpg",
        "Rotes Zelt-01",
        "ROTES ZELT-01",
    ] {
        let c = alt(bad);
        assert!(
            c.violations.iter().any(|v| v == "filename"),
            "{bad:?}: {:?}",
            c.violations
        );
    }
    for good in ["Rotes Zelt", "Rotes Zelt-01 am See"] {
        assert!(alt(good).valid(), "{good:?}");
    }
}

// spec: AI-073
// spec: AI-075
// acceptance: independent
// Regel (4): Platzhalter, Zeilenumbruch, umschließendes Anführungszeichenpaar; ein leerer Kandidat ist `empty`, auch mit
// ausgeschalteter Regel (1). Keine stille Korrektur: der Wert behält Umbruch und Anführungszeichen.
#[test]
fn alt_format_rules() {
    for bad in [
        "Zelt am See\nim Abendlicht",
        "Zelt am See\r\nim Abendlicht",
        "\"Zelt am See\"",
        "„Zelt am See“",
        "«Tente au bord du lac»",
        "Zelt der Marke {{brand}}",
        "Zelt am [Ort]",
    ] {
        let c = alt(bad);
        assert!(!c.valid(), "{bad:?}");
        assert_eq!(c.value, bad, "keine stille Korrektur");
    }
    assert!(alt("Schild mit der Aufschrift „Hütte“ am Weg").valid());
    let index = index();
    let meter: &dyn PixelMeter = &huge;
    let c = Checker {
        element: Element::Alt,
        limits: ElementLimits::from_config(Element::Alt, &CrawlConfig::default()),
        rules: RuleSet {
            length: false,
            ..RuleSet::default()
        },
        meter,
        index: &index,
        style: &NoStyleRules,
    };
    for empty in ["", "   ", "\n"] {
        let r = c.check(ID, None, empty);
        assert!(r.violations.iter().any(|v| v == "empty"), "{empty:?}");
    }
}

// spec: AI-073
// spec: AI-075
// acceptance: independent
// Regel (5): andere Sprache als die Seitensprache.
#[test]
fn alt_in_another_language_than_the_page_is_a_violation() {
    let cfg = CrawlConfig::default();
    let japanese = "湖のほとりに立つ赤いテントとその前に座っている二人の旅行者たち";
    assert!(japanese.chars().count() >= 20);
    let c = check_with(Element::Alt, &cfg, Some("de"), japanese);
    assert!(
        c.violations.iter().any(|v| v == "language:ja"),
        "{:?}",
        c.violations
    );
    assert!(check_with(Element::Alt, &cfg, Some("ja"), japanese).valid());
    assert!(
        check_with(Element::Alt, &cfg, None, japanese).valid(),
        "ohne Seitensprache keine Prüfung"
    );
}

// spec: AI-074
// acceptance: independent
// H1 ≤ 70 Zeichen (ONPAGE-123), keine Pixelregel, keine Mindestlänge.
#[test]
fn h1_length_edge_and_no_pixel_rule() {
    let cfg = CrawlConfig::default();
    let h1 = |t: &str| check_with(Element::H1, &cfg, None, t);
    for fill in ['e', 'ü', '木', '🏕'] {
        assert!(h1(&chars(fill, 70)).valid(), "{fill}: 70 gültig");
        assert!(!h1(&chars(fill, 71)).valid(), "{fill}: 71 ungültig");
    }
    assert!(h1("Zelte").valid());
    let mut short = CrawlConfig::default();
    short.h1.max_chars = 20;
    assert!(check_with(Element::H1, &short, None, &chars('e', 20)).valid());
    assert!(!check_with(Element::H1, &short, None, &chars('e', 21)).valid());
}

fn now(values: &[Option<&str>]) -> BTreeSet<Option<String>> {
    values.iter().map(|v| v.map(str::to_string)).collect()
}

// spec: AI-078
// acceptance: independent
// Exakt umgesetzt nach Whitespace-Normalisierung → `Implemented`; alter Wert → `Not Implemented`; anderer neuer Wert →
// `Changed Differently`. Andere Groß-/Kleinschreibung ist nicht „exakt“.
#[test]
fn implementation_status_of_a_single_value() {
    use Implementation::{ChangedDifferently, Implemented, NotImplemented};
    let s = |cur: Option<&str>| status_of("Zelte für den Sommer", Some("Zelte"), &now(&[cur]));
    assert_eq!(s(Some("Zelte für den Sommer")), Implemented);
    assert_eq!(s(Some("  Zelte   für\u{a0}den\n Sommer ")), Implemented);
    assert_eq!(s(Some("Zelte")), NotImplemented);
    assert_eq!(s(Some(" Zelte ")), NotImplemented);
    assert_eq!(s(Some("Zelte für Kinder")), ChangedDifferently);
    assert_eq!(s(Some("zelte für den sommer")), ChangedDifferently);
    assert_eq!(s(Some("Zelte für den Sommer | Shop")), ChangedDifferently);
    // Wert fehlte vorher und fehlt weiter.
    assert_eq!(status_of("Zelte", None, &now(&[None])), NotImplemented);
    // Element ist verschwunden: weder alter noch übernommener Wert.
    assert_eq!(s(None), ChangedDifferently);
}

// spec: AI-078
// spec: AI-073
// acceptance: independent
// Bild auf mehreren Seiten: Einbindungen mit passendem Alt-Text betrifft der Vorschlag nicht (AI-073); trägt eine
// Einbindung noch den alten Wert, ist der Vorschlag nicht umgesetzt. Übernommenes „leer lassen“ ist etwas anderes als ein
// fehlendes Attribut.
#[test]
fn implementation_status_of_an_image_with_several_alt_texts() {
    use Implementation::{ChangedDifferently, Implemented, NotImplemented};
    let s = |cur: &[Option<&str>]| status_of("Rotes Zelt am See", Some(""), &now(cur));
    assert_eq!(s(&[Some("Rotes Zelt am See")]), Implemented);
    assert_eq!(
        s(&[Some("Rotes Zelt am See"), Some("Zelt mit offener Tür")]),
        Implemented
    );
    assert_eq!(
        s(&[Some("Rotes Zelt am See"), Some("")]),
        NotImplemented,
        "teilweise umgesetzt"
    );
    assert_eq!(s(&[Some("")]), NotImplemented);
    assert_eq!(s(&[Some("Zelt")]), ChangedDifferently);
    assert_eq!(status_of("", None, &now(&[Some("")])), Implemented);
    assert_eq!(status_of("", None, &now(&[None])), NotImplemented);
    assert_eq!(
        status_of("", Some("Linie"), &now(&[None])),
        ChangedDifferently
    );
}
