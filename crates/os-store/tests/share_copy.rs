//! Bereinigte Kopie für den Versand an evnxt (12 CLOUD-011, Inhaltskennung CLOUD-014, Erkennung CLOUD-018) auf Ebene der
//! Crawl-Datei. Übertragung und Oberfläche prüfen die Pakete EV-03 bis EV-06.

mod store_common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use os_model::config::BasicAuth;
use os_model::{CancelToken, CrawlConfig, CrawlState, FormLogin, HeaderEntry, SystemClock};
use os_store::share::{
    assess, build_copy, build_copy_with, Assessment, CopyRequest, Finding, FindingKind,
    KnownSecret, NotSendable, Phase, PreparedCopy, ShareError, ShareProgress, CLEARED_COLUMNS,
    CONTENT_COLUMNS, FETCH_COLUMNS, RESPONSE_HEADERS, SHARED_TABLES,
};
use os_store::{CrawlFile, Migration, OpenMode, StorageProfile, StoreError, MIGRATIONS};
use rusqlite::types::Value;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use store_common::{copy_fixture, init};

/// Tabellen, die bewusst nicht mitgehen. **Eine neue Tabelle im Schema gehört hierher oder, nach Ergänzung der Tabelle in
/// CLOUD-011, auf die Positivliste.**
const NOT_SHARED: &[&str] = &[
    "a11y_nodes",
    "a11y_rules",
    "ai_answers",
    "ai_batches",
    "ai_cache",
    "ai_embeddings",
    "ai_link_suggestions",
    "ai_prompt_results",
    "ai_queries",
    "ai_questions",
    "ai_redirect_map",
    "ai_requests",
    "ai_runs",
    "ai_suggestions",
    "analysis_steps",
    "api_budget",
    "api_errors",
    "api_status",
    "api_urls",
    "api_values",
    "cookies",
    "crawl_counters",
    "crawl_events",
    "custom_extraction_values",
    "custom_js_values",
    "custom_search_hits",
    // M4-R0a, Schema 12 (CLOUD-011, Nachtrag 22.12.2026): Daten bezahlter Dienste, Social-Angaben, semantische Ergebnisse.
    "dfs_backlinks",
    "dfs_cache",
    "dfs_cost_log",
    "dfs_llm",
    "dfs_ranked_keywords",
    "dfs_serp_results",
    "dfs_tasks",
    "directives",
    "discovery_edges",
    "ext_keys",
    "ext_texts",
    "forms",
    "hreflang",
    "image_instances",
    // EV-07 (CLOUD-011, Nachtrag 28.12.2026): zu groß; evnxt gewinnt die Links aus dem Quelltext.
    "links",
    "list_input",
    "minhash",
    "near_duplicates",
    "page_ai_inputs",
    "pagination",
    "queue",
    "refresh",
    "render_blocked",
    "render_console",
    "render_network",
    "render_pages",
    "screenshots",
    "sd_issues",
    "sd_items",
    "semantic_pairs",
    "semantic_results",
    "semantic_runs",
    "serp_edits",
    "sitemap_entry_ext",
    "social_images",
    "social_tags",
    "spelling_findings",
    "url_ext_data",
    "url_segments",
    "view_cache",
];

/// Spalten der Positivlisten-Tabellen, die in der Kopie ihren Wert behalten: von einer `q_`-Sicht gelesen, Schlüssel,
/// Kennzeichen oder Zahl. Freitext, den keine Sicht liest, gehört nach [`CLEARED_COLUMNS`] (Regel aus CLOUD-011).
const KEPT_COLUMNS: &[(&str, &str)] = &[
    (
        "urls",
        // Texte, die eine Sicht liest; dann Schlüssel und Kennzeichen; dann Zahlen.
        "url address content_type content_class status http_version crawl_timestamp last_modified redirect_url \
         redirect_type hash_md5 title_1 meta_desc_1 h1_1 h2_1 indexability indexability_status state \
         id origin discovered_via not_crawled_reason no_response_reason redirect_target_id canonical_target_id \
         is_internal in_tables crawl_depth folder_depth url_length status_code size_bytes transferred_bytes \
         total_transferred_bytes response_time_ms meta_refresh_delay robots_blocked title_count title_1_len title_1_px \
         title_1_in_head title_2_len title_2_px title_2_in_head meta_desc_count meta_desc_1_len meta_desc_1_px \
         meta_desc_1_in_head meta_desc_2_len meta_desc_2_px meta_desc_2_in_head meta_kw_count meta_kw_1_len \
         meta_kw_2_len h1_count h1_1_len h1_2_len h2_count h2_1_len h2_2_len word_count text_ratio canonical_count \
         canonical_self effective_index effective_follow has_rel_next has_rel_prev hreflang_count inlinks \
         unique_inlinks self_inlinks inlinks_all outlinks unique_outlinks self_outlinks external_outlinks \
         unique_external_outlinks img_inlinks change_seq",
    ),
    (
        "url_counters",
        "url_id inlinks unique_inlinks self_inlinks inlinks_all img_inlinks outlinks unique_outlinks self_outlinks \
         external_outlinks unique_external_outlinks html_2xx_sources image_link_inlinks change_seq",
    ),
    ("canonicals", "url_id source position raw resolved target_id in_head"),
    (
        "sitemaps",
        "id url url_id parent_id kind entries invalid_entries size_bytes status_code depth found_via error final_url",
    ),
    (
        "sitemap_entries",
        "sitemap_id url_id loc_raw lastmod changefreq priority images videos news",
    ),
    (
        "robots_files",
        "origin robots_url fetch_status status_code attempts body fetched_at",
    ),
    (
        "trap_evidence",
        "id signal pattern admitted detail examples first_seen_at",
    ),
    ("url_flags", "url_id flag value"),
    ("page_html", "url_id encoding body compression body_bytes truncated"),
    ("http_headers", "url_id direction position name value"),
    ("crawl_config", "id osconfig updated_at"),
    ("crawl_meta", "key value"),
];

// ---------------------------------------------------------------------------------------------------------------
// Hilfen

/// Legt einen abgeschlossenen Crawl mit einer HTML-Seite, einer Weiterleitung und Antwort-Headern an.
fn crawl(dir: &Path, name: &str, config: CrawlConfig) -> PathBuf {
    let path = dir.join(name);
    let mut init = init(42);
    init.config = config;
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    file.conn()
        .execute_batch(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                               content_class, content_type, status_code, status, title_1, redirect_url)
             VALUES (1, 'https://site.test/', 'https://site.test/', 'https://site.test', 1, 'done', 'start', 0, 18,
                     'HTML', 'text/html', 200, 'OK', 'Titel', NULL),
                    (2, 'https://site.test/alt', 'https://site.test/alt', 'https://site.test', 1, 'done', 'link', 0, 21,
                     'Unknown', NULL, 301, 'Moved', NULL, 'https://site.test/');
             INSERT INTO links (id, source_id, target_id, target_raw, link_type, position, anchor, follow)
             VALUES (1, 1, 2, '/alt', 'Hyperlink', 0, 'Alt', 1), (2, 1, 1, '/', 'Hyperlink', 1, 'Start', 1);
             INSERT INTO canonicals VALUES (1, 'html', 0, '/', 'https://site.test/', 1, 1);
             INSERT INTO sitemaps (id, url, kind, depth, found_via) VALUES (1, 'https://site.test/sitemap.xml', 'urlset', 0, 'robots');
             INSERT INTO sitemap_entries (sitemap_id, url_id, loc_raw) VALUES (1, 1, 'https://site.test/');
             INSERT INTO robots_files (origin, robots_url, fetch_status, status_code, attempts, body, note, fetched_at)
             VALUES ('https://site.test', 'https://site.test/robots.txt', 'ok', 200, 1,
                                              'User-agent: *', 'interne Notiz', '2026-10-13T07:35:00.000Z');
             INSERT INTO http_headers VALUES (1, 'response', 0, 'Content-Type', 'text/html');",
        )
        .unwrap();
    set_html(file.conn(), b"<html><body>Hallo Welt</body></html>");
    for (k, v) in [
        ("state", "Completed"),
        ("end_reason", "queue_empty"),
        ("started_at", "2026-10-13T07:35:00.000Z"),
        ("ended_at", "2026-10-13T07:36:00.000Z"),
        ("heartbeat_at", "2026-10-13T07:36:00.000Z"),
        ("owner_kind", "app"),
    ] {
        file.set_meta(k, v).unwrap();
    }
    path
}

fn stored() -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.extraction.store_html = true;
    c.extraction.http_headers = true;
    c
}

fn set_html(conn: &Connection, html: &[u8]) {
    conn.execute(
        "INSERT OR REPLACE INTO page_html (url_id, encoding, body, compression, body_bytes, truncated) \
         VALUES (1, 'UTF-8', ?1, 'zstd', ?2, 0)",
        params![zstd::bulk::compress(html, 3).unwrap(), html.len()],
    )
    .unwrap();
}

fn edit(path: &Path, sql: &str) {
    Connection::open(path).unwrap().execute_batch(sql).unwrap();
}

fn build_with(
    source: &Path,
    dest: &Path,
    secrets: &[KnownSecret],
    migrations: &[Migration],
) -> Result<PreparedCopy, ShareError> {
    build_copy_with(
        &CopyRequest {
            source,
            dest,
            secrets,
            cancel: &CancelToken::new(),
            clock: &SystemClock,
            progress: &|_| {},
        },
        migrations,
    )
}

