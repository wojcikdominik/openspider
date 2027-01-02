//! UMAP in zwei Dimensionen (INTEG-186, INTEG-189): unscharfer Nachbarschaftsgraph, danach Anziehung entlang der Kanten und
//! Abstoßung zufälliger Punkte (McInnes, Healy, Melville 2018). Die Kanten laufen nacheinander, damit ein Seed immer dieselbe
//! Anordnung ergibt.
use os_model::CancelToken;

use super::layout::Neighbors;
use super::rng::Rng;
use super::{Progress, SemanticError};

/// Abgestoßene Punkte je angezogenem.
const NEGATIVE: usize = 5;
/// Größter Schritt je Achse und Kraft.
const CLIP: f32 = 4.0;

/// Runden: große Mengen brauchen weniger, weil jeder Punkt ähnlich viele Kanten sieht.
fn epochs(n: usize) -> usize {
    if n <= 10_000 {
        500
    } else {
        200
    }
}

/// Kante mit Gewicht, je Richtung ein Eintrag, sortiert nach Quelle und Ziel.
struct Edge {
    from: u32,
    to: u32,
    weight: f32,
}

/// Zugehörigkeit der Nachbarn eines Punkts: Der nächste zählt voll, die übrigen fallen so ab, dass die Summe `log2(k)` ist.
fn memberships(distances: &[f32]) -> Vec<f32> {
    let target = ((distances.len() + 1) as f64).log2();
    let nearest = distances
        .iter()
        .copied()
        .find(|d| *d > 0.0)
        .map_or(0.0, f64::from);
    let over: Vec<f64> = distances
        .iter()
        .map(|d| (f64::from(*d) - nearest).max(0.0))
        .collect();
    let (mut low, mut high, mut sigma) = (0.0, f64::INFINITY, 1.0);
    for _ in 0..64 {
        let sum: f64 = over.iter().map(|d| (-d / sigma).exp()).sum();
        if (sum - target).abs() < 1e-5 {
            break;
        }
        if sum > target {
            high = sigma;
            sigma = f64::midpoint(low, high);
        } else {
            low = sigma;
            sigma = if high.is_finite() {
                f64::midpoint(low, high)
            } else {
                sigma * 2.0
            };
        }
    }
    let mean = distances.iter().map(|d| f64::from(*d)).sum::<f64>() / distances.len() as f64;
    let sigma = sigma.max(1e-3 * mean).max(1e-12);
    over.iter().map(|d| (-d / sigma).exp() as f32).collect()
}

/// Vereinigung beider Richtungen: `a + b − a·b`.
fn graph(neighbors: &Neighbors, n: usize) -> Vec<Edge> {
    let mut directed: Vec<(u32, u32, f32)> = Vec::with_capacity(n * neighbors.k * 2);
    for i in 0..n {
        let (ids, distances) = neighbors.of(i);
        let i = u32::try_from(i).unwrap_or(u32::MAX);
        for (j, w) in ids.iter().zip(memberships(distances)) {
            directed.push((i, *j, w));
            directed.push((*j, i, w));
        }
    }
    directed.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
    let mut out: Vec<Edge> = Vec::with_capacity(directed.len());
    for (from, to, w) in directed {
        match out.last_mut() {
            Some(e) if e.from == from && e.to == to => e.weight += w - e.weight * w,
            _ => out.push(Edge {
                from,
                to,
                weight: w,
            }),
        }
    }
    out
}

/// Parameter der Kurve `1 / (1 + a·d^(2b))`, die bis `min_dist` bei 1 bleiben und danach wie `exp(min_dist − d)` fallen soll
/// (kleinste Quadrate, Levenberg-Marquardt).
fn curve(min_dist: f64) -> (f64, f64) {
    let samples: Vec<(f64, f64)> = (1..300)
        .map(|i| {
            let x = 3.0 * f64::from(i) / 299.0;
            (x, (-(x - min_dist).max(0.0)).exp())
        })
        .collect();
    let error = |a: f64, b: f64| -> f64 {
        let miss = |(x, y): &(f64, f64)| (1.0 / (1.0 + a * x.powf(2.0 * b)) - y).powi(2);
        samples.iter().map(miss).sum()
    };
    let (mut a, mut b, mut damping) = (1.0_f64, 1.0_f64, 1e-3);
    let mut current = error(a, b);
    for _ in 0..200 {
        let (mut aa, mut ab, mut bb, mut ga, mut gb) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (x, y) in &samples {
            let power = x.powf(2.0 * b);
            let f = 1.0 / (1.0 + a * power);
            let (da, db) = (-f * f * power, -f * f * a * power * 2.0 * x.ln());
            let miss = f - y;
            aa += da * da;
            ab += da * db;
            bb += db * db;
            ga += da * miss;
            gb += db * miss;
        }
        let (aa, bb) = (aa * (1.0 + damping), bb * (1.0 + damping));
        let det = aa * bb - ab * ab;
        let (na, nb) = (a - (bb * ga - ab * gb) / det, b - (aa * gb - ab * ga) / det);
        let next = if na > 0.0 && nb > 0.0 {
            error(na, nb)
        } else {
            f64::INFINITY
        };
        if next < current {
            let gain = current - next;
            (a, b, current) = (na, nb, next);
            damping *= 0.3;
            if gain < 1e-14 {
                break;
            }
        } else {
            damping *= 5.0;
            if damping > 1e12 {
                break;
            }
        }
    }
    (a, b)
}

