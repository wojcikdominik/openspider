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
use os_export::catalog::bulk_ai_request_log::OLLAMA_CLOUD;
use os_model::Value as Cell;
use os_store::ai::requests::{self, RequestFilter, RequestTotals};
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration as TimeDuration, Month, OffsetDateTime, UtcOffset};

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

/// Welche Grenze des Zeitraums (beide einschließlich).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Lower,
    Upper,
}

/// Ein Tag `YYYY-MM-DD` (UTC; Untergrenze 00:00:00.000, Obergrenze 23:59:59.999) oder ein Zeitpunkt nach ISO 8601 /
/// RFC 3339 mit `Z` oder Offset (06 „Datum/Zeit ISO 8601 mit Zeitzonenoffset“), auf UTC umgerechnet. Die gespeicherten
/// Zeitstempel haben Millisekunden; feinere Bruchteile einer Grenze werden so auf Millisekunden gebracht, dass die Grenze
/// nichts einschließt, was außerhalb liegt (Untergrenze aufrunden, Obergrenze abrunden). `None` = nicht lesbar.
fn instant(v: &str, edge: Edge) -> Option<OffsetDateTime> {
    if v.len() == 10 {
        let b = v.as_bytes();
        if b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let num = |r: std::ops::Range<usize>| v.get(r)?.parse::<u32>().ok();
        let digits = v
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        if !digits {
            return None;
        }
        let year = i32::try_from(num(0..4)?).ok()?;
        let month = Month::try_from(u8::try_from(num(5..7)?).ok()?).ok()?;
        let day = Date::from_calendar_date(year, month, u8::try_from(num(8..10)?).ok()?).ok()?;
        let at = match edge {
            Edge::Lower => day.with_hms_milli(0, 0, 0, 0),
            Edge::Upper => day.with_hms_milli(23, 59, 59, 999),
        };
        return Some(at.ok()?.assume_utc());
    }
    let t = OffsetDateTime::parse(v, &Rfc3339)
        .ok()?
        .to_offset(UtcOffset::UTC);
    let rem = i64::from(t.nanosecond() % 1_000_000);
    Some(match edge {
        Edge::Lower if rem > 0 => t + TimeDuration::nanoseconds(1_000_000 - rem),
        Edge::Upper => t - TimeDuration::nanoseconds(rem),
        Edge::Lower => t,
    })
}

/// Gemeinsame Form der Grenzen für den Store: UTC mit Millisekunden (`…T09:30:00.250Z`), wie die gespeicherten Zeitstempel.
fn canonical(t: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    )
}

/// Grenze aus der Eingabe; leer = kein Filter, nicht lesbar = Feldfehler `err-ai-log-date` (nie still ignoriert).
fn bound(v: Option<String>, field: &str, edge: Edge) -> Result<Option<OffsetDateTime>, CmdError> {
    let Some(v) = v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    instant(&v, edge)
        .map(Some)
        .ok_or_else(|| CmdError::invalid_input("err-ai-log-date", field).with_arg("value", v))
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty())
}

