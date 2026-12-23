//! Zugangsdaten in Adressen mitten in einem Text: Antwort-Header und robots.txt (CLOUD-011).
//!
//! Gesucht wird der Teil vor dem `@` einer Adresse (`schema://user:pass@host`, `//user@host`). Trenner und `@` dürfen einzeln
//! im Klartext oder prozentkodiert stehen, auch mehrfach. Gesucht wird deshalb im vollständig dekodierten Text, in dem jedes
//! Zeichen weiß, wie oft es kodiert war: Tiefer kodierte Zeichen als die Schrägstriche einer Adresse gehören zu ihrem Inhalt und
//! beenden sie nicht. Geändert wird nur die betroffene Stelle im Original; außerhalb einer Adresse, in ihrem Pfad und in ihrer
//! Abfrage bleibt jedes `@` unangetastet. Bereinigung und Nachweis benutzen dieselbe Funktion.

/// Steht anstelle der Zugangsdaten.
pub(super) const REMOVED: &str = "<entfernt>";

/// So oft wird Prozentkodierung aufgelöst.
const MAX_DECODE: u8 = 3;

/// Schemata, bei denen Browser auch mit fehlenden oder überzähligen Schrägstrichen eine Adresse lesen.
const SPECIAL: &[&str] = &["http", "https", "ftp", "ws", "wss"];

/// Ein dekodiertes Byte und seine Stelle im Text.
#[derive(Clone, Copy)]
struct Item {
    byte: u8,
    /// So oft war das Zeichen kodiert; 0 = Klartext.
    depth: u8,
    start: usize,
    end: usize,
}

/// Trenner einer Adresse.
struct Address {
    /// Anfang samt Schema.
    start: usize,
    /// Erstes Zeichen hinter den Schrägstrichen.
    authority: usize,
    /// Kodierung der Schrägstriche; 0 ohne Schrägstriche.
    depth: u8,
}

/// Ersetzt alle Zugangsdaten durch [`REMOVED`]; `None`, wenn es keine gibt. `single`: Der ganze Text ist eine Adresse
/// (`Location`), Leerzeichen beenden sie also nicht. Der Aufwand wächst linear mit der Länge.
pub(super) fn redact(text: &str, single: bool) -> Option<String> {
    if !text.contains(['@', '%']) {
        return None;
    }
    let found = find(&decoded(text), single);
    if found.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end) in found {
        out.push_str(&text[at..start]);
        out.push_str(REMOVED);
        at = end;
    }
    out.push_str(&text[at..]);
    Some(out)
}

fn decoded(text: &str) -> Vec<Item> {
    let mut items: Vec<Item> = text
        .bytes()
        .enumerate()
        .map(|(i, byte)| Item {
            byte,
            depth: 0,
            start: i,
            end: i + 1,
        })
        .collect();
    for _ in 0..MAX_DECODE {
        match decode(&items) {
            Some(next) => items = next,
            None => break,
        }
    }
    items
}

/// Löst eine Stufe Prozentkodierung auf; `None`, wenn es keine mehr gibt.
fn decode(items: &[Item]) -> Option<Vec<Item>> {
    let hex = |i: usize| {
        items
            .get(i)
            .and_then(|item| char::from(item.byte).to_digit(16))
    };
    let mut out = Vec::with_capacity(items.len());
    let mut any = false;
    let mut i = 0;
    while let Some(item) = items.get(i) {
        match (hex(i + 1), hex(i + 2)) {
            (Some(high), Some(low)) if item.byte == b'%' => {
                out.push(Item {
                    byte: (high * 16 + low) as u8,
                    depth: item.depth + 1,
                    start: item.start,
                    end: items[i + 2].end,
                });
                any = true;
                i += 3;
            }
            _ => {
                out.push(*item);
                i += 1;
            }
        }
    }
    any.then_some(out)
}

fn find(items: &[Item], single: bool) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let Some(address) = address_at(items, i) else {
            i += 1;
            continue;
        };
        let opener = address.start.checked_sub(1).map(|p| items[p]);
        let rest = &items[address.authority..];
        let len = rest
            .iter()
            .position(|item| ends_authority(*item, &address, opener, single))
            .unwrap_or(rest.len());
        if let Some(at) = rest[..len].iter().rposition(|i| i.byte == b'@') {
            let user = &rest[..at];
            let removed = user.iter().map(|i| i.byte).eq(REMOVED.bytes());
            if user.iter().any(|i| i.byte != b':') && !removed {
                found.push((user[0].start, user[at - 1].end));
            }
        }
        // `https://a.test,https://…`: Der Doppelpunkt am Ende gehört zum Schema der nächsten Adresse.
        let next_scheme = usize::from(len > 0 && rest[len - 1].byte == b':');
        i = (address.authority + len - next_scheme).max(i + 1);
    }
    found
}

