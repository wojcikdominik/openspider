//! Configuration of the sandbox for „Frag den Crawl“ (08 AI-102): allowlist of `q_` views and functions, time and row
//! limit, wording of the failures. The sandbox itself is the one of AGENT-014 in [`super`].
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use rusqlite::{ffi, types::ValueRef};
use serde_json::{json, Value};

use super::{run_worker, sandboxed, tokens::Text, Failure, IssueSource, Setup, WorkerFailure};

/// Time limit in seconds: default and range.
pub const AI_TIMEOUT_SECS: (u32, std::ops::RangeInclusive<u32>) = (10, 1..=120);
/// Row limit: default and range.
pub const AI_ROW_LIMIT: (u32, std::ops::RangeInclusive<u32>) = (10_000, 100..=1_000_000);
/// Upper bound of the result handed over by the worker (serialised rows). Further rows are cut like at the row limit.
const MAX_RESULT_BYTES: usize = 32 * 1024 * 1024;

/// A single long function call does not reach the progress handler. The worker is killed this long after the time limit,
/// counted from the start of its work, which keeps the tolerance of AI-102 (1 s) on slow machines, too.
const KILL_AFTER: Duration = Duration::from_millis(500);

/// Functions a query may call. Anything else SQLite has built in (file, page, debug and extension functions) is
/// rejected; the bodies of the `q_` views are not affected.
pub const AI_FUNCTIONS: &[&str] = &[
    // aggregate and window
    "avg",
    "count",
    "group_concat",
    "string_agg",
    "max",
    "min",
    "sum",
    "total",
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
    // text
    "char",
    "concat",
    "concat_ws",
    "format",
    "printf",
    "glob",
    "hex",
    "instr",
    "length",
    "like",
    "lower",
    "ltrim",
    "octet_length",
    "quote",
    "replace",
    "rtrim",
    "substr",
    "substring",
    "trim",
    "unicode",
    "upper",
    // numbers
    "abs",
    "ceil",
    "ceiling",
    "exp",
    "floor",
    "ln",
    "log",
    "log10",
    "log2",
    "mod",
    "pow",
    "power",
    "round",
    "sign",
    "sqrt",
    "trunc",
    // values
    "coalesce",
    "if",
    "ifnull",
    "iif",
    "nullif",
    "typeof",
    // date and time
    "current_date",
    "current_time",
    "current_timestamp",
    "date",
    "datetime",
    "julianday",
    "strftime",
    "time",
    "timediff",
    "unixepoch",
    // JSON
    "->",
    "->>",
    "json_array_length",
    "json_extract",
    "json_type",
    "json_valid",
];

/// Table-valued functions a query may read from: they only take apart a JSON value that the query itself hands over.
const AI_TABLE_FUNCTIONS: &[&str] = &["json_each", "json_tree"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiQueryLimits {
    pub timeout_secs: u32,
    pub row_limit: u32,
}

impl Default for AiQueryLimits {
    fn default() -> Self {
        Self {
            timeout_secs: AI_TIMEOUT_SECS.0,
            row_limit: AI_ROW_LIMIT.0,
        }
    }
}

/// `Err` names the value outside its range.
pub fn check_ai_limits(limits: AiQueryLimits) -> Result<(), String> {
    if !AI_TIMEOUT_SECS.1.contains(&limits.timeout_secs) {
        return Err("time limit must be 1 to 120 seconds".into());
    }
    if !AI_ROW_LIMIT.1.contains(&limits.row_limit) {
        return Err("row limit must be 100 to 1000000".into());
    }
    Ok(())
}

/// Result of one query. Cell values are untrusted content of the crawled website.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// More rows existed than the row limit (or the size limit of the transfer) allows.
    pub truncated: bool,
}

impl AiQueryResult {
    /// `Result truncated to <n> rows` (AI-102).
    pub fn notice(&self) -> Option<String> {
        self.truncated
            .then(|| format!("Result truncated to {} rows", self.rows.len()))
    }
}

/// Why a query has no result; `Display` is the wording of AI-102.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiQueryError {
    /// Forbidden by the sandbox.
    Rejected(String),
    /// Not executable: syntax error, unknown column, … (AI-104).
    Sql(String),
    /// Limit in seconds.
    TimedOut(u64),
    /// Limit in MB.
    MemoryLimit(i64),
    /// Worker or file not usable; not a fault of the query.
    Failed(String),
}

