//! Unabhängige Abnahme M4-D04 (os-analyze): Issues aus Antworten – 08 AI-041 mit AI-037 (Schwellwerte), AI-036 (nur
//! `Success`/`Success (cached)` ist ein Ergebnis), AI-052/056/057 und 05 UI-062, UI-063, UI-064 (Kategorie „AI“).
//!
//! Erwartungen ausschließlich aus der Spec; vom Code nur die öffentliche Schnittstelle (`issues::Issues`,
//! `views::filter_counts`, `views::query_view`). Fixture: `tests/fixtures/ai/d04-acceptance/`.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d04-acceptance/answers.rs"]
mod answers;

use std::collections::{BTreeMap, BTreeSet};

use answers::*;
use os_analyze::issues::{self, Issues, Lang};
use os_analyze::views::{filter_counts, query_view, ColumnSelection, ViewQuery};
use os_model::config::QuestionThresholds;
use os_model::{CrawlConfig, Value};
use os_store::CrawlFile;

/// Issue-Zeile ohne `pct`: (Tab, Filter, Typ, Priorität, Anzahl).
type Line = (String, String, String, String, u64);

fn lines(f: &CrawlFile, cfg: &CrawlConfig) -> Vec<Line> {
    Issues::new(cfg)
        .from_counts(&filter_counts(f, cfg).unwrap())
        .into_iter()
        .map(|r| {
            (
                r.tab,
                r.filter,
                r.issue_type.as_str().to_string(),
                r.priority.as_str().to_string(),
                r.count,
            )
        })
        .collect()
}

/// Kennungen der Issues, die das Kennzeichen „AI“ tragen, mit ihrer Anzahl.
fn ai_counts(f: &CrawlFile, cfg: &CrawlConfig) -> BTreeMap<String, u64> {
    let catalog = Issues::new(cfg);
    catalog
        .from_counts(&filter_counts(f, cfg).unwrap())
        .into_iter()
        .filter(|r| catalog.detection(&r.id) == Some("AI"))
        .map(|r| (r.filter, r.count))
        .collect()
}

fn rows_of(f: &CrawlFile, cfg: &CrawlConfig, tab: &str, filter: &str) -> Vec<String> {
    let mut q = ViewQuery::new(tab, filter);
    q.columns = ColumnSelection::Default;
    q.limit = 500;
    let page = query_view(f, cfg, &q).unwrap_or_else(|e| panic!("{tab}/{filter}: {e:?}"));
    let a = page.columns.iter().position(|c| c == "Address").unwrap();
    let mut out: Vec<String> = page
        .rows
        .iter()
        .map(|r| match &r[a] {
            Value::Text(s) => s.clone(),
            other => panic!("Address: {other:?}"),
        })
        .collect();
    out.sort();
    out
}

fn file(cfg: &CrawlConfig, with_answers: bool) -> (tempfile::TempDir, CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "d04.ospider", cfg.clone(), with_answers);
    (dir, f)
}

// spec: AI-041 [M4]
// spec: UI-063 [M4]
// spec: UI-064 [M4]
// acceptance: independent
// „Alle KI-Issues sind im Issue-Katalog mit `requires: ai-question:<id>` eingetragen“; Typ, Priorität, Codes und
// `override_reason` wie in der Tabelle AI-041; Kennzeichen „AI“ genau an diesen sieben Einträgen; Texte de/en nicht leer.
#[test]
fn catalog_matches_the_table_of_ai_041() {
    let cfg = config(&ALL);
    let catalog = Issues::new(&cfg);
    // Die eigene Frage der Fixture trägt das Kennzeichen ebenfalls; sie steht nicht in der Tabelle.
    let ai: BTreeSet<&str> = catalog
        .iter()
        .filter(|e| e.detection() == Some("AI") && !e.filter.contains(OWN_NAME))
        .map(|e| e.filter.as_str())
        .collect();
    let table: BTreeSet<&str> = EXPECTED.iter().map(|e| e.filter).collect();
    assert_eq!(ai, table);
    // Ohne aktive Frage steht keines der Tabelle im Katalog (die Regel der eigenen Frage prüft
    // `an_own_question_with_an_issue_rule_appears_after_the_analysis` an der Issue-Liste).
    let inactive = config(&[]);
    for e in Issues::new(&inactive).iter() {
        assert!(!table.contains(e.filter.as_str()), "{}", e.filter);
    }
    for want in &EXPECTED {
        let found: Vec<_> = catalog.iter().filter(|e| e.filter == want.filter).collect();
        assert_eq!(found.len(), 1, "{}", want.filter);
        let e = found[0];
        assert_eq!(e.issue_type.as_str(), want.issue_type, "{}", want.filter);
        assert_eq!(e.priority.as_str(), want.priority, "{}", want.filter);
        assert_eq!(
            (e.type_rule.as_str(), e.priority_rule.as_str()),
            want.codes,
            "{}",
            want.filter
        );
        let requires = e.requires.join(" ");
        assert!(
            e.requires.iter().all(|r| r.starts_with("ai-question:")),
            "{}: {requires}",
            want.filter
        );
        for q in want.questions {
            assert!(requires.contains(q), "{}: {requires}", want.filter);
        }
        let reason = (want.filter == I_YMYL).then_some("ymyl-impact");
        assert_eq!(e.override_reason.as_deref(), reason, "{}", want.filter);
        for lang in [Lang::De, Lang::En] {
            let t = issues::raw_texts(&e.doc_key, lang).unwrap();
            for part in [t.what, t.why, t.fix] {
                assert!(!part.trim().is_empty(), "{} {}", want.filter, lang.code());
            }
        }
    }
}