fn build(source: &Path, secrets: &[KnownSecret]) -> Result<PreparedCopy, ShareError> {
    let out = tempfile::tempdir().unwrap();
    let result = build_with(source, &out.path().join("kopie"), secrets, MIGRATIONS);
    if result.is_err() {
        assert_eq!(names(out.path()), [""; 0], "Zwischendateien nach Fehler");
    }
    result
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

/// Gebaute Kopie, entpackt zum Lesen.
struct Built {
    copy: PreparedCopy,
    file: PathBuf,
    dir: tempfile::TempDir,
}

impl Built {
    fn conn(&self) -> Connection {
        Connection::open(&self.file).unwrap()
    }
}

fn built_with(source: &Path, migrations: &[Migration]) -> Built {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("kopie.ospider.zst");
    let copy = build_with(source, &dest, &[], migrations).unwrap();
    assert_eq!(names(dir.path()), ["kopie.ospider.zst"]);
    let packed = std::fs::read(&dest).unwrap();
    let plain = zstd::stream::decode_all(&packed[..]).unwrap();
    assert_eq!(copy.path, dest);
    assert_eq!(copy.size_bytes, packed.len() as u64);
    assert_eq!(copy.sha256, hex::encode(Sha256::digest(&packed)));
    assert_eq!(copy.unpacked_bytes, plain.len() as u64);
    let file = dir.path().join("entpackt.ospider");
    std::fs::write(&file, plain).unwrap();
    Built { copy, file, dir }
}

fn built(source: &Path) -> Built {
    built_with(source, MIGRATIONS)
}

fn all_rows(conn: &Connection, from: &str) -> Vec<Vec<Value>> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM {from}")).unwrap();
    let n = stmt.column_count();
    let mut rows: Vec<Vec<Value>> = stmt
        .query_map([], |r| (0..n).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    rows.sort_by_key(|r| format!("{r:?}"));
    rows
}

fn strings(conn: &Connection, sql: &str) -> Vec<String> {
    conn.prepare(sql)
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn tables(conn: &Connection) -> Vec<String> {
    strings(conn, "SELECT name FROM sqlite_schema WHERE type = 'table'")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn refused(result: Result<PreparedCopy, ShareError>) -> Vec<Finding> {
    match result {
        Err(ShareError::Refused(f)) => f,
        other => panic!("Refused erwartet: {other:?}"),
    }
}

fn places(findings: &[Finding]) -> Vec<(&str, &str, u64)> {
    findings
        .iter()
        .map(|f| (f.table.as_str(), f.column.as_str(), f.count))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Positivliste

// spec: CLOUD-011
#[test]
fn every_table_of_the_schema_is_classified() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let present = tables(&Connection::open(path).unwrap());
    for table in &present {
        let table = table.as_str();
        assert!(
            SHARED_TABLES.contains(&table) != NOT_SHARED.contains(&table),
            "Tabelle {table} ist für CLOUD-011 nicht eingestuft"
        );
    }
    for table in SHARED_TABLES {
        assert!(present.iter().any(|t| t == table), "{table} fehlt");
    }
}

// spec: CLOUD-011
#[test]
fn every_column_of_the_shared_tables_is_classified() {
    let dir = tempfile::tempdir().unwrap();
    let conn = Connection::open(crawl(dir.path(), "a.ospider", stored())).unwrap();
    assert_eq!(KEPT_COLUMNS.len(), SHARED_TABLES.len());
    for (table, kept) in KEPT_COLUMNS {
        let cleared = CLEARED_COLUMNS
            .iter()
            .find(|(t, _)| t == table)
            .map_or(&[][..], |(_, c)| *c);
        let columns = strings(
            &conn,
            &format!("SELECT name FROM pragma_table_info('{table}')"),
        );
        assert!(!columns.is_empty(), "{table}");
        for column in columns {
            assert!(
                kept.split_whitespace().any(|c| c == column) != cleared.contains(&column.as_str()),
                "Spalte {table}.{column} ist für CLOUD-011 nicht eingestuft"
            );
        }
    }
}

/// Füllt jede Tabelle mit einer Zeile, in der jede Text- und Blob-Spalte ihre eigene Markierung trägt. Liefert die
/// Markierungen je Tabelle.
fn mark_every_table(conn: &Connection) -> BTreeMap<String, Vec<String>> {
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    let mut marks = BTreeMap::new();
    for table in tables(conn) {
        if ["crawl_meta", "crawl_config", "http_headers"].contains(&table.as_str()) {
            continue;
        }
        let columns: Vec<(String, String)> = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap()
            .query_map([], |r| Ok((r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut own = Vec::new();
        let values: Vec<Value> = columns
            .iter()
            .map(|(column, ty)| {
                let mark = format!("mk-{table}-{column}-km");
                match (table.as_str(), column.as_str(), ty.as_str()) {
                    ("page_html", "compression", _) => Value::Null,
                    ("page_html", "body_bytes", _) => Value::Integer(mark_len("body")),
                    // Sonst wäre es die robots.txt eines fremden Hosts.
                    ("url_flags", "flag", _) => Value::Text("trap_evidence".into()),
                    ("robots_files", "origin", _) => Value::Text("mk-urls-origin-km".into()),
                    (_, _, "TEXT") => {
                        own.push(mark.clone());
                        Value::Text(mark)
                    }
                    (_, _, "BLOB") => {
                        own.push(mark.clone());
                        Value::Blob(mark.into_bytes())
                    }
                    // Eigene Kennung neben den vorhandenen Zeilen; Schalter bleiben 1.
                    (_, "id", _) => Value::Integer(77),
                    _ => Value::Integer(1),
                }
            })
            .collect();
        let marks_sql = vec!["?"; values.len()].join(",");
        conn.execute(
            &format!("INSERT OR REPLACE INTO {table} VALUES ({marks_sql})"),
            rusqlite::params_from_iter(values),
        )
        .unwrap_or_else(|e| panic!("{table}: {e}"));
        marks.insert(table, own);
    }
    marks
}

fn mark_len(column: &str) -> i64 {
    format!("mk-page_html-{column}-km").len() as i64
}

/// Eine Konfiguration, in der jedes Textfeld (auch in Listen, Zuordnungen und nicht gesetzten Feldern) seine Markierung
/// `cf-<pfad>-fc` trägt; aus dem Schema gebildet, damit künftige Felder von selbst dazukommen.
fn marked_config() -> (CrawlConfig, Vec<String>) {
    use serde_json::{Map, Value as J};
    fn fill(
        node: &J,
        root: &J,
        path: &str,
        out: &mut Vec<String>,
        default: Option<&J>,
    ) -> Option<J> {
        let node = match node.get("$ref").and_then(J::as_str) {
            Some(r) => root.pointer(r.trim_start_matches('#'))?,
            None => node,
        };
        // Aufzählungen tragen keinen Freitext: Standardwert, in Listeneinträgen der erste Wert.
        if let Some(values) = node.get("enum").or_else(|| node.get("oneOf")) {
            let first = values.get(0)?;
            return default
                .or_else(|| first.get("const").or_else(|| first.pointer("/enum/0")))
                .or(Some(first))
                .cloned();
        }
        if node.get("const").is_some() {
            return node.get("const").cloned();
        }
        if let Some(any) = node.get("anyOf").and_then(J::as_array) {
            let inner = any
                .iter()
                .find(|n| n.get("type") != Some(&J::from("null")))?;
            return fill(inner, root, path, out, default);
        }
        let ty = match node.get("type")? {
            J::Array(types) => types.iter().find(|t| *t != "null")?.as_str()?,
            t => t.as_str()?,
        };
        match ty {
            "string" => {
                let mark = format!("cf-{path}-fc");
                out.push(mark.clone());
                Some(J::from(mark))
            }
            // Feste Länge: Zahlenpaare ohne Text.
            "array" if node.get("minItems").is_some() => default.cloned(),
            "array" => {
                let item = fill(node.get("items")?, root, &format!("{path}.0"), out, None);
                Some(item.map_or(J::Array(vec![]), |i| J::Array(vec![i])))
            }
            "object" => {
                let mut map = Map::new();
                if let Some(props) = node.get("properties").and_then(J::as_object) {
                    for (key, prop) in props {
                        let path = if path.is_empty() {
                            key.clone()
                        } else {
                            format!("{path}.{key}")
                        };
                        let default = default.and_then(|d| d.get(key));
                        if let Some(v) = fill(prop, root, &path, out, default) {
                            map.insert(key.clone(), v);
                        }
                    }
                } else if let Some(value) =
                    node.get("additionalProperties").filter(|v| v.is_object())
                {
                    let key = format!("cf-{path}.key-fc");
                    if let Some(v) = fill(value, root, &format!("{path}.value"), out, None) {
                        out.push(key.clone());
                        map.insert(key, v);
                    }
                }
                Some(J::Object(map))
            }
            // Zahl oder Schalter; Pflichtfelder in Listeneinträgen haben keinen Standardwert.
            "boolean" => Some(default.cloned().unwrap_or(J::Bool(true))),
            _ => Some(default.cloned().unwrap_or(J::from(1))),
        }
    }
    let mut marks = Vec::new();
    let schema = os_model::config::json_schema();
    let default = serde_json::to_value(stored()).unwrap();
    let value = fill(schema, schema, "", &mut marks, Some(&default)).unwrap();
    let config: CrawlConfig = serde_json::from_value(value).unwrap();
    (config, marks)
}

// spec: CLOUD-011
#[test]
fn only_marks_of_the_positive_list_reach_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let (config, config_marks) = marked_config();
    assert!(config_marks.len() > 60, "{}", config_marks.len());
    let marks = {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let marks = mark_every_table(file.conn());
        file.set_config(&config).unwrap();
        for key in [
            "name",
            "project",
            "list_source",
            "generator",
            "owner_pid",
            "paused_at",
            "unbekannt",
        ] {
            file.set_meta(key, &format!("mk-meta-{key}-km")).unwrap();
        }
        let conn = file.conn();
        conn.execute_batch(
            "DELETE FROM http_headers;
             INSERT INTO http_headers VALUES
               (1, 'request', 0, 'Content-Type', 'mk-request-km'),
               (1, 'response', 0, 'Set-Cookie', 'mk-setcookie-km'),
               (1, 'response', 1, 'X-Internal-Token', 'mk-token-km'),
               (1, 'response', 2, 'Content-Security-Policy', 'mk-csp-km'),
               (1, 'response', 3, 'refresh', 'mk-refresh-km');
             ANALYZE;",
        )
        .unwrap();
        marks
    };
    let result = built(&path);
    let bytes = std::fs::read(&result.file).unwrap();
    let conn = result.conn();

    let cleared: Vec<String> = CLEARED_COLUMNS
        .iter()
        .flat_map(|(t, columns)| columns.iter().map(move |c| format!("mk-{t}-{c}-km")))
        .collect();
    for (table, marks) in &marks {
        let shared = SHARED_TABLES.contains(&table.as_str());
        for mark in marks {
            let expected = shared && !cleared.contains(mark);
            assert_eq!(contains(&bytes, mark.as_bytes()), expected, "{mark}");
        }
    }
    for mark in &config_marks {
        let expected = [
            "cf-generator-",
            "cf-scope.",
            "cf-limits.",
            "cf-user_agent.",
            "cf-rendering.viewport.",
        ]
        .iter()
        .any(|p| mark.starts_with(p));
        assert_eq!(contains(&bytes, mark.as_bytes()), expected, "{mark}");
    }
    assert!(!contains(&bytes, b"mk-meta-"));
    assert!(!contains(&bytes, b"mk-request-km"));
    assert!(!contains(&bytes, b"mk-setcookie-km"));
    assert!(!contains(&bytes, b"mk-token-km"));
    assert_eq!(
        strings(
            &conn,
            "SELECT value FROM q_response_headers ORDER BY position"
        ),
        ["mk-csp-km", "mk-refresh-km"]
    );

    // Auch die Statistik von ANALYZE ist leer.
    for table in tables(&conn) {
        if !SHARED_TABLES.contains(&table.as_str()) {
            assert!(all_rows(&conn, &table).is_empty(), "{table}");
        }
    }
    let config: CrawlConfig =
        CrawlConfig::from_toml_str(&strings(&conn, "SELECT osconfig FROM q_config")[0]).unwrap();
    assert_eq!(config.http, Default::default());
    assert_eq!(config.auth, Default::default());
    assert!(config.robots.custom_files.is_empty());
    assert!(config.extraction.store_html);
}

// spec: CLOUD-011
#[test]
fn an_own_robots_txt_leaves_no_trace_but_its_row() {
    let dir = tempfile::tempdir().unwrap();
    let mark = "mk-eigene-robots-km";
    let text = format!("User-agent: *\nDisallow: /{mark}");
    let mut config = stored();
    config
        .robots
        .custom_files
        .insert("eigen.test".into(), text.clone());
    let path = crawl(dir.path(), "a.ospider", config);
    Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO robots_files (origin, robots_url, fetch_status, status_code, attempts, body) \
             VALUES ('https://eigen.test', 'https://eigen.test/robots.txt', 'custom', 200, 0, ?1)",
            [&text],
        )
        .unwrap();
    edit(
        &path,
        "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length)
         VALUES (3, 'https://eigen.test/', 'https://eigen.test/', 'https://eigen.test', 1, 'done', 'link', 0, 19)",
    );
    edit(
        &path,
        &format!("UPDATE urls SET robots_matched_line = 'Disallow: /{mark}' WHERE id = 2"),
    );
    let result = built(&path);
    assert!(!contains(
        &std::fs::read(&result.file).unwrap(),
        mark.as_bytes()
    ));
    assert_eq!(
        strings(
            &result.conn(),
            "SELECT fetch_status || ':' || COALESCE(body, 'NULL') FROM robots_files ORDER BY fetch_status"
        ),
        ["custom:NULL", "ok:User-agent: *"]
    );
}

// Bild und PDF auf einer eigenen, nicht mitgecrawlten Subdomain: Die Sicht nimmt die Größe beim Bild aus `urls`, beim PDF aus
// dem Header. Eine Länge, die keine Zahl ist, bleibt zurück.
// spec: CLOUD-011
#[test]
fn sizes_of_files_on_foreign_hosts_stay_correct() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    edit(
        &path,
        "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                           content_class, content_type, status_code, status, size_bytes)
         VALUES (21, 'https://img.site.test/a.png', 'https://img.site.test/a.png', 'https://img.site.test', 0, 'done', 'link', 0, 27,
                 'Images', 'image/png', 200, 'OK', 123456),
                (22, 'https://img.site.test/a.pdf', 'https://img.site.test/a.pdf', 'https://img.site.test', 0, 'done', 'link', 0, 27,
                 'PDF', 'application/pdf', 200, 'OK', 5),
                (23, 'https://img.site.test/b.pdf', 'https://img.site.test/b.pdf', 'https://img.site.test', 0, 'done', 'link', 0, 27,
                 'PDF', 'application/pdf', 200, 'OK', 5);
         INSERT INTO http_headers VALUES
           (21, 'response', 0, 'content-length', '123456'), (21, 'response', 1, 'etag', 'mk-fremd-etag-km'),
           (22, 'response', 0, 'content-length', '7890'), (22, 'request', 0, 'content-length', '1'),
           (23, 'response', 0, 'content-length', 'mk-fremd-laenge-km');",
    );
    let result = built(&path);
    let conn = result.conn();
    let sizes = "SELECT url_id || ' ' || content_type || ' ' || size_bytes FROM q_urls WHERE url_id > 20 ORDER BY url_id";
    assert_eq!(
        strings(&conn, sizes),
        [
            "21 image/png 123456",
            "22 application/pdf 7890",
            "23 application/pdf 0"
        ]
    );
    assert_eq!(
        strings(&conn, sizes),
        strings(&Connection::open(&path).unwrap(), sizes)
    );
    assert_eq!(
        strings(
            &conn,
            "SELECT url_id || ' ' || direction || ' ' || name || ' ' || value FROM http_headers WHERE url_id > 20 ORDER BY url_id"
        ),
        ["21 response content-length 123456", "22 response content-length 7890"]
    );
    assert!(!contains(
        &std::fs::read(&result.file).unwrap(),
        b"mk-fremd-"
    ));
}

// spec: CLOUD-011
#[test]
fn every_column_of_urls_is_fetch_or_content() {
    let dir = tempfile::tempdir().unwrap();
    let conn = Connection::open(crawl(dir.path(), "a.ospider", stored())).unwrap();
    let columns = strings(&conn, "SELECT name FROM pragma_table_info('urls')");
    for column in &columns {
        let column = column.as_str();
        assert!(
            FETCH_COLUMNS.contains(&column) != CONTENT_COLUMNS.contains(&column),
            "Spalte urls.{column} ist nicht als Abruf oder Inhalt eingestuft (im Zweifel Inhalt)"
        );
    }
    assert_eq!(columns.len(), FETCH_COLUMNS.len() + CONTENT_COLUMNS.len());
}

/// Ergänzt `crawl` um 11 eigene Subdomain, 12 Seite eines fremden Hosts im Netz des Nutzers (gelesen wie eine eigene,
/// etwa als Ziel einer verfolgten Weiterleitung), 13 dessen robots.txt (Hilfsabruf).
fn add_foreign_host(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "INSERT INTO urls (id, url, address, origin, is_internal, in_tables, state, discovered_via, folder_depth, url_length,
                           content_class, content_type, status_code, status, response_time_ms, redirect_url, title_1, meta_desc_1,
                           h1_1, h2_1, word_count, text_ratio, hash_md5, indexability, indexability_status)
         VALUES (11, 'https://blog.site.test/', 'https://blog.site.test/', 'https://blog.site.test', 1, 1, 'done', 'link', 0, 23,
                 'HTML', 'text/html', 200, 'OK', 5, NULL, 'mk-intern-titel-km', NULL, NULL, NULL, 7, 0.5, 'aa', 'Indexable', NULL),
                (12, 'http://localhost:8900/a', 'http://localhost:8900/a', 'http://localhost:8900', 0, 1, 'done', 'link', 0, 23,
                 'HTML', 'text/html', 404, 'Not Found', 9, 'http://localhost:8900/b', 'mk-fremd-titel-km', 'mk-fremd-text-km',
                 'mk-fremd-h1-km', 'mk-fremd-h2-km', 7, 0.5, 'mk-fremd-hash-km', 'Non-Indexable', 'noindex'),
                (13, 'http://localhost:8900/robots.txt', 'http://localhost:8900/robots.txt', 'http://localhost:8900', 0, 0, 'done',
                 'robots_txt', 0, 32, 'Other', 'text/plain', 200, 'OK', 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
         INSERT INTO links (id, source_id, target_id, target_raw, link_type, position, anchor, follow)
         VALUES (11, 1, 12, 'http://localhost:8900/a', 'Hyperlink', 2, 'Extern', 1),
                (12, 12, NULL, '/mk-fremd-ziel-km', 'Hyperlink', 0, 'mk-fremd-anker-km', 1);
         INSERT INTO canonicals VALUES (12, 'html', 0, '/mk-fremd-canonical-km', 'http://localhost:8900/mk-fremd-canonical-km', NULL, 1);
         INSERT INTO robots_files (origin, robots_url, fetch_status, status_code, attempts, body)
         VALUES ('https://blog.site.test', 'https://blog.site.test/robots.txt', 'ok', 200, 1, 'mk-intern-robots-km'),
                ('http://localhost:8900', 'http://localhost:8900/robots.txt', 'ok', 200, 1, 'mk-fremd-robots-km');
         INSERT INTO http_headers VALUES (11, 'response', 0, 'server', 'mk-intern-header-km'),
                (12, 'response', 0, 'server', 'mk-fremd-header-km'),
                (13, 'response', 0, 'server', 'mk-fremd-header-km');",
    )
    .unwrap();
    // Unkomprimiert, damit die Bytesuche ihn sähe.
    for (id, body) in [(11, "mk-intern-html-km"), (12, "mk-fremd-html-km")] {
        conn.execute(
            "INSERT INTO page_html (url_id, encoding, body, compression, body_bytes, truncated) \
             VALUES (?1, 'UTF-8', CAST(?2 AS BLOB), NULL, ?3, 0)",
            params![id, body, body.len()],
        )
        .unwrap();
    }
}

// spec: CLOUD-011
#[test]
fn source_text_and_content_of_foreign_hosts_stay_behind() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    add_foreign_host(&path);
    let result = built(&path);
    let conn = result.conn();
    let bytes = std::fs::read(&result.file).unwrap();
    let original = std::fs::read(&path).unwrap();
    let mut left = Vec::new();
    for mark in [
        "html",
        "titel",
        "text",
        "h1",
        "h2",
        "hash",
        "anker",
        "ziel",
        "canonical",
    ] {
        let mark = format!("mk-fremd-{mark}-km");
        assert!(contains(&original, mark.as_bytes()), "{mark}");
        if contains(&bytes, mark.as_bytes()) {
            left.push(mark);
        }
    }
    assert_eq!(left, [""; 0], "Inhalte des fremden Hosts in der Kopie");
    assert_eq!(
        strings(&conn, "SELECT address FROM q_page_html ORDER BY url_id"),
        ["https://site.test/", "https://blog.site.test/"]
    );
    assert!(contains(&bytes, b"mk-intern-html-km"));
    assert!(contains(&bytes, b"mk-intern-titel-km"));
    // Der Abruf bleibt vollständig, der Inhalt ist leer.
    assert_eq!(
        strings(
            &conn,
            "SELECT concat_ws('|', address, status_code, status, content_type, redirect_url, response_time, inlinks,
                              title_1, meta_description_1, h1_1, h2_1, canonical_link_element_1, word_count, hash)
               FROM q_urls WHERE url_id = 12"
        ),
        ["http://localhost:8900/a|404|Not Found|text/html|http://localhost:8900/b|0.009|0"]
    );
}

