//! Hilfen der unabhängigen Abnahme von OUT-289: Umwandlung mit den Zusagen, die für jede Ausgabe gelten, und ein Umriss der
//! Ausgabe, wie ein CommonMark/GFM-Leser sie versteht (pulldown-cmark, bereits Abhängigkeit von os-export).
#![allow(dead_code)]
use os_model::ContentAreaConfig;
use os_parse::{dom::Document, markdown::convert};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use url::Url;

/// Adresse der umgewandelten Seite.
pub const PAGE: &str = "https://a.test/shop/seite.html";

/// Wandelt `html` ganz (`area = None`) oder nur im Inhaltsbereich um und prüft, was OUT-289 für jede Ausgabe zusagt.
pub fn convert_checked(html: &str, area: Option<&ContentAreaConfig>) -> String {
    let url = Url::parse(PAGE).unwrap();
    let out = convert(&Document::parse(html), &url, area);
    assert_eq!(
        out,
        convert(&Document::parse(html), &url, area),
        "Wiederholung ist nicht byte-gleich"
    );
    assert!(!out.starts_with('\u{feff}'), "BOM am Anfang: {out:?}");
    assert!(!out.contains('\r'), "CR in der Ausgabe: {out:?}");
    if !out.is_empty() {
        assert!(
            out.ends_with('\n') && !out.ends_with("\n\n"),
            "genau ein abschließender Umbruch: {:?}",
            tail(&out)
        );
    }
    if !html.contains("<pre") {
        assert!(!out.contains("\n\n\n"), "mehr als eine Leerzeile: {out:?}");
    }
    out
}

/// Ganzer `<body>`.
pub fn md(html: &str) -> String {
    convert_checked(html, None)
}

/// Umriss des Markdowns zu `html`.
pub fn seen(html: &str) -> String {
    outline(&md(html))
}

pub fn tail(text: &str) -> String {
    let skip = text.chars().count().saturating_sub(200);
    text.chars().skip(skip).collect()
}

/// Text als HTML-Quelltext.
pub fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Seitentext im Umriss: Nur `<` ist dort besetzt.
pub fn plain(text: &str) -> String {
    text.replace('<', "‹")
}

pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
}

/// Zählbare Bestandteile in Dokumentreihenfolge.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Ebene und Text.
    pub headings: Vec<(u8, String)>,
    /// Ziel und Text.
    pub links: Vec<(String, String)>,
    /// Ziel und Alt-Text.
    pub images: Vec<(String, String)>,
    /// Wirksames HTML; muss leer sein.
    pub html: Vec<String>,
    /// Sichtbarer Text ohne Auszeichnung.
    pub text: String,
}

pub fn parts(markdown: &str) -> Parts {
    let mut parts = Parts::default();
    let mut open: Vec<(usize, char, usize)> = Vec::new();
    for event in Parser::new_ext(markdown, options()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                open.push((parts.text.len(), 'h', parts.headings.len()));
                parts.headings.push((level as u8, String::new()));
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                open.push((parts.text.len(), 'a', parts.links.len()));
                parts.links.push((dest_url.to_string(), String::new()));
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                open.push((parts.text.len(), 'i', parts.images.len()));
                parts.images.push((dest_url.to_string(), String::new()));
            }
            Event::Start(_) => open.push((parts.text.len(), '-', 0)),
            Event::End(_) => {
                let (from, kind, index) = open.pop().unwrap();
                let text = parts.text[from..].to_string();
                match kind {
                    'h' => parts.headings[index].1 = text,
                    'a' => parts.links[index].1 = text,
                    'i' => parts.images[index].1 = text,
                    _ => {}
                }
            }
            Event::Text(t) | Event::Code(t) => parts.text.push_str(&t),
            Event::Html(t) | Event::InlineHtml(t) => parts.html.push(t.to_string()),
            Event::SoftBreak | Event::HardBreak => parts.text.push(' '),
            _ => {}
        }
    }
    parts
}

