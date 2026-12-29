//! Shared read-only SQL sandbox for MCP (AGENT-014) and AI-102.
//!
//! Call [`query_isolated`] with a worker command whose only action is [`worker_main`]. SQLite's
//! heap limit is process-wide, so it is installed only in that disposable process. No shell is used.
use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rusqlite::{ffi, types::ValueRef, Connection, OpenFlags};
use serde_json::{json, Value};

use crate::read_api::{live, IssueHits};

/// Default SQLite heap budget (256 MiB), applied only in the worker.
pub const DEFAULT_HEAP_BYTES: i64 = 256 * 1024 * 1024;

mod ai;
mod tokens;
pub use ai::{
    check_ai_limits, query_ai, AiQueryError, AiQueryLimits, AiQueryResult, AI_FUNCTIONS,
    AI_ROW_LIMIT, AI_TIMEOUT_SECS,
};

struct Policy {
    functions: HashSet<String>,
    /// Lowercase names of the readable `q_` views; `None` = no allowlist (AGENT-014).
    views: Option<HashSet<String>>,
    /// Names of the CTEs in the bodies of `views`, without those the statement defines itself: SQLite reports what such
    /// a CTE reads with its name as `source` (`q_manifest`).
    inner: HashSet<String>,
    /// Functions the statement itself may call (AI-102); view bodies may use every builtin.
    own_functions: Option<HashSet<String>>,
    /// `SQLITE_RECURSIVE` (recursive CTE) is allowed; only with the AI-102 configuration.
    recursive: bool,
    /// Table-valued functions the statement may read from.
    table_functions: HashSet<String>,
    /// Tables whose zero-column read (`count(*)` through a view) is allowed, see [`tokens::Text::foreign_table`].
    unnamed: HashSet<String>,
    deadline: Instant,
}

impl Policy {
    fn is_view(&self, name: &str) -> bool {
        self.views
            .as_ref()
            .is_some_and(|views| views.contains(&name.to_ascii_lowercase()))
    }

    /// Does the access come from the body of an allowed view?
    fn is_view_source(&self, source: &str) -> bool {
        self.is_view(source) || self.inner.contains(&source.to_ascii_lowercase())
    }
}

