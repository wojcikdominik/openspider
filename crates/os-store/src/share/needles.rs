//! Suche nach vielen bekannten Werten zugleich: im Klartext, in Base64 und prozentkodiert (CLOUD-011).
//!
//! * **Base64:** Ein Wert kann an jeder Stelle in einem längeren kodierten Text stehen (`user:pass`). Gesucht wird deshalb für jede
//!   der drei Lagen zur 3-Byte-Gruppe der Teil, der nur vom Wert selbst abhängt.
//! * **Prozentkodierung:** Der Text wird zusätzlich dekodiert durchsucht; so zählt nicht, welche Zeichen der Schreiber kodiert hat.
//!
//! Jedes Muster hat mindestens acht Bytes. Die ersten acht sind der Schlüssel: Ein Bitfeld weist fast alle Stellen des Textes
//! ab, der Rest geht über eine Hashtabelle in die sortierte Musterliste. Der Aufwand hängt damit kaum von der Zahl der Muster ab.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;

use super::body::read_full;

const KEY: usize = 8;

/// Längere Muster werden gekürzt: Wer den Anfang findet, verweigert höchstens zu oft.
const MAX_NEEDLE: usize = 4096;

/// Neue Bytes je Fenster beim Lesen im Strom.
const CHUNK: usize = 256 * 1024;

/// Kennung der Herkunft eines Musters.
pub(super) type Tag = u32;

#[derive(Clone, Copy)]
struct Item {
    start: u32,
    len: u32,
    tag: Tag,
}

struct Bucket {
    first: usize,
    end: usize,
    /// Vorkommende Längen; je Länge genügt eine binäre Suche.
    lens: Vec<usize>,
}

/// Sammelt Muster.
#[derive(Default)]
pub(super) struct Builder {
    bytes: Vec<u8>,
    items: Vec<Item>,
}

impl Builder {
    /// Belegter Speicher der Muster.
    pub(super) fn size(&self) -> usize {
        self.bytes.len() + self.items.len() * std::mem::size_of::<Item>()
    }

    /// Nimmt einen Wert mit allen Kodierungen auf.
    pub(super) fn add_value(&mut self, tag: Tag, value: &str) {
        self.add(tag, value.as_bytes());
        if value.contains(' ') {
            // Formularkodierung.
            self.add(tag, value.replace(' ', "+").as_bytes());
        }
        if value.contains('%') {
            let mut decoded = Vec::new();
            percent_decode(value.as_bytes(), &mut decoded);
            if decoded != value.as_bytes() {
                self.add(tag, &decoded);
            }
        }
        self.add_base64(tag, value.as_bytes());
    }

    /// Nimmt nur die Base64-Formen auf (Basic-Paar).
    pub(super) fn add_base64(&mut self, tag: Tag, value: &[u8]) {
        for offset in 0..3 {
            let core = base64_core(value, offset);
            if core.iter().any(|b| matches!(b, b'+' | b'/')) {
                let url_safe: Vec<u8> = core
                    .iter()
                    .map(|b| match b {
                        b'+' => b'-',
                        b'/' => b'_',
                        other => *other,
                    })
                    .collect();
                self.add(tag, &url_safe);
            }
            self.add(tag, &core);
        }
    }

    fn add(&mut self, tag: Tag, needle: &[u8]) {
        let needle = &needle[..needle.len().min(MAX_NEEDLE)];
        if needle.len() < KEY {
            return;
        }
        // Der Aufrufer begrenzt `size` weit unter 4 GiB; ein Überlauf ließe das Muster nicht stillschweigend weg, sondern
        // bräche hier ab.
        let (Ok(start), Ok(len)) = (u32::try_from(self.bytes.len()), u32::try_from(needle.len()))
        else {
            panic!("zu viele Suchmuster");
        };
        self.bytes.extend_from_slice(needle);
        self.items.push(Item { start, len, tag });
    }

    pub(super) fn build(self) -> Needles {
        let Builder { bytes, mut items } = self;
        items.sort_by(|a, b| (slice(&bytes, a), a.tag).cmp(&(slice(&bytes, b), b.tag)));
        let bits = (items.len() * 16)
            .next_power_of_two()
            .clamp(1 << 12, 1 << 24);
        let shift = 64 - bits.trailing_zeros();
        let mut filter = vec![0u64; bits / 64];
        let mut buckets: HashMap<u64, Bucket> = HashMap::new();
        for (i, item) in items.iter().enumerate() {
            let key = key_of(slice(&bytes, item));
            let h = hash(key, shift);
            filter[h / 64] |= 1 << (h % 64);
            let bucket = buckets.entry(key).or_insert(Bucket {
                first: i,
                end: i,
                lens: Vec::new(),
            });
            bucket.end = i + 1;
            let len = item.len as usize;
            if !bucket.lens.contains(&len) {
                bucket.lens.push(len);
            }
        }
        let max_len = items.iter().map(|i| i.len as usize).max().unwrap_or(0);
        Needles {
            bytes,
            items,
            buckets,
            filter,
            shift,
            max_len,
        }
    }
}

