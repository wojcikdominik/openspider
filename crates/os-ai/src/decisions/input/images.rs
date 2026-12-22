//! Aufbereitung eines geladenen Bildes für einen Anbieter (08 AI-026, AI-032; entscheidet K4-55, Variante (b)).
//!
//! Das Format bestimmen die ersten Bytes, nie der behauptete Medientyp. Vor dem Dekodieren werden Dateigröße, Maße laut
//! Dateikopf (höchstens 50 Megapixel, mindestens 10 px je Richtung) geprüft; danach wird jedes Bild probeweise dekodiert.
//! Gelingt das nicht, geht nichts an den Anbieter. Alles geschieht im Arbeitsspeicher.
use std::io::Cursor;

use image::codecs::{gif::GifDecoder, jpeg::JpegEncoder, webp::WebPDecoder};
use image::{
    imageops::FilterType, AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader,
};
use os_model::ai::AiStatus;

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
    animated: bool,
}

/// Reicht das JPEG bis zu seiner Endmarke (EOI)? Der Dekoder füllt fehlende Bilddaten auf und meldet ein abgeschnittenes
/// Bild deshalb nicht. Abgelaufen werden die Segmente, weil ein eingebettetes Vorschaubild eine eigene Endmarke hat.
fn jpeg_is_complete(bytes: &[u8]) -> bool {
    let mut i = 2;
    loop {
        // Marken beginnen mit 0xff; davor stehen nur Bilddaten (0xff 0x00, Neustartmarken) bzw. Füllbytes.
        while bytes.get(i).is_some_and(|b| *b != 0xff) {
            i += 1;
        }
        let Some(&marker) = bytes.get(i + 1) else {
            return false;
        };
        match marker {
            0xd9 => return true,
            0xff => i += 1,
            0x00 | 0x01 | 0xd0..=0xd8 => i += 2,
            _ => match (bytes.get(i + 2), bytes.get(i + 3)) {
                (Some(&hi), Some(&lo)) => i += 2 + usize::from(u16::from_be_bytes([hi, lo])),
                _ => return false,
            },
        }
    }
}

fn decode(bytes: &[u8], format: ImageFormat) -> Option<Decoded> {
    if format == ImageFormat::Jpeg && !jpeg_is_complete(bytes) {
        return None;
    }
    let animated = match format {
        ImageFormat::Gif => {
            GifDecoder::new(Cursor::new(bytes))
                .ok()?
                .into_frames()
                .take(2)
                .filter(Result::is_ok)
                .count()
                > 1
        }
        ImageFormat::WebP => WebPDecoder::new(Cursor::new(bytes)).ok()?.has_animation(),
        _ => false,
    };
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(Decoded { image, animated })
}

fn png(image: &DynamicImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .ok()?;
    Some(out)
}

/// JPEG mit Qualität 85 auf weißem Grund.
fn jpeg(image: &DynamicImage) -> Option<Vec<u8>> {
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
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .ok()?;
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
    let Decoded { image, animated } = decode(bytes, format).ok_or_else(unsupported)?;
    let size = (image.width(), image.height());
    let target = resized_dimensions(size.0, size.1, MAX_IMAGE_EDGE);
    let shrunk =
        (target != size).then(|| image.resize_exact(target.0, target.1, FilterType::Triangle));
    let current = shrunk.as_ref().unwrap_or(&image);
    let mut ready = if animated {
        ReadyImage {
            media_type: "image/png",
            bytes: png(current).ok_or_else(unsupported)?,
            dimensions: target,
        }
    } else {
        // Ein Format, das der Anbieter nicht annimmt, geht nicht hinaus – auch nicht nach einer Verkleinerung, die es
        // zufällig in PNG wandeln würde (sonst hinge der Status von der Bildgröße ab).
        if !provider_accepts(provider, media_type) {
            return Err(AiStatus::SkippedUnsupportedFormat);
        }
        match &shrunk {
            None => ReadyImage {
                media_type,
                bytes: bytes.to_vec(),
                dimensions: size,
            },
            Some(small) if format == ImageFormat::Jpeg => ReadyImage {
                media_type: "image/jpeg",
                bytes: jpeg(small).ok_or_else(unsupported)?,
                dimensions: target,
            },
            Some(small) => ReadyImage {
                media_type: "image/png",
                bytes: png(small).ok_or_else(unsupported)?,
                dimensions: target,
            },
        }
    };
    if base64_len(ready.bytes.len()) > max_base64 {
        ready.bytes = jpeg(current).ok_or_else(unsupported)?;
        ready.media_type = "image/jpeg";
        ready.dimensions = target;
        if base64_len(ready.bytes.len()) > max_base64 {
            return Err(AiStatus::SkippedImageTooLarge);
        }
    }
    Ok(ready)
}
