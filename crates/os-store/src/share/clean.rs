//! Migration und Bereinigung des Schnappschusses nach der Positivliste (CLOUD-011).

use std::path::Path;

use os_model::{CrawlConfig, RenderingConfig, RobotsConfig};
use rusqlite::config::DbConfig;
use rusqlite::{params, Connection};

use super::{crawled_with_login, quoted, KnownSecret, ShareError};
use crate::error::StoreError;
use crate::meta;
use crate::schema::{self, Migration};

/// Tabellen, die in der Kopie Zeilen haben dürfen. Jede andere ist leer, auch jede künftige.
pub const SHARED_TABLES: &[&str] = &[
    "urls",
    "url_counters",
    "links",
    "canonicals",
    "sitemaps",
    "sitemap_entries",
    "robots_files",
    "page_html",
    "http_headers",
    "crawl_config",
    "crawl_meta",
];

/// Freitext-Spalten dieser Tabellen, die keine `q_`-Sicht liest: in der Kopie `NULL`. Kennzeichen (Aufzählungswerte),
/// Schlüssel und Zahlen bleiben. `robots_files.body` ist zusätzlich bei eigener robots.txt des Nutzers leer.
pub const CLEARED_COLUMNS: &[(&str, &[&str])] = &[
    (
        "urls",
        &[
            "last_modified_raw",
            "charset",
            "robots_matched_line",
            "robots_txt_url",
            "title_2",
            "meta_desc_2",
            "meta_kw_1",
            "meta_kw_2",
            "h1_2",
            "h2_2",
            "canonical_url",
        ],
    ),
    ("robots_files", &["note"]),
];

/// Spalten von `urls`, die den Abruf beschreiben oder die URL einordnen; sie bleiben auch bei fremden Hosts. Jede Spalte von
/// `urls` steht hier oder in [`CONTENT_COLUMNS`], im Zweifel dort.
pub const FETCH_COLUMNS: &[&str] = &[
    "id",
    "url",
    "address",
    "origin",
    "is_internal",
    "in_tables",
    "state",
    "not_crawled_reason",
    "discovered_via",
    "crawl_depth",
    "folder_depth",
    "url_length",
    "crawl_timestamp",
    "status_code",
    "status",
    "no_response_reason",
    "content_type",
    "content_class",
    "http_version",
    "response_time_ms",
    // Größe der Datei: evnxt bewertet damit Bilder auf eigenen, nicht mitgecrawlten Subdomains.
    "size_bytes",
    "redirect_url",
    "redirect_target_id",
    "redirect_type",
    "robots_blocked",
    "robots_txt_url",
    // Links von eigenen Seiten auf die URL.
    "inlinks",
    "unique_inlinks",
    "self_inlinks",
    "inlinks_all",
    "img_inlinks",
    "change_seq",
];

/// Spalten von `urls`, deren Wert aus der Antwort selbst stammt; bei fremden Hosts leer.
pub const CONTENT_COLUMNS: &[&str] = &[
    "transferred_bytes",
    "total_transferred_bytes",
    "last_modified_raw",
    "last_modified",
    "meta_refresh_delay",
    "hash_md5",
    "charset",
    "robots_matched_line",
    "title_count",
    "title_1",
    "title_1_len",
    "title_1_px",
    "title_1_in_head",
    "title_2",
    "title_2_len",
    "title_2_px",
    "title_2_in_head",
    "meta_desc_count",
    "meta_desc_1",
    "meta_desc_1_len",
    "meta_desc_1_px",
    "meta_desc_1_in_head",
    "meta_desc_2",
    "meta_desc_2_len",
    "meta_desc_2_px",
    "meta_desc_2_in_head",
    "meta_kw_count",
    "meta_kw_1",
    "meta_kw_1_len",
    "meta_kw_2",
    "meta_kw_2_len",
    "h1_count",
    "h1_1",
    "h1_1_len",
    "h1_2",
    "h1_2_len",
    "h2_count",
    "h2_1",
    "h2_1_len",
    "h2_2",
    "h2_2_len",
    "word_count",
    "text_ratio",
    "canonical_count",
    "canonical_url",
    "canonical_target_id",
    "canonical_self",
    "effective_index",
    "effective_follow",
    "has_rel_next",
    "has_rel_prev",
    "hreflang_count",
    // Folgt auch aus Robots-Angaben und Canonical der Seite.
    "indexability",
    "indexability_status",
    "outlinks",
    "unique_outlinks",
    "self_outlinks",
    "external_outlinks",
    "unique_external_outlinks",
];

