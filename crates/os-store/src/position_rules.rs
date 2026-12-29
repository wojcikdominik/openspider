//! Durch eine Positionsregel nicht verfolgte Links (INTEG-085), ohne eigene Spalte in `links`.
//!
//! Je Quellseite stehen zwei Zusatzfakten in `url_ext`:
//! * [`KEY_LINKS`] – Zahl der getroffenen Links;
//! * [`KEY_RULES`] – JSON-Liste `[[Regelname, von, bis], …]` über `links.position`. Ein Bereich gilt nur für die
//!   Hyperlink-Zeilen darin; Bilder und andere Ressourcen zwischen zwei getroffenen Links unterbrechen ihn nicht.
//!
//! Ohne Treffer gibt es keinen der Schlüssel, auch nicht in `ext_keys`: Eine Datei ohne Regeln bleibt unverändert, und
//! [`present`] beantwortet mit einem Schlüsselzugriff, ob es etwas anzuzeigen gibt.

use os_model::{CrawlConfig, UrlId};
use rusqlite::{Connection, OptionalExtension};

use crate::error::StoreError;
use crate::open::CrawlFile;

/// Zusatzfakt: Regelnamen je Positionsbereich.
pub const KEY_RULES: &str = "linkpos.excluded";
/// Zusatzfakt: Zahl der nicht verfolgten Links der Seite.
pub const KEY_LINKS: &str = "linkpos.excluded_links";

/// Spaltenname in Tabellen und Exporten.
pub const COLUMN: &str = "Position Rule";
/// Zählername in Crawl-Übersicht und Report „Crawl Overview“.
pub const COUNTER: &str = "Not Followed By Position Rule (Links)";

/// SQL-Ausdruck: Name der Regel, die den Link `l` (Alias von `links`) trifft, sonst NULL.
pub const RULE_SQL: &str = "CASE WHEN l.link_type = 'Hyperlink' THEN (\
    SELECT json_extract(pr.value, '$[0]') FROM url_ext pe, json_each(pe.v_text) pr \
    WHERE pe.url_id = l.source_id AND pe.key = 'linkpos.excluded' \
    AND l.position BETWEEN json_extract(pr.value, '$[1]') AND json_extract(pr.value, '$[2]') LIMIT 1) END";

/// Fasst die Hyperlink-Zeilen einer Seite (in Zeilenreihenfolge) zu Bereichen zusammen: Zahl der Treffer und JSON für
/// [`KEY_RULES`]; `None` ohne Treffer.
pub fn encode(hyperlinks: &[(u32, Option<&str>)]) -> Option<(i64, String)> {
    let mut ranges: Vec<(&str, u32, u32)> = Vec::new();
    let mut links = 0;
    let mut open = false;
    for (position, rule) in hyperlinks {
        let Some(name) = rule else {
            open = false;
            continue;
        };
        links += 1;
        match ranges.last_mut() {
            Some((last, _, to)) if open && last == name => *to = *position,
            _ => ranges.push((name, *position, *position)),
        }
        open = true;
    }
    (links > 0).then(|| {
        (
            links,
            serde_json::to_string(&ranges).expect("Text und Zahlen"),
        )
    })
}

/// Hat eine Regel in dieser Datei einen Link getroffen?
pub fn present(conn: &Connection) -> Result<bool, StoreError> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ext_keys WHERE key = ?1)",
        [KEY_RULES],
        |r| r.get(0),
    )?)
}

/// Gehört die Spalte `Position Rule` zu dieser Datei: Regeln sind eingestellt, oder frühere haben Links getroffen. Sonst
/// bleiben Tabellen und Exporte wie ohne die Funktion.
pub fn relevant(file: &CrawlFile) -> Result<bool, StoreError> {
    relevant_in(file.conn())
}

/// Wie [`relevant`] über die Verbindung.
pub fn relevant_in(conn: &Connection) -> Result<bool, StoreError> {
    if present(conn)? {
        return Ok(true);
    }
    let config: Option<String> = conn
        .query_row("SELECT osconfig FROM crawl_config WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(match config {
        Some(text) => !CrawlConfig::from_toml_str(&text)?
            .link_positions
            .exclude
            .is_empty(),
        None => false,
    })
}

/// Zahl der durch Positionsregeln nicht verfolgten Links.
pub fn total(conn: &Connection) -> Result<u64, StoreError> {
    let n: i64 = conn.query_row(
        "SELECT COALESCE(SUM(d.v_int), 0) FROM url_ext_data d \
         WHERE d.key_id = (SELECT id FROM ext_keys WHERE key = ?1)",
        [KEY_LINKS],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Regelnamen zu Link-Kennungen, in deren Reihenfolge.
pub fn names(conn: &Connection, links: &[i64]) -> Result<Vec<Option<String>>, StoreError> {
    let mut stmt =
        conn.prepare_cached(&format!("SELECT {RULE_SQL} FROM links l WHERE l.id = ?1"))?;
    links
        .iter()
        .map(|id| Ok(stmt.query_row([id], |r| r.get(0))?))
        .collect()
}

/// Ein gespeicherter Hyperlink mit Pfad (Vorschau der Regeln).
pub struct StoredLink<'a> {
    pub path: &'a str,
    pub in_head: bool,
    /// Ziel als URL-kodierte Adresse.
    pub target: &'a str,
    pub internal: bool,
}

/// Läuft über alle Hyperlinks interner Seiten mit gespeichertem Pfad; `f` liefert `false` zum Abbrechen.
pub fn each_stored_link(
    conn: &Connection,
    mut f: impl FnMut(StoredLink<'_>) -> bool,
) -> Result<(), StoreError> {
    let mut stmt = conn.prepare(
        "SELECT l.link_path, l.in_head, t.url, t.is_internal FROM links l JOIN urls t ON t.id = l.target_id \
         WHERE l.link_type = 'Hyperlink' AND l.crawlable = 1 AND l.link_path IS NOT NULL",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let text = |i| -> Result<&str, StoreError> {
            Ok(row
                .get_ref(i)?
                .as_str_or_null()
                .map_err(rusqlite::Error::from)?
                .unwrap_or_default())
        };
        let link = StoredLink {
            path: text(0)?,
            in_head: row.get::<_, Option<bool>>(1)?.unwrap_or(false),
            target: text(2)?,
            internal: row.get(3)?,
        };
        if !f(link) {
            break;
        }
    }
    Ok(())
}

/// Regelnamen der Links einer Quellseite, nach `links.position` (Tests, Diagnose).
pub fn of_source(conn: &Connection, source: UrlId) -> Result<Vec<(String, String)>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT target_raw, rule FROM (SELECT l.target_raw, l.position, {RULE_SQL} AS rule FROM links l \
         WHERE l.source_id = ?1) WHERE rule IS NOT NULL ORDER BY position"
    ))?;
    let rows = stmt
        .query_map([source.0], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-085
    #[test]
    fn neighbouring_hits_share_a_range_and_other_hyperlinks_end_it() {
        let marks = [
            (0, None),
            (1, Some("Filter")),
            // Zeile 2 ist ein Bild und steht nicht in der Liste.
            (3, Some("Filter")),
            (4, Some("Fuß \"unten\"")),
            (5, None),
            (6, Some("Fuß \"unten\"")),
        ];
        let (links, json) = encode(&marks).unwrap();
        assert_eq!(links, 4);
        assert_eq!(
            json,
            r#"[["Filter",1,3],["Fuß \"unten\"",4,4],["Fuß \"unten\"",6,6]]"#
        );
        assert_eq!(encode(&[(0, None)]), None);
        assert_eq!(encode(&[]), None);
    }
}
