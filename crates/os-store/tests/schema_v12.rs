//! Schema v12 (M4-R0a, docs/plan/M4.md 4.7.1): Migration, Bestandsdaten, Bedingungen und Schlüssel der neuen Tabellen und
//! Spalten.

mod store_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use os_store::{CrawlFile, OpenMode, StorageProfile, MIGRATIONS, SCHEMA_VERSION};
use rusqlite::types::Value;
use rusqlite::Connection;
use store_common::*;

const NEW_TABLES: [&str; 12] = [
    "dfs_backlinks",
    "dfs_cache",
    "dfs_cost_log",
    "dfs_llm",
    "dfs_ranked_keywords",
    "dfs_serp_results",
    "dfs_tasks",
    "semantic_pairs",
    "semantic_results",
    "semantic_runs",
    "social_images",
    "social_tags",
];

/// Neue Spalten bestehender Tabellen.
const NEW_COLUMNS: [(&str, &str); 8] = [
    ("ai_answers", "status_detail"),
    ("ai_embeddings", "input_chars"),
    ("ai_embeddings", "truncated"),
    ("ai_requests", "price_unknown"),
    ("ai_suggestions", "decorative"),
    ("ai_suggestions", "status_detail"),
    ("image_instances", "title"),
    ("image_instances", "title_present"),
];

fn archive(version: u32) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../tests/fixtures/migrations/schema-v{version}/crawl.ospider"
    ))
}

/// Name, Art und Wortlaut jedes Objekts.
fn master(conn: &Connection) -> BTreeMap<String, (String, Option<String>)> {
    conn.prepare("SELECT name, type, sql FROM sqlite_master")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Spalten und Zeilen jeder Tabelle.
fn contents(conn: &Connection) -> BTreeMap<String, (Vec<String>, Vec<Vec<Value>>)> {
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    tables
        .into_iter()
        .map(|table| {
            let mut stmt = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
            let rows = stmt
                .query_map([], |r| (0..columns.len()).map(|i| r.get(i)).collect())
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (table, (columns, rows))
        })
        .collect()
}

// spec: OUT-226, OUT-234
#[test]
fn every_older_schema_migrates_to_the_schema_of_a_fresh_file() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = new_crawl(dir.path(), "neu.ospider", StorageProfile::Balanced);
    let fresh = CrawlFile::open(&fresh, OpenMode::ReadOnly).unwrap();
    let expected = master(fresh.conn());
    for table in NEW_TABLES {
        let sql = expected[table].1.as_deref().unwrap();
        assert!(!sql.contains("--"), "{table}: Kommentar in sqlite_master");
    }
    for version in 1..12 {
        let path = dir.path().join(format!("v{version}.ospider"));
        std::fs::copy(archive(version), &path).unwrap();
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        assert_eq!(file.meta().unwrap().schema_version, SCHEMA_VERSION);
        assert_eq!(master(file.conn()), expected, "v{version}");
        assert_eq!(
            std::fs::read(os_store::open::backup_path(&path, version)).unwrap(),
            std::fs::read(archive(version)).unwrap(),
            "v{version}: Sicherung"
        );
    }
}

