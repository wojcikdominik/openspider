//! t-SNE in zwei Dimensionen mit Barnes-Hut-Näherung (INTEG-186, INTEG-189; van der Maaten 2014).
use os_model::CancelToken;
use rayon::prelude::*;

use super::layout::Neighbors;
use super::{Progress, SemanticError};

const ROUNDS: usize = 1_000;
/// Runden mit verstärkter Anziehung und geringem Schwung am Anfang.
const EARLY: usize = 250;
const EXAGGERATION: f64 = 12.0;
/// Öffnungswinkel: Eine Zelle zählt als ein Punkt, wenn sie höchstens so breit ist wie dieser Teil ihres Abstands.
const THETA: f64 = 0.5;

/// Nachbarn je Punkt: das Dreifache der Perplexität.
pub(super) fn neighbor_count(perplexity: f64) -> usize {
    (3.0 * perplexity).ceil() as usize
}

/// Wahrscheinlichkeiten der Nachbarn eines Punkts mit der gewünschten Perplexität.
fn conditional(distances: &[f32], perplexity: f64) -> Vec<f64> {
    let target = perplexity.min(distances.len() as f64).ln();
    // Abstände relativ zum nächsten: Sonst wird die Summe bei großem `beta` null.
    let nearest = distances.first().map_or(0.0, |d| f64::from(*d));
    let d: Vec<f64> = distances.iter().map(|x| f64::from(*x) - nearest).collect();
    let mean = d.iter().sum::<f64>() / d.len().max(1) as f64;
    let (mut low, mut high) = (0.0, f64::INFINITY);
    let mut beta = if mean > 0.0 { 1.0 / mean } else { 1.0 };
    let mut p = Vec::new();
    for _ in 0..100 {
        p = d.iter().map(|x| (-x * beta).exp()).collect();
        let sum: f64 = p.iter().sum();
        let entropy = sum.ln() + beta * d.iter().zip(&p).map(|(x, p)| x * p).sum::<f64>() / sum;
        p.iter_mut().for_each(|p| *p /= sum);
        let miss = entropy - target;
        if miss.abs() < 1e-5 {
            break;
        }
        if miss > 0.0 {
            low = beta;
            beta = if high.is_finite() {
                f64::midpoint(low, high)
            } else {
                beta * 2.0
            };
        } else {
            high = beta;
            beta = f64::midpoint(low, high);
        }
    }
    p
}

/// Symmetrische Anziehung, je Punkt die Liste `(Nachbar, Gewicht)`; alle Gewichte zusammen ergeben 1.
fn affinities(neighbors: &Neighbors, n: usize, perplexity: f64) -> (Vec<usize>, Vec<(u32, f64)>) {
    let rows: Vec<Vec<f64>> = (0..n)
        .into_par_iter()
        .map(|i| conditional(neighbors.of(i).1, perplexity))
        .collect();
    let mut entries: Vec<(u32, u32, f64)> = Vec::with_capacity(n * neighbors.k * 2);
    for (i, row) in rows.iter().enumerate() {
        let from = u32::try_from(i).unwrap_or(u32::MAX);
        for (j, p) in neighbors.of(i).0.iter().zip(row) {
            let p = p / (2.0 * n as f64);
            entries.push((from, *j, p));
            entries.push((*j, from, p));
        }
    }
    entries.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
    let mut starts = vec![0; n + 1];
    let mut out: Vec<(u32, f64)> = Vec::with_capacity(entries.len());
    let mut last = None;
    for (i, j, p) in entries {
        if last == Some((i, j)) {
            if let Some(e) = out.last_mut() {
                e.1 += p;
            }
            continue;
        }
        last = Some((i, j));
        out.push((j, p));
        starts[i as usize + 1] = out.len();
    }
    for i in 0..n {
        starts[i + 1] = starts[i + 1].max(starts[i]);
    }
    (starts, out)
}

const NONE: u32 = u32::MAX;

/// Viertelbaum über die Punkte einer Runde.
#[derive(Debug, Clone, Copy)]
struct Cell {
    /// Summe der Punkte, nach dem Aufbau ihr Schwerpunkt.
    mass: [f64; 2],
    count: f64,
    children: [u32; 4],
    leaf: bool,
}

