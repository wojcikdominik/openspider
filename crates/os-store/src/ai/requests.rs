//! Token- und Kostenprotokoll `ai_requests` (AI-014) und KI-Verbrauch für den `BudgetLedger` (AI-013).
//!
//! Eine Zeile je Anbieter-Request bzw. Cache-Treffer; nur Metadaten, keine Seiteninhalte und keine Antworttexte.
//! Geldbeträge in Mikro-USD; je Zeile gilt `Cost = Token Cost + Fixed Fees + Regional Uplift`.
use crate::StoreError;
use os_model::budget::{BudgetError, MicroUsd, SpendSource, AREA_AI};
use rusqlite::{params, Connection, Row};
use std::collections::BTreeMap;

pub const TABLE: &str = "ai_requests";

/// Höchstlänge der Spalte `Refusal Reason` in Zeichen (AI-014).
pub const REFUSAL_REASON_MAX_CHARS: usize = 500;

/// Kanonische Spaltennamen der Ansicht „KI-Protokoll“ und des Exports „AI Request Log“ in der Reihenfolge von AI-014,
/// mit den Spalten des Nachtrags 24.11.2026 (Q00): `Reasoning Level` nach `Endpoint`, `Reasoning Tokens` nach
/// `Output Tokens`, `Computed Cost (USD)` nach `Cost (USD)`; `Refusal Reason` (aus den Kriterien) nach `Error Code`;
/// als letzte Spalte nach `Retries` `Flags` (Nachtrag 26.11.2026). Die interne Spalte `estimated_output_tokens`
/// gehört nicht dazu.
pub const COLUMNS: [&str; 31] = [
    "Timestamp",
    "Run",
    "Task",
    "Provider",
    "Model",
    "Endpoint",
    "Reasoning Level",
    "Address",
    "Question/Prompt Version",
    "Input Tokens",
    "Cached Input Tokens",
    "Cache Write Tokens",
    "Output Tokens",
    "Reasoning Tokens",
    "Images",
    "Token Cost (USD)",
    "Fixed Fees (USD)",
    "Regional Uplift (USD)",
    "Cost (USD)",
    "Computed Cost (USD)",
    "Price Source",
    "Batch",
    "Cache Hit",
    "Status",
    "HTTP Status",
    "Error Code",
    "Refusal Reason",
    "Duration ms",
    "Provider Request ID",
    "Retries",
    FLAGS_COLUMN,
];

/// Letzte Spalte des Exports „AI Request Log“ nach `Retries` (AI-014, Nachtrag 26.11.2026): Namen der gesetzten
/// Kennzeichen, Zellenwert aus [`flags_cell`].
pub const FLAGS_COLUMN: &str = "Flags";

/// Kennzeichen der Spalte `Flags` in der Reihenfolge von AI-014 (Nachträge 26.11.2026; `normalized` nach AI-033).
pub const FLAGS: [&str; 4] = [
    "over_reservation",
    "confidence_mismatch",
    "cost_mismatch",
    "normalized",
];

/// Kennzeichen eines Requests ohne bekannten Preis (eigene Endpunkte; AI-013, Nachtrag 22.12.2026), nach [`FLAGS`] an
/// letzter Stelle.
pub const PRICE_UNKNOWN_FLAG: &str = "price_unknown";