/// Durchsuchbare Muster.
pub(super) struct Needles {
    bytes: Vec<u8>,
    items: Vec<Item>,
    buckets: HashMap<u64, Bucket>,
    filter: Vec<u64>,
    shift: u32,
    max_len: usize,
}

fn slice<'a>(bytes: &'a [u8], item: &Item) -> &'a [u8] {
    &bytes[item.start as usize..][..item.len as usize]
}

fn key_of(w: &[u8]) -> u64 {
    u64::from_le_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]])
}

fn hash(key: u64, shift: u32) -> usize {
    (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> shift) as usize
}

impl Needles {
    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Durchsucht einen vollständigen Text.
    pub(super) fn scan(&self, text: &[u8], scratch: &mut Vec<u8>, hits: &mut BTreeSet<Tag>) {
        self.search(text, hits);
        if text.contains(&b'%') {
            percent_decode(text, scratch);
            self.search(scratch, hits);
        }
    }

    /// Durchsucht einen Strom; Speicher unabhängig von seiner Länge. Liefert die gelesenen Bytes.
    pub(super) fn scan_reader(
        &self,
        reader: &mut dyn Read,
        buffers: &mut Buffers,
        hits: &mut BTreeSet<Tag>,
    ) -> std::io::Result<u64> {
        // Ein prozentkodierter Treffer ist bis zu dreimal so lang wie das Muster.
        let overlap = self.max_len * 3;
        let window = &mut buffers.window;
        window.clear();
        let mut total = 0;
        loop {
            let keep = window.len().min(overlap);
            window.drain(..window.len() - keep);
            window.resize(keep + CHUNK, 0);
            let n = read_full(reader, &mut window[keep..])?;
            window.truncate(keep + n);
            if n == 0 {
                return Ok(total);
            }
            total += n as u64;
            self.scan(window, &mut buffers.scratch, hits);
        }
    }

    fn search(&self, text: &[u8], hits: &mut BTreeSet<Tag>) {
        for (at, w) in text.windows(KEY).enumerate() {
            let key = key_of(w);
            let h = hash(key, self.shift);
            if self.filter[h / 64] & (1 << (h % 64)) == 0 {
                continue;
            }
            if let Some(bucket) = self.buckets.get(&key) {
                self.compare(bucket, &text[at..], hits);
            }
        }
    }

    fn compare(&self, bucket: &Bucket, text: &[u8], hits: &mut BTreeSet<Tag>) {
        let items = &self.items[bucket.first..bucket.end];
        for len in &bucket.lens {
            let Some(candidate) = text.get(..*len) else {
                continue;
            };
            let from = items.partition_point(|i| slice(&self.bytes, i) < candidate);
            hits.extend(
                items[from..]
                    .iter()
                    .take_while(|i| slice(&self.bytes, i) == candidate)
                    .map(|i| i.tag),
            );
        }
    }
}

/// Wiederverwendete Puffer der Suche.
#[derive(Default)]
pub(super) struct Buffers {
    window: Vec<u8>,
    pub(super) scratch: Vec<u8>,
}

