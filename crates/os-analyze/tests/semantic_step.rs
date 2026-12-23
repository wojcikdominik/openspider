//! Teilschritt „Embeddings“ der Crawl-Analyse (INTEG-180 bis INTEG-184, INTEG-188) auf gespeicherten Vektoren: Satzwahl, Filter,
//! Spalten, Detailansicht, Obergrenze der Partner, Fragmente, Suche.
#[path = "framework_common.rs"]
mod common;

use os_analyze::analysis::persist;
use os_analyze::semantic::{self, search, stored, SearchOptions, SemanticAnalysis};
use os_analyze::state::step_config_hash;
use os_analyze::views::{self, ColumnSelection, ViewQuery};
use os_model::config::{
    ModelChoice, TaskModelConfig, PAGE_EMBEDDING_PROMPT, PAGE_EMBEDDING_VERSION,
};
use os_model::{AnalysisStep, CancelToken, CrawlConfig, FilterState, StepState, Value};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::CrawlFile;

const SIMILAR: &str = "Semantically Similar";
const LOW: &str = "Low Relevance Content";

fn source(model: &str, dimensions: u32) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: PAGE_EMBEDDING_PROMPT.into(),
        prompt_version: PAGE_EMBEDDING_VERSION.into(),
        provider: "openai".into(),
        model: model.into(),
        dimensions,
    }
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg
}

struct Site {
    _dir: tempfile::TempDir,
    file: CrawlFile,
}

impl Site {
    fn new(addresses: &[String]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (_, file) = common::create(dir.path(), "satz.ospider", 0xe01a);
        for (id, address) in (1_i64..).zip(addresses) {
            let row = common::row(id, address)
                .int("status_code", 200)
                .text("content_class", "HTML");
            common::insert(&file, &[row]);
        }
        Self { _dir: dir, file }
    }
    /// Vektoren wie nach einem Anbieterlauf: Hash neben dem Vektor und als heutiger Text der Seite.
    fn vectors(&self, source: &EmbeddingSource, vectors: &[Vec<f32>]) {
        let hashes: Vec<String> = (0..vectors.len()).map(|i| format!("h{i}")).collect();
        let rows: Vec<_> = (1_i64..)
            .zip(vectors.iter().zip(&hashes))
            .map(|(url_id, (vector, input_hash))| NewEmbedding {
                url_id,
                input_hash,
                vector,
            })
            .collect();
        embeddings::put(self.file.conn(), source, &rows).unwrap();
        let inputs: Vec<_> = (1_i64..).zip(hashes).collect();
        embeddings::set_current_inputs(self.file.conn(), &inputs).unwrap();
    }
    fn analyse(&self, cfg: &CrawlConfig) -> StepState {
        let state = semantic::run(&self.file, cfg, &CancelToken::new()).unwrap();
        let hash = step_config_hash(AnalysisStep::Embeddings, cfg);
        persist::write_step(
            &self.file,
            AnalysisStep::Embeddings,
            state,
            None,
            Some(&hash),
        )
        .unwrap();
        persist::clear_stale(&self.file, AnalysisStep::Embeddings).unwrap();
        state
    }
    fn state(&self, cfg: &CrawlConfig, filter: &str) -> FilterState {
        views::state_of(&self.file, cfg, "Content", filter).unwrap()
    }
    fn table(&self, cfg: &CrawlConfig, filter: &str, columns: &[&str]) -> Vec<Vec<Value>> {
        let mut q = ViewQuery::new("Content", filter);
        q.limit = 500;
        q.columns = ColumnSelection::Named(columns.iter().map(|c| c.to_string()).collect());
        views::query_view(&self.file, cfg, &q).unwrap().rows
    }
}

fn fixture() -> (Vec<String>, Vec<Vec<f32>>) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/integ-embed/site/vectors.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    doc["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let vector = serde_json::from_value(p["vector"].clone()).unwrap();
            (p["address"].as_str().unwrap().to_string(), vector)
        })
        .unzip()
}

