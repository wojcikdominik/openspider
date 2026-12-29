//! Bulk-Export „AI Decisions: All Answers“ im Langformat (08 AI-039; M4-D02a): eine Zeile je (URL ∈ G, aktive
//! Seitenfrage) mit `Address`, `Question ID`, `Question Version`, `Type`, `Value`, `Probability`, `Score`, `Confidence`,
//! `Source`, `Model`, `Status`.
//!
//! * Standard: jedes Paar mit Eintrag, auch außerhalb des Geltungsbereichs (`Skipped (scope)`, Wertespalten leer).
//!   Fragen mit Segment-Bereich haben bis zu ihrem ersten KI-Lauf nach dem Crawl keine Einträge und damit keine Zeilen
//!   (08 AI-020, Nachtrag 28.11.2026, N01 E19). Option „Nur Einträge im Geltungsbereich“ ([`write_long`] mit
//!   `in_scope_only`) lässt die Zeilen mit `Skipped (scope)` und `Skipped (segment)` weg.
//! * Je (URL, Frage) höchstens eine Zeile: die Antwort der aktuellen Version, sonst die neueste gespeicherte (wie die
//!   Spalten des Tabs, `os_analyze::tabs::ai_decisions`).
//! * Wertespalten nur bei `Success`/`Success (cached)` (AI-036). `Value`: `predicate` `true`/`false` nach `true_at`
//!   (AI-037, Schwellwerte aus Profil bzw. Definition), `choice` der gewählte Wert, `score` das Label. `Probability`
//!   nur bei `predicate`; `Score` nur bei `score`; `Confidence` bei `choice` und `score` (Auslegung, Bericht D02a).
//!   Zahlen ungerundet mit mindestens 4 Nachkommastellen (08 Konventionen).
//! * Der Name kollidiert weder nach OUT-192 mit einem Tab-Export `AI Decisions:<Filter>` noch nach OUT-008 im
//!   Dateinamen mit einem anderen Export (Test `export_name_does_not_collide`, K4-40).
use std::collections::BTreeMap;

use os_analyze::defs::ColumnKind;
use os_analyze::tabs::ai_decisions::{self, Kind, Question};
use os_model::{CrawlConfig, Value};
use os_store::CrawlFile;

use super::{TableEntry, TableJob};
use crate::error::ExportError;
use crate::types::TableWriter;

/// Name des Exports.
pub const NAME: &str = "AI Decisions:All Answers";

/// Kopfzeile (AI-039).
pub const HEADER: &[&str] = &[
    "Address",
    "Question ID",
    "Question Version",
    "Type",
    "Value",
    "Probability",
    "Score",
    "Confidence",
    "Source",
    "Model",
    "Status",
];

pub fn entries() -> &'static [TableEntry] {
    ENTRIES
}

const ENTRIES: &[TableEntry] = &[TableEntry {
    name: NAME,
    aliases: &[],
    file_stem: NAME,
    header: HEADER,
    header_fn: None,
    requires: &[],
    owner: "M4-D02a",
    run: run_standard,
}];

fn run_standard(job: &TableJob<'_>, writer: &mut dyn TableWriter) -> Result<u64, ExportError> {
    write_long(job.file, job.cfg, writer, false)
}

/// Eine Zeile des Langformats.
#[derive(Debug, Clone, PartialEq)]
pub struct LongRow {
    pub address: String,
    pub question_id: String,
    pub question_version: String,
    pub kind: Kind,
    pub value: Option<String>,
    pub probability: Option<f64>,
    pub score: Option<f64>,
    pub confidence: Option<f64>,
    pub source: Option<String>,
    pub model: Option<String>,
    pub status: String,
}

struct Answer {
    version: String,
    params_hash: String,
    answer: Option<serde_json::Value>,
    source: Option<String>,
    model: Option<String>,
    status: String,
}

fn semver_key(v: &str) -> Vec<u64> {
    v.split(['.', '-', '+'])
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

/// Maßgebliche Zeile: aktuelle Version zuerst, sonst die höchste gespeicherte.
fn pick<'a>(q: &Question, rows: &'a [Answer]) -> Option<&'a Answer> {
    rows.iter().min_by(|a, b| {
        let current = |r: &Answer| r.version != q.version;
        current(a)
            .cmp(&current(b))
            .then_with(|| semver_key(&b.version).cmp(&semver_key(&a.version)))
            .then_with(|| a.params_hash.cmp(&b.params_hash))
    })
}

