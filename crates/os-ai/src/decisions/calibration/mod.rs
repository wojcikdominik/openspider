//! Kalibrierung einer Predicate-Frage mit gelabelten Beispielen (08 AI-043): Kennzahlen je Schwellwert, Vorschlag und
//! Zuverlässigkeitsklassen für `self-reported`. Reine Berechnung; Labels speichert dieses Modul nicht.

/// Unter dieser Zahl gibt es keinen Vorschlag („zu wenige Beispiele“).
pub const MIN_LABELS: usize = 10;
/// Klassen des Zuverlässigkeitsdiagramms.
pub const CLASSES: usize = 10;
/// Köpfe der Tabelle.
pub const COLUMNS: [&str; 5] = ["Threshold", "Precision", "Recall", "F1", "Weighted Cost"];

/// Ein Beispiel: richtige Antwort und Wahrscheinlichkeit für `true`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Example {
    pub label: bool,
    pub probability: f64,
}

/// Gewichtung falsch-positiv gegen falsch-negativ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights {
    pub false_positive: f64,
    pub false_negative: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            false_positive: 1.0,
            false_negative: 1.0,
        }
    }
}

/// Eine Tabellenzeile. `None`: Nenner 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub threshold: f64,
    pub precision: Option<f64>,
    pub recall: Option<f64>,
    pub f1: Option<f64>,
    pub weighted_cost: f64,
}

/// Eine Klasse des Zuverlässigkeitsdiagramms: `from <= p < from + 0,1`, die letzte einschließlich 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Class {
    pub from: f64,
    pub count: usize,
    /// Mittlere angegebene Wahrscheinlichkeit; `None` ohne Beispiel.
    pub stated: Option<f64>,
    /// Anteil der Beispiele mit Label `true`.
    pub observed: Option<f64>,
}

fn ratio(part: usize, whole: usize) -> Option<f64> {
    (whole > 0).then(|| part as f64 / whole as f64)
}

/// Kennzahlen für einen Schwellwert; `true` ab `probability >= threshold` wie `true_at` (AI-037).
pub fn row(examples: &[Example], threshold: f64, weights: Weights) -> Row {
    let count = |label: bool, positive: bool| {
        examples
            .iter()
            .filter(|e| e.label == label && (e.probability >= threshold) == positive)
            .count()
    };
    let (tp, fp, fne) = (count(true, true), count(false, true), count(true, false));
    Row {
        threshold,
        precision: ratio(tp, tp + fp),
        recall: ratio(tp, tp + fne),
        f1: ratio(2 * tp, 2 * tp + fp + fne),
        weighted_cost: fp as f64 * weights.false_positive + fne as f64 * weights.false_negative,
    }
}

/// Tabelle für die Schwellwerte 0,05 bis 0,95 in Schritten von 0,05.
pub fn table(examples: &[Example], weights: Weights) -> Vec<Row> {
    (1..20)
        .map(|step| row(examples, f64::from(step) / 20.0, weights))
        .collect()
}

/// Schwellwerte, unter denen der Vorschlag wählt, aufsteigend. Die Kosten ändern sich nur an den Wahrscheinlichkeiten der
/// Beispiele: Diese selbst und die Mitte je zweier Nachbarn (dazu 0 und 1) decken jede mögliche Aufteilung ab, auch eine
/// schmale Lücke zwischen zwei Tabellenschritten. Die Tabellenschritte bieten bei Gleichstand runde Werte nahe 0,5.
fn candidates(examples: &[Example]) -> Vec<f64> {
    let mut edges: Vec<f64> = examples.iter().map(|e| e.probability).collect();
    edges.extend([0.0, 1.0]);
    edges.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = (1..20).map(|step| f64::from(step) / 20.0).collect();
    out.extend(edges.windows(2).map(|p| (p[0] + p[1]) / 2.0));
    out.extend(examples.iter().map(|e| e.probability));
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

/// Vorgeschlagener Schwellwert: kleinste gewichtete Kosten über alle [`candidates`], bei Gleichstand näher an 0,5, dann der
/// kleinere. `None` unter [`MIN_LABELS`] Beispielen.
pub fn suggestion(examples: &[Example], weights: Weights) -> Option<f64> {
    if examples.len() < MIN_LABELS {
        return None;
    }
    // Abstand in Milliardsteln: Fließkommareste entscheiden keinen Gleichstand.
    let distance = |r: &Row| ((r.threshold - 0.5).abs() * 1e9).round() as i64;
    candidates(examples)
        .into_iter()
        .map(|threshold| row(examples, threshold, weights))
        .min_by(|a, b| {
            a.weighted_cost
                .total_cmp(&b.weighted_cost)
                .then(distance(a).cmp(&distance(b)))
        })
        .map(|r| r.threshold)
}

/// Zuverlässigkeitsdiagramm in zehn Klassen.
pub fn reliability(examples: &[Example]) -> Vec<Class> {
    let class = |p: f64| ((p * CLASSES as f64) as usize).min(CLASSES - 1);
    (0..CLASSES)
        .map(|i| {
            let members: Vec<&Example> = examples
                .iter()
                .filter(|e| class(e.probability) == i)
                .collect();
            let sum: f64 = members.iter().map(|e| e.probability).sum();
            Class {
                from: i as f64 / CLASSES as f64,
                count: members.len(),
                stated: (!members.is_empty()).then(|| sum / members.len() as f64),
                observed: ratio(members.iter().filter(|e| e.label).count(), members.len()),
            }
        })
        .collect()
}
