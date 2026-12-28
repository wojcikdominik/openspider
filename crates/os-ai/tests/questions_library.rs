//! M4-D03 (1.1-Etappe, K4-18): mitgelieferte Decision-Fragen der Bibliothek (08 Abschnitt C) – AI-050 Seitentyp,
//! AI-051 Suchintention, AI-053 Soft-404 und Platzhalter, AI-054 Title passt zum Inhalt, AI-055 Meta Description passt
//! zum Inhalt. Die Fragen liegen als Datendateien unter `resources/ai/questions/library/`; jede Frage läuft hier über
//! die Decision-Engine (`DecisionRun`, Decisions API des ai-mock) auf der Fixture-Site `tests/fixtures/ai/site/`
//! (|G| = 25, |S| = 22, Kennungen 1 … 25 in Manifest-Reihenfolge). Die erwarteten Antworten stehen im Fragment
//! `tests/fixtures/ai/mock-answers.d/d03.json` (Produktseite 1 / Seitentyp aus `base.json`).
//!
//! Spalten, Filter und Issues (AI-036, AI-037, AI-041) baut M4-D02a bzw. M4-D04; bis dahin leiten diese Tests Wert und
//! Filterzugehörigkeit aus den gespeicherten Antworten (`ai_answers`) mit den Standardwerten aus AI-037 ab (`true_at`
//! 0,5, `low_confidence_below` 0,6) – die Bibliotheksfragen setzen keine `thresholds` (AI-030, Nachtrag K4-45).
#[path = "decisions_support.rs"]
mod support;

use std::collections::BTreeMap;

use os_ai::decisions::exec::{RunControl, RunEnd, RunItem, RunOptions};
use os_ai::decisions::format::{QuestionDef, QuestionType, Scope, ScopeDef, Subject};
use os_ai::decisions::library::{load_dir, Library, FILE_SUFFIX};
use os_ai::policy::InputField;
use os_ai::tasks::suggest::Element;
use serde_json::Value;
use support::*;

/// Verzeichnis der mitgelieferten Fragen.
const LIBRARY: &str = "resources/ai/questions/library";
/// AI-037: `true_at` (Standard).
const TRUE_AT: f64 = 0.5;
/// AI-037: `low_confidence_below` (Standard).
const LOW_CONFIDENCE_BELOW: f64 = 0.6;
/// Die Fragen der 1.1-Etappe (`release_split["1.1"]` von M4-D03).
const IDS: [&str; 5] = [
    "page-type",
    "search-intent",
    "soft-404",
    "title-matches-content",
    "meta-description-matches-content",
];
/// Bildfrage AI-056 (ab 1.2).
const ALT_TEXT: &str = "alt-text-describes-image";
/// Vorlagen zur Seitensprache AI-057 (ab 1.2).
const LANGUAGE: [&str; 2] = ["language-matches-html-lang", "language-matches-hreflang"];
/// Inhaltsqualität AI-052 (ab 1.2), mit `thresholds.below`.
const QUALITY: &str = "content-quality";
/// YMYL AI-058 (ab 1.2).
const YMYL: &str = "ymyl";
/// Die drei URLs der Fixture-Site außerhalb von S (noindex 200, 404, 301).
const OUTSIDE_S: [&str; 3] = ["noindex", "error", "redirect"];

/// Erwartete Seitentypen laut Mock je Seite aus S (MOCK-ID → Wert).
const PAGE_TYPES: [(&str, &str); 22] = [
    ("home", "homepage"),
    ("category-1", "category"),
    ("category-2", "category"),
    ("category-3", "category"),
    ("product-1", "product"),
    ("product-2", "product"),
    ("product-3", "product"),
    ("product-4", "product"),
    ("product-5", "product"),
    ("guide-1", "article"),
    ("guide-2", "article"),
    ("guide-3", "article"),
    ("health", "article"),
    ("contact", "contact"),
    ("legal", "legal"),
    ("soft-404", "error"),
    ("placeholder", "error"),
    ("wrong-title", "other"),
    ("wrong-description", "other"),
    ("english", "article"),
    ("french", "article"),
    ("search", "search-results"),
];