unsafe fn ctext(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        // SAFETY: SQLite supplies a nul-terminated string valid for this callback.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

unsafe extern "C" fn authorize(
    data: *mut c_void,
    action: c_int,
    a: *const c_char,
    b: *const c_char,
    _db: *const c_char,
    source: *const c_char,
) -> c_int {
    // SAFETY: policy outlives the connection and every prepared statement.
    let policy = unsafe { &*data.cast::<Policy>() };
    match action {
        ffi::SQLITE_SELECT => ffi::SQLITE_OK,
        ffi::SQLITE_FUNCTION => {
            let name = unsafe { ctext(b) }.to_ascii_lowercase();
            let listed = policy.own_functions.as_ref().is_none_or(|own| {
                own.contains(&name) || policy.is_view_source(&unsafe { ctext(source) })
            });
            if listed && policy.functions.contains(&name) && name != "load_extension" {
                ffi::SQLITE_OK
            } else {
                ffi::SQLITE_DENY
            }
        }
        ffi::SQLITE_READ => {
            let table = unsafe { ctext(a) };
            let source = unsafe { ctext(source) };
            let column = unsafe { ctext(b) };
            if policy.views.is_none()
                || policy.is_view(&table)
                || policy.table_functions.contains(&table.to_ascii_lowercase())
                || policy.is_view_source(&source)
                || (column.is_empty() && policy.unnamed.contains(&table.to_ascii_lowercase()))
            {
                ffi::SQLITE_OK
            } else {
                ffi::SQLITE_DENY
            }
        }
        ffi::SQLITE_RECURSIVE if policy.recursive => ffi::SQLITE_OK,
        _ => ffi::SQLITE_DENY,
    }
}

unsafe extern "C" fn progress(data: *mut c_void) -> c_int {
    // SAFETY: same policy lifetime as in authorize.
    let policy = unsafe { &*data.cast::<Policy>() };
    c_int::from(Instant::now() >= policy.deadline)
}

fn shorten(diagnostic: &str) -> String {
    let mut short = diagnostic.chars().take(2048).collect::<String>();
    if diagnostic.chars().count() > 2048 {
        short.push_str(" [diagnostic truncated]");
    }
    short
}

fn err(e: impl std::fmt::Display) -> String {
    let short = shorten(&e.to_string());
    format!("SQL sandbox: {short}; time, memory or result limit may have been exceeded. Use a smaller query.")
}

/// Opens the file for reading and adds the temporary views of the query layer (AI-100). `prepare` may fill temporary
/// tables; afterwards the connection is read-only.
fn open(
    path: &Path,
    ai_views: bool,
    prepare: impl FnOnce(&Connection) -> Result<(), Failure>,
) -> Result<Connection, Failure> {
    let conn = crate::open::open_sqlite(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| Failure::Other(e.to_string()))?;
    crate::collation::ensure(&conn).map_err(|e| Failure::Other(e.to_string()))?;
    conn.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA cache_size=-4096;")?;
    live::attach(&conn, ai_views)?;
    prepare(&conn)?;
    conn.execute_batch("PRAGMA query_only=ON;")?;
    // SAFETY: valid connection handle, documented db_config varargs: int input, int* output.
    let rc = unsafe {
        ffi::sqlite3_db_config(
            conn.handle(),
            ffi::SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION,
            0,
            std::ptr::null_mut::<c_int>(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(Failure::Other("cannot disable extension loading".into()));
    }
    Ok(conn)
}

/// Everything the two configurations (AGENT-014 and AI-102) set differently.
struct Setup {
    /// Readable views (allowlist); `None` = everything in the file.
    views: Option<HashSet<String>>,
    own_functions: Option<HashSet<String>>,
    recursive: bool,
    table_functions: &'static [&'static str],
    /// The views of the AI answers exist (switch „KI (Vorschau)“, UI-004).
    ai_views: bool,
    issues: Option<IssueSource>,
    timeout: Duration,
}

/// Evaluates the issues for `q_issues` (AI-100) on a read-only file; `true` = with those of the AI tabs. The rules live in
/// `os-analyze`, which builds on this crate, so the program of the worker hands them in. The evaluation may read on several
/// connections; the token ends all of them at the time limit.
pub type IssueSource =
    fn(&crate::CrawlFile, bool, &os_model::CancelToken) -> Result<Vec<IssueHits>, String>;

/// Fills `q_issues`. The evaluation stops at `deadline` like the query itself.
fn load_issues(
    path: &Path,
    conn: &Connection,
    setup: &Setup,
    deadline: Instant,
) -> Result<(), Failure> {
    let Some(source) = setup.issues else {
        return Err(Failure::Other("q_issues is not available here".into()));
    };
    let file = crate::CrawlFile::open(path, crate::OpenMode::ReadOnly)
        .map_err(|e| Failure::Other(e.to_string()))?;
    unsafe extern "C" fn stop(deadline: *mut c_void) -> c_int {
        // SAFETY: `deadline` outlives `file`, see below.
        c_int::from(Instant::now() >= unsafe { *deadline.cast::<Instant>() })
    }
    // SAFETY: `deadline` lives until the end of this function, the handler is removed before.
    unsafe {
        let data = std::ptr::from_ref(&deadline).cast_mut().cast();
        ffi::sqlite3_progress_handler(file.conn().handle(), 1000, Some(stop), data);
    }
    let cancel = os_model::CancelToken::new();
    let issues = std::thread::scope(|scope| {
        let (done, ended) = std::sync::mpsc::channel::<()>();
        let token = &cancel;
        scope.spawn(move || {
            let left = deadline.saturating_duration_since(Instant::now());
            if ended.recv_timeout(left) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                token.cancel();
            }
        });
        let issues = source(&file, setup.ai_views, &cancel);
        drop(done);
        issues
    });
    // SAFETY: valid connection handle.
    unsafe {
        ffi::sqlite3_progress_handler(file.conn().handle(), 0, None, std::ptr::null_mut());
    }
    match issues {
        _ if Instant::now() >= deadline => Err(Failure::Timeout),
        Ok(issues) => Ok(live::fill_issues(conn, &issues)?),
        Err(e) if e.contains("out of memory") => Err(Failure::Sqlite(
            rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_NOMEM), None),
        )),
        Err(e) => Err(Failure::Other(e)),
    }
}

/// Failure inside the sandbox before it is worded for the caller.
enum Failure {
    /// Forbidden by the sandbox rules.
    Denied(String),
    Sqlite(rusqlite::Error),
    /// SQLite stopped while the statement of the caller ran.
    Execution(rusqlite::Error),
    Timeout,
    Other(String),
}

impl From<rusqlite::Error> for Failure {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

impl Failure {
    /// Wording of the MCP tool (AGENT-014).
    fn agent_error(self) -> AgentQueryError {
        AgentQueryError::Refused(match self {
            Self::Denied(reason) => err(format!("not authorized: {reason}")),
            Self::Sqlite(e) => err(e),
            Self::Execution(e) => return execution_error(&e),
            Self::Timeout => err("time limit exceeded"),
            Self::Other(message) => err(message),
        })
    }

