//! `--export-query <Name>` (06 OUT-201, 08 AI-103, AI-105): exportiert das Ergebnis einer gespeicherten Abfrage. Es geht
//! nie eine KI-Anfrage hinaus; die Abfrage läuft wie in der App im abgeschirmten Hilfsprozess (AI-102).
use std::path::Path;
use std::process::Command;

use os_analyze::defs::ColumnKind;
use os_export::{ExportFileInfo, Format, TableWriter};
use os_model::config::SavedQuery;
use os_model::{Clock, CrawlConfig, Value as Cell};
use os_store::readonly_sql::{query_ai, AiQueryLimits, AiQueryResult};
use os_store::{CrawlFile, OpenMode};
use serde_json::Value;

use crate::exit::CliError;

/// Aufgelöste Abfrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportQuery {
    pub name: String,
    pub sql: String,
}

/// Sucht `name` in den Abfragen der Konfigurationen und des geladenen Crawls: erst wörtlich, dann ohne Groß-/Kleinschreibung.
pub fn resolve(
    name: &str,
    configs: &[&CrawlConfig],
    loaded: Option<&Path>,
) -> Result<ExportQuery, CliError> {
    let name = name.trim();
    let mut known: Vec<ExportQuery> = configs
        .iter()
        .flat_map(|cfg| &cfg.ai.queries)
        .map(|SavedQuery { name, sql, .. }| ExportQuery {
            name: name.clone(),
            sql: sql.clone(),
        })
        .collect();
    if let Some(path) = loaded {
        let saved = CrawlFile::open(path, OpenMode::ReadOnly)
            .and_then(|file| os_store::ai::queries::saved(file.conn()))
            .map_err(|e| CliError::usage(format!("--export-query: {e}")))?;
        known.extend(saved.into_iter().map(|q| ExportQuery {
            name: q.name,
            sql: q.sql,
        }));
    }
    let folded = name.to_lowercase();
    let found = known
        .iter()
        .find(|q| q.name == name)
        .or_else(|| known.iter().find(|q| q.name.to_lowercase() == folded));
    if let Some(query) = found {
        return Ok(query.clone());
    }
    let mut names: Vec<String> = known.iter().map(|q| format!("'{}'", q.name)).collect();
    names.sort();
    names.dedup();
    Err(CliError::usage(if names.is_empty() {
        format!("--export-query: unbekannte Abfrage '{name}' – es sind keine Abfragen gespeichert")
    } else {
        format!(
            "--export-query: unbekannte Abfrage '{name}' – gespeichert: {}",
            names.join(", ")
        )
    }))
}

/// Führt die Abfrage aus und schreibt ihr Ergebnis nach `out`.
pub fn export(
    file: &CrawlFile,
    query: &ExportQuery,
    out: &Path,
    format: Format,
    opts: &os_export::types::WriterOptions,
    cancel: &os_model::CancelToken,
) -> Result<ExportFileInfo, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    command.args(["mcp", "--sql-worker"]);
    let result = query_ai(
        &mut command,
        file.path(),
        &query.sql,
        AiQueryLimits::default(),
    )
    .map_err(|e| e.to_string())?;
    let started = file.meta().map_err(|e| e.to_string())?.started_at;
    let path = out.join(file_name(&query.name, started, format));
    let mut ctx = os_export::types::ExportCtx {
        cancel,
        progress: &|_| {},
        skip_empty: false,
        workbook: None,
        skipped: Vec::new(),
    };
    let sheet = format!("Ask the Crawl – {}", query.name);
    let csv = format == Format::Csv;
    let info = os_export::output::write_table(&path, format, &sheet, opts, &mut ctx, |writer| {
        write(&result, writer, csv)
    });
    let mut info = info
        .map_err(|e| e.to_string())?
        .ok_or("Export ohne Datei")?;
    info.warnings.extend(result.notice());
    Ok(info)
}

/// `<Name>_<JJJJ-MM-TT>.<Endung>` mit dem Startdatum des Crawls in lokaler Zeit (OUT-020).
fn file_name(name: &str, started: Option<os_model::Timestamp>, format: Format) -> String {
    let started = started.unwrap_or_else(|| os_model::SystemClock.now());
    let date: String = started.to_export().chars().take(10).collect();
    let ext = if format == Format::Xlsx {
        "xlsx"
    } else {
        "csv"
    };
    let base = os_export::naming::file_name(name, None, ext);
    let stem = base.strip_suffix(&format!(".{ext}")).unwrap_or(&base);
    format!("{stem}_{date}.{ext}")
}

fn write(
    result: &AiQueryResult,
    out: &mut dyn TableWriter,
    csv: bool,
) -> Result<(), os_export::ExportError> {
    let columns: Vec<String> = result.columns.iter().map(|c| guarded(c, csv)).collect();
    out.header(&columns)?;
    for row in &result.rows {
        let (kinds, values): (Vec<_>, Vec<_>) = row.iter().map(|v| cell(v, csv)).unzip();
        out.row(&kinds, &values)?;
    }
    Ok(())
}

/// CSV maskiert Texte, die wie eine Formel beginnen (OUT-016); XLSX kennt eigene Textzellen.
fn guarded(text: &str, csv: bool) -> String {
    if csv && text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    }
}

fn cell(value: &Value, csv: bool) -> (ColumnKind, Cell) {
    match value {
        Value::Null => (ColumnKind::Text, Cell::Null),
        Value::Number(n) => match n.as_i64() {
            Some(n) => (ColumnKind::Int, Cell::Int(n)),
            None => (
                ColumnKind::Float { decimals: 9 },
                Cell::Float(n.as_f64().unwrap_or_default()),
            ),
        },
        Value::String(text) => (ColumnKind::Text, Cell::Text(guarded(text, csv))),
        other => (
            ColumnKind::Text,
            Cell::Text(guarded(&other.to_string(), csv)),
        ),
    }
}
