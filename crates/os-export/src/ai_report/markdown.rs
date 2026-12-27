//! Maßnahmenplan als CommonMark (08 AI-107). Alle Texte sind maskiert; Adressen stehen als Code, damit kein Leser sie als
//! Link oder Auszeichnung deutet.
use super::doc::{Block, Document, Inline, Line};

/// Maskiert einzeiligen Text für CommonMark und die üblichen Erweiterungen (Tabellen, automatische Links).
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let next = chars.get(i + 1).copied();
        let special = match c {
            '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '&'
            | '!' | '@' | '$' => true,
            // Automatische Links: `https://…` und `www.…`.
            ':' => next == Some('/'),
            '.' => i >= 3 && chars[i - 3..i].iter().all(|w| w.eq_ignore_ascii_case(&'w')),
            _ => false,
        };
        // Am Anfang eines Blocks wären das Listen, Trennlinien oder Unterstreichungen.
        let leading = (i == 0 && matches!(c, '-' | '+' | '='))
            || (matches!(c, '.' | ')') && i > 0 && chars[..i].iter().all(char::is_ascii_digit));
        if special || leading {
            out.push('\\');
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    out
}

fn line(line: &Line) -> String {
    line.iter()
        .map(|part| match part {
            Inline::Text(t) => escape(t),
            Inline::Number { text, .. } => text.clone(),
            Inline::Address(url) => {
                let url: String = url
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect::<String>()
                    .replace('`', "%60")
                    .replace('|', "%7C");
                format!("`{url}`")
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Gibt den Bericht als Markdown aus.
pub fn render(doc: &Document) -> String {
    let mut parts = vec![format!("# {}", escape(&doc.title))];
    for block in &doc.blocks {
        parts.push(match block {
            Block::Section(title) => format!("## {}", escape(title)),
            // Die laufende Nummer steht hinter `###` und ist dort kein Listenanfang.
            Block::Subsection(title) => format!("### {}", line(title).replacen("\\.", ".", 1)),
            Block::Paragraph(text) => line(text),
            Block::Note(text) => format!("*{}*", escape(text)),
            Block::Table { header, rows } => {
                let mut lines = vec![
                    format!(
                        "| {} |",
                        header
                            .iter()
                            .map(|h| escape(h))
                            .collect::<Vec<_>>()
                            .join(" | ")
                    ),
                    format!("|{}", " --- |".repeat(header.len())),
                ];
                for row in rows {
                    let cells: Vec<String> = row.iter().map(line).collect();
                    lines.push(format!("| {} |", cells.join(" | ")).replace("|  |", "| |"));
                }
                lines.join("\n")
            }
            Block::List { ordered, items } => items
                .iter()
                .enumerate()
                .map(|(i, item)| match ordered {
                    true => format!("{}. {}", i + 1, line(item)),
                    false => format!("- {}", line(item)),
                })
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    parts.join("\n\n") + "\n"
}