/// Umriss: `<p>`, `<h1>`, `<ul>`, `<ol 1>`, `<li>`, `<quote>`, `<pre sprache>`, `<table><tr><c>`, `<strong>`, `<em>`, `<s>`,
/// `<code>`, `<a Ziel|Titel>`, `<img Ziel|Alt>`, `<br>`, `<hr>`. Wirksames HTML erscheint als `<!HTML …>`, alles übrige als
/// `<!…>`. Absätze in Listenpunkten stehen ohne `<p>`, damit enge und weite Listen gleich aussehen. Ein `<` im Text ist `‹`.
pub fn outline(markdown: &str) -> String {
    let mut stack: Vec<(String, String)> = vec![(String::new(), String::new())];
    for event in Parser::new_ext(markdown, options()) {
        let add = |stack: &mut Vec<(String, String)>, text: &str| {
            stack.last_mut().unwrap().1.push_str(text);
        };
        match event {
            Event::Start(tag) => {
                let name = match tag {
                    Tag::Paragraph => "p".into(),
                    Tag::Heading { level, .. } => format!("h{}", level as u8),
                    Tag::BlockQuote(None) => "quote".into(),
                    Tag::CodeBlock(CodeBlockKind::Fenced(lang)) => {
                        format!("pre {lang}").trim_end().to_string()
                    }
                    Tag::CodeBlock(CodeBlockKind::Indented) => "!INDENTED".into(),
                    Tag::List(None) => "ul".into(),
                    Tag::List(Some(n)) => format!("ol {n}"),
                    Tag::Item => "li".into(),
                    Tag::Table(_) => "table".into(),
                    Tag::TableHead | Tag::TableRow => "tr".into(),
                    Tag::TableCell => "c".into(),
                    Tag::Emphasis => "em".into(),
                    Tag::Strong => "strong".into(),
                    Tag::Strikethrough => "s".into(),
                    Tag::Link {
                        dest_url, title, ..
                    } => format!("a {dest_url}|{title}"),
                    Tag::Image { dest_url, .. } => format!("img {dest_url}|"),
                    other => format!("!{other:?}"),
                };
                stack.push((name, String::new()));
            }
            Event::End(_) => {
                let (name, body) = stack.pop().unwrap();
                let parent = stack.last_mut().unwrap();
                if name == "p" && parent.0 == "li" {
                    if !parent.1.is_empty() && !ends_with_block(&parent.1) {
                        parent.1.push(' ');
                    }
                    parent.1.push_str(&body);
                } else if name.starts_with("img ") {
                    parent.1.push_str(&format!("<{name}{body}>"));
                } else {
                    let end = name.split(' ').next().unwrap();
                    parent.1.push_str(&format!("<{name}>{body}</{end}>"));
                }
            }
            Event::Text(t) => add(&mut stack, &plain(&t)),
            Event::Code(t) => add(&mut stack, &format!("<code>{}</code>", plain(&t))),
            Event::Html(t) | Event::InlineHtml(t) => {
                add(&mut stack, &format!("<!HTML {}>", plain(&t)));
            }
            Event::SoftBreak => add(&mut stack, " "),
            Event::HardBreak => add(&mut stack, "<br>"),
            Event::Rule => add(&mut stack, "<hr>"),
            other => add(&mut stack, &format!("<!{other:?}>")),
        }
    }
    assert_eq!(stack.len(), 1);
    stack.pop().unwrap().1
}

/// Endet der Umriss mit einem Blockelement? Leerraum daneben ist ohne Bedeutung. Ein `<` im Seitentext ist im Umriss `‹`.
fn ends_with_block(outline: &str) -> bool {
    [
        "</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>", "</pre>", "</quote>", "</ul>",
        "</ol>", "</table>", "<hr>",
    ]
    .iter()
    .any(|end| outline.ends_with(end))
}

/// Prüft alle Fälle und nennt am Ende jeden, der abweicht.
pub fn check(cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (html, expected) in cases {
        let markdown = md(html);
        let got = outline(&markdown);
        if got != *expected {
            wrong.push(format!(
                "HTML      {html}\n  Markdown  {markdown:?}\n  gelesen   {got}\n  erwartet  {expected}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} Abweichungen:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
