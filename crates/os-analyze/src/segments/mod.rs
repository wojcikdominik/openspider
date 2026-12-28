//! CRAWL-134: one persisted, exclusive assignment shared by every consumer.
mod live;
mod rules;
mod stats;

use os_model::{CancelToken, CrawlConfig};
use os_store::CrawlFile;
use roaring::RoaringBitmap;

use crate::{error::ViewError, search::FilterSource, ColumnDef, ColumnKind};
pub use live::{observe, Observer};
pub use rules::{pending_conditions, pending_segments, validate, validate_file, Validation};
pub use stats::{statistics, statistics_with_tabs, SegmentStats};

#[derive(Debug, thiserror::Error)]
pub enum SegmentError {
    #[error("invalid segment rules: {0:?}")]
    Invalid(Vec<Validation>),
    #[error(transparent)]
    View(#[from] ViewError),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Store(#[from] os_store::StoreError),
    #[error("segment operation cancelled")]
    Cancelled,
    #[error("segment evaluation exceeded its time or regex step budget: {0}")]
    Evaluation(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub segments: Vec<RoaringBitmap>,
    pub unassigned: RoaringBitmap,
    /// Conditions waiting for analysis or API values (segment/group/condition paths).
    pub pending: Vec<String>,
}

/// Preview does not write. References address earlier rule matches, before exclusive priority.
pub fn preview(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    cancel: &CancelToken,
) -> Result<Assignment, SegmentError> {
    rules::evaluate(file, cfg, cancel)
}

/// Atomic replacement with the rules `cfg` given by the caller (stored as definitions and in the configuration);
/// cancellation or invalid rules preserve the previous assignment. A caller that means "the rules stored in the file"
/// uses [`reassign_current`]: rules read before the write lock may be older than the ones committed meanwhile.
pub fn reassign(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    cancel: &CancelToken,
) -> Result<Assignment, SegmentError> {
    assign(file, Rules::Given(cfg), cancel, None)
}
/// [`reassign`] with the rules stored in the file's configuration, read under the write lock (CRAWL-134, Nachtrag
/// 29.11.2026 (1)): never assigns with, or writes back, a rule older than the one committed when the lock is granted.
pub fn reassign_current(
    file: &CrawlFile,
    cancel: &CancelToken,
) -> Result<Assignment, SegmentError> {
    assign(file, Rules::Stored, cancel, None)
}

/// Refresh the shared assignment after analysis or URL facts changed, before consumers read it.
/// This also initializes assignments saved before freshness tracking was introduced.
/// The freshness check runs under the write lock, like the assignment itself.
pub fn refresh_if_stale(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    cancel: &CancelToken,
) -> Result<(), SegmentError> {
    refresh(file, Rules::Given(cfg), cancel)
}
/// [`refresh_if_stale`] with the rules stored in the file's crawl configuration – the rules a consumer must use right
/// after a configuration change (`config.set` writes the configuration, the live observer reassigns later). Unlike
/// [`saved_config`], whose segments are the definitions of the last assignment, this never restores older rules. Rules
/// and freshness are read after the write lock is granted, so a rule committed by another connection while this call
/// waited is the one used.
pub fn refresh_current(file: &CrawlFile, cancel: &CancelToken) -> Result<(), SegmentError> {
    refresh(file, Rules::Stored, cancel)
}
/// Idempotent reassignment for `segment.reassign` (additive, K2-61): recomputes only when URL facts, analysis results or
/// the definitions changed (see [`refresh_if_stale`]); returns the number of evaluated (internal) URLs.
pub fn reassign_if_stale(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    cancel: &CancelToken,
) -> Result<u64, SegmentError> {
    refresh_if_stale(file, cfg, cancel)?;
    internal_count(file)
}
/// [`reassign_if_stale`] with the rules stored in the file, read under the write lock (see [`refresh_current`]).
pub fn reassign_current_if_stale(
    file: &CrawlFile,
    cancel: &CancelToken,
) -> Result<u64, SegmentError> {
    refresh_current(file, cancel)?;
    internal_count(file)
}
fn internal_count(file: &CrawlFile) -> Result<u64, SegmentError> {
    Ok(file
        .conn()
        .query_row("SELECT COUNT(*) FROM urls WHERE is_internal=1", [], |r| {
            r.get(0)
        })?)
}
/// Incremental live assignment for one bounded change-feed batch.
/// Configuration changes automatically fall back to a complete replacement.
pub fn reassign_urls(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    ids: &[os_model::UrlId],
    cancel: &CancelToken,
) -> Result<Assignment, SegmentError> {
    reassign_batch(file, Rules::Given(cfg), ids, cancel)
}
/// [`reassign_urls`] with the rules stored in the file, read under the write lock (live observers).
pub fn reassign_urls_current(
    file: &CrawlFile,
    ids: &[os_model::UrlId],
    cancel: &CancelToken,
) -> Result<Assignment, SegmentError> {
    reassign_batch(file, Rules::Stored, ids, cancel)
}

/// Where the rules of an assignment come from.
#[derive(Clone, Copy)]
enum Rules<'a> {
    /// Chosen by the caller (`segment.save`, explicit `reassign`).
    Given(&'a CrawlConfig),
    /// The file's configuration, read inside the write transaction.
    Stored,
}
impl<'a> Rules<'a> {
    /// Only call under the write lock ([`AssignmentTransaction`]).
    fn resolve(self, file: &CrawlFile) -> Result<std::borrow::Cow<'a, CrawlConfig>, SegmentError> {
        Ok(match self {
            Rules::Given(cfg) => std::borrow::Cow::Borrowed(cfg),
            Rules::Stored => std::borrow::Cow::Owned(file.config()?),
        })
    }
}
fn refresh(file: &CrawlFile, rules: Rules<'_>, cancel: &CancelToken) -> Result<(), SegmentError> {
    // Lock first, then check: a freshness verdict or rules read before the lock could be overtaken by a writer that
    // commits while this call waits.
    let tx = AssignmentTransaction::start(file)?;
    if let Some(snapshot) = live_snapshot(file, 0)? {
        if file.get_meta("segments.assignment_fingerprint")?.as_deref()
            != Some(snapshot.fingerprint.as_str())
            || file.get_meta("segments.assignment_seq")?.as_deref()
                != Some(snapshot.sequence.to_string().as_str())
        {
            assign(file, rules, cancel, None)?;
        }
    }
    tx.commit()
}
fn reassign_batch(
    file: &CrawlFile,
    rules: Rules<'_>,
    ids: &[os_model::UrlId],
    cancel: &CancelToken,
) -> Result<Assignment, SegmentError> {
    let tx = AssignmentTransaction::start(file)?;
    let cfg = rules.resolve(file)?;
    let stored = saved_config(file)?;
    let assignment =
        if stored.segments != cfg.segments || file.get_meta("segments.definitions")?.is_none() {
            assign(file, Rules::Given(cfg.as_ref()), cancel, None)?
        } else {
            assign(file, Rules::Given(cfg.as_ref()), cancel, Some(ids))?
        };
    tx.commit()?;
    Ok(assignment)
}
fn assign(
    file: &CrawlFile,
    rules: Rules<'_>,
    cancel: &CancelToken,
    ids: Option<&[os_model::UrlId]>,
) -> Result<Assignment, SegmentError> {
    let tx = AssignmentTransaction::start(file)?;
    let cfg = rules.resolve(file)?;
    let cfg = cfg.as_ref();
    let assignment = rules::evaluate_subset(file, cfg, cancel, ids)?;
    if let Some(ids) = ids {
        for id in ids {
            file.conn()
                .execute("DELETE FROM url_segments WHERE url_id=?1", [id.0])?;
        }
    } else {
        file.conn().execute("DELETE FROM url_segments", [])?;
    }
    {
        let mut stmt = file
            .conn()
            .prepare("INSERT INTO url_segments(url_id,segment_id) VALUES(?1,?2)")?;
        for (index, bitmap) in assignment.segments.iter().enumerate() {
            for id in bitmap {
                if cancel.is_cancelled() {
                    return Err(SegmentError::Cancelled);
                }
                stmt.execute((id, index))?;
            }
        }
    }
    file.set_meta(
        "segments.definitions",
        &serde_json::to_string(&cfg.segments).expect("segment configuration"),
    )?;
    let mut stored = file.config()?;
    if stored.segments != cfg.segments {
        stored.segments = cfg.segments.clone();
        file.set_config(&stored)?;
    }
    // Changing rules invalidates views even when the URL facts themselves did not change.
    let seq = os_store::queries::change_seq(file.conn())?
        .checked_add(1)
        .ok_or_else(|| SegmentError::Evaluation("change sequence exhausted".into()))?;
    file.set_meta("change_seq", &seq.to_string())?;
    file.set_meta("reset_seq", &seq.to_string())?;
    file.set_meta("segments.assignment_seq", &seq.to_string())?;
    if let Some(snapshot) = live_snapshot(file, seq)? {
        file.set_meta("segments.assignment_fingerprint", &snapshot.fingerprint)?;
    }
    if cancel.is_cancelled() {
        return Err(SegmentError::Cancelled);
    }
    tx.commit()?;
    Ok(assignment)
}

pub fn saved_config(file: &CrawlFile) -> Result<CrawlConfig, SegmentError> {
    let mut cfg = file.config()?;
    if let Some(json) = file.get_meta("segments.definitions")? {
        cfg.segments =
            serde_json::from_str(&json).map_err(|e| SegmentError::Evaluation(e.to_string()))?;
    }
    Ok(cfg)
}
/// Weichen die Regeln der Konfiguration der Datei von den Definitionen der letzten Zuordnung ab (etwa direkt nach
/// `config.set`, bevor die Live-Zuordnung läuft)? Dann liest ein Verbraucher, der die zum Aufruf gespeicherte Regel
/// zeigen soll, erst nach [`refresh_current`].
pub fn rules_changed(file: &CrawlFile) -> Result<bool, SegmentError> {
    let current = file.config()?.segments;
    Ok(match file.get_meta("segments.definitions")? {
        Some(json) => {
            serde_json::from_str::<os_model::config::SegmentsConfig>(&json)
                .map_err(|e| SegmentError::Evaluation(e.to_string()))?
                != current
        }
        None => !current.list.is_empty(),
    })
}

/// `None` is the explicit "No segment" filter; absence of this source means all URLs.
#[derive(Debug, Clone)]
pub struct SegmentFilter {
    pub name: Option<String>,
}
impl SegmentFilter {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
        }
    }
    pub fn unassigned() -> Self {
        Self { name: None }
    }
    pub fn population_sql(&self) -> String {
        match &self.name {
            None => "NOT EXISTS(SELECT 1 FROM url_segments sg WHERE sg.url_id=u.id)".into(),
            Some(name) => format!("EXISTS(SELECT 1 FROM url_segments sg, json_each((SELECT value FROM crawl_meta WHERE key='segments.definitions'),'$.list') d WHERE sg.url_id=u.id AND sg.segment_id=CAST(d.key AS INTEGER) AND json_extract(d.value,'$.name')='{}')", name.replace('\'', "''")),
        }
    }
}
impl FilterSource for SegmentFilter {
    fn key(&self) -> String {
        format!(
            "segment:{}",
            serde_json::to_string(&self.name).expect("name")
        )
    }
    fn bitmap(&self, file: &CrawlFile) -> Result<RoaringBitmap, ViewError> {
        let mut stmt = file.conn().prepare(&format!(
            "SELECT u.id FROM urls u WHERE u.is_internal=1 AND ({})",
            self.population_sql()
        ))?;
        let mut bitmap = RoaringBitmap::new();
        for id in stmt.query_map([], |r| r.get::<_, u32>(0))? {
            bitmap.insert(id?);
        }
        Ok(bitmap)
    }
}

