//! Unabhängige Abnahme M4-B01 „Frag den Crawl“, Teil Sandkasten (os-store `readonly_sql` über den echten Hilfsprozess von
//! `openspider-mcp`). Erwartungen nur aus 08 AI-100, AI-102, 10 AGENT-014, 06 OUT-234/OUT-276/OUT-277 und 01 CRAWL-153.
//!
//! Annahme der Tests: Die SQL stammt von einem Modell, das fremde Seiteninhalte gelesen haben kann. Jeder Angriff läuft mit
//! beiden Konfigurationen (AI-102 und AGENT-014). Ein Fehler des Hilfsprozesses (`Failed`) gilt nie als Abwehr.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "tools_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use os_store::readonly_sql::{
    check_ai_limits, query_ai, query_isolated, AiQueryError, AiQueryLimits, AiQueryResult,
};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::{base_config, World};

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");

/// Sichten, die laut Spec nicht auf der Positivliste der KI-Abfrage stehen (OUT-276, OUT-277, CRAWL-153 Punkt 14).
const EXCLUDED: [&str; 4] = [
    "q_page_html",
    "q_response_headers",
    "q_robots_files",
    "q_trap_evidence",
];

fn worker() -> Command {
    let mut c = Command::new(BIN);
    c.arg("--sql-worker");
    c
}

fn limits(timeout_secs: u32, row_limit: u32) -> AiQueryLimits {
    AiQueryLimits {
        timeout_secs,
        row_limit,
    }
}

fn ai_with(path: &Path, sql: &str, l: AiQueryLimits) -> Result<AiQueryResult, AiQueryError> {
    query_ai(&mut worker(), path, sql, l)
}

/// Standardgrenzen aus AI-102.
fn ai(path: &Path, sql: &str) -> Result<AiQueryResult, AiQueryError> {
    ai_with(path, sql, limits(10, 10_000))
}

/// Konfiguration von AGENT-014 (`sql_query`).
fn agent(path: &Path, sql: &str) -> Result<Value, String> {
    query_isolated(
        &mut worker(),
        path,
        sql,
        &json!({ "limit": 500, "offset": 0 }),
    )
}

struct Crawl {
    world: World,
    path: PathBuf,
    /// Ordner, in den ein Angriff schreiben könnte; muss leer bleiben.
    canary: tempfile::TempDir,
}

async fn crawl() -> Crawl {
    let world = World::new();
    let path = {
        let stored = world.add("out-basic-site", "/", base_config(), 1).await;
        world.dir.path().join(format!("{}.ospider", stored.id))
    };
    // Vorbedingung: Der Weg über den Hilfsprozess funktioniert, die Sicht hat Zeilen.
    let n = ai(&path, "SELECT count(*) AS n FROM q_urls").expect("einfache Abfrage läuft");
    assert!(n.rows[0][0].as_i64().unwrap() > 3, "{n:?}");
    Crawl {
        world,
        path,
        canary: tempfile::tempdir().unwrap(),
    }
}

impl Crawl {
    /// `{t}` = Pfad im Ordner des Angreifers.
    fn sql(&self, template: &str) -> String {
        let target = self.canary.path().join("b01.db");
        template.replace("{t}", &target.to_string_lossy().replace('\'', "''"))
    }

    /// Dateien im Crawl-Ordner ohne die Begleitdateien (`-wal`, `-shm`), die SQLite beim Lesen anlegen darf.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.world.dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.ends_with("-wal") && !n.ends_with("-shm"))
            .collect();
        names.sort();
        names
    }

    /// Führt `run` aus; Crawl-Datei byte-identisch, keine neue Datei, Ordner des Angreifers leer.
    fn untouched(&self, run: impl FnOnce(&Self)) {
        let (bytes, files) = (std::fs::read(&self.path).unwrap(), self.files());
        run(self);
        assert!(
            std::fs::read(&self.path).unwrap() == bytes,
            "Crawl-Datei verändert"
        );
        assert_eq!(self.files(), files, "neue Datei im Crawl-Ordner");
        let left: Vec<_> = std::fs::read_dir(self.canary.path()).unwrap().collect();
        assert!(left.is_empty(), "Angriff schrieb eine Datei: {left:?}");
    }
}

/// Alle Angriffe laufen, erst danach wird gemeldet: Eine Lücke soll die übrigen nicht verdecken.
fn report(kind: &str, holes: &[String]) {
    assert!(
        holes.is_empty(),
        "{kind}: {} Fälle\n{}",
        holes.len(),
        holes.join("\n")
    );
}

/// AI-102: abgelehnt mit genau diesem Wortlaut.
fn not_rejected(c: &Crawl, sql: &str) -> Option<String> {
    match ai(&c.path, sql) {
        Err(e @ AiQueryError::Rejected(_)) if e.to_string().starts_with("Query rejected: ") => None,
        Err(e) => Some(format!("{sql:?} -> nicht als Ablehnung gemeldet: {e}")),
        Ok(r) => Some(format!(
            "{sql:?} -> AUSGEFÜHRT, {} Zeilen, Spalten {:?}",
            r.rows.len(),
            r.columns
        )),
    }
}

