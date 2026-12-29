//! Mandatory privacy guard before every request (AI-018, AI-024): select only the consented fields, redact them
//! locally, check consent for (provider, task type, field set) and only then hand over to
//! [`crate::provider::execute`]. Without consent no request is sent and the entry is `Pending (consent)`.
use super::{
    consent::{ConsentGate, ConsentKey},
    fields::{FieldSet, FieldValues},
    redact::{RedactionCounts, Redactor},
};
use crate::{
    preview::PreviewSwitch,
    provider::{self, AiProvider, Input, Model, Outcome, Request},
};
use os_model::ai::AiStatus;

/// Input of one request after field selection and redaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedInput {
    /// Field set of the task (part of the consent key, column `Fields Sent`).
    pub fields: FieldSet,
    /// Values actually sent: only fields of `fields`, text fields redacted.
    pub values: FieldValues,
    /// Replacements for the log column `Redactions`.
    pub redactions: RedactionCounts,
}

impl PreparedInput {
    /// Keep only `task_fields` of `values` and redact them (AI-024 runs before the cache key and before sending).
    pub fn new(values: &FieldValues, task_fields: &FieldSet, redactor: &Redactor) -> Self {
        let mut selected = values.select(task_fields);
        let redactions = redactor.redact_fields(&mut selected);
        Self {
            fields: task_fields.clone(),
            values: selected,
            redactions,
        }
    }

    /// Request parts: one labelled text block, then the images. The cache key (AI-015, `cache::input_hash`) is
    /// computed over these parts, i.e. over the redacted text.
    pub fn inputs(&self) -> Vec<Input> {
        let mut parts = Vec::new();
        let text = self.values.text_block();
        if !text.is_empty() {
            parts.push(Input::Text { text });
        }
        for (media_type, base64) in self.values.images() {
            parts.push(Input::Image {
                media_type: media_type.to_string(),
                base64: base64.to_string(),
            });
        }
        parts
    }

    pub fn consent_key(&self, provider: &str, task: &str) -> ConsentKey {
        ConsentKey::new(provider, task, self.fields.clone())
    }
}

/// Ursprung im Einwilligungsschlüssel eines Requests (AI-018): die Adresse eines eigenen Endpunkts bzw. Ollamas Cloud.
pub(crate) fn recipient_origin(provider: &dyn AiProvider, model: &Model) -> Option<String> {
    crate::adapters::ollama::cloud::origin_of(model).or_else(|| provider.origin())
}

/// Result of a guarded execution with the redaction count of the request (0 if nothing was sent).
#[derive(Debug, Clone, PartialEq)]
pub struct GuardedOutcome {
    pub outcome: Outcome,
    pub redactions: u32,
    /// `true` if the adapter was invoked (a request may have left the machine).
    pub sent: bool,
    /// Angaben des Versuchs aus [`crate::provider::AiProvider::execute_detailed`] (gemeldete Tokens auch beim Abbruch an
    /// der Ausgabegrenze, Request-ID, Refusal-Text; M4-N01 B11/B12); leer ohne Request.
    pub details: crate::provider::ExecutionDetails,
}

/// Guard order: preview switch (no row), consent (`Pending (consent)`, no request), then routing and adapter.
/// `request.input` is replaced by the prepared input, so nothing outside the consented field set can be sent.
pub async fn execute(
    switch: PreviewSwitch,
    consent: &ConsentGate,
    task: &str,
    input: &PreparedInput,
    provider: &dyn AiProvider,
    request: Request,
) -> GuardedOutcome {
    execute_parts(
        switch,
        consent,
        task,
        &input.fields,
        input.inputs(),
        input.redactions.total(),
        provider,
        request,
    )
    .await
}

/// Like [`execute`] for callers that build the parts themselves (own prompts, 04 INTEG-162): `parts` must contain
/// nothing beyond `fields`, already redacted; `redactions` is their number of replacements.
#[allow(clippy::too_many_arguments)]
pub async fn execute_parts(
    switch: PreviewSwitch,
    consent: &ConsentGate,
    task: &str,
    fields: &FieldSet,
    parts: Vec<Input>,
    redactions: u32,
    provider: &dyn AiProvider,
    mut request: Request,
) -> GuardedOutcome {
    if !switch.is_on() {
        return GuardedOutcome {
            outcome: Outcome::Disabled,
            redactions: 0,
            sent: false,
            details: Default::default(),
        };
    }
    let key = ConsentKey::new(&request.model.provider, task, fields.clone())
        .with_origin(recipient_origin(provider, &request.model));
    if !consent.check(&key).is_granted() {
        return GuardedOutcome {
            outcome: Outcome::Status(AiStatus::PendingConsent),
            redactions: 0,
            sent: false,
            details: Default::default(),
        };
    }
    request.input = parts;
    let routable = request.model.provider == provider.provider_id()
        && request.model.capabilities.supports(request.requirements());
    let (outcome, details) = provider::execute_detailed(switch, provider, request).await;
    GuardedOutcome {
        outcome,
        details,
        redactions: if routable { redactions } else { 0 },
        sent: routable,
    }
}