// spec: OUT-226, ONPAGE-182
#[test]
fn the_migration_keeps_every_row_and_leaves_the_new_places_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v11.ospider");
    std::fs::copy(archive(11), &path).unwrap();
    let old = CrawlFile::open_with(&path, OpenMode::ReadWrite, &MIGRATIONS[..11]).unwrap();
    old.conn()
        .execute_batch(
            "INSERT INTO image_instances(page_id, image_id, src_raw, source, alt_present, alt, alt_len, position) \
             VALUES (1, 2, '/a.png', 'img', 1, 'A', 1, 1); \
             INSERT INTO ai_runs(id, started_at, config_json) VALUES (1, '2026-12-22', '{}'); \
             INSERT INTO ai_requests(run_id, timestamp, task, provider, model, endpoint, token_cost_microusd, \
              cost_microusd, price_source, status, duration_ms) \
              VALUES (1, '2026-12-22', 'decision', 'mock', 'mock', 'decisions', 4, 4, 'estimate', 'Success', 1); \
             INSERT INTO ai_embeddings(url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector) \
              VALUES (1, 'satz', '1', 'mock', 'a', 1, 'h1', X'0000803F'), (1, 'satz', '2', 'mock', 'a', 1, 'h2', X'00000040'), \
              (2, 'satz', '1', 'mock', 'b', 2, 'h3', X'0000803F00000000');",
        )
        .unwrap();
    let before = contents(old.conn());
    drop(old);

    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let mut after = contents(file.conn());
    for table in NEW_TABLES {
        let (_, rows) = after.remove(table).unwrap();
        assert!(rows.is_empty(), "{table}");
        assert!(!before.contains_key(table), "{table}");
    }
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
    for (table, (columns, rows)) in after {
        let (old_columns, old_rows) = &before[&table];
        let mut planned: Vec<&str> = NEW_COLUMNS
            .iter()
            .filter(|(t, _)| *t == table)
            .map(|(_, c)| *c)
            .collect();
        let mut added: Vec<&str> = columns
            .iter()
            .filter(|c| !old_columns.contains(c))
            .map(String::as_str)
            .collect();
        planned.sort_unstable();
        added.sort_unstable();
        assert_eq!(added, planned, "{table}");
        assert_eq!(columns.len(), old_columns.len() + added.len(), "{table}");
        if table == "crawl_meta" {
            continue; // `schema_version` steigt; die übrigen Schlüssel prüft der Vergleich unten.
        }
        assert_eq!(rows.len(), old_rows.len(), "{table}");
        for (row, old_row) in rows.iter().zip(old_rows) {
            for (value, column) in row.iter().zip(&columns) {
                let expected = match old_columns.iter().position(|c| c == column) {
                    Some(i) => old_row[i].clone(),
                    None if column == "price_unknown" => Value::Integer(0),
                    None => Value::Null,
                };
                assert_eq!(*value, expected, "{table}.{column}");
            }
        }
    }
    // Öffnen zum Schreiben stempelt weitere Schlüssel; die vorhandenen bleiben bis auf die Schemaversion.
    let now = contents(file.conn());
    let version = Value::Text("schema_version".into());
    for row in before["crawl_meta"].1.iter().filter(|r| r[0] != version) {
        assert!(now["crawl_meta"].1.contains(row), "{row:?}");
    }
}

// spec: INTEG-180, INTEG-188
#[test]
fn stored_vectors_survive_the_new_key_and_another_model_stands_beside_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v11.ospider");
    std::fs::copy(archive(11), &path).unwrap();
    let insert = "INSERT INTO ai_embeddings(url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector) \
                  VALUES (1, 'satz', '1', 'mock', ?1, 1, 'h', X'0000803F')";
    let old = CrawlFile::open_with(&path, OpenMode::ReadWrite, &MIGRATIONS[..11]).unwrap();
    old.conn().execute(insert, ["a"]).unwrap();
    assert!(
        old.conn().execute(insert, ["b"]).is_err(),
        "Schlüssel bis v11"
    );
    drop(old);

    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let conn = file.conn();
    conn.execute(insert, ["b"]).unwrap();
    assert!(conn.execute(insert, ["a"]).is_err(), "dieselbe Herkunft");
    let sets = os_store::ai::embeddings::sets(conn).unwrap();
    let models: Vec<&str> = sets.iter().map(|s| s.source.model.as_str()).collect();
    assert_eq!(models, ["a", "b"]);
    // Löschregel wie bisher: mit eingeschalteten Fremdschlüsseln fallen die Vektoren einer URL mit ihr weg.
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute("DELETE FROM urls WHERE id = 1", []).unwrap();
    assert!(os_store::ai::embeddings::sets(conn).unwrap().is_empty());
}

type Row = &'static [(&'static str, &'static str)];

