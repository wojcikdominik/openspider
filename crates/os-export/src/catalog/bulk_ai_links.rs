//! Export der internen Linkvorschläge (08 AI-092): die Zeilen der Standardansicht, also ohne die unter der Mindestpassung.
//!
//! Kanonischer Name `AI Suggestions:AI Link Suggestions`: Das Präfix ordnet den Export den Vorschlägen zu und blendet ihn mit
//! ausgeschaltetem Schalter „KI“ aus. Anker und Satz sind im CSV gegen Formeln geschützt wie bei AI-076.
use os_analyze::defs::ColumnKind;
use os_model::Value;
use os_store::ai::link_suggestions;

use super::bulk_ai_suggestions::{mask, masks};
use super::{DynamicEntry, TableJob};
use crate::error::ExportError;
use crate::types::TableWriter;

/// Name des Exports.
pub const NAME: &str = "AI Suggestions:AI Link Suggestions";

/// Kopfzeile (AI-092).
pub const HEADER: &[&str] = &[
    "Source Address",
    "Target Address",
    "Anchor Text",
    "Context Sentence",
    "Semantic Similarity",
    "Fit",
    "Source Link Score",
    "Target Link Score",
    "Target Unique Inlinks",
    "Review Status",
];

/// Der Export (unabhängig von der Konfiguration).
pub fn entry() -> DynamicEntry {
    DynamicEntry {
        name: NAME.to_string(),
        label_key: None,
        file_stem: NAME.to_string(),
        header: HEADER.iter().map(|s| (*s).to_string()).collect(),
        run: Box::new(write),
    }
}

fn write(job: &TableJob<'_>, writer: &mut dyn TableWriter) -> Result<u64, ExportError> {
    let kinds = [
        ColumnKind::Url,
        ColumnKind::Url,
        ColumnKind::Text,
        ColumnKind::Text,
        ColumnKind::Float { decimals: 4 },
        ColumnKind::Float { decimals: 2 },
        ColumnKind::Int,
        ColumnKind::Int,
        ColumnKind::Int,
        ColumnKind::Text,
    ];
    let csv = masks(writer);
    let cell = |v: String| Value::Text(if csv { mask(&v) } else { v });
    let score = |v: Option<i64>| v.map_or(Value::Null, Value::Int);
    let mut count = 0;
    for r in link_suggestions::view(job.file.conn()).map_err(ExportError::from)? {
        if r.low_fit {
            continue;
        }
        writer.checkpoint()?;
        writer.row(
            &kinds,
            &[
                Value::Text(r.source_address),
                Value::Text(r.target_address),
                cell(r.anchor),
                cell(r.sentence),
                Value::Float(r.similarity),
                Value::Float(r.fit),
                score(r.source_link_score),
                score(r.target_link_score),
                Value::Int(r.target_unique_inlinks),
                Value::Text(r.review.label().to_string()),
            ],
        )?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::export_bulk;
    use crate::types::Format;
    use os_model::CrawlConfig;
    use os_store::ai::link_suggestions::{begin, commit, LinkCommit, Pair, STATUS_VALID};

    fn file(dir: &std::path::Path) -> os_store::CrawlFile {
        use os_model::time::{IdSource, SeededIds};
        let created = os_model::Timestamp::from_db("2026-11-26T08:00:00.000Z").unwrap();
        let f = os_store::CrawlFile::create(
            &dir.join("links.ospider"),
            &os_store::CrawlInit {
                crawl_id: SeededIds::new(3).new_crawl_id(created),
                mode: os_model::CrawlMode::Spider,
                start_url: Some("https://www.example.com/".into()),
                list_source: None,
                project: "L01".into(),
                name: "links".into(),
                config: CrawlConfig::default(),
                created_at: created,
            },
            os_store::StorageProfile::Balanced,
        )
        .unwrap();
        for id in 1..=3 {
            f.conn()
                .execute(
                    "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length) \
                     VALUES(?1,?2,?2,'https://www.example.com',1,'done','link',1,30)",
                    (id, format!("https://www.example.com/{id}")),
                )
                .unwrap();
        }
        let pairs = [(2, 0.9), (3, 0.8)].map(|(source, similarity)| Pair {
            source,
            target: 1,
            similarity,
            rank: similarity,
        });
        for (mut s, (sentence, anchor, fit)) in
            begin(f.conn(), &pairs, "{}").unwrap().into_iter().zip([
                (
                    "- Zelte, die \"alles\" können; auch bei Sturm!",
                    "=Zelte",
                    0.9,
                ),
                ("Kaum passend.", "Kaum", 0.4),
            ])
        {
            s.status = STATUS_VALID.into();
            s.anchor = Some(anchor.into());
            s.details.sentence = Some(sentence.into());
            s.details.fit = Some(fit);
            let row = LinkCommit {
                row: Some(s),
                ..LinkCommit::default()
            };
            commit(f.conn(), &row).unwrap();
        }
        f
    }

    // spec: AI-092 [M4]
    #[test]
    fn csv_masks_formulas_xlsx_keeps_them_and_low_fit_stays_out() {
        use calamine::Reader;
        let dir = tempfile::tempdir().unwrap();
        let f = file(dir.path());
        let export = |format| {
            export_bulk(&f, &CrawlConfig::default(), NAME, dir.path(), format).unwrap()[0]
                .path
                .clone()
        };
        let text = std::fs::read_to_string(export(Format::Csv)).unwrap();
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        assert_eq!(
            text,
            format!(
                "{}\nhttps://www.example.com/2,https://www.example.com/1,'=Zelte,\
                 \"'- Zelte, die \"\"alles\"\" können; auch bei Sturm!\",0.9000,0.90,,,0,Open\n",
                HEADER.join(",")
            )
        );
        let mut book: calamine::Xlsx<_> = calamine::open_workbook(export(Format::Xlsx)).unwrap();
        let sheet = book.sheet_names()[0].clone();
        let range = book.worksheet_range(&sheet).unwrap();
        assert_eq!(range.height(), 2);
        assert_eq!(range.get_value((1, 2)).unwrap().to_string(), "=Zelte");
    }
}
