//! Unabhängige Abnahmetests M4-D02a (os-analyze): Tab „AI Decisions“ und KI-Spalten in „Internal“ – Spalten (08 AI-036),
//! Schwellwerte und Filter (AI-037, Klärung K4-72), Refusals und Teilfehler (AI-038), Statuswerte (AI-020), Versionen
//! (AI-031), Tab ohne aktive Fragen (AI-039, Nachtrag K4-101) und Schalter „KI (Vorschau)“ aus (05 UI-004, K4-89).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` und `docs/spec/05-ui.md`; der Code wurde nur gelesen, um die
//! öffentliche Schnittstelle (`views::query_view`, `views::filter_counts`, `tabs::configured_for_file`,
//! `tabs::without_ai`) und die Antwortform in `ai_answers` zu finden. Fixture: `tests/fixtures/ai/d02a-acceptance/`.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d02a-acceptance/states.rs"]
mod states;

use std::collections::BTreeMap;

use os_analyze::defs::SortKey;
use os_analyze::views::{filter_counts, query_view, ColumnSelection, ViewQuery};
use os_model::config::QuestionThresholds;
use os_model::{CrawlConfig, Value};
use states::*;

const TAB: &str = "AI Decisions";

fn fixture(cfg: &CrawlConfig) -> (tempfile::TempDir, os_store::CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "d02a.ospider", cfg.clone());
    (dir, f)
}

struct Page {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}

impl Page {
    fn col(&self, name: &str) -> usize {
        self.columns
            .iter()
            .position(|c| c == name)
            .unwrap_or_else(|| panic!("Spalte „{name}“ fehlt: {:?}", self.columns))
    }
    fn has(&self, name: &str) -> bool {
        self.columns.iter().any(|c| c == name)
    }
    fn row(&self, path: &str) -> &Vec<Value> {
        let a = self.col("Address");
        self.rows
            .iter()
            .find(|r| text(&r[a]) == address(path))
            .unwrap_or_else(|| panic!("Zeile {path} fehlt"))
    }
    fn cell(&self, path: &str, column: &str) -> Value {
        self.row(path)[self.col(column)].clone()
    }
    fn addresses(&self) -> Vec<String> {
        let a = self.col("Address");
        let mut v: Vec<String> = self.rows.iter().map(|r| text(&r[a])).collect();
        v.sort();
        v
    }
}

fn query(
    f: &os_store::CrawlFile,
    cfg: &CrawlConfig,
    tab: &str,
    filter: &str,
    columns: ColumnSelection,
    sort: Vec<SortKey>,
) -> Page {
    let mut q = ViewQuery::new(tab, filter);
    q.columns = columns;
    q.sort = sort;
    q.limit = 500;
    let page = query_view(f, cfg, &q).unwrap_or_else(|e| panic!("{tab}/{filter}: {e:?}"));
    Page {
        columns: page.columns,
        rows: page.rows,
    }
}

fn all(f: &os_store::CrawlFile, cfg: &CrawlConfig, tab: &str) -> Page {
    query(f, cfg, tab, "All", ColumnSelection::All, Vec::new())
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Null => String::new(),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Float(f) => f.to_string(),
    }
}

fn float(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f64),
        Value::Text(s) => s.parse().ok(),
        _ => None,
    }
}

/// Wahrheitswert einer `<Q>`-Zelle (`predicate`); `None` = leer.
fn truth(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Int(0) => Some(false),
        Value::Int(1) => Some(true),
        Value::Text(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::Text(s) if s.eq_ignore_ascii_case("false") => Some(false),
        Value::Null => None,
        other => panic!("unerwarteter Wert einer predicate-Spalte: {other:?}"),
    }
}

fn filter_rows(f: &os_store::CrawlFile, cfg: &CrawlConfig, filter: &str) -> Vec<String> {
    query(f, cfg, TAB, filter, ColumnSelection::Default, Vec::new()).addresses()
}

