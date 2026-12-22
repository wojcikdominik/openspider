//! Hilfen der unabhängigen Abnahmetests zur bereinigten Kopie (CLOUD-011, CLOUD-014, CLOUD-018). Eigener Aufbau der
//! Crawl-Dateien, ohne Hilfen aus `share_copy.rs`.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use os_model::time::{IdSource, SeededIds};
use os_model::{CancelToken, CrawlConfig, CrawlMode, SystemClock, Timestamp};
use os_store::share::{build_copy, CopyRequest, KnownSecret, PreparedCopy, ShareError};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OpenFlags};

pub const START: &str = "https://example.org/";

pub fn at(text: &str) -> Timestamp {
    Timestamp::from_db(text).unwrap()
}

pub fn text(value: impl Into<String>) -> Value {
    Value::Text(value.into())
}

/// Eindeutige Markierung einer Spalte; Anfang und Ende verhindern, dass eine Markierung in einer anderen steckt.
pub fn marker(place: &str, column: &str) -> String {
    format!("MRK_{place}.{column}_KRM")
}

/// Alle Markierungen in einem Text oder einer Bytefolge.
pub fn markers_in(bytes: &[u8]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut from = 0;
    while let Some(start) = find(&bytes[from..], b"MRK_").map(|i| i + from) {
        let rest = &bytes[start..bytes.len().min(start + 200)];
        if let Some(end) = find(rest, b"_KRM") {
            found.insert(String::from_utf8_lossy(&rest[..end + 4]).into_owned());
        }
        from = start + 4;
    }
    found
}

pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn contains(haystack: &[u8], needle: &str) -> bool {
    find(haystack, needle.as_bytes()).is_some()
}

pub fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

pub fn zstd(html: &[u8]) -> Vec<u8> {
    // Wie der Writer: Der Frame nennt die Inhaltsgröße.
    zstd::bulk::compress(html, 3).unwrap()
}

/// Bezeichner für SQL.
pub fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Ein abgeschlossener Crawl von `example.org`: zwei Seiten, eine interne Subdomain, eine fremde Seite.
pub struct Site {
    pub dir: tempfile::TempDir,
    pub file: PathBuf,
}

impl Site {
    pub fn new() -> Self {
        Self::with_config(CrawlConfig::default())
    }

    pub fn with_config(config: CrawlConfig) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("original").join("crawl.ospider");
        let created_at = at("2026-10-13T07:35:00.000Z");
        let crawl = CrawlFile::create(
            &file,
            &CrawlInit {
                crawl_id: SeededIds::new(7).new_crawl_id(created_at),
                mode: CrawlMode::Spider,
                start_url: Some(START.into()),
                list_source: None,
                project: "Projekt Geheimname".into(),
                name: "Crawl Geheimname".into(),
                config,
                created_at,
            },
            StorageProfile::default(),
        )
        .unwrap();
        for (key, value) in [
            ("state", "Completed"),
            ("end_reason", "queue_empty"),
            ("started_at", "2026-10-13T07:36:00.000Z"),
            ("ended_at", "2026-10-13T07:40:00.000Z"),
            ("heartbeat_at", "2026-10-13T07:39:59.000Z"),
            ("owner_kind", "app"),
            ("owner_pid", ""),
            ("html_stored", "1"),
            ("response_headers_stored", "1"),
            ("analysis_state", "completed"),
        ] {
            crawl.set_meta(key, value).unwrap();
        }
        drop(crawl);
        let site = Site { dir, file };
        site.edit(|c| {
            for (id, url, internal) in [
                (1, START, true),
                (2, "https://example.org/b", true),
                (3, "https://shop.example.org/", true),
                (4, "https://fremd.test/seite", false),
            ] {
                add_url(c, id, url, internal);
                add_header(c, id, "response", 0, "Content-Type", "text/html; charset=utf-8");
                add_html(c, id, &format!("<html><title>Seite {id}</title></html>"));
            }
            c.execute_batch(
                "INSERT INTO links(id,source_id,target_id,target_raw,link_type,position,anchor,alt_text,follow,rel,link_origin)
                   VALUES (1,1,2,'/b','Hyperlink',0,'ab','c',1,NULL,'HTML'),
                          (2,1,4,'https://fremd.test/seite','Hyperlink',1,'Fremd',NULL,1,'nofollow','HTML');
                 INSERT INTO canonicals VALUES (1,'html',0,'/',  'https://example.org/',1,1);
                 INSERT INTO sitemaps(id,url,kind,depth,found_via,final_url)
                   VALUES (1,'https://example.org/sitemap.xml','urlset',0,'robots','https://example.org/sitemap.xml');
                 INSERT INTO sitemap_entries(sitemap_id,url_id,loc_raw,lastmod,changefreq,priority)
                   VALUES (1,2,'https://example.org/b','2026-10-01','weekly',0.5);",
            )
            .unwrap();
            add_robots(c, "https://example.org", "ok", "User-agent: *\nDisallow: /privat\n");
            add_robots(c, "https://shop.example.org", "ok", "User-agent: *\nDisallow: /kasse\n");
        });
        site
    }

    /// Ändert die Crawl-Datei über eine eigene Verbindung und schließt sie ohne WAL-Rest.
    pub fn edit<T>(&self, change: impl FnOnce(&Connection) -> T) -> T {
        edit(&self.file, change)
    }

    pub fn out(&self) -> PathBuf {
        let out = self.dir.path().join("ziel");
        std::fs::create_dir_all(&out).unwrap();
        out
    }

    pub fn build(&self) -> Result<PreparedCopy, ShareError> {
        self.build_with(&[])
    }

    pub fn build_with(&self, secrets: &[KnownSecret]) -> Result<PreparedCopy, ShareError> {
        build(&self.file, &self.out(), secrets)
    }

    /// Bau, Entpacken und Öffnen der Kopie.
    pub fn copy(&self) -> Received {
        Received::unpack(self.build().unwrap(), &self.dir.path().join("empfangen"))
    }

    pub fn content_id(&self) -> String {
        self.build().unwrap().content_sha256
    }
}

