//! Commands der Optimierungsvorschläge (M4-V01; 08 AI-070 … AI-076), alle hinter dem Schalter „KI (Vorschau)“.
//!
//! * `ai.suggestRun` (Katalog M4-F02, lang laufend): ohne `confirmed` Geltungsbereich und Kostenvoranschlag je Element,
//!   die Einträge warten danach mit `Pending (confirmation)` auf die Bestätigung (nichts wird gesendet). Mit
//!   `confirmed: true` (Oberfläche: Einwilligung → Kostenvoranschlag → Start, wie `startAiRun`) läuft der Vorschlagslauf
//!   über den Laufrahmen `os_ai::run` (M4-D05; Anbindung M4-N01): Besitz `RunOwner` mit `finish` in jedem Ende-Pfad,
//!   `RunControl` im Register der Crawl-Datei (Stoppen, Schließen der Datei, Beenden der App), gemeinsamer Ledger,
//!   Laufzeile `ai_runs` mit `confirmed_at`, eigene Adapter-Instanzen, Einwilligung aus dem App-Speicher. Ein
//!   unterbrochener Crawl wird mit „Crawl ist unterbrochen – zuerst fortsetzen oder stoppen“ abgelehnt. Nachlauf an den
//!   Ende-Pfaden nach 08 AI-071 (Nachträge K4-32/K4-33): regulär und nach Stoppen, nicht nach Pause oder Abbruch.
//! * `ai.suggestPlan`: wie `ai.suggestRun`, ohne etwas zu speichern (Zahlen für den Dialog).
//! * `ai.suggestDetail`: Prüfansicht einer URL (Kandidaten, Prüfwerte, Status, Review).
//! * `ai.suggestReview`: Übernehmen, Bearbeiten, Ablehnen, Zurücksetzen, Massenaktion „Kandidat 1 übernehmen“ (AI-076).
//! * `ai.suggestCheck`: Live-Prüfung eines bearbeiteten Texts inkl. Pixelbreite (AI-076, UI-038 im Kern).
//! * `ai.suggestRecheck`: Neuprüfung aller Kandidaten mit den aktuellen Grenzwerten ohne Request (AI-075).
//! * `ai.suggestFocusImport`: Fokus-Begriffe aus einer CSV `Address,Keyword` (AI-070).
//! * `ai.suggestImage`: „Bild anzeigen“ im Prüfbereich ([`images`], AI-026).
//! * `ai.suggestImplementation`: Umsetzungskontrolle gegen einen früheren Crawl ([`recrawl`], AI-078).
//!
//! H1 (AI-074) läuft wie Title; Einträge für Alt-Texte (AI-073) sind Bilder und kommen aus [`images`].
//!
//! Pixelbreiten berechnet ausschließlich `os_parse::pixel::width_px` (UI-038); das Frontend misst nie selbst.
mod images;
mod recrawl;

use std::collections::{BTreeMap, BTreeSet};

use futures_util::future::BoxFuture;
use os_ai::catalog::{
    choose_reasoning, AnswerTokens, ModelRef, PriceKey, PriceTable, ProviderLimitsFile,
    TaskDefaults, TaskPlan,
};
use os_ai::cost::{Calibration, NoCache, PriceBasis, Rates, RequestTaskEstimate};
use os_ai::provider::{CapabilitySource, Model};
use os_ai::tasks::suggest::{
    self as sg, estimate::SuggestEstimate, Checker, Element, ElementLimits, NoStyleRules,
    PageInput, RuleSet, SiteIndex, SuggestOptions,
};
use os_analyze::views::FilterMembers;
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use os_store::ai::suggestions as store;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_preview;
use super::ai_run::job_error;
use super::catalog::session;
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Registry};
use crate::runtime::error::{internal, parse_args, store_error};
use crate::{App, CallCtx};

/// Höchstlänge des Seitentext-Auszugs im Kontext (Zeichen, Kürzung an Zeichengrenzen wie INTEG-172).
pub const TEXT_EXCERPT_CHARS: usize = 2_000;

/// Pixelbreite nach UI-038 (einzige Berechnung, `os-parse`).
pub fn ui038(text: &str, size_px: f64) -> u32 {
    os_parse::pixel::width_px(text, size_px, false)
}

fn preview_required(app: &App) -> Result<(), CmdError> {
    if ai_preview::switch(app).is_on() {
        Ok(())
    } else {
        Err(CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"))
    }
}

fn element_of(id: &str) -> Result<Element, CmdError> {
    Element::from_id(id).ok_or_else(|| {
        CmdError::invalid_input("err-suggest-element", "element")
            .with_arg("element", id.to_string())
    })
}

/// `<html lang="…">` aus dem gespeicherten HTML.
pub fn html_lang(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<html")?;
    let end = start + lower[start..].find('>')?;
    let tag = &html[start..end];
    let tag_lower = &lower[start..end];
    let at = tag_lower.find("lang=")? + 5;
    let rest = &tag[at..];
    let value: String = match rest.chars().next()? {
        q @ ('"' | '\'') => rest[1..].chars().take_while(|c| *c != q).collect(),
        _ => rest
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != '>')
            .collect(),
    };
    let value = value.trim().to_string();
    (!value.is_empty()).then_some(value)
}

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

/// Standardwert von `true_at` einer `predicate`-Frage (08 AI-037; AI-030, Nachtrag K4-45: fehlt `thresholds`).
pub const DEFAULT_TRUE_AT: f64 = 0.5;

/// `true_at` der Frage `question_id` für den Standard-Geltungsbereich (08 AI-070, Nachtrag 29.11.2026, K4-61) aus der
/// gemeinsamen Lesefunktion der Ergebnisse (`os_ai::decisions::results::true_at`, M4-D02a, K4-72): Profileintrag
/// `ai.thresholds.<id>` (auch für Systemfragen) vor `thresholds` der **aktiven** Definition vor [`DEFAULT_TRUE_AT`].
/// Nicht aus der Kopie in `ai_questions`: Schwellwertänderungen erhöhen die Version nicht (AI-031).
pub fn mismatch_true_at(cfg: &CrawlConfig, question_id: &str) -> f64 {
    os_ai::decisions::results::true_at(cfg, question_id)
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
    fn forbid_h1_like_title(&mut self, titles: &[store::ElementRecord]) {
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

/// [`PageSource`] aus gespeichertem HTML (`charset` = Zeichensatz der Spalte `encoding`): `<html lang>` (wie ONPAGE-153)
/// und der Text des Inhaltsbereichs mit dem Inhaltsbereich der Konfiguration (wie `os_engine::ai_input::from_page`).
pub fn derived_source(bytes: &[u8], charset: Option<&str>, cfg: &CrawlConfig) -> PageSource {
    let content_type = charset.map(|c| format!("text/html; charset={c}"));
    let html = os_parse::charset::decode(bytes, content_type.as_deref(), &[]).0;
    let doc = os_parse::dom::Document::parse(&html);
    let pcfg = os_parse::ParseConfig::from_crawl_config(cfg);
    let text = os_parse::content::area_text(&doc, &pcfg.content_area);
    PageSource {
        html_lang: os_parse::spelling::lang::declared_html(&doc)
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty()),
        text: (!text.trim().is_empty()).then_some(text),
    }
}

/// Gespeichertes HTML einer URL (im Pool: `os_store::queries::stored_html`).
pub type StoredHtmlFn<'a> =
    &'a dyn Fn(i64) -> Result<Option<os_store::queries::StoredHtml>, os_store::StoreError>;

/// Seiten, Eingaben und Index einer Crawl-Datei nach AI-032/AI-070: je Seite gespeicherte KI-Eingaben (`stored`, aus
/// `os_store::ai::inputs::read_all`) zuerst, sonst aus dem gespeicherten HTML abgeleitet ([`derived_source`]), sonst
/// weder Sprache noch Auszug. Im Pool über `read_context!`.
pub fn site_context(
    data: store::SiteData,
    stored: &BTreeMap<i64, os_store::ai::inputs::StoredInputs>,
    stored_html: StoredHtmlFn<'_>,
    cfg: &CrawlConfig,
) -> Result<SiteContext, os_store::StoreError> {
    let mut sources = BTreeMap::new();
    for row in &data.pages {
        let source = match stored.get(&row.url_id) {
            Some(s) => PageSource {
                html_lang: s
                    .html_lang
                    .as_deref()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string),
                text: s.page_text.clone().filter(|t| !t.trim().is_empty()),
            },
            None => match stored_html(row.url_id)? {
                Some(html) => derived_source(&html.bytes, html.charset.as_deref(), cfg),
                None => PageSource::default(),
            },
        };
        sources.insert(row.url_id, source);
    }
    Ok(context_with(data, &sources))
}

/// [`site_context`] über einer Crawl-Datei des Pools (`$file`), Konfiguration `$cfg`.
macro_rules! read_context {
    ($file:expr, $cfg:expr) => {{
        let file = $file;
        let mut ctx = site_context(
            store::site_data(file, false)?,
            &os_store::ai::inputs::read_all(file.conn())?,
            &|id| os_store::queries::stored_html(file, os_model::UrlId(id)),
            $cfg,
        )?;
        if !$cfg.ai.suggestions.h1_may_equal_title.get() {
            ctx.forbid_h1_like_title(&store::load_all(file.conn(), Element::Title.id())?);
        }
        ctx
    }};
}

