//! Unabhängige Abnahme M4-D04 (os-ai): Berechnung der Kalibrierung – 08 AI-043. Oberfläche, Labels und Export sind nicht
//! gebaut und nicht Gegenstand. Die Sollwerte stammen aus einer eigenen Referenzrechnung (Zählen von Treffern) und aus von
//! Hand gerechneten Fällen; `true` ab `true_at` einschließlich (AI-037).
// acceptance: independent

use os_ai::decisions::calibration::{reliability, row, suggestion, table, Example, Weights};

fn examples(list: &[(f64, bool)]) -> Vec<Example> {
    list.iter()
        .map(|(probability, label)| Example {
            label: *label,
            probability: *probability,
        })
        .collect()
}

/// Zehn Beispiele mit bekannten Wahrscheinlichkeiten; 5 × `true`.
const TEN: [(f64, bool); 10] = [
    (0.95, true),
    (0.90, true),
    (0.80, false),
    (0.70, true),
    (0.50, true),
    (0.45, false),
    (0.40, true),
    (0.30, false),
    (0.20, false),
    (0.05, false),
];

fn weights(false_positive: f64, false_negative: f64) -> Weights {
    Weights {
        false_positive,
        false_negative,
    }
}

/// Referenz: (richtig positiv, falsch positiv, falsch negativ).
fn count(list: &[(f64, bool)], at: f64) -> (f64, f64, f64) {
    let n = |f: &dyn Fn(bool, bool) -> bool| {
        list.iter().filter(|(p, l)| f(*p >= at, *l)).count() as f64
    };
    (n(&|a, l| a && l), n(&|a, l| a && !l), n(&|a, l| !a && l))
}

fn cost(list: &[(f64, bool)], at: f64, w: Weights) -> f64 {
    let (_, fp, fn_) = count(list, at);
    fp * w.false_positive + fn_ * w.false_negative
}

fn near(a: Option<f64>, b: Option<f64>, what: &str) {
    match (a, b) {
        (Some(a), Some(b)) => assert!((a - b).abs() < 1e-9, "{what}: {a} ≠ {b}"),
        _ => assert_eq!(a, b, "{what}"),
    }
}

// spec: AI-043
// acceptance: independent
// Von Hand: Bei 0,5 sind 0,95 / 0,90 / 0,80 / 0,70 / 0,50 `true` (4 richtig, 1 falsch), 0,40 fehlt →
// Präzision 4/5, Trefferquote 4/5, F1 4/5, Kosten 2 (1:1) bzw. 1·3 + 1·1 = 4 bei Gewichtung 3:1.
#[test]
fn precision_recall_f1_and_cost_at_one_half() {
    let ex = examples(&TEN);
    let r = row(&ex, 0.5, Weights::default());
    near(r.precision, Some(0.8), "Präzision");
    near(r.recall, Some(0.8), "Trefferquote");
    near(r.f1, Some(0.8), "F1");
    near(Some(r.weighted_cost), Some(2.0), "Kosten 1:1");
    let r = row(&ex, 0.5, weights(3.0, 1.0));
    near(Some(r.weighted_cost), Some(4.0), "Kosten 3:1");
}

// spec: AI-043
// acceptance: independent
// „stimmen Präzision/Trefferquote je Schwellwert mit einer Referenzberechnung überein“ – für jede Zeile der Tabelle.
#[test]
fn every_table_row_matches_the_reference() {
    let ex = examples(&TEN);
    let w = weights(1.0, 2.5);
    let rows = table(&ex, w);
    assert!(rows.len() > 1);
    assert!(rows.windows(2).all(|p| p[0].threshold < p[1].threshold));
    for r in rows {
        let (tp, fp, fn_) = count(&TEN, r.threshold);
        let what = format!("bei {}", r.threshold);
        if tp + fp > 0.0 {
            near(r.precision, Some(tp / (tp + fp)), &what);
        }
        near(r.recall, Some(tp / (tp + fn_)), &what);
        if tp > 0.0 {
            near(r.f1, Some(2.0 * tp / (2.0 * tp + fp + fn_)), &what);
        }
        near(
            Some(r.weighted_cost),
            Some(cost(&TEN, r.threshold, w)),
            &what,
        );
    }
}