// spec: INTEG-181, INTEG-182, ONPAGE-160, ONPAGE-161
#[test]
fn the_step_fills_filters_and_columns_from_stored_vectors() {
    let (addresses, vectors) = fixture();
    let site = Site::new(&addresses);
    site.vectors(&source("a", 8), &vectors);
    let cfg = config();
    assert_eq!(site.state(&cfg, SIMILAR), FilterState::NeedsCrawlAnalysis);
    assert_eq!(site.analyse(&cfg), StepState::Done);
    assert_eq!(site.state(&cfg, SIMILAR), FilterState::Ready);

    let similar = site.table(
        &cfg,
        SIMILAR,
        &[
            "Address",
            "Closest Semantically Similar Address",
            "Semantic Similarity Score",
            "No. Semantically Similar",
        ],
    );
    assert_eq!(similar.len(), 3);
    assert_eq!(
        similar[0][0],
        Value::Text("https://embed.test/laufschuhe-a".into())
    );
    assert_eq!(
        similar[0][1],
        Value::Text("https://embed.test/laufschuhe-b".into())
    );
    assert!(matches!(similar[0][2], Value::Float(s) if (s - 0.97).abs() < 1e-6));
    assert!(similar.iter().all(|r| r[3] == Value::Int(2)));

    let low = site.table(&cfg, LOW, &["Address", "Semantic Relevance Score"]);
    assert_eq!(low.len(), 1);
    assert_eq!(
        low[0][0],
        Value::Text("https://embed.test/steuerrecht".into())
    );
    assert!(matches!(low[0][1], Value::Float(s) if s < 0.4));
}

// spec: INTEG-180, INTEG-181
// Schwelle geändert → veraltet statt still falsch; nach neuer Analyse gelten die neuen Werte, ohne neue Vektoren.
#[test]
fn a_changed_threshold_is_stale_until_the_next_analysis() {
    let (addresses, vectors) = fixture();
    let site = Site::new(&addresses);
    site.vectors(&source("a", 8), &vectors);
    let mut cfg = config();
    site.analyse(&cfg);
    cfg.embeddings.similarity_threshold = 0.98;
    assert_eq!(site.state(&cfg, SIMILAR), FilterState::Stale);
    let cells = site.table(&cfg, "All", &["Address", "No. Semantically Similar"]);
    assert_eq!(cells.len(), 10);
    assert!(cells.iter().all(|r| r[1] == Value::Null), "veraltete Werte");
    site.analyse(&cfg);
    assert_eq!(site.state(&cfg, SIMILAR), FilterState::Ready);
    assert!(site.table(&cfg, SIMILAR, &["Address"]).is_empty());
}

// spec: INTEG-180
#[test]
fn filters_name_the_missing_prerequisite() {
    let site = Site::new(&["https://a.test/".to_string()]);
    let needs = |key: &str| FilterState::NeedsConfig(key.into());
    let mut cfg = CrawlConfig::default();
    assert_eq!(site.state(&cfg, SIMILAR), needs("embeddings.enabled"));
    cfg.embeddings.enabled = true;
    cfg.embeddings.similarity_enabled = false;
    assert_eq!(
        site.state(&cfg, SIMILAR),
        needs("embeddings.similarity_enabled")
    );
    assert_eq!(site.state(&cfg, LOW), needs("embeddings.vectors"));
    assert_eq!(site.analyse(&cfg), StepState::NotApplicable);
    assert_eq!(site.state(&cfg, LOW), needs("embeddings.vectors"));
    cfg.ai.store_inputs.0 = false;
    assert_eq!(
        site.state(&cfg, LOW),
        needs("extraction.store_html | ai.store_inputs")
    );
    cfg.extraction.store_html = true;
    assert_eq!(site.state(&cfg, LOW), needs("embeddings.vectors"));
}

