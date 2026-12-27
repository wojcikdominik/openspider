//! Ziele und Kandidaten (AI-090, Regeln AI-093). Rechnet auf gespeicherten Vektoren und dem Linkgraph; sendet nie etwas.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use os_model::CrawlConfig;
use os_store::ai::embeddings::{self as vectors, EmbeddingSource};
use os_store::ai::link_suggestions::{
    high_outlink_pages, linked_targets, pages, rejected_pairs, LinkPage, Pair, Routes,
};
use os_store::{CrawlFile, StoreError};

use super::{LinkSettings, SegmentRule};
use crate::run::job;

/// Normierte Vektoren je Seite, hintereinander.
#[derive(Debug, Default)]
pub struct Vectors {
    dimensions: usize,
    values: Vec<f32>,
    index: HashMap<i64, usize>,
}

impl Vectors {
    pub fn load(file: &CrawlFile, source: &EmbeddingSource) -> Result<Self, StoreError> {
        let mut out = Self {
            dimensions: source.dimensions as usize,
            ..Self::default()
        };
        vectors::for_each(file.conn(), source, |row| {
            if row.prompt_version == source.prompt_version {
                let mut vector = Vec::new();
                if vectors::decode_into(row.vector, source.dimensions, &mut vector) {
                    out.insert(row.url_id, &vector);
                }
            }
            true
        })?;
        Ok(out)
    }

    pub fn insert(&mut self, id: i64, vector: &[f32]) {
        self.dimensions = vector.len();
        let length = vector
            .iter()
            .map(|x| f64::from(*x) * f64::from(*x))
            .sum::<f64>()
            .sqrt();
        self.index.insert(id, self.index.len());
        self.values
            .extend(vector.iter().map(|x| (f64::from(*x) / length) as f32));
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    fn get(&self, id: i64) -> Option<&[f32]> {
        let start = *self.index.get(&id)? * self.dimensions;
        self.values.get(start..start + self.dimensions)
    }
}

/// Kosinus zweier normierter Vektoren. Acht Teilsummen lassen den Compiler Vektorbefehle verwenden.
fn similarity(a: &[f32], b: &[f32]) -> f64 {
    let mut sums = [0f32; 8];
    let (left, right) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in left.0.iter().zip(right.0) {
        for i in 0..8 {
            sums[i] += x[i] * y[i];
        }
    }
    let rest: f32 = left.1.iter().zip(right.1).map(|(x, y)| x * y).sum();
    f64::from(sums.iter().sum::<f32>() + rest).clamp(-1.0, 1.0)
}

/// Rang eines Paars: Ähnlichkeit × (0,5 + 0,5 × Link Score der Quelle ÷ 100). Ohne Link Score zählt 0.
pub fn rank(similarity: f64, source_link_score: Option<i64>) -> f64 {
    let score = source_link_score.unwrap_or(0).clamp(0, 100) as f64 / 100.0;
    similarity * (0.5 + 0.5 * score)
}

/// Alles, woraus Ziele und Kandidaten entstehen.
#[derive(Debug, Default)]
pub struct Graph {
    pub pages: Vec<LinkPage>,
    /// (Quelle, Ziel), auch über Weiterleitung und Canonical.
    pub linked: BTreeSet<(i64, i64)>,
    /// (Quelle, Ziel), die der Nutzer abgelehnt hat; sie belegen keinen Kandidatenplatz.
    pub rejected: BTreeSet<(i64, i64)>,
    /// Seiten über der Schwelle aus TECH-138.
    pub full_sources: BTreeSet<i64>,
    pub segments: BTreeMap<i64, BTreeSet<String>>,
    pub vectors: Vectors,
}

fn excluded(settings: &LinkSettings) -> Result<impl Fn(&str) -> bool, StoreError> {
    let list = settings
        .exclude
        .iter()
        .map(|r| fancy_regex::Regex::new(r))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| StoreError::InvalidInput(e.to_string()))?;
    // Ein Ausdruck, der abbricht, schließt vorsichtshalber aus.
    Ok(move |address: &str| list.iter().any(|r| r.is_match(address).unwrap_or(true)))
}

/// Zielseiten: die des Segments bzw. automatisch die mit wenig Link Score, wenigen eindeutigen Inlinks oder ohne Verweis.
pub fn targets<'p>(
    pages: &'p [LinkPage],
    settings: &LinkSettings,
    segments: &BTreeMap<i64, BTreeSet<String>>,
) -> Vec<&'p LinkPage> {
    pages
        .iter()
        .filter(|p| match &settings.segment {
            Some(name) => segments.get(&p.url_id).is_some_and(|s| s.contains(name)),
            None => {
                p.link_score.is_some_and(|s| s <= settings.max_link_score)
                    || p.unique_inlinks <= settings.max_inlinks
                    || settings.orphans && p.orphan
            }
        })
        .collect()
}