// spec: CLOUD-011
#[test]
fn robots_txt_and_headers_of_foreign_hosts_stay_behind() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    add_foreign_host(&path);
    let foreign = "SELECT value FROM http_headers WHERE url_id IN (12, 13) \
                   UNION ALL SELECT body FROM robots_files WHERE origin LIKE '%localhost%'";
    assert_eq!(strings(&Connection::open(&path).unwrap(), foreign).len(), 3);
    let with_foreign = build(&path, &[]).unwrap().content_sha256;

    let result = built(&path);
    let conn = result.conn();
    assert_eq!(strings(&conn, foreign), [""; 0]);
    assert!(!contains(
        &std::fs::read(&result.file).unwrap(),
        b"mk-fremd-"
    ));
    assert_eq!(
        strings(
            &conn,
            "SELECT body FROM robots_files WHERE origin = 'https://blog.site.test'"
        ),
        ["mk-intern-robots-km"]
    );
    assert_eq!(
        strings(
            &conn,
            "SELECT value FROM q_response_headers WHERE url_id = 11"
        ),
        ["mk-intern-header-km"]
    );
    // Adresse und Ergebnis bleiben: Daraus meldet evnxt defekte externe Links.
    assert_eq!(
        strings(
            &conn,
            "SELECT address || ' ' || status_code || ' ' || status FROM q_urls WHERE is_internal = 0"
        ),
        ["http://localhost:8900/a 404 Not Found"]
    );
    // Was nicht mitgeht, ändert auch die Inhaltskennung nicht.
    edit(&path, "UPDATE robots_files SET body = 'neu' WHERE origin LIKE '%localhost%'; DELETE FROM http_headers WHERE url_id > 11");
    assert_eq!(build(&path, &[]).unwrap().content_sha256, with_foreign);
}

