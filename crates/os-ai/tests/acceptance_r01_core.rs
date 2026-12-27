//! Unabhängige Abnahme M4-R01 (os-ai): Zuordnung, Schwellen und Ersatzziele des Redirect-Mappings. Erwartungen nur aus
//! `docs/spec/08-ai.md` AI-080, AI-081 und AI-083; der Code wurde nur für Namen und Typen gelesen.
// acceptance: independent
use std::collections::HashMap;

use os_ai::tasks::redirects::candidates::{
    add_similar, certainty, deterministic, Candidate, Match, Targets,
};
use os_ai::tasks::redirects::resolve::{resolve, Hint, Mapping, MappingStatus, Row};
use os_ai::tasks::redirects::source::{decode, parse_list};
use os_ai::tasks::redirects::{
    Fallback, HostRewrite, Method, NewPage, OldPage, RedirectSettings, SourceSpec, Thresholds,
};

fn settings() -> RedirectSettings {
    RedirectSettings::new(SourceSpec::List {
        path: "liste.csv".into(),
    })
}

fn moved() -> RedirectSettings {
    RedirectSettings {
        host_rewrites: vec![HostRewrite {
            from: "www.alt.example".into(),
            to: "www.neu.example".into(),
        }],
        ..settings()
    }
}

fn old(address: &str, title: &str, h1: &str) -> OldPage {
    let text = |t: &str| (!t.is_empty()).then(|| t.to_string());
    OldPage {
        address: address.into(),
        status_code: Some(200),
        title: text(title),
        h1: text(h1),
        ..OldPage::default()
    }
}

/// Neue Website: (Pfad, Title, H1), alle indexierbar mit 200.
fn targets(pages: &[(&str, &str, &str)]) -> Targets {
    let pages: Vec<NewPage> = pages
        .iter()
        .zip(1..)
        .map(|((path, title, h1), url_id)| {
            let o = old(&format!("https://www.neu.example{path}"), title, h1);
            NewPage {
                url_id,
                address: o.address,
                title: o.title,
                h1: o.h1,
                text: None,
            }
        })
        .collect();
    let live: Vec<String> = pages.iter().map(|p| p.address.clone()).collect();
    Targets::new(pages, live)
}

fn new(path: &str) -> String {
    format!("https://www.neu.example{path}")
}

fn certain(m: &Match) -> (String, Method) {
    match m {
        Match::Certain { target, method } => (target.clone(), *method),
        other => panic!("eindeutiger Treffer erwartet: {other:?}"),
    }
}

fn open(m: Match) -> Vec<Candidate> {
    match m {
        Match::Open(c) => c,
        other => panic!("offene Zuordnung erwartet: {other:?}"),
    }
}

fn addresses(c: &[Candidate]) -> Vec<&str> {
    c.iter().map(|c| c.address.as_str()).collect()
}

fn row(o: &OldPage, found: Match, t: &Targets, th: &Thresholds) -> Row {
    let s = moved();
    resolve(&o.address, &Mapping::new(o, found), t, &s.host_rewrites, th)
}

/// Zeile einer alten Seite, für die der Lauf keine passende Seite fand.
fn unmatched(o: &OldPage, t: &Targets, th: &Thresholds) -> Row {
    let mut m = Mapping::new(o, deterministic(o, t, &moved()));
    assert_eq!(m.target, None);
    m.confirm("none", 0.9, None);
    resolve(&o.address, &m, t, &moved().host_rewrites, th)
}

/// Zeile, deren einziger Kandidat mit der Wahrscheinlichkeit `p` bestätigt wurde.
fn confirmed(o: &OldPage, target: &str, p: f64, t: &Targets, th: &Thresholds) -> Row {
    let mut m = Mapping::new(
        o,
        Match::Open(vec![Candidate {
            address: target.into(),
            method: Method::Embedding,
            similarity: Some(0.7),
        }]),
    );
    m.confirm("c1", p, Some("decisions-api".into()));
    resolve(&o.address, &m, t, &moved().host_rewrites, th)
}

// ---------------------------------------------------------------------------------------------------------------
// AI-080

