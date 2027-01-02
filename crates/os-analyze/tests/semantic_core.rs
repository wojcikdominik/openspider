//! Semantische Analyse (04 Abschnitt L) gegen vorgegebene Vektoren aus `tests/fixtures/integ-embed` und von Hand
//! nachrechenbare Fälle.
#[path = "framework_common.rs"]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use os_analyze::semantic::{
    is_low_relevance, Coverage, SearchOptions, SemanticAnalysis, SemanticError, SCORE_TOLERANCE,
};
use os_model::config::{EmbeddingPairRule, EmbeddingRule, EmbeddingRuleMode};
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::CrawlFile;

struct Page {
    address: String,
    vector: Vec<f32>,
    indexability: Option<String>,
}

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/integ-embed")
        .join(name)
}

fn fixture_pages(name: &str) -> Vec<Page> {
    let text = std::fs::read_to_string(fixture(name).join("vectors.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| Page {
            address: p["address"].as_str().unwrap().into(),
            vector: p["vector"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap() as f32)
                .collect(),
            indexability: p["indexability"].as_str().map(Into::into),
        })
        .collect()
}

fn pages(rows: &[(&str, &[f32])]) -> Vec<Page> {
    rows.iter()
        .map(|(address, vector)| Page {
            address: (*address).into(),
            vector: vector.to_vec(),
            indexability: None,
        })
        .collect()
}

fn source(dimensions: usize) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: "satz".into(),
        prompt_version: "1".into(),
        provider: "mock".into(),
        model: "modell".into(),
        dimensions: dimensions as u32,
    }
}

struct Site {
    _dir: tempfile::TempDir,
    file: CrawlFile,
    source: EmbeddingSource,
}

impl Site {
    /// `first_id + step * i` als URL-Kennung, damit Tests die Reihenfolge in der Datei ändern können.
    fn with_ids(pages: &[Page], id: impl Fn(usize) -> i64) -> Site {
        let dir = tempfile::tempdir().unwrap();
        let (_, file) = common::create(dir.path(), "semantik.ospider", 0xe01);
        let source = source(pages[0].vector.len());
        file.conn().execute_batch("BEGIN").unwrap();
        for (i, page) in pages.iter().enumerate() {
            let row = common::row(id(i), &page.address)
                .text("content_class", "HTML")
                .int("status_code", 200)
                .text(
                    "indexability",
                    page.indexability.as_deref().unwrap_or("Indexable"),
                );
            common::insert(&file, &[row]);
            let new = NewEmbedding {
                url_id: id(i),
                input_hash: "hash",
                vector: &page.vector,
            };
            embeddings::put(file.conn(), &source, &[new]).unwrap();
        }
        file.conn().execute_batch("COMMIT").unwrap();
        Site {
            _dir: dir,
            file,
            source,
        }
    }
    fn new(pages: &[Page]) -> Site {
        Site::with_ids(pages, |i| i as i64 + 1)
    }
    fn load(&self, cfg: &CrawlConfig, options: SearchOptions) -> SemanticAnalysis {
        SemanticAnalysis::load(
            &self.file,
            cfg,
            &self.source,
            None,
            options,
            &CancelToken::new(),
        )
        .unwrap()
    }
    fn rows(&self, cfg: &CrawlConfig) -> Vec<Row> {
        rows(&self.load(cfg, SearchOptions::default()), cfg)
    }
}

/// Zeile ohne Leihe: Adresse, nächster Partner mit Wert, Anzahl, Schwerpunktwert, Filter „Low Relevance“.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    address: String,
    closest: Option<(String, f64)>,
    similar: Option<u32>,
    relevance: Option<f64>,
    low: bool,
}

fn rows(analysis: &SemanticAnalysis, cfg: &CrawlConfig) -> Vec<Row> {
    analysis
        .run(&cfg.embeddings, &CancelToken::new())
        .unwrap()
        .into_iter()
        .map(|r| Row {
            address: r.address.into(),
            closest: r.closest.map(|c| (c.address.into(), c.score)),
            similar: r.similar,
            relevance: r.relevance,
            low: r.low_relevance,
        })
        .collect()
}

fn row<'a>(rows: &'a [Row], address: &str) -> &'a Row {
    rows.iter()
        .find(|r| r.address.trim_start_matches("https://embed.test") == address)
        .unwrap_or_else(|| panic!("{address} fehlt"))
}