// spec: CLOUD-011
#[test]
fn the_link_table_stays_behind_but_its_counters_travel() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let anchor = "mk-nur-in-links-km";
    edit(
        &path,
        &format!(
            "WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i + 1 FROM n WHERE i < 20001)
             INSERT INTO links (source_id, target_id, target_raw, link_type, position, anchor, follow)
             SELECT 1, 2, '/alt', 'Hyperlink', i, '{anchor} ' || i, 1 FROM n;
             INSERT OR REPLACE INTO url_counters
               (url_id, inlinks, unique_inlinks, self_inlinks, inlinks_all, img_inlinks, outlinks, unique_outlinks,
                self_outlinks, external_outlinks, unique_external_outlinks)
             VALUES (1, 1, 1, 1, 1, 0, 20002, 2, 1, 3, 2), (2, 20001, 1, 0, 20001, 4, 0, 0, 0, 0, 0);"
        ),
    );
    let original = Connection::open(&path).unwrap();
    let link_bytes: i64 = original
        .query_row(
            "SELECT SUM(length(target_raw) + length(anchor)) FROM links",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let source = std::fs::read(&path).unwrap();
    assert!(contains(&source, anchor.as_bytes()));

    let result = built(&path);
    let conn = result.conn();
    let bytes = std::fs::read(&result.file).unwrap();
    assert!(all_rows(&conn, "links").is_empty());
    assert!(all_rows(&conn, "q_links").is_empty());
    assert!(!contains(&bytes, anchor.as_bytes()));
    assert!((bytes.len() as i64) < source.len() as i64 - link_bytes);
    let counters = "SELECT url_id || ' ' || inlinks || ' ' || unique_inlinks || ' ' || outlinks || ' ' || unique_outlinks \
                    || ' ' || external_outlinks FROM q_urls ORDER BY url_id";
    let expected = strings(&original, counters);
    assert_eq!(expected, ["1 1 1 20002 2 3", "2 20001 1 0 0 0"]);
    assert_eq!(strings(&conn, counters), expected);
    // Das Linkziel selbst bleibt in `urls`.
    assert_eq!(all_rows(&conn, "q_urls"), all_rows(&original, "q_urls"));
}

// spec: CLOUD-011
#[test]
fn credentials_only_in_a_link_target_refuse_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    add_foreign_host(&path);
    let address = "https://nutzer:kennwort@ziel.test/x";
    // Links fremder Seiten zählen nicht: Sie gingen auch früher nicht mit.
    edit(
        &path,
        &format!("UPDATE links SET target_raw = '{address}' WHERE source_id = 12"),
    );
    build(&path, &[]).unwrap();
    edit(
        &path,
        &format!("UPDATE links SET target_raw = '{address}' WHERE id IN (2, 11)"),
    );
    let error = build(&path, &[]).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(
        !shown.contains("nutzer") && !shown.contains("kennwort"),
        "{shown}"
    );
    assert_eq!(
        error.to_string(),
        "Senden verweigert: Zugangsdaten in Adressen (Verweis von https://site.test/): links.target_raw, Anzahl 2"
    );
}

// spec: CLOUD-011
#[test]
fn only_an_internal_page_is_named_as_linking_to_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    add_foreign_host(&path);
    // Auf 2 verlinkt zuerst die fremde Seite 12, dann die eigene Subdomain 11.
    edit(
        &path,
        "UPDATE urls SET url = 'https://nutzer:kennwort@site.test/alt' WHERE id = 2;
         DELETE FROM links;
         INSERT INTO links (id, source_id, target_id, target_raw, link_type, position, follow)
         VALUES (1, 12, 2, '/a', 'Hyperlink', 0, 1);",
    );
    let source = |path: &Path| match &refused(build(path, &[]))[..] {
        [Finding {
            kind: FindingKind::Userinfo { source },
            ..
        }] => source.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(source(&path), None);
    edit(
        &path,
        "INSERT INTO links (id, source_id, target_id, target_raw, link_type, position, follow)
         VALUES (2, 11, 2, '/a', 'Hyperlink', 0, 1);",
    );
    assert_eq!(source(&path).as_deref(), Some("https://blog.site.test/"));
}

// spec: CLOUD-011
#[test]
fn a_new_filled_table_is_empty_in_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let next = os_store::SCHEMA_VERSION + 1;
    let mut migrations = MIGRATIONS.to_vec();
    migrations.push(Migration {
        version: next,
        name: "zukunft",
        sql: "CREATE TABLE zukunft (x TEXT); INSERT INTO zukunft VALUES ('mk-zukunft-km');",
    });
    let before = std::fs::read(&path).unwrap();
    let result = built_with(&path, &migrations);
    let conn = result.conn();
    assert!(all_rows(&conn, "zukunft").is_empty());
    assert!(!contains(
        &std::fs::read(&result.file).unwrap(),
        b"mk-zukunft-km"
    ));
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))
            .unwrap(),
        next
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

// ---------------------------------------------------------------------------------------------------------------
// Leseschnittstelle, Original, Datei

/// Vergleicht alle `q_`-Sichten der Kopie mit dem auf das aktuelle Schema gebrachten Original.
fn compare_read_api(source: &Path, result: &Built) {
    let migrated = result.dir.path().join("migriert.ospider");
    let original = CrawlFile::migrate_copy(source, &migrated).unwrap();
    let copy = result.conn();
    for view in strings(
        &copy,
        "SELECT name FROM sqlite_schema WHERE type = 'view' AND name LIKE 'q\\_%' ESCAPE '\\'",
    ) {
        let (a, b) = (all_rows(original.conn(), &view), all_rows(&copy, &view));
        match view.as_str() {
            "q_manifest" | "q_config" => {}
            "q_links" => {
                assert!(!a.is_empty());
                assert!(b.is_empty(), "{view}");
            }
            "q_response_headers" => {
                let kept: Vec<_> = a
                    .into_iter()
                    .filter(|r| matches!(&r[3], Value::Text(n) if RESPONSE_HEADERS.contains(&n.as_str())))
                    .collect();
                assert!(!kept.is_empty());
                assert_eq!(kept, b, "{view}");
            }
            _ => assert_eq!(a, b, "{view}"),
        }
    }
    let manifest = |c: &Connection| -> BTreeMap<String, Option<String>> {
        os_store::read_api::manifest(c)
            .unwrap()
            .into_iter()
            .collect()
    };
    let (a, b) = (manifest(original.conn()), manifest(&copy));
    assert_eq!(
        result
            .copy
            .manifest
            .iter()
            .cloned()
            .collect::<BTreeMap<_, _>>(),
        b
    );
    for (key, value) in &a {
        match key.as_str() {
            "name" | "project" | "list_source" => assert_eq!(b[key], None, "{key}"),
            "config_sha256" | "last_writer_version" => {}
            _ => assert_eq!(&b[key], value, "{key}"),
        }
    }
    assert_eq!(a.len(), b.len());
    let osconfig = &strings(&copy, "SELECT osconfig FROM q_config")[0];
    assert_eq!(
        b["config_sha256"].as_deref(),
        Some(hex::encode(Sha256::digest(osconfig.as_bytes())).as_str())
    );
}

// spec: CLOUD-011
#[test]
fn the_read_api_deviates_exactly_where_the_spec_says() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    {
        // Jeder Schlüssel aus `crawl_meta`, den die Sicht laut ihrem SQL liest, ist belegt: Ein neuer, den die Bereinigung
        // vergisst, fiele im Vergleich auf, auch wenn er im Manifest anders heißt.
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let sql = &strings(
            file.conn(),
            "SELECT sql FROM sqlite_schema WHERE name = 'q_manifest'",
        )[0];
        let read: BTreeSet<&str> = sql
            .split("key = '")
            .skip(1)
            .map(|rest| rest.split('\'').next().unwrap())
            .collect();
        assert!(read.len() > 40, "{read:?}");
        for key in read {
            if file.get_meta(key).unwrap().is_none_or(|v| v.is_empty()) {
                file.set_meta(key, "1").unwrap();
            }
        }
        file.set_meta("analysis_state", "completed").unwrap();
        assert!(file.manifest().unwrap().iter().all(|(_, v)| v.is_some()));
        add_trap_evidence(file.conn(), "https://site.test/x?p=1");
    }
    let result = built(&path);
    compare_read_api(&path, &result);
    assert_eq!(
        strings(
            &result.conn(),
            "SELECT pattern || ' ' || admitted || ' ' || rejected || ' ' || examples FROM q_trap_evidence"
        ),
        ["site.test/x?p= 30 1 [\"https://site.test/x?p=1\"]"]
    );
}

/// Ein Beleg des Musterdeckels mit einer abgewiesenen URL, dazu ein Kennzeichen, das nicht mitgeht.
fn add_trap_evidence(conn: &Connection, example: &str) {
    conn.execute(
        "INSERT INTO trap_evidence (id, signal, pattern, admitted, detail, examples, first_seen_at) \
         VALUES (5, 'cap', 'site.test/x?p=', 30, '{}', json_array(?1), '2026-10-13T07:35:00.000Z')",
        [example],
    )
    .unwrap();
    conn.execute_batch(
        "INSERT INTO urls (id, url, address, origin, is_internal, state, not_crawled_reason, discovered_via, folder_depth, url_length)
         VALUES (30, 'https://site.test/x?p=1', 'https://site.test/x?p=1', 'https://site.test', 1, 'discovered', 'pattern_cap',
                 'link', 0, 23);
         INSERT INTO url_flags VALUES (30, 'trap_evidence', '5'), (30, 'mk-fremdes-kennzeichen-km', 'mk-flag-km');",
    )
    .unwrap();
}

// spec: CLOUD-011
// spec: CLOUD-014
#[test]
fn trap_evidence_travels_without_credentials_and_other_flags() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let without = build(&path, &[]).unwrap().content_sha256;
    add_trap_evidence(
        &Connection::open(&path).unwrap(),
        "https://nutzer:kennwort%40site.test/x?p=1",
    );
    let result = built(&path);
    assert_ne!(result.copy.content_sha256, without);
    assert_eq!(
        strings(&result.conn(), "SELECT examples FROM q_trap_evidence"),
        ["[\"https://<entfernt>%40site.test/x?p=1\"]"]
    );
    let bytes = std::fs::read(&result.file).unwrap();
    for part in [
        "nutzer",
        "kennwort",
        "mk-fremdes-kennzeichen-km",
        "mk-flag-km",
    ] {
        assert!(!contains(&bytes, part.as_bytes()), "{part}");
    }
}

