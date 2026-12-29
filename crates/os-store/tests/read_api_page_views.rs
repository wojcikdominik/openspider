//! Lesesichten für Quelltext und Antwort-Header (06 OUT-276) auf Ebene der Crawl-Datei: `q_page_html` (ein
//! abgeschlossener zstd-Frame mit Inhaltsgröße je neu geschriebener Zeile, `body_bytes`, `truncated`, `compression`),
//! `q_response_headers` (Namen klein, keine Request-Header, kein `set-cookie`, feste Liste mit `<redacted>`), die
//! Manifest-Schlüssel `html_stored`, `response_headers_stored`, `start_url_status_code`, `start_url_status`, ältere Dateien
//! mit gespeichertem Quelltext (Schema 5 und 6, echte Crawls veröffentlichter Versionen) und die Positivliste der
//! KI-Abfrage. Gelesen wird wie ein fremder Leser: Standard-SQLite, nur `q_`-Sichten.

mod store_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use os_model::*;
use os_store::read_api::{self, AI_QUERY_VIEWS, RAW_CONTENT_VIEWS, REDACTED_RESPONSE_HEADERS};
use os_store::{CrawlFile, CrawlSink, OpenMode, StorageProfile};
use rusqlite::{Connection, OpenFlags};
use store_common::*;

