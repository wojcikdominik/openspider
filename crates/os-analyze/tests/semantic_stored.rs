//! Gespeicherte Ergebnisse der semantischen Analyse (INTEG-181 bis INTEG-184, INTEG-188) gegen die Vektoren aus
//! `tests/fixtures/integ-embed/site`.
#[path = "framework_common.rs"]
mod common;

use std::path::Path;

use os_analyze::semantic::{stored, Partner, SearchOptions, SemanticAnalysis, SemanticRow};
use os_model::config::{EmbeddingRule, EmbeddingRuleMode};
use os_model::{CancelToken, CrawlConfig, Timestamp};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::{CrawlFile, OpenMode};

const HASH: &str = "hash";

fn source(prompt: &str, dimensions: usize) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: prompt.into(),
        prompt_version: "1".into(),
        provider: "mock".into(),
        model: "modell".into(),
        dimensions: u32::try_from(dimensions).unwrap(),
    }
}

fn insert_page(file: &CrawlFile, source: &EmbeddingSource, id: i64, address: &str, vector: &[f32]) {
    let row = common::row(id, address)
        .text("content_class", "HTML")
        .int("status_code", 200)
        .text("indexability", "Indexable");
    common::insert(file, &[row]);
    let new = NewEmbedding {
        url_id: id,
        input_hash: HASH,
        vector,
    };
    embeddings::put(file.conn(), source, &[new]).unwrap();
}

/// Die Fixture-Site in einer Crawl-Datei.
fn site(file: &CrawlFile) -> EmbeddingSource {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/integ-embed/site/vectors.json");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut found = None;
    for (id, page) in (1..).zip(json["pages"].as_array().unwrap()) {
        let vector: Vec<f32> = page["vector"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap() as f32)
            .collect();
        let source = found.get_or_insert_with(|| source("satz", vector.len()));
        insert_page(file, source, id, page["address"].as_str().unwrap(), &vector);
    }
    found.unwrap()
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg.embeddings.similarity_enabled = true;
    cfg.embeddings.low_relevance_enabled = true;
    cfg
}

fn at(day: u32) -> Timestamp {
    Timestamp::from_db(&format!("2026-12-{day:02}T10:00:00.000Z")).unwrap()
}

fn load(file: &CrawlFile, cfg: &CrawlConfig, source: &EmbeddingSource) -> SemanticAnalysis {
    let options = SearchOptions::default();
    SemanticAnalysis::load(file, cfg, source, None, options, &CancelToken::new()).unwrap()
}

/// Rechnet und speichert; liefert den Rechenkern für Vergleiche.
fn compute(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    source: &EmbeddingSource,
    day: u32,
) -> SemanticAnalysis {
    let analysis = load(file, cfg, source);
    let cancel = CancelToken::new();
    let rows = analysis.run(&cfg.embeddings, &cancel).unwrap();
    stored::save(
        file.conn(),
        source,
        &cfg.embeddings,
        &rows,
        |r| analysis.partners(r.url_id, &cfg.embeddings, &cancel),
        at(day),
    )
    .unwrap();
    analysis
}

/// Zeile bzw. Partner ohne Leihe; die Debug-Form enthält jedes Feld ungerundet.
fn stored_rows(file: &CrawlFile, prompt: &str) -> Vec<String> {
    let mut out = Vec::new();
    stored::for_each_row(file.conn(), prompt, |r: SemanticRow<'_>| {
        out.push(format!("{r:?}"));
    })
    .unwrap();
    out
}

fn stored_partners(file: &CrawlFile, prompt: &str, url: i64) -> Vec<String> {
    let mut out = Vec::new();
    stored::for_each_partner(file.conn(), prompt, url, |p: Partner<'_>| {
        out.push(format!("{p:?}"));
    })
    .unwrap();
    out
}

