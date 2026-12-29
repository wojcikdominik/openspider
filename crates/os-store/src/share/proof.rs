//! Nachweis an der fertigen Kopie (CLOUD-011): Struktur, Zugangsdaten in Adressen, bekannte Geheimnisse, Cookies der Website.
//! Nur [`link_credentials`] läuft vorher auf dem Schnappschuss, weil `links` in der Kopie leer ist.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};

use super::body::{self, MAX_BODY_BYTES};
use super::clean::{
    foreign_content_sql, foreign_rows, meta_allowed, meta_cleared, table_names,
    unlisted_header_sql, Origin, CLEARED_COLUMNS, INTERNAL_HOST_URLS, REDACTED_COLUMNS,
    UNLISTED_FLAGS_SQL,
};
use super::needles::{Buffers, Builder, Needles, Tag};
use super::userinfo;
use super::{quoted, Ctx, Finding, FindingKind, KnownSecret, Phase, ShareError, SHARED_TABLES};

/// Kürzere Werte kommen zufällig vor und werden nicht gesucht.
const MIN_SECRET_CHARS: usize = 8;

/// So viele Funde je Spalte werden nach einer verweisenden Seite gefragt; danach bleibt die Quelle leer.
const MAX_SOURCE_TRIES: u64 = 50;

/// Speichergrenze der Suchmuster. Passen die Cookie-Werte nicht hinein, läuft die Suche in mehreren Durchgängen.
const MAX_PATTERN_BYTES: usize = 48 << 20;

/// Kennung der Cookie-Werte; bekannte Geheimnisse zählen ab 1.
const COOKIE: Tag = 0;

/// Platzhalter geschwärzter Header-Werte, kein Geheimnis.
const REDACTED: &str = "<redacted>";

/// Spalten mit Adressen, soweit sie in der Kopie nicht ohnehin leer sind. Spalten, die ein Schema nicht hat, werden übergangen.
const ADDRESS_COLUMNS: &[(&str, &[&str])] = &[
    ("urls", &["url", "address", "origin", "redirect_url"]),
    ("canonicals", &["raw", "resolved"]),
    ("sitemaps", &["url", "final_url"]),
    ("sitemap_entries", &["loc_raw"]),
    ("robots_files", &["origin", "robots_url"]),
];

/// Spalten von `urls`, auf deren Adresse ein Link oder eine Weiterleitung zeigen kann.
const LINK_TARGET_COLUMNS: &[&str] = &["url", "address", "origin"];

/// Gleiche Reihenfolge auf Schnappschuss und Kopie, sonst fehlte zu einer der ersten Zeilen die verlinkende Seite.
const URLS_ORDER: &str = "ORDER BY id";

/// Liefert die Funde, die der Nutzer bestätigen muss (Cookies der Website, harmlose eigene Header); alles andere ist ein Fehler.
pub(super) fn prove(
    conn: &Connection,
    cookies: &Connection,
    origin: &Origin,
    ctx: &Ctx<'_>,
) -> Result<Vec<Finding>, ShareError> {
    ctx.report(Phase::Verify, 0, None);
    structure(conn)?;
    let mut findings = addresses(conn, &origin.links, ctx)?;
    let secrets: Vec<_> = ctx
        .request
        .secrets
        .iter()
        .chain(&origin.header_secrets)
        .chain(&origin.plain_headers)
        .collect();
    drop_secret_sources(&mut findings, &secrets);
    findings.extend(known_values(conn, cookies, origin, ctx)?);
    let refuses = |f: &Finding| match f.kind {
        FindingKind::SiteCookie => origin.with_login,
        FindingKind::OwnHeader { .. } => false,
        FindingKind::Userinfo { .. } | FindingKind::Secret { .. } => true,
    };
    if findings.iter().any(refuses) {
        return Err(ShareError::Refused(findings));
    }
    Ok(findings)
}

