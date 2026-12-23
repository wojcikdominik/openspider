//! Aufbereitung eines geladenen Bildes für einen Anbieter (08 AI-026, AI-032; entscheidet K4-55, Variante (b)).
//!
//! Das Format bestimmen die ersten Bytes, nie der behauptete Medientyp. Vor dem Dekodieren werden Dateigröße, Maße laut
//! Dateikopf (höchstens 50 Megapixel, mindestens 10 px je Richtung) geprüft; danach wird jedes Bild probeweise dekodiert.
//! Gelingt das nicht, geht nichts an den Anbieter. Metadaten entfallen ([`image_blocks`]). Alles geschieht im Arbeitsspeicher.
use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{PngDecoder, PngEncoder};
use image::codecs::webp::WebPDecoder;
use image::{
    imageops::FilterType, metadata::Orientation, AnimationDecoder, DynamicImage, ImageDecoder,
    ImageEncoder, ImageFormat, ImageReader,
};
use os_model::ai::AiStatus;

use super::image_blocks::{self, Blocks};
use super::{image_dimensions, resized_dimensions, MAX_IMAGE_EDGE};
use crate::adapters::openai_responses::image::{sniff_media_type, MAX_IMAGE_BYTES};

/// Höchste Pixelzahl laut Dateikopf (AI-026): 50 Megapixel.
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;
/// Kleinste Kante; darunter gilt ein Bild als Zählpixel (AI-026).
pub const MIN_IMAGE_EDGE: u32 = 10;
/// JPEG-Qualität bei Neukodierung (AI-026, AI-032).
const JPEG_QUALITY: u8 = 85;

/// Sendefertiges Bild. `Debug` zeigt nie Inhalt.
#[derive(Clone, PartialEq, Eq)]
pub struct ReadyImage {
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
    /// Maße der gesendeten Bytes (Grundlage der Bild-Tokens, AI-012).
    pub dimensions: (u32, u32),
}

impl std::fmt::Debug for ReadyImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadyImage")
            .field("media_type", &self.media_type)
            .field("bytes", &self.bytes.len())
            .field("dimensions", &self.dimensions)
            .finish()
    }
}

/// Nimmt der Anbieter den Medientyp an? Gemini nimmt kein GIF (AI-007); die übrigen nehmen JPEG, PNG, GIF und WebP.
pub fn provider_accepts(provider: &str, media_type: &str) -> bool {
    match provider {
        crate::adapters::gemini::PROVIDER_ID => crate::adapters::gemini::accepts_image(media_type),
        _ => crate::adapters::openai_responses::image::SUPPORTED_MEDIA_TYPES.contains(&media_type),
    }
}

/// Länge der Base64-Form von `bytes` Bytes.
fn base64_len(bytes: usize) -> u64 {
    u64::try_from(bytes.div_ceil(3))
        .unwrap_or(u64::MAX)
        .saturating_mul(4)
}

struct Decoded {
    image: DynamicImage,
    /// Eine Drehung aus den Metadaten ist angewandt; die Datei selbst zeigt das Bild gedreht.
    turned: bool,
    /// Farbprofil für RGB; andere passen nicht zu den neu kodierten Bildpunkten.
    profile: Option<Vec<u8>>,
}

fn decode_with(mut decoder: impl ImageDecoder) -> Option<Decoded> {
    let orientation = decoder.orientation().ok()?;
    let profile = decoder
        .icc_profile()
        .ok()
        .flatten()
        .filter(|p| p.get(16..20) == Some(b"RGB "));
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(Decoded {
        image,
        turned: orientation != Orientation::NoTransforms,
        profile,
    })
}

/// Dekodiert das Bild, bei Animationen das erste (Nachtrag 23.12.2026, Punkte 9 und 10).
fn decode(bytes: &[u8], format: ImageFormat, blocks: Option<&Blocks>) -> Option<Decoded> {
    match format {
        // Der Dekoder füllt fehlende Bilddaten auf und meldet ein abgeschnittenes JPEG deshalb nicht.
        ImageFormat::Jpeg => {
            blocks?;
        }
        ImageFormat::Png if blocks.is_some_and(|b| b.separate_default_image) => {
            let decoder =
                PngDecoder::with_limits(Cursor::new(bytes), image::Limits::default()).ok()?;
            let frame = decoder.apng().ok()?.into_frames().next()?.ok()?;
            return Some(Decoded {
                image: DynamicImage::ImageRgba8(frame.into_buffer()),
                turned: false,
                profile: None,
            });
        }
        ImageFormat::WebP => {
            if let Some(first) = image_blocks::webp_first_frame(bytes) {
                return decode_with(WebPDecoder::new(Cursor::new(first)).ok()?);
            }
        }
        _ => {}
    }
    let reader = ImageReader::with_format(Cursor::new(bytes), format);
    decode_with(reader.into_decoder().ok()?)
}