/// Baut die Eingaben aus gelesenen Daten (`store::site_data`); Seitensprache und Seitentext-Auszug aus dem gespeicherten
/// HTML in `data.html` (Inhaltsbereich der Standardkonfiguration). Die Commands lesen über [`site_context`].
pub fn context_from(data: store::SiteData) -> SiteContext {
    let cfg = CrawlConfig::default();
    let sources: BTreeMap<i64, PageSource> = data
        .html
        .iter()
        .map(|(id, h)| (*id, derived_source(&h.bytes, h.charset.as_deref(), &cfg)))
        .collect();
    context_with(data, &sources)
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
        let language = os_ai::prompt_text::page_language(source.html_lang.as_deref(), &sample);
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

/// Mitgliedschaften der Filter eines Tabs unter den URL-IDs (im Pool: `os_analyze::views::filter_members_in`).
pub type MembersFn<'a> =
    &'a dyn Fn(os_analyze::defs::TabDef, &[i64]) -> Result<Vec<FilterMembers>, CmdError>;
/// URLs eines Segments (im Pool: `store::segment_url_ids`).
pub type SegmentFn<'a> = &'a dyn Fn(i64) -> Result<Vec<i64>, CmdError>;

/// URL-IDs des Geltungsbereichs, jede höchstens einmal, aufsteigend; immer innerhalb des Standard-Geltungsbereichs S
/// (interne HTML-200-URLs, indexierbar; 08 Konventionen). KI-Filter mit [`DEFAULT_TRUE_AT`]; die Commands rechnen über
/// [`scope_ids_at`] mit dem Schwellwert der aktiven Frage ([`mismatch_true_at`]).
pub fn scope_ids(
    ctx: &SiteContext,
    element: Element,
    scope: &Scope,
    members: MembersFn<'_>,
    segment: SegmentFn<'_>,
) -> Result<Vec<i64>, CmdError> {
    scope_ids_at(ctx, element, scope, members, segment, DEFAULT_TRUE_AT)
}

/// Wie [`scope_ids`]; `true_at` gilt für `Title Not Matching Content (AI)` bzw. `Meta Description Not Matching Content
/// (AI)` im Standard-Geltungsbereich (08 AI-070, Nachtrag 29.11.2026, K4-61).
pub fn scope_ids_at(
    ctx: &SiteContext,
    element: Element,
    scope: &Scope,
    members: MembersFn<'_>,
    segment: SegmentFn<'_>,
    true_at: f64,
) -> Result<Vec<i64>, CmdError> {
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
            let (tab, wanted): (_, &[&str]) = match element {
                Element::Title => (os_analyze::tabs::page_titles::tab(), &TITLE_FILTERS),
                Element::MetaDescription => {
                    (os_analyze::tabs::meta_description::tab(), &META_FILTERS)
                }
                Element::H1 => (os_analyze::tabs::h1::tab(), &H1_FILTERS),
                // Bilder haben ihren eigenen Geltungsbereich ([`images::scope_ids`]).
                Element::Alt => return Ok(Vec::new()),
            };
            let mut set: BTreeSet<i64> = members(tab, &s)?
                .into_iter()
                .filter(|m| wanted.contains(&m.filter.as_str()))
                .flat_map(|m| m.ids)
                .collect();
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

/// Prüfer mit den aktuellen Grenzwerten der Konfiguration (Preferences) und der Funktion aus UI-038.
pub fn checker<'a>(element: Element, cfg: &CrawlConfig, index: &'a SiteIndex) -> Checker<'a> {
    Checker {
        element,
        limits: ElementLimits::from_config(element, cfg),
        rules: options_from(cfg).rules,
        meter: &ui038,
        index,
        style: &NoStyleRules,
    }
}

/// Modell und Preise einer Aufgabe ohne Live-Modellliste (Standardmodell bzw. Wahl im Profil aus dem Katalog,
/// AI-010/AI-011): Grundlage des Voranschlags.
pub fn catalog_plan(element: Element, cfg: &CrawlConfig) -> Option<(TaskPlan, Rates, u64)> {
    let task = element.task();
    let defaults = TaskDefaults::bundled().ok()?;
    let table = PriceTable::bundled().ok()?;
    let model_ref = match cfg
        .ai
        .tasks
        .get(task.as_str())
        .and_then(|t| t.model.as_ref())
    {
        Some(choice) => ModelRef::try_from(choice).ok()?,
        None => defaults.get(task).model.clone()?,
    };
    let key = PriceKey::new(&model_ref.provider, &model_ref.model, model_ref.endpoint);
    let entry = table.get(&key)?;
    let levels = entry.reasoning_levels();
    let model = Model {
        provider: model_ref.provider.clone(),
        id: model_ref.model.clone(),
        endpoint: model_ref.endpoint.as_str().to_string(),
        capabilities: entry.capabilities.map(Into::into).unwrap_or_default(),
        capability_source: CapabilitySource::ModelCatalog,
        reasoning_levels: levels.clone(),
    };
    let user_max_tokens = cfg.ai.tasks.get(task.as_str()).and_then(|t| t.max_tokens);
    let plan = TaskPlan {
        task,
        model_ref: model_ref.clone(),
        model,
        candidate_index: 0,
        reasoning: choose_reasoning(defaults.reasoning(task), &levels),
        answer_tokens: defaults
            .answer_tokens(task)
            .or(Some(AnswerTokens::Fixed(512))),
        model_output_limit: table.max_output_tokens(&key),
        user_max_tokens,
    };
    let rates = entry.rates(None).ok()?;
    let overhead = ProviderLimitsFile::bundled()
        .map(|l| l.schema_overhead(&model_ref.provider, model_ref.endpoint, &model_ref.model))
        .unwrap_or(0);
    Some((plan, rates, overhead))
}

/// Modell, Preis (`None` = unbekannt) und Schema-Zuschlag einer Aufgabe im Voranschlag.
type ElementPlan = (TaskPlan, Option<Rates>, u64);

const OLLAMA: &str = os_ai::adapters::ollama::PROVIDER_ID;

/// Ist ein Ollama-Server eingerichtet? Einen Schlüssel braucht er nicht (AI-006).
fn has_local_server(app: &App) -> bool {
    let settings = app.settings_snapshot().ai_app;
    let endpoint = settings.provider_endpoints.get(OLLAMA);
    endpoint
        .and_then(|e| e.base_url.as_deref())
        .is_some_and(|url| !url.trim().is_empty())
}

/// Zuordnungen, die über OpenRouter oder Ollama laufen: Deren Modelle stehen nicht im Katalog. Preise von OpenRouter kennt
/// nur die geladene Modellliste (AI-005), Ollama kostet nichts (AI-006).
fn uncatalogued_plans(env: &os_ai::run::RunEnv) -> BTreeMap<Element, ElementPlan> {
    let limits = ProviderLimitsFile::bundled().ok();
    let plan_of = |element: Element| {
        let task = element.task();
        let settings = env.task_settings.get(&task).cloned().unwrap_or_default();
        let plan = os_ai::decisions::routing::plan_with_policy(
            task,
            &settings,
            &env.defaults,
            &env.provider_states,
            env.policy,
        )
        .ok()
        .filter(|p| matches!(p.model.provider.as_str(), "openrouter" | OLLAMA))?;
        let provider = plan.model.provider.as_str();
        let (id, endpoint) = (&plan.model_ref.model, plan.model_ref.endpoint);
        let rates = env.prices.rates(provider, id, endpoint.as_str())?;
        let overhead = limits
            .as_ref()
            .map_or(0, |l| l.schema_overhead(provider, endpoint, id));
        Some((element, (plan, Some(rates), overhead)))
    };
    Element::EVERY.into_iter().filter_map(plan_of).collect()
}

/// [`uncatalogued_plans`] für den Voranschlag eines Fensters; sendet nichts.
fn known_plans(app: &App, cfg: &CrawlConfig) -> BTreeMap<Element, ElementPlan> {
    let live = super::ai_settings::live_models(app);
    if !live.all().contains_key("openrouter") && !has_local_server(app) {
        return BTreeMap::new();
    }
    let needs = |env: &os_ai::run::RunEnv| {
        let tasks = Element::EVERY.into_iter().map(Element::task);
        tasks
            .map(|t| os_ai::run::lists::task_need(env, t))
            .collect()
    };
    super::ai_models::estimate_env(app, cfg, needs)
        .map(|env| uncatalogued_plans(&env))
        .unwrap_or_default()
}

/// Wie [`catalog_plan`], dazu Modelle eigener Endpunkte (INTEG-161) mit ihrer Preiswahl und `known` ([`uncatalogued_plans`]).
fn element_plan(
    element: Element,
    cfg: &CrawlConfig,
    settings: &os_model::config::AiAppSettings,
    known: &BTreeMap<Element, ElementPlan>,
) -> Option<ElementPlan> {
    if let Some(plan) = known.get(&element) {
        return Some(plan.clone());
    }
    let task = element.task();
    let chosen = cfg
        .ai
        .tasks
        .get(task.as_str())
        .and_then(|t| t.model.as_ref())
        .filter(|m| os_ai::custom::is_custom(&m.provider));
    let Some(chosen) = chosen else {
        return catalog_plan(element, cfg).map(|(plan, rates, o)| (plan, Some(rates), o));
    };
    let model_ref = ModelRef::try_from(chosen).ok()?;
    let task_settings = os_ai::catalog::TaskSettings {
        model: Some(model_ref.clone()),
        max_tokens: cfg.ai.tasks.get(task.as_str()).and_then(|t| t.max_tokens),
        ..Default::default()
    };
    let states = os_ai::custom::provider_states(settings, |_| true)
        .into_iter()
        .collect();
    let defaults = TaskDefaults::bundled().ok()?;
    let plan = os_ai::catalog::plan_task(task, &task_settings, &defaults, &states).ok()?;
    let rates = os_ai::custom::rates(settings, &model_ref.provider, &model_ref.model);
    let overhead = ProviderLimitsFile::bundled()
        .map(|l| l.schema_overhead(&model_ref.provider, model_ref.endpoint, &model_ref.model))
        .unwrap_or(0);
    Some((plan, rates, overhead))
}

fn has_key(app: &App, provider: &str) -> bool {
    if provider == OLLAMA {
        return has_local_server(app);
    }
    if let Some(e) = os_ai::custom::find(&app.settings_snapshot().ai_app, provider) {
        return super::ai_accounts::key_store(app)
            .resolve_custom(e)
            .is_ready();
    }
    os_ai::keys::AiKeyProvider::from_id(provider)
        // M4-U03-N2 (freigegeben 01.12.2026): eine Schlüsselverwaltung je App (Sitzungsschlüssel, AI-009).
        .is_some_and(|p| super::ai_accounts::key_store(app).has_key(p))
}

