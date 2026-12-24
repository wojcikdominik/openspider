//! Gespeicherte Vektoren `ai_embeddings` (INTEG-180, INTEG-187, INTEG-188): je (URL, Prompt, Stand, Anbieter, Modell, Dimension) ein
//! Vektor. Ein Modellwechsel lässt den früheren Satz stehen.
//!
//! Vektoren liegen als `f32` in Little-Endian-Bytefolge vor, unabhängig von der Plattform. Diese Schicht prüft nur die Form
//! (Länge, endliche Werte, kein Nullvektor); welcher Vektor zu Modell, Dimension und Stand der Analyse passt, entscheidet
//! `os_analyze::semantic`. Normalisiert wird beim Anbieter (AI-008) und erneut beim Rechnen (INTEG-187).
//!
//! Daneben stehen hier die Angaben des Anbieterlaufs, die keine eigene Tabelle haben: der Status je URL (`url_ext`,
//! [`STATUS_KEY`], [`STATUS_SET_KEY`], [`INPUT_KEY`]) und der gewählte Satz der Datei (`crawl_meta`, [`SELECTED_KEY`]).
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use os_model::config::{PAGE_EMBEDDING_PROMPT, PAGE_EMBEDDING_VERSION};
use os_model::CrawlConfig;
use rusqlite::OptionalExtension;

use crate::error::StoreError;

/// Tabellenname (stabil über Paketübergaben).
pub const TABLE: &str = "ai_embeddings";

/// Verbindungstyp, damit Aufrufer ohne eigene `rusqlite`-Abhängigkeit ihn benennen können.
pub type Connection = rusqlite::Connection;

/// Herkunft eines Vektors: Embedding-Satz (Prompt), sein Stand sowie Anbieter, Modell und Dimension.
///
/// Der mitgelieferte Prompt hat eine feste Version, ein eigener die Kennung seines Inhalts ([`version_in`]).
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

impl EmbeddingSource {
    /// [`set_label`] dieses Satzes.
    pub fn label(&self) -> String {
        set_label(
            &self.prompt_id,
            &self.prompt_version,
            &self.provider,
            &self.model,
        )
    }
}

/// Eine Zeile zum Schreiben.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NewEmbedding<'a> {
    pub url_id: i64,
    /// SHA-256 (hex) des gesendeten Texts (INTEG-180: unveränderter Text → keine neue Anfrage), dazu [`input_suffix`].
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

/// Länge und Kürzung des gesendeten Texts (INTEG-183: Hinweis über der Textspalte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SentText {
    /// Zeichen (Codepoints) nach Schwärzung und Kürzung.
    pub chars: u64,
    pub truncated: bool,
}

/// Ergänzt die Angaben zum gesendeten Text einer mit [`put`] gespeicherten Zeile.
pub fn set_sent_text(
    conn: &Connection,
    source: &EmbeddingSource,
    url_id: i64,
    sent: SentText,
) -> Result<(), StoreError> {
    conn.prepare_cached(
        "UPDATE ai_embeddings SET input_chars = ?7, truncated = ?8 WHERE url_id = ?1 AND prompt_id = ?2 \
         AND prompt_version = ?3 AND provider = ?4 AND model = ?5 AND dimensions = ?6",
    )?
    .execute(rusqlite::params![
        url_id,
        source.prompt_id,
        source.prompt_version,
        source.provider,
        source.model,
        source.dimensions,
        i64::try_from(sent.chars).unwrap_or(i64::MAX),
        sent.truncated,
    ])?;
    Ok(())
}

