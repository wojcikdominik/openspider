//! M4-BILD: Aufbereitung geladener Bilder (08 AI-026, AI-032, K4-55), Bild-Tokens (AI-010) und der Wächter „kein eigener
//! Web-Abruf in os-ai“. Fixture: zur Laufzeit erzeugte Grafiken und `tests/fixtures/ai/site/images/`.
use image::codecs::gif::GifEncoder;
use image::{DynamicImage, Frame, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use os_ai::catalog::{Endpoint, PriceKey, PriceTable, ProviderLimitsFile};
use os_ai::decisions::input::image_dimensions;
use os_ai::decisions::input::images::{prepare_for_provider, provider_accepts};
use os_model::ai::AiStatus;

const MAX: u64 = 20 * 1024 * 1024;

fn gradient(w: u32, h: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
        Rgb([(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8])
    }))
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn gif(frames: u8, side: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        for i in 0..frames {
            let color = Rgba([i * 90, 40, 200, 255]);
            enc.encode_frame(Frame::new(RgbaImage::from_pixel(side, side, color)))
                .unwrap();
        }
    }
    out
}

/// PNG-Kopf mit Maßen, ohne Bilddaten.
fn png_head(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    out.extend(w.to_be_bytes());
    out.extend(h.to_be_bytes());
    out.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
    out
}

fn status(bytes: &[u8]) -> AiStatus {
    prepare_for_provider(bytes, "openai", MAX).unwrap_err()
}

// spec: AI-026
// spec: AI-032
// Gültige kleine Bilder gehen unverändert hinaus, mit dem Medientyp der Bytes.
#[test]
fn small_images_are_sent_unchanged_with_the_media_type_of_their_bytes() {
    for (format, media) in [
        (ImageFormat::Png, "image/png"),
        (ImageFormat::Jpeg, "image/jpeg"),
        (ImageFormat::WebP, "image/webp"),
        (ImageFormat::Gif, "image/gif"),
    ] {
        let bytes = encode(&gradient(120, 80), format);
        let ready = prepare_for_provider(&bytes, "openai", MAX).unwrap();
        assert_eq!(ready.media_type, media);
        assert_eq!(ready.bytes, bytes);
        assert_eq!(ready.dimensions, (120, 80));
    }
}

// spec: AI-026
// Nicht unterstützte Formate, Zählpixel, zu viele Pixel laut Kopf (ohne Dekodieren) und zu große Dateien.
#[test]
fn unsupported_too_small_and_too_large_images_get_their_status() {
    for bytes in [
        b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
        b"<!doctype html><title>Anmelden</title>".to_vec(),
        b"\0\0\0\x20ftypavif\0\0\0\0avifmif1".to_vec(),
        Vec::new(),
    ] {
        assert_eq!(status(&bytes), AiStatus::SkippedUnsupportedFormat);
    }
    assert_eq!(status(&gif(1, 1)), AiStatus::SkippedImageTooSmall);
    assert_eq!(
        status(&encode(&gradient(9, 400), ImageFormat::Png)),
        AiStatus::SkippedImageTooSmall
    );
    assert!(
        prepare_for_provider(&encode(&gradient(10, 10), ImageFormat::Png), "openai", MAX).is_ok()
    );
    assert_eq!(
        status(&png_head(20_000, 20_000)),
        AiStatus::SkippedImageTooLarge
    );
    let mut big = encode(&gradient(20, 20), ImageFormat::Png);
    big.resize(20 * 1024 * 1024 + 1, 0);
    assert_eq!(status(&big), AiStatus::SkippedImageTooLarge);
}

