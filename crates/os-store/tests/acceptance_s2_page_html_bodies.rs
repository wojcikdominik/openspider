// acceptance: independent
//! Unabhängige Abnahmetests zu OUT-276, Teil „Bodys dekomprimieren“: Ein Crawl der Fixture
//! `tests/fixtures/acc-s2-read-views` mit „HTML speichern“, danach liest ein fremder Leser `q_page_html` mit
//! Standard-SQLite (nur lesend) und dekomprimiert jeden `body` einzeln ohne Wörterbuch mit der zstd-Bibliothek des
//! Projekts. Erwartet wird Byte-Gleichheit mit der Fixture, auch für Seiten, die `os-testsite` mit
//! `Content-Encoding: gzip` bzw. `br` ausliefert.
//!
//! Dieses Crate hat keinen Crawler und keine tokio-Laufzeit; der Test startet deshalb die Binaries `os-testsite`
//! und `openspider` aus demselben Zielverzeichnis wie die Testdatei (Vorbild: `crates/os-mcp/tests/m2_process.rs`).
//! Ein Workspace-Lauf baut beide; für einen Einzellauf vorher
//! `cargo build -p os-cli --bin openspider -p os-testsite --bin os-testsite`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use rusqlite::{Connection, OpenFlags};

const SCENARIO: &str = "acc-s2-read-views";

/// `big.html` wird mit `body_size = 524288` ausgeliefert: die Datei, mit Leerzeichen aufgefüllt.
const BIG_SIZE: usize = 524_288;

/// Testgeheimnisse aus `Set-Cookie`, `Set-Cookie2` und den Geheimnis-Headern der Fixture.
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

fn addr(path: &str) -> String {
    format!("http://site.test{path}")
}

fn file_bytes(rel: &str) -> Vec<u8> {
    let mut path = fixture_dir();
    for part in rel.split('/') {
        path.push(part);
    }
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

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

fn big_bytes() -> Vec<u8> {
    let mut b = file_bytes("big.html");
    b.resize(BIG_SIZE, b' ');
    b
}

/// Erwartete Bodys der HTML-Antworten auf `site.test` (Adresse, unkomprimierter Inhalt).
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
    v.push((addr("/empty.html"), Vec::new()));
    v.push((
        addr("/redirect-with-body"),
        route_body("/redirect-with-body"),
    ));
    v.push((addr("/missing.html"), route_body("/missing.html")));
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Binaries

fn target_bin(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let dir = exe
        .parent()
        .and_then(Path::parent)
        .expect("Zielverzeichnis der Testdatei");
    let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "{} fehlt; vorher `cargo build -p os-cli --bin openspider -p os-testsite --bin os-testsite`",
        path.display()
    );
    path
}

