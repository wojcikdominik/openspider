//! Gespeicherte Seiten als Markdown (OUT-289): eine Umwandlung für Quelltext-Fenster, Bulk-Export und MCP. Liest nur die
//! Crawl-Datei.
use crate::ExportError;
use os_model::{CrawlConfig, UrlId};
use os_store::CrawlFile;

/// Schalter der Umwandlung; der Bulk-Export nimmt sie aus `export.markdown`, die Ansicht aus ihrem eigenen Zustand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Nur der Inhaltsbereich nach ONPAGE-140, sonst der ganze `<body>`.
    pub content_area: bool,
    /// Kopfdaten als YAML-Block voranstellen.
    pub front_matter: bool,
}

impl Options {
    /// Einstellungen des Bulk-Exports (`export.markdown.*`).
    pub fn from_config(cfg: &CrawlConfig) -> Self {
        Self {
            content_area: cfg.export.markdown.content_area,
            front_matter: cfg.export.markdown.front_matter,
        }
    }
}

/// Wandelt das bereits dekodierte `html` der Seite `id` um. `source` ist `original` oder `rendered`.
pub fn convert(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    id: UrlId,
    html: &str,
    source: &str,
    options: Options,
) -> Result<String, ExportError> {
    let page = crate::links_export::sql(file.conn().query_row(
        "SELECT url,address,title_1,status_code,crawl_timestamp FROM urls WHERE id=?1",
        [id.0],
        |r| {
            Ok(Page {
                url: r.get(0)?,
                address: r.get(1)?,
                title: r.get(2)?,
                status: r.get(3)?,
                crawled_at: r.get(4)?,
            })
        },
    ))?;
    let url = url::Url::parse(&page.url).map_err(|e| ExportError::Write(e.to_string()))?;
    let area = options.content_area.then_some(&cfg.content.area);
    let doc = os_parse::dom::Document::parse(html);
    let body = os_parse::markdown::convert(&doc, &url, area);
    Ok(if options.front_matter {
        format!("{}\n{body}", page.front_matter(source))
    } else {
        body
    })
}

struct Page {
    url: String,
    address: String,
    title: Option<String>,
    status: Option<u16>,
    crawled_at: Option<String>,
}

impl Page {
    fn front_matter(&self, source: &str) -> String {
        let text = |value: &Option<String>| value.as_deref().map_or("null".into(), yaml_string);
        format!(
            "---\nurl: {}\ntitle: {}\nstatus_code: {}\ncrawled_at: {}\nsource: {source}\n---\n",
            yaml_string(&self.address),
            text(&self.title),
            self.status.map_or("null".into(), |s| s.to_string()),
            text(&self.crawled_at),
        )
    }
}

/// YAML-Zeichenkette in doppelten Anführungszeichen, immer einzeilig: Ein Seitentitel kann den Block weder beenden noch
/// Schlüssel hinzufügen.
fn yaml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Steuerzeichen und Zeilentrenner, die YAML nicht unmaskiert zulässt oder als Umbruch liest.
            c if c.is_control()
                || matches!(
                    c,
                    '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
                ) =>
            {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-289
    #[test]
    fn page_titles_cannot_leave_their_yaml_string() {
        assert_eq!(
            yaml_string("a \"b\" \\ c\n---\nurl: x\u{85}\u{2028}\u{7}"),
            "\"a \\\"b\\\" \\\\ c\\n---\\nurl: x\\u0085\\u2028\\u0007\""
        );
    }
}
