//! Lesesichten für Quelltext und Antwort-Header (06 OUT-276) gegen echte Crawls der Testsite: `out-basic-site` mit den
//! zusätzlichen Antworten aus `tests/fixtures/out-read-views` (Transportkodierungen, Zeichensätze, Mehrfach-Header,
//! Cookies, Geheimnis-Header, Basic-Anmeldung, Weiterleitungskette, Weiterleitung mit Body, 404, große Seite), dazu
//! Start-URL-Fälle (robots.txt, nicht erreichbar, andere Schreibweise) und Rendering (`crawl-m2-render`).
//!
//! Gelesen wird nur über die `q_`-Sichten der Crawl-Datei; Bodys werden mit `os_store::read_api::decode_page_body`
//! dekomprimiert, der Frame-Kopf wird ohne zstd-Bibliothek geprüft.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use os_engine::testing::{crawl_dir_with, crawl_fixture_with, test_deps, FixtureCrawl};
use os_model::{BasicAuth, CrawlConfig, RenderingMode};
use os_store::read_api::{self, REDACTED_RESPONSE_HEADERS};

const COOKIE_SECRET: &str = "S2-TESTGEHEIMNIS-7f3a";
const HEADER_SECRET: &str = "S2-TESTWERT";
const USERNAME: &str = "s2-pruefer";
const PASSWORD: &str = "S2-KENNWORT-9c1d";
/// `base64("s2-pruefer:S2-KENNWORT-9c1d")`, der Wert hinter `Authorization: Basic`.
const BASIC_TOKEN: &str = "czItcHJ1ZWZlcjpTMi1LRU5OV09SVC05YzFk";
/// „Max. Seitengröße“ des Haupt-Crawls in KB.
const MAX_PAGE_KB: u64 = 64;

// ---------------------------------------------------------------------------------------------------
// Szenario

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// `out-basic-site` plus die zusätzlichen Antworten aus `out-read-views` in einem temporären Verzeichnis.
fn read_views_site() -> tempfile::TempDir {
    let root = os_testsite::fixtures_root();
    let dir = tempfile::tempdir().unwrap();
    copy_tree(&root.join("out-basic-site"), dir.path());
    let extra = root.join("out-read-views");
    copy_tree(&extra.join("site"), dir.path());
    let scenario = dir.path().join("scenario.toml");
    let mut text = std::fs::read_to_string(&scenario).unwrap();
    text.push('\n');
    text.push_str(&std::fs::read_to_string(extra.join("routes.toml")).unwrap());
    std::fs::write(&scenario, text).unwrap();
    // Ein Link von der Startseite auf die zusätzlichen Antworten.
    let index = dir.path().join("index.html");
    let html = std::fs::read_to_string(&index).unwrap();
    assert!(html.contains("</nav>"));
    std::fs::write(
        &index,
        html.replacen("</nav>", "  <a href=\"/s2/\">S2</a>\n</nav>", 1),
    )
    .unwrap();
    dir
}

fn main_config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.extraction.http_headers = true;
    cfg.limits.max_page_kb = MAX_PAGE_KB;
    cfg.robots.retries = 0;
    cfg.auth.basic.push(BasicAuth {
        prefix: "http://127.0.0.1/s2/".into(),
        username: USERNAME.into(),
        secret_ref: "s2-basic".into(),
    });
    cfg
}

fn deps_with_secret() -> os_engine::EngineDeps {
    let mut deps = test_deps();
    let secrets = Arc::new(os_fetch::MemorySecretStore::new());
    secrets.set("s2-basic", PASSWORD);
    deps.secrets = secrets;
    deps
}

// ---------------------------------------------------------------------------------------------------
// Lesen über die Sichten

struct PageRow {
    url_id: i64,
    address: String,
    encoding: Option<String>,
    compression: String,
    body_bytes: Option<i64>,
    truncated: Option<i64>,
    body: Vec<u8>,
}