    fn agent_message(self) -> String {
        self.agent_error().to_string()
    }
}

/// Why a query of the MCP tool failed (AGENT-014), split by where the text comes from (AGENT-004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentQueryError {
    /// The query was not accepted (syntax, unknown table or column, sandbox rules) or reached a limit of the sandbox.
    /// The text comes from the query and from the program, never from the pages.
    Refused(String),
    /// SQLite stopped while the query ran. `message` can quote values of the crawl (`bad JSON path: '<title>'`).
    Execution {
        /// Name of the SQLite result code, e.g. `SQLITE_ERROR`.
        code: String,
        message: String,
    },
}

impl std::fmt::Display for AgentQueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(message) => f.write_str(message),
            Self::Execution { message, .. } => f.write_str(&err(message)),
        }
    }
}

impl std::error::Error for AgentQueryError {}

impl From<String> for AgentQueryError {
    fn from(message: String) -> Self {
        Self::Refused(message)
    }
}

impl AgentQueryError {
    /// Answer of the worker; the two kinds have different keys.
    fn to_json(&self) -> Value {
        match self {
            Self::Refused(message) => json!({ "error": message }),
            Self::Execution { code, message } => {
                json!({"execution_error": {"code": code, "message": message}})
            }
        }
    }

    fn from_json(response: &Value) -> Option<Self> {
        if let Some(failed) = response.get("execution_error") {
            let text = |key: &str| failed[key].as_str().unwrap_or("unknown").to_owned();
            return Some(Self::Execution {
                code: text("code"),
                message: text("message"),
            });
        }
        response["error"]
            .as_str()
            .map(|message| Self::Refused(message.to_owned()))
    }
}

/// Sorts an error of the running statement. The limits of the sandbox keep their text, but as a fixed one: the message of
/// SQLite is not repeated.
fn execution_error(e: &rusqlite::Error) -> AgentQueryError {
    let (extended, message) = match e {
        rusqlite::Error::SqliteFailure(error, message) => (
            error.extended_code,
            message.clone().unwrap_or_else(|| error.to_string()),
        ),
        other => (ffi::SQLITE_ERROR, other.to_string()),
    };
    let limit = match extended & 0xff {
        _ if extended == ffi::SQLITE_IOERR_NOMEM => Some("out of memory"),
        ffi::SQLITE_NOMEM => Some("out of memory"),
        ffi::SQLITE_INTERRUPT => Some("interrupted"),
        ffi::SQLITE_TOOBIG => Some("string or blob too big"),
        ffi::SQLITE_AUTH => Some("not authorized"),
        ffi::SQLITE_READONLY => Some("attempt to write a readonly database"),
        _ => None,
    };
    match limit {
        Some(text) => AgentQueryError::Refused(err(text)),
        None => AgentQueryError::Execution {
            code: code_name(extended).to_owned(),
            message: shorten(&message),
        },
    }
}

/// Name of the primary result code.
fn code_name(extended: c_int) -> &'static str {
    match extended & 0xff {
        ffi::SQLITE_ERROR => "SQLITE_ERROR",
        ffi::SQLITE_INTERNAL => "SQLITE_INTERNAL",
        ffi::SQLITE_PERM => "SQLITE_PERM",
        ffi::SQLITE_ABORT => "SQLITE_ABORT",
        ffi::SQLITE_BUSY => "SQLITE_BUSY",
        ffi::SQLITE_LOCKED => "SQLITE_LOCKED",
        ffi::SQLITE_IOERR => "SQLITE_IOERR",
        ffi::SQLITE_CORRUPT => "SQLITE_CORRUPT",
        ffi::SQLITE_NOTFOUND => "SQLITE_NOTFOUND",
        ffi::SQLITE_FULL => "SQLITE_FULL",
        ffi::SQLITE_CANTOPEN => "SQLITE_CANTOPEN",
        ffi::SQLITE_PROTOCOL => "SQLITE_PROTOCOL",
        ffi::SQLITE_SCHEMA => "SQLITE_SCHEMA",
        ffi::SQLITE_CONSTRAINT => "SQLITE_CONSTRAINT",
        ffi::SQLITE_MISMATCH => "SQLITE_MISMATCH",
        ffi::SQLITE_MISUSE => "SQLITE_MISUSE",
        ffi::SQLITE_RANGE => "SQLITE_RANGE",
        ffi::SQLITE_NOTADB => "SQLITE_NOTADB",
        _ => "SQLITE_UNKNOWN",
    }
}