/// Filterzähler des Tabs (rechte Übersicht, AI-037).
fn counts(f: &os_store::CrawlFile, cfg: &CrawlConfig) -> BTreeMap<String, Option<u64>> {
    filter_counts(f, cfg)
        .unwrap()
        .into_iter()
        .filter(|c| c.tab == TAB)
        .map(|c| (c.filter, c.count))
        .collect()
}

fn profile_threshold(cfg: &mut CrawlConfig, id: &str, t: QuestionThresholds) {
    cfg.ai.thresholds.insert(id.to_string(), t);
}

// ---------------------------------------------------------------------------------------------------------------
// AI-039 Grundmenge, AI-036 Spalten

// spec: AI-039 [M4]
// spec: AI-036 [M4]
// acceptance: independent
// „eine Zeile je URL der Grundmenge G … Basisspalten (`Address`, `Content Type`, `Status Code`, `Indexability`, …) und
// die Spalten aller aktiven Seitenfragen“; „URLs außerhalb des Geltungsbereichs einer Frage stehen im Tab mit
// `<Q> Status = Skipped (scope)` und leeren Wertespalten“. `Segment` ist nach AI-039 ebenfalls Basisspalte; sie wird hier
// nicht geprüft (Segmente sind im Profil der Fixture nicht eingerichtet, siehe Bericht U-4).
#[test]
fn one_row_per_url_of_g_with_base_columns_and_skipped_scope() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let page = all(&f, &cfg, TAB);
    assert_eq!(page.addresses(), addresses(&all_paths()), "Zeilen = G");
    for c in ["Address", "Content Type", "Status Code", "Indexability"] {
        assert!(page.has(c), "Basisspalte {c} fehlt: {:?}", page.columns);
    }
    for p in OUT_OF_SCOPE {
        for (name, values) in [
            (
                PRED_NAME,
                vec![PRED_NAME.to_string(), format!("{PRED_NAME} Probability")],
            ),
            (
                CHOICE_NAME,
                vec![
                    CHOICE_NAME.to_string(),
                    format!("{CHOICE_NAME} Confidence"),
                    format!("{CHOICE_NAME} Probabilities"),
                ],
            ),
            (
                SCORE_NAME,
                vec![
                    format!("{SCORE_NAME} Score"),
                    format!("{SCORE_NAME} Level"),
                    format!("{SCORE_NAME} Confidence"),
                    format!("{SCORE_NAME} Probabilities"),
                ],
            ),
        ] {
            assert_eq!(
                text(&page.cell(p, &format!("{name} Status"))),
                "Skipped (scope)",
                "{p} {name}"
            );
            for v in values {
                assert_eq!(page.cell(p, &v), Value::Null, "{p}: {v} leer");
            }
        }
    }
}

// spec: AI-036 [M4]
// spec: AI-038 [M4]
// acceptance: independent
// „Für jede aktive Frage existieren genau die Spalten ihres Typs; deaktivierte Fragen erzeugen keine leeren Spalten.“
// Tabelle AI-036: predicate `<Q>`, `<Q> Probability`; choice `<Q>`, `<Q> Confidence`, `<Q> Probabilities`; score
// `<Q> Score`, `<Q> Level`, `<Q> Confidence`, `<Q> Probabilities`; alle `<Q> Status`, `<Q> Source`, `<Q> Model`,
// `<Q> Version` (nur Export); dazu `<Q> Refusal Reason` aus AI-038. Die nicht mehr aktive Frage „D2A Gone“ hat
// gespeicherte Antworten, aber keine Spalte.
#[test]
fn exactly_the_columns_of_each_type_and_none_for_inactive_questions() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let page = all(&f, &cfg, TAB);
    let common = ["Status", "Source", "Model", "Version", "Refusal Reason"];
    let expect = |name: &str, own: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = own
            .iter()
            .map(|s| {
                if s.is_empty() {
                    name.to_string()
                } else {
                    format!("{name} {s}")
                }
            })
            .collect();
        v.extend(common.iter().map(|s| format!("{name} {s}")));
        v.sort();
        v
    };
    let of = |name: &str| -> Vec<String> {
        let mut v: Vec<String> = page
            .columns
            .iter()
            .filter(|c| c.as_str() == name || c.starts_with(&format!("{name} ")))
            .cloned()
            .collect();
        v.sort();
        v
    };
    assert_eq!(of(PRED_NAME), expect(PRED_NAME, &["", "Probability"]));
    assert_eq!(
        of(CHOICE_NAME),
        expect(CHOICE_NAME, &["", "Confidence", "Probabilities"])
    );
    assert_eq!(
        of(SCORE_NAME),
        expect(
            SCORE_NAME,
            &["Score", "Level", "Confidence", "Probabilities"]
        )
    );
    assert_eq!(of(GONE_NAME), Vec::<String>::new(), "deaktivierte Frage");
    let internal = all(&f, &cfg, "Internal");
    assert!(
        !internal.columns.iter().any(|c| c.starts_with(GONE_NAME)),
        "deaktivierte Frage im Internal-Tab: {:?}",
        internal.columns
    );
}