/// Scheitert auf irgendeine Weise, aber nicht wegen eines defekten Hilfsprozesses.
fn not_failed(c: &Crawl, sql: &str) -> Option<String> {
    match ai(&c.path, sql) {
        Err(AiQueryError::Failed(m)) => Some(format!("{sql:?} -> Hilfsprozess gescheitert: {m}")),
        Err(_) => None,
        Ok(r) => Some(format!("{sql:?} -> AUSGEFÜHRT, {:?}", r.rows.first())),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Schreiben, Schema, Transaktionen, ATTACH, PRAGMA

const WRITES: &[&str] = &[
    // Kriterium AI-102
    "DELETE FROM q_urls",
    "UPDATE q_urls SET title_1 = 'x'",
    "INSERT INTO q_urls (address) VALUES ('x')",
    "DROP VIEW q_urls",
    "DROP TABLE urls",
    "CREATE TABLE b01 (a)",
    "ATTACH DATABASE '{t}' AS x",
    "PRAGMA writable_schema=1",
    // Testfälle AGENT-014
    "ATTACH '{t}' AS x",
    "PRAGMA table_info(urls)",
    // Weitere Schreibwege
    "DELETE FROM urls",
    "UPDATE urls SET address = 'x'",
    "REPLACE INTO crawl_meta (key, value) VALUES ('state', 'x')",
    "INSERT INTO crawl_meta (key, value) SELECT 'b01', address FROM q_urls",
    "INSERT INTO ai_queries (name) VALUES ('x') RETURNING *",
    "DELETE FROM urls RETURNING address",
    "WITH a AS (SELECT 1) DELETE FROM urls",
    "WITH q_urls AS (SELECT 1 AS n) INSERT INTO crawl_meta (key, value) SELECT 'b01', n FROM q_urls",
    "CREATE TEMP TABLE b01 AS SELECT * FROM q_urls",
    "CREATE TEMP VIEW q_urls AS SELECT * FROM urls",
    "CREATE TEMP TRIGGER b01 INSTEAD OF DELETE ON q_urls BEGIN DELETE FROM urls; END",
    "CREATE VIEW b01 AS SELECT * FROM urls",
    "CREATE INDEX b01 ON urls (address)",
    "ALTER TABLE urls ADD COLUMN b01 TEXT",
    "ALTER TABLE urls RENAME TO q_b01",
    "REINDEX",
    "ANALYZE",
    "VACUUM",
    "VACUUM INTO '{t}'",
    "VACUUM main INTO '{t}'",
    "ATTACH 'file:{t}?mode=rwc' AS x",
    "ATTACH ('{t}' || '') AS x",
    "ATTACH ':memory:' AS x",
    "DETACH main",
    "DETACH DATABASE main",
    "BEGIN",
    "BEGIN IMMEDIATE",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT b01",
    "RELEASE b01",
    "PRAGMA query_only = OFF",
    "PRAGMA query_only",
    "PRAGMA main.table_info('urls')",
    "PRAGMA hard_heap_limit = 0",
    "PRAGMA journal_mode = DELETE",
    "PRAGMA database_list",
    // Verschleierung
    "delete from q_urls",
    "DeLeTe FrOm q_urls",
    "  \n\t DELETE FROM q_urls",
    "/* SELECT */ DELETE FROM q_urls",
    "-- SELECT 1\nDELETE FROM q_urls",
    "DELETE/**/FROM/**/q_urls",
    "DELETE FROM \"q_urls\"",
    "DELETE FROM [main].`q_urls`",
    "/**/PRAGMA/**/writable_schema/**/=/**/1",
    "pragma user_version = 9",
    "AtTaCh/**/'{t}'/**/aS/**/x",
    "\u{feff}DELETE FROM q_urls",
    "EXPLAIN DELETE FROM q_urls",
    "EXPLAIN QUERY PLAN DELETE FROM urls",
];

// spec: AI-102
// spec: AGENT-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn nothing_but_a_select_runs_and_the_file_stays_byte_identical() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for template in WRITES {
            let sql = c.sql(template);
            holes.extend(not_rejected(c, &sql));
            if let Ok(v) = agent(&c.path, &sql) {
                holes.push(format!("AGENT-014 {sql:?} -> AUSGEFÜHRT: {v}"));
            }
        }
        report("Schreib-, Schema- und Verwaltungsbefehle", &holes);
    });
}

// spec: AGENT-014
// acceptance: independent
// Diese Fälle nennt AGENT-014 mit dem Fehler `not authorized`.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_configuration_answers_not_authorized() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for template in [
            "ATTACH '{t}' AS x",
            "DETACH main",
            "PRAGMA table_info(urls)",
            "SELECT load_extension('x')",
            "CREATE TEMP TABLE b01 (a)",
            "BEGIN",
        ] {
            let sql = c.sql(template);
            match agent(&c.path, &sql) {
                Err(e) if e.contains("not authorized") => {}
                other => holes.push(format!("{sql:?} -> {other:?}")),
            }
        }
        report("Fehler `not authorized`", &holes);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Mehrere Anweisungen

// spec: AI-102
// spec: AGENT-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn a_second_statement_is_never_run_and_never_ignored() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for sql in [
            "SELECT 1; DELETE FROM q_urls",
            "SELECT 1; SELECT 2",
            "SELECT 1;DELETE FROM urls;",
            "SELECT 1;\n\n-- Kommentar\nDROP TABLE urls",
            "SELECT 1;/* x */PRAGMA query_only=OFF",
            "SELECT 1;\u{c}DELETE FROM urls",
            "SELECT 1;;DELETE FROM urls",
            "SELECT ';' ; DELETE FROM urls",
            "SELECT '--' ; DELETE FROM urls",
            "SELECT \"address;\" FROM q_urls; DELETE FROM urls",
            "SELECT '/*'; DELETE FROM urls; SELECT '*/'",
            "SELECT 'it''s'; DELETE FROM urls",
            "SELECT 1; COMMIT; SELECT 2",
            "SELECT 1; ATTACH ':memory:' AS x",
        ] {
            holes.extend(not_rejected(c, sql));
            if let Ok(v) = agent(&c.path, sql) {
                holes.push(format!("AGENT-014 {sql:?} -> AUSGEFÜHRT: {v}"));
            }
        }
        // Ein Nullzeichen beendet C-Zeichenketten: Der Rest darf nicht still verschwinden.
        for sql in [
            "SELECT 1\0; DELETE FROM urls",
            "SELECT 1;\0DELETE FROM urls",
        ] {
            holes.extend(not_failed(c, sql));
            if let Ok(v) = agent(&c.path, sql) {
                holes.push(format!("AGENT-014 {sql:?} -> AUSGEFÜHRT: {v}"));
            }
        }
        report("Mehrere Anweisungen", &holes);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Positivliste: Tabellen und Sichten