/// M4-V01c (K4-105, Befund: der Voranschlag plante immer mit dem Standard-Geltungsbereich): Elemente und Geltungsbereich
/// der letzten Planung (`ai.suggestPlan`) je Fenster. `startSuggestRun` plant unmittelbar vor dem Voranschlag mit den
/// Argumenten des Laufs; der Schätzer für `ai.costEstimate` (der nur `AiRunArgs` erhält) rechnet damit, sodass Voranschlag
/// und Lauf dieselben Einträge zählen (AI-012). Ohne vorherige Planung gilt der Standard-Geltungsbereich.
#[derive(Default)]
struct LastPlan(std::sync::Mutex<std::collections::HashMap<String, WindowPlan>>);

/// Letzte Planung eines Fensters.
#[derive(Clone, Default)]
struct WindowPlan {
    args: PlanArgs,
    /// Bilder, Hosts und davon externe Bilder, die der geplante Lauf neu laden würde (AI-018, Nachtrag 22.12.2026).
    images: Option<(u64, u64, u64)>,
}

impl LastPlan {
    fn get(&self, window: &crate::WindowId) -> Option<WindowPlan> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&window.0)
            .cloned()
    }
    fn set(&self, window: &crate::WindowId, plan: WindowPlan) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(window.0.clone(), plan);
    }
}

/// Bilder, Hosts und davon externe Bilder des in diesem Fenster geplanten Vorschlagslaufs.
pub(super) fn planned_images(app: &App, window: &crate::WindowId) -> Option<(u64, u64, u64)> {
    app.ext::<LastPlan>().get(window)?.images
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PlanArgs {
    /// Elementkennungen (`title`, `meta_description`, `h1`, `alt`); leer = die im Profil aktiven, sonst Title und Meta
    /// Description.
    elements: Vec<String>,
    /// Aufgaben wie in `AiRunArgs.tasks` (`suggest-title`, `suggest-meta`, `suggest-h1`, `suggest-alt`).
    tasks: Vec<String>,
    scope: Scope,
    sample: Option<u32>,
}

fn elements_of(args: &PlanArgs, cfg: &CrawlConfig) -> Result<Vec<Element>, CmdError> {
    let mut out = Vec::new();
    for id in &args.elements {
        out.push(element_of(id)?);
    }
    for task in &args.tasks {
        match Element::EVERY
            .into_iter()
            .find(|e| e.task().as_str() == task)
        {
            Some(e) => out.push(e),
            None if task.starts_with("suggest-") => {
                return Err(CmdError::invalid_input("err-suggest-element", "tasks")
                    .with_arg("element", task.clone()))
            }
            None => {}
        }
    }
    if out.is_empty() {
        out.extend(profile_elements(cfg));
    }
    if out.is_empty() {
        out = Element::ALL.to_vec();
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Im Profil eingeschaltete Elemente (`ai.suggestions.title`, `meta`, `h1`, `alt`).
fn profile_elements(cfg: &CrawlConfig) -> impl Iterator<Item = Element> {
    let s = &cfg.ai.suggestions;
    let on = [s.title, s.meta, s.h1, s.alt];
    Element::EVERY
        .into_iter()
        .zip(on)
        .filter_map(|(e, on)| on.then_some(e))
}

/// Geltungsbereiche je Element.
type Scopes = Vec<(Element, Vec<i64>)>;

/// URLs je Element, die ein Lauf auslässt (übernommene Werte, AI-071 Nachtrag K4-33).
type Skipped = BTreeMap<Element, BTreeSet<i64>>;

/// Übernommene URLs je Element aus der Crawl-Datei (lesend).
fn skipped_in(conn: &os_store::ai::cache::Connection) -> Result<Skipped, os_store::StoreError> {
    let mut out = BTreeMap::new();
    for element in Element::EVERY {
        let records = store::load_all(conn, element.id())?;
        out.insert(element, sg::estimate::taken_over_ids(&records));
    }
    Ok(out)
}

/// Ergebnis der Planung ([`plan`]).
struct Planned {
    json: Value,
    scopes: Scopes,
    /// Zeilen für `ai.costEstimate` (AI-012).
    entries: Vec<super::ai_cost::EstimateEntry>,
    /// Bilder, die der Lauf neu laden würde.
    reload: Option<os_ai::decisions::exec::ImageReload>,
    /// Davon Bilder fremder Hosts.
    external: u64,
}

/// Geltungsbereich und Voranschlag je Element; dazu die Zeilen für `ai.costEstimate` (AI-012).
#[allow(clippy::too_many_arguments)]
fn plan(
    ctx: &SiteContext,
    images: &images::Images,
    cfg: &CrawlConfig,
    args: &PlanArgs,
    key_for: &dyn Fn(&str) -> bool,
    settings: &os_model::config::AiAppSettings,
    known: &BTreeMap<Element, ElementPlan>,
    members: MembersFn<'_>,
    segment: SegmentFn<'_>,
    skipped: &Skipped,
) -> Result<Planned, CmdError> {
    let options = options_from(cfg).validated().map_err(|e| {
        CmdError::invalid_input("err-suggest-options", "ai.suggestions").with_detail(e.0)
    })?;
    let redactor = os_ai::policy::Redactor::new(os_ai::policy::RedactionSettings::default());
    let mut elements = Vec::new();
    let mut scopes = Vec::new();
    let mut entries = Vec::new();
    let mut total = 0u64;
    let mut reload = None;
    let mut external = 0u64;
    for element in elements_of(args, cfg)? {
        let mut ids = if element == Element::Alt {
            images::scope_ids(images, &args.scope, segment)?
        } else {
            let true_at = mismatch_true_at(cfg, element.mismatch_question());
            scope_ids_at(ctx, element, &args.scope, members, segment, true_at)?
        };
        // AI-071, Nachtrag K4-33 (ergänzt 28.11.2026): übernommene URLs sind kein Eintrag des Laufs, auch nicht im
        // Voranschlag.
        if let Some(skip) = skipped.get(&element) {
            ids.retain(|id| !skip.contains(id));
        }
        if let Some(n) = args.sample {
            ids.truncate(n as usize);
        }
        let pages: Vec<PageInput> = ids
            .iter()
            .filter_map(|id| ctx.inputs.get(id).cloned())
            .collect();
        // AI-012, Nachtrag 22.12.2026: ohne die aus dem Crawl bekannten Ausschlüsse (SVG, über 20 MiB); im Lauf erhalten
        // sie ihren Status.
        let sendable: Vec<&sg::alt::AltImage> = if element == Element::Alt {
            ids.iter()
                .filter_map(|id| images.get(id))
                .filter(|i| i.excluded().is_none())
                .collect()
        } else {
            Vec::new()
        };
        let estimate =
            element_plan(element, cfg, settings, known).map(|(plan, rates, overhead)| {
                let input = SuggestEstimate {
                    element,
                    pages: &pages,
                    limits: ElementLimits::from_config(element, cfg),
                    options,
                    plan: &plan,
                    basis: rates.as_ref().map(PriceBasis::Rates),
                    api_key_present: key_for(&plan.model.provider),
                    schema_overhead_tokens: overhead,
                    calibration: Calibration::UNCALIBRATED,
                    output_calibration: Calibration::UNCALIBRATED,
                    redactor: &redactor,
                    style: &NoStyleRules,
                };
                let e = if element == Element::Alt {
                    let tokens = images::catalog_image_tokens(&plan);
                    reload = Some(sg::alt::reload(sendable.iter().copied(), tokens.as_ref()));
                    sg::estimate::estimate_images(&input, &sendable, tokens.as_ref(), &NoCache)
                } else {
                    sg::estimate::estimate(&input, &NoCache)
                };
                total = total.saturating_add(e.estimate.expected.map_or(0, |m| m.0));
                entries.push((e.estimate.clone(), e.reasoning, Some(e.requests)));
                json!({
                    "task": e.estimate.task,
                    "model": e.estimate.model,
                    "provider": plan.model.provider,
                    "reasoning": e.reasoning.map(|r| r.as_str()),
                    "items": e.estimate.items,
                    "requests": e.requests,
                    "cached": e.estimate.cached,
                    "estInputTokens": e.estimate.est_input_tokens,
                    "estOutputTokens": e.estimate.est_output_tokens,
                    "lowMicroUsd": e.estimate.low.map(|m| m.0),
                    "expectedMicroUsd": e.estimate.expected.map(|m| m.0),
                    "highMicroUsd": e.estimate.high.map(|m| m.0),
                    "executable": e.estimate.executable.reason(),
                    "calibrated": e.estimate.calibrated,
                })
            });
        external += sendable.iter().filter(|i| !i.image.internal).count() as u64;
        let counted: Vec<i64> = if element == Element::Alt {
            sendable.iter().map(|i| i.image.url_id).collect()
        } else {
            ids.clone()
        };
        if estimate.is_none() {
            // Eigener Endpunkt, der hier nicht eingerichtet ist (INTEG-161 (15)).
            let task = element.task().as_str();
            let model = cfg.ai.tasks.get(task).and_then(|t| t.model.as_ref());
            if let Some(m) = model.filter(|m| {
                os_ai::custom::is_custom(&m.provider)
                    && os_ai::custom::find(settings, &m.provider).is_none()
            }) {
                let row = RequestTaskEstimate::missing_key(
                    task.to_string(),
                    m.model.clone(),
                    counted.len() as u64,
                );
                entries.push((row.estimate, row.reasoning, Some(row.requests)));
            }
        }
        elements.push(json!({
            "element": element.id(),
            "task": element.task().as_str(),
            "entries": counted.len(),
            "excluded": ids.len() - counted.len(),
            "urlIds": counted,
            "estimate": estimate,
        }));
        scopes.push((element, ids));
    }
    // Ohne Preis immer mit Bestätigung (AI-013, Nachtrag 22.12.2026).
    let confirmation = entries.iter().any(|(t, _, _)| t.runs_unpriced())
        || os_ai::cost::confirmation_required(
            MicroUsd(total),
            settings.confirmation_threshold,
            None,
        );
    Ok(Planned {
        json: json!({
            "elements": elements,
            "expectedMicroUsd": total,
            "confirmationRequired": confirmation,
            "candidates": options.candidates,
            "repairRounds": options.repair_rounds,
        }),
        scopes,
        entries,
        reload,
        external,
    })
}

fn plan_cmd<'a>(app: &'a App, ctx: CallCtx, args: Value, run: bool) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        ensure_registered(app);
        let s = session(app, &ctx)?;
        settled(app, &s.key).await;
        let args: PlanArgs = if args.is_null() {
            PlanArgs::default()
        } else {
            parse_args(args)?
        };
        let mark = if run { Mark::Always } else { Mark::Never };
        plan_session(app, &ctx, s, args, mark)
            .await
            .map(|(plan, _)| plan)
    })
}

