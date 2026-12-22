//! Unabhängige Abnahmetests E01: gespeicherte Vektoren in der Crawl-Datei.
//!
//! Erwartungen ausschließlich aus `docs/spec/04-custom-integrations.md` (INTEG-180, INTEG-188).
// acceptance: independent

use std::collections::BTreeMap;
use std::path::PathBuf;

use os_model::time::{IdSource, SeededIds};
use os_model::{CrawlConfig, CrawlMode, Timestamp};
use os_store::ai::embeddings::{
    decode_into, for_each, input_hashes, put, sets, EmbeddingSource, NewEmbedding,
};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};

fn site(urls: i64) -> (tempfile::TempDir, PathBuf, CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("e01.ospider");
    let created_at = Timestamp::from_db("2026-12-22T08:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: SeededIds::new(180).new_crawl_id(created_at),
        mode: CrawlMode::Spider,
        start_url: Some("https://site.test/".into()),
        list_source: None,
        project: "Projekt".into(),
        name: "E01".into(),
        config: CrawlConfig::default(),
        created_at,
    };
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    for id in 1..=urls {
        file.conn()
            .execute(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length) \
                 VALUES (?1, ?2, ?2, 'https://site.test', 1, 'Done', 'Link', 0, 20)",
                rusqlite::params![id, format!("https://site.test/{id}")],
            )
            .unwrap();
    }
    (dir, path, file)
}

fn source(prompt: &str, provider: &str, model: &str, dimensions: u32) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: prompt.into(),
        prompt_version: "1".into(),
        provider: provider.into(),
        model: model.into(),
        dimensions,
    }
}

fn page_set() -> EmbeddingSource {
    source(
        "system:page-embedding",
        "openai",
        "text-embedding-3-small",
        4,
    )
}

fn row<'a>(url_id: i64, input_hash: &'a str, vector: &'a [f32]) -> NewEmbedding<'a> {
    NewEmbedding {
        url_id,
        input_hash,
        vector,
    }
}