pub(super) fn project(
    neighbors: &Neighbors,
    min_dist: f64,
    start: &[[f64; 2]],
    rng: &mut Rng,
    cancel: &CancelToken,
    progress: &Progress<'_>,
) -> Result<Vec<[f64; 2]>, SemanticError> {
    let n = start.len();
    let epochs = epochs(n);
    let mut edges = graph(neighbors, n);
    let strongest = edges.iter().fold(0.0_f32, |m, e| m.max(e.weight));
    // Eine Kante kommt im Verhältnis ihres Gewichts zum größten an die Reihe; was nie an die Reihe käme, fällt weg.
    edges.retain(|e| e.weight * epochs as f32 >= strongest);
    let interval: Vec<f32> = edges.iter().map(|e| strongest / e.weight).collect();
    let mut due = interval.clone();
    let (a, b) = curve(min_dist);
    let (a, b) = (a as f32, b as f32);
    let mut y: Vec<[f32; 2]> = start.iter().map(|p| p.map(|x| x as f32)).collect();
    let rounds = progress.steps(epochs);
    for epoch in 0..epochs {
        cancel.checkpoint()?;
        let step = 1.0 - epoch as f32 / epochs as f32;
        for (e, (due, interval)) in edges.iter().zip(due.iter_mut().zip(&interval)) {
            if *due > epoch as f32 {
                continue;
            }
            *due += interval;
            let (i, j) = (e.from as usize, e.to as usize);
            let delta = [y[i][0] - y[j][0], y[i][1] - y[j][1]];
            let d2 = delta[0] * delta[0] + delta[1] * delta[1];
            if d2 > 0.0 {
                let power = d2.powf(b);
                let pull = -2.0 * a * b * (power / d2) / (1.0 + a * power);
                for axis in 0..2 {
                    let move_by = (pull * delta[axis]).clamp(-CLIP, CLIP) * step;
                    y[i][axis] += move_by;
                    y[j][axis] -= move_by;
                }
            }
            for _ in 0..NEGATIVE {
                let j = rng.below(n);
                if i == j {
                    continue;
                }
                let delta = [y[i][0] - y[j][0], y[i][1] - y[j][1]];
                let d2 = delta[0] * delta[0] + delta[1] * delta[1];
                if d2 <= 0.0 {
                    continue;
                }
                let push = 2.0 * b / ((0.001 + d2) * (1.0 + a * d2.powf(b)));
                for axis in 0..2 {
                    y[i][axis] += (push * delta[axis]).clamp(-CLIP, CLIP) * step;
                }
            }
        }
        rounds.done();
    }
    Ok(y.into_iter().map(|p| p.map(f64::from)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-189
    // Vergleichswerte der veröffentlichten Beschreibung (Spanne 1).
    #[test]
    fn the_curve_follows_min_dist() {
        for (min_dist, a, b) in [(0.0, 1.93, 0.79), (0.1, 1.577, 0.895), (0.5, 0.583, 1.334)] {
            let found = curve(min_dist);
            assert!(
                (found.0 - a).abs() < 0.02 && (found.1 - b).abs() < 0.02,
                "{min_dist}: {found:?}"
            );
        }
    }

    // spec: INTEG-186
    #[test]
    fn memberships_add_up_to_the_log_of_the_neighbourhood() {
        let w = memberships(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]);
        assert!((w.iter().sum::<f32>() - 3.0).abs() < 1e-3, "{w:?}");
        assert_eq!(w[0], 1.0);
        assert!(w.windows(2).all(|p| p[0] > p[1]));
        assert_eq!(memberships(&[0.0, 0.0]), [1.0, 1.0]);
    }
}
