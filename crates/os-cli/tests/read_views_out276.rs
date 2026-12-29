//! Beispielleser `scripts/ci/read_api_smoke.py` und die Lesesichten für Quelltext und Antwort-Header (06 OUT-276):
//! Crawl von `out-basic-site` über die CLI mit „HTML speichern“ und „HTTP-Header“, der Leser liest beide Sichten ohne
//! OpenSpider-Code, prüft jeden Frame-Kopf, dekomprimiert und vergleicht einen Quelltext mit der Fixture; dazu ältere
//! Dateien (Schema 5 und 6 mit gespeichertem Quelltext) vor und nach der Migration und das Lesen neben einem laufenden
//! Crawl.
//!
//! Dekomprimieren braucht eine zstd-Bibliothek für Python (`compression.zstd` ab 3.14 oder das Paket `zstandard`). Die CI
//! stellt Python 3.14 bereit und setzt `OPENSPIDER_REQUIRE_ZSTD`; ohne die Variable prüft der Test auf Rechnern ohne
//! zstd für Python nur Frame-Köpfe und Sichten.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{resolve, site, Env};
use os_store::{CrawlFile, OpenMode};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn works(python: &str, args: &[&str]) -> bool {
    Command::new(python)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// `(Interpreter, mit zstd)`: bevorzugt ein Python mit zstd-Bibliothek; `None` ohne Python (außer die CI verlangt es).
fn python() -> Option<(String, bool)> {
    let candidates = ["python3.14", "python3", "python"];
    let probe = "import importlib.util as u, sys; \
                 sys.exit(0 if (u.find_spec('compression') and u.find_spec('compression.zstd')) or u.find_spec('zstandard') else 1)";
    for name in candidates {
        if works(name, &["--version"]) && works(name, &["-I", "-c", probe]) {
            return Some((name.to_string(), true));
        }
    }
    assert!(
        std::env::var_os("OPENSPIDER_REQUIRE_ZSTD").is_none(),
        "kein Python mit zstd-Bibliothek, die CI verlangt es (OPENSPIDER_REQUIRE_ZSTD)"
    );
    for name in candidates {
        if works(name, &["--version"]) {
            eprintln!("HINWEIS: {name} ohne zstd-Bibliothek: nur Frame-Köpfe und Sichten geprüft");
            return Some((name.to_string(), false));
        }
    }
    assert!(
        std::env::var_os("OPENSPIDER_REQUIRE_PYTHON").is_none(),
        "Python 3 fehlt, die CI verlangt den Beispielleser (OPENSPIDER_REQUIRE_PYTHON)"
    );
    eprintln!("SKIP: Python 3 nicht gefunden");
    None
}

fn run_reader(python: &str, file: &Path, extra: &[String]) -> (i32, String, String) {
    let out = Command::new(python)
        .arg("-I")
        .arg(repo().join("scripts/ci/read_api_smoke.py"))
        .arg(file)
        .args(extra)
        .output()
        .expect("Python startbar");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn expect_body(address: &str, file: &Path) -> Vec<String> {
    vec![
        "--expect-body".into(),
        format!("{address}={}", file.display()),
    ]
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_python_reader_reads_both_views_and_decompresses_a_source_from_the_fixture() {
    let Some((python, zstd)) = python() else {
        return;
    };
    let site = site("out-basic-site").await;
    let env = Env::new();
    let run = env
        .run_async(vec![
            "--crawl".to_string(),
            "http://site.test/".into(),
            "--resolve".into(),
            resolve(&site),
            "--set".into(),
            "threads=1".into(),
            "--set".into(),
            "robots.retries=0".into(),
            "--set".into(),
            "extraction.store_html=true".into(),
            "--set".into(),
            "extraction.http_headers=true".into(),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let path = env.crawl_files().remove(0);

    // Erwarteter Quelltext der Startseite: die Fixture-Datei, wie die Testsite sie ausliefert (Platzhalter ersetzt).
    let index =
        std::fs::read_to_string(os_testsite::fixtures_root().join("out-basic-site/index.html"))
            .unwrap()
            .replace("{{BASE_URL}}", &site.base_url());
    let expected = env.out().join("index.expected.html");
    std::fs::create_dir_all(env.out()).unwrap();
    std::fs::write(&expected, index).unwrap();

    let mut args = vec!["--immutable".to_string(), "--json".into()];
    if zstd {
        args.extend(expect_body("http://site.test/", &expected));
    }
    let (code, stdout, stderr) = run_reader(&python, &path, &args);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let result: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(result["raw_views"], true);
    assert_eq!(result["manifest"]["html_stored"], "1");
    assert_eq!(result["manifest"]["response_headers_stored"], "1");
    assert_eq!(result["manifest"]["start_url_status_code"], "200");
    assert_eq!(result["manifest"]["start_url_status"], "OK");
    let pages = result["rows"]["q_page_html"].as_i64().unwrap();
    assert!(pages >= 10, "{result}");
    assert!(result["rows"]["q_response_headers"].as_i64().unwrap() > pages);
    assert_eq!(result["page_html"]["frames"].as_i64(), Some(pages));
    if zstd {
        assert_eq!(result["page_html"]["decoded"].as_i64(), Some(pages));
    }

    // Ein abweichender Quelltext fällt auf.
    if zstd {
        let wrong = env.out().join("wrong.html");
        std::fs::write(&wrong, "<html></html>").unwrap();
        let (code, _, stderr) =
            run_reader(&python, &path, &expect_body("http://site.test/", &wrong));
        assert_eq!(code, 1, "{stderr}");
        assert!(stderr.contains("weicht"), "{stderr}");
    }
}

fn site_file(name: &str) -> PathBuf {
    repo()
        .join("tests/fixtures/crawl-files/html-store-site")
        .join(name)
}

// spec: OUT-276
#[test]
fn older_files_without_the_views_are_reported_and_migrated_files_are_read_with_a_streaming_limit() {
    let Some((python, zstd)) = python() else {
        return;
    };
    for fixture in ["schema-v5-html.ospider", "schema-v6-html.ospider"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(fixture);
        std::fs::copy(
            repo().join("tests/fixtures/crawl-files").join(fixture),
            &path,
        )
        .unwrap();
        // Nicht migriert: kein `html_stored`, der Leser meldet die fehlenden Sichten ohne Absturz.
        // Abgeschlossene Dateien ohne Begleitdateien: `--immutable` wie im Test der Leseschnittstelle.
        let immutable = || vec!["--immutable".to_string()];
        let (code, stdout, stderr) = run_reader(&python, &path, &immutable());
        assert_eq!(code, 0, "{fixture}: {stdout}\n{stderr}");
        assert!(stdout.contains("fehlen"), "{stdout}");
        let mut args = immutable();
        args.extend(expect_body("http://html.test/", &site_file("index.html")));
        let (code, _, stderr) = run_reader(&python, &path, &args);
        assert_eq!(code, 1, "{stderr}");

        // Migriert: Frames ohne Inhaltsgröße, im Strom mit Obergrenze gelesen.
        {
            let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
            f.conn()
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
        }
        let mut args = immutable();
        args.push("--json".into());
        if zstd {
            args.extend(expect_body("http://html.test/", &site_file("index.html")));
            args.extend(expect_body(
                "http://html.test/latin1.html",
                &site_file("latin1.html"),
            ));
        }
        let (code, stdout, stderr) = run_reader(&python, &path, &args);
        assert_eq!(code, 0, "{fixture}: {stdout}\n{stderr}");
        let result: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(result["raw_views"], true);
        assert!(result["manifest"]["html_stored"].is_null());
        assert_eq!(result["page_html"]["frames"], 3);
        if zstd {
            // Obergrenze kleiner als der Quelltext: abgewiesen statt vollständig dekomprimiert.
            let mut args = immutable();
            args.extend(["--max-body-bytes".to_string(), "64".into()]);
            let (code, _, stderr) = run_reader(&python, &path, &args);
            assert_eq!(code, 1, "{stderr}");
            assert!(stderr.contains("Obergrenze"), "{stderr}");
        }
    }
}

// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_python_reader_reads_the_raw_views_next_to_a_running_crawl() {
    let Some((python, _)) = python() else {
        return;
    };
    let site = site("out-queue").await;
    let env = Env::new();
    let mut crawl = env
        .command()
        .args([
            "--crawl",
            "http://site.test/",
            "--resolve",
            &resolve(&site),
            "--set",
            "threads=2",
            "--set",
            "robots.retries=0",
            "--set",
            "extraction.store_html=true",
            "--set",
            "extraction.http_headers=true",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("openspider startbar");

    let started = Instant::now();
    let path = loop {
        if let Some(p) = env.crawl_files().into_iter().next() {
            let ready = CrawlFile::open(&p, OpenMode::ReadOnly)
                .ok()
                .and_then(|f| f.manifest().ok())
                .is_some_and(|m| m.iter().any(|(k, v)| k == "state" && v.is_some()));
            if ready {
                break p;
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "Crawl-Datei fehlt"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let reader_path = path.clone();
    let reader = tokio::task::spawn_blocking(move || {
        run_reader(
            &python,
            &reader_path,
            &[
                "--repeat".into(),
                "12".into(),
                "--pause-ms".into(),
                "100".into(),
            ],
        )
    });
    let (code, stdout, stderr) = reader.await.unwrap();
    assert_eq!(code, 0, "Leser neben dem Crawl: {stdout}\n{stderr}");
    assert!(stdout.contains("page_html:"), "{stdout}");
    let status = tokio::task::spawn_blocking(move || crawl.wait().unwrap())
        .await
        .unwrap();
    assert!(status.success(), "{status:?}");
}
