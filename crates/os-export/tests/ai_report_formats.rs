//! Ausgabe des Maßnahmenplans (08 AI-107): Markdown und HTML gegen Golden, DOCX am Aufbau. Der Plan in
//! `tests/fixtures/ai/audit/plan.json` enthält absichtlich feindliche Texte (HTML, Markdown, fremde Adressen).
use std::path::{Path, PathBuf};

use os_export::ai_report::{file_name, to_docx_parts, to_html, to_markdown, Logo, Style};
use os_model::ai::audit::{ActionPlan, AuditLanguage};
use quick_xml::events::Event;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn plan() -> ActionPlan {
    let text = std::fs::read_to_string(root().join("tests/fixtures/ai/audit/plan.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn golden(name: &str, actual: &str) {
    let path = root().join("tests/golden/ai").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    for (i, (a, e)) in actual.lines().zip(expected.lines()).enumerate() {
        assert_eq!(a, e, "{name}, Zeile {}", i + 1);
    }
    assert_eq!(actual, expected, "{name}");
}

fn style() -> Style {
    Style::new(None, Some("#1a2b3c")).unwrap()
}

// spec: AI-107, AI-106
#[test]
fn markdown_matches_the_golden_and_keeps_hostile_text_as_text() {
    let text = to_markdown(&plan());
    golden("action-plan.md", &text);
    let html = {
        let mut out = String::new();
        let options = pulldown_cmark::Options::ENABLE_TABLES;
        pulldown_cmark::html::push_html(&mut out, pulldown_cmark::Parser::new_ext(&text, options));
        out
    };
    for forbidden in ["<script", "<a ", "<b>", "<em>neu", "<em>prüfen"] {
        assert!(!html.contains(forbidden), "{forbidden}: {html}");
    }
    assert_eq!(html.matches("<table>").count(), 3, "{html}");
    assert_eq!(html.matches("<h3>").count(), 2, "{html}");
}

// spec: AI-107, AI-106
#[test]
fn html_matches_the_golden_and_stands_alone() {
    let html = to_html(&plan(), &style());
    golden("action-plan.html", &html);
    // Keine Ressource und kein Link außerhalb der Website.
    for attribute in ["src=\"", "href=\""] {
        for rest in html.split(attribute).skip(1) {
            assert!(rest.starts_with("https://www.example.com/"), "{rest:.80}");
        }
    }
    assert!(!html.contains("<script"));
    assert!(!html.contains("url("));
}

// spec: AI-107
#[test]
fn a_logo_is_embedded_and_english_labels_follow_the_language() {
    let mut plan = plan();
    plan.input.options.language = AuditLanguage::En;
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec();
    let style = Style::new(Some(Logo::parse(svg).unwrap()), None).unwrap();
    let html = to_html(&plan, &style);
    assert!(html.contains("<img class=\"logo\" alt=\"Logo\" src=\"data:image/svg+xml;base64,"));
    assert!(!html.contains("<script"));
    assert!(html.contains("<html lang=\"en\">"));
    assert!(html.contains("<h2>Key figures</h2>"));
    assert!(html.contains(">1,237</span>"));
    assert!(html.contains("Worded by AI, numbers from crawl data."));
    assert_eq!(file_name(&plan, "html"), "ai_action_plan.html");
}

/// Text aller Elemente; jede Datei muss wohlgeformt sein.
fn xml_text(bytes: &[u8]) -> String {
    let mut reader = quick_xml::Reader::from_str(std::str::from_utf8(bytes).unwrap());
    let mut out = String::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Text(t) => out.push_str(&String::from_utf8_lossy(t.as_ref())),
            Event::End(e) if e.name().as_ref() == "w:p" => out.push('\n'),
            Event::Eof => return out,
            _ => {}
        }
    }
}

// spec: AI-107, AI-106
#[test]
fn docx_uses_real_styles_lists_and_tables() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(20, 10)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let logo = Logo::parse(png.into_inner()).unwrap();
    let mut plan = plan();
    plan.actions[0].rationale.push('\u{1}');
    let parts = to_docx_parts(&plan, &Style::new(Some(logo), Some("#1a2b3c")).unwrap());
    let part = |name: &str| {
        let found = parts.iter().find(|(n, _)| *n == name);
        found.unwrap_or_else(|| panic!("{name} fehlt")).1.clone()
    };
    assert_eq!(parts[0].0, "[Content_Types].xml");
    for (name, bytes) in &parts {
        if !name.ends_with(".png") {
            xml_text(bytes);
        }
    }
    let document = String::from_utf8(part("word/document.xml")).unwrap();
    assert_eq!(document.matches("w:val=\"Heading1\"").count(), 4);
    assert_eq!(document.matches("w:val=\"Heading2\"").count(), 2);
    assert_eq!(document.matches("<w:tbl>").count(), 3);
    assert!(document.contains("r:embed=\"rIdLogo\""));
    assert!(!document.contains('\u{1}'));
    assert!(!document.contains("w:hyperlink"));
    // Jede nummerierte Liste zählt ab 1.
    assert!(
        document.contains("<w:numId w:val=\"2\"/>") && document.contains("<w:numId w:val=\"3\"/>")
    );
    let styles = String::from_utf8(part("word/styles.xml")).unwrap();
    assert!(styles.contains("<w:name w:val=\"heading 1\"/>"));
    assert!(styles.contains("<w:name w:val=\"heading 2\"/>"));
    assert!(styles.contains("w:val=\"1A2B3C\""));
    let numbering = String::from_utf8(part("word/numbering.xml")).unwrap();
    assert_eq!(numbering.matches("<w:num ").count(), 3);

    // Gleiche Maßnahmen, Reihenfolge und Zahlen wie in Markdown.
    let text = xml_text(document.as_bytes());
    let markdown = to_markdown(&plan);
    let mut last = (0, 0);
    for needle in [
        "1.237 (12,5",
        "1.200",
        "4.500",
        "2. H1: Missing",
        "Nicht geschätzt",
    ] {
        let at = (
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle}: {text}")),
            markdown.find(needle).unwrap(),
        );
        assert!(at > last, "{needle}");
        last = at;
    }
}
