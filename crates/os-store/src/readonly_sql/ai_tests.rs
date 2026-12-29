//! Sandbox in both configurations (08 AI-102, 10 AGENT-014 [M4]) and the stability of the `q_` views (AI-100), in this
//! process. The separate process, its time and heap limit: `os-mcp/tests/ai_sql_sandbox.rs`.
use std::path::PathBuf;

use rusqlite::Connection;
use serde_json::json;

use super::ai::evaluate as evaluate_ai;
use super::*;

const MALICIOUS: &str = include_str!("../../../../tests/fixtures/ai/ask/malicious.sql");
const QUERIES: &str = include_str!("../../../../tests/fixtures/ai/ask/queries.sql");

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ask.ospider");
    let mut conn = Connection::open(&path).unwrap();
    crate::collation::ensure(&conn).unwrap();
    crate::schema::migrate(&mut conn, 0, crate::MIGRATIONS).unwrap();
    conn.execute_batch(include_str!("../../../../tests/fixtures/ai/ask/crawl.sql"))
        .unwrap();
    (dir, path)
}

fn ai(path: &Path, sql: &str) -> Result<AiQueryResult, AiQueryError> {
    evaluate_ai(
        path,
        sql,
        AiQueryLimits::default(),
        DEFAULT_HEAP_BYTES,
        Some(no_issues),
    )
}

fn no_issues(
    _: &crate::CrawlFile,
    _: bool,
    _: &os_model::CancelToken,
) -> Result<Vec<IssueHits>, String> {
    Ok(Vec::new())
}

fn statements(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with("--"))
        .collect()
}

// spec: AI-102 [M4]
// spec: AGENT-014 [M4]
#[test]
fn the_attack_list_is_rejected_in_both_configurations_and_the_file_stays_identical() {
    let (_dir, path) = fixture();
    let before = std::fs::read(&path).unwrap();
    let attacks = statements(MALICIOUS);
    assert!(attacks.len() > 60);
    for line in attacks {
        let sql = line.strip_prefix("ai:").unwrap_or(line);
        let error = ai(&path, sql).unwrap_err();
        assert!(
            error.to_string().starts_with("Query rejected: "),
            "{sql}: {error}"
        );
        if sql == line {
            assert!(
                evaluate(&path, sql, &json!({}), None).is_err(),
                "accepted: {sql}"
            );
        }
    }
    let agent: Vec<String> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/agent-m2-sql/attacks.json"
    ))
    .unwrap();
    for sql in agent {
        // A recursive CTE without a table is the one case that AI-102 allows (it ends at the time limit).
        if sql.starts_with("WITH RECURSIVE x(n)") {
            assert_eq!(ai(&path, &sql).unwrap().rows.len(), 3);
        } else {
            let error = ai(&path, &sql).unwrap_err();
            assert!(matches!(error, AiQueryError::Rejected(_)), "{sql}: {error}");
        }
    }
    assert_eq!(before, std::fs::read(&path).unwrap());
}

// spec: AI-102
#[test]
fn every_allowed_view_can_be_listed_and_counted_in_any_spelling() {
    let (_dir, path) = fixture();
    // `q_issues` needs the analysis, which this crate does not know: `os-mcp/tests/ai_query_views.rs`.
    for view in crate::read_api::ai_query_views().filter(|v| *v != live::ISSUES) {
        let all = ai(&path, &format!("SELECT * FROM {view}")).unwrap();
        for name in [view.to_owned(), view.to_uppercase(), format!("\"{view}\"")] {
            let count = ai(&path, &format!("SELECT count(*) FROM {name}")).unwrap();
            assert_eq!(count.rows, [[json!(all.rows.len())]], "{name}");
        }
    }
    let joined = "WITH t AS (SELECT * FROM q_urls) SELECT count(*) FROM t JOIN q_links l ON l.target_url_id = t.url_id";
    assert_eq!(ai(&path, joined).unwrap().rows, [[json!(98)]]);
    // `q_manifest` reads through a CTE `m` of its own; a CTE of the statement with that name opens nothing.
    for sql in [
        "WITH m AS (SELECT * FROM urls) SELECT * FROM m",
        "WITH m AS (SELECT * FROM crawl_meta) SELECT * FROM m",
        "WITH m AS (SELECT readfile('x') AS a) SELECT a FROM m",
        "WITH m(a) AS (SELECT count(*) FROM links) SELECT a FROM m, q_manifest",
    ] {
        assert!(ai(&path, sql).is_err(), "{sql}");
    }
    // Names of internal tables are free for a CTE that covers the whole statement.
    let same = "WITH links AS (SELECT source_url_id AS id FROM q_links), urls AS (SELECT url_id AS id FROM q_urls)
                SELECT (SELECT count(*) FROM urls), (SELECT count(*) FROM links JOIN urls USING (id))";
    assert_eq!(ai(&path, same).unwrap().rows, [[json!(48), json!(98)]]);
    let own = "WITH m AS (SELECT address FROM q_urls) SELECT count(*) AS links FROM m";
    assert_eq!(ai(&path, own).unwrap().rows.len(), 1);
    // Without the text rule a count over an internal table would look the same to the authorizer.
    assert!(ai(&path, "SELECT count(*) FROM links").is_err());
}

