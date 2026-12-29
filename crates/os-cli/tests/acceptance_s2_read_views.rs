// acceptance: independent
//! Unabhängige Abnahmetests zu OUT-276 (Lesesichten `q_page_html` und `q_response_headers`, neue Manifest-Schlüssel),
//! nur aus der Spec geschrieben. Jeder Test crawlt die eigene Fixture `tests/fixtures/acc-s2-read-views` (über das
//! CLI-Binary bzw. für die Basic-Anmeldung aus dem Schlüsselspeicher über `os_engine::testing`) und liest die Datei
//! danach wie ein fremder Leser: eigene SQLite-Verbindung (`file:<pfad>?mode=ro`, keine Kollationen, keine
//! Funktionen) und ausschließlich die `q_`-Sichten.
//!
//! Der dekomprimierte Vergleich der zstd-Bodys mit der Fixture steht in
//! `crates/os-store/tests/acceptance_s2_page_html_bodies.rs` (nur dort gibt es eine zstd-Bibliothek); hier wird der
//! Frame-Kopf ohne zstd-Bibliothek an den Bytes geprüft und `compression = 'none'` direkt verglichen.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use common::{resolve, Env, Run};
use os_store::ai::suggestions::Connection;

const SCENARIO: &str = "acc-s2-read-views";

/// Feste Liste der Header, deren Wert als Geheimnis gilt (OUT-276).
const REDACTED: [&str; 7] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "x-api-key",
    "api-key",
    "x-auth-token",
    "x-access-token",
];

/// Testgeheimnisse und Header-Werte der Fixture, die in keiner Textspalte einer `q_`-Sicht stehen dürfen.
const SECRETS: [&str; 9] = [
    "acc-s2-cookie-geheim-5b1e",
    "acc-s2-cookie2-geheim-8d4c",
    "acc-s2-authorization-wert-11",
    "acc-s2-proxy-authorization-wert-12",
    "acc-s2-cookie-header-wert-13",
    "acc-s2-x-api-key-wert-14",
    "acc-s2-api-key-wert-15",
    "acc-s2-x-auth-token-wert-16",
    "acc-s2-x-access-token-wert-17",
];

/// Namen der WHATWG-Encoding-Spezifikation (Abschnitt „Names and labels“).
const WHATWG_NAMES: &[&str] = &[
    "UTF-8",
    "IBM866",
    "ISO-8859-2",
    "ISO-8859-3",
    "ISO-8859-4",
    "ISO-8859-5",
    "ISO-8859-6",
    "ISO-8859-7",
    "ISO-8859-8",
    "ISO-8859-8-I",
    "ISO-8859-10",
    "ISO-8859-13",
    "ISO-8859-14",
    "ISO-8859-15",
    "ISO-8859-16",
    "KOI8-R",
    "KOI8-U",
    "macintosh",
    "windows-874",
    "windows-1250",
    "windows-1251",
    "windows-1252",
    "windows-1253",
    "windows-1254",
    "windows-1255",
    "windows-1256",
    "windows-1257",
    "windows-1258",
    "x-mac-cyrillic",
    "GBK",
    "gb18030",
    "Big5",
    "EUC-JP",
    "ISO-2022-JP",
    "Shift_JIS",
    "EUC-KR",
    "replacement",
    "UTF-16BE",
    "UTF-16LE",
    "x-user-defined",
];

// ---------------------------------------------------------------------------------------------------------------
// Fixture und Crawl

fn fixture_dir() -> PathBuf {
    // Aus dem eigenen Crate abgeleitet, nicht über `os_testsite::fixtures_root()`: In einem geteilten
    // Zielverzeichnis kann die Bibliothek aus einem anderen Arbeitsbaum stammen.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join(SCENARIO)
}