/// Antwort-Header der Kopie (Kleinbuchstaben): Liste aus TEAM-003, dann die Zusätze aus CLOUD-011.
pub const RESPONSE_HEADERS: &[&str] = &[
    "content-type",
    "content-length",
    "content-encoding",
    "content-language",
    "cache-control",
    "expires",
    "age",
    "date",
    "last-modified",
    "etag",
    "vary",
    "server",
    "location",
    "link",
    "x-robots-tag",
    "retry-after",
    "strict-transport-security",
    "content-security-policy",
    "content-security-policy-report-only",
    "x-content-type-options",
    "x-frame-options",
    "referrer-policy",
    "permissions-policy",
    "cross-origin-opener-policy",
    "cross-origin-embedder-policy",
    "cross-origin-resource-policy",
    "access-control-allow-origin",
    "content-disposition",
    "x-powered-by",
    "alt-svc",
    "refresh",
];

/// Schlüssel aus `crawl_meta`, die `q_manifest` liest; dazu kommen [`crate::restrictions::KEYS`].
const META_KEYS: &[&str] = &[
    "schema_version",
    "openspider_version",
    "last_writer_version",
    "owner_kind",
    "crawl_id",
    "name",
    "project",
    "mode",
    "start_url",
    "list_source",
    "created_at",
    "started_at",
    "ended_at",
    "heartbeat_at",
    "state",
    "end_reason",
    "user_agent",
    "config_sha256",
    "analysis_state",
    "analysis_auto",
    "html_stored",
    "response_headers_stored",
    meta::PRIVATE_TARGETS_KEY,
    meta::PRIVATE_TARGETS_EXCEPTIONS_KEY,
];

/// Davon in der Kopie geleert (im Manifest `NULL`).
const META_CLEARED: &[&str] = &["name", "project", "list_source", "heartbeat_at"];

pub(super) fn meta_allowed(key: &str) -> bool {
    META_KEYS.contains(&key) || crate::restrictions::KEYS.contains(&key)
}

pub(super) fn meta_cleared(key: &str) -> bool {
    META_CLEARED.contains(&key)
}

/// Was der Nachweis noch vom Original wissen muss.
pub(super) struct Origin {
    /// Der Crawl lief mit Anmeldung.
    pub(super) with_login: bool,
    /// Werte der eigenen Request-Header.
    pub(super) header_secrets: Vec<KnownSecret>,
}

/// Konfiguration der Kopie: Übernommen wird nur, was CLOUD-011 nennt; alles andere steht auf dem Standardwert.
pub fn shareable_config(source: &CrawlConfig) -> CrawlConfig {
    CrawlConfig {
        schema_version: source.schema_version,
        generator: source.generator.clone(),
        mode: source.mode,
        scope: source.scope.clone(),
        spider: source.spider.clone(),
        limits: source.limits.clone(),
        speed: source.speed.clone(),
        user_agent: source.user_agent.clone(),
        robots: RobotsConfig {
            custom_files: Default::default(),
            ..source.robots.clone()
        },
        extraction: source.extraction.clone(),
        rendering: RenderingConfig {
            mode: source.rendering.mode,
            viewport: source.rendering.viewport.clone(),
            ..RenderingConfig::default()
        },
        ..CrawlConfig::default()
    }
}

/// Bringt den Schnappschuss auf das neueste Schema; die Metadaten stehen danach wie beim Öffnen einer älteren Datei
/// (`CrawlFile::open`, OUT-184).
pub(super) fn migrate(
    conn: &mut Connection,
    found: u32,
    migrations: &[Migration],
) -> Result<(), ShareError> {
    let version = schema::migrate(conn, found, migrations)?;
    meta::put_if_changed(conn, "schema_version", &version.to_string())?;
    if let Some(osconfig) = meta::raw_config(conn)? {
        meta::stamp_config(conn, &osconfig)?;
    }
    Ok(())
}