/// Hash und Angaben zum gesendeten Text einer URL; `None` ohne Vektor dieser Herkunft.
pub fn sent_text(
    conn: &Connection,
    source: &EmbeddingSource,
    url_id: i64,
) -> Result<Option<(String, Option<SentText>)>, StoreError> {
    Ok(conn
        .prepare_cached(
            "SELECT input_hash, input_chars, truncated FROM ai_embeddings WHERE url_id = ?1 AND prompt_id = ?2 \
             AND prompt_version = ?3 AND provider = ?4 AND model = ?5 AND dimensions = ?6",
        )?
        .query_row(
            rusqlite::params![
                url_id,
                source.prompt_id,
                source.prompt_version,
                source.provider,
                source.model,
                source.dimensions
            ],
            |r| {
                let chars: Option<i64> = r.get(1)?;
                let truncated: Option<bool> = r.get(2)?;
                let sent = chars.zip(truncated).map(|(chars, truncated)| SentText {
                    chars: u64::try_from(chars).unwrap_or(0),
                    truncated,
                });
                Ok((r.get(0)?, sent))
            },
        )
        .optional()?)
}

/// Vektor eines Texts, den dieser Prompt mit diesem Modell schon einmal gesendet hat, gleich zu welcher URL (AI-008: gleicher
/// Inhalt, gleiches Modell, gleiche Dimension → kein Request).
pub fn vector_of_text(
    conn: &Connection,
    source: &EmbeddingSource,
    input_hash: &str,
) -> Result<Option<Vec<f32>>, StoreError> {
    let bytes: Option<Vec<u8>> = conn
        .prepare_cached(
            "SELECT vector FROM ai_embeddings WHERE prompt_id = ?1 AND prompt_version = ?2 AND provider = ?3 \
             AND model = ?4 AND dimensions = ?5 AND input_hash = ?6 ORDER BY url_id LIMIT 1",
        )?
        .query_row(
            rusqlite::params![
                source.prompt_id,
                source.prompt_version,
                source.provider,
                source.model,
                source.dimensions,
                input_hash
            ],
            |r| r.get(0),
        )
        .optional()?;
    let mut vector = Vec::new();
    Ok(bytes
        .filter(|b| decode_into(b, source.dimensions, &mut vector))
        .map(|_| vector))
}

/// `url_ext`-Schlüssel: Status der letzten Anfrage je URL (Werte aus 08 AI-020, Spalte `Embedding Status`).
pub const STATUS_KEY: &str = "content.embedding_status";
/// `url_ext`-Schlüssel: Zu welchem Satz ([`set_label`]) der Status gehört.
pub const STATUS_SET_KEY: &str = "content.embedding_status_set";

/// `url_ext`-Schlüssel: Hash des Texts, den die Seite heute senden würde. Der Namensraum `content` gehört zum Abruf: Ein neuer
/// Abruf der Seite entfernt alle drei Schlüssel, bis der nächste Lauf sie neu schreibt.
pub const INPUT_KEY: &str = "content.embedding_input";

