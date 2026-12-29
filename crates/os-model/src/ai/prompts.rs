//! Eigene KI-Prompts (04 INTEG-162 bis -166, -172, -173, -175, -190): Form im Profil (`ai.prompts`), Prüfung und die Angaben, die ein
//! Lauf je Seite braucht. Hier, weil Lauf (`os-ai`), Leser (`os-engine`), Tab (`os-analyze`) und App dieselbe Form lesen.
//!
//! Ein Eintrag bleibt im Profil ein JSON-Objekt mit den Feldnamen des Exports aus INTEG-169. Unbekannte Felder und entfallene
//! Kategorien bleiben erhalten; ein Prompt, den dieser Stand nicht ausführen kann, läuft nicht und wird gemeldet.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::AiConfig;
use crate::{CrawlConfig, RenderingMode};

/// Höchstzahl Prompts über alle Anbieter (INTEG-162).
pub const MAX_PROMPTS: usize = 100;
/// Standard der Inhaltsbegrenzung in Zeichen (INTEG-172).
pub const DEFAULT_CONTENT_CHARS: u32 = 5_000;

/// Kategorie eines Prompts (INTEG-166, Nachtrag 22.12.2026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PromptCategory {
    Chat,
    Embeddings,
    Moderation,
}

impl PromptCategory {
    /// Schreibweise im Profil.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Embeddings => "embeddings",
            Self::Moderation => "moderation",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Chat, Self::Embeddings, Self::Moderation]
            .into_iter()
            .find(|c| c.as_str() == text)
    }
}

/// Kategorien eines Anbieters in der Reihenfolge des Dropdowns; leer = unbekannter Anbieter.
pub fn prompt_categories(provider: &str) -> &'static [PromptCategory] {
    use PromptCategory::{Chat, Embeddings, Moderation};
    match provider {
        "openai" => &[Chat, Embeddings, Moderation],
        "anthropic" => &[Chat],
        "gemini" | "ollama" | "openrouter" => &[Chat, Embeddings],
        p if p.strip_prefix("custom:").is_some_and(|id| !id.is_empty()) => &[Chat, Embeddings],
        _ => &[],
    }
}

/// Felder der Eingabe „URL Details“ (INTEG-163), mit den kanonischen Spaltennamen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UrlDetail {
    Address,
    #[serde(rename = "Title 1")]
    Title1,
    #[serde(rename = "Title 2")]
    Title2,
    #[serde(rename = "Meta Description 1")]
    MetaDescription1,
    #[serde(rename = "Meta Description 2")]
    MetaDescription2,
    #[serde(rename = "H1-1")]
    H1First,
    #[serde(rename = "H1-2")]
    H1Second,
    #[serde(rename = "H2-1")]
    H2First,
    #[serde(rename = "H2-2")]
    H2Second,
    #[serde(rename = "Word Count")]
    WordCount,
}

impl UrlDetail {
    pub const ALL: [Self; 10] = [
        Self::Address,
        Self::Title1,
        Self::Title2,
        Self::MetaDescription1,
        Self::MetaDescription2,
        Self::H1First,
        Self::H1Second,
        Self::H2First,
        Self::H2Second,
        Self::WordCount,
    ];

    /// Kanonischer Spaltenname.
    pub fn label(self) -> &'static str {
        match self {
            Self::Address => "Address",
            Self::Title1 => "Title 1",
            Self::Title2 => "Title 2",
            Self::MetaDescription1 => "Meta Description 1",
            Self::MetaDescription2 => "Meta Description 2",
            Self::H1First => "H1-1",
            Self::H1Second => "H1-2",
            Self::H2First => "H2-1",
            Self::H2Second => "H2-2",
            Self::WordCount => "Word Count",
        }
    }
}

/// Inhaltseingabe (INTEG-163).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PromptInput {
    /// Text des Inhaltsbereichs aus dem gespeicherten (gerenderten) HTML.
    PageText,
    /// Gespeichertes HTML, im Rendering-Modus das gerenderte.
    Html,
    /// Alle Werte eines Extraktors, durch Zeilenumbruch getrennt.
    CustomExtraction { extractor: String },
    /// Felder der URL, je Zeile `Name: Wert`.
    UrlDetails { fields: Vec<UrlDetail> },
    /// Das Bild einer Bild-URL.
    Image,
    /// Nur der Prompt-Text.
    #[default]
    None,
}

/// Platzhalter im Prompt-Text (INTEG-164).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Placeholder {
    Detail(UrlDetail),
    PageText,
    Html,
    Extraction(String),
}

/// Platzhalter ohne Argument; dazu kommt `extraction:<Name>`.
pub const PLACEHOLDERS: [(&str, Placeholder); 8] = [
    ("url", Placeholder::Detail(UrlDetail::Address)),
    ("title", Placeholder::Detail(UrlDetail::Title1)),
    (
        "meta_description",
        Placeholder::Detail(UrlDetail::MetaDescription1),
    ),
    ("h1", Placeholder::Detail(UrlDetail::H1First)),
    ("h2", Placeholder::Detail(UrlDetail::H2First)),
    ("word_count", Placeholder::Detail(UrlDetail::WordCount)),
    ("page_text", Placeholder::PageText),
    ("html", Placeholder::Html),
];

impl Placeholder {
    fn parse(name: &str) -> Option<Self> {
        if let Some(extractor) = name.strip_prefix("extraction:") {
            let extractor = extractor.trim();
            return (!extractor.is_empty()).then(|| Self::Extraction(extractor.to_string()));
        }
        PLACEHOLDERS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, p)| p.clone())
    }
}

/// Teil eines Prompt-Texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplatePart {
    Text(String),
    Placeholder(Placeholder),
    /// `{{…}}` mit unbekanntem Namen.
    Unknown(String),
}