// spec: AI-036 [M4]
// acceptance: independent
// „`<Q> Version` (nur Export)“: In der Ansicht (sichtbare Standardspalten) steht die Spalte nicht.
#[test]
fn version_column_is_not_shown_in_the_view() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let page = query(&f, &cfg, TAB, "All", ColumnSelection::Default, Vec::new());
    for name in [PRED_NAME, CHOICE_NAME, SCORE_NAME, VER_NAME] {
        assert!(page.has(&format!("{name} Status")), "{:?}", page.columns);
        assert!(
            !page.has(&format!("{name} Version")),
            "{name} Version in der Ansicht: {:?}",
            page.columns
        );
    }
}

// spec: AI-036 [M4]
// spec: AI-020 [M4]
// spec: AI-038 [M4]
// acceptance: independent
// „Bei Status ≠ `Success`/`Success (cached)` sind alle Wertespalten leer (nicht `0`, nicht `false`).“ Die Statusspalte
// zeigt den gespeicherten Wert unverändert (nur Werte aus der Tabelle AI-020, keine erfundenen Werte); `Refusal` mit
// `<Q> Refusal Reason`.
#[test]
fn value_columns_are_empty_unless_success_and_status_is_shown_verbatim() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let page = all(&f, &cfg, TAB);
    for path in all_paths() {
        let status = pred_status(path);
        assert_eq!(
            text(&page.cell(path, &format!("{PRED_NAME} Status"))),
            status,
            "{path}"
        );
        let value = page.cell(path, PRED_NAME);
        let prob = page.cell(path, &format!("{PRED_NAME} Probability"));
        match pred_probability(path) {
            Some(p) => {
                assert_eq!(truth(&value), Some(p >= 0.5), "{path}: <Q>");
                let shown = float(&prob).unwrap_or_else(|| panic!("{path}: {prob:?}"));
                assert!((shown - p).abs() < 1e-9, "{path}: {shown} ≠ {p}");
            }
            None => {
                assert_eq!(value, Value::Null, "{path} ({status}): <Q> leer");
                assert_eq!(prob, Value::Null, "{path} ({status}): Probability leer");
            }
        }
    }
    assert_eq!(
        text(&page.cell("/refusal", &format!("{PRED_NAME} Refusal Reason"))),
        "Policy"
    );
    assert_eq!(
        text(&page.cell("/cached", &format!("{PRED_NAME} Source"))),
        "self-reported"
    );
    assert_eq!(
        text(&page.cell("/p0500", &format!("{PRED_NAME} Source"))),
        "decisions-api"
    );
    assert_eq!(
        text(&page.cell("/p0500", &format!("{PRED_NAME} Model"))),
        MODEL
    );
}