// spec: AI-041 [M4]
// spec: AI-037 [M4]
// spec: UI-062 [M4]
// acceptance: independent
// Zähler je Issue nach der Tabelle: `true` ab 0,5 (0,4999 nicht), `false` darunter, Below Threshold 1,49 ja/1,5 nein,
// YMYL nur zusammen mit niedriger Qualität, Sprache aus beiden Fragen ohne Doppelzählung, Bilder je Bild-URL. „Antworten mit
// `Refusal` oder Fehler erzeugen kein Issue“ – auch nicht `Pending`, `Budget exceeded`, `Quota exceeded` und Seiten ohne
// Antwort. „`URLs` stimmt mit der Filteranzahl überein“: Der Filter zeigt genau diese Adressen.
#[test]
fn every_issue_counts_exactly_the_urls_of_its_answers() {
    let cfg = config(&ALL);
    let (_d, f) = file(&cfg, true);
    let counts = ai_counts(&f, &cfg);
    let catalog = Issues::new(&cfg);
    for want in &EXPECTED {
        assert_eq!(
            counts.get(want.filter).copied(),
            Some(want.paths.len() as u64),
            "{}: {counts:?}",
            want.filter
        );
        let tab = &catalog
            .iter()
            .find(|e| e.filter == want.filter)
            .unwrap()
            .tab;
        assert_eq!(
            rows_of(&f, &cfg, tab, want.filter),
            addresses(want.paths),
            "{}",
            want.filter
        );
    }
}

// spec: AI-041 [M4]
// spec: UI-062 [M4]
// acceptance: independent
// Einordnung in die Issue-Liste: Typ und Priorität der Zeilen und die Standardsortierung (Typ, Priorität, Anzahl
// absteigend, Name) gelten auch für KI-Issues zwischen den übrigen.
#[test]
fn ai_issues_are_classified_and_sorted_like_all_others() {
    let cfg = config(&ALL);
    let (_d, f) = file(&cfg, true);
    let lines = lines(&f, &cfg);
    for want in &EXPECTED {
        let row = lines.iter().find(|l| l.1 == want.filter).unwrap();
        assert_eq!(
            (row.2.as_str(), row.3.as_str()),
            (want.issue_type, want.priority)
        );
    }
    let rank = |l: &Line| {
        let t = ["Issue", "Warning", "Opportunity"]
            .iter()
            .position(|t| *t == l.2);
        let p = ["High", "Medium", "Low"].iter().position(|p| *p == l.3);
        (t.unwrap(), p.unwrap(), std::cmp::Reverse(l.4))
    };
    assert!(
        lines.windows(2).all(|w| rank(&w[0]) <= rank(&w[1])),
        "{lines:?}"
    );
}