/// Erwartete Suchintentionen laut Mock je Seite aus S (MOCK-ID → Wert).
const INTENTS: [(&str, &str); 22] = [
    ("home", "navigational"),
    ("category-1", "commercial"),
    ("category-2", "commercial"),
    ("category-3", "commercial"),
    ("product-1", "transactional"),
    ("product-2", "transactional"),
    ("product-3", "transactional"),
    ("product-4", "transactional"),
    ("product-5", "transactional"),
    ("guide-1", "informational"),
    ("guide-2", "informational"),
    ("guide-3", "informational"),
    ("health", "informational"),
    ("contact", "navigational"),
    ("legal", "navigational"),
    ("soft-404", "unclear"),
    ("placeholder", "unclear"),
    ("wrong-title", "commercial"),
    ("wrong-description", "commercial"),
    ("english", "informational"),
    ("french", "informational"),
    ("search", "commercial"),
];

// ---------------------------------------------------------------------------------------------------------------
// Hilfen

fn library() -> Vec<QuestionDef> {
    load_dir(&repo_root().join(LIBRARY)).unwrap_or_else(|e| panic!("{LIBRARY}: {e:?}"))
}

fn lib(id: &str) -> QuestionDef {
    library()
        .into_iter()
        .find(|q| q.id == id)
        .unwrap_or_else(|| panic!("Bibliotheksfrage {id} fehlt"))
}

/// MOCK-IDs der Fixture-Site in Manifest-Reihenfolge (Kennung = Index + 1, wie `site_items`).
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

fn url_id(mock_id: &str) -> i64 {
    mock_ids()
        .iter()
        .position(|m| m == mock_id)
        .unwrap_or_else(|| panic!("MOCK-ID {mock_id} nicht im Manifest")) as i64
        + 1
}

/// Ein Lauf der Fragen `questions` über `items` gegen den ai-mock (OpenAI verbunden → Decisions API).
struct Site {
    env: Env,
    file: os_store::CrawlFile,
    _dir: TempDir,
}

impl Site {
    async fn run(questions: &[QuestionDef], items: &[RunItem]) -> Self {
        let env = Env::new(&["openai"]).await;
        let dir = TempDir::new("d03");
        let (file, run) = crawl_file(&dir.0, items);
        let qs: Vec<_> = questions.iter().cloned().map(active).collect();
        let ledger = support::ledger(file.conn(), 5_000_000);
        let report = env
            .run(
                file.conn(),
                run,
                &qs,
                items,
                &ledger,
                RunControl::new(),
                RunOptions::default(),
            )
            .run()
            .await
            .unwrap();
        assert_eq!(report.end, RunEnd::Completed);
        Self {
            env,
            file,
            _dir: dir,
        }
    }

    async fn fixture(questions: &[QuestionDef]) -> Self {
        Self::run(questions, &site_items("site")).await
    }

    fn row(&self, url_id: i64, q: &QuestionDef) -> os_store::ai::answers::AnswerRow {
        os_store::ai::answers::get(self.file.conn(), url_id, &q.id, &q.version.to_string(), "")
            .unwrap()
            .unwrap_or_else(|| panic!("kein Eintrag {url_id}/{}", q.id))
    }

    fn status(&self, mock_id: &str, q: &QuestionDef) -> String {
        self.row(url_id(mock_id), q).status
    }

    fn answer(&self, mock_id: &str, q: &QuestionDef) -> Value {
        let row = self.row(url_id(mock_id), q);
        assert_eq!(row.status, "Success", "{mock_id}/{}", q.id);
        serde_json::from_str(row.answer_json.as_deref().unwrap()).unwrap()
    }