fn png(image: &DynamicImage, profile: Option<&Vec<u8>>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = PngEncoder::new(&mut out);
    if let Some(p) = profile.filter(|_| image.color().has_color()) {
        encoder.set_icc_profile(p.clone()).ok()?;
    }
    image.write_with_encoder(encoder).ok()?;
    Some(out)
}

/// JPEG mit Qualität 85 auf weißem Grund.
fn jpeg(image: &DynamicImage, profile: Option<&Vec<u8>>) -> Option<Vec<u8>> {
    let mut rgb = image::RgbImage::new(image.width(), image.height());
    if image.color().has_alpha() {
        for (to, from) in rgb.pixels_mut().zip(image.to_rgba8().pixels()) {
            let a = u32::from(from[3]);
            for i in 0..3 {
                let v = (u32::from(from[i]) * a + 255 * (255 - a) + 127) / 255;
                to[i] = u8::try_from(v).unwrap_or(u8::MAX);
            }
        }
    } else {
        rgb = image.to_rgb8();
    }
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    if let Some(p) = profile.filter(|_| image.color().has_color()) {
        encoder.set_icc_profile(p.clone()).ok()?;
    }
    encoder.encode_image(&rgb).ok()?;
    Some(out)
}

/// Bereitet geladene Bytes für `provider` auf; `max_base64` ist dessen Grenze der Base64-Länge
/// (`ProviderLimitsFile::max_image_base64`). Fehler: Status des Eintrags, ohne Request.
pub fn prepare_for_provider(
    bytes: &[u8],
    provider: &str,
    max_base64: u64,
) -> Result<ReadyImage, AiStatus> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_IMAGE_BYTES {
        return Err(AiStatus::SkippedImageTooLarge);
    }
    let media_type = sniff_media_type(bytes).ok_or(AiStatus::SkippedUnsupportedFormat)?;
    let (width, height) = image_dimensions(bytes).ok_or(AiStatus::SkippedUnsupportedFormat)?;
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err(AiStatus::SkippedImageTooLarge);
    }
    if width < MIN_IMAGE_EDGE || height < MIN_IMAGE_EDGE {
        return Err(AiStatus::SkippedImageTooSmall);
    }
    let format = match media_type {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        _ => ImageFormat::WebP,
    };
    let unsupported = || AiStatus::SkippedUnsupportedFormat;
    let blocks = image_blocks::read(bytes, format);
    let decoded = decode(bytes, format, blocks.as_ref()).ok_or_else(unsupported)?;
    let (image, profile) = (decoded.image, decoded.profile.as_ref());
    let size = (image.width(), image.height());
    let target = resized_dimensions(size.0, size.1, MAX_IMAGE_EDGE);
    let shrunk =
        (target != size).then(|| image.resize_exact(target.0, target.1, FilterType::Triangle));
    let current = shrunk.as_ref().unwrap_or(&image);
    // Unverändert bis auf die Metadaten geht nur hinaus, was weder verkleinert noch gedreht noch animiert ist und der
    // Anbieter annimmt (Gemini: kein GIF). Ist der Aufbau der Datei nicht lesbar, wird neu kodiert, damit keine Metadaten
    // mitgehen (AI-026, Nachtrag 23.12.2026).
    let as_is = blocks.filter(|b| {
        shrunk.is_none() && !decoded.turned && !b.animated && provider_accepts(provider, media_type)
    });
    let mut ready = match as_is {
        Some(blocks) => ReadyImage {
            media_type,
            bytes: blocks.assemble(bytes),
            dimensions: size,
        },
        None if format == ImageFormat::Jpeg => ReadyImage {
            media_type: "image/jpeg",
            bytes: jpeg(current, profile).ok_or_else(unsupported)?,
            dimensions: target,
        },
        None => ReadyImage {
            media_type: "image/png",
            bytes: png(current, profile).ok_or_else(unsupported)?,
            dimensions: target,
        },
    };
    if base64_len(ready.bytes.len()) > max_base64 {
        ready.bytes = jpeg(current, profile).ok_or_else(unsupported)?;
        ready.media_type = "image/jpeg";
        ready.dimensions = target;
        if base64_len(ready.bytes.len()) > max_base64 {
            return Err(AiStatus::SkippedImageTooLarge);
        }
    }
    Ok(ready)
}
