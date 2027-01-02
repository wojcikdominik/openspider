//! Redaktion einzelner URLs für Meldungen und Protokolle (OUT-243). `os_fetch::redact` reicht [`url`] weiter und ergänzt
//! Header und Freitext.

/// Platzhalter für geschwärzte Werte.
pub const REDACTED: &str = "<redacted>";

/// Query-Parameter, deren Wert geschwärzt wird (Namen klein).
const SENSITIVE_PARAMS: &[&str] = &[
    "key",
    "api_key",
    "token",
    "access_token",
    "password",
    "secret",
];

/// Schemas ohne Zugangsdaten: Ein `@` darin gehört zur Adresse oder zum Inhalt.
const OPAQUE_SCHEMES: &[&str] = &[
    "about",
    "blob",
    "cid",
    "data",
    "javascript",
    "mailto",
    "mid",
    "sip",
    "sips",
    "sms",
    "tel",
    "urn",
    "xmpp",
];

/// URL ohne Zugangsdaten und geheime Query-Parameter: `https://user:pass@host/?token=x`
/// wird zu `https://<redacted>@host/?token=<redacted>`.
///
/// Arbeitet rein textuell, damit auch nicht parsebare Adressen (Fehlerfälle) und Nutzereingaben ohne Schema
/// (`//user:pass@host`, `user:pass@host`) geschützt sind. Leerraum am Anfang, Backslashes und eine abweichende Zahl von
/// Schrägstrichen zählen wie im URL-Standard. Ein `@` nur im Pfad bleibt stehen.
pub fn url(u: &str) -> String {
    let masked = redact_userinfo(u);
    let (before_fragment, fragment) = match masked.find('#') {
        Some(i) => (&masked[..i], &masked[i..]),
        None => (masked.as_str(), ""),
    };
    match before_fragment.split_once('?') {
        Some((base, query)) => format!("{base}?{}{fragment}", redact_query(query)),
        None => masked,
    }
}

/// Anfang des Autoritätsteils.
struct Authority {
    start: usize,
    /// Mit Schrägstrichen eingeleitet.
    slashes: bool,
    /// Eingabe ohne Schema und Schrägstriche: nur `name:kennwort@…` gilt als Zugangsdaten, `name@…` ist eine Mailadresse.
    bare: bool,
}

const fn is_ignored(b: u8) -> bool {
    matches!(b, b'\t' | b'\r' | b'\n')
}

fn is_delimiter(c: char) -> bool {
    matches!(c, '/' | '\\' | '?' | '#')
}

fn authority(u: &str) -> Option<Authority> {
    let lead = u.len()
        - u.trim_start_matches(|c: char| c <= ' ' || c.is_whitespace())
            .len();
    let text = &u[lead..];
    let scheme = text
        .find(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.' | '\t' | '\r' | '\n'))
        })
        .filter(|&i| {
            text[i..].starts_with(':') && text.starts_with(|c: char| c.is_ascii_alphabetic())
        })
        .map(|i| {
            let name: String = text[..i]
                .chars()
                .filter(char::is_ascii_graphic)
                .map(|c| c.to_ascii_lowercase())
                .collect();
            (name, lead + i + 1)
        });
    let after = scheme.as_ref().map_or(lead, |(_, end)| *end);
    // Stellen hinter jedem führenden Schrägstrich.
    let mut ends = Vec::new();
    for (i, b) in u.bytes().enumerate().skip(after) {
        match b {
            b'/' | b'\\' => ends.push(i + 1),
            b if is_ignored(b) => {}
            _ => break,
        }
    }
    let all = ends.last().copied().unwrap_or(after);
    let slashes = !ends.is_empty();
    let bare = Authority {
        start: lead,
        slashes: false,
        bare: true,
    };
    let found = |start| Authority {
        start,
        slashes,
        bare: false,
    };
    match (scheme.as_ref().map(|(name, _)| name.as_str()), ends.len()) {
        // Bei diesen Schemas ist die Zahl der Schrägstriche gleichgültig (`http:/user:pass@host`).
        (Some("http" | "https" | "ftp" | "ws" | "wss"), _) => Some(found(all)),
        (Some(_), 2..) => Some(found(ends[1])),
        (Some(name), 0) if !OPAQUE_SCHEMES.contains(&name) => Some(bare),
        (None, 0) => Some(bare),
        (None, 2..) => Some(found(all)),
        _ => None,
    }
}

/// Ende der Zugangsdaten (Stelle des `@`) im Text ab dem Autoritätsteil.
fn userinfo_end(rest: &str, a: &Authority) -> Option<usize> {
    let end = rest.find(is_delimiter).unwrap_or(rest.len());
    let authority = &rest[..end];
    if let Some(at) = authority.rfind('@') {
        return (!a.bare || authority[..at].contains(':')).then_some(at);
    }
    // `user:pa/ss@host`: Ein Trennzeichen im Kennwort beendet den Autoritätsteil zu früh. Dann steht hinter dem Doppelpunkt
    // keine Portnummer.
    let broken = a.slashes
        && !authority.starts_with('[')
        && authority
            .split_once(':')
            .is_some_and(|(_, port)| port.bytes().any(|b| !b.is_ascii_digit()));
    if !broken {
        return None;
    }
    let first = end + rest[end..].find('@')?;
    let host = rest[first..]
        .find(is_delimiter)
        .map_or(rest.len(), |i| first + i);
    rest[..host].rfind('@')
}