    /// Gewählter Wert einer `choice`-Frage.
    fn choice(&self, mock_id: &str, q: &QuestionDef) -> String {
        self.answer(mock_id, q)["choice"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// `<Q>` einer `predicate`-Frage nach AI-037 (Wahrscheinlichkeit ≥ `true_at`).
    fn predicate(&self, mock_id: &str, q: &QuestionDef) -> bool {
        self.probability(mock_id, q) >= TRUE_AT
    }

    fn probability(&self, mock_id: &str, q: &QuestionDef) -> f64 {
        self.answer(mock_id, q)["probability"].as_f64().unwrap()
    }

    fn counts(&self, q: &QuestionDef) -> BTreeMap<String, u64> {
        support::counts(self.file.conn(), q)
    }

    /// Bodies der Decisions-Requests.
    fn bodies(&self) -> Vec<String> {
        self.env
            .mock
            .posts(DECISIONS)
            .into_iter()
            .map(|r| r.body)
            .collect()
    }

    /// Requests, deren Eingabe die Seite `mock_id` enthält.
    fn requests_for(&self, mock_id: &str) -> usize {
        let marker = format!("MOCK-ID:{mock_id}\"");
        let marker_nl = format!("MOCK-ID:{mock_id}\\n");
        let marker_sp = format!("MOCK-ID:{mock_id} ");
        self.bodies()
            .iter()
            .filter(|b| b.contains(&marker) || b.contains(&marker_nl) || b.contains(&marker_sp))
            .count()
    }

    /// Filterzähler einer `choice`-Frage im Format der Golden-Datei (`Filter,Count`; je Wert in der Reihenfolge der
    /// Definition `<Q>: <value>`, danach `<Q>: Low Confidence`).
    fn choice_filter_csv(&self, q: &QuestionDef) -> String {
        let mut per_value: BTreeMap<String, u64> = BTreeMap::new();
        let mut low = 0;
        for id in mock_ids() {
            let row = self.row(url_id(&id), q);
            if !row.status.starts_with("Success") {
                continue;
            }
            let a: Value = serde_json::from_str(row.answer_json.as_deref().unwrap()).unwrap();
            *per_value
                .entry(a["choice"].as_str().unwrap().to_string())
                .or_default() += 1;
            if a["confidence"].as_f64().unwrap() < LOW_CONFIDENCE_BELOW {
                low += 1;
            }
        }
        let mut csv = String::from("Filter,Count\n");
        for c in q.choices.as_ref().unwrap() {
            let n = per_value.get(&c.value).copied().unwrap_or(0);
            csv.push_str(&format!("{}: {},{n}\n", q.name, c.value));
        }
        csv.push_str(&format!("{}: Low Confidence,{low}\n", q.name));
        csv
    }
}

fn golden(name: &str) -> String {
    std::fs::read_to_string(repo_root().join("tests/golden/ai").join(name))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .replace("\r\n", "\n")
}

/// Summe der Wert-Filterzähler einer Golden-Datei (ohne `Low Confidence`).
fn value_sum(csv: &str) -> u64 {
    csv.lines()
        .skip(1)
        .filter(|l| !l.contains(": Low Confidence,"))
        .map(|l| l.rsplit(',').next().unwrap().parse::<u64>().unwrap())
        .sum()
}

fn values(q: &QuestionDef) -> Vec<&str> {
    q.choices
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| c.value.as_str())
        .collect()
}

fn fields(q: &QuestionDef) -> Vec<(InputField, Option<u32>)> {
    q.inputs.iter().map(|i| (i.field, i.max_chars)).collect()
}

fn page_text(max: u32) -> (InputField, Option<u32>) {
    (InputField::PageText, Some(max))
}

// ---------------------------------------------------------------------------------------------------------------
// Bibliothek

// spec: AI-050
// spec: AI-051
// spec: AI-053
// spec: AI-054
// spec: AI-055
// Die Bibliothek der 1.1-Etappe enthält genau die fünf Fragen (Dateiname `<id>.question.json`), alle gültig nach
// Schema und Regeln (AI-030), Version 1.0.0 (`page-type` 1.1.0, AI-050 Nachtrag 09.12.2026), Seitenfragen (keine
// Bildfrage in 1.1, AI-030 Nachtrag 28.11.2026), keine Vorlage; `scope` nur bei AI-053 (Abweichung vom Standard),
// `thresholds` bei keiner (K4-45).
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Dazu die Bildfrage AI-056 (`alt-text-describes-image`), ebenfalls Version 1.0.0, ohne `scope` und `thresholds`.
// Liste um die Fragen der zweiten Etappe ergänzt (Ja des Nutzers vom 22.12.2026, Listen in Tests): AI-052 mit Schwellwert
// `below`, AI-057 als Vorlagen, AI-058.
#[test]
fn library_holds_the_five_page_questions_and_the_alt_text_question() {
    let dir = repo_root().join(LIBRARY);
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut expected: Vec<String> = IDS
        .iter()
        .chain([&ALT_TEXT, &QUALITY, &YMYL])
        .chain(&LANGUAGE)
        .map(|id| format!("{id}{FILE_SUFFIX}"))
        .collect();
    expected.sort();
    assert_eq!(files, expected);
    let questions = library();
    Library::new(questions.clone(), vec![]).unwrap();
    for q in &questions {
        // AI-050, Nachtrag 09.12.2026: `page-type` in Version 1.1.0 (vorher 1.0.0), die übrigen unverändert 1.0.0.
        let version = if q.id == "page-type" {
            "1.1.0"
        } else {
            "1.0.0"
        };
        assert_eq!(q.version.to_string(), version, "{}", q.id);
        let subject = if q.id == ALT_TEXT {
            Subject::Image
        } else {
            Subject::Page
        };
        assert_eq!(q.subject, subject, "{}", q.id);
        assert_eq!(
            q.is_template(),
            LANGUAGE.contains(&q.id.as_str()),
            "{}",
            q.id
        );
        assert_eq!(
            q.thresholds.is_some(),
            q.id == QUALITY,
            "{}: thresholds",
            q.id
        );
        let expected_scope = if q.id == "soft-404" {
            ScopeDef {
                indexable_only: Some(false),
                ..ScopeDef::default()
            }
        } else {
            ScopeDef::default()
        };
        assert_eq!(q.scope, expected_scope, "{}: scope", q.id);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-050 Seitentyp

// spec: AI-050
// Die Frage enthält genau die 14 Werte in der Reihenfolge der Spec (Schema-Test der Bibliotheksdatei); `id`, `name`,
// Typ und Eingaben `url`, `title`, `h1`, `h2`, `structured_data_types`, `page_text` (max. 3.000 Zeichen); Geltungsbereich
// Standard.
#[test]
fn page_type_has_the_fourteen_values_in_order() {
    let q = lib("page-type");
    assert_eq!(q.name, "AI Page Type");
    assert_eq!(q.kind, QuestionType::Choice);
    assert_eq!(
        values(&q),
        [
            "homepage",
            "category",
            "product",
            "article",
            "landing",
            "local",
            "contact",
            "about",
            "legal",
            "search-results",
            "account",
            "media",
            "error",
            "other"
        ]
    );
    assert_eq!(
        fields(&q),
        [
            (InputField::Url, None),
            (InputField::Title, None),
            (InputField::H1, None),
            (InputField::H2, None),
            (InputField::StructuredDataTypes, None),
            page_text(3000),
        ]
    );
    assert_eq!(q.scope, ScopeDef::default());
}

// spec: AI-050
// Auf der Fixture ergibt der Mock die erwarteten Werte; die Filterzähler entsprechen `tests/golden/ai/page-type.csv`
// (u. a. 1 × `homepage`, 3 × `category`, 5 × `product`, 1 × `contact`, 1 × `legal`, 1 × `search-results`); die Summe
// aller Wert-Filterzähler ist 22 (= |S|).
#[tokio::test]
async fn page_type_on_the_fixture_site_matches_the_golden_counts() {
    let q = lib("page-type");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    for (mock_id, value) in PAGE_TYPES {
        assert_eq!(site.choice(mock_id, &q), value, "{mock_id}");
    }
    let csv = site.choice_filter_csv(&q);
    assert_eq!(csv, golden("page-type.csv"));
    assert_eq!(value_sum(&csv), 22);
    for (value, n) in [
        ("homepage", 1),
        ("category", 3),
        ("product", 5),
        ("contact", 1),
        ("legal", 1),
        ("search-results", 1),
    ] {
        assert!(
            csv.contains(&format!("AI Page Type: {value},{n}\n")),
            "{value}"
        );
    }
}

// spec: AI-050
// Die `noindex`-Seite, die 404-Seite und die 301-Weiterleitung erhalten `Skipped (scope)` (0 Requests für diese 3 URLs).
#[tokio::test]
async fn page_type_skips_the_three_urls_outside_the_default_scope() {
    let q = lib("page-type");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    for mock_id in OUTSIDE_S {
        assert_eq!(site.status(mock_id, &q), "Skipped (scope)", "{mock_id}");
        assert_eq!(site.requests_for(mock_id), 0, "{mock_id}");
    }
    assert_eq!(count(&site.counts(&q), "Skipped (scope)"), 3);
    assert_eq!(count(&site.counts(&q), "Success"), 22);
    assert_eq!(site.bodies().len(), 22);
}

// spec: AI-050
// `structured_data_types` wird als kommagetrennte Liste der erkannten Typen übergeben (z. B. `Product, BreadcrumbList`).
#[tokio::test]
async fn page_type_sends_structured_data_types_as_a_comma_separated_list() {
    let q = lib("page-type");
    let mut item = site_items("site")
        .into_iter()
        .find(|i| i.url_id == url_id("product-2"))
        .unwrap();
    item.data.structured_data_types = vec!["Product".into(), "BreadcrumbList".into()];
    let site = Site::run(std::slice::from_ref(&q), &[item]).await;
    let bodies = site.bodies();
    assert_eq!(bodies.len(), 1);
    assert!(
        bodies[0].contains("Structured Data Types: Product, BreadcrumbList"),
        "{}",
        bodies[0]
    );
    assert_eq!(site.choice("product-2", &q), "product");
}

// ---------------------------------------------------------------------------------------------------------------
// AI-051 Suchintention

/// Antwort-Wortliste der INTEG-168-Vorlagen `search-intent` (04 INTEG-168, Kriterium 1) aus `resources/ai/prompt-library.json`:
/// die Wörter, die der Prompt mit einer Erklärung in Klammern nennt. Alle Anbieter haben dieselbe Liste.
fn integ_168_search_intent() -> Vec<String> {
    let library = os_ai::tasks::prompts::library::PromptLibrary::bundled().unwrap();
    let mut lists = library
        .prompts
        .iter()
        .filter(|p| p.id == "search-intent")
        .map(|p| {
            let (_, list) = p.prompt.split_once("words: ").unwrap();
            list.split("), ")
                .map(|part| part.split_once(" (").unwrap().0.to_string())
                .collect::<Vec<_>>()
        });
    let first = lists.next().unwrap();
    assert!(lists.all(|l| l == first));
    first
}

// spec: AI-051
// Genau 5 Werte in der Reihenfolge der Spec; die ersten vier sind identisch mit der Wortliste der INTEG-168-Vorlage
// `search-intent`; `id`, `name` und Eingaben `url`, `title`, `meta_description`, `h1`, `page_text` (max. 2.000 Zeichen).
#[test]
fn search_intent_has_five_values_and_matches_the_integ_168_word_list() {
    let q = lib("search-intent");
    assert_eq!(q.name, "AI Search Intent");
    assert_eq!(q.kind, QuestionType::Choice);
    let v = values(&q);
    assert_eq!(
        v,
        [
            "informational",
            "navigational",
            "commercial",
            "transactional",
            "unclear"
        ]
    );
    assert_eq!(v[..4], integ_168_search_intent());
    assert_eq!(
        fields(&q),
        [
            (InputField::Url, None),
            (InputField::Title, None),
            (InputField::MetaDescription, None),
            (InputField::H1, None),
            page_text(2000),
        ]
    );
    assert_eq!(q.scope, ScopeDef::default());
}

// spec: AI-051
// Fixture-Erwartung: Produktseiten `transactional`, Ratgeber `informational`, Kontaktseite `navigational` (laut Mock);
// Zähler gemäß `tests/golden/ai/search-intent.csv`.
#[tokio::test]
async fn search_intent_on_the_fixture_site_matches_the_golden_counts() {
    let q = lib("search-intent");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    for i in 1..=5 {
        assert_eq!(
            site.choice(&format!("product-{i}"), &q),
            "transactional",
            "product-{i}"
        );
    }
    for i in 1..=3 {
        assert_eq!(
            site.choice(&format!("guide-{i}"), &q),
            "informational",
            "guide-{i}"
        );
    }
    assert_eq!(site.choice("contact", &q), "navigational");
    for (mock_id, value) in INTENTS {
        assert_eq!(site.choice(mock_id, &q), value, "{mock_id}");
    }
    let csv = site.choice_filter_csv(&q);
    assert_eq!(csv, golden("search-intent.csv"));
    assert_eq!(value_sum(&csv), 22);
    assert_eq!(count(&site.counts(&q), "Skipped (scope)"), 3);
}

// spec: AI-051
// Eine Seite mit `confidence` 0,41 erscheint im Filter `AI Search Intent: Low Confidence` (Standard
// `low_confidence_below` 0,6; die Frage setzt keinen eigenen Schwellwert). Fixture: Startseite, Mock-Konfidenz 0,41.
#[tokio::test]
async fn search_intent_with_confidence_0_41_is_low_confidence() {
    let q = lib("search-intent");
    assert!(q.thresholds.is_none());
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    let home = site.answer("home", &q);
    assert!(
        (home["confidence"].as_f64().unwrap() - 0.41).abs() < 1e-9,
        "{home}"
    );
    assert!(home["confidence"].as_f64().unwrap() < LOW_CONFIDENCE_BELOW);
    assert!(site
        .choice_filter_csv(&q)
        .contains("AI Search Intent: Low Confidence,1\n"));
    for (mock_id, _) in INTENTS.iter().filter(|(m, _)| *m != "home") {
        let a = site.answer(mock_id, &q);
        assert!(
            a["confidence"].as_f64().unwrap() >= LOW_CONFIDENCE_BELOW,
            "{mock_id}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-053 Soft-404 und Platzhalter

// spec: AI-053
// `id`, `name`, Eingaben `url`, `title`, `h1`, `word_count`, `page_text` (max. 3.000 Zeichen); Geltungsbereich interne
// HTML-Seiten mit Status 200 auch ohne Indexierbarkeit (Abweichung vom Standard: nur `indexable_only = false`).
#[test]
fn soft_404_definition_and_scope() {
    let q = lib("soft-404");
    assert_eq!(q.name, "AI Soft 404");
    assert_eq!(q.kind, QuestionType::Predicate);
    assert!(q.choices.is_none() && q.levels.is_none());
    assert_eq!(
        fields(&q),
        [
            (InputField::Url, None),
            (InputField::Title, None),
            (InputField::H1, None),
            (InputField::WordCount, None),
            page_text(3000),
        ]
    );
    let scope = Scope::resolve(&q.scope, q.subject);
    assert_eq!(scope.content_types, ["html"]);
    assert_eq!(scope.status_codes, [200]);
    assert!(!scope.indexable_only);
    assert!(scope.segment.is_none());
}

// spec: AI-053
// Fixture: Soft-404-Seite und Platzhalterseite → `true`; ausverkaufte Produktseite mit Produktinfos → `false` (laut
// Mock); Filterzähler `AI Soft 404: True` = 2.
#[tokio::test]
async fn soft_404_marks_the_soft_404_and_the_placeholder_page() {
    let q = lib("soft-404");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    assert!(site.predicate("soft-404", &q));
    assert!(site.predicate("placeholder", &q));
    assert!(
        !site.predicate("product-5", &q),
        "ausverkauft, kein Soft-404"
    );
    let trues: Vec<String> = mock_ids()
        .into_iter()
        .filter(|m| !["error", "redirect"].contains(&m.as_str()))
        .filter(|m| site.predicate(m, &q))
        .collect();
    assert_eq!(trues, ["soft-404", "placeholder"]);
}

// spec: AI-053
// Echte 404-Seite und 301-Weiterleitung → nicht im Geltungsbereich (`Skipped (scope)`); die `noindex`-Seite (200) wird
// gefragt → 23 Requests auf der Fixture-Site.
#[tokio::test]
async fn soft_404_asks_the_noindex_page_and_skips_404_and_301() {
    let q = lib("soft-404");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    assert_eq!(site.status("error", &q), "Skipped (scope)");
    assert_eq!(site.status("redirect", &q), "Skipped (scope)");
    assert_eq!(site.status("noindex", &q), "Success");
    assert_eq!(site.requests_for("noindex"), 1);
    assert_eq!(site.requests_for("error"), 0);
    assert_eq!(site.requests_for("redirect"), 0);
    assert_eq!(site.bodies().len(), 23);
    let counts = site.counts(&q);
    assert_eq!(count(&counts, "Success"), 23);
    assert_eq!(count(&counts, "Skipped (scope)"), 2);
}

// ---------------------------------------------------------------------------------------------------------------
// AI-054 Title passt zum Inhalt

// spec: AI-054
// `id`, `name`, Eingaben `title`, `h1`, `page_text` (max. 3.000 Zeichen); Geltungsbereich Standard.
#[test]
fn title_matches_content_definition() {
    let q = lib("title-matches-content");
    assert_eq!(q.name, "AI Title Matches Content");
    assert_eq!(q.kind, QuestionType::Predicate);
    assert_eq!(
        fields(&q),
        [
            (InputField::Title, None),
            (InputField::H1, None),
            page_text(3000),
        ]
    );
    assert_eq!(q.scope, ScopeDef::default());
}

// spec: AI-054
// Fixture-Seite mit unpassendem Title → `false` (Mock-Wahrscheinlichkeit 0,08); alle anderen `true`.
#[tokio::test]
async fn title_matches_content_is_false_only_for_the_wrong_title() {
    let q = lib("title-matches-content");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    assert!((site.probability("wrong-title", &q) - 0.08).abs() < 1e-9);
    assert!(!site.predicate("wrong-title", &q));
    for (mock_id, _) in PAGE_TYPES.iter().filter(|(m, _)| *m != "wrong-title") {
        assert!(site.predicate(mock_id, &q), "{mock_id}");
    }
    let counts = site.counts(&q);
    assert_eq!(count(&counts, "Success"), 22);
    assert_eq!(count(&counts, "Skipped (scope)"), 3);
}

// ---------------------------------------------------------------------------------------------------------------
// AI-055 Meta Description passt zum Inhalt

// spec: AI-055
// `id`, `name`, Eingaben `meta_description`, `title`, `h1`, `page_text` (max. 3.000 Zeichen); Geltungsbereich Standard.
#[test]
fn meta_description_matches_content_definition() {
    let q = lib("meta-description-matches-content");
    assert_eq!(q.name, "AI Meta Description Matches Content");
    assert_eq!(q.kind, QuestionType::Predicate);
    assert_eq!(
        fields(&q),
        [
            (InputField::MetaDescription, None),
            (InputField::Title, None),
            (InputField::H1, None),
            page_text(3000),
        ]
    );
    assert_eq!(q.scope, ScopeDef::default());
}

// spec: AI-055
// Fixture-Seite mit unpassender Meta Description → `false`; alle übrigen Seiten aus S `true` (laut Mock).
#[tokio::test]
async fn meta_description_matches_content_is_false_for_the_wrong_description() {
    let q = lib("meta-description-matches-content");
    let site = Site::fixture(std::slice::from_ref(&q)).await;
    assert!(!site.predicate("wrong-description", &q));
    for (mock_id, _) in PAGE_TYPES.iter().filter(|(m, _)| *m != "wrong-description") {
        assert!(site.predicate(mock_id, &q), "{mock_id}");
    }
    assert_eq!(count(&site.counts(&q), "Skipped (scope)"), 3);
}

// ---------------------------------------------------------------------------------------------------------------
// Alle fünf Fragen zusammen

// spec: AI-050
// spec: AI-051
// spec: AI-053
// spec: AI-054
// spec: AI-055
// Fixture-Site mit den fünf P0-Fragen aktiv (Prüfwert aus 08 AI-039): Einträge im Geltungsbereich 22 + 22 + 23 + 22 + 22
// = 111, außerhalb 3 + 3 + 2 + 3 + 3 = 14 × `Skipped (scope)`; zusammen 25 × 5 = 125 Einträge.
#[tokio::test]
async fn all_five_questions_together_on_the_fixture_site() {
    let questions: Vec<QuestionDef> = IDS.into_iter().map(lib).collect();
    let site = Site::fixture(&questions).await;
    let mut in_scope = 0;
    let mut skipped = 0;
    for q in &questions {
        let counts = site.counts(q);
        let s = count(&counts, "Skipped (scope)");
        assert_eq!(counts.values().sum::<u64>(), 25, "{}: {counts:?}", q.id);
        assert_eq!(count(&counts, "Success") + s, 25, "{}: {counts:?}", q.id);
        in_scope += 25 - s;
        skipped += s;
    }
    assert_eq!(in_scope, 111);
    assert_eq!(skipped, 14);
}

// ---------------------------------------------------------------------------------------------------------------
// Ersatz für den Platzhalter `pending_m4_v01::default_scope_includes_ai_mismatch_filters` (Plan M4 E4, Nachtrag
// 28.11.2026; Bericht d03)

// spec: AI-070 [M4]
// spec: AI-054
// spec: AI-055
// Kriterium des Platzhalters: „Standard-Geltungsbereich mit `Title Not Matching Content (AI)` bzw. `Meta Description Not
// Matching Content (AI)` aus den Antworten von AI-054/AI-055 (Antwortformat von M4-D01; heute gelesen als `false` bzw.
// `{"value": false}`).“ Geprüft wird der Teil in `os-ai`/`os-store`: Die Vorschläge lesen die Antworten der Fragen, die
// `Element::mismatch_question` nennt; das sind die Bibliotheksfragen AI-054/AI-055, und die von der Engine gespeicherten
// Antworten (`os_store::ai::suggestions::answers`) ergeben mit `true_at` (AI-037) genau die unpassenden Seiten. Die
// Antwort hat das D01-Format `{"type": "predicate", "probability": …}` ohne Wahrheitswert – der Leser in `os-app`
// (`answer_false`) erkennt dieses Format nicht (Meldung im Bericht d03).
#[tokio::test]
async fn default_scope_includes_ai_mismatch_filters() {
    let title = lib(Element::Title.mismatch_question());
    let meta = lib(Element::MetaDescription.mismatch_question());
    assert_eq!(title.kind, QuestionType::Predicate);
    assert_eq!(meta.kind, QuestionType::Predicate);
    let site = Site::fixture(&[title.clone(), meta.clone()]).await;
    for (element, expected) in [
        (Element::Title, "wrong-title"),
        (Element::MetaDescription, "wrong-description"),
    ] {
        let answers =
            os_store::ai::suggestions::answers(site.file.conn(), element.mismatch_question())
                .unwrap();
        assert_eq!(answers.len(), 22, "{element:?}");
        let mismatching: Vec<i64> = answers
            .iter()
            .filter(|(_, a)| {
                assert_eq!(a["type"], "predicate", "{a}");
                a["probability"].as_f64().unwrap() < TRUE_AT
            })
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(mismatching, [url_id(expected)], "{element:?}");
    }
}
