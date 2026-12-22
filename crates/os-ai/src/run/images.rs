//! Bilder im Laufrahmen (08 AI-026, AI-030 und AI-056, Nachtrag 22.12.2026; M4-BILD): Einträge je eindeutigem Paar
//! (Bild-URL, Alt-Text) aus den Angaben der Crawl-Datei und die Zusammenfassung der Bildabrufe eines Laufs.
//!
//! `os-ai` ruft keine Website ab: Bytes liefert der Lader in [`RunImages::loader`] (`os_engine::ai_images`), Einträge und
//! Kontext der Leser der Engine. Ohne [`RunImages`] kann ein Aufrufer keine Bilder laden; dann laufen Bildfragen nicht und
//! der Lauf meldet sie ([`super::job::RunNotice::ImageUnsupported`]).
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use os_model::ai::hook::{ImageAiFields, RunImages};

use crate::decisions::exec::{ImageRun, ImageStats, KnownImage, RunItem};
use crate::decisions::input::SubjectData;

/// Einträge der Bilder: `url_id` ist das Bild, nicht die Seite. Je Bild steht das Paar mit der kleinsten Seitenadresse
/// vorn (eine Frage ohne `alt` hat je Bild-URL nur diesen einen Eintrag).
pub(crate) fn run_items(images: &RunImages, segments: &BTreeMap<i64, Vec<String>>) -> Vec<RunItem> {
    let mut entries: Vec<&ImageAiFields> = images.entries.iter().collect();
    entries.sort_by(|a, b| (a.url_id, &a.page_url, &a.alt).cmp(&(b.url_id, &b.page_url, &b.alt)));
    entries
        .into_iter()
        .map(|e| RunItem {
            url_id: e.url_id,
            is_image: true,
            content_class: "image".into(),
            status_code: e.status_code,
            // Ohne Prüfung der Indexierbarkeit (AI-030): ein Bild hat keine eigene.
            indexable: true,
            segments: segments.get(&e.url_id).cloned().unwrap_or_default(),
            data: SubjectData {
                url: e.url.clone(),
                alt: e.alt.clone(),
                image_context: e.context.clone(),
                ..SubjectData::default()
            },
            params: BTreeMap::new(),
        })
        .collect()
}

/// Bilder für den Decision-Lauf; `load = false` im Voranschlag.
pub(crate) fn image_run(images: &RunImages, load: bool) -> ImageRun {
    let known: HashMap<i64, KnownImage> = images
        .entries
        .iter()
        .map(|e| {
            (
                e.url_id,
                KnownImage {
                    internal: e.internal,
                    svg: e.is_svg(),
                    size_bytes: e.size_bytes,
                    dimensions: e.dimensions,
                },
            )
        })
        .collect();
    ImageRun {
        loader: images.loader.clone().filter(|_| load),
        include_external: images.include_external,
        known: Arc::new(known),
    }
}

/// Bytes als Text, dezimal (`1,2 MB` bzw. `1.2 MB`).
fn size_text(bytes: u64, comma: bool) -> String {
    let (value, unit) = match bytes {
        0..1_000 => return format!("{bytes} B"),
        1_000..1_000_000 => (bytes / 100, "KB"),
        _ => (bytes / 100_000, "MB"),
    };
    let sep = if comma { ',' } else { '.' };
    format!("{}{sep}{} {unit}", value / 10, value % 10)
}

/// Zeile am Ende des Laufs (AI-026, „Ausgabe“), deutsch.
pub fn summary_de(s: &ImageStats) -> String {
    format!(
        "Bilder: {} geladen ({}), {} nicht verfügbar, {} übersprungen",
        s.loaded,
        size_text(s.bytes, true),
        s.unavailable,
        s.skipped
    )
}

/// Dieselbe Zeile, englisch.
pub fn summary_en(s: &ImageStats) -> String {
    format!(
        "Images: {} loaded ({}), {} unavailable, {} skipped",
        s.loaded,
        size_text(s.bytes, false),
        s.unavailable,
        s.skipped
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-026
    #[test]
    fn summary_names_loaded_unavailable_and_skipped() {
        let s = ImageStats {
            loaded: 3,
            bytes: 1_250_000,
            unavailable: 1,
            skipped: 2,
        };
        assert_eq!(
            summary_de(&s),
            "Bilder: 3 geladen (1,2 MB), 1 nicht verfügbar, 2 übersprungen"
        );
        assert_eq!(
            summary_en(&s),
            "Images: 3 loaded (1.2 MB), 1 unavailable, 2 skipped"
        );
    }
}