/// Hash des heutigen Eingabetexts je URL. Fehlt eine Seite, wurde sie seit dem letzten Lauf neu abgerufen, und ihre Vektoren
/// gelten als veraltet.
pub fn current_inputs(conn: &Connection) -> Result<BTreeMap<i64, String>, StoreError> {
    let mut stmt =
        conn.prepare_cached("SELECT url_id, v_text FROM url_ext WHERE key = ?1 AND v_text <> ''")?;
    let rows = stmt.query_map([INPUT_KEY], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Schreibt die Hashes; leer = Seite ohne Text. Rückgabe: Hat sich einer geändert?
pub fn set_current_inputs(conn: &Connection, rows: &[(i64, String)]) -> Result<bool, StoreError> {
    let known = current_inputs(conn)?;
    let tx = conn.unchecked_transaction()?;
    let mut changed = false;
    for (url_id, hash) in rows {
        if known.get(url_id).map_or("", String::as_str) != hash {
            put_ext(&tx, *url_id, INPUT_KEY, hash)?;
            changed = true;
        }
    }
    tx.commit()?;
    Ok(changed)
}

/// `url_ext`-Schlüssel des heutigen Eingabetexts eines Prompts. Eigene Prompts senden andere Texte als der mitgelieferte und haben
/// deshalb je einen Schlüssel; auch sie liegen im Namensraum `content`.
fn input_key(prompt_id: &str) -> String {
    if prompt_id == PAGE_EMBEDDING_PROMPT {
        return INPUT_KEY.into();
    }
    // Kennungen enthalten keinen Unterstrich, der Ersatz ist also umkehrbar.
    format!("{INPUT_KEY}_{}", prompt_id.replace('-', "_"))
}

/// Wie [`current_inputs`] für den Prompt eines Satzes.
pub fn inputs_of(conn: &Connection, prompt_id: &str) -> Result<BTreeMap<i64, String>, StoreError> {
    let mut stmt =
        conn.prepare_cached("SELECT url_id, v_text FROM url_ext WHERE key = ?1 AND v_text <> ''")?;
    let rows = stmt.query_map([input_key(prompt_id)], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let own: BTreeMap<i64, String> = rows.collect::<Result<_, _>>()?;
    if own.is_empty() {
        // Ohne eigene Angaben zählt ein Vektor nur, wenn er zum mitgelieferten Seitentext gehört.
        return current_inputs(conn);
    }
    Ok(own)
}

/// Wie [`set_current_inputs`] für den Prompt eines Satzes. Läuft auch innerhalb einer Transaktion des Aufrufers.
pub fn set_inputs_of(
    conn: &Connection,
    prompt_id: &str,
    rows: &[(i64, String)],
) -> Result<bool, StoreError> {
    let key = input_key(prompt_id);
    let mut known =
        conn.prepare_cached("SELECT v_text FROM url_ext WHERE url_id = ?1 AND key = ?2")?;
    let mut changed = false;
    for (url_id, hash) in rows {
        let old: Option<Option<String>> = known
            .query_row(rusqlite::params![url_id, key], |r| r.get(0))
            .optional()?;
        if old.flatten().unwrap_or_default() != *hash {
            put_ext(conn, *url_id, &key, hash)?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Heutiger Stand (`prompt_version`) eines Embedding-Prompts in dieser Konfiguration; `None`, wenn es ihn nicht gibt.
pub fn version_in(cfg: &CrawlConfig, prompt_id: &str) -> Option<String> {
    if prompt_id == PAGE_EMBEDDING_PROMPT {
        return Some(PAGE_EMBEDDING_VERSION.into());
    }
    let prompt = os_model::ai::prompts::embedding_prompt(cfg, prompt_id)?;
    prompt.def.as_ref().map(super::prompt_results::version_of)
}

/// Sätze, die zur heutigen Konfiguration gehören: zum mitgelieferten Prompt und zu den eigenen in ihrem heutigen Stand (INTEG-188).
pub fn current_sets(conn: &Connection, cfg: &CrawlConfig) -> Result<Vec<StoredSet>, StoreError> {
    let mut all = sets(conn)?;
    all.retain(|s| {
        version_in(cfg, &s.source.prompt_id).as_deref() == Some(s.source.prompt_version.as_str())
    });
    Ok(all)
}

/// Schlüssel in `crawl_meta`: je Satz ([`set_label`]) die Endung, die seine Text-Hashes heute tragen (JSON-Objekt).
pub const INPUT_SUFFIX_KEY: &str = "embeddings.input_suffix";

/// Endung eines Text-Hashs für alles, was außer dem Seitentext in den Vektor eingeht (INTEG-180, Klarstellung 23.12.2026): der
/// Aufgabentext vor dem Seitentext und die Adresse eines eigenen Endpunkts. Leer ohne beides. [`INPUT_KEY`] nennt den Hash ohne
/// Endung, damit ein Wechsel des Satzes die übrigen nicht veralten lässt.
pub fn input_suffix(prefix: &str, origin: Option<&str>) -> String {
    use sha2::{Digest, Sha256};
    if prefix.is_empty() && origin.is_none() {
        return String::new();
    }
    let text = serde_json::json!([prefix, origin]).to_string();
    format!("+{}", &hex::encode(Sha256::digest(text.as_bytes()))[..16])
}

/// Der Hash des Seitentexts ohne Endung.
pub fn text_hash(input_hash: &str) -> &str {
    input_hash.split_once('+').map_or(input_hash, |(h, _)| h)
}

fn suffixes(conn: &Connection) -> Result<BTreeMap<String, String>, StoreError> {
    let json: Option<String> = conn
        .prepare_cached("SELECT value FROM crawl_meta WHERE key = ?1")?
        .query_row([INPUT_SUFFIX_KEY], |r| r.get(0))
        .optional()?;
    Ok(json
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

/// Endung eines Satzes beim letzten Lauf.
pub fn stored_suffix(conn: &Connection, set: &str) -> Result<String, StoreError> {
    Ok(suffixes(conn)?.remove(set).unwrap_or_default())
}

/// Trägt mindestens ein Vektor des Satzes `source` diese Endung?
pub fn any_with_suffix(
    conn: &Connection,
    source: &EmbeddingSource,
    suffix: &str,
) -> Result<bool, StoreError> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM ai_embeddings WHERE prompt_id = ?1 AND prompt_version = ?2 AND provider = ?3 \
             AND model = ?4 AND dimensions = ?5 \
             AND CASE instr(input_hash, '+') WHEN 0 THEN '' ELSE substr(input_hash, instr(input_hash, '+')) END = ?6)",
        )?
        .query_row(
            rusqlite::params![
                source.prompt_id,
                source.prompt_version,
                source.provider,
                source.model,
                source.dimensions,
                suffix
            ],
            |r| r.get(0),
        )?)
}

/// Merkt die Endung eines Satzes. Rückgabe: Hat sie sich geändert?
pub fn set_suffix(conn: &Connection, set: &str, suffix: &str) -> Result<bool, StoreError> {
    let mut map = suffixes(conn)?;
    if map.get(set).map_or("", String::as_str) == suffix {
        return Ok(false);
    }
    map.insert(set.into(), suffix.into());
    conn.execute(
        "INSERT INTO crawl_meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![INPUT_SUFFIX_KEY, serde_json::json!(map).to_string()],
    )?;
    Ok(true)
}

/// Text-Hash, den ein aktueller Vektor des Satzes `source` je URL trägt.
pub fn expected_inputs(
    conn: &Connection,
    source: &EmbeddingSource,
) -> Result<BTreeMap<i64, String>, StoreError> {
    let mut inputs = inputs_of(conn, &source.prompt_id)?;
    let suffix = stored_suffix(conn, &source.label())?;
    if !suffix.is_empty() {
        inputs.values_mut().for_each(|h| h.push_str(&suffix));
    }
    Ok(inputs)
}

fn put_ext(conn: &Connection, url_id: i64, key: &str, value: &str) -> Result<(), StoreError> {
    conn.prepare_cached("DELETE FROM url_ext WHERE url_id = ?1 AND key = ?2")?
        .execute(rusqlite::params![url_id, key])?;
    conn.prepare_cached("INSERT INTO url_ext(url_id, key, v_text) VALUES (?1, ?2, ?3)")?
        .execute(rusqlite::params![url_id, key, value])?;
    Ok(())
}

/// Kurzform von Prompt, Version, Anbieter und Modell für [`STATUS_SET_KEY`].
pub fn set_label(prompt_id: &str, prompt_version: &str, provider: &str, model: &str) -> String {
    format!("{prompt_id}@{prompt_version}/{provider}/{model}")
}

/// Status je URL, die zu `set` gehört.
pub fn statuses(conn: &Connection, set: &str) -> Result<BTreeMap<i64, String>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT s.url_id, s.v_text FROM url_ext s JOIN url_ext k ON k.url_id = s.url_id AND k.key = ?2 \
         WHERE s.key = ?1 AND k.v_text = ?3 AND s.v_text IS NOT NULL",
    )?;
    let rows = stmt.query_map([STATUS_KEY, STATUS_SET_KEY, set], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Zahl der Seiten je Status der letzten Anfrage, gleich zu welchem Satz.
pub fn status_counts(conn: &Connection) -> Result<BTreeMap<String, u64>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT v_text, COUNT(*) FROM url_ext WHERE key = ?1 AND v_text IS NOT NULL GROUP BY v_text",
    )?;
    let rows = stmt.query_map([STATUS_KEY], |r| {
        Ok((r.get(0)?, u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Schreibt den Status je URL und meldet die URLs an den Änderungsfeed. Unveränderte Einträge bleiben unberührt. Läuft auch
/// innerhalb einer Transaktion des Aufrufers.
pub fn set_statuses(
    conn: &Connection,
    set: &str,
    rows: &[(i64, String)],
) -> Result<(), StoreError> {
    let mut read =
        conn.prepare_cached("SELECT v_text FROM url_ext WHERE url_id = ?1 AND key = ?2")?;
    let mut current = |url_id: i64, key: &str| -> Result<Option<String>, StoreError> {
        Ok(read
            .query_row(rusqlite::params![url_id, key], |r| r.get(0))
            .optional()?
            .flatten())
    };
    let mut changed = Vec::new();
    for (url_id, status) in rows {
        for (key, value) in [(STATUS_KEY, status.as_str()), (STATUS_SET_KEY, set)] {
            if current(*url_id, key)?.as_deref() == Some(value) {
                continue;
            }
            put_ext(conn, *url_id, key, value)?;
            changed.push(*url_id);
        }
    }
    changed.dedup();
    super::suggestions::mark_changed(conn, &changed)
}

/// `crawl_meta`-Schlüssel der gewählten Sätze: JSON-Objekt Modellwahl → Satz.
pub const SELECTED_KEY: &str = "embeddings.selected";

fn selections(conn: &Connection) -> Result<serde_json::Map<String, serde_json::Value>, StoreError> {
    let json: Option<String> = conn
        .prepare_cached("SELECT value FROM crawl_meta WHERE key = ?1")?
        .query_row([SELECTED_KEY], |r| r.get(0))
        .optional()?;
    // Ein unlesbarer Eintrag zählt wie keiner; der nächste Lauf schreibt ihn neu.
    Ok(json
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

/// Der gewählte Embedding-Satz der Datei (INTEG-188) zu einer Modellwahl (`CrawlConfig::embedding_choice`): der des letzten Laufs
/// mit dieser Wahl bzw. der danach in der Oberfläche gewählte. Je Wahl ein Eintrag, damit ein Wechsel des Modells und zurück den
/// früheren Satz ohne Anfrage wiederfindet, auch beim Standardmodell, dessen Namen nur `os-ai` kennt.
pub fn selected(conn: &Connection, choice: &str) -> Result<Option<EmbeddingSource>, StoreError> {
    let map = selections(conn)?;
    let Some(value) = map.get(choice) else {
        return Ok(None);
    };
    let text = |key: &str| value[key].as_str().map(str::to_string);
    Ok((|| {
        Some(EmbeddingSource {
            prompt_id: text("prompt_id")?,
            prompt_version: text("prompt_version")?,
            provider: text("provider")?,
            model: text("model")?,
            dimensions: u32::try_from(value["dimensions"].as_u64()?).ok()?,
        })
    })())
}

/// Speichert die Wahl.
pub fn select(conn: &Connection, choice: &str, source: &EmbeddingSource) -> Result<(), StoreError> {
    let mut map = selections(conn)?;
    map.insert(
        choice.to_string(),
        serde_json::json!({
            "prompt_id": source.prompt_id,
            "prompt_version": source.prompt_version,
            "provider": source.provider,
            "model": source.model,
            "dimensions": source.dimensions,
        }),
    );
    conn.execute(
        "INSERT INTO crawl_meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [SELECTED_KEY, &serde_json::Value::Object(map).to_string()],
    )?;
    Ok(())
}

/// Übernimmt die Vektoren einer anderen Crawl-Datei für Seiten mit derselben Adresse (AI-015 „KI-Cache aus anderer Crawl-Datei
/// übernehmen“). Der Text-Hash bleibt dabei: Hat sich der Text geändert, gilt der Vektor als veraltet und wird neu angefordert.
/// Vorhandene Vektoren bleiben. Rückgabe: Zahl der übernommenen Vektoren.
///
/// Die Quelle wird wie bei [`super::cache::import_from`] nur gelesen: ohne Migration und, solange niemand sie schreibt, ohne Sperren
/// und Begleitdateien.
pub fn import_from(conn: &Connection, other: &Path) -> Result<u64, StoreError> {
    let source = crate::files::open_raw_metadata(other)?;
    let tx = conn.unchecked_transaction()?;
    let imported = copy_by_address(&tx, &source.conn);
    if !source.is_locked() && (imported.is_err() || !source.still_valid(other)) {
        // Während des Lesens hat jemand geschrieben: alles verwerfen und unter Sperren neu lesen.
        tx.rollback()?;
        drop(source);
        let locked = crate::files::open_raw_readonly(other)?;
        let tx = conn.unchecked_transaction()?;
        let imported = copy_by_address(&tx, &locked)?;
        tx.commit()?;
        return Ok(imported);
    }
    let imported = imported?;
    tx.commit()?;
    Ok(imported)
}

fn copy_by_address(conn: &Connection, source: &Connection) -> Result<u64, StoreError> {
    let known: bool = source.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [TABLE],
        |r| r.get(0),
    )?;
    if !known {
        return Ok(0);
    }
    let ids: std::collections::HashMap<String, i64> = conn
        .prepare("SELECT address, id FROM urls WHERE is_internal = 1")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut read = source.prepare(
        "SELECT u.address, e.prompt_id, e.prompt_version, e.provider, e.model, e.dimensions, e.input_hash, e.vector \
         FROM ai_embeddings e JOIN urls u ON u.id = e.url_id",
    )?;
    let mut write = conn.prepare(
        "INSERT OR IGNORE INTO ai_embeddings \
         (url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    let mut imported = 0;
    let mut rows = read.query([])?;
    while let Some(row) = rows.next()? {
        let address: String = row.get(0)?;
        let Some(id) = ids.get(&address) else {
            continue;
        };
        imported += write.execute(rusqlite::params![
            id,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, Vec<u8>>(7)?,
        ])? as u64;
    }
    Ok(imported)
}

/// Eine Seite, für die es einen Vektor geben kann: interne HTML-Seite mit Status 2xx in den Tabellen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlPage {
    pub url_id: i64,
    pub address: String,
    pub indexable: bool,
}

/// Diese Seiten in der Reihenfolge ihrer Kennung; dieselbe Grundmenge wie die Analyse vor den Regeln (INTEG-184).
pub fn html_pages(conn: &Connection) -> Result<Vec<HtmlPage>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, address, COALESCE(indexability, '') <> 'Non-Indexable' FROM urls \
         WHERE is_internal = 1 AND in_tables = 1 AND content_class = 'HTML' AND status_code BETWEEN 200 AND 299 \
         ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(HtmlPage {
            url_id: r.get(0)?,
            address: r.get(1)?,
            indexable: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Gibt es irgendeinen Vektor in der Datei?
pub fn any(conn: &Connection) -> Result<bool, StoreError> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM ai_embeddings)")?
        .query_row([], |r| r.get(0))?)
}

/// Neue Vektoren machen den Teilschritt „Embeddings“ der Crawl-Analyse veraltet (CRAWL-141, Punkt 6). Schreibt dieselben
/// Schlüssel wie `os_analyze::analysis::persist::mark_stale`; `os-ai` hängt nicht an `os-analyze`.
pub fn mark_analysis_stale(conn: &Connection) -> Result<(), StoreError> {
    const STEP: &str = "embeddings";
    let read = |key: &str| -> Result<Option<String>, StoreError> {
        Ok(conn
            .query_row("SELECT value FROM crawl_meta WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    };
    let write = |key: &str, value: &str| {
        conn.execute(
            "INSERT INTO crawl_meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )
    };
    let stale = read("analysis_stale")?.unwrap_or_default();
    match stale.as_str() {
        "1" => {}
        "" | "0" => {
            write("analysis_stale", STEP)?;
        }
        list if list.split(',').any(|s| s.trim() == STEP) => {}
        list => {
            write("analysis_stale", &format!("{list},{STEP}"))?;
        }
    }
    if matches!(
        read("analysis_state")?.as_deref(),
        Some("completed" | "incomplete")
    ) {
        write("analysis_state", "stale")?;
    }
    Ok(())
}
