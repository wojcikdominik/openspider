//! Export „AI Request Log“ (08 AI-014 mit den Nachträgen 24.11.2026 und 26.11.2026; M4-N01 Auflagen B10, B10a): eine
//! Zeile je Protokollzeile von `ai_requests` in Schreibreihenfolge, Spalten in der Reihenfolge von
//! [`os_store::ai::requests::COLUMNS`] – `Refusal Reason` nach `Error Code` und vor `Duration ms`, als letzte Spalte
//! `Flags` (`over_reservation`, `confidence_mismatch`, `cost_mismatch`, `normalized`). `normalized` und die interne
//! Schätzspalte `estimated_output_tokens` sind keine eigenen Exportspalten.
//!
//! Name `AI:Request Log` (Gruppe `AI` wie die übrigen KI-Exporte, damit der Schalter „KI (Vorschau)“ ihn ausblendet;
//! Entscheidung des Orchestrators 28.11.2026: genau ein Name, kein Zweitname), Datei `ai_request_log.csv`. Geldbeträge in USD mit Punkt und sechs
//! Nachkommastellen (µUSD, 08 Konventionen), Zahlen ohne Wert bleiben leer (AI-001). Die Summenzeile je Aufgabe und
//! Modell gehört zur Ansicht „KI-Protokoll“, nicht in diese Datei (Auslegung im Bericht M4-N01).
use os_analyze::defs::ColumnKind;
use os_model::budget::MicroUsd;
use os_model::Value;
use os_store::ai::requests::{self, LoggedRequest, RequestFilter};

use super::{TableEntry, TableJob};
use crate::error::ExportError;
use crate::types::TableWriter;

/// Kanonischer Name (einziger Name des Exports).
pub const NAME: &str = "AI:Request Log";

/// Katalogeintrag.
pub fn entries() -> &'static [TableEntry] {
    ENTRIES
}

const ENTRIES: &[TableEntry] = &[TableEntry {
    name: NAME,
    aliases: &[],
    file_stem: NAME,
    header: &requests::COLUMNS,
    header_fn: None,
    requires: &[],
    owner: "M4-N01",
    run: write_log,
}];

const USD: ColumnKind = ColumnKind::Float { decimals: 6 };

/// Spaltenarten in der Reihenfolge von [`requests::COLUMNS`].
const KINDS: [ColumnKind; 31] = [
    ColumnKind::Text, // Timestamp
    ColumnKind::Int,  // Run
    ColumnKind::Text, // Task
    ColumnKind::Text, // Provider
    ColumnKind::Text, // Model
    ColumnKind::Text, // Endpoint
    ColumnKind::Text, // Reasoning Level
    ColumnKind::Url,  // Address
    ColumnKind::Text, // Question/Prompt Version
    ColumnKind::Int,  // Input Tokens
    ColumnKind::Int,  // Cached Input Tokens
    ColumnKind::Int,  // Cache Write Tokens
    ColumnKind::Int,  // Output Tokens
    ColumnKind::Int,  // Reasoning Tokens
    ColumnKind::Int,  // Images
    USD,              // Token Cost (USD)
    USD,              // Fixed Fees (USD)
    USD,              // Regional Uplift (USD)
    USD,              // Cost (USD)
    USD,              // Computed Cost (USD)
    ColumnKind::Text, // Price Source
    ColumnKind::Int,  // Batch
    ColumnKind::Bool, // Cache Hit
    ColumnKind::Text, // Status
    ColumnKind::Int,  // HTTP Status
    ColumnKind::Text, // Error Code
    ColumnKind::Text, // Refusal Reason
    ColumnKind::Int,  // Duration ms
    ColumnKind::Text, // Provider Request ID
    ColumnKind::Int,  // Retries
    ColumnKind::Text, // Flags
];

fn text(v: Option<&str>) -> Value {
    v.map_or(Value::Null, |s| Value::Text(s.to_string()))
}

fn count(v: Option<u64>) -> Value {
    v.map_or(Value::Null, |n| {
        Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
    })
}

fn usd(v: MicroUsd) -> Value {
    // Ganzzahlige µUSD → USD; bei sechs Nachkommastellen ist die Darstellung exakt.
    Value::Float(v.0 as f64 / 1_000_000.0)
}

/// `Provider` eines Requests an ein Modell in Ollamas Cloud (08 AI-006, Nachtrag 28.12.2026).
pub const OLLAMA_CLOUD: &str = "Ollama Cloud";

/// Ging der Request in Ollamas Cloud? Lokale Ollama-Modelle haben immer einen bekannten Preis (0).
fn in_ollama_cloud(r: &requests::RequestRecord) -> bool {
    r.provider == "ollama" && r.price_source == requests::PriceSource::Unpriced
}