/// Zerlegt einen Prompt-Text in Text und Platzhalter. Eingesetzte Werte werden nie erneut zerlegt.
pub fn parse_template(text: &str) -> Vec<TemplatePart> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once("{{") {
        let Some((name, after)) = tail.split_once("}}") else {
            break;
        };
        if !before.is_empty() {
            out.push(TemplatePart::Text(before.to_string()));
        }
        let name = name.trim();
        out.push(match Placeholder::parse(name) {
            Some(p) => TemplatePart::Placeholder(p),
            None => TemplatePart::Unknown(name.to_string()),
        });
        rest = after;
    }
    if !rest.is_empty() {
        out.push(TemplatePart::Text(rest.to_string()));
    }
    out
}

/// Modellparameter (INTEG-175).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptParameter {
    pub name: String,
    pub value: Value,
}

impl PromptParameter {
    /// Klingt der Name oder ein Feld im Wert, gleich wie tief, nach Zugangsdaten (INTEG-169)? Dann ist der ganze Parameter
    /// gesperrt und fehlt im Export.
    pub fn names_a_secret(&self) -> bool {
        names_a_secret(&self.name) || holds_a_secret(&self.value)
    }
}

fn yes() -> bool {
    true
}

/// „Bei leerer Eingabe“ eines Prompts (INTEG-190); geht der Einstellung des Anbieters vor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendEmptyInput {
    /// Wie Anbieter.
    #[default]
    Inherit,
    Send,
    Skip,
}

impl SendEmptyInput {
    fn is_inherit(&self) -> bool {
        *self == Self::Inherit
    }
}

/// Namen der Ausgabegrenze bei den Anbietern; der Adapter sendet sie unter dem Namen des Modells.
const MAX_TOKENS: [&str; 5] = [
    "max_tokens",
    "max_output_tokens",
    "max_completion_tokens",
    "maxOutputTokens",
    "num_predict",
];
/// Namen der Vektordimension (INTEG-187).
const DIMENSIONS: [&str; 2] = ["dimensions", "outputDimensionality"];

/// Parameter, die ein Prompt nicht setzen darf (klein, ohne Trennzeichen): Sie ersetzten Eingabe, Modell oder Datenschutzangaben
/// dieses Programms, änderten die Form der Antwort oder machten die Reservierung falsch (mehrere Antworten, Werkzeuge, andere Tarife).
const RESERVED_PARAMETERS: [&str; 44] = [
    "model",
    "models",
    "input",
    "messages",
    "contents",
    "content",
    "requests",
    "prompt",
    "system",
    "systeminstruction",
    "instructions",
    "stream",
    "streamoptions",
    "store",
    "n",
    "bestof",
    "candidatecount",
    "servicetier",
    "speed",
    "inferencegeo",
    "tools",
    "toolchoice",
    "toolconfig",
    "functions",
    "functioncall",
    "websearchoptions",
    "plugins",
    "mcpservers",
    "container",
    "background",
    "conversation",
    "previousresponseid",
    "cachedcontent",
    "provider",
    "route",
    "generationconfig",
    "embedcontentconfig",
    "options",
    "modalities",
    "responsemodalities",
    "audio",
    "encodingformat",
    "autotruncate",
    "truncate",
];

/// Name eines Parameters zum Vergleich: klein, nur Buchstaben und Ziffern.
fn plain_name(name: &str) -> String {
    let letters = name.chars().filter(char::is_ascii_alphanumeric);
    letters.collect::<String>().to_ascii_lowercase()
}

/// Klingt ein Name nach Zugangsdaten? Solche stehen nie in einem Prompt (INTEG-169).
///
/// `token` zählt nur am Ende: `access_token` ist gesperrt, `max_tokens` und `stop_token_ids` bleiben erlaubt.
pub fn names_a_secret(name: &str) -> bool {
    let plain = plain_name(name);
    plain.ends_with("token")
        || [
            "apikey",
            "authorization",
            "bearer",
            "cookie",
            "credential",
            "headers",
            "password",
            "privatekey",
            "secret",
        ]
        .iter()
        .any(|s| plain.contains(s))
}

/// Steht irgendwo in einem Wert ein Feld, das nach Zugangsdaten klingt?
fn holds_a_secret(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields
            .iter()
            .any(|(name, value)| names_a_secret(name) || holds_a_secret(value)),
        Value::Array(items) => items.iter().any(holds_a_secret),
        _ => false,
    }
}

/// Ein Prompt im Profil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptDef {
    /// Unveränderliche Kennung (`[a-z0-9-]`, 1–64 Zeichen); Schlüssel der Ergebnisse.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub provider: String,
    /// Siehe [`PromptCategory`]; als Text, damit entfallene Kategorien ladbar bleiben.
    pub category: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub input: PromptInput,
    #[serde(default)]
    pub prompt: String,
    /// System-Prompt nur dieses Prompts (INTEG-164).
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub parameters: Vec<PromptParameter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment: Option<String>,
    /// „Seiteninhalt begrenzen“ (INTEG-172); fehlt die Angabe, ist es an, bei Embeddings aus (INTEG-180).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_content: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_content_chars: Option<u32>,
    #[serde(default, skip_serializing_if = "SendEmptyInput::is_inherit")]
    pub send_empty_input: SendEmptyInput,
    /// Felder, die dieser Stand nicht kennt.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}

/// Anzeigename eines Anbieters.
pub fn provider_label(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "gemini" => "Gemini",
        "ollama" => "Ollama",
        "openrouter" => "OpenRouter",
        other => other.strip_prefix("custom:").unwrap_or(other),
    }
}

impl PromptDef {
    pub fn category(&self) -> Option<PromptCategory> {
        PromptCategory::parse(&self.category)
    }

    /// Name, unbenannt `<Anbieter>: <Position>`; `position` zählt ab 1 über alle Prompts (INTEG-162).
    pub fn display_name(&self, position: usize) -> String {
        match self.name.trim() {
            "" => format!("{}: {position}", provider_label(&self.provider)),
            name => name.to_string(),
        }
    }