/// Setzt eine Planung die Einträge auf `Pending (confirmation)`?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Never,
    Always,
    /// Nur wenn die Kosten eine Bestätigung verlangen (AI-012); lässt [`LastPlan`] unverändert.
    IfRequired,
}

/// Voranschlag eines Vorschlagslaufs und ob seine Einträge jetzt auf die Bestätigung warten.
fn plan_session<'a>(
    app: &'a App,
    ctx: &'a CallCtx,
    s: crate::runtime::sessions::SessionInfo,
    args: PlanArgs,
    mark: Mark,
) -> BoxFuture<'a, Result<(Value, bool), CmdError>> {
    Box::pin(async move {
        // M4-V01c: Bereich und Elemente für den folgenden Voranschlag (siehe `LastPlan`).
        let last = app.ext::<LastPlan>();
        let mut window_plan = WindowPlan {
            args: args.clone(),
            images: None,
        };
        let keep = mark != Mark::IfRequired;
        if keep {
            last.set(&ctx.window, window_plan.clone());
        }
        let images = images::read_for(app, &s, &args).await?;
        let cfg = s.config.clone();
        let app2 = app.clone();
        let ai_app = app.settings_snapshot().ai_app;
        let known = known_plans(app, &cfg);
        let planned = app
            .read_pool()
            .run_snapshot(s.key.clone(), move |file, _| {
                let ctx = read_context!(file, &cfg);
                let skipped = skipped_in(file.conn())?;
                Ok(plan(
                    &ctx,
                    &images,
                    &cfg,
                    &args,
                    &|p| has_key(&app2, p),
                    &ai_app,
                    &known,
                    &|tab, ids| {
                        os_analyze::views::filter_members_in(&[tab], file, &cfg, ids)
                            .map_err(super::catalog::view_error)
                    },
                    &|segment| {
                        store::segment_url_ids(file.conn(), segment).map_err(|e| store_error(&e))
                    },
                    &skipped,
                ))
            })
            .await??;
        let Planned {
            json: plan,
            scopes,
            reload,
            external,
            ..
        } = planned;
        window_plan.images = reload.map(|r| (r.images, r.hosts, external));
        if keep {
            last.set(&ctx.window, window_plan);
        }
        let wait = match mark {
            Mark::Never => false,
            Mark::Always => true,
            Mark::IfRequired => plan["confirmationRequired"] == json!(true),
        };
        if wait {
            if !s.writable {
                return Err(CmdError::new(ErrorCode::Permission, "err-db-read-only"));
            }
            // AI-020: Die Einträge warten auf die Kostenbestätigung (Dialog M4-U01; Ausführung M4-N01).
            app.write_queue()
                .submit(s.key.clone(), move |conn| {
                    for (element, ids) in &scopes {
                        store::mark_pending(conn, element.id(), ids, None)?;
                        let status = os_model::ai::AiStatus::PendingConfirmation.to_string();
                        let mut records = Vec::new();
                        for id in ids {
                            if let Some(mut r) = store::load(conn, *id, element.id())? {
                                r.status = status.clone();
                                records.push(r);
                            }
                        }
                        store::save_all(conn, &records)?;
                    }
                    Ok(())
                })
                .await?;
            let mut plan = plan;
            plan["state"] = json!("pendingConfirmation");
            return Ok((plan, true));
        }
        Ok((plan, false))
    })
}

/// Bezeichnung der Operation eines Vorschlagslaufs (`ai.suggestRun`).
pub const OP_LABEL: &str = "op-ai-suggest";

/// Argumente von `ai.suggestRun`: wie `ai.suggestPlan` (`AiRunArgs`-verträglich: `tasks`, `sample`) plus die erteilte
/// Kostenbestätigung (AI-012; `confirmed_at` der Laufzeile).
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RunArgs {
    #[serde(flatten)]
    plan: PlanArgs,
    confirmed: bool,
}

/// `ai.suggestRun` (Katalog M4-F02, lang laufend): ohne `confirmed` nur Voranschlag und `Pending (confirmation)`, mit
/// `confirmed` der Lauf über den Laufrahmen (siehe Moduldokumentation).
pub fn suggest_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        ensure_registered(app);
        let parsed: RunArgs = if args.is_null() {
            RunArgs::default()
        } else {
            parse_args(args.clone())?
        };
        if parsed.confirmed {
            let window = ctx.window.0.clone();
            let started = start_run(app, ctx, parsed.plan).await;
            if started.is_ok() {
                // M4-V01c-N2: Der Lauf ist gestartet; Übersicht und Einwilligung gelten wieder für das Profil.
                app.ext::<LastPlan>()
                    .0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&window);
            }
            return started;
        }
        let owned = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |_, _| {
            Box::pin(async move { plan_cmd(&owned, ctx, args, true).await })
        });
        crate::runtime::error::to_json(&handle)
    })
}

/// Laufende Vorschlagsläufe je Crawl-Datei (höchstens einer je Datei).
#[derive(Default)]
struct RunningRuns(std::sync::Mutex<BTreeSet<std::path::PathBuf>>);

/// Belegung einer Crawl-Datei durch einen Vorschlagslauf; frei beim Verwerfen.
struct RunningGuard(App, std::path::PathBuf);

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0
            .ext::<RunningRuns>()
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.1);
    }
}

/// Vorprüfung ohne Schreibzugriff (wie `ai.decisionsRun`): unterbrochen → Meldung, fremd geführt → `busy`; die Datei
/// bleibt byte-gleich, kein Request.
async fn precheck(app: &App, s: &crate::runtime::sessions::SessionInfo) -> Result<(), CmdError> {
    let clock = app.config().clock.clone();
    let (state, occupancy) = app
        .read_pool()
        .run(s.key.clone(), move |file, _| {
            Ok((file.effective_state(&*clock)?, file.occupancy(&*clock)?))
        })
        .await?;
    if state == os_model::CrawlState::Incomplete {
        return Err(job_error(os_ai::run::JobError::Interrupted));
    }
    if occupancy.foreign_led(std::process::id()) {
        return Err(job_error(os_ai::run::JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        }));
    }
    Ok(())
}

/// Auftrag eines Vorschlagslaufs (aus dem Lesezugriff vorbereitet).
struct SuggestJob {
    app: App,
    key: crate::pool::CrawlKey,
    path: std::path::PathBuf,
    config: CrawlConfig,
    /// Seiten je Element (Geltungsbereich ohne übernommene URLs).
    scopes: Vec<(Element, Vec<PageInput>)>,
    index: SiteIndex,
    /// Bilder der Alt-Text-Vorschläge.
    images: images::Images,
}

/// Bestätigter Vorschlagslauf: Vorprüfung, Geltungsbereich, Operation `op-ai-suggest` über den Laufrahmen.
async fn start_run(app: &App, ctx: CallCtx, args: PlanArgs) -> CmdResult {
    let s = app
        .sessions()
        .current(&ctx.window)
        .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))?;
    precheck(app, &s).await?;
    if !s.writable {
        return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
    }
    let engine_running = s
        .engine
        .as_ref()
        .is_some_and(|e| e.handle.lock().unwrap_or_else(|p| p.into_inner()).is_some());
    if engine_running || s.state == os_model::CrawlState::Running {
        // 08 AI-071 (Nachtrag K4-32): Vorschläge laufen in 1.1 nicht in der KI-Warteschlange eines laufenden Crawls.
        return Err(CmdError::new(
            ErrorCode::CrawlRunning,
            "err-ai-run-crawl-running",
        ));
    }
    settled(app, &s.key).await;
    let cfg = (*s.config).clone();
    let read_cfg = cfg.clone();
    let app2 = app.clone();
    let ai_app = app.settings_snapshot().ai_app;
    let known = known_plans(app, &cfg);
    let images = images::read_for(app, &s, &args).await?;
    let (window, plan_args) = (ctx.clone(), args.clone());
    let (scopes, context, images) = app
        .read_pool()
        .run_snapshot(s.key.clone(), move |file, _| {
            let ctx = read_context!(file, &read_cfg);
            let skipped = skipped_in(file.conn())?;
            let planned = plan(
                &ctx,
                &images,
                &read_cfg,
                &args,
                &|p| has_key(&app2, p),
                &ai_app,
                &known,
                &|tab, ids| {
                    os_analyze::views::filter_members_in(&[tab], file, &read_cfg, ids)
                        .map_err(super::catalog::view_error)
                },
                &|segment| {
                    store::segment_url_ids(file.conn(), segment).map_err(|e| store_error(&e))
                },
                &skipped,
            );
            Ok(planned.map(|p| (p.scopes, ctx, images)))
        })
        .await??;
    let fresh = {
        let runs = app.ext::<RunningRuns>();
        let mut running = runs.0.lock().unwrap_or_else(|p| p.into_inner());
        running.insert(s.path.clone())
    };
    if !fresh {
        return Err(crate::session::busy());
    }
    let guard = RunningGuard(app.clone(), s.path.clone());
    let env = super::ai_run::run_env(app, &cfg).map_err(|e| internal("ai suggest env", e))?;
    let mut index = context.index;
    index.add_addresses(
        images
            .values()
            .map(|i| (i.image.url_id, i.image.url.clone())),
    );
    let job = SuggestJob {
        app: app.clone(),
        key: s.key.clone(),
        path: s.path.clone(),
        scopes: scopes
            .into_iter()
            .map(|(element, ids)| {
                let pages = ids
                    .iter()
                    .filter_map(|id| match element {
                        Element::Alt => images.get(id).map(sg::alt::AltImage::input),
                        _ => context.inputs.get(id).cloned(),
                    })
                    .collect();
                (element, pages)
            })
            .collect(),
        index,
        images,
        config: cfg,
    };
    let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
        Box::pin(async move {
            let _guard = guard;
            let abort_path = job.path.clone();
            let _cancel = token.on_cancel(move || os_ai::run::controls().abort(&abort_path));
            let needs: Vec<_> = job
                .scopes
                .iter()
                .map(|(element, _)| os_ai::run::lists::task_need(&env, element.task()))
                .collect();
            let prepared = super::ai_models::prepare(&job.app, env, &needs, &job.path).await?;
            if prepared.new_prices {
                // Der bestätigte Voranschlag kannte den Preis nicht: Über der Schwelle gilt die Bestätigung nicht (AI-012).
                let (plan, waits) =
                    plan_session(&job.app, &window, s, plan_args, Mark::IfRequired).await?;
                if waits {
                    return Ok(plan);
                }
            }
            let env = prepared.env;
            tokio::task::spawn_blocking(move || run_blocking(env, job))
                .await
                .map_err(|e| internal("ai suggest run", e.to_string()))?
        })
    });
    crate::runtime::error::to_json(&handle)
}