impl std::fmt::Display for AiQueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(reason) => write!(f, "Query rejected: {reason}"),
            Self::Sql(message) => write!(f, "SQL error: {message}"),
            Self::TimedOut(s) => write!(f, "Query timed out after {s} s"),
            Self::MemoryLimit(mb) => write!(f, "Query aborted: memory limit {mb} MB exceeded"),
            Self::Failed(message) => write!(f, "Query failed: {message}"),
        }
    }
}

impl std::error::Error for AiQueryError {}

impl AiQueryError {
    /// Stable identifier for the interface.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Rejected(_) => "rejected",
            Self::Sql(_) => "sql",
            Self::TimedOut(_) => "timed_out",
            Self::MemoryLimit(_) => "memory_limit",
            Self::Failed(_) => "failed",
        }
    }

    fn to_json(&self) -> Value {
        let detail = match self {
            Self::Rejected(text) | Self::Sql(text) | Self::Failed(text) => json!(text),
            Self::TimedOut(n) => json!(n),
            Self::MemoryLimit(n) => json!(n),
        };
        json!({"kind": self.kind(), "detail": detail})
    }

    fn from_json(value: &Value) -> Self {
        let detail = &value["detail"];
        let text = || detail.as_str().unwrap_or("unknown").to_owned();
        match value["kind"].as_str() {
            Some("rejected") => Self::Rejected(text()),
            Some("sql") => Self::Sql(text()),
            Some("timed_out") => Self::TimedOut(detail.as_u64().unwrap_or(0)),
            Some("memory_limit") => Self::MemoryLimit(detail.as_i64().unwrap_or(0)),
            _ => Self::Failed(text()),
        }
    }
}

fn short(message: &str) -> String {
    let mut out: String = message.chars().take(500).collect();
    if out.len() < message.len() {
        out.push('…');
    }
    out
}

fn megabytes(heap: i64) -> i64 {
    heap / (1024 * 1024)
}

fn sqlite_error(e: rusqlite::Error, timeout: u32, heap: i64) -> AiQueryError {
    use rusqlite::Error as E;
    let (error, message) = match &e {
        E::SqliteFailure(error, message) => {
            (*error, message.clone().unwrap_or_else(|| error.to_string()))
        }
        E::SqlInputError { error, msg, .. } => (*error, msg.clone()),
        E::MultipleStatement => {
            return AiQueryError::Rejected("only one statement is allowed".into())
        }
        other => return AiQueryError::Sql(short(&other.to_string())),
    };
    // Only the wording of SQLite itself: a message can also carry a value of the crawl.
    let denied = message.starts_with("not authorized")
        || message.starts_with("cannot modify")
        || (message.starts_with("access to ") && message.ends_with("is prohibited"))
        || (message.starts_with("table ") && message.contains(" may not be "));
    match error.extended_code & 0xff {
        ffi::SQLITE_INTERRUPT => AiQueryError::TimedOut(timeout.into()),
        ffi::SQLITE_NOMEM => AiQueryError::MemoryLimit(megabytes(heap)),
        ffi::SQLITE_AUTH | ffi::SQLITE_READONLY => AiQueryError::Rejected(short(&message)),
        _ if denied => AiQueryError::Rejected(short(&message)),
        _ => AiQueryError::Sql(short(&message)),
    }
}

fn cell(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => json!(n),
        ValueRef::Real(n) => json!(n),
        ValueRef::Text(s) => json!(String::from_utf8_lossy(s)),
        ValueRef::Blob(b) => json!(hex::encode(b)),
    }
}

/// Rules that need no database: one statement, and it reads.
fn precheck(sql: &str) -> Result<(), AiQueryError> {
    let rejected = |reason: &str| Err(AiQueryError::Rejected(reason.into()));
    if sql.contains('\0') {
        return rejected("invalid character");
    }
    let text = Text::new(sql);
    match text.first_word() {
        None => return Err(AiQueryError::Sql("empty query".into())),
        Some("select" | "with" | "values") => {}
        Some(_) => return rejected("only SELECT is allowed"),
    }
    if text.has_second_statement() {
        return rejected("only one statement is allowed");
    }
    Ok(())
}

