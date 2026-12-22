//! Inhaltskennung der Kopie (CLOUD-014): SHA-256 über das, was ein fremder Leser sieht, unabhängig von Bytes und Seitenaufbau
//! der Datei.

use rusqlite::types::ValueRef;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use super::body::{self, read_full, MAX_BODY_BYTES};
use super::{quoted, Ctx, Phase, ShareError, RULES_VERSION, SCOPE};

/// Sichten in fester Reihenfolge mit ihrer Sortierung. Eine Sicht ohne Zeilen zählt wie eine, die
/// das Schema nicht hat; sonst änderte eine neue, leere Sicht die Kennung jedes Crawls. Bis auf die mit `*`
/// sind die Sortierungen eindeutig; `*` ergänzt alle übrigen Spalten, weil `q_links` keinen eigenen Schlüssel hat.
/// `q_columns` beschreibt nur das Schema und gehört nicht zum Inhalt.
pub(super) const VIEWS: &[(&str, &str)] = &[
    ("q_urls", "url_id"),
    ("q_links", "source_url_id, *"),
    ("q_sitemap_urls", "sitemap_url, url_id, *"),
    ("q_sitemaps", "sitemap_id"),
    ("q_robots_files", "origin"),
    // In der Kopie leer, solange CLOUD-011 die Tabelle `trap_evidence` nicht nennt.
    ("q_trap_evidence", "signal, pattern"),
    ("q_page_html", "url_id"),
    ("q_response_headers", "url_id, position"),
    ("q_config", "osconfig"),
    ("q_manifest", "key"),
];

/// Spalten und Manifest-Schlüssel, die nicht zum Inhalt zählen.
const IGNORED_COLUMN: (&str, &str) = ("q_config", "updated_at");
const IGNORED_KEYS: &str = "'schema_version', 'last_writer_version'";

pub(super) fn content_sha256(conn: &Connection, ctx: &Ctx<'_>) -> Result<String, ShareError> {
    ctx.report(Phase::Fingerprint, 0, None);
    let mut out = Encoder {
        hash: Sha256::new(),
        ctx,
        view: None,
        bytes: 0,
        reported: 0,
    };
    out.text(3, SCOPE.as_bytes());
    out.integer(i64::from(RULES_VERSION));
    let mut buf = vec![0u8; 256 * 1024];
    for (view, order) in VIEWS {
        let columns: Vec<String> = conn
            .prepare(&format!("PRAGMA table_info({view})"))?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        if columns.is_empty() {
            continue;
        }
        let columns: Vec<String> = columns
            .iter()
            .filter(|c| (*view, c.as_str()) != IGNORED_COLUMN)
            .map(|c| quoted(c))
            .collect();
        let list = columns.join(", ");
        // Ein unbekannter Manifest-Wert ist NULL. Er zählt wie ein fehlender Schlüssel, damit eine Programmversion mit
        // neuen Schlüsseln denselben Crawl gleich kennzeichnet.
        let filter = if *view == "q_manifest" {
            format!("WHERE value IS NOT NULL AND key NOT IN ({IGNORED_KEYS})")
        } else {
            String::new()
        };
        let sql = format!(
            "SELECT {list} FROM {view} {filter} ORDER BY {}",
            order.replace('*', &list)
        );
        out.view = Some(view);
        if *view == "q_page_html" {
            body::for_each(conn, &sql, MAX_BODY_BYTES, |row, source| {
                out.row()?;
                for (i, column) in columns.iter().enumerate() {
                    if column != "\"body\"" {
                        out.value(row.get_ref(i)?);
                        continue;
                    }
                    // Die Länge steht erst am Ende fest: Der Quelltext geht als eigene Prüfsumme mit Länge ein.
                    let mut hash = Sha256::new();
                    let mut len = 0u64;
                    loop {
                        // Den Grund eines Lesefehlers meldet `for_each`.
                        let n = read_full(source, &mut buf).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        hash.update(&buf[..n]);
                        len += n as u64;
                        out.progress(n)?;
                    }
                    out.hash.update([5]);
                    out.hash.update(len.to_le_bytes());
                    out.hash.update(hash.finalize());
                }
                Ok(())
            })?;
        } else {
            let mut stmt = conn.prepare(&sql)?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                out.row()?;
                for i in 0..columns.len() {
                    out.value(row.get_ref(i)?);
                }
            }
        }
        if out.view.take().is_none() {
            out.hash.update([255]);
        }
    }
    Ok(hex::encode(out.hash.finalize()))
}

/// Eindeutige Kodierung: je Wert eine Typkennung, vor Text und Bytes die Länge; je Zeile und Sicht eine eigene Marke.
struct Encoder<'a> {
    hash: Sha256,
    ctx: &'a Ctx<'a>,
    /// Sicht, zu der noch keine Zeile kam; ihr Name steht vor der ersten.
    view: Option<&'static str>,
    bytes: u64,
    reported: u64,
}

impl Encoder<'_> {
    fn row(&mut self) -> Result<(), ShareError> {
        if let Some(view) = self.view.take() {
            self.text(3, view.as_bytes());
        }
        self.hash.update([254]);
        self.progress(0)
    }

    fn value(&mut self, value: ValueRef<'_>) {
        match value {
            ValueRef::Null => self.hash.update([0]),
            ValueRef::Integer(n) => self.integer(n),
            ValueRef::Real(x) => {
                self.hash.update([2]);
                self.hash.update(x.to_bits().to_le_bytes());
            }
            ValueRef::Text(t) => self.text(3, t),
            ValueRef::Blob(b) => self.text(4, b),
        }
    }

    fn integer(&mut self, n: i64) {
        self.hash.update([1]);
        self.hash.update(n.to_le_bytes());
    }

    fn text(&mut self, kind: u8, bytes: &[u8]) {
        self.hash.update([kind]);
        self.hash.update((bytes.len() as u64).to_le_bytes());
        self.hash.update(bytes);
        self.bytes += bytes.len() as u64;
    }

    fn progress(&mut self, read: usize) -> Result<(), ShareError> {
        self.bytes += read as u64;
        self.ctx
            .step(Phase::Fingerprint, self.bytes, &mut self.reported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eine neue Sicht der Leseschnittstelle muss in [`VIEWS`] stehen, sonst änderte sich ihr Inhalt unbemerkt.
    // spec: CLOUD-014
    #[test]
    fn every_view_of_the_read_api_is_covered() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::migrate(&mut conn, 0, crate::schema::MIGRATIONS).unwrap();
        let views: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_schema WHERE type = 'view' AND substr(name, 1, 2) = 'q_'",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for view in views.iter().filter(|v| *v != "q_columns") {
            assert!(VIEWS.iter().any(|(v, _)| v == view), "{view}");
        }
    }
}
