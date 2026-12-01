//! Ansicht „KI-Protokoll“ in der Service-Schicht (M4-U02): 08 AI-014 („Eingaben/Konfiguration“, Nachtrag 28.11.2026) und
//! die Cache-Oberfläche aus 08 AI-015 (Nachtrag 28.11.2026).
//!
//! Commands (Katalog `ai_catalog`, Besitzer M4-U02):
//! - `ai.costLog` (JSON [`CostLogArgs`] → JSON [`CostLogView`]): Zeilen des Protokolls `ai_requests` mit den Spalten aus
//!   `os_store::ai::requests::COLUMNS` (Zellen wie im Export `AI:Request Log`, `Flags` über `logged_flags_cell`), Filter
//!   nach Aufgabe, Modell, Status und Zeitraum, Summenzeile je Aufgabe und Modell und die Summe aller gefilterten Zeilen –
//!   gerechnet im Kern aus den protokollierten Beträgen (nicht neu aus Preisen), dazu die Cache-Statistik (Treffer,
//!   Einträge, Größe). Liest nur.
//! - `ai.cacheImport` (`{path}` → `{read, imported, keptExisting}`): „KI-Cache aus anderer Crawl-Datei übernehmen…“; die
//!   Quelle wird nur gelesen (`os_store::ai::cache::import_checked`), fremde Dateien und Dateien einer neueren
//!   Schemaversion werden abgewiesen.
//! - `ai.cacheClear` (`{definitionId}` → `{removed}`): „Cache für Aufgabe/Frage leeren“ (alle Versionen der ID).
//!
//! Alle drei antworten ohne Schalter „KI (Vorschau)“ mit `err-ai-preview-off` wie die übrigen KI-Commands. Übernehmen und
//! Leeren schreiben in die Crawl-Datei; bei einem unterbrochenen Crawl (`err-ai-run-interrupted`) und bei einem fremden
//! Writer (`busy`, `err-ai-run-foreign`, 08 AI-020 „Crawl in einem fremden Writer-Prozess“) sind sie gesperrt, die Datei
//! bleibt unverändert.
use std::path::PathBuf;

use futures_util::future::BoxFuture;
use os_ai::run::JobError;
use os_model::Value as Cell;
use os_store::ai::requests::{self, RequestFilter, RequestTotals};
use serde_json::Value;

use crate::dto::ai_log::{
    CacheClearArgs, CacheClearResult, CacheDefinition, CacheImportArgs, CacheImportResult,
    CacheStats, CostLogArgs, CostLogOptions, CostLogTotals, CostLogView,
};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, Handler};
use crate::runtime::error::{parse_args, to_json};
use crate::runtime::sessions::SessionInfo;
use crate::{App, CallCtx};

/// Höchstzahl der Zeilen, die `ai.costLog` liefert (die Summen gelten immer für alle gefilterten Zeilen).
pub const ROW_LIMIT: usize = 5_000;

/// Handler der Commands dieses Moduls (Eintrag im Katalog `ai_catalog`).
pub fn handler(name: &str) -> Option<Handler> {
    match name {
        "ai.costLog" => Some(cost_log),
        "ai.cacheImport" => Some(cache_import),
        "ai.cacheClear" => Some(cache_clear),
        _ => None,
    }
}

fn preview_required(app: &App) -> Result<(), CmdError> {
    if super::ai_preview::switch(app).is_on() {
        Ok(())
    } else {
        Err(CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"))
    }
}

fn session(app: &App, ctx: &CallCtx) -> Result<SessionInfo, CmdError> {
    app.sessions()
        .current(&ctx.window)
        .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))
}

/// Ein Tag (`YYYY-MM-DD`) oder ein Zeitpunkt, der mit einem Tag beginnt; leer = kein Filter.
fn bound(v: Option<String>, field: &str) -> Result<Option<String>, CmdError> {
    let Some(v) = v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let b = v.as_bytes();
    let day = b.len() >= 10
        && b[..10].iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    if !day || (b.len() > 10 && b[10] != b'T') {
        return Err(CmdError::invalid_input("err-ai-log-date", field).with_arg("value", v));
    }
    Ok(Some(v))
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty())
}

