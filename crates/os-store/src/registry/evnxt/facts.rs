//! Was der Versand an evnxt über eine Crawl-Datei wissen muss (CLOUD-010), gelesen ohne Migration und ohne die Datei oder
//! ihre Begleitdateien zu verändern.
use std::collections::HashSet;
use std::path::Path;

use os_model::{CrawlConfig, CrawlId, CrawlMode, EndReason, Timestamp};
use rusqlite::{Connection, OptionalExtension};

use crate::error::StoreError;
use crate::files::{open_raw_metadata, open_raw_readonly};

/// Längste verfolgte Weiterleitungskette der Start-URL.
const MAX_REDIRECTS: usize = 100;

/// Angaben zu einem Crawl für Sendedialog, Zuordnung der Website und Anmeldung.
#[derive(Debug, Clone, PartialEq)]
pub struct UploadFacts {
    /// Kennung.
    pub crawl_id: CrawlId,
    /// Name.
    pub name: String,
    /// Modus.
    pub mode: CrawlMode,
    /// Start-URL.
    pub start_url: Option<String>,
    /// Adresse am Ende der Weiterleitungskette der Start-URL; `None` ohne Weiterleitung oder bei einer Schleife.
    pub final_url: Option<String>,
    /// Beginn.
    pub started_at: Option<Timestamp>,
    /// Ende.
    pub ended_at: Option<Timestamp>,
    /// URLs wie `urls_total` im Manifest.
    pub urls_total: u64,
    /// Davon abgerufen, wie `urls_crawled` im Manifest; nur diese wertet evnxt aus.
    pub urls_crawled: u64,
    /// Endete an einer Grenze, durch „Stopp“ oder meldet Einschränkungen (CRAWL-154).
    pub incomplete: bool,
    /// URLs, für die `sensitive` zutrifft.
    pub sensitive_urls: u64,
    /// Lief mit Anmeldung (Basic, Formular-Login oder Auth-Profil).
    pub with_login: bool,
    /// Größe der Datei samt WAL.
    pub file_bytes: u64,
    /// Gespeicherter Quelltext in Bytes, wie er in der Datei liegt.
    pub source_bytes: u64,
    /// Zeilen in `links`.
    pub links: u64,
}

/// Liest die Angaben; `sensitive` entscheidet je Adresse mit Query (Namensliste OUT-243).
pub fn upload_facts(
    path: &Path,
    sensitive: &dyn Fn(&str) -> bool,
) -> Result<UploadFacts, StoreError> {
    unchanged(path, |conn| read(path, conn, sensitive))
}

/// Liest die eingebettete Konfiguration einer Datei beliebiger Schemaversion, etwa für die Basic-Kennwörter und
/// Anmeldeprofile dieses Crawls (CLOUD-011). Sie kann Geheimnisse enthalten (eigene Request-Header).
pub fn crawl_config(path: &Path) -> Result<CrawlConfig, StoreError> {
    unchanged(path, config)
}

/// Der Text eines Konfigurationsfehlers zitiert die Zeile und kann Geheimnisse enthalten; er wird verworfen.
fn config(conn: &Connection) -> Result<CrawlConfig, StoreError> {
    crate::meta::raw_config(conn)?
        .and_then(|text| CrawlConfig::from_toml_str(&text).ok())
        .ok_or(StoreError::MissingConfig)
}

/// Liest, ohne die Datei oder ihre Begleitdateien zu verändern.
fn unchanged<T>(
    path: &Path,
    read: impl Fn(&Connection) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    let source = open_raw_metadata(path)?;
    let result = read(&source.conn);
    // Ohne Sperren gilt nur ein fehlerfreies Ergebnis, während dessen niemand geschrieben hat (`MetadataConn`).
    if source.is_locked() || (result.is_ok() && source.still_valid(path)) {
        return result;
    }
    drop(source);
    read(&open_raw_readonly(path)?)
}

fn read(
    path: &Path,
    conn: &Connection,
    sensitive: &dyn Fn(&str) -> bool,
) -> Result<UploadFacts, StoreError> {
    let meta = super::super::read_meta(conn)?;
    let restricted: Option<String> = conn
        .query_row(
            "SELECT value FROM crawl_meta WHERE key = 'restricted'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let config = config(conn)?;
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, u64>(0));
    let mut sensitive_urls = 0;
    let mut stmt =
        conn.prepare("SELECT url FROM urls WHERE in_tables = 1 AND instr(url, '?') > 0")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        sensitive_urls += u64::from(sensitive(&row.get::<_, String>(0)?));
    }
    let wal = crate::open::wal_bytes(path);
    let len = std::fs::metadata(path)
        .map_err(|e| StoreError::io(path, e))?
        .len();
    Ok(UploadFacts {
        final_url: match &meta.start_url {
            Some(url) => final_url(conn, url)?,
            None => None,
        },
        crawl_id: meta.crawl_id,
        name: meta.name,
        mode: meta.mode,
        start_url: meta.start_url,
        started_at: meta.started_at,
        ended_at: meta.ended_at,
        urls_total: count("SELECT COUNT(*) FROM urls WHERE in_tables = 1")?,
        urls_crawled: count("SELECT COUNT(*) FROM urls WHERE in_tables = 1 AND state = 'done'")?,
        incomplete: meta.end_reason != Some(EndReason::QueueEmpty)
            || restricted.as_deref() == Some("1"),
        sensitive_urls,
        with_login: crate::share::crawled_with_login(&config),
        file_bytes: len + wal,
        source_bytes: count("SELECT COALESCE(SUM(length(body)), 0) FROM page_html")?,
        links: count("SELECT COUNT(*) FROM links")?,
    })
}

fn final_url(conn: &Connection, start: &str) -> Result<Option<String>, StoreError> {
    let mut stmt =
        conn.prepare("SELECT redirect_url FROM urls WHERE url = ?1 AND redirect_url <> ''")?;
    let mut seen = HashSet::from([start.to_string()]);
    let mut current = start.to_string();
    while let Some(next) = stmt
        .query_row([&current], |r| r.get::<_, String>(0))
        .optional()?
    {
        if !seen.insert(next.clone()) || seen.len() > MAX_REDIRECTS {
            return Ok(None);
        }
        current = next;
    }
    Ok((current != start).then_some(current))
}
