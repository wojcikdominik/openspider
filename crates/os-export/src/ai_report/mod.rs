//! Maßnahmenplan (08 AI-106, AI-107): Erhebung der Fakten ([`facts::collect`]) und Ausgabe des fertigen Plans als HTML,
//! Markdown und DOCX. PDF druckt der Aufrufer aus der HTML-Fassung. Texte des Modells und Inhalte der Website gelten als nicht
//! vertrauenswürdig: jedes Format maskiert sie vollständig, keines führt Skripte aus oder lädt fremde Ressourcen.
pub mod doc;
pub mod docx;
pub mod facts;
pub mod html;
pub mod markdown;

use os_model::ai::audit::ActionPlan;

pub use facts::{collect, pending_segments};

/// Kanonischer Name des Berichts; ergibt über [`crate::naming::file_name`] den Dateinamen `ai_action_plan.<ext>` (OUT-008).
pub const REPORT_NAME: &str = "AI:Action Plan";
/// Höchstgröße einer Logodatei.
pub const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;
/// Größte Kantenlänge eines PNG-Logos.
const MAX_LOGO_PIXELS: u32 = 8000;

/// Geprüftes Logo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Logo {
    Png {
        bytes: Vec<u8>,
        width: u32,
        height: u32,
    },
    Svg(Vec<u8>),
}

/// Warum eine Einstellung der Ausgabe nicht gilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleError {
    Color,
    LogoSize,
    LogoFormat,
}

impl Logo {
    /// Erkennt PNG und SVG am Inhalt, nicht an der Dateiendung.
    pub fn parse(bytes: Vec<u8>) -> Result<Self, StyleError> {
        if bytes.len() > MAX_LOGO_BYTES {
            return Err(StyleError::LogoSize);
        }
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let (width, height) = image::ImageReader::with_format(
                std::io::Cursor::new(&bytes),
                image::ImageFormat::Png,
            )
            .into_dimensions()
            .map_err(|_| StyleError::LogoFormat)?;
            if width.max(height) > MAX_LOGO_PIXELS {
                return Err(StyleError::LogoSize);
            }
            return Ok(Self::Png {
                bytes,
                width,
                height,
            });
        }
        is_svg(&bytes)
            .then_some(Self::Svg(bytes))
            .ok_or(StyleError::LogoFormat)
    }
}

/// Wohlgeformtes XML mit dem Wurzelelement `svg`.
fn is_svg(bytes: &[u8]) -> bool {
    use quick_xml::events::Event;
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut reader = quick_xml::Reader::from_str(text);
    let mut root = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if root.is_none() => {
                root = Some(e.local_name().as_ref() == "svg");
            }
            Ok(Event::Eof) => return root == Some(true),
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

/// Aussehen des Berichts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    pub logo: Option<Logo>,
    heading_color: Option<String>,
}

impl Style {
    /// `color` als `#RRGGBB`; leer = Standard.
    pub fn new(logo: Option<Logo>, color: Option<&str>) -> Result<Self, StyleError> {
        let color = color.map(str::trim).filter(|c| !c.is_empty());
        let valid = color.is_none_or(|c| {
            c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
        });
        if !valid {
            return Err(StyleError::Color);
        }
        Ok(Self {
            logo,
            heading_color: color.map(str::to_uppercase),
        })
    }

    pub(crate) fn color(&self) -> Option<&str> {
        self.heading_color.as_deref()
    }
}

/// Plan als CommonMark. Logo und Farbe gibt es in diesem Format nicht.
pub fn to_markdown(plan: &ActionPlan) -> String {
    markdown::render(&doc::build(plan))
}

/// Plan als eigenständige HTML-Datei.
pub fn to_html(plan: &ActionPlan, style: &Style) -> String {
    html::render(&doc::build(plan), style)
}

/// Teile des Word-Dokuments.
pub fn to_docx_parts(plan: &ActionPlan, style: &Style) -> Vec<docx::Part> {
    docx::parts(&doc::build(plan), style)
}

/// Vorgeschlagener Dateiname (OUT-008).
pub fn file_name(plan: &ActionPlan, ext: &str) -> String {
    crate::naming::file_name(REPORT_NAME, plan.input.options.segment.as_deref(), ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-107
    #[test]
    fn colors_and_logos_are_checked() {
        assert_eq!(
            Style::new(None, Some(" #1a2b3c ")).unwrap().color(),
            Some("#1A2B3C")
        );
        assert_eq!(Style::new(None, Some("")).unwrap().color(), None);
        for bad in ["red", "#12345", "#12345g", "#fff;}x{", "#ä1234"] {
            assert_eq!(Style::new(None, Some(bad)), Err(StyleError::Color), "{bad}");
        }
        let svg = b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec();
        assert_eq!(Logo::parse(svg.clone()), Ok(Logo::Svg(svg)));
        for bad in [
            &b"<html><svg/></html>"[..],
            b"<svg><g></svg>",
            b"GIF89a",
            b"\x89PNG\r\n\x1a\nkaputt",
            b"",
        ] {
            assert_eq!(Logo::parse(bad.to_vec()), Err(StyleError::LogoFormat));
        }
        assert_eq!(
            Logo::parse(vec![b' '; MAX_LOGO_BYTES + 1]),
            Err(StyleError::LogoSize)
        );
    }
}