// spec: INTEG-181, INTEG-182, INTEG-183
#[test]
fn stored_values_and_pairs_equal_the_computed_ones_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = common::create(dir.path(), "semantik.ospider", 0xe01);
    let source = site(&file);
    let cfg = config();
    let analysis = compute(&file, &cfg, &source, 22);
    drop(file);

    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let cancel = CancelToken::new();
    let rows = analysis.run(&cfg.embeddings, &cancel).unwrap();
    let expected: Vec<String> = rows.iter().map(|r| format!("{r:?}")).collect();
    assert_eq!(stored_rows(&file, "satz"), expected);
    let mut pairs = 0;
    for row in &rows {
        let partners = analysis
            .partners(row.url_id, &cfg.embeddings, &cancel)
            .unwrap();
        let expected: Vec<String> = partners.iter().map(|p| format!("{p:?}")).collect();
        let found = stored_partners(&file, "satz", row.url_id);
        assert_eq!(found, expected, "{}", row.address);
        assert_eq!(Some(found.len()), row.similar.map(|n| n as usize));
        pairs += found.len();
    }
    assert!(pairs >= 6, "die drei Laufschuh-Seiten: {pairs}");
    assert!(rows.iter().any(|r| r.low_relevance));

    let run = stored::run(file.conn(), "satz").unwrap().unwrap();
    assert_eq!((run.source, run.computed_at), (source, at(22)));
    assert_eq!(run.config.similarity_threshold, 0.95);
    assert!(stored::run(file.conn(), "anderer").unwrap().is_none());
    assert!(stored_rows(&file, "anderer").is_empty());
}

// spec: INTEG-180, INTEG-181, INTEG-182, INTEG-184, INTEG-188
#[test]
fn a_result_is_outdated_after_another_threshold_rule_model_or_vector() {
    let dir = tempfile::tempdir().unwrap();
    let (_, file) = common::create(dir.path(), "semantik.ospider", 0xe01);
    let source = site(&file);
    let cfg = config();
    compute(&file, &cfg, &source, 22);
    let run = stored::run(file.conn(), "satz").unwrap().unwrap();
    let current = |source: &EmbeddingSource, cfg: &CrawlConfig| {
        run.is_current(file.conn(), source, &cfg.embeddings)
            .unwrap()
    };
    assert!(current(&source, &cfg));
    let mut same = cfg.clone();
    same.embeddings.enabled = false;
    same.embeddings.source_prompt = Some("satz".into());
    assert!(current(&source, &same), "Schalter und Quelle ändern nichts");

    let mut threshold = cfg.clone();
    threshold.embeddings.similarity_threshold = 0.98;
    let mut relevance = cfg.clone();
    relevance.embeddings.low_relevance_threshold = 0.5;
    let mut rules = cfg.clone();
    rules.embeddings.rules.push(EmbeddingRule {
        mode: EmbeddingRuleMode::Exclude,
        regex: "steuer".into(),
    });
    for changed in [threshold, relevance, rules] {
        assert!(!current(&source, &changed));
    }
    let mut version = source.clone();
    version.prompt_version = "2".into();
    let mut model = source.clone();
    model.model = "anderes".into();
    assert!(!current(&version, &cfg) && !current(&model, &cfg));

    // Derselbe Text ergibt denselben Stand, ein geänderter oder zusätzlicher Vektor nicht.
    let vector = vec![1.0; source.dimensions as usize];
    let put = |url_id: i64, input_hash: &str| {
        let row = NewEmbedding {
            url_id,
            input_hash,
            vector: &vector,
        };
        embeddings::put(file.conn(), &source, &[row]).unwrap();
    };
    put(1, "neuer Text");
    assert!(!current(&source, &cfg));
    put(1, HASH);
    assert!(current(&source, &cfg));
    put(99, HASH);
    assert!(!current(&source, &cfg));
}

// spec: INTEG-181, INTEG-188
#[test]
fn a_new_run_replaces_only_its_own_set_and_a_failed_one_keeps_the_old() {
    let dir = tempfile::tempdir().unwrap();
    let (_, file) = common::create(dir.path(), "semantik.ospider", 0xe01);
    let first = site(&file);
    let second = source("zweiter", 2);
    for url_id in [1, 2] {
        let row = NewEmbedding {
            url_id,
            input_hash: HASH,
            vector: &[1.0, 0.0],
        };
        embeddings::put(file.conn(), &second, &[row]).unwrap();
    }
    let mut cfg = config();
    compute(&file, &cfg, &first, 20);
    compute(&file, &cfg, &second, 21);
    let kept = stored_rows(&file, "zweiter");
    assert_eq!(kept.len(), 2);
    assert_eq!(stored_partners(&file, "zweiter", 1).len(), 1);

    // Höhere Schwelle: keine Paare mehr, der andere Satz bleibt.
    cfg.embeddings.similarity_threshold = 0.98;
    let analysis = compute(&file, &cfg, &first, 22);
    let count = |sql: &str| -> i64 { file.conn().query_row(sql, [], |r| r.get(0)).unwrap() };
    let pairs = "SELECT count(*) FROM semantic_pairs WHERE prompt_id = 'satz'";
    let after = count(pairs);
    let similar: u32 = analysis
        .run(&cfg.embeddings, &CancelToken::new())
        .unwrap()
        .iter()
        .filter_map(|r| r.similar)
        .sum();
    assert_eq!(after, i64::from(similar));
    assert_eq!(stored_rows(&file, "zweiter"), kept);

    // Abbruch beim Sammeln der Partner: das frühere Ergebnis bleibt vollständig.
    cfg.embeddings.similarity_threshold = 0.5;
    let before = stored_rows(&file, "satz");
    let cancel = CancelToken::new();
    let rows = analysis.run(&cfg.embeddings, &cancel).unwrap();
    cancel.cancel();
    let failed = stored::save(
        file.conn(),
        &first,
        &cfg.embeddings,
        &rows,
        |r| analysis.partners(r.url_id, &cfg.embeddings, &cancel),
        at(23),
    );
    assert!(failed.is_err());
    assert_eq!(stored_rows(&file, "satz"), before);
    let run = stored::run(file.conn(), "satz").unwrap().unwrap();
    assert_eq!(run.computed_at, at(22));
}

