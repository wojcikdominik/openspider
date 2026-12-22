//! Gespeicherte Ergebnisse der semantischen Analyse (INTEG-181 bis INTEG-184), je Embedding-Satz (INTEG-188) die letzte
//! Rechnung: Werte je URL, Partnerpaare und die Angaben, an denen ein veraltetes Ergebnis erkennbar ist.

use os_model::config::EmbeddingsConfig;
use os_model::Timestamp;
use os_store::ai::embeddings::{self, Connection, EmbeddingSource};
use rusqlite::{params, OptionalExtension};

use super::{Partner, SemanticError, SemanticRow};

/// Höchstzahl gespeicherter Partner je URL; gespeichert werden die ähnlichsten. [`SemanticRow::similar`] zählt weiter alle, die
/// übrigen liefert [`super::SemanticAnalysis::partners`]. Vorschlag, die Spec nennt keine Obergrenze (INTEG-183).
pub const MAX_PARTNERS: usize = 100;

/// Womit und wann ein gespeichertes Ergebnis gerechnet wurde.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredRun {
    pub source: EmbeddingSource,
    /// Schwellen, Teilfunktionen und Regeln der Rechnung.
    pub config: EmbeddingsConfig,
    pub computed_at: Timestamp,
    inputs_hash: String,
}

impl StoredRun {
    /// Gilt das Ergebnis noch für diese Herkunft, diese Einstellungen und die heute gespeicherten Vektoren? Änderungen an den
    /// URLs selbst meldet wie bei jedem Teilschritt `crawl_meta.analysis_stale`.
    pub fn is_current(
        &self,
        conn: &Connection,
        source: &EmbeddingSource,
        cfg: &EmbeddingsConfig,
    ) -> Result<bool, SemanticError> {
        // Beide Seiten durch denselben JSON-Weg, damit Dezimalwerte gleich gelesen werden.
        let cfg: EmbeddingsConfig = serde_json::from_str(&serde_json::to_string(cfg)?)?;
        Ok(self.source == *source
            && relevant(&self.config) == relevant(&cfg)
            && self.inputs_hash == embeddings::inputs_fingerprint(conn, source)?)
    }
}

/// Die Einstellungen ohne Hauptschalter und Quelle: Beide ändern kein Ergebnis eines Satzes.
fn relevant(cfg: &EmbeddingsConfig) -> EmbeddingsConfig {
    EmbeddingsConfig {
        enabled: false,
        source_prompt: None,
        ..cfg.clone()
    }
}

struct Pair {
    url_id: i64,
    other_id: i64,
    score: f64,
    rank: i64,
}