/// Eine gültige Zeile je Tabelle (SQL-Literale). Tabellen mit Fremdschlüsseln: `foreign_keys` ist in Crawl-Dateien aus.
const ROWS: &[(&str, Row)] = &[
    (
        "dfs_cache",
        &[
            ("environment", "'live'"),
            ("endpoint", "'e'"),
            ("target", "'t'"),
            ("params_hash", "'h'"),
            ("module", "'labs'"),
            ("status_code", "20000"),
            ("body", "X'00'"),
            ("fetched_at", "'2026'"),
        ],
    ),
    (
        "dfs_tasks",
        &[
            ("task_id", "'a'"),
            ("environment", "'live'"),
            ("endpoint", "'e'"),
            ("target", "'t'"),
            ("params_hash", "'h'"),
            ("mode", "'standard'"),
            ("posted_at", "'2026'"),
            ("status", "'posting'"),
        ],
    ),
    (
        "dfs_ranked_keywords",
        &[
            ("address", "'a'"),
            ("keyword", "'k'"),
            ("location_code", "2276"),
            ("language_code", "'de'"),
            ("environment", "'live'"),
            ("origin", "'url'"),
            ("serp_item_type", "'organic'"),
            ("rank_absolute", "1"),
            ("fetched_at", "'2026'"),
        ],
    ),
    (
        "dfs_serp_results",
        &[
            ("engine", "'organic'"),
            ("keyword", "'k'"),
            ("location", "'2276'"),
            ("language_code", "'de'"),
            ("device", "'desktop'"),
            ("environment", "'live'"),
            ("item_index", "0"),
            ("type", "'organic'"),
            ("fetched_at", "'2026'"),
        ],
    ),
    (
        "dfs_backlinks",
        &[
            ("target", "'t'"),
            ("level", "'url'"),
            ("rank_scale", "'one_hundred'"),
            ("environment", "'live'"),
            ("params_hash", "'h'"),
            ("backlinks", "5000000000"),
            ("fetched_at", "'2026'"),
        ],
    ),
    (
        "dfs_llm",
        &[
            ("query_type", "'domain'"),
            ("target", "'t'"),
            ("platform", "'all'"),
            ("market", "'2276/de'"),
            ("environment", "'live'"),
            ("fetched_at", "'2026'"),
        ],
    ),
    (
        "dfs_cost_log",
        &[
            ("timestamp", "'2026'"),
            ("module", "'labs'"),
            ("endpoint", "'e'"),
            ("mode", "'live'"),
            ("purpose", "'data'"),
            ("targets", "1"),
            ("reservation_microusd", "1"),
            ("cost_microusd", "1"),
            ("source", "'api'"),
        ],
    ),
    (
        "social_tags",
        &[
            ("page_id", "1"),
            ("position", "0"),
            ("property", "'og:title'"),
            ("content", "'A'"),
        ],
    ),
    (
        "social_images",
        &[
            ("url", "'https://site.test/a.png'"),
            ("status", "'OK'"),
            ("fetched_at", "'2026'"),
        ],
    ),
    (
        "semantic_pairs",
        &[
            ("prompt_id", "'p'"),
            ("url_id", "1"),
            ("other_id", "2"),
            ("score", "0.9"),
            ("rank", "1"),
        ],
    ),
    (
        "semantic_runs",
        &[
            ("prompt_id", "'p'"),
            ("prompt_version", "'1'"),
            ("provider", "'mock'"),
            ("model", "'mock'"),
            ("dimensions", "2"),
            ("config_json", "'{}'"),
            ("inputs_hash", "'h'"),
            ("computed_at", "'2026'"),
        ],
    ),
    (
        "semantic_results",
        &[
            ("prompt_id", "'p'"),
            ("url_id", "1"),
            ("closest_id", "2"),
            ("score", "0.9"),
        ],
    ),
    (
        "image_instances",
        &[
            ("page_id", "1"),
            ("src_raw", "'/a.png'"),
            ("source", "'img'"),
            ("alt_present", "1"),
            ("position", "1"),
        ],
    ),
    (
        "ai_suggestions",
        &[
            ("url_id", "1"),
            ("element", "'alt'"),
            ("candidate", "0"),
            ("status", "'Valid'"),
        ],
    ),
    (
        "ai_requests",
        &[
            ("run_id", "1"),
            ("timestamp", "'2026'"),
            ("task", "'decision'"),
            ("provider", "'mock'"),
            ("model", "'mock'"),
            ("endpoint", "'decisions'"),
            ("token_cost_microusd", "1"),
            ("cost_microusd", "1"),
            ("price_source", "'estimate'"),
            ("status", "'Success'"),
            ("duration_ms", "1"),
        ],
    ),
    (
        "ai_embeddings",
        &[
            ("url_id", "1"),
            ("prompt_id", "'p'"),
            ("prompt_version", "'1'"),
            ("provider", "'mock'"),
            ("model", "'mock'"),
            ("dimensions", "1"),
            ("input_hash", "'h'"),
            ("vector", "X'00000000'"),
        ],
    ),
];

