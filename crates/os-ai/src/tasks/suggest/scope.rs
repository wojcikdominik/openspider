//! Geltungsbereich und Eingaben eines Vorschlagslaufs (08 AI-070), gemeinsam für App, CLI und MCP. Wer aufruft, liest die
//! Crawl-Datei und wertet die Problemfilter der Tabs aus; hier entsteht daraus, welche Einträge mit welchem Kontext laufen.
use std::collections::{BTreeMap, BTreeSet};

use os_model::ai::hook::{ImageAiFields, PageAiFields};
use os_model::CrawlConfig;
use os_store::ai::suggestions as store;
use os_store::{CrawlFile, StoreError};
use serde::Deserialize;
use serde_json::Value;

use super::alt::{alt_images, AltImage};
use super::{Element, PageInput, RuleSet, SiteIndex, SuggestOptions};

/// Je Bild-ID ein Eintrag der Alt-Text-Vorschläge.
pub type Images = BTreeMap<i64, AltImage>;

/// URLs eines Segments.
pub type SegmentFn<'a, E> = &'a dyn Fn(i64) -> Result<Vec<i64>, E>;

/// Höchstlänge des Seitentext-Auszugs im Kontext (Zeichen, Kürzung an Zeichengrenzen wie INTEG-172).
pub const TEXT_EXCERPT_CHARS: usize = 2_000;

fn excerpt(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(TEXT_EXCERPT_CHARS).collect()
}

fn answer_text(v: &Value) -> Option<String> {
    v.get("choice")
        .or_else(|| v.get("value"))
        .and_then(Value::as_str)
        .or_else(|| v.as_str())
        .map(str::to_string)
}

/// Antwort ist nach AI-037 `false`: Prädikat-Antwort der Engine `{"type": "predicate", "probability": p}`
/// (`decisions::exec::answer_value`) mit `p < true_at` (08 AI-070, Nachtrag 29.11.2026, K4-61); dazu weiter die Formen
/// `false`, `{"value": false}` und `{"answer": false}`.
fn answer_false(v: &Value, true_at: f64) -> bool {
    *v == Value::Bool(false)
        || v.get("value") == Some(&Value::Bool(false))
        || v.get("answer") == Some(&Value::Bool(false))
        || (v.get("type").and_then(Value::as_str) == Some("predicate")
            && v.get("probability")
                .and_then(Value::as_f64)
                .is_some_and(|p| p < true_at))
}

/// Seiten, Eingaben und Index eines Crawls (lesend).
pub struct SiteContext {
    pub rows: Vec<store::PageRow>,
    pub inputs: BTreeMap<i64, PageInput>,
    pub index: SiteIndex,
    /// Antworten der Kontextfragen (`store::CONTEXT_QUESTIONS`).
    pub answers: BTreeMap<String, Vec<(i64, Value)>>,
}

impl SiteContext {
    /// Seitensprachen je URL (für die Sprachregel, AI-075 (5)).
    pub fn languages(&self) -> BTreeMap<i64, Option<String>> {
        self.inputs
            .iter()
            .map(|(id, p)| (*id, p.language.clone()))
            .collect()
    }

    /// „H1 darf Title gleichen“ ist aus (AI-074): aktueller und übernommener Title jeder Seite sind für ihre H1 gesperrt.
    pub fn forbid_h1_like_title(&mut self, titles: &[store::ElementRecord]) {
        for row in &self.rows {
            let accepted = titles
                .iter()
                .find(|r| r.url_id == row.url_id)
                .and_then(|r| r.accepted.as_ref())
                .map(|a| a.value.clone());
            let titles: Vec<String> = row.title.clone().into_iter().chain(accepted).collect();
            if !titles.is_empty() {
                self.index.forbid_titles(row.url_id, titles);
            }
        }
    }
}

/// Seitensprache (`html_lang`) und Text des Inhaltsbereichs einer Seite nach der Quellenreihenfolge aus 08 AI-032
/// (Nachtrag „Quelle der Eingabefelder“, berichtigt K4-26): (1) gespeicherte KI-Eingaben (`page_ai_inputs`), (2) aus dem
/// gespeicherten HTML abgeleitet; fehlt beides, gibt es keins von beiden (08 AI-070, Nachtrag K4-53 „Quelle“).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageSource {
    pub html_lang: Option<String>,
    /// Text des Inhaltsbereichs (ONPAGE-140), ungekürzt bzw. wie gespeichert.
    pub text: Option<String>,
}