fn structure(conn: &Connection) -> Result<(), ShareError> {
    let fail = |table: &str, reason| {
        Err(ShareError::Structure {
            table: table.to_string(),
            reason,
        })
    };
    let exists = |sql: &str| {
        conn.query_row(&format!("SELECT EXISTS({sql})"), [], |r| {
            r.get::<_, bool>(0)
        })
    };
    for table in table_names(conn)? {
        if !SHARED_TABLES.contains(&table.as_str())
            && exists(&format!("SELECT 1 FROM {}", quoted(&table)))?
        {
            return fail(&table, "nicht auf der Positivliste und nicht leer");
        }
    }
    if exists(&format!(
        "SELECT 1 FROM http_headers WHERE {}",
        unlisted_header_sql()
    ))? {
        return fail("http_headers", "Header außerhalb der Liste");
    }
    if exists(&format!(
        "SELECT 1 FROM url_flags WHERE {UNLISTED_FLAGS_SQL}"
    ))? {
        return fail("url_flags", "Kennzeichen außerhalb der Positivliste");
    }
    for (table, foreign) in foreign_rows() {
        if exists(&format!("SELECT 1 FROM {table} WHERE {foreign}"))? {
            return fail(table, "Inhalt eines fremden Hosts");
        }
    }
    if exists(&format!(
        "SELECT 1 FROM urls WHERE {}",
        foreign_content_sql(conn)?
    ))? {
        return fail("urls", "Inhalt eines fremden Hosts");
    }
    for (table, columns) in CLEARED_COLUMNS {
        let any: Vec<String> = columns.iter().map(|c| format!("{c} IS NOT NULL")).collect();
        if exists(&format!("SELECT 1 FROM {table} WHERE {}", any.join(" OR ")))? {
            return fail(table, "Freitext-Spalte nicht geleert");
        }
    }
    if exists("SELECT 1 FROM robots_files WHERE fetch_status = 'custom' AND body IS NOT NULL")? {
        return fail("robots_files", "eigene robots.txt nicht geleert");
    }
    let mut stmt = conn.prepare("SELECT key, value FROM crawl_meta")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let (key, value): (String, String) = (row.get(0)?, row.get(1)?);
        if !meta_allowed(&key) || (meta_cleared(&key) && !value.is_empty()) {
            return fail("crawl_meta", "Schlüssel nicht erlaubt oder nicht geleert");
        }
    }
    if conn.pragma_query_value(None, "freelist_count", |r| r.get::<_, i64>(0))? != 0 {
        return fail("sqlite_schema", "freie Seiten");
    }
    Ok(())
}

fn columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    conn.prepare(&format!("PRAGMA table_info({})", quoted(table)))?
        .query_map([], |r| r.get(1))?
        .collect()
}

/// Was der Nachweis aus der Linktabelle braucht, die in der Kopie leer ist.
#[derive(Default)]
pub(super) struct LinkCredentials {
    /// Links interner Seiten, deren Ziel Zugangsdaten nennt.
    count: u64,
    /// Eine Seite mit einem solchen Link.
    source: Option<String>,
    /// Zu betroffenen Zeilen von `urls` eine interne Seite, die auf sie verlinkt; je Spalte höchstens ein Eintrag.
    pages: BTreeMap<i64, String>,
}

