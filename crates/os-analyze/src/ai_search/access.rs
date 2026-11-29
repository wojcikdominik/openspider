//! Gespeichertes Ergebnis der robots.txt-Auswertung je AI-Crawler (AI-121; M4-S02).
//!
//! Die Auswertung selbst ist [`super::robots::access_report`] (M4-S01). Der Aufrufer mit dem Parser des Crawl-Kerns
//! (`os-app`, Command `ai.searchRun`) speichert das Ergebnis mit [`save`] in der Crawl-Datei:
//!
//! * `crawl_meta[`[`META_KEY`]`]`: Zeilen des Reports „AI Crawler Access“ samt Auswahl der Tokens (JSON, [`StoredAccess`]).
//!   Daraus liest der Exportkatalog (`os-export`, Report [`REPORT_NAME`]) und die Oberfläche (`ai.searchResults`).
//! * `url_flags`: je gecrawlter interner HTML-URL und Kategorie die gesperrten Tokens (kommagetrennt, Katalogreihenfolge;
//!   Marken [`FLAG_SEARCH`], [`FLAG_TRAINING`], [`FLAG_USER_FETCH`]). Leere Listen werden nicht gespeichert.
//!
//! **Lesefunktion der Sperren je URL (für die Internal-Spalten von M4-D02a):** [`url_blocks`] (eine URL),
//! [`all_url_blocks`] (alle), [`column_sql`] bzw. [`INTERNAL_COLUMN_SQL`] (SQL-Ausdruck über den Alias `u` für eine
//! `ColumnDef`). Ohne Auswertung sind alle drei Werte leer.
//!
//! Eine neue Auswertung ersetzt das gespeicherte Ergebnis vollständig in **einer** Transaktion; geänderte URL-Zeilen
//! erhalten eine neue Sequenz im Änderungsfeed (`urls.change_seq`, `crawl_meta.change_seq`) wie beim Teilschritt
//! „Sitemaps“.

use std::collections::{BTreeMap, BTreeSet};

use os_model::RobotsUnreachablePolicy;
use os_store::{queries, StoreError};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::catalog::Category;
use super::robots::{Access, AccessNote, AccessReport, AccessRow, UrlBlocks, REPORT_COLUMNS};

/// Name des Reports im Exportkatalog (OUT-194, `<Tab>:<Report>`; Name „AI Crawler Access“ aus AI-121).
pub const REPORT_NAME: &str = "AI:AI Crawler Access";

/// Schlüssel in `crawl_meta`.
pub const META_KEY: &str = "ai_search.access";

/// Marke in `url_flags`: gesperrte Tokens der Kategorie `search` (`AI Search Bots Blocked`).
pub const FLAG_SEARCH: &str = "ai_blocked_search";
/// Marke in `url_flags`: gesperrte Tokens der Kategorie `training` (`AI Training Bots Blocked`).
pub const FLAG_TRAINING: &str = "ai_blocked_training";
/// Marke in `url_flags`: gesperrte Tokens der Kategorie `user-fetch` (`AI User Fetchers Blocked`).
pub const FLAG_USER_FETCH: &str = "ai_blocked_user_fetch";

/// Version des gespeicherten Formats.
pub const SCHEMA: u32 = 1;

/// Internal-Spalten (AI-121) mit ihrem SQL-Ausdruck über `u` (kommagetrennte Tokens, `NULL` = leer), in der Reihenfolge
/// von [`super::robots::INTERNAL_COLUMNS`].
pub const INTERNAL_COLUMN_SQL: [(&str, &str); 3] = [
    (
        "AI Search Bots Blocked",
        "(SELECT f.value FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_blocked_search')",
    ),
    (
        "AI Training Bots Blocked",
        "(SELECT f.value FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_blocked_training')",
    ),
    (
        "AI User Fetchers Blocked",
        "(SELECT f.value FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_blocked_user_fetch')",
    ),
];