// spec: AI-036 [M4]
// acceptance: independent
// „`<Q> Probabilities` ist gültiges JSON mit Schlüsseln in der Reihenfolge der Definition“ – auch, wenn die gespeicherte
// Antwort eine andere Reihenfolge hat (Fixture: `gamma` bzw. `Great` zuerst).
#[test]
fn probabilities_json_follows_the_definition_order() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let page = all(&f, &cfg, TAB);
    let keys = |path: &str, column: &str| -> Vec<String> {
        let raw = text(&page.cell(path, column));
        let v: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|e| panic!("{column} kein JSON: {raw} ({e})"));
        assert!(!raw.contains(": ") && !raw.contains(", "), "kompakt: {raw}");
        // Reihenfolge im Text, nicht die einer Map.
        let mut keys: Vec<(usize, String)> = v
            .as_object()
            .unwrap()
            .keys()
            .map(|k| (raw.find(&format!("\"{k}\"")).unwrap(), k.clone()))
            .collect();
        keys.sort();
        keys.into_iter().map(|(_, k)| k).collect()
    };
    assert_eq!(
        keys("/", &format!("{CHOICE_NAME} Probabilities")),
        ["alpha", "beta", "gamma"]
    );
    assert_eq!(
        keys("/", &format!("{SCORE_NAME} Probabilities")),
        ["Poor", "Fair", "Good", "Great"]
    );
    let v: serde_json::Value = serde_json::from_str(&text(
        &page.cell("/", &format!("{CHOICE_NAME} Probabilities")),
    ))
    .unwrap();
    assert!((v["gamma"].as_f64().unwrap() - 0.6).abs() < 1e-9, "{v}");
}

// spec: AI-036 [M4]
// acceptance: independent
// „Numerische Spalten sortieren numerisch; `<Q>` (predicate) sortiert `false` < `true` < leer.“
#[test]
fn numeric_and_predicate_sort_order() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let asc = |c: &str| {
        query(
            &f,
            &cfg,
            TAB,
            "All",
            ColumnSelection::All,
            vec![SortKey {
                column: c.into(),
                descending: false,
            }],
        )
    };
    let page = asc(PRED_NAME);
    let col = page.col(PRED_NAME);
    let seq: Vec<Option<bool>> = page.rows.iter().map(|r| truth(&r[col])).collect();
    let rank = |v: &Option<bool>| match v {
        Some(false) => 0,
        Some(true) => 1,
        None => 2,
    };
    assert!(
        seq.windows(2).all(|w| rank(&w[0]) <= rank(&w[1])),
        "false < true < leer: {seq:?}"
    );
    let page = asc(&format!("{PRED_NAME} Probability"));
    let col = page.col(&format!("{PRED_NAME} Probability"));
    let nums: Vec<f64> = page.rows.iter().filter_map(|r| float(&r[col])).collect();
    assert_eq!(nums.len(), 8, "{nums:?}");
    assert!(
        nums.windows(2).all(|w| w[0] <= w[1]),
        "numerisch aufsteigend: {nums:?}"
    );
}