/// Prüft die Linkziele auf dem Schnappschuss, bevor die Bereinigung `links` leert. Es zählen nur Links interner Seiten.
pub(super) fn link_credentials(
    conn: &Connection,
    ctx: &Ctx<'_>,
) -> Result<LinkCredentials, ShareError> {
    let mut links = LinkCredentials::default();
    let mut tries = 0;
    let internal = format!("AND source_id IN {INTERNAL_HOST_URLS}");
    let target = ("links", "target_raw");
    links.count = each_with_credentials(conn, target, "source_id", &internal, ctx, |id| {
        tries += 1;
        if tries <= MAX_SOURCE_TRIES && links.source.is_none() {
            links.source = page_address(conn, "SELECT address FROM urls WHERE id = ?1", id)?;
        }
        Ok(())
    })?;

    let mut internal: Option<HashSet<String>> = None;
    for column in LINK_TARGET_COLUMNS {
        let (mut tries, mut found) = (0, false);
        each_with_credentials(conn, ("urls", column), "id", URLS_ORDER, ctx, |id| {
            tries += 1;
            if tries > MAX_SOURCE_TRIES || found {
                return Ok(());
            }
            if internal.is_none() {
                internal = Some(internal_origins(conn)?);
            }
            let origins = internal.as_ref().expect("eben gesetzt");
            let mut stmt = conn.prepare_cached(
                "SELECT s.origin, s.address FROM links l JOIN urls s ON s.id = l.source_id WHERE l.target_id = ?1",
            )?;
            let mut rows = stmt.query([id])?;
            while let Some(row) = rows.next()? {
                if origins.contains(&row.get::<_, String>(0)?) {
                    links.pages.insert(id, without_userinfo(row.get(1)?));
                    found = true;
                    break;
                }
            }
            Ok(())
        })?;
    }
    Ok(links)
}

fn internal_origins(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    conn.prepare("SELECT DISTINCT origin FROM urls WHERE is_internal = 1")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// Ruft `found` für jede Zeile auf, deren Adresse in `column` Zugangsdaten nennt, mit dem Wert der Spalte `id`, soweit nicht
/// `NULL`. `rest` ergänzt die Bedingung oder Sortierung. Liefert die Anzahl der Zeilen.
fn each_with_credentials(
    conn: &Connection,
    (table, column): (&str, &str),
    id: &str,
    rest: &str,
    ctx: &Ctx<'_>,
    mut found: impl FnMut(i64) -> rusqlite::Result<()>,
) -> Result<u64, ShareError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {column}, {id} FROM {table} \
          WHERE (instr({column}, '@') > 0 OR (instr({column}, '%') > 0 AND instr({column}, '40') > 0)) {rest}"
    ))?;
    let mut rows = stmt.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        ctx.check()?;
        let ValueRef::Text(t) = row.get_ref(0)? else {
            continue;
        };
        if !names_credentials(&String::from_utf8_lossy(t)) {
            continue;
        }
        count += 1;
        if let Some(id) = row.get::<_, Option<i64>>(1)? {
            found(id)?;
        }
    }
    Ok(count)
}

