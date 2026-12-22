//! Erkennung, ob ein Crawl sendbar ist (CLOUD-018; Zustände aus CLOUD-010).
//!
//! Gelesen werden die gespeicherten Daten, nicht die Schalter: In migrierten Dateien sind `html_stored` und
//! `response_headers_stored` unbekannt. Ältere Dateien haben die `q_`-Sichten noch nicht; die Abfragen hier entsprechen ihnen
//! und laufen auf jedem Schemastand ohne Migration.

use std::fmt;
use std::path::Path;

use os_model::{Clock, CrawlConfig, CrawlMode, CrawlState, Timestamp};
use rusqlite::{Connection, OptionalExtension};

use super::ShareError;
use crate::error::StoreError;
use crate::owner::active_owner_at;
use crate::resume::effective_state_at;
use crate::schema;

/// Warum ein Crawl nicht gesendet werden kann.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSendable {
    /// Listen-Crawl: keine Start-URL, also keiner Website zuzuordnen.
    ListMode,
    /// Spider-Crawl ohne gespeicherte Start-URL.
    NoStartUrl,
    /// Nicht abgeschlossen: `Running`, `Paused`, `Incomplete` oder `Failed`.
    State(CrawlState),
    /// Abgeschlossen, aber ein Prozess führt die Datei gerade (z. B. ein KI-Lauf); später erneut versuchen.
    Occupied,
    /// Der Quelltext wurde beim Crawlen nicht gespeichert (Angebot: als Cloud-Crawl neu starten).
    SourceNotStored,
    /// „HTML speichern“ war an, der Crawl hat aber keine HTML-Seite gefunden.
    NoHtmlPages,
    /// Quelltext ist da, aber kein Antwort-Header: Ein `noindex` im Header bliebe unbemerkt.
    HeadersNotStored,
}

impl fmt::Display for NotSendable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotSendable::ListMode => f.write_str("Listen-Crawl"),
            NotSendable::NoStartUrl => f.write_str("keine Start-URL"),
            NotSendable::State(s) => write!(f, "nicht abgeschlossen ({})", s.as_str()),
            NotSendable::Occupied => f.write_str("Crawl-Datei ist belegt"),
            NotSendable::SourceNotStored => f.write_str("kein Quelltext gespeichert"),
            NotSendable::NoHtmlPages => f.write_str("keine HTML-Seite gefunden"),
            NotSendable::HeadersNotStored => f.write_str("keine Antwort-Header gespeichert"),
        }
    }
}

/// Ergebnis der Erkennung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assessment {
    /// Sendbar.
    Sendable,
    /// Nicht sendbar.
    NotSendable(NotSendable),
}

/// Prüft eine Crawl-Datei beliebiger Schemaversion, ohne sie zu verändern oder zu migrieren.
pub fn assess(path: &Path, clock: &dyn Clock) -> Result<Assessment, ShareError> {
    assess_source(path, clock, schema::latest_version(schema::MIGRATIONS))
}

pub(super) fn assess_source(
    path: &Path,
    clock: &dyn Clock,
    supported: u32,
) -> Result<Assessment, ShareError> {
    let source = crate::files::open_raw_metadata(path)?;
    let result = assess_conn(&source.conn, clock.now(), supported);
    // Ohne Sperren gilt nur ein fehlerfreies Ergebnis, während dessen niemand geschrieben hat (`MetadataConn`).
    if source.is_locked() || (result.is_ok() && source.still_valid(path)) {
        return located(result, path);
    }
    drop(source);
    let conn = crate::files::open_raw_readonly(path)?;
    located(assess_conn(&conn, clock.now(), supported), path)
}

/// Ergänzt den Pfad in Fehlern, die aus einer reinen Verbindung stammen.
fn located(result: Result<Assessment, ShareError>, path: &Path) -> Result<Assessment, ShareError> {
    result.map_err(|e| match e {
        ShareError::Store(StoreError::Sqlite(e)) => crate::files::classify_open(path, e).into(),
        ShareError::Store(StoreError::NewerVersion {
            found,
            supported,
            generator,
            ..
        }) => ShareError::Store(StoreError::NewerVersion {
            path: path.to_path_buf(),
            found,
            supported,
            generator,
        }),
        other => other,
    })
}