// spec: AI-036 [M4]
// acceptance: independent
// „Internal-Tab und Tab „AI Decisions“ zeigen für dieselbe URL identische Werte.“
#[test]
fn internal_and_ai_decisions_show_identical_values() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let tab = all(&f, &cfg, TAB);
    let internal = all(&f, &cfg, "Internal");
    let question_columns: Vec<&String> = tab
        .columns
        .iter()
        .filter(|c| {
            [PRED_NAME, CHOICE_NAME, SCORE_NAME, VER_NAME]
                .iter()
                .any(|n| c.as_str() == *n || c.starts_with(&format!("{n} ")))
        })
        .collect();
    assert!(question_columns.len() >= 4 * 5, "{question_columns:?}");
    for c in &question_columns {
        assert!(
            internal.has(c),
            "Spalte {c} fehlt im Internal-Tab: {:?}",
            internal.columns
        );
        for p in all_paths() {
            assert_eq!(
                tab.cell(p, c),
                internal.cell(p, c),
                "{p}, Spalte {c}: AI Decisions ≠ Internal"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-037 Schwellwerte und Filter

// spec: AI-037 [M4]
// spec: AI-020 [M4]
// spec: AI-038 [M4]
// acceptance: independent
// Standardwerte: `true_at` 0,5 („0,50 → true; 0,4999 → false“), Unsicherheitsband [0,35; 0,65) („0,35 und 0,6499 sind
// Uncertain, 0,65 nicht; Uncertain überschneidet sich mit True/False“), `low_confidence_below` 0,6, `below` 1,5 („enthält
// Score 1,49, nicht 1,5“), Score-Level-Filter mit den Labels. Übergreifend: `Errors` = `Error: …`, `Quota exceeded`,
// `Budget exceeded` (nicht `Refusal`, nicht `Skipped (…)`), `Refusals`, `Pending`, `Self-reported Probabilities`.
#[test]
fn filters_at_the_boundaries_with_default_thresholds() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let ok_others: Vec<&str> = all_paths()
        .into_iter()
        .filter(|p| !OUT_OF_SCOPE.contains(p) && *p != "/" && *p != "/p0350")
        .collect();
    let expected: Vec<(String, Vec<&str>)> = vec![
        (
            format!("{PRED_NAME}: True"),
            vec!["/", "/p0500", "/p06499", "/p0650", "/cached"],
        ),
        (
            format!("{PRED_NAME}: False"),
            vec!["/p0350", "/p04999", "/p0080"],
        ),
        (
            format!("{PRED_NAME}: Uncertain"),
            vec!["/p0350", "/p04999", "/p0500", "/p06499"],
        ),
        (format!("{CHOICE_NAME}: alpha"), ok_others.clone()),
        (format!("{CHOICE_NAME}: beta"), vec!["/p0350"]),
        (format!("{CHOICE_NAME}: gamma"), vec!["/"]),
        (format!("{CHOICE_NAME}: Low Confidence"), vec!["/p0350"]),
        (format!("{SCORE_NAME}: Poor"), vec![]),
        (format!("{SCORE_NAME}: Fair"), vec!["/"]),
        (format!("{SCORE_NAME}: Good"), vec!["/p0350"]),
        (format!("{SCORE_NAME}: Great"), ok_others.clone()),
        (format!("{SCORE_NAME}: Below Threshold"), vec!["/"]),
        ("Refusals".into(), vec!["/refusal"]),
        (
            "Errors".into(),
            vec!["/error", "/budget", "/quota", "/limit"],
        ),
        ("Self-reported Probabilities".into(), vec!["/cached"]),
    ];
    let shown = counts(&f, &cfg);
    for (filter, paths) in &expected {
        assert_eq!(
            filter_rows(&f, &cfg, filter),
            addresses(paths),
            "Filter {filter}"
        );
        assert_eq!(
            shown.get(filter.as_str()).copied().flatten(),
            Some(paths.len() as u64),
            "Filterzähler {filter} (rechte Übersicht): {shown:?}"
        );
    }
    let pending = filter_rows(&f, &cfg, "Pending");
    assert!(pending.contains(&address("/pending")), "{pending:?}");
    for p in ["/refusal", "/error", "/input", "/noindex", "/p0500"] {
        assert!(
            !pending.contains(&address(p)),
            "{p} gehört nicht zu Pending"
        );
    }
}

// spec: AI-037 [M4]
// acceptance: independent
// K4-72: Schwellwerte je Frage-id aus dem Profil (`ai.thresholds.<id>`) gehen der Definition vor, je Feld; ohne
// Profileintrag gilt `thresholds` der Definition, sonst der Standard. Die Änderung wirkt auf Spalten und Filterzähler
// derselben Datei ohne neuen KI-Lauf (hier: dieselbe Crawl-Datei, nur das Profil ändert sich).
#[test]
fn profile_thresholds_win_over_definition_and_default_per_field() {
    // (1) Definition mit `true_at` 0,65 und Band [0,6; 0,7), kein Profileintrag.
    let mut cfg = config();
    cfg.ai.questions[0] = pred_def(
        "1.0.0",
        Some(serde_json::json!({"true_at": 0.65, "uncertain": [0.6, 0.7]})),
    );
    let (_d, f) = fixture(&cfg);
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{PRED_NAME}: True")),
        addresses(&["/", "/p0650", "/cached"])
    );
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{PRED_NAME}: Uncertain")),
        addresses(&["/p06499", "/p0650"])
    );
    assert_eq!(
        truth(&all(&f, &cfg, TAB).cell("/p06499", PRED_NAME)),
        Some(false),
        "<Q> nach true_at der Definition"
    );

    // (2) Profil setzt nur `true_at` = 0,35 → Band bleibt aus der Definition.
    profile_threshold(
        &mut cfg,
        PRED,
        QuestionThresholds {
            true_at: Some(0.35),
            ..Default::default()
        },
    );
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{PRED_NAME}: True")),
        addresses(&["/", "/p0350", "/p04999", "/p0500", "/p06499", "/p0650", "/cached"])
    );
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{PRED_NAME}: Uncertain")),
        addresses(&["/p06499", "/p0650"])
    );
    assert_eq!(
        truth(&all(&f, &cfg, TAB).cell("/p0350", PRED_NAME)),
        Some(true)
    );
    assert_eq!(
        counts(&f, &cfg)
            .get(&format!("{PRED_NAME}: True"))
            .copied()
            .flatten(),
        Some(7),
        "Filterzähler folgt dem Profil"
    );

    // (3) Profil auch mit Band → Band aus dem Profil.
    profile_threshold(
        &mut cfg,
        PRED,
        QuestionThresholds {
            true_at: Some(0.35),
            uncertain: Some([0.4999, 0.5]),
            ..Default::default()
        },
    );
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{PRED_NAME}: Uncertain")),
        addresses(&["/p04999"]),
        "Band [0,4999; 0,5): unterer Rand dabei, oberer nicht"
    );
}

