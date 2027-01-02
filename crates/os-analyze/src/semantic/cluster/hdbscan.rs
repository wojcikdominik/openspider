//! Dichtebasierte Gruppen (HDBSCAN; Campello, Moulavi, Sander 2013) auf Punkten der Ebene (INTEG-186, Nachtrag 22.12.2026).
//!
//! Kernabstand und Mindestgröße nutzen dieselbe Zahl. Ausgewählt wird nach Stabilität; die Gesamtmenge selbst ist nie eine Gruppe.
use os_model::CancelToken;
use rayon::prelude::*;

use super::{Progress, SemanticError};

/// Kleinster unterschiedener Abstand; Punkte darunter liegen aufeinander.
const MIN_DISTANCE: f64 = 1e-9;

fn distance2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// Quadrat des Abstands zum `k`-ten Punkt, der Punkt selbst zählt mit. Sucht von der Stelle im nach `x` sortierten Feld nach außen.
fn core_distances(points: &[[f64; 2]], k: usize) -> Vec<f64> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_unstable_by(|a, b| points[*a][0].total_cmp(&points[*b][0]).then(a.cmp(b)));
    let sorted: Vec<[f64; 2]> = order.iter().map(|i| points[*i]).collect();
    let found: Vec<f64> = (0..sorted.len())
        .into_par_iter()
        .with_min_len(64)
        .map(|at| {
            let mut best = vec![f64::INFINITY; k];
            let mut look = |p: [f64; 2]| {
                if (p[0] - sorted[at][0]).powi(2) >= best[k - 1] {
                    return false;
                }
                let d = distance2(p, sorted[at]);
                if d < best[k - 1] {
                    let i = best.partition_point(|b| *b <= d);
                    best.copy_within(i..k - 1, i + 1);
                    best[i] = d;
                }
                true
            };
            let (mut left, mut right) = (Some(at), Some(at + 1));
            while left.is_some() || right.is_some() {
                left = left
                    .filter(|i| look(sorted[*i]))
                    .and_then(|i| i.checked_sub(1));
                right = right
                    .filter(|i| *i < sorted.len() && look(sorted[*i]))
                    .map(|i| i + 1);
            }
            best[k - 1]
        })
        .collect();
    let mut out = vec![0.0; points.len()];
    for (i, d) in order.into_iter().zip(found) {
        out[i] = d;
    }
    out
}

struct Link {
    a: usize,
    b: usize,
    distance: f64,
}

/// Kleinster Spannbaum über den gegenseitigen Erreichbarkeitsabstand (Prim), aufsteigend sortiert.
fn spanning_tree(
    points: &[[f64; 2]],
    core: &[f64],
    cancel: &CancelToken,
    progress: &Progress<'_>,
) -> Result<Vec<Link>, SemanticError> {
    struct Open {
        point: [f64; 2],
        core: f64,
        /// Bisher kleinster Abstand zum Baum (Quadrat) und der Punkt des Baums dazu.
        best: f64,
        from: usize,
        id: usize,
    }
    let mut open: Vec<Open> = (1..points.len())
        .map(|id| Open {
            point: points[id],
            core: core[id],
            best: f64::INFINITY,
            from: 0,
            id,
        })
        .collect();
    let mut links = Vec::with_capacity(open.len());
    let mut last = 0;
    let steps = progress.steps(open.len());
    while !open.is_empty() {
        if open.len().is_multiple_of(64) {
            cancel.checkpoint()?;
        }
        let (here, here_core) = (points[last], core[last]);
        let (mut next, mut least) = (0, f64::INFINITY);
        for (i, o) in open.iter_mut().enumerate() {
            let d = distance2(here, o.point).max(here_core).max(o.core);
            if d < o.best {
                o.best = d;
                o.from = last;
            }
            if o.best < least {
                least = o.best;
                next = i;
            }
        }
        let o = open.swap_remove(next);
        links.push(Link {
            a: o.from,
            b: o.id,
            distance: o.best.sqrt().max(MIN_DISTANCE),
        });
        last = o.id;
        steps.done();
    }
    links.sort_unstable_by(|x, y| {
        x.distance
            .total_cmp(&y.distance)
            .then((x.a.min(x.b), x.a.max(x.b)).cmp(&(y.a.min(y.b), y.a.max(y.b))))
    });
    Ok(links)
}

