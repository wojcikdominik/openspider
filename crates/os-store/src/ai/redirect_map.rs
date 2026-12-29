//! Tabelle `ai_redirect_map` (08 AI-080 bis AI-083): eine Zeile je alter Adresse.
//!
//! Die Tabelle hat keine Spalten für Verfahren, Ähnlichkeit und Herkunft der Wahrscheinlichkeit. Diese Angaben stehen mit den
//! Kandidaten als JSON-Objekt in `candidates_json`; seinen Aufbau kennt `os_ai::tasks::redirects`.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{params, ErrorCode};

pub use rusqlite::Connection;

use crate::StoreError;

pub const TABLE: &str = "ai_redirect_map";

/// Wert von `review_status` einer manuell zugeordneten Zeile.
pub const REVIEW_MANUAL: &str = "manual";
/// Wert von `review_status` ohne manuelle Zuordnung.
pub const REVIEW_NONE: &str = "unreviewed";

/// Ordnet Fehler beim Lesen einer Quell- oder Zieldatei der Datei zu: Was SQLite an ihrem Inhalt oder Aufbau bemängelt, heißt
/// „beschädigt“, ein voller Datenträger beim Kopieren ist ein Dateifehler. Alles andere (gesperrt, kein Zugriff) bleibt.
pub fn read_error(path: &Path, e: StoreError) -> StoreError {
    let damaged = match &e {
        StoreError::Sqlite(inner) => match inner.sqlite_error_code() {
            Some(ErrorCode::DiskFull) => {
                return StoreError::io(path, std::io::ErrorKind::StorageFull.into());
            }
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase | ErrorCode::Unknown)
            | None => true,
            Some(_) => false,
        },
        StoreError::MissingMeta(_)
        | StoreError::InvalidMeta { .. }
        | StoreError::MissingConfig
        | StoreError::Model(_) => true,
        _ => false,
    };
    if damaged {
        StoreError::Corrupt {
            path: path.to_path_buf(),
            detail: e.to_string(),
        }
    } else {
        e
    }
}

/// Eine Zeile der Zuordnung.
#[derive(Debug, Clone, PartialEq)]
pub struct RedirectRow {
    pub source_address: String,
    pub target_address: Option<String>,
    pub confidence: Option<f64>,
    /// Kandidaten und weitere Angaben (JSON-Objekt).
    pub details_json: String,
    pub review_status: String,
    /// `Mapped`, `Review`, `Unmapped`, `Still Live` oder `Excluded`.
    pub status: String,
    pub request_id: Option<i64>,
}

