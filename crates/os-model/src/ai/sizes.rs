//! Debug-Ausgaben ohne Inhalt (08 AI-026, Nachtrag 23.12.2026, Punkt 14): Typen mit Seitentexten oder Bilddaten für einen
//! Anbieter zeigen in `{:?}` nur Art und Größe. So gelangt der Inhalt weder in Protokolle noch in Absturzberichte.
use std::fmt;

/// Größe statt Inhalt.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Chars(usize),
    Bytes(usize),
    /// Zahl der Texte und ihre Zeichen zusammen.
    Texts(usize, usize),
}

impl fmt::Debug for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Chars(n) => write!(f, "{n} chars"),
            Self::Bytes(n) => write!(f, "{n} bytes"),
            Self::Texts(n, chars) => write!(f, "{n} texts, {chars} chars"),
        }
    }
}

pub fn text(text: &str) -> Size {
    Size::Chars(text.chars().count())
}

pub fn optional(value: &Option<String>) -> Option<Size> {
    value.as_deref().map(text)
}

pub fn texts(values: &[String]) -> Size {
    Size::Texts(values.len(), values.iter().map(|v| v.chars().count()).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-026
    #[test]
    fn sizes_never_show_content() {
        assert_eq!(format!("{:?}", text("geheim")), "6 chars");
        assert_eq!(
            format!("{:?}", texts(&["ab".into(), "ü".into()])),
            "2 texts, 3 chars"
        );
        assert_eq!(format!("{:?}", optional(&None)), "None");
    }
}
