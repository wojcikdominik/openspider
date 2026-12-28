//! Migration und Bereinigung des Schnappschusses nach der Positivliste (CLOUD-011).

use std::path::Path;

use os_model::{CrawlConfig, RenderingConfig, RobotsConfig};
use rusqlite::config::DbConfig;
use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection};

use super::proof::{self, LinkCredentials};
use super::userinfo;
use super::{crawled_with_login, quoted, Ctx, KnownSecret, ShareError};
use crate::error::StoreError;
use crate::meta;
use crate::read_api::MANIFEST_KEYS;
use crate::schema::{self, Migration};

/// Tabellen, die in der Kopie Zeilen haben dürfen. Jede andere ist leer, auch jede künftige. `links` fehlt mit Absicht: Sie
/// macht oft den größten Teil der Datei aus, und evnxt gewinnt die Links aus dem Quelltext.
pub const SHARED_TABLES: &[&str] = &[
    "urls",
    "url_counters",
    "canonicals",
    "sitemaps",
    "sitemap_entries",
    "robots_files",
    "trap_evidence",
    "url_flags",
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

/// Schlüssel aus `crawl_meta`, die `q_manifest` liest, ohne sie unter demselben Namen auszugeben. Alle übrigen kommen aus
/// [`MANIFEST_KEYS`], der einen Liste der Manifest-Schlüssel: Ein neuer Schlüssel geht damit von selbst mit.
const META_HELPERS: &[&str] = &["owner_kind", "created_at", "heartbeat_at", "analysis_auto"];

/// Davon in der Kopie geleert (im Manifest `NULL`).
const META_CLEARED: &[&str] = &["name", "project", "list_source", "heartbeat_at"];

pub(super) fn meta_allowed(key: &str) -> bool {
    MANIFEST_KEYS.contains(&key) || META_HELPERS.contains(&key)
}

pub(super) fn meta_cleared(key: &str) -> bool {
    META_CLEARED.contains(&key)
}

/// Was der Nachweis noch vom Original wissen muss.
pub(super) struct Origin {
    /// Der Crawl lief mit Anmeldung.
    pub(super) with_login: bool,
    /// Werte eigener Request-Header, die Zugangsdaten tragen; ein Fund verweigert das Senden.
    pub(super) header_secrets: Vec<KnownSecret>,
    /// Werte der übrigen eigenen Request-Header, benannt nach dem Header; ein Fund ist ein Hinweis.
    pub(super) plain_headers: Vec<KnownSecret>,
    /// Zugangsdaten in Linkzielen, geprüft vor dem Leeren von `links`.
    pub(super) links: LinkCredentials,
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
pub(super) fn clean(
    conn: &Connection,
    cookies: &Path,
    ctx: &Ctx<'_>,
) -> Result<Origin, ShareError> {
    let config =
        CrawlConfig::from_toml_str(&meta::raw_config(conn)?.ok_or(ShareError::ConfigUnreadable)?)
            .map_err(|_| ShareError::ConfigUnreadable)?;
    let (header_secrets, plain_headers) = own_headers(&config);
    let origin = Origin {
        with_login: crawled_with_login(&config),
        header_secrets,
        plain_headers,
        links: proof::link_credentials(conn, ctx)?,
    };
    collect_cookies(conn, cookies)?;

    // Geleert wird tabellenweise; Fremdschlüssel und Trigger der Datei dürfen dabei nichts mitändern. Ohne beide leert SQLite
    // eine Tabelle samt Indizes am Stück statt Zeile für Zeile (`links` kann über 10 GB haben).
    conn.pragma_update(None, "foreign_keys", false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    let tx = conn.unchecked_transaction()?;
    for table in table_names(&tx)? {
        if !SHARED_TABLES.contains(&table.as_str()) {
            tx.execute(&empty_table_sql(&table), [])?;
        }
    }
    tx.execute(
        &format!("DELETE FROM http_headers WHERE {}", unlisted_header_sql()),
        [],
    )?;
    tx.execute(
        &format!("DELETE FROM url_flags WHERE {UNLISTED_FLAGS_SQL}"),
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
    remove_userinfo(&tx)?;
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

/// Ohne `WHERE`: Nur so nimmt SQLite den schnellen Weg.
fn empty_table_sql(table: &str) -> String {
    format!("DELETE FROM {}", quoted(table))
}

/// Texte, in deren Adressen die Bereinigung Zugangsdaten ersetzt, neben den Antwort-Headern.
pub(super) const REDACTED_COLUMNS: &[(&str, &str)] = &[
    ("robots_files", "body"),
    ("trap_evidence", "pattern"),
    ("trap_evidence", "detail"),
    ("trap_evidence", "examples"),
];

/// Ersetzt Zugangsdaten in den Adressen der Antwort-Header, der robots.txt und der Belege des Fallenwächters. Die Website liefert sie selbst aus, deshalb wird
/// das Senden dafür nicht verweigert.
fn remove_userinfo(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "ohne_zugangsdaten",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |args| {
            let raw = args
                .get_raw(0)
                .as_bytes()
                .map_err(|e| rusqlite::Error::UserFunctionError(e.into()))?;
            let text = String::from_utf8_lossy(raw).into_owned();
            Ok(userinfo::redact(&text, args.get(1)?).unwrap_or(text))
        },
    )?;
    conn.execute(
        "UPDATE http_headers SET value = ohne_zugangsdaten(value, lower(name) = 'location') \
          WHERE instr(value, '@') > 0 OR instr(value, '%') > 0",
        [],
    )?;
    for (table, column) in REDACTED_COLUMNS {
        // `IGNORE`: Fielen dadurch zwei Muster zusammen, bliebe die Zeile stehen und der Nachweis verweigerte.
        conn.execute(
            &format!(
                "UPDATE OR IGNORE {table} SET {column} = ohne_zugangsdaten({column}, 0) \
                  WHERE instr({column}, '@') > 0 OR instr({column}, '%') > 0"
            ),
            [],
        )?;
    }
    Ok(())
}

/// Alle Tabellen der Datei, auch die von SQLite angelegten (`sqlite_stat1` kann Inhalte nennen).
pub(super) fn table_names(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    conn.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// URLs interner Hosts (Regel „Fremde Hosts“): Schema, Host und Port kommen bei mindestens einer internen URL vor. Prüft ein
/// Crawl externe Links, stehen auch Antworten fremder Hosts in der Datei, womöglich von Rechnern im Netz des Nutzers.
pub(super) const INTERNAL_HOST_URLS: &str =
    "(SELECT id FROM urls WHERE origin IN (SELECT origin FROM urls WHERE is_internal = 1))";

/// Zeilen, die Inhalte fremder Hosts tragen und deshalb nicht mitgehen: Tabelle und Bedingung. Canonicals sind dabei die
/// der fremden Seite selbst.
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
    for table in ["page_html", "canonicals"] {
        rows.push((table, format!("url_id NOT IN {INTERNAL_HOST_URLS}")));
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

/// Trifft Zeilen von `url_flags`, die nicht mitgehen. Aus den übrigen zählt `q_trap_evidence` die abgewiesenen Adressen.
pub(super) const UNLISTED_FLAGS_SQL: &str = "flag <> 'trap_evidence'";

/// Trifft Zeilen von `http_headers`, die nicht mitgehen: Anfrage-Header und Namen außerhalb der Liste.
pub(super) fn unlisted_header_sql() -> String {
    let names: Vec<String> = RESPONSE_HEADERS.iter().map(|h| format!("'{h}'")).collect();
    format!(
        "direction <> 'response' OR lower(name) NOT IN ({})",
        names.join(", ")
    )
}

/// Werte der eigenen Request-Header: zuerst die mit Zugangsdaten, bei `Authorization: <Schema> <Token>` auch das Token
/// allein, dann die übrigen.
fn own_headers(config: &CrawlConfig) -> (Vec<KnownSecret>, Vec<KnownSecret>) {
    let (mut secrets, mut plain) = (Vec::new(), Vec::new());
    for header in &config.http.headers {
        let value = header.value.trim();
        let token = value.split_once(' ').and_then(|(scheme, token)| {
            ["bearer", "basic", "token"]
                .contains(&scheme.to_ascii_lowercase().as_str())
                .then(|| token.trim())
        });
        if token.is_none() && !carries_credentials(&header.name, value) {
            plain.push(KnownSecret::new(header.name.as_str(), value));
            continue;
        }
        let label = format!("Request-Header {}", header.name);
        if header.name.trim().eq_ignore_ascii_case("cookie") {
            // Neben dem ganzen Wert jeder einzelne Cookie: Im Quelltext steht meist nur einer.
            for cookie in value.split(';') {
                let single = cookie.split_once('=').map_or(cookie, |(_, v)| v);
                let single = single.trim().trim_matches('"');
                if looks_like_token(single) {
                    secrets.push(KnownSecret::new(label.as_str(), single));
                } else {
                    plain.push(KnownSecret::new(header.name.as_str(), single));
                }
            }
        }
        secrets.push(KnownSecret::new(label.as_str(), value));
        if let Some(token) = token {
            secrets.push(KnownSecret::new(label, token));
        }
    }
    (secrets, plain)
}

/// Ob ein eigener Request-Header nach Namen oder Form Zugangsdaten trägt (CLOUD-011, „Eigene Request-Header“).
fn carries_credentials(name: &str, value: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    // `auth` deckt `Authorization` und `Proxy-Authorization` ab.
    let by_name = name == "cookie"
        || [
            "key",
            "token",
            "secret",
            "auth",
            "pass",
            "session",
            "signature",
        ]
        .iter()
        .any(|part| name.contains(part));
    by_name || looks_like_token(value)
}

/// Mindestens 16 Zeichen mit Buchstaben und Ziffern.
fn looks_like_token(value: &str) -> bool {
    value.chars().count() >= 16
        && value.chars().any(char::is_alphabetic)
        && value.chars().any(|c| c.is_ascii_digit())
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

#[cfg(test)]
mod tests {
    use super::*;

    // Zeile für Zeile dauerte das Leeren einer Linktabelle von über 10 GB viel zu lange.
    // spec: CLOUD-011
    #[test]
    fn links_are_emptied_in_one_go() {
        let mut conn = Connection::open_in_memory().unwrap();
        schema::migrate(&mut conn, 0, schema::MIGRATIONS).unwrap();
        conn.pragma_update(None, "foreign_keys", false).unwrap();
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)
            .unwrap();
        let steps: Vec<String> = conn
            .prepare(&format!("EXPLAIN {}", empty_table_sql("links")))
            .unwrap()
            .query_map([], |r| r.get(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let indexes: usize = conn
            .query_row("SELECT COUNT(*) FROM pragma_index_list('links')", [], |r| {
                r.get(0)
            })
            .unwrap();
        let clears = steps.iter().filter(|s| *s == "Clear").count();
        assert_eq!(clears, indexes + 1, "{steps:?}");
        assert!(!steps.iter().any(|s| s == "Delete"), "{steps:?}");
    }

    // spec: CLOUD-011
    #[test]
    fn own_headers_carry_credentials_by_name_or_by_form() {
        for (name, value) in [
            ("Authorization", "kurz"),
            ("proxy-authorization", "kurz"),
            ("COOKIE", "a=b"),
            ("X-Api-Key", "staging1"),
            ("X-CSRF-Token", "staging1"),
            ("Client-Secret", "staging1"),
            ("X-Auth-User", "staging1"),
            ("X-Password", "staging1"),
            ("X-Session-Id", "staging1"),
            ("X-Hub-Signature", "staging1"),
            ("X-Env", "abcdefghijklmno1"),
        ] {
            assert!(carries_credentials(name, value), "{name}: {value}");
        }
        for (name, value) in [
            ("X-Env", "staging1"),
            ("X-Env", "abcdefghijklmn1"),
            ("X-Env", "abcdefghijklmnopqrstuvwxyz"),
            ("X-Env", "1234567890123456"),
            ("X-Cookie-Banner", "disabled"),
            ("Accept", "text/html"),
        ] {
            assert!(!carries_credentials(name, value), "{name}: {value}");
        }
    }
}