// spec: CLOUD-011
// spec: OUT-184
#[test]
fn older_files_are_migrated_in_the_copy_only() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["schema-v5-html.ospider", "schema-v6-html.ospider"] {
        let path = copy_fixture(name, dir.path());
        let before = std::fs::read(&path).unwrap();
        let files = names(dir.path());
        let result = built(&path);
        assert_eq!(names(dir.path()), files, "nichts neben dem Original");
        compare_read_api(&path, &result);
        let manifest: BTreeMap<_, _> = result.copy.manifest.iter().cloned().collect();
        assert_eq!(
            manifest["schema_version"],
            Some(os_store::SCHEMA_VERSION.to_string())
        );
        assert_eq!(manifest["html_stored"], None);
        assert_eq!(std::fs::read(&path).unwrap(), before, "{name}");
    }
}

// spec: CLOUD-011
#[test]
fn the_copy_is_a_single_clean_file_and_the_source_stays_identical() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    // Viele gelöschte Seiten, damit der Neuaufbau etwas zu tun hat.
    edit(
        &path,
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 500)
         INSERT INTO screenshots SELECT i, 0, zeroblob(4000), 1, 1 FROM n;",
    );
    let before = std::fs::read(&path).unwrap();
    let files = names(dir.path());
    let result = built(&path);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(names(dir.path()), files);

    let head = std::fs::read(&result.file).unwrap();
    assert_eq!(head[18..20], [1, 1], "kein WAL-Modus: eine einzelne Datei");
    let conn = result.conn();
    assert_eq!(strings(&conn, "PRAGMA integrity_check"), ["ok"]);
    assert_eq!(
        conn.pragma_query_value(None, "freelist_count", |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    os_store::read_api::check(&conn).unwrap();
    assert!(result.copy.unpacked_bytes < before.len() as u64 / 2);

    // Ein abgeschlossener Frame ohne Wörterbuch, mit Länge im Kopf.
    let packed = std::fs::read(&result.copy.path).unwrap();
    assert_eq!(
        zstd::zstd_safe::find_frame_compressed_size(&packed).unwrap(),
        packed.len()
    );
    assert_eq!(zstd::zstd_safe::get_dict_id_from_frame(&packed), None);
    assert_eq!(
        zstd::zstd_safe::get_frame_content_size(&packed).unwrap(),
        Some(result.copy.unpacked_bytes)
    );
}

// Ein Leser oder Schreiber hält die Datei offen und hat Zeilen erst im WAL.
// spec: CLOUD-011
#[test]
fn the_snapshot_includes_rows_still_in_the_wal() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let writer = Connection::open(&path).unwrap();
    writer
        .execute_batch(
            "PRAGMA wal_autocheckpoint = 0; UPDATE urls SET title_1 = 'Nur im WAL' WHERE id = 1;",
        )
        .unwrap();
    let before = std::fs::read(&path).unwrap();
    let result = built(&path);
    assert_eq!(
        strings(
            &result.conn(),
            "SELECT title_1 FROM q_urls WHERE url_id = 1"
        ),
        ["Nur im WAL"]
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    writer
        .execute("UPDATE urls SET title_1 = 'weiter' WHERE id = 1", [])
        .unwrap();
}

// ---------------------------------------------------------------------------------------------------------------
// Nachweis

const PASSWORD: &str = "Geheim&Wort/2026";

// spec: CLOUD-011
#[test]
fn a_known_secret_in_the_source_text_refuses_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let secret = KnownSecret::basic("Basic site.test", "nutzer", PASSWORD);
    for (place, text) in [
        ("Klartext", PASSWORD.to_string()),
        ("Prozent", "Geheim%26Wort%2f2026".to_string()),
        ("Base64 allein", "R2VoZWltJldvcnQvMjAyNg==".to_string()),
        (
            "Base64 user:pass",
            "bnV0emVyOkdlaGVpbSZXb3J0LzIwMjY=".to_string(),
        ),
    ] {
        // Weit hinten, damit der Strom mehrere Fenster braucht.
        let html = format!("{}<p>{text}</p>", "x ".repeat(400_000));
        set_html(&Connection::open(&path).unwrap(), html.as_bytes());
        let error = build(&path, std::slice::from_ref(&secret)).unwrap_err();
        for shown in [
            error.to_string(),
            format!("{error:?}"),
            format!("{secret:?}"),
        ] {
            assert!(
                !shown.contains(PASSWORD) && !shown.contains(&text),
                "{place}: {shown}"
            );
        }
        assert!(error.to_string().contains("page_html"));
        let findings = refused(Err(error));
        assert_eq!(places(&findings), [("page_html", "body", 1)], "{place}");
        assert_eq!(
            findings[0].kind,
            FindingKind::Secret {
                label: "Basic site.test".into()
            }
        );
    }
}

// spec: CLOUD-011
#[test]
fn a_known_secret_in_any_text_column_refuses_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    for (table, column) in [
        ("urls", "title_1"),
        ("canonicals", "raw"),
        ("sitemap_entries", "loc_raw"),
        ("robots_files", "body"),
        ("http_headers", "value"),
        ("page_html", "encoding"),
    ] {
        let path = crawl(dir.path(), &format!("{table}.ospider"), stored());
        edit(
            &path,
            &format!("UPDATE {table} SET {column} = 'a {PASSWORD} b'"),
        );
        let rows = all_rows(&Connection::open(&path).unwrap(), table).len() as u64;
        let findings = refused(build(&path, &[KnownSecret::new("Test", PASSWORD)]));
        assert_eq!(places(&findings), [(table, column, rows)]);
    }
    // Was nur in `links` steht, wird nicht gesendet und verweigert deshalb nichts.
    let path = crawl(dir.path(), "links.ospider", stored());
    edit(
        &path,
        &format!("UPDATE links SET anchor = 'a {PASSWORD} b'"),
    );
    build(&path, &[KnownSecret::new("Test", PASSWORD)]).unwrap();
}

// spec: CLOUD-011
#[test]
fn short_passwords_are_not_searched_but_their_basic_pair_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let secret = [KnownSecret::basic("Basic", "nutzer", "123456")];
    set_html(&Connection::open(&path).unwrap(), b"<p>Artikel 123456</p>");
    build(&path, &secret).unwrap();
    set_html(
        &Connection::open(&path).unwrap(),
        b"Basic bnV0emVyOjEyMzQ1Ng==",
    );
    assert_eq!(refused(build(&path, &secret)).len(), 1);
}

// spec: CLOUD-011
#[test]
fn values_of_own_request_headers_are_searched_without_the_caller() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = stored();
    config.http.headers = vec![HeaderEntry {
        name: "Authorization".into(),
        value: "Bearer tok-0123456789".into(),
        host: None,
    }];
    let path = crawl(dir.path(), "a.ospider", config);
    build(&path, &[]).unwrap();
    set_html(
        &Connection::open(&path).unwrap(),
        b"let t = 'tok-0123456789';",
    );
    let findings = refused(build(&path, &[]));
    assert_eq!(places(&findings), [("page_html", "body", 1)]);
    assert!(findings[0].to_string().contains("Authorization"));
}

// spec: CLOUD-011
#[test]
fn harmless_own_headers_need_confirmation_instead_of_refusing() {
    let dir = tempfile::tempdir().unwrap();
    let header = |name: &str, value: &str| HeaderEntry {
        name: name.into(),
        value: value.into(),
        host: None,
    };
    let html: &[u8] = b"<body class='staging1'>env=staging1</body>";
    // Auch mit Anmeldung nur ein Hinweis; anders als bei Cookies hängt das nicht am Crawl.
    for login in [false, true] {
        let mut config = stored();
        config.http.headers = vec![header("X-Env", "staging1")];
        if login {
            config.auth.form = vec![FormLogin::default()];
        }
        let path = crawl(dir.path(), &format!("{login}.ospider"), config);
        assert!(build(&path, &[]).unwrap().needs_confirmation.is_empty());
        set_html(&Connection::open(&path).unwrap(), html);
        let copy = build(&path, &[]).unwrap();
        assert_eq!(places(&copy.needs_confirmation), [("page_html", "body", 1)]);
        let kind = FindingKind::OwnHeader {
            name: "X-Env".into(),
        };
        assert_eq!(copy.needs_confirmation[0].kind, kind);
        let shown = format!(
            "{} {:?}",
            copy.needs_confirmation[0], copy.needs_confirmation
        );
        assert!(
            shown.contains("X-Env") && !shown.contains("staging1"),
            "{shown}"
        );
        // Die Header selbst gehen nie mit.
        let result = built(&path);
        assert!(!strings(&result.conn(), "SELECT osconfig FROM q_config")[0].contains("X-Env"));
    }
    // Derselbe Wert unter einem Namen für Zugangsdaten verweigert, auch neben einem harmlosen Header.
    let mut config = stored();
    config.http.headers = vec![header("X-Env", "staging1"), header("X-Api-Key", "staging1")];
    let path = crawl(dir.path(), "name.ospider", config);
    set_html(&Connection::open(&path).unwrap(), html);
    let findings = refused(build(&path, &[]));
    assert!(findings
        .iter()
        .any(|f| matches!(&f.kind, FindingKind::Secret { label } if label.contains("X-Api-Key"))));
    // Ebenso ein Wert, der wie ein Token aussieht.
    let mut config = stored();
    config.http.headers = vec![header("X-Env", "a1b2c3d4e5f6a7b8")];
    let path = crawl(dir.path(), "form.ospider", config);
    set_html(&Connection::open(&path).unwrap(), b"a1b2c3d4e5f6a7b8");
    assert_eq!(
        places(&refused(build(&path, &[]))),
        [("page_html", "body", 1)]
    );
}

