//! Beispielleser `scripts/ci/read_api_smoke.py` und die Lesesichten für robots.txt und Sitemap-Dateien (06 OUT-277):
//! Crawl von `out-site-files` über die CLI, dazu eine Datei mit Schema 6 vor und nach der Migration.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::{resolve, site, Env};
use os_store::{CrawlFile, OpenMode};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Der Python-Interpreter; `None`, wenn keiner da ist und die CI ihn nicht verlangt.
fn python() -> Option<&'static str> {
    let found = ["python3", "python"].into_iter().find(|name| {
        Command::new(name)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    if found.is_none() {
        assert!(
            std::env::var_os("OPENSPIDER_REQUIRE_PYTHON").is_none(),
            "Python 3 fehlt, die CI verlangt den Beispielleser (OPENSPIDER_REQUIRE_PYTHON)"
        );
        eprintln!("SKIP: Python 3 nicht gefunden: Beispielleser-Test übersprungen");
    }
    found
}

fn run_reader(python: &str, file: &Path, extra: &[&str]) -> (i32, String, String) {
    let out = Command::new(python)
        .arg("-I")
        .arg(repo().join("scripts/ci/read_api_smoke.py"))
        .arg(file)
        .arg("--immutable")
        .args(extra)
        .output()
        .expect("Python startbar");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

// spec: OUT-277
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_python_reader_reads_the_robots_and_sitemap_views() {
    let Some(python) = python() else { return };
    let site = site("out-site-files").await;
    // (Start-Host, erwartete Sitemap-Zählung, weitergeleitete Sitemaps, Einträge)
    for (host, sitemaps, redirected, entries) in [
        (
            "index.test",
            serde_json::json!({"index": 1, "urlset": 1, "invalid": 1}),
            0,
            2,
        ),
        ("umzug.test", serde_json::json!({"urlset": 1}), 1, 1),
    ] {
        let env = Env::new();
        let run = env
            .run_async(vec![
                "--crawl".to_string(),
                format!("http://{host}/"),
                "--resolve".into(),
                resolve(&site),
                "--set".into(),
                "robots.retries=0".into(),
                "--set".into(),
                "sitemaps.crawl_linked=true".into(),
            ])
            .await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let path = env.crawl_files().remove(0);
        let (code, stdout, stderr) = run_reader(python, &path, &["--json"]);
        assert_eq!(code, 0, "{host}: {stdout}\n{stderr}");
        let result: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(result["site_file_views"], true);
        assert_eq!(result["site_files"]["robots"], serde_json::json!({"ok": 1}));
        assert_eq!(result["site_files"]["sitemaps"], sitemaps, "{host}");
        assert_eq!(result["site_files"]["redirected"], redirected, "{host}");
        assert_eq!(result["rows"]["q_robots_files"], 1);
        assert_eq!(result["rows"]["q_sitemap_urls"], entries, "{host}");
    }
}

// spec: OUT-277
#[test]
fn the_python_reader_reports_missing_views_of_an_older_file_and_reads_them_after_the_migration() {
    let Some(python) = python() else { return };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alt.ospider");
    std::fs::copy(
        repo().join("tests/fixtures/crawl-files/schema-v6-html.ospider"),
        &path,
    )
    .unwrap();
    let (code, stdout, stderr) = run_reader(python, &path, &[]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(
        stdout.contains("q_robots_files und q_sitemaps fehlen"),
        "{stdout}"
    );
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.conn()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
    let (code, stdout, stderr) = run_reader(python, &path, &[]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("site_files:"), "{stdout}");
}
