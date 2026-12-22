//! Packen der fertigen Datei: ein abgeschlossener Standard-zstd-Frame ohne Wörterbuch (CLOUD-011).

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::{Ctx, Phase, ShareError};
use crate::error::StoreError;

/// Wie bei den gespeicherten Quelltexten; höhere Stufen kosten bei großen Dateien ein Vielfaches an Zeit.
const LEVEL: i32 = 3;

pub(super) struct Packed {
    pub(super) size_bytes: u64,
    pub(super) sha256: String,
    pub(super) unpacked_bytes: u64,
}

/// Schreibt `src` gepackt nach `dest`; Größe und SHA-256 entstehen beim Schreiben. `src` ist keine offene Crawl-Datei, ein
/// gewöhnliches Handle hebt hier also keine Sperren auf (CRAWL-125).
pub(super) fn pack(src: &Path, dest: &Path, ctx: &Ctx<'_>) -> Result<Packed, ShareError> {
    let reading = |e| ShareError::from(StoreError::io(src, e));
    let writing = |e| ShareError::from(StoreError::io(dest, e));
    let mut input = File::open(src).map_err(reading)?;
    let total = input.metadata().map_err(reading)?.len();
    let output = Hashing {
        file: File::create(dest).map_err(writing)?,
        hash: Sha256::new(),
        written: 0,
    };
    let mut encoder = zstd::stream::write::Encoder::new(output, LEVEL).map_err(writing)?;
    // Die Länge steht im Frame-Kopf; der Empfänger prüft seine Obergrenze vor dem Entpacken. Weicht die Datei davon ab,
    // schlägt `finish` fehl.
    encoder.set_pledged_src_size(Some(total)).map_err(writing)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0;
    loop {
        ctx.check()?;
        ctx.report(Phase::Pack, done, Some(total));
        let n = input.read(&mut buf).map_err(reading)?;
        if n == 0 {
            break;
        }
        encoder.write_all(&buf[..n]).map_err(writing)?;
        done += n as u64;
    }
    let output = encoder.finish().map_err(writing)?;
    output.file.sync_all().map_err(writing)?;
    Ok(Packed {
        size_bytes: output.written,
        sha256: hex::encode(output.hash.finalize()),
        unpacked_bytes: done,
    })
}

struct Hashing {
    file: File,
    hash: Sha256,
    written: u64,
}

impl Write for Hashing {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(buf)?;
        self.hash.update(&buf[..n]);
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}
