//! Gemeinsames beider Projektionen: Einheitsvektoren, nächste Nachbarn und die Startanordnung.
use os_model::CancelToken;
use rayon::prelude::*;

use super::rng::Rng;
use super::{Progress, SemanticError};
use crate::semantic::vectors::dot32;

/// Normalisierte Vektoren hintereinander.
#[derive(Debug)]
pub(super) struct Units {
    pub(super) dimensions: usize,
    pub(super) data: Vec<f32>,
}

impl Units {
    pub(super) fn len(&self) -> usize {
        self.data.len() / self.dimensions.max(1)
    }
    pub(super) fn row(&self, i: usize) -> &[f32] {
        &self.data[i * self.dimensions..][..self.dimensions]
    }
}

/// Je Punkt die `k` nächsten anderen Punkte nach Kosinus-Abstand, aufsteigend, bei Gleichstand nach Nummer.
#[derive(Debug)]
pub(super) struct Neighbors {
    pub(super) k: usize,
    ids: Vec<u32>,
    distances: Vec<f32>,
}

impl Neighbors {
    pub(super) fn of(&self, i: usize) -> (&[u32], &[f32]) {
        let range = i * self.k..(i + 1) * self.k;
        (&self.ids[range.clone()], &self.distances[range])
    }
}

/// Kantenlänge der Kacheln: Zwei Kanten bleiben im L2-Cache.
const TILE: usize = 128;

/// Rechnet jedes Paar. Das bleibt auch bei der größten Stichprobe (50.000) im Bereich von Sekunden und kennt keine Fehltreffer.
pub(super) fn neighbors(
    units: &Units,
    k: usize,
    cancel: &CancelToken,
    progress: &Progress<'_>,
) -> Result<Neighbors, SemanticError> {
    let n = units.len();
    let k = k.min(n.saturating_sub(1));
    let mut out = Neighbors {
        k,
        ids: vec![0; n * k],
        distances: vec![f32::INFINITY; n * k],
    };
    if k == 0 {
        return Ok(out);
    }
    let tiles = progress.steps(n.div_ceil(TILE));
    out.ids
        .par_chunks_mut(TILE * k)
        .zip(out.distances.par_chunks_mut(TILE * k))
        .enumerate()
        .try_for_each(|(tile, (ids, distances))| {
            cancel.checkpoint()?;
            for start in (0..n).step_by(TILE) {
                for (offset, (ids, distances)) in ids
                    .chunks_exact_mut(k)
                    .zip(distances.chunks_exact_mut(k))
                    .enumerate()
                {
                    let source = tile * TILE + offset;
                    let vector = units.row(source);
                    for target in start..(start + TILE).min(n) {
                        if target == source {
                            continue;
                        }
                        let distance = (1.0 - dot32(vector, units.row(target))).max(0.0);
                        // Ziele kommen aufsteigend: Bei Gleichstand bleibt die kleinere Nummer vorn.
                        if distance < distances[k - 1] {
                            let at = distances.partition_point(|d| *d <= distance);
                            distances.copy_within(at..k - 1, at + 1);
                            ids.copy_within(at..k - 1, at + 1);
                            distances[at] = distance;
                            ids[at] = u32::try_from(target).unwrap_or(u32::MAX);
                        }
                    }
                }
            }
            tiles.done();
            Ok::<_, SemanticError>(())
        })?;
    Ok(out)
}

/// Zeilen je Teilsumme. Feste Blöcke, in fester Reihenfolge addiert: Die Rundung hängt nicht von der Threadzahl ab.
const BLOCK: usize = 512;

/// Startanordnung: Lage auf den beiden Hauptachsen der Vektoren, größter Betrag `extent`, dazu ein kleiner Zufallsversatz, damit
/// gleiche Vektoren nicht aufeinanderliegen.
pub(super) fn principal_axes(
    units: &Units,
    extent: f64,
    rng: &mut Rng,
    cancel: &CancelToken,
) -> Result<Vec<[f64; 2]>, SemanticError> {
    const ROUNDS: usize = 24;
    let (n, d) = (units.len(), units.dimensions);
    let sum = |weight: &(dyn Fn(usize) -> f64 + Sync)| -> Vec<f64> {
        let blocks: Vec<Vec<f64>> = (0..n.div_ceil(BLOCK))
            .into_par_iter()
            .map(|b| {
                let mut out = vec![0.0; d];
                for i in b * BLOCK..((b + 1) * BLOCK).min(n) {
                    let w = weight(i);
                    for (o, x) in out.iter_mut().zip(units.row(i)) {
                        *o += w * f64::from(*x);
                    }
                }
                out
            })
            .collect();
        let mut out = vec![0.0; d];
        for block in blocks {
            for (o, x) in out.iter_mut().zip(block) {
                *o += x;
            }
        }
        out
    };
    let mean: Vec<f64> = sum(&|_| 1.0).into_iter().map(|x| x / n as f64).collect();
    let project = |axis: &[f64]| -> Vec<f64> {
        let shift: f64 = mean.iter().zip(axis).map(|(m, a)| m * a).sum();
        (0..n)
            .into_par_iter()
            .map(|i| {
                let v: f64 = units
                    .row(i)
                    .iter()
                    .zip(axis)
                    .map(|(x, a)| f64::from(*x) * a)
                    .sum();
                v - shift
            })
            .collect()
    };
    let mut axes: Vec<Vec<f64>> = Vec::new();
    let mut lengths = Vec::new();
    for _ in 0..2 {
        let mut axis: Vec<f64> = (0..d).map(|_| rng.signed()).collect();
        for _ in 0..ROUNDS {
            cancel.checkpoint()?;
            let scores = project(&axis);
            let total: f64 = scores.iter().sum();
            axis = sum(&|i| scores[i]);
            for (a, m) in axis.iter_mut().zip(&mean) {
                *a -= m * total;
            }
            for earlier in &axes {
                let part: f64 = axis.iter().zip(earlier).map(|(a, b)| a * b).sum();
                for (a, b) in axis.iter_mut().zip(earlier) {
                    *a -= part * b;
                }
            }
            let norm = axis.iter().map(|a| a * a).sum::<f64>().sqrt();
            // Weniger als zwei Richtungen: Die Achse bleibt leer, den Rest übernimmt der Versatz.
            let scale = if norm > 1e-9 { 1.0 / norm } else { 0.0 };
            axis.iter_mut().for_each(|a| *a *= scale);
        }
        lengths.push(project(&axis));
        axes.push(axis);
    }
    let max = lengths
        .iter()
        .flatten()
        .fold(0.0_f64, |m, x| m.max(x.abs()));
    let scale = if max > 0.0 { extent / max } else { 0.0 };
    Ok((0..n)
        .map(|i| [0, 1].map(|axis| lengths[axis][i] * scale + rng.signed() * extent * 1e-3))
        .collect())
}