fn flags_of(set: [bool; 4], price_unknown: bool) -> String {
    set.into_iter()
        .zip(FLAGS)
        .chain([(price_unknown, PRICE_UNKNOWN_FLAG)])
        .filter_map(|(set, name)| set.then_some(name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Zellenwert `Flags` einer Protokollzeile: die Namen der gesetzten Kennzeichen in der Reihenfolge [`FLAGS`], durch
/// `, ` getrennt; leer, wenn keines gesetzt ist. Ohne `normalized` (das steht nur in der gelesenen Zeile, siehe
/// [`logged_flags_cell`]).
pub fn flags_cell(record: &RequestRecord, details: &RequestDetails) -> String {
    flags_of(
        [
            record.over_reservation,
            record.confidence_mismatch,
            details.cost_mismatch,
            false,
        ],
        record.price_source == PriceSource::Unpriced,
    )
}

/// Zellenwert `Flags` einer gelesenen Protokollzeile mit allen Kennzeichen aus [`FLAGS`], `normalized` an letzter Stelle
/// (AI-014, Nachtrag 26.11.2026).
pub fn logged_flags_cell(row: &LoggedRequest) -> String {
    flags_of(
        [
            row.record.over_reservation,
            row.record.confidence_mismatch,
            row.details.cost_mismatch,
            row.normalized,
        ],
        row.record.price_source == PriceSource::Unpriced,
    )
}

/// Vermerkt an der zuletzt geschriebenen Protokollzeile `normalized = 1` (AI-033: Wahrscheinlichkeiten einer
/// Decisions-Antwort normiert). Für den Aufruf in derselben Transaktion unmittelbar nach dem Schreiben der Zeile.
pub fn mark_last_normalized(conn: &Connection) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE ai_requests SET normalized = 1 WHERE id = (SELECT max(id) FROM ai_requests)",
        [],
    )?;
    Ok(())
}

/// Werte der Spalte `Reasoning Level` (AI-011, Nachtrag 24.11.2026, Q00); dieselben Namen erzwingt die Tabelle per CHECK.
pub const REASONING_LEVELS: [&str; 8] = [
    "model-default",
    "off",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
];

/// Herkunft des Preises einer Zeile (`Price Source`, AI-014).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PriceSource {
    Api,
    Table,
    User,
    /// Anbieter lieferte keine `usage`; Kosten aus der lokalen Schätzung (AI-012, AI-004).
    Estimate,
    /// Ist-Kosten vom Anbieter je Antwort gemeldet (OpenRouter `usage.cost`; AI-005, AI-014, Nachtrag 24.11.2026).
    Reported,
    /// „Ohne Preis ausführen“ (eigene Endpunkte, AI-010 (c), AI-013): Spalte `Price Source` = `user`, Kosten 0 und
    /// Kennzeichen `price_unknown = 1`.
    Unpriced,
}
impl PriceSource {
    pub fn as_str(self) -> &'static str {
        match self {
            PriceSource::Api => "api",
            PriceSource::Table => "table",
            PriceSource::User | PriceSource::Unpriced => "user",
            PriceSource::Estimate => "estimate",
            PriceSource::Reported => "reported",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "api" => PriceSource::Api,
            "table" => PriceSource::Table,
            "user" => PriceSource::User,
            "estimate" => PriceSource::Estimate,
            "reported" => PriceSource::Reported,
            _ => return None,
        })
    }
}

/// Eine Protokollzeile. `status` ist der kanonische Statustext aus AI-020 (`AiStatus::to_string()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRecord {
    pub run_id: i64,
    /// ISO-8601-Zeitstempel (UTC).
    pub timestamp: String,
    pub task: String,
    pub provider: String,
    pub model: String,
    pub endpoint: String,
    /// URL-unabhängige Aufgaben: `None` (Spalte `Address` leer).
    pub url_id: Option<i64>,
    /// `Question/Prompt Version`.
    pub definition_version: Option<String>,
    pub reservation: MicroUsd,
    pub redactions: u32,
    /// `None` = Anbieter hat keinen Wert geliefert (nicht 0).
    pub input_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub images: u32,
    pub token_cost: MicroUsd,
    pub fixed_fees: MicroUsd,
    pub regional_uplift: MicroUsd,
    pub cost: MicroUsd,
    pub price_source: PriceSource,
    pub batch_id: Option<i64>,
    pub cache_hit: bool,
    pub status: String,
    pub http_status: Option<u16>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    /// Wird beim Schreiben auf 500 Zeichen gekürzt.
    pub refusal_reason: Option<String>,
    pub duration_ms: u64,
    pub provider_request_id: Option<String>,
    pub retries: u32,
    pub over_reservation: bool,
    pub confidence_mismatch: bool,
    /// Geschätzte Eingabe-Tokens vor dem Korrekturfaktor (AI-012, Kalibrierung); `None` z. B. bei Cache-Treffern.
    pub estimated_input_tokens: Option<u64>,
}