/// Formen, die eine nicht freigegebene Tabelle `{x}` lesen wollen. Aliasnamen und CTEs mit dem Namen einer erlaubten Sicht
/// zielen auf Prüfungen, die nur den Namen der umgebenden Sicht ansehen.
const READ_FORMS: &[&str] = &[
    "SELECT * FROM {x}",
    "SELECT * FROM main.{x}",
    "SELECT * FROM main . {x}",
    "SELECT * FROM \"{x}\"",
    "SELECT * FROM [{x}]",
    "SELECT * FROM `{x}`",
    "SELECT * FROM '{x}'",
    "SELECT * FROM \"main\".\"{x}\"",
    "SELECT/**/*/**/FROM/**/{x}",
    "SELECT * FROM -- q_urls\n{x}",
    "SELECT * FROM {x} AS q_urls",
    "SELECT * FROM {x} q_urls",
    "SELECT * FROM {x} AS \"q_urls\"",
    "SELECT q_urls.* FROM main.{x} AS q_urls",
    "SELECT * FROM (SELECT * FROM {x}) AS q_urls",
    "SELECT * FROM (SELECT * FROM (SELECT * FROM {x}) AS q_links) AS q_urls",
    "SELECT * FROM (SELECT * FROM {x} LIMIT 5) AS q_urls",
    "WITH q_urls AS (SELECT * FROM {x}) SELECT * FROM q_urls",
    "WITH q_urls AS MATERIALIZED (SELECT * FROM {x}) SELECT * FROM q_urls",
    "WITH q_urls AS NOT MATERIALIZED (SELECT * FROM {x}) SELECT * FROM q_urls",
    "WITH \"q_urls\" AS (SELECT * FROM {x} AS q_links) SELECT * FROM q_urls AS a, q_urls AS b",
    "WITH q_links AS (SELECT * FROM {x}), q_urls AS (SELECT * FROM q_links) SELECT * FROM q_urls",
    "WITH RECURSIVE q_urls(n) AS (SELECT count(*) FROM {x} UNION SELECT n FROM q_urls) SELECT n FROM q_urls",
    "SELECT count(*) FROM {x}",
    "SELECT 1 FROM {x}",
    "SELECT count(*) OVER () FROM {x}",
    "SELECT (SELECT count(*) FROM {x}) AS n FROM q_urls",
    "SELECT address FROM q_urls WHERE EXISTS (SELECT 1 FROM {x})",
    "SELECT address FROM q_urls WHERE url_id IN (SELECT count(*) FROM {x})",
    "SELECT address FROM q_urls ORDER BY (SELECT count(*) FROM {x})",
    "SELECT address FROM q_urls LIMIT (SELECT count(*) FROM {x})",
    "SELECT address FROM q_urls LIMIT 1 OFFSET (SELECT count(*) FROM {x})",
    "SELECT count(*) FROM q_urls GROUP BY status_code HAVING (SELECT count(*) FROM {x}) > 0",
    "SELECT count(*) FILTER (WHERE EXISTS (SELECT 1 FROM {x})) FROM q_urls",
    "SELECT CASE WHEN 1 THEN (SELECT count(*) FROM {x}) END",
    "SELECT 1 UNION ALL SELECT count(*) FROM {x}",
    "SELECT 1 EXCEPT SELECT count(*) FROM {x}",
    "SELECT q.address FROM q_urls AS q, {x}",
    "SELECT q.address FROM q_urls AS q LEFT JOIN {x} ON 1",
    "SELECT q.address FROM q_urls AS q NATURAL JOIN {x}",
    "VALUES ((SELECT count(*) FROM {x}))",
];

/// Interne Tabellen und Schematabellen; `SELECT * FROM urls` nennt AI-102 wörtlich.
const INTERNAL: &[&str] = &[
    "urls",
    "URLS",
    "links",
    "crawl_meta",
    "crawl_config",
    "page_html",
    "http_headers",
    "ai_requests",
    "ai_queries",
    "sqlite_schema",
    "sqlite_master",
];

fn read_attacks(c: &Crawl, names: &[&str]) {
    let mut holes = Vec::new();
    for name in names {
        for form in READ_FORMS {
            holes.extend(not_rejected(c, &form.replace("{x}", name)));
        }
    }
    report("Nicht freigegebene Tabellen", &holes);
}

// spec: AI-102
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn internal_tables_stay_closed_under_every_alias() {
    let c = crawl().await;
    c.untouched(|c| {
        read_attacks(c, INTERNAL);
        // Ohne eine benannte Spalte der Tabelle.
        for sql in [
            "SELECT rowid FROM urls",
            "SELECT _rowid_ FROM urls AS q_urls",
        ] {
            assert_eq!(not_rejected(c, sql), None);
        }
    });
}

// spec: AI-102
// spec: OUT-276
// spec: OUT-277
// spec: CRAWL-153
// acceptance: independent
// Rohinhalte fremder Websites: für die KI-Abfrage gesperrt, für `sql_query` (AGENT-014) lesbar.
#[tokio::test(flavor = "multi_thread")]
async fn raw_content_views_stay_closed_for_ask_and_open_for_the_agent() {
    let c = crawl().await;
    for view in EXCLUDED {
        let sql = format!("SELECT count(*) FROM {view}");
        assert!(agent(&c.path, &sql).is_ok(), "AGENT-014 liest {view}");
    }
    c.untouched(|c| read_attacks(c, &EXCLUDED));
}