/// Ein Leser ohne OpenSpider-Code: Standard-SQLite, Nur-Lesen.
fn plain_reader(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn manifest(conn: &Connection) -> BTreeMap<String, Option<String>> {
    conn.prepare("SELECT key, value FROM q_manifest")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Frame-Kopf eines zstd-Frames, gelesen ohne zstd-Bibliothek (RFC 8878, Abschnitt 3.1.1).
#[derive(Debug, PartialEq, Eq)]
struct FrameHeader {
    dictionary_id: Option<u32>,
    content_size: Option<u64>,
}

fn frame_header(frame: &[u8]) -> FrameHeader {
    assert!(frame.len() >= 6, "Frame zu kurz: {} Byte", frame.len());
    assert_eq!(
        u32::from_le_bytes(frame[..4].try_into().unwrap()),
        0xFD2F_B528,
        "Kennzahl eines zstd-Frames"
    );
    let fhd = frame[4];
    let fcs_flag = fhd >> 6;
    let single_segment = fhd & 0x20 != 0;
    let dict_flag = fhd & 0x03;
    let mut at = 5 + usize::from(!single_segment);
    let dict_len = [0usize, 1, 2, 4][usize::from(dict_flag)];
    let dictionary_id = (dict_len > 0).then(|| {
        let mut b = [0u8; 4];
        b[..dict_len].copy_from_slice(&frame[at..at + dict_len]);
        u32::from_le_bytes(b)
    });
    at += dict_len;
    let fcs_len = match fcs_flag {
        0 => usize::from(single_segment),
        1 => 2,
        2 => 4,
        _ => 8,
    };
    let content_size = (fcs_len > 0).then(|| {
        let mut b = [0u8; 8];
        b[..fcs_len].copy_from_slice(&frame[at..at + fcs_len]);
        let v = u64::from_le_bytes(b);
        if fcs_len == 2 {
            v + 256
        } else {
            v
        }
    });
    FrameHeader {
        dictionary_id: dictionary_id.filter(|id| *id != 0),
        content_size,
    }
}

/// Eine Zeile von `q_page_html`.
#[derive(Debug)]
struct PageRow {
    address: String,
    encoding: Option<String>,
    compression: String,
    body_bytes: Option<i64>,
    truncated: Option<i64>,
    body: Vec<u8>,
}

fn page_rows(conn: &Connection) -> BTreeMap<i64, PageRow> {
    conn.prepare(
        "SELECT url_id, address, encoding, compression, body_bytes, truncated, body FROM q_page_html",
    )
    .unwrap()
    .query_map([], |r| {
        Ok((
            r.get(0)?,
            PageRow {
                address: r.get(1)?,
                encoding: r.get(2)?,
                compression: r.get(3)?,
                body_bytes: r.get(4)?,
                truncated: r.get(5)?,
                body: r.get(6)?,
            },
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn html(body: &[u8], encoding: &str, truncated: bool) -> Option<PageHtml> {
    Some(PageHtml {
        encoding: Some(encoding.into()),
        body: body.to_vec(),
        truncated,
    })
}

fn header(request: bool, position: u32, name: &str, value: &str) -> HeaderRow {
    HeaderRow {
        request,
        position,
        name: name.into(),
        value: value.into(),
    }
}

// spec: OUT-276
#[test]
fn newly_written_bodies_are_single_frames_that_name_their_content_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "h.ospider", StorageProfile::Balanced);
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([(1, true), (2, true), (3, true), (4, true)]);
    let big = "<p>Größe</p>".repeat(30_000);
    let bodies: [(i64, Vec<u8>, &str, bool); 4] = [
        (
            1,
            "<!doctype html><title>Grüße</title>".as_bytes().to_vec(),
            "UTF-8",
            false,
        ),
        (2, Vec::new(), "UTF-8", false),
        (3, big.as_bytes().to_vec(), "UTF-8", false),
        (4, b"<html><p>abgeschn".to_vec(), "windows-1252", true),
    ];
    for (id, body, encoding, truncated) in &bodies {
        let mut p = page(*id, vec![]);
        p.html = html(body, encoding, *truncated);
        b.pages.push(p);
    }
    sink.write(b).unwrap();
    drop(sink);

    let conn = plain_reader(&path);
    let rows = page_rows(&conn);
    assert_eq!(rows.len(), 4);
    for (id, body, encoding, truncated) in &bodies {
        let row = &rows[id];
        assert_eq!(row.address, format!("https://site.test/p{id}"));
        assert_eq!(row.encoding.as_deref(), Some(*encoding));
        assert_eq!(row.compression, "zstd");
        assert_eq!(row.body_bytes, Some(body.len() as i64), "body_bytes {id}");
        assert_eq!(row.truncated, Some(i64::from(*truncated)), "truncated {id}");
        // Frame-Kopf ohne zstd-Bibliothek: Kennzahl, keine Wörterbuch-Kennung, Inhaltsgröße = body_bytes.
        assert_eq!(
            frame_header(&row.body),
            FrameHeader {
                dictionary_id: None,
                content_size: Some(body.len() as u64)
            },
            "Frame-Kopf {id}"
        );
        // Ein einzelner, abgeschlossener Frame: seine Länge ist die ganze Zelle.
        assert_eq!(
            zstd::zstd_safe::find_frame_compressed_size(&row.body).unwrap(),
            row.body.len(),
            "genau ein Frame {id}"
        );
        // Dekomprimieren ohne Wörterbuch mit der Bibliothek des Projekts, einzeln je Zeile.
        assert_eq!(
            &zstd::stream::decode_all(row.body.as_slice()).unwrap(),
            body
        );
        assert_eq!(
            &read_api::decode_page_body(&row.compression, &row.body, body.len() as u64).unwrap(),
            body
        );
    }
    // Die Obergrenze des Lesers greift vor dem vollständigen Dekomprimieren.
    assert!(read_api::decode_page_body("zstd", &rows[&3].body, 1000).is_err());
}

// spec: OUT-276
#[test]
fn uncompressed_rows_read_as_none_and_unknown_compression_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "n.ospider", StorageProfile::Balanced);
    let mut sink = sink(&path, StorageProfile::Balanced);
    sink.write(batch_with_urls([(1, true)])).unwrap();
    drop(sink);
    // So legten frühe Versionen den Quelltext ab: ohne Angabe der Kompression, unkomprimiert.
    Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO page_html (url_id, encoding, body) VALUES (1, 'UTF-8', CAST('<p>roh</p>' AS BLOB))",
            [],
        )
        .unwrap();
    let rows = page_rows(&plain_reader(&path));
    let row = &rows[&1];
    assert_eq!(row.compression, "none");
    assert_eq!((row.body_bytes, row.truncated), (None, None));
    assert_eq!(
        read_api::decode_page_body(&row.compression, &row.body, 100).unwrap(),
        b"<p>roh</p>"
    );
    assert!(read_api::decode_page_body("lz4", &row.body, 100).is_err());
}

// spec: OUT-276
#[test]
fn response_headers_are_lowercase_without_request_headers_or_cookies_and_redact_the_fixed_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "hd.ospider", StorageProfile::Balanced);
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([(1, true)]);
    let mut p = page(1, vec![]);
    let mut headers = vec![
        header(true, 0, "Authorization", "Basic cHJ1ZmVyOmdlaGVpbQ=="),
        header(true, 1, "User-Agent", "OpenSpider-Test"),
        header(false, 0, "Content-Type", "text/html; charset=utf-8"),
        header(false, 1, "Link", "</a.css>; rel=preload"),
        header(false, 2, "Set-Cookie", "sid=s2-testgeheimnis"),
        header(false, 3, "ETag", "\"abc\""),
        header(false, 4, "set-cookie2", "alt=s2-testgeheimnis"),
        header(false, 5, "Link", "</b.js>; rel=preload"),
        header(false, 7, "X-Robots-Tag", "noindex"),
    ];
    for (i, name) in REDACTED_RESPONSE_HEADERS.iter().enumerate() {
        headers.push(header(
            false,
            10 + i as u32,
            &name.to_ascii_uppercase(),
            "s2-testwert",
        ));
    }
    p.headers = headers;
    b.pages.push(p);
    sink.write(b).unwrap();
    drop(sink);

    let conn = plain_reader(&path);
    let rows: Vec<(i64, String, i64, String, String)> = conn
        .prepare("SELECT url_id, address, position, name, value FROM q_response_headers ORDER BY position")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(rows
        .iter()
        .all(|r| r.0 == 1 && r.1 == "https://site.test/p1"));
    let names: Vec<&str> = rows.iter().map(|r| r.3.as_str()).collect();
    assert!(
        names.iter().all(|n| *n == n.to_ascii_lowercase()),
        "{names:?}"
    );
    assert!(!names.contains(&"user-agent"), "keine Request-Header");
    assert!(!names.contains(&"set-cookie") && !names.contains(&"set-cookie2"));
    let value = |name: &str| -> Vec<&str> {
        rows.iter()
            .filter(|r| r.3 == name)
            .map(|r| r.4.as_str())
            .collect()
    };
    // Mehrfach-Header als einzelne Zeilen, nach `position` in der Reihenfolge der Antwort.
    assert_eq!(
        value("link"),
        ["</a.css>; rel=preload", "</b.js>; rel=preload"]
    );
    assert_eq!(value("etag"), ["\"abc\""]);
    assert_eq!(value("x-robots-tag"), ["noindex"]);
    assert_eq!(value("content-type"), ["text/html; charset=utf-8"]);
    // Für jeden Namen der festen Liste ein Fall: Wert `<redacted>`.
    for name in REDACTED_RESPONSE_HEADERS {
        assert_eq!(value(name), ["<redacted>"], "{name}");
    }
    let all: String = rows.iter().map(|r| format!("{}={}\n", r.3, r.4)).collect();
    assert!(
        !all.contains("s2-testgeheimnis") && !all.contains("s2-testwert"),
        "{all}"
    );
    assert_eq!(
        REDACTED_RESPONSE_HEADERS,
        [
            "authorization",
            "proxy-authorization",
            "cookie",
            "x-api-key",
            "api-key",
            "x-auth-token",
            "x-access-token"
        ],
        "die Liste ist Teil der Schnittstelle"
    );
}

