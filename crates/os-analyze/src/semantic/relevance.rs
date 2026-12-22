//! Low Relevance Content (INTEG-182): Kosinus-Ähnlichkeit jeder URL zum Schwerpunkt der Vergleichsmenge.
use super::vectors::{dot64, Corpus};
use super::{SemanticError, SCORE_TOLERANCE};
use os_model::CancelToken;

/// Unterhalb dieser Länge heben sich die Vektoren auf; der Schwerpunkt hat dann keine Richtung.
const MIN_CENTROID_NORM: f64 = 1e-6;

/// `Semantic Relevance Score` je URL der Vergleichsmenge, in deren Reihenfolge. `None`, wenn der Schwerpunkt keine Richtung hat.
///
/// Summiert wird in der festen Reihenfolge der Adressen, damit das Ergebnis bitgleich bleibt.
pub(super) fn scores(
    corpus: &Corpus,
    cancel: &CancelToken,
) -> Result<Vec<Option<f64>>, SemanticError> {
    let mut centroid = vec![0.0_f64; corpus.dimensions()];
    for i in 0..corpus.len() {
        cancel.checkpoint()?;
        for (sum, x) in centroid.iter_mut().zip(corpus.vector(i)) {
            *sum += f64::from(*x);
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let n = corpus.len().max(1) as f64;
    for x in &mut centroid {
        *x /= n;
    }
    let norm = dot64(&centroid, &centroid).sqrt();
    let mut out = Vec::with_capacity(corpus.len());
    for i in 0..corpus.len() {
        cancel.checkpoint()?;
        out.push((norm >= MIN_CENTROID_NORM).then(|| {
            let sum: f64 = centroid
                .iter()
                .zip(corpus.vector(i))
                .map(|(c, x)| c * f64::from(*x))
                .sum();
            (sum * corpus.inverse_norm(i) / norm).clamp(-1.0, 1.0)
        }));
    }
    Ok(out)
}

/// Filter „Low Relevance Content“: Wert **unter** der Schwelle; genau gleich gilt als relevant.
pub fn is_low_relevance(score: f64, threshold: f64) -> bool {
    score < threshold - SCORE_TOLERANCE
}