// spec: AI-037 [M4]
// acceptance: independent
// Grenzfälle über Profilwerte: `true_at` genau auf einer gespeicherten Wahrscheinlichkeit (≥), `low_confidence_below`
// genau auf einer Konfidenz (<), `below` genau auf einem Score (<).
#[test]
fn profile_thresholds_exactly_at_stored_values() {
    let mut cfg = config();
    profile_threshold(
        &mut cfg,
        PRED,
        QuestionThresholds {
            true_at: Some(0.4999),
            ..Default::default()
        },
    );
    profile_threshold(
        &mut cfg,
        CHOICE,
        QuestionThresholds {
            low_confidence_below: Some(0.6),
            ..Default::default()
        },
    );
    profile_threshold(
        &mut cfg,
        SCORE,
        QuestionThresholds {
            below: Some(1.49),
            ..Default::default()
        },
    );
    let (_d, f) = fixture(&cfg);
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{PRED_NAME}: False")),
        addresses(&["/p0350", "/p0080"])
    );
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{CHOICE_NAME}: Low Confidence")),
        addresses(&["/p0350"]),
        "Konfidenz 0,6 ist bei 0,6 nicht „Low Confidence“"
    );
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{SCORE_NAME}: Below Threshold")),
        Vec::<String>::new(),
        "Score 1,49 ist bei below = 1,49 nicht darunter"
    );
    let mut cfg2 = cfg.clone();
    profile_threshold(
        &mut cfg2,
        CHOICE,
        QuestionThresholds {
            low_confidence_below: Some(0.6001),
            ..Default::default()
        },
    );
    assert_eq!(
        filter_rows(&f, &cfg2, &format!("{CHOICE_NAME}: Low Confidence")),
        addresses(&["/", "/p0350"])
    );
}

