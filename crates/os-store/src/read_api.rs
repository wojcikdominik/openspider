//! Öffentliche Leseschnittstelle der Crawl-Datei (OUT-233 Manifest, OUT-234 `q_`-Sichten; M2-F02, Etappe E0).
//!
//! Fremde Leser (Skripte, BI-Werkzeuge, die Cloud-Variante) greifen nur über die nur-lesenden Sichten `q_manifest`,
//! `q_config`, `q_urls`, `q_links`, `q_sitemap_urls` und `q_columns` auf eine `.ospider`-Datei zu, nie auf interne
//! Tabellen; ab Schema v7 kommen `q_page_html` und `q_response_headers` hinzu (06 OUT-276, Migration
//! `0007_read_views.sql`, erkennbar am Manifest-Schlüssel `html_stored`), ab Schema v10 `q_robots_files` und `q_sitemaps`
//! (06 OUT-277, Migration `0010_site_file_views.sql`, erkennbar an ihren Zeilen in `q_columns`), ab Schema v11
//! `q_trap_evidence` (01 CRAWL-153, Migration `0011_trap_evidence.sql`, erkennbar am Manifest-Schlüssel
//! `external_urls_checked`). Die Sichten liegen **in der Datei**: Sie sind Teil der Migration `0003_m2.sql` (Entscheidung und Gründe im
//! Kopf dieser Datei), brauchen weder OpenSpider-Code noch eigene Kollationen oder Funktionen und laufen mit
//! Standard-SQLite (`file:<pfad>?mode=ro`, bei schreibgeschütztem Verzeichnis `immutable=1`).
//!
//! **Warum in der Migration und nicht in einer Installationsroutine beim Öffnen?** Eine neu angelegte und eine aus
//! Schema v1/v2 migrierte Datei erhalten so byte-gleiche Sichtdefinitionen (Golden `tests/golden/out-m2-read-api/`); ein
//! Öffnen verändert die Datei nicht (kein DDL, keine Sperre gegen einen laufenden Crawl); die Definition ist mit der
//! Schemaversion eingefroren, spätere Ergänzungen der Version 1 (neue Spalten am Ende, neue Sichten) kommen als neue
//! Migration über ein N-Paket. Was SQLite nicht berechnen kann (SHA-256 der Konfiguration, Programmversionen), pflegt
//! [`crate::meta`] als Schlüssel in `crawl_meta`.
//!
//! Dieses Modul liefert die Lesehilfen für OpenSpider-eigenen Code (Tests, CLI, MCP): Manifest lesen, Version prüfen,
//! Selbstbeschreibung prüfen.

use std::collections::BTreeSet;

use rusqlite::Connection;

use crate::error::StoreError;
use crate::open::CrawlFile;
pub use crate::schema::READ_API_VERSION;

/// Wert von `q_manifest.format`.
pub const FORMAT: &str = "ospider";

pub(crate) mod live;
pub use live::{live_views, IssueHits, LiveView, LIVE_VIEWS};

/// Version des Manifests (`q_manifest.manifest_version`).
pub const MANIFEST_VERSION: u32 = 1;

/// Die Sichten der Version 1 der Leseschnittstelle (`q_page_html` und `q_response_headers` ab Schema v7, 06 OUT-276;
/// `q_robots_files` und `q_sitemaps` ab Schema v10, 06 OUT-277; `q_trap_evidence` ab Schema v11, 01 CRAWL-153).
pub const VIEWS: &[&str] = &[
    "q_manifest",
    "q_config",
    "q_urls",
    "q_links",
    "q_sitemap_urls",
    "q_columns",
    "q_page_html",
    "q_response_headers",
    "q_robots_files",
    "q_sitemaps",
    "q_trap_evidence",
];

/// Sichten mit nicht vertrauenswürdigem Inhalt fremder Websites (gespeicherter Quelltext und Antwort-Header, 06 OUT-276;
/// Inhalt der robots.txt, 06 OUT-277; Muster und Beispieladressen der Belege, 01 CRAWL-153):
/// Sie gehören nicht zum Schema, das der KI-Abfrage angeboten wird (08 AI-100), Abfragen darauf weist der Sandkasten in
/// der Konfiguration der KI-Abfrage ab (AI-102, Positivliste [`AI_QUERY_VIEWS`]), und aus ihnen werden nie Beispielwerte
/// an einen Anbieter gesendet. Bis zu einer Entscheidung (OUT-276, offener Punkt 5) gilt das für beide
/// Sichten aus OUT-276; `q_robots_files` sperrt OUT-277 ausdrücklich, `q_trap_evidence` die Klärung 14 zu S4/S5.
pub const RAW_CONTENT_VIEWS: &[&str] = &[
    "q_page_html",
    "q_response_headers",
    "q_robots_files",
    "q_trap_evidence",
];

/// Die `q_`-Sichten, die die KI-Abfrage sehen darf (Lese-Positivliste `allowed_views` des Sandkastens nach AI-102):
/// alle Sichten außer [`RAW_CONTENT_VIEWS`].
pub const AI_QUERY_VIEWS: &[&str] = &[
    "q_manifest",
    "q_config",
    "q_urls",
    "q_links",
    "q_sitemap_urls",
    "q_columns",
    "q_sitemaps",
];

