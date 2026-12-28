//! Eingabe eines Prompts für eine Seite (04 INTEG-163, -164, -172, -173; 08 AI-018, AI-024).
//!
//! Reihenfolge je Wert: schwärzen, dann kürzen. So bleibt eine Angabe, die an der Schnittstelle läge, erkennbar, und gesendet werden
//! trotzdem genau so viele Zeichen wie eingestellt. Seiteninhalte stehen nie im System-Prompt.
use os_model::ai::prompts::{
    parse_template, Placeholder, PromptCategory, PromptDef, PromptInput, PromptPage, TemplatePart,
    UrlDetail,
};
use os_model::ai::AiStatus;

use crate::decisions::input::truncate_chars;
use crate::policy::{FieldSet, InputField, Redactor};
use crate::provider::Input;

/// Gesendete Eingabe. `Debug` zeigt nie Inhalt (08 AI-026, Klarstellung 14).
#[derive(Clone, PartialEq)]
pub struct Composed {
    /// System-Prompt; leer = keiner.
    pub system: String,
    /// Prompt-Text und Inhalt als eigene Teile.
    pub parts: Vec<String>,
    /// Bild und seine geschätzten Tokens; steht erst nach dem Abruf fest (08 AI-026).
    pub image: Option<(Input, u64)>,
    pub redactions: u32,
    /// Die Inhaltsbegrenzung hat etwas abgeschnitten.
    pub truncated: bool,
    /// Die Eingabe ist leer und geht trotzdem hinaus (INTEG-190).
    pub empty: bool,
}

impl std::fmt::Debug for Composed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Composed")
            .field("system", &self.system.len())
            .field(
                "parts",
                &self.parts.iter().map(String::len).collect::<Vec<_>>(),
            )
            .field("image", &self.image)
            .field("redactions", &self.redactions)
            .finish()
    }
}

impl Composed {
    /// Ein einziger Text für Embeddings und Moderation.
    pub fn text(&self) -> String {
        self.parts.join("\n\n")
    }

    pub fn inputs(&self) -> Vec<Input> {
        self.parts
            .iter()
            .map(|text| Input::Text { text: text.clone() })
            .chain(self.image.iter().map(|(image, _)| image.clone()))
            .collect()
    }

    /// Geschätzte Eingabe-Tokens (08 AI-012).
    pub fn tokens(&self) -> u64 {
        let image = self.image.as_ref().map_or(0, |(_, tokens)| *tokens);
        crate::cost::tokens::estimate_input_tokens(self.chars(), 0, 0, image)
    }

    pub fn chars(&self) -> u64 {
        self.parts
            .iter()
            .map(|p| crate::cost::tokens::char_count(p))
            .sum::<u64>()
            + crate::cost::tokens::char_count(&self.system)
    }
}

fn field_of(value: &Placeholder) -> InputField {
    match value {
        Placeholder::PageText => InputField::PageText,
        Placeholder::Html => InputField::Html,
        Placeholder::Extraction(_) => InputField::CustomExtraction,
        Placeholder::Detail(detail) => match detail {
            UrlDetail::Address => InputField::Url,
            UrlDetail::Title1 | UrlDetail::Title2 => InputField::Title,
            UrlDetail::MetaDescription1 | UrlDetail::MetaDescription2 => {
                InputField::MetaDescription
            }
            UrlDetail::H1First | UrlDetail::H1Second => InputField::H1,
            UrlDetail::H2First | UrlDetail::H2Second => InputField::H2,
            UrlDetail::WordCount => InputField::WordCount,
        },
    }
}

/// Werte der Inhaltseingabe.
fn content_values(input: &PromptInput) -> Vec<Placeholder> {
    match input {
        PromptInput::PageText => vec![Placeholder::PageText],
        PromptInput::Html => vec![Placeholder::Html],
        PromptInput::CustomExtraction { extractor } => {
            vec![Placeholder::Extraction(extractor.trim().to_string())]
        }
        PromptInput::UrlDetails { fields } => {
            fields.iter().copied().map(Placeholder::Detail).collect()
        }
        PromptInput::Image | PromptInput::None => Vec::new(),
    }
}

/// Felder, die der Prompt sendet (Einwilligung, 08 AI-018). Bilder fremder Hosts sind ein eigenes Feld
/// ([`InputField::ExternalImage`]), das der Aufrufer ergänzt.
pub fn fields(def: &PromptDef) -> FieldSet {
    content_values(&def.input)
        .iter()
        .chain(&def.placeholders())
        .map(field_of)
        .chain(def.takes_image().then_some(InputField::Image))
        .collect()
}

struct Reader<'a> {
    page: &'a PromptPage,
    redactor: &'a Redactor,
    limit: Option<usize>,
    redactions: u32,
    truncated: bool,
}

