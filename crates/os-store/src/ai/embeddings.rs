//! Gespeicherte Vektoren `ai_embeddings` (INTEG-180, INTEG-187, INTEG-188): je (URL, Prompt, Stand, Anbieter, Modell, Dimension) ein
//! Vektor. Ein Modellwechsel lässt den früheren Satz stehen.
//!
//! Vektoren liegen als `f32` in Little-Endian-Bytefolge vor, unabhängig von der Plattform. Diese Schicht prüft nur die Form
//! (Länge, endliche Werte, kein Nullvektor); welcher Vektor zu Modell, Dimension und Stand der Analyse passt, entscheidet
//! `os_analyze::semantic`. Normalisiert wird beim Anbieter (AI-008) und erneut beim Rechnen (INTEG-187).
use std::collections::{BTreeMap, BTreeSet};

use crate::error::StoreError;

/// Tabellenname (stabil über Paketübergaben).
pub const TABLE: &str = "ai_embeddings";

/// Verbindungstyp, damit Aufrufer ohne eigene `rusqlite`-Abhängigkeit ihn benennen können.
pub type Connection = rusqlite::Connection;

/// Herkunft eines Vektors: Embedding-Satz (Prompt), sein Stand sowie Anbieter, Modell und Dimension.
///
/// Der Embedding-Prompt (INTEG-166) wird erst später gebaut; bis dahin gibt der Aufrufer diese Angaben vor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EmbeddingSource {
    /// Kennung des Embedding-Satzes (`embeddings.source_prompt`).
    pub prompt_id: String,
    /// Stand des Satzes; ein anderer Stand gilt als veraltet.
    pub prompt_version: String,
    pub provider: String,
    pub model: String,
    pub dimensions: u32,
}

/// Eine Zeile zum Schreiben.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NewEmbedding<'a> {
    pub url_id: i64,
    /// SHA-256 (hex) des gesendeten Texts (INTEG-180: unveränderter Text → keine neue Anfrage).
    pub input_hash: &'a str,
    pub vector: &'a [f32],
}

/// Eine gelesene Zeile; geliehen, damit ein Lauf über alle Vektoren nichts zwischenspeichert.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddingRow<'a> {
    pub url_id: i64,
    pub prompt_version: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub dimensions: u32,
    pub input_hash: &'a str,
    /// Rohbytes; [`decode_into`] liest sie.
    pub vector: &'a [u8],
}

/// Ein in der Crawl-Datei vorhandener Embedding-Satz (INTEG-188).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSet {
    pub source: EmbeddingSource,
    pub vectors: u64,
}

fn check(source: &EmbeddingSource, row: &NewEmbedding<'_>) -> Result<(), StoreError> {
    let expected = usize::try_from(source.dimensions).unwrap_or(usize::MAX);
    if row.vector.is_empty() || row.vector.len() != expected {
        return Err(StoreError::InvalidInput(format!(
            "ai_embeddings: URL {} hat {} statt {expected} Dimensionen",
            row.url_id,
            row.vector.len()
        )));
    }
    if row.vector.iter().any(|x| !x.is_finite()) || row.vector.iter().all(|x| *x == 0.0) {
        return Err(StoreError::InvalidInput(format!(
            "ai_embeddings: Vektor der URL {} ist null oder nicht endlich",
            row.url_id
        )));
    }
    Ok(())
}

/// Speichert Vektoren eines Satzes. Ersetzt wird nur eine Zeile mit derselben Herkunft; andere Modelle bleiben. Ist eine Zeile ungültig,
/// wird keine gespeichert. Läuft auch innerhalb einer Transaktion des Aufrufers.
pub fn put(
    conn: &Connection,
    source: &EmbeddingSource,
    rows: &[NewEmbedding<'_>],
) -> Result<(), StoreError> {
    for row in rows {
        check(source, row)?;
    }
    conn.execute_batch("SAVEPOINT ai_embeddings_put")?;
    let result = insert(conn, source, rows);
    conn.execute_batch(if result.is_ok() {
        "RELEASE ai_embeddings_put"
    } else {
        "ROLLBACK TO ai_embeddings_put; RELEASE ai_embeddings_put"
    })?;
    result
}

fn insert(
    conn: &Connection,
    source: &EmbeddingSource,
    rows: &[NewEmbedding<'_>],
) -> Result<(), StoreError> {
    let mut stmt = conn.prepare_cached(
        "INSERT OR REPLACE INTO ai_embeddings \
         (url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for row in rows {
        let bytes: Vec<u8> = row.vector.iter().flat_map(|x| x.to_le_bytes()).collect();
        stmt.execute(rusqlite::params![
            row.url_id,
            source.prompt_id,
            source.prompt_version,
            source.provider,
            source.model,
            source.dimensions,
            row.input_hash,
            bytes,
        ])?;
    }
    Ok(())
}

/// Hängt die Werte eines gespeicherten Vektors an `out` an. `false` (und `out` unverändert), wenn die Bytes nicht zur Dimension
/// passen, ein Wert nicht endlich oder der Vektor null ist.
pub fn decode_into(bytes: &[u8], dimensions: u32, out: &mut Vec<f32>) -> bool {
    let start = out.len();
    if dimensions == 0 || u64::try_from(bytes.len()).ok() != Some(u64::from(dimensions) * 4) {
        return false;
    }
    out.extend(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b)),
    );
    let vector = &out[start..];
    let valid = vector.iter().all(|x| x.is_finite()) && vector.iter().any(|x| *x != 0.0);
    if !valid {
        out.truncate(start);
    }
    valid
}