// spec: AI-026
// spec: AI-032
// K4-55 (b): nicht dekodierbar → nie gesendet, klein wie groß.
#[test]
fn undecodable_images_are_never_sent() {
    for (w, h) in [(800, 600), (3_000, 2_000)] {
        let mut bytes = encode(&gradient(w, h), ImageFormat::Jpeg);
        assert_eq!(image_dimensions(&bytes), Some((w, h)));
        bytes.truncate(700);
        assert_eq!(
            status(&bytes),
            AiStatus::SkippedUnsupportedFormat,
            "{w}x{h}"
        );
        assert_eq!(status(&png_head(w, h)), AiStatus::SkippedUnsupportedFormat);
    }
    for format in [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::WebP,
        ImageFormat::Gif,
    ] {
        let mut bytes = encode(&gradient(300, 200), format);
        bytes.truncate(bytes.len() * 3 / 4);
        assert_eq!(
            status(&bytes),
            AiStatus::SkippedUnsupportedFormat,
            "{format:?}"
        );
    }
}

// spec: AI-026
// Animiertes GIF → PNG des ersten Bildes, auch klein; ein statisches GIF geht nur bei Anbietern ohne GIF (Gemini) als PNG
// hinaus, sonst unverändert (Nachtrag 23.12.2026). Nicht dekodierbar bleibt `Skipped (unsupported format)`.
#[test]
fn gifs_become_png_when_animated_or_not_accepted_by_the_provider() {
    for provider in ["openai", "gemini"] {
        let ready = prepare_for_provider(&gif(3, 100), provider, MAX).unwrap();
        assert_eq!(ready.media_type, "image/png");
        assert_eq!(ready.dimensions, (100, 100));
        let first = image::load_from_memory(&ready.bytes).unwrap().to_rgba8();
        assert_eq!(first.get_pixel(5, 5)[0], 0, "erstes Bild");
    }
    let still = gif(1, 100);
    let kept = prepare_for_provider(&still, "openai", MAX).unwrap();
    assert_eq!((kept.media_type, &kept.bytes), ("image/gif", &still));
    let sent = prepare_for_provider(&still, "gemini", MAX).unwrap();
    assert_eq!(
        (sent.media_type, sent.dimensions),
        ("image/png", (100, 100))
    );
    assert_eq!(
        image::load_from_memory(&sent.bytes).unwrap().to_rgba8(),
        image::load_from_memory(&still).unwrap().to_rgba8(),
        "gleiche Pixel"
    );
    let large = encode(&gradient(2_100, 40), ImageFormat::Gif);
    let sent = prepare_for_provider(&large, "gemini", MAX).unwrap();
    assert_eq!(
        (sent.media_type, sent.dimensions),
        ("image/png", (2_048, 39))
    );
    assert_eq!(
        prepare_for_provider(&still[..still.len() / 2], "gemini", MAX).unwrap_err(),
        AiStatus::SkippedUnsupportedFormat
    );
    assert!(provider_accepts("anthropic", "image/gif"));
    assert!(!provider_accepts("gemini", "image/gif"));
}

// spec: AI-026
// spec: AI-032
// Verkleinerung auf 2.048 px mit angewandter EXIF-Drehung (Orientierung 6: 90° im Uhrzeigersinn).
#[test]
fn large_images_are_resized_after_applying_the_exif_orientation() {
    let plain = encode(&gradient(3_000, 2_000), ImageFormat::Jpeg);
    let ready = prepare_for_provider(&plain, "openai", MAX).unwrap();
    assert_eq!(
        (ready.media_type, ready.dimensions),
        ("image/jpeg", (2_048, 1_365))
    );
    assert_eq!(image_dimensions(&ready.bytes), Some((2_048, 1_365)));

    let mut exif =
        b"\xff\xe1\0\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0"
            .to_vec();
    let mut rotated = plain[..2].to_vec();
    rotated.append(&mut exif);
    rotated.extend_from_slice(&plain[2..]);
    let ready = prepare_for_provider(&rotated, "openai", MAX).unwrap();
    assert_eq!(ready.dimensions, (1_365, 2_048));
}