// spec: AI-043
// acceptance: independent
// „Der vorgeschlagene Schwellwert minimiert die gewichteten Fehlerkosten“: Kein Schwellwert der Tabelle ist billiger. Die
// Gewichtung verschiebt den Vorschlag in die richtige Richtung.
#[test]
fn the_suggestion_minimises_the_weighted_cost() {
    let ex = examples(&TEN);
    let mut found = Vec::new();
    for w in [weights(1.0, 1.0), weights(10.0, 1.0), weights(1.0, 10.0)] {
        let s = suggestion(&ex, w).expect("10 Beispiele");
        assert!((0.0..=1.0).contains(&s), "{s}");
        for r in table(&ex, w) {
            assert!(
                cost(&TEN, s, w) <= cost(&TEN, r.threshold, w) + 1e-9,
                "Vorschlag {s} ist teurer als {}",
                r.threshold
            );
        }
        found.push(s);
    }
    // Falsch-positiv teuer → nur 0,95/0,90 `true`; falsch-negativ teuer → alle fünf `true`-Labels erfasst.
    assert!(found[1] > 0.8, "{found:?}");
    assert!(found[2] <= 0.4 && found[2] > 0.3, "{found:?}");
}

// spec: AI-043
// acceptance: independent
// Das Minimum gilt auch, wenn die Lücke zwischen den Klassen schmal ist: Nur Schwellwerte in (0,51; 0,54] trennen fehlerfrei.
#[test]
fn a_narrow_gap_between_the_classes_is_found() {
    let list: Vec<(f64, bool)> = (0..5)
        .map(|i| (0.51 - 0.01 * f64::from(i), false))
        .chain((0..5).map(|i| (0.54 + 0.01 * f64::from(i), true)))
        .collect();
    let s = suggestion(&examples(&list), Weights::default()).unwrap();
    assert_eq!(cost(&list, s, Weights::default()), 0.0, "Vorschlag {s}");
}

// spec: AI-043
// acceptance: independent
// „bei Gleichstand der Wert näher an 0,5“: Alle Schwellwerte zwischen 0,1 und 0,9 kosten 0 → 0,5. Liegt der Gleichstand
// ganz über bzw. unter 0,5, gewinnt sein Rand auf der Seite von 0,5 (höchstens ein Tabellenschritt entfernt).
#[test]
fn a_tie_goes_to_the_value_nearest_to_one_half() {
    let split = |low: f64, high: f64| -> Vec<Example> {
        let mut v = vec![(low, false); 5];
        v.extend(vec![(high, true); 5]);
        examples(&v)
    };
    let s = suggestion(&split(0.1, 0.9), Weights::default()).unwrap();
    assert!((s - 0.5).abs() < 1e-9, "{s}");
    let s = suggestion(&split(0.62, 0.93), Weights::default()).unwrap();
    assert!(s > 0.62 && s <= 0.67 + 1e-9, "{s}");
    let s = suggestion(&split(0.08, 0.37), Weights::default()).unwrap();
    assert!((0.32 - 1e-9..=0.37).contains(&s), "{s}");
}

// spec: AI-043
// acceptance: independent
// „Unter 10 Labels … keinen Vorschlag“; ab genau 10 gibt es einen.
#[test]
fn fewer_than_ten_labels_give_no_suggestion() {
    let ex = examples(&TEN);
    assert_eq!(suggestion(&[], Weights::default()), None);
    assert_eq!(suggestion(&ex[..9], Weights::default()), None);
    assert!(suggestion(&ex, Weights::default()).is_some());
}

// spec: AI-043
// acceptance: independent
// „Zuverlässigkeitsdiagramm in 10 Klassen“: je Klasse Anzahl, mittlere Angabe und tatsächlicher Anteil; 1,0 gehört zur
// letzten Klasse, jedes Beispiel zählt genau einmal.
#[test]
fn reliability_has_ten_classes_with_stated_and_observed_share() {
    let ex = examples(&[
        (0.0, false),
        (0.62, true),
        (0.64, false),
        (0.66, true),
        (0.68, true),
        (0.95, true),
        (1.0, true),
    ]);
    let classes = reliability(&ex);
    assert_eq!(classes.len(), 10);
    assert_eq!(classes.iter().map(|c| c.count).sum::<usize>(), ex.len());
    let counts: Vec<usize> = classes.iter().map(|c| c.count).collect();
    assert_eq!(counts, [1, 0, 0, 0, 0, 0, 4, 0, 0, 2]);
    near(classes[6].stated, Some(0.65), "Angabe");
    near(classes[6].observed, Some(0.75), "Anteil");
    near(classes[9].stated, Some(0.975), "letzte Klasse");
    near(classes[9].observed, Some(1.0), "letzte Klasse");
    assert_eq!((classes[1].stated, classes[1].observed), (None, None));
}