// spec: AI-041 [M4]
// acceptance: independent
// „Ohne aktive Frage erscheint das zugehörige Issue nicht (auch nicht mit 0).“ Antworten sind gespeichert, aktiv ist immer nur
// eine Frage; der Filter wird dann auch nicht als Issue-Filter gezählt. Das YMYL-Issue braucht beide Fragen (AI-058: „nur,
// wenn AI-052 ebenfalls aktiv ist“).
#[test]
fn an_inactive_question_has_no_issue_and_no_counter() {
    let (_d, f) = file(&config(&ALL), true);
    let expect = |active: &[&str], filters: &[&str]| {
        let cfg = config(active);
        let have: BTreeSet<String> = filter_counts(&f, &cfg)
            .unwrap()
            .into_iter()
            .filter(|c| EXPECTED.iter().any(|e| e.filter == c.filter))
            .map(|c| c.filter)
            .collect();
        let want: BTreeSet<String> = filters.iter().map(|s| s.to_string()).collect();
        assert_eq!(have, want, "Filter bei {active:?}");
        let shown: BTreeSet<String> = ai_counts(&f, &cfg).into_keys().collect();
        assert_eq!(shown, want, "Issues bei {active:?}");
    };
    expect(&[], &[]);
    expect(&[SOFT404], &[I_SOFT404]);
    expect(&[TITLE], &[I_TITLE]);
    expect(&[META], &[I_META]);
    expect(&[ALT], &[I_ALT]);
    expect(&[QUALITY], &[I_QUALITY]);
    expect(&[YMYL], &[]);
    expect(&[YMYL, QUALITY], &[I_QUALITY, I_YMYL]);
    expect(&[PAGE_TYPE], &[]);
}

// spec: AI-041 [M4]
// spec: AI-057
// acceptance: independent
// `Language Mismatch (AI)` hat zwei Quellen (AI-057: zwei Fragen). Ist nur eine aktiv, zählt nur deren Antwort.
#[test]
fn language_mismatch_counts_only_the_active_question() {
    let (_d, f) = file(&config(&ALL), true);
    for (q, paths) in [
        (LANG_HTML, ["/c", "/shop/a"]),
        (LANG_HREFLANG, ["/e", "/shop/a"]),
    ] {
        let cfg = config(&[q]);
        assert_eq!(ai_counts(&f, &cfg).get(I_LANG), Some(&2), "{q}");
        assert_eq!(
            rows_of(&f, &cfg, "AI Decisions", I_LANG),
            addresses(&paths),
            "{q}"
        );
    }
}

// spec: AI-041 [M4]
// spec: AI-057
// acceptance: independent
// AI-057, Nachtrag 27.12.2026: „Es gilt nur die Antwort zur aktuell deklarierten Sprache“, auch in Issues. Deklariert `/e`
// jetzt `fr`, gibt es dazu keine Antwort; die Seite ist offen und zählt nicht mehr.
#[test]
fn language_mismatch_ignores_answers_for_a_former_language() {
    let cfg = config(&[LANG_HREFLANG]);
    let (_d, f) = file(&cfg, true);
    f.conn()
        .execute_batch(&format!(
            "UPDATE hreflang SET code_raw = 'fr', code_norm = 'fr' WHERE url_id = {};",
            id("/e")
        ))
        .unwrap();
    assert_eq!(
        rows_of(&f, &cfg, "AI Decisions", I_LANG),
        addresses(&["/shop/a"])
    );
    assert_eq!(ai_counts(&f, &cfg).get(I_LANG), Some(&1));
}

// spec: AI-041 [M4]
// spec: UI-064 [M4]
// acceptance: independent
// Ohne KI-Antworten ändert sich an den bisherigen Issues nichts: Eine Datei ohne Antworten hat mit aktiven Fragen, mit
// eingeschalteter KI ohne Fragen und ohne KI dieselbe Issue-Liste, und sie gleicht der des mitgelieferten Katalogs ohne
// Konfiguration. Mit Antworten kommen nur Zeilen mit Kennzeichen „AI“ dazu; die übrigen bleiben Zeile für Zeile gleich.
#[test]
fn without_answers_the_issue_list_stays_as_it_was() {
    let off = CrawlConfig::default();
    let (_d, empty) = file(&off, false);
    let base = lines(&empty, &off);
    assert!(
        base.iter().any(|l| l.0 == "Page Titles"),
        "die Fixture hat Issues ohne KI: {base:?}"
    );
    let static_rows: Vec<(String, u64)> =
        issues::issues_from_counts(&filter_counts(&empty, &off).unwrap())
            .into_iter()
            .map(|r| (r.id, r.count))
            .collect();
    let configured: Vec<(String, u64)> = Issues::new(&off)
        .from_counts(&filter_counts(&empty, &off).unwrap())
        .into_iter()
        .map(|r| (r.id, r.count))
        .collect();
    assert_eq!(static_rows, configured);
    for cfg in [config(&[]), config(&ALL)] {
        assert_eq!(lines(&empty, &cfg), base);
        assert!(ai_counts(&empty, &cfg).is_empty());
    }

    let all = config(&ALL);
    let (_d, answered) = file(&all, true);
    let ai: BTreeSet<String> = ai_counts(&answered, &all).into_keys().collect();
    let rest: Vec<Line> = lines(&answered, &all)
        .into_iter()
        .filter(|l| !ai.contains(&l.1))
        .collect();
    assert_eq!(rest, base, "bisherige Issues neben KI-Issues");
    assert_eq!(
        lines(&answered, &off),
        base,
        "Antworten ohne eingeschaltete KI"
    );
}