/// Adds the persisted name column to URL tables, only when segments are configured.
pub fn columns(cfg: &CrawlConfig) -> Vec<ColumnDef> {
    if cfg.segments.list.is_empty() {
        return Vec::new();
    }
    vec![ColumnDef::new("Segment", "(SELECT json_extract(d.value,'$.name') FROM url_segments sg, json_each((SELECT value FROM crawl_meta WHERE key='segments.definitions'),'$.list') d WHERE sg.url_id=u.id AND sg.segment_id=CAST(d.key AS INTEGER) LIMIT 1)", ColumnKind::Text, true)]
}

/// Zuordnung liest erst (Regeln auswerten) und schreibt dann. Ohne laufende Transaktion daher `BEGIN IMMEDIATE`: Eine
/// verzögerte Transaktion (früher ein äußerster `SAVEPOINT`) bekäme beim Hochstufen auf Schreiben sofort `SQLITE_BUSY`
/// (der Busy-Timeout wirkt dort nicht), solange eine andere Verbindung die Schreibsperre hält – nach dem Crawl etwa die
/// Analyse-Arbeiter (CRAWL-141) oder die WAL-Rückführung (CRAWL-126) –, und `SQLITE_BUSY_SNAPSHOT`, wenn eine andere
/// Verbindung seit dem Lesen veröffentlicht hat. So wartet die Schreibstelle im Busy-Timeout ihrer Verbindung.
/// Besitzt der Aufrufer bereits eine Transaktion (`save`), schützt ein Savepoint darin; sie muss dann selbst
/// `BEGIN IMMEDIATE` sein oder bereits geschrieben haben.
struct AssignmentTransaction<'a> {
    file: &'a CrawlFile,
    savepoint: bool,
    committed: bool,
}
impl<'a> AssignmentTransaction<'a> {
    fn start(file: &'a CrawlFile) -> Result<Self, SegmentError> {
        let savepoint = !file.conn().is_autocommit();
        file.conn().execute_batch(if savepoint {
            "SAVEPOINT os_segment_assignment"
        } else {
            "BEGIN IMMEDIATE"
        })?;
        Ok(Self {
            file,
            savepoint,
            committed: false,
        })
    }
    fn commit(mut self) -> Result<(), SegmentError> {
        self.file.conn().execute_batch(if self.savepoint {
            "RELEASE os_segment_assignment"
        } else {
            "COMMIT"
        })?;
        self.committed = true;
        Ok(())
    }
}
impl Drop for AssignmentTransaction<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.file.conn().execute_batch(if self.savepoint {
                "ROLLBACK TO os_segment_assignment; RELEASE os_segment_assignment"
            } else {
                "ROLLBACK"
            });
        }
    }
}

