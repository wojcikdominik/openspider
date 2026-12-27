//! Kandidaten je alter Adresse (AI-081): erst deterministisch, dann nach Ähnlichkeit der Seitenvektoren.
use std::collections::{HashMap, HashSet};

use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::{normalize, Method, NewPage, OldPage, RedirectSettings};

/// Ein Kandidat (Spalte `Candidates`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub address: String,
    pub method: Method,
    /// Kosinus-Ähnlichkeit; nur bei `embedding`.
    pub similarity: Option<f64>,
}

impl Candidate {
    fn new(address: &str, method: Method) -> Self {
        Self {
            address: address.into(),
            method,
            similarity: None,
        }
    }
}

/// Zielseiten mit den Vergleichsformen.
#[derive(Debug, Default)]
pub struct Targets {
    /// Indexierbare HTML-Seiten mit 200, nach Ziel-Filter, sortiert nach Adresse.
    pages: Vec<NewPage>,
    /// Alle Adressen mit 200 (für `Still Live`).
    live: HashSet<String>,
    by_key: HashMap<String, usize>,
    by_path: HashMap<String, Vec<usize>>,
    by_slug: HashMap<String, Vec<usize>>,
    by_title: HashMap<String, Vec<usize>>,
    by_h1: HashMap<String, Vec<usize>>,
}

/// Pfad samt Query in Vergleichsform.
fn path_key(url: &Url) -> String {
    let path = normalize::percent_decode(url.path());
    match url.query() {
        Some(q) => format!("{path}?{q}"),
        None => path,
    }
}

impl Targets {
    pub fn new(mut pages: Vec<NewPage>, live: impl IntoIterator<Item = String>) -> Self {
        pages.sort_by(|a, b| a.address.cmp(&b.address));
        let mut out = Self {
            live: live.into_iter().map(|a| normalize::key(&a)).collect(),
            ..Self::default()
        };
        for (i, page) in pages.iter().enumerate() {
            let Some(url) = normalize::parse(&page.address) else {
                continue;
            };
            out.by_key.insert(url.to_string(), i);
            out.by_path.entry(path_key(&url)).or_default().push(i);
            if let Some(slug) = normalize::slug(&url) {
                out.by_slug.entry(slug).or_default().push(i);
            }
            if let Some(t) = normalize::title(page.title.as_deref()) {
                out.by_title.entry(t).or_default().push(i);
            }
            if let Some(t) = normalize::title(page.h1.as_deref()) {
                out.by_h1.entry(t).or_default().push(i);
            }
        }
        out.pages = pages;
        out
    }

    pub fn pages(&self) -> &[NewPage] {
        &self.pages
    }

    /// Alle Adressen, die mit 200 antworten, auch die außerhalb des Ziel-Filters.
    pub fn live(&self) -> impl Iterator<Item = &str> {
        self.live.iter().map(String::as_str)
    }

    pub fn is_live(&self, key: &str) -> bool {
        self.live.contains(key)
    }

    /// Zielseite zu einer Adresse, falls sie indexierbar ist und mit 200 antwortet.
    pub fn page(&self, address: &str) -> Option<&NewPage> {
        self.by_key
            .get(&normalize::key(address))
            .map(|&i| &self.pages[i])
    }

    /// Seiten zu einem Pfad ohne Query, mit und ohne abschließenden Schrägstrich.
    fn at_path(&self, path: &str) -> impl Iterator<Item = &NewPage> {
        let bare = path.trim_end_matches('/');
        [format!("{bare}/"), bare.to_string()]
            .into_iter()
            .filter_map(|p| self.by_path.get(&p))
            .flatten()
            .map(|&i| &self.pages[i])
    }

    /// Nächsthöhere Verzeichnisebene (AI-083). `/alt/schuhe/sneaker-x` sucht `/alt/schuhe/`, danach ohne die führenden Ebenen
    /// `/schuhe/`; nie die Startseite. Der Host der umgeschriebenen Adresse geht vor.
    pub fn parent_of(&self, rewritten: &Url) -> Option<&NewPage> {
        let path = normalize::percent_decode(rewritten.path());
        let mut levels: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        levels.pop();
        (0..levels.len()).find_map(|skip| {
            let path = format!("/{}/", levels[skip..].join("/"));
            let hits: Vec<&NewPage> = self.at_path(&path).collect();
            let same_host = |p: &&&NewPage| {
                normalize::parse(&p.address).is_some_and(|u| u.host_str() == rewritten.host_str())
            };
            hits.iter()
                .find(same_host)
                .or_else(|| hits.first())
                .copied()
        })
    }
}

/// Ergebnis der deterministischen Verfahren.
#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    StillLive,
    /// Eindeutiger Treffer mit fester Konfidenz.
    Certain {
        target: String,
        method: Method,
    },
    /// Kandidaten ohne eindeutigen Treffer, noch ohne `embedding`.
    Open(Vec<Candidate>),
}

