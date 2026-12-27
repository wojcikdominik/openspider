//! Parameterwerte einer Vorlage aus den Feldern der Seite (08 AI-030 „Parametrisierte Systemfrage“, AI-057): der
//! deklarierte Sprachcode aus `html_lang` bzw. `hreflang_self`, geprüft und auf die Primärsprache reduziert.
//! Vorlagen mit Kandidaten (AI-082) füllt der Aufrufer selbst ([`super::exec::RunItem::params`]).
use super::format::{self, ParamType, ParamValue, ParamValues, QuestionDef};
use crate::policy::InputField;
use crate::prompt_text::language_code;
use crate::tasks::suggest::lang;

/// Systemfragen mit lokaler Vorprüfung der Sprache (AI-057). Benutzerkopien können die Frage umkehren und werden immer
/// gestellt.
const LANGUAGE_QUESTIONS: [&str; 2] = ["language-matches-html-lang", "language-matches-hreflang"];

/// Werte einer Vorlage für eine Seite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declared {
    /// Die Vorlage lässt sich nicht aus Feldern der Seite füllen.
    Unsupported,
    /// Die Seite deklariert keinen gültigen Sprachcode: `Skipped (no declared language)`.
    Missing,
    Values(ParamValues),
}

/// Werte der Vorlage `def` aus den deklarierten Sprachen einer Seite. Bei mehreren Selbstverweisen gilt der erste gültige
/// Code (`x-default` ist keiner).
pub fn declared(def: &QuestionDef, html_lang: Option<&str>, hreflang_self: &[String]) -> Declared {
    if def.params.is_empty() {
        return Declared::Unsupported;
    }
    let primary = |v: &str| language_code(v).and_then(lang::primary_subtag);
    let mut values = ParamValues::new();
    let mut missing = false;
    for p in &def.params {
        let code = match (p.kind, InputField::from_id(&p.source)) {
            (ParamType::String, Some(InputField::HtmlLang)) => html_lang.and_then(primary),
            (ParamType::String, Some(InputField::HreflangSelf)) => {
                hreflang_self.iter().find_map(|v| primary(v))
            }
            _ => return Declared::Unsupported,
        };
        match code {
            Some(code) => {
                values.insert(p.name.clone(), ParamValue::String(code));
            }
            None => missing = true,
        }
    }
    if missing {
        Declared::Missing
    } else {
        Declared::Values(values)
    }
}

/// `params_hash` und `params_json` des Eintrags einer Seite; ohne Parameter bzw. ohne deklarierten Code `("", "{}")`,
/// `None` bei Vorlagen, die der Aufrufer selbst füllt.
pub fn row_key(
    def: &QuestionDef,
    html_lang: Option<&str>,
    hreflang_self: &[String],
) -> Option<(String, String)> {
    if !def.is_template() {
        return Some((String::new(), "{}".to_string()));
    }
    match declared(def, html_lang, hreflang_self) {
        Declared::Unsupported => None,
        Declared::Missing => Some((String::new(), "{}".to_string())),
        Declared::Values(values) => Some(hashed(&values)),
    }
}

/// `params_hash` und `params_json` zu eingesetzten Werten.
pub fn hashed(values: &ParamValues) -> (String, String) {
    let json = format::params_json(values);
    (
        crate::cache::params_hash(&json),
        crate::cache::canonical_json(&json),
    )
}

/// Lokale Vorprüfung (AI-057): Erkennt der Detektor im gesendeten Ausschnitt von `page_text` die deklarierte Sprache mit
/// Konfidenz ≥ `min_confidence`? Nur Systemfragen; alles andere entscheidet das Modell.
pub fn confirmed_locally(
    def: &QuestionDef,
    values: &ParamValues,
    page_text: Option<&str>,
    min_confidence: f64,
) -> bool {
    if !LANGUAGE_QUESTIONS.contains(&def.id.as_str()) {
        return false;
    }
    let (Some(ParamValue::String(code)), Some(text)) = (values.get("code"), page_text) else {
        return false;
    };
    let max = def.page_text_max_chars().map_or(usize::MAX, |n| n as usize);
    let sent: String = text.chars().take(max).collect();
    lang::confirms(&sent, code, min_confidence)
}
