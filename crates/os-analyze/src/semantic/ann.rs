//! Näherungssuche über [`EXACT_LIMIT`](super::EXACT_LIMIT) URLs (INTEG-181): invertierter Index über Schwerpunkte (IVF).
//!
//! Die Ziele werden nach ihrem nächsten Schwerpunkt in Listen gelegt und dort nach dem Winkel zu ihm sortiert. Eine Quelle geht die
//! Listen von nah nach fern durch. Nach der Dreiecksungleichung für Winkel kann ein Ziel `x` höchstens dann näher als `α` an der
//! Quelle `q` liegen, wenn sich die Winkel von `q` und `x` zum Schwerpunkt um höchstens `α` unterscheiden; alles außerhalb dieses
//! Fensters entfällt **ohne** Verlust. `α` ist der größere der Winkel zur Schwelle und zum bisher nächsten Partner. Genähert wird
//! nur dadurch, dass eine Quelle nach [`CANDIDATE_BUDGET`](super::CANDIDATE_BUDGET) verglichenen Zielen aufhört.
//!
//! Die Crate-Vorauswahl `hnsw` (M4-SP1) wird nicht verwendet und ist entfernt: Auf 20.000 Vektoren zu 768 Dimensionen in Themengruppen traf sie
//! (M = 24, ef = 400) nur 90,5 % der nächsten Partner, dieser Index mit 10 % der Ziele je Quelle alle (Mac mini, 22.12.2026). Sie
//! kennt außerdem keine Paarregeln (INTEG-184) und baut nur auf einem Thread.
//!
//! Alles ist frei von Zufall: Startschwerpunkte und Stichprobe werden in gleichen Abständen aus der nach Adresse sortierten
//! Vergleichsmenge genommen, jede Quelle hängt nur von sich und dem Index ab.
use os_model::CancelToken;

use super::similarity::{parallel, Found, Similar, Threshold};
use super::vectors::{dot32, Corpus};
use super::SemanticError;

const MAX_LISTS: usize = 4096;
const SAMPLE: usize = 32_768;
const ROUNDS: usize = 8;
/// Quellen je Aufgabe. Quellen derselben Liste gehen gemeinsam durch die Ziele, damit diese im Cache bleiben.
const BATCH: usize = 64;
/// So viele Listen geht jede Quelle zuerst in **ihrer eigenen** Reihenfolge durch. Danach gilt die der gemeinsamen Liste: Sie trifft
/// Seiten am Rand der Liste schlechter, deren Partner knapp hinter der Grenze liegt.
///
/// Gemessen am 23.12.2026 (Budget 32.768; Paare über der Schwelle von 1.000): 8 Listen 994 bei 150.000 × 256, 993 bei 200.000 × 768,
/// 991 bei 300.000 × 256; 32 Listen in allen drei Fällen 1.000. 64 Listen kosten bei 200.000 × 768 mehr Zeit als die exakte
/// Rechnung. Ein größeres Budget ersetzt das nicht: Mit 8 Listen brachte das Vierfache bei 300.000 Seiten nur 996.
const OWN_LISTS: usize = 32;
/// Geprüfte, aber durch Paarregeln unzulässige Ziele zählen erst nach diesem Vielfachen des Budgets.
const VISIT_FACTOR: usize = 16;

/// Index über die möglichen Ziele der Vergleichsmenge.
#[derive(Debug)]
pub(super) struct Index {
    dimensions: usize,
    centroids: Vec<f32>,
    /// Liste jeder Position der Vergleichsmenge.
    list_of: Vec<u32>,
    lists: Vec<List>,
    budget: usize,
}

/// Ziele eines Schwerpunkts, aufsteigend nach Winkel, dann Position.
#[derive(Debug, Default)]
struct List {
    angles: Vec<f32>,
    members: Vec<u32>,
}

fn angle(cosine: f32) -> f32 {
    cosine.clamp(-1.0, 1.0).acos()
}

/// Nächster Schwerpunkt und Skalarprodukt; bei Gleichstand der erste.
fn nearest(centroids: &[f32], vector: &[f32]) -> (usize, f32) {
    let mut best = (0, f32::NEG_INFINITY);
    for (i, centroid) in centroids.chunks_exact(vector.len()).enumerate() {
        let score = dot32(centroid, vector);
        if score > best.1 {
            best = (i, score);
        }
    }
    best
}