/// Portable configuration and the optional command representation (stable IDs and rule tree).
pub fn definition_snapshot(
    file: &CrawlFile,
) -> Result<(CrawlConfig, Option<String>), SegmentError> {
    Ok((saved_config(file)?, file.get_meta("segments.dto")?))
}
/// Store rules, command representation and assignment as one atomic change.
pub fn save(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    representation: &str,
    cancel: &CancelToken,
) -> Result<(), SegmentError> {
    let tx = AssignmentTransaction::start(file)?;
    reassign(file, cfg, cancel)?;
    file.set_config(cfg)?;
    file.set_meta("segments.dto", representation)?;
    tx.commit()
}
pub struct LiveSnapshot {
    pub fingerprint: String,
    pub sequence: u64,
    pub changed: Vec<os_model::UrlId>,
}
/// Cheap change detection; assignments themselves do not change this fingerprint.
pub fn live_snapshot(file: &CrawlFile, since: u64) -> Result<Option<LiveSnapshot>, SegmentError> {
    let cfg = file.config()?;
    if cfg.segments.list.is_empty() && file.get_meta("segments.definitions")?.is_none() {
        return Ok(None);
    }
    let mut states = file
        .conn()
        .prepare("SELECT step,state,finished_at,config_hash FROM analysis_steps ORDER BY step")?;
    let analysis = states
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut states = file
        .conn()
        .prepare("SELECT source,state,finished_at,urls_done FROM api_status ORDER BY source")?;
    let api = states
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, u64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // AI-040: Schwellwerte und Definitionen bestimmen die Werte der KI-Spalten und -Issues. Ohne aktive Fragen bleibt der
    // Fingerabdruck wie bisher.
    let fingerprint = if cfg.ai.active_questions.is_empty() {
        serde_json::to_string(&(analysis, api, cfg.segments))
    } else {
        let ai = (
            cfg.ai.enabled,
            &cfg.ai.active_questions,
            &cfg.ai.thresholds,
            &cfg.ai.questions,
            // AI-057: Ohne gespeicherte hreflang-Angaben gelten andere Antworten.
            cfg.spider.hreflang.store,
        );
        serde_json::to_string(&(analysis, api, &cfg.segments, ai))
    }
    .expect("fingerprint");
    let sequence = file
        .get_meta("change_seq")?
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let changed = os_store::queries::changed_since(file.conn(), since, 4097)?;
    Ok(Some(LiveSnapshot {
        fingerprint,
        sequence,
        changed,
    }))
}