fn addresses(
    conn: &Connection,
    links: &LinkCredentials,
    ctx: &Ctx<'_>,
) -> Result<Vec<Finding>, ShareError> {
    let mut findings = Vec::new();
    let mut add = |table: &str, column: &str, count: u64, source: Option<String>| {
        if count > 0 {
            findings.push(Finding {
                kind: FindingKind::Userinfo { source },
                table: table.to_string(),
                column: column.to_string(),
                count,
            });
        }
    };
    for (table, wanted) in ADDRESS_COLUMNS {
        let present = columns(conn, table)?;
        for column in wanted.iter().filter(|c| present.iter().any(|p| p == *c)) {
            // Zeile der betroffenen Adresse oder der Seite, auf der sie steht.
            let (id, rest) = match *table {
                "urls" => ("id", URLS_ORDER),
                "canonicals" => ("url_id", ""),
                _ => ("NULL", ""),
            };
            let is_target = *table == "urls" && LINK_TARGET_COLUMNS.contains(column);
            let (mut tries, mut source) = (0, None);
            let count = each_with_credentials(conn, (table, column), id, rest, ctx, |id| {
                tries += 1;
                if tries <= MAX_SOURCE_TRIES && source.is_none() {
                    source = referring_page(conn, links, id, is_target)?;
                }
                Ok(())
            })?;
            add(table, column, count, source);
        }
        if *table == "urls" {
            add("links", "target_raw", links.count, links.source.clone());
        }
    }
    // Hier hat die Bereinigung ersetzt; es darf nichts mehr übrig sein.
    let redacted = REDACTED_COLUMNS
        .iter()
        .map(|(table, column)| (*table, *column, "0"));
    for (table, column, single) in [("http_headers", "value", "lower(name) = 'location'")]
        .into_iter()
        .chain(redacted)
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT {column}, {single} FROM {table} \
              WHERE instr({column}, '@') > 0 OR instr({column}, '%') > 0"
        ))?;
        let mut rows = stmt.query([])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            ctx.check()?;
            if let ValueRef::Text(t) = row.get_ref(0)? {
                let text = String::from_utf8_lossy(t);
                count += u64::from(userinfo::redact(&text, row.get(1)?).is_some());
            }
        }
        add(table, column, count, None);
    }
    let start: Option<String> = conn.query_row(
        "SELECT MAX(value) FROM crawl_meta WHERE key = 'start_url'",
        [],
        |r| r.get(0),
    )?;
    add(
        "crawl_meta",
        "start_url",
        u64::from(start.is_some_and(|u| names_credentials(&u))),
        None,
    );
    let osconfig: String = conn.query_row("SELECT osconfig FROM crawl_config", [], |r| r.get(0))?;
    // In der Konfiguration steht eine Adresse irgendwo im Text (Regeln, User-Agent).
    let count = osconfig
        .match_indices("://")
        .filter(|(at, _)| authority_has_userinfo(&osconfig[at + 3..]))
        .count();
    add("crawl_config", "osconfig", count as u64, None);
    Ok(findings)
}

/// Seite, die auf eine Adresse mit Zugangsdaten verweist, ohne Zugangsdaten in ihrer eigenen Adresse. `id` ist diese Seite oder,
/// mit `is_target`, die Zeile der betroffenen Adresse; dann gilt eine Weiterleitung vor einem Link.
fn referring_page(
    conn: &Connection,
    links: &LinkCredentials,
    id: i64,
    is_target: bool,
) -> rusqlite::Result<Option<String>> {
    if !is_target {
        return page_address(conn, "SELECT address FROM urls WHERE id = ?1", id);
    }
    let redirecting = page_address(
        conn,
        "SELECT address FROM urls WHERE redirect_target_id = ?1 ORDER BY id LIMIT 1",
        id,
    )?;
    Ok(redirecting.or_else(|| links.pages.get(&id).cloned()))
}

/// Adresse, die `sql` zu `id` liefert, ohne Zugangsdaten.
fn page_address(conn: &Connection, sql: &str, id: i64) -> rusqlite::Result<Option<String>> {
    let address: Option<String> = conn
        .prepare_cached(sql)?
        .query_row([id], |r| r.get(0))
        .optional()?;
    Ok(address.map(without_userinfo))
}

fn without_userinfo(address: String) -> String {
    userinfo::redact(&address, true).unwrap_or(address)
}

/// Ob eine Adresse Zugangsdaten nennt: vor ihrem eigenen Host oder in einer zweiten Adresse in Pfad oder Abfrage, auch
/// prozentkodiert (dieselbe Erkennung wie bei Antwort-Headern und robots.txt).
fn names_credentials(address: &str) -> bool {
    has_userinfo(address) || userinfo::redact(address, true).is_some()
}