    /// Wirksame Inhaltsbegrenzung in Zeichen; `None` = ungekürzt.
    pub fn content_limit(&self) -> Option<usize> {
        let on = self
            .limit_content
            .unwrap_or(self.category() != Some(PromptCategory::Embeddings));
        let chars = self.max_content_chars.unwrap_or(DEFAULT_CONTENT_CHARS);
        on.then(|| usize::try_from(chars).unwrap_or(usize::MAX))
    }

    /// Alle Platzhalter des Prompt-Texts.
    pub fn placeholders(&self) -> Vec<Placeholder> {
        parse_template(&self.prompt)
            .into_iter()
            .filter_map(|p| match p {
                TemplatePart::Placeholder(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// Zahl eines Parameters unter einem der Namen.
    pub fn number(&self, names: &[&str]) -> Option<&serde_json::Number> {
        self.parameters
            .iter()
            .find(|p| names.contains(&p.name.as_str()))
            .and_then(|p| p.value.as_number())
    }

    /// Nutzerwert der Ausgabegrenze.
    pub fn max_tokens(&self) -> Option<u64> {
        self.number(&MAX_TOKENS)?.as_u64()
    }

    pub fn temperature(&self) -> Option<f64> {
        self.number(&["temperature"])?.as_f64()
    }

    /// Vektordimension (INTEG-187).
    pub fn dimensions(&self) -> Option<u32> {
        u32::try_from(self.number(&DIMENSIONS)?.as_u64()?).ok()
    }

    /// Parameter ohne eigenes Feld im Request (INTEG-175); der Adapter schreibt sie in den Body.
    pub fn extra_parameters(&self) -> Vec<PromptParameter> {
        let known = |name: &str| match self.category() {
            Some(PromptCategory::Chat) => MAX_TOKENS.contains(&name) || name == "temperature",
            Some(PromptCategory::Embeddings) => DIMENSIONS.contains(&name),
            _ => true,
        };
        let extra = self.parameters.iter().filter(|p| !known(&p.name));
        extra.cloned().collect()
    }

    /// Segment, auf das der Prompt beschränkt ist (INTEG-165).
    pub fn segment(&self) -> Option<&str> {
        self.segment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Geht der Prompt auch bei leerer Eingabe hinaus (INTEG-190)?
    pub fn sends_empty(&self, ai: &AiConfig) -> bool {
        match self.send_empty_input {
            SendEmptyInput::Send => true,
            SendEmptyInput::Skip => false,
            SendEmptyInput::Inherit => ai
                .prompt_providers
                .get(&self.provider)
                .is_some_and(|p| p.send_empty_input),
        }
    }

    /// Läuft der Prompt über Bild-URLs statt über Seiten (INTEG-163)?
    pub fn takes_image(&self) -> bool {
        self.input == PromptInput::Image
    }

    /// Was der Leser je Seite liefern muss.
    pub fn needs(&self, needs: &mut PromptNeeds) {
        let mut add = |p: Placeholder| match p {
            Placeholder::PageText => needs.page_text = true,
            Placeholder::Html => needs.html = true,
            Placeholder::Extraction(name) => {
                if !needs.extractors.contains(&name) {
                    needs.extractors.push(name);
                }
            }
            Placeholder::Detail(_) => {}
        };
        match &self.input {
            PromptInput::PageText => add(Placeholder::PageText),
            PromptInput::Html => add(Placeholder::Html),
            PromptInput::CustomExtraction { extractor } => {
                add(Placeholder::Extraction(extractor.trim().to_string()));
            }
            PromptInput::UrlDetails { .. } | PromptInput::Image | PromptInput::None => {}
        }
        self.placeholders().into_iter().for_each(add);
    }

    fn parameter_issue(&self, p: &PromptParameter) -> Option<PromptIssue> {
        let positive = p.value.as_u64().is_some_and(|n| n > 0);
        let name = p.name.as_str();
        let twice = |names: &[&str]| {
            let same = |x: &&PromptParameter| x.name == name || names.contains(&x.name.as_str());
            self.parameters.iter().filter(same).count() > 1
        };
        let valid = match self.category() {
            Some(PromptCategory::Chat) if MAX_TOKENS.contains(&name) => {
                positive && !twice(&MAX_TOKENS)
            }
            Some(PromptCategory::Chat) if name == "temperature" => {
                p.value.as_f64().is_some_and(|t| t >= 0.0) && !twice(&[])
            }
            Some(PromptCategory::Embeddings) if DIMENSIONS.contains(&name) => {
                positive && self.dimensions().is_some() && !twice(&DIMENSIONS)
            }
            // Die Moderation nimmt nur Modell und Eingabe an.
            Some(PromptCategory::Moderation) => {
                return Some(PromptIssue::ParameterUnsupported(p.name.clone()))
            }
            _ if RESERVED_PARAMETERS.contains(&plain_name(name).as_str()) || p.names_a_secret() => {
                return Some(PromptIssue::ParameterReserved(p.name.clone()))
            }
            // Ein unbekannter Name geht hinaus; ob das Modell ihn kennt, sagt der Anbieter.
            _ => !name.is_empty() && name.trim() == name && !p.value.is_null() && !twice(&[]),
        };
        (!valid).then(|| PromptIssue::ParameterInvalid(p.name.clone()))
    }

    /// Prüft den Prompt gegen das Profil. Hinweise, die einen Lauf verhindern, haben [`PromptIssue::blocks`].
    pub fn issues(&self, cfg: &CrawlConfig) -> Vec<PromptIssue> {
        let mut out = Vec::new();
        let id_ok = (1..=64).contains(&self.id.len())
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !id_ok {
            out.push(PromptIssue::InvalidId);
        }
        let offered = prompt_categories(&self.provider);
        if offered.is_empty() {
            out.push(PromptIssue::UnknownProvider(self.provider.clone()));
        } else if !self.category().is_some_and(|c| offered.contains(&c)) {
            out.push(PromptIssue::CategoryUnavailable(self.category.clone()));
        }
        if self.model.trim().is_empty() {
            out.push(PromptIssue::MissingModel);
        }
        let known = extractor_names(cfg);
        let mut extractors = Vec::new();
        match &self.input {
            PromptInput::CustomExtraction { extractor } => {
                extractors.push(extractor.trim().to_string())
            }
            PromptInput::UrlDetails { fields } if fields.is_empty() => {
                out.push(PromptIssue::NoFields)
            }
            PromptInput::Image if self.category() != Some(PromptCategory::Chat) => {
                out.push(PromptIssue::ImageInputUnavailable)
            }
            _ => {}
        }
        for part in parse_template(&self.prompt) {
            match part {
                TemplatePart::Unknown(name) => out.push(PromptIssue::UnknownPlaceholder(name)),
                TemplatePart::Placeholder(Placeholder::Extraction(name)) => extractors.push(name),
                _ => {}
            }
        }
        extractors.dedup();
        out.extend(
            extractors
                .into_iter()
                .filter(|n| !known.contains(n))
                .map(PromptIssue::UnknownExtractor),
        );
        let no_input = self.input == PromptInput::None;
        if self.prompt.trim().is_empty() && (no_input || self.category == "chat") {
            out.push(PromptIssue::EmptyPrompt);
        }
        if self.max_content_chars == Some(0) {
            out.push(PromptIssue::InvalidLimit);
        }
        if let Some(segment) = self.segment() {
            if !cfg.segments.list.iter().any(|s| s.name == segment) {
                out.push(PromptIssue::UnknownSegment(segment.to_string()));
            }
        }
        out.extend(
            self.parameters
                .iter()
                .filter_map(|p| self.parameter_issue(p)),
        );
        let mut needs = PromptNeeds::default();
        self.needs(&mut needs);
        if needs.page_text || needs.html {
            let rendering = cfg.rendering.mode == RenderingMode::JavaScript;
            let mut missing = Vec::new();
            if !cfg.extraction.store_html {
                missing.push("extraction.store_html");
            }
            if rendering && !cfg.extraction.store_rendered_html {
                missing.push("extraction.store_rendered_html");
            }
            if !missing.is_empty() {
                out.push(PromptIssue::HtmlNotStored(missing));
            }
        }
        out
    }
}

/// Eigener Prompt der Kategorie Embeddings mit dieser Kennung als Quelle der semantischen Analyse (INTEG-180, INTEG-188). `None` =
/// kein solcher Prompt. Der Schalter des Prompts zählt nicht: Die Quelle ist ausdrücklich gewählt.
pub fn embedding_prompt(cfg: &CrawlConfig, id: &str) -> Option<PromptEntry> {
    read_prompts(cfg, &cfg.ai.prompts).into_iter().find(|p| {
        p.id == id
            && p.def
                .as_ref()
                .is_some_and(|d| d.category() == Some(PromptCategory::Embeddings))
    })
}

/// Namen der Extraktoren in Spaltenreihenfolge, unbenannte als `Extractor <n>` (INTEG-040).
pub fn extractor_names(cfg: &CrawlConfig) -> Vec<String> {
    let extractors = &cfg.custom_extraction.extractors;
    extractors
        .iter()
        .enumerate()
        .map(|(i, e)| match e.name.trim() {
            "" => format!("Extractor {}", i + 1),
            name => name.to_string(),
        })
        .collect()
}

/// Befund zu einem Prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptIssue {
    /// Kein lesbarer Prompt; technische Ursache.
    Malformed(String),
    InvalidId,
    DuplicateId,
    UnknownProvider(String),
    CategoryUnavailable(String),
    MissingModel,
    NoFields,
    EmptyPrompt,
    UnknownPlaceholder(String),
    UnknownExtractor(String),
    ParameterUnsupported(String),
    /// Ein Parameter, den dieses Programm selbst setzt ([`RESERVED_PARAMETERS`]).
    ParameterReserved(String),
    ParameterInvalid(String),
    InvalidLimit,
    /// Das Profil hat kein Segment dieses Namens.
    UnknownSegment(String),
    /// Zuordnung der URLs zu diesem Segment steht noch nicht fest; steht nie am Prompt selbst.
    SegmentPending(String),
    /// Die semantische Analyse vergleicht alle Seiten; ein Prompt mit Segment ist keine Quelle dafür (INTEG-180).
    SegmentInAnalysis(String),
    /// Bilder gibt es nur als Eingabe von Chat-Prompts (INTEG-163, INTEG-166).
    ImageInputUnavailable,
    /// Dieser Lauf kann keine Bilder laden (08 AI-026); steht nie am Prompt selbst.
    ImagesNotLoadable,
    /// Die Eingabe braucht gespeichertes HTML; Konfigurationsschlüssel der ausgeschalteten Einstellungen.
    HtmlNotStored(Vec<&'static str>),
}

impl PromptIssue {
    /// Der Prompt läuft nicht. Ohne gespeichertes HTML läuft er, seine Einträge werden aber übersprungen.
    pub fn blocks(&self) -> bool {
        !matches!(self, Self::HtmlNotStored(_))
    }

    /// Kennung für die Oberfläche.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "malformed",
            Self::InvalidId => "invalidId",
            Self::DuplicateId => "duplicateId",
            Self::UnknownProvider(_) => "unknownProvider",
            Self::CategoryUnavailable(_) => "categoryUnavailable",
            Self::MissingModel => "missingModel",
            Self::NoFields => "noFields",
            Self::EmptyPrompt => "emptyPrompt",
            Self::UnknownPlaceholder(_) => "unknownPlaceholder",
            Self::UnknownExtractor(_) => "unknownExtractor",
            Self::ParameterUnsupported(_) => "parameterUnsupported",
            Self::ParameterReserved(_) => "parameterReserved",
            Self::ParameterInvalid(_) => "parameterInvalid",
            Self::InvalidLimit => "invalidLimit",
            Self::UnknownSegment(_) => "unknownSegment",
            Self::SegmentPending(_) => "segmentPending",
            Self::SegmentInAnalysis(_) => "segmentInAnalysis",
            Self::ImageInputUnavailable => "imageInputUnavailable",
            Self::ImagesNotLoadable => "imagesNotLoadable",
            Self::HtmlNotStored(_) => "htmlNotStored",
        }
    }

    /// Feld des Prompts, an dem der Befund steht.
    pub fn field(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "",
            Self::InvalidId | Self::DuplicateId => "id",
            Self::UnknownProvider(_) => "provider",
            Self::CategoryUnavailable(_) => "category",
            Self::MissingModel => "model",
            Self::NoFields
            | Self::UnknownExtractor(_)
            | Self::ImageInputUnavailable
            | Self::ImagesNotLoadable
            | Self::HtmlNotStored(_) => "input",
            Self::EmptyPrompt | Self::UnknownPlaceholder(_) => "prompt",
            Self::ParameterUnsupported(_)
            | Self::ParameterReserved(_)
            | Self::ParameterInvalid(_) => "parameters",
            Self::InvalidLimit => "maxContentChars",
            Self::UnknownSegment(_) | Self::SegmentPending(_) | Self::SegmentInAnalysis(_) => {
                "segment"
            }
        }
    }

    /// Der betroffene Wert (Platzhalter, Extraktor, Parameter, Konfigurationsschlüssel).
    pub fn value(&self) -> String {
        match self {
            Self::Malformed(v)
            | Self::UnknownProvider(v)
            | Self::CategoryUnavailable(v)
            | Self::UnknownPlaceholder(v)
            | Self::UnknownExtractor(v)
            | Self::ParameterUnsupported(v)
            | Self::ParameterReserved(v)
            | Self::ParameterInvalid(v)
            | Self::UnknownSegment(v)
            | Self::SegmentPending(v)
            | Self::SegmentInAnalysis(v) => v.clone(),
            Self::HtmlNotStored(keys) => keys.join(" + "),
            _ => String::new(),
        }
    }

    pub fn message_de(&self) -> String {
        let v = self.value();
        match self {
            Self::Malformed(_) => format!("Prompt nicht lesbar: {v}"),
            Self::InvalidId => "Kennung: 1 bis 64 Zeichen aus a–z, 0–9 und -".into(),
            Self::DuplicateId => "Kennung ist nicht eindeutig".into(),
            Self::UnknownProvider(_) => format!("Unbekannter Anbieter: {v}"),
            Self::CategoryUnavailable(_) => {
                format!("Kategorie wird für diesen Anbieter nicht unterstützt: {v}")
            }
            Self::MissingModel => "Kein Modell gewählt".into(),
            Self::NoFields => "Kein Feld der URL-Details gewählt".into(),
            Self::EmptyPrompt => "Prompt-Text ist leer".into(),
            Self::UnknownPlaceholder(_) => format!("Unbekannter Platzhalter: {{{{{v}}}}}"),
            Self::UnknownExtractor(_) => format!("Extraktor nicht vorhanden: {v}"),
            Self::ParameterUnsupported(_) => {
                format!("Diese Aufgabe hat keine Modellparameter: {v}")
            }
            Self::ParameterReserved(_) => format!(
                "Parameter ist gesperrt, weil OpenSpider ihn selbst setzt oder weil er Zugangsdaten enthält: {v}"
            ),
            Self::ParameterInvalid(_) => format!("Modellparameter hat keinen gültigen Wert: {v}"),
            Self::InvalidLimit => "Inhaltsbegrenzung muss mindestens 1 Zeichen sein".into(),
            Self::UnknownSegment(_) => format!("Segment nicht vorhanden: {v}"),
            Self::SegmentPending(_) => {
                format!("Prompts mit Segment laufen erst nach dem Crawl und seiner Analyse: {v}")
            }
            Self::SegmentInAnalysis(_) => format!(
                "Ein Prompt mit Segment kann nicht Quelle der semantischen Analyse sein: {v}"
            ),
            Self::ImageInputUnavailable => {
                "Bilder sind nur für Prompts möglich, die Text schreiben".into()
            }
            Self::ImagesNotLoadable => {
                "Prompts mit Bildern laufen erst nach dem Crawl, in einem eigenen Lauf".into()
            }
            Self::HtmlNotStored(_) => format!("Eingabe benötigt gespeichertes HTML: {v}"),
        }
    }

    pub fn message_en(&self) -> String {
        let v = self.value();
        match self {
            Self::Malformed(_) => format!("Prompt cannot be read: {v}"),
            Self::InvalidId => "ID: 1 to 64 characters from a–z, 0–9 and -".into(),
            Self::DuplicateId => "ID is not unique".into(),
            Self::UnknownProvider(_) => format!("Unknown provider: {v}"),
            Self::CategoryUnavailable(_) => {
                format!("Category is not supported for this provider: {v}")
            }
            Self::MissingModel => "No model selected".into(),
            Self::NoFields => "No URL detail field selected".into(),
            Self::EmptyPrompt => "Prompt text is empty".into(),
            Self::UnknownPlaceholder(_) => format!("Unknown placeholder: {{{{{v}}}}}"),
            Self::UnknownExtractor(_) => format!("Extractor does not exist: {v}"),
            Self::ParameterUnsupported(_) => format!("This task has no model parameters: {v}"),
            Self::ParameterReserved(_) => format!(
                "Parameter is blocked because OpenSpider sets it itself or because it contains credentials: {v}"
            ),
            Self::ParameterInvalid(_) => format!("Model parameter has no valid value: {v}"),
            Self::InvalidLimit => "Content limit must be at least 1 character".into(),
            Self::UnknownSegment(_) => format!("Segment does not exist: {v}"),
            Self::SegmentPending(_) => format!(
                "Prompts limited to a segment run only after the crawl and its analysis: {v}"
            ),
            Self::SegmentInAnalysis(_) => format!(
                "A prompt limited to a segment cannot be the source of the semantic analysis: {v}"
            ),
            Self::ImageInputUnavailable => {
                "Images are only possible for prompts that write text".into()
            }
            Self::ImagesNotLoadable => {
                "Prompts with images run only after the crawl, in a run of their own".into()
            }
            Self::HtmlNotStored(_) => format!("Input requires stored HTML: {v}"),
        }
    }
}

/// Ein Eintrag aus `ai.prompts` mit seinen Befunden.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptEntry {
    /// Kennung laut Profil; leer, wenn sie fehlt.
    pub id: String,
    pub display_name: String,
    /// `None` = nicht lesbar.
    pub def: Option<PromptDef>,
    pub issues: Vec<PromptIssue>,
}

impl PromptEntry {
    /// Eingeschaltet und ausführbar.
    pub fn runnable(&self) -> Option<&PromptDef> {
        self.def
            .as_ref()
            .filter(|d| d.enabled && !self.issues.iter().any(PromptIssue::blocks))
    }

