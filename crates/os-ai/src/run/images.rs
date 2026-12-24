//! Bilder im Laufrahmen (08 AI-026, AI-030 und AI-056, Nachtrag 22.12.2026; M4-BILD): Einträge je eindeutigem Paar
//! (Bild-URL, Alt-Text) aus den Angaben der Crawl-Datei und die Zusammenfassung der Bildabrufe eines Laufs.
//!
//! `os-ai` ruft keine Website ab: Bytes liefert der Lader in [`RunImages::loader`] (`os_engine::ai_images`), Einträge und
//! Kontext der Leser der Engine. Ohne [`RunImages`] kann ein Aufrufer keine Bilder laden; dann laufen Bildfragen nicht und
//! der Lauf meldet sie ([`super::job::RunNotice::ImageUnsupported`]).
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, Weak};

use os_model::ai::hook::{
    ImageAiFields, ImageBytes, ImageLease, ImageLeaseFuture, ImageLoad, ImageLoadError,
    ImageLoader, RunImages,
};
use os_model::ai::AiStatus;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::decisions::exec::{ImageRun, ImageStats, KnownImage, RunItem, MAX_LIVE_IMAGES};
use crate::decisions::input::images::{prepare_for_provider, ReadyImage};
use crate::decisions::input::SubjectData;

/// Bild im Speicher mit seinem Platz; frei, sobald der letzte Verbraucher es verwirft.
struct Held {
    bytes: Arc<ImageBytes>,
    _slot: OwnedSemaphorePermit,
}

#[derive(Default)]
enum Known {
    #[default]
    Never,
    Loaded(Weak<Held>),
    Failed(ImageLoadError),
}

#[derive(Default)]
struct Entry {
    /// Wer lädt, hält das Tor; ein zweiter Verbraucher derselben Adresse wartet und erhält dasselbe Bild.
    gate: tokio::sync::Mutex<Known>,
}

/// Gemeinsamer Bildspeicher der KI-Aufgaben auf einer Crawl-Datei (AI-026): höchstens [`MAX_LIVE_IMAGES`] Bilder zugleich,
/// ein Abruf, solange ein Verbraucher das Bild noch hält, und ein Fehlschlag wird nicht wiederholt. Fragen und
/// Vorschläge, die gleichzeitig laufen, benutzen dieselbe Instanz. Verwerfen einer Zukunft bricht ihren Abruf ab.
pub struct SharedImages {
    loader: Arc<dyn ImageLoader>,
    slots: Arc<Semaphore>,
    /// Je Adresse und Zusage für fremde Hosts: Ein Verbraucher ohne Einwilligung erhält nie das Bild, das ein anderer von
    /// einem fremden Host bekommen hat (AI-018).
    entries: Mutex<HashMap<(String, bool), Arc<Entry>>>,
    /// Höchstens ein Bild wird gleichzeitig dekodiert (Speicherspitze).
    decoding: Arc<Mutex<()>>,
}

impl std::fmt::Debug for SharedImages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedImages")
            .field("free", &self.slots.available_permits())
            .finish_non_exhaustive()
    }
}

/// Sendefertiges Bild; belegt seinen Platz bis zum Verwerfen.
pub struct ReadyLease {
    pub image: ReadyImage,
    /// Größe der geladenen Datei.
    pub loaded_bytes: u64,
    _hold: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

/// Warum ein Bild nicht gesendet werden kann (AI-020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageRefusal {
    NotLoaded(ImageLoadError),
    /// Geladen, aber für den Anbieter nicht verwendbar; mit der geladenen Größe.
    NotUsable(AiStatus, u64),
}

impl ImageRefusal {
    /// Statuswert und Detailgrund (`status_detail`).
    pub fn status(&self) -> (AiStatus, Option<String>) {
        match self {
            Self::NotLoaded(ImageLoadError::TooLarge) => (AiStatus::SkippedImageTooLarge, None),
            Self::NotLoaded(e) => (AiStatus::SkippedImageUnavailable, e.detail()),
            Self::NotUsable(status, _) => (status.clone(), None),
        }
    }
}

impl SharedImages {
    pub fn new(loader: Arc<dyn ImageLoader>) -> Self {
        Self {
            loader,
            slots: Arc::new(Semaphore::new(MAX_LIVE_IMAGES)),
            entries: Mutex::default(),
            decoding: Arc::default(),
        }
    }

    /// Lädt das Bild und bereitet es für `provider` auf (AI-026); `foreign_redirects` wie [`ImageLoader::load_following`].
    pub async fn ready(
        &self,
        url: &str,
        foreign_redirects: bool,
        provider: &str,
        max_base64: u64,
    ) -> Result<ReadyLease, ImageRefusal> {
        let lease = self
            .lease(url, foreign_redirects)
            .await
            .map_err(ImageRefusal::NotLoaded)?;
        let loaded_bytes = lease.bytes.0.len() as u64;
        let image = prepared(&lease, &self.decoding, provider, max_base64)
            .await
            .map_err(|status| ImageRefusal::NotUsable(status, loaded_bytes))?;
        Ok(ReadyLease {
            image,
            loaded_bytes,
            _hold: lease.hold,
        })
    }
}

/// Bereitet ein geladenes Bild für `provider` auf; über `decoding` wird höchstens eines gleichzeitig dekodiert.
pub(crate) async fn prepared(
    lease: &ImageLease,
    decoding: &Arc<Mutex<()>>,
    provider: &str,
    max_base64: u64,
) -> Result<ReadyImage, AiStatus> {
    let (bytes, decoding, provider) = (lease.bytes.clone(), decoding.clone(), provider.to_string());
    tokio::task::spawn_blocking(move || {
        let _one = decoding.lock().unwrap_or_else(|p| p.into_inner());
        prepare_for_provider(&bytes.0, &provider, max_base64)
    })
    .await
    // Ein Absturz des Dekoders gilt als nicht dekodierbar.
    .unwrap_or(Err(AiStatus::SkippedUnsupportedFormat))
}

impl ImageLoader for SharedImages {
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a> {
        self.load_following(url, false)
    }

    fn load_following<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLoad<'a> {
        Box::pin(async move { Ok((*self.lease(url, foreign_redirects).await?.bytes).clone()) })
    }

    fn lease<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLeaseFuture<'a> {
        Box::pin(async move {
            let entry = self
                .entries
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .entry((url.to_string(), foreign_redirects))
                .or_default()
                .clone();
            let mut known = entry.gate.lock().await;
            let held = match &*known {
                Known::Failed(e) => return Err(*e),
                Known::Loaded(weak) => weak.upgrade(),
                Known::Never => None,
            };
            let held = match held {
                Some(held) => held,
                None => {
                    let slot = self
                        .slots
                        .clone()
                        .acquire_owned()
                        .await
                        .map_err(|_| ImageLoadError::Connection)?;
                    match self.loader.load_following(url, foreign_redirects).await {
                        Ok(bytes) => {
                            let held = Arc::new(Held {
                                bytes: Arc::new(bytes),
                                _slot: slot,
                            });
                            *known = Known::Loaded(Arc::downgrade(&held));
                            held
                        }
                        Err(e) => {
                            *known = Known::Failed(e);
                            return Err(e);
                        }
                    }
                }
            };
            Ok(ImageLease {
                bytes: held.bytes.clone(),
                hold: Some(held),
            })
        })
    }
}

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