pub fn edit<T>(file: &Path, change: impl FnOnce(&Connection) -> T) -> T {
    let conn = Connection::open(file).unwrap();
    os_store::collation::ensure(&conn).unwrap();
    conn.execute_batch("PRAGMA foreign_keys=OFF; PRAGMA ignore_check_constraints=ON;")
        .unwrap();
    let result = change(&conn);
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    result
}

static NEXT: AtomicU64 = AtomicU64::new(0);

pub fn build(
    source: &Path,
    out: &Path,
    secrets: &[KnownSecret],
) -> Result<PreparedCopy, ShareError> {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    build_copy(&CopyRequest {
        source,
        dest: &out.join(format!("kopie-{n}.zst")),
        secrets,
        cancel: &CancelToken::new(),
        clock: &SystemClock,
        progress: &|_| {},
    })
}

/// Die Datei, wie evnxt sie nach dem Entpacken sieht.
pub struct Received {
    pub copy: PreparedCopy,
    pub path: PathBuf,
    pub raw: Vec<u8>,
    pub conn: Connection,
}

impl Received {
    pub fn unpack(copy: PreparedCopy, dir: &Path) -> Self {
        std::fs::create_dir_all(dir).unwrap();
        let raw = zstd::stream::decode_all(&*std::fs::read(&copy.path).unwrap()).unwrap();
        let path = dir.join(format!("{}.ospider", NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, &raw).unwrap();
        let conn = open(&path);
        Received {
            copy,
            path,
            raw,
            conn,
        }
    }

    /// Alle Werte aller Tabellen, die Text oder Bytes enthalten; Quelltext entpackt. `(Tabelle, Spalte, Wert)`.
    pub fn contents(&self) -> Vec<(String, String, Vec<u8>)> {
        contents(&self.conn)
    }

    /// Kein Vorkommen in irgendeiner Spalte, im entpackten Quelltext und in den rohen Bytes.
    pub fn assert_absent(&self, needle: &str) {
        for (table, column, value) in self.contents() {
            assert!(
                !contains(&value, needle),
                "{needle} steht in {table}.{column}"
            );
        }
        assert!(
            !contains(&self.raw, needle),
            "{needle} steht in den rohen Bytes der Kopie"
        );
    }

    pub fn has(&self, needle: &str) -> bool {
        self.contents().iter().any(|(_, _, v)| contains(v, needle))
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

pub fn open(path: &Path) -> Connection {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    os_store::collation::ensure(&conn).unwrap();
    conn
}

pub fn contents(conn: &Connection) -> Vec<(String, String, Vec<u8>)> {
    let mut all = Vec::new();
    for table in tables(conn) {
        let columns: Vec<String> = columns(conn, &table).into_iter().map(|c| c.0).collect();
        for row in dump(conn, &format!("SELECT * FROM {}", quoted(&table))) {
            for (column, value) in columns.iter().zip(row) {
                match value {
                    Value::Text(t) => all.push((table.clone(), column.clone(), t.into_bytes())),
                    Value::Blob(b) => {
                        let plain = zstd::stream::decode_all(&*b).unwrap_or(b);
                        all.push((table.clone(), column.clone(), plain));
                    }
                    _ => {}
                }
            }
        }
    }
    all
}

pub fn tables(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// Spalten einer Tabelle mit deklariertem Typ.
pub fn columns(conn: &Connection, table: &str) -> Vec<(String, String)> {
    conn.prepare(&format!("PRAGMA table_info({})", quoted(table)))
        .unwrap()
        .query_map([], |r| Ok((r.get(1)?, r.get::<_, String>(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

pub fn dump(conn: &Connection, sql: &str) -> Vec<Vec<Value>> {
    let mut stmt = conn.prepare(sql).unwrap();
    let n = stmt.column_count();
    let rows = stmt
        .query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect())
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// Eine Zeile, in der jede Textspalte ihre Markierung trägt; `fixed` setzt einzelne Spalten.
pub fn fill_row(conn: &Connection, table: &str, place: &str, fixed: &[(&str, Value)]) {
    let fixed: BTreeMap<&str, &Value> = fixed.iter().map(|(c, v)| (*c, v)).collect();
    let columns = columns(conn, table);
    let values: Vec<Value> = columns
        .iter()
        .map(|(name, kind)| match fixed.get(name.as_str()) {
            Some(v) => (*v).clone(),
            None => match kind.as_str() {
                "INTEGER" => Value::Integer(1),
                "REAL" => Value::Real(0.5),
                "BLOB" => Value::Blob(marker(place, name).into_bytes()),
                _ => text(marker(place, name)),
            },
        })
        .collect();
    let marks = vec!["?"; columns.len()].join(",");
    conn.execute(
        &format!("INSERT OR REPLACE INTO {} VALUES ({marks})", quoted(table)),
        params_from_iter(values),
    )
    .unwrap_or_else(|e| panic!("{table} nicht füllbar: {e}"));
}

pub fn add_url(c: &Connection, id: i64, url: &str, internal: bool) {
    let origin = url.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    c.execute(
        "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,crawl_depth,folder_depth,url_length,
             crawl_timestamp,status_code,status,content_type,content_class,http_version,size_bytes,response_time_ms,
             hash_md5,title_count,title_1,meta_desc_1,h1_1,h2_1,word_count,indexability,indexability_status)
         VALUES (?1,?2,?2,?3,?4,'done','link',1,0,10,'2026-10-13T07:37:00.000Z',200,'OK','text/html','HTML','HTTP/1.1',
             1000,20,'0123456789abcdef0123456789abcdef',1,'Titel','Beschreibung','H1','H2',10,'Indexable',NULL)",
        params![id, url, origin, internal],
    )
    .unwrap();
}

pub fn add_header(
    c: &Connection,
    id: i64,
    direction: &str,
    position: i64,
    name: &str,
    value: &str,
) {
    c.execute(
        "INSERT INTO http_headers VALUES (?1,?2,?3,?4,?5)",
        params![id, direction, position, name, value],
    )
    .unwrap();
}

pub fn add_html(c: &Connection, id: i64, html: &str) {
    set_html(c, id, html.as_bytes());
}

pub fn set_html(c: &Connection, id: i64, html: &[u8]) {
    c.execute(
        "INSERT OR REPLACE INTO page_html(url_id,encoding,body,compression,body_bytes,truncated)
         VALUES (?1,'UTF-8',?2,'zstd',?3,0)",
        params![id, zstd(html), html.len() as i64],
    )
    .unwrap();
}

pub fn add_robots(c: &Connection, origin: &str, status: &str, body: &str) {
    c.execute(
        "INSERT INTO robots_files VALUES (?1,?1||'/robots.txt',?2,200,1,?3,NULL,'2026-10-13T07:36:01.000Z')",
        params![origin, status, body],
    )
    .unwrap();
}

/// Alle Dateien unter `dir` mit Prüfsumme.
pub fn listing(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(listing(&path));
        } else {
            out.insert(path.clone(), sha256(&std::fs::read(&path).unwrap()));
        }
    }
    out
}

pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Prozentkodierung aller Zeichen außer den nicht reservierten.
pub fn percent(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
