//! Ziele und Kandidaten (AI-090, Regeln AI-093). Rechnet auf gespeicherten Vektoren und dem Linkgraph; sendet nie etwas.
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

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
    /// Endet vorzeitig, sobald `stopped` gilt.
    pub fn load(
        file: &CrawlFile,
        source: &EmbeddingSource,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, StoreError> {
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
            !stopped()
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

/// Kosinus zweier normierter Vektoren; maßgeblich für jeden Vergleich und jeden gespeicherten Wert.
fn similarity(a: &[f32], b: &[f32]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum();
    sum.clamp(-1.0, 1.0)
}

const LANES: usize = 32;

/// Schnelles Skalarprodukt, nur zur Vorauswahl. Die Teilsummen lassen den Compiler Vektorbefehle verwenden.
fn rough(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0f32; LANES];
    let (left, right) = (a.as_chunks::<LANES>(), b.as_chunks::<LANES>());
    for (x, y) in left.0.iter().zip(right.0) {
        for i in 0..LANES {
            sums[i] += x[i] * y[i];
        }
    }
    let rest: f32 = left.1.iter().zip(right.1).map(|(x, y)| x * y).sum();
    sums.iter().sum::<f32>() + rest
}

/// Obere Schranke für den Fehler von [`rough`] gegenüber [`similarity`] bei normierten Vektoren.
fn margin(dimensions: usize) -> f32 {
    (dimensions / LANES + 2 * LANES) as f32 * f32::EPSILON
}

/// Seite mit ihrem Vektor.
type Placed<'a> = (&'a LinkPage, &'a [f32]);

/// Ziele und Quellen je Kachel; beide zusammen passen in den Cache eines Kerns.
const TARGET_TILE: usize = 32;
const SOURCE_TILE: usize = 64;
/// Einheiten der Fortschrittsmeldung.
const PROGRESS: u64 = 1000;

/// Vorauswahl der Quellen eines Ziels: verwirft nur, was auch mit dem größten Rechenfehler nicht unter die ersten `keep` kommt.
struct Shortlist<'a> {
    hits: Vec<(f32, Placed<'a>)>,
    floor: f32,
    limit: usize,
}

impl<'a> Shortlist<'a> {
    fn new(floor: f32, keep: usize) -> Self {
        Self {
            hits: Vec::new(),
            floor,
            limit: 4 * keep + 64,
        }
    }

    fn push(&mut self, score: f32, source: Placed<'a>, keep: usize, margin: f32) {
        self.hits.push((score, source));
        if self.hits.len() < self.limit || self.hits.len() <= keep {
            return;
        }
        let (_, last, _) = self
            .hits
            .select_nth_unstable_by(keep.max(1) - 1, |a, b| b.0.total_cmp(&a.0));
        self.floor = self.floor.max(last.0 - 2.0 * margin);
        let floor = self.floor;
        self.hits.retain(|h| h.0 >= floor);
        self.limit = self.limit.max(2 * self.hits.len());
    }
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
    fn allowed(&self, source: &LinkPage, target: &LinkPage, settings: &LinkSettings) -> bool {
        let pair = (source.url_id, target.url_id);
        source.url_id != target.url_id
            && !self.linked.contains(&pair)
            && !self.rejected.contains(&pair)
            && self.segments_allow(&settings.segment_rule, source.url_id, target.url_id)
    }

    /// Die besten Quellen eines Ziels nach genauer Ähnlichkeit, dann Link Score, dann Adresse.
    fn best(target: Placed<'_>, sources: Vec<Placed<'_>>, settings: &LinkSettings) -> Vec<Pair> {
        let mut hits: Vec<(f64, &LinkPage)> = sources
            .into_iter()
            .map(|(page, vector)| (similarity(vector, target.1), page))
            .filter(|(similarity, _)| *similarity >= settings.min_similarity)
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
                target: target.0.url_id,
                similarity,
                rank: rank(similarity, s.link_score),
            })
            .collect()
    }

    /// Quellen für die Ziele einer Kachel; `None`, wenn `step` die Rechnung beendet. `step` läuft nach jeder Kachel der Quellen.
    fn search(
        &self,
        targets: &[Placed<'_>],
        sources: &[Placed<'_>],
        settings: &LinkSettings,
        step: &dyn Fn() -> bool,
    ) -> Option<Vec<Pair>> {
        let margin = margin(self.vectors.dimensions);
        let floor = settings.min_similarity as f32 - margin;
        let keep = settings.candidates;
        let mut lists: Vec<Shortlist<'_>> = targets
            .iter()
            .map(|_| Shortlist::new(floor, keep))
            .collect();
        for tile in sources.chunks(SOURCE_TILE) {
            for (target, list) in targets.iter().zip(&mut lists) {
                for source in tile {
                    let score = rough(source.1, target.1);
                    if score >= list.floor && self.allowed(source.0, target.0, settings) {
                        list.push(score, *source, keep, margin);
                    }
                }
            }
            if !step() {
                return None;
            }
        }
        let best = targets.iter().zip(lists).flat_map(|(target, list)| {
            let sources = list.hits.into_iter().map(|(_, s)| s).collect();
            Self::best(*target, sources, settings)
        });
        Some(best.collect())
    }

    /// Alle Kandidatenpaare, absteigend nach Rang, bei Gleichstand nach Adresse von Quelle und Ziel. `None`, wenn `stopped` die Rechnung
    /// beendet hat; gefragt wird alle paar Millisekunden. `progress` erhält (erledigt, gesamt), aufsteigend bis zum Ende.
    pub fn pairs(
        &self,
        settings: &LinkSettings,
        stopped: &(dyn Fn() -> bool + Sync),
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Option<Vec<Pair>> {
        let placed = |p: &'_ LinkPage| self.vectors.get(p.url_id);
        let targets: Vec<Placed<'_>> = targets(&self.pages, settings, &self.segments)
            .into_iter()
            .filter_map(|p| Some((p, placed(p)?)))
            .collect();
        let sources: Vec<Placed<'_>> = self
            .pages
            .iter()
            .filter(|p| !self.full_sources.contains(&p.url_id))
            .filter_map(|p| Some((p, placed(p)?)))
            .collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let tiles: Vec<_> = targets.chunks(TARGET_TILE).collect();
        let total = (tiles.len() * sources.len().div_ceil(SOURCE_TILE)) as u64;
        let (next, steps) = (AtomicUsize::new(0), Mutex::new(0u64));
        let step = || {
            // Unter der Sperre melden, damit die Werte nie zurückspringen.
            let mut done = steps.lock().unwrap_or_else(|p| p.into_inner());
            let before = *done * PROGRESS / total;
            *done += 1;
            let now = *done * PROGRESS / total;
            if now > before {
                progress(now, PROGRESS);
            }
            drop(done);
            !stopped()
        };
        let work = || {
            let mut found = Vec::new();
            while let Some(tile) = tiles.get(next.fetch_add(1, Ordering::Relaxed)) {
                if stopped() {
                    break;
                }
                let Some(pairs) = self.search(tile, &sources, settings, &step) else {
                    break;
                };
                found.extend(pairs);
            }
            found
        };
        let mut out: Vec<Pair> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads.min(tiles.len()))
                .map(|_| scope.spawn(work))
                .collect();
            workers
                .into_iter()
                .flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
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

    /// Wie [`Graph::pairs`], merkt sich aber das letzte Ergebnis: Der Lauf rechnet nicht noch einmal, was der Voranschlag gerade berechnet
    /// hat. Es gilt nur für genau dieselben Seiten, Links, Vektoren und Einstellungen.
    pub fn remembered_pairs(
        &self,
        settings: &LinkSettings,
        stopped: &(dyn Fn() -> bool + Sync),
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Option<Vec<Pair>> {
        static LAST: Mutex<Option<(u64, Vec<Pair>)>> = Mutex::new(None);
        let last = || LAST.lock().unwrap_or_else(|p| p.into_inner());
        let key = self.fingerprint(settings);
        if let Some((_, pairs)) = last().as_ref().filter(|(k, _)| *k == key) {
            return Some(pairs.clone());
        }
        let pairs = self.pairs(settings, stopped, progress)?;
        *last() = Some((key, pairs.clone()));
        Some(pairs)
    }

    fn fingerprint(&self, settings: &LinkSettings) -> u64 {
        let mut h = DefaultHasher::new();
        format!("{settings:?}").hash(&mut h);
        for p in &self.pages {
            format!("{p:?}").hash(&mut h);
            self.vectors.index.get(&p.url_id).hash(&mut h);
        }
        (&self.linked, &self.rejected, &self.full_sources).hash(&mut h);
        (&self.segments, self.vectors.dimensions).hash(&mut h);
        for x in &self.vectors.values {
            h.write_u32(x.to_bits());
        }
        h.finish()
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
        g.pairs(s, &|| false, &|_, _| {})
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
        let pairs = g.pairs(&s, &|| false, &|_, _| {}).unwrap();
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
        assert!(g.pairs(&s, &|| true, &|_, _| {}).is_none());
    }

    /// Zufällige Seiten in wenigen Gruppen. Viele Vektoren gleichen einem anderen genau oder bis auf die letzten Stellen.
    fn crowded(n: i64, dimensions: usize) -> Graph {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut g = Graph::default();
        let mut vectors: Vec<Vec<f32>> = Vec::new();
        for id in 0..n {
            let mut v: Vec<f32> = match vectors.len() {
                len if len > 4 => vectors[next() as usize % len].clone(),
                _ => (0..dimensions)
                    .map(|_| (next() % 2001) as f32 / 1000.0 - 1.0)
                    .collect(),
            };
            match next() % 4 {
                0 => {}
                1 => {
                    let i = next() as usize % dimensions;
                    v[i] = v[i].next_up();
                }
                2 => v.iter_mut().for_each(|x| *x *= 1.1),
                _ => {
                    let i = next() as usize % dimensions;
                    v[i] += (next() % 1000) as f32 / 1000.0;
                }
            }
            g.vectors.insert(id, &v);
            vectors.push(v);
            g.pages
                .push(page(id, (next() % 3) as i64 * 50, (next() % 6) as i64));
            g.linked.insert(((next() % n as u64) as i64, id));
            g.rejected.insert(((next() % n as u64) as i64, id));
        }
        g.full_sources = [3, 5].into();
        g
    }

    /// Dasselbe Ergebnis ohne Kacheln und Vorauswahl: jedes Ziel gegen jede Seite.
    fn simple(g: &Graph, s: &LinkSettings) -> Vec<Pair> {
        let mut out: Vec<(Pair, String, String)> = Vec::new();
        for t in targets(&g.pages, s, &g.segments) {
            let mut hits: Vec<(f64, &LinkPage)> = Vec::new();
            for p in &g.pages {
                let value = similarity(
                    g.vectors.get(p.url_id).unwrap(),
                    g.vectors.get(t.url_id).unwrap(),
                );
                let used = [&g.linked, &g.rejected]
                    .iter()
                    .any(|l| l.contains(&(p.url_id, t.url_id)));
                if p.url_id != t.url_id
                    && value >= s.min_similarity
                    && !used
                    && !g.full_sources.contains(&p.url_id)
                {
                    hits.push((value, p));
                }
            }
            hits.sort_by(|a, b| {
                b.0.total_cmp(&a.0)
                    .then(b.1.link_score.cmp(&a.1.link_score))
                    .then(a.1.address.cmp(&b.1.address))
            });
            for (similarity, p) in hits.into_iter().take(s.candidates) {
                let pair = Pair {
                    source: p.url_id,
                    target: t.url_id,
                    similarity,
                    rank: rank(similarity, p.link_score),
                };
                out.push((pair, p.address.clone(), t.address.clone()));
            }
        }
        out.sort_by(|a, b| {
            b.0.rank
                .total_cmp(&a.0.rank)
                .then((&a.1, &a.2).cmp(&(&b.1, &b.2)))
        });
        out.into_iter().map(|(p, _, _)| p).collect()
    }

    // spec: AI-090, AI-092
    // Kacheln und Vorauswahl ändern nichts: dieselben Paare, Werte und Reihenfolge wie die einfache Rechnung.
    #[test]
    fn tiles_give_the_same_pairs_in_the_same_order_as_the_simple_calculation() {
        for (n, dimensions) in [(400, 3), (400, 40), (300, 200)] {
            let g = crowded(n, dimensions);
            for (candidates, min_similarity) in [(1, 0.6), (10, 0.6), (50, 0.0), (10, 0.999_999)] {
                let s = LinkSettings {
                    candidates,
                    min_similarity,
                    ..LinkSettings::default()
                };
                let expected = simple(&g, &s);
                assert!(expected.len() > 100, "{n} {dimensions} {candidates}");
                let found = g.pairs(&s, &|| false, &|_, _| {}).unwrap();
                assert!(
                    found == expected,
                    "{n} Seiten, {dimensions} Dimensionen, {candidates} Kandidaten, ab {min_similarity}"
                );
            }
        }
    }

    // spec: AI-090
    #[test]
    fn the_search_reports_progress_and_stops_in_the_middle() {
        let g = crowded(700, 40);
        let s = LinkSettings::default();
        let seen = Mutex::new(Vec::new());
        let stop = std::sync::atomic::AtomicBool::new(false);
        let report = |done, total| seen.lock().unwrap().push((done, total));
        let all = g.pairs(&s, &|| false, &report).unwrap();
        let steps = std::mem::take(&mut *seen.lock().unwrap());
        assert!(steps.len() > 10 && steps.is_sorted());
        assert_eq!(steps.last(), Some(&(PROGRESS, PROGRESS)));

        let stopping = |done, total| {
            report(done, total);
            stop.store(true, Ordering::SeqCst);
        };
        assert!(g
            .pairs(&s, &|| stop.load(Ordering::SeqCst), &stopping)
            .is_none());
        assert!(seen.lock().unwrap().last().unwrap().0 < PROGRESS);

        // Ein abgebrochener Versuch wird nicht gemerkt, ein fertiger gilt nur für denselben Stand.
        let mut g = g;
        assert!(g.remembered_pairs(&s, &|| true, &|_, _| {}).is_none());
        assert_eq!(g.remembered_pairs(&s, &|| false, &|_, _| {}).unwrap(), all);
        g.rejected.insert((all[0].source, all[0].target));
        let after = g.remembered_pairs(&s, &|| false, &|_, _| {}).unwrap();
        assert!(!after.contains(&all[0]));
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
