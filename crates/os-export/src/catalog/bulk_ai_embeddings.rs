//! Bulk-Export „AI:Embeddings“ (06 OUT-069): die gespeicherten Vektoren des gewählten Embedding-Satzes, eine Zeile je URL.
//!
//! Veraltete Vektoren (Text seither geändert) fehlen wie Seiten ohne Vektor. Der Vektor steht als JSON-Array in der kürzesten
//! Dezimaldarstellung, die denselben `f32` ergibt. Passt er nicht in eine Excel-Zelle, gibt es nur CSV.
use os_analyze::defs::ColumnKind;
use os_analyze::semantic::active_set;
use os_model::ai::prompts::read_prompts;
use os_model::Value;
use os_store::ai::{embeddings, prompt_results};

use super::reports::ReportRequirement;
use super::{TableEntry, TableJob};
use crate::error::ExportError;
use crate::types::{Format, TableWriter};
use crate::xlsx::MAX_CELL_CHARS;

/// Name des Exports.
pub const NAME: &str = "AI:Embeddings";

pub fn entries() -> &'static [TableEntry] {
    ENTRIES
}

/// Der Eintrag ist gebaut; für den Wächter in `catalog::placeholder_tables`.
pub fn placeholders() -> &'static [TableEntry] {
    &[]
}

const ENTRIES: &[TableEntry] = &[TableEntry {
    name: NAME,
    aliases: &[],
    file_stem: NAME,
    header: &[
        "Address",
        "Prompt",
        "Embedding Model",
        "Dimensions",
        "Embedding",
    ],
    header_fn: None,
    requires: &[ReportRequirement::Config {
        key: "embeddings.enabled",
        what: "embeddings",
    }],
    owner: "M4-E02",
    run,
}];

/// Vektor als JSON-Array ohne Leerzeichen.
fn json_array(vector: &[f32]) -> String {
    let mut out = String::from("[");
    for (i, x) in vector.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&x.to_string());
    }
    out.push(']');
    out
}

fn run(job: &TableJob<'_>, writer: &mut dyn TableWriter) -> Result<u64, ExportError> {
    let conn = job.file.conn();
    if !job.cfg.embeddings.enabled {
        return Ok(0);
    }
    let Some(source) = active_set(conn, job.cfg)? else {
        return Ok(0);
    };
    let prompt = read_prompts(job.cfg, &job.cfg.ai.prompts)
        .into_iter()
        .find(|p| p.id == source.prompt_id)
        .map_or_else(|| source.prompt_id.clone(), |p| p.display_name);
    let current = embeddings::inputs_of(conn, &source.prompt_id)?;
    let mut pages: Vec<(String, i64)> = Vec::new();
    {
        let mut address =
            crate::links_export::sql(conn.prepare("SELECT address FROM urls WHERE id = ?1"))?;
        for (id, hash) in embeddings::input_hashes(conn, &source)? {
            if current.get(&id) == Some(&hash) {
                let address = address.query_row([id], |r| r.get(0));
                pages.push((crate::links_export::sql(address)?, id));
            }
        }
    }
    pages.sort_unstable();
    let kinds = [
        ColumnKind::Url,
        ColumnKind::Text,
        ColumnKind::Text,
        ColumnKind::Int,
        ColumnKind::Text,
    ];
    let mut rows = 0;
    for (address, id) in pages {
        writer.checkpoint()?;
        let Some(vector) = prompt_results::vector(conn, &source, id)? else {
            continue;
        };
        let text = json_array(&vector);
        if writer.format() == Some(Format::Xlsx) && text.len() > MAX_CELL_CHARS {
            return Err(ExportError::Unsupported(format!(
                "{NAME}: Ein Vektor mit {} Dimensionen passt nicht in eine Excel-Zelle. Als CSV exportieren.",
                source.dimensions
            )));
        }
        let values = [
            Value::Text(address),
            Value::Text(prompt.clone()),
            Value::Text(source.model.clone()),
            Value::Int(i64::from(source.dimensions)),
            Value::Text(text),
        ];
        writer.row(&kinds, &values)?;
        rows += 1;
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-069
    #[test]
    fn vectors_are_written_short_and_read_back_bit_for_bit() {
        assert_eq!(
            json_array(&[0.0123, -0.4567, 1.0, 1e-7]),
            "[0.0123,-0.4567,1,0.0000001]"
        );
        let mut x = 0x3f00_0001_u32;
        let vector: Vec<f32> = (0..2_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f32::from_bits(0x3000_0000 | (x & 0x8fff_ffff))
            })
            .collect();
        let back: Vec<f32> = serde_json::from_str(&json_array(&vector)).unwrap();
        assert!(vector
            .iter()
            .zip(&back)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}