const EMPTY: Cell = Cell {
    mass: [0.0; 2],
    count: 0.0,
    children: [NONE; 4],
    leaf: true,
};

struct Tree {
    cells: Vec<Cell>,
    width: f64,
}

/// Tiefer teilt der Baum nicht; Punkte darunter liegen praktisch aufeinander und zählen gemeinsam.
const MAX_DEPTH: u32 = 40;

impl Tree {
    fn build(y: &[[f64; 2]], cells: Vec<Cell>) -> Self {
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in y {
            for axis in 0..2 {
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
        }
        let width = (max[0] - min[0]).max(max[1] - min[1]).max(1e-9) * (1.0 + 1e-9);
        let mut tree = Self { cells, width };
        tree.cells.clear();
        tree.cells.push(EMPTY);
        for p in y {
            tree.insert(*p, min);
        }
        for c in &mut tree.cells {
            c.mass = c.mass.map(|m| m / c.count);
        }
        tree
    }

    fn insert(&mut self, p: [f64; 2], min: [f64; 2]) {
        let (mut at, mut origin, mut half) = (0, min, self.width / 2.0);
        for depth in 0.. {
            let cell = self.cells[at];
            if cell.leaf && cell.count > 0.0 && depth < MAX_DEPTH {
                // Das Blatt hat genau einen Punkt: Er zieht in sein Viertel um.
                let child = self.child(at, cell.mass, origin, half);
                self.cells[child].mass = cell.mass;
                self.cells[child].count = 1.0;
                self.cells[at].leaf = false;
            }
            let c = &mut self.cells[at];
            c.mass = [c.mass[0] + p[0], c.mass[1] + p[1]];
            c.count += 1.0;
            if c.leaf {
                return;
            }
            at = self.child(at, p, origin, half);
            for axis in 0..2 {
                if p[axis] >= origin[axis] + half {
                    origin[axis] += half;
                }
            }
            half /= 2.0;
        }
    }

    /// Das Viertel von `p`, bei Bedarf neu angelegt.
    fn child(&mut self, at: usize, p: [f64; 2], origin: [f64; 2], half: f64) -> usize {
        let quarter =
            usize::from(p[0] >= origin[0] + half) + 2 * usize::from(p[1] >= origin[1] + half);
        if self.cells[at].children[quarter] == NONE {
            self.cells[at].children[quarter] = u32::try_from(self.cells.len()).unwrap_or(NONE);
            self.cells.push(EMPTY);
        }
        self.cells[at].children[quarter] as usize
    }

    /// Abstoßung auf `p` (noch ohne Normierung) und der Beitrag zur Normierung, beides ohne `p` selbst.
    fn repulsion(&self, p: [f64; 2]) -> ([f64; 2], f64) {
        let (mut force, mut total) = ([0.0; 2], -1.0);
        let mut stack = [(0_u32, 0.0_f64); 4 * MAX_DEPTH as usize];
        stack[0] = (0, self.width);
        let mut open = 1;
        while open > 0 {
            open -= 1;
            let (at, width) = stack[open];
            let cell = &self.cells[at as usize];
            let delta = [p[0] - cell.mass[0], p[1] - cell.mass[1]];
            let d2 = delta[0] * delta[0] + delta[1] * delta[1];
            if cell.leaf || width * width < THETA * THETA * d2 {
                let q = 1.0 / (1.0 + d2);
                total += cell.count * q;
                let push = cell.count * q * q;
                force = [force[0] + push * delta[0], force[1] + push * delta[1]];
                continue;
            }
            for child in cell.children {
                if child != NONE {
                    stack[open] = (child, width / 2.0);
                    open += 1;
                }
            }
        }
        (force, total)
    }
}

pub(super) fn project(
    neighbors: &Neighbors,
    perplexity: f64,
    start: &[[f64; 2]],
    cancel: &CancelToken,
    progress: &Progress<'_>,
) -> Result<Vec<[f64; 2]>, SemanticError> {
    let n = start.len();
    let (starts, near) = affinities(neighbors, n, perplexity);
    let rate = (n as f64 / EXAGGERATION / 4.0).max(50.0);
    let mut y = start.to_vec();
    let mut speed = vec![[0.0_f64; 2]; n];
    let mut gain = vec![[1.0_f64; 2]; n];
    let mut cells = Vec::new();
    let rounds = progress.steps(ROUNDS);
    for round in 0..ROUNDS {
        cancel.checkpoint()?;
        let (boost, momentum) = if round < EARLY {
            (EXAGGERATION, 0.5)
        } else {
            (1.0, 0.8)
        };
        let tree = Tree::build(&y, std::mem::take(&mut cells));
        let pushes: Vec<([f64; 2], f64)> = y
            .par_iter()
            .with_min_len(256)
            .map(|p| tree.repulsion(*p))
            .collect();
        // Der Reihe nach addiert, damit die Rundung nicht von der Threadzahl abhängt.
        let norm = pushes
            .iter()
            .map(|(_, q)| q)
            .sum::<f64>()
            .max(f64::MIN_POSITIVE);
        let positions = &y;
        let gradients: Vec<[f64; 2]> = (0..n)
            .into_par_iter()
            .with_min_len(256)
            .map(|i| {
                let mut pull = [0.0; 2];
                for (j, p) in &near[starts[i]..starts[i + 1]] {
                    let other = positions[*j as usize];
                    let delta = [positions[i][0] - other[0], positions[i][1] - other[1]];
                    let w = boost * p / (1.0 + delta[0] * delta[0] + delta[1] * delta[1]);
                    pull = [pull[0] + w * delta[0], pull[1] + w * delta[1]];
                }
                let push = pushes[i].0;
                [0, 1].map(|axis| 4.0 * (pull[axis] - push[axis] / norm))
            })
            .collect();
        for i in 0..n {
            for axis in 0..2 {
                let g = gradients[i][axis];
                let turned = (g > 0.0) != (speed[i][axis] > 0.0);
                gain[i][axis] = if turned {
                    gain[i][axis] + 0.2
                } else {
                    (gain[i][axis] * 0.8).max(0.01)
                };
                speed[i][axis] = momentum * speed[i][axis] - rate * gain[i][axis] * g;
                y[i][axis] += speed[i][axis];
            }
        }
        let mean = y
            .iter()
            .fold([0.0; 2], |m, p| [m[0] + p[0], m[1] + p[1]])
            .map(|m| m / n as f64);
        for p in &mut y {
            *p = [p[0] - mean[0], p[1] - mean[1]];
        }
        cells = tree.cells;
        rounds.done();
    }
    Ok(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-189
    #[test]
    fn neighbours_get_the_requested_perplexity() {
        let distances: Vec<f32> = (1..=90).map(|i| i as f32 / 100.0).collect();
        let p = conditional(&distances, 30.0);
        let entropy: f64 = -p.iter().map(|p| p * p.ln()).sum::<f64>();
        assert!((entropy.exp() - 30.0).abs() < 0.01, "{}", entropy.exp());
        // Gleiche Abstände haben keine passende Breite; es bleibt die Gleichverteilung.
        assert!(conditional(&[0.2; 9], 3.0)
            .iter()
            .all(|p| (p - 1.0 / 9.0).abs() < 1e-9));
    }

    // spec: INTEG-186
    #[test]
    fn the_tree_approximates_the_exact_repulsion() {
        let mut rng = super::super::rng::Rng::new(1, 1);
        let mut y: Vec<[f64; 2]> = (0..400)
            .map(|_| [rng.signed() * 9.0, rng.signed()])
            .collect();
        // Aufeinanderliegende Punkte teilt der Baum nicht endlos.
        y.extend([[0.25, 0.25]; 5]);
        let tree = Tree::build(&y, Vec::new());
        let (mut exact, mut near) = (0.0, 0.0);
        for p in &y {
            near += tree.repulsion(*p).1;
            for q in &y {
                exact += 1.0 / (1.0 + (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2));
            }
            exact -= 1.0;
        }
        assert!((near / exact - 1.0).abs() < 0.01, "{near} statt {exact}");
    }
}