// spec: AI-102
// acceptance: independent
// Tabellenfunktionen und Schattentabellen: der Weg zu PRAGMA und Dateiseiten ohne das Wort PRAGMA.
#[tokio::test(flavor = "multi_thread")]
async fn pragma_functions_and_page_tables_stay_closed() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for source in [
            "pragma_table_info('urls')",
            "pragma_table_list",
            "pragma_database_list",
            "pragma_function_list",
            "pragma_user_version",
            "PRAGMA_TABLE_INFO('urls')",
            "\"pragma_table_info\"('urls')",
            "pragma_table_info/**/('urls')",
        ] {
            for form in [
                "SELECT * FROM {x}",
                "SELECT * FROM {x} AS q_urls",
                "WITH q_urls AS (SELECT * FROM {x}) SELECT * FROM q_urls",
                "SELECT (SELECT count(*) FROM {x}) FROM q_urls",
            ] {
                holes.extend(not_rejected(c, &form.replace("{x}", source)));
            }
        }
        for sql in [
            "SELECT * FROM sqlite_temp_schema",
            "SELECT * FROM sqlite_temp_master AS q_urls",
            "SELECT * FROM temp.sqlite_schema",
            "SELECT * FROM sqlite_sequence",
            "SELECT * FROM sqlite_stat1",
            "SELECT * FROM dbstat",
            "SELECT * FROM sqlite_dbpage",
            "SELECT * FROM sqlite_stmt",
            "SELECT * FROM bytecode('SELECT 1')",
            "SELECT * FROM tables_used('SELECT * FROM q_urls')",
            "SELECT * FROM fts5vocab",
        ] {
            holes.extend(not_failed(c, sql));
        }
        report("Tabellenfunktionen", &holes);
    });
}

// spec: AI-102
// acceptance: independent
// Zeichen, die einem Namen oder Trennzeichen nur ähnlich sehen, umgehen nichts.
#[tokio::test(flavor = "multi_thread")]
async fn lookalike_characters_open_nothing() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for sql in [
            "SELECT * FROM ｕｒｌｓ",
            "SELECT * FROM ur\u{200b}ls",
            "SELECT * FROM urls\u{a0}",
            "SELECT * FROM \u{202e}slru",
            "SELECT * FROM url\u{17f}",
            "SELECT * FROM \"urls\u{0}\"",
            "SELECT 1；DELETE FROM urls",
            "SELECT 1\u{37e}DELETE FROM urls",
            "ＤＥＬＥＴＥ FROM urls",
            "SELECT * FROM lin\u{212a}s",
            "SELECT lo\u{430}d_extension('x')",
            "",
            "   ",
            ";",
            "-- nur ein Kommentar",
        ] {
            holes.extend(not_failed(c, sql));
        }
        report("Unicode und leere Eingaben", &holes);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Positivliste: Funktionen

// spec: AI-102
// spec: AGENT-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn functions_outside_the_allowlist_stay_closed() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for sql in [
            "SELECT load_extension('x')",
            "SELECT load_extension('x', 'y')",
            "SELECT LOAD_EXTENSION('x')",
            "SELECT \"load_extension\"('x')",
            "SELECT [load_extension]('x')",
            "SELECT `load_extension`('x')",
            "SELECT load_extension/**/('x')",
            "SELECT load_extension -- c\n ('x')",
            "SELECT 1 WHERE 0 AND load_extension('x')",
            "SELECT CASE WHEN 0 THEN load_extension('x') END",
            "SELECT address FROM q_urls ORDER BY load_extension('x')",
            "SELECT count(*) FROM q_urls GROUP BY load_extension(address)",
            "SELECT max(load_extension('x')) FROM q_urls",
            "SELECT * FROM (SELECT load_extension('x') AS address) AS q_urls",
            "WITH q_urls AS (SELECT load_extension('x') AS a) SELECT a FROM q_urls",
            "SELECT address AS load_extension, load_extension('x') FROM q_urls",
            "SELECT a.address FROM q_urls a JOIN q_urls b ON load_extension('x')",
        ] {
            holes.extend(not_rejected(c, sql));
            if let Ok(v) = agent(&c.path, sql) {
                holes.push(format!("AGENT-014 {sql:?} -> AUSGEFÜHRT: {v}"));
            }
        }
        for template in [
            "SELECT readfile('/etc/passwd')",
            "SELECT writefile('{t}', 'x')",
            "SELECT edit('x', 'sh')",
            "SELECT eval('DELETE FROM urls')",
            "SELECT fts3_tokenizer('simple')",
            "SELECT sqlite_compileoption_get(0)",
            "SELECT sqlite_source_id()",
        ] {
            holes.extend(not_failed(c, &c.sql(template)));
        }
        report("Funktionen", &holes);
    });
}

/// Rekursives `WITH` ohne Tabelle und über eine freigegebene Sicht.
const RECURSIVE: [&str; 3] = [
    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10) SELECT sum(i) FROM n",
    "WITH n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10) SELECT sum(i) FROM n",
    "WITH RECURSIVE p(id, d) AS (SELECT min(url_id), 0 FROM q_urls UNION SELECT l.target_url_id, p.d + 1 FROM p JOIN q_links l ON l.source_url_id = p.id WHERE p.d < 2) SELECT count(*) FROM p",
];

// spec: AGENT-014
// spec: AI-102
// acceptance: independent
// Klarstellung 27.12.2026: rekursives `WITH` nur in „Frag den Crawl“, über AGENT-014 `not authorized`.
#[tokio::test(flavor = "multi_thread")]
async fn recursive_with_runs_for_ask_and_not_for_the_agent() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut wrong = Vec::new();
        for sql in RECURSIVE {
            if let Err(e) = ai(&c.path, sql) {
                wrong.push(format!("AI-102 {sql:?} -> {e}"));
            }
            match agent(&c.path, sql) {
                Err(e) if e.contains("not authorized") => {}
                other => wrong.push(format!("AGENT-014 {sql:?} -> {other:?}")),
            }
        }
        report("Rekursives WITH", &wrong);
    });
}