impl Graph {
    /// Liest alles aus der Datei; Links nur für die möglichen Ziele.
    pub fn load(
        file: &CrawlFile,
        config: &CrawlConfig,
        settings: &LinkSettings,
        vectors: Vectors,
    ) -> Result<Self, StoreError> {
        let conn = file.conn();
        let names = job::segment_names(file, config)?;
        let wanted = |name: &String| match &settings.segment_rule {
            SegmentRule::Any => false,
            SegmentRule::Same => true,
            SegmentRule::Pairs { pairs } => pairs.iter().any(|p| p.from == *name || p.to == *name),
        };
        let mut named: Vec<&String> = settings.segment.iter().collect();
        if let SegmentRule::Pairs { pairs } = &settings.segment_rule {
            named.extend(pairs.iter().flat_map(|p| [&p.from, &p.to]));
        }
        if let Some(unknown) = named.into_iter().find(|n| !names.contains(n)) {
            return Err(StoreError::InvalidInput(format!(
                "unknown segment {unknown:?}"
            )));
        }
        let mut segments: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        for (i, name) in names.iter().enumerate() {
            if settings.segment.as_ref() != Some(name) && !wanted(name) {
                continue;
            }
            let i = i64::try_from(i).map_err(|e| StoreError::InvalidInput(e.to_string()))?;
            for id in os_store::ai::suggestions::segment_url_ids(conn, i)? {
                segments.entry(id).or_default().insert(name.clone());
            }
        }
        let is_excluded = excluded(settings)?;
        let mut pages = pages(conn)?;
        pages.retain(|p| !is_excluded(&p.address));
        let ids: BTreeSet<i64> = targets(&pages, settings, &segments)
            .iter()
            .map(|p| p.url_id)
            .collect();
        let linked = linked_targets(conn, &Routes::load(conn)?, &ids)?;
        Ok(Self {
            pages,
            linked,
            rejected: rejected_pairs(conn)?,
            full_sources: high_outlink_pages(conn, config.links.high_internal_outlinks)?,
            segments,
            vectors,
        })
    }

    fn segments_allow(&self, rule: &SegmentRule, source: i64, target: i64) -> bool {
        let empty = BTreeSet::new();
        let of = |id: i64| self.segments.get(&id).unwrap_or(&empty);
        match rule {
            SegmentRule::Any => true,
            SegmentRule::Same => !of(source).is_disjoint(of(target)),
            SegmentRule::Pairs { pairs } => pairs
                .iter()
                .any(|p| of(source).contains(&p.from) && of(target).contains(&p.to)),
        }
    }

    /// Die `candidates` ähnlichsten Quellen eines Ziels; bei gleicher Ähnlichkeit die mit höherem Link Score zuerst, danach nach
    /// Adresse.
    fn sources_of(&self, target: &LinkPage, settings: &LinkSettings) -> Vec<Pair> {
        let Some(wanted) = self.vectors.get(target.url_id) else {
            return Vec::new();
        };
        let mut hits: Vec<(f64, &LinkPage)> = self
            .pages
            .iter()
            .filter(|s| s.url_id != target.url_id && !self.full_sources.contains(&s.url_id))
            .filter_map(|s| {
                let similarity = similarity(self.vectors.get(s.url_id)?, wanted);
                (similarity >= settings.min_similarity).then_some((similarity, s))
            })
            .filter(|(_, s)| {
                !self.linked.contains(&(s.url_id, target.url_id))
                    && !self.rejected.contains(&(s.url_id, target.url_id))
                    && self.segments_allow(&settings.segment_rule, s.url_id, target.url_id)
            })
            .collect();
        hits.sort_by(|(a, x), (b, y)| {
            b.total_cmp(a)
                .then(y.link_score.cmp(&x.link_score))
                .then_with(|| x.address.cmp(&y.address))
        });
        hits.truncate(settings.candidates);
        hits.into_iter()
            .map(|(similarity, s)| Pair {
                source: s.url_id,
                target: target.url_id,
                similarity,
                rank: rank(similarity, s.link_score),
            })
            .collect()
    }