fn addresses(rows: &[Row]) -> Vec<&str> {
    rows.iter()
        .map(|r| r.address.trim_start_matches("https://embed.test"))
        .collect()
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg.embeddings.similarity_enabled = true;
    cfg.embeddings.low_relevance_enabled = true;
    cfg
}

fn rule(mode: EmbeddingRuleMode, regex: &str) -> EmbeddingRule {
    EmbeddingRule {
        mode,
        regex: regex.into(),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Näherung mit Budget über alle Ziele: muss dem exakten Weg entsprechen.
const APPROXIMATE: SearchOptions = SearchOptions {
    exact_limit: 0,
    candidate_budget: 1_000,
    threads: 2,
};

fn assert_expected(name: &str) {
    let site = Site::new(&fixture_pages(name));
    let cfg = config();
    let text = std::fs::read_to_string(fixture(name).join("expected-similarity.csv")).unwrap();
    let expected: Vec<Vec<&str>> = text
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect())
        .collect();
    let exact = site.rows(&cfg);
    assert_eq!(exact.len(), expected.len());
    for (row, want) in exact.iter().zip(&expected) {
        let (closest, score) = row.closest.as_ref().unwrap();
        assert_eq!([row.address.as_str(), closest], [want[0], want[1]]);
        assert!(close(*score, want[2].parse().unwrap()), "{row:?} {want:?}");
        assert_eq!(row.similar, Some(want[3].parse().unwrap()), "{row:?}");
        let relevance = row.relevance.unwrap();
        assert!(close(relevance, want[4].parse().unwrap()), "{row:?}");
    }
    // INTEG-181: auf der Fixture sind Näherung und exakte Rechnung identisch.
    let approximate = site.load(&cfg, APPROXIMATE);
    assert!(approximate.is_approximate());
    assert_eq!(rows(&approximate, &cfg), exact);
}

// spec: INTEG-181
// spec: ONPAGE-160
#[test]
fn site_fixture_matches_the_expected_similarity_table() {
    assert_expected("site");
}

// spec: INTEG-181
#[test]
fn boundary_fixture_counts_exactly_0_95_but_not_0_9499_and_breaks_ties_by_address() {
    assert_expected("grenzen");
    let site = Site::new(&fixture_pages("grenzen"));
    let rows = site.rows(&config());
    assert_eq!(row(&rows, "/grenze-0950-a").similar, Some(1));
    assert_eq!(row(&rows, "/grenze-0949-a").similar, Some(0));
    // Identische Richtung, verschiedene Länge (INTEG-187): genau 1.
    let (_, score) = row(&rows, "/gleich-a").closest.clone().unwrap();
    assert_eq!(score, 1.0);
    let (closest, _) = row(&rows, "/gleichstand-a").closest.clone().unwrap();
    assert_eq!(closest, "https://embed.test/gleichstand-b");
}

// spec: INTEG-181
#[test]
fn threshold_change_works_on_the_loaded_vectors() {
    let site = Site::new(&fixture_pages("site"));
    let mut cfg = config();
    let analysis = site.load(&cfg, SearchOptions::default());
    let before = rows(&analysis, &cfg);
    assert_eq!(before.iter().filter(|r| r.similar > Some(0)).count(), 3);
    // Ohne Vektoren in der Datei: Der zweite Lauf rechnet nur auf den geladenen.
    site.file
        .conn()
        .execute("DELETE FROM ai_embeddings", [])
        .unwrap();
    cfg.embeddings.similarity_threshold = 0.98;
    let after = rows(&analysis, &cfg);
    assert!(after.iter().all(|r| r.similar == Some(0)));
    for (a, b) in before.iter().zip(&after) {
        assert_eq!(a.closest, b.closest);
        assert_eq!(a.relevance, b.relevance);
    }
    cfg.embeddings.similarity_threshold = 0.965;
    let counts: Vec<_> = rows(&analysis, &cfg)
        .iter()
        .filter(|r| r.address.contains("laufschuhe"))
        .map(|r| r.similar.unwrap())
        .collect();
    assert_eq!(counts, [2, 1, 1]);
}

// spec: INTEG-182
// spec: ONPAGE-161
#[test]
fn low_relevance_finds_only_the_outlier() {
    for (name, outlier) in [("site", "/steuerrecht"), ("orthogonal", "/fern")] {
        assert_expected_outlier(name, outlier);
    }
}

fn assert_expected_outlier(name: &str, outlier: &str) {
    let rows = Site::new(&fixture_pages(name)).rows(&config());
    for r in &rows {
        let score = r.relevance.unwrap();
        assert!((-1.0..=1.0).contains(&score));
        assert_eq!(r.low, r.address.ends_with(outlier), "{r:?}");
    }
}

// spec: INTEG-182
#[test]
fn a_relevance_score_equal_to_the_threshold_is_relevant() {
    // Schwerpunkt von (1,0) und (0,1) liegt auf der Diagonalen: beide Werte sind 1/√2.
    let site = Site::new(&pages(&[("a", &[1.0, 0.0]), ("b", &[0.0, 1.0])]));
    let mut cfg = config();
    cfg.embeddings.low_relevance_threshold = std::f64::consts::FRAC_1_SQRT_2;
    let equal = site.rows(&cfg);
    assert!(equal.iter().all(|r| !r.low));
    cfg.embeddings.low_relevance_threshold += 1e-5;
    assert!(site.rows(&cfg).iter().all(|r| r.low));
    assert!(!is_low_relevance(0.4, 0.4));
    assert!(is_low_relevance(0.4 - 4.0 * SCORE_TOLERANCE, 0.4));
}

// spec: INTEG-182
#[test]
fn opposite_vectors_have_no_centroid_direction_and_no_score() {
    let site = Site::new(&pages(&[("a", &[1.0, 0.0]), ("b", &[-2.0, 0.0])]));
    let rows = site.rows(&config());
    assert!(rows.iter().all(|r| r.relevance.is_none() && !r.low));
    // Der nächste Partner bleibt sichtbar, auch bei −1.
    assert_eq!(rows[0].closest, Some(("b".into(), -1.0)));
}

// spec: INTEG-183
// spec: ONPAGE-163
#[test]
fn partners_are_listed_by_score_and_match_the_count() {
    let site = Site::new(&fixture_pages("site"));
    let cfg = config();
    for options in [SearchOptions::default(), APPROXIMATE] {
        let analysis = site.load(&cfg, options);
        let result = analysis.run(&cfg.embeddings, &CancelToken::new()).unwrap();
        for r in &result {
            let partners = analysis
                .partners(r.url_id, &cfg.embeddings, &CancelToken::new())
                .unwrap();
            assert_eq!(Some(partners.len() as u32), r.similar);
            if r.address.ends_with("laufschuhe-c") {
                let list: Vec<_> = partners
                    .iter()
                    .map(|p| (p.address, (p.score * 1000.0).round()))
                    .collect();
                assert_eq!(
                    list,
                    [
                        ("https://embed.test/laufschuhe-a", 965.0),
                        ("https://embed.test/laufschuhe-b", 960.0)
                    ]
                );
            }
        }
        assert!(analysis
            .partners(999, &cfg.embeddings, &CancelToken::new())
            .unwrap()
            .is_empty());
    }
}

// spec: INTEG-184
// spec: ONPAGE-162
#[test]
fn include_and_exclude_rules_define_the_comparison_set() {
    let site = Site::new(&fixture_pages("rules"));
    let mut cfg = config();
    cfg.embeddings.rules = vec![rule(EmbeddingRuleMode::Exclude, "/tag/")];
    let rows = site.rows(&cfg);
    assert!(addresses(&rows).iter().all(|a| !a.contains("/tag/")));
    assert_eq!(rows.len(), 7);
    // Ausschluss hat Vorrang, unabhängig von der Reihenfolge der Regeln.
    cfg.embeddings.rules = vec![
        rule(EmbeddingRuleMode::Include, "/blog/"),
        rule(EmbeddingRuleMode::Exclude, "/blog/tag/"),
    ];
    let mut result = site.rows(&cfg);
    assert_eq!(addresses(&result), ["/blog/joggen", "/blog/laufen"]);
    cfg.embeddings.rules.reverse();
    assert_eq!(site.rows(&cfg), result);
    // Der Schwerpunkt entsteht nur aus der Vergleichsmenge: bei zwei Seiten liegt er genau in der Mitte.
    let scores: Vec<_> = result.drain(..).map(|r| r.relevance.unwrap()).collect();
    assert!(close(scores[0], scores[1]));
}

// spec: INTEG-184
#[test]
fn compare_within_rule_never_pairs_blog_and_shop() {
    let site = Site::new(&fixture_pages("rules"));
    let mut cfg = config();
    cfg.embeddings.rules = vec![
        rule(EmbeddingRuleMode::Include, "/blog/"),
        rule(EmbeddingRuleMode::Include, "/shop/"),
        rule(EmbeddingRuleMode::Exclude, "/tag/"),
    ];
    let open = site.rows(&cfg);
    let (closest, score) = row(&open, "/shop/laufschuh").closest.clone().unwrap();
    assert!(closest.ends_with("/blog/laufen") && close(score, 0.99));
    cfg.embeddings.compare_within_rule = true;
    let within = site.rows(&cfg);
    let shop = row(&within, "/shop/laufschuh");
    assert!(shop.closest.as_ref().unwrap().0.ends_with("/shop/socken"));
    assert_eq!(shop.similar, Some(0));
    assert_eq!(row(&within, "/blog/laufen").similar, Some(1));
    assert_eq!(rows(&site.load(&cfg, APPROXIMATE), &cfg), within);
}

// spec: INTEG-184
#[test]
fn pair_rules_are_directed_and_leave_relevance_unchanged() {
    let site = Site::new(&fixture_pages("rules"));
    let mut cfg = config();
    let without = site.rows(&cfg);
    cfg.embeddings.pair_rules = vec![EmbeddingPairRule {
        source_regex: "^.*/alt/".into(),
        target_regex: "^.*/neu/".into(),
    }];
    let with = site.rows(&cfg);
    let old = row(&with, "/alt/kontakt");
    assert!(old.closest.as_ref().unwrap().0.ends_with("/neu/kontakt"));
    assert_eq!(old.similar, Some(1));
    // Nur die gemeinsame vierte Komponente zählt.
    let imprint = row(&with, "/alt/impressum").closest.clone().unwrap();
    assert!(close(imprint.1, 0.994_987_437 * 0.96));
    let new = row(&with, "/neu/kontakt");
    assert_eq!((new.closest.clone(), new.similar), (None, Some(0)));
    let relevance = |rows: &[Row]| rows.iter().map(|r| r.relevance).collect::<Vec<_>>();
    assert_eq!(relevance(&with), relevance(&without));
    assert_eq!(rows(&site.load(&cfg, APPROXIMATE), &cfg), with);
}

// spec: INTEG-184
#[test]
fn more_than_64_pair_rules_keep_their_pairs_apart() {
    let site = Site::new(&pages(&[
        ("alt/69", &[1.0, 0.0]),
        ("neu/5", &[1.0, 0.0]),
        ("neu/69", &[0.8, 0.6]),
    ]));
    let mut cfg = config();
    cfg.embeddings.pair_rules = (0..70)
        .map(|i| EmbeddingPairRule {
            source_regex: format!("alt/{i}$"),
            target_regex: format!("neu/{i}$"),
        })
        .collect();
    let rows = site.rows(&cfg);
    assert_eq!(rows[0].closest.as_ref().unwrap().0, "neu/69");
}

// spec: INTEG-184
#[test]
fn invalid_rules_name_their_configuration_key() {
    let site = Site::new(&fixture_pages("rules"));
    let mut cfg = config();
    cfg.embeddings.rules = vec![
        rule(EmbeddingRuleMode::Include, "/blog/"),
        rule(EmbeddingRuleMode::Exclude, "("),
    ];
    let error = |cfg: &CrawlConfig| {
        SemanticAnalysis::load(
            &site.file,
            cfg,
            &site.source,
            None,
            SearchOptions::default(),
            &CancelToken::new(),
        )
        .unwrap_err()
    };
    assert!(
        matches!(error(&cfg), SemanticError::InvalidRule { key, .. } if key == "embeddings.rules[1].regex")
    );
    cfg.embeddings.rules.clear();
    cfg.embeddings.pair_rules = vec![EmbeddingPairRule {
        source_regex: "a".into(),
        target_regex: "[".into(),
    }];
    assert!(
        matches!(error(&cfg), SemanticError::InvalidRule { key, .. } if key == "embeddings.pair_rules[0].target_regex")
    );
}

// spec: INTEG-184
// spec: ONPAGE-164
#[test]
fn only_indexable_pages_count_unless_switched_off() {
    let site = Site::new(&fixture_pages("rules"));
    let mut cfg = config();
    let default = site.rows(&cfg);
    assert!(!addresses(&default).contains(&"/noindex"));
    assert!(default
        .iter()
        .all(|r| !r.closest.as_ref().unwrap().0.ends_with("/noindex")));
    cfg.embeddings.only_indexable = false;
    let all = site.rows(&cfg);
    let page = row(&all, "/noindex");
    assert!(page.relevance.is_some() && page.similar > Some(0));
}

// spec: INTEG-181
#[test]
fn addresses_that_differ_only_in_the_fragment_are_the_same_url() {
    let site = Site::new(&pages(&[
        ("a", &[1.0, 0.0]),
        ("a#x", &[1.0, 0.0]),
        ("b", &[0.6, 0.8]),
    ]));
    let mut cfg = config();
    let same = site.rows(&cfg);
    assert_eq!(same[0].closest.as_ref().unwrap().0, "b");
    assert_eq!(same[1].closest.as_ref().unwrap().0, "b");
    assert_eq!(same[0].similar, Some(0));
    // Mit `crawl_fragments` sind es eigene URLs (CRAWL-004).
    cfg.advanced.crawl_fragments = true;
    assert_eq!(site.rows(&cfg)[0].closest, Some(("a#x".into(), 1.0)));
}

// spec: INTEG-180
#[test]
fn a_page_without_vector_does_not_change_anything() {
    let mut list = fixture_pages("site");
    let complete = Site::new(&list).rows(&config());
    list.push(Page {
        address: "https://embed.test/ohne".into(),
        vector: list[0].vector.clone(),
        indexability: None,
    });
    let site = Site::new(&list);
    site.file
        .conn()
        .execute("DELETE FROM ai_embeddings WHERE url_id = 11", [])
        .unwrap();
    let cfg = config();
    let analysis = site.load(&cfg, SearchOptions::default());
    assert_eq!(rows(&analysis, &cfg), complete);
    assert_eq!(
        analysis.coverage(),
        Coverage {
            usable: 10,
            missing: 1,
            ..Coverage::default()
        }
    );
}

// spec: INTEG-180
// spec: INTEG-188
#[test]
fn vectors_of_another_state_model_or_dimension_are_never_compared() {
    let site = Site::new(&pages(&[
        ("a", &[1.0, 0.0]),
        ("b", &[0.6, 0.8]),
        ("dimension", &[1.0, 0.0]),
        ("modell", &[1.0, 0.0]),
        ("null", &[1.0, 0.0]),
        ("stand", &[1.0, 0.0]),
        ("text", &[1.0, 0.0]),
    ]));
    let conn = site.file.conn();
    let set = |id: i64, change: &str| {
        conn.execute(
            &format!("UPDATE ai_embeddings SET {change} WHERE url_id = ?1"),
            [id],
        )
        .unwrap();
    };
    set(3, "dimensions = 1, vector = X'0000803F'");
    set(4, "model = 'anderes'");
    set(5, "vector = zeroblob(8)");
    set(6, "prompt_version = '0'");
    set(7, "input_hash = 'alt'");
    // Ein zweiter, veralteter Stand neben dem gültigen schadet nicht.
    let mut old = site.source.clone();
    old.prompt_version = "0".into();
    let vector = [0.0, 1.0];
    let row = NewEmbedding {
        url_id: 1,
        input_hash: "hash",
        vector: &vector,
    };
    embeddings::put(conn, &old, &[row]).unwrap();

    let cfg = config();
    let inputs: BTreeMap<i64, String> = (1..=7).map(|id| (id, "hash".into())).collect();
    let analysis = SemanticAnalysis::load(
        &site.file,
        &cfg,
        &site.source,
        Some(&inputs),
        SearchOptions::default(),
        &CancelToken::new(),
    )
    .unwrap();
    let result = rows(&analysis, &cfg);
    assert_eq!(addresses(&result), ["a", "b"]);
    assert!(close(result[0].closest.as_ref().unwrap().1, 0.6));
    assert_eq!(
        analysis.coverage(),
        Coverage {
            usable: 2,
            missing: 0,
            outdated: 2,
            other_model: 2,
            invalid: 1,
        }
    );
    // Ohne Angabe der heutigen Texte zählt der Vektor mit abweichendem Hash weiter.
    assert_eq!(site.rows(&cfg).len(), 3);
}

// spec: INTEG-187
#[test]
fn unnormalized_vectors_give_the_same_scores() {
    let list = fixture_pages("site");
    let expected = Site::new(&list).rows(&config());
    let scaled: Vec<Page> = list
        .into_iter()
        .zip([3.0, 0.001, 1e-20, 1e20, 7.0, 0.3, 11.0, 2.0, 5.0, 1e30])
        .map(|(mut p, factor)| {
            p.vector.iter_mut().for_each(|x| *x *= factor);
            p
        })
        .collect();
    for (a, b) in Site::new(&scaled).rows(&config()).iter().zip(&expected) {
        let ((pa, sa), (pb, sb)) = (a.closest.clone().unwrap(), b.closest.clone().unwrap());
        assert_eq!((&a.address, pa, a.similar), (&b.address, pb, b.similar));
        assert!(close(sa, sb) && close(a.relevance.unwrap(), b.relevance.unwrap()));
    }
}

// spec: INTEG-180
#[test]
fn switched_off_parts_leave_their_values_empty() {
    let site = Site::new(&fixture_pages("site"));
    let mut cfg = config();
    cfg.embeddings.low_relevance_enabled = false;
    assert!(site
        .rows(&cfg)
        .iter()
        .all(|r| r.relevance.is_none() && !r.low && r.similar.is_some()));
    cfg.embeddings.similarity_enabled = false;
    cfg.embeddings.low_relevance_enabled = true;
    assert!(site
        .rows(&cfg)
        .iter()
        .all(|r| r.relevance.is_some() && r.similar.is_none() && r.closest.is_none()));
}

// spec: INTEG-181
#[test]
fn empty_and_single_page_sets_work_on_both_paths() {
    let site = Site::new(&pages(&[("a", &[1.0, 0.0])]));
    let mut cfg = config();
    for options in [SearchOptions::default(), APPROXIMATE] {
        cfg.embeddings.rules.clear();
        let one = rows(&site.load(&cfg, options), &cfg);
        assert_eq!((one[0].closest.clone(), one[0].similar), (None, Some(0)));
        assert_eq!(one[0].relevance, Some(1.0));
        cfg.embeddings.rules = vec![rule(EmbeddingRuleMode::Include, "nichts")];
        assert!(rows(&site.load(&cfg, options), &cfg).is_empty());
    }
}

// spec: INTEG-181
// spec: INTEG-182
#[test]
fn thresholds_outside_their_range_are_rejected() {
    let site = Site::new(&fixture_pages("site"));
    let analysis = site.load(&config(), SearchOptions::default());
    let run = |similarity: f64, relevance: f64| {
        let mut cfg = config().embeddings;
        cfg.similarity_threshold = similarity;
        cfg.low_relevance_threshold = relevance;
        analysis.run(&cfg, &CancelToken::new()).map(|_| ())
    };
    for (similarity, relevance) in [(0.5, 0.0), (1.0, 1.0)] {
        run(similarity, relevance).unwrap();
    }
    for (similarity, relevance) in [
        (0.49, 0.4),
        (1.01, 0.4),
        (f64::NAN, 0.4),
        (0.9, -0.1),
        (0.9, 1.1),
    ] {
        assert!(matches!(
            run(similarity, relevance),
            Err(SemanticError::InvalidThreshold { .. })
        ));
    }
}

// spec: INTEG-181
#[test]
fn cancelling_gives_no_partial_result_and_a_finished_run_reports_full_progress() {
    let site = Site::new(&fixture_pages("site"));
    let cfg = config();
    let cancelled = CancelToken::new();
    cancelled.cancel();
    let load = SemanticAnalysis::load(
        &site.file,
        &cfg,
        &site.source,
        None,
        SearchOptions::default(),
        &cancelled,
    );
    assert!(matches!(load, Err(SemanticError::Cancelled(_))));
    for options in [SearchOptions::default(), APPROXIMATE] {
        let analysis = site.load(&cfg, options);
        assert!(matches!(
            analysis.run(&cfg.embeddings, &cancelled),
            Err(SemanticError::Cancelled(_))
        ));
        let token = CancelToken::new();
        analysis.run(&cfg.embeddings, &token).unwrap();
        assert_eq!(token.progress(), 1.0);
    }
}

// spec: INTEG-181
#[test]
fn url_ids_and_file_order_do_not_change_the_result() {
    let list = fixture_pages("site");
    let cfg = config();
    let expected = Site::new(&list).rows(&cfg);
    assert_eq!(
        Site::with_ids(&list, |i| 100 - i as i64).rows(&cfg),
        expected
    );
    assert_eq!(
        Site::with_ids(&list, |i| (i as i64 * 7) % 10 + 1).rows(&cfg),
        expected
    );
}