/// Ob bei `i` der Trenner einer Adresse beginnt: `:` nach einem Schema oder `//` am Anfang einer schemalosen Adresse.
fn address_at(items: &[Item], i: usize) -> Option<Address> {
    let slash = |i: usize| items.get(i).is_some_and(|i| matches!(i.byte, b'/' | b'\\'));
    let address = |start: usize, slashes: usize, authority: usize| Address {
        start,
        authority,
        depth: items[slashes..authority]
            .iter()
            .map(|i| i.depth)
            .max()
            .unwrap_or(0),
    };
    let skip_slashes = |mut i: usize| {
        while slash(i) {
            i += 1;
        }
        i
    };
    if items[i].byte == b':' {
        let mut start = i;
        while start > 0
            && (items[start - 1].byte.is_ascii_alphanumeric()
                || matches!(items[start - 1].byte, b'+' | b'-' | b'.'))
        {
            start -= 1;
        }
        while start < i && !items[start].byte.is_ascii_alphabetic() {
            start += 1;
        }
        let is = |name: &str| {
            items[start..i]
                .iter()
                .map(|i| i.byte.to_ascii_lowercase())
                .eq(name.bytes())
        };
        return if SPECIAL.iter().any(|name| is(name)) {
            Some(address(start, i + 1, skip_slashes(i + 1)))
        } else if start < i && !is("mailto") && slash(i + 1) && slash(i + 2) {
            Some(address(start, i + 1, i + 3))
        } else {
            None
        };
    }
    // `//` im Pfad (`/a//b@c`) ist keine Adresse.
    let begins = i.checked_sub(1).is_none_or(|p| {
        let before = items[p];
        before.depth <= items[i].depth
            && (before.byte.is_ascii_whitespace()
                || matches!(
                    before.byte,
                    b'"' | b'\'' | b'<' | b'(' | b'[' | b'=' | b',' | b';'
                ))
    });
    (slash(i) && slash(i + 1) && begins).then(|| address(i, i, skip_slashes(i)))
}

