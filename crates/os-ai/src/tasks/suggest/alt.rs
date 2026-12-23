//! Alt-Text-Vorschläge (AI-073, M4-V02): Einträge je Bild-URL, eigene Regeln (Vorsatz „Bild von“, Dateiname) und die
//! Bilder eines Laufs. Geladen wird über [`SharedImages`] nach den Regeln aus AI-026; `os-ai` ruft selbst keine Website ab.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use os_model::ai::hook::{ImageAiFields, IMAGE_MAX_BYTES};
use os_model::ai::AiStatus;
use os_store::ai::suggestions::AltSubject;
use serde::Deserialize;

use super::element::Element;
use super::run::PageInput;
use crate::catalog::pricing::{DEFAULT_IMAGE_TOKENS, UNKNOWN_IMAGE_DIMENSIONS};
use crate::catalog::ImageTokens;
use crate::decisions::exec::ImageReload;
use crate::policy::{FieldSet, FieldValue, FieldValues, InputField};
use crate::run::images::SharedImages;

/// Verstoß: Der Text beginnt mit „Bild von“, „image of“ …
pub const PREFIX: &str = "prefix";
/// Verstoß: Der Text ist der Dateiname.
pub const FILENAME: &str = "filename";

const RULES: &str = include_str!("../../../../../resources/ai/rules/alt-text.json");

#[derive(Deserialize)]
struct Rules {
    prefixes: BTreeMap<String, Vec<String>>,
    articles: Vec<String>,
}

/// Alle Vorsätze in Kleinbuchstaben, längste zuerst, und die Artikel, die davor stehen dürfen.
fn rules() -> &'static (Vec<String>, Vec<String>) {
    static PARSED: OnceLock<(Vec<String>, Vec<String>)> = OnceLock::new();
    PARSED.get_or_init(|| {
        let rules: Rules = serde_json::from_str(RULES).expect("alt-text.json ist gültig");
        let mut prefixes: Vec<String> = rules
            .prefixes
            .into_values()
            .flatten()
            .map(|p| p.to_lowercase())
            .collect();
        prefixes.sort_by_key(|p| std::cmp::Reverse(p.len()));
        (prefixes, rules.articles)
    })
}

/// Vorsatz wie „Bild von“, mit dem `text` beginnt, gleich in welcher Sprache; ein Artikel davor zählt nicht.
pub fn prefix_of(text: &str) -> Option<&'static str> {
    let (prefixes, articles) = rules();
    let lower = text.trim_start().to_lowercase().replace('\u{2019}', "'");
    let starts = |s: &str| {
        prefixes.iter().find(|p| {
            s.strip_prefix(p.as_str()).is_some_and(|rest| {
                p.ends_with([':', '\'']) || !rest.starts_with(|c: char| c.is_alphanumeric())
            })
        })
    };
    let without_article = articles.iter().find_map(|a| {
        let rest = lower.strip_prefix(a.as_str())?;
        (a.ends_with('\'') || rest.starts_with(' ')).then(|| rest.trim_start())
    });
    starts(&lower)
        .or_else(|| without_article.and_then(starts))
        .map(String::as_str)
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Gleicht `text` dem Dateinamen der Bildadresse, mit oder ohne Endung?
pub fn is_filename(address: &str, text: &str) -> bool {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let path = path.split_once("://").map_or(path, |(_, r)| r);
    let Some((_, file)) = path.rsplit_once('/').filter(|(_, f)| !f.is_empty()) else {
        return false;
    };
    let file = percent_decoded(file).to_lowercase();
    let text = text.trim().to_lowercase();
    text == file || file.rsplit_once('.').is_some_and(|(stem, _)| stem == text)
}

/// Ein Bild mit der Einbindung, aus der sein Kontext stammt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltImage {
    pub image: ImageAiFields,
    pub subject: AltSubject,
    /// Mindestens eine Einbindung ohne bzw. mit unpassendem oder zu langem Alt-Text (Standard-Geltungsbereich).
    pub affected: bool,
}

impl AltImage {
    /// Ausschluss, der schon aus dem Crawl feststeht (AI-012): wird weder gezählt noch geladen.
    pub fn excluded(&self) -> Option<AiStatus> {
        if self.image.is_svg() {
            Some(AiStatus::SkippedUnsupportedFormat)
        } else if self.image.size_bytes.is_some_and(|b| b > IMAGE_MAX_BYTES) {
            Some(AiStatus::SkippedImageTooLarge)
        } else {
            None
        }
    }