/// Marke einer Kategorie (`None` für Kontroll-Tokens: sie erscheinen in keiner Internal-Spalte).
pub fn flag_of(category: Category) -> Option<&'static str> {
    match category {
        Category::Search => Some(FLAG_SEARCH),
        Category::Training => Some(FLAG_TRAINING),
        Category::UserFetch => Some(FLAG_USER_FETCH),
        Category::ControlToken => None,
    }
}

/// SQL-Ausdruck der Internal-Spalte einer Kategorie (für `ColumnDef::new(<Name>, column_sql(..), Text, …)`).
pub fn column_sql(category: Category) -> Option<&'static str> {
    let idx = match category {
        Category::Search => 0,
        Category::Training => 1,
        Category::UserFetch => 2,
        Category::ControlToken => return None,
    };
    Some(INTERNAL_COLUMN_SQL[idx].1)
}

/// `Blocked %` einer Zeile (zwei Nachkommastellen). 08 AI-121, Nachtrag 29.11.2026 (Klärung K4-87): Bei
/// `robots.txt Error` mit „Host als gesperrt behandeln“ ist der Host vollständig gesperrt, also immer `100.00` – auch
/// ohne URL in der Grundmenge (bei dieser Einstellung crawlt der Crawl den Host nicht); `Blocked URLs` bleibt die Zahl
/// der URLs der Grundmenge. Bei „Alles erlauben“ und in allen anderen Fällen gilt der Anteil der Grundmenge, ohne URL
/// `0.00`. Unter `robots.txt Error` steht „Host als gesperrt behandeln“ für eine gesperrte Startseite
/// (`super::robots::evaluate`).
pub fn blocked_pct_display(row: &AccessRow) -> String {
    if row.access == Access::RobotsTxtError && !row.homepage_allowed {
        "100.00".to_string()
    } else {
        row.blocked_pct_display()
    }
}

/// Eine gespeicherte Zeile des Reports „AI Crawler Access“ (Werte wie im Export).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredRow {
    pub host: String,
    pub token: String,
    pub operator: String,
    pub category: Category,
    /// `<token>` / `*` / `none`.
    pub matched_group: String,
    pub homepage_allowed: bool,
    pub blocked_urls: u64,
    /// Grundmenge (gecrawlte interne HTML-URLs des Hosts).
    pub total_urls: u64,
    /// Zwei Nachkommastellen, z. B. `25.00`.
    pub blocked_pct: String,
    /// `Allowed` / `Partially Blocked` / `Blocked` / `No robots.txt` / `robots.txt Error`.
    pub access: String,
    /// Regeltext der für die Startseite maßgeblichen Regel (leer = keine).
    pub matched_rule: String,
    /// Zeilennummer dieser Regel in der robots.txt.
    #[serde(default)]
    pub matched_rule_line: Option<u32>,
    /// Kanonischer Text der Spalte `Note` (Export); leer = keiner.
    #[serde(default)]
    pub note: String,
    /// Art des Hinweises für die Übersetzung der Oberfläche: `control-token`, `robots-not-fetched` oder leer.
    #[serde(default)]
    pub note_kind: String,
}

impl StoredRow {
    /// Zeile aus dem Ergebnis der Auswertung.
    pub fn from_row(row: &AccessRow) -> StoredRow {
        StoredRow {
            host: row.host.clone(),
            token: row.token.clone(),
            operator: row.operator.clone(),
            category: row.category,
            matched_group: row.matched_group.as_str().to_string(),
            homepage_allowed: row.homepage_allowed,
            blocked_urls: row.blocked_urls,
            total_urls: row.total_urls,
            blocked_pct: blocked_pct_display(row),
            access: row.access.as_str().to_string(),
            matched_rule: row.matched_rule_display(),
            matched_rule_line: row.matched_rule.as_ref().map(|r| r.line_no),
            note: row.note.map(AccessNote::as_str).unwrap_or_default().into(),
            note_kind: match row.note {
                Some(AccessNote::ControlTokenUsageOnly) => "control-token",
                Some(AccessNote::RobotsNotFetched) => "robots-not-fetched",
                None => "",
            }
            .into(),
        }
    }