/// Filter der Ansicht aus den Argumenten.
pub fn filter_of(args: CostLogArgs) -> Result<RequestFilter, CmdError> {
    Ok(RequestFilter {
        task: non_empty(args.task),
        model: non_empty(args.model),
        status: non_empty(args.status),
        from: bound(args.from, "from")?,
        to: bound(args.to, "to")?,
    })
}

/// Textform einer Zelle wie in der Exportdatei `ai_request_log.csv` (Beträge mit sechs Nachkommastellen).
fn cell_text(v: &Cell) -> String {
    match v {
        Cell::Null => String::new(),
        Cell::Bool(b) => b.to_string(),
        Cell::Int(i) => i.to_string(),
        Cell::Float(f) => format!("{f:.6}"),
        Cell::Text(s) => s.clone(),
    }
}

fn totals_dto(t: &RequestTotals) -> CostLogTotals {
    CostLogTotals {
        task: t.task.clone(),
        model: t.model.clone(),
        requests: t.requests,
        input_tokens: t.input_tokens,
        cached_input_tokens: t.cached_input_tokens,
        cache_write_tokens: t.cache_write_tokens,
        output_tokens: t.output_tokens,
        reasoning_tokens: t.reasoning_tokens,
        images: t.images,
        token_cost_micro_usd: t.token_cost.0,
        fixed_fees_micro_usd: t.fixed_fees.0,
        regional_uplift_micro_usd: t.regional_uplift.0,
        cost_micro_usd: t.cost.0,
        computed_cost_micro_usd: t.computed_cost.0,
    }
}

/// Summe aller Summenzeilen (Aufgabe und Modell leer).
pub fn grand_total(groups: &[CostLogTotals]) -> CostLogTotals {
    groups
        .iter()
        .fold(CostLogTotals::default(), |mut a, g| {
            a.requests += g.requests;
            a.input_tokens += g.input_tokens;
            a.cached_input_tokens += g.cached_input_tokens;
            a.cache_write_tokens += g.cache_write_tokens;
            a.output_tokens += g.output_tokens;
            a.reasoning_tokens += g.reasoning_tokens;
            a.images += g.images;
            a.token_cost_micro_usd += g.token_cost_micro_usd;
            a.fixed_fees_micro_usd += g.fixed_fees_micro_usd;
            a.regional_uplift_micro_usd += g.regional_uplift_micro_usd;
            a.cost_micro_usd += g.cost_micro_usd;
            a.computed_cost_micro_usd += g.computed_cost_micro_usd;
            a
        })
}

/// Liest die Ansicht aus einer Verbindung (auch für Tests ohne App).
pub fn read_view(
    conn: &os_store::ai::cache::Connection,
    filter: &RequestFilter,
) -> Result<CostLogView, os_store::StoreError> {
    let rows = requests::list_view(conn, filter, ROW_LIMIT)?;
    let totals: Vec<CostLogTotals> = requests::totals_view(conn, filter)?
        .iter()
        .map(totals_dto)
        .collect();
    let values = requests::filter_values(conn)?;
    let stats = os_store::ai::cache::stats(conn)?;
    Ok(CostLogView {
        columns: requests::COLUMNS.iter().map(|c| c.to_string()).collect(),
        rows: rows
            .iter()
            .map(|r| {
                os_export::catalog::bulk_ai_request_log::cells(r)
                    .iter()
                    .map(cell_text)
                    .collect()
            })
            .collect(),
        row_count: requests::count_view(conn, filter)?,
        row_limit: ROW_LIMIT as u64,
        total: grand_total(&totals),
        totals,
        options: CostLogOptions {
            tasks: values.tasks,
            models: values.models,
            statuses: values.statuses,
            first: values.first,
            last: values.last,
        },
        cache: CacheStats {
            hits: requests::cache_hits(conn)?,
            entries: stats.entries,
            refusals: stats.refusals,
            size_bytes: stats.size_bytes,
            definitions: os_store::ai::cache::definitions(conn)?
                .into_iter()
                .map(|(id, entries)| CacheDefinition { id, entries })
                .collect(),
        },
        writable: false,
    })
}