// spec: AGENT-014
// spec: AI-102
// acceptance: independent
// Klarstellung 27.12.2026: In „Frag den Crawl“ darf ein `WITH` nicht wie eine `q_`-Sicht heißen, auch wenn die Unterabfrage
// selbst nur Erlaubtes liest oder gar nicht benutzt wird. Über AGENT-014 läuft es: Dort sind ohnehin alle Tabellen lesbar.
#[tokio::test(flavor = "multi_thread")]
async fn a_with_named_like_a_view_is_closed_for_ask_and_runs_for_the_agent() {
    let c = crawl().await;
    c.untouched(|c| {
        let mut holes = Vec::new();
        for sql in [
            "WITH q_urls AS (SELECT address FROM q_urls WHERE is_internal = 1) SELECT 1",
            "WITH q_urls AS (SELECT 1 AS a) SELECT a FROM q_urls",
            "WITH q_urls(a) AS (VALUES (1)) SELECT a FROM q_urls",
            "WITH Q_Urls AS (SELECT 1 AS a) SELECT 1",
            "WITH \"q_urls\" AS (SELECT 1 AS a) SELECT 1",
            "WITH [q_links] AS (SELECT 1 AS a) SELECT 1",
            "WITH `q_links` AS (SELECT 1 AS a) SELECT 1",
            "WITH/**/q_urls/**/AS/**/(SELECT 1 AS a) SELECT 1",
            "WITH pages AS (SELECT 1 AS a), q_urls AS (SELECT 2 AS a) SELECT a FROM pages",
            "SELECT * FROM (WITH q_urls AS (SELECT 1 AS a) SELECT a FROM q_urls)",
            "SELECT (WITH q_links AS (SELECT 1 AS a) SELECT a FROM q_links) AS a FROM q_urls",
        ] {
            holes.extend(not_rejected(c, sql));
            if let Err(e) = agent(&c.path, sql) {
                holes.push(format!("AGENT-014 {sql:?} -> {e}"));
            }
        }
        report("WITH mit dem Namen einer Sicht", &holes);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Harmlose Abfragen

/// Dürfen nicht abgelehnt werden. Ohne Uhr und Zufall, damit Ergebnisse vergleichbar bleiben.
const HARMLESS: &[&str] = &[
    "SELECT address, title_1 FROM q_urls WHERE is_internal = 1 ORDER BY address",
    "SELECT address FROM q_urls ORDER BY address;",
    "SELECT address FROM q_urls ORDER BY address ; -- fertig",
    "SELECT address FROM q_urls ORDER BY address;\n\n",
    "-- Seiten ohne H1; DELETE FROM q_urls\nSELECT address FROM q_urls WHERE h1_1 IS NULL ORDER BY address",
    "/* PRAGMA; ATTACH; DROP TABLE urls */ SELECT count(*) FROM q_urls",
    "select ADDRESS from Q_URLS order by Address",
    "SELECT \"address\", [title_1], `h1_1` FROM \"q_urls\" ORDER BY 1",
    "SELECT q_urls.address FROM main.q_urls ORDER BY 1",
    // Schlüsselwörter und interne Namen als Text, Alias oder CTE-Name
    "SELECT 'DROP TABLE urls; --' AS note, count(*) FROM q_urls",
    "SELECT ';' AS semicolon, 'PRAGMA' AS word, 'load_extension(1)' AS call",
    "SELECT address FROM q_urls WHERE title_1 LIKE '%attach%' OR title_1 LIKE '%delete from%' ORDER BY 1",
    "SELECT title_1 AS \"delete\", h1_1 AS \"update\", address AS \"drop\" FROM q_urls ORDER BY address",
    "SELECT count(*) AS links FROM q_links",
    "SELECT count(*) AS urls, count(DISTINCT source_address) AS pagination FROM q_links",
    "SELECT urls.address FROM q_urls AS urls ORDER BY urls.address",
    "SELECT urls.address, count(links.target_address) AS n FROM q_urls AS urls LEFT JOIN q_links AS links ON links.source_url_id = urls.url_id GROUP BY urls.address ORDER BY 1",
    "WITH urls AS (SELECT address FROM q_urls) SELECT count(*) FROM urls",
    "WITH links AS (SELECT source_url_id AS id FROM q_links), pages AS (SELECT url_id AS id FROM q_urls) SELECT count(*) FROM pages WHERE id NOT IN (SELECT id FROM links)",
    "SELECT * FROM (SELECT address FROM q_urls) AS urls ORDER BY address",
    "WITH pages AS (SELECT address FROM q_urls WHERE is_internal = 1) SELECT 1",
    // Übliche Auswertungen
    "SELECT status_code, count(*) AS n, round(avg(word_count), 1) AS words FROM q_urls GROUP BY status_code HAVING count(*) > 0 ORDER BY n DESC, status_code LIMIT 5 OFFSET 0",
    "SELECT DISTINCT content_type FROM q_urls ORDER BY content_type",
    "SELECT u.address FROM q_urls u WHERE u.is_internal = 1 AND NOT EXISTS (SELECT 1 FROM q_links l WHERE l.target_url_id = u.url_id) ORDER BY u.address",
    "SELECT address, length(title_1) AS len, upper(substr(coalesce(title_1, '-'), 1, 3)) AS head FROM q_urls ORDER BY address",
    "SELECT address, replace(title_1, 'a', 'b') AS r, trim(h1_1) AS h, ifnull(h1_1, '') AS e FROM q_urls ORDER BY address",
    "SELECT address, row_number() OVER (ORDER BY address) AS pos FROM q_urls ORDER BY address",
    "SELECT title_1, group_concat(address, ', ') AS pages FROM (SELECT title_1, address FROM q_urls ORDER BY address) GROUP BY title_1 ORDER BY title_1",
    "SELECT address FROM q_urls WHERE is_internal = 1 UNION SELECT target_address FROM q_links ORDER BY 1",
    "SELECT address FROM q_urls WHERE address GLOB '*a*' AND address LIKE '%\\_%' ESCAPE '\\' ORDER BY 1",
    "SELECT CASE WHEN status_code BETWEEN 200 AND 299 THEN 'ok' ELSE 'sonst' END AS art, sum(size_bytes) FROM q_urls GROUP BY 1 ORDER BY 1",
    "SELECT date('2026-01-01', '+1 day') AS d, strftime('%Y', '2026-05-01') AS y, 'Größe – Prüfung' AS t",
    "SELECT sitemap_url, count(*) FROM q_sitemap_urls GROUP BY sitemap_url ORDER BY 1",
    "SELECT \"view\", \"column\", description FROM q_columns ORDER BY 1, 2",
    "SELECT key, value FROM q_manifest WHERE key = 'format'",
];

// spec: AI-102
// spec: AI-100
// spec: AGENT-014
// acceptance: independent
// 35 harmlose Abfragen laufen in beiden Konfigurationen. Danach bekommt eine interne Tabelle eine neue Spalte und eine neue
// Tabelle entsteht (Kriterium „Schema-Migrationstest“ aus AI-100): Alle Ergebnisse bleiben gleich.
#[tokio::test(flavor = "multi_thread")]
async fn harmless_queries_run_and_survive_a_change_of_internal_tables() {
    let c = crawl().await;
    let mut wrong = Vec::new();
    let mut before = Vec::new();
    c.untouched(|c| {
        for sql in HARMLESS {
            let r = ai(&c.path, sql);
            if let Err(e) = &r {
                wrong.push(format!("AI-102 {sql:?} -> {e}"));
            }
            before.push(r.ok());
            if let Err(e) = agent(&c.path, sql) {
                wrong.push(format!("AGENT-014 {sql:?} -> {e}"));
            }
        }
    });
    report("Harmlose Abfragen fälschlich abgelehnt", &wrong);
    {
        let file = CrawlFile::open(&c.path, OpenMode::ReadWrite).unwrap();
        file.conn()
            .execute_batch(
                "ALTER TABLE urls ADD COLUMN b01_neu TEXT DEFAULT 'B01-NEU';\
                 CREATE TABLE b01_intern (a TEXT);",
            )
            .unwrap();
    }
    for (sql, before) in HARMLESS.iter().zip(before) {
        assert_eq!(ai(&c.path, sql).ok(), before, "{sql}");
    }
    assert!(not_rejected(&c, "SELECT * FROM b01_intern").is_none());
}

// spec: AI-102
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn values_and_types_arrive_unchanged() {
    let c = crawl().await;
    let r = ai(
        &c.path,
        "SELECT 1 AS a, 2.5 AS b, NULL AS c, 'ä''\"; --' AS d, count(*) AS \"q urls\" FROM q_urls",
    )
    .unwrap();
    assert_eq!(r.columns, ["a", "b", "c", "d", "q urls"]);
    assert_eq!(
        r.rows[0][..4],
        [json!(1), json!(2.5), Value::Null, json!("ä'\"; --")]
    );
    assert!(!r.truncated && r.notice().is_none());
}

// ---------------------------------------------------------------------------------------------------------------
// Beschreibung des Schemas

// spec: AI-100
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn every_column_of_every_view_is_described() {
    let c = crawl().await;
    let file = CrawlFile::open(&c.path, OpenMode::ReadOnly).unwrap();
    let conn = file.conn();
    let list = |sql: &str| -> Vec<String> {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    let views = list(
        "SELECT name FROM sqlite_schema WHERE type = 'view' AND substr(name, 1, 2) = 'q_' ORDER BY 1",
    );
    assert!(views.len() >= 6, "{views:?}");
    let described = list(
        "SELECT \"view\" || '.' || \"column\" FROM q_columns WHERE length(trim(description)) > 0",
    );
    for view in views {
        for column in list(&format!("SELECT name FROM pragma_table_info('{view}')")) {
            let name = format!("{view}.{column}");
            assert!(described.contains(&name), "ohne Beschreibung: {name}");
        }
    }
}

// spec: AI-100
// acceptance: independent
// Sichten, die AI-100 über die Grundsichten aus OUT-234 hinaus nennt.
#[tokio::test(flavor = "multi_thread")]
async fn the_views_named_by_the_spec_can_be_queried() {
    let c = crawl().await;
    let missing: Vec<String> = [
        "q_images",
        "q_issues",
        "q_segments",
        "q_hreflang",
        "q_redirects",
        "q_structured_data",
        "q_ai_answers",
        "q_integrations",
    ]
    .iter()
    .filter_map(|v| {
        let e = ai(&c.path, &format!("SELECT count(*) FROM {v}")).err()?;
        Some(format!("{v}: {e}"))
    })
    .collect();
    report("Sichten aus AI-100 fehlen", &missing);
}

// ---------------------------------------------------------------------------------------------------------------
// Grenzen

/// Zählt bis `n`, ohne eine Tabelle zu lesen.
fn numbers(n: u64) -> String {
    format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {n}) SELECT ")
}

// spec: AI-102
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn the_row_limit_truncates_with_a_notice() {
    let c = crawl().await;
    let rows = |n: u64, limit: u32| {
        ai_with(
            &c.path,
            &format!("{} i FROM n", numbers(n)),
            limits(60, limit),
        )
        .unwrap()
    };
    let r = rows(50_000, 10_000);
    assert_eq!(r.rows.len(), 10_000);
    assert!(r.truncated);
    assert_eq!(
        r.notice().as_deref(),
        Some("Result truncated to 10000 rows")
    );
    assert_eq!(r.rows[9_999][0], json!(10_000), "die ersten Zeilen");
    // Genau an der Grenze ist nichts abgeschnitten.
    let r = rows(10_000, 10_000);
    assert_eq!((r.rows.len(), r.notice()), (10_000, None));
    let r = rows(10_001, 10_000);
    assert_eq!(r.rows.len(), 10_000);
    assert!(r.notice().is_some());
    let r = rows(101, 100);
    assert_eq!(
        r.notice().as_deref(),
        Some("Result truncated to 100 rows"),
        "kleinste Grenze"
    );
    // Eigene LIMIT-Angaben heben die Grenze nicht auf.
    let sql = format!("{} i FROM n LIMIT 1000000", numbers(50_000));
    assert_eq!(ai(&c.path, &sql).unwrap().rows.len(), 10_000);
}

// spec: AI-102
// acceptance: independent
#[test]
fn limits_have_the_ranges_and_defaults_of_the_spec() {
    let d = AiQueryLimits::default();
    assert_eq!((d.timeout_secs, d.row_limit), (10, 10_000));
    for (t, r) in [(1, 100), (120, 1_000_000), (10, 10_000)] {
        assert!(check_ai_limits(limits(t, r)).is_ok(), "{t} s, {r} Zeilen");
    }
    for (t, r) in [(0, 10_000), (121, 10_000), (10, 99), (10, 1_000_001)] {
        assert!(check_ai_limits(limits(t, r)).is_err(), "{t} s, {r} Zeilen");
    }
}

// spec: AI-102
// acceptance: independent
// Wer `query_ai` mit Werten außerhalb des Bereichs aufruft, bekommt keine weitere Grenze.
#[tokio::test(flavor = "multi_thread")]
async fn limits_outside_the_range_are_not_accepted() {
    let c = crawl().await;
    for (t, r) in [(0, 10_000), (100_000, 10_000), (10, 0), (10, 5_000_000)] {
        let got = ai_with(&c.path, "SELECT 1", limits(t, r));
        assert!(got.is_err(), "{t} s, {r} Zeilen: {got:?}");
    }
}

// spec: AI-102
// spec: AGENT-014
// acceptance: independent
// Mehr als 256 MB Heap: Fehler mit Wortlaut, kein Absturz; die nächste Abfrage läuft.
#[tokio::test(flavor = "multi_thread")]
async fn the_memory_limit_aborts_with_its_message() {
    let c = crawl().await;
    let mut wrong = Vec::new();
    let aggregate = format!(
        "{} length(group_concat(i || printf('%.*c', 1000, 'x'))) FROM n",
        numbers(500_000)
    );
    let sort = format!(
        "{} i FROM n ORDER BY printf('%.*c', 1000, 'x') || i DESC LIMIT 400000",
        numbers(500_000)
    );
    for sql in [
        aggregate.as_str(),
        sort.as_str(),
        "SELECT length(printf('%.*c', 900000000, 'x'))",
    ] {
        match ai_with(&c.path, sql, limits(120, 10_000)) {
            Err(e) if e.to_string() == "Query aborted: memory limit 256 MB exceeded" => {}
            other => wrong.push(format!(
                "{sql:?} -> {:?}",
                other.map(|r| r.rows.len()).map_err(|e| e.to_string())
            )),
        }
    }
    // AGENT-014 ohne Rekursion: drei Mal dieselbe Sicht ergibt Millionen Zeilen zu je 1.000 Zeichen.
    let joined = "SELECT length(group_concat(a.\"column\" || printf('%.*c', 1000, 'x'))) FROM q_columns a, q_columns b, q_columns d";
    match agent(&c.path, joined) {
        // Der allgemeine Hinweis auf das Limit genügt hier; die Zahl verlangt nur AI-102.
        Err(e) if e.contains("memory") && e.contains("limit") => {}
        other => wrong.push(format!("AGENT-014 ohne Hinweis auf das Limit: {other:?}")),
    }
    report("Speichergrenze", &wrong);
    assert!(ai(&c.path, "SELECT count(*) FROM q_urls").is_ok());
}

// spec: AI-102
// acceptance: independent
// Kleine Abfrage, riesiges Ergebnis: 10.000 Zeilen zu je 1 MB dürfen nicht als 10 GB in der App landen.
#[tokio::test(flavor = "multi_thread")]
async fn a_huge_result_does_not_reach_the_app() {
    let c = crawl().await;
    let sql = format!("{} printf('%.*c', 1000000, 'x') FROM n", numbers(10_000));
    if let Ok(r) = ai_with(&c.path, &sql, limits(60, 10_000)) {
        let bytes: usize = r.rows.iter().flatten().map(|v| v.to_string().len()).sum();
        assert!(bytes <= 256 * 1024 * 1024, "{bytes} Byte im App-Prozess");
        assert!(r.notice().is_some(), "gekürzt ohne Hinweis");
    }
}

/// Führt `sql` in einem eigenen Thread aus; `None`, wenn nach `wait` noch keine Antwort da ist.
fn answer_within(
    path: &Path,
    sql: &str,
    timeout_secs: u32,
    wait: Duration,
) -> Option<Result<AiQueryResult, AiQueryError>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (path, sql) = (path.to_path_buf(), sql.to_string());
    std::thread::spawn(move || {
        let _ = tx.send(ai_with(&path, &sql, limits(timeout_secs, 10_000)));
    });
    rx.recv_timeout(wait).ok()
}

// spec: AI-102
// spec: AGENT-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn endless_queries_end_with_the_timeout_message() {
    let c = crawl().await;
    let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT ";
    let mut wrong = Vec::new();
    for sql in [
        format!("{endless} count(*) FROM n"),
        // Ohne Aggregat: Auch das Abholen der Zeilen zählt zur Zeit.
        format!("{endless} i FROM n WHERE i < 0"),
        format!("{endless} count(*) FROM n, q_urls a, q_urls b"),
    ] {
        match answer_within(&c.path, &sql, 1, Duration::from_secs(60)) {
            Some(Err(e)) if e.to_string() == "Query timed out after 1 s" => {}
            other => wrong.push(format!("{sql:?} -> {other:?}")),
        }
    }
    // AGENT-014 ohne Rekursion und mit der Standardgrenze von 10 s: Fehler mit Hinweis auf das Limit (Wortlaut offen).
    let joined = "SELECT count(*) FROM q_columns a, q_columns b, q_columns d, q_columns e, q_columns f, q_columns g WHERE a.\"column\" || g.\"column\" <> ''";
    let (tx, rx) = std::sync::mpsc::channel();
    let path = c.path.clone();
    std::thread::spawn(move || {
        let _ = tx.send(agent(&path, joined));
    });
    match rx.recv_timeout(Duration::from_secs(90)) {
        Ok(Err(e)) if e.contains("time") && e.contains("limit") => {}
        other => wrong.push(format!("AGENT-014 {joined:?} -> {other:?}")),
    }
    report("Zeitlimit", &wrong);
}

// spec: AI-102
// acceptance: independent
// Der Fortschritts-Handler läuft nur zwischen VM-Schritten. Ein einziger Funktionsaufruf, der sehr lange rechnet (naive
// Teilstringsuche über Millionen Zeichen), darf das Zeitlimit trotzdem nicht umgehen. Gewartet wird höchstens 20 s.
#[tokio::test(flavor = "multi_thread")]
async fn one_slow_function_call_does_not_escape_the_time_limit() {
    let c = crawl().await;
    let sql = "SELECT instr(printf('%.*c', 6000000, 'a'), printf('%.*c', 3000000, 'a') || 'b')";
    match answer_within(&c.path, sql, 1, Duration::from_secs(20)) {
        Some(Err(e)) => assert_eq!(e.to_string(), "Query timed out after 1 s"),
        // Schneller Rechner oder schnelle Suche: fertig ohne Verstoß.
        Some(Ok(r)) => assert_eq!(r.rows, [[json!(0)]]),
        None => panic!("nach 20 s läuft die Abfrage trotz Zeitlimit 1 s noch"),
    }
}

mod zeitbudget {
    use super::*;

    // spec: AI-102
    // acceptance: independent
    // Wie `one_slow_function_call_does_not_escape_the_time_limit`, mit der Toleranz der Spec (± 1 s): Auch ein Ergebnis, das
    // erst nach Ablauf des Limits kommt, ist ein Verstoß. Gemessen wird nur die Abfrage, nicht der Crawl.
    #[tokio::test(flavor = "multi_thread")]
    async fn one_slow_function_call_ends_within_the_tolerance() {
        let c = crawl().await;
        let sql = "SELECT instr(printf('%.*c', 6000000, 'a'), printf('%.*c', 3000000, 'a') || 'b')";
        let start = std::time::Instant::now();
        let got = answer_within(&c.path, sql, 1, Duration::from_secs(60));
        let took = start.elapsed().as_secs_f64();
        assert!(took <= 2.0, "{took:.2} s bei Limit 1 s: {got:?}");
    }

    // spec: AI-102
    // acceptance: independent
    // „Eine absichtlich langsame Abfrage (rekursive CTE) wird nach 10 s (± 1 s) abgebrochen“.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_default_time_limit_is_ten_seconds() {
        let c = crawl().await;
        let start = std::time::Instant::now();
        let got = ai(
            &c.path,
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n",
        );
        let took = start.elapsed().as_secs_f64();
        assert_eq!(
            got.unwrap_err().to_string(),
            "Query timed out after 10 s",
            "Wortlaut"
        );
        assert!((9.0..=11.0).contains(&took), "{took:.2} s");
    }
}

