//! M4-D03, zweite Etappe: Die Issues aus AI-041 zu den mitgelieferten Fragen AI-052, AI-057 und AI-058 auf einer
//! synthetischen Crawl-Datei mit fünf Seiten und gespeicherten Antworten.
#[path = "framework_common.rs"]
mod fixture;

use os_analyze::issues::Issues;
use os_analyze::views;
use os_model::CrawlConfig;
use os_store::CrawlFile;
use serde_json::{json, Value};

const QUALITY: &str = "content-quality";
const YMYL: &str = "ymyl";
const HTML_LANG: &str = "language-matches-html-lang";
const HREFLANG: &str = "language-matches-hreflang";

fn system(id: &str) -> Value {
    let path = format!(
        "{}/../../resources/ai/questions/library/{id}.question.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn cfg(active: &[&str]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg
}

fn world(dir: &std::path::Path) -> CrawlFile {
    let (_, file) = fixture::create(dir, "library-issues.ospider", 43);
    let rows: Vec<_> = (1..=5)
        .map(|i| {
            fixture::row(i, &format!("https://site.test/p{i}"))
                .int("status_code", 200)
                .text("content_class", "HTML")
                .text("indexability", "Indexable")
        })
        .collect();
    fixture::insert(&file, &rows);
    for id in [QUALITY, YMYL, HTML_LANG, HREFLANG] {
        file.conn()
            .execute(
                "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', ?2)",
                rusqlite::params![id, system(id).to_string()],
            )
            .unwrap();
    }
    file
}

/// Antwort einer Seite; `code` = eingesetzter Sprachcode einer Vorlage.
fn answer(file: &CrawlFile, url: i64, id: &str, code: &str, source: &str, value: Option<Value>) {
    let (hash, params, status) = match (code, &value) {
        ("", None) => (String::new(), "{}".into(), "Skipped (no declared language)"),
        ("", Some(_)) => (String::new(), "{}".to_string(), "Success"),
        _ => (
            format!("hash-{code}"),
            json!({ "code": code }).to_string(),
            "Success",
        ),
    };
    file.conn()
        .execute(
            "INSERT INTO ai_answers(url_id, question_id, question_version, params_hash, params_json, answer_json, source, status) \
             VALUES(?1, ?2, '1.0.0', ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![url, id, hash, params, value.map(|v| v.to_string()), source, status],
        )
        .unwrap();
}

/// Aktuell deklarierte Sprachen einer Seite, wie sie ein (Neu-)Crawl ablegt.
fn declare(file: &CrawlFile, url: i64, html_lang: Option<&str>, hreflang: &[&str]) {
    let c = file.conn();
    c.execute(
        "INSERT OR REPLACE INTO page_ai_inputs(url_id, body, html_lang) VALUES(?1, x'00', ?2)",
        rusqlite::params![url, html_lang],
    )
    .unwrap();
    c.execute("DELETE FROM hreflang WHERE url_id = ?1", [url])
        .unwrap();
    for (n, code) in hreflang.iter().enumerate() {
        c.execute(
            "INSERT INTO hreflang(url_id, source, position, code_raw, code_norm, code_valid, href_raw, url, target_id, in_head) \
             VALUES(?1, 'html', ?2, ?3, ?3, 1, 'x', 'x', ?1, 1)",
            rusqlite::params![url, n as i64, code],
        )
        .unwrap();
    }
}

/// `params_json` der maßgeblichen Antwort je Seite; `None` = offen.
fn picked(file: &CrawlFile, cfg: &CrawlConfig, id: &str) -> Vec<Option<String>> {
    let q = os_analyze::tabs::ai_decisions::active_for_file(cfg, file)
        .into_iter()
        .find(|q| q.id == id)
        .unwrap();
    let sql = format!(
        "SELECT {} FROM urls u ORDER BY u.id",
        q.pick("json_extract(a.params_json, '$.code')")
    );
    let mut stmt = file.conn().prepare(&sql).unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

fn predicate(p: f64) -> Option<Value> {
    Some(json!({"type": "predicate", "probability": p}))
}

fn quality(file: &CrawlFile) {
    for (url, score) in [(1, 0.25), (2, 1.2), (3, 1.5), (4, 2.4)] {
        let value =
            json!({"type": "score", "score": score, "confidence": 0.8, "probabilities": []});
        answer(file, url, QUALITY, "", "decisions-api", Some(value));
    }
}

/// Zähler des Issues `filter`; `None`, wenn es das Issue nicht gibt.
fn issue(file: &CrawlFile, cfg: &CrawlConfig, filter: &str) -> Option<u64> {
    let counts = views::filter_counts(file, cfg).unwrap();
    Issues::new(cfg)
        .from_counts(&counts)
        .into_iter()
        .find(|r| r.tab == "AI Decisions" && r.filter == filter)
        .map(|r| r.count)
}

// spec: AI-041
// spec: AI-057
// `false` einer der beiden Sprachfragen genügt, jede Seite zählt einmal; lokal bestätigte und übersprungene nicht.
#[test]
fn language_mismatch_counts_pages_of_both_language_questions_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    declare(&file, 1, Some("de"), &["x-default", "de"]);
    declare(&file, 2, Some("de-AT"), &["fr-FR"]);
    declare(&file, 3, Some("en"), &[]);
    declare(&file, 4, None, &[]);
    answer(&file, 1, HTML_LANG, "de", "decisions-api", predicate(0.03));
    answer(&file, 1, HREFLANG, "de", "decisions-api", predicate(0.05));
    answer(&file, 2, HTML_LANG, "de", "local-detector", predicate(1.0));
    answer(&file, 2, HREFLANG, "fr", "decisions-api", predicate(0.04));
    answer(&file, 3, HTML_LANG, "en", "local-detector", predicate(1.0));
    answer(&file, 4, HTML_LANG, "", "", None);
    let name = "Language Mismatch (AI)";
    assert_eq!(issue(&file, &cfg(&[HTML_LANG, HREFLANG]), name), Some(2));
    assert_eq!(issue(&file, &cfg(&[HTML_LANG]), name), Some(1));
    assert_eq!(issue(&file, &cfg(&[YMYL]), name), None);
}

// spec: AI-057
// spec: AI-041
// Nachtrag 27.12.2026: Es gilt nur die Antwort zur aktuell deklarierten Sprache, gleich in welcher Richtung sie wechselt; gibt
// es keine, ist die Seite offen. Beide Lesewege (eine bzw. mehrere gespeicherte Versionen der Frage).
#[test]
fn only_the_answer_for_the_currently_declared_language_counts() {
    let name = "Language Mismatch (AI)";
    for (id, versions) in [(HTML_LANG, 1), (HREFLANG, 1), (HTML_LANG, 2), (HREFLANG, 2)] {
        let dir = tempfile::tempdir().unwrap();
        let file = world(dir.path());
        if versions == 2 {
            file.conn()
                .execute(
                    "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '0.9.0', ?2)",
                    rusqlite::params![id, system(id).to_string()],
                )
                .unwrap();
        }
        let cfg = cfg(&[id]);
        // Deutscher Text: mit `de` richtig, mit `en` falsch deklariert.
        answer(&file, 1, id, "de", "decisions-api", predicate(0.97));
        answer(&file, 1, id, "en", "decisions-api", predicate(0.02));
        for (code, mismatch) in [("de", 0), ("en-GB", 1), ("de-AT", 0)] {
            declare(&file, 1, Some(code), &[code]);
            assert_eq!(picked(&file, &cfg, id)[0].as_deref(), Some(&code[..2]));
            assert_eq!(
                issue(&file, &cfg, name).unwrap_or(0),
                mismatch,
                "{id} {code}"
            );
        }
        // Noch keine Antwort zur neuen Sprache bzw. keine (gültige) Sprache mehr: offen, kein Issue.
        for code in ["fr", "de_DE", "und"] {
            declare(&file, 1, Some(code), &[code]);
            assert_eq!(picked(&file, &cfg, id)[0], None, "{id} {code}");
            assert_eq!(issue(&file, &cfg, name), None, "{id} {code}");
        }
    }
}

// spec: AI-057
// Ohne gespeicherte KI-Eingaben bzw. ohne gespeicherte hreflang-Angaben ist die aktuelle Sprache nicht nachlesbar: Die
// vorhandene Antwort gilt weiter. Fragen ohne Sprachparameter haben keine Bedingung.
#[test]
fn answers_stay_when_the_declared_language_is_not_stored() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    let mut cfg = cfg(&[HTML_LANG, HREFLANG, YMYL]);
    answer(&file, 1, HTML_LANG, "de", "decisions-api", predicate(0.97));
    answer(&file, 1, HREFLANG, "de", "decisions-api", predicate(0.97));
    assert_eq!(picked(&file, &cfg, HTML_LANG)[0].as_deref(), Some("de"));
    assert_eq!(picked(&file, &cfg, HREFLANG)[0], None);
    cfg.spider.hreflang.store = false;
    assert_eq!(picked(&file, &cfg, HREFLANG)[0].as_deref(), Some("de"));

    let ymyl = os_analyze::tabs::ai_decisions::active(&cfg)
        .into_iter()
        .find(|q| q.id == YMYL)
        .unwrap();
    assert_eq!(ymyl.current(), None);
    // Vorlage, deren Wert der Aufrufer füllt: keine Bindung an die Sprache der Seite.
    let mut filled = system(HTML_LANG);
    filled["params"][0]["source"] = json!("task");
    let filled = os_analyze::tabs::ai_decisions::parse_definition(&filled, None).unwrap();
    assert_eq!(filled.current(), None);
}