/// Je `CHECK`: Tabelle, Spalte, angenommene und abgelehnte Werte.
const CHECKS: &[(&str, &str, &[&str], &str)] = &[
    ("dfs_cache", "environment", &["'live'", "'sandbox'"], "'x'"),
    (
        "dfs_cache",
        "module",
        &["'labs'", "'backlinks'", "'serp'", "'llm'"],
        "'x'",
    ),
    ("dfs_cache", "cost_microusd", &["0", "12120"], "-1"),
    ("dfs_tasks", "environment", &["'live'", "'sandbox'"], "'x'"),
    ("dfs_tasks", "mode", &["'standard'", "'priority'"], "'live'"),
    (
        "dfs_tasks",
        "status",
        &[
            "'posting'",
            "'posted'",
            "'fetched'",
            "'failed'",
            "'expired'",
        ],
        "'x'",
    ),
    (
        "dfs_ranked_keywords",
        "environment",
        &["'live'", "'sandbox'"],
        "'x'",
    ),
    (
        "dfs_ranked_keywords",
        "origin",
        &["'url'", "'domain'"],
        "'x'",
    ),
    (
        "dfs_ranked_keywords",
        "rank_change",
        &["NULL", "'new'", "'up'", "'down'"],
        "'x'",
    ),
    (
        "dfs_ranked_keywords",
        "cannibalized",
        &["NULL", "0", "1"],
        "2",
    ),
    (
        "dfs_serp_results",
        "engine",
        &["'organic'", "'ai_mode'"],
        "'x'",
    ),
    (
        "dfs_serp_results",
        "device",
        &["'desktop'", "'mobile'"],
        "'x'",
    ),
    (
        "dfs_serp_results",
        "environment",
        &["'live'", "'sandbox'"],
        "'x'",
    ),
    (
        "dfs_serp_results",
        "placement",
        &["NULL", "'top_level'", "'knowledge_graph'"],
        "'x'",
    ),
    ("dfs_serp_results", "async_not_loaded", &["0", "1"], "2"),
    ("dfs_serp_results", "is_own_domain", &["0", "1"], "2"),
    (
        "dfs_backlinks",
        "level",
        &["'url'", "'subdomain'", "'domain'"],
        "'x'",
    ),
    (
        "dfs_backlinks",
        "rank_scale",
        &["'one_hundred'", "'one_thousand'"],
        "'x'",
    ),
    (
        "dfs_backlinks",
        "environment",
        &["'live'", "'sandbox'"],
        "'x'",
    ),
    ("dfs_backlinks", "tlds_json", &["NULL", "'{}'"], "'{'"),
    ("dfs_backlinks", "link_types_json", &["NULL", "'{}'"], "'{'"),
    (
        "dfs_llm",
        "query_type",
        &[
            "'domain'",
            "'domain_source'",
            "'page'",
            "'keyword_domain'",
            "'keyword_page'",
            "'competitor'",
            "'history'",
            "'detail'",
        ],
        "'x'",
    ),
    (
        "dfs_llm",
        "platform",
        &["'all'", "'google'", "'chat_gpt'"],
        "'x'",
    ),
    ("dfs_llm", "environment", &["'live'", "'sandbox'"], "'x'"),
    ("dfs_llm", "is_total", &["0", "1"], "2"),
    (
        "dfs_cost_log",
        "module",
        &["'labs'", "'backlinks'", "'serp'", "'llm'"],
        "'x'",
    ),
    (
        "dfs_cost_log",
        "mode",
        &["'live'", "'standard'", "'priority'"],
        "'x'",
    ),
    ("dfs_cost_log", "purpose", &["'data'", "'probe'"], "'x'"),
    ("dfs_cost_log", "targets", &["0"], "-1"),
    ("dfs_cost_log", "rows", &["NULL", "0"], "-1"),
    ("dfs_cost_log", "reservation_microusd", &["0"], "-1"),
    ("dfs_cost_log", "cost_microusd", &["0"], "-1"),
    ("dfs_cost_log", "source", &["'api'", "'sandbox'"], "'x'"),
    ("dfs_cost_log", "over_reservation", &["0", "1"], "2"),
    ("semantic_pairs", "rank", &["1"], "0"),
    ("semantic_runs", "dimensions", &["1"], "0"),
    ("semantic_runs", "config_json", &["'{}'"], "'{'"),
    ("semantic_results", "similar_count", &["NULL", "0"], "-1"),
    ("semantic_results", "low_relevance", &["0", "1"], "2"),
    ("semantic_results", "score", &["-0.5"], "NULL"),
    ("social_images", "size_bytes", &["NULL", "0"], "-1"),
    ("social_images", "width", &["NULL", "0"], "-1"),
    ("social_images", "height", &["NULL", "0"], "-1"),
    ("image_instances", "title_present", &["NULL", "0", "1"], "2"),
    ("ai_suggestions", "decorative", &["NULL", "0", "1"], "2"),
    ("ai_requests", "price_unknown", &["0", "1"], "2"),
    ("ai_embeddings", "input_chars", &["NULL", "0"], "-1"),
    ("ai_embeddings", "truncated", &["NULL", "0", "1"], "2"),
];