/// Baut Seiten, Seitentext-Auszug (Text des Inhaltsbereichs, höchstens [`TEXT_EXCERPT_CHARS`] Zeichen), Seitensprache
/// (`html_lang`, sonst lokale Erkennung über Auszug bzw. Title, H1 und Meta Description mit Konfidenz ≥ 0,95; AI-070,
/// Nachtrag K4-53), Seitentyp und Suchintention (AI-050/051, sofern vorhanden) und Fokus-Begriffe.
pub fn context_with(data: store::SiteData, sources: &BTreeMap<i64, PageSource>) -> SiteContext {
    let by_question = |q: &str| -> BTreeMap<i64, String> {
        data.answers
            .get(q)
            .into_iter()
            .flatten()
            .filter_map(|(id, v)| answer_text(v).map(|t| (*id, t)))
            .collect()
    };
    let page_types = by_question("page-type");
    let intents = by_question("search-intent");
    let mut inputs = BTreeMap::new();
    for row in &data.pages {
        let source = sources.get(&row.url_id).cloned().unwrap_or_default();
        let text = source
            .text
            .as_deref()
            .map(excerpt)
            .filter(|t| !t.is_empty());
        let sample = [
            text.as_deref(),
            row.title.as_deref(),
            row.h1.as_deref(),
            row.meta_description.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let language = crate::prompt_text::page_language(source.html_lang.as_deref(), &sample);
        inputs.insert(
            row.url_id,
            PageInput {
                url_id: row.url_id,
                address: row.address.clone(),
                title: row.title.clone(),
                meta_description: row.meta_description.clone(),
                h1: row.h1.clone(),
                text,
                language,
                page_type: page_types.get(&row.url_id).cloned(),
                search_intent: intents.get(&row.url_id).cloned(),
                focus: data.focus.get(&row.url_id).cloned(),
            },
        );
    }
    SiteContext {
        index: SiteIndex::from_pages(&data.pages),
        rows: data.pages,
        inputs,
        answers: data.answers,
    }
}

/// Geltungsbereich (AI-070): Problemfilter (Standard), Segment, markierte URLs, alle indexierbaren.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Scope {
    #[default]
    Default,
    All,
    #[serde(rename_all = "camelCase")]
    Selected {
        url_ids: Vec<i64>,
    },
    #[serde(rename_all = "camelCase")]
    Segment {
        segment_id: i64,
    },
}

pub const TITLE_FILTERS: [&str; 7] = [
    "Missing",
    "Duplicate",
    "Over {title.max_chars} Characters",
    "Below {title.min_chars} Characters",
    "Over {title.max_px} Pixels",
    "Below {title.min_px} Pixels",
    "Same as H1",
];
pub const META_FILTERS: [&str; 6] = [
    "Missing",
    "Duplicate",
    "Over {meta_description.max_chars} Characters",
    "Below {meta_description.min_chars} Characters",
    "Over {meta_description.max_px} Pixels",
    "Below {meta_description.min_px} Pixels",
];

/// Problemfilter der H1 (AI-074: ONPAGE-121 bis 124).
pub const H1_FILTERS: [&str; 4] = [
    "Missing",
    "Duplicate",
    "Over {h1.max_chars} Characters",
    "Multiple",
];

/// Problemfilter eines Elements im Standard-Geltungsbereich; Bilder haben ihren eigenen ([`image_scope_ids`]).
pub fn problem_filters(element: Element) -> &'static [&'static str] {
    match element {
        Element::Title => &TITLE_FILTERS,
        Element::MetaDescription => &META_FILTERS,
        Element::H1 => &H1_FILTERS,
        Element::Alt => &[],
    }
}

/// URL-IDs des Geltungsbereichs, jede höchstens einmal, aufsteigend; immer innerhalb des Standard-Geltungsbereichs S
/// (interne HTML-200-URLs, indexierbar; 08 Konventionen). `problems` liefert die URLs aus S, die in einem Problemfilter
/// ([`problem_filters`]) stehen; `true_at` gilt für die KI-Filter (AI-070, Nachtrag 29.11.2026, K4-61).
pub fn scope_ids<E>(
    ctx: &SiteContext,
    element: Element,
    scope: &Scope,
    problems: impl FnOnce(&[i64]) -> Result<Vec<i64>, E>,
    segment: SegmentFn<'_, E>,
    true_at: f64,
) -> Result<Vec<i64>, E> {
    let s: Vec<i64> = ctx
        .rows
        .iter()
        .filter(|r| r.in_standard_scope)
        .map(|r| r.url_id)
        .collect();
    let set: BTreeSet<i64> = match scope {
        Scope::All => s.iter().copied().collect(),
        Scope::Selected { url_ids } => url_ids
            .iter()
            .copied()
            .filter(|id| s.contains(id))
            .collect(),
        Scope::Segment { segment_id } => segment(*segment_id)?
            .into_iter()
            .filter(|id| s.contains(id))
            .collect(),
        Scope::Default => {
            let mut set: BTreeSet<i64> = problems(&s)?.into_iter().collect();
            // `Title Not Matching Content (AI)` bzw. `Meta Description Not Matching Content (AI)` (AI-054/AI-055): Antworten
            // mit Status `Success`/`Success (cached)` (`store::answers`), nach AI-037 `false` (K4-61).
            for (id, v) in ctx
                .answers
                .get(element.mismatch_question())
                .into_iter()
                .flatten()
            {
                if answer_false(v, true_at) && s.contains(id) {
                    set.insert(*id);
                }
            }
            set
        }
    };
    Ok(set.into_iter().collect())
}