fn page_rows(fx: &FixtureCrawl) -> Vec<PageRow> {
    let conn = fx.file.conn();
    let mut stmt = conn
        .prepare(
            "SELECT url_id, address, encoding, compression, body_bytes, truncated, body FROM q_page_html ORDER BY url_id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok(PageRow {
            url_id: r.get(0)?,
            address: r.get(1)?,
            encoding: r.get(2)?,
            compression: r.get(3)?,
            body_bytes: r.get(4)?,
            truncated: r.get(5)?,
            body: r.get(6)?,
        })
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// `(position, name, value)` je URL-Adresse.
fn header_rows(fx: &FixtureCrawl) -> BTreeMap<String, Vec<(i64, String, String)>> {
    let conn = fx.file.conn();
    let mut stmt = conn
        .prepare("SELECT address, position, name, value FROM q_response_headers")
        .unwrap();
    let mut out: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    for row in stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .unwrap()
    {
        let (address, position, name, value) = row.unwrap();
        out.entry(address)
            .or_default()
            .push((position, name, value));
    }
    for rows in out.values_mut() {
        rows.sort();
    }
    out
}

/// `(url_id, address, content_type, status_code, status, redirect_url)` aus `q_urls`.
type UrlRow = (
    i64,
    String,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
);

fn url_rows(fx: &FixtureCrawl) -> Vec<UrlRow> {
    let conn = fx.file.conn();
    let mut stmt = conn
        .prepare(
            "SELECT url_id, address, content_type, status_code, status, redirect_url FROM q_urls ORDER BY url_id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn manifest(fx: &FixtureCrawl) -> BTreeMap<String, Option<String>> {
    let conn = fx.file.conn();
    let mut stmt = conn.prepare("SELECT key, value FROM q_manifest").unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn count(fx: &FixtureCrawl, sql: &str) -> i64 {
    fx.file.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Inhaltsgröße aus dem Kopf eines zstd-Frames, ohne zstd-Bibliothek (RFC 8878, 3.1.1). Prüft Kennzahl und
/// fehlende Wörterbuch-Kennung.
fn frame_content_size(frame: &[u8]) -> Option<u64> {
    assert!(frame.len() >= 6);
    assert_eq!(
        u32::from_le_bytes(frame[..4].try_into().unwrap()),
        0xFD2F_B528
    );
    let fhd = frame[4];
    assert_eq!(fhd & 0x03, 0, "keine Wörterbuch-Kennung");
    let single_segment = fhd & 0x20 != 0;
    let at = 5 + usize::from(!single_segment);
    let len = match fhd >> 6 {
        0 => usize::from(single_segment),
        1 => 2,
        2 => 4,
        _ => 8,
    };
    (len > 0).then(|| {
        let mut b = [0u8; 8];
        b[..len].copy_from_slice(&frame[at..at + len]);
        let v = u64::from_le_bytes(b);
        if len == 2 {
            v + 256
        } else {
            v
        }
    })
}

fn decoded(row: &PageRow) -> Vec<u8> {
    read_api::decode_page_body(&row.compression, &row.body, 1 << 20).unwrap()
}

/// Erwarteter Body einer URL der Testsite: Route-Body bzw. statische Datei, mit ersetzten Platzhaltern wie
/// `os-testsite` sie ausliefert (unkomprimiert).
fn expected_body(fx: &FixtureCrawl, site_dir: &Path, path: &str) -> Option<Vec<u8>> {
    let fill = |text: &str| {
        text.replace("{{BASE_URL}}", &fx.site.base_url())
            .replace("{{PORT2}}", &fx.site.port2().to_string())
            .replace("{{PORT}}", &fx.site.port().to_string())
    };
    let scenario = os_testsite::Scenario::parse(
        &std::fs::read_to_string(site_dir.join("scenario.toml")).unwrap(),
    )
    .unwrap();
    if let Some(route) = scenario
        .routes
        .iter()
        .find(|r| r.path == path && r.body.is_some())
    {
        let mut body = fill(route.body.as_deref().unwrap()).into_bytes();
        if let Some(size) = route.body_size {
            body.resize(size, b' ');
        }
        return Some(body);
    }
    let mut rel = site_dir.to_path_buf();
    for segment in path.split('/').filter(|s| !s.is_empty()) {
        rel.push(segment);
    }
    if path.ends_with('/') {
        rel.push("index.html");
    }
    let bytes = std::fs::read(&rel).ok()?;
    Some(match String::from_utf8(bytes) {
        Ok(text) => fill(&text).into_bytes(),
        Err(e) => e.into_bytes(),
    })
}

fn path_of<'a>(fx: &FixtureCrawl, address: &'a str) -> Option<&'a str> {
    address.strip_prefix(&fx.site.base_url())
}

fn row_by_path<'a>(fx: &FixtureCrawl, rows: &'a [PageRow], path: &str) -> &'a PageRow {
    rows.iter()
        .find(|r| path_of(fx, &r.address) == Some(path))
        .unwrap_or_else(|| panic!("keine Zeile in q_page_html für {path}"))
}