impl Reader<'_> {
    /// Geschwärzter Wert; leer, wenn die Seite ihn nicht hat. Fehler: Das gespeicherte HTML fehlt.
    fn value(&mut self, value: &Placeholder) -> Result<String, AiStatus> {
        let page = self.page;
        let raw = match value {
            Placeholder::Detail(d) => page.details.get(d).map_or("", String::as_str),
            Placeholder::PageText => page
                .page_text
                .as_deref()
                .ok_or(AiStatus::SkippedInputUnavailable)?,
            Placeholder::Html => page
                .html
                .as_deref()
                .ok_or(AiStatus::SkippedInputUnavailable)?,
            Placeholder::Extraction(name) => page.extractions.get(name).map_or("", String::as_str),
        };
        if raw.trim().is_empty() {
            return Ok(String::new());
        }
        if !field_of(value).is_redacted() {
            return Ok(raw.to_string());
        }
        let (text, counts) = self.redactor.redact_text(raw);
        self.redactions += counts.total();
        Ok(text)
    }

    fn limited(&mut self, text: String) -> String {
        let Some(limit) = self.limit else {
            return text;
        };
        let short = truncate_chars(&text, limit);
        self.truncated |= short.len() < text.len();
        short.to_string()
    }
}

/// Setzt die Eingabe eines Prompts für eine Seite zusammen. Der Fehler ist der Status des Eintrags, für den nichts gesendet wird:
/// `Skipped (input unavailable)` ohne gespeichertes HTML, `Skipped (empty input)` bei leerer Inhaltseingabe oder wenn ohne
/// Inhaltseingabe alle Platzhalter leer sind.
pub fn compose(
    def: &PromptDef,
    page: &PromptPage,
    redactor: &Redactor,
) -> Result<Composed, AiStatus> {
    compose_with(def, page, redactor, false)
}

