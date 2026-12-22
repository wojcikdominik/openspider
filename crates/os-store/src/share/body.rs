//! Gespeicherter Quelltext (`page_html.body`) im Strom, mit Obergrenze.

use std::io::Read;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};

use super::ShareError;

/// Größter dekomprimierter Quelltext, den die Prüfung liest. Darüber wird nicht gesendet: Ein kleiner Frame kann beliebig groß
/// werden. Weit über der Standardgrenze „Max. Seitengröße“ (50 MB).
pub const MAX_BODY_BYTES: u64 = 1 << 30;

/// Ruft `visit` je Zeile von `page_html` in der Reihenfolge der Kennungen mit einem Leser des dekomprimierten Quelltexts auf.
pub(super) fn for_each(
    conn: &Connection,
    sql: &str,
    limit: u64,
    mut visit: impl FnMut(&Row<'_>, &mut dyn Read) -> Result<(), ShareError>,
) -> Result<(), ShareError> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let url_id: i64 = row.get("url_id")?;
        let unreadable = |reason| ShareError::SourceUnreadable { url_id, reason };
        let raw: &[u8] = match row.get_ref("body")? {
            ValueRef::Null => &[],
            ValueRef::Blob(b) | ValueRef::Text(b) => b,
            _ => return Err(unreadable("unerwarteter Typ")),
        };
        let compression: Option<String> = row.get("compression")?;
        let mut plain;
        let mut decoder;
        let inner: &mut dyn Read = match compression.as_deref() {
            None | Some("none") => {
                plain = raw;
                &mut plain
            }
            Some("zstd") => {
                decoder = zstd::stream::read::Decoder::with_buffer(raw)
                    .map_err(|_| unreadable("Quelltext beschädigt"))?;
                &mut decoder
            }
            Some(_) => return Err(unreadable("unbekannte Kompression")),
        };
        let mut body = Limited {
            inner,
            read: 0,
            limit,
            failure: None,
        };
        let visited = visit(row, &mut body);
        if let Some(reason) = body.failure {
            return Err(unreadable(reason));
        }
        visited?;
        let expected: Option<i64> = row.get("body_bytes")?;
        if expected.is_some_and(|n| u64::try_from(n) != Ok(body.read)) {
            return Err(unreadable("Länge weicht von body_bytes ab"));
        }
    }
    Ok(())
}

/// Leser, der an der Obergrenze mit einem Fehler endet statt still abzuschneiden.
struct Limited<'a> {
    inner: &'a mut dyn Read,
    read: u64,
    limit: u64,
    failure: Option<&'static str>,
}

impl Read for Limited<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf).map_err(|e| {
            if e.kind() != std::io::ErrorKind::Interrupted {
                self.failure = Some("Quelltext beschädigt");
            }
            e
        })?;
        self.read += n as u64;
        if self.read > self.limit {
            self.failure = Some("Quelltext über der Obergrenze");
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        Ok(n)
    }
}

/// Liest, bis `buf` voll oder der Strom zu Ende ist.
pub(super) fn read_full(reader: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(body: &[u8], compression: Option<&str>, limit: u64) -> Result<u64, ShareError> {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE page_html (url_id INTEGER, body BLOB, compression TEXT, body_bytes INTEGER)",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO page_html VALUES (7, ?1, ?2, NULL)",
            rusqlite::params![body, compression],
        )
        .unwrap();
        let mut total = 0;
        for_each(&conn, "SELECT * FROM page_html", limit, |_, body| {
            let mut buf = [0u8; 1000];
            // Ein Lesefehler reicht hier als Ende; `for_each` meldet den Grund.
            while let Ok(n @ 1..) = read_full(body, &mut buf) {
                total += n as u64;
            }
            Ok(())
        })?;
        Ok(total)
    }

    // spec: CLOUD-011
    #[test]
    fn decompression_stops_at_the_limit() {
        let bomb = zstd::bulk::compress(&vec![0u8; 3_000_000], 3).unwrap();
        assert!(bomb.len() < 10_000);
        assert_eq!(read_all(&bomb, Some("zstd"), 3_000_000).unwrap(), 3_000_000);
        let e = read_all(&bomb, Some("zstd"), 2_999_999).unwrap_err();
        assert!(matches!(e, ShareError::SourceUnreadable { url_id: 7, .. }));
    }

    // spec: CLOUD-011
    #[test]
    fn damaged_or_unknown_bodies_are_refused() {
        let mut frame = zstd::bulk::compress(b"<html>Inhalt</html>", 3).unwrap();
        frame.truncate(frame.len() - 3);
        for (body, compression) in [(&frame[..], "zstd"), (b"kein Frame", "zstd"), (b"x", "br")] {
            assert!(matches!(
                read_all(body, Some(compression), 1000),
                Err(ShareError::SourceUnreadable { .. })
            ));
        }
        assert_eq!(read_all(b"<html>", None, 1000).unwrap(), 6);
    }
}