/// Die einzige Spalte vom Typ `BLOB` der Leseschnittstelle (Typregel, 06 OUT-276 Ergänzung zu OUT-233/OUT-234).
pub const BLOB_COLUMN: (&str, &str) = ("q_page_html", "body");

/// Die feste Liste der Antwort-Header, deren Wert `q_response_headers` als `<redacted>` zeigt (06 OUT-276); `set-cookie`
/// und `set-cookie2` fehlen in der Sicht ganz. Eine Erweiterung ist eine Änderung der Leseschnittstelle.
pub const REDACTED_RESPONSE_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "x-api-key",
    "api-key",
    "x-auth-token",
    "x-access-token",
];

/// Schlüssel des Manifests, Version 1 (OUT-233); jeder ist in `q_manifest` immer vorhanden.
pub const MANIFEST_KEYS: &[&str] = &[
    "format",
    "manifest_version",
    "read_api_version",
    "schema_version",
    "openspider_version",
    "last_writer_version",
    "writer_kind",
    "crawl_id",
    "name",
    "project",
    "mode",
    "start_url",
    "list_source",
    "started_at",
    "ended_at",
    "state",
    "end_reason",
    "completeness",
    "user_agent",
    "config_sha256",
    "urls_total",
    "urls_crawled",
    "analysis_state",
    // Ab Schema v7 (06 OUT-276); in einer nicht migrierten Datei einer älteren Version fehlen sie.
    "html_stored",
    "response_headers_stored",
    "start_url_status_code",
    "start_url_status",
    // Ab Schema v8 (06 OUT-275): Zielschutz über alle Läufe; in einer nicht migrierten Datei einer älteren Version fehlen
    // sie, in einer migrierten sind sie bis zum nächsten Lauf NULL.
    "private_targets",
    "private_targets_exceptions",
    // Ab Schema v9 (01 CRAWL-154): Abweisungszähler und Einschränkungen; NULL während `Running`, in einer migrierten
    // Datei bis zum nächsten Ende oder zur nächsten Pause (Liste: `restrictions::KEYS`).
    "queue_remaining",
    "discarded_depth_limit",
    "discarded_folder_depth",
    "discarded_query_params",
    "discarded_url_length",
    "discarded_redirect_limit",
    "discarded_pattern_cap",
    "discarded_trap_guard",
    "discarded_session_guard",
    "blocked_robots_unreachable",
    "pages_truncated",
    "pages_links_capped",
    "hosts_given_up",
    "blocked_robots",
    "blocked_private_target",
    "trap_patterns",
    "restricted",
    // Ab Schema v11 (01 CRAWL-156/157): Zähler der externen Prüfungen und der Ressourcengrenzen; NULL wie die
    // Abweisungszähler (Liste: `restrictions::SKIP_KEYS`).
    "external_urls_checked",
    "external_urls_skipped",
    "skipped_images",
    "skipped_css",
    "skipped_javascript",
    "skipped_media",
];

/// Eine Zeile der Selbstbeschreibung `q_columns`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDoc {
    /// Name der Sicht.
    pub view: String,
    /// Name der Spalte.
    pub column: String,
    /// Typ: `INTEGER`, `REAL` oder `TEXT`; `BLOB` nur für [`BLOB_COLUMN`].
    pub sql_type: String,
    /// Bedeutung in einem Satz.
    pub description: String,
}

/// Liest `q_manifest` (Schlüssel aufsteigend). Ein unbekannter Wert ist `None`.
pub fn manifest(conn: &Connection) -> Result<Vec<(String, Option<String>)>, StoreError> {
    let mut stmt = conn.prepare("SELECT key, value FROM q_manifest ORDER BY key")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Prüft `format` und `read_api_version` wie ein Leser es tun soll: unbekanntes Format oder unbekannte Hauptversion
/// ergibt eine klare Meldung.
pub fn check(conn: &Connection) -> Result<(), StoreError> {
    let get = |key: &str| -> Result<Option<String>, StoreError> {
        Ok(
            conn.query_row("SELECT value FROM q_manifest WHERE key = ?1", [key], |r| {
                r.get::<_, Option<String>>(0)
            })?,
        )
    };
    match get("format")? {
        Some(f) if f == FORMAT => {}
        other => {
            return Err(StoreError::InvalidInput(format!(
                "keine OpenSpider-Crawl-Datei (format = {})",
                other.as_deref().unwrap_or("NULL")
            )))
        }
    }
    let version = get("read_api_version")?;
    match version.as_deref().and_then(|v| v.parse::<u32>().ok()) {
        Some(v) if v == READ_API_VERSION => Ok(()),
        _ => Err(StoreError::InvalidInput(format!(
            "unbekannte Version der Leseschnittstelle: {}",
            version.as_deref().unwrap_or("NULL")
        ))),
    }
}

/// [`columns`] samt den temporären Sichten ([`LIVE_VIEWS`]), wie sie eine Abfrage im Sandkasten sieht.
pub fn query_columns(conn: &Connection, ai_on: bool) -> Result<Vec<ColumnDoc>, StoreError> {
    let mut all = columns(conn)?;
    all.extend(live::docs(ai_on));
    Ok(all)
}

/// Die Sichten, die „Frag den Crawl“ lesen darf: [`AI_QUERY_VIEWS`] und die temporären.
pub fn ai_query_views() -> impl Iterator<Item = &'static str> {
    let stored = AI_QUERY_VIEWS.iter().copied();
    stored.chain(live_views(true).map(|v| v.name))
}

