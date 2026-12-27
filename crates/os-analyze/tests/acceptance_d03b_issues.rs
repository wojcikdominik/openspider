//! Unabhängige Abnahme M4-D03b (os-analyze): Issues und Filter der mitgelieferten Fragen AI-052, AI-057 und AI-058 an den
//! Schwellen, bei Enthaltungen (`Refusal`), nach einer Neuanalyse mit neuer Fragenversion und bei abgewählter Frage.
//!
//! Erwartungen nur aus `docs/spec/08-ai.md` (AI-031, AI-036, AI-037, AI-038, AI-041, AI-052, AI-057, AI-058). Im Profil
//! stehen nur die Kennungen der Fragen; ihre Definition liefert die Bibliothek der App (AI-031, K4-63).
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d04-acceptance/answers.rs"]
mod answers;

use std::collections::BTreeSet;

use answers::{
    addresses, create, id, I_LANG, I_QUALITY, I_YMYL, LANG_HREFLANG, LANG_HTML, QUALITY, YMYL,
};
use os_analyze::issues::Issues;
use os_analyze::views::{filter_counts, query_view, ColumnSelection, ViewQuery};
use os_model::config::QuestionThresholds;
use os_model::{CrawlConfig, Value};
use os_store::CrawlFile;
use serde_json::json;

const TAB: &str = "AI Decisions";
const FOUR: [&str; 4] = [QUALITY, YMYL, LANG_HTML, LANG_HREFLANG];
/// Vorgängerversion der Frage in der Crawl-Datei (AI-031: der Crawl behält die Version, mit der er analysiert wurde).
const OLD: &str = "0.9.0";

fn config(active: &[&str]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg
}