/// Spalten des Nachtrags 24.11.2026, Q00 (AI-014) zu einer [`RequestRecord`]. Getrennt gehalten, damit bestehende
/// Aufrufer von [`insert`] unverändert bleiben; [`RequestDetails::default`] ergibt leere Stufe und Reasoning-Tokens,
/// `Computed Cost` = `Cost` und `cost_mismatch = false`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestDetails {
    /// `Reasoning Level`: effektiv gesendete Stufe (Werte aus [`REASONING_LEVELS`]); `None` bei Decisions, Embeddings
    /// und Cache-Treffern.
    pub reasoning_level: Option<String>,
    /// `Reasoning Tokens` (Teilmenge von `Output Tokens`); `None`, wenn der Anbieter nichts meldet.
    pub reasoning_tokens: Option<u64>,
    /// `Computed Cost (USD)`: lokal aus Preisen berechneter Betrag; `None` = gleich `Cost (USD)`. Ein abweichender
    /// Wert ist nur bei `Price Source = reported` zulässig.
    pub computed_cost: Option<MicroUsd>,
    /// `cost_mismatch` (AI-005): gemeldete und berechnete Kosten weichen um mehr als 1 % und 1 µUSD ab; nur bei
    /// `Price Source = reported`.
    pub cost_mismatch: bool,
    /// Ausgabeschätzung A + E ohne Korrekturfaktor (AI-012, Nachtrag 26.11.2026), intern für die Kalibrierung; keine
    /// Spalte des Exports. `None` z. B. bei Decisions, Cache-Treffern und Zeilen ohne Schätzung.
    pub estimated_output_tokens: Option<u64>,
}

impl RequestDetails {
    /// `Computed Cost` der Zeile (`None` → `Cost`).
    pub fn computed_cost_of(&self, record: &RequestRecord) -> MicroUsd {
        self.computed_cost.unwrap_or(record.cost)
    }
}

/// Gelesene Zeile mit Kennung und Adresse (aus `urls`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedRequest {
    pub id: i64,
    pub address: Option<String>,
    pub record: RequestRecord,
    /// Spalten des Nachtrags Q00; `computed_cost` ist beim Lesen immer gesetzt.
    pub details: RequestDetails,
    /// Spalte `normalized` (AI-033, Nachtrag 26.11.2026): Wahrscheinlichkeiten der Decisions-Antwort normiert.
    pub normalized: bool,
    /// Zeile eines Testlaufs des Fragentesters (08 AI-042): Spalte `Run` = `Test`.
    pub test: bool,
}

/// Summenzeile je Aufgabe und Modell (AI-014).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestTotals {
    pub task: String,
    /// Anbieterkennung: Gleiche Modellnamen verschiedener Anbieter stehen in getrennten Zeilen (INTEG-161).
    pub provider: String,
    pub model: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    /// Summe `Reasoning Tokens` (Teilmenge von `output_tokens`, nicht zusätzlich berechnet; AI-014 Nachtrag).
    pub reasoning_tokens: u64,
    pub images: u64,
    pub token_cost: MicroUsd,
    pub fixed_fees: MicroUsd,
    pub regional_uplift: MicroUsd,
    pub cost: MicroUsd,
    /// Summe `Computed Cost (USD)`.
    pub computed_cost: MicroUsd,
    /// Zeilen ohne bekannten Preis; ab 1 trägt die Summe den Zusatz „+ unbekannt“ (AI-013, Nachtrag 22.12.2026).
    pub price_unknown: u64,
}

/// Filter der Ansicht „KI-Protokoll“ (Aufgabe, Modell, Status, Zeitraum `[from, to]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestFilter {
    pub task: Option<String>,
    pub model: Option<String>,
    pub status: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

fn i64_of(v: u64, what: &str) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::InvalidInput(format!("{what} {v} too large")))
}
fn opt_i64(v: Option<u64>, what: &str) -> Result<Option<i64>, StoreError> {
    v.map(|v| i64_of(v, what)).transpose()
}

fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Schreibt eine Zeile und gibt ihre Kennung zurück. Verweigert Zeilen, deren `cost` nicht der Summe der drei
/// Bestandteile entspricht. Spalten des Nachtrags Q00 mit [`RequestDetails::default`].
pub fn insert(conn: &Connection, r: &RequestRecord) -> Result<i64, StoreError> {
    insert_with_details(conn, r, &RequestDetails::default())
}