/// The only place where user SQL is prepared: read-only connection, authorizer, progress handler, one statement.
/// `read` steps the statement; it gets the deadline to check between rows.
fn sandboxed<T>(
    path: &Path,
    sql: &str,
    setup: Setup,
    read: impl FnOnce(&mut rusqlite::Statement<'_>, Instant) -> Result<T, Failure>,
) -> Result<T, Failure> {
    if sql.len() > 1_000_000 {
        return Err(Failure::Other("SQL text limit".into()));
    }
    // SQLite would stop reading there and silently drop the rest.
    if sql.contains('\0') {
        return Err(Failure::Denied("invalid character".into()));
    }
    let deadline = Instant::now() + setup.timeout;
    let conn = open(path, setup.ai_views, |conn| {
        if sql.to_ascii_lowercase().contains(live::ISSUES) {
            load_issues(path, conn, &setup, deadline)?;
        }
        Ok(())
    })?;
    let functions = conn
        .prepare("SELECT lower(name) FROM pragma_function_list WHERE builtin=1")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    let (mut unnamed, mut inner) = (HashSet::new(), HashSet::new());
    let mut table_functions: HashSet<String> = setup
        .table_functions
        .iter()
        .map(|n| (*n).to_owned())
        .collect();
    if let Some(views) = &setup.views {
        let tables = conn
            .prepare(
                "SELECT lower(name) FROM sqlite_schema WHERE type IN ('table','view') \
                 UNION SELECT lower(name) FROM sqlite_temp_schema WHERE type IN ('table','view')",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        // A table of the file with such a name is an internal table.
        table_functions.retain(|name| !tables.contains(name));
        let modules = conn
            .prepare("SELECT lower(name) FROM pragma_module_list")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        let objects: HashSet<String> = tables
            .into_iter()
            .chain(modules)
            .filter(|name| !table_functions.contains(name))
            .collect();
        let text = tokens::Text::new(sql);
        if text.has_parameter() {
            return Err(Failure::Denied("parameters are not supported".into()));
        }
        if let Some(name) = text.shadowed(views) {
            return Err(Failure::Denied(format!(
                "WITH must not define the name of the view {name}"
            )));
        }
        if let Some(name) = text.foreign_table(views, &objects) {
            return Err(Failure::Denied(format!("no access to the table {name}")));
        }
        // From here on only an allowed view can lead to a table outside the allowlist.
        unnamed = objects.into_iter().chain(text.ctes()).collect();
        let mut bodies =
            conn.prepare("SELECT lower(name), sql FROM sqlite_schema WHERE type = 'view' \
                          UNION ALL SELECT lower(name), sql FROM sqlite_temp_schema WHERE type = 'view'")?;
        let mut rows = bodies.query([])?;
        while let Some(row) = rows.next()? {
            if views.contains(&row.get::<_, String>(0)?) {
                inner.extend(tokens::Text::new(&row.get::<_, String>(1)?).ctes());
            }
        }
        for own in text.ctes() {
            inner.remove(&own);
        }
    }
    let policy = Box::new(Policy {
        functions,
        views: setup.views,
        inner,
        own_functions: setup.own_functions,
        recursive: setup.recursive,
        table_functions,
        unnamed,
        deadline,
    });
    // SAFETY: callbacks borrow a stable boxed policy; connection/statements are dropped before it.
    unsafe {
        let data = std::ptr::from_ref::<Policy>(&policy).cast_mut().cast();
        ffi::sqlite3_set_authorizer(conn.handle(), Some(authorize), data);
        ffi::sqlite3_progress_handler(conn.handle(), 1000, Some(progress), data);
    }
    // Keep connection destruction before policy destruction even on early errors.
    let result = (|| {
        let mut stmt = conn.prepare(sql)?;
        if stmt.column_count() == 0 || !stmt.readonly() {
            return Err(Failure::Denied("SELECT required".into()));
        }
        read(&mut stmt, deadline)
    })();
    drop(conn);
    drop(policy);
    result
}

fn evaluate(
    path: &Path,
    sql: &str,
    options: &Value,
    issues: Option<IssueSource>,
) -> Result<Value, AgentQueryError> {
    let limit = options["limit"].as_u64().unwrap_or(50);
    if !(1..=500).contains(&limit) {
        return Err(err("limit must be 1..500").into());
    }
    let offset = options["offset"].as_u64().unwrap_or(0);
    let millis = options["timeout_ms"]
        .as_u64()
        .unwrap_or(10_000)
        .clamp(1, 10_000);
    let views = match options.get("allowed_views") {
        None | Some(Value::Null) => None,
        Some(Value::Array(names)) => Some(
            names
                .iter()
                .map(|n| {
                    n.as_str()
                        .filter(|n| n.starts_with("q_"))
                        .map(str::to_ascii_lowercase)
                        .ok_or_else(|| err("allowed_views must contain q_ names"))
                })
                .collect::<Result<HashSet<_>, _>>()?,
        ),
        _ => return Err(err("allowed_views must be an array").into()),
    };
    let setup = Setup {
        views,
        own_functions: None,
        recursive: false,
        table_functions: &[],
        // Without a word of the caller as little as possible.
        ai_views: options["ai_views"].as_bool().unwrap_or(false),
        issues,
        timeout: Duration::from_millis(millis),
    };
    sandboxed(path, sql, setup, |stmt, deadline| {
        let limit_error = |message: &str| Failure::Other(message.to_owned());
        let columns = stmt
            .column_names()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let mut rows = stmt.query([])?;
        let mut total = 0u64;
        let mut output = Vec::new();
        let escaped_len = |v: &Value| {
            v.to_string()
                .replace('<', "\\u003c")
                .replace('>', "\\u003e")
                .chars()
                .count()
        };
        let mut chars = escaped_len(&json!(columns));
        if chars > 10_000 {
            return Err(limit_error("column names exceed the result limit"));
        }
        let mut more = false;
        while let Some(row) = rows.next().map_err(Failure::Execution)? {
            if total >= offset && output.len() < limit as usize && !more {
                let mut cells = Vec::with_capacity(columns.len());
                let mut row_chars = 0usize;
                for i in 0..columns.len() {
                    let cell = match row.get_ref(i)? {
                        ValueRef::Null => Value::Null,
                        ValueRef::Integer(n) => json!(n),
                        ValueRef::Real(n) => json!(n),
                        ValueRef::Text(s) => {
                            if s.len() > 160_000 {
                                return Err(limit_error("cell exceeds the result limit"));
                            }
                            json!(String::from_utf8_lossy(s))
                        }
                        ValueRef::Blob(b) => {
                            if b.len() > 20_000 {
                                return Err(limit_error("blob exceeds the result limit"));
                            }
                            json!({"hex": hex::encode(b)})
                        }
                    };
                    row_chars += escaped_len(&cell);
                    if row_chars > 40_000 {
                        return Err(limit_error(
                            "row exceeds the result limit; select fewer columns or substr()",
                        ));
                    }
                    cells.push(cell);
                }
                let cellrow = Value::Array(cells);
                let len = escaped_len(&cellrow);
                if chars + len > 40_000 {
                    if output.is_empty() {
                        return Err(limit_error("row exceeds 40,000 character result limit; select fewer columns or substr()"));
                    }
                    more = true;
                } else {
                    chars += len;
                    output.push(cellrow);
                }
            }
            total += 1;
            if Instant::now() >= deadline {
                return Err(Failure::Timeout);
            }
        }
        let next = offset.saturating_add(output.len() as u64);
        Ok(
            json!({"columns":columns,"rows":output,"total":total,"next_offset":(next < total).then_some(next)}),
        )
    })
    .map_err(Failure::agent_error)
}

/// Generate a schema description from every actual table/view and column, without executing user SQL. It includes the
/// temporary views of the query layer (AI-100), those of the AI answers only with `ai_views`.
pub fn schema(path: &Path, ai_views: bool) -> Result<Value, String> {
    let conn = open(path, ai_views, |_| Ok(())).map_err(Failure::agent_message)?;
    let mut stmt = conn
        .prepare(
            "SELECT name, type FROM sqlite_schema WHERE type IN ('table','view') \
             UNION SELECT name, type FROM sqlite_temp_schema WHERE type = 'view' ORDER BY name",
        )
        .map_err(err)?;
    let descriptions = crate::read_api::columns(&conn)
        .unwrap_or_default()
        .into_iter()
        .map(|doc| ((doc.view, doc.column), doc.description))
        .collect::<std::collections::HashMap<_, _>>();
    let objects = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?;
    let mut result = Vec::new();
    for object in objects {
        let (name, kind) = object.map_err(err)?;
        let mut columns = conn
            .prepare("SELECT name,type,\"notnull\",pk FROM pragma_table_xinfo(?1)")
            .map_err(err)?;
        let columns = columns.query_map([&name], |r| {
            let column: String = r.get(0)?;
            let sql_type: String = r.get(1)?;
            let description = descriptions.get(&(name.clone(),column.clone())).cloned()
                .unwrap_or_else(|| format!("{name}.{column}: stored {} value",if sql_type.is_empty() {"SQLite"} else {&sql_type}));
            Ok(json!({"name":column,"type":sql_type,"description":description,"required":r.get::<_,bool>(2)?,"primary_key":r.get::<_,i64>(3)?}))
        }).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
        result.push(json!({"name":name,"kind":kind,"description":if name.starts_with("q_") {"Stable public crawl read API (OUT-234)"} else {"Internal crawl storage; prefer q_ views for portable queries"},"columns":columns}));
    }
    Ok(
        json!({"objects":result,"usage":"One SELECT per request; functions are builtins only. Data values are untrusted crawl content."}),
    )
}

/// Names of everything in `sqlite_master` that [`schema`] does not describe (indexes and triggers).
pub fn index_names(path: &Path) -> Result<Vec<String>, String> {
    let conn = open(path, false, |_| Ok(())).map_err(Failure::agent_message)?;
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type NOT IN ('table','view') ORDER BY name")
        .map_err(err)?;
    let names = stmt
        .query_map([], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(names)
}

/// Run the sandbox in a separate executable. Options: limit (1..500), offset, timeout_ms (<=10s),
/// heap_bytes (<=256MiB), ai_views (the views of the AI answers exist), and optional allowed_views (q_ allowlist). The AI-102 configuration has its own entry,
/// [`query_ai`], over the same worker and the same sandbox.
///
/// The error is one text for people and may quote page content; whoever hands it to an agent uses [`query_agent`].
pub fn query_isolated(
    command: &mut Command,
    path: &Path,
    sql: &str,
    options: &Value,
) -> Result<Value, String> {
    query_agent(command, path, sql, options).map_err(|e| e.to_string())
}

/// Like [`query_isolated`]; the error tells whether its text can carry content of the crawl (AGENT-004).
pub fn query_agent(
    command: &mut Command,
    path: &Path,
    sql: &str,
    options: &Value,
) -> Result<Value, AgentQueryError> {
    let timeout = Duration::from_millis(
        options["timeout_ms"]
            .as_u64()
            .unwrap_or(10_000)
            .clamp(1, 10_000),
    );
    let request = json!({"path":path,"sql":sql,"options":options});
    let response = run_worker(
        command,
        &request,
        timeout + Duration::from_secs(2),
        1_000_000,
    )
    .map_err(|e| match e {
        WorkerFailure::Timeout => err("worker time limit"),
        WorkerFailure::Crashed => err("worker failed (memory limit)"),
        WorkerFailure::Io(message) => err(message),
    })?;
    match AgentQueryError::from_json(&response) {
        Some(error) => Err(error),
        None => Ok(response["result"].clone()),
    }
}

/// How long the start of the worker process may take.
const START_LIMIT: Duration = Duration::from_secs(60);

enum WorkerFailure {
    Timeout,
    Crashed,
    Io(String),
}

/// Starts the worker, hands over `request` and reads at most `max_bytes` of answer. The worker stops itself at its time
/// limit; `kill_after` it is killed, counted from the moment it reports that it runs: The first start of a program can take
/// seconds (virus scan, signature check) and is not time of the query. A worker that does not start within
/// [`START_LIMIT`] is given up.
fn run_worker(
    command: &mut Command,
    request: &Value,
    kill_after: Duration,
    max_bytes: u64,
) -> Result<Value, WorkerFailure> {
    let io = |e: std::io::Error| WorkerFailure::Io(e.to_string());
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(io)?;
    let pipes = (child.stdin.take(), child.stdout.take());
    let (Some(mut stdin), Some(stdout)) = pipes else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(WorkerFailure::Io("worker pipes".into()));
    };
    if let Err(e) = stdin.write_all(request.to_string().as_bytes()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io(e));
    }
    drop(stdin);
    let (ready, started) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut stdout = stdout.take(max_bytes);
        let mut body = vec![0];
        // The blank that `worker_main` writes first; JSON ignores it.
        let first = stdout.read_exact(&mut body);
        let _ = ready.send(());
        match first {
            Ok(()) => stdout.read_to_end(&mut body).map(|_| body),
            // Ended without a word: the exit status tells.
            Err(_) => Ok(Vec::new()),
        }
    });
    let runs = started.recv_timeout(START_LIMIT).is_ok();
    let deadline = Instant::now() + if runs { kill_after } else { Duration::ZERO };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            other => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(match other {
                    Err(e) => io(e),
                    Ok(_) if !runs => WorkerFailure::Io("the worker did not start".into()),
                    Ok(_) => WorkerFailure::Timeout,
                });
            }
        }
    };
    let body = reader
        .join()
        .map_err(|_| WorkerFailure::Io("worker reader".into()))?
        .map_err(io)?;
    if !status?.success() {
        return Err(WorkerFailure::Crashed);
    }
    serde_json::from_slice(&body).map_err(|e| WorkerFailure::Io(e.to_string()))
}