// spec: INTEG-180, INTEG-188
// Modellwechsel und zurück: Die Analyse findet den Satz der heutigen Modellwahl wieder, auch den des Standardmodells.
#[test]
fn the_analysis_follows_the_model_choice_and_the_selected_set() {
    let addresses = [
        "https://a.test/1".to_string(),
        "https://a.test/2".to_string(),
    ];
    let site = Site::new(&addresses);
    let (first, second) = (source("eins", 2), source("zwei", 2));
    site.vectors(&first, &[vec![1.0, 0.0], vec![1.0, 0.0]]);
    let count = |cfg: &CrawlConfig| {
        assert_eq!(site.analyse(cfg), StepState::Done);
        site.table(cfg, SIMILAR, &["Address"]).len()
    };
    let standard = config();
    embeddings::select(site.file.conn(), "", &first).unwrap();
    assert_eq!(count(&standard), 2);

    site.vectors(&second, &[vec![1.0, 0.0], vec![0.0, 1.0]]);
    let mut other = config();
    other.ai.tasks.insert(
        "embedding".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: "openai".into(),
                model: "zwei".into(),
                endpoint: "embeddings".into(),
            }),
            ..TaskModelConfig::default()
        },
    );
    assert_eq!(site.state(&other, SIMILAR), FilterState::Stale);
    assert_eq!(count(&other), 0);
    assert_eq!(count(&standard), 2, "zurück zum Standard");

    // Auswahl in der Oberfläche: anderer Satz bei gleicher Modellwahl.
    embeddings::select(site.file.conn(), "", &second).unwrap();
    embeddings::mark_analysis_stale(site.file.conn()).unwrap();
    assert_eq!(site.state(&standard, SIMILAR), FilterState::Stale);
    assert_eq!(count(&standard), 0);
}

// spec: INTEG-181
// Ein neuer Abruf entfernt die `content`-Schlüssel der Seite; ihr Vektor zählt dann nicht mehr.
#[test]
fn pages_fetched_again_are_without_a_vector() {
    let addresses: Vec<String> = (1..=3).map(|i| format!("https://a.test/{i}")).collect();
    let site = Site::new(&addresses);
    site.vectors(&source("a", 2), &vec![vec![1.0, 0.0]; 3]);
    site.file
        .conn()
        .execute(
            "DELETE FROM url_ext WHERE url_id = 3 AND key = ?1",
            [embeddings::INPUT_KEY],
        )
        .unwrap();
    let cfg = config();
    site.analyse(&cfg);
    let rows = site.table(&cfg, "All", &["Address", "No. Semantically Similar"]);
    assert_eq!(rows[0][1], Value::Int(1));
    assert_eq!(rows[2][1], Value::Null);
}

// spec: INTEG-183
#[test]
fn a_page_with_150_partners_keeps_the_100_most_similar_and_the_full_count() {
    let angle = |i: usize| {
        let a = i as f32 * 0.0005;
        vec![a.cos(), a.sin()]
    };
    for (partners, stored, capped) in [(150, 100, true), (100, 100, false)] {
        let addresses: Vec<String> = (0..=partners)
            .map(|i| format!("https://a.test/{i:03}"))
            .collect();
        let site = Site::new(&addresses);
        let vectors: Vec<_> = (0..=partners).map(angle).collect();
        site.vectors(&source("a", 2), &vectors);
        let cfg = config();
        site.analyse(&cfg);
        let rows = site.table(&cfg, "All", &["Address", "No. Semantically Similar"]);
        assert_eq!(rows[0][1], Value::Int(partners as i64));
        let params = serde_json::json!({"filter": "Semantic"});
        let detail = os_analyze::tabs::duplicates::detail_rows(
            &site.file,
            &cfg,
            &os_analyze::details::DetailReq {
                url_ids: &[os_model::UrlId(1)],
                params: &params,
                sort: &[],
                offset: 0,
                limit: 500,
            },
        )
        .unwrap();
        assert_eq!((detail.total, detail.rows.len()), (stored, stored as usize));
        // Der Winkel wächst mit der Nummer: die ähnlichsten zuerst.
        assert_eq!(detail.rows[0][0], Value::Text("https://a.test/001".into()));
        assert_eq!(detail.rows[99][0], Value::Text("https://a.test/100".into()));
        assert_eq!(detail.notes.iter().any(|n| n.0 == "capped"), capped);
    }
}

