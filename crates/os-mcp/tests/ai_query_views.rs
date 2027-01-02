//! Die temporären Sichten der Abfrage-Schicht (08 AI-100) im Hilfsprozess, für „Frag den Crawl“ (AI-102) und
//! `sql_query` (10 AGENT-014) gleich. `q_issues` rechnet mit denselben Filtern wie der Tab Issues.
use std::path::{Path, PathBuf};
use std::process::Command;

use os_store::read_api::{self, LIVE_VIEWS};
use os_store::readonly_sql::{query_ai, query_isolated, schema, AiQueryLimits};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

fn worker() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_openspider-mcp"));
    command.arg("--sql-worker");
    command
}

fn crawl(dir: &Path) -> PathBuf {
    let path = dir.join("views.ospider");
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
        name: "Sichten".into(),
        config: os_model::CrawlConfig::default(),
        created_at: created,
    };
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    for sql in [
        include_str!("../../../tests/fixtures/ai/ask/crawl.sql"),
        include_str!("../../../tests/fixtures/ai/ask/views.sql"),
    ] {
        file.conn().execute_batch(sql).unwrap();
    }
    assert!(file.checkpoint_and_truncate().unwrap());
    path
}

fn ask(path: &Path, sql: &str) -> Vec<Vec<Value>> {
    query_ai(&mut worker(), path, sql, AiQueryLimits::default())
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
        .rows
}

fn agent(path: &Path, sql: &str, ai: bool) -> Result<Value, String> {
    let options = json!({"limit": 500, "ai_views": ai});
    query_isolated(&mut worker(), path, sql, &options).map(|r| r["rows"].clone())
}

// spec: AI-100
// spec: AGENT-014
#[test]
fn every_view_answers_the_same_in_both_configurations_and_the_file_stays_identical() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let before = std::fs::read(&path).unwrap();
    let cases = [
        (
            "SELECT page_address, image_url_id, image_address, has_alt_attribute, alt_text, title, status_code, size_bytes
             FROM q_images ORDER BY page_url_id, image_address DESC",
            json!([
                ["https://shop.example/", 4, "https://shop.example/logo.png", 1, "Logo", "Zur Startseite", 200, 250_000],
                ["https://shop.example/produkt/1", null, "https://shop.example/produkt/fehlt.png", 1, "", null, null, null],
                ["https://shop.example/produkt/1", 4, "https://shop.example/logo.png", 0, null, null, 200, 250_000],
            ]),
        ),
        (
            "SELECT segment, count(*) FROM q_segments GROUP BY segment ORDER BY segment",
            json!([["Blog", 1], ["Produkte", 2]]),
        ),
        (
            "SELECT hreflang_language, hreflang_url, annotation_source, is_valid_code, status_code, is_self_reference
             FROM q_hreflang ORDER BY hreflang_language",
            json!([
                ["de", "https://shop.example/", "HTML", 1, 200, 1],
                ["fr", "https://shop.example/fr", "HTML", 1, null, 0],
                ["xx-YY", "https://shop.example/weg", "HTTP Header", 0, 404, 0],
            ]),
        ),
        (
            "SELECT address, redirect_type, status_code, redirect_url, redirect_url_id, target_status_code, target_indexability
             FROM q_redirects",
            json!([["https://shop.example/alt", "HTTP Redirect", 301, "https://shop.example/produkt/1", 101, 200, "Indexable"]]),
        ),
        (
            "SELECT address, format, type, json_extract(json, '$.offers.price'), errors, warnings
             FROM q_structured_data ORDER BY item_id",
            json!([
                ["https://shop.example/produkt/1", "JSON-LD", "Product", "9.90", 1, 2],
                ["https://shop.example/blog/1", "Microdata", "Article", null, 0, 0],
            ]),
        ),
        (
            "SELECT address, question_id, answer ->> '$.value', confidence, model, status FROM q_ai_answers",
            json!([["https://shop.example/blog/1", "thema", "Ratgeber", 0.9, "mock", "ok"]]),
        ),
        (
            "SELECT address, source, metric, value, value_text FROM q_integrations ORDER BY metric",
            json!([
                ["https://shop.example/produkt/1", "gsc", "clicks", 42.0, null],
                ["https://shop.example/produkt/1", "gsc", "coverage", null, "Indexed"],
            ]),
        ),
        (
            "SELECT i.address, i.issue_type, i.issue_priority FROM q_issues i
             WHERE i.tab = 'Response Codes' AND i.address LIKE '%/weg' AND i.filter = 'Internal Client Error (4XX)'",
            json!([["https://shop.example/weg", "Issue", "High"]]),
        ),
        (
            "SELECT count(DISTINCT \"view\") FROM q_columns WHERE \"view\" IN ('q_images', 'q_issues', 'q_segments', 'q_hreflang',
             'q_redirects', 'q_structured_data', 'q_ai_answers', 'q_integrations')",
            json!([[8]]),
        ),
    ];
    for (sql, expected) in cases {
        assert_eq!(json!(ask(&path, sql)), expected, "{sql}");
        assert_eq!(agent(&path, sql, true).unwrap(), expected, "{sql}");
    }
    assert_eq!(before, std::fs::read(&path).unwrap());
}