/// Ob eine Adresse, auch eine rohe aus dem Quelltext, vor dem Host Zugangsdaten nennt. `mailto:` und andere Schemata ohne `//`
/// haben keine; bei `http(s)`, `ftp` und `ws(s)` zählen fehlende und umgekehrte Schrägstriche wie im Browser.
fn has_userinfo(raw: &str) -> bool {
    let url: String = raw
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let slash = |c: char| c == '/' || c == '\\';
    let scheme = url.split_once(':').filter(|(s, _)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    let rest = match scheme {
        Some((s, rest)) => match s.to_ascii_lowercase().as_str() {
            "http" | "https" | "ftp" | "ws" | "wss" => {
                return authority_has_userinfo(rest.trim_start_matches(slash))
            }
            "mailto" => return false,
            _ => rest,
        },
        None => url.as_str(),
    };
    let mut chars = rest.chars();
    chars.next().is_some_and(slash)
        && chars.next().is_some_and(slash)
        && authority_has_userinfo(chars.as_str())
}

/// `rest` beginnt hinter `//`.
fn authority_has_userinfo(rest: &str) -> bool {
    let end = rest
        .find(|c: char| {
            matches!(c, '/' | '\\' | '?' | '#' | '"' | '\'' | '<' | '>') || c.is_whitespace()
        })
        .unwrap_or(rest.len());
    rest[..end]
        .rsplit_once('@')
        .is_some_and(|(user, _)| user.chars().any(|c| c != ':'))
}

/// Suchmuster der Geheimnisse; die Kennung ist ihre Stelle in `secrets`, ab 1.
fn secret_needles(secrets: &[&KnownSecret]) -> Builder {
    let mut builder = Builder::default();
    for (tag, secret) in (COOKIE + 1..).zip(secrets) {
        if secret.value.chars().count() >= MIN_SECRET_CHARS && secret.value != REDACTED {
            builder.add_value(tag, &secret.value);
        }
        if let Some(user) = &secret.username {
            let pair = format!("{user}:{}", secret.value);
            // Das kodierte Paar ist lang genug, auch wenn das Kennwort allein zu kurz für die Suche ist.
            if !secret.value.is_empty() && pair.chars().count() >= MIN_SECRET_CHARS {
                builder.add_base64(tag, pair.as_bytes());
            }
        }
    }
    builder
}

/// Entfernt Quelladressen, in denen selbst ein bekanntes Geheimnis steht, etwa ein Token in der Abfrage.
fn drop_secret_sources(findings: &mut [Finding], secrets: &[&KnownSecret]) {
    let needles = secret_needles(secrets).build();
    for finding in findings {
        if let FindingKind::Userinfo { source } = &mut finding.kind {
            let mut hits = BTreeSet::new();
            if let Some(address) = source {
                needles.scan(address.as_bytes(), &mut Vec::new(), &mut hits);
            }
            if !hits.is_empty() {
                *source = None;
            }
        }
    }
}

fn known_values(
    conn: &Connection,
    cookies: &Connection,
    origin: &Origin,
    ctx: &Ctx<'_>,
) -> Result<Vec<Finding>, ShareError> {
    let mut secrets: Vec<_> = ctx
        .request
        .secrets
        .iter()
        .chain(&origin.header_secrets)
        .collect();
    let refusing = secrets.len();
    secrets.extend(&origin.plain_headers);
    let mut builder = secret_needles(&secrets);

    let mut counts: BTreeMap<(Tag, String, String), u64> = BTreeMap::new();
    let mut stmt = cookies.prepare("SELECT value FROM cookie_values")?;
    let mut rows = stmt.query([])?;
    loop {
        let mut exhausted = true;
        while let Some(row) = rows.next()? {
            if let ValueRef::Text(t) = row.get_ref(0)? {
                builder.add_value(COOKIE, &String::from_utf8_lossy(t));
            }
            if builder.size() >= MAX_PATTERN_BYTES {
                exhausted = false;
                break;
            }
        }
        let needles = std::mem::take(&mut builder).build();
        if !needles.is_empty() {
            search(conn, &needles, &mut counts, ctx)?;
        }
        if exhausted {
            break;
        }
    }

    // Gleiche Bezeichnungen (Header-Wert und Token daraus) ergeben eine Meldung; die höhere Zahl gilt.
    let mut merged: BTreeMap<(FindingKind, String, String), u64> = BTreeMap::new();
    for ((tag, table, column), count) in counts {
        let kind = match tag {
            COOKIE => FindingKind::SiteCookie,
            _ => {
                let index = tag as usize - 1;
                let label = secrets[index].label.clone();
                if index < refusing {
                    FindingKind::Secret { label }
                } else {
                    FindingKind::OwnHeader { name: label }
                }
            }
        };
        let entry = merged.entry((kind, table, column)).or_default();
        *entry = (*entry).max(count);
    }
    Ok(merged
        .into_iter()
        .map(|((kind, table, column), count)| Finding {
            kind,
            table,
            column,
            count,
        })
        .collect())
}

/// Ein Durchgang über alle Textspalten und den dekomprimierten Quelltext; zählt je Fundstelle die Zeilen.
fn search(
    conn: &Connection,
    needles: &Needles,
    counts: &mut BTreeMap<(Tag, String, String), u64>,
    ctx: &Ctx<'_>,
) -> Result<(), ShareError> {
    let mut buffers = Buffers::default();
    let mut hits: BTreeSet<Tag> = BTreeSet::new();
    let mut bytes = 0u64;
    let mut reported = 0u64;
    let mut count = |hits: &mut BTreeSet<Tag>, table: &str, column: &str| {
        for tag in std::mem::take(hits) {
            *counts
                .entry((tag, table.to_string(), column.to_string()))
                .or_default() += 1;
        }
    };
    // Die Struktur ist geprüft: Außerhalb der Positivliste gibt es keine Zeilen.
    for table in SHARED_TABLES {
        let mut names = columns(conn, table)?;
        if *table == "page_html" {
            names.retain(|c| c != "body");
        }
        let list: Vec<String> = names.iter().map(|c| quoted(c)).collect();
        let mut stmt = conn.prepare(&format!("SELECT {} FROM {table}", list.join(", ")))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            ctx.step(Phase::Verify, bytes, &mut reported)?;
            for (i, column) in names.iter().enumerate() {
                if let ValueRef::Text(t) | ValueRef::Blob(t) = row.get_ref(i)? {
                    bytes += t.len() as u64;
                    needles.scan(t, &mut buffers.scratch, &mut hits);
                    if !hits.is_empty() {
                        count(&mut hits, table, column);
                    }
                }
            }
        }
    }
    body::for_each(
        conn,
        "SELECT url_id, compression, body_bytes, body FROM page_html ORDER BY url_id",
        MAX_BODY_BYTES,
        |_, source| {
            ctx.step(Phase::Verify, bytes, &mut reported)?;
            // Den Grund eines Lesefehlers meldet `for_each`.
            bytes += needles
                .scan_reader(source, &mut buffers, &mut hits)
                .unwrap_or(0);
            count(&mut hits, "page_html", "body");
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Der Nachweis verlässt sich nicht auf die Bereinigung.
    // spec: CLOUD-011
    #[test]
    fn rows_of_foreign_hosts_fail_the_structure_check() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::migrate(&mut conn, 0, crate::schema::MIGRATIONS).unwrap();
        // Wie die Kopie selbst (`VACUUM INTO`): Die Migrationen lassen eine freie Seite zurück.
        conn.execute_batch("VACUUM").unwrap();
        let table = |conn: &Connection| match structure(conn) {
            Err(ShareError::Structure { table, .. }) => table,
            other => panic!("{other:?}"),
        };
        for (id, origin, internal) in [
            (1, "https://site.test", 1),
            (2, "https://site.test:8443", 0),
            (3, "http://localhost:8900", 0),
        ] {
            conn.execute(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length) \
                 VALUES (?1, ?2 || '/', ?2 || '/', ?2, ?3, 'done', 'link', 0, 1)",
                rusqlite::params![id, origin, internal],
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO robots_files (origin, robots_url, fetch_status, attempts) VALUES ('https://site.test', '', 'ok', 1);
             INSERT INTO http_headers VALUES (1, 'response', 0, 'server', 'x');",
        )
        .unwrap();
        structure(&conn).unwrap();
        for foreign in [
            "https://site.test:8443",
            "http://localhost:8900",
            "http://site.test",
        ] {
            conn.execute(
                "INSERT INTO robots_files (origin, robots_url, fetch_status, attempts) VALUES (?1, '', 'ok', 1)",
                [foreign],
            )
            .unwrap();
            assert_eq!(table(&conn), "robots_files", "{foreign}");
            conn.execute("DELETE FROM robots_files WHERE origin = ?1", [foreign])
                .unwrap();
        }
        conn.execute(
            "INSERT INTO http_headers VALUES (3, 'response', 0, 'server', 'x')",
            [],
        )
        .unwrap();
        assert_eq!(table(&conn), "http_headers");
        conn.execute("DELETE FROM http_headers WHERE url_id = 3", [])
            .unwrap();
        // Zu fremden Hosts ist genau `Content-Length` mit einer reinen Zahl erlaubt.
        for (name, value, allowed) in [
            ("Content-Length", "4711", true),
            ("content-length", "0", true),
            ("content-length", "", false),
            ("content-length", "12a", false),
            ("content-length", "-1", false),
            ("content-length", " 12", false),
            ("content-length", "12\n", false),
            ("content-length", "1.5", false),
            ("content-type", "4711", false),
        ] {
            conn.execute(
                "INSERT INTO http_headers VALUES (3, 'response', 0, ?1, ?2)",
                [name, value],
            )
            .unwrap();
            if allowed {
                structure(&conn).unwrap();
            } else {
                assert_eq!(table(&conn), "http_headers", "{name}: {value:?}");
            }
            conn.execute("DELETE FROM http_headers WHERE url_id = 3", [])
                .unwrap();
        }
        for (expected, insert) in [
            ("page_html", "INSERT INTO page_html (url_id, body) VALUES (3, x'00')"),
            ("canonicals", "INSERT INTO canonicals VALUES (3, 'html', 0, '/', NULL, NULL, 1)"),
            (
                "links",
                "INSERT INTO links (source_id, target_raw, link_type, position, follow) VALUES (3, '/', 'Hyperlink', 0, 1)",
            ),
        ] {
            conn.execute(insert, []).unwrap();
            assert_eq!(table(&conn), expected);
            conn.execute(&format!("DELETE FROM {expected}"), []).unwrap();
        }
        for column in super::super::clean::CONTENT_COLUMNS {
            let read = format!("SELECT {column} FROM urls WHERE id = 3");
            let empty: rusqlite::types::Value = conn.query_row(&read, [], |r| r.get(0)).unwrap();
            let set = format!("UPDATE urls SET {column} = ?1 WHERE id = 3");
            conn.execute(&set, ["7"]).unwrap();
            assert_eq!(table(&conn), "urls", "{column}");
            conn.execute(&set, [empty]).unwrap();
            structure(&conn).unwrap();
        }
    }

    // spec: CLOUD-011
    #[test]
    fn userinfo_is_recognized_only_in_front_of_a_host() {
        for yes in [
            "https://user:pass@host.test/",
            "https://user@host.test",
            "HTTP://user:pass@host.test/a",
            "//user:pass@host.test/a",
            "\\\\user:pass@host.test",
            "http:\\\\user:pass@host.test/",
            " \n https://us\ner:pass@host.test/",
            "https://a@b:c@host.test/",
            "https://:pass@host.test/",
            "sftp://user@host.test/",
        ] {
            assert!(has_userinfo(yes), "{yes}");
        }
        for no in [
            "https://host.test/@name",
            "https://host.test?mail=a@b.test",
            "https://host.test#a@b",
            "https://@host.test/",
            "https://host.test/x//y@z",
            "mailto:a@b.test",
            "mailto://a@b.test",
            "/pfad/a@b",
            "a@b.test",
            "tel:123@4",
            "javascript:x('a@b')",
            "",
        ] {
            assert!(!has_userinfo(no), "{no}");
        }
    }
}