pub(super) fn require_sendable(assessment: Assessment) -> Result<(), ShareError> {
    match assessment {
        Assessment::Sendable => Ok(()),
        Assessment::NotSendable(NotSendable::Occupied) => Err(ShareError::Busy),
        Assessment::NotSendable(reason) => Err(ShareError::NotSendable(reason)),
    }
}

fn meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.prepare_cached("SELECT value FROM crawl_meta WHERE key = ?1 AND value <> ''")?
        .query_row([key], |r| r.get(0))
        .optional()
}

fn enum_meta<T: std::str::FromStr>(conn: &Connection, key: &str) -> Result<T, ShareError> {
    let value =
        meta(conn, key)?.ok_or_else(|| ShareError::from(StoreError::MissingMeta(key.into())))?;
    value.parse().map_err(|_| {
        StoreError::InvalidMeta {
            key: key.into(),
            value,
        }
        .into()
    })
}

pub(super) fn assess_conn(
    conn: &Connection,
    now: Timestamp,
    supported: u32,
) -> Result<Assessment, ShareError> {
    let found = schema::user_version(conn)?;
    if found > supported {
        return Err(ShareError::Store(StoreError::NewerVersion {
            path: Default::default(),
            found,
            supported,
            generator: meta(conn, "generator")?.unwrap_or_default(),
        }));
    }
    let no = |reason| Ok(Assessment::NotSendable(reason));
    if enum_meta::<CrawlMode>(conn, "mode")? == CrawlMode::List {
        return no(NotSendable::ListMode);
    }
    let time = |key: &str| -> rusqlite::Result<Option<Timestamp>> {
        Ok(meta(conn, key)?.and_then(|v| Timestamp::from_db(&v).ok()))
    };
    let heartbeat = time("heartbeat_at")?;
    let reference = match heartbeat {
        Some(t) => Some(t),
        None => match time("started_at")? {
            Some(t) => Some(t),
            None => time("created_at")?,
        },
    };
    let state = effective_state_at(enum_meta(conn, "state")?, reference, now);
    if state != CrawlState::Completed {
        return no(NotSendable::State(state));
    }
    if meta(conn, "start_url")?.is_none() {
        return no(NotSendable::NoStartUrl);
    }
    let exists = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, bool>(0));
    // Wie `q_page_html`, ohne fremde Hosts: Deren Quelltext geht nicht mit (CLOUD-011).
    if !exists(
        "SELECT EXISTS(SELECT 1 FROM page_html p JOIN urls u ON u.id = p.url_id WHERE u.in_tables = 1 \
          AND u.origin IN (SELECT origin FROM urls WHERE is_internal = 1))",
    )? {
        return no(if meta(conn, "html_stored")?.as_deref() == Some("1") {
            NotSendable::NoHtmlPages
        } else {
            NotSendable::SourceNotStored
        });
    }
    // Wie `q_response_headers`, ohne fremde Hosts.
    if !exists(
        "SELECT EXISTS(SELECT 1 FROM http_headers h JOIN urls u ON u.id = h.url_id \
          WHERE h.direction = 'response' AND u.in_tables = 1 \
            AND u.origin IN (SELECT origin FROM urls WHERE is_internal = 1) AND lower(h.name) NOT IN ('set-cookie', 'set-cookie2'))",
    )? {
        return no(NotSendable::HeadersNotStored);
    }
    if active_owner_at(meta(conn, "owner_pid")?.as_deref(), heartbeat, now) {
        return no(NotSendable::Occupied);
    }
    Ok(Assessment::Sendable)
}

/// Ob der Crawl mit Anmeldung lief: Basic, Formular-Login oder Auth-Profil in der Konfiguration (CLOUD-010).
pub fn crawled_with_login(config: &CrawlConfig) -> bool {
    let auth = &config.auth;
    !(auth.basic.is_empty() && auth.form.is_empty() && auth.profile_refs.is_empty())
}