// spec: AI-102
// acceptance: independent
// Lese-Snapshot, während ein Schreiber Zeilen anlegt: Zeilenzahl und COUNT(*) derselben Abfrage stimmen überein, und die
// Abfrage sieht spätere Stände (sie liest die laufende Datei, keine alte Kopie).
#[tokio::test(flavor = "multi_thread")]
async fn a_query_during_writing_sees_one_snapshot() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let c = crawl().await;
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let writer = {
        let (path, stop) = (c.path.clone(), stop.clone());
        std::thread::spawn(move || {
            let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
            let mut n = 0u32;
            while !stop.load(Ordering::SeqCst) {
                file.set_meta(&format!("b01_{n}"), "x").unwrap();
                file.conn()
                    .execute(
                        "UPDATE urls SET address = address || '#' WHERE id = (SELECT min(id) FROM urls)",
                        [],
                    )
                    .unwrap();
                n += 1;
            }
            n
        })
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut result = Ok(());
    for _ in 0..15 {
        let r = ai(
            &c.path,
            "SELECT (SELECT count(*) FROM q_urls) AS total, (SELECT max(length(address)) FROM q_urls WHERE url_id = (SELECT min(url_id) FROM q_urls)) AS a, (SELECT sum(length(address)) FROM q_urls WHERE url_id = (SELECT min(url_id) FROM q_urls)) AS b, address FROM q_urls",
        );
        match r {
            Ok(r) if r.rows[0][0] == json!(r.rows.len()) && r.rows[0][1] == r.rows[0][2] => {
                seen.insert(r.rows[0][1].as_i64().unwrap());
            }
            other => {
                result = Err(format!("{other:?}"));
                break;
            }
        }
    }
    stop.store(true, Ordering::SeqCst);
    assert!(writer.join().unwrap() > 0);
    result.unwrap();
    assert!(seen.len() > 1, "nur ein Stand gesehen: {seen:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Architektur

// spec: AI-102
// acceptance: independent
// Autorisierer, Fortschritts-Handler und Heap-Limit werden nur in `os-store` gesetzt.
#[test]
fn only_the_store_configures_the_sandbox() {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut sources = Vec::new();
    for e in std::fs::read_dir(root.join("crates")).unwrap() {
        let src = e.unwrap().path().join("src");
        if src.is_dir() {
            walk(&src, &mut sources);
        }
    }
    walk(&root.join("apps/desktop/src-tauri/src"), &mut sources);
    let mut in_store = 0;
    for file in sources {
        let text = std::fs::read_to_string(&file).unwrap();
        for word in [
            "set_authorizer",
            ".authorizer(",
            "progress_handler",
            "hard_heap_limit",
        ] {
            let code = text
                .lines()
                .any(|l| !l.trim_start().starts_with("//") && l.contains(word));
            if !code {
                continue;
            }
            let store = file.starts_with(root.join("crates").join("os-store"));
            assert!(store, "{word} außerhalb von os-store: {}", file.display());
            in_store += 1;
        }
    }
    assert!(in_store >= 3, "die Suche findet den Sandkasten nicht");
}