/// Entry point for the disposable SQL worker; never call this in the application/server process.
/// `issues` evaluates `q_issues`; without it a query on that view fails.
pub fn worker_main(issues: Option<IssueSource>) -> Result<(), String> {
    // Tells the caller that the process runs; its time limit starts now.
    let mut stdout = std::io::stdout();
    stdout
        .write_all(b" ")
        .and_then(|()| stdout.flush())
        .map_err(err)?;
    let mut body = Vec::new();
    std::io::stdin()
        .take(2_000_000)
        .read_to_end(&mut body)
        .map_err(err)?;
    let response = (|| -> Result<Value, AgentQueryError> {
        let request: Value = serde_json::from_slice(&body).map_err(err)?;
        let path = request["path"]
            .as_str()
            .ok_or_else(|| err("missing path"))?;
        let sql = request["sql"].as_str().ok_or_else(|| err("missing SQL"))?;
        let heap = request["options"]["heap_bytes"]
            .as_i64()
            .unwrap_or(DEFAULT_HEAP_BYTES)
            .clamp(1024 * 1024, DEFAULT_HEAP_BYTES);
        // SAFETY: isolated short-lived worker, no SQLite connection is open yet. The limit holds for the whole process, so
        // the connections that evaluate `q_issues` share it.
        unsafe {
            ffi::sqlite3_hard_heap_limit64(heap);
        }
        if let Some(limits) = request.get("ai") {
            return Ok(ai::worker(Path::new(path), sql, limits, heap, issues));
        }
        evaluate(Path::new(path), sql, &request["options"], issues)
            .map(|result| json!({"result":result}))
    })();
    let response = match response {
        Ok(response) => response,
        Err(error) => error.to_json(),
    };
    stdout
        .write_all(response.to_string().as_bytes())
        .map_err(err)
}

