//! Reports des Bereichs AI Search (08 Abschnitt F; OUT-194 [M4]).
//!
//! * `AI:AI Crawler Access` (AI-121, M4-S02, 1.1): eine Zeile je (Host, Token) aus dem gespeicherten Ergebnis der
//!   robots.txt-Auswertung je AI-Crawler (`os_analyze::ai_search::access`, geschrieben von `ai.searchRun` mit dem
//!   Parser des Crawl-Kerns; seit M4-S02b auch im Teilschritt „AI Search“ der Crawl-Analyse der App). Ohne Auswertung
//!   bleibt die Datei bei der Kopfzeile, und die Voraussetzung `AiCrawlerAccessEvaluated` meldet eine Warnung
//!   (OUT-194, Nachtrag 29.11.2026). Spalten wie AI-121 „Ausgabe“ plus `Note` (Kontroll-Tokens, robots.txt nicht
//!   abgerufen).
//! * STUB(M4-S02, 1.2): `AI:AI Crawler Accessibility` (AI-125) und `AI:AI Search Readiness` (AI-127) schreiben nur die
//!   Kopfzeile.
use os_analyze::ai_search::access::{self, StoredRow, REPORT_NAME};
use os_analyze::ai_search::robots::REPORT_COLUMNS;
use os_analyze::defs::ColumnKind;
use os_model::Value;

use super::reports::ReportRequirement;
use super::{stub_run, TableEntry, TableJob};
use crate::error::ExportError;
use crate::types::TableWriter;

pub fn entries() -> &'static [TableEntry] {
    ENTRIES
}

/// Platzhalter (nur Kopfzeile), die Release 1.1 nicht anbietet (05 UI-004, Nachtrag K4-106): `AI:AI Crawler
/// Accessibility` (AI-125) und `AI:AI Search Readiness` (AI-127). Mit dem Bau kehren sie nach `ENTRIES` zurück.
pub fn placeholders() -> &'static [TableEntry] {
    PLACEHOLDERS
}

const ENTRIES: &[TableEntry] = &[TableEntry {
    name: REPORT_NAME,
    aliases: &[],
    file_stem: REPORT_NAME,
    header: &REPORT_COLUMNS,
    header_fn: None,
    // OUT-194, Nachtrag 29.11.2026 (K4-79): ohne gespeicherte Auswertung Warnung, Datei nur mit Kopfzeile.
    requires: &[ReportRequirement::AiCrawlerAccessEvaluated],
    owner: "M4-S02",
    run: write_access,
}];

const PLACEHOLDERS: &[TableEntry] = &[
    TableEntry {
        name: "AI:AI Crawler Accessibility",
        aliases: &[],
        file_stem: "AI:AI Crawler Accessibility",
        header: &["Address", "Crawler", "Status", "Block Type", "Note"],
        header_fn: None,
        requires: &[],
        owner: "M4-S02",
        run: stub_run,
    },
    TableEntry {
        name: "AI:AI Search Readiness",
        aliases: &[],
        file_stem: "AI:AI Search Readiness",
        header: &["Metric", "Value"],
        header_fn: None,
        requires: &[],
        owner: "M4-S02",
        run: stub_run,
    },
];

/// Spaltenarten in der Reihenfolge von [`REPORT_COLUMNS`].
const KINDS: [ColumnKind; REPORT_COLUMNS.len()] = [
    ColumnKind::Text,                  // Host
    ColumnKind::Text,                  // Token
    ColumnKind::Text,                  // Operator
    ColumnKind::Text,                  // Category
    ColumnKind::Text,                  // Matched Group
    ColumnKind::Bool,                  // Homepage Allowed
    ColumnKind::Int,                   // Blocked URLs
    ColumnKind::Float { decimals: 2 }, // Blocked %
    ColumnKind::Text,                  // Access
    ColumnKind::Text,                  // Matched Rule
    ColumnKind::Text,                  // Note
];

/// Zellen einer Zeile in der Reihenfolge von [`REPORT_COLUMNS`].
pub fn cells(row: &StoredRow) -> Vec<Value> {
    let text = |s: &str| {
        if s.is_empty() {
            Value::Null
        } else {
            Value::Text(s.to_string())
        }
    };
    vec![
        Value::Text(row.host.clone()),
        Value::Text(row.token.clone()),
        Value::Text(row.operator.clone()),
        Value::Text(row.category.as_str().to_string()),
        Value::Text(row.matched_group.clone()),
        Value::Bool(row.homepage_allowed),
        Value::Int(i64::try_from(row.blocked_urls).unwrap_or(i64::MAX)),
        row.blocked_pct
            .parse::<f64>()
            .map_or(Value::Null, Value::Float),
        Value::Text(row.access.clone()),
        text(&row.matched_rule),
        text(&row.note),
    ]
}

fn write_access(job: &TableJob<'_>, writer: &mut dyn TableWriter) -> Result<u64, ExportError> {
    let Some(stored) = access::load(job.file.conn())? else {
        return Ok(0);
    };
    let mut written = 0;
    for row in &stored.rows {
        writer.checkpoint()?;
        writer.row(&KINDS, &cells(row))?;
        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-194 [M4]
    // Der Report „AI Crawler Access“ ist im Katalog registriert (Gruppe `AI`, damit der Schalter „KI (Vorschau)“ ihn
    // ausblendet), sein Name kollidiert mit keinem anderen Export- oder Reportnamen (auch nicht mit
    // `AI:AI Crawler Accessibility`, AI-125), und die Kopfzeile folgt AI-121.
    #[test]
    fn ai_crawler_access_is_registered_without_name_collision() {
        use crate::catalog::{list, resolve, ExportKind};
        let reports = list(ExportKind::Report);
        assert!(reports.contains(&REPORT_NAME.to_owned()));
        // 05 UI-004, Nachtrag K4-106 (vorher: gelistet): der Platzhalter „AI Crawler Accessibility“ wird in 1.1 nicht
        // angeboten; der Name kollidiert deshalb auch nicht.
        assert!(!reports.contains(&"AI:AI Crawler Accessibility".to_owned()));
        assert_eq!(placeholders()[0].name, "AI:AI Crawler Accessibility");
        let lower: Vec<String> = list(ExportKind::Report)
            .into_iter()
            .chain(list(ExportKind::Bulk))
            .map(|n| n.to_lowercase())
            .collect();
        assert_eq!(
            lower
                .iter()
                .filter(|n| **n == REPORT_NAME.to_lowercase())
                .count(),
            1
        );
        assert!(resolve(ExportKind::Report, "ai:ai crawler access").is_ok());
        assert!(REPORT_NAME.starts_with("AI:"));
        assert_eq!(entries()[0].header, REPORT_COLUMNS);
        assert_eq!(entries()[0].file_name("csv"), "ai_ai_crawler_access.csv");
    }
}
