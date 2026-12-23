//! Erzeugte Grafiken der unabhängigen Abnahme von AI-026 (nur std): PNG und GIF ohne Kompression, dazu Dateiköpfe mit
//! behaupteten Maßen. Keine Fotos. Wird auch von den Abnahmetests in `os-ai` und `os-engine` per `#[path]` eingebunden.
// acceptance: independent
#![allow(dead_code)]

fn crc32(teile: &[&[u8]]) -> u32 {
    let mut c = u32::MAX;
    for b in teile.iter().flat_map(|t| t.iter()) {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn png_stueck(out: &mut Vec<u8>, art: &[u8; 4], daten: &[u8]) {
    out.extend((daten.len() as u32).to_be_bytes());
    out.extend(art);
    out.extend(daten);
    out.extend(crc32(&[art, daten]).to_be_bytes());
}

/// zlib-Strom aus unkomprimierten Blöcken.
fn zlib(roh: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut bloecke = roh.chunks(65_535).peekable();
    while let Some(b) = bloecke.next() {
        out.push(u8::from(bloecke.peek().is_none()));
        let n = b.len() as u16;
        out.extend(n.to_le_bytes());
        out.extend((!n).to_le_bytes());
        out.extend(b);
    }
    let (mut a, mut s) = (1u32, 0u32);
    for x in roh {
        a = (a + u32::from(*x)) % 65_521;
        s = (s + a) % 65_521;
    }
    out.extend(((s << 16) | a).to_be_bytes());
    out
}

fn png_roh(breite: u32, hoehe: u32, farbart: u8, zeilen: &[u8], extra: Option<&[u8]>) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut kopf = Vec::new();
    kopf.extend(breite.to_be_bytes());
    kopf.extend(hoehe.to_be_bytes());
    kopf.extend([8, farbart, 0, 0, 0]);
    png_stueck(&mut out, b"IHDR", &kopf);
    if let Some(e) = extra {
        // Eigener, für Dekoder belangloser Abschnitt (Kleinbuchstabe vorn = entbehrlich).
        png_stueck(&mut out, b"abNa", e);
    }
    png_stueck(&mut out, b"IDAT", &zlib(zeilen));
    png_stueck(&mut out, b"IEND", &[]);
    out
}

fn einfarbig(breite: u32, hoehe: u32, punkt: &[u8]) -> Vec<u8> {
    let mut zeile = vec![0u8];
    for _ in 0..breite {
        zeile.extend(punkt);
    }
    let mut zeilen = Vec::new();
    for _ in 0..hoehe {
        zeilen.extend(&zeile);
    }
    zeilen
}

/// Einfarbiges PNG (RGB, 8 Bit).
pub fn png(breite: u32, hoehe: u32, rgb: [u8; 3]) -> Vec<u8> {
    png_roh(breite, hoehe, 2, &einfarbig(breite, hoehe, &rgb), None)
}

/// Einfarbiges PNG mit Alphakanal.
pub fn png_alpha(breite: u32, hoehe: u32, rgba: [u8; 4], extra: Option<&[u8]>) -> Vec<u8> {
    png_roh(breite, hoehe, 6, &einfarbig(breite, hoehe, &rgba), extra)
}

/// Einfarbiges PNG mit einem zusätzlichen Abschnitt (eingebettete Marke bzw. Ballast).
pub fn png_mit(breite: u32, hoehe: u32, rgb: [u8; 3], extra: &[u8]) -> Vec<u8> {
    png_roh(
        breite,
        hoehe,
        2,
        &einfarbig(breite, hoehe, &rgb),
        Some(extra),
    )
}

/// PNG, dessen Kopf `breite` × `hoehe` behauptet, mit fast leeren Bilddaten.
pub fn png_kopf(breite: u32, hoehe: u32) -> Vec<u8> {
    png_roh(breite, hoehe, 2, &[0; 16], None)
}

/// WebP, dessen Kopf `breite` × `hoehe` behauptet (erweiterter Kopf VP8X, ohne Bilddaten).
pub fn webp_kopf(breite: u32, hoehe: u32) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend(22u32.to_le_bytes());
    out.extend(b"WEBPVP8X");
    out.extend(10u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend(&(breite - 1).to_le_bytes()[..3]);
    out.extend(&(hoehe - 1).to_le_bytes()[..3]);
    out
}

/// Farben der GIF-Palette von [`gif`].
pub const GIF_PALETTE: [[u8; 3]; 4] = [[0, 0, 0], [255, 0, 0], [0, 255, 0], [255, 255, 255]];

fn gif_lzw(punkte: usize, farbe: u8) -> Vec<u8> {
    // Codes zu 3 Bit; spätestens nach zwei Punkten ein Löschcode, damit die Codebreite nie wächst.
    let mut codes: Vec<u8> = vec![4];
    for i in 0..punkte {
        if i > 0 && i % 2 == 0 {
            codes.push(4);
        }
        codes.push(farbe & 3);
    }
    codes.push(5);
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for c in codes {
        acc |= u32::from(c) << bits;
        bits += 3;
        while bits >= 8 {
            out.push((acc & 0xff) as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
    if bits > 0 {
        out.push((acc & 0xff) as u8);
    }
    out
}

/// GIF mit einem einfarbigen Bild je Eintrag von `bilder` (Index in [`GIF_PALETTE`]); mehrere = animiert.
pub fn gif(breite: u16, hoehe: u16, bilder: &[u8]) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend(breite.to_le_bytes());
    out.extend(hoehe.to_le_bytes());
    out.extend([0x81, 0, 0]);
    out.extend(GIF_PALETTE.iter().flatten());
    for farbe in bilder {
        out.extend([0x21, 0xF9, 4, 0, 10, 0, 0, 0]);
        out.push(0x2C);
        out.extend([0; 4]);
        out.extend(breite.to_le_bytes());
        out.extend(hoehe.to_le_bytes());
        out.push(0);
        out.push(2);
        for block in gif_lzw(usize::from(breite) * usize::from(hoehe), *farbe).chunks(255) {
            out.push(block.len() as u8);
            out.extend(block);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

/// Base64 (Standardalphabet, mit Auffüllung).
pub fn base64(daten: &[u8]) -> String {
    const Z: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for t in daten.chunks(3) {
        let n = t
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= t.len() {
                out.push(char::from(Z[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `marke` und ihre drei Base64-Formen (je nach Lage der Marke in der Datei), ohne die Randzeichen, die von
/// Nachbarbytes abhängen.
pub fn spuren(marke: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![marke.to_vec()];
    for versatz in 0..3usize {
        let mut daten = vec![0u8; versatz];
        daten.extend(marke);
        let ganz = daten.len() / 3 * 4;
        let anfang = if versatz == 0 { 0 } else { 4 };
        out.push(base64(&daten).as_bytes()[anfang..ganz].to_vec());
    }
    out
}

/// Enthält `heu` die Folge `nadel`?
pub fn enthaelt(heu: &[u8], nadel: &[u8]) -> bool {
    heu.len() >= nadel.len() && heu.windows(nadel.len()).any(|w| w == nadel)
}