/// Alle Zeilen des Langformats in Entdeckungsreihenfolge der URLs und Reihenfolge der aktiven Fragen.
pub fn long_rows(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    in_scope_only: bool,
) -> Result<Vec<LongRow>, ExportError> {
    let questions = ai_decisions::active_for_file(cfg, file);
    if questions.is_empty() {
        return Ok(Vec::new());
    }
    let conn = file.conn();
    // 05 UI-145: Form der Grundmenge nach `links_target` der Datei.
    let population = ai_decisions::population(conn);
    let urls: Vec<(i64, String)> = conn
        .prepare(&format!(
            "SELECT u.id, u.address FROM urls u WHERE {population} ORDER BY u.id"
        ))
        .and_then(|mut s| {
            let rows = s
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>();
            rows
        })
        .map_err(os_store::StoreError::from)?;
    let mut answers: BTreeMap<(i64, String), Vec<Answer>> = BTreeMap::new();
    {
        for q in &questions {
            // Sprachfragen (AI-057): nur der Eintrag zur aktuell deklarierten Sprache, wie in den Spalten.
            let current = q
                .current()
                .map_or_else(String::new, |c| format!(" AND {c}"));
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT a.url_id, a.question_id, a.question_version, a.params_hash, a.answer_json, a.source, \
                     a.model, a.status FROM ai_answers a WHERE a.question_id = ?1{current}"
                ))
                .map_err(os_store::StoreError::from)?;
            let rows = stmt
                .query_map([&q.id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        Answer {
                            version: r.get(2)?,
                            params_hash: r.get(3)?,
                            answer: r
                                .get::<_, Option<String>>(4)?
                                .and_then(|t| serde_json::from_str(&t).ok()),
                            source: r.get(5)?,
                            model: r.get(6)?,
                            status: r.get(7)?,
                        },
                    ))
                })
                .map_err(os_store::StoreError::from)?;
            for row in rows {
                let (url, a) = row.map_err(os_store::StoreError::from)?;
                answers.entry((url, q.id.clone())).or_default().push(a);
            }
        }
    }
    let mut out = Vec::new();
    for (url_id, address) in &urls {
        for q in &questions {
            let Some(rows) = answers.get(&(*url_id, q.id.clone())) else {
                continue;
            };
            let Some(a) = pick(q, rows) else { continue };
            if in_scope_only && matches!(a.status.as_str(), "Skipped (scope)" | "Skipped (segment)")
            {
                continue;
            }
            out.push(long_row(q, address, a));
        }
    }
    Ok(out)
}