fn ends_authority(item: Item, address: &Address, opener: Option<Item>, single: bool) -> bool {
    // Trennt in der äußeren Abfrage den nächsten Parameter ab; ebenso oft kodiert wie die Adresse gehört es zum Kennwort.
    if item.byte == b'&' {
        return item.depth < address.depth
            || opener.is_some_and(|o| o.byte == b'=' && item.depth <= o.depth);
    }
    if item.depth > address.depth {
        return false;
    }
    let opened_by = |byte: u8| opener.is_some_and(|o| o.byte == byte);
    match item.byte {
        b'/' | b'\\' | b'?' | b'#' => true,
        // Anführungszeichen und Klammern sind in Kennwörtern möglich und beenden nur, was sie geöffnet haben.
        b'"' | b'\'' => opened_by(item.byte),
        b'>' => opened_by(b'<'),
        b')' => opened_by(b'('),
        other => other.is_ascii_whitespace() && !(single && item.depth == 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CLOUD-011
    #[test]
    fn only_the_credentials_are_replaced() {
        for (text, expected) in [
            ("https://u:p@h.test/a", "https://<entfernt>@h.test/a"),
            ("HtTpS://u@h.test", "HtTpS://<entfernt>@h.test"),
            ("https://u:p@w@h.test/", "https://<entfernt>@h.test/"),
            ("https://:p@h.test/", "https://<entfernt>@h.test/"),
            ("https:/u:p@h.test/", "https:/<entfernt>@h.test/"),
            ("https:\\\\u:p@h.test/", "https:\\\\<entfernt>@h.test/"),
            ("sftp://u:p@h.test/", "sftp://<entfernt>@h.test/"),
            ("//u:p@h.test/", "//<entfernt>@h.test/"),
            ("0;url=//u:p@h.test/", "0;url=//<entfernt>@h.test/"),
            ("https://u%40x:p%2F@h.test/", "https://<entfernt>@h.test/"),
            ("https://ü:ö@h.test/ä", "https://<entfernt>@h.test/ä"),
            (
                "a https://u:p@h.test, http://v:q@i.test b",
                "a https://<entfernt>@h.test, http://<entfernt>@i.test b",
            ),
            // Adresse in der Abfrage einer anderen, unkodiert, ein- und zweifach kodiert.
            (
                "https://a.test/?n=https://u:p@h.test/",
                "https://a.test/?n=https://<entfernt>@h.test/",
            ),
            (
                "https://a.test/?n=https%3a%2f%2fu%3Ap%26q%40h.test&m=x%40y",
                "https://a.test/?n=https%3a%2f%2f<entfernt>%40h.test&m=x%40y",
            ),
            (
                "https://a.test/?n=https%253A%252F%252Fu%253Ap%2540h.test",
                "https://a.test/?n=https%253A%252F%252F<entfernt>%2540h.test",
            ),
        ] {
            let once = redact(text, false).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(once, expected);
            assert_eq!(redact(&once, false), None, "{text}");
            assert_eq!(redact(&once, true), None, "{text}");
        }
        assert_eq!(
            redact("https://u r:p@h.test/", true).as_deref(),
            Some("https://<entfernt>@h.test/")
        );
    }

    /// Jedes Zeichen aus `:`, `/` und `@` steht für sich im Klartext, einfach (groß, klein) oder doppelt kodiert.
    // spec: CLOUD-011
    #[test]
    fn separators_may_be_encoded_one_by_one() {
        let forms = |c: char| -> Vec<String> {
            let hex = format!("{:02X}", c as u32);
            vec![
                c.to_string(),
                format!("%{hex}"),
                format!("%{}", hex.to_lowercase()),
                format!("%25{hex}"),
            ]
        };
        for colon in forms(':') {
            for slash in forms('/') {
                for inner in forms(':') {
                    for at in forms('@') {
                        for (before, after) in [
                            ("", "/x"),
                            ("https://example.org/login?weiter=", "/x&a=1"),
                            ("https://example.org/login?weiter=", "&mail=a%40b.example"),
                            ("Sitemap: ", "/s.xml\n# kontakt@example.org"),
                        ] {
                            let address = |user: &str| {
                                format!("{before}https{colon}{slash}{slash}{user}{at}ziel.example{after}")
                            };
                            let text = address(&format!("nutzer{inner}kennwort"));
                            let clean = redact(&text, false);
                            assert_eq!(clean.as_deref(), Some(&*address(REMOVED)), "{text}");
                            assert_eq!(redact(&address(REMOVED), false), None, "{text}");
                            // Ohne Zugangsdaten bleibt dieselbe Adresse unverändert.
                            let plain = text.replace(&format!("nutzer{inner}kennwort{at}"), "");
                            assert_eq!(redact(&plain, false), None, "{plain}");
                        }
                    }
                }
            }
        }
    }

    // spec: CLOUD-011
    #[test]
    fn deeper_encoded_characters_belong_to_the_password() {
        for (text, expected) in [
            (
                "https://u:p%2Fq%40h.test/a",
                "https://<entfernt>%40h.test/a",
            ),
            (
                "https://u:p%20q%26r%40h.test/a",
                "https://<entfernt>%40h.test/a",
            ),
            (
                "https://a.test/?n=https%3A%2F%2Fu%3Ap%252Fq%40h.test%2Fa",
                "https://a.test/?n=https%3A%2F%2F<entfernt>%40h.test%2Fa",
            ),
            (
                "https://a.test,https://u:p@h.test/,https://v:q%40i.test/",
                "https://a.test,https://<entfernt>@h.test/,https://<entfernt>%40i.test/",
            ),
        ] {
            assert_eq!(redact(text, false).as_deref(), Some(expected));
            assert_eq!(redact(expected, false), None, "{expected}");
        }
    }

    // 2 MB je Muster: Bei quadratischem Aufwand liefe der Test stundenlang.
    // spec: CLOUD-011
    #[test]
    fn long_texts_are_read_in_one_pass() {
        for pattern in [
            "https:",
            "//",
            "a//",
            "=//",
            "https://",
            "https://a@",
            "%25",
            "%2540",
            ":@",
            "x",
        ] {
            let text = pattern.repeat(2_000_000 / pattern.len());
            let once = redact(&format!("{text}@"), false).unwrap_or(text);
            assert!(!once.is_empty());
        }
    }

    // spec: CLOUD-011
    #[test]
    fn other_at_signs_stay() {
        for text in [
            "# kontakt@example.org",
            "mailto:a@b.test",
            "<mailto:a@b.test>",
            "https://h.test/@name",
            "https://h.test/a//b@c",
            "https://h.test?mail=a@b.test",
            "https://h.test/?mail=a%40b.test",
            "https://h.test/?u=https%3A%2F%2Fi.test%2F&mail=a%40b.test",
            "https://h.test/?u=https%3A%2F%2Fi.test&mail=a@b.test",
            "https://h.test#a@b",
            "https://h.test/a:b@c",
            "https://h.test/a%3Ab%40c",
            "https://h.test/a%2F%2Fb%40c",
            "?mail=a%40b.example",
            "/login?mail=a%2540b.example",
            "https://h.test/?u=https://i.test&mail=a@b.test",
            "https://h.test/?u=https://i.test&mail=a%40b.test",
            "https://h.test/?u=https%3A%2F%2Fi.test%2Fuser%40x",
            "https://h.test/?u=https%3A%2F%2Fi.test%3Fmail%3Da%40b.test",
            "https://@h.test/",
            "https: data: a@b.test",
            "Disallow: /*//x@y",
            "100% a@b.test %zz",
            "<https://h.test>; title=\"a@b.test\"",
            "",
        ] {
            for single in [false, true] {
                if single && text.contains(' ') {
                    continue;
                }
                assert_eq!(redact(text, single), None, "{text}");
            }
        }
    }
}