    /// Alle Kandidatenpaare, absteigend nach Rang, bei Gleichstand nach Adresse von Quelle und Ziel. `None`, wenn `stopped` die Rechnung beendet hat.
    pub fn pairs(
        &self,
        settings: &LinkSettings,
        stopped: &(dyn Fn() -> bool + Sync),
    ) -> Option<Vec<Pair>> {
        let targets = targets(&self.pages, settings, &self.segments);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let size = targets.len().div_ceil(threads).max(1);
        let mut out: Vec<Pair> = std::thread::scope(|scope| {
            let parts: Vec<_> = targets
                .chunks(size)
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .take_while(|_| !stopped())
                            .flat_map(|t| self.sources_of(t, settings))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            parts
                .into_iter()
                .flat_map(|p| p.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        });
        if stopped() {
            return None;
        }
        let address: HashMap<i64, &str> = self
            .pages
            .iter()
            .map(|p| (p.url_id, p.address.as_str()))
            .collect();
        out.sort_by(|a, b| {
            let key = |p: &Pair| (address[&p.source], address[&p.target]);
            b.rank.total_cmp(&a.rank).then_with(|| key(a).cmp(&key(b)))
        });
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::SegmentPair;
    use super::*;

    fn page(id: i64, link_score: i64, inlinks: i64) -> LinkPage {
        LinkPage {
            url_id: id,
            address: format!("https://example.com/{id}"),
            link_score: Some(link_score),
            unique_inlinks: inlinks,
            ..LinkPage::default()
        }
    }

    /// Ziel 1 (schwach), Quellen 2 bis 5.
    fn graph() -> Graph {
        let mut vectors = Vectors::default();
        for (id, v) in [
            (1, [1.0, 0.0]),
            (2, [2.0, 0.0]),
            (3, [0.5, 0.0]),
            (4, [0.8, 0.6]),
            (5, [0.0, 1.0]),
        ] {
            vectors.insert(id, &v);
        }
        Graph {
            pages: vec![
                page(1, 10, 9),
                page(2, 30, 9),
                page(3, 90, 9),
                page(4, 100, 9),
                page(5, 100, 9),
            ],
            vectors,
            ..Graph::default()
        }
    }

    fn sources(g: &Graph, s: &LinkSettings) -> Vec<i64> {
        g.pairs(s, &|| false)
            .unwrap()
            .iter()
            .map(|p| p.source)
            .collect()
    }

    // spec: AI-090
    #[test]
    fn equal_similarity_puts_the_higher_link_score_first_and_rank_weighs_it() {
        let g = graph();
        let s = LinkSettings::default();
        let pairs = g.pairs(&s, &|| false).unwrap();
        assert_eq!(
            pairs
                .iter()
                .map(|p| (p.target, p.source))
                .collect::<Vec<_>>(),
            [(1, 3), (1, 4), (1, 2)]
        );
        assert!((pairs[0].rank - 0.95).abs() < 1e-6);
        assert!((pairs[1].rank - 0.8).abs() < 1e-6 && (pairs[1].similarity - 0.8).abs() < 1e-6);
        // Höchstzahl nach Ähnlichkeit, bei Gleichstand nach Link Score.
        let one = LinkSettings {
            candidates: 1,
            ..s.clone()
        };
        assert_eq!(sources(&g, &one), [3]);
        assert!(g.pairs(&s, &|| true).is_none());
    }

    // spec: AI-090
    #[test]
    fn targets_come_from_link_score_inlinks_or_orphans() {
        let mut pages = vec![
            page(1, 20, 9),
            page(2, 21, 3),
            page(3, 21, 4),
            page(4, 50, 4),
        ];
        pages[3].orphan = true;
        let ids = |s: &LinkSettings| -> Vec<i64> {
            targets(
                &pages,
                s,
                &BTreeMap::from([(3, BTreeSet::from(["Shop".into()]))]),
            )
            .iter()
            .map(|p| p.url_id)
            .collect()
        };
        let s = LinkSettings::default();
        assert_eq!(ids(&s), [1, 2, 4]);
        let segment = LinkSettings {
            segment: Some("Shop".into()),
            ..s
        };
        assert_eq!(ids(&segment), [3]);
    }

    // spec: AI-090, AI-093
    // Zehn abgelehnte Quellen belegen keinen Platz: Die elfte rückt nach.
    #[test]
    fn rejected_sources_make_room_for_the_next_candidate() {
        let mut g = Graph {
            pages: vec![page(1, 10, 9)],
            ..Graph::default()
        };
        g.vectors.insert(1, &[1.0, 0.0]);
        for id in 2..=12 {
            g.pages.push(page(id, 100, 9));
            #[allow(clippy::cast_precision_loss)]
            g.vectors.insert(id, &[1.0, id as f32 / 100.0]);
        }
        let s = LinkSettings::default();
        assert_eq!(sources(&g, &s), (2..=11).collect::<Vec<_>>());
        g.rejected = (2..=11).map(|id| (id, 1)).collect();
        assert_eq!(sources(&g, &s), [12]);
    }

    // spec: AI-090, AI-093
    #[test]
    fn linked_and_overloaded_sources_and_foreign_segments_are_no_candidates() {
        let mut g = graph();
        g.linked.insert((3, 1));
        g.full_sources.insert(4);
        assert_eq!(sources(&g, &LinkSettings::default()), [2]);

        let mut g = graph();
        for (id, name) in [(1, "shop"), (2, "blog"), (3, "shop")] {
            g.segments.entry(id).or_default().insert(name.into());
        }
        let rule = |segment_rule| LinkSettings {
            segment_rule,
            ..LinkSettings::default()
        };
        assert_eq!(sources(&g, &rule(SegmentRule::Same)), [3]);
        let pairs = vec![SegmentPair {
            from: "blog".into(),
            to: "shop".into(),
        }];
        assert_eq!(sources(&g, &rule(SegmentRule::Pairs { pairs })), [2]);
    }
}