/// Weist jede Position aus `items` parallel ihrem nächsten Schwerpunkt zu.
fn assign(
    corpus: &Corpus,
    centroids: &[f32],
    items: &[usize],
    threads: usize,
    cancel: &CancelToken,
    progress: (f32, f32),
) -> Result<Vec<(usize, f32)>, SemanticError> {
    const CHUNK: usize = 256;
    let states = parallel(
        items.len().div_ceil(CHUNK),
        threads,
        cancel,
        progress,
        Vec::new,
        |task, out: &mut Vec<(usize, Vec<(usize, f32)>)>| {
            let chunk = &items[task * CHUNK..((task + 1) * CHUNK).min(items.len())];
            let found = chunk
                .iter()
                .map(|i| nearest(centroids, corpus.vector(*i)))
                .collect();
            out.push((task, found));
        },
    )?;
    let mut chunks: Vec<_> = states.into_iter().flatten().collect();
    chunks.sort_unstable_by_key(|(task, _)| *task);
    Ok(chunks.into_iter().flat_map(|(_, found)| found).collect())
}

/// `count` Einträge in gleichen Abständen.
fn spread(items: &[usize], count: usize) -> Vec<usize> {
    (0..count).map(|i| items[i * items.len() / count]).collect()
}

/// Schwerpunkte nach Lloyd auf einer Stichprobe; eine leere Liste behält ihren Schwerpunkt.
fn train(
    corpus: &Corpus,
    targets: &[usize],
    lists: usize,
    threads: usize,
    cancel: &CancelToken,
    progress: (f32, f32),
) -> Result<Vec<f32>, SemanticError> {
    let d = corpus.dimensions();
    let sample = spread(targets, targets.len().min(SAMPLE.max(lists)));
    let mut centroids: Vec<f32> = spread(&sample, lists)
        .into_iter()
        .flat_map(|i| corpus.vector(i).iter().copied())
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let at = |round: usize| progress.0 + (progress.1 - progress.0) * round as f32 / ROUNDS as f32;
    for round in 0..ROUNDS {
        let span = (at(round), at(round + 1));
        let assigned = assign(corpus, &centroids, &sample, threads, cancel, span)?;
        let mut sums = vec![0.0_f64; lists * d];
        for (i, (list, _)) in sample.iter().zip(assigned) {
            for (sum, x) in sums[list * d..].iter_mut().zip(corpus.vector(*i)) {
                *sum += f64::from(*x);
            }
        }
        for (centroid, sum) in centroids.chunks_exact_mut(d).zip(sums.chunks_exact(d)) {
            let norm = sum.iter().map(|x| x * x).sum::<f64>().sqrt();
            if norm > 1e-9 {
                for (c, x) in centroid.iter_mut().zip(sum) {
                    #[allow(clippy::cast_possible_truncation)]
                    let value = (x / norm) as f32;
                    *c = value;
                }
            }
        }
    }
    Ok(centroids)
}

/// Listen absteigend nach Skalarprodukt, bei Gleichstand nach Nummer.
fn by_score(scores: &[f32]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_unstable_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
    order
}

/// Stand der Suche einer Quelle.
struct Search {
    source: usize,
    /// Skalarprodukt mit jedem Schwerpunkt.
    scores: Vec<f32>,
    own: Vec<usize>,
    found: Found,
    compared: usize,
    visited: usize,
}

impl Index {
    pub(super) fn build(
        corpus: &Corpus,
        budget: usize,
        threads: usize,
        cancel: &CancelToken,
        progress: (f32, f32),
    ) -> Result<Self, SemanticError> {
        let all: Vec<usize> = (0..corpus.len()).collect();
        let targets: Vec<usize> = all
            .iter()
            .copied()
            .filter(|i| corpus.filter.is_target(*i))
            .collect();
        let count = (targets.len().isqrt() * 2)
            .min(targets.len())
            .min(MAX_LISTS);
        let middle = progress.0 + (progress.1 - progress.0) * 0.7;
        let centroids = train(
            corpus,
            &targets,
            count,
            threads,
            cancel,
            (progress.0, middle),
        )?;
        let assigned = assign(
            corpus,
            &centroids,
            &all,
            threads,
            cancel,
            (middle, progress.1),
        )?;
        let mut members: Vec<Vec<(f32, u32)>> = vec![Vec::new(); count];
        for i in targets {
            let (list, score) = assigned[i];
            #[allow(clippy::cast_possible_truncation)]
            members[list].push((angle(score), i as u32));
        }
        let lists = members
            .into_iter()
            .map(|mut list| {
                list.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let (angles, members) = list.into_iter().unzip();
                List { angles, members }
            })
            .collect();
        #[allow(clippy::cast_possible_truncation)]
        let list_of = assigned.into_iter().map(|(list, _)| list as u32).collect();
        Ok(Self {
            dimensions: corpus.dimensions(),
            centroids,
            list_of,
            lists,
            budget: budget.max(1),
        })
    }

    fn centroid(&self, list: usize) -> &[f32] {
        &self.centroids[list * self.dimensions..(list + 1) * self.dimensions]
    }

