//! Tabelle `ai_embeddings` (INTEG-180, INTEG-187, INTEG-188): Vektoren schreiben und bitgleich lesen, Sätze und Stände trennen,
//! ungültige Vektoren abweisen.
mod store_common;

use std::path::Path;

use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::{CrawlFile, OpenMode, StorageProfile, StoreError};

fn crawl(dir: &Path, urls: i64) -> CrawlFile {
    let path = store_common::new_crawl(dir, "vektoren.ospider", StorageProfile::default());
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    for id in 1..=urls {
        file.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length) \
                 VALUES(?1,'https://embed.test/'||?1,'https://embed.test/'||?1,'https://embed.test',1,'Done','Link',0,20)",
                [id],
            )
            .unwrap();
    }
    file
}

fn source(prompt: &str, version: &str, model: &str, dimensions: u32) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: prompt.into(),
        prompt_version: version.into(),
        provider: "openai".into(),
        model: model.into(),
        dimensions,
    }
}

fn new<'a>(url_id: i64, input_hash: &'a str, vector: &'a [f32]) -> NewEmbedding<'a> {
    NewEmbedding {
        url_id,
        input_hash,
        vector,
    }
}

type Stored = (i64, String, String, u32, String, Vec<f32>);

fn read(file: &CrawlFile, set: &EmbeddingSource) -> Vec<Stored> {
    let mut rows = Vec::new();
    embeddings::for_each(file.conn(), set, |r| {
        let mut vector = Vec::new();
        assert!(embeddings::decode_into(r.vector, r.dimensions, &mut vector));
        rows.push((
            r.url_id,
            r.prompt_version.into(),
            r.model.into(),
            r.dimensions,
            r.input_hash.into(),
            vector,
        ));
        true
    })
    .unwrap();
    rows
}

// spec: INTEG-180
// spec: AI-008
#[test]
fn vectors_are_stored_as_little_endian_f32_and_read_bit_identical() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl(dir.path(), 2);
    let set = source("satz", "1", "modell", 3);
    let first = [1.0_f32, -0.1, f32::MIN_POSITIVE];
    embeddings::put(
        file.conn(),
        &set,
        &[new(2, "h2", &[0.0, 0.0, 1.0]), new(1, "h1", &first)],
    )
    .unwrap();
    let blob: Vec<u8> = file
        .conn()
        .query_row("SELECT vector FROM ai_embeddings WHERE url_id=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(blob[..4], [0, 0, 0x80, 0x3f]);
    assert_eq!(blob.len(), 12);
    let rows = read(&file, &set);
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(
        rows[0].5.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        first.map(f32::to_bits)
    );
}

// spec: INTEG-180
#[test]
fn a_new_vector_replaces_the_old_one_of_the_same_state() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl(dir.path(), 1);
    let set = source("satz", "1", "modell", 2);
    embeddings::put(file.conn(), &set, &[new(1, "alt", &[1.0, 0.0])]).unwrap();
    embeddings::put(file.conn(), &set, &[new(1, "neu", &[0.0, 1.0])]).unwrap();
    let rows = read(&file, &set);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].4.as_str(), &rows[0].5[..]),
        ("neu", &[0.0, 1.0][..])
    );
    // Der Hash des gesendeten Texts erspart eine erneute Anfrage – nur für genau dieselbe Herkunft.
    let hashes = embeddings::input_hashes(file.conn(), &set).unwrap();
    assert_eq!(hashes.into_iter().collect::<Vec<_>>(), [(1, "neu".into())]);
    for other in [
        source("satz", "2", "modell", 2),
        source("satz", "1", "anderes", 2),
        source("satz", "1", "modell", 3),
        source("anderer", "1", "modell", 2),
    ] {
        assert!(embeddings::input_hashes(file.conn(), &other)
            .unwrap()
            .is_empty());
    }
}

