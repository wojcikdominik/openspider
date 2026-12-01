//! Unabhängige Abnahmetests M4-D02a (os-export): Bulk-Export „AI Decisions: All Answers“ im Langformat und Tab-Export
//! „AI Decisions“ (08 AI-039, AI-036, AI-031, AI-020, 08 Konventionen „Wahrscheinlichkeiten … im Export ungerundet
//! (mindestens 4 Nachkommastellen)“, „Leerwerte“).
//!
//! Erwartungen ausschließlich aus der Spec; der Code wurde nur gelesen, um den Exportnamen und die Einstiegspunkte
//! (`export_bulk`, `export_tab`) zu finden. Fixture: `tests/fixtures/ai/d02a-acceptance/`.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d02a-acceptance/states.rs"]
mod states;

use std::collections::BTreeMap;

use os_analyze::views::{ColumnSelection, ViewQuery};
use os_export::{export_bulk, export_tab, Format};
use os_model::CrawlConfig;
use states::*;

/// Exportname nach 08 AI-039 („AI Decisions: All Answers“; Leerraum um `:` zählt nach OUT-192 nicht).
const LONG: &str = "AI Decisions: All Answers";
const HEADER: [&str; 11] = [
    "Address",
    "Question ID",
    "Question Version",
    "Type",
    "Value",
    "Probability",
    "Score",
    "Confidence",
    "Source",
    "Model",
    "Status",
];

fn csv_records(text: &str) -> Vec<Vec<String>> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes())
        .records()
        .map(|r| r.unwrap().iter().map(str::to_owned).collect())
        .collect()
}

fn long_csv(cfg: &CrawlConfig) -> (String, Vec<Vec<String>>) {
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "export.ospider", cfg.clone());
    let out = dir.path().join("out");
    let files =
        export_bulk(&f, cfg, LONG, &out, Format::Csv).unwrap_or_else(|e| panic!("{LONG}: {e:?}"));
    let path = files.last().expect("eine Datei").path.clone();
    let text = std::fs::read_to_string(path).unwrap();
    let records = csv_records(&text);
    (text, records)
}

type Row = BTreeMap<String, String>;

fn rows(records: &[Vec<String>]) -> Vec<Row> {
    let header = &records[0];
    records[1..]
        .iter()
        .map(|r| header.iter().cloned().zip(r.iter().cloned()).collect())
        .collect()
}

fn find<'a>(rows: &'a [Row], path: &str, question: &str) -> Vec<&'a Row> {
    rows.iter()
        .filter(|r| r["Address"] == address(path) && r["Question ID"] == question)
        .collect()
}

fn one<'a>(rows: &'a [Row], path: &str, question: &str) -> &'a Row {
    let v = find(rows, path, question);
    assert_eq!(
        v.len(),
        1,
        "genau eine Zeile für ({path}, {question}): {v:?}"
    );
    v[0]
}

// spec: AI-039 [M4]
// spec: AI-036 [M4]
// acceptance: independent
// Kopfzeile in der Reihenfolge aus AI-039; „Das Langformat enthält je (URL, Frage) höchstens eine Zeile. Standard:
// Zeilen = |G| × Anzahl aktiver Seitenfragen“; Paare außerhalb des Geltungsbereichs mit `Status = Skipped (scope)` und
// leeren Wertespalten; die nicht mehr aktive Frage erscheint nicht.
#[test]
fn long_format_header_and_one_row_per_pair() {
    let cfg = config();
    let (_t, records) = long_csv(&cfg);
    assert_eq!(records[0], HEADER.map(String::from).to_vec());
    let rows = rows(&records);
    let active = [PRED, CHOICE, SCORE, VER];
    assert_eq!(
        rows.len(),
        PAGES.len() * active.len(),
        "|G| × aktive Fragen"
    );
    for p in all_paths() {
        for q in active {
            let _ = one(&rows, p, q);
        }
    }
    assert!(
        rows.iter().all(|r| r["Question ID"] != GONE),
        "nicht aktive Frage"
    );
    let skipped: Vec<&Row> = rows
        .iter()
        .filter(|r| r["Status"] == "Skipped (scope)")
        .collect();
    assert_eq!(skipped.len(), OUT_OF_SCOPE.len() * active.len());
    for r in skipped {
        for c in ["Value", "Probability", "Score", "Confidence"] {
            assert_eq!(r[c], "", "Skipped (scope): {c} leer: {r:?}");
        }
    }
    for (q, t) in [
        (PRED, "predicate"),
        (CHOICE, "choice"),
        (SCORE, "score"),
        (VER, "predicate"),
    ] {
        assert_eq!(one(&rows, "/p0500", q)["Type"], t);
    }
}