/// Speichert das Ergebnis von [`super::SemanticAnalysis::run`] und ersetzt das frühere desselben Satzes. `partners` liefert die
/// Partner einer Zeile wie [`super::SemanticAnalysis::partners`] und wird nur für Zeilen mit Partnern aufgerufen, bevor die Datei
/// zum Schreiben gesperrt ist. Scheitert etwas, bleibt das frühere Ergebnis.
pub fn save<'a>(
    conn: &Connection,
    source: &EmbeddingSource,
    cfg: &EmbeddingsConfig,
    rows: &[SemanticRow<'_>],
    mut partners: impl FnMut(&SemanticRow<'_>) -> Result<Vec<Partner<'a>>, SemanticError>,
    computed_at: Timestamp,
) -> Result<(), SemanticError> {
    let mut pairs: Vec<Pair> = Vec::new();
    for row in rows.iter().filter(|r| r.similar.is_some_and(|n| n > 0)) {
        let found = partners(row)?.into_iter().take(MAX_PARTNERS);
        pairs.extend((1..).zip(found).map(|(rank, p)| Pair {
            url_id: row.url_id,
            other_id: p.url_id,
            score: p.score,
            rank,
        }));
    }
    conn.execute_batch("SAVEPOINT semantic_save")?;
    let result = replace(conn, source, cfg, rows, &pairs, computed_at);
    conn.execute_batch(if result.is_ok() {
        "RELEASE semantic_save"
    } else {
        "ROLLBACK TO semantic_save; RELEASE semantic_save"
    })?;
    result
}

fn replace(
    conn: &Connection,
    source: &EmbeddingSource,
    cfg: &EmbeddingsConfig,
    rows: &[SemanticRow<'_>],
    pairs: &[Pair],
    computed_at: Timestamp,
) -> Result<(), SemanticError> {
    let prompt = source.prompt_id.as_str();
    for table in ["semantic_runs", "semantic_results", "semantic_pairs"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE prompt_id = ?1"),
            [prompt],
        )?;
    }
    conn.execute(
        "INSERT INTO semantic_runs(prompt_id, prompt_version, provider, model, dimensions, config_json, inputs_hash, \
         computed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            prompt,
            source.prompt_version,
            source.provider,
            source.model,
            source.dimensions,
            serde_json::to_string(cfg)?,
            embeddings::inputs_fingerprint(conn, source)?,
            computed_at.to_db(),
        ],
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO semantic_results(prompt_id, url_id, closest_id, score, similar_count, relevance, low_relevance) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for row in rows {
        stmt.execute(params![
            prompt,
            row.url_id,
            row.closest.map(|p| p.url_id),
            row.closest.map(|p| p.score),
            row.similar,
            row.relevance,
            row.low_relevance,
        ])?;
    }
    let mut stmt = conn.prepare(
        "INSERT INTO semantic_pairs(prompt_id, url_id, other_id, score, rank) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for p in pairs {
        stmt.execute(params![prompt, p.url_id, p.other_id, p.score, p.rank])?;
    }
    Ok(())
}

/// Die gespeicherte Rechnung eines Satzes; `None`, wenn es keine gibt.
pub fn run(conn: &Connection, prompt_id: &str) -> Result<Option<StoredRun>, SemanticError> {
    type Columns = (EmbeddingSource, String, String, String);
    let row: Option<Columns> = conn
        .query_row(
            "SELECT prompt_id, prompt_version, provider, model, dimensions, config_json, inputs_hash, computed_at \
             FROM semantic_runs WHERE prompt_id = ?1",
            [prompt_id],
            |r| {
                let source = EmbeddingSource {
                    prompt_id: r.get(0)?,
                    prompt_version: r.get(1)?,
                    provider: r.get(2)?,
                    model: r.get(3)?,
                    dimensions: r.get(4)?,
                };
                Ok((source, r.get(5)?, r.get(6)?, r.get(7)?))
            },
        )
        .optional()?;
    let Some((source, config, inputs_hash, computed_at)) = row else {
        return Ok(None);
    };
    let computed_at = Timestamp::from_db(&computed_at).map_err(|_| {
        os_store::StoreError::InvalidInput(format!("semantic_runs.computed_at: {computed_at}"))
    })?;
    Ok(Some(StoredRun {
        source,
        config: serde_json::from_str(&config)?,
        computed_at,
        inputs_hash,
    }))
}

/// Besucht die gespeicherten Werte eines Satzes, aufsteigend nach Adresse wie [`super::SemanticAnalysis::run`].
pub fn for_each_row(
    conn: &Connection,
    prompt_id: &str,
    mut visit: impl FnMut(SemanticRow<'_>),
) -> Result<(), SemanticError> {
    let mut stmt = conn.prepare_cached(
        "SELECT s.url_id, u.address, s.closest_id, c.address, s.score, s.similar_count, s.relevance, s.low_relevance \
         FROM semantic_results s JOIN urls u ON u.id = s.url_id LEFT JOIN urls c ON c.id = s.closest_id \
         WHERE s.prompt_id = ?1 ORDER BY u.address COLLATE BINARY, s.url_id",
    )?;
    let mut rows = stmt.query([prompt_id])?;
    while let Some(row) = rows.next()? {
        let address: String = row.get(1)?;
        let closest: Option<String> = row.get(3)?;
        let partner = match &closest {
            Some(address) => Some(Partner {
                url_id: row.get(2)?,
                address,
                score: row.get(4)?,
            }),
            None => None,
        };
        visit(SemanticRow {
            url_id: row.get(0)?,
            address: &address,
            closest: partner,
            similar: row.get(5)?,
            relevance: row.get(6)?,
            low_relevance: row.get(7)?,
        });
    }
    Ok(())
}

/// Besucht die gespeicherten Partner einer URL in der Reihenfolge der Detailansicht (INTEG-183); höchstens [`MAX_PARTNERS`].
pub fn for_each_partner(
    conn: &Connection,
    prompt_id: &str,
    url_id: i64,
    mut visit: impl FnMut(Partner<'_>),
) -> Result<(), SemanticError> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.other_id, u.address, p.score FROM semantic_pairs p JOIN urls u ON u.id = p.other_id \
         WHERE p.prompt_id = ?1 AND p.url_id = ?2 ORDER BY p.rank",
    )?;
    let mut rows = stmt.query(params![prompt_id, url_id])?;
    while let Some(row) = rows.next()? {
        let address: String = row.get(1)?;
        visit(Partner {
            url_id: row.get(0)?,
            address: &address,
            score: row.get(2)?,
        });
    }
    Ok(())
}
