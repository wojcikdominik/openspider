//! Maßnahmenplan als Word-Dokument (08 AI-107): die Teile des OOXML-Pakets mit echten Formatvorlagen (`Title`, `Heading 1`,
//! `Heading 2`), Tabellen und Listen. Das Packen übernimmt der Aufrufer, der die ZIP-Abhängigkeit schon hat.
use super::doc::{Block, Document, Inline, Line};
use super::{Logo, Style};
use os_model::ai::audit::AuditLanguage;

/// Ein Teil des Pakets: Pfad im Archiv und Inhalt.
pub type Part = (&'static str, Vec<u8>);

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006";

/// Maskiert Text für XML und lässt Zeichen weg, die XML 1.0 verbietet.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(' '),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn run(text: &str) -> String {
    format!(
        "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
        escape(text)
    )
}

/// Adressen bleiben Text ohne Link: Word öffnet Links ohne Prüfung.
fn runs(line: &Line) -> String {
    line.iter()
        .map(|part| match part {
            Inline::Text(t) | Inline::Number { text: t, .. } | Inline::Address(t) => run(t),
        })
        .collect()
}

fn paragraph(style: &str, extra: &str, content: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{extra}</w:pPr>{content}</w:p>")
}

fn table(header: &[String], rows: &[Vec<Line>]) -> String {
    let width = 9026 / header.len().max(1);
    let grid = format!("<w:gridCol w:w=\"{width}\"/>").repeat(header.len());
    let cell = |style: &str, content: String| {
        format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>",
            paragraph(style, "", &content)
        )
    };
    let head: String = header.iter().map(|h| cell("TableHeader", run(h))).collect();
    let body: String = rows
        .iter()
        .map(|row| {
            let cells: String = row.iter().map(|c| cell("TableText", runs(c))).collect();
            format!("<w:tr><w:trPr><w:cantSplit/></w:trPr>{cells}</w:tr>")
        })
        .collect();
    format!(
        "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>\
         <w:tr><w:trPr><w:tblHeader/></w:trPr>{head}</w:tr>{body}</w:tbl>{}",
        // Zwei Tabellen ohne Absatz dazwischen verschmelzen in Word.
        paragraph("Normal", "", "")
    )
}

/// Größe in EMU, eingepasst in 4,8 × 1,8 cm.
fn logo_size(width: u32, height: u32) -> (u64, u64) {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (max_w, max_h) = (1_728_000, 648_000);
    let by_height = (w * max_h / h, max_h);
    if by_height.0 <= max_w {
        (by_height.0.max(1), max_h)
    } else {
        (max_w, (h * max_w / w).max(1))
    }
}

fn drawing(width: u32, height: u32) -> String {
    let (cx, cy) = logo_size(width, height);
    format!(
        "<w:p><w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"1\" name=\"Logo\" descr=\"Logo\"/>\
         <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
         <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"1\" name=\"logo.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill><a:blip r:embed=\"rIdLogo\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
         </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    )
}

fn styles(style: &Style, lang: &str) -> String {
    let color = style.color().map_or("1F1F1F", |c| &c[1..]);
    let heading = |id: &str, name: &str, size: u32, level: Option<u32>| {
        let level = level
            .map(|l| format!("<w:outlineLvl w:val=\"{l}\"/>"))
            .unwrap_or_default();
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
             <w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"80\"/>{level}</w:pPr><w:rPr><w:b/><w:color w:val=\"{color}\"/><w:sz w:val=\"{size}\"/></w:rPr></w:style>"
        )
    };
    let derived = |id: &str, name: &str, paragraph: &str, run: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:pPr>{paragraph}</w:pPr><w:rPr>{run}</w:rPr></w:style>"
        )
    };
    let border: String = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .iter()
        .map(|side| {
            format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BBBBBB\"/>")
        })
        .collect();
    format!(
        "{XML}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:lang w:val=\"{lang}\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblCellMar><w:left w:w=\"108\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         <w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/><w:tblPr><w:tblBorders>{border}</w:tblBorders></w:tblPr></w:style>\
         {}{}{}{}{}{}{}</w:styles>",
        heading("Title", "Title", 44, None),
        heading("Heading1", "heading 1", 32, Some(0)),
        heading("Heading2", "heading 2", 26, Some(1)),
        derived("ListParagraph", "List Paragraph", "<w:contextualSpacing/>", ""),
        derived("Note", "Note", "", "<w:i/><w:color w:val=\"555555\"/>"),
        derived("TableText", "Table Text", "<w:spacing w:after=\"40\"/>", ""),
        derived("TableHeader", "Table Header", "<w:spacing w:after=\"40\"/>", "<w:b/>"),
    )
}