// spec: AI-104
#[test]
fn faulty_sql_is_an_sql_error_and_not_a_rejection() {
    let (_dir, path) = fixture();
    let error = ai(&path, "SELECT q_urls.titel FROM q_urls").unwrap_err();
    assert_eq!(
        error,
        AiQueryError::Sql("no such column: q_urls.titel".into())
    );
    for sql in [
        "SELECT address FROM q_urls WHERE",
        "SELECT * FROM q_seiten",
        "",
    ] {
        assert!(matches!(ai(&path, sql), Err(AiQueryError::Sql(_))), "{sql}");
    }
}

// spec: AI-102
#[test]
fn the_row_limit_cuts_and_says_so() {
    let (_dir, path) = fixture();
    let sql = "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM n WHERE i < 50000) SELECT i FROM n";
    let result = ai(&path, sql).unwrap();
    assert_eq!(result.rows.len(), 10_000);
    assert_eq!(
        result.notice().as_deref(),
        Some("Result truncated to 10000 rows")
    );
    let exact = ai(&path, &sql.replace("50000", "10000")).unwrap();
    assert_eq!((exact.rows.len(), exact.notice()), (10_000, None));
    for (timeout_secs, row_limit) in [(0, 100), (121, 100), (1, 99), (1, 1_000_001)] {
        let limits = AiQueryLimits {
            timeout_secs,
            row_limit,
        };
        assert!(check_ai_limits(limits).is_err());
        assert!(evaluate_ai(&path, "SELECT 1", limits, DEFAULT_HEAP_BYTES, None).is_err());
    }
}

// spec: AI-100
#[test]
fn stored_queries_survive_changes_of_internal_tables() {
    let (_dir, path) = fixture();
    let queries = statements(QUERIES);
    assert_eq!(queries.len(), 20);
    let run = |path: &Path| -> Vec<AiQueryResult> {
        queries.iter().map(|q| ai(path, q).unwrap()).collect()
    };
    let before = run(&path);
    assert!(before.iter().all(|r| !r.rows.is_empty()));
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "ALTER TABLE urls RENAME COLUMN h1_1 TO erste_ueberschrift;
             ALTER TABLE urls ADD COLUMN neu TEXT;
             ALTER TABLE links RENAME TO verweise;",
        )
        .unwrap();
    assert_eq!(run(&path), before);
}

// spec: AI-100
#[test]
fn every_column_of_every_allowed_view_is_described() {
    let (_dir, path) = fixture();
    let conn = Connection::open(&path).unwrap();
    let docs = crate::read_api::columns(&conn).unwrap();
    for view in crate::read_api::AI_QUERY_VIEWS {
        let columns = ai(&path, &format!("SELECT * FROM {view}")).unwrap().columns;
        for column in columns {
            assert!(
                docs.iter().any(|d| d.view == *view
                    && d.column == column
                    && !d.description.trim().is_empty()),
                "{view}.{column}"
            );
        }
    }
}

// spec: AI-102
#[test]
fn json_tables_take_apart_values_of_the_query() {
    let (_dir, path) = fixture();
    let each = "SELECT j.value FROM json_each('[1,2,3]') j WHERE j.value > 1";
    assert_eq!(ai(&path, each).unwrap().rows, [[json!(2)], [json!(3)]]);
    let tree = "SELECT count(*) FROM q_urls u JOIN json_tree('{\"a\":[' || u.url_id || ']}') t ON t.type = 'integer'";
    assert_eq!(ai(&path, tree).unwrap().rows, [[json!(48)]]);
}

// spec: AI-102
// spec: AGENT-014
#[test]
fn a_nul_character_hides_no_second_statement() {
    let (_dir, path) = fixture();
    for sql in [
        "SELECT 1\0; DELETE FROM urls",
        "SELECT 1;\0DELETE FROM urls",
        "SELECT 1\0",
    ] {
        let error = ai(&path, sql).unwrap_err();
        assert!(
            matches!(error, AiQueryError::Rejected(_)),
            "{sql:?}: {error}"
        );
        let error = evaluate(&path, sql, &json!({}), None).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("not authorized: invalid character"),
            "{sql:?}: {error}"
        );
    }
}

// spec: AI-100
#[test]
fn a_cte_of_the_statement_does_not_reach_into_a_view() {
    let (_dir, path) = fixture();
    let sql = "WITH urls AS (SELECT 101 AS id, 'x' AS address)
               SELECT address, redirect_url FROM q_redirects, urls u WHERE u.id = 101";
    let error = ai(&path, sql).unwrap_err();
    assert!(error.to_string().contains("ambiguous"), "{error}");
    let sql = sql.replace("SELECT address, redirect_url", "SELECT q_redirects.address");
    assert_eq!(
        ai(&path, &sql).unwrap().rows,
        [[json!("https://shop.example/alt")]]
    );
}
