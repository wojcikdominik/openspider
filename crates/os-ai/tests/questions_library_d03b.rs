//! M4-D03, zweite Etappe (Release 1.2): mitgelieferte Fragen AI-052 Inhaltsqualität, AI-057 Seitensprache mit lokaler
//! Vorprüfung und AI-058 YMYL. Läufe über `DecisionRun` gegen den ai-mock auf der Fixture-Site `tests/fixtures/ai/site/`
//! (|G| = 25, |S| = 22); Antworten in `tests/fixtures/ai/mock-answers.d/d03b.json`.
#[path = "decisions_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};

use os_ai::decisions::exec::{RunControl, RunEnd, RunItem, RunOptions, Selection};
use os_ai::decisions::format::{QuestionDef, QuestionType, ScopeDef, Subject};
use os_ai::decisions::library::bundled;
use os_ai::policy::InputField;
use os_ai::run::items::{forget_superseded, language_is_stored, mark_open};
use os_ai::tasks::suggest::lang;
use os_model::ai::hook::{InputSource, PageAiFields};
use os_store::ai::answers::{self, AnswerRow};
use serde_json::{json, Value};
use support::*;

const HTML_LANG: &str = "language-matches-html-lang";
const HREFLANG: &str = "language-matches-hreflang";
const NO_LANGUAGE: &str = "Skipped (no declared language)";

/// 253 bzw. 246 Zeichen Fließtext.
const GERMAN: &str = "Der Rundweg beginnt am Parkplatz hinter der alten Mühle und führt durch den Wald, bis man nach einer \
    Stunde die Hütte erreicht. Dort gibt es im Sommer frisches Brot und eine Aussicht über das ganze Tal, die sich auch \
    für eine längere Pause lohnt.";
const ENGLISH: &str = "The trail starts at the car park behind the old mill and leads through the forest until you reach the \
    hut after about an hour. In summer they serve fresh bread there, and the view across the whole valley is well worth \
    a longer break for everyone.";

fn lib(id: &str) -> QuestionDef {
    bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == id)
        .unwrap_or_else(|| panic!("Bibliotheksfrage {id} fehlt"))
}

fn inputs(q: &QuestionDef) -> Vec<(InputField, Option<u32>)> {
    q.inputs.iter().map(|i| (i.field, i.max_chars)).collect()
}