    /// Eingabe des Laufs: die Adresse ist die des Bildes, Titel und Sprache sind die der Seite.
    pub fn input(&self) -> PageInput {
        PageInput {
            url_id: self.image.url_id,
            address: self.image.url.clone(),
            title: self.image.page_title.clone(),
            language: self.subject.language.clone(),
            ..PageInput::default()
        }
    }
}

impl AltImage {
    /// Gesendete Felder (AI-073, Nachtrag 22.12.2026) ohne das Bild selbst.
    pub fn field_values(&self) -> FieldValues {
        let mut values = self.input().field_values();
        for (field, text) in [
            (InputField::Alt, self.image.alt.as_deref()),
            (InputField::ImageContext, self.image.context.as_deref()),
        ] {
            if let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) {
                values.insert(field, FieldValue::Text(text.to_string()));
            }
        }
        values
    }

    /// Feldmenge der Einwilligung; fremde Bilder sind ein eigenes Feld (AI-018, Nachtrag 22.12.2026).
    pub fn fields(&self) -> FieldSet {
        let mut fields = Element::Alt.fields();
        if !self.image.internal {
            fields.insert(InputField::ExternalImage);
        }
        fields
    }
}

/// Fasst die Paare (Bild, Alt-Text) eines Crawls je Bild-URL zusammen (AI-073, Nachtrag 22.12.2026). Betroffen ist ein
/// Paar ohne Attribut, mit leerem oder mit zu langem Alt-Text (ONPAGE-175 bis 177) und eines, das nach AI-056 das Bild
/// nicht beschreibt (`unfit`). Kontext, `Alt Text` und `Pages` stammen aus den betroffenen Paaren; hat ein Bild keines,
/// aus allen. Grundmenge nach AI-026: Status 200, fremde Bilder nur mit `include_external`.
pub fn alt_images(
    pairs: &[ImageAiFields],
    unfit: &BTreeSet<(i64, Option<String>)>,
    max_chars: u32,
    include_external: bool,
) -> BTreeMap<i64, AltImage> {
    let mut by_image: BTreeMap<i64, Vec<&ImageAiFields>> = BTreeMap::new();
    for p in pairs {
        if p.status_code == Some(200) && (p.internal || include_external) {
            by_image.entry(p.url_id).or_default().push(p);
        }
    }
    let affects = |p: &&ImageAiFields| {
        p.alt.as_deref().is_none_or(|a| {
            a.is_empty() || a.chars().count() > usize::try_from(max_chars).unwrap_or(usize::MAX)
        }) || unfit.contains(&(p.url_id, p.alt.clone()))
    };
    by_image
        .into_iter()
        .filter_map(|(id, all)| {
            let hit: Vec<&ImageAiFields> = all.iter().copied().filter(affects).collect();
            let affected = !hit.is_empty();
            let used = if affected { hit } else { all };
            let context = used
                .iter()
                .min_by(|a, b| (&a.page_url, &a.alt).cmp(&(&b.page_url, &b.alt)))?;
            let pages: BTreeSet<i64> = used
                .iter()
                .flat_map(|p| p.page_ids.iter().copied())
                .collect();
            let language = context.page_lang.clone().or_else(|| {
                let sample = [context.page_title.as_deref(), context.context.as_deref()];
                let sample = sample.into_iter().flatten().collect::<Vec<_>>().join(" ");
                super::lang::detect(&sample, super::lang::MIN_CONFIDENCE)
            });
            let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
            Some((
                id,
                AltImage {
                    image: (*context).clone(),
                    subject: AltSubject {
                        alt: context.alt.clone(),
                        more: count(used.len() - 1),
                        pages: count(pages.len()),
                        page: context.page_url.clone(),
                        language,
                    },
                    affected,
                },
            ))
        })
        .collect()
}

/// Bilder eines Alt-Text-Laufs.
pub struct AltRun<'a> {
    /// Je Bild-ID, mindestens die Bilder aus `ElementJob::pages`.
    pub images: &'a BTreeMap<i64, AltImage>,
    pub shared: &'a SharedImages,
    /// „Externe Bilder einbeziehen“ (AI-026).
    pub include_external: bool,
    /// Belegter Bild-Token-Schätzwert des Modells (AI-010).
    pub image_tokens: Option<ImageTokens>,
    /// Grenze der Base64-Länge des Anbieters (AI-026).
    pub max_base64: u64,
}

/// Tokens eines Bildes mit `dimensions` (Voranschlag und Reservierung, AI-012).
pub fn image_tokens(model: Option<&ImageTokens>, dimensions: Option<(u32, u32)>) -> u64 {
    model
        .and_then(|t| t.tokens(dimensions.unwrap_or(UNKNOWN_IMAGE_DIMENSIONS)))
        .unwrap_or(DEFAULT_IMAGE_TOKENS)
}