// spec: OUT-276
#[test]
fn the_storage_flags_follow_the_configuration_and_both_views_exist_when_off() {
    for (store_html, http_headers) in [(false, false), (true, false), (false, true), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.ospider");
        let mut init = init(3);
        init.config.extraction.store_html = store_html;
        init.config.extraction.http_headers = http_headers;
        CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
        let conn = plain_reader(&path);
        let m = manifest(&conn);
        let flag = |on: bool| Some(if on { "1" } else { "0" }.to_string());
        assert_eq!(m["html_stored"], flag(store_html));
        assert_eq!(m["response_headers_stored"], flag(http_headers));
        // Beide Sichten sind immer da; ohne gespeicherte Daten leer, ohne Fehler.
        for view in RAW_CONTENT_VIEWS {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {view}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{view}");
        }
        drop(conn);
        // Eine Änderung der Konfiguration zieht beide Schlüssel nach.
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let mut cfg = file.config().unwrap();
        cfg.extraction.store_html = !store_html;
        cfg.extraction.http_headers = !http_headers;
        file.set_config(&cfg).unwrap();
        drop(file);
        let m = manifest(&plain_reader(&path));
        assert_eq!(m["html_stored"], flag(!store_html));
        assert_eq!(m["response_headers_stored"], flag(!http_headers));
    }
}