/// Besucht die Zeilen eines Satzes, also mit Prompt, Anbieter, Modell und Dimension von `source`, in allen Ständen, sortiert nach
/// URL und Stand. Gibt `visit` `false` zurück, endet der Lauf.
pub fn for_each(
    conn: &Connection,
    source: &EmbeddingSource,
    mut visit: impl FnMut(EmbeddingRow<'_>) -> bool,
) -> Result<(), StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT url_id, prompt_version, provider, model, dimensions, input_hash, vector \
         FROM ai_embeddings WHERE prompt_id = ?1 AND provider = ?2 AND model = ?3 AND dimensions = ?4 \
         ORDER BY url_id, prompt_version",
    )?;
    let mut rows = stmt.query(rusqlite::params![
        source.prompt_id,
        source.provider,
        source.model,
        source.dimensions
    ])?;
    while let Some(row) = rows.next()? {
        let text = |i: usize| -> Result<&str, StoreError> {
            row.get_ref(i)?
                .as_str()
                .map_err(|e| invalid_column(i, rusqlite::types::Type::Text, e))
        };
        let go_on = visit(EmbeddingRow {
            url_id: row.get(0)?,
            prompt_version: text(1)?,
            provider: text(2)?,
            model: text(3)?,
            dimensions: row.get(4)?,
            input_hash: text(5)?,
            vector: row
                .get_ref(6)?
                .as_blob()
                .map_err(|e| invalid_column(6, rusqlite::types::Type::Blob, e))?,
        });
        if !go_on {
            break;
        }
    }
    Ok(())
}

/// URLs, die zu diesem Prompt einen Vektor eines anderen Satzes haben (Anbieter, Modell oder Dimension weicht ab).
pub fn urls_in_other_sets(
    conn: &Connection,
    source: &EmbeddingSource,
) -> Result<BTreeSet<i64>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT url_id FROM ai_embeddings \
         WHERE prompt_id = ?1 AND NOT (provider = ?2 AND model = ?3 AND dimensions = ?4)",
    )?;
    let params = rusqlite::params![
        source.prompt_id,
        source.provider,
        source.model,
        source.dimensions
    ];
    let rows = stmt.query_map(params, |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn invalid_column(
    index: usize,
    kind: rusqlite::types::Type,
    error: rusqlite::types::FromSqlError,
) -> StoreError {
    rusqlite::Error::FromSqlConversionFailure(index, kind, Box::new(error)).into()
}

/// Hash des gesendeten Texts je URL für genau diese Herkunft. Stimmt er mit dem Hash des aktuellen Texts überein, braucht die URL
/// keine neue Anfrage (INTEG-180).
pub fn input_hashes(
    conn: &Connection,
    source: &EmbeddingSource,
) -> Result<BTreeMap<i64, String>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT url_id, input_hash FROM ai_embeddings WHERE prompt_id = ?1 AND prompt_version = ?2 \
         AND provider = ?3 AND model = ?4 AND dimensions = ?5",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![
            source.prompt_id,
            source.prompt_version,
            source.provider,
            source.model,
            source.dimensions
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Fingerabdruck der Vektoren dieser Herkunft: SHA-256 (hex) über URL und Text-Hash je Vektor. Er ändert sich, sobald ein Vektor
/// dazukommt, wegfällt oder aus einem anderen Text stammt.
pub fn inputs_fingerprint(
    conn: &Connection,
    source: &EmbeddingSource,
) -> Result<String, StoreError> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for (url_id, hash) in input_hashes(conn, source)? {
        hasher.update(format!("{url_id} {hash}\n"));
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Alle Sätze der Datei mit Zahl ihrer Vektoren, sortiert nach Kennung, Stand, Anbieter, Modell, Dimension (INTEG-188).
pub fn sets(conn: &Connection) -> Result<Vec<StoredSet>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT prompt_id, prompt_version, provider, model, dimensions, COUNT(*) FROM ai_embeddings \
         GROUP BY 1, 2, 3, 4, 5 ORDER BY 1, 2, 3, 4, 5",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(StoredSet {
            source: EmbeddingSource {
                prompt_id: r.get(0)?,
                prompt_version: r.get(1)?,
                provider: r.get(2)?,
                model: r.get(3)?,
                dimensions: r.get(4)?,
            },
            vectors: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}