/// Eine Gruppe des verdichteten Baums.
struct Branch {
    parent: usize,
    /// Dichte (Kehrwert des Abstands), ab der es die Gruppe gibt.
    birth: f64,
    stability: f64,
    children: Vec<usize>,
}

/// Gruppe je Punkt ab 0, `None` = Ausreißer.
pub(super) fn cluster(
    points: &[[f64; 2]],
    min_size: usize,
    cancel: &CancelToken,
    progress: &Progress<'_>,
) -> Result<Vec<Option<u32>>, SemanticError> {
    let n = points.len();
    let min_size = min_size.max(2);
    if n < min_size {
        return Ok(vec![None; n]);
    }
    let core = core_distances(points, min_size);
    let links = spanning_tree(points, &core, cancel, progress)?;

    // Zusammenschluss der Reihe nach: Knoten `n + i` entsteht durch Verbindung `i`.
    let mut root: Vec<usize> = (0..n).collect();
    let mut node: Vec<usize> = (0..n).collect();
    let mut joins: Vec<(usize, usize, f64, usize)> = Vec::with_capacity(links.len());
    let find = |root: &mut Vec<usize>, mut i: usize| {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    };
    let size = |joins: &[(usize, usize, f64, usize)], id: usize| {
        if id < n {
            1
        } else {
            joins[id - n].3
        }
    };
    for link in links {
        let (a, b) = (find(&mut root, link.a), find(&mut root, link.b));
        let (left, right) = (node[a], node[b]);
        let total = size(&joins, left) + size(&joins, right);
        // Der größere Baum bleibt Wurzel; so bleiben die Wege kurz.
        let (keep, drop) = if size(&joins, left) >= size(&joins, right) {
            (a, b)
        } else {
            (b, a)
        };
        root[drop] = keep;
        node[keep] = n + joins.len();
        joins.push((left, right, 1.0 / link.distance, total));
    }

    // Verdichten: Eine Teilung zählt nur, wenn beide Seiten groß genug sind; sonst verliert die Gruppe Punkte.
    let mut branches = vec![Branch {
        parent: 0,
        birth: joins.last().map_or(0.0, |j| j.2),
        stability: 0.0,
        children: Vec::new(),
    }];
    let mut home = vec![0_usize; n];
    let mut stack = vec![(n + joins.len() - 1, 0_usize)];
    let mut fallen = Vec::new();
    while let Some((id, branch)) = stack.pop() {
        let (left, right, density, _) = joins[id - n];
        let sizes = [left, right].map(|c| size(&joins, c));
        let split = sizes.iter().all(|s| *s >= min_size);
        for (child, count) in [left, right].into_iter().zip(sizes) {
            if split || count < min_size {
                branches[branch].stability += (density - branches[branch].birth) * count as f64;
            }
            if split {
                branches.push(Branch {
                    parent: branch,
                    birth: density,
                    stability: 0.0,
                    children: Vec::new(),
                });
                let new = branches.len() - 1;
                branches[branch].children.push(new);
                stack.push((child, new));
            } else if count >= min_size {
                stack.push((child, branch));
            } else {
                fallen.push(child);
                while let Some(id) = fallen.pop() {
                    if id < n {
                        home[id] = branch;
                    } else {
                        fallen.extend([joins[id - n].0, joins[id - n].1]);
                    }
                }
            }
        }
    }

    // Von den kleinsten Gruppen nach oben: Eine Gruppe gewinnt, wenn sie stabiler ist als ihre Teile zusammen.
    let mut chosen = vec![false; branches.len()];
    for i in (1..branches.len()).rev() {
        let parts: f64 = branches[i]
            .children
            .iter()
            .map(|c| branches[*c].stability)
            .sum();
        if branches[i].children.is_empty() || branches[i].stability >= parts {
            chosen[i] = true;
        } else {
            branches[i].stability = parts;
        }
    }
    // Eltern stehen vor ihren Kindern: Die oberste gewählte Gruppe gilt für alle darunter.
    let mut label: Vec<Option<u32>> = vec![None; branches.len()];
    let mut count = 0;
    for i in 1..branches.len() {
        label[i] = label[branches[i].parent].or_else(|| {
            chosen[i].then(|| {
                count += 1;
                count - 1
            })
        });
    }
    Ok(home.into_iter().map(|b| label[b]).collect())
}
