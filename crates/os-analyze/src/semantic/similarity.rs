//! Semantische Ähnlichkeit (INTEG-181, INTEG-183): nächster Partner, Wert und Anzahl der Partner ab der Schwelle.
//!
//! Bis [`EXACT_LIMIT`](super::EXACT_LIMIT) URLs wird jedes Paar gerechnet, darüber sucht [`ann`](super::ann). Beide Wege nutzen
//! dieselbe Entscheidung je Paar ([`Threshold::consider`]): `f32` zur Vorauswahl, `f64` für alles, was zählt oder ausgegeben wird.
//! Das Ergebnis je URL hängt nur von der Menge der betrachteten Partner ab, nicht von ihrer Reihenfolge.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use os_model::CancelToken;

use super::ann::Index;
use super::vectors::{dot32, Corpus};
use super::{SemanticError, SCORE_TOLERANCE};

/// Kantenlänge der Kacheln; zwei Kanten zu 768 Dimensionen sind rund 0,8 MB und bleiben im L2-Cache.
const TILE: usize = 128;

/// Nächster Partner. Gleichstand (Unterschied höchstens [`SCORE_TOLERANCE`]) gewinnt die kleinste Adresse.
///
/// Gehalten werden nur Kandidaten, die noch gewinnen können: Wer weder den höheren Wert noch die kleinere Adresse hat, scheidet
/// aus. Deshalb ist das Ergebnis von der Reihenfolge unabhängig, obwohl „fast gleich“ nicht transitiv ist.
#[derive(Debug, Clone, Default)]
pub(super) struct Best {
    candidates: Vec<(f64, u32)>,
}

impl Best {
    pub(super) fn max(&self) -> f64 {
        self.candidates
            .iter()
            .fold(f64::NEG_INFINITY, |m, (s, _)| m.max(*s))
    }
    fn insert(&mut self, score: f64, partner: u32) {
        let max = self.max().max(score);
        if score < max - SCORE_TOLERANCE
            || self
                .candidates
                .iter()
                .any(|(s, p)| *s >= score && *p <= partner)
        {
            return;
        }
        self.candidates
            .retain(|(s, p)| *s >= max - SCORE_TOLERANCE && (*s > score || *p < partner));
        self.candidates.push((score, partner));
    }
    fn merge(&mut self, other: &Best) {
        for (score, partner) in &other.candidates {
            self.insert(*score, *partner);
        }
    }
    fn winner(&self) -> Option<(usize, f64)> {
        self.candidates
            .iter()
            .min_by_key(|(_, p)| *p)
            .map(|(s, p)| (*p as usize, *s))
    }
}

/// Ergebnis einer URL.
#[derive(Debug, Clone, Default)]
pub(super) struct Found {
    pub(super) best: Best,
    pub(super) similar: u32,
}

/// Rechenergebnis je Position: nächster Partner (Position, Wert) und Zahl der Partner ab der Schwelle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Similar {
    pub(super) closest: Option<(usize, f64)>,
    pub(super) count: u32,
}

impl From<&Found> for Similar {
    fn from(found: &Found) -> Self {
        Similar {
            closest: found.best.winner(),
            count: found.similar,
        }
    }
}

/// Schwelle mit den Fehlergrenzen der Vorauswahl.
#[derive(Debug, Clone, Copy)]
pub(super) struct Threshold {
    pub(super) value: f64,
    /// Spielraum zwischen `f32`-Vorauswahl und `f64`-Wert einschließlich [`SCORE_TOLERANCE`].
    pub(super) margin: f64,
}

impl Threshold {
    pub(super) fn new(value: f64, corpus: &Corpus) -> Self {
        Self {
            value,
            margin: f64::from(corpus.dot32_error()) + SCORE_TOLERANCE,
        }
    }
    fn reached(&self, score: f64) -> bool {
        score >= self.value - SCORE_TOLERANCE
    }
    /// Berücksichtigt `partner` für `found`; `rough` ist das `f32`-Skalarprodukt. `true`, wenn die Schwelle erreicht ist.
    pub(super) fn consider(
        &self,
        corpus: &Corpus,
        found: &mut Found,
        source: usize,
        partner: usize,
        rough: f32,
    ) -> bool {
        let rough = f64::from(rough);
        let max = found.best.max();
        // Bei identischen Seiten kann eine größere Adresse nichts mehr gewinnen; spart den genauen Wert je Paar.
        let settled = max >= 1.0
            && found
                .best
                .winner()
                .is_some_and(|(winner, _)| winner < partner);
        let may_win = !settled && rough >= max - self.margin;
        let near = (rough - self.value).abs() <= self.margin;
        let score = (may_win || near).then(|| corpus.cosine(source, partner));
        if let (true, Some(score)) = (may_win, score) {
            #[allow(clippy::cast_possible_truncation)]
            found.best.insert(score, partner as u32);
        }
        let hit = match (near, score) {
            (true, Some(score)) => self.reached(score),
            _ => rough > self.value,
        };
        found.similar += u32::from(hit);
        hit
    }
}

