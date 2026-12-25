//! Alte Adressen aus einer URL-Liste (AI-080): TXT mit einer Adresse je Zeile oder CSV, optional mit den Spalten `Title`,
//! `H1` und `Text`.
use std::collections::HashMap;

use super::{normalize, OldPage};

/// Gelesene Liste.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedList {
    pub pages: Vec<OldPage>,
    /// Zusammengeführte Wiederholungen.
    pub duplicates: usize,
    /// Zeilen ohne Webadresse (Nummer ab 1).
    pub invalid_lines: Vec<usize>,
    /// Enthält die Liste eine Inhaltsspalte?
    pub has_content: bool,
}

/// Liest UTF-8 (mit und ohne BOM), UTF-16 mit BOM und sonst Windows-1252-nahe Einzelbytes (Latin-1).
pub fn decode(bytes: &[u8]) -> String {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| read([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => std::str::from_utf8(bytes).map_or_else(
            |_| bytes.iter().map(|b| char::from(*b)).collect(),
            str::to_string,
        ),
    }
}

/// Zeilen einer CSV mit Anführungszeichen nach RFC 4180, jeweils mit der Nummer ihrer ersten Zeile.
fn records(text: &str, separator: char) -> Vec<(usize, Vec<String>)> {
    let mut out = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut field = String::new();
    let (mut quoted, mut line, mut start) = (false, 1, 1);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.trim().is_empty() => {
                field.clear();
                quoted = true;
            }
            _ if quoted => field.push(c),
            '\n' => {
                fields.push(std::mem::take(&mut field));
                out.push((start, std::mem::take(&mut fields)));
                start = line;
            }
            '\r' => {}
            _ if c == separator => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !fields.is_empty() {
        fields.push(field);
        out.push((start, fields));
    }
    out
}

/// Spalten der Kopfzeile; `None`, wenn die erste Zeile schon eine Adresse ist.
struct Columns {
    address: usize,
    title: Option<usize>,
    h1: Option<usize>,
    text: Option<usize>,
}

impl Columns {
    fn of(header: &[String]) -> Option<Self> {
        let find = |names: &[&str]| {
            header
                .iter()
                .position(|h| names.iter().any(|n| h.trim().eq_ignore_ascii_case(n)))
        };
        Some(Self {
            address: find(&["address", "url", "source", "adresse", "old address"])?,
            title: find(&["title", "title 1"]),
            h1: find(&["h1", "h1-1"]),
            text: find(&["text"]),
        })
    }
}

/// Liest eine Liste. Gleiche Adressen werden zusammengeführt; die erste mit Inhalt liefert Title, H1 und Text.
pub fn parse_list(text: &str) -> ParsedList {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    // Eine Adresse darf Komma und Semikolon enthalten; getrennt wird deshalb nur mit Kopfzeile.
    let header = [',', ';', '\t'].into_iter().find_map(|separator| {
        let (_, fields) = records(first, separator).into_iter().next()?;
        Columns::of(&fields).map(|c| (separator, c))
    });
    let mut out = ParsedList::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<(usize, Vec<String>)> = match &header {
        Some((separator, _)) => records(text, *separator),
        None => text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, vec![l.trim().trim_matches('"').to_string()]))
            .collect(),
    };
    rows.retain(|(_, fields)| fields.iter().any(|f| !f.trim().is_empty()));
    if header.is_some() {
        rows.remove(0);
    }
    let columns = header.map_or(
        Columns {
            address: 0,
            title: None,
            h1: None,
            text: None,
        },
        |(_, c)| c,
    );
    out.has_content = columns.title.is_some() || columns.h1.is_some() || columns.text.is_some();
    for (line, fields) in &rows {
        let cell = |column: Option<usize>| {
            let text = fields.get(column?)?.trim();
            (!text.is_empty()).then(|| text.to_string())
        };
        let Some(url) = cell(Some(columns.address)).and_then(|a| normalize::parse(&a)) else {
            out.invalid_lines.push(*line);
            continue;
        };
        let page = OldPage {
            address: url.to_string(),
            title: cell(columns.title),
            h1: cell(columns.h1),
            text: cell(columns.text),
            ..OldPage::default()
        };
        match index.get(&page.address) {
            Some(&known) => {
                out.duplicates += 1;
                let known: &mut OldPage = &mut out.pages[known];
                known.title = known.title.take().or(page.title);
                known.h1 = known.h1.take().or(page.h1);
                known.text = known.text.take().or(page.text);
            }
            None => {
                index.insert(page.address.clone(), out.pages.len());
                out.pages.push(page);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(list: &ParsedList) -> Vec<&str> {
        list.pages.iter().map(|p| &*p.address).collect()
    }

    // spec: AI-080
    #[test]
    fn plain_list_merges_duplicates_and_reports_unusable_lines() {
        let list = parse_list(
            "https://alt.example/a\r\n\r\nalt.example/b,1\nhttps://alt.example/a#oben\nkein link\n",
        );
        assert_eq!(
            addresses(&list),
            ["https://alt.example/a", "https://alt.example/b,1"]
        );
        assert_eq!(list.duplicates, 1);
        assert_eq!(list.invalid_lines, [5]);
        assert!(!list.has_content);
    }

    // spec: AI-080
    #[test]
    fn csv_with_content_columns_in_any_order() {
        for sep in [",", ";", "\t"] {
            let text = [
                format!("Title{sep}URL{sep}Text{sep}H1"),
                format!("\"Rot{sep} \"\"neu\"\"\"{sep}https://alt.example/a{sep}\"Zeile 1\nZeile 2\"{sep}Eins"),
                format!("{sep}https://alt.example/b{sep}{sep}"),
            ]
            .join("\n");
            let list = parse_list(&text);
            assert_eq!(
                addresses(&list),
                ["https://alt.example/a", "https://alt.example/b"]
            );
            let a = &list.pages[0];
            assert_eq!(a.title, Some(format!("Rot{sep} \"neu\"")));
            assert_eq!(a.text.as_deref(), Some("Zeile 1\nZeile 2"));
            assert_eq!(a.h1.as_deref(), Some("Eins"));
            assert!(list.has_content && list.invalid_lines.is_empty());
        }
    }

    // spec: AI-080
    #[test]
    fn reads_common_encodings() {
        assert_eq!(decode(b"\xEF\xBB\xBFURL"), "URL");
        assert_eq!(decode(b"\xFF\xFEU\0R\0"), "UR");
        assert_eq!(decode(b"Gr\xFCn"), "Grün");
    }
}