    /// Sucht für Quellen **derselben** Liste. `hit(k, partner)` meldet jeden Partner ab der Schwelle für `sources[k]`. Das Ergebnis
    /// je Quelle ist unabhängig davon, welche Quellen gemeinsam gesucht werden.
    pub(super) fn search(
        &self,
        corpus: &Corpus,
        threshold: Threshold,
        sources: &[usize],
        mut hit: impl FnMut(usize, usize),
    ) -> Vec<Found> {
        let Some(home) = sources.first().filter(|_| !self.lists.is_empty()) else {
            return vec![Found::default(); sources.len()];
        };
        let home = self.centroid(self.list_of[*home] as usize);
        let order = by_score(&self.scores(home));
        // Ein Rechenfehler ε im Kosinus verschiebt einen Winkel um höchstens √(2ε); drei Winkel gehen in das Fenster ein.
        #[allow(clippy::cast_possible_truncation)]
        let slack = 3.0 * (2.0 * threshold.margin).sqrt() as f32 + 1e-4;
        let mut states: Vec<Search> = sources
            .iter()
            .map(|source| {
                let scores = self.scores(corpus.vector(*source));
                let mut own = by_score(&scores);
                own.truncate(OWN_LISTS);
                Search {
                    source: *source,
                    scores,
                    own,
                    found: Found::default(),
                    compared: 0,
                    visited: 0,
                }
            })
            .collect();
        for (k, state) in states.iter_mut().enumerate() {
            for i in 0..state.own.len() {
                let list = state.own[i];
                self.probe(corpus, threshold, slack, state, list, |p| hit(k, p));
            }
        }
        for list in order {
            let mut active = false;
            for (k, state) in states.iter_mut().enumerate() {
                if state.own.contains(&list) {
                    active = true;
                } else {
                    active |= self.probe(corpus, threshold, slack, state, list, |p| hit(k, p));
                }
            }
            if !active {
                break;
            }
        }
        states.into_iter().map(|s| s.found).collect()
    }

    /// Skalarprodukt mit jedem Schwerpunkt.
    fn scores(&self, vector: &[f32]) -> Vec<f32> {
        (0..self.lists.len())
            .map(|list| dot32(vector, self.centroid(list)))
            .collect()
    }

    /// Vergleicht die Quelle mit dem in Frage kommenden Fenster einer Liste. `false`, wenn ihr Budget schon verbraucht war.
    fn probe(
        &self,
        corpus: &Corpus,
        threshold: Threshold,
        slack: f32,
        state: &mut Search,
        list: usize,
        mut hit: impl FnMut(usize),
    ) -> bool {
        if state.compared >= self.budget
            || state.visited >= self.budget.saturating_mul(VISIT_FACTOR)
        {
            return false;
        }
        let vector = corpus.vector(state.source);
        let to_centroid = angle(state.scores[list]);
        let list = &self.lists[list];
        // Ohne bisherigen Partner ist das Maximum −∞ und das Fenster die ganze Liste.
        #[allow(clippy::cast_possible_truncation)]
        let reach = angle(threshold.value.min(state.found.best.max()).max(-1.0) as f32) + slack;
        let from = list.angles.partition_point(|a| *a < to_centroid - reach);
        let to = list.angles.partition_point(|a| *a <= to_centroid + reach);
        for partner in &list.members[from..to.max(from)] {
            let partner = *partner as usize;
            state.visited += 1;
            if !corpus.allows(state.source, partner) {
                continue;
            }
            state.compared += 1;
            let rough = dot32(vector, corpus.vector(partner));
            if threshold.consider(corpus, &mut state.found, state.source, partner, rough) {
                hit(partner);
            }
        }
        true
    }

    /// Sucht für alle Quellen der Vergleichsmenge.
    pub(super) fn search_all(
        &self,
        corpus: &Corpus,
        threshold: Threshold,
        threads: usize,
        cancel: &CancelToken,
        progress: (f32, f32),
    ) -> Result<Vec<Similar>, SemanticError> {
        let mut by_list = vec![Vec::new(); self.lists.len()];
        for (i, list) in self.list_of.iter().enumerate() {
            if corpus.filter.is_source(i) && !by_list.is_empty() {
                by_list[*list as usize].push(i);
            }
        }
        let batches: Vec<&[usize]> = by_list.iter().flat_map(|l| l.chunks(BATCH)).collect();
        let states = parallel(
            batches.len(),
            threads,
            cancel,
            progress,
            Vec::new,
            |task, out: &mut Vec<(usize, Similar)>| {
                let found = self.search(corpus, threshold, batches[task], |_, _| {});
                out.extend(
                    batches[task]
                        .iter()
                        .copied()
                        .zip(found.iter().map(Similar::from)),
                );
            },
        )?;
        let mut rows = vec![
            Similar {
                closest: None,
                count: 0
            };
            corpus.len()
        ];
        for (i, similar) in states.into_iter().flatten() {
            rows[i] = similar;
        }
        Ok(rows)
    }
}