/// Definition der Bibliotheksdatei.
fn library(question: &str) -> serde_json::Value {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in ["resources", "ai", "questions", "library"] {
        p.push(part);
    }
    p.push(format!("{question}.question.json"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn current(question: &str) -> String {
    library(question)["version"].as_str().unwrap().to_string()
}

/// Antwort eines Eintrags: Wert (Wahrscheinlichkeit bzw. Score) oder Status ohne Ergebnis.
#[derive(Clone, Copy)]
enum A {
    V(f64),
    S(&'static str),
}
use A::{S, V};

struct File {
    f: CrawlFile,
    _dir: tempfile::TempDir,
}

impl File {
    fn new() -> File {
        let dir = tempfile::tempdir().unwrap();
        let f = create(dir.path(), "d03b.ospider", config(&FOUR), false);
        File { f, _dir: dir }
    }

    fn put(&self, path: &str, question: &str, version: &str, answer: A) {
        let mut def = library(question);
        def["version"] = json!(version);
        let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
        let (value, status) = match answer {
            S(status) => ("NULL".to_string(), status),
            V(v) if question == QUALITY => {
                let labels = ["unhelpful", "thin", "adequate", "good", "excellent"];
                let level = v.round() as usize;
                let probabilities: Vec<_> = labels
                    .iter()
                    .enumerate()
                    .map(|(i, l)| json!({"label": l, "probability": f64::from(u8::from(i == level))}))
                    .collect();
                let j = json!({
                    "type": "score", "score": v, "level": labels[level], "level_index": level,
                    "confidence": 1.0, "probabilities": probabilities
                });
                (quote(&j.to_string()), "Success")
            }
            V(v) => (
                quote(&json!({"type": "predicate", "probability": v}).to_string()),
                "Success",
            ),
        };
        // Vorlagen (AI-057) tragen den eingesetzten Code (AI-030).
        let params =
            if question.starts_with("language-") && status != "Skipped (no declared language)" {
                ("d03b-de", r#"{"code":"de"}"#)
            } else {
                ("", "{}")
            };
        self.f
            .conn()
            .execute_batch(&format!(
                "INSERT OR IGNORE INTO ai_questions (id, version, definition_json) VALUES ({q}, {v}, {});\n\
                 INSERT INTO ai_answers (url_id, question_id, question_version, params_hash, params_json, answer_json, \
                 source, model, status) VALUES ({}, {q}, {v}, '{}', '{}', {value}, 'decisions-api', 'mock-gpt', {});\n\
                 UPDATE crawl_meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'change_seq';",
                quote(&def.to_string()),
                id(path),
                params.0,
                params.1,
                quote(status),
                q = quote(question),
                v = quote(version),
            ))
            .unwrap();
    }

    fn now(&self, path: &str, question: &str, answer: A) {
        self.put(path, question, &current(question), answer);
    }

    /// Anzahl des Issues `filter` im Issues-Tab (`None` = nicht vorhanden).
    fn issue(&self, cfg: &CrawlConfig, filter: &str) -> Option<u64> {
        Issues::new(cfg)
            .from_counts(&filter_counts(&self.f, cfg).unwrap())
            .into_iter()
            .find(|r| r.filter == filter)
            .map(|r| r.count)
    }

    /// Adressen im Filter des Tabs „AI Decisions“.
    fn rows(&self, cfg: &CrawlConfig, filter: &str) -> Vec<String> {
        let mut q = ViewQuery::new(TAB, filter);
        q.limit = 500;
        let page = query_view(&self.f, cfg, &q).unwrap_or_else(|e| panic!("{filter}: {e:?}"));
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

    /// Issue und Filter nennen genau diese Seiten; ohne Seiten erscheint das Issue nicht.
    #[track_caller]
    fn expect(&self, cfg: &CrawlConfig, issue: &str, paths: &[&str]) {
        let want = (!paths.is_empty()).then_some(paths.len() as u64);
        assert_eq!(self.issue(cfg, issue), want, "{issue}: Anzahl");
        assert_eq!(self.rows(cfg, issue), addresses(paths), "{issue}: Seiten");
    }
}

// spec: AI-041 [M4]
// spec: AI-052 [M4]
// spec: AI-058 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// `below` 1,5 ausschließlich, `true_at` 0,5 einschließlich; das kombinierte Issue verlangt beides zugleich. Eine
// Verweigerung oder ein Fehler einer der beiden Fragen lässt das kombinierte Issue weg, die andere Frage zählt weiter.
#[test]
fn quality_and_ymyl_meet_exactly_at_their_limits() {
    let file = File::new();
    for (path, quality, ymyl) in [
        ("/shop/a", V(1.4999), V(0.5)),
        ("/shop/b", V(1.5), V(0.9)),
        ("/c", V(0.0), V(0.4999)),
        ("/d", V(4.0), V(1.0)),
        ("/e", V(1.2), V(0.97)),
        ("/refusal", V(1.0), S("Refusal")),
        ("/error", S("Refusal"), V(0.9)),
        ("/pending", S("Error: Invalid output"), V(0.9)),
        ("/budget", S("Pending (consent)"), V(0.9)),
        ("/quota", V(1.0), S("Budget exceeded")),
    ] {
        file.now(path, QUALITY, quality);
        file.now(path, YMYL, ymyl);
    }
    let cfg = config(&FOUR);
    let low = ["/c", "/e", "/quota", "/refusal", "/shop/a"];
    file.expect(&cfg, I_QUALITY, &low);
    file.expect(&cfg, I_YMYL, &["/e", "/shop/a"]);
    assert_eq!(
        file.rows(&cfg, "AI Content Quality: Below Threshold"),
        addresses(&low)
    );
    assert_eq!(
        file.rows(&cfg, "AI YMYL: True"),
        addresses(&["/budget", "/d", "/e", "/error", "/pending", "/shop/a", "/shop/b"])
    );
    assert_eq!(file.rows(&cfg, "AI YMYL: False"), addresses(&["/c"]));
}

// spec: AI-041 [M4]
// spec: AI-057 [M4]
// acceptance: independent
// `false` unter 0,5; eine der beiden Fragen genügt, jede Seite zählt einmal. Enthaltungen und Seiten ohne deklarierte
// Sprache sind kein Mangel und verdecken die andere Frage nicht.
#[test]
fn language_mismatch_needs_one_false_answer() {
    let file = File::new();
    let none = S("Skipped (no declared language)");
    for (path, html, hreflang) in [
        ("/shop/a", V(0.4999), V(0.5)),
        ("/shop/b", V(0.5), V(0.5)),
        ("/c", V(0.0), V(0.0)),
        ("/d", S("Refusal"), V(0.1)),
        ("/e", S("Refusal"), S("Refusal")),
        ("/plain", none, V(0.1)),
        ("/refusal", none, none),
        ("/error", V(1.0), none),
        ("/pending", S("Error: Missing answer"), V(0.9)),
    ] {
        file.now(path, LANG_HTML, html);
        file.now(path, LANG_HREFLANG, hreflang);
    }
    file.expect(&config(&FOUR), I_LANG, &["/c", "/d", "/plain", "/shop/a"]);
    file.expect(&config(&[LANG_HTML]), I_LANG, &["/c", "/shop/a"]);
    file.expect(&config(&[LANG_HREFLANG]), I_LANG, &["/c", "/d", "/plain"]);
}

// spec: AI-041 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// „Predicate-Issues verwenden den aktuellen Schwellwert der Frage“, ebenso `below`: nur das Profil ändert sich.
#[test]
fn changed_thresholds_move_all_three_issues() {
    let file = File::new();
    for (path, quality, ymyl, lang) in [
        ("/shop/a", 1.0, 0.7, 0.3),
        ("/shop/b", 2.0, 0.8, 0.6),
        ("/c", 2.5, 0.4, 0.9),
    ] {
        file.now(path, QUALITY, V(quality));
        file.now(path, YMYL, V(ymyl));
        file.now(path, LANG_HTML, V(lang));
    }
    let mut cfg = config(&FOUR);
    file.expect(&cfg, I_QUALITY, &["/shop/a"]);
    file.expect(&cfg, I_YMYL, &["/shop/a"]);
    file.expect(&cfg, I_LANG, &["/shop/a"]);
    let mut set = |id: &str, true_at: Option<f64>, below: Option<f64>| {
        let t = QuestionThresholds {
            true_at,
            below,
            ..QuestionThresholds::default()
        };
        cfg.ai.thresholds.insert(id.into(), t);
    };
    set(QUALITY, None, Some(2.5));
    set(YMYL, Some(0.8), None);
    set(LANG_HTML, Some(0.61), None);
    file.expect(&cfg, I_QUALITY, &["/shop/a", "/shop/b"]);
    file.expect(&cfg, I_YMYL, &["/shop/b"]);
    file.expect(&cfg, I_LANG, &["/shop/a", "/shop/b"]);
}

// spec: AI-031 [M4]
// spec: AI-041 [M4]
// acceptance: independent
// Antworten einer älteren Fragenversion bleiben gültig, bis neu analysiert wird; danach entscheidet nur noch die neue
// Antwort – auch wenn das Modell sie verweigert.
#[test]
fn answers_of_an_older_version_count_until_the_page_is_analysed_again() {
    let file = File::new();
    let all = ["/c", "/d", "/shop/a", "/shop/b"];
    for path in all {
        file.put(path, QUALITY, OLD, V(1.0));
        file.put(path, YMYL, OLD, V(0.9));
        file.put(path, LANG_HTML, OLD, V(0.1));
    }
    let cfg = config(&FOUR);
    for issue in [I_QUALITY, I_YMYL, I_LANG] {
        file.expect(&cfg, issue, &all);
    }
    // Neu analysiert: /shop/a ohne Mangel, /shop/b weiter mangelhaft, /c verweigert; /d behält die alte Antwort.
    for (path, quality, ymyl, lang) in [
        ("/shop/a", V(3.0), V(0.1), V(0.9)),
        ("/shop/b", V(1.0), V(0.9), V(0.1)),
        ("/c", S("Refusal"), S("Refusal"), S("Refusal")),
    ] {
        file.now(path, QUALITY, quality);
        file.now(path, YMYL, ymyl);
        file.now(path, LANG_HTML, lang);
    }
    for issue in [I_QUALITY, I_YMYL, I_LANG] {
        file.expect(&cfg, issue, &["/d", "/shop/b"]);
    }
}

// spec: AI-041 [M4]
// spec: AI-036 [M4]
// spec: AI-058 [M4]
// acceptance: independent
// Abgewählte Fragen: kein Issue (auch nicht mit 0), kein Filter, keine Spalte – obwohl Antworten gespeichert sind. Das
// kombinierte Issue braucht beide Fragen. Bei ausgeschalteter KI bleibt nichts davon übrig.
#[test]
fn nothing_of_a_deselected_question_is_left() {
    let file = File::new();
    for q in FOUR {
        file.now("/shop/a", q, V(0.1));
    }
    file.now("/c", QUALITY, V(1.0));
    file.now("/c", YMYL, V(0.9));
    let questions = [
        (QUALITY, "AI Content Quality"),
        (YMYL, "AI YMYL"),
        (LANG_HTML, "AI Language Matches html lang"),
        (LANG_HREFLANG, "AI Language Matches hreflang"),
    ];
    let check = |cfg: &CrawlConfig, active: &[&str], issues: &[&str]| {
        let counts = filter_counts(&file.f, cfg).unwrap();
        for (id, name) in questions {
            let filters = counts.iter().any(|c| c.filter.starts_with(name));
            assert_eq!(filters, active.contains(&id), "Filter {name}: {active:?}");
            for tab in [TAB, "Internal"] {
                let mut q = ViewQuery::new(tab, "All");
                q.columns = ColumnSelection::All;
                let page = query_view(&file.f, cfg, &q).unwrap();
                let columns = page.columns.iter().any(|c| c.starts_with(name));
                assert_eq!(columns, active.contains(&id), "{tab} {name}: {active:?}");
            }
        }
        let three = [I_QUALITY, I_YMYL, I_LANG];
        let offered: BTreeSet<&str> = counts
            .iter()
            .filter_map(|c| three.into_iter().find(|i| *i == c.filter))
            .collect();
        let want: BTreeSet<&str> = issues.iter().copied().collect();
        assert_eq!(offered, want, "Issue-Filter: {active:?}");
        for i in three {
            assert_eq!(
                file.issue(cfg, i).is_some(),
                want.contains(i),
                "{i}: {active:?}"
            );
        }
    };
    for (active, issues) in [
        (&FOUR[..], &[I_QUALITY, I_YMYL, I_LANG][..]),
        (&[QUALITY], &[I_QUALITY]),
        (&[YMYL], &[]),
        (&[LANG_HTML], &[I_LANG]),
        (&[LANG_HREFLANG], &[I_LANG]),
        (&[YMYL, LANG_HTML], &[I_LANG]),
        (&[], &[]),
    ] {
        check(&config(active), active, issues);
    }
    let mut off = config(&[]);
    off.ai.enabled = false;
    check(&off, &[], &[]);
}