// spec: INTEG-188
#[test]
fn sets_and_states_are_kept_apart() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl(dir.path(), 2);
    let a1 = source("a", "1", "modell-a", 2);
    let a2 = source("a", "2", "modell-a", 2);
    let b = source("b", "1", "modell-b", 1);
    for set in [&b, &a2] {
        let vector = vec![1.0; set.dimensions as usize];
        embeddings::put(file.conn(), set, &[new(1, "h", &vector)]).unwrap();
    }
    embeddings::put(
        file.conn(),
        &a1,
        &[new(1, "h", &[1.0, 0.0]), new(2, "h", &[1.0, 0.0])],
    )
    .unwrap();
    let sets: Vec<_> = embeddings::sets(file.conn())
        .unwrap()
        .into_iter()
        .map(|s| (s.source, s.vectors))
        .collect();
    assert_eq!(sets, [(a1.clone(), 2), (a2, 1), (b, 1)]);
    let states: Vec<_> = read(&file, &a1).into_iter().map(|r| (r.0, r.1)).collect();
    assert_eq!(states, [(1, "1".into()), (1, "2".into()), (2, "1".into())]);
    // Vorzeitiges Ende auf Wunsch des Besuchers
    let mut seen = 0;
    embeddings::for_each(file.conn(), &a1, |_| {
        seen += 1;
        false
    })
    .unwrap();
    assert_eq!(seen, 1);
}

// spec: INTEG-180
// spec: INTEG-188
#[test]
fn another_provider_model_or_dimension_keeps_the_earlier_vectors() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl(dir.path(), 2);
    let first = source("satz", "1", "modell-a", 2);
    let model = source("satz", "1", "modell-b", 2);
    let dimension = source("satz", "1", "modell-a", 1);
    let mut provider = first.clone();
    provider.provider = "gemini".into();
    embeddings::put(
        file.conn(),
        &first,
        &[new(1, "h1", &[1.0, 0.0]), new(2, "h2", &[0.0, 1.0])],
    )
    .unwrap();
    let before = read(&file, &first);
    for set in [&model, &dimension, &provider] {
        // Für den neuen Satz spart der frühere keine Anfrage.
        assert!(embeddings::input_hashes(file.conn(), set)
            .unwrap()
            .is_empty());
        let vector = vec![0.5; set.dimensions as usize];
        embeddings::put(file.conn(), set, &[new(1, "h1", &vector)]).unwrap();
        assert_eq!(read(&file, set).len(), 1);
    }
    // Zurück zum ersten Satz: alle Vektoren und Hashes sind noch da.
    assert_eq!(read(&file, &first), before);
    assert_eq!(
        embeddings::input_hashes(file.conn(), &first).unwrap().len(),
        2
    );
    assert_eq!(embeddings::sets(file.conn()).unwrap().len(), 4);
    let others = |set| embeddings::urls_in_other_sets(file.conn(), set).unwrap();
    assert_eq!(others(&first).into_iter().collect::<Vec<_>>(), [1]);
    assert_eq!(others(&model).into_iter().collect::<Vec<_>>(), [1, 2]);
}

// spec: INTEG-180
// spec: INTEG-187
#[test]
fn invalid_vectors_are_rejected_and_nothing_of_the_batch_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl(dir.path(), 2);
    let set = source("satz", "1", "modell", 2);
    for bad in [
        &[1.0_f32][..],
        &[1.0, 0.0, 0.0],
        &[],
        &[0.0, -0.0],
        &[f32::NAN, 1.0],
        &[f32::INFINITY, 1.0],
    ] {
        let rows = [new(1, "h", &[1.0, 0.0]), new(2, "h", bad)];
        assert!(
            matches!(
                embeddings::put(file.conn(), &set, &rows),
                Err(StoreError::InvalidInput(_))
            ),
            "{bad:?}"
        );
    }
    // Scheitert SQLite erst bei der zweiten Zeile (hier am Fremdschlüssel), bleibt die erste nicht zurück.
    file.conn()
        .pragma_update(None, "foreign_keys", true)
        .unwrap();
    let rows = [new(1, "h", &[1.0, 0.0]), new(99, "h", &[1.0, 0.0])];
    assert!(embeddings::put(file.conn(), &set, &rows).is_err());
    assert!(read(&file, &set).is_empty());
}

// spec: INTEG-180
#[test]
fn damaged_bytes_are_reported_and_leave_the_buffer_unchanged() {
    let mut out = vec![7.0];
    let nan: Vec<u8> = [1.0, f32::NAN]
        .iter()
        .flat_map(|x: &f32| x.to_le_bytes())
        .collect();
    for (bytes, dimensions) in [
        (&[0_u8; 8][..], 2),
        (&nan[..], 2),
        (&nan[..4], 2),
        (&nan[..], 1),
        (&[][..], 0),
    ] {
        assert!(!embeddings::decode_into(bytes, dimensions, &mut out));
        assert_eq!(out, [7.0]);
    }
}