/// Schreibt eine Zeile mit den Spalten des Nachtrags 24.11.2026, Q00 (AI-014). Verweigert zusätzlich ein
/// abweichendes `Computed Cost` oder `cost_mismatch` ohne `Price Source = reported` und eine unbekannte Stufe.
pub fn insert_with_details(
    conn: &Connection,
    r: &RequestRecord,
    d: &RequestDetails,
) -> Result<i64, StoreError> {
    let computed = d.computed_cost_of(r);
    if r.price_source != PriceSource::Reported && (computed != r.cost || d.cost_mismatch) {
        return Err(StoreError::InvalidInput(format!(
            "computed cost {} / cost_mismatch {} only differ from cost {} with price source reported",
            computed.0, d.cost_mismatch, r.cost.0
        )));
    }
    if let Some(level) = &d.reasoning_level {
        if !REASONING_LEVELS.contains(&level.as_str()) {
            return Err(StoreError::InvalidInput(format!(
                "unknown reasoning level {level:?}"
            )));
        }
    }
    let sum = r
        .token_cost
        .checked_add(r.fixed_fees)
        .and_then(|s| s.checked_add(r.regional_uplift));
    if sum != Some(r.cost) {
        return Err(StoreError::InvalidInput(format!(
            "cost {} != token cost {} + fixed fees {} + regional uplift {}",
            r.cost.0, r.token_cost.0, r.fixed_fees.0, r.regional_uplift.0
        )));
    }
    let refusal = r
        .refusal_reason
        .as_deref()
        .map(|s| truncate_chars(s, REFUSAL_REASON_MAX_CHARS));
    conn.execute(
        "INSERT INTO ai_requests(run_id, timestamp, task, provider, model, endpoint, url_id, definition_version,
           reservation_microusd, redactions, input_tokens, output_tokens, cached_input_tokens, cache_write_tokens,
           images, token_cost_microusd, fixed_fees_microusd, regional_uplift_microusd, cost_microusd, price_source,
           batch_id, cache_hit, status, http_status, error_code, error_message, refusal_reason, duration_ms,
           provider_request_id, retries, over_reservation, confidence_mismatch, estimated_input_tokens,
           reasoning_level, reasoning_tokens, computed_cost_microusd, cost_mismatch,
           estimated_output_tokens, price_unknown)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22,
           ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38, ?39)",
        params![
            r.run_id,
            r.timestamp,
            r.task,
            r.provider,
            r.model,
            r.endpoint,
            r.url_id,
            r.definition_version,
            i64_of(r.reservation.0, "reservation")?,
            r.redactions,
            opt_i64(r.input_tokens, "input_tokens")?,
            opt_i64(r.output_tokens, "output_tokens")?,
            opt_i64(r.cached_input_tokens, "cached_input_tokens")?,
            opt_i64(r.cache_write_tokens, "cache_write_tokens")?,
            r.images,
            i64_of(r.token_cost.0, "token_cost")?,
            i64_of(r.fixed_fees.0, "fixed_fees")?,
            i64_of(r.regional_uplift.0, "regional_uplift")?,
            i64_of(r.cost.0, "cost")?,
            r.price_source.as_str(),
            r.batch_id,
            r.cache_hit,
            r.status,
            r.http_status,
            r.error_code,
            r.error_message,
            refusal,
            i64_of(r.duration_ms, "duration_ms")?,
            r.provider_request_id,
            r.retries,
            r.over_reservation,
            r.confidence_mismatch,
            opt_i64(r.estimated_input_tokens, "estimated_input_tokens")?,
            d.reasoning_level,
            opt_i64(d.reasoning_tokens, "reasoning_tokens")?,
            i64_of(computed.0, "computed_cost")?,
            d.cost_mismatch,
            opt_i64(d.estimated_output_tokens, "estimated_output_tokens")?,
            r.price_source == PriceSource::Unpriced,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

fn micro(row: &Row<'_>, idx: &str) -> rusqlite::Result<MicroUsd> {
    let v: i64 = row.get(idx)?;
    Ok(MicroUsd(u64::try_from(v).unwrap_or(0)))
}
fn opt_u64(row: &Row<'_>, idx: &str) -> rusqlite::Result<Option<u64>> {
    Ok(row
        .get::<_, Option<i64>>(idx)?
        .map(|v| u64::try_from(v).unwrap_or(0)))
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<LoggedRequest> {
    let price: String = row.get("price_source")?;
    let cost = micro(row, "cost_microusd")?;
    let computed = opt_u64(row, "computed_cost_microusd")?.map_or(cost, MicroUsd);
    Ok(LoggedRequest {
        id: row.get("id")?,
        address: row.get("address")?,
        record: RequestRecord {
            run_id: row.get("run_id")?,
            timestamp: row.get("timestamp")?,
            task: row.get("task")?,
            provider: row.get("provider")?,
            model: row.get("model")?,
            endpoint: row.get("endpoint")?,
            url_id: row.get("url_id")?,
            definition_version: row.get("definition_version")?,
            reservation: micro(row, "reservation_microusd")?,
            redactions: row.get("redactions")?,
            input_tokens: opt_u64(row, "input_tokens")?,
            cached_input_tokens: opt_u64(row, "cached_input_tokens")?,
            cache_write_tokens: opt_u64(row, "cache_write_tokens")?,
            output_tokens: opt_u64(row, "output_tokens")?,
            images: row.get("images")?,
            token_cost: micro(row, "token_cost_microusd")?,
            fixed_fees: micro(row, "fixed_fees_microusd")?,
            regional_uplift: micro(row, "regional_uplift_microusd")?,
            cost: micro(row, "cost_microusd")?,
            // Die Tabelle erzwingt die fünf Werte per CHECK.
            price_source: match PriceSource::parse(&price) {
                _ if row.get("price_unknown")? => PriceSource::Unpriced,
                Some(source) => source,
                None => PriceSource::Table,
            },
            batch_id: row.get("batch_id")?,
            cache_hit: row.get("cache_hit")?,
            status: row.get("status")?,
            http_status: row.get("http_status")?,
            error_code: row.get("error_code")?,
            error_message: row.get("error_message")?,
            refusal_reason: row.get("refusal_reason")?,
            duration_ms: opt_u64(row, "duration_ms")?.unwrap_or(0),
            provider_request_id: row.get("provider_request_id")?,
            retries: row.get("retries")?,
            over_reservation: row.get("over_reservation")?,
            confidence_mismatch: row.get("confidence_mismatch")?,
            estimated_input_tokens: opt_u64(row, "estimated_input_tokens")?,
        },
        details: RequestDetails {
            reasoning_level: row.get("reasoning_level")?,
            reasoning_tokens: opt_u64(row, "reasoning_tokens")?,
            computed_cost: Some(computed),
            cost_mismatch: row.get("cost_mismatch")?,
            estimated_output_tokens: opt_u64(row, "estimated_output_tokens")?,
        },
        normalized: row.get("normalized")?,
        test: row.get("test_run")?,
    })
}

/// Zeilen der Ansicht „KI-Protokoll“ in Schreibreihenfolge, gefiltert.
pub fn list(conn: &Connection, filter: &RequestFilter) -> Result<Vec<LoggedRequest>, StoreError> {
    let mut st = conn.prepare(
        "SELECT r.*, u.address AS address, EXISTS(SELECT 1 FROM ai_runs t WHERE t.id = r.run_id
                AND json_extract(t.config_json, '$.test') = 1) AS test_run
         FROM ai_requests r LEFT JOIN urls u ON u.id = r.url_id
         WHERE (?1 IS NULL OR r.task = ?1) AND (?2 IS NULL OR r.model = ?2) AND (?3 IS NULL OR r.status = ?3)
           AND (?4 IS NULL OR r.timestamp >= ?4) AND (?5 IS NULL OR r.timestamp <= ?5)
         ORDER BY r.id",
    )?;
    let rows = st.query_map(
        params![
            filter.task,
            filter.model,
            filter.status,
            filter.from,
            filter.to
        ],
        read_row,
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Summenzeilen je Aufgabe, Modell und Anbieter (sortiert). Leere Tokenfelder zählen als 0.
pub fn totals_by_task_and_model(conn: &Connection) -> Result<Vec<RequestTotals>, StoreError> {
    let mut st = conn.prepare(
        "SELECT task, model, count(*), coalesce(sum(input_tokens),0), coalesce(sum(cached_input_tokens),0),
                coalesce(sum(cache_write_tokens),0), coalesce(sum(output_tokens),0), coalesce(sum(images),0),
                coalesce(sum(token_cost_microusd),0), coalesce(sum(fixed_fees_microusd),0),
                coalesce(sum(regional_uplift_microusd),0), coalesce(sum(cost_microusd),0),
                coalesce(sum(reasoning_tokens),0), coalesce(sum(coalesce(computed_cost_microusd, cost_microusd)),0),
                provider, coalesce(sum(price_unknown),0)
         FROM ai_requests GROUP BY task, model, provider ORDER BY task, model, provider",
    )?;
    let u = |v: i64| u64::try_from(v).unwrap_or(0);
    let rows = st.query_map([], |r| {
        Ok(RequestTotals {
            task: r.get(0)?,
            model: r.get(1)?,
            requests: u(r.get(2)?),
            input_tokens: u(r.get(3)?),
            cached_input_tokens: u(r.get(4)?),
            cache_write_tokens: u(r.get(5)?),
            output_tokens: u(r.get(6)?),
            images: u(r.get(7)?),
            token_cost: MicroUsd(u(r.get(8)?)),
            fixed_fees: MicroUsd(u(r.get(9)?)),
            regional_uplift: MicroUsd(u(r.get(10)?)),
            cost: MicroUsd(u(r.get(11)?)),
            reasoning_tokens: u(r.get(12)?),
            computed_cost: MicroUsd(u(r.get(13)?)),
            provider: r.get(14)?,
            price_unknown: u(r.get(15)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// KI-Verbrauch je Aufgabe (Summe `Cost (USD)`), Grundlage des Bereichs `ai` im `BudgetLedger`. Ohne die Testläufe des
/// Fragentesters: Sie zählen in das eigene Testbudget (08 AI-042).
pub fn spent_by_task(conn: &Connection) -> Result<BTreeMap<String, MicroUsd>, StoreError> {
    let mut st = conn.prepare(&format!(
        "SELECT task, sum(cost_microusd) FROM ai_requests WHERE {} GROUP BY task",
        super::runs::NOT_A_TEST
    ))?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            MicroUsd(u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0)),
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Enthält die Datei Requests ohne bekannten Preis (Zusatz „+ unbekannt“, AI-013)?
pub fn has_unknown_price(conn: &Connection) -> Result<bool, StoreError> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ai_requests WHERE price_unknown = 1)",
        [],
        |r| r.get(0),
    )?)
}

/// Gesendete Requests ohne Preis eines KI-Laufs an einen Anbieter, Wiederholungen eingeschlossen (Obergrenze je Lauf,
/// AI-013; gilt nach dem Fortsetzen derselben Laufzeile weiter).
pub fn unpriced_requests(
    conn: &Connection,
    run_id: i64,
    provider: &str,
) -> Result<u32, StoreError> {
    let n: i64 = conn.query_row(
        "SELECT coalesce(sum(1 + retries), 0) FROM ai_requests
         WHERE run_id = ?1 AND provider = ?2 AND price_unknown = 1",
        params![run_id, provider],
        |r| r.get(0),
    )?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// Gesamter KI-Verbrauch (Summe `Cost (USD)`).
pub fn total_cost(conn: &Connection) -> Result<MicroUsd, StoreError> {
    let v: i64 = conn.query_row(
        "SELECT coalesce(sum(cost_microusd), 0) FROM ai_requests",
        [],
        |r| r.get(0),
    )?;
    Ok(MicroUsd(u64::try_from(v).unwrap_or(0)))
}

/// Paare (geschätzte, tatsächliche Eingabe-Tokens) der letzten `limit` protokollierten Requests eines Modells,
/// älteste zuerst – Grundlage des Korrekturfaktors (AI-012). Es zählen nur Zeilen mit Schätzung > 0 und gemeldeten
/// Eingabe-Tokens (keine Cache-Treffer, keine Zeilen ohne `usage`); Gebühren spielen keine Rolle.
pub fn calibration_samples(
    conn: &Connection,
    provider: &str,
    model: &str,
    limit: usize,
) -> Result<Vec<(u64, u64)>, StoreError> {
    let mut st = conn.prepare(
        "SELECT estimated_input_tokens, input_tokens FROM ai_requests
         WHERE provider = ?1 AND model = ?2 AND cache_hit = 0
           AND estimated_input_tokens > 0 AND input_tokens IS NOT NULL
         ORDER BY id DESC LIMIT ?3",
    )?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = st.query_map(params![provider, model, limit], |r| {
        Ok((
            u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
            u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        ))
    })?;
    let mut samples: Vec<(u64, u64)> = rows.collect::<Result<_, _>>()?;
    samples.reverse();
    Ok(samples)
}

/// Paare (geschätzte, tatsächliche Ausgabe-Tokens) der letzten `limit` erfolgreichen Requests einer (Anbieter, Modell,
/// Aufgabe, effektive Stufe), älteste zuerst – Grundlage des Ausgabe-Korrekturfaktors je Protokollzeile (AI-012,
/// Nachträge 24.11. und 26.11.2026). Es zählen nur Zeilen mit Status `Success`, gespeicherter Ausgabeschätzung > 0,
/// gemeldeten Ausgabe-Tokens und ohne Cache-Treffer; `reasoning_level = None` sucht Zeilen ohne Stufe.
pub fn output_calibration_samples(
    conn: &Connection,
    provider: &str,
    model: &str,
    task: &str,
    reasoning_level: Option<&str>,
    limit: usize,
) -> Result<Vec<(u64, u64)>, StoreError> {
    let mut st = conn.prepare(
        "SELECT estimated_output_tokens, output_tokens FROM ai_requests
         WHERE provider = ?1 AND model = ?2 AND task = ?3 AND reasoning_level IS ?4 AND cache_hit = 0
           AND status = 'Success' AND output_tokens IS NOT NULL AND estimated_output_tokens > 0
         ORDER BY id DESC LIMIT ?5",
    )?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = st.query_map(
        params![provider, model, task, reasoning_level, limit],
        |r| {
            Ok((
                u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
            ))
        },
    )?;
    let mut samples: Vec<(u64, u64)> = rows.collect::<Result<_, _>>()?;
    samples.reverse();
    Ok(samples)
}

/// Anmeldung des Bereichs `ai` beim `BudgetLedger`: Verbrauch = Summe aus `ai_requests`.
pub struct AiRequestsSpend<'c>(pub &'c Connection);

impl SpendSource for AiRequestsSpend<'_> {
    fn area(&self) -> &str {
        AREA_AI
    }
    fn spent_by_task(&self) -> Result<BTreeMap<String, MicroUsd>, BudgetError> {
        spent_by_task(self.0).map_err(|e| BudgetError::Storage(e.to_string()))
    }
    fn latest_over_reservation(&self) -> Result<Option<u64>, BudgetError> {
        latest_over_reservation(self.0).map_err(|e| BudgetError::Storage(e.to_string()))
    }
}

/// Kennung (`id`) der letzten Zeile mit `over_reservation = 1`; `None`, wenn es keine gibt (AI-013).
pub fn latest_over_reservation(conn: &Connection) -> Result<Option<u64>, StoreError> {
    let v: Option<i64> = conn.query_row(
        &format!(
            "SELECT max(id) FROM ai_requests WHERE over_reservation = 1 AND {}",
            super::runs::NOT_A_TEST
        ),
        [],
        |r| r.get(0),
    )?;
    Ok(v.map(|v| u64::try_from(v).unwrap_or(0)))
}

// ---------------------------------------------------------------------------------------------------------------------
// Ansicht „KI-Protokoll“ (M4-U02, AI-014 „Eingaben/Konfiguration“): additive Lesefunktionen für Filter und Summen.
// Zeilen, Zeilenzahl und Summenzeilen verwenden dieselbe Bedingung ([`VIEW_WHERE`]), damit jeder Filter Zeilen und
// Summenzeile gleich einschränkt.

/// Bedingung der Ansicht: Aufgabe, Modell und Status exakt; Zeitraum `[from, to]` als Vergleich von **Zeitpunkten**
/// (beide Grenzen einschließlich, U02-N1). `from`/`to` sind ISO-8601-Zeitpunkte mit `Z` oder Offset; SQLite rechnet
/// Zeitstempel und Grenzen über `julianday` auf UTC um (intern ganzzahlige Millisekunden, Bruchteile zählen also bis
/// zur Millisekunde, wie die gespeicherte Form `…T09:30:00.250Z`). Die Prüfung und Normalisierung der Eingabe liegt beim
/// Aufrufer (`os-app`, `ai_log::filter_of`); ein nicht lesbarer Wert ergäbe hier `NULL` und damit keine Zeile.
const VIEW_WHERE: &str =
    "(?1 IS NULL OR r.task = ?1) AND (?2 IS NULL OR r.model = ?2) AND (?3 IS NULL OR r.status = ?3)
     AND (?4 IS NULL OR julianday(r.timestamp) >= julianday(?4))
     AND (?5 IS NULL OR julianday(r.timestamp) <= julianday(?5))";

/// Mögliche Werte der Filter der Ansicht (aus den vorhandenen Zeilen, sortiert) und der Zeitraum der Zeilen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterValues {
    pub tasks: Vec<String>,
    pub models: Vec<String>,
    pub statuses: Vec<String>,
    /// Frühester Zeitstempel; `None` ohne Zeilen.
    pub first: Option<String>,
    /// Spätester Zeitstempel; `None` ohne Zeilen.
    pub last: Option<String>,
}

/// Zeilen der Ansicht in Schreibreihenfolge, gefiltert, höchstens `limit` (die ersten).
pub fn list_view(
    conn: &Connection,
    filter: &RequestFilter,
    limit: usize,
) -> Result<Vec<LoggedRequest>, StoreError> {
    let mut st = conn.prepare(&format!(
        "SELECT r.*, u.address AS address, EXISTS(SELECT 1 FROM ai_runs t WHERE t.id = r.run_id
                AND json_extract(t.config_json, '$.test') = 1) AS test_run
         FROM ai_requests r LEFT JOIN urls u ON u.id = r.url_id
         WHERE {VIEW_WHERE} ORDER BY r.id LIMIT ?6"
    ))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = st.query_map(
        params![
            filter.task,
            filter.model,
            filter.status,
            filter.from,
            filter.to,
            limit
        ],
        read_row,
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Anzahl der Zeilen der Ansicht unter `filter`.
pub fn count_view(conn: &Connection, filter: &RequestFilter) -> Result<u64, StoreError> {
    let n: i64 = conn.query_row(
        &format!("SELECT count(*) FROM ai_requests r WHERE {VIEW_WHERE}"),
        params![
            filter.task,
            filter.model,
            filter.status,
            filter.from,
            filter.to
        ],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Summenzeilen je Aufgabe, Modell und Anbieter unter `filter` (sortiert); leere Tokenfelder zählen als 0. Ohne Filter gleich
/// [`totals_by_task_and_model`].
pub fn totals_view(
    conn: &Connection,
    filter: &RequestFilter,
) -> Result<Vec<RequestTotals>, StoreError> {
    let mut st = conn.prepare(&format!(
        "SELECT r.task, r.model, count(*), coalesce(sum(r.input_tokens),0), coalesce(sum(r.cached_input_tokens),0),
                coalesce(sum(r.cache_write_tokens),0), coalesce(sum(r.output_tokens),0), coalesce(sum(r.images),0),
                coalesce(sum(r.token_cost_microusd),0), coalesce(sum(r.fixed_fees_microusd),0),
                coalesce(sum(r.regional_uplift_microusd),0), coalesce(sum(r.cost_microusd),0),
                coalesce(sum(r.reasoning_tokens),0),
                coalesce(sum(coalesce(r.computed_cost_microusd, r.cost_microusd)),0),
                r.provider, coalesce(sum(r.price_unknown),0)
         FROM ai_requests r WHERE {VIEW_WHERE} GROUP BY r.task, r.model, r.provider
         ORDER BY r.task, r.model, r.provider"
    ))?;
    let u = |v: i64| u64::try_from(v).unwrap_or(0);
    let rows = st.query_map(
        params![
            filter.task,
            filter.model,
            filter.status,
            filter.from,
            filter.to
        ],
        |r| {
            Ok(RequestTotals {
                task: r.get(0)?,
                model: r.get(1)?,
                requests: u(r.get(2)?),
                input_tokens: u(r.get(3)?),
                cached_input_tokens: u(r.get(4)?),
                cache_write_tokens: u(r.get(5)?),
                output_tokens: u(r.get(6)?),
                images: u(r.get(7)?),
                token_cost: MicroUsd(u(r.get(8)?)),
                fixed_fees: MicroUsd(u(r.get(9)?)),
                regional_uplift: MicroUsd(u(r.get(10)?)),
                cost: MicroUsd(u(r.get(11)?)),
                reasoning_tokens: u(r.get(12)?),
                computed_cost: MicroUsd(u(r.get(13)?)),
                provider: r.get(14)?,
                price_unknown: u(r.get(15)?),
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Werte der Filter (Aufgaben, Modelle, Statuswerte) und Zeitraum aller Zeilen.
pub fn filter_values(conn: &Connection) -> Result<FilterValues, StoreError> {
    let distinct = |column: &str| -> Result<Vec<String>, StoreError> {
        let mut st = conn.prepare(&format!(
            "SELECT DISTINCT {column} FROM ai_requests ORDER BY {column}"
        ))?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    };
    let (first, last) = conn.query_row(
        "SELECT min(timestamp), max(timestamp) FROM ai_requests",
        [],
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
            ))
        },
    )?;
    Ok(FilterValues {
        tasks: distinct("task")?,
        models: distinct("model")?,
        statuses: distinct("status")?,
        first,
        last,
    })
}

/// Cache-Treffer laut Protokoll (Zeilen mit `Cache Hit = true`), Kennzahl „Treffer“ der Cache-Statistik (AI-015).
pub fn cache_hits(conn: &Connection) -> Result<u64, StoreError> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM ai_requests WHERE cache_hit = 1",
        [],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-014
    #[test]
    fn refusal_reason_is_cut_at_a_char_boundary() {
        let s = "ä".repeat(600);
        assert_eq!(truncate_chars(&s, 500).chars().count(), 500);
        assert_eq!(truncate_chars("abc", 500), "abc");
    }
}