/// Zellen einer Protokollzeile in der Reihenfolge von [`requests::COLUMNS`].
pub fn cells(row: &LoggedRequest) -> Vec<Value> {
    let r = &row.record;
    let d = &row.details;
    let cloud = in_ollama_cloud(r);
    // Der Betrag ist unbekannt, nicht 0; abgerechnet wird über das Ollama-Konto.
    let usd = |v: MicroUsd| if cloud { Value::Null } else { usd(v) };
    vec![
        Value::Text(r.timestamp.clone()),
        // 08 AI-042: Testläufe des Fragentesters heißen „Test“.
        if row.test {
            Value::Text(os_store::ai::runs::TEST_RUN.into())
        } else {
            Value::Int(r.run_id)
        },
        Value::Text(r.task.clone()),
        Value::Text(if cloud {
            OLLAMA_CLOUD.into()
        } else {
            r.provider.clone()
        }),
        Value::Text(r.model.clone()),
        Value::Text(r.endpoint.clone()),
        text(d.reasoning_level.as_deref()),
        text(row.address.as_deref()),
        text(r.definition_version.as_deref()),
        count(r.input_tokens),
        count(r.cached_input_tokens),
        count(r.cache_write_tokens),
        count(r.output_tokens),
        count(d.reasoning_tokens),
        Value::Int(i64::from(r.images)),
        usd(r.token_cost),
        usd(r.fixed_fees),
        usd(r.regional_uplift),
        usd(r.cost),
        usd(d.computed_cost_of(r)),
        Value::Text(r.price_source.as_str().to_string()),
        r.batch_id.map_or(Value::Null, Value::Int),
        Value::Bool(r.cache_hit),
        Value::Text(r.status.clone()),
        r.http_status
            .map_or(Value::Null, |s| Value::Int(i64::from(s))),
        text(r.error_code.as_deref()),
        text(r.refusal_reason.as_deref()),
        count(Some(r.duration_ms)),
        text(r.provider_request_id.as_deref()),
        Value::Int(i64::from(r.retries)),
        Value::Text(requests::logged_flags_cell(row)),
    ]
}