// spec: CLOUD-011
#[test]
fn credentials_in_response_headers_and_robots_txt_are_removed_without_refusing() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let headers = [
        ("Location", "HTTPS://nutzer:kennwort@host.test/a?x=1#y", "HTTPS://<entfernt>@host.test/a?x=1#y"),
        ("Location", "//nutzer:kennwort@host.test/a", "//<entfernt>@host.test/a"),
        ("Location", "https://nut zer:kenn'wort@host.test/a", "https://<entfernt>@host.test/a"),
        (
            "Location",
            "https://sso.test/?next=https%3A%2F%2Fnutzer%3Akennwort%40host.test%2Fa&mail=a%40b.test",
            "https://sso.test/?next=https%3A%2F%2F<entfernt>%40host.test%2Fa&mail=a%40b.test",
        ),
        (
            "Location",
            "https://sso.test/?next=https://nutzer:kennwort%40host.test/a&mail=a%40b.test",
            "https://sso.test/?next=https://<entfernt>%40host.test/a&mail=a%40b.test",
        ),
        (
            "Link",
            "<https://nutzer:kennwort@host.test/a>; rel=\"next\", <https://nutzer@host.test/b>; rel=prev",
            "<https://<entfernt>@host.test/a>; rel=\"next\", <https://<entfernt>@host.test/b>; rel=prev",
        ),
        (
            "Refresh",
            "0; url='https://nutzer:kenn%2Fwort%40@host.test/a'",
            "0; url='https://<entfernt>@host.test/a'",
        ),
        (
            "Content-Security-Policy",
            "default-src 'self' https: *.host.test; report-uri https://nutzer:kennwort@host.test/r",
            "default-src 'self' https: *.host.test; report-uri https://<entfernt>@host.test/r",
        ),
        // Keine Zugangsdaten: bleibt Zeichen für Zeichen.
        (
            "Link",
            "<https://host.test/@name//x@y?mail=a@b.test>, <mailto:a@b.test>",
            "<https://host.test/@name//x@y?mail=a@b.test>, <mailto:a@b.test>",
        ),
    ];
    let robots = "# kontakt@example.org\nUser-agent: *\nDisallow: /a//b@c\n\
                  Sitemap: https://nutzer:kennwort@host.test/s.xml\n# Größe 100%\n";
    {
        let conn = Connection::open(&path).unwrap();
        for (position, (name, value, _)) in (10i64..).zip(&headers) {
            conn.execute(
                "INSERT INTO http_headers VALUES (1, 'response', ?1, ?2, ?3)",
                params![position, name, value],
            )
            .unwrap();
        }
        conn.execute("UPDATE robots_files SET body = ?1", [robots])
            .unwrap();
    }
    let result = built(&path);
    let conn = result.conn();
    let expected: Vec<&str> = headers.iter().map(|h| h.2).collect();
    assert_eq!(
        strings(
            &conn,
            "SELECT value FROM q_response_headers WHERE position >= 10 ORDER BY position"
        ),
        expected
    );
    assert_eq!(
        strings(&conn, "SELECT body FROM robots_files"),
        [robots.replace("nutzer:kennwort", "<entfernt>")]
    );
    let bytes = std::fs::read(&result.file).unwrap();
    for part in ["nutzer", "kennwort", "nut zer", "kenn'wort"] {
        assert!(!contains(&bytes, part.as_bytes()), "{part}");
    }
}

// spec: CLOUD-011
#[test]
fn every_value_of_an_own_cookie_header_is_searched() {
    let dir = tempfile::tempdir().unwrap();
    let sid = "a1b2c3d4e5f6a7b8c9d0";
    let source = |name: &str, cookie: String, html: &str| {
        let mut config = stored();
        config.http.headers = vec![HeaderEntry {
            name: "cookie".into(),
            value: cookie,
            host: None,
        }];
        let path = crawl(dir.path(), name, config);
        set_html(&Connection::open(&path).unwrap(), html.as_bytes());
        path
    };
    let path = source(
        "sid.ospider",
        format!("lang=de; sid={sid}"),
        &format!("de {sid}"),
    );
    let findings = refused(build(&path, &[]));
    assert_eq!(places(&findings), [("page_html", "body", 1)]);
    assert!(matches!(findings[0].kind, FindingKind::Secret { .. }));

    let path = source(
        "consent.ospider",
        "consent=accepted; lang=de".into(),
        "accepted de",
    );
    let copy = build(&path, &[]).unwrap();
    assert_eq!(places(&copy.needs_confirmation), [("page_html", "body", 1)]);
    assert_eq!(
        copy.needs_confirmation[0].kind,
        FindingKind::OwnHeader {
            name: "cookie".into()
        }
    );
}

fn with_cookie(path: &Path, value: &str) {
    Connection::open(path)
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO cookies (url_id, position, origin, name, value, secure, http_only, raw) \
             VALUES (1, 0, 'http', 'c', ?1, 0, 0, '')",
            [value],
        )
        .unwrap();
}

// spec: CLOUD-011
#[test]
fn site_cookies_need_confirmation_and_refuse_after_a_login() {
    let dir = tempfile::tempdir().unwrap();
    let sid = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6";
    let html = format!("<script>s='{sid}'</script> de 1234567890123456 abcdefghijklmnop");
    let mut logins: Vec<(&str, CrawlConfig)> = vec![("ohne", stored())];
    let mut basic = stored();
    basic.auth.basic = vec![BasicAuth {
        prefix: "https://site.test/".into(),
        username: "nutzer".into(),
        secret_ref: "ref".into(),
    }];
    logins.push(("basic", basic));
    let mut form = stored();
    form.auth.form = vec![FormLogin::default()];
    logins.push(("form", form));
    let mut profile = stored();
    profile.auth.profile_refs = vec!["kunde".into()];
    logins.push(("profil", profile));

    for (name, config) in logins {
        let path = crawl(dir.path(), &format!("{name}.ospider"), config);
        set_html(&Connection::open(&path).unwrap(), html.as_bytes());
        // Zu kurz, nur Ziffern, nur Buchstaben: keine Meldung.
        for harmless in ["de", "1234567890123456", "abcdefghijklmnop"] {
            with_cookie(&path, harmless);
            assert!(
                build(&path, &[]).unwrap().needs_confirmation.is_empty(),
                "{harmless}"
            );
        }
        with_cookie(&path, sid);
        let result = build(&path, &[]);
        if name == "ohne" {
            let copy = result.unwrap();
            assert!(!copy.with_login);
            assert_eq!(places(&copy.needs_confirmation), [("page_html", "body", 1)]);
            assert_eq!(copy.needs_confirmation[0].kind, FindingKind::SiteCookie);
        } else {
            assert!(!format!("{result:?}").contains(sid));
            assert_eq!(refused(result)[0].kind, FindingKind::SiteCookie, "{name}");
        }
    }
}

// spec: CLOUD-011
#[test]
fn userinfo_in_any_address_refuses_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let address = "https://user:pass@site.test/x";
    for (table, column, sql) in [
        (
            "urls",
            "url",
            format!("UPDATE urls SET url = '{address}' WHERE id = 2"),
        ),
        (
            "urls",
            "redirect_url",
            format!("UPDATE urls SET redirect_url = '{address}' WHERE id = 2"),
        ),
        (
            "links",
            "target_raw",
            format!("UPDATE links SET target_raw = '{address}' WHERE id = 2"),
        ),
        (
            "canonicals",
            "raw",
            format!("UPDATE canonicals SET raw = '{address}'"),
        ),
        (
            "sitemaps",
            "url",
            format!("UPDATE sitemaps SET url = '{address}'"),
        ),
        (
            "sitemap_entries",
            "loc_raw",
            format!("UPDATE sitemap_entries SET loc_raw = '{address}'"),
        ),
        (
            "crawl_meta",
            "start_url",
            format!("UPDATE crawl_meta SET value = '{address}' WHERE key = 'start_url'"),
        ),
    ] {
        let path = crawl(dir.path(), &format!("{table}-{column}.ospider"), stored());
        edit(&path, &sql);
        let error = build(&path, &[]).unwrap_err();
        assert!(!format!("{error} {error:?}").contains("user:pass"));
        let findings = refused(Err(error));
        assert_eq!(places(&findings), [(table, column, 1)]);
        // Die Seite, die weiterleitet, verlinkt oder die Adresse als Canonical nennt.
        let source = match (table, column) {
            ("urls", "redirect_url") => Some("https://site.test/alt".to_string()),
            ("urls" | "links" | "canonicals", _) => Some("https://site.test/".to_string()),
            _ => None,
        };
        assert_eq!(findings[0].kind, FindingKind::Userinfo { source });
    }
    let mut config = stored();
    config.scope.exclude = vec![format!("^{address}"), "https://site.test/a".into()];
    let path = crawl(dir.path(), "config.ospider", config);
    assert_eq!(
        places(&refused(build(&path, &[]))),
        [("crawl_config", "osconfig", 1)]
    );
    // Im Quelltext wird nicht gesucht; `mailto:` ist keine Anmeldung.
    let path = crawl(dir.path(), "ok.ospider", stored());
    edit(
        &path,
        "UPDATE links SET target_raw = 'mailto:a@site.test' WHERE id = 2",
    );
    set_html(&Connection::open(&path).unwrap(), address.as_bytes());
    build(&path, &[]).unwrap();
}

// spec: CLOUD-011
#[test]
fn a_second_address_with_credentials_inside_an_address_refuses_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut n = 0;
    let mut run = |address: &str| {
        n += 1;
        let path = crawl(dir.path(), &format!("{n}.ospider"), stored());
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE urls SET url = ?1, address = ?1 WHERE id = 2",
            [address],
        )
        .unwrap();
        conn.execute("UPDATE links SET target_raw = ?1 WHERE id = 1", [address])
            .unwrap();
        drop(conn);
        build(&path, &[])
    };
    for address in [
        "https://site.test/login?weiter=https://nutzer:kennwort@ziel.test/x",
        "https://site.test/login?weiter=https://nutzer:kennwort%40ziel.test/x&a=1",
        "https://site.test/login?weiter=https%3A%2F%2Fnutzer%3Akennwort%40ziel.test%2Fx",
        "https://site.test/login?weiter=https%253A%252F%252Fnutzer%253Akennwort%2540ziel.test",
        "https://site.test/archiv/https://nutzer:kennwort@ziel.test/x",
        "/login?weiter=//nutzer:kennwort@ziel.test/x",
    ] {
        let error = run(address).unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(
            !shown.contains("nutzer") && !shown.contains("kennwort"),
            "{shown}"
        );
        assert!(shown.contains("Verweis von https://site.test/"), "{shown}");
        assert_eq!(
            places(&refused(Err(error))),
            [
                ("urls", "url", 1),
                ("urls", "address", 1),
                ("links", "target_raw", 1)
            ],
            "{address}"
        );
    }
    for address in [
        "https://site.test/?mail=a%40b.example",
        "https://site.test/?mail=a@b.example",
        "https://site.test/@name",
        "https://site.test/a:b@c",
        "https://site.test/a%3Ab%40c?u=https%3A%2F%2Fziel.test%2F%40name&mail=a%2540b.example",
        "https://site.test/?u=https://ziel.test&mail=a@b.example",
        "mailto:a@b.example",
    ] {
        run(address).unwrap_or_else(|e| panic!("{address}: {e}"));
    }
}