// spec: AI-026
// Base64 über der Grenze des Anbieters → einmal als JPEG auf weißem Grund; reicht das nicht, zu groß.
#[test]
fn an_image_over_the_provider_limit_is_recoded_once_as_jpeg_on_white() {
    let transparent = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 400, |x, y| {
        let noise = (x.wrapping_mul(7_919) ^ y.wrapping_mul(104_729)) as u8;
        Rgba([
            noise,
            noise.wrapping_mul(3),
            7,
            if x < 200 { 0 } else { 255 },
        ])
    }));
    let bytes = encode(&transparent, ImageFormat::Png);
    let limit = (bytes.len() as u64).div_ceil(3) * 4 - 4;
    let ready = prepare_for_provider(&bytes, "anthropic", limit).unwrap();
    assert_eq!(ready.media_type, "image/jpeg");
    let decoded = image::load_from_memory(&ready.bytes).unwrap().to_rgb8();
    assert!(
        decoded.get_pixel(20, 200).0.iter().all(|v| *v > 235),
        "weiß"
    );
    assert_eq!(
        prepare_for_provider(&bytes, "anthropic", 1_000).unwrap_err(),
        AiStatus::SkippedImageTooLarge
    );
    let limits = ProviderLimitsFile::bundled().unwrap();
    assert_eq!(limits.max_image_base64("anthropic"), 10_000_000);
    assert_eq!(limits.max_image_base64("openai"), 20 * 1024 * 1024);
}

// spec: AI-010
// Prüfwerte des Rasters 28/1/2.576/4.784 (Anthropic) und vorsichtiger Wert ohne Beleg (`gpt-6-luna`, K4-112).
#[test]
fn image_tokens_follow_the_grid_and_fall_back_to_the_cautious_value() {
    let table = PriceTable::bundled().unwrap();
    let entry = |p: &str, m: &str, e| table.get(&PriceKey::new(p, m, e)).unwrap();
    let haiku = entry("anthropic", "claude-haiku-5-5", Endpoint::Messages);
    let grid = haiku.image_tokens.clone().expect("belegt");
    for (dims, tokens) in [
        ((1_000, 1_000), 1_296),
        ((1_920, 1_080), 2_691),
        ((200, 200), 64),
        ((1_024, 1_024), 1_369),
        ((8_000, 8_000), 4_784),
    ] {
        assert_eq!(grid.tokens(dims), Some(tokens), "{dims:?}");
    }
    assert_eq!(haiku.rates(None).unwrap().image_token_estimate, 1_369);
    for e in [Endpoint::Decisions, Endpoint::Responses] {
        let luna = entry("openai", "gpt-6-luna", e);
        assert!(luna.image_tokens.is_none(), "nicht dokumentiert");
        assert_eq!(luna.rates(None).unwrap().image_token_estimate, 5_000);
    }
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

// spec: AI-026
// Wächter: `os-ai` hat keinen eigenen Web-Abruf. HTTP-Requests entstehen nur in den Dateien, die mit einem KI-Anbieter
// sprechen; Bilder kommen ausschließlich über `ImageLoader`. Eine neue Datei mit HTTP-Zugriff fällt hier auf.
#[test]
fn os_ai_has_no_web_fetch_of_its_own() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 40, "Quellen gefunden");
    let allowed = ["adapters/", "embeddings/", "http.rs"];
    for path in files {
        let name = path
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&path).unwrap();
        for word in [
            "HttpFetcher",
            "ProtectedFetcher",
            "FetchRequest",
            "TcpStream",
        ] {
            assert!(!text.contains(word), "{name}: Website-Abruf ({word})");
        }
        let http = text.contains(".send()") || text.contains("reqwest::get");
        if http {
            assert!(
                allowed.iter().any(|a| name.starts_with(a)),
                "{name}: HTTP-Request außerhalb der Anbieter-Adapter"
            );
        }
        if name.ends_with("/image.rs") || name.contains("input/") || name == "run/images.rs" {
            assert!(!text.contains("reqwest"), "{name}: Bildcode ohne HTTP");
        }
    }
}