fn write_log(job: &TableJob<'_>, writer: &mut dyn TableWriter) -> Result<u64, ExportError> {
    let rows =
        requests::list(job.file.conn(), &RequestFilter::default()).map_err(ExportError::from)?;
    let mut written = 0;
    for row in &rows {
        writer.checkpoint()?;
        writer.row(&KINDS, &cells(row))?;
        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::export_bulk;
    use crate::types::Format;
    use os_model::CrawlConfig;
    use os_store::ai::requests::{
        insert_with_details, mark_last_normalized, PriceSource, RequestDetails, RequestRecord,
        COLUMNS,
    };

    fn file(dir: &std::path::Path) -> os_store::CrawlFile {
        use os_model::time::{IdSource, SeededIds};
        let created = os_model::Timestamp::from_db("2026-11-28T08:00:00.000Z").unwrap();
        let f = os_store::CrawlFile::create(
            &dir.join("log.ospider"),
            &os_store::CrawlInit {
                crawl_id: SeededIds::new(14).new_crawl_id(created),
                mode: os_model::CrawlMode::Spider,
                start_url: Some("http://ai.test:8080/".into()),
                list_source: None,
                project: "N01".into(),
                name: "request-log".into(),
                config: CrawlConfig::default(),
                created_at: created,
            },
            os_store::StorageProfile::Balanced,
        )
        .unwrap();
        f.conn()
            .execute_batch(
                "INSERT INTO ai_runs(id, started_at, config_json) VALUES(1, '2026-11-28T08:00:00Z', '{}');
                 INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,
                   content_class,status_code,indexability) VALUES
                 (1,'http://ai.test:8080/a/','http://ai.test:8080/a/','http://ai.test:8080',1,'Done','Seed',1,23,'HTML',200,'Indexable');",
            )
            .unwrap();
        f
    }

    fn record(task: &str, cost: u64, source: PriceSource) -> RequestRecord {
        RequestRecord {
            run_id: 1,
            timestamp: "2026-11-28T08:01:00Z".into(),
            task: task.into(),
            provider: "openrouter".into(),
            model: "mock/text".into(),
            endpoint: "chat-completions".into(),
            url_id: Some(1),
            definition_version: Some("1.0.0".into()),
            reservation: MicroUsd(cost),
            redactions: 0,
            input_tokens: Some(1_000),
            cached_input_tokens: None,
            cache_write_tokens: None,
            output_tokens: Some(200),
            images: 0,
            token_cost: MicroUsd(cost),
            fixed_fees: MicroUsd(0),
            regional_uplift: MicroUsd(0),
            cost: MicroUsd(cost),
            price_source: source,
            batch_id: None,
            cache_hit: false,
            status: "Refusal".into(),
            http_status: Some(200),
            error_code: None,
            error_message: None,
            refusal_reason: Some("Fixture refusal".into()),
            duration_ms: 12,
            provider_request_id: Some("gen-mock-1".into()),
            retries: 1,
            over_reservation: false,
            confidence_mismatch: false,
            estimated_input_tokens: Some(900),
        }
    }

    // spec: AI-014 [M4]
    // Export „AI Request Log“: Kopfzeile = Spalten aus AI-014 in dieser Reihenfolge (mit den Spalten der Nachträge,
    // `Refusal Reason` nach `Error Code` und vor `Duration ms`, `Flags` zuletzt), keine Spalte `normalized` (B10a);
    // Zeile mit `over_reservation` und `cost_mismatch` → `Flags = over_reservation, cost_mismatch`, normierte
    // Decisions-Zeile → `Flags = normalized`; Beträge mit sechs Nachkommastellen.
    #[test]
    fn request_log_export_has_the_ai014_columns_and_flags() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(dir.path());
        let mut flagged = record("suggest-title", 6_000, PriceSource::Reported);
        flagged.over_reservation = true;
        insert_with_details(
            f.conn(),
            &flagged,
            &RequestDetails {
                reasoning_level: Some("low".into()),
                reasoning_tokens: Some(120),
                computed_cost: Some(MicroUsd(3_000)),
                cost_mismatch: true,
                estimated_output_tokens: Some(150),
            },
        )
        .unwrap();
        let mut decision = record("decision", 100, PriceSource::Table);
        decision.provider = "openai".into();
        decision.model = "gpt-6-luna".into();
        decision.endpoint = "decisions".into();
        decision.status = "Success".into();
        decision.refusal_reason = None;
        decision.url_id = None;
        decision.retries = 0;
        let tx = f.conn().unchecked_transaction().unwrap();
        insert_with_details(&tx, &decision, &RequestDetails::default()).unwrap();
        mark_last_normalized(&tx).unwrap();
        tx.commit().unwrap();

        let out = export_bulk(&f, &CrawlConfig::default(), NAME, dir.path(), Format::Csv).unwrap();
        assert_eq!(out.len(), 1);
        assert!(
            out[0]
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ai_request_log"),
            "{:?}",
            out[0].path
        );
        let text = std::fs::read_to_string(&out[0].path).unwrap();
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(lines[0], COLUMNS.join(","));
        let header: Vec<&str> = lines[0].split(',').collect();
        assert!(!header.contains(&"normalized"));
        let at = |name: &str| header.iter().position(|h| *h == name).unwrap();
        assert_eq!(at("Refusal Reason"), at("Error Code") + 1);
        assert_eq!(at("Duration ms"), at("Refusal Reason") + 1);
        assert_eq!(header.last(), Some(&"Flags"));
        assert_eq!(
            lines[1],
            "2026-11-28T08:01:00Z,1,suggest-title,openrouter,mock/text,chat-completions,low,http://ai.test:8080/a/,\
             1.0.0,1000,,,200,120,0,0.006000,0.000000,0.000000,0.006000,0.003000,reported,,false,Refusal,200,,\
             Fixture refusal,12,gen-mock-1,1,\"over_reservation, cost_mismatch\""
        );
        assert!(lines[2].ends_with(",0,normalized"), "{}", lines[2]);
        assert!(
            lines[2].contains(",decision,openai,gpt-6-luna,decisions,,,1.0.0,"),
            "{}",
            lines[2]
        );
    }

    // spec: AI-014 [M4]
    // spec: OUT-008 [M4]
    // Katalog: genau der kanonische Name `AI:Request Log` (kein Zweitname); kein Filter des Tabs „AI“ heißt
    // `Request Log`, und der Dateiname `ai_request_log.csv` kollidiert mit keinem anderen Export (OUT-008).
    #[test]
    fn request_log_is_listed_under_its_single_canonical_name() {
        use crate::catalog::{list, resolve, ExportKind, ExportRef};
        let bulk = list(ExportKind::Bulk);
        assert!(bulk.contains(&NAME.to_string()));
        for name in [NAME, "ai:request log", "AI: Request  Log"] {
            assert_eq!(
                resolve(ExportKind::Bulk, name).unwrap(),
                ExportRef::Bulk(NAME.to_string()),
                "{name}"
            );
        }
        assert!(resolve(ExportKind::Bulk, "AI Request Log").is_err());
        let tabs = list(ExportKind::Tab);
        assert!(
            !tabs.iter().any(|t| t.eq_ignore_ascii_case(NAME)),
            "Tab-Filter AI:Request Log"
        );
        let clashes = crate::naming::collisions(tabs.iter().chain(bulk.iter()).map(String::as_str));
        assert!(
            !clashes.iter().any(|(file, _)| file == "ai_request_log.csv"),
            "{clashes:?}"
        );
        assert_eq!(ENTRIES[0].file_name("csv"), "ai_request_log.csv");
    }
}