/// Zeile „Bilder werden neu geladen“ des Voranschlags über die Bilder, die der Lauf laden würde.
pub fn reload<'a>(
    images: impl IntoIterator<Item = &'a AltImage>,
    model: Option<&ImageTokens>,
) -> ImageReload {
    let mut out = ImageReload::default();
    let mut hosts = BTreeSet::new();
    for i in images {
        out.images += 1;
        out.bytes = out.bytes.saturating_add(i.image.size_bytes.unwrap_or(0));
        hosts.insert(i.image.host());
    }
    out.hosts = hosts.len() as u64;
    out.rough_tokens = out.images > 0 && model.is_none();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-073
    // Vorsätze aus `resources/ai/rules/alt-text.json`, auch mit Artikel; Wortanfänge wie „Bildervonn“ zählen nicht.
    #[test]
    fn prefixes_are_found_in_every_language() {
        for bad in [
            "Bild von einem Zelt",
            "Foto von Wanderern am See",
            "Ein Foto von Wanderern",
            "image of a tent",
            "An image of a tent",
            "A photo of two hikers",
            "Bild: Zelt am See",
            "Photo d\u{2019}une tente",
        ] {
            assert!(prefix_of(bad).is_some(), "{bad}");
        }
        for good in [
            "Zelt am See",
            "Bildschirm mit Wetterkarte",
            "Bilder vom Gipfel an einer Wand",
            "Photograph beim Einrichten der Kamera",
            "The image editor's toolbar",
            "Der Wanderweg führt durch einen Wald",
        ] {
            assert_eq!(prefix_of(good), None, "{good}");
        }
    }

    // spec: AI-073
    #[test]
    fn filenames_are_recognized_with_and_without_extension() {
        let url = "http://ai.test:8080/images/Zelt%20am-See.JPG?v=2";
        for bad in ["zelt am-see.jpg", "Zelt am-See", " ZELT AM-SEE "] {
            assert!(is_filename(url, bad), "{bad}");
        }
        assert!(!is_filename(url, "Zelt am See"));
        assert!(!is_filename("http://ai.test:8080/", ""));
    }

    fn pair(url_id: i64, alt: Option<&str>, page: &str, pages: &[i64]) -> ImageAiFields {
        ImageAiFields {
            url_id,
            url: format!("http://ai.test:8080/images/{url_id}.png"),
            internal: url_id < 100,
            status_code: Some(200),
            alt: alt.map(str::to_string),
            page_url: page.into(),
            page_lang: Some("de".into()),
            pages: pages.len() as u64,
            page_ids: pages.to_vec(),
            ..ImageAiFields::default()
        }
    }

    // spec: AI-073
    // Bild auf 3 Seiten, 2 davon mit `alt=""`: `Pages` = 2, Kontext aus der betroffenen Einbindung; ein Bild nur mit
    // passendem Alt-Text gehört nicht zum Standard; mehrere betroffene Texte mit „(+n)“; fremde Bilder nur per Option.
    #[test]
    fn only_affected_embeddings_count() {
        let long = "x".repeat(101);
        let pairs = [
            pair(1, Some("Zelt am See"), "http://ai.test:8080/a/", &[1]),
            pair(1, Some(""), "http://ai.test:8080/b/", &[2, 3]),
            pair(2, Some("Rucksack"), "http://ai.test:8080/a/", &[1]),
            pair(3, None, "http://ai.test:8080/c/", &[3]),
            pair(3, Some(&long), "http://ai.test:8080/b/", &[2, 3]),
            pair(4, Some("IMG_2034"), "http://ai.test:8080/a/", &[1]),
            pair(100, None, "http://ai.test:8080/a/", &[1]),
        ];
        let unfit = BTreeSet::from([(4, Some("IMG_2034".to_string()))]);
        let got = alt_images(&pairs, &unfit, 100, false);
        assert_eq!(got.keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(got[&1].subject.pages, 2);
        assert_eq!(got[&1].subject.page, "http://ai.test:8080/b/");
        assert_eq!(got[&1].subject.display().as_deref(), Some(""));
        assert!(got[&1].affected && !got[&2].affected && got[&4].affected);
        assert_eq!((got[&3].subject.more, got[&3].subject.pages), (1, 2));
        assert_eq!(got[&3].subject.display(), Some(format!("{long} (+1)")));
        assert!(alt_images(&pairs, &unfit, 100, true).contains_key(&100));
    }
}