fn long_row(q: &Question, address: &str, a: &Answer) -> LongRow {
    let ok = matches!(a.status.as_str(), "Success" | "Success (cached)");
    let get = |k: &str| {
        ok.then(|| {
            a.answer
                .as_ref()
                .and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_f64)
        })
        .flatten()
        .filter(|f| f.is_finite())
    };
    let text = |k: &str| {
        ok.then(|| {
            a.answer
                .as_ref()
                .and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .flatten()
    };
    let (value, probability, score, confidence) = match q.kind {
        Kind::Predicate => {
            let p = get("probability");
            (
                p.map(|p| {
                    (if p >= q.thresholds.true_at {
                        "true"
                    } else {
                        "false"
                    })
                    .to_string()
                }),
                p,
                None,
                None,
            )
        }
        Kind::Choice => (text("choice"), None, None, get("confidence")),
        Kind::Score => (text("level"), None, get("score"), get("confidence")),
    };
    LongRow {
        address: address.to_string(),
        question_id: q.id.clone(),
        question_version: a.version.clone(),
        kind: q.kind,
        value,
        probability,
        score,
        confidence,
        source: a.source.clone(),
        model: a.model.clone(),
        status: a.status.clone(),
    }
}

/// Nachkommastellen einer Zahl im Export: ungerundet, mindestens 4 (08 Konventionen).
pub fn decimals(f: f64) -> u8 {
    let text = format!("{f}");
    let shown = text.split_once('.').map_or(0, |(_, d)| d.len());
    shown.clamp(4, 17) as u8
}

fn number(f: Option<f64>) -> (ColumnKind, Value) {
    match f {
        Some(f) => (
            ColumnKind::Float {
                decimals: decimals(f),
            },
            Value::Float(f),
        ),
        None => (ColumnKind::Float { decimals: 4 }, Value::Null),
    }
}

fn text(v: Option<&str>) -> Value {
    v.map_or(Value::Null, |s| Value::Text(s.to_string()))
}

/// Schreibt das Langformat; `in_scope_only` = Option „Nur Einträge im Geltungsbereich“.
pub fn write_long(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    writer: &mut dyn TableWriter,
    in_scope_only: bool,
) -> Result<u64, ExportError> {
    let mut count = 0;
    for r in long_rows(file, cfg, in_scope_only)? {
        writer.checkpoint()?;
        let (pk, pv) = number(r.probability);
        let (sk, sv) = number(r.score);
        let (ck, cv) = number(r.confidence);
        let kinds = [
            ColumnKind::Url,
            ColumnKind::Text,
            ColumnKind::Text,
            ColumnKind::Text,
            ColumnKind::Text,
            pk,
            sk,
            ck,
            ColumnKind::Text,
            ColumnKind::Text,
            ColumnKind::Text,
        ];
        writer.row(
            &kinds,
            &[
                Value::Text(r.address),
                Value::Text(r.question_id),
                Value::Text(r.question_version),
                Value::Text(r.kind.as_str().to_string()),
                text(r.value.as_deref()),
                pv,
                sv,
                cv,
                text(r.source.as_deref()),
                text(r.model.as_deref()),
                Value::Text(r.status),
            ],
        )?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{list_with, ExportKind};

    fn cfg() -> CrawlConfig {
        let mut cfg = CrawlConfig::default();
        cfg.ai.enabled = true;
        cfg.ai.active_questions = [
            "page-type",
            "search-intent",
            "soft-404",
            "title-matches-content",
            "meta-description-matches-content",
        ]
        .map(String::from)
        .to_vec();
        cfg
    }

    fn norm(name: &str) -> String {
        name.split(':')
            .map(|p| {
                p.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
            })
            .collect::<Vec<_>>()
            .join(":")
    }

    // spec: AI-039 [M4]
    // K4-40: Der Exportname löst nach OUT-192 (Leerraum um `:` ignoriert, case-insensitiv) nicht wie ein Tab-Export
    // `AI Decisions:<Filter>` auf und ergibt nach OUT-008 keinen Dateinamen eines anderen registrierten Exports.
    #[test]
    fn export_name_does_not_collide() {
        let cfg = cfg();
        let tabs = list_with(ExportKind::Tab, &cfg);
        assert!(
            tabs.iter()
                .any(|t| t.starts_with("AI Decisions:AI Page Type: ")),
            "{tabs:?}"
        );
        let mine = norm(NAME);
        assert!(
            !tabs.iter().any(|t| norm(t) == mine),
            "kollidiert mit einem Tab-Export"
        );
        let file = crate::naming::file_name(NAME, None, "csv");
        let mut others: Vec<String> = tabs;
        others.extend(
            list_with(ExportKind::Bulk, &cfg)
                .into_iter()
                .filter(|n| n != NAME),
        );
        others.extend(list_with(ExportKind::Report, &cfg));
        for other in &others {
            assert_ne!(
                crate::naming::file_name(other, None, "csv"),
                file,
                "gleicher Dateiname wie {other}"
            );
        }
        assert!(list_with(ExportKind::Bulk, &cfg).contains(&NAME.to_string()));
    }

    // spec: AI-039 [M4]
    // Zahlen im Export ungerundet mit mindestens 4 Nachkommastellen.
    #[test]
    fn numbers_keep_at_least_four_decimals() {
        assert_eq!(decimals(0.5), 4);
        assert_eq!(decimals(0.4999), 4);
        assert_eq!(decimals(0.123456), 6);
        assert_eq!(
            crate::csv::cell_text(
                ColumnKind::Float {
                    decimals: decimals(0.91)
                },
                &Value::Float(0.91)
            ),
            "0.9100"
        );
    }
}