/// Bild-IDs des Geltungsbereichs (AI-070, AI-073): Standard = betroffene Bilder, „alle“ = alle Bilder nach AI-026.
pub fn image_scope_ids<E>(
    images: &Images,
    scope: &Scope,
    segment: SegmentFn<'_, E>,
) -> Result<Vec<i64>, E> {
    let within = |ids: Vec<i64>| -> Vec<i64> {
        let wanted: BTreeSet<i64> = ids.into_iter().collect();
        images
            .keys()
            .copied()
            .filter(|id| wanted.contains(id))
            .collect()
    };
    Ok(match scope {
        Scope::Default => images
            .iter()
            .filter(|(_, i)| i.affected)
            .map(|(id, _)| *id)
            .collect(),
        Scope::All => images.keys().copied().collect(),
        Scope::Selected { url_ids } => within(url_ids.clone()),
        Scope::Segment { segment_id } => within(segment(*segment_id)?),
    })
}

/// Kontext und Bilder eines Elements.
pub struct Site {
    pub context: SiteContext,
    /// Nur bei Alt-Texten.
    pub images: Images,
}

/// Liest [`Site`] aus einer geöffneten Crawl-Datei (CLI und MCP; die App liest über ihren Pool). `pages` sind die
/// Eingabefelder nach AI-032 (`os_engine::ai_input::load_pages`), `load_images` liest die Bildpaare.
pub fn read_site(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    element: Element,
    pages: &[PageAiFields],
    load_images: impl FnOnce() -> Result<Vec<ImageAiFields>, StoreError>,
) -> Result<Site, StoreError> {
    let sources = pages
        .iter()
        .map(|p| {
            let source = PageSource {
                html_lang: p.html_lang.clone(),
                text: p.page_text.clone(),
            };
            (p.url_id, source)
        })
        .collect();
    let mut context = context_with(store::site_data(file, false)?, &sources);
    if !cfg.ai.suggestions.h1_may_equal_title.get() {
        context.forbid_h1_like_title(&store::load_all(file.conn(), Element::Title.id())?);
    }
    let mut images = Images::new();
    if element == Element::Alt {
        let question = element.mismatch_question();
        let true_at = crate::decisions::results::true_at(cfg, question);
        let unfit = store::image_answers(file.conn(), question)?
            .into_iter()
            .filter(|(_, _, p)| *p < true_at)
            .map(|(id, alt, _)| (id, alt))
            .collect();
        images = alt_images(
            &load_images()?,
            &unfit,
            cfg.image.alt_max_chars,
            cfg.ai.images.include_external,
        );
        let addresses = images
            .values()
            .map(|i| (i.image.url_id, i.image.url.clone()));
        context.index.add_addresses(addresses);
    }
    Ok(Site { context, images })
}

impl Site {
    /// Einträge des Geltungsbereichs, siehe [`scope_ids`] und [`image_scope_ids`].
    pub fn ids<E>(
        &self,
        cfg: &CrawlConfig,
        element: Element,
        scope: &Scope,
        problems: impl FnOnce(&[i64]) -> Result<Vec<i64>, E>,
        segment: SegmentFn<'_, E>,
    ) -> Result<Vec<i64>, E> {
        if element == Element::Alt {
            return image_scope_ids(&self.images, scope, segment);
        }
        let true_at = crate::decisions::results::true_at(cfg, element.mismatch_question());
        scope_ids(&self.context, element, scope, problems, segment, true_at)
    }

    pub fn input(&self, element: Element, id: i64) -> Option<PageInput> {
        match element {
            Element::Alt => self.images.get(&id).map(AltImage::input),
            _ => self.context.inputs.get(&id).cloned(),
        }
    }
}

/// Optionen der Vorschläge aus dem Profil (08 AI-070, Nachtrag K4-35: `ai.suggestions.candidates`, `repair_rounds`,
/// `rules`); keine Überschreibung je Lauf. Regel (2) ist im Prüfer nicht abschaltbar und hat dort keinen Schalter.
pub fn options_from(cfg: &CrawlConfig) -> SuggestOptions {
    let s = &cfg.ai.suggestions;
    SuggestOptions {
        candidates: s.candidates,
        repair_rounds: s.repair_rounds,
        rules: RuleSet {
            length: s.rules.length.get(),
            duplicates: s.rules.duplicates.get(),
            format: s.rules.format.get(),
            language: s.rules.language.get(),
            style: s.rules.style.get(),
        },
        ..SuggestOptions::default()
    }
}

/// Feldmenge eines Elements für die Einwilligung (AI-018, Nachtrag 22.12.2026): Seitentext höchstens
/// [`TEXT_EXCERPT_CHARS`] Zeichen; Alt-Texte mit Bild, fremde Bilder als eigenes Feld.
pub fn flow_fields(element: Element, cfg: &CrawlConfig) -> crate::run::dataflow::TaskFields {
    let mut fields = element.fields();
    if element == Element::Alt && cfg.ai.images.include_external {
        fields.insert(crate::policy::InputField::ExternalImage);
    }
    crate::run::dataflow::TaskFields {
        task: element.task(),
        fields,
        max_chars: (element != Element::Alt).then_some(TEXT_EXCERPT_CHARS as u32),
    }
}
