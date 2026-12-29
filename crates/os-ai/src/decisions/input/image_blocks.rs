//! Aufbau der Bilddateien (08 AI-026, Nachtrag 23.12.2026, Punkte 8 bis 10): welche Abschnitte zum Bild gehören und ob es
//! animiert ist. Metadaten (EXIF samt Aufnahmeort, XMP, IPTC, Kommentare, Textblöcke) entfallen, ohne dass das Bild neu
//! kodiert wird; Farbprofile bleiben. Nichts wird dekodiert. `None`: Die Datei endet vor ihrem Ende oder hat einen
//! unbekannten Aufbau. Daten hinter dem Ende des Bildes gehören nie dazu.
use std::ops::Range;

use image::ImageFormat;

/// Abschnitte einer Datei, die zum Bild gehören.
pub(super) struct Blocks {
    kept: Vec<Range<usize>>,
    /// Mehrere Bilder bzw. als Animation angelegt.
    pub animated: bool,
    /// PNG: Das Standardbild (`IDAT`) gehört nicht zur Animation.
    pub separate_default_image: bool,
    webp: bool,
}

impl Blocks {
    fn new(webp: bool) -> Self {
        Self {
            kept: Vec::new(),
            animated: false,
            separate_default_image: false,
            webp,
        }
    }

    fn keep(&mut self, range: Range<usize>) {
        match self.kept.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => self.kept.push(range),
        }
    }

    /// Die Datei ohne Metadaten; `bytes` sind dieselben wie bei [`read`].
    pub fn assemble(&self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.kept.iter().map(ExactSizeIterator::len).sum());
        for range in &self.kept {
            out.extend_from_slice(&bytes[range.clone()]);
        }
        if self.webp {
            let size = u32::try_from(out.len() - 8).unwrap_or(u32::MAX);
            out[4..8].copy_from_slice(&size.to_le_bytes());
            if out.get(12..16) == Some(b"VP8X") {
                // Merker „EXIF“ und „XMP“ im Dateikopf.
                out[20] &= !0x0c;
            }
        }
        out
    }
}

pub(super) fn read(bytes: &[u8], format: ImageFormat) -> Option<Blocks> {
    match format {
        ImageFormat::Jpeg => jpeg(bytes),
        ImageFormat::Png => png(bytes),
        ImageFormat::Gif => gif(bytes),
        ImageFormat::WebP => webp(bytes, false),
        _ => None,
    }
}

/// Animiertes WebP bis einschließlich des ersten Bildes: Ein beschädigtes späteres Bild stört das erste nicht.
pub(super) fn webp_first_frame(bytes: &[u8]) -> Option<Vec<u8>> {
    let blocks = webp(bytes, true)?;
    blocks.animated.then(|| blocks.assemble(bytes))
}

fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at + 2)?;
    Some(usize::from(u16::from_be_bytes([b[0], b[1]])))
}

/// JPEG: JFIF-Kopf, Farbprofil und Adobe-Farbangabe bleiben, alle übrigen Anwendungsabschnitte und Kommentare entfallen.
/// Abgelaufen wird bis zur Endmarke; ein eingebettetes Vorschaubild hat eine eigene.
fn jpeg(bytes: &[u8]) -> Option<Blocks> {
    let mut blocks = Blocks::new(false);
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    blocks.keep(0..2);
    let mut i = 2;
    loop {
        // Marken beginnen mit 0xff; davor stehen nur Bilddaten (0xff 0x00, Neustartmarken) bzw. Füllbytes.
        let data = i;
        while *bytes.get(i)? != 0xff {
            i += 1;
        }
        blocks.keep(data..i);
        let end = match *bytes.get(i + 1)? {
            0xd9 => {
                blocks.keep(i..i + 2);
                return Some(blocks);
            }
            0xff => {
                i += 1;
                continue;
            }
            0x00 | 0x01 | 0xd0..=0xd8 => i + 2,
            marker => {
                let end = i + 2 + be16(bytes, i + 2)?;
                let content = bytes.get(i + 4..end)?;
                let wanted = match marker {
                    0xe0 => content.starts_with(b"JFIF\0"),
                    0xe2 => content.starts_with(b"ICC_PROFILE\0"),
                    0xee => content.starts_with(b"Adobe"),
                    0xe1..=0xef | 0xfe => false,
                    _ => true,
                };
                if !wanted {
                    i = end;
                    continue;
                }
                end
            }
        };
        blocks.keep(i..end);
        i = end;
    }
}

