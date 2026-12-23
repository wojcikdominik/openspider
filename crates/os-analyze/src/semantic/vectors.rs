//! Vergleichsmenge im Speicher und die Skalarprodukte darauf.
use super::rules::PairFilter;

/// Vektoren der Vergleichsmenge. Position `i` folgt der aufsteigenden `Address` (Bytevergleich): Eine kleinere Position ist
/// zugleich die lexikografisch kleinere Adresse, unabhängig von URL-Kennungen und Lesereihenfolge.
#[derive(Debug)]
pub(super) struct Corpus {
    dimensions: usize,
    /// L2-normalisierte Vektoren hintereinander in Lesereihenfolge.
    data: Vec<f32>,
    /// Position → Zeile in `data`.
    slots: Vec<u32>,
    /// Kehrwert der verbliebenen Länge nach der Rundung auf `f32`, je Position.
    inverse_norms: Vec<f64>,
    /// Gleiche Nummer = dieselbe Seite (nur anderes Fragment); leer, wenn alle verschieden sind.
    pages: Vec<u32>,
    pub(super) filter: PairFilter,
}

impl Corpus {
    pub(super) fn new(
        dimensions: usize,
        mut data: Vec<f32>,
        slots: Vec<u32>,
        pages: Vec<u32>,
        filter: PairFilter,
    ) -> Self {
        for vector in data.chunks_exact_mut(dimensions.max(1)) {
            normalize(vector);
        }
        let mut corpus = Self {
            dimensions,
            data,
            slots,
            inverse_norms: Vec::new(),
            pages,
            filter,
        };
        corpus.inverse_norms = (0..corpus.len())
            .map(|i| {
                let v = corpus.vector(i);
                1.0 / dot_exact(v, v).sqrt()
            })
            .collect();
        corpus
    }
    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }
    pub(super) fn dimensions(&self) -> usize {
        self.dimensions
    }
    pub(super) fn vector(&self, i: usize) -> &[f32] {
        let start = self.slots[i] as usize * self.dimensions;
        &self.data[start..start + self.dimensions]
    }
    pub(super) fn inverse_norm(&self, i: usize) -> f64 {
        self.inverse_norms[i]
    }
    /// Kosinus-Ähnlichkeit in `f64`. Werte, die sich nur durch Rechenrundung von 1 unterscheiden, sind genau 1.
    pub(super) fn cosine(&self, a: usize, b: usize) -> f64 {
        let score = dot_exact(self.vector(a), self.vector(b))
            * (self.inverse_norms[a] * self.inverse_norms[b]);
        if score > 1.0 - 1e-12 {
            1.0
        } else {
            score.max(-1.0)
        }
    }
    /// Darf `target` als Partner von `source` zählen (nicht dieselbe URL, INTEG-184)?
    pub(super) fn allows(&self, source: usize, target: usize) -> bool {
        source != target
            && (self.pages.is_empty() || self.pages[source] != self.pages[target])
            && self.filter.allows(source, target)
    }
    /// Enthält die Menge Adressen, die sich nur im Fragment unterscheiden?
    pub(super) fn has_page_variants(&self) -> bool {
        !self.pages.is_empty()
    }
    /// Nummer der Seite; nur sinnvoll mit [`Corpus::has_page_variants`].
    pub(super) fn page(&self, i: usize) -> usize {
        self.pages[i] as usize
    }
    /// Obere Schranke für den Fehler von [`dot32`] gegenüber [`Corpus::cosine`].
    pub(super) fn dot32_error(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let additions = (self.dimensions / LANES + 2 * LANES) as f32;
        additions * f32::EPSILON
    }
}

/// Länge in `f64`, vorab durch den größten Betrag geteilt: auch sehr kleine und sehr große `f32`-Werte bleiben genau.
pub(super) fn normalize(vector: &mut [f32]) {
    let max = vector.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    if max == 0.0 {
        return;
    }
    let scale = f64::from(max);
    let norm = vector
        .iter()
        .map(|x| (f64::from(*x) / scale).powi(2))
        .sum::<f64>()
        .sqrt();
    for x in vector {
        #[allow(clippy::cast_possible_truncation)]
        let value = (f64::from(*x) / scale / norm) as f32;
        *x = value;
    }
}

const LANES: usize = 32;

/// Schnelles Skalarprodukt zur Vorauswahl. Feste Spurzahl, daher auf jedem Thread und in beiden Richtungen bitgleich.
pub(super) fn dot32(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0_f32; LANES];
    let ((a_blocks, a_rest), (b_blocks, b_rest)) = (a.as_chunks::<LANES>(), b.as_chunks::<LANES>());
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum();
    for (x, y) in a_blocks.iter().zip(b_blocks) {
        for ((lane, x), y) in lanes.iter_mut().zip(x).zip(y) {
            *lane += x * y;
        }
    }
    lanes.iter().sum::<f32>() + rest
}

/// Skalarprodukt zweier `f32`-Vektoren in `f64`; maßgeblich für jeden ausgegebenen Wert.
pub(super) fn dot_exact(a: &[f32], b: &[f32]) -> f64 {
    const WIDTH: usize = 8;
    let mut lanes = [0.0_f64; WIDTH];
    let ((a_blocks, a_rest), (b_blocks, b_rest)) = (a.as_chunks::<WIDTH>(), b.as_chunks::<WIDTH>());
    let rest: f64 = a_rest
        .iter()
        .zip(b_rest)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum();
    for (x, y) in a_blocks.iter().zip(b_blocks) {
        for ((lane, x), y) in lanes.iter_mut().zip(x).zip(y) {
            *lane += f64::from(*x) * f64::from(*y);
        }
    }
    lanes.iter().sum::<f64>() + rest
}

pub(super) fn dot64(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