// spec: AI-057
// spec: AI-040
// spec: AI-041
// Die Datei enthält gar keine hreflang-Angaben, der Crawl speichert sie aber: Die alte Antwort gilt nirgends mehr, weder in
// Issue, Filter und Spalten noch in der Segmentregel. Werden Angaben nicht gespeichert, gilt sie überall.
#[test]
fn without_any_hreflang_the_old_answer_counts_nowhere() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    answer(&file, 1, HREFLANG, "de", "decisions-api", predicate(0.02));
    let column = "AI Language Matches hreflang";
    let mut cfg = cfg(&[HREFLANG]);
    cfg.segments.list = vec![os_model::SegmentConfig {
        name: "Wrong language".into(),
        color: "#336699".into(),
        groups: vec![os_model::SegmentGroup {
            conditions: vec![os_model::SegmentCondition {
                field: column.into(),
                op: os_model::SegmentOp::Equals,
                value: "false".into(),
            }],
        }],
    }];
    let mut fingerprints = Vec::new();
    for (store, pages) in [(true, 0), (false, 1)] {
        cfg.spider.hreflang.store = store;
        let name = "Language Mismatch (AI)";
        assert_eq!(issue(&file, &cfg, name).unwrap_or(0), pages, "{store}");
        for filter in [name.to_string(), format!("{column}: False")] {
            let view = views::ViewQuery::new("AI Decisions", &filter);
            let total = views::query_view(&file, &cfg, &view).unwrap().total;
            assert_eq!(total, pages, "{store} {filter}");
        }
        let mut view = views::ViewQuery::new("Internal", "All");
        view.columns = views::ColumnSelection::Named(vec![column.into()]);
        let rows = views::query_view(&file, &cfg, &view).unwrap().rows;
        let filled = rows
            .iter()
            .filter(|r| matches!(r[0], os_model::Value::Bool(_)))
            .count();
        assert_eq!(filled as u64, pages, "{store}: {rows:?}");
        let preview =
            os_analyze::segments::preview(&file, &cfg, &os_model::CancelToken::new()).unwrap();
        assert_eq!(preview.segments[0].len(), pages, "{store}: Segment");
        file.set_config(&cfg).unwrap();
        let snapshot = os_analyze::segments::live_snapshot(&file, 0).unwrap();
        fingerprints.push(snapshot.unwrap().fingerprint);
    }
    assert_ne!(
        fingerprints[0], fingerprints[1],
        "Zuordnung wird neu berechnet"
    );
}