fn mock_ids() -> Vec<String> {
    let path = repo_root().join("tests/fixtures/ai/site/manifest.json");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    manifest["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["mock_id"].as_str().unwrap().to_string())
        .collect()
}

fn id_of(mock_id: &str) -> i64 {
    mock_ids().iter().position(|m| m == mock_id).unwrap() as i64 + 1
}

/// Fixture-Site; die einzige Seite mit hreflang (`french`) verweist mit `fr` auf sich selbst.
fn site() -> Vec<RunItem> {
    let mut items = site_items("site");
    let french = items
        .iter_mut()
        .find(|i| i.url_id == id_of("french"))
        .unwrap();
    french.data.hreflang_self = vec!["fr".into()];
    items
}

fn without_check() -> RunOptions {
    RunOptions {
        local_language: None,
        ..RunOptions::default()
    }
}

struct Site {
    env: Env,
    file: os_store::CrawlFile,
    run_id: i64,
    _dir: TempDir,
}

impl Site {
    async fn new(items: &[RunItem], keys: &[&str]) -> Self {
        let env = Env::new(keys).await;
        let dir = TempDir::new("d03b");
        let (file, run_id) = crawl_file(&dir.0, items);
        Self {
            env,
            file,
            run_id,
            _dir: dir,
        }
    }

    async fn run(&self, questions: &[QuestionDef], items: &[RunItem], options: RunOptions) {
        let qs: Vec<_> = questions.iter().cloned().map(active).collect();
        let ledger = support::ledger(self.file.conn(), 5_000_000);
        let report = self
            .env
            .run(
                self.file.conn(),
                self.run_id,
                &qs,
                items,
                &ledger,
                RunControl::new(),
                options,
            )
            .run()
            .await
            .unwrap();
        assert_eq!(report.end, RunEnd::Completed);
    }

    fn rows(&self, q: &QuestionDef) -> BTreeMap<i64, AnswerRow> {
        let mut out = BTreeMap::new();
        let mut stmt = self
            .file
            .conn()
            .prepare("SELECT url_id, params_hash FROM ai_answers WHERE question_id = ?1")
            .unwrap();
        let keys: Vec<(i64, String)> = stmt
            .query_map([&q.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for (url, hash) in keys {
            let row = answers::get(self.file.conn(), url, &q.id, &q.version.to_string(), &hash)
                .unwrap()
                .unwrap();
            assert!(
                out.insert(url, row).is_none(),
                "mehr als ein Eintrag für URL {url}, {}",
                q.id
            );
        }
        out
    }

    fn answer(&self, q: &QuestionDef, mock_id: &str) -> Value {
        let row = self.rows(q).remove(&id_of(mock_id)).unwrap();
        assert!(row.status.starts_with("Success"), "{mock_id}: {row:?}");
        serde_json::from_str(row.answer_json.as_deref().unwrap()).unwrap()
    }

    fn requests(&self) -> usize {
        self.env.mock.posts(DECISIONS).len()
    }

    fn number(&self, sql: &str) -> i64 {
        self.file.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

fn is_true(answer: &Value) -> bool {
    answer["probability"].as_f64().unwrap() >= 0.5
}

// ---------------------------------------------------------------------------------------------------------------
// AI-052

// spec: AI-052
// Fünf Levels in der Reihenfolge der Spec (Index 0–4), Eingaben mit Höchstlänge, Schwellwert `below` 1,5.
#[test]
fn content_quality_has_the_five_levels_in_order() {
    let q = lib("content-quality");
    assert_eq!(
        (q.name.as_str(), q.kind, q.subject),
        ("AI Content Quality", QuestionType::Score, Subject::Page)
    );
    assert_eq!(
        q.values(),
        ["unhelpful", "thin", "adequate", "good", "excellent"]
    );
    assert_eq!(
        inputs(&q),
        [
            (InputField::Url, None),
            (InputField::Title, None),
            (InputField::H1, None),
            (InputField::H2, None),
            (InputField::WordCount, None),
            (InputField::PageText, Some(8000)),
        ]
    );
    let thresholds = serde_json::to_value(&q).unwrap()["thresholds"].clone();
    assert_eq!(thresholds["below"], json!(1.5));
    assert_eq!(q.scope, ScopeDef::default());
}

// spec: AI-052
// Platzhalterseite unter 1,5, alle Werte im Bereich [0, 4]; ein Wert außerhalb ergibt `Error: Invalid output`.
#[tokio::test]
async fn content_quality_scores_the_placeholder_low_and_rejects_scores_out_of_range() {
    let q = lib("content-quality");
    let mut items = site();
    items.push(text_item(90, "Etwas Text. MOCK-ID:d03b-out-of-range"));
    let site = Site::new(&items, &["openai"]).await;
    site.run(std::slice::from_ref(&q), &items, RunOptions::default())
        .await;
    assert!(site.answer(&q, "placeholder")["score"].as_f64().unwrap() < 1.5);
    assert_eq!(site.answer(&q, "health")["score"].as_f64(), Some(1.2));
    let rows = site.rows(&q);
    let mut success = 0;
    for row in rows.values().filter(|r| r.status == "Success") {
        let a: Value = serde_json::from_str(row.answer_json.as_deref().unwrap()).unwrap();
        assert!((0.0..=4.0).contains(&a["score"].as_f64().unwrap()), "{a}");
        success += 1;
    }
    assert_eq!(success, 22);
    assert_eq!(rows[&90].status, "Error: Invalid output");
    assert_eq!(rows[&90].answer_json, None);
}

// ---------------------------------------------------------------------------------------------------------------
// AI-058

// spec: AI-058
#[tokio::test]
async fn ymyl_is_true_for_the_health_guide_and_false_for_products() {
    let q = lib("ymyl");
    assert_eq!(
        (q.name.as_str(), q.kind),
        ("AI YMYL", QuestionType::Predicate)
    );
    assert_eq!(
        inputs(&q),
        [
            (InputField::Url, None),
            (InputField::Title, None),
            (InputField::H1, None),
            (InputField::PageText, Some(3000)),
        ]
    );
    let items = site();
    let site = Site::new(&items, &["openai"]).await;
    site.run(std::slice::from_ref(&q), &items, RunOptions::default())
        .await;
    assert!(is_true(&site.answer(&q, "health")));
    for n in 1..=5 {
        assert!(!is_true(&site.answer(&q, &format!("product-{n}"))), "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-057

// spec: AI-057
#[test]
fn language_questions_are_templates_with_the_declared_code() {
    for (id, name, source) in [
        (HTML_LANG, "AI Language Matches html lang", "html_lang"),
        (HREFLANG, "AI Language Matches hreflang", "hreflang_self"),
    ] {
        let q = lib(id);
        assert_eq!((q.name.as_str(), q.kind), (name, QuestionType::Predicate));
        assert!(q.is_template() && q.instructions.contains("{{code}}"));
        assert_eq!(
            serde_json::to_value(&q.params).unwrap(),
            json!([{"name": "code", "type": "string", "source": source}])
        );
        assert_eq!(
            inputs(&q),
            [
                (InputField::Title, None),
                (InputField::PageText, Some(2000))
            ]
        );
        // Der Sprachcode wird mitgesendet und gehört deshalb zur Einwilligung (AI-018).
        assert!(q.field_set().contains(InputField::from_id(source).unwrap()));
    }
}

// spec: AI-057
// Vorprüfung aus: je Seite mit deklarierter Sprache ein Request; Konflikte `false`, Impressum ohne `lang` übersprungen,
// je Frage genau eine Definition (Vorlage).
#[tokio::test]
async fn without_the_local_check_every_page_with_a_declared_language_is_asked() {
    let (html, href) = (lib(HTML_LANG), lib(HREFLANG));
    let items = site();
    let site = Site::new(&items, &["openai"]).await;
    site.run(std::slice::from_ref(&html), &items, without_check())
        .await;
    assert_eq!(site.requests(), 21, "S ohne Impressum");
    assert!(!is_true(&site.answer(&html, "english")));
    assert!(is_true(&site.answer(&html, "guide-1")));
    let rows = site.rows(&html);
    assert_eq!(rows.len(), 25);
    assert_eq!(rows[&id_of("legal")].status, NO_LANGUAGE);
    assert_eq!(rows[&id_of("noindex")].status, "Skipped (scope)");

    site.run(std::slice::from_ref(&href), &items, without_check())
        .await;
    assert_eq!(site.requests(), 22, "nur die Seite mit hreflang");
    assert!(!is_true(&site.answer(&href, "french")));
    let rows = site.rows(&href);
    assert_eq!(
        rows.values().filter(|r| r.status == NO_LANGUAGE).count(),
        21
    );
    for id in [HTML_LANG, HREFLANG] {
        assert_eq!(
            site.number(&format!(
                "SELECT COUNT(*) FROM ai_questions WHERE id = '{id}'"
            )),
            1
        );
    }
}

// spec: AI-057
// Vorprüfung an (Standard): Requests nur für die Seiten, deren deklarierte Sprache der Detektor nicht mit ≥ 0,95 erkennt;
// die übrigen `true` mit `Source = local-detector`, ohne Modell und ohne Kosten.
#[tokio::test]
async fn the_local_check_answers_clearly_german_pages_without_a_request() {
    let q = lib(HTML_LANG);
    let mut items = site();
    // Die Texte der Fixture-Site sind kürzer als 200 Zeichen; die Ratgeberseiten erhalten hier einen längeren.
    for id in ["guide-1", "guide-2"].map(id_of) {
        let item = items.iter_mut().find(|i| i.url_id == id).unwrap();
        let text = item.data.page_text.as_deref().unwrap();
        item.data.page_text = Some(format!("{GERMAN} {text}"));
    }
    let clear: BTreeSet<i64> = items
        .iter()
        .filter(|i| i.indexable && i.status_code == Some(200) && i.data.html_lang.is_some())
        .filter(|i| {
            let text = i.data.page_text.as_deref().unwrap();
            text.chars().count() >= 200 && lang::detect(text, 0.95).as_deref() == Some("de")
        })
        .map(|i| i.url_id)
        .collect();
    assert_eq!(clear, BTreeSet::from(["guide-1", "guide-2"].map(id_of)));
    let site = Site::new(&items, &["openai"]).await;
    site.run(std::slice::from_ref(&q), &items, RunOptions::default())
        .await;
    assert_eq!(site.requests(), 21 - clear.len());
    let rows = site.rows(&q);
    for (id, row) in &rows {
        let local = row.source.as_deref() == Some("local-detector");
        assert_eq!(local, clear.contains(id), "{row:?}");
        if local {
            assert_eq!((row.status.as_str(), &row.model), ("Success", &None));
            assert_eq!(row.request_id, None);
            let a: Value = serde_json::from_str(row.answer_json.as_deref().unwrap()).unwrap();
            assert!(is_true(&a));
        }
    }
    assert!(!is_true(&site.answer(&q, "english")));

    // Neue Analyse aller Einträge: Ergebnisse gleich, kein weiterer Request.
    let sent = site.requests();
    let all = RunOptions {
        selection: Selection::All,
        ..RunOptions::default()
    };
    site.run(std::slice::from_ref(&q), &items, all).await;
    assert_eq!(site.requests(), sent);
    assert_eq!(site.rows(&q).len(), 25);
}

// spec: AI-057
// Die Vorprüfung ist lokal: ohne verbundenen Anbieter sind eindeutige Seiten trotzdem beantwortet. Eine Benutzerkopie
// kann die Frage umkehren und wird deshalb immer gestellt.
#[tokio::test]
async fn the_local_check_needs_no_provider_and_skips_user_copies() {
    let mut item = text_item(1, "");
    item.data.html_lang = Some("de".into());
    item.data.page_text = Some(GERMAN.into());
    let items = [item];
    let q = lib(HTML_LANG);
    let site = Site::new(&items, &[]).await;
    site.run(std::slice::from_ref(&q), &items, RunOptions::default())
        .await;
    assert_eq!(site.rows(&q)[&1].source.as_deref(), Some("local-detector"));

    let mut copy = q.clone();
    copy.id = format!("{HTML_LANG}-custom");
    copy.name = "My Language Check".into();
    let site = Site::new(&items, &["openai"]).await;
    site.run(std::slice::from_ref(&copy), &items, RunOptions::default())
        .await;
    assert_eq!(site.requests(), 1);
}

// spec: AI-057
// `de-AT` und `de`: gleicher eingesetzter Code, gleicher Cache-Eintrag. Ungültige Angaben gelten als nicht deklariert.
#[tokio::test]
async fn regional_codes_share_the_cache_entry_of_the_primary_language() {
    let page = |id: i64, code: &str| {
        let mut item = text_item(id, "Seite 7");
        item.data.title = Some("Seite 7".into());
        item.data.html_lang = Some(code.into());
        item
    };
    let items = [page(1, "de"), page(2, "de-AT"), page(3, "deutsch, bitte")];
    let q = lib(HTML_LANG);
    let site = Site::new(&items, &["openai"]).await;
    for item in &items {
        site.run(
            std::slice::from_ref(&q),
            std::slice::from_ref(item),
            without_check(),
        )
        .await;
    }
    let rows = site.rows(&q);
    assert_eq!(rows[&1].params_json, r#"{"code":"de"}"#);
    assert_eq!(rows[&2].params_hash, rows[&1].params_hash);
    assert_eq!(rows[&2].status, "Success (cached)");
    assert_eq!(rows[&3].status, NO_LANGUAGE);
    assert_eq!(site.number("SELECT COUNT(*) FROM ai_cache"), 1);
    assert_eq!(site.requests(), 1);
}

// spec: AI-057
// spec: AI-020
// Offene Einträge aus dem Crawl tragen denselben Schlüssel wie der spätere Lauf: je (URL, Frage) bleibt es bei einer Zeile.
#[tokio::test]
async fn entries_left_open_by_the_crawl_are_continued_by_the_run() {
    let questions = [lib(HTML_LANG), lib(HREFLANG)];
    let items = site();
    let pages: Vec<PageAiFields> = items
        .iter()
        .map(|i| PageAiFields {
            url_id: i.url_id,
            url: i.data.url.clone(),
            content_class: i.content_class.clone(),
            status_code: i.status_code,
            indexable: i.indexable,
            title: i.data.title.clone(),
            meta_description: i.data.meta_description.clone(),
            h1: i.data.h1.clone(),
            h2: Vec::new(),
            page_text: i.data.page_text.clone(),
            word_count: i.data.word_count,
            html_lang: i.data.html_lang.clone(),
            hreflang_self: i.data.hreflang_self.clone(),
            structured_data_types: None,
            images: Vec::new(),
            source: InputSource::Stored,
        })
        .collect();
    let site = Site::new(&items, &["openai"]).await;
    let active: Vec<_> = questions.iter().cloned().map(active).collect();
    mark_open(site.file.conn(), &active, &pages).unwrap();
    for q in &questions {
        assert_eq!(site.rows(q).len(), 25);
    }
    site.run(&questions, &items, RunOptions::default()).await;
    for q in &questions {
        let rows = site.rows(q);
        assert_eq!(rows.len(), 25);
        assert!(rows.values().all(|r| !r.status.starts_with("Pending")));
    }
}

// spec: AI-057
// Zehn Texte: erkannte Sprache und Konfidenz-Klasse wie in `expected.json`, bei jeder Wiederholung gleich.
// Beim Mischtext (de, en, fr) hält `language` nur fest, was der Detektor wählt; maßgeblich ist die Klasse < 0,95.
#[test]
fn the_detector_matches_the_expected_samples() {
    let dir = repo_root().join("tests/fixtures/ai/lang-samples");
    let expected: BTreeMap<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("expected.json")).unwrap()).unwrap();
    assert_eq!(expected.len(), 10);
    for (name, want) in &expected {
        let text = std::fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
        for _ in 0..2 {
            let got = json!({
                "language": lang::detect(&text, 0.0),
                "confident": lang::detect(&text, 0.95).is_some(),
            });
            assert_eq!(&got, want, "{name}");
        }
        let code = want["language"].as_str().unwrap();
        assert_eq!(
            lang::confirms(&text, code, 0.95),
            want["confident"] == json!(true),
            "{name}"
        );
        assert!(!lang::confirms(&text, "nl", 0.0), "{name}");
    }
}

// spec: AI-057
// Nachtrag 27.12.2026: unter 200 Zeichen nie lokal; ein Text, dessen Hälften verschiedene Sprachen haben, geht an das Modell,
// auch wenn der Detektor im Ganzen sicher ist.
#[test]
fn the_local_check_needs_enough_text_in_one_language() {
    assert!(lang::clearly(GERMAN, "de", 0.95));
    assert!(lang::clearly(ENGLISH, "en", 0.95));
    assert!(!lang::clearly(GERMAN, "en", 0.95));

    let cut = |n: usize| GERMAN.chars().take(n).collect::<String>();
    assert!(lang::confirms(&cut(199), "de", 0.95));
    assert!(!lang::clearly(&cut(199), "de", 0.95));
    // Leerraum zählt nicht als Text.
    assert!(!lang::clearly(&cut(150).replace(' ', "   "), "de", 0.95));

    // Erst deutsch, dann gleich viel Englisch: Im Ganzen ist der Detektor sicher, erst die Hälften zeigen den Mischtext.
    let mixed = format!("{GERMAN} {GERMAN} {ENGLISH} {ENGLISH}");
    assert!(lang::confirms(&mixed, "de", 0.95));
    assert!(!lang::clearly(&mixed, "de", 0.95) && !lang::clearly(&mixed, "en", 0.95));
}

// spec: AI-057
// Neuer Lauf nach einem Sprachwechsel: Es bleibt nur der Eintrag zur aktuellen Sprache, in beide Richtungen; andere Fragen
// und Seiten ohne Sprachwechsel behalten ihre Einträge.
#[test]
fn a_run_forgets_the_entries_of_the_former_language() {
    let q = active(lib(HTML_LANG));
    let other = active(lib("ymyl"));
    let page = |url_id: i64, code: &str| PageAiFields {
        url_id,
        html_lang: Some(code.into()),
        source: InputSource::Derived,
        content_class: "html".into(),
        status_code: Some(200),
        indexable: true,
        ..PageAiFields::default()
    };
    let items = [text_item(1, "a"), text_item(2, "b")];
    let dir = TempDir::new("d03b-switch");
    let (file, _) = crawl_file(&dir.0, &items);
    let questions = [q, other];
    let codes = || -> Vec<(i64, String)> {
        let mut stmt = file
            .conn()
            .prepare(
                "SELECT url_id, json_extract(params_json, '$.code') FROM ai_answers \
                 WHERE question_id = 'language-matches-html-lang' ORDER BY 1, 2",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    };
    let mut before = "de";
    mark_open(file.conn(), &questions, &[page(1, "de"), page(2, "de")]).unwrap();
    for now in ["en", "de"] {
        let pages = [page(1, now), page(2, "de")];
        mark_open(file.conn(), &questions, &pages).unwrap();
        let both = BTreeSet::from([before, now]);
        assert_eq!(codes().len(), both.len() + 1);
        assert_eq!(
            forget_superseded(file.conn(), &questions, &pages).unwrap(),
            1
        );
        assert_eq!(codes(), [(1, now.to_string()), (2, "de".to_string())]);
        before = now;
    }
    let ymyl: i64 = file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = 'ymyl'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ymyl, 2);
}

// spec: AI-057
// Fällt die hreflang-Angabe beim Neu-Crawlen ganz weg, bleibt nur der Eintrag ohne Code. Speichert der Crawl hreflang nicht,
// ist das Fehlen keine Aussage: Der vorhandene Eintrag bleibt.
#[test]
fn a_run_forgets_the_entry_when_hreflang_is_gone_and_would_be_stored() {
    let questions = [active(lib(HREFLANG))];
    let page = |codes: &[&str]| PageAiFields {
        url_id: 1,
        hreflang_self: codes.iter().map(|c| c.to_string()).collect(),
        source: InputSource::Stored,
        content_class: "html".into(),
        status_code: Some(200),
        indexable: true,
        ..PageAiFields::default()
    };
    for (stored, want) in [(true, 0), (false, 1)] {
        let dir = TempDir::new("d03b-hreflang-gone");
        let (file, _) = crawl_file(&dir.0, &[text_item(1, "a")]);
        mark_open(file.conn(), &questions, &[page(&["en"])]).unwrap();
        let mut cfg = os_model::CrawlConfig::default();
        cfg.spider.hreflang.store = stored;
        let asked: Vec<_> = questions
            .iter()
            .filter(|q| language_is_stored(&q.def, &cfg))
            .cloned()
            .collect();
        forget_superseded(file.conn(), &asked, &[page(&[])]).unwrap();
        mark_open(file.conn(), &questions, &[page(&[])]).unwrap();
        let count = |json: &str| -> i64 {
            file.conn()
                .query_row(
                    "SELECT COUNT(*) FROM ai_answers WHERE params_json = ?1",
                    [json],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(count("{}"), 1, "{stored}");
        assert_eq!(count(r#"{"code":"en"}"#), want, "{stored}");
    }
}