// ---------------------------------------------------------------------------------------------------
// Haupt-Crawl

// spec: OUT-276
#[tokio::test]
async fn stored_html_and_response_headers_are_readable_through_the_views() {
    let site_dir = read_views_site();
    let fx = crawl_dir_with(site_dir.path(), "/", main_config(), deps_with_secret()).await;
    let urls = url_rows(&fx);
    let rows = page_rows(&fx);

    // Genau eine Zeile je abgerufener HTML-Antwort (intern wie extern, jeder Statuscode).
    let html_responses: BTreeSet<i64> = urls
        .iter()
        .filter(|u| {
            u.2.as_deref().is_some_and(|ct| ct.starts_with("text/html")) && u.3.unwrap_or(0) > 0
        })
        .map(|u| u.0)
        .collect();
    let with_rows: Vec<i64> = rows.iter().map(|r| r.url_id).collect();
    let unique: BTreeSet<i64> = with_rows.iter().copied().collect();
    assert_eq!(unique.len(), with_rows.len(), "eine Zeile je URL");
    assert_eq!(
        unique, html_responses,
        "Zeilen in q_page_html = HTML-Antworten in q_urls"
    );

    // Byte-gleich mit der Fixture (auch bei gzip/br), Frame mit Inhaltsgröße = body_bytes.
    let mut compared = 0;
    for row in &rows {
        assert_eq!(row.compression, "zstd", "{}", row.address);
        assert!(row.encoding.is_some(), "encoding nie NULL: {}", row.address);
        let body = decoded(row);
        assert_eq!(
            row.body_bytes,
            Some(body.len() as i64),
            "body_bytes {}",
            row.address
        );
        assert_eq!(
            frame_content_size(&row.body),
            Some(body.len() as u64),
            "Frame-Kopf {}",
            row.address
        );
        let Some(path) = path_of(&fx, &row.address) else {
            continue;
        };
        let mut expected = expected_body(&fx, site_dir.path(), path)
            .unwrap_or_else(|| panic!("keine Fixture für {path}"));
        if row.truncated == Some(1) {
            expected.truncate(body.len());
        }
        assert_eq!(body, expected, "Body von {path}");
        compared += 1;
    }
    for path in [
        "/",
        "/about.html",
        "/faq.html",
        "/missing.html",
        "/s2/",
        "/s2/headers.html",
        "/s2/moved",
        "/s2/c.html",
        "/s2/secure.html",
        "/s2/empty.html",
    ] {
        row_by_path(&fx, &rows, path);
    }
    assert!(compared >= 15, "nur {compared} Bodys verglichen");

    // Transportkodierung aufgehoben: die gzip- und br-Seiten sind byte-gleich (oben), die Header nennen die Kodierung.
    let headers = header_rows(&fx);
    let header_values = |path: &str, name: &str| -> Vec<String> {
        headers
            .get(&fx.site.url(path))
            .map(|rows| {
                rows.iter()
                    .filter(|r| r.1 == name)
                    .map(|r| r.2.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(header_values("/about.html", "content-encoding"), ["gzip"]);
    assert_eq!(header_values("/faq.html", "content-encoding"), ["br"]);

    // Zeichensätze.
    let encoding = |path: &str| row_by_path(&fx, &rows, path).encoding.clone().unwrap();
    assert_eq!(encoding("/s2/utf8-header.html"), "UTF-8");
    assert_eq!(encoding("/s2/latin1-header.html"), "windows-1252");
    assert_eq!(encoding("/s2/meta-only.html"), "KOI8-R");
    // Ohne jede Angabe: Rückfallwert der Erkennung für ASCII-Inhalt.
    assert_eq!(encoding("/s2/no-charset.html"), "UTF-8");

    // Leerer Body: body_bytes 0, Frame nennt 0.
    let empty = row_by_path(&fx, &rows, "/s2/empty.html");
    assert_eq!(empty.body_bytes, Some(0));
    assert_eq!(frame_content_size(&empty.body), Some(0));

    // Große Seite: abgeschnitten an „Max. Seitengröße“; alle übrigen Zeilen nicht.
    let big = row_by_path(&fx, &rows, "/s2/big.html");
    assert_eq!(big.truncated, Some(1));
    assert_eq!(big.body_bytes, Some(decoded(big).len() as i64));
    assert!(big.body_bytes.unwrap() < 200_000);
    for row in rows.iter().filter(|r| r.url_id != big.url_id) {
        assert_eq!(row.truncated, Some(0), "{}", row.address);
    }

    // Antwort-Header: eine Zeile je Header, Namen klein, `link` in der Reihenfolge der Antwort.
    let h = headers
        .get(&fx.site.url("/s2/headers.html"))
        .expect("Header von /s2/headers.html");
    assert!(h.iter().all(|r| r.1 == r.1.to_ascii_lowercase()), "{h:?}");
    assert_eq!(
        header_values("/s2/headers.html", "link"),
        [
            "</assets/site.css>; rel=preload; as=style",
            "</assets/site.js>; rel=preload; as=script"
        ]
    );
    for (name, value) in [
        ("x-robots-tag", "noarchive"),
        ("content-type", "text/html; charset=utf-8"),
        ("content-encoding", "gzip"),
        ("last-modified", "Mon, 14 Dec 2026 08:00:00 GMT"),
        ("cache-control", "max-age=60, public"),
        ("vary", "Accept-Encoding"),
        ("etag", "\"abc\""),
    ] {
        assert_eq!(header_values("/s2/headers.html", name), [value], "{name}");
    }
    for name in REDACTED_RESPONSE_HEADERS {
        assert_eq!(
            header_values("/s2/headers.html", name),
            ["<redacted>"],
            "{name}"
        );
    }
    for rows in headers.values() {
        assert!(
            !rows
                .iter()
                .any(|r| r.1 == "set-cookie" || r.1 == "set-cookie2"),
            "{rows:?}"
        );
        assert!(
            !rows.iter().any(|r| r.1 == "user-agent" || r.1 == "accept"),
            "keine Request-Header: {rows:?}"
        );
    }

    // Weiterleitungskette /s2/a -> /s2/b -> /s2/c.html.
    let by_address: BTreeMap<&str, &UrlRow> = urls.iter().map(|u| (u.1.as_str(), u)).collect();
    let url = |path: &str| fx.site.url(path);
    let a = by_address[url("/s2/a").as_str()];
    let b = by_address[url("/s2/b").as_str()];
    let c = by_address[url("/s2/c.html").as_str()];
    assert_eq!(a.5.as_deref(), Some(b.1.as_str()), "redirect_url /s2/a");
    assert_eq!(b.5.as_deref(), Some(c.1.as_str()), "redirect_url /s2/b");
    assert_eq!(header_values("/s2/a", "location"), ["/s2/b"]);
    assert_eq!(header_values("/s2/b", "location"), ["/s2/c.html"]);
    let page_ids: BTreeSet<i64> = rows.iter().map(|r| r.url_id).collect();
    assert!(!page_ids.contains(&a.0) && !page_ids.contains(&b.0));
    assert!(page_ids.contains(&c.0));

    // Ziel mit Nicht-ASCII-Zeichen im Hostnamen und im Pfad: redirect_url zeichengleich mit address.
    let idn = by_address[url("/s2/idn").as_str()];
    let target = idn.5.as_deref().expect("redirect_url von /s2/idn");
    assert!(
        by_address.contains_key(target),
        "Ziel {target} fehlt in q_urls: {:?}",
        urls.iter().map(|u| &u.1).collect::<Vec<_>>()
    );
    assert!(!page_ids.contains(&idn.0));

    // Weiterleitung mit HTML-Body und 404-Seite: je eine Zeile.
    let moved = by_address[url("/s2/moved").as_str()];
    assert_eq!(moved.3, Some(301));
    assert!(page_ids.contains(&moved.0));
    let missing = by_address[url("/missing.html").as_str()];
    assert_eq!(missing.3, Some(404));
    assert!(page_ids.contains(&missing.0));

    // Basic-Anmeldung wurde gesendet; weder Geheimnisse noch Anmeldedaten stehen in einer Sicht oder einem Body.
    assert!(fx.site.requests().iter().any(|r| {
        r.path_and_query == "/s2/secure.html"
            && r.headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v.contains(BASIC_TOKEN))
    }));
    let secrets = [COOKIE_SECRET, HEADER_SECRET, PASSWORD, BASIC_TOKEN];
    for view in read_api::VIEWS {
        let conn = fx.file.conn();
        let mut stmt = conn.prepare(&format!("SELECT * FROM {view}")).unwrap();
        let n = stmt.column_count();
        let mut q = stmt.query([]).unwrap();
        while let Some(row) = q.next().unwrap() {
            for i in 0..n {
                if let Ok(Some(text)) = row.get::<_, Option<String>>(i) {
                    for secret in secrets {
                        assert!(!text.contains(secret), "{view}: {secret} in {text}");
                    }
                }
            }
        }
    }
    for row in &rows {
        let body = String::from_utf8_lossy(&decoded(row)).into_owned();
        for secret in secrets {
            assert!(!body.contains(secret), "{}: {secret}", row.address);
        }
    }
    // Der Benutzername steht (als Teil der Konfiguration, kein Geheimnis) nur in q_config.
    assert_eq!(
        count(
            &fx,
            &format!("SELECT COUNT(*) FROM q_response_headers WHERE value LIKE '%{USERNAME}%'")
        ),
        0
    );

    // Manifest: Schalter an, Startzeile 200/OK wie in q_urls.
    let m = manifest(&fx);
    assert_eq!(m["html_stored"].as_deref(), Some("1"));
    assert_eq!(m["response_headers_stored"].as_deref(), Some("1"));
    assert_eq!(m["start_url_status_code"].as_deref(), Some("200"));
    assert_eq!(m["start_url_status"].as_deref(), Some("OK"));
    let start = by_address[url("/").as_str()];
    assert_eq!(
        (start.3.map(|c| c.to_string()), start.4.clone()),
        (
            m["start_url_status_code"].clone(),
            m["start_url_status"].clone()
        )
    );
}

// spec: OUT-276
#[tokio::test]
async fn with_both_switches_off_the_views_exist_and_are_empty() {
    let site_dir = read_views_site();
    let mut cfg = CrawlConfig::default();
    cfg.robots.retries = 0;
    let fx = crawl_dir_with(site_dir.path(), "/", cfg, test_deps()).await;
    assert!(count(&fx, "SELECT COUNT(*) FROM q_urls WHERE status_code = 200") > 5);
    assert_eq!(count(&fx, "SELECT COUNT(*) FROM q_page_html"), 0);
    assert_eq!(count(&fx, "SELECT COUNT(*) FROM q_response_headers"), 0);
    let m = manifest(&fx);
    assert_eq!(m["html_stored"].as_deref(), Some("0"));
    assert_eq!(m["response_headers_stored"].as_deref(), Some("0"));
}

// ---------------------------------------------------------------------------------------------------
// Start-URL im Manifest

fn small_site(robots: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        format!(
            "[[route]]\npath = \"/robots.txt\"\ncontent_type = \"text/plain\"\nbody = \"{robots}\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><html><head><title>Start</title></head><body><p>Start</p></body></html>",
    )
    .unwrap();
    dir
}

fn start_row_status(fx: &FixtureCrawl) -> (Option<String>, Option<String>) {
    fx.file
        .conn()
        .query_row(
            "SELECT CAST(u.status_code AS TEXT), u.status FROM q_urls u \
             WHERE u.address = (SELECT value FROM q_manifest WHERE key = 'start_url')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn manifest_start(fx: &FixtureCrawl) -> (Option<String>, Option<String>) {
    let m = manifest(fx);
    (
        m["start_url_status_code"].clone(),
        m["start_url_status"].clone(),
    )
}

// spec: OUT-276
#[tokio::test]
async fn the_manifest_names_the_status_of_the_start_url() {
    let mut cfg = CrawlConfig::default();
    cfg.robots.retries = 0;

    // Anders geschrieben als normalisiert: Großbuchstaben im Host und Standardport.
    let dir = small_site("User-agent: *\\nDisallow:\\n");
    let fx = crawl_dir_with(
        dir.path(),
        "http://Start.TEST:80/",
        cfg.clone(),
        test_deps(),
    )
    .await;
    assert_eq!(
        manifest(&fx)["start_url"].as_deref(),
        Some("http://start.test/")
    );
    assert_eq!(manifest_start(&fx), (Some("200".into()), Some("OK".into())));
    assert_eq!(manifest_start(&fx), start_row_status(&fx));

    // Per robots.txt gesperrt.
    let dir = small_site("User-agent: *\\nDisallow: /\\n");
    let fx = crawl_dir_with(dir.path(), "/", cfg.clone(), test_deps()).await;
    assert_eq!(
        manifest_start(&fx),
        (Some("0".into()), Some("Blocked by Robots.txt".into()))
    );
    assert_eq!(manifest_start(&fx), start_row_status(&fx));

    // Nicht erreichbar: Statuscode 0 und der Statustext der Startzeile.
    let dir = small_site("User-agent: *\\nDisallow:\\n");
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let fx = crawl_dir_with(
        dir.path(),
        &format!("http://127.0.0.1:{port}/"),
        cfg,
        test_deps(),
    )
    .await;
    let (code, status) = manifest_start(&fx);
    assert_eq!(code.as_deref(), Some("0"));
    assert!(
        status.as_deref().is_some_and(|s| !s.is_empty()),
        "{status:?}"
    );
    assert_eq!((code, status), start_row_status(&fx));
}

// ---------------------------------------------------------------------------------------------------
// Rendering

// spec: OUT-276
#[tokio::test]
async fn with_javascript_rendering_the_view_keeps_the_raw_source() {
    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 1.5;
    cfg.rendering.screenshots.enabled = false;
    cfg.limits.max_depth = Some(0);
    cfg.extraction.store_html = true;
    cfg.extraction.store_rendered_html = true;
    let fx = crawl_fixture_with("crawl-m2-render", "/", cfg, test_deps()).await;
    assert_eq!(
        count(
            &fx,
            "SELECT COUNT(*) FROM render_pages WHERE status = 'ok' AND html IS NOT NULL"
        ),
        1,
        "{:?}",
        fx.summary
    );
    let rows = page_rows(&fx);
    let start = rows
        .iter()
        .find(|r| r.address == fx.site.url("/"))
        .expect("Zeile für /");
    let raw = decoded(start);
    let scenario = os_testsite::Scenario::parse(
        &std::fs::read_to_string(
            os_testsite::fixtures_root().join("crawl-m2-render/scenario.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    let expected = scenario
        .routes
        .iter()
        .find(|r| r.path == "/")
        .and_then(|r| r.body.clone())
        .unwrap();
    assert_eq!(raw, expected.as_bytes(), "roher Quelltext");
    let raw = String::from_utf8(raw).unwrap();
    // Der Seitenquelltext enthält den nachgeladenen Inhalt nur als Text seines Skripts; geprüft wird daher an Stellen,
    // die das Skript im DOM verändert: der Titel und ein entferntes Element.
    assert!(raw.contains("<title>Raw</title>"));
    assert!(raw.contains("Removed-Marker"));
    // Das gerenderte DOM (eigene Tabelle, nicht Teil der Sicht) hat den nachgeladenen Inhalt, der Quelltext nicht.
    let (dom, compression): (Vec<u8>, Option<String>) = fx
        .file
        .conn()
        .query_row(
            "SELECT html, compression FROM render_pages WHERE status = 'ok'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let dom = read_api::decode_page_body(compression.as_deref().unwrap_or("none"), &dom, 1 << 20)
        .unwrap();
    let dom = String::from_utf8(dom).unwrap();
    assert!(dom.contains("<title>Rendered</title>"), "{dom}");
    assert!(dom.contains("<p id=\"late\">Injected-Marker</p>"), "{dom}");
    assert!(!dom.contains("Removed-Marker"), "{dom}");
    assert!(!raw.contains("<title>Rendered</title>"));
    assert_ne!(dom, raw);
}
