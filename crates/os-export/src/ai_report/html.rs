//! Maßnahmenplan als eigenständige HTML-Datei (08 AI-107): Styles eingebettet, keine externen Ressourcen, kein Skript. Eine
//! Content Security Policy sperrt beides zusätzlich. Links zeigen nur auf die Website des Crawls.
use super::doc::{Block, Document, Inline, Line};
use super::{Logo, Style};
use os_model::ai::audit::AuditLanguage;

/// Maskiert Text für Elementinhalt und Attribute.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Zeigt `url` auf denselben Host wie `site`? Nur dann entsteht ein Link.
fn same_site(site: &str, url: &str) -> bool {
    let origin = |raw: &str| {
        let url = url::Url::parse(raw).ok()?;
        let web = matches!(url.scheme(), "http" | "https") && url.username().is_empty();
        web.then(|| url.host_str().map(str::to_string)).flatten()
    };
    origin(site).is_some_and(|host| origin(url) == Some(host))
}

fn line(doc: &Document, line: &Line) -> String {
    line.iter()
        .map(|part| match part {
            Inline::Text(t) => escape(t),
            Inline::Number { text, key } => {
                format!(
                    "<span data-fact=\"{}\">{}</span>",
                    escape(key),
                    escape(text)
                )
            }
            Inline::Address(url) if same_site(&doc.site, url) => {
                let url = escape(url);
                format!("<a href=\"{url}\" rel=\"noreferrer noopener\">{url}</a>")
            }
            Inline::Address(url) => escape(url),
        })
        .collect()
}

const CSS: &str = "\
body{font:11pt/1.5 -apple-system,\"Segoe UI\",Roboto,\"Helvetica Neue\",Arial,sans-serif;color:#1a1a1a;background:#fff;max-width:50rem;margin:2rem auto;padding:0 1rem}\
h1{font-size:1.9rem;line-height:1.2}h2{font-size:1.4rem;margin-top:2.2rem;border-bottom:1px solid #ccc;padding-bottom:.2rem}h3{font-size:1.1rem;margin-top:1.6rem}\
table{border-collapse:collapse;width:100%;margin:1rem 0}th,td{border:1px solid #bbb;padding:.3rem .5rem;text-align:left;vertical-align:top;overflow-wrap:anywhere}th{background:#f2f2f2}\
a,li{overflow-wrap:anywhere}.note{color:#555;font-style:italic}.logo{max-height:4rem;max-width:16rem}\
@page{margin:2cm}@media print{body{margin:0;max-width:none;padding:0;font-variant-ligatures:none}h2,h3{break-after:avoid}tr{break-inside:avoid}}";

/// Gibt den Bericht als HTML aus.
pub fn render(doc: &Document, style: &Style) -> String {
    let lang = match doc.language {
        AuditLanguage::De => "de",
        AuditLanguage::En => "en",
    };
    let title = escape(&doc.title);
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title} – {}</title>\n<style>{CSS}{}</style>\n</head>\n<body>\n",
        escape(&doc.site),
        style
            .color()
            .map(|c| format!("h1,h2,h3{{color:{c}}}"))
            .unwrap_or_default(),
    );
    if let Some(logo) = &style.logo {
        out.push_str(&format!(
            "<img class=\"logo\" alt=\"Logo\" src=\"{}\">\n",
            data_uri(logo)
        ));
    }
    out.push_str(&format!("<h1>{title}</h1>\n"));
    for block in &doc.blocks {
        let html = match block {
            Block::Section(title) => format!("<h2>{}</h2>", escape(title)),
            Block::Subsection(title) => format!("<h3>{}</h3>", line(doc, title)),
            Block::Paragraph(text) => format!("<p>{}</p>", line(doc, text)),
            Block::Note(text) => format!("<p class=\"note\">{}</p>", escape(text)),
            Block::Table { header, rows } => {
                let head: String = header
                    .iter()
                    .map(|h| format!("<th scope=\"col\">{}</th>", escape(h)))
                    .collect();
                let body: String = rows
                    .iter()
                    .map(|row| {
                        let cells: String = row
                            .iter()
                            .map(|c| format!("<td>{}</td>", line(doc, c)))
                            .collect();
                        format!("<tr>{cells}</tr>\n")
                    })
                    .collect();
                format!(
                    "<table>\n<thead><tr>{head}</tr></thead>\n<tbody>\n{body}</tbody>\n</table>"
                )
            }
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let items: String = items
                    .iter()
                    .map(|i| format!("<li>{}</li>\n", line(doc, i)))
                    .collect();
                format!("<{tag}>\n{items}</{tag}>")
            }
        };
        out.push_str(&html);
        out.push('\n');
    }
    out.push_str("</body>\n</html>\n");
    out
}

fn data_uri(logo: &Logo) -> String {
    let (kind, bytes) = match logo {
        Logo::Png { bytes, .. } => ("image/png", bytes),
        Logo::Svg(bytes) => ("image/svg+xml", bytes),
    };
    format!("data:{kind};base64,{}", base64(bytes))
}

/// Base64 nach RFC 4648; für ein Logo lohnt keine Abhängigkeit.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .chain([0, 0].iter())
            .take(3)
            .fold(0u32, |n, b| n << 8 | u32::from(*b));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-107
    #[test]
    fn base64_matches_the_rfc_vectors() {
        for (raw, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), expected);
        }
    }

    // spec: AI-107
    #[test]
    fn only_addresses_of_the_website_become_links() {
        let site = "https://www.example.com/";
        assert!(same_site(site, "https://www.example.com/a"));
        for other in [
            "https://example.org/",
            "javascript:alert(1)",
            "https://www.example.com@example.org/",
            "data:text/html,x",
        ] {
            assert!(!same_site(site, other), "{other}");
        }
    }
}