/// Bereich der Zugangsdaten (ohne das `@`).
fn userinfo(u: &str) -> Option<std::ops::Range<usize>> {
    if let Some(a) = authority(u) {
        if let Some(at) = userinfo_end(&u[a.start..], &a) {
            return Some(a.start..a.start + at);
        }
    }
    // Eine Adresse hinter einem Vorspann (`view-source:https://…`).
    let base = &u[..u.find(['?', '#']).unwrap_or(u.len())];
    let start = base.find("://").map(|i| i + 3)?;
    let end = base[start..]
        .find(is_delimiter)
        .map_or(base.len(), |i| start + i);
    let at = base[start..end].rfind('@')?;
    Some(start..start + at)
}

/// Ersetzt die Zugangsdaten vor `@` durch `<redacted>`.
fn redact_userinfo(u: &str) -> String {
    match userinfo(u) {
        Some(found) => format!("{}{REDACTED}{}", &u[..found.start], &u[found.end..]),
        None => u.to_string(),
    }
}

/// Dieselbe Adresse ohne `nutzer:kennwort@`; alles andere bleibt, wie es geschrieben ist. Für die Anzeige von Adressen aus
/// Dateien, die vor der Klarstellung zu CRAWL-001 (29.12.2026) entstanden sind.
pub fn without_userinfo(u: &str) -> String {
    match userinfo(u) {
        Some(found) => format!("{}{}", &u[..found.start], &u[found.end + 1..]),
        None => u.to_string(),
    }
}

fn redact_query(q: &str) -> String {
    q.split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, _)) if is_sensitive_param(name) => format!("{name}={REDACTED}"),
            _ => pair.to_string(),
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn is_sensitive_param(name: &str) -> bool {
    let decoded = percent_decode_lossy(name).to_ascii_lowercase();
    SENSITIVE_PARAMS.contains(&decoded.as_str())
}

/// Minimale Prozent-Dekodierung nur für den Vergleich von Parameternamen.
fn percent_decode_lossy(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-243
    // spec: CRAWL-148
    #[test]
    fn userinfo_is_masked_in_every_spelling() {
        for (input, want) in [
            ("//u:p@h.test/k.xml", "//<redacted>@h.test/k.xml"),
            ("  //u:p@h.test/k.xml", "  //<redacted>@h.test/k.xml"),
            ("\t\nhttps://u:p@h.test/", "\t\nhttps://<redacted>@h.test/"),
            (r"\\u:p@h.test\k.xml", r"\\<redacted>@h.test\k.xml"),
            (r"/\u:p@h.test/k.xml", r"/\<redacted>@h.test/k.xml"),
            ("///u:p@h.test/k.xml", "///<redacted>@h.test/k.xml"),
            ("http:/u:p@h.test/k", "http:/<redacted>@h.test/k"),
            ("http:u:p@h.test/k", "http:<redacted>@h.test/k"),
            ("HTTP:///u:p@h.test/k", "HTTP:///<redacted>@h.test/k"),
            ("https:u:p@", "https:<redacted>@"),
            (r"https:\\u:p@h.test\k@l", r"https:\\<redacted>@h.test\k@l"),
            ("ht\ttp://u:p@h.test/", "ht\ttp://<redacted>@h.test/"),
            ("ftp://u:p@h.test/k", "ftp://<redacted>@h.test/k"),
            ("//u@h.test/", "//<redacted>@h.test/"),
            ("u:p@h.test/k.xml", "<redacted>@h.test/k.xml"),
            ("vor_name:p@h.test/k.xml", "<redacted>@h.test/k.xml"),
            ("//u:p@ss@h.test/", "//<redacted>@h.test/"),
            // Trennzeichen im Kennwort
            ("https://u:p/s@h.test/a@b", "https://<redacted>@h.test/a@b"),
            ("https://u:p#s@h.test/", "https://<redacted>@h.test/"),
            (
                "//u:p?s@h.test/?token=x",
                "//<redacted>@h.test/?token=<redacted>",
            ),
            (
                "view-source:https://u:p@h.test/",
                "view-source:https://<redacted>@h.test/",
            ),
        ] {
            assert_eq!(url(input), want, "{input:?}");
        }
    }

    // spec: CRAWL-001
    #[test]
    fn userinfo_can_be_left_out() {
        for (input, want) in [
            ("https://u:p@h.test/a?x=1#t", "https://h.test/a?x=1#t"),
            ("u:p@h.test/a", "h.test/a"),
            ("https://u@h.test/", "https://h.test/"),
            ("https://h.test/a@b", "https://h.test/a@b"),
            ("a@b.test", "a@b.test"),
        ] {
            assert_eq!(without_userinfo(input), want, "{input:?}");
        }
    }

    // spec: OUT-243
    // spec: CRAWL-148
    #[test]
    fn an_at_sign_outside_the_authority_stays() {
        for same in [
            "//h.test/a@b",
            "//h.test:8080/a@b",
            r"\\h.test\a@b",
            "https://h.test/a:b@c",
            "https://h.test?mail=a@b.test",
            "https://h.test:8080/#a@b",
            "http://[::1]:80/a@b",
            "/a:b@c",
            "karten/a:b@c.xml",
            "?x=a:b@c",
            "a@b.test",
            "localhost:8080/a@b",
            "mailto:a@b.test",
            "javascript:f('a:b@c')",
            "file:///a@b",
            "",
            "  ",
            "https://",
        ] {
            assert_eq!(url(same), same, "{same:?}");
        }
    }
}