fn insert(conn: &Connection, table: &str, change: Option<(&str, &str)>) -> rusqlite::Result<usize> {
    let row = ROWS.iter().find(|(t, _)| *t == table).unwrap().1;
    let mut values: BTreeMap<&str, &str> = row.iter().copied().collect();
    if let Some((column, value)) = change {
        values.insert(column, value);
    }
    let columns: Vec<&str> = values.keys().copied().collect();
    let literals: Vec<&str> = values.values().copied().collect();
    conn.execute(
        &format!(
            "INSERT INTO {table}({}) VALUES ({})",
            columns.join(", "),
            literals.join(", ")
        ),
        [],
    )
}

fn is_constraint(result: rusqlite::Result<usize>, code: i32) -> bool {
    matches!(result, Err(rusqlite::Error::SqliteFailure(e, _)) if e.extended_code == code)
}

// spec: D4S-003, D4S-008, D4S-014, D4S-015, TECH-320, TECH-323, ONPAGE-182, AI-013, AI-073, INTEG-183
#[test]
fn every_check_accepts_the_planned_values_and_rejects_others() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "neu.ospider", StorageProfile::Balanced);
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let conn = file.conn();
    for (table, column, good, bad) in CHECKS {
        for value in *good {
            insert(conn, table, Some((column, value)))
                .unwrap_or_else(|e| panic!("{table}.{column} = {value}: {e}"));
            conn.execute(&format!("DELETE FROM {table}"), []).unwrap();
        }
        assert!(
            is_constraint(
                insert(conn, table, Some((column, bad))),
                rusqlite::ffi::SQLITE_CONSTRAINT_CHECK
            ),
            "{table}.{column} = {bad}"
        );
    }
    // Die Liste nennt jede Bedingung der neuen Tabellen.
    for table in NEW_TABLES {
        let sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            sql.matches("CHECK(").count(),
            CHECKS.iter().filter(|(t, ..)| *t == table).count(),
            "{table}"
        );
    }
}

