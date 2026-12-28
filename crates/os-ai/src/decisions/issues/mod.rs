//! Issue-Regeln einer Frage (AI-041): Prüfung beim Speichern und Import. Die Issues selbst bildet os-analyze aus den
//! Filtern der Frage (`os_analyze::issues::Issues`); beide lesen das Feld über `os_model::ai::issue_rules`.
use os_model::ai::issue_rules;

use super::format::{FieldError, QuestionDef, QuestionType};

/// Namen der Filter einer Frage ohne `<Q>: ` (AI-037), auf die eine Regel verweisen darf.
fn filters(def: &QuestionDef) -> Vec<String> {
    let names = |extra: &str| {
        def.values()
            .into_iter()
            .chain(std::iter::once(extra.to_string()))
            .collect()
    };
    match def.kind {
        QuestionType::Predicate => ["True", "False", "Uncertain"].map(String::from).to_vec(),
        QuestionType::Choice => names("Low Confidence"),
        QuestionType::Score => names("Below Threshold"),
    }
}

/// Fehler des Felds `issues` mit Feldangabe.
pub fn rule_errors(def: &QuestionDef) -> Vec<FieldError> {
    let (_, mut errors) = issue_rules::read(def.issues.as_ref());
    let known = filters(def);
    for (i, item) in def
        .issues
        .as_ref()
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(filter) = item.get("filter").and_then(|f| f.as_str()) else {
            continue;
        };
        if !known.iter().any(|k| k.eq_ignore_ascii_case(filter.trim())) {
            errors.push((
                format!("/issues/{i}/filter"),
                format!("filter must be one of {}", known.join(", ")),
            ));
        }
    }
    errors
        .into_iter()
        .map(|(field, message)| FieldError::new(field, message))
        .collect()
}