// spec: AI-041
// spec: AI-052
// Schwellwert der mitgelieferten Frage: unter 1,5 (1,5 selbst nicht); gleich dem Filter `Below Threshold`.
#[test]
fn low_content_quality_uses_the_threshold_of_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    quality(&file);
    let cfg = cfg(&[QUALITY]);
    assert_eq!(issue(&file, &cfg, "Low Content Quality (AI)"), Some(2));
    let view = views::ViewQuery::new("AI Decisions", "AI Content Quality: Below Threshold");
    assert_eq!(views::query_view(&file, &cfg, &view).unwrap().total, 2);
}

// spec: AI-041
// spec: AI-058
// Nur YMYL-Seiten mit niedriger Qualität; ohne aktive Frage AI-052 gibt es das Issue nicht.
#[test]
fn ymyl_with_low_quality_needs_both_questions() {
    let dir = tempfile::tempdir().unwrap();
    let file = world(dir.path());
    quality(&file);
    for (url, p) in [(1, 0.05), (2, 0.95), (4, 0.95), (5, 0.95)] {
        answer(&file, url, YMYL, "", "decisions-api", predicate(p));
    }
    let name = "YMYL With Low Content Quality (AI)";
    assert_eq!(issue(&file, &cfg(&[YMYL, QUALITY]), name), Some(1));
    assert_eq!(issue(&file, &cfg(&[YMYL]), name), None);
}