// spec: D4S-008, D4S-015, TECH-320, TECH-323, INTEG-181
#[test]
fn every_key_rejects_a_duplicate_and_accepts_a_different_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "neu.ospider", StorageProfile::Balanced);
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let conn = file.conn();
    use rusqlite::ffi::{SQLITE_CONSTRAINT_PRIMARYKEY as PK, SQLITE_CONSTRAINT_UNIQUE as UNIQUE};
    for (table, code, change) in [
        ("dfs_cache", PK, ("environment", "'sandbox'")),
        ("dfs_tasks", UNIQUE, ("task_id", "'b'")),
        ("dfs_ranked_keywords", UNIQUE, ("rank_absolute", "2")),
        ("dfs_serp_results", UNIQUE, ("ref_index", "1")),
        ("dfs_backlinks", PK, ("level", "'domain'")),
        ("dfs_llm", UNIQUE, ("row_no", "1")),
        ("social_tags", PK, ("position", "1")),
        ("social_images", PK, ("url", "'https://site.test/b.png'")),
        ("semantic_pairs", PK, ("other_id", "3")),
        ("semantic_results", PK, ("url_id", "2")),
        ("semantic_runs", PK, ("prompt_id", "'q'")),
    ] {
        insert(conn, table, None).unwrap_or_else(|e| panic!("{table}: {e}"));
        assert!(is_constraint(insert(conn, table, None), code), "{table}");
        insert(conn, table, Some(change)).unwrap_or_else(|e| panic!("{table}: {e}"));
    }
    // D4S-008: vor dem Absenden ist die Task-ID leer, auch bei mehreren Tasks.
    for _ in 0..2 {
        insert(conn, "dfs_tasks", Some(("task_id", "NULL"))).unwrap();
    }
    // Backlink-Zahlen über 32 Bit bleiben erhalten (D4S-031).
    let n: i64 = conn
        .query_row("SELECT max(backlinks) FROM dfs_backlinks", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 5_000_000_000);
}

// Benchmark ohne Grenze: Dauer und Wachstum der Umwandlung einer großen Datei älteren Schemas, je Schritt und gesamt.
// `OPENSPIDER_BENCH_CRAWL=<datei>`; die Datei selbst bleibt unverändert.
#[test]
#[ignore = "Benchmark: braucht OPENSPIDER_BENCH_CRAWL"]
fn benchmark_migration_of_a_large_file() {
    let source = PathBuf::from(std::env::var_os("OPENSPIDER_BENCH_CRAWL").unwrap());
    let dir = tempfile::tempdir_in(source.parent().unwrap()).unwrap();
    let size = |p: &Path| std::fs::metadata(p).unwrap().len();
    let from: u32 = Connection::open(&source)
        .unwrap()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();

    let whole = dir.path().join("ganz.ospider");
    std::fs::copy(&source, &whole).unwrap();
    let start = std::time::Instant::now();
    drop(CrawlFile::open(&whole, OpenMode::ReadWrite).unwrap());
    eprintln!(
        "Schema {from} -> {SCHEMA_VERSION}: {:?} mit Sicherung, {} -> {} Bytes",
        start.elapsed(),
        size(&source),
        size(&whole)
    );
    std::fs::remove_file(os_store::open::backup_path(&whole, from)).unwrap();
    std::fs::remove_file(&whole).unwrap();

    let steps = dir.path().join("schritte.ospider");
    std::fs::copy(&source, &steps).unwrap();
    let mut conn = Connection::open(&steps).unwrap();
    os_store::collation::ensure(&conn).unwrap();
    for version in from + 1..=SCHEMA_VERSION {
        let start = std::time::Instant::now();
        os_store::schema::migrate(&mut conn, version - 1, &MIGRATIONS[..version as usize]).unwrap();
        eprintln!("Schritt {version}: {:?}", start.elapsed());
    }
}
