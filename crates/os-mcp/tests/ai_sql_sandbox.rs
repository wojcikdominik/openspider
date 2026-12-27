//! „Frag den Crawl“ im Hilfsprozess (08 AI-102): Zeit-, Zeilen- und Speichergrenze des gemeinsamen Sandkastens. Der
//! Hilfsprozess ist derselbe wie für `sql_query` (AGENT-014).
use std::path::{Path, PathBuf};
use std::process::Command;

use os_store::readonly_sql::{query_ai, query_isolated, AiQueryError, AiQueryLimits};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use serde_json::json;

fn worker() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_openspider-mcp"));
    command.arg("--sql-worker");
    command
}

fn crawl(dir: &Path) -> PathBuf {
    let path = dir.join("ask.ospider");
    let created = os_model::Timestamp::from_db("2026-12-01T10:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: os_model::time::IdSource::new_crawl_id(
            &os_model::time::SeededIds::new(1),
            created,
        ),
        mode: os_model::CrawlMode::Spider,
        start_url: Some("https://shop.example/".into()),
        list_source: None,
        project: "B01".into(),
        name: "Frag den Crawl".into(),
        config: os_model::CrawlConfig::default(),
        created_at: created,
    };
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    file.conn()
        .execute_batch(include_str!("../../../tests/fixtures/ai/ask/crawl.sql"))
        .unwrap();
    path
}

const ENDLESS: &str =
    "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n";

// spec: AI-102
#[test]
fn the_worker_answers_rejects_and_cuts() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let run = |sql: &str, row_limit| {
        let limits = AiQueryLimits {
            row_limit,
            ..AiQueryLimits::default()
        };
        query_ai(&mut worker(), &path, sql, limits)
    };
    let found = run("SELECT address FROM q_urls WHERE status_code = 404", 100).unwrap();
    assert_eq!(found.columns, ["address"]);
    assert_eq!(found.rows, [[json!("https://shop.example/weg")]]);
    let cut = run("SELECT a.url_id FROM q_urls a, q_urls b", 100).unwrap();
    assert_eq!(
        cut.notice().as_deref(),
        Some("Result truncated to 100 rows")
    );
    let error = run("SELECT * FROM urls", 100).unwrap_err();
    assert!(error.to_string().starts_with("Query rejected: "), "{error}");
}

// spec: AI-102
// spec: AGENT-014
#[test]
fn a_query_over_the_heap_limit_ends_with_the_message_and_the_host_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let sql = "SELECT length(group_concat(printf('%.10000c', 'x'), '')) FROM q_urls a, q_urls b, q_urls c";
    let limits = AiQueryLimits {
        timeout_secs: 120,
        ..AiQueryLimits::default()
    };
    let error = query_ai(&mut worker(), &path, sql, limits).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Query aborted: memory limit 256 MB exceeded"
    );
    // Dieselbe Abfrage in der Konfiguration von AGENT-014 scheitert am selben Limit.
    let error = query_isolated(&mut worker(), &path, sql, &json!({})).unwrap_err();
    assert!(
        error.contains("out of memory") && error.contains("memory or result limit"),
        "{error}"
    );
    assert!(query_ai(&mut worker(), &path, "SELECT 1", limits).is_ok());
}

// spec: AI-102
#[test]
fn a_query_during_a_running_crawl_sees_one_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = std::thread::spawn({
        let (path, stop) = (path.clone(), stop.clone());
        move || {
            let file = CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
            let mut id = 10_000;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                file.conn()
                    .execute(
                        "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length)
                         VALUES (?1, 'https://shop.example/' || ?1, 'https://shop.example/' || ?1, 'https://shop.example', 1, 'queued', 'link', 0, 20)",
                        [id],
                    )
                    .unwrap();
                id += 1;
                // Sonst wächst die Datei ungebremst, solange der Hilfsprozess startet.
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            id - 10_000
        }
    });
    for _ in 0..5 {
        let sql = "SELECT url_id, (SELECT count(*) FROM q_urls) FROM q_urls";
        let limits = AiQueryLimits {
            row_limit: 1_000_000,
            ..AiQueryLimits::default()
        };
        let result = query_ai(&mut worker(), &path, sql, limits).unwrap();
        assert_eq!(result.rows[0][1], json!(result.rows.len()));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(writer.join().unwrap() > 0);
}

mod zeitbudget {
    use super::*;
    use std::time::{Duration, Instant};

    // spec: AI-102
    #[test]
    fn an_endless_query_is_stopped_at_the_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = crawl(dir.path());
        let started = Instant::now();
        let error = query_ai(&mut worker(), &path, ENDLESS, AiQueryLimits::default()).unwrap_err();
        assert_eq!(error, AiQueryError::TimedOut(10));
        assert_eq!(error.to_string(), "Query timed out after 10 s");
        let took = started.elapsed();
        assert!(
            took >= Duration::from_secs(9) && took <= Duration::from_secs(11),
            "{took:?}"
        );
    }

    // spec: AI-102
    #[test]
    fn a_single_long_function_call_is_stopped_at_the_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = crawl(dir.path());
        let sql = "SELECT printf('%.900000c', 'a') LIKE '%' || printf('%.40000c', 'a') || 'b'";
        for timeout_secs in [1, 2] {
            let limits = AiQueryLimits {
                timeout_secs,
                ..AiQueryLimits::default()
            };
            let started = Instant::now();
            let error = query_ai(&mut worker(), &path, sql, limits).unwrap_err();
            let took = started.elapsed();
            assert_eq!(error, AiQueryError::TimedOut(timeout_secs.into()));
            let limit = Duration::from_secs(timeout_secs.into());
            assert!(took <= limit + Duration::from_secs(1), "{took:?}");
        }
    }
}