/// PNG: Textblöcke, EXIF, Zeitstempel und Herkunftsnachweise (C2PA) entfallen; unbekannte Blöcke bleiben.
fn png(bytes: &[u8]) -> Option<Blocks> {
    let mut blocks = Blocks::new(false);
    blocks.keep(0..8);
    let (mut i, mut frame, mut data) = (8, false, false);
    loop {
        let length = u32::from_be_bytes(bytes.get(i..i + 4)?.try_into().ok()?);
        let end = i
            .checked_add(usize::try_from(length).ok()?)?
            .checked_add(12)?;
        let kind = bytes.get(i + 4..i + 8)?;
        bytes.get(i..end)?;
        match kind {
            b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"zxIf" | b"tIME" | b"caBX" => {}
            _ => {
                blocks.animated |= kind == b"acTL" && !data;
                frame |= kind == b"fcTL" && !data;
                data |= kind == b"IDAT";
                blocks.keep(i..end);
            }
        }
        if kind == b"IEND" {
            blocks.separate_default_image = blocks.animated && !frame;
            return Some(blocks);
        }
        i = end;
    }
}

/// Ende der Datenblöcke (Länge, Daten, …, 0) ab `at`.
fn gif_data(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = usize::from(*bytes.get(at)?);
        at += 1 + length;
        if length == 0 {
            return Some(at);
        }
    }
}

/// GIF: Kommentare, Textblöcke und Anwendungsblöcke (XMP) entfallen, außer Wiederholung und Farbprofil.
fn gif(bytes: &[u8]) -> Option<Blocks> {
    let table = |flags: u8| {
        if flags & 0x80 == 0 {
            0
        } else {
            3 << ((flags & 7) + 1)
        }
    };
    let mut blocks = Blocks::new(false);
    let mut i = 13 + table(*bytes.get(10)?);
    blocks.keep(0..i);
    let mut images = 0;
    loop {
        let (end, wanted) = match *bytes.get(i)? {
            0x3b => {
                blocks.keep(i..i + 1);
                blocks.animated = images > 1;
                return Some(blocks);
            }
            0x2c => {
                images += 1;
                let data = i + 11 + table(*bytes.get(i + 9)?);
                (gif_data(bytes, data)?, true)
            }
            0x21 => {
                let wanted = match *bytes.get(i + 1)? {
                    0xf9 => true,
                    0xff => matches!(
                        bytes.get(i + 3..i + 14)?,
                        b"NETSCAPE2.0" | b"ANIMEXTS1.0" | b"ICCRGBG1012"
                    ),
                    _ => false,
                };
                (gif_data(bytes, i + 2)?, wanted)
            }
            _ => return None,
        };
        if wanted {
            blocks.keep(i..end);
        }
        i = end;
    }
}

/// WebP: Nur Bild, Transparenz, Farbprofil und Animation bleiben. `first_frame`: nach dem ersten Bild einer Animation ist
/// Schluss.
fn webp(bytes: &[u8], first_frame: bool) -> Option<Blocks> {
    let size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    let total = usize::try_from(size).ok()?.checked_add(8)?;
    let mut blocks = Blocks::new(true);
    blocks.keep(0..12);
    let mut i = 12;
    while i < total {
        let kind = bytes.get(i..i + 4)?;
        let length = u32::from_le_bytes(bytes.get(i + 4..i + 8)?.try_into().ok()?);
        let content = i
            .checked_add(8)?
            .checked_add(usize::try_from(length).ok()?)?;
        bytes.get(i..content)?;
        // Gerade Länge; das Füllbyte am Dateiende fehlt manchmal.
        let end = (content + content % 2).min(bytes.len());
        if matches!(
            kind,
            b"VP8 " | b"VP8L" | b"VP8X" | b"ALPH" | b"ICCP" | b"ANIM" | b"ANMF"
        ) {
            blocks.keep(i..end);
        }
        if kind == b"ANMF" {
            blocks.animated = true;
            if first_frame {
                return Some(blocks);
            }
        }
        i = end.max(i + 8);
    }
    (blocks.kept.len() > 1 || blocks.kept[0].end > 12).then_some(blocks)
}