    pub fn enabled(&self) -> bool {
        self.def.as_ref().is_none_or(|d| d.enabled)
    }
}

/// Liest und prüft Prompts in der Reihenfolge des Profils.
pub fn read_prompts(cfg: &CrawlConfig, prompts: &[Value]) -> Vec<PromptEntry> {
    let mut seen = std::collections::BTreeSet::new();
    prompts
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
            let id = text("id").to_string();
            let (display_name, def, mut issues) =
                match serde_json::from_value::<PromptDef>(value.clone()) {
                    Ok(def) => (def.display_name(i + 1), Some(def.clone()), def.issues(cfg)),
                    Err(e) => {
                        let name = [text("name"), &id]
                            .into_iter()
                            .find(|n| !n.trim().is_empty())
                            .map_or_else(|| format!("#{}", i + 1), str::to_string);
                        (name, None, vec![PromptIssue::Malformed(e.to_string())])
                    }
                };
            if !id.is_empty() && !seen.insert(id.clone()) {
                issues.push(PromptIssue::DuplicateId);
            }
            PromptEntry {
                id,
                display_name,
                def,
                issues,
            }
        })
        .collect()
}

/// Regeln, die schon das Speichern des Profils verhindern: Anzahl und eindeutige Kennungen (Feldpfad, Meldung).
pub(crate) fn save_issues(prompts: &[Value]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if prompts.len() > MAX_PROMPTS {
        out.push((
            "ai.prompts".into(),
            format!("Maximal {MAX_PROMPTS} Prompts"),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (i, id) in prompts
        .iter()
        .enumerate()
        .filter_map(|(i, p)| Some((i, p.get("id")?.as_str()?)))
    {
        if !seen.insert(id) {
            out.push((
                format!("ai.prompts[{i}].id"),
                PromptIssue::DuplicateId.message_de(),
            ));
        }
    }
    out
}

/// Welche Angaben der Leser über die Spalten der URL hinaus laden muss.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptNeeds {
    pub page_text: bool,
    pub html: bool,
    /// Namen nach [`extractor_names`].
    pub extractors: Vec<String>,
}

/// Angaben einer internen HTML-Seite mit Status 200. `Debug` zeigt nie Inhalt (08 AI-026, Klarstellung 14).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PromptPage {
    pub url_id: i64,
    /// Nur vorhandene Werte.
    pub details: BTreeMap<UrlDetail, String>,
    /// `None` = kein gespeichertes HTML (oder nicht angefordert).
    pub page_text: Option<String>,
    pub html: Option<String>,
    /// Werte je angefordertem Extraktor.
    pub extractions: BTreeMap<String, String>,
}

impl std::fmt::Debug for PromptPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptPage")
            .field("url_id", &self.url_id)
            .field("details", &self.details.keys())
            .field("page_text", &self.page_text.as_ref().map(String::len))
            .field("html", &self.html.as_ref().map(String::len))
            .field("extractions", &self.extractions.keys())
            .finish()
    }
}

