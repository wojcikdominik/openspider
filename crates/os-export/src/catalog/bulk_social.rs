//! Social: Bulk-Export „All Social Images“ (TECH-320), eine Zeile je Seite und Social-Bild.

use os_analyze::tabs::social;
use os_analyze::ColumnKind;

use crate::catalog::{TableEntry, TableJob};
use crate::types::TableWriter;
use crate::ExportError;

/// Die Einträge dieser Gruppe in Menüreihenfolge.
pub fn entries() -> &'static [TableEntry] {
    ENTRIES
}

const ENTRIES: &[TableEntry] = &[TableEntry {
    name: "Social:All Social Images",
    aliases: &[],
    file_stem: "Social:All Social Images",
    header: &[
        "Address",
        "Image URL",
        "Source",
        "Status Code",
        "Content Type",
        "Size",
        "Dimensions (WxH)",
    ],
    header_fn: None,
    requires: &[],
    owner: "M4-R0a",
    run,
}];

const KINDS: [ColumnKind; 7] = [
    ColumnKind::Url,
    ColumnKind::Url,
    ColumnKind::Text,
    ColumnKind::Int,
    ColumnKind::Text,
    ColumnKind::Int,
    ColumnKind::Text,
];

fn run(job: &TableJob<'_>, writer: &mut dyn TableWriter) -> Result<u64, ExportError> {
    let state = os_analyze::views::state_of(job.file, job.cfg, "Social", "All")?;
    if !state.yields_rows() {
        tracing::warn!("{} requires Social:All ({state:?})", job.entry_name);
        return Ok(0);
    }
    social::stream_images(job.file, |row| writer.row(&KINDS, row))
}
