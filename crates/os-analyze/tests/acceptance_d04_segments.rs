//! Unabhängige Abnahme M4-D04 (os-analyze): Segmente aus Antworten – 08 AI-040 mit 01 CRAWL-134 und den Filterzählern aus
//! AI-037. Regeln in der Form, die AI-040 nennt: „Spalte `AI Page Type` ist gleich `product`“, „`AI YMYL` ist gleich `true`“.
//!
//! Erwartungen ausschließlich aus der Spec; Fixture: `tests/fixtures/ai/d04-acceptance/`.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d04-acceptance/answers.rs"]
mod answers;

use answers::*;
use os_analyze::segments::{self, Assignment};
use os_analyze::views::filter_counts;
use os_model::config::QuestionThresholds;
use os_model::{
    CancelToken, CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp,
};
use os_store::CrawlFile;

fn segment(name: &str, field: &str, op: SegmentOp, value: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: field.into(),
                op,
                value: value.into(),
            }],
        }],
    }
}

fn shop() -> SegmentConfig {
    segment("Shop", "Address", SegmentOp::Contains, "/shop/")
}

fn page_type(value: &str) -> SegmentConfig {
    segment(
        &format!("AI Page Type: {value}"),
        "AI Page Type",
        SegmentOp::Equals,
        value,
    )
}

fn with(active: &[&str], list: Vec<SegmentConfig>) -> CrawlConfig {
    let mut cfg = config(active);
    cfg.segments.list = list;
    cfg
}

fn assign(f: &CrawlFile, cfg: &CrawlConfig) -> Assignment {
    assert!(
        segments::validate_file(f, cfg).is_empty(),
        "Regeln auf KI-Spalten sind gültig"
    );
    segments::preview(f, cfg, &CancelToken::new()).unwrap()
}

fn members(a: &Assignment, segment: usize) -> Vec<i64> {
    a.segments[segment].iter().map(i64::from).collect()
}

fn ids(paths: &[&str]) -> Vec<i64> {
    let mut v: Vec<i64> = paths.iter().map(|p| id(p)).collect();
    v.sort_unstable();
    v
}

fn filter_count(f: &CrawlFile, cfg: &CrawlConfig, filter: &str) -> u64 {
    filter_counts(f, cfg)
        .unwrap()
        .into_iter()
        .find(|c| c.tab == "AI Decisions" && c.filter == filter)
        .and_then(|c| c.count)
        .unwrap_or_else(|| panic!("Filter {filter}"))
}

fn file(cfg: &CrawlConfig) -> (tempfile::TempDir, CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "segments.ospider", cfg.clone(), true);
    (dir, f)
}

// spec: AI-040 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// „die Zähler entsprechen den Filterzählern aus AI-037“, für `choice` und für `predicate`; Segmente enthalten genau die Seiten
// mit dieser Antwort – keine Seite mit Refusal, Fehler, offenem Eintrag oder ohne Antwort.
#[test]
fn segments_hold_exactly_the_answers_and_match_the_filter_counters() {
    let cfg = with(
        &ALL,
        vec![
            page_type("product"),
            page_type("category"),
            page_type("article"),
            page_type("other"),
        ],
    );
    let (_d, f) = file(&cfg);
    let a = assign(&f, &cfg);
    for (i, (value, paths)) in [
        ("product", &["/shop/a", "/shop/b", "/e"][..]),
        ("category", &["/c"][..]),
        ("article", &["/d"][..]),
        ("other", &["/plain"][..]),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(members(&a, i), ids(paths), "{value}");
        assert_eq!(
            filter_count(&f, &cfg, &format!("AI Page Type: {value}")),
            paths.len() as u64,
            "{value}"
        );
    }

    let cfg = with(
        &ALL,
        vec![
            segment("AI YMYL", "AI YMYL", SegmentOp::Equals, "true"),
            segment("AI YMYL: false", "AI YMYL", SegmentOp::Equals, "false"),
        ],
    );
    let a = assign(&f, &cfg);
    assert_eq!(members(&a, 0), ids(&["/shop/a", "/shop/b", "/e"]));
    assert_eq!(members(&a, 1), ids(&["/c", "/d", "/plain"]));
    assert_eq!(filter_count(&f, &cfg, "AI YMYL: True"), 3);
    assert_eq!(filter_count(&f, &cfg, "AI YMYL: False"), 3);
}