// spec: INTEG-181, INTEG-183
// Fragment-Varianten sind gegenüber einer dritten Seite ein Partner unter der kleinsten Adresse, mit dem höchsten Wert.
#[test]
fn fragment_variants_with_different_vectors_are_one_partner() {
    let vector = |cosine: f32| vec![cosine, (1.0 - cosine * cosine).sqrt()];
    let addresses = [
        "https://a.test/a",
        "https://a.test/b#x",
        "https://a.test/b#y",
    ]
    .map(String::from);
    let site = Site::new(&addresses);
    let s = source("a", 2);
    site.vectors(&s, &[vec![1.0, 0.0], vector(0.90), vector(0.97)]);
    let cfg = config();
    let cancel = CancelToken::new();
    let analysis = SemanticAnalysis::load(
        &site.file,
        &cfg,
        &s,
        None,
        SearchOptions::default(),
        &cancel,
    )
    .unwrap();
    let rows = analysis.run(&cfg.embeddings, &cancel).unwrap();
    let closest = rows[0].closest.unwrap();
    assert_eq!(
        (closest.address, rows[0].similar),
        ("https://a.test/b#x", Some(1))
    );
    assert!((closest.score - 0.97).abs() < 1e-6);
    let all = analysis
        .partners_of(&rows, stored::MAX_PARTNERS, &cfg.embeddings, &cancel)
        .unwrap();
    assert_eq!(all[&1].len(), 1);
}

// spec: INTEG-183
#[test]
fn partner_lists_of_all_pages_equal_the_single_lists() {
    let addresses: Vec<String> = (0..60).map(|i| format!("https://a.test/{i:02}")).collect();
    let site = Site::new(&addresses);
    let s = source("a", 2);
    let vectors: Vec<_> = (0..60)
        .map(|i| {
            let a = (i % 30) as f32 * 0.02;
            vec![a.cos(), a.sin()]
        })
        .collect();
    site.vectors(&s, &vectors);
    let cfg = config();
    let cancel = CancelToken::new();
    for exact_limit in [50_000, 0] {
        let options = SearchOptions {
            exact_limit,
            ..SearchOptions::default()
        };
        let analysis =
            SemanticAnalysis::load(&site.file, &cfg, &s, None, options, &cancel).unwrap();
        let rows = analysis.run(&cfg.embeddings, &cancel).unwrap();
        let all = analysis
            .partners_of(&rows, 5, &cfg.embeddings, &cancel)
            .unwrap();
        for row in &rows {
            let mut single = analysis
                .partners(row.url_id, &cfg.embeddings, &cancel)
                .unwrap();
            single.truncate(5);
            assert_eq!(all[&row.url_id], single);
        }
    }
}