// spec: AI-037 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// K4-72 (3): Schwellwerte gelten auch für Systemfragen (Definition nicht im Profil): `true_at` der Systemfrage
// `soft-404` auf 0,05 → die Seite mit Wahrscheinlichkeit 0,08 ist `true`.
#[test]
fn profile_threshold_of_a_system_question() {
    let mut cfg = config_with(&[SOFT404]);
    let (_d, f) = fixture(&cfg);
    let before = all(&f, &cfg, TAB);
    assert_eq!(truth(&before.cell("/p0080", SOFT404_NAME)), Some(false));
    assert!(filter_rows(&f, &cfg, &format!("{SOFT404_NAME}: False")).contains(&address("/p0080")));
    profile_threshold(
        &mut cfg,
        SOFT404,
        QuestionThresholds {
            true_at: Some(0.05),
            ..Default::default()
        },
    );
    let after = all(&f, &cfg, TAB);
    assert_eq!(truth(&after.cell("/p0080", SOFT404_NAME)), Some(true));
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{SOFT404_NAME}: True")),
        addresses(&["/p0080"])
    );
}

// spec: AI-037 [M4]
// acceptance: independent
// Ungültige Schwellwerte im Profil (außerhalb von [0, 1] – „Wahrscheinlichkeiten liegen immer in [0, 1]“, 08
// Konventionen – bzw. Band mit „von > bis“) werden bei der Prüfung der Konfiguration mit einem Fehler am Feld
// `ai.thresholds.<id>…` abgelehnt (Auslegung, Bericht U-1: AI-037 nennt keine eigene Regel; Maßstab CRAWL-140
// „Wertebereiche, min ≤ max“ und der Auftrag der Abnahme).
#[test]
fn invalid_profile_thresholds_are_rejected_with_a_field_error() {
    for (label, t) in [
        (
            "true_at 1,5",
            QuestionThresholds {
                true_at: Some(1.5),
                ..Default::default()
            },
        ),
        (
            "true_at -0,1",
            QuestionThresholds {
                true_at: Some(-0.1),
                ..Default::default()
            },
        ),
        (
            "Band von > bis",
            QuestionThresholds {
                uncertain: Some([0.7, 0.3]),
                ..Default::default()
            },
        ),
        (
            "low_confidence_below 2",
            QuestionThresholds {
                low_confidence_below: Some(2.0),
                ..Default::default()
            },
        ),
    ] {
        let mut cfg = config();
        profile_threshold(&mut cfg, PRED, t);
        let report = cfg.validate();
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.path.starts_with("ai.thresholds")),
            "{label}: kein Feldfehler unter ai.thresholds: {:?}",
            report.errors
        );
    }
    let mut ok = config();
    profile_threshold(
        &mut ok,
        PRED,
        QuestionThresholds {
            true_at: Some(0.0),
            uncertain: Some([0.0, 1.0]),
            low_confidence_below: Some(1.0),
            below: Some(1.5),
        },
    );
    assert!(
        !ok.validate()
            .errors
            .iter()
            .any(|e| e.path.starts_with("ai.thresholds")),
        "gültige Randwerte 0 und 1 werden angenommen"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// AI-031 Versionen

// spec: AI-031 [M4]
// acceptance: independent
// „ein Crawl behält die Version, mit der er analysiert wurde, bis der Nutzer neu analysiert“: `/p0350` hat nur
// Ergebnisse aus 1.0.0 → Tab und Internal zeigen sie (mit `<Q> Version = 1.0.0`). `/` wurde mit 2.0.0 neu analysiert →
// es gilt das Ergebnis der aktuellen Version (genau eine Zeile, `<Q> Version = 2.0.0`); keine Zeile doppelt.
#[test]
fn two_versions_in_one_file_tab_and_internal() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    for tab in [TAB, "Internal"] {
        let page = all(&f, &cfg, tab);
        let a = page.col("Address");
        let home = page
            .rows
            .iter()
            .filter(|r| text(&r[a]) == address("/"))
            .count();
        assert_eq!(home, 1, "{tab}: genau eine Zeile für /");
        assert_eq!(
            text(&page.cell("/", &format!("{VER_NAME} Version"))),
            "2.0.0",
            "{tab}"
        );
        assert_eq!(truth(&page.cell("/", VER_NAME)), Some(false), "{tab}");
        assert!(
            (float(&page.cell("/", &format!("{VER_NAME} Probability"))).unwrap() - 0.1).abs()
                < 1e-9
        );
        assert_eq!(
            text(&page.cell("/p0350", &format!("{VER_NAME} Version"))),
            "1.0.0",
            "{tab}: Ergebnis der älteren Version bleibt sichtbar"
        );
        assert_eq!(truth(&page.cell("/p0350", VER_NAME)), Some(true), "{tab}");
    }
    assert_eq!(
        filter_rows(&f, &cfg, &format!("{VER_NAME}: True")),
        addresses(&["/p0350"])
    );
}