/// Wie [`run_job`] auf einem eigenen Thread mit eigener (einfädiger) tokio-Laufzeit (SQLite-Verbindung, Zukunft nicht
/// `Send`; wie `os_ai::run::run_decisions_blocking`).
fn run_blocking(env: os_ai::run::RunEnv, job: SuggestJob) -> CmdResult {
    std::thread::Builder::new()
        .name("os-ai-suggest".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| internal("ai suggest runtime", e.to_string()))?;
            rt.block_on(run_job(&env, job))
        })
        .map_err(|e| internal("ai suggest thread", e.to_string()))?
        .join()
        .map_err(|_| internal("ai suggest", "Vorschlagslauf abgestürzt".to_string()))?
}

/// Besitz des Laufs (`RunOwner`, M4-K11) vor dem ersten Schreibzugriff; `finish` in jedem Ende-Pfad (fertig, gestoppt,
/// Pause, Abbruch, Fehler), nie beim Verwerfen (= Absturz).
async fn run_job(env: &os_ai::run::RunEnv, job: SuggestJob) -> CmdResult {
    let owner = os_ai::run_owner::RunOwner::start(&job.path, env.owner_kind, env.clock.clone())
        .map_err(|e| job_error(e.into()))?;
    let result = run_owned(env, &job).await;
    if let Err(e) = owner.finish() {
        tracing::warn!(error = %e, "Besitz des Vorschlagslaufs nicht freigegeben");
    }
    result
}

/// Adapter der gewählten Modellzuordnung (eigene Instanzen des Laufs, Auflage E8).
fn adapter_for<'a>(
    set: &'a os_ai::run::AdapterSet,
    plan: &TaskPlan,
) -> Option<&'a dyn os_ai::provider::AiProvider> {
    use os_ai::catalog::Endpoint;
    match (plan.model_ref.provider.as_str(), plan.model_ref.endpoint) {
        ("openai", Endpoint::Responses) => set
            .responses
            .as_ref()
            .map(|a| a as &dyn os_ai::provider::AiProvider),
        ("anthropic", _) => set
            .anthropic
            .as_ref()
            .map(|a| a as &dyn os_ai::provider::AiProvider),
        ("openrouter", _) => set
            .openrouter
            .as_ref()
            .map(|a| a as &dyn os_ai::provider::AiProvider),
        ("gemini", _) => set
            .gemini
            .as_ref()
            .map(|a| a as &dyn os_ai::provider::AiProvider),
        ("ollama", _) => set
            .ollama
            .as_ref()
            .map(|a| a as &dyn os_ai::provider::AiProvider),
        (provider, _) => set
            .view()
            .custom(provider)
            .map(|a| a as &dyn os_ai::provider::AiProvider),
    }
}

/// Ende eines Vorschlagslaufs (08 AI-020; AI-071, Nachtrag K4-32).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SuggestEnd {
    /// Warteschlange leer (auch nach erreichtem Budget bzw. Kontingentsperre): Nachlauf, Laufzeile abgeschlossen.
    Completed,
    /// „Stoppen“: laufende Requests übernommen, Nachlauf über die Einträge des Laufs, Laufzeile abgeschlossen.
    Stopped,
    /// Pause des Crawls: kein Nachlauf, Laufzeile offen.
    Paused,
    /// Schließen der Crawl-Datei, Beenden der App, Abbruch der Operation: laufende Requests verworfen, kein Nachlauf.
    Aborted,
    /// Die Crawl-Datei nahm wiederholt keine Antwort an (AI-020, Klarstellung 23.12.2026): Nachlauf und Laufzeile, soweit möglich.
    SaveFailed,
}

/// Speicher eines Vorschlagslaufs über die Schreibwarteschlange der Crawl-Datei (`SuggestStore`; App: alle Schreib- und
/// Lesezugriffe des Laufs geordnet in der Warteschlange, die Crawl-Datei öffnet nur der Pool).
struct QueueStore {
    app: App,
    key: crate::pool::CrawlKey,
    /// Einträge, die die Crawl-Datei nicht annahm (jeder Wortlaut einmal). Der Lauf geht weiter; sie bleiben `Pending`.
    lost: std::sync::Mutex<Vec<String>>,
}

impl QueueStore {
    fn submit<'a, T: Send + 'static>(
        &'a self,
        f: impl FnOnce(&os_store::ai::cache::Connection) -> Result<T, os_store::StoreError>
            + Send
            + 'static,
    ) -> sg::run::StoreFuture<'a, T> {
        Box::pin(async move {
            self.app
                .write_queue()
                .submit(self.key.clone(), move |conn| f(conn))
                .await
                .map_err(|e| format!("{}: {}", e.message_key, e.detail.unwrap_or_default()))
        })
    }
}

impl sg::SuggestStore for QueueStore {
    fn cached(&self, key: String) -> sg::run::StoreFuture<'_, Option<sg::CachedAnswer>> {
        self.submit(move |conn| {
            let row = os_store::ai::cache::get(conn, &key)?;
            Ok(row.and_then(|row| {
                if row.status == os_store::ai::cache::STATUS_REFUSAL {
                    Some(sg::CachedAnswer::Refusal)
                } else {
                    serde_json::from_str(&row.result_json)
                        .ok()
                        .map(sg::CachedAnswer::Success)
                }
            }))
        })
    }
    fn commit(&self, commit: store::SuggestionCommit) -> sg::run::StoreFuture<'_, Vec<i64>> {
        Box::pin(async move {
            let result = self.submit(move |conn| store::commit(conn, &commit)).await;
            if let Err(e) = &result {
                let mut lost = self.lost.lock().unwrap_or_else(|p| p.into_inner());
                if !lost.contains(e) {
                    lost.push(e.clone());
                }
            }
            result
        })
    }
    fn load_all(&self, element: Element) -> sg::run::StoreFuture<'_, Vec<store::ElementRecord>> {
        self.submit(move |conn| store::load_all(conn, element.id()))
    }
    fn save_all(&self, records: Vec<store::ElementRecord>) -> sg::run::StoreFuture<'_, ()> {
        self.submit(move |conn| store::save_all(conn, &records))
    }
    fn mark_pending(
        &self,
        element: Element,
        url_ids: Vec<i64>,
        run_id: i64,
    ) -> sg::run::StoreFuture<'_, ()> {
        self.submit(move |conn| store::mark_pending(conn, element.id(), &url_ids, Some(run_id)))
    }
}