// spec: CLOUD-011
#[test]
fn the_page_redirecting_to_credentials_is_named_without_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let source = |name: &str, page: &str, secrets: &[KnownSecret]| {
        let path = crawl(dir.path(), name, stored());
        edit(
            &path,
            &format!(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length)
                 VALUES (3, 'https://nutzer:kennwort@site.test/ziel', 'https://nutzer:kennwort@site.test/ziel', 'https://site.test',
                         1, 'done', 'redirect', 0, 38);
                 UPDATE urls SET redirect_url = 'https://nutzer:kennwort@site.test/ziel', redirect_target_id = 3, url = '{page}',
                                 address = '{page}' WHERE id = 2;"
            ),
        );
        let error = build(&path, secrets).unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(
            !shown.contains("nutzer") && !shown.contains("kennwort"),
            "{shown}"
        );
        let findings = refused(Err(error));
        let sources: Vec<(String, Option<String>)> = findings
            .iter()
            .filter_map(|f| match &f.kind {
                FindingKind::Userinfo { source } => Some((f.column.clone(), source.clone())),
                _ => None,
            })
            .collect();
        (sources, shown)
    };
    let page = Some("https://site.test/alt?x=1".to_string());
    let (sources, shown) = source("a.ospider", "https://site.test/alt?x=1", &[]);
    assert_eq!(
        sources,
        ["url", "address", "redirect_url"].map(|c| (c.to_string(), page.clone()))
    );
    assert!(shown.contains("Verweis von https://site.test/alt?x=1"));

    // Steht die Quelle selbst mit Zugangsdaten da, sind sie ersetzt. Bei `url` ist sie dann auch selbst betroffen; genannt wird
    // die Seite, die auf sie verlinkt.
    let (sources, _) = source("b.ospider", "https://nutzer:kennwort@site.test/alt", &[]);
    assert_eq!(
        sources,
        [
            ("url", "https://site.test/"),
            ("address", "https://site.test/"),
            ("redirect_url", "https://<entfernt>@site.test/alt"),
        ]
        .map(|(c, s)| (c.to_string(), Some(s.to_string())))
    );

    // Ein bekanntes Geheimnis in der Quelladresse: lieber keine Quelle.
    let secret = [KnownSecret::new("Test", "token-0815-4711")];
    let (sources, shown) = source(
        "c.ospider",
        "https://site.test/alt?t=token-0815-4711",
        &secret,
    );
    assert!(sources.iter().all(|(_, s)| s.is_none()), "{sources:?}");
    assert!(!shown.contains("token-0815"));
}

// spec: CLOUD-011
#[test]
fn unreadable_content_ends_with_a_reason_and_without_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    edit(&path, "UPDATE page_html SET body = x'00112233'");
    assert!(matches!(
        build(&path, &[]),
        Err(ShareError::SourceUnreadable { url_id: 1, .. })
    ));
    let path = crawl(dir.path(), "b.ospider", stored());
    edit(
        &path,
        "UPDATE crawl_config SET osconfig = 'token = \"geheim-0815'",
    );
    let error = build(&path, &[]).unwrap_err();
    assert!(matches!(error, ShareError::ConfigUnreadable));
    assert!(!format!("{error} {error:?}").contains("geheim-0815"));
}

// ---------------------------------------------------------------------------------------------------------------
// Abbruch, Fortschritt, Ziel

// spec: CLOUD-011
// spec: CLOUD-012
#[test]
fn cancelling_in_any_phase_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = copy_fixture("schema-v6-html.ospider", dir.path());
    let run = |stop_at: Option<Phase>| {
        let out = tempfile::tempdir().unwrap();
        let cancel = CancelToken::new();
        let seen = Mutex::new(Vec::new());
        let result = build_copy(&CopyRequest {
            source: &source,
            dest: &out.path().join("kopie"),
            secrets: &[KnownSecret::new("Test", "kommt-nicht-vor")],
            cancel: &cancel,
            clock: &SystemClock,
            progress: &|p: ShareProgress| {
                seen.lock().unwrap().push(p.phase);
                if Some(p.phase) == stop_at {
                    cancel.cancel();
                }
            },
        });
        let mut seen = seen.into_inner().unwrap();
        seen.dedup();
        (result, seen, names(out.path()))
    };
    let (result, phases, files) = run(None);
    result.unwrap();
    assert_eq!(files, ["kopie"]);
    assert_eq!(
        phases,
        [
            Phase::Snapshot,
            Phase::Migrate,
            Phase::Clean,
            Phase::Rebuild,
            Phase::Verify,
            Phase::Fingerprint,
            Phase::Pack
        ]
    );
    for phase in phases {
        let (result, seen, files) = run(Some(phase));
        assert!(matches!(result, Err(ShareError::Cancelled)), "{phase:?}");
        assert_eq!(seen.last(), Some(&phase));
        assert_eq!(files, [""; 0], "{phase:?}");
    }
}

// spec: CLOUD-011
#[test]
fn an_existing_target_is_kept_and_leftovers_are_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let source = crawl(dir.path(), "a.ospider", stored());
    let out = tempfile::tempdir().unwrap();
    let dest = out.path().join("kopie");
    for suffix in [
        ".snapshot",
        ".cookies",
        ".part",
        ".packing",
        ".part.copying",
    ] {
        std::fs::write(out.path().join(format!("kopie{suffix}")), b"Rest").unwrap();
    }
    build_with(&source, &dest, &[], MIGRATIONS).unwrap();
    assert_eq!(names(out.path()), ["kopie"]);
    let before = std::fs::read(&dest).unwrap();
    assert!(matches!(
        build_with(&source, &dest, &[], MIGRATIONS),
        Err(ShareError::Store(StoreError::AlreadyExists(_)))
    ));
    assert_eq!(std::fs::read(&dest).unwrap(), before);
}

// ---------------------------------------------------------------------------------------------------------------
// Inhaltskennung

// spec: CLOUD-014
#[test]
fn the_content_id_ignores_views_and_program_versions() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let first = build(&path, &[]).unwrap();
    {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let entry = os_store::view_cache::Entry {
            step_stamp: "s".into(),
            built_seq: 1,
            data: vec![7; 100_000],
        };
        assert!(os_store::view_cache::save(&file, "internal", "titel-absteigend", &entry).unwrap());
        file.set_meta("last_writer_version", "0.0.1").unwrap();
    }
    edit(
        &path,
        "UPDATE crawl_config SET updated_at = '2026-12-01T00:00:00.000Z'; VACUUM;",
    );
    let second = build(&path, &[]).unwrap();
    assert_eq!(first.content_sha256, second.content_sha256);
    assert_eq!(first.content_sha256.len(), 64);
    // Die Linktabelle geht nicht mit und zählt deshalb nicht zum Inhalt.
    edit(&path, "UPDATE links SET anchor = 'Neu' WHERE id = 1");
    assert_eq!(
        build(&path, &[]).unwrap().content_sha256,
        first.content_sha256
    );
}

// spec: CLOUD-014
#[test]
fn every_content_change_gives_another_content_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let mut seen = BTreeSet::from([build(&path, &[]).unwrap().content_sha256]);
    let mut changed = |what: &str| {
        let id = build(&path, &[]).unwrap().content_sha256;
        assert!(seen.insert(id), "{what}");
    };
    edit(&path, "UPDATE urls SET title_1 = 'Titeln' WHERE id = 1");
    changed("q_urls");
    set_html(
        &Connection::open(&path).unwrap(),
        b"<html><body>Hallo Weld</body></html>",
    );
    changed("Quelltext");
    edit(
        &path,
        "UPDATE http_headers SET value = 'text/html; charset=utf-8'",
    );
    changed("Header");
    edit(&path, "UPDATE sitemap_entries SET lastmod = '2026-01-01'");
    changed("q_sitemap_urls");
    edit(
        &path,
        "UPDATE crawl_meta SET value = 'stopped' WHERE key = 'end_reason'",
    );
    changed("q_manifest");
    let conn = Connection::open(&path).unwrap();
    let has = |view: &str| {
        !strings(
            &conn,
            &format!("SELECT name FROM sqlite_schema WHERE name = '{view}'"),
        )
        .is_empty()
    };
    if has("q_robots_files") {
        edit(&path, "UPDATE robots_files SET body = 'User-agent: x'");
        changed("q_robots_files");
    }
    if has("q_sitemaps") {
        edit(&path, "UPDATE sitemaps SET status_code = 404");
        changed("q_sitemaps");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Erkennung

fn reason(path: &Path) -> Option<NotSendable> {
    match assess(path, &SystemClock).unwrap() {
        Assessment::Sendable => None,
        Assessment::NotSendable(r) => {
            // Ohne Sendbarkeit entsteht auch keine Kopie.
            match build(path, &[]) {
                Err(ShareError::NotSendable(b)) => assert_eq!(b, r),
                Err(ShareError::Busy) => assert_eq!(r, NotSendable::Occupied),
                other => panic!("{other:?}"),
            }
            Some(r)
        }
    }
}

// spec: CLOUD-018
#[test]
fn stored_rows_decide_whether_a_crawl_can_be_sent() {
    let dir = tempfile::tempdir().unwrap();
    let no_html = "DELETE FROM page_html;";
    let no_headers = "DELETE FROM http_headers;";
    let mut n = 0;
    let mut case = |config: CrawlConfig, sql: &str| {
        n += 1;
        let path = crawl(dir.path(), &format!("{n}.ospider"), config);
        edit(&path, sql);
        reason(&path)
    };
    let off = CrawlConfig::default;
    assert_eq!(case(stored(), ""), None);
    // Der Schalter allein entscheidet nicht.
    assert_eq!(case(off(), ""), None);
    assert_eq!(
        case(stored(), no_headers),
        Some(NotSendable::HeadersNotStored)
    );
    assert_eq!(
        case(
            stored(),
            "UPDATE http_headers SET name = 'set-cookie'; \
             INSERT INTO http_headers VALUES (1, 'request', 0, 'accept', '*/*');"
        ),
        Some(NotSendable::HeadersNotStored)
    );
    assert_eq!(case(off(), no_html), Some(NotSendable::SourceNotStored));
    assert_eq!(
        case(off(), &format!("{no_html}{no_headers}")),
        Some(NotSendable::SourceNotStored)
    );
    assert_eq!(case(stored(), no_html), Some(NotSendable::NoHtmlPages));
    // Eine Zeile, die `q_page_html` nicht zeigt, zählt nicht.
    assert_eq!(
        case(off(), "UPDATE urls SET in_tables = 0"),
        Some(NotSendable::SourceNotStored)
    );
}

// Nur eine geprüfte externe Seite hat Quelltext: Er ginge nicht mit, die Kopie wäre für das Audit leer.
// spec: CLOUD-018
#[test]
fn source_text_of_foreign_hosts_does_not_make_a_crawl_sendable() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", CrawlConfig::default());
    add_foreign_host(&path);
    assert_eq!(reason(&path), None);
    edit(&path, "DELETE FROM http_headers WHERE url_id < 12");
    assert_eq!(reason(&path), Some(NotSendable::HeadersNotStored));
    edit(&path, "DELETE FROM page_html WHERE url_id <> 12");
    assert_eq!(reason(&path), Some(NotSendable::SourceNotStored));
}

// spec: CLOUD-018
#[test]
fn migrated_files_are_judged_by_their_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = copy_fixture("schema-v6-html.ospider", dir.path());
    let before = std::fs::read(&path).unwrap();
    assert_eq!(reason(&path), None);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(names(dir.path()).len(), 1);
    edit(&path, "DELETE FROM page_html");
    assert_eq!(reason(&path), Some(NotSendable::SourceNotStored));
    // Die ältesten Dateien kennen die Sichten noch gar nicht.
    let path = copy_fixture("schema-v1.ospider", dir.path());
    assert!(matches!(reason(&path), Some(NotSendable::State(_))));
}