/// Bitmuster je URL für genau eine Herkunft.
fn stored(file: &CrawlFile, source: &EmbeddingSource) -> BTreeMap<i64, Vec<u32>> {
    let mut out = BTreeMap::new();
    for_each(file.conn(), &source.prompt_id, |r| {
        let same = r.prompt_version == source.prompt_version
            && r.provider == source.provider
            && r.model == source.model
            && r.dimensions == source.dimensions;
        if same {
            let mut values = Vec::new();
            assert!(decode_into(r.vector, r.dimensions, &mut values));
            let bits = values.iter().map(|x| x.to_bits()).collect();
            assert!(out.insert(r.url_id, bits).is_none(), "zwei Vektoren je URL");
        }
        true
    })
    .unwrap();
    out
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

// spec: INTEG-180
// acceptance: independent
// „Vektoren werden je URL in der Crawl-Datei gespeichert (float32)“: bitgleich nach dem erneuten Öffnen, 4 Byte je Dimension.
#[test]
fn vectors_are_bit_identical_after_reopening() {
    let (_dir, path, file) = site(3);
    let set = page_set();
    let vectors: [&[f32]; 3] = [
        &[0.1, -0.2, 1.0 / 3.0, -0.0],
        &[f32::MAX, f32::MIN, f32::MIN_POSITIVE, f32::EPSILON],
        &[f32::from_bits(1), 0.0, 0.0, 0.0],
    ];
    let rows: Vec<_> = (1..).zip(vectors).map(|(id, v)| row(id, "h", v)).collect();
    put(file.conn(), &set, &rows).unwrap();
    drop(file);
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let found = stored(&file, &set);
    assert_eq!(found.len(), 3);
    for (id, vector) in (1..).zip(vectors) {
        assert_eq!(found[&id], bits(vector), "URL {id}");
    }
    let bytes: Vec<u8> = file
        .conn()
        .query_row(
            "SELECT vector FROM ai_embeddings WHERE url_id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let wanted: Vec<u8> = vectors[0].iter().flat_map(|x| x.to_le_bytes()).collect();
    assert_eq!(bytes, wanted);
}

// spec: INTEG-180
// acceptance: independent
// Genau ein Vektor fester Dimension je URL; der Hash des gesendeten Texts bleibt mit ihm gespeichert und wird mit ihm ersetzt.
#[test]
fn a_new_vector_replaces_the_old_one_with_its_text_hash() {
    let (_dir, path, file) = site(2);
    let set = page_set();
    let old = [1.0, 2.0, 3.0, 4.0];
    let new = [4.0, 3.0, 2.0, 1.0];
    put(
        file.conn(),
        &set,
        &[row(1, "alt", &old), row(2, "gleich", &old)],
    )
    .unwrap();
    put(file.conn(), &set, &[row(1, "neu", &new)]).unwrap();
    drop(file);
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let found = stored(&file, &set);
    assert_eq!(found[&1], bits(&new));
    assert_eq!(found[&2], bits(&old));
    let hashes = input_hashes(file.conn(), &set).unwrap();
    let wanted = BTreeMap::from([(1, "neu".to_string()), (2, "gleich".to_string())]);
    assert_eq!(hashes, wanted);
}

// spec: INTEG-180
// acceptance: independent
// Falsche Dimension, leerer Vektor, Nullvektor, NaN und unendliche Werte werden abgelehnt; die gültigen Zeilen desselben Aufrufs
// werden dann auch nicht gespeichert, vorhandene bleiben.
#[test]
fn unusable_vectors_are_rejected_without_a_trace() {
    let (_dir, _path, file) = site(3);
    let set = page_set();
    let good = [1.0, 0.0, 0.0, 0.0];
    put(file.conn(), &set, &[row(1, "vorher", &good)]).unwrap();
    let bad: [&[f32]; 9] = [
        &[],
        &[1.0, 2.0, 3.0],
        &[1.0, 2.0, 3.0, 4.0, 5.0],
        &[0.0, 0.0, 0.0, 0.0],
        &[-0.0, 0.0, -0.0, 0.0],
        &[1.0, f32::NAN, 0.0, 0.0],
        &[1.0, 0.0, 0.0, f32::INFINITY],
        &[f32::NEG_INFINITY, 0.0, 0.0, 0.0],
        &[f32::NAN; 4],
    ];
    for vector in bad {
        let rows = [
            row(1, "nachher", &[9.0; 4]),
            row(2, "h", vector),
            row(3, "h", &good),
        ];
        assert!(put(file.conn(), &set, &rows).is_err(), "{vector:?}");
        assert_eq!(stored(&file, &set), BTreeMap::from([(1, bits(&good))]));
        assert_eq!(input_hashes(file.conn(), &set).unwrap()[&1], "vorher");
    }
}

// spec: INTEG-188
// acceptance: independent
// „Sind mehrere Embedding-Prompts konfiguriert, werden alle gespeichert“: Sätze stehen nebeneinander und lassen sich aufzählen.
#[test]
fn several_sets_are_kept_side_by_side() {
    let (_dir, path, file) = site(2);
    let gemini = source("a-gemini", "gemini", "gemini-embedding-001", 3);
    let ollama = source("b-ollama", "ollama", "nomic-embed-text", 2);
    put(
        file.conn(),
        &gemini,
        &[
            row(1, "h1", &[1.0, 2.0, 3.0]),
            row(2, "h2", &[3.0, 2.0, 1.0]),
        ],
    )
    .unwrap();
    put(file.conn(), &ollama, &[row(1, "h1", &[5.0, 6.0])]).unwrap();
    drop(file);
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let found: Vec<_> = sets(file.conn())
        .unwrap()
        .into_iter()
        .map(|s| (s.source, s.vectors))
        .collect();
    assert_eq!(found, [(gemini.clone(), 2), (ollama.clone(), 1)]);
    assert_eq!(stored(&file, &gemini)[&1], bits(&[1.0, 2.0, 3.0]));
    assert_eq!(
        stored(&file, &ollama),
        BTreeMap::from([(1, bits(&[5.0, 6.0]))])
    );
}

// spec: INTEG-180
// acceptance: independent
// Nachtrag 22.12.2026: Vektoren des mitgelieferten Prompts liegen immer unter `system:page-embedding`, Version 1. Nach einem
// Wechsel des Modells und zurück müssen die Werte des früheren Satzes ohne neue Anfrage da sein, also bleiben beide gespeichert.
#[test]
fn changing_the_model_keeps_the_vectors_of_the_earlier_model() {
    let (_dir, _path, file) = site(1);
    let openai = page_set();
    let custom = source("system:page-embedding", "custom:test", "embed-only", 4);
    let first = [1.0, 0.0, 0.0, 0.0];
    let second = [0.0, 1.0, 0.0, 0.0];
    put(file.conn(), &openai, &[row(1, "h", &first)]).unwrap();
    put(file.conn(), &custom, &[row(1, "h", &second)]).unwrap();
    assert_eq!(stored(&file, &custom), BTreeMap::from([(1, bits(&second))]));
    assert_eq!(stored(&file, &openai), BTreeMap::from([(1, bits(&first))]));
    // Der Hash des früheren Satzes erspart die erneute Anfrage.
    assert_eq!(
        input_hashes(file.conn(), &openai).unwrap(),
        BTreeMap::from([(1, "h".to_string())])
    );
}
