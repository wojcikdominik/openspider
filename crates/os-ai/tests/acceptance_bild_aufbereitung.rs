//! Unabhängige Abnahme von AI-026, „Größe und Format“ und „Aufbereitung“ (mit AI-032 und dem Nachtrag vom 23.12.2026):
//! was aus geladenen Bytes je Anbieter wird, ohne Netz. Dazu: Bilddaten in Debug-Ausgaben und die Bild-Tokens aus AI-010.
//! Alle Grafiken werden hier erzeugt.
// acceptance: independent

#[path = "../../os-app/tests/acceptance_bild_support/grafik.rs"]
mod grafik;

use grafik::*;
use image::codecs::jpeg::JpegEncoder;
use os_ai::adapters::openai_decisions::DecisionInput;
use os_ai::adapters::openai_responses::image::ImageSource;
use os_ai::catalog::{ImageTokens, ProviderLimitsFile};
use os_ai::decisions::input::images::{prepare_for_provider, ReadyImage};
use os_ai::decisions::input::{ImageData, SubjectData};
use os_ai::policy::{
    FieldSet, FieldValue, FieldValues, InputField, PreparedInput, RedactionSettings, Redactor,
};
use os_ai::provider::Input;
use os_ai::AiStatus;
use os_model::ai::hook::ImageBytes;

const ANBIETER: [&str; 5] = ["openai", "anthropic", "openrouter", "ollama", "gemini"];
const MIB: usize = 1024 * 1024;

fn grenze(anbieter: &str) -> u64 {
    ProviderLimitsFile::bundled()
        .expect("provider-limits.json")
        .max_image_base64(anbieter)
}

fn bereite(bytes: &[u8], anbieter: &str) -> Result<ReadyImage, AiStatus> {
    prepare_for_provider(bytes, anbieter, grenze(anbieter))
}

fn dekodiert(r: &ReadyImage) -> image::RgbaImage {
    let bild = image::load_from_memory(&r.bytes)
        .expect("gesendetes Bild ist lesbar")
        .to_rgba8();
    assert_eq!(bild.dimensions(), r.dimensions, "gemeldete Maße");
    bild
}

/// JPEG: linke Hälfte rot, rechte Hälfte blau.
fn jpeg(breite: u32, hoehe: u32) -> Vec<u8> {
    let bild = image::RgbImage::from_fn(breite, hoehe, |x, _| {
        if x < breite / 2 {
            image::Rgb([255, 0, 0])
        } else {
            image::Rgb([0, 0, 255])
        }
    });
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&bild)
        .unwrap();
    out
}

/// Fügt nach dem Anfang des JPEG einen APP1-Abschnitt ein.
fn mit_app1(jpeg: &[u8], daten: &[u8]) -> Vec<u8> {
    let mut out = jpeg[..2].to_vec();
    out.extend([0xFF, 0xE1]);
    out.extend(u16::try_from(daten.len() + 2).unwrap().to_be_bytes());
    out.extend(daten);
    out.extend(&jpeg[2..]);
    out
}

/// EXIF-Abschnitt nur mit der Drehung `wert`.
fn exif_drehung(wert: u16) -> Vec<u8> {
    let mut d = b"Exif\0\0II*\0".to_vec();
    d.extend(8u32.to_le_bytes());
    d.extend(1u16.to_le_bytes());
    d.extend(0x0112u16.to_le_bytes());
    d.extend(3u16.to_le_bytes());
    d.extend(1u32.to_le_bytes());
    d.extend(wert.to_le_bytes());
    d.extend([0; 6]);
    d
}