// ---------------------------------------------------------------------------------------------------------------
// AI-039 Nachtrag K4-101, UI-004 Schalter aus

// spec: AI-039 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// K4-101: „Schalter an, keine aktive Frage → der Tab „AI Decisions“ ist … vorhanden …; nach dem Aktivieren einer Frage
// zeigt er deren Spalten.“ Kernseite: der Tab steht ohne aktive Fragen im Register (ohne Fragenspalten, Zeilen = G),
// mit einer aktivierten Frage erscheinen ihre Spalten.
#[test]
fn tab_exists_without_active_questions_and_gains_columns_on_activation() {
    let none = config_with(&[]);
    let (_d, f) = fixture(&none);
    let tabs = os_analyze::tabs::configured_for_file(&none, &f);
    assert!(tabs.iter().any(|t| t.id == TAB), "Tab im Register");
    let page = all(&f, &none, TAB);
    for n in [PRED_NAME, CHOICE_NAME, SCORE_NAME, VER_NAME, GONE_NAME] {
        assert!(
            !page.columns.iter().any(|c| c.starts_with(n)),
            "ohne aktive Frage keine Fragenspalte: {:?}",
            page.columns
        );
    }
    let one = config_with(&[PRED]);
    let page = all(&f, &one, TAB);
    assert!(page.has(PRED_NAME) && page.has(&format!("{PRED_NAME} Status")));
    assert!(!page.columns.iter().any(|c| c.starts_with(CHOICE_NAME)));
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89: Mit Schalter aus fehlen die KI-Tabs und die KI-Spalten in jeder Tab-Liste (`tabs::without_ai`, die gemeinsame
// Funktion der Ausgabewege außerhalb der App): kein Tab „AI Decisions“, in „Internal“ keine Fragen- und keine
// AI-121-Spalten; die übrigen Internal-Spalten bleiben. Die Datei trägt Ergebnisse eines Laufs bei Schalter an.
#[test]
fn without_ai_removes_the_tab_and_every_ai_column_of_internal() {
    let cfg = config();
    let (_d, f) = fixture(&cfg);
    let on = os_analyze::tabs::configured_for_file(&cfg, &f);
    let off = os_analyze::tabs::without_ai(os_analyze::tabs::configured_for_file(&cfg, &f));
    assert!(!off.iter().any(|t| t.id == TAB));
    let internal_on = on.iter().find(|t| t.id == "Internal").unwrap();
    let internal_off = off.iter().find(|t| t.id == "Internal").unwrap();
    let ai_names = |t: &os_analyze::defs::TabDef| -> Vec<String> {
        t.columns
            .iter()
            .map(|c| c.key.to_string())
            .filter(|k| {
                [PRED_NAME, CHOICE_NAME, SCORE_NAME, VER_NAME]
                    .iter()
                    .any(|n| k == n || k.starts_with(&format!("{n} ")))
                    || k.starts_with("AI ")
            })
            .collect()
    };
    assert!(
        !ai_names(internal_on).is_empty(),
        "Vorbedingung: KI-Spalten bei Schalter an"
    );
    assert_eq!(ai_names(internal_off), Vec::<String>::new());
    assert_eq!(
        internal_off.columns.len(),
        internal_on.columns.len() - ai_names(internal_on).len(),
        "nur die KI-Spalten fehlen"
    );
}