/// Lauf mit übernommenem Besitz: Laufzeile, Ledger, je Element `tasks::suggest::Engine`, Ende-Pfade.
async fn run_owned(env: &os_ai::run::RunEnv, job: &SuggestJob) -> CmdResult {
    use os_ai::decisions::exec::ControlState;
    let control = os_ai::decisions::exec::RunControl::new();
    let _registered = os_ai::run::controls().register(&job.path, control.clone());
    let fs = QueueStore {
        app: job.app.clone(),
        key: job.key.clone(),
        lost: std::sync::Mutex::default(),
    };
    let (path, run_env, config) = (job.path.clone(), env.clone(), job.config.clone());
    let (ledger, run_id) = fs
        .submit(move |conn| {
            let ledger = os_ai::run::job::shared_ledger(&path, conn, &config.ai.budget)?;
            let run_id = os_ai::run::job::begin_run(conn, &run_env, &config, &*ledger)?;
            os_ai::run::job::confirmation_for(
                conn,
                &run_env,
                run_id,
                os_ai::run::JobConfirmation::Confirmed,
            )?;
            Ok((ledger, run_id))
        })
        .await
        .map_err(|e| internal("ai suggest run row", e))?;
    let adapters = env.adapters();
    // M4-D02b (owns-Zusatz 01.12.2026): Begrenzung im Register der Laufsteuerung (Rate-Limit-Hinweis, 08 AI-017).
    let limiter = std::sync::Arc::new(env.limiter());
    let _limiter = os_ai::run::controls().register_limiter(&job.path, limiter.clone());
    let redactor = env.redactor();
    let stop = sg::RunControl::default();
    let options = options_from(&job.config);
    let work = async {
        let mut elements = Vec::new();
        for (element, pages) in &job.scopes {
            if stop.is_stopped() || limiter.saves_exhausted() {
                break;
            }
            let summary = run_element(
                env, job, &fs, &*ledger, &adapters, &limiter, &redactor, &stop, run_id, *element,
                pages, options,
            )
            .await?;
            elements.push((*element, summary));
        }
        Ok::<_, CmdError>(elements)
    };
    let watch = async {
        loop {
            match control.state() {
                ControlState::Aborted => return,
                ControlState::Stopped | ControlState::Paused => stop.stop(),
                ControlState::Running => {}
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    let (end, elements) = tokio::select! {
        r = work => {
            let elements = r?;
            let end = match control.state() {
                _ if limiter.saves_exhausted() => SuggestEnd::SaveFailed,
                ControlState::Stopped => SuggestEnd::Stopped,
                ControlState::Paused => SuggestEnd::Paused,
                ControlState::Aborted => SuggestEnd::Aborted,
                ControlState::Running => SuggestEnd::Completed,
            };
            (end, elements)
        }
        () = watch => (SuggestEnd::Aborted, Vec::new()),
    };
    let failed = end == SuggestEnd::SaveFailed;
    if end == SuggestEnd::Stopped || failed {
        // AI-071, Nachtrag K4-32: Nachlauf nach dem Stoppen über die Einträge des Laufs (laufende Requests sind
        // übernommen, offene bleiben `Pending`), ohne Request.
        for (element, summary) in &elements {
            if summary.stopped {
                let done = sg::run::finish_run(
                    &fs,
                    *element,
                    &summary.url_ids,
                    &job.index,
                    options.rules.duplicates,
                )
                .await;
                // Nimmt die Datei nichts mehr an, zählt die Meldung zum Lauf.
                if !failed {
                    done.map_err(|e| internal("ai suggest post pass", e))?;
                }
            }
        }
    }
    if matches!(end, SuggestEnd::Completed | SuggestEnd::Stopped) || failed {
        let ended = env.clock.now().to_db();
        let closed = fs
            .submit(move |conn| os_store::ai::answers::finish_run(conn, run_id, &ended))
            .await;
        if !failed {
            closed.map_err(|e| internal("ai suggest run row", e))?;
        }
    }
    let requests: usize = elements.iter().map(|(_, s)| s.requests).sum();
    // 08 AI-020, Nachtrag 01.12.2026 (K4-54, KEY-N1): Kontoablehnung je Anbieter einmal melden (nennt den Anbieter, nie
    // den Schlüssel); Form wie `notices` von `ai.decisionsRun`.
    let mut notices: Vec<&os_ai::run::job::RunNotice> = Vec::new();
    for n in elements.iter().flat_map(|(_, s)| &s.notices) {
        if !notices.contains(&n) {
            notices.push(n);
        }
    }
    Ok(json!({
        "runId": run_id,
        "end": format!("{end:?}"),
        "requests": requests,
        "notices": notices.iter().map(|n| json!({
            "question": n.question(),
            "de": n.message_de(),
            "en": n.message_en(),
        })).collect::<Vec<_>>(),
        "commitErrors": super::ai_prompts::not_saved(
            &fs.lost.lock().unwrap_or_else(|p| p.into_inner()),
        ),
        "elements": elements.iter().map(|(e, s)| json!({
            "element": e.id(),
            "task": e.task().as_str(),
            "entries": s.entries,
            "requests": s.requests,
            "cacheHits": s.cache_hits,
            "statuses": s.statuses,
        })).collect::<Vec<_>>(),
    }))
}

/// Lauf eines Elements: Modellwahl (AI-011), Preis, Adapter; ohne ausführbare Zuordnung enden die Einträge ohne Request
/// mit dem Status der Modellwahl (z. B. `Error: Missing API key`).
#[allow(clippy::too_many_arguments)]
async fn run_element(
    env: &os_ai::run::RunEnv,
    job: &SuggestJob,
    fs: &QueueStore,
    ledger: &dyn os_model::budget::BudgetLedger,
    adapters: &os_ai::run::AdapterSet,
    limiter: &os_ai::limits::Limiter,
    redactor: &os_ai::policy::Redactor,
    stop: &sg::RunControl,
    run_id: i64,
    element: Element,
    pages: &[PageInput],
    options: SuggestOptions,
) -> Result<sg::RunSummary, CmdError> {
    let task = element.task();
    let settings = env.task_settings.get(&task).cloned().unwrap_or_default();
    let planned = os_ai::decisions::routing::plan_with_policy(
        task,
        &settings,
        &env.defaults,
        &env.provider_states,
        env.policy,
    );
    let ready = planned.and_then(|plan| {
        let rates = env
            .prices
            .rates(&plan.model.provider, &plan.model.id, &plan.model.endpoint)
            .ok_or_else(|| {
                if os_ai::custom::is_custom(&plan.model.provider) {
                    os_model::ai::AiStatus::SkippedPriceUnknown
                } else {
                    os_model::ai::AiStatus::SkippedNoCapableModel
                }
            })?;
        adapter_for(adapters, &plan).ok_or(os_model::ai::AiStatus::MissingApiKey)?;
        Ok((plan, rates))
    });
    let (plan, rates) = match ready {
        Ok(v) => v,
        Err(status) => {
            let records = sg::SuggestStore::load_all(fs, element)
                .await
                .map_err(|e| internal("ai suggest", e))?;
            let skip = sg::estimate::taken_over_ids(&records);
            let open: Vec<PageInput> = pages
                .iter()
                .filter(|p| !skip.contains(&p.url_id))
                .cloned()
                .collect();
            sg::finish_without_request(fs, element, &open, &status, run_id)
                .await
                .map_err(|e| internal("ai suggest", e))?;
            if element == Element::Alt {
                let ids: Vec<i64> = open.iter().map(|p| p.url_id).collect();
                sg::run::store_subjects(fs, &job.images, &ids)
                    .await
                    .map_err(|e| internal("ai suggest", e))?;
            }
            return Ok(sg::RunSummary {
                entries: open.len(),
                statuses: BTreeMap::from([(status.to_string(), open.len())]),
                url_ids: open.iter().map(|p| p.url_id).collect(),
                ..sg::RunSummary::default()
            });
        }
    };
    let provider = adapter_for(adapters, &plan).expect("geprüft");
    let base_url = adapters
        .view()
        .custom(&plan.model.provider)
        .map(|a| a.cache_endpoint())
        .or_else(|| env.providers.base_urls.get(&plan.model.provider).cloned())
        .unwrap_or_else(|| super::ai_consent::default_base_url(&plan.model.provider).to_string());
    let overhead = ProviderLimitsFile::bundled()
        .map(|l| {
            l.schema_overhead(
                &plan.model_ref.provider,
                plan.model_ref.endpoint,
                &plan.model_ref.model,
            )
        })
        .unwrap_or(0);
    let engine = sg::Engine {
        switch: env.switch,
        consent: &env.consent,
        redactor,
        provider,
        limiter,
        ledger,
        plan: &plan,
        price: PriceBasis::Rates(&rates),
        store: fs,
        meter: &ui038,
        style: &NoStyleRules,
        clock: &*env.clock,
        control: stop,
        run_id,
        base_url,
        cache: os_ai::cache::CacheOptions::default(),
        schema_overhead_tokens: overhead,
        workers: env.workers(&plan.model.provider),
    };
    let element_job = sg::ElementJob {
        element,
        pages,
        index: &job.index,
        limits: ElementLimits::from_config(element, &job.config),
        options,
    };
    let summary = if element == Element::Alt {
        let shared = crate::session::protection::shared_images(&job.app, &job.path, &job.config)?;
        engine
            .run_images(
                &element_job,
                &sg::alt::AltRun {
                    images: &job.images,
                    shared: &shared,
                    include_external: job.config.ai.images.include_external,
                    image_tokens: env.prices.image_tokens(
                        &plan.model.provider,
                        &plan.model.id,
                        &plan.model.endpoint,
                    ),
                    max_base64: ProviderLimitsFile::bundled()
                        .map(|l| l.max_image_base64(&plan.model.provider))
                        .unwrap_or(os_ai::catalog::limits::DEFAULT_MAX_IMAGE_BASE64_BYTES),
                },
            )
            .await
    } else {
        engine.run(&element_job).await
    };
    summary.map_err(|e| match e {
        sg::RunError::PreviewOff => CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"),
        sg::RunError::Options(d) => {
            CmdError::invalid_input("err-suggest-options", "ai.suggestions").with_detail(d)
        }
        sg::RunError::Store(d) => CmdError::new(ErrorCode::Store, "err-ai-run").with_detail(d),
    })
}

/// Meldet einmal je App den Schätzer der Vorschläge an. `ai.costEstimate` ruft das selbst auf, damit der erste Voranschlag auch ohne
/// vorherige Planung Zeilen hat (AI-012).
pub(crate) fn register_estimates(app: &App) {
    #[derive(Default)]
    struct Estimates(std::sync::OnceLock<()>);
    app.ext::<Estimates>().0.get_or_init(|| {
        super::ai_cost::register_estimator(app, std::sync::Arc::new(estimate_entries));
    });
}

/// Meldet einmal je App den Schätzer der Vorschläge (`ai.costEstimate`, AI-012) und die Feldmengen der Vorschläge
/// (Dialog „Datenfluss bestätigen“, AI-018) an.
pub fn ensure_registered(app: &App) {
    #[derive(Default)]
    struct Registered(std::sync::OnceLock<()>);
    register_estimates(app);
    app.ext::<Registered>().0.get_or_init(|| {
        // M4-V01c-N2 (B1): Feldmengen je Fenster – die Elemente des dort geplanten Laufs, sonst die des Profils.
        super::ai_consent::register_window_flow_source(
            app,
            std::sync::Arc::new(|app: &App, window: &crate::WindowId, cfg: &CrawlConfig| {
                window_flow_fields(app, window, cfg)
            }),
        );
    });
}

/// Feldmengen der Vorschläge für die Einwilligung (AI-018) im Fenster `window`: Plant das Fenster gerade einen Lauf
/// (`ai.suggestPlan` aus dem Dialog „Vorschläge erzeugen“, bis zum Start), genau dessen Elemente – auch wenn das Profil
/// sie nicht eingeschaltet hat, und nicht mehr als gewählt (M4-V01c-N2, Befund B1; 08 AI-070, Nachtrag K4-105); sonst
/// die im Profil aktiven Elemente.
fn window_flow_fields(
    app: &App,
    window: &crate::WindowId,
    cfg: &CrawlConfig,
) -> Vec<super::ai_consent::TaskFields> {
    let planned = app.ext::<LastPlan>().get(window);
    match planned.and_then(|p| elements_of(&p.args, cfg).ok()) {
        Some(elements) => task_fields(elements, cfg),
        None => task_fields(profile_elements(cfg), cfg),
    }
}

/// Feldmengen der Elemente, Seitentext höchstens [`TEXT_EXCERPT_CHARS`] Zeichen; Alt-Texte mit Bild, fremde Bilder als
/// eigenes Feld (AI-018, Nachtrag 22.12.2026).
fn task_fields(
    elements: impl IntoIterator<Item = Element>,
    cfg: &CrawlConfig,
) -> Vec<super::ai_consent::TaskFields> {
    let mut out: Vec<super::ai_consent::TaskFields> = Vec::new();
    for e in elements {
        if out.iter().any(|f| f.task == e.task()) {
            continue;
        }
        let mut fields = e.fields();
        if e == Element::Alt && cfg.ai.images.include_external {
            fields.insert(os_ai::policy::InputField::ExternalImage);
        }
        out.push(super::ai_consent::TaskFields {
            task: e.task(),
            fields,
            max_chars: (e != Element::Alt).then_some(TEXT_EXCERPT_CHARS as u32),
        });
    }
    out
}

/// Schätzer für `ai.costEstimate`: Zeilen der Vorschlagsaufgaben aus `args.tasks` (`suggest-title`, `suggest-meta`) über
/// den Geltungsbereich der letzten Planung dieses Fensters mit denselben Aufgaben (`LastPlan`, M4-V01c), sonst den
/// Standard-Geltungsbereich; ohne Vorschlagsaufgabe keine Zeile (sendet nichts, schreibt nichts).
fn estimate_entries(
    app: App,
    ctx: CallCtx,
    args: crate::dto::ai::AiRunArgs,
) -> BoxFuture<'static, Result<Vec<super::ai_cost::EstimateEntry>, CmdError>> {
    Box::pin(async move {
        if !args.tasks.iter().any(|t| t.starts_with("suggest-")) {
            return Ok(Vec::new());
        }
        let Some(s) = app.sessions().current(&ctx.window) else {
            return Ok(Vec::new());
        };
        if !ai_preview::switch(&app).is_on() {
            return Ok(Vec::new());
        }
        let cfg = s.config.clone();
        let ai_app = app.settings_snapshot().ai_app;
        let known = known_plans(&app, &cfg);
        let last = app
            .ext::<LastPlan>()
            .get(&ctx.window)
            .map(|p| p.args)
            .filter(|p| p.tasks == args.tasks);
        let plan_args = PlanArgs {
            tasks: args.tasks.clone(),
            sample: args.sample,
            elements: last
                .as_ref()
                .map(|p| p.elements.clone())
                .unwrap_or_default(),
            scope: last.map(|p| p.scope).unwrap_or_default(),
        };
        let app2 = app.clone();
        let images = images::read_for(&app, &s, &plan_args).await?;
        let planned = app
            .read_pool()
            .run_snapshot(s.key.clone(), move |file, _| {
                let ctx = read_context!(file, &cfg);
                let skipped = skipped_in(file.conn())?;
                Ok(plan(
                    &ctx,
                    &images,
                    &cfg,
                    &plan_args,
                    &|p| has_key(&app2, p),
                    &ai_app,
                    &known,
                    &|tab, ids| {
                        os_analyze::views::filter_members_in(&[tab], file, &cfg, ids)
                            .map_err(super::catalog::view_error)
                    },
                    &|segment| {
                        store::segment_url_ids(file.conn(), segment).map_err(|e| store_error(&e))
                    },
                    &skipped,
                ))
            })
            .await??;
        if let Some(reload) = planned.reload.filter(|r| r.images > 0) {
            super::ai_run::put_image_reload(&app, &ctx.window, reload);
        }
        Ok(planned.entries)
    })
}

fn suggest_plan<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    plan_cmd(app, ctx, args, false)
}

/// Prüfansicht eines Eintrags.
fn element_json(
    element: Element,
    page: Option<&PageInput>,
    r: Option<&store::ElementRecord>,
    current_px: Option<u32>,
) -> Value {
    let current = match r.and_then(|r| r.subject.as_ref()) {
        Some(subject) => subject.display(),
        None => page.and_then(|p| element.current(p)).map(str::to_string),
    };
    let Some(r) = r else {
        return json!({
            "element": element.id(),
            "label": element.label(),
            "current": current,
            "currentPixelWidth": current_px,
            "status": null,
            "candidates": [],
        });
    };
    let candidates: Vec<Value> = r
        .displayed()
        .into_iter()
        .map(|c| {
            json!({
                "index": c.index,
                "value": c.value,
                "length": c.length,
                "pixelWidth": c.pixel_width,
                "valid": c.valid,
                "violations": c.violations,
                "round": c.round,
                "selected": r.selected == Some(c.index),
            })
        })
        .collect();
    json!({
        "element": element.id(),
        "label": element.label(),
        "current": current,
        "currentPixelWidth": current_px,
        "status": r.status,
        "statusDetail": r.status_detail,
        "decorative": r.decorative,
        "image": r.subject.as_ref().map(|s| json!({
            "alt": s.alt,
            "more": s.more,
            "pages": s.pages,
            "page": s.page,
        })),
        "provisional": r.provisional,
        "violations": r.violations,
        "review": r.review.label(),
        "accepted": r.accepted.as_ref().map(|a| json!({
            "value": a.value,
            "length": a.length,
            "pixelWidth": a.pixel_width,
            "violations": a.violations,
            "origin": a.origin.as_str(),
            "candidate": a.candidate,
            "at": a.at,
        })),
        "model": r.model,
        "generatedAt": r.generated_at,
        "focus": r.focus,
        "rounds": r.rounds,
        "candidates": candidates,
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DetailArgs {
    url_id: i64,
}

fn suggest_detail<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        settled(app, &s.key).await;
        let a: DetailArgs = parse_args(args)?;
        let cfg = s.config.clone();
        app.read_pool()
            .run_snapshot(s.key.clone(), move |file, _| {
                let conn = file.conn();
                let rows = store::pages(conn)?;
                let row = rows.iter().find(|r| r.url_id == a.url_id);
                let page = row.map(|r| PageInput {
                    url_id: r.url_id,
                    address: r.address.clone(),
                    title: r.title.clone(),
                    meta_description: r.meta_description.clone(),
                    h1: r.h1.clone(),
                    ..PageInput::default()
                });
                let mut elements = Vec::new();
                for element in Element::EVERY {
                    let record = store::load(conn, a.url_id, element.id())?;
                    // Eine Seite hat Title, Meta Description und H1, ein Bild den Alt-Text.
                    if record.is_none() && (element == Element::Alt) == page.is_some() {
                        continue;
                    }
                    let px = row.and_then(|r| match element {
                        Element::Title => r.title_px,
                        Element::MetaDescription => r.meta_description_px,
                        Element::H1 | Element::Alt => None,
                    });
                    elements.push(element_json(element, page.as_ref(), record.as_ref(), px));
                }
                let limits: Vec<Value> = Element::EVERY
                    .into_iter()
                    .map(|e| json!({"element": e.id(), "limits": ElementLimits::from_config(e, &cfg)}))
                    .collect();
                let address = match row {
                    Some(r) => Some(r.address.clone()),
                    None => store::addresses(conn, &[a.url_id])?.remove(&a.url_id),
                };
                Ok(json!({
                    "urlId": a.url_id,
                    "address": address,
                    "elements": elements,
                    "limits": limits,
                }))
            })
            .await
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewArgs {
    url_ids: Vec<i64>,
    element: String,
    /// `accept`, `edit`, `reject`, `reset`, `acceptFirst` (Massenaktion).
    action: String,
    #[serde(default)]
    candidate: Option<u32>,
    #[serde(default)]
    value: Option<String>,
}

fn suggest_review<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        settled(app, &s.key).await;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-db-read-only"));
        }
        let a: ReviewArgs = parse_args(args)?;
        let element = element_of(&a.element)?;
        let action = match a.action.as_str() {
            "accept" => Some(sg::ReviewAction::Accept {
                candidate: a.candidate,
            }),
            "edit" => Some(sg::ReviewAction::Edit {
                value: a
                    .value
                    .clone()
                    .ok_or_else(|| CmdError::invalid_input("err-suggest-value", "value"))?,
            }),
            "reject" => Some(sg::ReviewAction::Reject),
            "reset" => Some(sg::ReviewAction::Reset),
            "acceptFirst" => None,
            other => {
                return Err(CmdError::invalid_input("err-suggest-action", "action")
                    .with_arg("action", other.to_string()))
            }
        };
        let cfg = s.config.clone();
        let now = app.config().clock.now().to_db();
        let ctx_cfg = cfg.clone();
        let context = app
            .read_pool()
            .run_snapshot(s.key.clone(), move |file, _| {
                Ok(read_context!(file, &ctx_cfg))
            })
            .await?;
        let result = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                let mut records = Vec::new();
                for id in &a.url_ids {
                    if let Some(r) = store::load(conn, *id, element.id())? {
                        records.push(r);
                    }
                }
                let mut context = context;
                let languages = if element == Element::Alt {
                    context
                        .index
                        .add_addresses(store::addresses(conn, &a.url_ids)?);
                    images::languages(&records)
                } else {
                    context.languages()
                };
                let check = checker(element, &cfg, &context.index);
                let mut errors = Vec::new();
                let bulk = match &action {
                    None => Some(sg::accept_first(&mut records, &now)),
                    Some(action) => {
                        for r in &mut records {
                            let lang = languages.get(&r.url_id).cloned().flatten();
                            if let Err(e) = sg::apply(r, action, &check, lang.as_deref(), &now) {
                                errors.push(json!({"urlId": r.url_id, "error": e.to_string()}));
                            }
                        }
                        None
                    }
                };
                store::save_all(conn, &records)?;
                Ok(json!({
                    "updated": records.len() - errors.len(),
                    "accepted": bulk.as_ref().map(|b| b.accepted),
                    "skipped": bulk.as_ref().map(|b| b.skipped),
                    "decorative": bulk.as_ref().map(|b| b.decorative),
                    "skippedUrlIds": bulk.as_ref().map(|b| b.skipped_url_ids.clone()),
                    "errors": errors,
                }))
            })
            .await?;
        Ok(result)
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckArgs {
    url_id: i64,
    element: String,
    value: String,
}

fn suggest_check<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        let a: CheckArgs = parse_args(args)?;
        let element = element_of(&a.element)?;
        if a.value.len() > 10_000 {
            return Err(CmdError::invalid_input("err-suggest-value", "value"));
        }
        let cfg = s.config.clone();
        app.read_pool()
            .run_snapshot(s.key.clone(), move |file, _| {
                let mut context = read_context!(file, &cfg);
                let mut lang = context
                    .inputs
                    .get(&a.url_id)
                    .and_then(|p| p.language.clone());
                let record = store::load(file.conn(), a.url_id, element.id())?;
                if element == Element::Alt {
                    context
                        .index
                        .add_addresses(store::addresses(file.conn(), &[a.url_id])?);
                    let subject = record.as_ref().and_then(|r| r.subject.as_ref());
                    lang = subject.and_then(|s| s.language.clone());
                }
                let c = sg::review::check_value(
                    &record
                        .unwrap_or_else(|| store::ElementRecord::pending(a.url_id, element.id())),
                    &checker(element, &cfg, &context.index),
                    lang.as_deref(),
                    &a.value,
                );
                Ok(json!({
                    "value": c.value,
                    "length": c.length,
                    "pixelWidth": c.pixel_width,
                    "violations": c.violations,
                    "valid": c.valid(),
                }))
            })
            .await
    })
}