// spec: AI-080
// acceptance: independent
#[test]
fn plain_list_merges_duplicates_and_reports_missing_content() {
    let l = parse_list(
        "https://www.alt.example/a\r\n\r\nhttps://www.alt.example/b?x=1,2\r\nhttps://www.alt.example/a\r\nkeine adresse\r\n",
    );
    let got: Vec<&str> = l.pages.iter().map(|p| p.address.as_str()).collect();
    assert_eq!(
        got,
        [
            "https://www.alt.example/a",
            "https://www.alt.example/b?x=1,2"
        ]
    );
    assert_eq!(l.duplicates, 1);
    assert!(!l.has_content);
    assert_eq!(l.invalid_lines, [5]);
}

// spec: AI-080
// acceptance: independent
#[test]
fn csv_list_reads_title_h1_and_text() {
    for sep in [",", ";", "\t"] {
        let text = format!(
            "Text{sep}Address{sep}H1{sep}Title\n\"Zeile 1\nZeile \"\"2\"\"{sep} Ende\"{sep}https://www.alt.example/a{sep}Kopf{sep}Titel\n"
        );
        let l = parse_list(&text);
        assert!(l.has_content, "{sep:?}");
        assert_eq!(l.pages.len(), 1, "{sep:?}: {:?}", l.pages);
        let p = &l.pages[0];
        assert_eq!(p.address, "https://www.alt.example/a");
        assert_eq!(p.title.as_deref(), Some("Titel"));
        assert_eq!(p.h1.as_deref(), Some("Kopf"));
        assert_eq!(
            p.text.as_deref(),
            Some(&*format!("Zeile 1\nZeile \"2\"{sep} Ende"))
        );
    }
}

// spec: AI-080
// acceptance: independent
#[test]
fn list_with_bom_keeps_the_first_address() {
    let l = parse_list(&decode(
        "\u{feff}https://www.alt.example/größe\n".as_bytes(),
    ));
    assert_eq!(l.pages.len(), 1);
    assert!(l.pages[0].address.starts_with("https://www.alt.example/gr"));
}

// spec: AI-080
// acceptance: independent
// `Still Live` geht jedem Verfahren vor, auch einem gleichen Title auf anderer Adresse.
#[test]
fn address_that_still_answers_200_is_still_live_without_target() {
    let t = targets(&[("/a.html", "Neu", ""), ("/b/", "Alter Titel", "")]);
    let o = old("https://www.alt.example/a.html", "Alter Titel", "");
    let m = deterministic(&o, &t, &moved());
    assert_eq!(m, Match::StillLive);
    let th = Thresholds {
        fallback: Fallback::Default,
        default_page: Some(new("/b/")),
        ..Thresholds::default()
    };
    let r = row(&o, m, &t, &th);
    assert_eq!(r.mapping_status, MappingStatus::StillLive);
    assert_eq!(r.new_address, None);
}

// ---------------------------------------------------------------------------------------------------------------
// AI-081: Reihenfolge

// spec: AI-081
// acceptance: independent
// Alle drei Verfahren hätten einen anderen Treffer: Es gewinnt das erste der Reihenfolge, nach Abschalten das nächste.
#[test]
fn exact_path_wins_over_slug_and_slug_over_title() {
    let t = targets(&[
        ("/ware/zelt.html", "x", ""),
        ("/shop/zelt/", "y", ""),
        ("/anders/", "Unser Zelt", ""),
    ]);
    // Ohne Host-Umschreibung ist die Adresse auf der neuen Website nicht dieselbe.
    let o = old("https://www.alt.example/ware/zelt.html", "Unser Zelt", "");
    let mut s = settings();
    assert_eq!(
        certain(&deterministic(&o, &t, &s)),
        (new("/ware/zelt.html"), Method::ExactPath)
    );
    let t = targets(&[("/shop/zelt/", "y", ""), ("/anders/", "Unser Zelt", "")]);
    assert_eq!(
        certain(&deterministic(&o, &t, &s)),
        (new("/shop/zelt/"), Method::Slug)
    );
    s.methods.slug = false;
    assert_eq!(
        certain(&deterministic(&o, &t, &s)),
        (new("/anders/"), Method::Title)
    );
    s.methods.title = false;
    assert_eq!(open(deterministic(&o, &t, &s)), []);
}