// spec: INTEG-180, INTEG-188
#[test]
fn switching_the_model_and_back_needs_no_new_vectors_and_marks_the_result_outdated() {
    let dir = tempfile::tempdir().unwrap();
    let (_, file) = common::create(dir.path(), "semantik.ospider", 0xe01);
    let first = site(&file);
    let mut second = first.clone();
    second.model = "anderes".into();
    second.dimensions = 2;
    let cfg = config();
    compute(&file, &cfg, &first, 20);
    let original = stored_rows(&file, "satz");
    let hashes = embeddings::input_hashes(file.conn(), &first).unwrap();
    let is_current = |source: &EmbeddingSource| {
        let run = stored::run(file.conn(), "satz").unwrap().unwrap();
        run.is_current(file.conn(), source, &cfg.embeddings)
            .unwrap()
    };
    // Der andere Satz ist gewählt, aber noch nicht gerechnet: Das gespeicherte Ergebnis gilt nicht für ihn.
    assert!(is_current(&first) && !is_current(&second));
    for url_id in [1, 2] {
        let row = NewEmbedding {
            url_id,
            input_hash: HASH,
            vector: &[1.0, 0.0],
        };
        embeddings::put(file.conn(), &second, &[row]).unwrap();
    }
    assert!(is_current(&first), "fremde Vektoren ändern den Stand nicht");

    // Der zweite Satz vergleicht nur seine zwei Vektoren; die übrigen Seiten haben einen des ersten.
    let coverage = compute(&file, &cfg, &second, 21).coverage();
    assert_eq!((coverage.usable, coverage.missing), (2, 0));
    assert_eq!(coverage.other_model, original.len() - 2);
    assert_eq!(stored_rows(&file, "satz").len(), 2);
    assert!(!is_current(&first) && is_current(&second));

    // Zurück: dieselben Vektoren, dieselben Werte, nichts neu anzufordern.
    assert_eq!(
        embeddings::input_hashes(file.conn(), &first).unwrap(),
        hashes
    );
    compute(&file, &cfg, &first, 22);
    assert_eq!(stored_rows(&file, "satz"), original);
    assert!(is_current(&first) && !is_current(&second));
}

// spec: INTEG-181, INTEG-183
#[test]
fn stored_partners_are_capped_per_url_and_the_count_stays_complete() {
    let dir = tempfile::tempdir().unwrap();
    let (_, file) = common::create(dir.path(), "semantik.ospider", 0xe01);
    let source = source("satz", 2);
    let pages = i64::try_from(stored::MAX_PARTNERS).unwrap() + 3;
    for id in 1..=pages {
        // Gleiche Richtung, also überall Wert 1; die Adresse entscheidet die Reihenfolge.
        let address = format!("https://embed.test/{id:04}");
        insert_page(&file, &source, id, &address, &[1.0, 0.0]);
    }
    compute(&file, &config(), &source, 22);
    let partners = stored_partners(&file, "satz", 1);
    assert_eq!(partners.len(), stored::MAX_PARTNERS);
    assert!(partners[0].contains("https://embed.test/0002"));
    let mut counts = Vec::new();
    stored::for_each_row(file.conn(), "satz", |r| counts.push(r.similar)).unwrap();
    assert_eq!(
        counts,
        vec![Some(u32::try_from(pages - 1).unwrap()); pages as usize]
    );
}
