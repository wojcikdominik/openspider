//! k-means auf den Einheitsvektoren in voller Dimension (INTEG-186, Nachtrag 22.12.2026): Der Kosinus-Abstand entscheidet, Zentren
//! werden je Schritt neu normalisiert. Unabhängig von Projektion und Voreinstellung.
use os_model::CancelToken;
use rayon::prelude::*;

use super::layout::Units;
use super::rng::Rng;
use super::{Progress, SemanticError, Steps};
use crate::semantic::vectors::dot32;

const ROUNDS: usize = 100;
/// Bis zu diesem Abstand gelten zwei Vektoren als gleich: der Rechenspielraum gespeicherter `f32`-Werte.
const SAME: f32 = 1e-6;
/// Punkte je Teilsumme; siehe `layout::BLOCK`.
const BLOCK: usize = 512;

fn distance(a: &[f32], b: &[f32]) -> f32 {
    let d = 1.0 - dot32(a, b);
    if d < SAME {
        0.0
    } else {
        d
    }
}

/// Startzentren nach k-means++: jeweils der beste aus einigen zufälligen Punkten, gewichtet nach ihrem Abstand. Endet früher, wenn
/// jeder Punkt auf einem Zentrum liegt; dann gibt es genau so viele Zentren wie verschiedene Vektoren.
fn seeds(
    units: &Units,
    k: usize,
    rng: &mut Rng,
    cancel: &CancelToken,
) -> Result<Vec<usize>, SemanticError> {
    let n = units.len();
    let tries = 2 + (k as f64).ln() as usize;
    let to = |center: usize| -> Vec<f32> {
        (0..n)
            .into_par_iter()
            .map(|i| distance(units.row(i), units.row(center)))
            .collect()
    };
    let mut centers = vec![rng.below(n)];
    let mut nearest = to(centers[0]);
    while centers.len() < k {
        cancel.checkpoint()?;
        let total: f64 = nearest.iter().map(|d| f64::from(*d)).sum();
        if total <= 0.0 {
            break;
        }
        let mut best: Option<(f64, usize, Vec<f32>)> = None;
        for _ in 0..tries {
            let mut left = rng.unit() * total;
            let mut pick = None;
            for (i, d) in nearest.iter().enumerate().filter(|(_, d)| **d > 0.0) {
                pick = Some(i);
                left -= f64::from(*d);
                if left < 0.0 {
                    break;
                }
            }
            let Some(pick) = pick else { break };
            let mut next = to(pick);
            for (a, b) in next.iter_mut().zip(&nearest) {
                *a = a.min(*b);
            }
            let rest = next.iter().map(|d| f64::from(*d)).sum();
            if best.as_ref().is_none_or(|(r, ..)| rest < *r) {
                best = Some((rest, pick, next));
            }
        }
        let Some((_, pick, next)) = best else { break };
        centers.push(pick);
        nearest = next;
    }
    Ok(centers)
}

/// Neustarts mit anderen Zentren; der beste zählt. Kleine Mengen bekommen mehr, weil dort ein schlechter Start eher hängen bleibt und
/// ein Lauf fast nichts kostet.
fn restarts(n: usize, k: usize) -> usize {
    (200_000 / (n * k).max(1)).clamp(1, 10)
}

/// Gruppe je Punkt (ab 0) und die Zahl der Gruppen. Sie ist kleiner als `k`, wenn es weniger verschiedene Vektoren gibt.
pub(super) fn cluster(
    units: &Units,
    k: usize,
    rng: &mut Rng,
    cancel: &CancelToken,
    progress: &Progress<'_>,
) -> Result<(Vec<u32>, usize), SemanticError> {
    let n = units.len();
    if n == 0 {
        return Ok((Vec::new(), 0));
    }
    let k = k.clamp(1, n);
    let runs = restarts(n, k);
    let steps = progress.steps(ROUNDS * runs);
    let mut best: Option<(f64, Vec<u32>, usize)> = None;
    for _ in 0..runs {
        let seeds = seeds(units, k, rng, cancel)?;
        let (groups, loss) = refine(units, &seeds, cancel, &steps)?;
        if best.as_ref().is_none_or(|(least, ..)| loss < *least) {
            best = Some((loss, groups, seeds.len()));
        }
    }
    Ok(best.map_or((Vec::new(), 0), |(_, groups, k)| (groups, k)))
}

/// Verbessert die Startzentren, bis sich keine Zuordnung mehr ändert. Liefert auch die Summe der Abstände zum eigenen Zentrum.
fn refine(
    units: &Units,
    seeds: &[usize],
    cancel: &CancelToken,
    steps: &Steps<'_>,
) -> Result<(Vec<u32>, f64), SemanticError> {
    let (n, d, k) = (units.len(), units.dimensions, seeds.len());
    let mut centers: Vec<f32> = seeds.iter().flat_map(|i| units.row(*i).to_vec()).collect();
    let mut groups = vec![u32::MAX; n];
    let mut loss = f64::INFINITY;
    for _ in 0..ROUNDS {
        cancel.checkpoint()?;
        let mut next: Vec<(u32, f32)> = (0..n)
            .into_par_iter()
            .map(|i| {
                let row = units.row(i);
                let mut best = (0, f32::NEG_INFINITY);
                for (c, center) in (0_u32..).zip(centers.chunks_exact(d)) {
                    let near = dot32(row, center);
                    if near > best.1 {
                        best = (c, near);
                    }
                }
                best
            })
            .collect();
        loss = next.iter().map(|(_, near)| 1.0 - f64::from(*near)).sum();
        // Eine leere Gruppe übernimmt den Punkt, der am schlechtesten zu seiner passt.
        let mut sizes = vec![0_usize; k];
        next.iter().for_each(|(g, _)| sizes[*g as usize] += 1);
        for empty in 0..k {
            if sizes[empty] > 0 {
                continue;
            }
            let worst = (0..n)
                .filter(|i| sizes[next[*i].0 as usize] > 1)
                .min_by(|a, b| next[*a].1.total_cmp(&next[*b].1));
            if let Some(i) = worst {
                sizes[next[i].0 as usize] -= 1;
                sizes[empty] = 1;
                next[i] = (u32::try_from(empty).unwrap_or(0), 1.0);
            }
        }
        let next: Vec<u32> = next.into_iter().map(|(g, _)| g).collect();
        steps.done();
        if next == groups {
            break;
        }
        groups = next;
        let blocks: Vec<Vec<f64>> = (0..n.div_ceil(BLOCK))
            .into_par_iter()
            .map(|b| {
                let mut sums = vec![0.0; k * d];
                for i in b * BLOCK..((b + 1) * BLOCK).min(n) {
                    let sum = &mut sums[groups[i] as usize * d..][..d];
                    for (s, x) in sum.iter_mut().zip(units.row(i)) {
                        *s += f64::from(*x);
                    }
                }
                sums
            })
            .collect();
        let mut sums = vec![0.0; k * d];
        for block in blocks {
            for (s, x) in sums.iter_mut().zip(block) {
                *s += x;
            }
        }
        for (center, sum) in centers.chunks_exact_mut(d).zip(sums.chunks_exact(d)) {
            let norm = sum.iter().map(|x| x * x).sum::<f64>().sqrt();
            // Heben sich die Vektoren auf, bleibt das frühere Zentrum.
            if norm > 1e-9 {
                for (c, s) in center.iter_mut().zip(sum) {
                    *c = (s / norm) as f32;
                }
            }
        }
    }
    Ok((groups, loss))
}
