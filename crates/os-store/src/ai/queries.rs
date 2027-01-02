//! „Frag den Crawl“: gespeicherte Abfragen und Verlauf (08 AI-105, Tabelle `ai_queries`) sowie Beispielwerte für die
//! Schema-Beschreibung (AI-100).
use rusqlite::{params, Connection};

use crate::owner::immediate;
use crate::StoreError;

pub const TABLE: &str = "ai_queries";

/// Länge des Verlaufs.
pub const HISTORY_LEN: usize = 50;
/// Beispielwerte je Spalte.
pub const SAMPLES_PER_COLUMN: usize = 3;
/// Größte Länge eines Namens in Zeichen.
pub const MAX_NAME_CHARS: usize = 200;

/// Wie viele der Adressen der Crawl als interne URL kennt (AI-103: Wahl des Tabs der Filteransicht).
pub fn internal_count(conn: &Connection, addresses: &[&str]) -> Result<u64, StoreError> {
    let list = serde_json::Value::from(addresses).to_string();
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM urls WHERE is_internal = 1 AND address IN (SELECT value FROM json_each(?1))",
        [list],
        |r| r.get(0),
    )?;
    Ok(n.unsigned_abs())
}

/// Werte der Spalte `status`: vom Nutzer benannt bzw. Eintrag des Verlaufs mit technischem Namen.
const SAVED: &str = "saved";
const HISTORY: &str = "history";

/// Beispielwerte je (Sicht, Spalte).
pub type Samples = Vec<((String, String), Vec<String>)>;

/// Eine gespeicherte Abfrage oder ein Eintrag des Verlaufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredQuery {
    pub id: i64,
    /// Leer im Verlauf.
    pub name: String,
    pub question: String,
    pub sql: String,
    pub created_at: String,
}

/// Bis zu [`SAMPLES_PER_COLUMN`] verschiedene Werte je Spalte aus den ersten 1.000 Zeilen mit Wert. `columns` nennt feste
/// Spalten der Leseschnittstelle, nie Eingaben des Nutzers.
pub fn samples(conn: &Connection, columns: &[(&str, &str)]) -> Result<Samples, StoreError> {
    let mut out = Samples::new();
    for (view, column) in columns {
        let mut stmt = conn.prepare(&format!(
            "SELECT DISTINCT v FROM (SELECT \"{column}\" AS v FROM \"{view}\" \
             WHERE \"{column}\" IS NOT NULL AND \"{column}\" <> '' LIMIT 1000) LIMIT {SAMPLES_PER_COLUMN}"
        ))?;
        let values = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        out.push(((view.to_string(), column.to_string()), values));
    }
    Ok(out)
}

/// Speichert eine Abfrage unter `name`; eine vorhandene mit diesem Namen wird ersetzt.
pub fn save(
    conn: &Connection,
    name: &str,
    question: &str,
    sql: &str,
    now: &str,
) -> Result<(), StoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || is_history_name(name) {
        return Err(StoreError::InvalidInput("ungültiger Name".into()));
    }
    if sql.trim().is_empty() {
        return Err(StoreError::InvalidInput("leere Abfrage".into()));
    }
    conn.execute(
        "INSERT INTO ai_queries(name, question, sql, created_at, status) VALUES(?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(name) DO UPDATE SET question = ?2, sql = ?3, updated_at = ?4, status = ?5",
        params![name, question, sql, now, SAVED],
    )?;
    Ok(())
}

fn is_history_name(name: &str) -> bool {
    name.starts_with("history:")
}

/// Gespeicherte Abfragen nach Name.
pub fn saved(conn: &Connection) -> Result<Vec<StoredQuery>, StoreError> {
    list(conn, "status <> 'history' ORDER BY name COLLATE NOCASE, id")
}

/// Verlauf, jüngste Frage zuerst.
pub fn history(conn: &Connection) -> Result<Vec<StoredQuery>, StoreError> {
    list(conn, "status = 'history' ORDER BY id DESC")
}