/// Liste 1 = Aufzählung; jede nummerierte Liste ab 2 beginnt wieder bei 1.
fn numbering(ordered: usize) -> String {
    let level = |format: &str, text: &str| {
        format!(
            "<w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:lvl>"
        )
    };
    let lists: String = (2..2 + ordered)
        .map(|id| {
            format!(
                "<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride></w:num>"
            )
        })
        .collect();
    format!(
        "{XML}<w:numbering xmlns:w=\"{W}\"><w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>\
         <w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>{lists}</w:numbering>",
        level("bullet", "\u{2022}"),
        level("decimal", "%1."),
    )
}

/// Gibt die Teile des Pakets aus, `[Content_Types].xml` zuerst. Ein SVG-Logo entfällt: Word braucht dazu ein Ersatzbild.
pub fn parts(doc: &Document, style: &Style) -> Vec<Part> {
    let lang = match doc.language {
        AuditLanguage::De => "de-DE",
        AuditLanguage::En => "en-US",
    };
    let logo = match &style.logo {
        Some(Logo::Png {
            bytes,
            width,
            height,
        }) => Some((bytes, *width, *height)),
        _ => None,
    };
    let mut body = String::new();
    if let Some((_, width, height)) = logo {
        body.push_str(&drawing(width, height));
    }
    body.push_str(&paragraph("Title", "", &run(&doc.title)));
    let mut ordered_lists = 0;
    for block in &doc.blocks {
        body.push_str(&match block {
            Block::Section(title) => paragraph("Heading1", "", &run(title)),
            Block::Subsection(title) => paragraph("Heading2", "", &runs(title)),
            Block::Paragraph(text) => paragraph("Normal", "", &runs(text)),
            Block::Note(text) => paragraph("Note", "", &run(text)),
            Block::Table { header, rows } => table(header, rows),
            Block::List { ordered, items } => {
                let id = if *ordered {
                    ordered_lists += 1;
                    1 + ordered_lists
                } else {
                    1
                };
                let list =
                    format!("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"{id}\"/></w:numPr>");
                items
                    .iter()
                    .map(|item| paragraph("ListParagraph", &list, &runs(item)))
                    .collect()
            }
        });
    }
    let png = logo.map_or("", |_| {
        "<Default Extension=\"png\" ContentType=\"image/png\"/>"
    });
    let part = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let logo_rel = logo.map_or(String::new(), |_| {
        format!("<Relationship Id=\"rIdLogo\" Type=\"{R}/image\" Target=\"media/logo.png\"/>")
    });
    let mut out: Vec<Part> = vec![
        (
            "[Content_Types].xml",
            format!(
                "{XML}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                 <Default Extension=\"xml\" ContentType=\"application/xml\"/>{png}\
                 <Override PartName=\"/word/document.xml\" ContentType=\"{part}.document.main+xml\"/>\
                 <Override PartName=\"/word/styles.xml\" ContentType=\"{part}.styles+xml\"/>\
                 <Override PartName=\"/word/numbering.xml\" ContentType=\"{part}.numbering+xml\"/>\
                 <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>"
            )
            .into_bytes(),
        ),
        (
            "_rels/.rels",
            format!(
                "{XML}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"word/document.xml\"/>\
                 <Relationship Id=\"rId2\" Type=\"{PKG}/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>"
            )
            .into_bytes(),
        ),
        (
            "docProps/core.xml",
            format!(
                "{XML}<cp:coreProperties xmlns:cp=\"{PKG}/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
                 <dc:title>{}</dc:title><dc:creator>OpenSpider</dc:creator><dc:language>{lang}</dc:language></cp:coreProperties>",
                escape(&doc.title)
            )
            .into_bytes(),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                "{XML}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R}/styles\" Target=\"styles.xml\"/>\
                 <Relationship Id=\"rId2\" Type=\"{R}/numbering\" Target=\"numbering.xml\"/>{logo_rel}</Relationships>"
            )
            .into_bytes(),
        ),
        (
            "word/document.xml",
            format!(
                "{XML}<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
                 <w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
            )
            .into_bytes(),
        ),
        ("word/numbering.xml", numbering(ordered_lists).into_bytes()),
        ("word/styles.xml", styles(style, lang).into_bytes()),
    ];
    if let Some((bytes, _, _)) = logo {
        out.push(("word/media/logo.png", bytes.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-107
    #[test]
    fn logo_keeps_its_ratio_within_the_box() {
        assert_eq!(logo_size(100, 100), (648_000, 648_000));
        assert_eq!(logo_size(1000, 100), (1_728_000, 172_800));
        assert_eq!(logo_size(0, 0), (648_000, 648_000));
    }
}
