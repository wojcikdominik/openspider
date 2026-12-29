//! Texte der Crawl-Diagnose (AGENT-022): eigene OpenSpider-Texte in Deutsch und Englisch aus
//! `resources/diagnose/texts.json`. Sie enthalten keine Werte aus der Crawl-Datei.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::Code;
use crate::issues::Lang;

const SOURCE: &str = include_str!("../../../../resources/diagnose/texts.json");

/// Ein Text je Sprache.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Localized {
    en: String,
    de: String,
}

impl Localized {
    /// Der Text in `lang`.
    pub fn get(&self, lang: Lang) -> &str {
        match lang {
            Lang::De => &self.de,
            Lang::En => &self.en,
        }
    }
}

/// Titel und Erklärung eines Befunds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Headline {
    /// Titel.
    pub title: String,
    /// Erklärung.
    pub explanation: String,
}

/// Eine Abhilfe, wenn möglich mit dem Schlüssel der Einstellung.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    en: String,
    de: String,
    /// Schlüssel der Crawl-Konfiguration, z. B. `speed.threads`.
    pub setting: Option<String>,
}

impl Suggestion {
    /// Der Text in `lang`.
    pub fn text(&self, lang: Lang) -> &str {
        match lang {
            Lang::De => &self.de,
            Lang::En => &self.en,
        }
    }
}

/// Alle Texte eines Befunds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeTexts {
    en: Headline,
    de: Headline,
    /// Abhilfen.
    pub suggestions: Vec<Suggestion>,
}

impl CodeTexts {
    /// Titel und Erklärung in `lang`.
    pub fn headline(&self, lang: Lang) -> &Headline {
        match lang {
            Lang::De => &self.de,
            Lang::En => &self.en,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    notes: BTreeMap<String, Localized>,
    codes: BTreeMap<String, CodeTexts>,
}

fn all() -> &'static Texts {
    static TEXTS: OnceLock<Texts> = OnceLock::new();
    TEXTS.get_or_init(|| serde_json::from_str(SOURCE).expect("resources/diagnose/texts.json"))
}

/// Die Texte zu `code`.
pub fn code(code: Code) -> &'static CodeTexts {
    &all().codes[code.as_str()]
}

/// Ein Hinweis zur ganzen Diagnose (`preliminary`, `no_findings`, `no_data`).
pub fn note(key: &str, lang: Lang) -> &'static str {
    all().notes[key].get(lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AGENT-022
    #[test]
    fn every_code_has_texts_in_both_languages_and_only_real_setting_keys() {
        // Leere Regeln „Nicht verfolgen“ stehen nicht im geschriebenen Profil; eine genügt, damit der Schlüssel erscheint.
        let rule = "[[link_positions.exclude]]\nname = \"Footer\"\npositions = [\"Footer\"]\n";
        let loaded = os_model::CrawlConfig::load_str(rule).unwrap();
        let cfg = serde_json::to_value(loaded.config).unwrap();
        assert_eq!(all().codes.len(), Code::ALL.len());
        for c in Code::ALL {
            let texts = code(*c);
            assert!(!texts.suggestions.is_empty(), "{}", c.as_str());
            for lang in Lang::ALL {
                let head = texts.headline(*lang);
                assert!(!head.title.is_empty() && !head.explanation.is_empty());
                for s in &texts.suggestions {
                    assert!(!s.text(*lang).is_empty());
                }
            }
            for key in texts
                .suggestions
                .iter()
                .filter_map(|s| s.setting.as_deref())
            {
                let pointer = format!("/{}", key.replace('.', "/"));
                assert!(cfg.pointer(&pointer).is_some(), "{key}");
            }
        }
        for key in ["preliminary", "no_findings", "no_data"] {
            assert!(!note(key, Lang::De).is_empty() && !note(key, Lang::En).is_empty());
        }
    }

    // spec: AGENT-022
    // Wer `robots.mode` nennt, nennt auch die Erlaubnis des Betreibers.
    #[test]
    fn robots_mode_is_only_named_together_with_the_permission_of_the_operator() {
        let mut named = 0;
        for c in Code::ALL {
            for s in &code(*c).suggestions {
                if s.setting.as_deref().is_some_and(|k| {
                    k == "robots.mode"
                        || k == "robots.unreachable_policy"
                        || k == "robots.custom_files"
                }) {
                    named += 1;
                    assert!(s.text(Lang::En).contains("permission"));
                    assert!(s.text(Lang::De).contains("Erlaubnis"));
                }
            }
        }
        assert_eq!(named, 1);
    }
}