/// Konfidenz eindeutiger Treffer (AI-083).
pub fn certainty(method: Method) -> f64 {
    match method {
        Method::ExactPath | Method::Manual => 1.0,
        Method::Slug => 0.95,
        _ => 0.9,
    }
}

/// Wendet `exact-path`, `slug` und `title` an. Der erste mehrdeutige Treffer beendet die Suche nach einem eindeutigen: Dann
/// entscheidet die KI-Bestätigung über alle Kandidaten.
pub fn deterministic(old: &OldPage, targets: &Targets, settings: &RedirectSettings) -> Match {
    let Some(url) = normalize::rewrite(&old.address, &settings.host_rewrites) else {
        return Match::Open(Vec::new());
    };
    if targets.is_live(url.as_str()) {
        return Match::StillLive;
    }
    let mut found: Vec<(usize, Method)> = Vec::new();
    let add = |found: &mut Vec<(usize, Method)>, hits: &[usize], method: Method| {
        for &i in hits {
            if !found.iter().any(|(known, _)| *known == i) {
                found.push((i, method));
            }
        }
    };
    let methods = settings.methods;
    let none = Vec::new();
    if methods.exact_path {
        let hits = targets.by_path.get(&path_key(&url)).unwrap_or(&none);
        if let [only] = hits[..] {
            return certain(targets, only, Method::ExactPath);
        }
        add(&mut found, hits, Method::ExactPath);
    }
    if methods.slug {
        if let Some(slug) = normalize::slug(&url) {
            let hits = targets.by_slug.get(&slug).unwrap_or(&none);
            if let ([only], true) = (&hits[..], found.is_empty()) {
                let same_query = normalize::parse(&targets.pages[*only].address)
                    .is_some_and(|t| t.query() == url.query());
                if same_query && !normalize::is_generic_slug(&slug) {
                    return certain(targets, *only, Method::Slug);
                }
            }
            add(&mut found, hits, Method::Slug);
        }
    }
    if methods.title {
        let lookup = |map: &HashMap<String, Vec<usize>>, text: &Option<String>| {
            normalize::title(text.as_deref())
                .and_then(|t| map.get(&t).cloned())
                .unwrap_or_default()
        };
        let mut hits = lookup(&targets.by_title, &old.title);
        hits.extend(lookup(&targets.by_h1, &old.h1));
        hits.sort_unstable();
        hits.dedup();
        if let ([only], true) = (&hits[..], found.is_empty()) {
            return certain(targets, *only, Method::Title);
        }
        add(&mut found, &hits, Method::Title);
    }
    Match::Open(
        found
            .into_iter()
            .take(settings.max_candidates)
            .map(|(i, method)| Candidate::new(&targets.pages[i].address, method))
            .collect(),
    )
}

fn certain(targets: &Targets, index: usize, method: Method) -> Match {
    Match::Certain {
        target: targets.pages[index].address.clone(),
        method,
    }
}

/// Vektoren der Zielseiten, normalisiert, je `url_id`.
pub type Vectors = HashMap<i64, Vec<f32>>;