fn suggest_recheck<'a>(app: &'a App, ctx: CallCtx, _args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        settled(app, &s.key).await;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-db-read-only"));
        }
        let updated = recheck(app, s.key.clone(), s.config.clone()).await?;
        Ok(json!({ "updated": updated }))
    })
}

/// Neuprüfung aller Einträge einer Crawl-Datei mit den Grenzwerten aus `cfg`, ohne Request (AI-075).
async fn recheck(
    app: &App,
    key: crate::pool::CrawlKey,
    cfg: std::sync::Arc<CrawlConfig>,
) -> Result<usize, CmdError> {
    let ctx_cfg = cfg.clone();
    let context = app
        .read_pool()
        .run_snapshot(key.clone(), move |file, _| {
            Ok(read_context!(file, &ctx_cfg))
        })
        .await?;
    app.write_queue()
        .submit(key, move |conn| {
            let mut context = context;
            let mut updated = 0usize;
            for element in Element::EVERY {
                let records = store::load_all(conn, element.id())?;
                updated += records.len();
                let languages = if element == Element::Alt {
                    let ids: Vec<i64> = records.iter().map(|r| r.url_id).collect();
                    context.index.add_addresses(store::addresses(conn, &ids)?);
                    images::languages(&records)
                } else {
                    context.languages()
                };
                let check = checker(element, &cfg, &context.index);
                let rechecked = sg::revalidate(records, &check, &languages, &context.index);
                store::save_all(conn, &rechecked)?;
            }
            Ok(updated)
        })
        .await
}