/// Liest die Angaben einzelner Seiten aus der Crawl-Datei. Andere Kennungen (extern, kein HTML, Status ungleich 200) fehlen im
/// Ergebnis. Umsetzung: `os_engine::prompt_input`.
pub type PromptPageReader = Arc<
    dyn Fn(&Path, &CrawlConfig, &PromptNeeds, &[i64]) -> Result<Vec<PromptPage>, String>
        + Send
        + Sync,
>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prompt(patch: Value) -> Value {
        let mut p = json!({"id": "p", "provider": "openai", "category": "chat", "model": "m", "prompt": "Text"});
        for (k, v) in patch.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    }

    fn codes(cfg: &CrawlConfig, patch: Value) -> Vec<&'static str> {
        let entries = read_prompts(cfg, &[prompt(patch)]);
        entries[0].issues.iter().map(PromptIssue::code).collect()
    }

    // spec: INTEG-162
    #[test]
    fn the_101st_prompt_and_a_repeated_id_are_rejected() {
        let mut cfg = CrawlConfig::default();
        cfg.ai.prompts = (0..100)
            .map(|i| prompt(json!({"id": format!("p{i}")})))
            .collect();
        assert!(cfg.validate().is_ok());
        cfg.ai.prompts.push(prompt(json!({"id": "p100"})));
        assert_eq!(cfg.validate().errors[0].path, "ai.prompts");
        cfg.ai.prompts.truncate(1);
        cfg.ai.prompts.push(prompt(json!({"id": "p0"})));
        assert_eq!(cfg.validate().errors[0].path, "ai.prompts[1].id");
    }

    // spec: INTEG-162
    #[test]
    fn unnamed_prompts_are_named_after_provider_and_position() {
        let cfg = CrawlConfig::default();
        let entries = read_prompts(
            &cfg,
            &[
                prompt(json!({})),
                prompt(json!({"id": "b", "name": "Sprache"})),
                prompt(json!({"id": "c", "provider": "gemini"})),
            ],
        );
        let names: Vec<_> = entries.iter().map(|e| e.display_name.as_str()).collect();
        assert_eq!(names, ["OpenAI: 1", "Sprache", "Gemini: 3"]);
    }

    // spec: INTEG-162
    // spec: INTEG-163
    #[test]
    fn inputs_from_html_warn_while_html_is_not_stored() {
        let mut cfg = CrawlConfig::default();
        for patch in [
            json!({"input": {"type": "pageText"}}),
            json!({"input": {"type": "html"}}),
            json!({"prompt": "{{ page_text }}"}),
        ] {
            assert_eq!(codes(&cfg, patch.clone()), ["htmlNotStored"], "{patch}");
        }
        let page_text = json!({"input": {"type": "pageText"}});
        assert!(read_prompts(&cfg, &[prompt(page_text.clone())])[0]
            .runnable()
            .is_some());
        cfg.extraction.store_html = true;
        assert!(codes(&cfg, page_text.clone()).is_empty());
        cfg.rendering.mode = RenderingMode::JavaScript;
        let entry = &read_prompts(&cfg, &[prompt(page_text)])[0];
        assert_eq!(entry.issues[0].value(), "extraction.store_rendered_html");
    }

    // spec: INTEG-166
    #[test]
    fn categories_per_provider() {
        for (provider, n) in [
            ("openai", 3),
            ("gemini", 2),
            ("ollama", 2),
            ("openrouter", 2),
            ("custom:test", 2),
            ("anthropic", 1),
            ("custom:", 0),
        ] {
            assert_eq!(prompt_categories(provider).len(), n, "{provider}");
        }
        let cfg = CrawlConfig::default();
        for (provider, category) in [
            ("anthropic", "embeddings"),
            ("ollama", "moderation"),
            ("openai", "imageGeneration"),
        ] {
            let patch = json!({"provider": provider, "category": category});
            assert_eq!(codes(&cfg, patch), ["categoryUnavailable"]);
        }
    }

    // spec: INTEG-164
    #[test]
    fn templates_split_into_text_and_placeholders() {
        assert_eq!(
            parse_template("Titel: {{title}} / {{ extraction:Preis }} {{foo}} {{offen"),
            [
                TemplatePart::Text("Titel: ".into()),
                TemplatePart::Placeholder(Placeholder::Detail(UrlDetail::Title1)),
                TemplatePart::Text(" / ".into()),
                TemplatePart::Placeholder(Placeholder::Extraction("Preis".into())),
                TemplatePart::Text(" ".into()),
                TemplatePart::Unknown("foo".into()),
                TemplatePart::Text(" {{offen".into()),
            ]
        );
        let mut cfg = CrawlConfig::default();
        let text = json!({"prompt": "{{foo}} {{extraction:Preis}}"});
        assert_eq!(
            codes(&cfg, text.clone()),
            ["unknownPlaceholder", "unknownExtractor"]
        );
        cfg.custom_extraction.extractors.push(crate::Extractor {
            name: "Preis".into(),
            ..Default::default()
        });
        assert_eq!(codes(&cfg, text), ["unknownPlaceholder"]);
    }

    // spec: INTEG-172
    // spec: INTEG-180
    #[test]
    fn content_limit_is_on_for_chat_and_off_for_embeddings() {
        let limit = |patch| {
            serde_json::from_value::<PromptDef>(prompt(patch))
                .unwrap()
                .content_limit()
        };
        assert_eq!(limit(json!({})), Some(5_000));
        assert_eq!(limit(json!({"category": "embeddings"})), None);
        assert_eq!(
            limit(json!({"category": "embeddings", "limitContent": true, "maxContentChars": 20})),
            Some(20)
        );
        assert_eq!(limit(json!({"limitContent": false})), None);
    }

    // spec: INTEG-162
    // Nicht umgesetzte Angaben dürfen nicht still entfallen: Der Prompt liefe sonst anders oder auf mehr Seiten.
    #[test]
    fn settings_this_version_cannot_honour_stop_the_prompt() {
        let cfg = CrawlConfig::default();
        let parameter =
            |name: &str, value: Value| json!({"parameters": [{"name": name, "value": value}]});
        assert!(codes(&cfg, parameter("max_tokens", json!(300))).is_empty());
        assert_eq!(
            codes(&cfg, parameter("max_tokens", json!("300"))),
            ["parameterInvalid"]
        );
        assert_eq!(codes(&cfg, json!({"segment": "Blog"})), ["unknownSegment"]);
        // Bilder sind seit 1.2 Eingabe von Chat-Prompts, sonst nicht (INTEG-163, INTEG-166).
        let image = |category| json!({"input": {"type": "image"}, "category": category});
        assert!(codes(&cfg, image("chat")).is_empty());
        for category in ["embeddings", "moderation"] {
            assert_eq!(codes(&cfg, image(category)), ["imageInputUnavailable"]);
        }
    }

    // spec: INTEG-169
    // spec: INTEG-175
    // Ein Hinweis für beide Gründe: vom Programm gesetzt oder Zugangsdaten.
    #[test]
    fn the_message_for_a_blocked_parameter_names_both_reasons() {
        for name in ["model", "access_token"] {
            let issue = PromptIssue::ParameterReserved(name.into());
            let (de, en) = (issue.message_de(), issue.message_en());
            assert!(de.contains("selbst setzt") && de.contains("Zugangsdaten"));
            assert!(en.contains("sets it itself") && en.contains("credentials"));
            assert!(de.ends_with(name) && en.ends_with(name));
        }
    }

    // spec: INTEG-169
    #[test]
    fn a_parameter_never_carries_credentials_at_any_depth() {
        let cfg = CrawlConfig::default();
        let found = |name: &str, value: &Value| {
            codes(
                &cfg,
                json!({"parameters": [{"name": name, "value": value}]}),
            )
        };
        for name in [
            "access_token",
            "token",
            "Bearer",
            "credentials",
            "private_key",
            "session-cookie",
            "client_secret",
            "extra_headers",
        ] {
            assert_eq!(found(name, &json!("x")), ["parameterReserved"], "{name}");
        }
        for value in [
            json!({"x-api-key": "x"}),
            json!({"a": {"b": {"accessToken": "x"}}}),
            json!([1, ["b", {"credentials": null}]]),
            json!({"list": [{"ok": 1}, {"Authorization": "x"}]}),
        ] {
            assert_eq!(found("metadata", &value), ["parameterReserved"], "{value}");
        }
        // Gängige Modellparameter bleiben erlaubt; ein Wert ist kein Name.
        for (name, value) in [
            ("max_tokens", json!(50)),
            ("max_output_tokens", json!(50)),
            ("maxOutputTokens", json!(50)),
            ("max_completion_tokens", json!(50)),
            ("num_predict", json!(50)),
            ("num_ctx", json!(4096)),
            ("top_k", json!(20)),
            ("top_logprobs", json!(2)),
            ("seed", json!(1)),
            ("stop", json!(["token", "secret"])),
            ("stop_token_ids", json!([1, 2])),
            ("logit_bias", json!({"50256": -100})),
            ("frequency_penalty", json!(0.5)),
            ("prompt_cache_key", json!("seiten")),
            ("safety_identifier", json!("team")),
            ("reasoning_effort", json!("low")),
            (
                "thinking",
                json!({"type": "enabled", "budget_tokens": 1024}),
            ),
            (
                "thinkingConfig",
                json!({"thinkingBudget": 0, "includeThoughts": false}),
            ),
            (
                "metadata",
                json!({"user_id": "team", "tags": ["cookie", "a"]}),
            ),
        ] {
            let found = found(name, &value);
            assert!(!found.contains(&"parameterReserved"), "{name}: {found:?}");
        }
    }

    // spec: INTEG-175
    #[test]
    fn free_parameters_are_allowed_unless_they_replace_what_the_program_sets() {
        let cfg = CrawlConfig::default();
        let parameter =
            |name: &str, value: Value| json!({"parameters": [{"name": name, "value": value}]});
        for (name, value) in [
            ("top_p", json!(0.5)),
            ("reasoning", json!({"effort": "low"})),
            ("logprobs", json!(false)),
            ("user", json!("team")),
            ("max_completion_tokens", json!(50)),
        ] {
            assert!(codes(&cfg, parameter(name, value)).is_empty(), "{name}");
        }
        for name in [
            "model",
            "system_instruction",
            "previous_response_id",
            "N",
            "tools",
            "x-api-key",
        ] {
            let found = codes(&cfg, parameter(name, json!("x")));
            assert_eq!(found, ["parameterReserved"], "{name}");
        }
        for (name, value) in [("top_p", Value::Null), ("", json!(1)), (" top_p", json!(1))] {
            let found = codes(&cfg, parameter(name, value));
            assert_eq!(found, ["parameterInvalid"], "{name}");
        }
        let twice = |a: &str, b: &str| json!({"parameters": [{"name": a, "value": 1}, {"name": b, "value": 2}]});
        for (a, b) in [("top_p", "top_p"), ("max_tokens", "num_predict")] {
            assert_eq!(
                codes(&cfg, twice(a, b)),
                ["parameterInvalid", "parameterInvalid"]
            );
        }
        let mut moderation = parameter("top_p", json!(1));
        moderation["category"] = json!("moderation");
        assert_eq!(codes(&cfg, moderation), ["parameterUnsupported"]);
        let def = |patch| serde_json::from_value::<PromptDef>(prompt(patch)).unwrap();
        let both = def(
            json!({"parameters": [{"name": "temperature", "value": 0.2}, {"name": "top_p", "value": 0.5}]}),
        );
        let extra = both.extra_parameters();
        assert_eq!((extra.len(), extra[0].name.as_str()), (1, "top_p"));
        assert_eq!(both.temperature(), Some(0.2));
    }

    // spec: INTEG-165
    #[test]
    fn a_segment_must_exist_in_the_profile() {
        let mut cfg = CrawlConfig::default();
        assert_eq!(codes(&cfg, json!({"segment": "Blog"})), ["unknownSegment"]);
        cfg.segments.list.push(crate::config::SegmentConfig {
            name: "Blog".into(),
            ..Default::default()
        });
        assert!(codes(&cfg, json!({"segment": "Blog"})).is_empty());
        assert!(codes(&cfg, json!({"segment": ""})).is_empty());
    }

    // spec: INTEG-190
    #[test]
    fn the_setting_of_a_prompt_comes_before_that_of_its_provider() {
        let mut cfg = CrawlConfig::default();
        let sends = |cfg: &CrawlConfig, value: &str| {
            serde_json::from_value::<PromptDef>(prompt(json!({"sendEmptyInput": value})))
                .unwrap()
                .sends_empty(&cfg.ai)
        };
        let all = ["inherit", "send", "skip"];
        assert_eq!(all.map(|v| sends(&cfg, v)), [false, true, false]);
        let on = crate::config::PromptProvider {
            send_empty_input: true,
        };
        cfg.ai.prompt_providers.insert("openai".into(), on);
        assert_eq!(all.map(|v| sends(&cfg, v)), [true, true, false]);
        cfg.ai.prompt_providers = [("gemini".to_string(), on)].into();
        assert!(!sends(&cfg, "inherit"), "anderer Anbieter");
    }

    // spec: INTEG-169
    #[test]
    fn reading_and_writing_keeps_unknown_fields() {
        let value = prompt(json!({
            "name": "N", "enabled": true, "input": {"type": "urlDetails", "fields": ["Title 1", "H1-1"]},
            "systemPrompt": "S", "parameters": [], "sendEmptyInput": "send", "version": "1.0.0"
        }));
        let def: PromptDef = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&def).unwrap(), value);
    }
}
