//! Semantische Suche (INTEG-185) und die Sicht „Zentroid“ über gespeicherte Vektoren und Ergebnisse, ohne Anbieter.
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{self, Connection, EmbeddingSource};
use os_store::CrawlFile;
use rusqlite::params;

use super::vectors::{dot32, dot_exact};
use super::{CompiledRules, SemanticError, SCORE_TOLERANCE};

/// Standard des Mindestscores (INTEG-185).
pub const DEFAULT_MIN_SCORE: f64 = 0.5;
/// Standard der Trefferzahl (UI-072).
pub const DEFAULT_LIMIT: usize = 100;

/// Ein Treffer der Suche bzw. eine Seite der Zentroid-Sicht.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub url_id: i64,
    pub address: String,
    pub title: Option<String>,
    /// Ungerundeter Wert.
    pub score: f64,
}

/// Treffer in Anzeigereihenfolge und die Zahl aller Seiten, die die Bedingung erfüllen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hits {
    pub hits: Vec<Hit>,
    pub total: u64,
    /// Durchsuchte Seiten: Vergleichsmenge mit aktuellem Vektor dieses Satzes.
    pub searched: u64,
}

/// Bisher bester Rest: Der schlechteste Treffer liegt oben und fällt zuerst heraus. Bei Gleichstand gilt die kleinere Kennung als
/// besser; die Reihenfolge nach Adresse entsteht am Ende.
#[derive(Debug, PartialEq)]
struct Worst(f64, i64);
impl Eq for Worst {}
impl PartialOrd for Worst {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Worst {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(self.1.cmp(&other.1))
    }
}

/// Vergleichsmenge (INTEG-184) nach den Regeln aus `cfg`: Einschluss, Ausschluss, „nur indexierbare Seiten“.
#[derive(Debug)]
pub struct Scope(HashSet<i64>);

impl Scope {
    pub fn of(
        file: &CrawlFile,
        cfg: &CrawlConfig,
        cancel: &CancelToken,
    ) -> Result<Self, SemanticError> {
        let rules = CompiledRules::compile(&cfg.embeddings)?;
        let pages = super::pages(file, cfg, &rules, cancel)?;
        Ok(Self(pages.into_keys().collect()))
    }

    /// Gibt es in dieser Menge eine Seite mit aktuellem Vektor? Ohne eine lohnt keine Suchanfrage.
    pub fn is_searchable(
        &self,
        conn: &Connection,
        source: &EmbeddingSource,
    ) -> Result<bool, SemanticError> {
        let today = embeddings::expected_inputs(conn, source)?;
        Ok(embeddings::input_hashes(conn, source)?
            .iter()
            .any(|(id, hash)| self.0.contains(id) && today.get(id) == Some(hash)))
    }
}

/// Wie [`search`], nur über die Seiten der Vergleichsmenge `scope`; auch `searched` und `total` zählen nur sie.
#[allow(clippy::too_many_arguments)]
pub fn search_in(
    conn: &Connection,
    scope: &Scope,
    source: &EmbeddingSource,
    query: &[f32],
    min_score: f64,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Hits, SemanticError> {
    run(conn, Some(scope), source, query, min_score, limit, cancel)
}

/// Seiten nach Ähnlichkeit zu `query`, absteigend, bei Gleichstand nach Adresse. Treffer ab `min_score`; `0` zeigt alle Seiten mit
/// Vektor, auch solche mit negativem Wert. Veraltete Vektoren nehmen nicht teil. Ohne Vergleichsmenge; die App sucht mit
/// [`search_in`].
pub fn search(
    conn: &Connection,
    source: &EmbeddingSource,
    query: &[f32],
    min_score: f64,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Hits, SemanticError> {
    run(conn, None, source, query, min_score, limit, cancel)
}

fn run(
    conn: &Connection,
    scope: Option<&Scope>,
    source: &EmbeddingSource,
    query: &[f32],
    min_score: f64,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Hits, SemanticError> {
    let norm = dot_exact(query, query).sqrt();
    if norm == 0.0 || query.len() != source.dimensions as usize {
        return Ok(Hits::default());
    }
    let inputs = embeddings::expected_inputs(conn, source)?;
    let floor = if min_score <= 0.0 {
        f64::NEG_INFINITY
    } else {
        min_score - SCORE_TOLERANCE
    };
    let mut best = BinaryHeap::new();
    let mut out = Hits::default();
    let mut vector = Vec::new();
    let mut cancelled = Ok(());
    embeddings::for_each(conn, source, |row| {
        cancelled = cancel.checkpoint();
        let current = scope.is_none_or(|s| s.0.contains(&row.url_id))
            && row.prompt_version == source.prompt_version
            && inputs.get(&row.url_id).map(String::as_str) == Some(row.input_hash);
        vector.clear();
        if cancelled.is_ok()
            && current
            && embeddings::decode_into(row.vector, row.dimensions, &mut vector)
        {
            out.searched += 1;
            // Grobe Vorauswahl; 1e-4 liegt weit über dem Rundungsfehler von `f32` bei einigen tausend Dimensionen.
            let length = f64::from(dot32(&vector, &vector)).sqrt() * norm;
            let rough = f64::from(dot32(&vector, query)) / length;
            if rough >= floor - 1e-4 {
                let score = (dot_exact(&vector, query)
                    / (dot_exact(&vector, &vector).sqrt() * norm))
                    .clamp(-1.0, 1.0);
                if score >= floor {
                    out.total += 1;
                    best.push(Worst(score, row.url_id));
                    // Gleichstände an der Grenze ordnet erst die Adresse; der Überhang hält sie vor.
                    if best.len() > limit.saturating_mul(2).max(limit + 1000) {
                        best.pop();
                    }
                }
            }
        }
        cancelled.is_ok()
    })?;
    cancelled?;
    let mut page = conn.prepare_cached("SELECT address, title_1 FROM urls WHERE id = ?1")?;
    for Worst(score, url_id) in best {
        out.hits.push(page.query_row([url_id], |r| {
            Ok(Hit {
                url_id,
                address: r.get(0)?,
                title: r.get(1)?,
                score,
            })
        })?);
    }
    out.hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.address.cmp(&b.address))
    });
    out.hits.truncate(limit);
    Ok(out)
}

/// Sicht „Zentroid“: Seiten nach gespeichertem `Semantic Relevance Score`, `farthest` = die fernsten zuerst.
pub fn by_centroid(
    conn: &Connection,
    prompt_id: &str,
    farthest: bool,
    limit: usize,
) -> Result<Hits, SemanticError> {
    let total: i64 = conn.query_row(
        "SELECT COUNT(*) FROM semantic_results WHERE prompt_id = ?1 AND relevance IS NOT NULL",
        [prompt_id],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT u.id, u.address, u.title_1, s.relevance FROM semantic_results s JOIN urls u ON u.id = s.url_id \
         WHERE s.prompt_id = ?1 AND s.relevance IS NOT NULL ORDER BY s.relevance {}, u.address COLLATE BINARY LIMIT ?2",
        if farthest { "ASC" } else { "DESC" }
    ))?;
    let hits = stmt
        .query_map(
            params![prompt_id, i64::try_from(limit).unwrap_or(i64::MAX)],
            |r| {
                Ok(Hit {
                    url_id: r.get(0)?,
                    address: r.get(1)?,
                    title: r.get(2)?,
                    score: r.get(3)?,
                })
            },
        )?
        .collect::<Result<_, _>>()?;
    let total = u64::try_from(total).unwrap_or(0);
    Ok(Hits {
        hits,
        total,
        searched: total,
    })
}
