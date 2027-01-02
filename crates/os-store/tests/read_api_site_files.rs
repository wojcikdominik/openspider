//! Lesesichten für robots.txt und Sitemap-Dateien (06 OUT-277) auf Ebene der Crawl-Datei: Spalten, Typen und
//! Selbstbeschreibung, geschriebene Werte, Gleichheit einer migrierten und einer neuen Datei, Sperre für die KI-Abfrage.
//! Gelesen wird wie ein fremder Leser: Standard-SQLite, nur `q_`-Sichten.

mod store_common;

use std::path::Path;

use os_model::*;
use os_store::read_api::{self, AI_QUERY_VIEWS, RAW_CONTENT_VIEWS};
use os_store::{CrawlFile, CrawlSink, OpenMode, StorageProfile};
use rusqlite::types::Value as Cell;
use rusqlite::{Connection, OpenFlags};
use store_common::*;

/// Spalten und Typen laut Spec, in der Reihenfolge der Spec.
const COLUMNS: &[(&str, &[(&str, &str)])] = &[
    (
        "q_robots_files",
        &[
            ("origin", "TEXT"),
            ("robots_url", "TEXT"),
            ("fetch_status", "TEXT"),
            ("status_code", "INTEGER"),
            ("attempts", "INTEGER"),
            ("body", "TEXT"),
            ("fetched_at", "TEXT"),
        ],
    ),
    (
        "q_sitemaps",
        &[
            ("sitemap_id", "INTEGER"),
            ("sitemap_url", "TEXT"),
            ("final_url", "TEXT"),
            ("kind", "TEXT"),
            ("parent_sitemap_id", "INTEGER"),
            ("depth", "INTEGER"),
            ("found_via", "TEXT"),
            ("status_code", "INTEGER"),
            ("error", "TEXT"),
            ("entries", "INTEGER"),
            ("invalid_entries", "INTEGER"),
            ("size_bytes", "INTEGER"),
        ],
    ),
    (
        "q_sitemap_urls",
        &[
            ("sitemap_url", "TEXT"),
            ("url_id", "INTEGER"),
            ("address", "TEXT"),
            ("lastmod", "TEXT"),
            ("sitemap_id", "INTEGER"),
            ("loc_raw", "TEXT"),
            ("changefreq", "TEXT"),
            ("priority", "REAL"),
        ],
    ),
];