/// Evaluates `sql` in the configuration of AI-102.
pub(super) fn evaluate(
    path: &Path,
    sql: &str,
    limits: AiQueryLimits,
    heap: i64,
    issues: Option<IssueSource>,
) -> Result<AiQueryResult, AiQueryError> {
    check_ai_limits(limits).map_err(AiQueryError::Failed)?;
    precheck(sql)?;
    let setup = Setup {
        views: Some(
            crate::read_api::ai_query_views()
                .map(str::to_owned)
                .collect(),
        ),
        own_functions: Some(AI_FUNCTIONS.iter().map(|n| (*n).to_owned()).collect()),
        table_functions: AI_TABLE_FUNCTIONS,
        ai_views: true,
        issues,
        recursive: true,
        timeout: Duration::from_secs(limits.timeout_secs.into()),
    };
    sandboxed(path, sql, setup, |stmt, deadline| {
        let mut result = AiQueryResult {
            columns: stmt.column_names().map(str::to_owned).collect(),
            ..AiQueryResult::default()
        };
        let mut bytes = json!(result.columns).to_string().len();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if Instant::now() >= deadline {
                return Err(Failure::Timeout);
            }
            if result.rows.len() >= limits.row_limit as usize {
                result.truncated = true;
                break;
            }
            let mut cells = Vec::with_capacity(result.columns.len());
            for i in 0..result.columns.len() {
                cells.push(cell(row.get_ref(i)?));
            }
            bytes += Value::from(cells.clone()).to_string().len() + 1;
            if bytes > MAX_RESULT_BYTES {
                if result.rows.is_empty() {
                    return Err(Failure::Other(
                        "row is too large; select fewer columns".into(),
                    ));
                }
                result.truncated = true;
                break;
            }
            result.rows.push(cells);
        }
        Ok(result)
    })
    .map_err(|failure| match failure {
        Failure::Denied(reason) => AiQueryError::Rejected(reason),
        Failure::Sqlite(e) | Failure::Execution(e) => sqlite_error(e, limits.timeout_secs, heap),
        Failure::Timeout => AiQueryError::TimedOut(limits.timeout_secs.into()),
        Failure::Other(message) => AiQueryError::Failed(message),
    })
}

/// Worker side: answer of one request.
pub(super) fn worker(
    path: &Path,
    sql: &str,
    limits: &Value,
    heap: i64,
    issues: Option<IssueSource>,
) -> Value {
    let number = |key: &str| limits[key].as_u64().and_then(|n| u32::try_from(n).ok());
    // A missing value is outside every range and therefore rejected.
    let limits = AiQueryLimits {
        timeout_secs: number("timeout_secs").unwrap_or(0),
        row_limit: number("row_limit").unwrap_or(0),
    };
    match evaluate(path, sql, limits, heap, issues) {
        Ok(r) => {
            json!({"result": {"columns": r.columns, "rows": r.rows, "truncated": r.truncated}})
        }
        Err(failure) => json!({ "failure": failure.to_json() }),
    }
}

/// Runs `sql` against the crawl file `path` in a separate process (`command` must end in [`super::worker_main`]) with
/// the limits and the allowlists of AI-102. Blocks up to the time limit; never call it on a UI thread.
pub fn query_ai(
    command: &mut Command,
    path: &Path,
    sql: &str,
    limits: AiQueryLimits,
) -> Result<AiQueryResult, AiQueryError> {
    check_ai_limits(limits).map_err(AiQueryError::Failed)?;
    precheck(sql)?;
    if sql.len() > 1_000_000 {
        return Err(AiQueryError::Rejected("query text is too long".into()));
    }
    let request = json!({"path": path, "sql": sql, "options": {}, "ai": {
        "timeout_secs": limits.timeout_secs, "row_limit": limits.row_limit}});
    let timeout = Duration::from_secs(limits.timeout_secs.into());
    // Rows, columns and the envelope.
    let max_bytes = 2 * MAX_RESULT_BYTES as u64;
    let mut response =
        run_worker(command, &request, timeout + KILL_AFTER, max_bytes).map_err(|e| match e {
            WorkerFailure::Timeout => AiQueryError::TimedOut(limits.timeout_secs.into()),
            WorkerFailure::Crashed => AiQueryError::Failed("the worker process ended early".into()),
            WorkerFailure::Io(message) => AiQueryError::Failed(short(&message)),
        })?;
    if let Some(failure) = response.get("failure") {
        return Err(AiQueryError::from_json(failure));
    }
    if let Some(error) = response["error"].as_str() {
        return Err(AiQueryError::Failed(short(error)));
    }
    let result = &mut response["result"];
    let truncated = result["truncated"].as_bool().unwrap_or(false);
    let (Value::Array(columns), Value::Array(rows)) =
        (result["columns"].take(), result["rows"].take())
    else {
        return Err(AiQueryError::Failed("the worker sent no result".into()));
    };
    let text = |v: Value| match v {
        Value::String(s) => s,
        other => other.to_string(),
    };
    let cells = |v: Value| match v {
        Value::Array(cells) => cells,
        other => vec![other],
    };
    Ok(AiQueryResult {
        columns: columns.into_iter().map(text).collect(),
        rows: rows.into_iter().map(cells).collect(),
        truncated,
    })
}