/// Alle Zeilen in der Reihenfolge der Quelle.
pub fn all(conn: &Connection) -> Result<Vec<RedirectRow>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT source_address, target_address, confidence, candidates_json, review_status, status, request_id \
         FROM ai_redirect_map ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(RedirectRow {
            source_address: r.get(0)?,
            target_address: r.get(1)?,
            confidence: r.get(2)?,
            details_json: r.get(3)?,
            review_status: r.get(4)?,
            status: r.get(5)?,
            request_id: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Ersetzt die Zuordnung in der Transaktion des Aufrufers.
pub fn replace_all(conn: &Connection, rows: &[RedirectRow]) -> Result<(), StoreError> {
    conn.execute("DELETE FROM ai_redirect_map", [])?;
    let mut stmt = conn.prepare_cached(
        "INSERT INTO ai_redirect_map(source_address, target_address, confidence, candidates_json, review_status, \
         status, request_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for r in rows {
        stmt.execute(params![
            r.source_address,
            r.target_address,
            r.confidence,
            r.details_json,
            r.review_status,
            r.status,
            r.request_id
        ])?;
    }
    Ok(())
}

/// HTML-Seite einer Crawl-Datei mit Status 200.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRow {
    pub url_id: i64,
    pub address: String,
    pub indexable: bool,
    pub title: Option<String>,
    pub h1: Option<String>,
}

/// Interne HTML-Seiten mit Status 200.
pub fn html_pages_200(conn: &Connection) -> Result<Vec<PageRow>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, address, COALESCE(indexability, '') = 'Indexable', title_1, h1_1 FROM urls \
         WHERE is_internal = 1 AND in_tables = 1 AND content_class = 'HTML' AND status_code = 200 ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PageRow {
            url_id: r.get(0)?,
            address: r.get(1)?,
            indexable: r.get(2)?,
            title: r.get(3)?,
            h1: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Adressen aller internen URLs mit Status 200, gleich welcher Art.
pub fn live_addresses(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT address FROM urls WHERE is_internal = 1 AND in_tables = 1 AND status_code = 200",
    )?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// URL-Kennungen des Segments `name`; `names` in der Reihenfolge der gespeicherten Zuordnung. `None` = Segment unbekannt.
pub fn segment_members(
    conn: &Connection,
    names: &[String],
    name: &str,
) -> Result<Option<BTreeSet<i64>>, StoreError> {
    let Some(index) = names.iter().position(|n| n == name) else {
        return Ok(None);
    };
    let index = i64::try_from(index).map_err(|e| StoreError::InvalidInput(e.to_string()))?;
    let ids = super::suggestions::segment_url_ids(conn, index)?;
    Ok(Some(ids.into_iter().collect()))
}

/// Anzahl der Zeilen je Status.
pub fn status_counts(conn: &Connection) -> Result<BTreeMap<String, u64>, StoreError> {
    let mut stmt = conn.prepare("SELECT status, COUNT(*) FROM ai_redirect_map GROUP BY status")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (status, n) = row?;
        out.insert(status, u64::try_from(n).unwrap_or(0));
    }
    Ok(out)
}

/// Lenkt die Antworttabelle dieser Verbindung auf eine leere temporäre Tabelle um.
///
/// `ai_answers` verlangt je Zeile eine URL aus `urls`; alte Adressen eines Relaunches stehen dort nicht. SQLite löst Namen ohne
/// Schema zuerst temporär auf: Ein Decision-Lauf auf dieser Verbindung schreibt Protokoll, Cache und Fragen unverändert in die
/// Crawl-Datei, seine Antworten nur für die Dauer der Verbindung.
pub fn divert_answers(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "CREATE TEMP TABLE ai_answers AS SELECT * FROM main.ai_answers WHERE 0; \
         CREATE UNIQUE INDEX temp.ai_answers_key ON ai_answers(url_id, question_id, question_version, params_hash);",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::migrate(&mut conn, 0, crate::schema::MIGRATIONS).unwrap();
        conn
    }
    fn row(address: &str, status: &str) -> RedirectRow {
        RedirectRow {
            source_address: address.into(),
            target_address: None,
            confidence: Some(0.5),
            details_json: r#"{"candidates":[]}"#.into(),
            review_status: REVIEW_NONE.into(),
            status: status.into(),
            request_id: None,
        }
    }

    // spec: AI-080
    #[test]
    fn replacing_keeps_order_and_counts_by_status() {
        let conn = db();
        let rows = [
            row("https://alt.example/b", "Mapped"),
            row("https://alt.example/a", "Review"),
        ];
        replace_all(&conn, &rows).unwrap();
        replace_all(&conn, &rows).unwrap();
        assert_eq!(all(&conn).unwrap(), rows);
        assert_eq!(status_counts(&conn).unwrap()["Review"], 1);
    }

    // spec: AI-082
    #[test]
    fn diverted_answers_leave_the_crawl_file_untouched() {
        use crate::ai::answers;
        let conn = db();
        divert_answers(&conn).unwrap();
        let answer =
            answers::AnswerRow::status_only(-1, "redirect-target", "1.0.0", "p", "{}", "Pending");
        answers::upsert_all(&conn, std::slice::from_ref(&answer)).unwrap();
        let done = answers::AnswerRow {
            status: "Success".into(),
            ..answer
        };
        answers::upsert_all(&conn, std::slice::from_ref(&done)).unwrap();
        let stored = answers::list_for_question(&conn, "redirect-target", None).unwrap();
        assert_eq!(stored, [done]);
        let kept: i64 = conn
            .query_row("SELECT COUNT(*) FROM main.ai_answers", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 0);
    }
}