/// Ergänzt Kandidaten nach Kosinus-Ähnlichkeit: absteigend, bei Gleichstand die lexikografisch kleinere Adresse zuerst.
pub fn add_similar(
    candidates: &mut Vec<Candidate>,
    vector: &[f32],
    targets: &Targets,
    vectors: &Vectors,
    settings: &RedirectSettings,
) {
    let mut scored: Vec<(f64, &str)> = targets
        .pages
        .iter()
        .filter_map(|p| {
            let v = vectors.get(&p.url_id).filter(|v| v.len() == vector.len())?;
            let dot: f64 = v
                .iter()
                .zip(vector)
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
                .sum();
            // Sechs Stellen: Rundungsreste der Vektoren (f32) sollen den Gleichstand nicht verdecken.
            let score = (dot * 1e6).round() / 1e6;
            (score >= settings.min_similarity).then_some((score.min(1.0), &*p.address))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    for (score, address) in scored.into_iter().take(settings.max_candidates) {
        if let Some(known) = candidates.iter_mut().find(|c| c.address == address) {
            known.similarity = Some(score);
        } else if candidates.len() < settings.max_candidates {
            candidates.push(Candidate {
                address: address.into(),
                method: Method::Embedding,
                similarity: Some(score),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{HostRewrite, SourceSpec};
    use super::*;

    fn page(url_id: i64, path: &str, title: &str) -> NewPage {
        NewPage {
            url_id,
            address: format!("https://www.neu.example{path}"),
            title: Some(title.into()),
            ..NewPage::default()
        }
    }
    fn targets() -> Targets {
        let pages = vec![
            page(1, "/schuhe/", "Schuhe"),
            page(2, "/schuhe/sneaker-rot/", "Roter Sneaker"),
            page(3, "/herren/hemd", "Hemd für Herren"),
            page(4, "/damen/hemd", "Hemd für Damen"),
            page(5, "/kontakt", "Kontakt"),
        ];
        let mut live: Vec<String> = pages.iter().map(|p| p.address.clone()).collect();
        live.push("https://www.neu.example/noindex".into());
        Targets::new(pages, live)
    }
    fn settings() -> RedirectSettings {
        let mut s = RedirectSettings::new(SourceSpec::List { path: "x".into() });
        s.host_rewrites = vec![HostRewrite {
            from: "www.alt.example".into(),
            to: "www.neu.example".into(),
        }];
        s
    }
    fn old(path: &str) -> OldPage {
        OldPage {
            address: format!("https://www.alt.example{path}"),
            ..OldPage::default()
        }
    }
    fn go(o: &OldPage, s: &RedirectSettings) -> Match {
        deterministic(o, &targets(), s)
    }
    fn is(path: &str, method: Method) -> Match {
        Match::Certain {
            target: format!("https://www.neu.example{path}"),
            method,
        }
    }

    // spec: AI-080
    #[test]
    fn address_with_200_after_rewrite_is_still_live() {
        assert_eq!(go(&old("/kontakt"), &settings()), Match::StillLive);
        assert_eq!(go(&old("/noindex"), &settings()), Match::StillLive);
    }

    // spec: AI-081
    #[test]
    fn exact_path_ignores_the_host_and_wins_over_slug() {
        let mut s = settings();
        s.host_rewrites.clear();
        assert_eq!(go(&old("/kontakt"), &s), is("/kontakt", Method::ExactPath));
        s.methods.exact_path = false;
        assert_eq!(go(&old("/kontakt"), &s), is("/kontakt", Method::Slug));
        // Gleicher Pfad, aber keine nutzbare Zielseite.
        assert_eq!(go(&old("/noindex"), &s), Match::Open(vec![]));
    }

    // spec: AI-081
    #[test]
    fn ambiguous_slug_makes_every_match_a_candidate() {
        let mut page = old("/shop/hemd.html");
        page.title = Some("Kontakt".into());
        let Match::Open(c) = go(&page, &settings()) else {
            panic!("nicht eindeutig")
        };
        let list: Vec<_> = c.iter().map(|c| (&*c.address, c.method)).collect();
        assert_eq!(
            list,
            [
                ("https://www.neu.example/damen/hemd", Method::Slug),
                ("https://www.neu.example/herren/hemd", Method::Slug),
                ("https://www.neu.example/kontakt", Method::Title),
            ]
        );
    }

    // spec: AI-081
    #[test]
    fn slug_with_other_query_is_only_a_candidate() {
        let found = go(&old("/seite/sneaker-rot.php?farbe=blau"), &settings());
        assert!(matches!(found, Match::Open(c) if c.len() == 1 && c[0].method == Method::Slug));
        let found = go(&old("/seite/Sneaker_Rot.php"), &settings());
        assert_eq!(found, is("/schuhe/sneaker-rot/", Method::Slug));
    }

    // spec: AI-081
    #[test]
    fn title_or_h1_matches_and_can_be_switched_off() {
        let mut page = old("/p/4711");
        page.title = Some("  roter   SNEAKER ".into());
        assert_eq!(
            go(&page, &settings()),
            is("/schuhe/sneaker-rot/", Method::Title)
        );
        let mut s = settings();
        s.methods.title = false;
        assert_eq!(go(&page, &s), Match::Open(vec![]));
    }

    // spec: AI-081
    #[test]
    fn similar_pages_are_sorted_and_ties_go_to_the_smaller_address() {
        let vectors: Vectors = [
            (1, vec![1.0, 0.0]),
            (2, vec![0.6, 0.8]),
            (3, vec![0.8, 0.6]),
            (4, vec![0.8, 0.6]),
            (5, vec![0.0, 1.0]),
        ]
        .into();
        let mut c = Vec::new();
        let mut s = settings();
        add_similar(&mut c, &[1.0, 0.0], &targets(), &vectors, &s);
        let paths: Vec<_> = c
            .iter()
            .map(|c| c.address.trim_start_matches("https://www.neu.example"))
            .collect();
        assert_eq!(
            paths,
            [
                "/schuhe/",
                "/damen/hemd",
                "/herren/hemd",
                "/schuhe/sneaker-rot/"
            ]
        );
        assert_eq!(c[1].similarity, Some(0.8));
        s.max_candidates = 2;
        s.min_similarity = 0.9;
        c.clear();
        add_similar(&mut c, &[1.0, 0.0], &targets(), &vectors, &s);
        assert_eq!(c.len(), 1);
    }

    // spec: AI-083
    #[test]
    fn parent_level_with_and_without_leading_folders() {
        let t = targets();
        let find = |path: &str| {
            let url = normalize::parse(&format!("https://www.neu.example{path}")).unwrap();
            t.parent_of(&url).map(|p| p.address.clone())
        };
        let shoes = Some("https://www.neu.example/schuhe/".to_string());
        assert_eq!(find("/alt/schuhe/sneaker-x"), shoes);
        assert_eq!(find("/schuhe/sneaker-x/"), shoes);
        assert_eq!(find("/alt/taschen/beutel"), None);
        assert_eq!(find("/beutel"), None);
    }
}