fn webp(breite: u32, hoehe: u32) -> Vec<u8> {
    let bild = image::RgbaImage::from_fn(breite, hoehe, |x, y| {
        image::Rgba([(x * 7) as u8, (y * 11) as u8, (x ^ y) as u8, 255])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(bild)
        .write_to(&mut out, image::ImageFormat::WebP)
        .unwrap();
    out.into_inner()
}

fn gekuerzt(b: &[u8], zehntel: usize) -> Vec<u8> {
    b[..b.len() * zehntel / 10].to_vec()
}

// spec: AI-026
// „Das Format bestimmen die ersten Bytes …: JPEG, PNG, GIF, WebP; alles andere (SVG, AVIF, HEIC, ICO, HTML einer
// Anmeldeseite) ist nicht unterstützt.“
#[test]
fn andere_formate_sind_nicht_unterstuetzt() {
    let faelle: [(&str, Vec<u8>); 10] = [
        ("leer", vec![]),
        ("drei Bytes", vec![0xFF, 0xD8, 0xFF]),
        ("HTML", b"<!doctype html><title>Anmelden</title>".to_vec()),
        (
            "SVG",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
        ),
        ("AVIF", b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf".to_vec()),
        ("HEIC", b"\0\0\0\x1cftypheic\0\0\0\0heicmif1".to_vec()),
        ("ICO", vec![0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0]),
        ("BMP", b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec()),
        ("TIFF", b"II*\0\x08\0\0\0\0\0".to_vec()),
        ("RIFF ohne WebP", b"RIFF\x24\0\0\0WAVEfmt ".to_vec()),
    ];
    for (name, bytes) in &faelle {
        for a in ANBIETER {
            assert_eq!(
                bereite(bytes, a),
                Err(AiStatus::SkippedUnsupportedFormat),
                "{name} für {a}"
            );
        }
    }
}

// spec: AI-026
// spec: AI-032
// „Abgeschnittenes JPEG 800 × 600 und eines mit Kopf 3.000 × 2.000 → beide Skipped (unsupported format)“, „auch für
// kleine Bilder“; dasselbe für die anderen drei Formate und für ein JPEG mit eingebettetem Vorschaubild.
#[test]
fn abgeschnittene_bilder_gehen_nie_hinaus() {
    let vorschau = {
        let mut d = b"Vorschau\0".to_vec();
        d.extend(jpeg(32, 24));
        mit_app1(&jpeg(800, 600), &d)
    };
    let ganz: [(&str, Vec<u8>); 7] = [
        ("JPEG 800 × 600", jpeg(800, 600)),
        ("JPEG 3.000 × 2.000", jpeg(3_000, 2_000)),
        ("JPEG mit Vorschaubild", vorschau),
        ("JPEG 24 × 24", jpeg(24, 24)),
        ("PNG", png(200, 100, [1, 2, 3])),
        ("GIF", gif(120, 80, &[1])),
        ("WebP", webp(90, 70)),
    ];
    let mut falsch = Vec::new();
    for (name, bytes) in &ganz {
        assert!(bereite(bytes, "openai").is_ok(), "Voraussetzung: {name}");
        for zehntel in [6, 9] {
            let r = bereite(&gekuerzt(bytes, zehntel), "openai");
            if r != Err(AiStatus::SkippedUnsupportedFormat) {
                falsch.push(format!("{name}, {zehntel}0 %: {r:?}"));
            }
        }
    }
    assert!(falsch.is_empty(), "{}", falsch.join("\n"));
}

// spec: AI-026
// „Bilder bis 2.048 px längster Kante werden unverändert gesendet“ (AI-032), der Medientyp folgt den Bytes.
#[test]
fn kleine_statische_bilder_bleiben_unveraendert() {
    for (art, bytes) in [
        ("image/png", png(40, 30, [1, 2, 3])),
        ("image/jpeg", jpeg(64, 48)),
        ("image/webp", webp(40, 30)),
    ] {
        for a in ANBIETER {
            let r = bereite(&bytes, a).unwrap_or_else(|s| panic!("{art} für {a}: {s}"));
            assert_eq!((r.media_type, &r.bytes), (art, &bytes), "{a}");
        }
    }
}

// spec: AI-026
// Nachtrag 23.12.2026, Punkt 1: „GIF bei Anbietern ohne GIF-Unterstützung (heute Gemini): Statische wie animierte GIFs
// gehen als PNG hinaus.“ (Beim Schreiben dieses Tests noch nicht gebaut.)
#[test]
fn statisches_gif_geht_bei_gemini_als_png_hinaus() {
    let klein = bereite(&gif(60, 40, &[1]), "gemini").expect("klein");
    assert_eq!(
        (klein.media_type, klein.dimensions),
        ("image/png", (60, 40))
    );
    assert!(dekodiert(&klein).pixels().all(|p| p.0 == [255, 0, 0, 255]));
    let gross = bereite(&gif(2_100, 20, &[2]), "gemini").expect("groß");
    assert_eq!(gross.media_type, "image/png");
    assert_eq!(gross.dimensions.0, 2_048);
}

// spec: AI-026
// „Animierte GIF und WebP werden unabhängig von der Größe als PNG des ersten Bildes gesendet.“
#[test]
fn animierte_bilder_gehen_als_png_des_ersten_bildes_hinaus() {
    let webp = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("ai")
            .join("bild-acceptance")
            .join("animiert.webp"),
    )
    .unwrap();
    for a in ANBIETER {
        for (name, bytes, groesse) in [
            ("GIF", gif(100, 100, &[1, 2, 3]), (100, 100)),
            ("WebP", webp.clone(), (40, 30)),
        ] {
            let r = bereite(&bytes, a).unwrap_or_else(|s| panic!("{name} für {a}: {s}"));
            assert_eq!((r.media_type, r.dimensions), ("image/png", groesse), "{a}");
            for p in dekodiert(&r).pixels() {
                assert!(p.0[0] > 240 && p.0[1] < 15 && p.0[2] < 15, "{name}: {p:?}");
            }
        }
    }
}

// spec: AI-026
// „OpenAI nimmt animierte GIF nicht an“: Ein animiertes GIF, das im zweiten Bild abbricht, darf nicht als GIF hinausgehen
// – entweder das PNG des ersten Bildes oder gar nichts.
#[test]
fn abgebrochene_animation_geht_nicht_als_gif_hinaus() {
    let ganz = gif(100, 100, &[1, 2]);
    let halb = &ganz[..ganz.len() * 3 / 4];
    match bereite(halb, "openai") {
        Ok(r) => assert_eq!(r.media_type, "image/png", "{r:?}"),
        Err(s) => assert_eq!(s, AiStatus::SkippedUnsupportedFormat),
    }
}

// spec: AI-026
// „Kleiner als 10 px in einer Richtung gilt als Zählpixel.“
#[test]
fn zaehlpixel_grenze_liegt_bei_zehn_pixeln() {
    for (b, h, klein) in [
        (1, 1, true),
        (9, 300, true),
        (300, 9, true),
        (10, 10, false),
        (10, 300, false),
    ] {
        let r = bereite(&png(b, h, [5, 5, 5]), "openai");
        assert_eq!(
            r.as_ref().err(),
            klein.then_some(&AiStatus::SkippedImageTooSmall),
            "{b} × {h}"
        );
    }
    assert_eq!(
        bereite(&gif(1, 1, &[1]), "openai"),
        Err(AiStatus::SkippedImageTooSmall)
    );
}

// spec: AI-026
// „Höchstens 50 Megapixel laut Dateikopf, geprüft vor dem Dekodieren“; „Höchstens 20 MiB“.
#[test]
fn megapixel_und_dateigroesse_haben_feste_grenzen() {
    let zu_gross = Err(AiStatus::SkippedImageTooLarge);
    for (name, bytes) in [
        ("PNG 20.000 × 20.000", png_kopf(20_000, 20_000)),
        ("PNG 10.000 × 5.001", png_kopf(10_000, 5_001)),
        (
            "PNG mit größten Maßen",
            png_kopf(i32::MAX as u32, i32::MAX as u32),
        ),
        ("WebP 16.000 × 16.000", webp_kopf(16_000, 16_000)),
    ] {
        assert_eq!(bereite(&bytes, "openai"), zu_gross, "{name}");
    }
    // Genau 50 Megapixel sind erlaubt; hier fehlen nur die Bilddaten.
    assert_eq!(
        bereite(&png_kopf(10_000, 5_000), "openai"),
        Err(AiStatus::SkippedUnsupportedFormat)
    );
    let ballast = vec![7u8; 20 * MIB];
    assert_eq!(
        bereite(&png_mit(20, 20, [1, 1, 1], &ballast), "openai"),
        zu_gross
    );
}

// spec: AI-026
// spec: AI-032
// „Verkleinerung … auf 2.048 px längste Kante mit angewandter EXIF-Drehung“; 3.000 × 2.000 → 2.048 × 1.365.
#[test]
fn grosse_bilder_werden_verkleinert_und_gedreht() {
    let r = bereite(&jpeg(3_000, 2_000), "openai").unwrap();
    assert_eq!((r.media_type, r.dimensions), ("image/jpeg", (2_048, 1_365)));
    dekodiert(&r);
    let r = bereite(&png(2_049, 100, [3, 3, 3]), "openai").unwrap();
    assert_eq!((r.media_type, r.dimensions.0), ("image/png", 2_048));

    // Drehung 6: Die linke Seite der Datei ist im angezeigten Bild oben.
    let gedreht = mit_app1(&jpeg(3_000, 1_500), &exif_drehung(6));
    let r = bereite(&gedreht, "openai").unwrap();
    assert_eq!(r.dimensions, (1_024, 2_048));
    let bild = dekodiert(&r);
    let (oben, unten) = (bild.get_pixel(500, 200).0, bild.get_pixel(500, 1_800).0);
    assert!(oben[0] > 200 && oben[2] < 60, "oben rot: {oben:?}");
    assert!(unten[2] > 200 && unten[0] < 60, "unten blau: {unten:?}");
}

// spec: AI-026
// „Ist das Ergebnis Base64-kodiert größer als die Grenze max_image_base64_bytes des Anbieters (Anthropic: 10 MB …; ohne
// Eintrag 20 MiB), wird es einmal als JPEG mit Qualität 85 auf weißem Grund neu kodiert; reicht das nicht, Skipped
// (image too large).“
#[test]
fn base64_grenze_des_anbieters_fuehrt_zu_jpeg_auf_weiss() {
    assert_eq!(grenze("anthropic"), 10_000_000);
    assert_eq!(grenze("openai"), 20 * 1024 * 1024);
    let mit_ballast = |n: usize| png_alpha(100, 80, [0, 0, 0, 0], Some(&vec![7u8; n]));
    for (anbieter, passt, zu_viel) in [
        ("anthropic", 7_400_000, 7_600_000),
        ("openai", 15_600_000, 15_800_000),
    ] {
        let bytes = mit_ballast(passt);
        let r = bereite(&bytes, anbieter).unwrap();
        assert_eq!(r.media_type, "image/png", "{anbieter}");
        assert!(r.bytes == bytes, "{anbieter}: unverändert");
        let r = bereite(&mit_ballast(zu_viel), anbieter).unwrap();
        assert_eq!((r.media_type, r.dimensions), ("image/jpeg", (100, 80)));
        assert!(
            dekodiert(&r)
                .pixels()
                .all(|p| p.0[..3].iter().all(|c| *c > 250)),
            "{anbieter}: weißer Grund"
        );
    }
    assert_eq!(
        prepare_for_provider(&png(300, 300, [1, 2, 3]), "openai", 100),
        Err(AiStatus::SkippedImageTooLarge)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Debug-Ausgaben

const MARKE: &[u8] = b"MARK-IMG-026";

/// Enthält der Debug-Text die Marke, eine ihrer Base64-Formen oder die Bytes als Zahlenliste?
fn verraet(text: &str) -> bool {
    let zahlen = MARKE
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    text.contains(&zahlen) || spuren(MARKE).iter().any(|s| enthaelt(text.as_bytes(), s))
}

// spec: AI-026
// „nicht in … Protokoll, Log oder Absturzbericht“: Die Typen des Laders zeigen in `Debug` keine Bilddaten.
#[test]
fn debug_der_geladenen_bilder_zeigt_keinen_inhalt() {
    let bytes = png_mit(40, 30, [1, 2, 3], MARKE);
    assert!(verraet(&format!("{bytes:?}")), "Gegenprobe");
    assert!(verraet(&base64(&bytes)), "Gegenprobe");
    let fertig = bereite(&bytes, "openai").unwrap();
    assert!(!verraet(&format!("{fertig:?}")));
    assert!(!verraet(&format!("{:?}", ImageBytes(bytes))));
}

// spec: AI-026
// Dasselbe für den weiteren Weg eines Bildes bis zum Anbieter: Jeder Typ mit Bilddaten, dessen `Debug` den Inhalt zeigt,
// schreibt ihn über `{:?}`, `tracing` oder die Meldung einer Panik in Log und Absturzbericht.
#[test]
fn debug_der_eingaben_an_den_anbieter_zeigt_keinen_inhalt() {
    let bytes = png_mit(40, 30, [1, 2, 3], MARKE);
    let b64 = base64(&bytes);
    let mut werte = FieldValues::new();
    werte.insert(
        InputField::Image,
        FieldValue::Image {
            media_type: "image/png".into(),
            base64: b64.clone(),
        },
    );
    let vorbereitet = PreparedInput::new(
        &werte,
        &FieldSet::from_ids(["image"]).unwrap(),
        &Redactor::new(RedactionSettings::off()),
    );
    let quelle = ImageSource::Bytes {
        media_type: None,
        bytes: bytes.clone(),
    };
    let daten = SubjectData {
        image: Some(ImageData {
            media_type: None,
            bytes: bytes.clone(),
        }),
        ..SubjectData::default()
    };
    let texte = [
        ("FieldValues", format!("{werte:?}")),
        ("PreparedInput", format!("{vorbereitet:?}")),
        ("ImageSource", format!("{quelle:?}")),
        (
            "DecisionInput",
            format!(
                "{:?}",
                DecisionInput::with_images(None, vec![quelle]).unwrap()
            ),
        ),
        (
            "Input",
            format!(
                "{:?}",
                Input::Image {
                    media_type: "image/png".into(),
                    base64: b64,
                }
            ),
        ),
        ("SubjectData", format!("{daten:?}")),
    ];
    let offen: Vec<&str> = texte
        .iter()
        .filter(|(_, t)| verraet(t))
        .map(|(n, _)| *n)
        .collect();
    assert!(offen.is_empty(), "Debug zeigt Bilddaten: {offen:?}");
}

// spec: AI-004
// spec: AI-026
// „der Adapter … ruft selbst keine Website ab“ (Test mit Bildeingabe als URL → Fehler ohne Verbindung).
#[test]
fn eine_bildadresse_ist_keine_eingabe_des_adapters() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let url = format!("http://{}/a.png", l.local_addr().unwrap());
    let r = DecisionInput::with_images(None, vec![ImageSource::DataUrl(url)]);
    assert!(r.is_err());
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(l.accept().is_err(), "keine Verbindung");
}

// ---------------------------------------------------------------------------------------------------------------
// Bild-Tokens

// spec: AI-010
// spec: AI-012
// „image_tokens = 28/1/2.576/4.784: Bild 1.000 × 1.000 → 1.296; 1.920 × 1.080 → 2.691; 200 × 200 → 64 Tokens“; ohne
// bekannte Maße 1.024 × 1.024 → 1.369 (37 × 37); höchstens `max_tokens`. Nachtrag 23.12.2026, Punkt 6: Objekt oder feste
// Zahl je Bild.
#[test]
fn bild_tokens_nach_raster_oder_als_feste_zahl() {
    let raster: ImageTokens = serde_json::from_value(serde_json::json!({
        "patch_px": 28, "factor": 1, "max_edge_px": 2576, "max_tokens": 4784,
        "source_url": "https://example.test/", "verified_at": "2026-12-22",
    }))
    .unwrap();
    for (groesse, soll) in [
        ((1_000, 1_000), 1_296),
        ((1_920, 1_080), 2_691),
        ((200, 200), 64),
        ((1_024, 1_024), 1_369),
        ((8_000, 8_000), 4_784),
    ] {
        assert_eq!(raster.tokens(groesse), Some(soll), "{groesse:?}");
    }
    let fest: ImageTokens = serde_json::from_value(serde_json::json!(1120)).unwrap();
    assert_eq!(fest.tokens((10, 10)), Some(1_120));
    assert_eq!(fest.tokens((2_000, 2_000)), Some(1_120));
}