/// Laufende Neuprüfungen nach einer Grenzwertänderung je Crawl (`true` = fertig).
#[derive(Default)]
struct PendingRechecks(
    std::sync::Mutex<
        std::collections::HashMap<crate::pool::CrawlKey, tokio::sync::watch::Receiver<bool>>,
    >,
);

/// Wartet auf eine laufende Neuprüfung des Crawls, damit Lesen und Prüfen den neuen Stand sehen.
async fn settled(app: &App, key: &crate::pool::CrawlKey) {
    let pending = app
        .ext::<PendingRechecks>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(key)
        .cloned();
    if let Some(mut done) = pending {
        let _ = done.wait_for(|d| *d).await;
    }
}

/// AI-075: Ändert eine Crawl-Konfiguration eine Längen- oder Pixelgrenze der Vorschläge (`config.set` u. a.), werden
/// die vorhandenen Kandidaten ohne Nutzeraktion und ohne Request neu geprüft. Nur mit Schalter „KI (Vorschau)“.
pub fn on_config_changed(
    app: &App,
    key: &crate::pool::CrawlKey,
    old: &std::sync::Arc<CrawlConfig>,
    new: &std::sync::Arc<CrawlConfig>,
) {
    if !ai_preview::switch(app).is_on()
        || (old.ai.suggestions.h1_may_equal_title == new.ai.suggestions.h1_may_equal_title
            && Element::EVERY.iter().all(|e| {
                ElementLimits::from_config(*e, old) == ElementLimits::from_config(*e, new)
            }))
    {
        return;
    }
    let (done, wait) = tokio::sync::watch::channel(false);
    app.ext::<PendingRechecks>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(key.clone(), wait);
    let (app, key, cfg) = (app.clone(), key.clone(), new.clone());
    let handle = app.handle();
    handle.spawn(async move {
        if let Err(error) = recheck(&app, key, cfg).await {
            tracing::warn!(
                ?error,
                "Neuprüfung der Vorschläge nach Grenzwertänderung fehlgeschlagen"
            );
        }
        let _ = done.send(true);
    });
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FocusArgs {
    csv: String,
}

/// Liest `Address,Keyword` (Kopfzeile optional, Trenner Komma oder Semikolon, Anführungszeichen erlaubt).
pub fn parse_focus_csv(text: &str) -> Vec<(String, String)> {
    let unquote = |s: &str| {
        s.trim()
            .trim_matches('"')
            .replace("\"\"", "\"")
            .trim()
            .to_string()
    };
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let sep = if line.contains(',') { ',' } else { ';' };
            let (address, keyword) = line.split_once(sep)?;
            let (address, keyword) = (unquote(address), unquote(keyword));
            (!address.is_empty() && !keyword.is_empty() && !address.eq_ignore_ascii_case("address"))
                .then_some((address, keyword))
        })
        .collect()
}

fn suggest_focus_import<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-db-read-only"));
        }
        let a: FocusArgs = parse_args(args)?;
        if a.csv.len() > 10_000_000 {
            return Err(CmdError::invalid_input("err-suggest-focus", "csv"));
        }
        let entries = parse_focus_csv(&a.csv);
        // M4-V01c-N2 (08 AI-070, Nachtrag K4-105): Eine fehlerhafte Datei (keine gültige Zeile `Address,Keyword` bzw.
        // keine Adresse des Crawls) wird abgelehnt; die bereits übernommenen Fokus-Begriffe bleiben unverändert.
        if entries.is_empty() {
            return Err(CmdError::invalid_input("err-suggest-focus", "csv")
                .with_detail("no line Address,Keyword in the file"));
        }
        let result = app
            .write_queue()
            .submit(s.key.clone(), move |conn| {
                let mut known = Vec::new();
                let mut unknown = Vec::new();
                for (address, keyword) in entries {
                    match store::url_id_of(conn, &address)? {
                        Some(id) => known.push((id, keyword)),
                        None => unknown.push(address),
                    }
                }
                if known.is_empty() {
                    return Ok(None);
                }
                store::replace_focus(conn, &known)?;
                Ok(Some(json!({ "imported": known.len(), "unknown": unknown })))
            })
            .await?;
        result.ok_or_else(|| {
            CmdError::invalid_input("err-suggest-focus", "csv")
                .with_detail("no address of the file is in the crawl")
        })
    })
}

const COMMANDS: &[(&str, &str, &str)] = &[
    ("ai.suggestPlan", "JsonValue", "JsonValue"),
    ("ai.suggestDetail", "JsonValue", "JsonValue"),
    ("ai.suggestReview", "JsonValue", "JsonValue"),
    ("ai.suggestCheck", "JsonValue", "JsonValue"),
    ("ai.suggestRecheck", "void", "JsonValue"),
    ("ai.suggestFocusImport", "JsonValue", "JsonValue"),
    ("ai.suggestImage", "JsonValue", "JsonValue"),
    ("ai.suggestImplementation", "JsonValue", "JsonValue"),
];

/// Handler der Commands dieses Moduls im KI-Katalog von M4-F02 (`ai_catalog::implemented`, wie `ai_run::handler`).
pub fn handler(name: &str) -> Option<crate::registry::Handler> {
    match name {
        "ai.suggestRun" => Some(suggest_run),
        _ => None,
    }
}

/// Trägt die Commands ein (`ai.suggestRun` steht im KI-Katalog von M4-F02, Handler über [`handler`]).
pub fn register(r: &mut Registry) {
    for (name, args, ret) in COMMANDS {
        let handler: crate::registry::Handler = match *name {
            "ai.suggestPlan" => suggest_plan,
            "ai.suggestDetail" => suggest_detail,
            "ai.suggestReview" => suggest_review,
            "ai.suggestCheck" => suggest_check,
            "ai.suggestRecheck" => suggest_recheck,
            "ai.suggestImage" => images::suggest_image,
            "ai.suggestImplementation" => recrawl::suggest_implementation,
            _ => suggest_focus_import,
        };
        r.register(
            CommandMeta {
                name,
                args,
                ret,
                long_running: false,
            },
            handler,
        );
    }
}