// spec: AI-039 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// Zellformate: Wahrscheinlichkeiten ungerundet mit Dezimalpunkt und mindestens 4 Nachkommastellen (08 Konventionen);
// `Value` einer predicate-Frage `true`/`false` nach `true_at` (0,50 → true, 0,4999 → false); Score 1,49 bleibt 1,49.
#[test]
fn long_format_numbers_and_predicate_values() {
    let cfg = config();
    let (_t, records) = long_csv(&cfg);
    let rows = rows(&records);
    let four = |s: &str| {
        let (int, frac) = s
            .split_once('.')
            .unwrap_or_else(|| panic!("Dezimalpunkt fehlt: {s:?}"));
        assert!(
            int.chars().all(|c| c.is_ascii_digit()) && !int.is_empty(),
            "{s}"
        );
        assert!(
            frac.len() >= 4 && frac.chars().all(|c| c.is_ascii_digit()),
            "{s}"
        );
        s.parse::<f64>().unwrap()
    };
    for (path, value, p) in [
        ("/p0350", "false", 0.35),
        ("/p04999", "false", 0.4999),
        ("/p0500", "true", 0.5),
        ("/p06499", "true", 0.6499),
        ("/p0650", "true", 0.65),
        ("/p0080", "false", 0.08),
        ("/cached", "true", 0.7),
    ] {
        let r = one(&rows, path, PRED);
        assert_eq!(r["Value"], value, "{path}");
        assert!((four(&r["Probability"]) - p).abs() < 1e-12, "{path}: {r:?}");
        assert_eq!(r["Score"], "", "{path}");
    }
    assert_eq!(one(&rows, "/p0500", PRED)["Probability"], "0.5000");
    let s = one(&rows, "/", SCORE);
    assert!((four(&s["Score"]) - 1.49).abs() < 1e-12, "{s:?}");
    assert!((four(&s["Confidence"]) - 0.5).abs() < 1e-12, "{s:?}");
    let c = one(&rows, "/p0350", CHOICE);
    assert_eq!(c["Value"], "beta");
    assert!((four(&c["Confidence"]) - 0.5999).abs() < 1e-12, "{c:?}");
    assert_eq!(one(&rows, "/cached", PRED)["Source"], "self-reported");
    assert_eq!(one(&rows, "/cached", PRED)["Status"], "Success (cached)");
    assert_eq!(one(&rows, "/p0500", PRED)["Model"], MODEL);
}

// spec: AI-039 [M4]
// spec: AI-020 [M4]
// spec: AI-036 [M4]
// acceptance: independent
// Statuswerte erscheinen unverändert in `Status`; bei Status ≠ `Success`/`Success (cached)` sind alle Wertespalten leer
// (leere Zelle statt `null`, `0` oder `false`).
#[test]
fn long_format_statuses_and_empty_cells() {
    let cfg = config();
    let (text, records) = long_csv(&cfg);
    let rows = rows(&records);
    for p in all_paths() {
        let r = one(&rows, p, PRED);
        assert_eq!(r["Status"], pred_status(p), "{p}");
        if pred_probability(p).is_none() {
            for c in ["Value", "Probability", "Score", "Confidence"] {
                assert_eq!(r[c], "", "{p} ({}): {c} leer", r["Status"]);
            }
        }
    }
    for bad in ["null", "NaN", "None"] {
        assert!(
            !records.iter().flatten().any(|cell| cell == bad),
            "Zelle „{bad}“ im Export:\n{text}"
        );
    }
}

// spec: AI-031 [M4]
// spec: AI-039 [M4]
// acceptance: independent
// Zwei Versionen einer Frage in einer Crawl-Datei: je (URL, Frage) eine Zeile; `/` (neu analysiert mit 2.0.0) →
// `Question Version = 2.0.0` mit dem Ergebnis dieser Version; `/p0350` (nur 1.0.0) → das alte Ergebnis mit
// `Question Version = 1.0.0` („ein Crawl behält die Version, mit der er analysiert wurde, bis der Nutzer neu analysiert“).
#[test]
fn long_format_with_two_versions_of_a_question() {
    let cfg = config();
    let (_t, records) = long_csv(&cfg);
    let rows = rows(&records);
    let home = one(&rows, "/", VER);
    assert_eq!(home["Question Version"], "2.0.0");
    assert_eq!(home["Value"], "false");
    assert_eq!(home["Probability"], "0.1000");
    let old = one(&rows, "/p0350", VER);
    assert_eq!(old["Question Version"], "1.0.0");
    assert_eq!(old["Value"], "true");
    assert_eq!(one(&rows, "/p0500", VER)["Question Version"], "2.0.0");
}

// spec: AI-037 [M4]
// spec: AI-039 [M4]
// acceptance: independent
// K4-72: `Value` folgt dem Schwellwert des Profils ohne neuen Lauf (dieselbe Datei, anderes Profil).
#[test]
fn long_format_follows_profile_thresholds() {
    let mut cfg = config();
    cfg.ai.thresholds.insert(
        PRED.into(),
        os_model::config::QuestionThresholds {
            true_at: Some(0.4999),
            ..Default::default()
        },
    );
    let (_t, records) = long_csv(&cfg);
    let rows = rows(&records);
    assert_eq!(one(&rows, "/p04999", PRED)["Value"], "true");
    assert_eq!(one(&rows, "/p0350", PRED)["Value"], "false");
}

// spec: AI-036 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// „`<Q> Version` (nur Export)“ bzw. AI-031 „Ausgabe: Spalte `<Q> Version` im Export“: Der Tab-Export „AI Decisions“ mit
// den Standardspalten (wie `--export-tabs "AI Decisions:All"`) enthält `<Q> Version` je aktiver Frage.
#[test]
fn tab_export_contains_the_version_column() {
    let cfg = config();
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "tab.ospider", cfg.clone());
    let mut q = ViewQuery::new("AI Decisions", "All");
    q.columns = ColumnSelection::Default;
    let info = export_tab(&f, &cfg, &q, &dir.path().join("out"), Format::Csv)
        .unwrap_or_else(|e| panic!("Tab-Export: {e:?}"));
    let records = csv_records(&std::fs::read_to_string(&info.path).unwrap());
    let header = &records[0];
    for name in [PRED_NAME, CHOICE_NAME, SCORE_NAME, VER_NAME] {
        assert!(
            header.iter().any(|h| h == &format!("{name} Version")),
            "{name} Version fehlt im Tab-Export: {header:?}"
        );
    }
}