/// Wie [`compose`]; mit `send_empty` (INTEG-190) geht auch eine leere Eingabe hinaus, dann ohne Inhaltsblock.
pub(crate) fn compose_with(
    def: &PromptDef,
    page: &PromptPage,
    redactor: &Redactor,
    send_empty: bool,
) -> Result<Composed, AiStatus> {
    let mut reader = Reader {
        page,
        redactor,
        limit: def.content_limit(),
        redactions: 0,
        truncated: false,
    };
    let content = match &def.input {
        // Das Bild selbst kommt erst nach dem Abruf dazu.
        PromptInput::Image | PromptInput::None => None,
        PromptInput::UrlDetails { fields } => {
            let mut lines = Vec::new();
            for field in fields {
                let value = reader.value(&Placeholder::Detail(*field))?;
                if !value.is_empty() {
                    lines.push(format!("{}: {value}", field.label()));
                }
            }
            Some(lines.join("\n"))
        }
        input => {
            let mut text = String::new();
            for value in content_values(input) {
                text = reader.value(&value)?;
            }
            Some(text)
        }
    };
    let content = content.map(|c| reader.limited(c));
    let mut prompt = String::new();
    let (mut placeholders, mut filled) = (0, 0);
    for part in parse_template(&def.prompt) {
        match part {
            TemplatePart::Text(text) => prompt.push_str(&text),
            TemplatePart::Placeholder(value) => {
                let text = reader.value(&value)?;
                let text = reader.limited(text);
                placeholders += 1;
                filled += usize::from(!text.trim().is_empty());
                prompt.push_str(&text);
            }
            TemplatePart::Unknown(name) => prompt.push_str(&format!("{{{{{name}}}}}")),
        }
    }
    let empty = match &content {
        Some(content) => content.trim().is_empty(),
        None => !def.takes_image() && placeholders > 0 && filled == 0,
    };
    let parts: Vec<String> = [Some(prompt), content]
        .into_iter()
        .flatten()
        .filter(|p| !p.trim().is_empty())
        .collect();
    if (empty && !send_empty) || parts.is_empty() {
        return Err(AiStatus::SkippedEmptyInput);
    }
    let system = match def.category() {
        Some(PromptCategory::Chat) => def.system_prompt.trim().to_string(),
        _ => String::new(),
    };
    Ok(Composed {
        system,
        parts,
        image: None,
        redactions: reader.redactions,
        truncated: reader.truncated,
        empty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::RedactionSettings;
    use os_model::config::AiAppSettings;
    use serde_json::{json, Value};

    fn def(patch: Value) -> PromptDef {
        let mut p = json!({"id": "p", "provider": "openai", "category": "chat", "model": "m", "prompt": "Prüfe:"});
        for (k, v) in patch.as_object().unwrap() {
            p[k] = v.clone();
        }
        serde_json::from_value(p).unwrap()
    }

    fn page() -> PromptPage {
        PromptPage {
            url_id: 1,
            details: [
                (UrlDetail::Address, "https://a.test/{{title}}".to_string()),
                (UrlDetail::Title1, "Schuhe".to_string()),
            ]
            .into(),
            page_text: Some("Text".into()),
            html: None,
            extractions: [("Preis".to_string(), "1\n2".to_string())].into(),
        }
    }

    fn off() -> Redactor {
        Redactor::new(RedactionSettings::off())
    }

    fn parts(patch: Value) -> Result<Vec<String>, AiStatus> {
        compose(&def(patch), &page(), &off()).map(|c| c.parts)
    }

    // spec: INTEG-163
    // spec: INTEG-164
    #[test]
    fn placeholders_and_content_are_filled_once_and_kept_apart() {
        let text = "Titel: {{title}} / URL: {{url}}";
        assert_eq!(
            parts(json!({"prompt": text})).unwrap(),
            ["Titel: Schuhe / URL: https://a.test/{{title}}"]
        );
        assert_eq!(
            parts(json!({"input": {"type": "customExtraction", "extractor": "Preis"}})).unwrap(),
            ["Prüfe:", "1\n2"]
        );
        let details = json!({"input": {"type": "urlDetails", "fields": ["Title 1", "H1-1"]}});
        assert_eq!(parts(details).unwrap(), ["Prüfe:", "Title 1: Schuhe"]);
    }

    // spec: INTEG-173
    // spec: INTEG-164
    #[test]
    fn empty_and_missing_inputs_are_told_apart() {
        for (patch, status) in [
            (
                json!({"input": {"type": "customExtraction", "extractor": "Farbe"}}),
                AiStatus::SkippedEmptyInput,
            ),
            (
                json!({"input": {"type": "urlDetails", "fields": ["H1-1"]}, "prompt": "{{url}}"}),
                AiStatus::SkippedEmptyInput,
            ),
            (
                json!({"prompt": "{{h1}} {{meta_description}}"}),
                AiStatus::SkippedEmptyInput,
            ),
            (
                json!({"input": {"type": "html"}}),
                AiStatus::SkippedInputUnavailable,
            ),
        ] {
            assert_eq!(parts(patch.clone()), Err(status), "{patch}");
        }
        assert_eq!(parts(json!({"prompt": "{{h1}}{{url}}"})).unwrap().len(), 1);
        assert_eq!(parts(json!({})).unwrap(), ["Prüfe:"]);
    }

    // spec: INTEG-172
    // Fixture long.html: 20.000 Zeichen, Umlaute an den Stellen 4.999 und 5.000.
    #[test]
    fn content_is_cut_to_exactly_the_limit_in_characters() {
        let html = include_str!("../../../../../tests/fixtures/integ-ai/long.html");
        let doc = html.split_once("<main>").unwrap().1;
        let text = doc.split_once("</main>").unwrap().0.trim();
        assert_eq!(text.chars().count(), 20_000);
        let page = PromptPage {
            page_text: Some(text.to_string()),
            ..page()
        };
        let sent = |patch| compose(&def(patch), &page, &off()).unwrap().parts[1].clone();
        let input = json!({"type": "pageText"});
        let cut = sent(json!({"input": input}));
        assert_eq!(cut.chars().count(), 5_000);
        assert!(cut.ends_with("äö") && text.starts_with(&cut));
        assert_eq!(
            sent(json!({"input": input, "maxContentChars": 4_999}))
                .chars()
                .last(),
            Some('ä')
        );
        assert_eq!(sent(json!({"input": input, "limitContent": false})), text);
    }

    // spec: AI-018
    // spec: AI-024
    #[test]
    fn page_values_are_redacted_and_named_for_consent() {
        let redactor =
            Redactor::new(RedactionSettings::from_app_settings(&AiAppSettings::default()).unwrap());
        let page = PromptPage {
            html: Some("<p>info@example.com</p>".into()),
            ..page()
        };
        let def = def(json!({"input": {"type": "html"}, "prompt": "{{url}} {{extraction:Preis}}"}));
        let composed = compose(&def, &page, &redactor).unwrap();
        assert!(!composed.text().contains("info@example.com"));
        assert_eq!(composed.redactions, 1);
        assert_eq!(fields(&def).ids(), ["url", "html", "custom_extraction"]);
    }

    // spec: AI-026
    #[test]
    fn debug_output_shows_sizes_not_content() {
        let page = page();
        let composed = compose(
            &def(json!({"input": {"type": "pageText"}})),
            &page,
            &off(),
            false,
        )
        .unwrap();
        let text = format!("{page:?} {composed:?}");
        for content in ["Schuhe", "a.test", "Prüfe", "\"Text\""] {
            assert!(!text.contains(content), "{text}");
        }
    }

    // spec: INTEG-164
    #[test]
    fn only_chat_prompts_send_the_system_prompt() {
        let system = |category: &str| {
            let def = def(json!({"category": category, "systemPrompt": " Antworte kurz. "}));
            compose(&def, &page(), &off()).unwrap().system
        };
        assert_eq!(system("chat"), "Antworte kurz.");
        assert_eq!(system("embeddings"), "");
        assert_eq!(system("moderation"), "");
    }
}