/// Filter der Ansicht aus den Argumenten.
/// Der Zeitraum vergleicht Zeitpunkte (U02-N1); `from` nach `to` ist ein Feldfehler an `to` (`err-ai-log-range`).
pub fn filter_of(args: CostLogArgs) -> Result<RequestFilter, CmdError> {
    let from = bound(args.from, "from", Edge::Lower)?;
    let to = bound(args.to, "to", Edge::Upper)?;
    if let (Some(f), Some(t)) = (from, to) {
        if f > t {
            return Err(CmdError::invalid_input("err-ai-log-range", "to")
                .with_arg("from", canonical(f))
                .with_arg("to", canonical(t)));
        }
    }
    Ok(RequestFilter {
        task: non_empty(args.task),
        model: non_empty(args.model),
        status: non_empty(args.status),
        from: from.map(canonical),
        to: to.map(canonical),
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
        provider: match t.provider.as_str() {
            "ollama" if t.price_unknown > 0 => OLLAMA_CLOUD.into(),
            provider => provider.into(),
        },
        price_unknown: t.price_unknown,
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
    groups.iter().fold(CostLogTotals::default(), |mut a, g| {
        a.requests += g.requests;
        a.price_unknown += g.price_unknown;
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
            .run(s.key.clone(), move |file, _| {
                read_view(file.conn(), &filter)
            })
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
                let mut report = os_store::ai::cache::import_checked(conn, &source)?;
                // Vektoren stehen nicht in `ai_cache`, sondern in ihrer eigenen Tabelle (04 INTEG-180).
                let vectors = os_store::ai::embeddings::import_from(conn, &source)?;
                report.read += vectors;
                report.imported += vectors;
                Ok(report)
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

    fn b(v: &str, edge: Edge) -> Option<String> {
        instant(v, edge).map(canonical)
    }

    // spec: AI-014 [M4]
    // Zeitraum (U02-N1): Tag (UTC, ganzer Tag) oder Zeitpunkt mit `Z`/Offset, auf UTC und Millisekunden gebracht;
    // alles andere wird mit Feldangabe abgewiesen.
    #[test]
    fn date_bounds_are_instants_with_offset_or_whole_utc_days() {
        assert_eq!(bound(None, "from", Edge::Lower).unwrap(), None);
        assert_eq!(bound(Some(" ".into()), "from", Edge::Lower).unwrap(), None);
        assert_eq!(
            b("2026-11-24", Edge::Lower).as_deref(),
            Some("2026-11-24T00:00:00.000Z")
        );
        assert_eq!(
            b("2026-11-24", Edge::Upper).as_deref(),
            Some("2026-11-24T23:59:59.999Z")
        );
        assert_eq!(
            b("2026-11-25T10:30:00+01:00", Edge::Lower).as_deref(),
            Some("2026-11-25T09:30:00.000Z")
        );
        assert_eq!(
            b("2026-11-25T00:00:00-05:00", Edge::Upper).as_deref(),
            Some("2026-11-25T05:00:00.000Z")
        );
        // Bruchteile unter einer Millisekunde: Untergrenze auf-, Obergrenze abgerundet.
        assert_eq!(
            b("2026-11-25T09:30:00.2504Z", Edge::Lower).as_deref(),
            Some("2026-11-25T09:30:00.251Z")
        );
        assert_eq!(
            b("2026-11-25T09:30:00.2504Z", Edge::Upper).as_deref(),
            Some("2026-11-25T09:30:00.250Z")
        );
        for bad in [
            "24.11.2026",
            "2026-1-24",
            "2026-11-24 10:00",
            "2026-11-25T10:00:00",
            "2026-11-25T25:00:00Z",
            "2026-02-30",
            "yesterday",
        ] {
            let err = bound(Some(bad.into()), "to", Edge::Upper).unwrap_err();
            assert_eq!(err.message_key, "err-ai-log-date", "{bad}");
            assert_eq!(err.field.as_deref(), Some("to"));
        }
    }

    // spec: AI-014 [M4]
    #[test]
    fn from_after_to_is_a_field_error() {
        let err = filter_of(CostLogArgs {
            from: Some("2026-11-26".into()),
            to: Some("2026-11-25T23:59:59+01:00".into()),
            ..CostLogArgs::default()
        })
        .unwrap_err();
        assert_eq!(err.message_key, "err-ai-log-range");
        assert_eq!(err.field.as_deref(), Some("to"));
        let same = filter_of(CostLogArgs {
            from: Some("2026-11-25T10:00:00+01:00".into()),
            to: Some("2026-11-25T09:00:00Z".into()),
            ..CostLogArgs::default()
        })
        .unwrap();
        assert_eq!(same.from, same.to, "gleicher Zeitpunkt ist zulässig");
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