    /// Werte in der Reihenfolge von [`REPORT_COLUMNS`] (`Homepage Allowed` als `true`/`false` wie im CSV-Export).
    pub fn values(&self) -> [String; REPORT_COLUMNS.len()] {
        [
            self.host.clone(),
            self.token.clone(),
            self.operator.clone(),
            self.category.as_str().to_string(),
            self.matched_group.clone(),
            if self.homepage_allowed {
                "true"
            } else {
                "false"
            }
            .to_string(),
            self.blocked_urls.to_string(),
            self.blocked_pct.clone(),
            self.access.clone(),
            self.matched_rule.clone(),
            self.note.clone(),
        ]
    }
}

/// Gespeichertes Ergebnis einer Auswertung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccess {
    pub schema: u32,
    /// Zeitpunkt der Auswertung (ISO 8601 UTC).
    pub evaluated_at: String,
    /// `true` = Standardauswahl (alle nicht veralteten Tokens), sonst die eigene Auswahl in [`Self::tokens`].
    pub default_selection: bool,
    /// Ausgewertete Tokens in Katalogreihenfolge.
    pub tokens: Vec<String>,
    /// `block_host` / `allow_all` (CRAWL-100) zum Zeitpunkt der Auswertung.
    pub unreachable_policy: String,
    /// Zeilen je (Host, Token), Hosts sortiert, Tokens in Katalogreihenfolge.
    pub rows: Vec<StoredRow>,
}

impl StoredAccess {
    /// Ergebnis aus einer Auswertung.
    pub fn from_report(
        report: &AccessReport,
        tokens: Vec<String>,
        default_selection: bool,
        policy: RobotsUnreachablePolicy,
        evaluated_at: String,
    ) -> StoredAccess {
        StoredAccess {
            schema: SCHEMA,
            evaluated_at,
            default_selection,
            tokens,
            unreachable_policy: match policy {
                RobotsUnreachablePolicy::BlockHost => "block_host",
                RobotsUnreachablePolicy::AllowAll => "allow_all",
            }
            .into(),
            rows: report.rows.iter().map(StoredRow::from_row).collect(),
        }
    }
}

