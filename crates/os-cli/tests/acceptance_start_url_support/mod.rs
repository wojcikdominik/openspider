//! Hilfen der Abnahme CRAWL-001 (Zugangsdaten in der Start-URL): Suche nach dem Geheimnis in Dateien und Tabellen. Auch von
//! `crates/os-app/tests/acceptance_start_url_app.rs` eingebunden.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use os_store::{CrawlFile, OpenMode};

pub const FIXTURE: &str = "acceptance-start-url";
pub const NAME: &str = "login-name-001";
pub const SECRET: &str = "start-geheim-001";
/// Base64 von `login-name-001:start-geheim-001`, wie es ein `Authorization`-Header trüge.
pub const BASIC: &str = "bG9naW4tbmFtZS0wMDE6c3RhcnQtZ2VoZWltLTAwMQ==";
pub const NEEDLES: [&str; 3] = [NAME, SECRET, BASIC];

/// Setzt `login-name-001:start-geheim-001@` in eine `http://`-Adresse ein.
pub fn with_credentials(url: &str) -> String {
    let rest = url.strip_prefix("http://").expect("http-Adresse");
    format!("http://{NAME}:{SECRET}@{rest}")
}

pub fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out
}

fn contains(bytes: &[u8], needle: &str) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
}

/// Dateien unter `dir`, deren Name oder Bytes einen der Texte enthalten. Die Bytes der Crawl-Datei zeigen auch, was
/// erst gespeichert und dann gelöscht wurde.
pub fn files_with(dir: &Path, needles: &[&str]) -> Vec<String> {
    let mut hits = Vec::new();
    for path in files_below(dir) {
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for needle in needles {
            if contains(&bytes, needle) || path.to_string_lossy().contains(needle) {
                hits.push(format!("{} enthält {needle}", path.display()));
            }
        }
    }
    hits
}

/// Spalten aller Tabellen der Crawl-Datei, in denen einer der Texte steht (`tabelle.spalte`).
pub fn columns_with(path: &Path, needles: &[&str]) -> Vec<String> {
    let file = open(path);
    let conn = file.conn();
    let list = |sql: &str, arg: &str| -> Vec<String> {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map([arg], |r| r.get::<_, String>(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    let tables = list(
        "SELECT name FROM sqlite_master WHERE type = ?1 AND name NOT LIKE 'sqlite_%' AND sql NOT LIKE 'CREATE VIRTUAL%'",
        "table",
    );
    assert!(tables.len() > 10, "Voraussetzung: {tables:?}");
    let mut hits = Vec::new();
    for table in &tables {
        for column in list("SELECT name FROM pragma_table_info(?1)", table) {
            for needle in needles {
                let sql = format!(
                    "SELECT count(*) FROM \"{table}\" WHERE instr(CAST(\"{column}\" AS BLOB), CAST(?1 AS BLOB)) > 0"
                );
                let n: i64 = conn.query_row(&sql, [*needle], |r| r.get(0)).unwrap();
                if n > 0 {
                    hits.push(format!("{table}.{column} enthält {needle}"));
                }
            }
        }
    }
    hits
}

pub fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn start_url(path: &Path) -> String {
    open(path).meta().unwrap().start_url.unwrap_or_default()
}

/// Adressen aller abgerufenen internen Seiten, sortiert.
pub fn crawled(path: &Path) -> Vec<String> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT address FROM q_urls WHERE crawled = 1 AND is_internal = 1 ORDER BY address",
        )
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap)
        .filter(|a| !a.ends_with("/robots.txt"))
        .collect()
}

/// Macht aus der Datei eine, wie sie vor der Festlegung entstand: Die Start-URL trägt Zugangsdaten.
pub fn make_old(path: &Path, clean: &str, with_login: &str) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    file.set_meta("start_url", with_login).unwrap();
    let changed = file
        .conn()
        .execute(
            "UPDATE urls SET url = ?1, address = ?1 WHERE url = ?2",
            [with_login, clean],
        )
        .unwrap();
    assert_eq!(changed, 1, "Voraussetzung: Start-URL {clean} in der Datei");
}