/// Dekodiert `%XX`; alles andere, auch `+` und unvollständige Folgen, bleibt.
fn percent_decode(text: &[u8], out: &mut Vec<u8>) {
    let hex = |b: Option<&u8>| b.and_then(|b| char::from(*b).to_digit(16));
    out.clear();
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'%' {
            if let (Some(high), Some(low)) = (hex(text.get(i + 1)), hex(text.get(i + 2))) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
}

/// Base64-Zeichen von `value`, wenn davor `offset` fremde Bytes einer 3-Byte-Gruppe stehen: nur die Zeichen, die allein von
/// `value` abhängen. An beiden Rändern bleiben dabei höchstens vier Bits des Werts ungeprüft.
fn base64_core(value: &[u8], offset: usize) -> Vec<u8> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let byte = |i: usize| -> u16 {
        i.checked_sub(offset)
            .and_then(|i| value.get(i))
            .map_or(0, |b| u16::from(*b))
    };
    let first = (offset * 8).div_ceil(6);
    let end = (offset + value.len()) * 8 / 6;
    (first..end)
        .map(|sextet| {
            let bit = sextet * 6;
            let pair = byte(bit / 8) << 8 | byte(bit / 8 + 1);
            ALPHABET[usize::from(pair >> (10 - bit % 8) & 63)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needles(values: &[&str]) -> Needles {
        let mut builder = Builder::default();
        for (tag, value) in (0..).zip(values) {
            builder.add_value(tag, value);
        }
        builder.build()
    }

    fn scan(needles: &Needles, text: &[u8]) -> Vec<Tag> {
        let mut hits = BTreeSet::new();
        needles.scan(text, &mut Vec::new(), &mut hits);
        let whole: Vec<Tag> = hits.into_iter().collect();
        // Derselbe Text im Strom, in kleinen Stücken geliefert.
        struct Drip<'a>(&'a [u8]);
        impl Read for Drip<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.len().min(buf.len()).min(7);
                buf[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let mut hits = BTreeSet::new();
        let read = needles
            .scan_reader(&mut Drip(text), &mut Buffers::default(), &mut hits)
            .unwrap();
        assert_eq!(read, text.len() as u64);
        assert_eq!(whole, hits.into_iter().collect::<Vec<_>>());
        whole
    }

    // Vergleichswerte aus RFC 4648 bzw. RFC 7617 („Aladdin:open sesame“).
    // spec: CLOUD-011
    #[test]
    fn base64_is_found_at_every_alignment() {
        assert_eq!(base64_core(b"foobar", 0), b"Zm9vYmFy");
        let n = needles(&["open sesame"]);
        assert_eq!(scan(&n, b"Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="), [0]);
        // Dieselbe Folge hinter null, einem und zwei fremden Bytes.
        for text in [
            "b3BlbiBzZXNhbWU=",
            "eG9wZW4gc2VzYW1l",
            "eHhvcGVuIHNlc2FtZQ==",
        ] {
            assert_eq!(scan(&n, text.as_bytes()), [0], "{text}");
        }
        // „open tesame“
        assert!(scan(&n, b"b3BlbiB0ZXNhbWU=").is_empty());
    }

    // spec: CLOUD-011
    #[test]
    fn base64_is_found_in_the_url_safe_alphabet() {
        let n = needles(&["\u{3ff}\u{3ff}\u{3ff}\u{3ff}\u{3ff}"]);
        assert_eq!(scan(&n, b"z7_Pv8-_z7_Pvw"), [0]);
        assert_eq!(scan(&n, b"z7/Pv8+/z7/Pvw=="), [0]);
    }

    // spec: CLOUD-011
    #[test]
    fn percent_encoding_is_found_however_much_is_encoded() {
        let n = needles(&["geheim&wört/1"]);
        for text in [
            "x=geheim%26w%C3%B6rt%2F1",
            "x=geheim%26w%c3%b6rt/1",
            "%67%65%68%65%69%6D%26%77%C3%B6%72%74%2F%31",
            "100% geheim&wört/1",
        ] {
            assert_eq!(scan(&n, text.as_bytes()), [0], "{text}");
        }
        assert_eq!(
            scan(&needles(&["mit leer zeichen"]), b"p=mit+leer%20zeichen&q").len(),
            0
        );
        assert_eq!(
            scan(&needles(&["mit leer zeichen"]), b"p=mit+leer+zeichen&q"),
            [0]
        );
        assert_eq!(scan(&needles(&["s%3Aabcdefgh"]), b"s:abcdefgh"), [0]);
    }

    // spec: CLOUD-011
    #[test]
    fn short_values_are_never_searched() {
        let n = needles(&["1234567"]);
        assert!(scan(&n, b"1234567").is_empty());
    }

    // spec: CLOUD-011
    #[test]
    fn many_values_with_a_common_prefix_stay_apart() {
        let values: Vec<String> = (0..500)
            .map(|i| format!("eyJhbGciOi{i}{}", "x".repeat(i % 5)))
            .collect();
        let n = needles(&values.iter().map(String::as_str).collect::<Vec<_>>());
        let text = format!("a {} b {}", values[17], values[498]);
        let hits = scan(&n, text.as_bytes());
        assert!(hits.contains(&17) && hits.contains(&498));
        // Nur Werte, die wirklich vorkommen (auch als Anfang eines längeren).
        for hit in hits {
            assert!(text.contains(&values[hit as usize]));
        }
    }

    // spec: CLOUD-011
    #[test]
    fn matches_across_window_borders_are_found() {
        let n = needles(&["geheimnis-0815"]);
        for shift in [1, 7, 13, 14, 20, 41, 42] {
            for needle in [
                "geheimnis-0815",
                "%67%65heimnis%2D0815",
                "Z2VoZWltbmlzLTA4MTU=",
            ] {
                let mut text = vec![b' '; CHUNK - shift];
                text.extend_from_slice(needle.as_bytes());
                text.extend_from_slice(&[b' '; 100]);
                assert_eq!(scan(&n, &text), [0], "{needle} {shift}");
            }
        }
    }
}