// spec: AI-041 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// „Predicate-Issues verwenden den aktuellen Schwellwert der Frage; eine Schwellwertänderung aktualisiert die Issue-Zähler ohne
// Request“: gleiche Datei, unveränderte Antworten, nur das Profil ändert sich. Ebenso die Grenze `below` der Qualität.
#[test]
fn a_threshold_change_moves_the_counters_without_new_answers() {
    let mut cfg = config(&ALL);
    let (_d, f) = file(&cfg, true);
    let stored = || -> i64 {
        f.conn()
            .query_row("SELECT COUNT(*) FROM ai_requests", [], |r| r.get(0))
            .unwrap()
    };
    let before = stored();
    let mut set = |id: &str, true_at: Option<f64>, below: Option<f64>| {
        cfg.ai.thresholds.insert(
            id.into(),
            QuestionThresholds {
                true_at,
                below,
                ..QuestionThresholds::default()
            },
        );
    };
    set(SOFT404, Some(0.4), None);
    set(TITLE, Some(0.15), None);
    set(QUALITY, None, Some(1.0));
    let counts = ai_counts(&f, &cfg);
    // 0,5 / 0,4999 / 0,9 ≥ 0,4; nur 0,1 < 0,15; nur 0,0 < 1,0 (1,0 selbst nicht).
    assert_eq!(counts.get(I_SOFT404), Some(&3), "{counts:?}");
    assert_eq!(counts.get(I_TITLE), Some(&1), "{counts:?}");
    assert_eq!(counts.get(I_QUALITY), Some(&1), "{counts:?}");
    // `/c` ist nicht YMYL: Das kombinierte Issue verschwindet, statt mit 0 zu erscheinen (UI-062).
    assert_eq!(counts.get(I_YMYL), None, "{counts:?}");
    assert_eq!(stored(), before);
    cfg.ai.thresholds.clear();
    assert_eq!(ai_counts(&f, &cfg).get(I_SOFT404), Some(&2));
}

// spec: AI-041 [M4]
// acceptance: independent
// „Eigene Nutzerfrage mit Issue-Regel „`false` → Warning/Low“ erscheint nach Analyse im Issues-Tab mit dem Kennzeichen „AI“.“
// Vorher und ohne aktive Frage erscheint sie nicht; ohne Regel hat dieselbe Frage kein Issue.
#[test]
fn an_own_question_with_an_issue_rule_appears_after_the_analysis() {
    let cfg = config(&[OWN]);
    let (_d, f) = file(&cfg, true);
    let own = |f: &CrawlFile, cfg: &CrawlConfig| -> Vec<Line> {
        lines(f, cfg)
            .into_iter()
            .filter(|l| l.1.contains(OWN_NAME))
            .collect()
    };
    let rows = own(&f, &cfg);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let (tab, filter, ty, priority, count) = rows[0].clone();
    assert_eq!((ty.as_str(), priority.as_str()), ("Warning", "Low"));
    assert_eq!(count, 2);
    assert_eq!(
        rows_of(&f, &cfg, &tab, &filter),
        addresses(&["/c", "/shop/a"])
    );
    assert_eq!(ai_counts(&f, &cfg).get(&filter), Some(&2), "Kennzeichen AI");

    assert!(own(&f, &config(&[SOFT404])).is_empty(), "Frage nicht aktiv");
    let (_d, before) = file(&cfg, false);
    assert!(own(&before, &cfg).is_empty(), "vor der Analyse");
    let mut plain = cfg.clone();
    for q in &mut plain.ai.questions {
        q.as_object_mut().unwrap().remove("issues");
    }
    assert!(own(&f, &plain).is_empty(), "ohne Regel");
}