// spec: CLOUD-010
// spec: CLOUD-018
#[test]
fn state_and_start_mode_are_checked_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "a.ospider", stored());
    let now = os_model::Timestamp::now_utc().to_db();
    let set = |key: &str, value: &str| {
        edit(
            &path,
            &format!("INSERT OR REPLACE INTO crawl_meta VALUES ('{key}', '{value}')"),
        );
    };
    for state in [
        CrawlState::Paused,
        CrawlState::Incomplete,
        CrawlState::Failed,
    ] {
        set("state", state.as_str());
        assert_eq!(reason(&path), Some(NotSendable::State(state)));
    }
    set("state", "Running");
    assert_eq!(
        reason(&path),
        Some(NotSendable::State(CrawlState::Incomplete))
    );
    set("heartbeat_at", &now);
    set("owner_pid", "4711");
    assert_eq!(
        assess(&path, &SystemClock).unwrap(),
        Assessment::NotSendable(NotSendable::State(CrawlState::Running))
    );
    // Abgeschlossen, aber ein Prozess führt die Datei (z. B. ein KI-Lauf).
    set("state", "Completed");
    set("heartbeat_at", &os_model::Timestamp::now_utc().to_db());
    assert_eq!(reason(&path), Some(NotSendable::Occupied));
    set("owner_pid", "");
    assert_eq!(reason(&path), None);
    set("start_url", "");
    assert_eq!(reason(&path), Some(NotSendable::NoStartUrl));
    set("mode", "list");
    assert_eq!(reason(&path), Some(NotSendable::ListMode));
}

// spec: CLOUD-018
#[test]
fn foreign_missing_and_newer_files_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store_error = |path: &Path| match assess(path, &SystemClock) {
        Err(ShareError::Store(e)) => e,
        other => panic!("{other:?}"),
    };
    assert!(matches!(
        store_error(&dir.path().join("fehlt")),
        StoreError::NotFound(_)
    ));
    assert!(matches!(
        store_error(&copy_fixture("not-a-crawl.ospider", dir.path())),
        StoreError::NotACrawlFile { .. }
    ));
    let newer = copy_fixture("schema-v99.ospider", dir.path());
    assert!(
        matches!(store_error(&newer), StoreError::NewerVersion { path, found: 99, .. } if path == newer)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Messung

/// `OS_BENCH_ENCODED=1`: jede Linkadresse mit prozentkodierter Abfrage, der teure Fall der Prüfung auf Zugangsdaten.
///
/// Synthetischer Crawl: `OS_BENCH_PAGES` Seiten (Standard 20 000) mit je 30 Links und rund `OS_BENCH_KB` KB Quelltext
/// (Standard 100). Schreibt Dauer je Abschnitt und Größen auf stdout. Der Speicherbedarf ist von außen zu messen
/// (`/usr/bin/time -l`); `OS_BENCH_PACKED` legt die gepackte Kopie ab, `OS_BENCH_KEEP` die entpackte (für `scripts/ci/read_api_smoke.py`).
// spec: CLOUD-012
#[test]
#[ignore = "Benchmark (EV-01): große Datei mit Quelltext (OS_BENCH_PAGES, OS_BENCH_KB, OS_BENCH_DIR)"]
fn bench_copy_of_a_large_crawl() {
    let number = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let (pages, kb) = (number("OS_BENCH_PAGES", 20_000), number("OS_BENCH_KB", 100));
    let encoded = number("OS_BENCH_ENCODED", 0) == 1;
    let raw_target = |id: u64, position: u64| {
        if encoded {
            format!(
                "/seite-{position}?mail=a%40b.example&weiter=https%3A%2F%2Fziel.test%2Fpfad%2F{id}"
            )
        } else {
            format!("/seite-{position}")
        }
    };
    let dir = match std::env::var_os("OS_BENCH_DIR") {
        Some(d) => tempfile::tempdir_in(d).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    let path = crawl(dir.path(), "gross.ospider", stored());
    {
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA synchronous = OFF").unwrap();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        // Wörter aus einem Vorrat: Der Quelltext lässt sich etwa so gut packen wie echter.
        let words: Vec<String> = (0..20_000)
            .map(|_| format!("{:x}", random() >> 34))
            .collect();
        let tx = conn.transaction().unwrap();
        for id in 3..pages + 3 {
            let url = format!("https://site.test/bereich-{}/seite-{id}.html", id % 97);
            tx.prepare_cached(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, \
                 content_class, content_type, status_code, status, title_1) \
                 VALUES (?1, ?2, ?2, 'https://site.test', 1, 'done', 'link', 1, 40, 'HTML', 'text/html', 200, 'OK', ?3)",
            )
            .unwrap()
            .execute(params![id, url, format!("Seite {id}")])
            .unwrap();
            let mut html = String::with_capacity((kb as usize + 1) * 1024);
            while html.len() < kb as usize * 1024 {
                let r = random();
                html.push_str("<div class=\"teaser teaser--gross\"><p>");
                for i in 0..5 {
                    html.push_str(&words[(r >> (i * 12)) as usize % words.len()]);
                    html.push(' ');
                }
                html.push_str("</p></div>\n");
            }
            tx.prepare_cached("INSERT INTO page_html VALUES (?1, 'UTF-8', ?2, 'zstd', ?3, 0)")
                .unwrap()
                .execute(params![
                    id,
                    zstd::bulk::compress(html.as_bytes(), 3).unwrap(),
                    html.len()
                ])
                .unwrap();
            for position in 0..30u64 {
                tx.prepare_cached(
                    "INSERT INTO links (source_id, target_id, target_raw, link_type, position, anchor, follow, link_path) \
                     VALUES (?1, ?2, ?3, 'Hyperlink', ?4, 'Weiter', 1, '/html/body/div[3]/p/a')",
                )
                .unwrap()
                .execute(params![id, random() % pages + 3, raw_target(id, position), position])
                .unwrap();
            }
            for (position, name) in ["content-type", "server", "date", "x-cache"]
                .iter()
                .enumerate()
            {
                tx.prepare_cached(
                    "INSERT INTO http_headers VALUES (?1, 'response', ?2, ?3, 'wert')",
                )
                .unwrap()
                .execute(params![id, position, name])
                .unwrap();
            }
            tx.prepare_cached("INSERT INTO cookies (url_id, position, origin, name, value, secure, http_only, raw) VALUES (?1, 0, 'http', 'sid', ?2, 1, 1, '')")
                .unwrap()
                .execute(params![id, format!("s{:032x}", random())])
                .unwrap();
        }
        tx.commit().unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
    let source_bytes = std::fs::metadata(&path).unwrap().len();
    let phases: Mutex<Vec<(Phase, std::time::Instant)>> = Mutex::new(Vec::new());
    let secrets: Vec<KnownSecret> = (0..30)
        .map(|i| KnownSecret::new(format!("S{i}"), format!("schluessel-nummer-{i}-0815")))
        .collect();
    let started = std::time::Instant::now();
    let copy = build_copy(&CopyRequest {
        source: &path,
        dest: &dir.path().join("kopie.zst"),
        secrets: &secrets,
        cancel: &CancelToken::new(),
        clock: &SystemClock,
        progress: &|p| {
            let mut phases = phases.lock().unwrap();
            if phases.last().map(|(q, _)| *q) != Some(p.phase) {
                phases.push((p.phase, std::time::Instant::now()));
            }
        },
    })
    .unwrap();
    let end = std::time::Instant::now();
    let phases = phases.into_inner().unwrap();
    println!("Seiten {pages}, Quelltext je Seite {kb} KB, Original {source_bytes} Bytes");
    println!(
        "Kopie entpackt {} Bytes, gepackt {} Bytes, gesamt {:.1} s",
        copy.unpacked_bytes,
        copy.size_bytes,
        (end - started).as_secs_f64()
    );
    for (i, (phase, at)) in phases.iter().enumerate() {
        let until = phases.get(i + 1).map_or(end, |p| p.1);
        println!("  {phase:?} {:.1} s", (until - *at).as_secs_f64());
    }
    if let Some(packed) = std::env::var_os("OS_BENCH_PACKED") {
        std::fs::copy(&copy.path, packed).unwrap();
    }
    if let Some(keep) = std::env::var_os("OS_BENCH_KEEP") {
        zstd::stream::copy_decode(
            std::fs::File::open(&copy.path).unwrap(),
            std::fs::File::create(keep).unwrap(),
        )
        .unwrap();
    }
}

/// Packt eine vorhandene Crawl-Datei (`OS_SHARE_SOURCE`) nach `OS_SHARE_DEST`, für Beispieldateien an den Empfänger. Daneben
/// entstehen `<ziel>.json` mit den Angaben der Anmeldung und `<ziel>.entpackt` zum Nachlesen. Werkzeug, kein Nachweis: deshalb
/// ohne Spec-Tag (CLOUD-011 prüfen die Tests oben und `acceptance_ev01_copy.rs`).
#[test]
#[ignore = "Manuell (EV-01): Beispieldatei packen (OS_SHARE_SOURCE, OS_SHARE_DEST)"]
fn pack_a_given_crawl() {
    let source = PathBuf::from(std::env::var_os("OS_SHARE_SOURCE").expect("OS_SHARE_SOURCE"));
    let dest = PathBuf::from(std::env::var_os("OS_SHARE_DEST").expect("OS_SHARE_DEST"));
    let copy = build_with(&source, &dest, &[], MIGRATIONS).unwrap();
    assert!(copy.needs_confirmation.is_empty() && !copy.with_login);
    let packed = std::fs::read(&dest).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&packed)), copy.sha256);
    let plain = zstd::stream::decode_all(&packed[..]).unwrap();
    assert_eq!(plain.len() as u64, copy.unpacked_bytes);
    let beside = |suffix: &str| {
        let mut name = dest.clone().into_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    std::fs::write(beside(".entpackt"), &plain).unwrap();
    let conn = Connection::open(beside(".entpackt")).unwrap();
    let pages: i64 = conn
        .query_row("SELECT COUNT(*) FROM q_page_html", [], |r| r.get(0))
        .unwrap();
    let manifest: BTreeMap<_, _> = copy.manifest.into_iter().collect();
    let info = serde_json::json!({
        "encoding": "zstd",
        "size": copy.size_bytes,
        "sha256": copy.sha256,
        "unpacked_bytes": copy.unpacked_bytes,
        "content_sha256": copy.content_sha256,
        "schema_version": manifest["schema_version"],
        "crawl_id": manifest["crawl_id"],
        "start_url": manifest["start_url"],
        "started_at": manifest["started_at"],
        "pages": pages,
        "urls_total": manifest["urls_total"],
    });
    std::fs::write(
        beside(".json"),
        serde_json::to_string_pretty(&info).unwrap() + "\n",
    )
    .unwrap();
}