/// Laufender Fixture-Server (Binary `os-testsite`), wird beim Drop beendet.
struct Site {
    child: Child,
    port: u16,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_site() -> Site {
    let mut child = Command::new(target_bin("os-testsite"))
        .arg(fixture_dir())
        .arg("0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("os-testsite startbar");
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    // Ausgabe: "<szenario> -> http://127.0.0.1:<port>"
    let port = line
        .trim()
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("Port nicht lesbar: {line:?}"));
    Site { child, port }
}

struct Crawl {
    _home: tempfile::TempDir,
    file: PathBuf,
}

/// CLI-Crawl ab `http://site.test/` mit „HTML speichern“ und den zusätzlichen Einstellungen.
fn crawl(extra: &[&str]) -> Crawl {
    let site = start_site();
    let home = tempfile::tempdir().unwrap();
    let mut settings = os_model::settings::AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = false;
    settings.save(home.path()).unwrap();
    let mut cmd = Command::new(target_bin("openspider"));
    cmd.env("OPENSPIDER_HOME", home.path())
        .env("OPENSPIDER_SECRET_STORE", "memory")
        .env_remove("OPENSPIDER_LOG")
        .env_remove("RUST_LOG")
        .current_dir(home.path())
        .stdin(Stdio::null())
        .args(["--crawl", "http://site.test/", "--resolve"])
        .arg(format!("*.test=127.0.0.1:{}", site.port));
    for s in [
        "threads=1",
        "robots.retries=0",
        "extraction.store_html=true",
    ]
    .iter()
    .chain(extra)
    {
        cmd.arg("--set").arg(s);
    }
    let out = cmd.output().expect("openspider startbar");
    drop(site);
    assert!(
        out.status.success(),
        "exit {:?}\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut files: Vec<PathBuf> = std::fs::read_dir(home.path().join("crawls"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ospider"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    Crawl {
        file: files.remove(0),
        _home: home,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Fremder Leser

struct Row {
    address: String,
    compression: Option<String>,
    body_bytes: Option<i64>,
    truncated: Option<i64>,
    /// Body: beim Lesen der gespeicherte, nach [`read_rows`] der dekomprimierte.
    body: Vec<u8>,
}

fn read_rows(path: &Path) -> Vec<Row> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT address, compression, body_bytes, truncated, CAST(body AS BLOB) FROM q_page_html ORDER BY url_id",
        )
        .unwrap();
    // Zuerst der gespeicherte (komprimierte) Body, danach einzeln dekomprimiert.
    let stored: Vec<Row> = stmt
        .query_map([], |r| {
            Ok(Row {
                address: r.get(0)?,
                compression: r.get(1)?,
                body_bytes: r.get(2)?,
                truncated: r.get(3)?,
                body: r.get::<_, Option<Vec<u8>>>(4)?.unwrap_or_default(),
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    stored
        .into_iter()
        .map(|mut row| {
            row.body = match row.compression.as_deref() {
                // Jeder Frame einzeln, ohne Wörterbuch.
                Some("zstd") => zstd::stream::decode_all(row.body.as_slice())
                    .unwrap_or_else(|e| panic!("{}: zstd ohne Wörterbuch: {e}", row.address)),
                Some("none") => std::mem::take(&mut row.body),
                other => panic!("{}: unbekannte compression {other:?}", row.address),
            };
            row
        })
        .collect()
}

fn row<'a>(rows: &'a [Row], address: &str) -> &'a Row {
    let found: Vec<&Row> = rows.iter().filter(|r| r.address == address).collect();
    assert_eq!(found.len(), 1, "genau eine q_page_html-Zeile für {address}");
    found[0]
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

// spec: OUT-276
#[test]
fn every_body_decompresses_alone_to_the_unchanged_fixture_bytes_also_for_gzip_and_br() {
    let crawl = crawl(&[]);
    let rows = read_rows(&crawl.file);
    let mut expected = expected_bodies();
    expected.push((addr("/big.html"), big_bytes()));
    for (address, bytes) in &expected {
        let r = row(&rows, address);
        assert!(
            r.body == *bytes,
            "{address} ({:?}): dekomprimierter body ({} Byte) nicht byte-gleich mit der Fixture ({} Byte)",
            r.compression,
            r.body.len(),
            bytes.len()
        );
        assert_eq!(r.truncated, Some(0), "{address}");
    }
    assert!(rows.len() >= expected.len());
    for r in &rows {
        assert_eq!(
            r.body_bytes,
            Some(r.body.len() as i64),
            "{}: body_bytes = Länge des unkomprimierten Bodys",
            r.address
        );
        for secret in SECRETS {
            assert!(
                !contains(&r.body, secret.as_bytes()),
                "{}: Testgeheimnis {secret} im Quelltext",
                r.address
            );
        }
    }
}

// spec: OUT-276
#[test]
fn a_truncated_body_is_the_start_of_the_page_with_body_bytes_equal_to_the_stored_length() {
    // Grenze 64 KB; big.html hat 512 KiB, alle übrigen Seiten liegen weit darunter.
    let crawl = crawl(&["limits.max_page_kb=64"]);
    let rows = read_rows(&crawl.file);
    let big = row(&rows, &addr("/big.html"));
    assert_eq!(big.truncated, Some(1));
    assert_eq!(big.body_bytes, Some(big.body.len() as i64));
    assert!(
        !big.body.is_empty() && big.body.len() < BIG_SIZE,
        "gespeicherte Länge {}",
        big.body.len()
    );
    assert!(
        big_bytes().starts_with(&big.body),
        "der gespeicherte Body ist der Anfang der Seite"
    );
    for (address, bytes) in expected_bodies() {
        let r = row(&rows, &address);
        assert_eq!(r.truncated, Some(0), "{address}");
        assert!(r.body == bytes, "{address}: nicht byte-gleich");
    }
    for r in rows.iter().filter(|r| r.address != addr("/big.html")) {
        assert_eq!(r.truncated, Some(0), "{}", r.address);
    }
}
