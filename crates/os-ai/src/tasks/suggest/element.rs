//! Elemente der Optimierungsvorschläge (AI-070): Title (AI-071), Meta Description (AI-072), H1 (AI-074, `h1.rs`) und
//! Alt-Text (AI-073, `alt.rs`). Einträge für Alt-Texte sind Bilder, die übrigen Seiten.
use crate::catalog::TaskType;
use crate::policy::{FieldSet, InputField};
use serde::{Deserialize, Serialize};

/// Ein Element, für das Vorschläge erzeugt werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Title,
    MetaDescription,
    H1,
    Alt,
}

impl Element {
    /// Elemente ohne Angabe im Profil (Stand 1.1); alle Elemente: [`Self::EVERY`].
    pub const ALL: [Element; 2] = [Element::Title, Element::MetaDescription];
    /// Alle Elemente.
    pub const EVERY: [Element; 4] = [
        Element::Title,
        Element::MetaDescription,
        Element::H1,
        Element::Alt,
    ];

    /// Kennung in `ai_suggestions.element` und in den Commands.
    pub fn id(self) -> &'static str {
        match self {
            Self::Title => os_store::ai::suggestions::ELEMENT_TITLE,
            Self::MetaDescription => os_store::ai::suggestions::ELEMENT_META_DESCRIPTION,
            Self::H1 => os_store::ai::suggestions::ELEMENT_H1,
            Self::Alt => os_store::ai::suggestions::ELEMENT_ALT,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|e| e.id() == id)
    }

    /// Aufgabentyp (Modellwahl AI-011, Budget-Teilbudget, Protokollspalte `Task`, Cache-Schlüssel).
    pub fn task(self) -> TaskType {
        match self {
            Self::Title => TaskType::SuggestTitle,
            Self::MetaDescription => TaskType::SuggestMeta,
            Self::H1 => TaskType::SuggestH1,
            Self::Alt => TaskType::SuggestAlt,
        }
    }

    /// Kanonischer Name in Exporten (`Element`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::MetaDescription => "Meta Description",
            Self::H1 => "H1",
            // AI-073, Nachtrag 22.12.2026: Exportspalte `Element` = `alt`.
            Self::Alt => "alt",
        }
    }

    /// Schriftgröße des Desktop-Profils nach UI-038 (Titel 20 px, Beschreibung 14 px, Regular); ohne Bedeutung für
    /// Elemente ohne Pixelregel.
    pub fn font_px(self) -> f64 {
        match self {
            Self::Title | Self::H1 => 20.0,
            Self::MetaDescription | Self::Alt => 14.0,
        }
    }

    /// Gilt Regel (2) Pixelbreite (AI-075)? Nicht für H1 (AI-074) und Alt-Text (AI-073).
    pub fn has_pixel_rule(self) -> bool {
        matches!(self, Self::Title | Self::MetaDescription)
    }

    /// Gilt Regel (3) Dubletten (AI-075)? Nicht für Alt-Text (AI-073).
    pub fn has_duplicate_rule(self) -> bool {
        self != Self::Alt
    }

    /// Kennung der Vorlage (Cache-Schlüssel `definition_id`, AI-015).
    pub fn definition_id(self) -> &'static str {
        self.task().as_str()
    }

    /// Frage, deren Antwort `false` den Eintrag in den Standard-Geltungsbereich aufnimmt (AI-054, AI-055, AI-056); leer
    /// ohne solche Frage.
    pub fn mismatch_question(self) -> &'static str {
        match self {
            Self::Title => "title-matches-content",
            Self::MetaDescription => "meta-description-matches-content",
            Self::H1 => "",
            Self::Alt => "alt-text-describes-image",
        }
    }

    /// Felder, die ein Request dieses Elements senden darf (Einwilligung, AI-018; Kontext nach AI-070).
    pub fn fields(self) -> FieldSet {
        if self == Self::Alt {
            // AI-073, Nachtrag 22.12.2026: kein Seitentext.
            return FieldSet::new([
                InputField::Url,
                InputField::Title,
                InputField::HtmlLang,
                InputField::Image,
                InputField::Alt,
                InputField::ImageContext,
            ]);
        }
        FieldSet::new([
            InputField::Url,
            InputField::Title,
            InputField::MetaDescription,
            InputField::H1,
            InputField::PageText,
            InputField::HtmlLang,
            InputField::PageType,
        ])
    }

    /// Aktueller Wert des Elements einer Seite (Alt-Text: siehe `AltSubject`).
    pub fn current(self, page: &super::run::PageInput) -> Option<&str> {
        match self {
            Self::Title => page.title.as_deref(),
            Self::MetaDescription => page.meta_description.as_deref(),
            Self::H1 => page.h1.as_deref(),
            Self::Alt => None,
        }
    }
}