// spec: AI-100
#[test]
fn the_issue_view_counts_like_the_issues_tab() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let cfg = file.config().unwrap();
    let tabs = os_analyze::tabs::configured_for_switch(&cfg, Some(&file), true);
    let counts = os_analyze::views::filter_counts_in(&tabs, &file, &cfg).unwrap();
    let mut expected: Vec<Value> = os_analyze::issues::issues_from_counts(&counts)
        .into_iter()
        .map(|i| json!([i.id, i.count]))
        .collect();
    let mut found: Vec<Value> = ask(
        &path,
        "SELECT issue_id, count(*) FROM q_issues GROUP BY issue_id",
    )
    .into_iter()
    .map(Value::Array)
    .collect();
    expected.sort_by_key(ToString::to_string);
    found.sort_by_key(ToString::to_string);
    assert!(expected.len() > 5, "{expected:?}");
    assert_eq!(found, expected);
}

// spec: AI-100
// spec: UI-004
#[test]
fn the_ai_answers_have_a_view_only_with_the_switch_on() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let error = agent(&path, "SELECT * FROM q_ai_answers", false).unwrap_err();
    assert!(error.contains("no such table"), "{error}");
    assert!(agent(&path, "SELECT * FROM q_images", false).is_ok());
    for on in [true, false] {
        let schema = schema(&path, on).unwrap();
        let object = |name: &str| {
            let objects = schema["objects"].as_array().unwrap();
            objects.iter().find(|o| o["name"] == name).cloned()
        };
        for view in LIVE_VIEWS {
            let found = object(view.name);
            assert_eq!(found.is_some(), on || !view.ai, "{}", view.name);
        }
        let images = object("q_images").unwrap();
        assert_eq!(images["columns"][2]["name"], "page_address");
        assert_eq!(images["columns"][2]["description"], "Adresse der Seite.");
        assert!(object("live_issues").is_none());
    }
}

// spec: AI-100
#[test]
fn every_column_of_the_views_is_described_with_a_type() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path());
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let docs = read_api::query_columns(file.conn(), true).unwrap();
    for view in read_api::ai_query_views() {
        let sql = format!("SELECT * FROM {view} LIMIT 1");
        let columns = query_ai(&mut worker(), &path, &sql, AiQueryLimits::default())
            .unwrap()
            .columns;
        let described: Vec<_> = docs.iter().filter(|d| d.view == view).collect();
        let names: Vec<_> = described.iter().map(|d| d.column.as_str()).collect();
        assert_eq!(names, columns, "{view}");
        for d in described {
            assert!(!d.description.trim().is_empty(), "{view}.{}", d.column);
            assert!(read_api::type_allowed(view, &d.column, &d.sql_type));
        }
    }
}

/// 100.000 Seiten mit 2 Mio. Links, dazu 5.000 Fehlerseiten und 15.000 Bilder.
fn large_crawl(dir: &Path) -> PathBuf {
    let path = crawl(dir);
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    file.conn()
        .execute_batch(include_str!(
            "../../../tests/fixtures/ai/ask/issues-100k.sql"
        ))
        .unwrap();
    file.set_meta("state", "Completed").unwrap();
    let cancel = os_analyze::analysis::CancelToken::new();
    os_analyze::analysis::run(&file, &file.config().unwrap(), &cancel, &|_, _| {}).unwrap();
    assert!(file.checkpoint_and_truncate().unwrap());
    path
}

// spec: AI-100
// spec: AGENT-014
#[test]
#[ignore = "Benchmark (M4-B01): q_issues mit 100.000 Seiten, nur Messwerte, im Release-Profil"]
fn issues_of_100k_pages() {
    let dir = tempfile::tempdir().unwrap();
    let path = large_crawl(dir.path());
    let measure = |counts: &str| {
        for sql in [
            "SELECT issue_id, count(*) FROM q_issues GROUP BY 1",
            "SELECT * FROM q_issues LIMIT 100",
        ] {
            for run in 1..=3 {
                let start = std::time::Instant::now();
                let result = query_ai(&mut worker(), &path, sql, AiQueryLimits::default());
                let rows = result.map(|r| r.rows.len());
                eprintln!("{counts}, Lauf {run}: {:?} {rows:?} {sql}", start.elapsed());
            }
        }
    };
    measure("ohne gespeicherte Zähler");
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let cfg = file.config().unwrap();
    os_analyze::views::overview_facts(&file, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(os_analyze::views::persist_facts(&file).unwrap());
    drop(file);
    measure("mit gespeicherten Zählern");
    if let Some(keep) = std::env::var_os("OS_BENCH_KEEP") {
        std::fs::copy(&path, keep).unwrap();
    }
}
