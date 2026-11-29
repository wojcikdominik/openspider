//! Platzhalter von M4-D01 für Kriterien, die erst spätere Pakete prüfbar machen (Plan M4, E4; Auflösung durch
//! die genannten Pakete, Testinhalt dann unverändert übernehmen). Die Datei heißt nicht
//! `pending_m4_d01.rs`, weil `owns` von D01 nur `crates/os-ai/tests/decisions_*.rs` umfasst (Bericht d01).

// spec: AI-032 [M4]
// Kriterium (AI-032): Bild 3.000 × 2.000 px → gesendetes Bild 2.048 × 1.365 px; der Cache-Schlüssel basiert auf den
// gesendeten Bytes. Ersetzt den D01-Platzhalter (Rumpf `unimplemented!`, M4.md E4, Nachtrag 28.11.2026; M4-N01 A1):
// JPEG und PNG mit 3.000 × 2.000 px werden mit dem Bilddekoder `image` erzeugt, ohne eigenen Resizer aufbereitet.
#[test]
fn big_image_is_resized_before_sending() {
    use os_ai::cache::input_hash;
    use os_ai::decisions::format::parse_value;
    use os_ai::decisions::input::{
        build_values, image_dimensions, prepare_image, ImageData, SubjectData,
    };
    use os_ai::provider::Input;

    fn encoded(format: image::ImageFormat) -> Vec<u8> {
        let img = image::RgbImage::from_fn(3_000, 2_000, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), format)
            .unwrap();
        out
    }
    fn decode_base64(text: &str) -> Vec<u8> {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let mut acc = 0u32;
        let mut bits = 0;
        for b in text.bytes().filter(|b| *b != b'=') {
            let v = ALPHABET.iter().position(|a| *a == b).unwrap() as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
        out
    }

    let question = parse_value(&serde_json::json!({
        "id": "n01-big-image",
        "version": "1.0.0",
        "name": "Big Image",
        "type": "predicate",
        "instructions": "The image shows a product.",
        "subject": "image",
        "inputs": ["image"]
    }))
    .unwrap();
    for (format, media_type) in [
        (image::ImageFormat::Jpeg, "image/jpeg"),
        (image::ImageFormat::Png, "image/png"),
    ] {
        let original = encoded(format);
        assert_eq!(image_dimensions(&original), Some((3_000, 2_000)));
        let data = ImageData {
            media_type: Some(media_type.into()),
            bytes: original.clone(),
        };
        let prepared = prepare_image(&data, None).unwrap();
        assert_eq!(prepared.target, Some((2_048, 1_365)), "{media_type}");
        assert_eq!(prepared.dimensions, Some((2_048, 1_365)), "{media_type}");
        assert_eq!(image_dimensions(&prepared.bytes), Some((2_048, 1_365)));
        assert_ne!(prepared.bytes, original);

        // Gesendet wird das verkleinerte Bild; der Cache-Schlüssel (Eingabe-Hash, AI-015) hängt an diesen Bytes.
        let subject = SubjectData {
            url: "http://ai.test:8080/img/big".into(),
            image: Some(data),
            ..SubjectData::default()
        };
        let values = build_values(&question, &subject, None, None, None).unwrap();
        let images = values.images();
        assert_eq!(images.len(), 1);
        let (sent_type, sent_base64) = images[0];
        let sent = decode_base64(sent_base64);
        assert_eq!(
            image_dimensions(&sent),
            Some((2_048, 1_365)),
            "{media_type}"
        );
        assert_eq!(sent, prepared.bytes);
        let hash = |media: &str, bytes: &[u8]| {
            input_hash(&[Input::Image {
                media_type: media.into(),
                base64: os_ai::adapters::shared::base64_encode(bytes),
            }])
        };
        let sent_hash = input_hash(&[Input::Image {
            media_type: sent_type.into(),
            base64: sent_base64.into(),
        }]);
        assert_eq!(sent_hash, hash(&prepared.media_type, &prepared.bytes));
        assert_ne!(sent_hash, hash(media_type, &original));
    }
}