fn plain_reader(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn rows(conn: &Connection, sql: &str) -> Vec<Vec<Cell>> {
    let mut stmt = conn.prepare(sql).unwrap();
    let n = stmt.column_count();
    stmt.query_map([], |r| (0..n).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn text(v: &str) -> Cell {
    Cell::Text(v.into())
}

fn robots(host: &str, fetch_status: &str, status: Option<u16>, body: Option<&str>) -> RobotsWrite {
    RobotsWrite {
        origin: format!("https://{host}"),
        robots_url: format!("https://{host}/robots.txt"),
        fetch_status: fetch_status.into(),
        status_code: status,
        attempts: 3,
        body: body.map(Into::into),
        note: Some("interner Hinweis".into()),
    }
}

fn sitemap(id: i64, name: &str, final_name: &str, kind: SitemapKind) -> SitemapWrite {
    SitemapWrite {
        id: SitemapId(id),
        url: format!("https://site.test/{name}"),
        final_url: Some(format!("https://site.test/{final_name}")),
        url_id: None,
        parent: None,
        kind,
        entries: 2,
        invalid_entries: 0,
        size_bytes: 321,
        status_code: Some(200),
        depth: 0,
        found_via: "robots".into(),
        entry_urls: vec![],
        hreflang: vec![],
        error: None,
        entry_meta: vec![],
    }
}

/// Eine neue Datei mit drei robots.txt-Zeilen, einem Index, einem weitergeleiteten Kind und einem nicht erreichbaren Kind.
fn new_file(dir: &Path) -> std::path::PathBuf {
    let path = new_crawl(dir, "neu.ospider", StorageProfile::Balanced);
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([(1, true), (2, true)]);
    b.robots = vec![
        robots("site.test", "ok", Some(200), Some("User-agent: *\n")),
        robots("fehlt.test", "not_found", Some(404), None),
        robots("tot.test", "unreachable", None, None),
    ];
    let mut child = sitemap(2, "kind-1.xml", "ziel.xml", SitemapKind::Urlset);
    child.parent = Some(SitemapId(1));
    child.depth = 1;
    child.invalid_entries = 1;
    child.error = Some("XML-Fehler in Zeile 12".into());
    child.entry_urls = vec![
        (
            UrlId(1),
            "HTTPS://Site.test/p1".into(),
            Some("2026-01-01".into()),
        ),
        (UrlId(2), "https://site.test/p2".into(), None),
    ];
    child.entry_meta = vec![SitemapEntryMeta {
        extensions: vec![],
        url: UrlId(1),
        changefreq: Some("weekly".into()),
        priority: Some(0.8),
        images: 0,
        videos: 0,
        news: 0,
    }];
    let mut dead = sitemap(3, "kind-2.xml", "kind-2.xml", SitemapKind::Invalid);
    dead.parent = Some(SitemapId(1));
    dead.depth = 1;
    dead.status_code = None;
    dead.entries = 0;
    dead.size_bytes = 0;
    b.sitemaps = vec![
        sitemap(1, "index.xml", "index.xml", SitemapKind::Index),
        child,
        dead,
    ];
    sink.write(b).unwrap();
    sink.finish().unwrap();
    path
}

// spec: OUT-277
// spec: OUT-234
#[test]
fn the_views_have_the_columns_of_the_spec_and_every_column_is_described() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "leer.ospider", StorageProfile::Balanced);
    let conn = plain_reader(&path);
    for (view, columns) in COLUMNS {
        let actual: Vec<String> = rows(&conn, &format!("PRAGMA table_info({view})"))
            .into_iter()
            .map(|r| match &r[1] {
                Cell::Text(t) => t.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        let expected: Vec<&str> = columns.iter().map(|(c, _)| *c).collect();
        assert_eq!(actual, expected, "{view}");
        for (column, ty) in *columns {
            let described = rows(
                &conn,
                &format!(
                    "SELECT type, length(trim(description)) > 10 FROM q_columns \
                     WHERE \"view\" = '{view}' AND \"column\" = '{column}'"
                ),
            );
            assert_eq!(
                described,
                vec![vec![text(ty), Cell::Integer(1)]],
                "{view}.{column}"
            );
        }
    }
    assert_eq!(read_api::describe_gaps(&conn).unwrap(), vec![]);
    // Nur additiv: Hauptversion und Manifest-Version bleiben 1.
    assert_eq!(
        rows(
            &conn,
            "SELECT value FROM q_manifest WHERE key IN ('read_api_version', 'manifest_version')"
        ),
        vec![vec![text("1")], vec![text("1")]]
    );
}

// spec: OUT-277
#[test]
fn the_views_show_what_the_crawl_stored() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_file(dir.path());
    let conn = plain_reader(&path);
    let robots = rows(
        &conn,
        "SELECT origin, fetch_status, status_code, attempts, body FROM q_robots_files ORDER BY origin",
    );
    let three = Cell::Integer(3);
    assert_eq!(
        robots,
        vec![
            vec![
                text("https://fehlt.test"),
                text("not_found"),
                Cell::Integer(404),
                three.clone(),
                Cell::Null
            ],
            vec![
                text("https://site.test"),
                text("ok"),
                Cell::Integer(200),
                three.clone(),
                text("User-agent: *\n")
            ],
            vec![
                text("https://tot.test"),
                text("unreachable"),
                Cell::Null,
                three,
                Cell::Null
            ],
        ]
    );
    assert_eq!(
        rows(
            &conn,
            "SELECT sitemap_id, sitemap_url, final_url, kind, parent_sitemap_id, status_code, error, \
             entries, invalid_entries, size_bytes FROM q_sitemaps WHERE sitemap_id > 1 ORDER BY sitemap_id"
        ),
        vec![
            vec![
                Cell::Integer(2),
                text("https://site.test/kind-1.xml"),
                text("https://site.test/ziel.xml"),
                text("urlset"),
                Cell::Integer(1),
                Cell::Integer(200),
                text("XML-Fehler in Zeile 12"),
                Cell::Integer(2),
                Cell::Integer(1),
                Cell::Integer(321),
            ],
            vec![
                Cell::Integer(3),
                text("https://site.test/kind-2.xml"),
                text("https://site.test/kind-2.xml"),
                text("invalid"),
                Cell::Integer(1),
                Cell::Null,
                Cell::Null,
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
            ],
        ]
    );
    assert_eq!(
        rows(&conn, "SELECT * FROM q_sitemap_urls ORDER BY url_id"),
        vec![
            vec![
                text("https://site.test/kind-1.xml"),
                Cell::Integer(1),
                text("https://site.test/p1"),
                text("2026-01-01"),
                Cell::Integer(2),
                text("HTTPS://Site.test/p1"),
                text("weekly"),
                Cell::Real(0.8),
            ],
            vec![
                text("https://site.test/kind-1.xml"),
                Cell::Integer(2),
                text("https://site.test/p2"),
                Cell::Null,
                Cell::Integer(2),
                text("https://site.test/p2"),
                Cell::Null,
                Cell::Null,
            ],
        ]
    );
}

// spec: OUT-277
#[test]
fn a_migrated_file_shows_the_same_rows_except_for_the_final_url() {
    let dir = tempfile::tempdir().unwrap();
    let new = new_file(dir.path());
    // Eine Datei mit Schema 9 und denselben Zeilen in den internen Tabellen, geschrieben ohne den Code dieser Version.
    let old = dir.path().join("alt.ospider");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/migrations/schema-v9/crawl.ospider"),
        &old,
    )
    .unwrap();
    {
        let conn = Connection::open(&old).unwrap();
        conn.execute("ATTACH ?1 AS neu", [new.to_str().unwrap()])
            .unwrap();
        conn.execute_batch(
            "DELETE FROM urls;
             INSERT INTO urls SELECT * FROM neu.urls;
             INSERT INTO robots_files SELECT * FROM neu.robots_files;
             INSERT INTO sitemaps (id, url, url_id, parent_id, kind, entries, invalid_entries, size_bytes,
                                   status_code, depth, found_via, error)
               SELECT id, url, url_id, parent_id, kind, entries, invalid_entries, size_bytes,
                      status_code, depth, found_via, error FROM neu.sitemaps;
             INSERT INTO sitemap_entries SELECT * FROM neu.sitemap_entries;
             DETACH neu;",
        )
        .unwrap();
    }
    drop(CrawlFile::open(&old, OpenMode::ReadWrite).unwrap());

    let (new, old) = (plain_reader(&new), plain_reader(&old));
    for sql in [
        "SELECT * FROM q_robots_files ORDER BY origin",
        "SELECT * FROM q_sitemap_urls ORDER BY sitemap_id, url_id",
        "SELECT sitemap_id, sitemap_url, kind, parent_sitemap_id, depth, found_via, status_code, error, entries, \
         invalid_entries, size_bytes FROM q_sitemaps ORDER BY sitemap_id",
    ] {
        let expected = rows(&new, sql);
        assert!(expected.len() >= 2, "{sql}");
        assert_eq!(rows(&old, sql), expected, "{sql}");
    }
    assert_eq!(
        rows(&old, "SELECT DISTINCT final_url FROM q_sitemaps"),
        vec![vec![Cell::Null]]
    );
    assert_eq!(
        rows(
            &new,
            "SELECT COUNT(*) FROM q_sitemaps WHERE final_url IS NULL"
        ),
        vec![vec![Cell::Integer(0)]]
    );
}

// spec: OUT-277
// spec: AI-100
#[test]
fn the_ai_query_sees_the_sitemap_files_but_not_the_robots_txt() {
    assert!(RAW_CONTENT_VIEWS.contains(&"q_robots_files"));
    assert!(!AI_QUERY_VIEWS.contains(&"q_robots_files"));
    assert!(!RAW_CONTENT_VIEWS.contains(&"q_sitemaps"));
    assert!(AI_QUERY_VIEWS.contains(&"q_sitemaps"));
}