// spec: AI-081
// spec: AI-083
// acceptance: independent
#[test]
fn certain_matches_have_the_fixed_confidence() {
    assert_eq!(certainty(Method::ExactPath), 1.0);
    assert_eq!(certainty(Method::Slug), 0.95);
    assert_eq!(certainty(Method::Title), 0.9);
    let t = targets(&[("/shop/zelt/", "", ""), ("/x/", "Kocher", "")]);
    let th = Thresholds::default();
    for (path, title, confidence, method) in [
        ("/p/zelt.php", "", 0.95, Method::Slug),
        ("/p/1", "Kocher", 0.9, Method::Title),
    ] {
        let o = old(&format!("https://www.alt.example{path}"), title, "");
        let r = row(&o, deterministic(&o, &t, &moved()), &t, &th);
        assert_eq!(r.confidence, Some(confidence));
        assert_eq!(r.method, Some(method));
        assert_eq!(r.mapping_status, MappingStatus::Mapped);
    }
}

// spec: AI-081
// acceptance: independent
#[test]
fn slug_normalisation_covers_every_rule_of_the_spec() {
    let t = targets(&[("/shop/gruene-jacke-gross/", "", "")]);
    for path in [
        "/p/Gr%C3%BCne_Jacke_Gro%C3%9F.html",
        "/p/GRUENE-JACKE-GROSS",
        "/p/gruene_jacke_gross/",
        "/p/gr%C3%BCne%20jacke%20gross.php",
    ] {
        let o = old(&format!("https://www.alt.example{path}"), "", "");
        assert_eq!(
            certain(&deterministic(&o, &t, &moved())),
            (new("/shop/gruene-jacke-gross/"), Method::Slug),
            "{path}"
        );
    }
    for path in [
        "/p/gruene-jacke",
        "/p/gruenejackegross",
        "/gruene-jacke-gross/p",
    ] {
        let o = old(&format!("https://www.alt.example{path}"), "", "");
        assert_eq!(open(deterministic(&o, &t, &moved())), [], "{path}");
    }
}

// spec: AI-081
// acceptance: independent
// Klarstellung 27.12.2026: Der Query-String bestimmt oft die Seite, ein Slug-Treffer ist dann nicht eindeutig.
#[test]
fn slug_of_an_address_with_query_needs_confirmation() {
    let t = targets(&[("/shop/produkt/", "", "")]);
    for query in ["?id=5", "?farbe=rot&x=1"] {
        let address = format!("https://www.alt.example/produkt.php{query}");
        let c = open(deterministic(&old(&address, "", ""), &t, &moved()));
        assert_eq!(addresses(&c), [new("/shop/produkt/")]);
        assert_eq!(c[0].method, Method::Slug);
    }
    let o = old("https://www.alt.example/produkt.php", "", "");
    assert_eq!(
        certain(&deterministic(&o, &t, &moved())),
        (new("/shop/produkt/"), Method::Slug)
    );
}

// spec: AI-081
// acceptance: independent
// Mehrere gleiche Slugs: alle werden Kandidaten, obwohl der Title eindeutig wäre.
#[test]
fn ambiguous_slug_makes_every_match_a_candidate() {
    let t = targets(&[
        ("/herren/sneaker/", "Sneaker Herren", ""),
        ("/damen/sneaker/", "Sneaker", ""),
        ("/kinder/sneaker.html", "Sneaker Kinder", ""),
        ("/anderes/", "Anderes", ""),
    ]);
    let o = old("https://www.alt.example/mode/sneaker.html", "Sneaker", "");
    let c = open(deterministic(&o, &t, &moved()));
    let mut got = addresses(&c);
    got.sort_unstable();
    assert_eq!(
        got,
        [
            new("/damen/sneaker/"),
            new("/herren/sneaker/"),
            new("/kinder/sneaker.html")
        ]
    );
    assert!(c.iter().all(|c| c.method == Method::Slug));
}