/// Fixture-Server mit Request-Log für die eigene Fixture.
async fn start_site() -> os_testsite::TestSite {
    os_testsite::TestSite::start_dir_with(
        fixture_dir(),
        os_testsite::SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

fn addr(path: &str) -> String {
    format!("http://site.test{path}")
}

/// Ausgelieferter Body einer statischen Datei der Fixture (ohne Platzhalter, also die Datei selbst).
fn file_bytes(rel: &str) -> Vec<u8> {
    let mut path = fixture_dir();
    for part in rel.split('/') {
        path.push(part);
    }
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `body` einer Route aus der `scenario.toml` der Fixture.
fn route_body(route_path: &str) -> Vec<u8> {
    let text = std::fs::read_to_string(fixture_dir().join(os_testsite::SCENARIO_FILE)).unwrap();
    let scenario = os_testsite::Scenario::parse(&text).unwrap();
    scenario
        .routes
        .iter()
        .find(|r| r.path == route_path)
        .and_then(|r| r.body.clone())
        .unwrap_or_else(|| panic!("Route {route_path} ohne body"))
        .into_bytes()
}

/// `big.html` wird mit `body_size = 524288` ausgeliefert: die Datei, mit Leerzeichen aufgefüllt.
const BIG_SIZE: usize = 524_288;

fn big_bytes() -> Vec<u8> {
    let mut b = file_bytes("big.html");
    b.resize(BIG_SIZE, b' ');
    b
}

/// Erwartete Bodys aller HTML-Antworten der Fixture mit festem Pfad auf `site.test`.
fn expected_bodies() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = [
        ("/", "index.html"),
        ("/enc-utf8.html", "enc-utf8.html"),
        ("/enc-latin1.html", "enc-latin1.html"),
        ("/enc-meta.html", "enc-meta.html"),
        ("/enc-none.html", "enc-none.html"),
        ("/gzip.html", "gzip.html"),
        ("/br.html", "br.html"),
        ("/headers.html", "headers.html"),
        ("/chain/c.html", "chain/c.html"),
    ]
    .iter()
    .map(|(p, f)| (addr(p), file_bytes(f)))
    .collect();
    v.push((addr("/big.html"), big_bytes()));
    v.push((addr("/empty.html"), Vec::new()));
    v.push((
        addr("/redirect-with-body"),
        route_body("/redirect-with-body"),
    ));
    v.push((addr("/missing.html"), route_body("/missing.html")));
    v
}

struct Crawled {
    _env: Env,
    _site: os_testsite::TestSite,
    run: Run,
    file: PathBuf,
}

/// CLI-Crawl ab `start` mit `--resolve`-Regel `resolve_rule`; liefert die einzige Crawl-Datei.
async fn crawl_cli(
    env: Env,
    site: os_testsite::TestSite,
    resolve_rule: String,
    source: &[&str],
    sets: &[&str],
) -> Crawled {
    let mut args: Vec<String> = source.iter().map(|s| s.to_string()).collect();
    args.extend(["--resolve".to_string(), resolve_rule]);
    for s in ["threads=1", "robots.retries=0"].iter().chain(sets) {
        args.push("--set".into());
        args.push((*s).to_string());
    }
    let run = env.run_async(args).await;
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "genau eine Crawl-Datei\n{}", run.dump());
    let file = files[0].clone();
    Crawled {
        _env: env,
        _site: site,
        run,
        file,
    }
}

/// Crawl der Fixture ab `start` (Spider-Modus) mit den angegebenen Einstellungen.
async fn crawl(start: &str, sets: &[&str]) -> Crawled {
    let env = Env::new();
    let site = start_site().await;
    let rule = resolve(&site);
    let c = crawl_cli(env, site, rule, &["--crawl", start], sets).await;
    assert_eq!(c.run.code, 0, "{}", c.run.dump());
    c
}

/// Crawl der Fixture mit „HTML speichern“ und „HTTP-Header“.
async fn crawl_stored(extra: &[&str]) -> Crawled {
    let mut sets = vec!["extraction.store_html=true", "extraction.http_headers=true"];
    sets.extend_from_slice(extra);
    crawl("http://site.test/", &sets).await
}

// ---------------------------------------------------------------------------------------------------------------
// Fremder Leser: Standard-SQLite, nur lesend, nur `q_`-Sichten

fn open_ro(path: &Path) -> Connection {
    let url = reqwest::Url::from_file_path(path).expect("absoluter Pfad");
    Connection::open(format!("{url}?mode=ro")).unwrap_or_else(|e| panic!("{url}: {e}"))
}

/// SQL-Textliteral.
fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

/// Zeilen als Texte (`None` = `NULL`); Zahlen wandelt die Abfrage selbst per `CAST` um.
fn texts(conn: &Connection, sql: &str, columns: usize) -> Vec<Vec<Option<String>>> {
    let mut stmt = conn.prepare(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    stmt.query_map([], |r| {
        (0..columns)
            .map(|i| r.get::<_, Option<String>>(i))
            .collect::<Result<Vec<_>, _>>()
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn manifest(conn: &Connection) -> BTreeMap<String, Option<String>> {
    texts(conn, "SELECT key, value FROM q_manifest", 2)
        .into_iter()
        .map(|r| (r[0].clone().expect("key nie NULL"), r[1].clone()))
        .collect()
}

/// Wert eines Manifest-Schlüssels; der Schlüssel muss vorhanden sein.
fn manifest_value(conn: &Connection, key: &str) -> Option<String> {
    let m = manifest(conn);
    assert!(m.contains_key(key), "Manifest-Schlüssel {key} fehlt: {m:?}");
    m[key].clone()
}

#[derive(Debug)]
struct HtmlRow {
    address: String,
    encoding: Option<String>,
    compression: Option<String>,
    body_bytes: Option<i64>,
    truncated: Option<i64>,
    body_type: String,
    body: Vec<u8>,
}

fn html_rows(conn: &Connection, condition: &str) -> Vec<HtmlRow> {
    let sql = format!(
        "SELECT address, encoding, compression, body_bytes, truncated, typeof(body), CAST(body AS BLOB) \
         FROM q_page_html WHERE {condition} ORDER BY url_id"
    );
    let mut stmt = conn.prepare(&sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    stmt.query_map([], |r| {
        Ok(HtmlRow {
            address: r.get(0)?,
            encoding: r.get(1)?,
            compression: r.get(2)?,
            body_bytes: r.get(3)?,
            truncated: r.get(4)?,
            body_type: r.get(5)?,
            body: r.get::<_, Option<Vec<u8>>>(6)?.unwrap_or_default(),
        })
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

/// Die eine Zeile von `q_page_html` zu einer Adresse.
fn html_row(conn: &Connection, address: &str) -> HtmlRow {
    let mut rows = html_rows(conn, &format!("address = {}", lit(address)));
    assert_eq!(rows.len(), 1, "genau eine q_page_html-Zeile für {address}");
    rows.remove(0)
}

/// Namen aller `q_`-Sichten der Datei.
fn q_views(conn: &Connection) -> Vec<String> {
    texts(
        conn,
        "SELECT name FROM sqlite_master WHERE type = 'view' AND name LIKE 'q\\_%' ESCAPE '\\' ORDER BY name",
        1,
    )
    .into_iter()
    .map(|r| r[0].clone().unwrap())
    .collect()
}

fn view_columns(conn: &Connection, view: &str) -> Vec<String> {
    texts(
        conn,
        &format!("SELECT name FROM pragma_table_info({})", lit(view)),
        1,
    )
    .into_iter()
    .map(|r| r[0].clone().unwrap())
    .collect()
}

/// Treffer einer Zeichenkette in allen Textspalten aller `q_`-Sichten als `(sicht, spalte, anzahl)`.
fn text_hits(conn: &Connection, needle: &str) -> Vec<(String, String, i64)> {
    let mut hits = Vec::new();
    for view in q_views(conn) {
        for column in view_columns(conn, &view) {
            let n = count(
                conn,
                &format!(
                    "SELECT COUNT(*) FROM {v} WHERE typeof({c}) = 'text' AND instr({c}, {n}) > 0",
                    v = ident(&view),
                    c = ident(&column),
                    n = lit(needle)
                ),
            );
            if n > 0 {
                hits.push((view.clone(), column, n));
            }
        }
    }
    hits
}

// ---------------------------------------------------------------------------------------------------------------
// zstd-Frame-Kopf ohne zstd-Bibliothek (RFC 8878, Abschnitt 3.1.1)

#[derive(Debug)]
struct FrameInfo {
    dictionary_flag: u8,
    content_size: Option<u64>,
    /// Nach dem letzten Block (und der optionalen Prüfsumme) ist der BLOB zu Ende: genau ein Frame.
    single_frame: bool,
}

fn zstd_frame(b: &[u8]) -> Result<FrameInfo, String> {
    if b.len() < 6 || b[..4] != [0x28, 0xB5, 0x2F, 0xFD] {
        return Err(format!(
            "keine zstd-Kennzahl: {:02x?}",
            &b[..b.len().min(4)]
        ));
    }
    let fhd = b[4];
    let fcs_flag = fhd >> 6;
    let single_segment = fhd & 0x20 != 0;
    let checksum = fhd & 0x04 != 0;
    let dictionary_flag = fhd & 0x03;
    if fhd & 0x08 != 0 {
        return Err("reserviertes Bit im Frame-Kopf gesetzt".into());
    }
    let mut i = 5;
    if !single_segment {
        i += 1; // Window_Descriptor
    }
    i += [0usize, 1, 2, 4][usize::from(dictionary_flag)];
    let fcs_size = match fcs_flag {
        0 if single_segment => 1,
        0 => 0,
        1 => 2,
        2 => 4,
        _ => 8,
    };
    if i + fcs_size > b.len() {
        return Err("Frame-Kopf abgeschnitten".into());
    }
    let content_size = (fcs_size > 0).then(|| {
        let mut v = 0u64;
        for (k, byte) in b[i..i + fcs_size].iter().enumerate() {
            v |= u64::from(*byte) << (8 * k);
        }
        if fcs_size == 2 {
            v + 256
        } else {
            v
        }
    });
    i += fcs_size;
    loop {
        if i + 3 > b.len() {
            return Err("Blockkopf fehlt".into());
        }
        let h = u32::from(b[i]) | (u32::from(b[i + 1]) << 8) | (u32::from(b[i + 2]) << 16);
        i += 3;
        let last = h & 1 == 1;
        let size = (h >> 3) as usize;
        i += match (h >> 1) & 3 {
            0 | 2 => size,
            1 => 1,
            _ => return Err("reservierter Blocktyp".into()),
        };
        if i > b.len() {
            return Err("Block über das Ende hinaus".into());
        }
        if last {
            break;
        }
    }
    if checksum {
        i += 4;
    }
    Ok(FrameInfo {
        dictionary_flag,
        content_size,
        single_frame: i == b.len(),
    })
}

/// Prüft einen neu geschriebenen `body` mit `compression = 'zstd'`: Kennzahl, ein Frame, keine Wörterbuch-Kennung,
/// Inhaltsgröße im Kopf gleich `body_bytes`.
fn assert_new_zstd_frame(row: &HtmlRow) {
    let frame = zstd_frame(&row.body).unwrap_or_else(|e| panic!("{}: {e}", row.address));
    assert!(
        frame.single_frame,
        "{}: body ist nicht genau ein Frame",
        row.address
    );
    assert_eq!(
        frame.dictionary_flag, 0,
        "{}: Wörterbuch-Kennung im Frame-Kopf",
        row.address
    );
    let size = frame
        .content_size
        .unwrap_or_else(|| panic!("{}: Inhaltsgröße fehlt im Frame-Kopf", row.address));
    assert_eq!(
        Some(size as i64),
        row.body_bytes,
        "{}: Inhaltsgröße im Frame-Kopf ≠ body_bytes",
        row.address
    );
}

// ---------------------------------------------------------------------------------------------------------------
// q_page_html

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_fetched_html_response_has_exactly_one_q_page_html_row() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    let html = "u.crawled = 1 AND u.status_code > 0 AND lower(u.content_type) LIKE 'text/html%'";
    let per_url = texts(
        &conn,
        &format!(
            "SELECT u.address, CAST((SELECT COUNT(*) FROM q_page_html p WHERE p.url_id = u.url_id) AS TEXT) \
             FROM q_urls u WHERE {html}"
        ),
        2,
    );
    let addresses: BTreeSet<String> = per_url.iter().map(|r| r[0].clone().unwrap()).collect();
    for (address, _) in expected_bodies() {
        assert!(
            addresses.contains(&address),
            "{address} fehlt unter den HTML-Antworten in q_urls: {addresses:?}"
        );
    }
    for r in &per_url {
        assert_eq!(
            r[1].as_deref(),
            Some("1"),
            "{:?}: Zeilen in q_page_html",
            r[0]
        );
    }
    // Keine Zeile ohne HTML-Antwort, `address` wie in q_urls.
    assert_eq!(
        count(
            &conn,
            &format!(
                "SELECT COUNT(*) FROM q_page_html p WHERE p.url_id NOT IN (SELECT u.url_id FROM q_urls u WHERE {html})"
            )
        ),
        0,
        "q_page_html-Zeilen ohne HTML-Antwort"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_page_html p JOIN q_urls u ON u.url_id = p.url_id WHERE p.address IS NOT u.address"
        ),
        0,
        "address weicht von q_urls ab"
    );
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bodies_have_the_fixture_size_and_new_zstd_frames_name_it_in_the_header() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    for (address, expected) in expected_bodies() {
        let row = html_row(&conn, &address);
        assert_eq!(row.body_type, "blob", "{address}: typeof(body)");
        assert_eq!(
            row.body_bytes,
            Some(expected.len() as i64),
            "{address}: body_bytes (unkomprimierte Länge, auch bei gzip/br-Auslieferung)"
        );
        assert_eq!(row.truncated, Some(0), "{address}: truncated");
        match row.compression.as_deref() {
            Some("none") => assert!(
                row.body == expected,
                "{address}: body nicht byte-gleich mit der Fixture"
            ),
            Some("zstd") => assert_new_zstd_frame(&row),
            other => panic!("{address}: unbekannte compression {other:?}"),
        }
    }
    // Jede neu geschriebene Zeile: body_bytes gesetzt, compression bekannt, zstd-Frames mit Inhaltsgröße.
    for row in html_rows(&conn, "1") {
        assert!(row.body_bytes.is_some(), "{}: body_bytes NULL", row.address);
        assert!(row.truncated.is_some(), "{}: truncated NULL", row.address);
        match row.compression.as_deref() {
            Some("none") => assert_eq!(
                Some(row.body.len() as i64),
                row.body_bytes,
                "{}",
                row.address
            ),
            Some("zstd") => assert_new_zstd_frame(&row),
            other => panic!("{}: unbekannte compression {other:?}", row.address),
        }
    }
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_html_body_has_a_row_with_body_bytes_zero() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    let row = html_row(&conn, &addr("/empty.html"));
    assert_eq!(row.body_bytes, Some(0));
    if row.compression.as_deref() == Some("zstd") {
        assert_new_zstd_frame(&row);
    } else {
        assert_eq!(row.compression.as_deref(), Some("none"));
        assert!(row.body.is_empty());
    }
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn encoding_is_the_whatwg_name_and_never_null() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    let enc = |path: &str| html_row(&conn, &addr(path)).encoding;
    // UTF-8 über den Header (Standard-Auslieferung `text/html; charset=utf-8`)
    assert_eq!(enc("/enc-utf8.html").as_deref(), Some("UTF-8"));
    // Label ISO-8859-1 über den Header → windows-1252
    assert_eq!(enc("/enc-latin1.html").as_deref(), Some("windows-1252"));
    // Zeichensatz nur im Meta-Tag (Label iso-8859-2) → WHATWG-Name ISO-8859-2
    assert_eq!(enc("/enc-meta.html").as_deref(), Some("ISO-8859-2"));
    // Ohne jede Angabe: Rückfallwert der Erkennung; die Spec nennt ihn nicht, zugesichert ist ein gültiger Name.
    let fallback = enc("/enc-none.html").expect("encoding nie NULL");
    assert!(
        WHATWG_NAMES.contains(&fallback.as_str()),
        "Rückfallwert {fallback:?} ist kein WHATWG-Name"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_page_html WHERE encoding IS NULL"
        ),
        0
    );
    for r in texts(&conn, "SELECT address, encoding FROM q_page_html", 2) {
        let name = r[1].clone().unwrap();
        assert!(
            WHATWG_NAMES.contains(&name.as_str()),
            "{:?}: {name:?} ist kein WHATWG-Name",
            r[0]
        );
    }
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_over_max_page_size_is_truncated_and_all_other_rows_are_not() {
    // 64 KB Grenze; big.html hat 512 KiB, alle übrigen Seiten der Fixture liegen weit darunter.
    let c = crawl_stored(&["limits.max_page_kb=64"]).await;
    let conn = open_ro(&c.file);
    let big = html_row(&conn, &addr("/big.html"));
    assert_eq!(big.truncated, Some(1), "big.html truncated");
    let stored = big.body_bytes.expect("body_bytes gesetzt");
    assert!(
        stored > 0 && (stored as usize) < BIG_SIZE,
        "body_bytes {stored} ist die gespeicherte (abgeschnittene) Länge"
    );
    match big.compression.as_deref() {
        Some("zstd") => assert_new_zstd_frame(&big),
        Some("none") => {
            assert_eq!(big.body.len() as i64, stored);
            assert!(big_bytes().starts_with(&big.body), "Anfang der Seite");
        }
        other => panic!("unbekannte compression {other:?}"),
    }
    let others = html_rows(&conn, &format!("address <> {}", lit(&addr("/big.html"))));
    assert!(!others.is_empty());
    for row in others {
        assert_eq!(row.truncated, Some(0), "{}", row.address);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// q_response_headers

fn headers_of(conn: &Connection, address: &str) -> Vec<(i64, String, Option<String>)> {
    let sql = format!(
        "SELECT position, name, value FROM q_response_headers WHERE address = {} ORDER BY position",
        lit(address)
    );
    let mut stmt = conn.prepare(&sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn values_named(headers: &[(i64, String, Option<String>)], name: &str) -> Vec<Option<String>> {
    headers
        .iter()
        .filter(|h| h.1 == name)
        .map(|h| h.2.clone())
        .collect()
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn response_headers_have_lowercase_names_and_link_rows_keep_the_response_order() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    let h = headers_of(&conn, &addr("/headers.html"));
    assert!(!h.is_empty(), "keine Header für /headers.html");
    // zwei link-Zeilen, nach position in der Reihenfolge der Antwort (absichtlich nicht alphabetisch)
    assert_eq!(
        values_named(&h, "link"),
        vec![
            Some("<http://z-first.test/>; rel=preconnect".to_string()),
            Some("<http://a-second.test/>; rel=preconnect".to_string()),
        ]
    );
    for (name, value) in [
        ("x-robots-tag", "noarchive"),
        ("content-type", "text/html; charset=utf-8"),
        ("content-encoding", "gzip"),
        ("last-modified", "Wed, 21 Oct 2015 07:28:00 GMT"),
        ("cache-control", "max-age=60"),
        ("vary", "Accept-Encoding"),
        ("etag", "\"abc\""),
    ] {
        assert_eq!(
            values_named(&h, name),
            vec![Some(value.to_string())],
            "genau eine Zeile {name}"
        );
    }
    // Namen überall kleingeschrieben; position je URL eindeutig und gesetzt.
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_response_headers WHERE name IS NULL OR name <> lower(name)"
        ),
        0
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM (SELECT url_id, position FROM q_response_headers \
             GROUP BY url_id, position HAVING COUNT(*) > 1)"
        ),
        0,
        "position je URL eindeutig"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_response_headers WHERE position IS NULL"
        ),
        0
    );
    // Nur Antwort-Header: typische Request-Header erscheinen nie.
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_response_headers \
             WHERE name IN ('user-agent', 'accept', 'accept-language', 'host', 'referer')"
        ),
        0
    );
    // url_id und address wie in q_urls
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_response_headers h LEFT JOIN q_urls u ON u.url_id = h.url_id \
             WHERE u.url_id IS NULL OR h.address IS NOT u.address"
        ),
        0
    );
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_cookie_rows_are_omitted_and_secret_headers_are_redacted() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_response_headers WHERE name IN ('set-cookie', 'set-cookie2')"
        ),
        0,
        "set-cookie/set-cookie2 ausgelassen"
    );
    let h = headers_of(&conn, &addr("/headers.html"));
    for name in REDACTED {
        assert_eq!(
            values_named(&h, name),
            vec![Some("<redacted>".to_string())],
            "{name}"
        );
    }
    assert_eq!(values_named(&h, "etag"), vec![Some("\"abc\"".to_string())]);
    for secret in SECRETS {
        assert_eq!(
            text_hits(&conn, secret),
            Vec::<(String, String, i64)>::new(),
            "Testgeheimnis {secret} in einer q_-Sicht"
        );
    }
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn basic_credentials_from_the_secret_store_and_cookie_secrets_never_appear_in_q_views() {
    const USER: &str = "acc-s2-nutzer";
    const PASSWORD: &str = "acc-s2-passwort-3e9f";
    let secrets = Arc::new(os_fetch::MemorySecretStore::new());
    secrets.set("acc-s2/basic", PASSWORD);
    let mut deps = os_engine::testing::test_deps();
    deps.secrets = secrets;
    let mut cfg = os_model::CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.extraction.http_headers = true;
    cfg.auth.basic.push(os_model::BasicAuth {
        prefix: "http://site.test/".to_string(),
        username: USER.to_string(),
        secret_ref: "acc-s2/basic".to_string(),
    });
    let fx =
        os_engine::testing::crawl_dir_with(&fixture_dir(), "http://site.test/", cfg, deps).await;
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{USER}:{PASSWORD}"));
    // Voraussetzung: die Anmeldung wurde wirklich gesendet.
    assert!(
        fx.site.requests().iter().any(|r| r
            .headers
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("authorization") && v.contains(&token))),
        "kein Abruf mit Basic-Anmeldung"
    );
    let conn = open_ro(&fx.dir.path().join("crawl.ospider"));
    assert!(
        count(&conn, "SELECT COUNT(*) FROM q_page_html") > 0,
        "Quelltext gespeichert"
    );
    assert!(
        count(&conn, "SELECT COUNT(*) FROM q_response_headers") > 0,
        "Header gespeichert"
    );
    for needle in [PASSWORD, token.as_str()]
        .into_iter()
        .chain(SECRETS.iter().copied())
    {
        assert_eq!(
            text_hits(&conn, needle),
            Vec::<(String, String, i64)>::new(),
            "{needle} in einer q_-Sicht"
        );
    }
    // Der gesendete Authorization-Request-Header erscheint nicht als Antwort-Header.
    assert_eq!(
        count(
            &conn,
            &format!(
                "SELECT COUNT(*) FROM q_response_headers WHERE name = 'authorization' AND address <> {}",
                lit(&addr("/headers.html"))
            )
        ),
        0
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Manifest

/// Start-Zeile in q_urls (`status_code` als Text, `status`).
fn start_row(conn: &Connection, address: &str) -> (Option<String>, Option<String>) {
    let rows = texts(
        conn,
        &format!(
            "SELECT CAST(status_code AS TEXT), status FROM q_urls WHERE address = {}",
            lit(address)
        ),
        2,
    );
    assert_eq!(rows.len(), 1, "Startzeile {address} in q_urls");
    (rows[0][0].clone(), rows[0][1].clone())
}

fn start_status(conn: &Connection) -> (Option<String>, Option<String>) {
    (
        manifest_value(conn, "start_url_status_code"),
        manifest_value(conn, "start_url_status"),
    )
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manifest_names_both_switches_and_the_start_url_status() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    assert_eq!(manifest_value(&conn, "html_stored").as_deref(), Some("1"));
    assert_eq!(
        manifest_value(&conn, "response_headers_stored").as_deref(),
        Some("1")
    );
    assert_eq!(
        start_status(&conn),
        (Some("200".to_string()), Some("OK".to_string()))
    );
    assert_eq!(start_status(&conn), start_row(&conn, &addr("/")));
    assert_eq!(
        manifest_value(&conn, "read_api_version").as_deref(),
        Some("1")
    );
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn start_url_status_matches_the_start_row_even_if_the_start_url_was_written_differently() {
    let c = crawl("http://SITE.test:80/", &[]).await;
    let conn = open_ro(&c.file);
    assert_eq!(
        start_status(&conn),
        (Some("200".to_string()), Some("OK".to_string()))
    );
    assert_eq!(start_status(&conn), start_row(&conn, &addr("/")));
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_url_blocked_by_robots_txt_has_status_0_blocked_by_robots_txt() {
    let c = crawl("http://blocked.test/", &[]).await;
    let conn = open_ro(&c.file);
    assert_eq!(
        start_status(&conn),
        (
            Some("0".to_string()),
            Some("Blocked by Robots.txt".to_string())
        )
    );
    assert_eq!(
        start_status(&conn),
        start_row(&conn, "http://blocked.test/")
    );
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreachable_start_url_has_status_0_and_the_status_text_of_its_row() {
    // Ein Port ohne Listener: Verbindung abgelehnt, keine Verbindung nach außen.
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let env = Env::new();
    let site = start_site().await;
    let c = crawl_cli(
        env,
        site,
        format!("*.test=127.0.0.1:{closed}"),
        &["--crawl", "http://down.test/"],
        &[],
    )
    .await;
    let conn = open_ro(&c.file);
    let (code, status) = start_status(&conn);
    assert_eq!(code.as_deref(), Some("0"), "{}", c.run.dump());
    assert!(
        status.as_deref().is_some_and(|s| !s.is_empty()),
        "Statustext gesetzt"
    );
    assert_eq!((code, status), start_row(&conn, "http://down.test/"));
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_list_mode_both_start_url_keys_are_null() {
    let env = Env::new();
    let list = env.work.path().join("liste.txt");
    std::fs::write(
        &list,
        "http://site.test/enc-utf8.html\nhttp://site.test/headers.html\n",
    )
    .unwrap();
    let site = start_site().await;
    let rule = resolve(&site);
    let list_arg = list.to_string_lossy().into_owned();
    let c = crawl_cli(env, site, rule, &["--crawl-list", &list_arg], &[]).await;
    assert_eq!(c.run.code, 0, "{}", c.run.dump());
    let conn = open_ro(&c.file);
    assert_eq!(start_status(&conn), (None, None));
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_both_switches_off_the_views_exist_and_are_empty() {
    let c = crawl("http://site.test/", &[]).await;
    let conn = open_ro(&c.file);
    let views = q_views(&conn);
    for view in ["q_page_html", "q_response_headers"] {
        assert!(views.contains(&view.to_string()), "{view} fehlt: {views:?}");
        assert_eq!(
            count(&conn, &format!("SELECT COUNT(*) FROM {view}")),
            0,
            "{view}"
        );
    }
    assert_eq!(manifest_value(&conn, "html_stored").as_deref(), Some("0"));
    assert_eq!(
        manifest_value(&conn, "response_headers_stored").as_deref(),
        Some("0")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Weiterleitungen, Fehlerseiten

/// `(url_id, redirect_url)` der Zeile mit dieser Adresse.
fn redirect_of(conn: &Connection, address: &str) -> (String, Option<String>) {
    let rows = texts(
        conn,
        &format!(
            "SELECT CAST(url_id AS TEXT), redirect_url FROM q_urls WHERE address = {}",
            lit(address)
        ),
        2,
    );
    assert_eq!(
        rows.len(),
        1,
        "genau eine q_urls-Zeile mit address = {address:?}"
    );
    (rows[0][0].clone().unwrap(), rows[0][1].clone())
}

fn html_count(conn: &Connection, url_id: &str) -> i64 {
    count(
        conn,
        &format!("SELECT COUNT(*) FROM q_page_html WHERE url_id = {url_id}"),
    )
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_chain_is_followed_through_redirect_url_equal_to_address() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    // /chain/a -> /chain/b -> /chain/c.html, Weiterleitungen ohne Body
    let (a_id, a_to) = redirect_of(&conn, &addr("/chain/a"));
    let b_addr = a_to.expect("redirect_url von /chain/a");
    let (b_id, b_to) = redirect_of(&conn, &b_addr);
    let c_addr = b_to.expect("redirect_url von /chain/b");
    let (c_id, c_to) = redirect_of(&conn, &c_addr);
    assert_eq!(b_addr, addr("/chain/b"));
    assert_eq!(c_addr, addr("/chain/c.html"));
    assert_eq!(c_to, None);
    let location = |id: &str| {
        texts(
            &conn,
            &format!(
                "SELECT value FROM q_response_headers WHERE url_id = {id} AND name = 'location'"
            ),
            1,
        )
        .into_iter()
        .map(|r| r[0].clone())
        .collect::<Vec<_>>()
    };
    assert_eq!(location(&a_id), vec![Some("/chain/b".to_string())]);
    assert_eq!(location(&b_id), vec![Some("/chain/c.html".to_string())]);
    assert_eq!(html_count(&conn, &a_id), 0, "/chain/a ohne Body");
    assert_eq!(html_count(&conn, &b_id), 0, "/chain/b ohne Body");
    assert_eq!(html_count(&conn, &c_id), 1, "/chain/c.html");

    // Nicht-ASCII im Pfad (/chain/idn-b-ü) und zuletzt im Hostnamen (bücher.test, extern)
    let (x_id, x_to) = redirect_of(&conn, &addr("/chain/idn-a"));
    let y_addr = x_to.expect("redirect_url von /chain/idn-a");
    let (y_id, y_to) = redirect_of(&conn, &y_addr);
    let z_addr = y_to.expect("redirect_url von /chain/idn-b-ü");
    let (z_id, z_to) = redirect_of(&conn, &z_addr);
    assert_eq!(z_to, None);
    assert!(
        z_addr.contains("bücher.test") || z_addr.contains("xn--bcher-kva.test"),
        "Ziel auf dem IDN-Host: {z_addr}"
    );
    assert_eq!(html_count(&conn, &x_id), 0);
    assert_eq!(html_count(&conn, &y_id), 0);
    // Antwort mit HTML-Inhalt, auch für eine externe URL
    assert_eq!(html_count(&conn, &z_id), 1, "{z_addr}");
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_with_an_html_body_and_a_404_page_each_have_a_row() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    for (path, status) in [("/redirect-with-body", "301"), ("/missing.html", "404")] {
        let rows = texts(
            &conn,
            &format!(
                "SELECT CAST(status_code AS TEXT) FROM q_urls WHERE address = {}",
                lit(&addr(path))
            ),
            1,
        );
        assert_eq!(rows, vec![vec![Some(status.to_string())]], "{path}");
        let row = html_row(&conn, &addr(path));
        assert_eq!(
            row.body_bytes,
            Some(route_body(path).len() as i64),
            "{path}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// q_columns und bisherige Sichten

/// Spalten der neuen Sichten laut OUT-276 mit dem Typ, der aus ihrer Bedeutung folgt.
const NEW_VIEWS: &[(&str, &[(&str, &str)])] = &[
    (
        "q_page_html",
        &[
            ("url_id", "INTEGER"),
            ("address", "TEXT"),
            ("encoding", "TEXT"),
            ("compression", "TEXT"),
            ("body_bytes", "INTEGER"),
            ("truncated", "INTEGER"),
            ("body", "BLOB"),
        ],
    ),
    (
        "q_response_headers",
        &[
            ("url_id", "INTEGER"),
            ("address", "TEXT"),
            ("position", "INTEGER"),
            ("name", "TEXT"),
            ("value", "TEXT"),
        ],
    ),
];

fn q_columns_of(conn: &Connection, view: &str) -> Vec<(String, String, String)> {
    texts(
        conn,
        &format!(
            "SELECT \"column\", type, description FROM q_columns WHERE view = {}",
            lit(view)
        ),
        3,
    )
    .into_iter()
    .map(|r| {
        (
            r[0].clone().unwrap_or_default(),
            r[1].clone().unwrap_or_default(),
            r[2].clone().unwrap_or_default(),
        )
    })
    .collect()
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn q_columns_describes_both_new_views_and_blob_only_for_q_page_html_body() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    let views = q_views(&conn);
    for (view, spec_columns) in NEW_VIEWS {
        assert!(views.contains(&view.to_string()), "{view} fehlt: {views:?}");
        let actual: BTreeSet<String> = view_columns(&conn, view).into_iter().collect();
        let wanted: BTreeSet<String> = spec_columns.iter().map(|(c, _)| c.to_string()).collect();
        assert_eq!(actual, wanted, "Spalten von {view}");
        let described: BTreeMap<String, String> = q_columns_of(&conn, view)
            .into_iter()
            .map(|(c, t, _)| (c, t))
            .collect();
        for (column, ty) in *spec_columns {
            assert_eq!(
                described.get(*column).map(String::as_str),
                Some(*ty),
                "q_columns {view}.{column}"
            );
        }
    }
    // q_columns beschreibt jede Spalte jeder q_-Sicht, mit Typ und nicht leerer Beschreibung.
    for view in &views {
        let actual: BTreeSet<String> = view_columns(&conn, view).into_iter().collect();
        let described = q_columns_of(&conn, view);
        let names: BTreeSet<String> = described.iter().map(|(c, _, _)| c.clone()).collect();
        assert_eq!(names, actual, "q_columns für {view}");
        for (column, ty, description) in described {
            assert!(
                ["INTEGER", "REAL", "TEXT", "BLOB"].contains(&ty.as_str()),
                "{view}.{column}: Typ {ty:?}"
            );
            assert!(
                !description.trim().is_empty(),
                "{view}.{column}: Beschreibung"
            );
        }
    }
    assert_eq!(
        texts(
            &conn,
            "SELECT view, \"column\" FROM q_columns WHERE type = 'BLOB'",
            2
        ),
        vec![vec![
            Some("q_page_html".to_string()),
            Some("body".to_string())
        ]],
        "BLOB genau für q_page_html.body"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM q_page_html WHERE typeof(body) NOT IN ('blob')"
        ),
        0
    );
}

/// Spalten und Typen der bisherigen sechs Sichten (Leseschnittstelle Version 1 vor OUT-276).
const PREVIOUS_VIEWS: &[(&str, &[(&str, &str)])] = &[
    ("q_manifest", &[("key", "TEXT"), ("value", "TEXT")]),
    ("q_config", &[("osconfig", "TEXT"), ("updated_at", "TEXT")]),
    (
        "q_urls",
        &[
            ("url_id", "INTEGER"),
            ("address", "TEXT"),
            ("is_internal", "INTEGER"),
            ("crawled", "INTEGER"),
            ("content_type", "TEXT"),
            ("status_code", "INTEGER"),
            ("status", "TEXT"),
            ("indexability", "TEXT"),
            ("indexability_status", "TEXT"),
            ("title_1", "TEXT"),
            ("meta_description_1", "TEXT"),
            ("h1_1", "TEXT"),
            ("h2_1", "TEXT"),
            ("canonical_link_element_1", "TEXT"),
            ("word_count", "INTEGER"),
            ("size_bytes", "INTEGER"),
            ("transferred_bytes", "INTEGER"),
            ("response_time", "REAL"),
            ("crawl_depth", "INTEGER"),
            ("folder_depth", "INTEGER"),
            ("inlinks", "INTEGER"),
            ("unique_inlinks", "INTEGER"),
            ("outlinks", "INTEGER"),
            ("unique_outlinks", "INTEGER"),
            ("external_outlinks", "INTEGER"),
            ("redirect_url", "TEXT"),
            ("redirect_type", "TEXT"),
            ("http_version", "TEXT"),
            ("hash", "TEXT"),
            ("last_modified", "TEXT"),
            ("crawl_timestamp", "TEXT"),
        ],
    ),
    (
        "q_links",
        &[
            ("source_url_id", "INTEGER"),
            ("target_url_id", "INTEGER"),
            ("source_address", "TEXT"),
            ("target_address", "TEXT"),
            ("type", "TEXT"),
            ("anchor", "TEXT"),
            ("alt_text", "TEXT"),
            ("follow", "INTEGER"),
            ("rel", "TEXT"),
            ("target", "TEXT"),
            ("path_type", "TEXT"),
            ("link_path", "TEXT"),
            ("link_position", "TEXT"),
            ("link_origin", "TEXT"),
            ("target_status_code", "INTEGER"),
        ],
    ),
    (
        "q_sitemap_urls",
        &[
            ("sitemap_url", "TEXT"),
            ("url_id", "INTEGER"),
            ("address", "TEXT"),
            ("lastmod", "TEXT"),
        ],
    ),
    (
        "q_columns",
        &[
            ("view", "TEXT"),
            ("column", "TEXT"),
            ("type", "TEXT"),
            ("description", "TEXT"),
        ],
    ),
];

/// Manifest-Schlüssel der Version 1 vor OUT-276 (OUT-233).
const PREVIOUS_MANIFEST_KEYS: &[&str] = &[
    "analysis_state",
    "completeness",
    "config_sha256",
    "crawl_id",
    "end_reason",
    "ended_at",
    "format",
    "last_writer_version",
    "list_source",
    "manifest_version",
    "mode",
    "name",
    "openspider_version",
    "project",
    "read_api_version",
    "schema_version",
    "start_url",
    "started_at",
    "state",
    "urls_crawled",
    "urls_total",
    "user_agent",
    "writer_kind",
];

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_previous_six_views_keep_their_columns_and_types_and_the_manifest_only_grows() {
    let c = crawl_stored(&[]).await;
    let conn = open_ro(&c.file);
    for (view, columns) in PREVIOUS_VIEWS {
        // Innerhalb der Hauptversion nur additiv: die bisherigen Spalten in derselben Reihenfolge, neue nur am Ende.
        let expected: Vec<String> = columns.iter().map(|(c, _)| c.to_string()).collect();
        let actual = view_columns(&conn, view);
        assert!(
            actual.len() >= expected.len() && actual[..expected.len()] == expected[..],
            "Spalten von {view}: {actual:?}"
        );
        let described: BTreeMap<String, String> = q_columns_of(&conn, view)
            .into_iter()
            .map(|(c, t, _)| (c, t))
            .collect();
        for (column, ty) in *columns {
            assert_eq!(
                described.get(*column).map(String::as_str),
                Some(*ty),
                "q_columns {view}.{column}"
            );
        }
    }
    let m = manifest(&conn);
    for key in PREVIOUS_MANIFEST_KEYS {
        assert!(m.contains_key(*key), "bisheriger Schlüssel {key} fehlt");
    }
    assert_eq!(m["format"].as_deref(), Some("ospider"));
    assert_eq!(m["read_api_version"].as_deref(), Some("1"));
}