/// Verteilt `tasks` Aufgaben auf `threads` Threads; jeder Thread führt seinen eigenen Zustand. Der Fortschritt läuft von
/// `progress.0` bis `progress.1`.
pub(super) fn parallel<S: Send>(
    tasks: usize,
    threads: usize,
    cancel: &CancelToken,
    progress: (f32, f32),
    init: impl Fn() -> S + Sync,
    work: impl Fn(usize, &mut S) + Sync,
) -> Result<Vec<S>, SemanticError> {
    cancel.checkpoint()?;
    let next = AtomicUsize::new(0);
    let done = Mutex::new(0_usize);
    let states = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.clamp(1, tasks.max(1)))
            .map(|_| {
                scope.spawn(|| {
                    let mut state = init();
                    loop {
                        let task = next.fetch_add(1, Ordering::Relaxed);
                        if task >= tasks || cancel.checkpoint().is_err() {
                            return state;
                        }
                        work(task, &mut state);
                        let mut done = done.lock().unwrap_or_else(|e| e.into_inner());
                        *done += 1;
                        #[allow(clippy::cast_precision_loss)]
                        let share = *done as f32 / tasks as f32;
                        cancel.set_progress(progress.0 + (progress.1 - progress.0) * share);
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    cancel.checkpoint()?;
    Ok(states)
}

/// Alle Paare, je Paar genau ein Skalarprodukt für beide Richtungen.
pub(super) fn exact(
    corpus: &Corpus,
    threshold: Threshold,
    threads: usize,
    cancel: &CancelToken,
    progress: (f32, f32),
) -> Result<Vec<Similar>, SemanticError> {
    let n = corpus.len();
    let blocks = n.div_ceil(TILE);
    let tiles: Vec<(usize, usize)> = (0..blocks)
        .flat_map(|a| (a..blocks).map(move |b| (a, b)))
        .collect();
    let states = parallel(
        tiles.len(),
        threads,
        cancel,
        progress,
        || vec![Found::default(); n],
        |task, found| {
            let (block_a, block_b) = tiles[task];
            for a in block_a * TILE..((block_a + 1) * TILE).min(n) {
                let vector = corpus.vector(a);
                for b in (block_b * TILE).max(a + 1)..((block_b + 1) * TILE).min(n) {
                    let (forward, backward) = (corpus.allows(a, b), corpus.allows(b, a));
                    if !forward && !backward {
                        continue;
                    }
                    let rough = dot32(vector, corpus.vector(b));
                    if forward {
                        threshold.consider(corpus, &mut found[a], a, b, rough);
                    }
                    if backward {
                        threshold.consider(corpus, &mut found[b], b, a, rough);
                    }
                }
            }
        },
    )?;
    let mut states = states.into_iter();
    let mut total = states.next().unwrap_or_default();
    for state in states {
        for (sum, part) in total.iter_mut().zip(&state) {
            sum.best.merge(&part.best);
            sum.similar += part.similar;
        }
    }
    Ok(total.iter().map(Similar::from).collect())
}

/// Alle Partner von `source` ab der Schwelle, absteigend nach Wert, bei Gleichstand nach Adresse (INTEG-183). Betrachtet dieselben
/// Kandidaten wie die Zählung; die Zeilenzahl entspricht deshalb immer `No. Semantically Similar`.
pub(super) fn partners(
    corpus: &Corpus,
    index: Option<&Index>,
    threshold: Threshold,
    source: usize,
) -> Vec<(usize, f64)> {
    let mut hits = Vec::new();
    match index {
        Some(index) => {
            index.search(corpus, threshold, &[source], |_, partner| {
                hits.push(partner);
            });
        }
        None => {
            let mut found = Found::default();
            for partner in 0..corpus.len() {
                if corpus.allows(source, partner) {
                    let rough = dot32(corpus.vector(source), corpus.vector(partner));
                    if threshold.consider(corpus, &mut found, source, partner, rough) {
                        hits.push(partner);
                    }
                }
            }
        }
    }
    let mut rows: Vec<_> = hits
        .into_iter()
        .map(|p| (p, corpus.cosine(source, p)))
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-181
    #[test]
    fn best_is_independent_of_order_even_where_near_ties_chain() {
        // a ≈ b und b ≈ c, aber a und c liegen weiter als die Toleranz auseinander.
        let step = SCORE_TOLERANCE * 0.75;
        let entries = [
            (0.9, 0),
            (0.9 + step, 1),
            (0.9 + 2.0 * step, 2),
            (0.9 + 2.0 * step, 3),
        ];
        let orders = [
            [0, 1, 2, 3],
            [3, 2, 1, 0],
            [2, 0, 3, 1],
            [1, 3, 0, 2],
            [0, 3, 2, 1],
            [3, 0, 1, 2],
        ];
        for order in orders {
            let mut best = Best::default();
            for i in order {
                let (score, partner) = entries[i];
                best.insert(score, partner);
            }
            assert_eq!(best.winner(), Some((1, 0.9 + step)), "{order:?}");
            // Aufteilung auf zwei Threads
            let (mut left, mut right) = (Best::default(), Best::default());
            for (k, i) in order.into_iter().enumerate() {
                let (score, partner) = entries[i];
                if k < 2 { &mut left } else { &mut right }.insert(score, partner);
            }
            right.merge(&left);
            assert_eq!(right.winner(), Some((1, 0.9 + step)), "{order:?}");
        }
    }
}
