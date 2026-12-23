//! Zugangsdaten in Adressen mitten in einem Text: Antwort-Header und robots.txt (CLOUD-011).
//!
//! Gesucht wird der Teil vor dem `@` einer Adresse (`schema://user:pass@host`, `//user@host`). Eine Adresse kann selbst
//! prozentkodiert in der Abfrage einer anderen stehen; deshalb läuft die Suche zusätzlich über den ein- und mehrfach
//! dekodierten Text, ändert aber nur die betroffene Stelle im Original. Außerhalb einer Adresse, in ihrem Pfad und in ihrer
//! Abfrage bleibt jedes `@` unangetastet.

/// Steht anstelle der Zugangsdaten.
pub(super) const REMOVED: &str = "<entfernt>";

/// So oft wird Prozentkodierung aufgelöst.
const MAX_DECODE: usize = 3;

/// Schemata, bei denen Browser auch mit fehlenden oder überzähligen Schrägstrichen eine Adresse lesen.
const SPECIAL: &[&str] = &["http", "https", "ftp", "ws", "wss"];

/// Ein (dekodiertes) Byte und seine Stelle im Text.
#[derive(Clone, Copy)]
struct Item {
    byte: u8,
    /// Auf der untersuchten Stufe aus `%XX` entstanden.
    encoded: bool,
    start: usize,
    end: usize,
}

/// Ersetzt alle Zugangsdaten durch [`REMOVED`]; `None`, wenn es keine gibt. `single`: Der ganze Text ist eine Adresse
/// (`Location`), Leerzeichen beenden sie also nicht.
pub(super) fn redact(text: &str, single: bool) -> Option<String> {
    let mut current: Option<String> = None;
    // Jede Runde entfernt mindestens eine Stelle; der Platzhalter selbst zählt nicht als Fund.
    loop {
        let source = current.as_deref().unwrap_or(text);
        let Some(found) = first_level_with_findings(source, single) else {
            return current;
        };
        let mut out = String::with_capacity(source.len());
        let mut at = 0;
        for (start, end) in found {
            out.push_str(&source[at..start]);
            out.push_str(REMOVED);
            at = end;
        }
        out.push_str(&source[at..]);
        current = Some(out);
    }
}

fn first_level_with_findings(text: &str, single: bool) -> Option<Vec<(usize, usize)>> {
    if !text.contains(['@', '%']) {
        return None;
    }
    let mut items: Vec<Item> = text
        .bytes()
        .enumerate()
        .map(|(i, byte)| Item {
            byte,
            encoded: false,
            start: i,
            end: i + 1,
        })
        .collect();
    for level in 0..=MAX_DECODE {
        let found = find(&items, level > 0, single);
        if !found.is_empty() {
            return Some(found);
        }
        items = decode(&items)?;
    }
    None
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
                    encoded: true,
                    start: item.start,
                    end: items[i + 2].end,
                });
                any = true;
                i += 3;
            }
            _ => {
                out.push(Item {
                    encoded: false,
                    ..*item
                });
                i += 1;
            }
        }
    }
    any.then_some(out)
}

fn find(items: &[Item], decoded: bool, single: bool) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let Some((start, authority)) = address_at(items, i) else {
            i += 1;
            continue;
        };
        // Auf einer dekodierten Stufe zählen nur Adressen, deren Trenner kodiert waren; die übrigen sind schon geprüft.
        if decoded && !items[i..authority].iter().any(|item| item.encoded) {
            i += 1;
            continue;
        }
        let opener = start.checked_sub(1).map(|p| items[p].byte);
        let end = items[authority..]
            .iter()
            .position(|item| ends_authority(*item, opener, decoded, single))
            .map_or(items.len(), |n| authority + n);
        if let Some(at) = items[authority..end].iter().rposition(|i| i.byte == b'@') {
            let user = &items[authority..authority + at];
            let removed = user.iter().map(|i| i.byte).eq(REMOVED.bytes());
            if user.iter().any(|i| i.byte != b':') && !removed {
                found.push((user[0].start, user[user.len() - 1].end));
            }
        }
        i = end.max(i + 1);
    }
    found
}

/// Ob bei `i` der Trenner einer Adresse beginnt (`:` nach einem Schema oder `//` am Anfang einer schemalosen Adresse).
/// Liefert den Anfang der Adresse und den des Teils hinter den Schrägstrichen.
fn address_at(items: &[Item], i: usize) -> Option<(usize, usize)> {
    let slash = |i: usize| items.get(i).is_some_and(|i| matches!(i.byte, b'/' | b'\\'));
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
        let scheme: String = items[start..i]
            .iter()
            .map(|i| char::from(i.byte.to_ascii_lowercase()))
            .collect();
        return if SPECIAL.contains(&scheme.as_str()) {
            Some((start, skip_slashes(i + 1)))
        } else if !scheme.is_empty() && scheme != "mailto" && slash(i + 1) && slash(i + 2) {
            Some((start, i + 3))
        } else {
            None
        };
    }
    // `//` im Pfad (`/a//b@c`) ist keine Adresse.
    let begins = i.checked_sub(1).is_none_or(|p| {
        let before = items[p].byte;
        before.is_ascii_whitespace()
            || matches!(
                before,
                b'"' | b'\'' | b'<' | b'(' | b'[' | b'=' | b',' | b';'
            )
    });
    (slash(i) && slash(i + 1) && begins).then(|| (i, skip_slashes(i)))
}

fn ends_authority(item: Item, opener: Option<u8>, decoded: bool, single: bool) -> bool {
    match item.byte {
        b'/' | b'\\' | b'?' | b'#' => true,
        // Trennt in der äußeren Abfrage den nächsten Parameter ab; kodiert gehört es zum Kennwort.
        b'&' => decoded && !item.encoded,
        // Anführungszeichen und Klammern sind in Kennwörtern möglich und beenden nur, was sie geöffnet haben.
        b'"' | b'\'' => opener == Some(item.byte),
        b'>' => opener == Some(b'<'),
        b')' => opener == Some(b'('),
        b']' => false,
        other => !single && other.is_ascii_whitespace(),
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