/// Alle Zeilen von `q_columns` (nach Sicht und Spalte in der Reihenfolge der Sichten).
pub fn columns(conn: &Connection) -> Result<Vec<ColumnDoc>, StoreError> {
    let mut stmt = conn.prepare("SELECT \"view\", \"column\", type, description FROM q_columns")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ColumnDoc {
                view: r.get(0)?,
                column: r.get(1)?,
                sql_type: r.get(2)?,
                description: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Ob `sql_type` für die Spalte nach der Typregel der Leseschnittstelle zulässig ist: `INTEGER`, `REAL`, `TEXT`, dazu
/// `BLOB` genau für [`BLOB_COLUMN`].
pub fn type_allowed(view: &str, column: &str, sql_type: &str) -> bool {
    match sql_type {
        "INTEGER" | "REAL" | "TEXT" => true,
        "BLOB" => (view, column) == BLOB_COLUMN,
        _ => false,
    }
}

/// Dekomprimiert einen `q_page_html.body` nach `compression` (`zstd` oder `none`) mit Obergrenze `max_bytes`: Frames mit und
/// ohne Inhaltsgröße werden im Strom gelesen, mehr als `max_bytes` Byte sind ein Fehler; ein unbekannter Wert wird
/// abgelehnt (06 OUT-276).
pub fn decode_page_body(
    compression: &str,
    body: &[u8],
    max_bytes: u64,
) -> Result<Vec<u8>, StoreError> {
    use std::io::Read;
    let mut out = Vec::new();
    match compression {
        "none" => out.extend_from_slice(body),
        "zstd" => {
            let decoder = zstd::stream::read::Decoder::new(body)
                .map_err(|e| StoreError::InvalidInput(format!("zstd: {e}")))?;
            decoder
                .take(max_bytes.saturating_add(1))
                .read_to_end(&mut out)
                .map_err(|e| StoreError::InvalidInput(format!("zstd: {e}")))?;
        }
        other => {
            return Err(StoreError::InvalidInput(format!(
                "unbekannte Kompression des Quelltexts: {other}"
            )))
        }
    }
    if out.len() as u64 > max_bytes {
        return Err(StoreError::InvalidInput(format!(
            "Quelltext größer als die Obergrenze von {max_bytes} Byte"
        )));
    }
    Ok(out)
}

/// Spalten der Sichten ohne passende Zeile in `q_columns` (oder mit leerer Beschreibung bzw. unbekanntem Typ) sowie
/// Beschreibungen ohne Spalte: `Vec<(Sicht, Spalte, Befund)>`. Leer = die Selbstbeschreibung ist lückenlos.
pub fn describe_gaps(conn: &Connection) -> Result<Vec<(String, String, String)>, StoreError> {
    let docs = columns(conn)?;
    let mut problems = Vec::new();
    let mut real: BTreeSet<(String, String)> = BTreeSet::new();
    for view in VIEWS {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({view})"))?;
        let cols = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        if cols.is_empty() {
            problems.push((
                (*view).to_string(),
                String::new(),
                "Sicht fehlt".to_string(),
            ));
        }
        for c in cols {
            real.insert(((*view).to_string(), c));
        }
    }
    for (view, column) in &real {
        match docs.iter().find(|d| &d.view == view && &d.column == column) {
            None => problems.push((view.clone(), column.clone(), "nicht beschrieben".into())),
            Some(d) => {
                if d.description.trim().is_empty() {
                    problems.push((view.clone(), column.clone(), "Beschreibung leer".into()));
                }
                if !type_allowed(view, column, &d.sql_type) {
                    problems.push((view.clone(), column.clone(), "Typ unbekannt".into()));
                }
            }
        }
    }
    for d in &docs {
        if !real.contains(&(d.view.clone(), d.column.clone())) {
            problems.push((
                d.view.clone(),
                d.column.clone(),
                "Spalte existiert nicht".into(),
            ));
        }
    }
    Ok(problems)
}

impl CrawlFile {
    /// Das Manifest der Datei (`q_manifest`), Schlüssel aufsteigend.
    pub fn manifest(&self) -> Result<Vec<(String, Option<String>)>, StoreError> {
        manifest(self.conn())
    }

    /// Prüft Format und Version der Leseschnittstelle (siehe [`check`]).
    pub fn check_read_api(&self) -> Result<(), StoreError> {
        check(self.conn())
    }
}