// spec: AI-081
// acceptance: independent
#[test]
fn title_and_h1_match_after_normalisation_and_only_if_unique() {
    let t = targets(&[
        ("/n/1", "  Unser   ZELT ", ""),
        ("/n/2", "", "Kocher für zwei"),
        ("/n/3", "Karte", ""),
        ("/n/4", "Karte", ""),
    ]);
    let at = |title: &str, h1: &str| {
        deterministic(
            &old("https://www.alt.example/p/77", title, h1),
            &t,
            &moved(),
        )
    };
    assert_eq!(certain(&at("unser zelt", "")), (new("/n/1"), Method::Title));
    assert_eq!(
        certain(&at("", "KOCHER für zwei")),
        (new("/n/2"), Method::Title)
    );
    assert_eq!(
        addresses(&open(at("Karte", ""))),
        [new("/n/3"), new("/n/4")]
    );
    // Leere Titles sind nicht „identisch“.
    assert_eq!(open(at("", "")), []);
}

// spec: AI-081
// acceptance: independent
#[test]
fn embedding_candidates_are_sorted_limited_and_cut_at_the_minimum() {
    let t = targets(&[
        ("/z-gleich", "", ""),
        ("/b", "", ""),
        ("/a-gleich", "", ""),
        ("/grenze", "", ""),
        ("/zu-klein", "", ""),
    ]);
    let v = |x: f32| vec![x, (1.0 - x * x).sqrt()];
    // `Targets` sortiert um; die Kennungen gehören zur Reihenfolge oben.
    let vectors: HashMap<i64, Vec<f32>> = [
        (1, v(0.75)),
        (2, v(0.875)),
        (3, v(0.75)),
        (4, v(0.5)),
        (5, v(0.484375)),
    ]
    .into();
    let mut s = moved();
    let mut c = Vec::new();
    add_similar(&mut c, &[1.0, 0.0], &t, &vectors, &s);
    assert_eq!(
        addresses(&c),
        [
            new("/b"),
            new("/a-gleich"),
            new("/z-gleich"),
            new("/grenze")
        ]
    );
    assert!(c.iter().all(|c| c.method == Method::Embedding));
    assert!((c[0].similarity.unwrap() - 0.875).abs() < 1e-6);
    s.max_candidates = 2;
    let mut c = Vec::new();
    add_similar(&mut c, &[1.0, 0.0], &t, &vectors, &s);
    assert_eq!(addresses(&c), [new("/b"), new("/a-gleich")]);
}

// spec: AI-081
// acceptance: independent
// Höchstens k Kandidaten über alle Verfahren, keine Adresse doppelt.
#[test]
fn at_most_k_candidates_over_all_methods_without_repetition() {
    let t = targets(&[
        ("/a/zelt", "", ""),
        ("/b/zelt", "", ""),
        ("/c/x", "", ""),
        ("/d/y", "", ""),
    ]);
    let vectors: HashMap<i64, Vec<f32>> = (1..=4).map(|i| (i, vec![1.0, 0.0])).collect();
    let mut s = moved();
    s.max_candidates = 3;
    let o = old("https://www.alt.example/zelt", "", "");
    let mut c = open(deterministic(&o, &t, &s));
    add_similar(&mut c, &[1.0, 0.0], &t, &vectors, &s);
    assert_eq!(addresses(&c), [new("/a/zelt"), new("/b/zelt"), new("/c/x")]);
}

// ---------------------------------------------------------------------------------------------------------------
// AI-083

// spec: AI-083
// acceptance: independent
#[test]
fn thresholds_are_inclusive() {
    let t = targets(&[("/x", "Neuer Titel", "")]);
    let o = old("https://www.alt.example/p/1", "Alt", "");
    for (p, want) in [
        (1.0, MappingStatus::Mapped),
        (0.85, MappingStatus::Mapped),
        (0.8499, MappingStatus::Review),
        (0.5, MappingStatus::Review),
        (0.4999, MappingStatus::Unmapped),
        (0.0, MappingStatus::Unmapped),
    ] {
        let r = confirmed(&o, &new("/x"), p, &t, &Thresholds::default());
        assert_eq!(r.mapping_status, want, "{p}");
        if want != MappingStatus::Unmapped {
            assert_eq!(r.new_address, Some(new("/x")));
            assert_eq!(r.new_title.as_deref(), Some("Neuer Titel"));
            assert_eq!(r.method, Some(Method::Llm));
            assert_eq!(r.confidence, Some(p));
            assert_eq!(r.similarity, Some(0.7));
            assert_eq!(r.probability_source.as_deref(), Some("decisions-api"));
        }
        assert_eq!(
            (r.old_status_code, r.old_title.as_deref()),
            (Some(200), Some("Alt"))
        );
    }
}