/// Bereinigt den Schnappschuss und legt die Cookie-Werte, nach denen der Nachweis sucht, in `cookies` ab.
pub(super) fn clean(conn: &Connection, cookies: &Path) -> Result<Origin, ShareError> {
    let config =
        CrawlConfig::from_toml_str(&meta::raw_config(conn)?.ok_or(ShareError::ConfigUnreadable)?)
            .map_err(|_| ShareError::ConfigUnreadable)?;
    let origin = Origin {
        with_login: crawled_with_login(&config),
        header_secrets: header_secrets(&config),
    };
    collect_cookies(conn, cookies)?;

    // Geleert wird tabellenweise; Fremdschlüssel und Trigger der Datei dürfen dabei nichts mitändern.
    conn.pragma_update(None, "foreign_keys", false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    let tx = conn.unchecked_transaction()?;
    for table in table_names(&tx)? {
        if !SHARED_TABLES.contains(&table.as_str()) {
            tx.execute(&format!("DELETE FROM {}", quoted(&table)), [])?;
        }
    }
    tx.execute(
        &format!("DELETE FROM http_headers WHERE {}", unlisted_header_sql()),
        [],
    )?;
    for (table, foreign) in foreign_rows() {
        tx.execute(&format!("DELETE FROM {table} WHERE {foreign}"), [])?;
    }
    clear_foreign_content(&tx)?;
    for (table, columns) in CLEARED_COLUMNS {
        let set: Vec<String> = columns.iter().map(|c| format!("{c} = NULL")).collect();
        tx.execute(&format!("UPDATE {table} SET {}", set.join(", ")), [])?;
    }
    // `custom`: eigene robots.txt aus der Konfiguration, kein Inhalt der Website.
    tx.execute(
        "UPDATE robots_files SET body = NULL WHERE fetch_status = 'custom'",
        [],
    )?;
    let keys = tx
        .prepare("SELECT key FROM crawl_meta")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for key in keys {
        if !meta_allowed(&key) {
            tx.execute("DELETE FROM crawl_meta WHERE key = ?1", [&key])?;
        } else if meta_cleared(&key) {
            tx.execute("UPDATE crawl_meta SET value = '' WHERE key = ?1", [&key])?;
        }
    }
    let osconfig = shareable_config(&config)
        .to_toml_string()
        .map_err(|_| ShareError::ConfigUnreadable)?;
    tx.execute("UPDATE crawl_config SET osconfig = ?1", params![osconfig])?;
    meta::put_if_changed(&tx, "config_sha256", &meta::sha256_hex(&osconfig))?;
    meta::stamp_writer(&tx)?;
    tx.commit()?;
    Ok(origin)
}

/// Alle Tabellen der Datei, auch die von SQLite angelegten (`sqlite_stat1` kann Inhalte nennen).
pub(super) fn table_names(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    conn.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// URLs interner Hosts (Regel „Fremde Hosts“): Schema, Host und Port kommen bei mindestens einer internen URL vor. Prüft ein
/// Crawl externe Links, stehen auch Antworten fremder Hosts in der Datei, womöglich von Rechnern im Netz des Nutzers.
const INTERNAL_HOST_URLS: &str =
    "(SELECT id FROM urls WHERE origin IN (SELECT origin FROM urls WHERE is_internal = 1))";

/// Zeilen, die Inhalte fremder Hosts tragen und deshalb nicht mitgehen: Tabelle und Bedingung. Links und Canonicals sind dabei
/// die der fremden Seite selbst; Links **auf** fremde Hosts bleiben.
pub(super) fn foreign_rows() -> Vec<(&'static str, String)> {
    let mut rows = vec![
        (
            "robots_files",
            "origin NOT IN (SELECT origin FROM urls WHERE is_internal = 1)".to_string(),
        ),
        // `Content-Length` als reine Zahl bleibt: Daraus bildet `q_urls` die Größe externer Dateien.
        (
            "http_headers",
            format!(
                "url_id NOT IN {INTERNAL_HOST_URLS} AND NOT (lower(name) = 'content-length' \
                 AND value <> '' AND value NOT GLOB '*[^0-9]*')"
            ),
        ),
    ];
    for (table, url) in [
        ("page_html", "url_id"),
        ("canonicals", "url_id"),
        ("links", "source_id"),
    ] {
        rows.push((table, format!("{url} NOT IN {INTERNAL_HOST_URLS}")));
    }
    rows
}

/// Trifft fremde URLs, bei denen noch ein Inhaltsfeld gefüllt ist. 0 zählt nur bei Pflichtfeldern (Zählern) als leer.
pub(super) fn foreign_content_sql(conn: &Connection) -> rusqlite::Result<String> {
    let filled: Vec<String> = empty_content(conn)?
        .into_iter()
        .map(|(column, empty)| format!("{column} IS NOT {empty}"))
        .collect();
    Ok(format!(
        "id NOT IN {INTERNAL_HOST_URLS} AND ({})",
        filled.join(" OR ")
    ))
}

/// Inhaltsfelder von `urls` mit ihrem leeren Wert: `NULL`, bei Pflichtfeldern (nur Zähler) 0.
fn empty_content(conn: &Connection) -> rusqlite::Result<Vec<(&'static str, &'static str)>> {
    let required: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('urls') WHERE \"notnull\" = 1")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(CONTENT_COLUMNS
        .iter()
        .map(|c| {
            let required = required.iter().any(|r| r == c);
            (*c, if required { "0" } else { "NULL" })
        })
        .collect())
}

fn clear_foreign_content(conn: &Connection) -> rusqlite::Result<()> {
    let set: Vec<String> = empty_content(conn)?
        .into_iter()
        .map(|(column, empty)| format!("{column} = {empty}"))
        .collect();
    conn.execute(
        &format!(
            "UPDATE urls SET {} WHERE id NOT IN {INTERNAL_HOST_URLS}",
            set.join(", ")
        ),
        [],
    )?;
    Ok(())
}

/// Trifft Zeilen von `http_headers`, die nicht mitgehen: Anfrage-Header und Namen außerhalb der Liste.
pub(super) fn unlisted_header_sql() -> String {
    let names: Vec<String> = RESPONSE_HEADERS.iter().map(|h| format!("'{h}'")).collect();
    format!(
        "direction <> 'response' OR lower(name) NOT IN ({})",
        names.join(", ")
    )
}

/// Werte der eigenen Request-Header; bei `Authorization: <Schema> <Token>` auch das Token allein.
fn header_secrets(config: &CrawlConfig) -> Vec<KnownSecret> {
    let mut secrets = Vec::new();
    for header in &config.http.headers {
        let label = format!("Request-Header {}", header.name);
        let value = header.value.trim();
        secrets.push(KnownSecret::new(label.as_str(), value));
        if let Some((scheme, token)) = value.split_once(' ') {
            if ["bearer", "basic", "token"].contains(&scheme.to_ascii_lowercase().as_str()) {
                secrets.push(KnownSecret::new(label, token.trim()));
            }
        }
    }
    secrets
}

/// Cookie-Werte ab 16 Zeichen mit Buchstaben und Ziffern, ohne Doppelte, in eine eigene Datei: Der Nachweis läuft erst nach
/// der Bereinigung, und im Speicher wüchse die Liste mit dem Crawl.
fn collect_cookies(conn: &Connection, path: &Path) -> Result<(), ShareError> {
    let target = crate::open::sqlite_path(path);
    let target = target.to_str().ok_or_else(|| {
        ShareError::from(StoreError::InvalidInput(
            "Pfad der Kopie ist kein gültiges UTF-8".into(),
        ))
    })?;
    conn.execute("ATTACH DATABASE ?1 AS found", [target])?;
    conn.execute_batch(
        "PRAGMA found.journal_mode = OFF;
         CREATE TABLE found.cookie_values (value TEXT NOT NULL);
         INSERT INTO found.cookie_values
           SELECT DISTINCT value FROM main.cookies
            WHERE length(value) >= 16 AND value GLOB '*[0-9]*' AND value GLOB '*[A-Za-z]*';
         DETACH DATABASE found;",
    )?;
    Ok(())
}