fn list(conn: &Connection, condition: &str) -> Result<Vec<StoredQuery>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, name, question, sql, created_at FROM ai_queries WHERE {condition}"
    ))?;
    let rows = stmt
        .query_map([], |r| {
            let name: String = r.get(1)?;
            Ok(StoredQuery {
                id: r.get(0)?,
                name: if is_history_name(&name) {
                    String::new()
                } else {
                    name
                },
                question: r.get(2)?,
                sql: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Nimmt eine beantwortete Frage in den Verlauf auf und kürzt ihn auf [`HISTORY_LEN`].
pub fn remember(conn: &Connection, question: &str, sql: &str, now: &str) -> Result<(), StoreError> {
    let tx = immediate(conn)?;
    tx.execute(
        "INSERT INTO ai_queries(name, question, sql, created_at, status) \
         VALUES('history:' || (SELECT coalesce(max(id), 0) + 1 FROM ai_queries), ?1, ?2, ?3, ?4)",
        params![question, sql, now, HISTORY],
    )?;
    tx.execute(
        "DELETE FROM ai_queries WHERE status = 'history' AND id NOT IN \
         (SELECT id FROM ai_queries WHERE status = 'history' ORDER BY id DESC LIMIT ?1)",
        params![HISTORY_LEN as i64],
    )?;
    tx.commit()?;
    Ok(())
}

/// Löscht eine gespeicherte Abfrage oder einen Eintrag des Verlaufs; `false`, wenn es sie nicht gibt.
pub fn delete(conn: &Connection, id: i64) -> Result<bool, StoreError> {
    Ok(conn.execute("DELETE FROM ai_queries WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::collation::ensure(&conn).unwrap();
        crate::schema::migrate(&mut conn, 0, crate::MIGRATIONS).unwrap();
        conn
    }

    // spec: AI-105
    #[test]
    fn saved_queries_are_replaced_by_name_and_deleted() {
        let c = conn();
        save(&c, " Titel ", "Frage", "SELECT 1", "2026-12-27").unwrap();
        save(&c, "Titel", "Neu", "SELECT 2", "2026-12-28").unwrap();
        save(&c, "Alt", "", "SELECT 3", "2026-12-28").unwrap();
        let all = saved(&c).unwrap();
        let names: Vec<&str> = all.iter().map(|q| q.name.as_str()).collect();
        assert_eq!(names, ["Alt", "Titel"]);
        assert_eq!(
            (all[1].question.as_str(), all[1].sql.as_str()),
            ("Neu", "SELECT 2")
        );
        assert!(delete(&c, all[0].id).unwrap());
        assert!(!delete(&c, all[0].id).unwrap());
        for name in ["", "  ", "history:1"] {
            assert!(save(&c, name, "", "SELECT 1", "x").is_err(), "{name:?}");
        }
        assert!(save(&c, "leer", "", " ", "x").is_err());
    }

    // spec: AI-105
    #[test]
    fn the_history_keeps_the_last_50_questions() {
        let c = conn();
        save(&c, "bleibt", "", "SELECT 0", "x").unwrap();
        for i in 0..60 {
            remember(&c, &format!("Frage {i}"), "SELECT 1", "x").unwrap();
        }
        let h = history(&c).unwrap();
        assert_eq!(h.len(), HISTORY_LEN);
        assert_eq!(
            (h[0].question.as_str(), h[49].question.as_str()),
            ("Frage 59", "Frage 10")
        );
        assert!(h.iter().all(|q| q.name.is_empty()));
        assert_eq!(saved(&c).unwrap().len(), 1);
    }

    // spec: AI-100
    #[test]
    fn samples_are_distinct_and_at_most_three() {
        let c = conn();
        c.execute_batch(include_str!("../../../../tests/fixtures/ai/ask/crawl.sql"))
            .unwrap();
        let found = samples(&c, &[("q_urls", "address"), ("q_urls", "indexability")]).unwrap();
        assert_eq!(found[0].1.len(), 3);
        assert!((1..=3).contains(&found[1].1.len()));
        assert!(found[1]
            .1
            .iter()
            .all(|v| v == "Indexable" || v == "Non-Indexable"));
    }
}