fn start_row(id: i64, url: &str) -> NewUrl {
    let mut u = new_url(id, true);
    u.url = url.into();
    u.address = url.into();
    u.crawl_depth = Some(0);
    u.discovered_via = DiscoveryKind::Start;
    u
}

fn start_status(path: &Path) -> (Option<String>, Option<String>) {
    let m = manifest(&plain_reader(path));
    (
        m["start_url_status_code"].clone(),
        m["start_url_status"].clone(),
    )
}

// spec: OUT-276
#[test]
fn the_start_url_status_comes_from_the_start_row_and_is_null_until_it_is_processed() {
    for (code, status) in [
        (200u16, "OK"),
        (0, "Blocked by Robots.txt"),
        (0, "Connection Timeout"),
        (404, "Not Found"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = new_crawl(dir.path(), "s.ospider", StorageProfile::Balanced);
        let mut sink = sink(&path, StorageProfile::Balanced);
        sink.write(WriteBatch {
            new_urls: vec![start_row(1, "https://site.test/"), new_url(2, true)],
            ..WriteBatch::default()
        })
        .unwrap();
        assert_eq!(start_status(&path), (None, None), "nicht bearbeitet");
        let mut b = WriteBatch::default();
        let mut p = page(1, vec![]);
        p.fetch.status_code = code;
        p.fetch.status = status.into();
        b.pages.push(p);
        let mut other = page(2, vec![]);
        other.fetch.status_code = 503;
        b.pages.push(other);
        sink.write(b).unwrap();
        drop(sink);
        assert_eq!(
            start_status(&path),
            (Some(code.to_string()), Some(status.to_string()))
        );
        // Gleich den Werten der Startzeile in q_urls.
        let conn = plain_reader(&path);
        let (q_code, q_status): (i64, String) = conn
            .query_row(
                "SELECT status_code, status FROM q_urls WHERE url_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (Some(q_code.to_string()), Some(q_status)),
            start_status(&path)
        );
    }
    // Listenmodus: keine Start-URL, beide NULL.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("l.ospider");
    let mut list = init(5);
    list.mode = CrawlMode::List;
    list.start_url = None;
    list.list_source = Some("paste".into());
    CrawlFile::create(&path, &list, StorageProfile::Balanced).unwrap();
    let mut sink = sink(&path, StorageProfile::Balanced);
    let mut b = batch_with_urls([(1, true)]);
    b.pages.push(page(1, vec![]));
    sink.write(b).unwrap();
    drop(sink);
    assert_eq!(start_status(&path), (None, None), "Listenmodus");
}

fn html_fixture(name: &str, dir: &Path) -> PathBuf {
    copy_fixture(name, dir)
}

fn site_file(address: &str) -> Vec<u8> {
    let name = match address.rsplit('/').next().unwrap_or_default() {
        "" => "index.html",
        other => other,
    };
    std::fs::read(fixture_dir().join("html-store-site").join(name)).unwrap()
}

// spec: OUT-276
#[test]
fn files_of_schema_5_and_6_with_stored_html_are_readable_after_migration() {
    for (fixture, version) in [("schema-v5-html.ospider", 5), ("schema-v6-html.ospider", 6)] {
        let dir = tempfile::tempdir().unwrap();
        let path = html_fixture(fixture, dir.path());
        // Nicht migriert: kein Schlüssel `html_stored`, keine der beiden Sichten.
        {
            let conn = plain_reader(&path);
            let v: i64 = conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, version, "{fixture}");
            assert!(!manifest(&conn).contains_key("html_stored"), "{fixture}");
            for view in RAW_CONTENT_VIEWS {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'view' AND name = ?1",
                        [view],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 0, "{fixture}: {view} vor der Migration");
            }
        }
        drop(CrawlFile::open(&path, OpenMode::ReadWrite).unwrap());

        let conn = plain_reader(&path);
        let m = manifest(&conn);
        for key in ["html_stored", "response_headers_stored"] {
            assert_eq!(
                m[key], None,
                "{fixture}: {key} ist für migrierte Dateien NULL"
            );
        }
        assert_eq!(
            m["start_url_status_code"].as_deref(),
            Some("200"),
            "{fixture}"
        );
        assert_eq!(m["start_url_status"].as_deref(), Some("OK"), "{fixture}");

        let rows = page_rows(&conn);
        let mut addresses: Vec<&str> = rows.values().map(|r| r.address.as_str()).collect();
        addresses.sort_unstable();
        assert_eq!(
            addresses,
            [
                "http://html.test/",
                "http://html.test/about.html",
                "http://html.test/latin1.html"
            ],
            "{fixture}"
        );
        for row in rows.values() {
            assert_eq!(row.compression, "zstd");
            assert_eq!((row.body_bytes, row.truncated), (None, None), "{fixture}");
            // Frames älterer Versionen: ohne Wörterbuch, ohne Inhaltsgröße im Frame-Kopf.
            assert_eq!(
                frame_header(&row.body),
                FrameHeader {
                    dictionary_id: None,
                    content_size: None
                },
                "{fixture}: {}",
                row.address
            );
            let expected = site_file(&row.address);
            // Im Strom mit eigener Obergrenze gelesen.
            assert_eq!(
                read_api::decode_page_body("zstd", &row.body, 64 * 1024).unwrap(),
                expected,
                "{fixture}: {}",
                row.address
            );
            assert!(read_api::decode_page_body("zstd", &row.body, 16).is_err());
            let encoding = if row.address.ends_with("latin1.html") {
                "windows-1252"
            } else {
                "UTF-8"
            };
            assert_eq!(row.encoding.as_deref(), Some(encoding), "{fixture}");
        }

        let headers: Vec<(String, String)> = conn
            .prepare("SELECT address, name FROM q_response_headers ORDER BY url_id, position")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            headers
                .iter()
                .any(|(a, n)| a == "http://html.test/" && n == "content-type"),
            "{fixture}: {headers:?}"
        );
        assert!(headers.iter().all(|(_, n)| n == &n.to_ascii_lowercase()));
        assert!(
            !headers
                .iter()
                .any(|(_, n)| n == "user-agent" || n == "accept"),
            "{fixture}: keine Request-Header"
        );
    }
}

// spec: OUT-276
#[test]
fn the_ai_query_allowlist_offers_neither_raw_content_view() {
    for view in RAW_CONTENT_VIEWS {
        assert!(!AI_QUERY_VIEWS.contains(view), "{view}");
        assert!(read_api::VIEWS.contains(view), "{view}");
    }
    let rest: Vec<&str> = read_api::VIEWS
        .iter()
        .copied()
        .filter(|v| !RAW_CONTENT_VIEWS.contains(v))
        .collect();
    assert_eq!(AI_QUERY_VIEWS, rest.as_slice());
    // Die Typregel lässt BLOB genau für q_page_html.body zu.
    assert!(read_api::type_allowed("q_page_html", "body", "BLOB"));
    assert!(!read_api::type_allowed("q_page_html", "address", "BLOB"));
    assert!(!read_api::type_allowed("q_urls", "hash", "BLOB"));
    assert!(read_api::type_allowed("q_urls", "hash", "TEXT"));
}