// spec: INTEG-185
#[test]
fn search_orders_by_score_and_applies_the_minimum_inclusively() {
    let (addresses, vectors) = fixture();
    let site = Site::new(&addresses);
    let s = source("a", 8);
    site.vectors(&s, &vectors);
    let cancel = CancelToken::new();
    let find = |query: &[f32], min: f64, limit: usize| {
        search::search(site.file.conn(), &s, query, min, limit, &cancel).unwrap()
    };
    let running = find(&vectors[0], search::DEFAULT_MIN_SCORE, 100);
    let names: Vec<_> = running.hits.iter().map(|h| h.address.as_str()).collect();
    assert_eq!(
        names[..3],
        [
            "https://embed.test/laufschuhe-a",
            "https://embed.test/laufschuhe-b",
            "https://embed.test/laufschuhe-c"
        ]
    );
    assert_eq!((running.total, running.searched), (9, 10));
    assert_eq!(find(&vectors[0], 0.0, 100).hits.len(), 10, "0,0 zeigt alle");
    let first = find(&vectors[0], 0.0, 2);
    assert_eq!((first.hits.len(), first.total), (2, 10));
    // Genau der Mindestscore bleibt sichtbar: neun Seiten haben 0,8 im gemeinsamen Thema.
    let half = [0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    assert_eq!(find(&half, 0.8, 100).total, 9);
    assert!(
        find(&[1.0, 0.0], 0.0, 100).hits.is_empty(),
        "andere Dimension"
    );
}

// spec: INTEG-185
#[test]
fn the_centroid_view_sorts_by_relevance_in_both_directions() {
    let (addresses, vectors) = fixture();
    let site = Site::new(&addresses);
    site.vectors(&source("a", 8), &vectors);
    site.analyse(&config());
    let view = |farthest| {
        search::by_centroid(site.file.conn(), PAGE_EMBEDDING_PROMPT, farthest, 100)
            .unwrap()
            .hits
    };
    assert_eq!(view(false)[0].address, "https://embed.test/laufschuhe-a");
    assert_eq!(view(true)[0].address, "https://embed.test/steuerrecht");
}

// spec: INTEG-181, INTEG-180
// Die Leiste nennt eine Näherung; ein Hash mit Endung zählt nur, solange der Satz diese Endung trägt (Adresse, Aufgabentext).
#[test]
fn approximation_is_recorded_and_a_changed_address_makes_vectors_outdated() {
    let (addresses, vectors) = fixture();
    let site = Site::new(&addresses);
    let set = source("a", 8);
    site.vectors(&set, &vectors);
    let cfg = config();
    let options = |exact_limit| semantic::SearchOptions {
        exact_limit,
        ..Default::default()
    };
    let approximate = |limit| {
        semantic::run_with(&site.file, &cfg, options(limit), &CancelToken::new()).unwrap();
        semantic::stored_is_approximate(&site.file, PAGE_EMBEDDING_PROMPT).unwrap()
    };
    assert!(!approximate(10));
    assert!(approximate(9));
    let hits = || {
        let query = &vectors[0];
        semantic::search::search(site.file.conn(), &set, query, 0.0, 100, &CancelToken::new())
            .unwrap()
            .searched
    };
    assert_eq!(hits(), 10);
    let suffix = embeddings::input_suffix("", Some("https://ki.test"));
    assert!(embeddings::set_suffix(site.file.conn(), &set.label(), &suffix).unwrap());
    assert_eq!(hits(), 0);
}

// spec: INTEG-184, INTEG-185
// Nachträgliche Regeln: Suche, `total` und `searched` zählen nur die Vergleichsmenge; die Sicht „Zentroid“ gilt bis zur nächsten
// Rechnung als veraltet und lässt die Seiten danach weg.
#[test]
fn later_rules_limit_the_search_and_the_centroid_view() {
    let (addresses, vectors) = fixture();
    let site = Site::new(&addresses);
    let s = source("a", 8);
    site.vectors(&s, &vectors);
    let mut cfg = config();
    site.analyse(&cfg);
    let cancel = CancelToken::new();
    let conn = site.file.conn();
    let found = |cfg: &CrawlConfig| {
        let scope = search::Scope::of(&site.file, cfg, &cancel).unwrap();
        let hits = search::search_in(conn, &scope, &s, &vectors[0], 0.0, 100, &cancel).unwrap();
        (hits, scope.is_searchable(conn, &s).unwrap())
    };
    let without = |hits: &search::Hits, page: &str| {
        assert!(
            hits.hits.iter().all(|h| !h.address.ends_with(page)),
            "{hits:?}"
        );
        (hits.total, hits.searched)
    };
    assert_eq!(found(&cfg).0.searched, 10);
    let rule = |regex: &str| os_model::config::EmbeddingRule {
        mode: os_model::config::EmbeddingRuleMode::Exclude,
        regex: regex.into(),
    };
    cfg.embeddings.rules = vec![rule("laufschuhe-b$")];
    assert_eq!(without(&found(&cfg).0, "laufschuhe-b"), (9, 9));
    assert_eq!(site.state(&cfg, LOW), FilterState::Stale);

    conn.execute(
        "UPDATE urls SET indexability = 'Non-Indexable' WHERE address LIKE '%laufschuhe-a'",
        [],
    )
    .unwrap();
    assert_eq!(without(&found(&cfg).0, "laufschuhe-a"), (8, 8));
    site.analyse(&cfg);
    let view = search::by_centroid(conn, PAGE_EMBEDDING_PROMPT, false, 100).unwrap();
    assert_eq!(without(&view, "laufschuhe-a"), (8, 8));
    assert_eq!(without(&view, "laufschuhe-b"), (8, 8));
    cfg.embeddings.only_indexable = false;
    assert_eq!(found(&cfg).0.searched, 9);

    cfg.embeddings.rules = vec![rule(".")];
    let (hits, searchable) = found(&cfg);
    assert_eq!((hits.searched, searchable), (0, false));
    cfg.embeddings.rules = vec![rule("(")];
    assert!(search::Scope::of(&site.file, &cfg, &cancel).is_err());
}
