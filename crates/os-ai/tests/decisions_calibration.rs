//! Kalibrierung (08 AI-043) gegen eine von Hand gerechnete Referenz.
use os_ai::decisions::calibration::{reliability, row, suggestion, table, Example, Weights};

fn examples() -> Vec<Example> {
    include_str!("../../../tests/fixtures/ai/calibration.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            Example {
                label: cells[1] == "true",
                probability: cells[2].parse().unwrap(),
            }
        })
        .collect()
}

fn close(a: Option<f64>, b: f64) {
    assert!((a.unwrap() - b).abs() < 1e-12, "{a:?} != {b}");
}

// spec: AI-043 [M4]
#[test]
fn precision_and_recall_match_the_reference() {
    // Schwelle, richtig-positiv, falsch-positiv, falsch-negativ, aus der Fixture abgezählt.
    for (threshold, tp, fp, fne) in [
        (0.05, 5.0, 5.0, 0.0),
        (0.35, 5.0, 2.0, 0.0),
        (0.5, 4.0, 2.0, 1.0),
        (0.6, 4.0, 1.0, 1.0),
        (0.75, 3.0, 0.0, 2.0),
        (0.95, 1.0, 0.0, 4.0),
    ] {
        let r = row(&examples(), threshold, Weights::default());
        close(r.precision, tp / (tp + fp));
        close(r.recall, tp / (tp + fne));
        close(r.f1, 2.0 * tp / (2.0 * tp + fp + fne));
        close(Some(r.weighted_cost), fp + fne);
    }
    assert_eq!(table(&examples(), Weights::default()).len(), 19);
}

// spec: AI-043 [M4]
#[test]
fn the_suggestion_minimises_the_weighted_cost_and_prefers_the_middle() {
    // Kosten 2 in (0,30; 0,40], (0,55; 0,62] und (0,70; 0,80]. Näher an 0,5 als 0,40 und 0,60 liegt die Mitte 0,585.
    let middle = suggestion(&examples(), Weights::default()).unwrap();
    assert!((middle - 0.585).abs() < 1e-9, "{middle}");
    // Falsch-positiv dreifach: ohne falsch-positive ab 0,75 mit Kosten 2.
    let strict = Weights {
        false_positive: 3.0,
        false_negative: 1.0,
    };
    assert_eq!(suggestion(&examples(), strict), Some(0.75));
    // Falsch-positiv doppelt: 0,75 und 0,80 kosten 2, 0,60 kostet 3.
    let double = Weights {
        false_positive: 2.0,
        false_negative: 1.0,
    };
    assert_eq!(suggestion(&examples(), double), Some(0.75));
}

// spec: AI-043 [M4]
// Die trennende Lücke liegt zwischen zwei Tabellenschritten, einmal über und einmal unter 0,5.
#[test]
fn a_gap_between_two_table_steps_is_found() {
    for (low, high) in [(0.61, 0.64), (0.36, 0.39)] {
        let list: Vec<Example> = (0..10)
            .map(|i| Example {
                label: i >= 5,
                probability: if i >= 5 { high } else { low },
            })
            .collect();
        let at = suggestion(&list, Weights::default()).unwrap();
        assert!(at > low && at <= high, "{at}");
    }
}

// spec: AI-043 [M4]
#[test]
fn fewer_than_ten_labels_give_no_suggestion() {
    assert_eq!(suggestion(&examples()[..9], Weights::default()), None);
    assert_eq!(suggestion(&[], Weights::default()), None);
}

// spec: AI-043 [M4]
#[test]
fn reliability_has_ten_classes() {
    let classes = reliability(&examples());
    assert_eq!(classes.len(), 10);
    assert_eq!(classes.iter().map(|c| c.count).sum::<usize>(), 10);
    assert_eq!(classes[9].count, 2);
    close(classes[9].stated, 0.925);
    close(classes[9].observed, 1.0);
    assert_eq!(classes[2].count, 0);
    assert_eq!(classes[2].observed, None);
}