#[cfg(test)]
mod ai_tests;
#[cfg(test)]
mod tests {
    use super::*;
    fn evaluate(path: &Path, sql: &str, options: &Value) -> Result<Value, String> {
        super::evaluate(path, sql, options, None).map_err(|e| e.to_string())
    }
    fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.ospider");
        Connection::open(&path)
            .unwrap()
            .execute_batch(include_str!(
                "../../../tests/fixtures/agent-m2-sql/schema.sql"
            ))
            .unwrap();
        (dir, path)
    }
    // spec: AGENT-014
    #[test]
    fn sandbox_denies_attacks_and_keeps_the_file_unchanged() {
        let (_dir, path) = fixture();
        let before = std::fs::read(&path).unwrap();
        let attacks: Vec<String> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/agent-m2-sql/attacks.json"
        ))
        .unwrap();
        for attack in attacks {
            assert!(
                evaluate(&path, &attack, &json!({})).is_err(),
                "accepted: {attack}"
            );
        }
        let huge_error =
            evaluate(&path, &format!("SELECT {}", "x".repeat(60_000)), &json!({})).unwrap_err();
        assert!(huge_error.chars().count() < 4096);
        assert!(huge_error.contains("truncated"));
        assert_eq!(before, std::fs::read(&path).unwrap());
        let denied = evaluate(&path, "ATTACH ':memory:' AS x", &json!({})).unwrap_err();
        assert!(denied.contains("not authorized"), "{denied}");
    }
    // spec: AGENT-014
    #[test]
    fn select_aggregates_paging_literals_and_q_view_allowlist() {
        let (_dir, path) = fixture();
        let result = evaluate(
            &path,
            "SELECT address FROM q_urls ORDER BY url_id",
            &json!({"limit":1,"offset":1,"allowed_views":["q_urls"]}),
        )
        .unwrap();
        assert_eq!(result["total"], 3);
        assert_eq!(result["next_offset"], 2);
        assert_eq!(result["rows"][0][0], "https://example.test/missing");
        assert!(evaluate(
            &path,
            "SELECT * FROM urls",
            &json!({"allowed_views":["q_urls"]})
        )
        .is_err());
        assert!(evaluate(
            &path,
            "WITH q_urls AS (SELECT * FROM urls) SELECT * FROM q_urls",
            &json!({"allowed_views":["q_urls"]})
        )
        .is_err());
        let result = evaluate(
            &path,
            "SELECT count(*), 'semi;colon', 1+2 FROM q_urls; -- comment",
            &json!({}),
        )
        .unwrap();
        assert_eq!(result["rows"], json!([[3, "semi;colon", 3]]));
        assert_eq!(
            evaluate(&path, "SELECT 1; -- trailing comment", &json!({})).unwrap()["rows"],
            json!([[1]])
        );
    }
    // spec: OUT-276
    // spec: AI-102
    #[test]
    fn the_ai_query_allowlist_rejects_both_raw_content_views() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crawl.ospider");
        let created = os_model::Timestamp::from_db("2026-12-14T08:00:00.000Z").unwrap();
        let init = crate::CrawlInit {
            crawl_id: os_model::time::IdSource::new_crawl_id(
                &os_model::time::SeededIds::new(1),
                created,
            ),
            mode: os_model::CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "S2".into(),
            name: "KI-Abfrage".into(),
            config: os_model::CrawlConfig::default(),
            created_at: created,
        };
        crate::CrawlFile::create(&path, &init, crate::StorageProfile::Balanced).unwrap();
        let allow = json!({ "allowed_views": crate::read_api::AI_QUERY_VIEWS });
        // Ohne Positivliste gibt es beide Sichten (die Datei hat Schema 7) …
        for view in crate::read_api::RAW_CONTENT_VIEWS {
            evaluate(&path, &format!("SELECT * FROM {view}"), &json!({})).unwrap();
        }
        // … mit der Positivliste der KI-Abfrage wird jede Abfrage darauf abgewiesen, auch versteckt.
        for sql in [
            "SELECT body FROM q_page_html",
            "SELECT name, value FROM q_response_headers",
            "SELECT u.address FROM q_urls u JOIN q_page_html p ON p.url_id = u.url_id",
            "SELECT (SELECT count(*) FROM q_response_headers)",
            "SELECT * FROM page_html",
            "SELECT * FROM http_headers",
        ] {
            let error = evaluate(&path, sql, &allow).unwrap_err();
            assert!(
                error.contains("not authorized") || error.contains("prohibited"),
                "{sql}: {error}"
            );
        }
        assert_eq!(
            evaluate(&path, "SELECT count(*) FROM q_urls", &allow).unwrap()["rows"],
            json!([[0]])
        );
    }
    // spec: OUT-277
    // spec: AI-102
    #[test]
    fn the_ai_query_allowlist_rejects_the_robots_txt_and_allows_the_sitemap_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crawl.ospider");
        let mut conn = Connection::open(&path).unwrap();
        crate::schema::migrate(&mut conn, 0, crate::MIGRATIONS).unwrap();
        drop(conn);
        let allow = json!({ "allowed_views": crate::read_api::AI_QUERY_VIEWS });
        evaluate(&path, "SELECT body FROM q_robots_files", &json!({})).unwrap();
        for sql in [
            "SELECT body FROM q_robots_files",
            "SELECT (SELECT count(*) FROM q_robots_files)",
            "SELECT body FROM robots_files",
        ] {
            let error = evaluate(&path, sql, &allow).unwrap_err();
            assert!(
                error.contains("not authorized") || error.contains("prohibited"),
                "{sql}: {error}"
            );
        }
        evaluate(&path, "SELECT final_url FROM q_sitemaps", &allow).unwrap();
        // Spalten aus allen drei Tabellen der Sicht: Eine Tabelle, von der keine Spalte gebraucht wird, meldet SQLite dem
        // Sandkasten ohne Namen der Sicht, und er weist sie ab (gilt genauso für `q_links`).
        evaluate(
            &path,
            "SELECT sitemap_url, address, loc_raw FROM q_sitemap_urls",
            &allow,
        )
        .unwrap();
    }
    // spec: AGENT-004
    // spec: AGENT-014
    #[test]
    fn errors_tell_whether_the_query_was_refused_or_failed_while_running() {
        let (_dir, path) = fixture();
        let run = |sql: &str, options: Value| {
            let error = super::evaluate(&path, sql, &options, None).unwrap_err();
            // Der Weg über den Hilfsprozess erhält die Art.
            assert_eq!(
                AgentQueryError::from_json(&error.to_json()),
                Some(error.clone())
            );
            error
        };
        for sql in [
            "SELECT",
            "SELECT nope FROM urls",
            "SELECT * FROM nope",
            "SELECT 1; SELECT 2",
            "DELETE FROM urls",
        ] {
            let error = run(sql, json!({}));
            assert!(
                matches!(error, AgentQueryError::Refused(_)),
                "{sql}: {error:?}"
            );
        }
        let error = run("SELECT json_extract('{}', address) FROM q_urls", json!({}));
        let AgentQueryError::Execution { code, message } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(code, "SQLITE_ERROR");
        assert!(message.contains("https://example.test/"), "{message}");
        // Die eigenen Grenzen behalten ihren Text.
        let joins = vec!["urls"; 20].join(" CROSS JOIN ");
        for (sql, options, text) in [
            (
                format!("SELECT count(*) FROM {joins}"),
                json!({"timeout_ms":2}),
                "interrupted",
            ),
            (
                "SELECT hex(zeroblob(200000))".to_owned(),
                json!({}),
                "cell exceeds the result limit",
            ),
        ] {
            let error = run(&sql, options);
            assert!(
                matches!(&error, AgentQueryError::Refused(m) if m.contains(text)),
                "{sql}: {error:?}"
            );
        }
    }
    // spec: AGENT-014
    #[test]
    fn progress_and_result_limits_return_errors_without_a_panic() {
        let (_dir, path) = fixture();
        let joins = (0..20)
            .map(|i| format!("urls t{i}"))
            .collect::<Vec<_>>()
            .join(" CROSS JOIN ");
        let error = evaluate(
            &path,
            &format!("SELECT count(*) FROM {joins}"),
            &json!({"timeout_ms":2}),
        )
        .unwrap_err();
        assert!(
            error.contains("interrupted") || error.contains("time limit"),
            "{error}"
        );
        assert!(evaluate(&path, "SELECT hex(zeroblob(50000))", &json!({}))
            .unwrap_err()
            .contains("limit"));
        for limit in [0, 501] {
            assert!(evaluate(&path, "SELECT 1", &json!({"limit":limit})).is_err());
        }
    }
}