// spec: AI-040 [M4]
// spec: CRAWL-134
// acceptance: independent
// „Erzeugte Segmente stehen hinter allen vorhandenen Segmenten; eine URL im Nutzersegment „Shop“ bleibt in „Shop“.“
#[test]
fn a_url_of_the_user_segment_stays_there() {
    let cfg = with(&ALL, vec![shop(), page_type("product")]);
    let (_d, f) = file(&cfg);
    let a = assign(&f, &cfg);
    assert_eq!(members(&a, 0), ids(&["/shop/a", "/shop/b"]));
    assert_eq!(members(&a, 1), ids(&["/e"]));
}

// spec: AI-040 [M4]
// acceptance: independent
// „Segmentregeln auf KI-Spalten gelten als „ausstehend“, solange die Frage für die URL nicht beantwortet ist“ und weisen kein
// Segment zu (CRAWL-134). Geprüft mit den Operatoren, die eine leere Spalte sonst erfüllen würde. Geprüft werden nur die
// eindeutigen Fälle: offener Eintrag (`Pending`) und Seite ohne Eintrag.
#[test]
fn an_unanswered_url_is_pending_and_gets_no_segment() {
    for op in [
        SegmentOp::NotEquals,
        SegmentOp::NotContains,
        SegmentOp::IsEmpty,
    ] {
        let cfg = with(
            &[PAGE_TYPE],
            vec![segment("Rest", "AI Page Type", op, "product")],
        );
        let (_d, f) = file(&cfg);
        let a = assign(&f, &cfg);
        for path in ["/pending", "/none"] {
            assert!(
                !members(&a, 0).contains(&id(path)),
                "{path} mit {op:?}: {:?}",
                members(&a, 0)
            );
        }
        assert!(!a.pending.is_empty(), "{op:?}: Regel ist ausstehend");
    }
    // Vor der ersten Antwort weist die Regel niemandem ein Segment zu.
    let cfg = with(
        &[PAGE_TYPE],
        vec![segment(
            "Rest",
            "AI Page Type",
            SegmentOp::NotEquals,
            "product",
        )],
    );
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "empty.ospider", cfg.clone(), false);
    let a = assign(&f, &cfg);
    let pages: Vec<i64> = members(&a, 0).into_iter().filter(|i| *i <= 12).collect();
    assert_eq!(pages, Vec::<i64>::new());
    assert!(!a.pending.is_empty());
}

// spec: AI-040 [M4]
// spec: CRAWL-134
// acceptance: independent
// Bei vollständig beantworteter Frage ist nichts ausstehend: Die offenen Einträge und die Seite ohne Eintrag bekommen eine
// Antwort, danach ordnet dieselbe Regel sie zu.
#[test]
fn the_rule_applies_once_every_url_is_answered() {
    let cfg = with(&[PAGE_TYPE], vec![page_type("product")]);
    let (_d, f) = file(&cfg);
    for path in [
        "/none", "/refusal", "/error", "/pending", "/budget", "/quota",
    ] {
        replace_answer(&f, path, PAGE_TYPE, choice("product"));
    }
    let a = assign(&f, &cfg);
    assert_eq!(a.pending, Vec::<String>::new());
    assert_eq!(
        members(&a, 0),
        ids(&[
            "/shop/a", "/shop/b", "/e", "/none", "/refusal", "/error", "/pending", "/budget",
            "/quota"
        ])
    );
}

// spec: AI-040 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// „Ändert sich eine Antwort (Neuanalyse), aktualisiert sich die Segmentzugehörigkeit ohne Recrawl“; ebenso nach einer
// Schwellwertänderung („wirken sofort ohne neue Requests“).
#[test]
fn membership_follows_a_new_answer_and_a_new_threshold() {
    let cfg = with(&ALL, vec![page_type("product"), page_type("category")]);
    let (_d, f) = file(&cfg);
    assert_eq!(members(&assign(&f, &cfg), 1), ids(&["/c"]));
    replace_answer(&f, "/e", PAGE_TYPE, choice("category"));
    let a = assign(&f, &cfg);
    assert_eq!(members(&a, 0), ids(&["/shop/a", "/shop/b"]));
    assert_eq!(members(&a, 1), ids(&["/c", "/e"]));

    let mut cfg = with(
        &ALL,
        vec![segment("S", "AI Soft 404", SegmentOp::Equals, "true")],
    );
    assert_eq!(members(&assign(&f, &cfg), 0), ids(&["/shop/a", "/c"]));
    cfg.ai.thresholds.insert(
        SOFT404.into(),
        QuestionThresholds {
            true_at: Some(0.4),
            ..QuestionThresholds::default()
        },
    );
    assert_eq!(
        members(&assign(&f, &cfg), 0),
        ids(&["/shop/a", "/shop/b", "/c"])
    );
}