fn cost_log<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: CostLogArgs = if args.is_null() {
            CostLogArgs::default()
        } else {
            parse_args(args)?
        };
        let filter = filter_of(args)?;
        let s = session(app, &ctx)?;
        let mut view = app
            .read_pool()
            .run(s.key.clone(), move |file, _| read_view(file.conn(), &filter))
            .await?;
        view.writable = s.writable;
        to_json(&view)
    })
}

/// Sperre der schreibenden Cache-Aktionen (08 AI-020): unterbrochener Crawl → Meldung, fremder Writer → `busy`; danach
/// nur schreibbar geöffnete Dateien. Liest nur; die Datei bleibt unverändert.
async fn write_allowed(app: &App, s: &SessionInfo) -> Result<(), CmdError> {
    let clock = app.config().clock.clone();
    let (state, occupancy) = app
        .read_pool()
        .run(s.key.clone(), move |file, _| {
            Ok((file.effective_state(&*clock)?, file.occupancy(&*clock)?))
        })
        .await?;
    if state == os_model::CrawlState::Incomplete {
        return Err(super::ai_run::job_error(JobError::Interrupted));
    }
    if occupancy.foreign_led(std::process::id()) {
        return Err(super::ai_run::job_error(JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        }));
    }
    if !s.writable {
        return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
    }
    Ok(())
}

fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn cache_import<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: CacheImportArgs = parse_args(args)?;
        if args.path.trim().is_empty() {
            return Err(CmdError::invalid_input("err-ai-cache-path", "path"));
        }
        let source = PathBuf::from(args.path);
        let s = session(app, &ctx)?;
        write_allowed(app, &s).await?;
        if same_file(&source, &s.path) {
            return Err(CmdError::invalid_input("err-ai-cache-same-file", "path"));
        }
        let report = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                os_store::ai::cache::import_checked(conn, &source)
            })
            .await?;
        to_json(&CacheImportResult {
            read: report.read,
            imported: report.imported,
            kept_existing: report.kept_existing,
        })
    })
}

fn cache_clear<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: CacheClearArgs = parse_args(args)?;
        if args.definition_id.is_empty() {
            return Err(CmdError::invalid_input(
                "err-ai-cache-definition",
                "definitionId",
            ));
        }
        let s = session(app, &ctx)?;
        write_allowed(app, &s).await?;
        let id = args.definition_id;
        let removed = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                os_store::ai::cache::clear_definition(conn, &id, None)
            })
            .await?;
        to_json(&CacheClearResult { removed })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-014 [M4]
    // Zeitraum: ein Tag oder ein Zeitpunkt; alles andere wird mit Feldangabe abgewiesen.
    #[test]
    fn date_bounds_accept_days_and_timestamps_only() {
        assert_eq!(bound(None, "from").unwrap(), None);
        assert_eq!(bound(Some(" ".into()), "from").unwrap(), None);
        assert_eq!(
            bound(Some("2026-11-24".into()), "from").unwrap().as_deref(),
            Some("2026-11-24")
        );
        assert_eq!(
            bound(Some("2026-11-24T10:00:00Z".into()), "to")
                .unwrap()
                .as_deref(),
            Some("2026-11-24T10:00:00Z")
        );
        for bad in ["24.11.2026", "2026-1-24", "2026-11-24 10:00", "x"] {
            let err = bound(Some(bad.into()), "to").unwrap_err();
            assert_eq!(err.message_key, "err-ai-log-date", "{bad}");
            assert_eq!(err.field.as_deref(), Some("to"));
        }
    }

    // spec: AI-014 [M4]
    #[test]
    fn cells_are_written_like_the_export_file() {
        assert_eq!(cell_text(&Cell::Null), "");
        assert_eq!(cell_text(&Cell::Float(0.006)), "0.006000");
        assert_eq!(cell_text(&Cell::Int(3000)), "3000");
        assert_eq!(cell_text(&Cell::Bool(true)), "true");
    }
}