// spec: AI-083
// acceptance: independent
#[test]
fn unmapped_page_gets_the_parent_directory_as_marked_fallback() {
    let t = targets(&[("/schuhe/", "Schuhe", ""), ("/", "Start", "")]);
    let th = Thresholds {
        fallback: Fallback::Parent,
        ..Thresholds::default()
    };
    let o = old("https://www.alt.example/alt/schuhe/sneaker-x", "", "");
    for r in [
        unmatched(&o, &t, &th),
        confirmed(&o, &new("/"), 0.2, &t, &th),
    ] {
        assert_eq!(r.new_address, Some(new("/schuhe/")));
        assert_eq!(r.method, Some(Method::FallbackParent));
        assert_eq!(r.mapping_status, MappingStatus::Unmapped);
    }
    // Ohne Strategie kein Ziel; ein sicherer Treffer bekommt nie ein Ersatzziel.
    let r = unmatched(&o, &t, &Thresholds::default());
    assert!(r.method.is_none_or(|m| !m.is_fallback()));
    let r = confirmed(&o, &new("/"), 0.6, &t, &th);
    assert_eq!(
        (r.method, r.mapping_status),
        (Some(Method::Llm), MappingStatus::Review)
    );
}

// spec: AI-083
// acceptance: independent
#[test]
fn missing_parent_falls_back_to_the_default_page() {
    let t = targets(&[("/start/", "Start", "")]);
    let o = old("https://www.alt.example/alt/schuhe/sneaker-x", "", "");
    let with = |fallback, page: Option<&str>| {
        let th = Thresholds {
            fallback,
            default_page: page.map(new),
            ..Thresholds::default()
        };
        unmatched(&o, &t, &th)
    };
    let r = with(Fallback::Parent, Some("/start/"));
    assert_eq!(r.new_address, Some(new("/start/")));
    assert_eq!(r.method, Some(Method::FallbackDefault));
    let r = with(Fallback::Default, Some("/start/"));
    assert_eq!(r.method, Some(Method::FallbackDefault));
    let r = with(Fallback::Parent, None);
    assert_eq!(r.new_address, None);
    assert!(r.method.is_none_or(|m| !m.is_fallback()));
}

// spec: AI-082
// spec: AI-083
// acceptance: independent
#[test]
fn none_is_unmapped_and_refusal_is_review_with_hint() {
    let t = targets(&[("/x", "", "")]);
    let o = old("https://www.alt.example/p/1", "", "");
    let c = Candidate {
        address: new("/x"),
        method: Method::Embedding,
        similarity: Some(0.9),
    };
    let th = Thresholds::default();
    let mut m = Mapping::new(&o, Match::Open(vec![c.clone()]));
    // Auch eine sichere Antwort `none` ist keine Zuordnung.
    m.confirm("none", 0.99, None);
    let r = resolve(&o.address, &m, &t, &[], &th);
    assert_eq!(
        (r.mapping_status, r.new_address),
        (MappingStatus::Unmapped, None)
    );
    let mut m = Mapping::new(&o, Match::Open(vec![c]));
    m.refuse();
    let r = resolve(&o.address, &m, &t, &[], &th);
    assert_eq!(r.mapping_status, MappingStatus::Review);
    assert_eq!(r.hint, Some(Hint::Refusal));
}

// spec: AI-083
// acceptance: independent
#[test]
fn manual_target_wins_over_everything() {
    let t = targets(&[("/x", "X", ""), ("/y", "Y", "")]);
    let o = old("https://www.alt.example/p/1", "X", "");
    let mut m = Mapping::new(&o, deterministic(&o, &t, &moved()));
    m.manual = Some(new("/y"));
    let r = resolve(&o.address, &m, &t, &[], &Thresholds::default());
    assert_eq!(r.new_address, Some(new("/y")));
    assert_eq!((r.method, r.confidence), (Some(Method::Manual), Some(1.0)));
    assert_eq!(r.mapping_status, MappingStatus::Mapped);
    assert!(r.alternatives.contains(&new("/x")), "{:?}", r.alternatives);
}