/// Speichert Ergebnis und Sperren je URL (ersetzt eine frühere Auswertung vollständig, eine Transaktion
/// `BEGIN IMMEDIATE`). Nimmt eine geteilte Verbindung, damit auch der Analyse-Teilschritt „AI Search“ (eigene
/// Verbindung je Schritt, M4-S02b) speichern kann; `conn` darf nicht schon in einer Transaktion sein.
pub fn save(
    conn: &Connection,
    stored: &StoredAccess,
    urls: &[UrlBlocks],
) -> Result<(), StoreError> {
    let json = serde_json::to_string(stored)
        .map_err(|e| StoreError::InvalidInput(format!("ai_search.access: {e}")))?;
    let mut desired: BTreeMap<(i64, &'static str), String> = BTreeMap::new();
    for u in urls {
        for (flag, list) in [
            (FLAG_SEARCH, &u.search),
            (FLAG_TRAINING, &u.training),
            (FLAG_USER_FETCH, &u.user_fetch),
        ] {
            if !list.is_empty() {
                desired.insert((u.url_id, flag), list.join(","));
            }
        }
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let existing = read_flags(&tx)?;
    let mut changed: BTreeSet<i64> = BTreeSet::new();
    {
        let mut delete = tx.prepare("DELETE FROM url_flags WHERE url_id = ?1 AND flag = ?2")?;
        for key in existing.keys() {
            if !desired.contains_key(key) {
                delete.execute(params![key.0, key.1])?;
                changed.insert(key.0);
            }
        }
        let mut insert = tx.prepare(
            "INSERT OR REPLACE INTO url_flags (url_id, flag, value) VALUES (?1, ?2, ?3)",
        )?;
        for (key, value) in &desired {
            if existing.get(key) != Some(value) {
                insert.execute(params![key.0, key.1, value])?;
                changed.insert(key.0);
            }
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES (?1, ?2)",
        params![META_KEY, json],
    )?;
    if !changed.is_empty() {
        let seq = i64::try_from(queries::change_seq(&tx)?).unwrap_or(i64::MAX - 1) + 1;
        {
            let mut stamp = tx.prepare("UPDATE urls SET change_seq = ?1 WHERE id = ?2")?;
            for id in &changed {
                stamp.execute(params![seq, id])?;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES ('change_seq', ?1)",
            params![seq.to_string()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn read_flags(conn: &Connection) -> Result<BTreeMap<(i64, &'static str), String>, StoreError> {
    let mut out = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT url_id, flag, value FROM url_flags WHERE flag IN (?1, ?2, ?3) ORDER BY url_id",
    )?;
    let rows = stmt.query_map(params![FLAG_SEARCH, FLAG_TRAINING, FLAG_USER_FETCH], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    for row in rows {
        let (id, flag, value) = row?;
        let flag = match flag.as_str() {
            FLAG_SEARCH => FLAG_SEARCH,
            FLAG_TRAINING => FLAG_TRAINING,
            _ => FLAG_USER_FETCH,
        };
        out.insert((id, flag), value.unwrap_or_default());
    }
    Ok(out)
}

/// Das gespeicherte Ergebnis (`None` = noch nicht ausgewertet; unlesbarer Eintrag → Fehler).
pub fn load(conn: &Connection) -> Result<Option<StoredAccess>, StoreError> {
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM crawl_meta WHERE key = ?1",
            params![META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    text.map(|t| {
        serde_json::from_str(&t)
            .map_err(|e| StoreError::InvalidInput(format!("ai_search.access: {e}")))
    })
    .transpose()
}

fn split(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Lesefunktion für M4-D02a: gesperrte Tokens einer URL je Kategorie (leer, wenn nicht ausgewertet oder nicht gesperrt).
/// `host` bleibt leer (steht in `urls.origin`).
pub fn url_blocks(conn: &Connection, url_id: i64) -> Result<UrlBlocks, StoreError> {
    let mut out = UrlBlocks {
        url_id,
        ..UrlBlocks::default()
    };
    let mut stmt = conn
        .prepare("SELECT flag, value FROM url_flags WHERE url_id = ?1 AND flag IN (?2, ?3, ?4)")?;
    let rows = stmt.query_map(
        params![url_id, FLAG_SEARCH, FLAG_TRAINING, FLAG_USER_FETCH],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
    )?;
    for row in rows {
        let (flag, value) = row?;
        let list = split(value.as_deref().unwrap_or(""));
        match flag.as_str() {
            FLAG_SEARCH => out.search = list,
            FLAG_TRAINING => out.training = list,
            _ => out.user_fetch = list,
        }
    }
    Ok(out)
}

/// Lesefunktion für M4-D02a: alle URLs mit mindestens einer Sperre, nach `url_id`.
pub fn all_url_blocks(conn: &Connection) -> Result<BTreeMap<i64, UrlBlocks>, StoreError> {
    let mut out: BTreeMap<i64, UrlBlocks> = BTreeMap::new();
    for ((id, flag), value) in read_flags(conn)? {
        let entry = out.entry(id).or_insert_with(|| UrlBlocks {
            url_id: id,
            ..UrlBlocks::default()
        });
        let list = split(&value);
        match flag {
            FLAG_SEARCH => entry.search = list,
            FLAG_TRAINING => entry.training = list,
            _ => entry.user_fetch = list,
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-121 [M4]
    #[test]
    fn column_sql_follows_the_internal_columns_and_skips_control_tokens() {
        let names: Vec<&str> = INTERNAL_COLUMN_SQL.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, super::super::robots::INTERNAL_COLUMNS);
        assert_eq!(column_sql(Category::ControlToken), None);
        assert_eq!(flag_of(Category::ControlToken), None);
        for (cat, flag) in [
            (Category::Search, FLAG_SEARCH),
            (Category::Training, FLAG_TRAINING),
            (Category::UserFetch, FLAG_USER_FETCH),
        ] {
            assert!(column_sql(cat).unwrap().contains(flag));
            assert_eq!(flag_of(cat), Some(flag));
        }
        assert_eq!(split(" a, ,b,"), ["a", "b"]);
    }
}
