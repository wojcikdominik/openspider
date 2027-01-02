//! Kostenvoranschlag eines Vorschlagslaufs (AI-012) als Zahlen für den Dialog von M4-U01: je URL ein geplanter
//! Request (Erstrequest; Reparaturrunden sind nicht eingerechnet, sie entstehen nur bei ungültigen Kandidaten). URLs, deren
//! Element übernommen ist (`Accepted`/`Edited`), sind kein Eintrag des Laufs und fehlen im Voranschlag ([`taken_over_ids`]).
use super::alt::{self, AltImage};
use super::element::Element;
use super::limits::{ElementLimits, SuggestOptions};
use super::prompt::{self, PromptContext};
use super::run::PageInput;
use super::style::StyleRules;
use crate::catalog::{AnswerTokens, ImageTokens, TaskPlan};
use crate::cost::tokens::{char_count, text_tokens};
use crate::cost::{
    estimate_requests_sized, CachedLookup, Calibration, EstimatePath, PlannedEntry, PlannedRequest,
    PriceBasis, RequestEstimateInput, RequestTaskEstimate,
};
use crate::policy::{FieldSet, FieldValues, PreparedInput, Redactor};
use os_store::ai::suggestions::ElementRecord;
use std::collections::BTreeSet;

/// URLs, die ein Lauf auslässt (AI-071, Nachtrag K4-33, ergänzt 28.11.2026): `Review Status` `Accepted` oder `Edited` –
/// kein Request, kein Eintrag des Laufs, nicht im Voranschlag, bis ihr `Review Status` wieder `Open` ist („Zurücksetzen“,
/// AI-076).
pub fn taken_over_ids(records: &[ElementRecord]) -> BTreeSet<i64> {
    records
        .iter()
        .filter(|r| super::dedupe::taken_over(r))
        .map(|r| r.url_id)
        .collect()
}

/// Eingaben des Voranschlags.
pub struct SuggestEstimate<'a> {
    pub element: Element,
    pub pages: &'a [PageInput],
    pub limits: ElementLimits,
    pub options: SuggestOptions,
    pub plan: &'a TaskPlan,
    pub basis: Option<PriceBasis<'a>>,
    pub api_key_present: bool,
    pub schema_overhead_tokens: u64,
    pub calibration: Calibration,
    pub output_calibration: Calibration,
    pub redactor: &'a Redactor,
    pub style: &'a dyn StyleRules,
}

/// Voranschlag der Alt-Texte (AI-012, Nachtrag 22.12.2026): je Bild ein Request mit einem Bild; es wird nichts geladen.
/// `images` sind die Bilder ohne die schon bekannten Ausschlüsse, `input.pages` bleibt unbenutzt.
pub fn estimate_images(
    input: &SuggestEstimate<'_>,
    images: &[&AltImage],
    image_tokens: Option<&ImageTokens>,
    cache: &dyn CachedLookup,
) -> RequestTaskEstimate {
    let entries: Vec<Entry> = images
        .iter()
        .map(|i| Entry {
            page: i.input(),
            values: i.field_values(),
            fields: i.fields(),
            image_tokens: Some(alt::image_tokens(image_tokens, i.image.dimensions)),
        })
        .collect();
    estimate_entries(input, &entries, cache)
}

/// Ein geplanter Request.
struct Entry {
    page: PageInput,
    values: FieldValues,
    fields: FieldSet,
    image_tokens: Option<u64>,
}

/// Voranschlag nach `cost::estimate_requests` (Spalten `Items`, `Cached`, Tokens, Kosten, `Reasoning`).
pub fn estimate(input: &SuggestEstimate<'_>, cache: &dyn CachedLookup) -> RequestTaskEstimate {
    let entries: Vec<Entry> = input
        .pages
        .iter()
        .map(|page| Entry {
            values: page.checked().field_values(),
            page: page.checked(),
            fields: input.element.fields(),
            image_tokens: None,
        })
        .collect();
    estimate_entries(input, &entries, cache)
}

fn estimate_entries(
    input: &SuggestEstimate<'_>,
    entries: &[Entry],
    cache: &dyn CachedLookup,
) -> RequestTaskEstimate {
    let mut requests = Vec::with_capacity(entries.len());
    let mut instruction_chars = 0u64;
    for entry in entries {
        let page = &entry.page;
        let prepared = PreparedInput::new(&entry.values, &entry.fields, input.redactor);
        let instructions = prompt::instructions(
            input.element,
            &input.limits,
            &PromptContext {
                candidates: input.options.candidates,
                language: page.language.as_deref(),
                focus: page.focus.as_deref(),
                search_intent: page.search_intent.as_deref(),
                style_lines: input.style.prompt_lines(input.element),
                distinct_from_title: false,
            },
        );
        instruction_chars = instruction_chars.max(char_count(&instructions));
        requests.push(PlannedRequest {
            input_chars: char_count(&prepared.values.text_block()),
            images: u64::from(entry.image_tokens.is_some()),
            entries: vec![PlannedEntry {
                cache_key: None,
                question_chars: 0,
                weight: 0,
            }],
        });
    }
    let image_tokens: Vec<Option<u64>> = entries.iter().map(|e| e.image_tokens).collect();
    estimate_requests_sized(
        &RequestEstimateInput {
            task: input.element.task().as_str().to_string(),
            model: input.plan.model.id.clone(),
            requests: &requests,
            path: EstimatePath::Prompt {
                instruction_tokens: text_tokens(instruction_chars),
                schema_overhead_tokens: input.schema_overhead_tokens,
                answer: input.plan.answer_tokens.unwrap_or(AnswerTokens::Fixed(512)),
                reasoning: input.plan.reasoning.effective,
            },
            basis: input.basis,
            api_key_present: input.api_key_present,
            calibration: input.calibration,
            output_calibration: input.output_calibration,
            batch_capable: false,
        },
        &image_tokens,
        cache,
    )
}
