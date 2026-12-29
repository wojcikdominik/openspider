//! Issue-Regeln einer Decision-Frage (08 AI-041, Feld `issues` aus AI-030). Eine Lesart für das Speichern der Frage
//! (os-ai) und für die Issue-Listen (os-analyze).
//!
//! Eine Regel ist ein Objekt mit `filter`, `type` und `priority`; `type_rule`, `priority_rule` (Codes nach UI-063) und
//! `doc_key` sind optional. `filter` nennt den Filter der Frage ohne ihren Namen (`False` für `<Q>: False`).
use serde_json::{Map, Value};

use crate::{IssuePriority, IssueType};

/// Eine gültige Issue-Regel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRule {
    /// Filter der Frage ohne `<Q>: ` (z. B. `False`, `Below Threshold`, ein Wert).
    pub filter: String,
    pub issue_type: IssueType,
    pub priority: IssuePriority,
    /// Regelcode des Typs (UI-063), leer ohne Angabe.
    pub type_rule: String,
    /// Regelcode der Priorität (UI-063), leer ohne Angabe.
    pub priority_rule: String,
    pub doc_key: Option<String>,
}

fn text<'a>(o: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, (String, String)> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.trim())),
        Some(_) => Err((key.into(), format!("{key} must be a non-empty string"))),
    }
}

fn rule(o: &Map<String, Value>) -> Result<IssueRule, (String, String)> {
    let need = |key: &str| {
        text(o, key)?.ok_or_else(|| {
            (
                key.to_string(),
                format!("{key} is required in an issue rule"),
            )
        })
    };
    let filter = need("filter")?.to_string();
    let issue_type = match need("type")? {
        "Issue" => IssueType::Issue,
        "Warning" => IssueType::Warning,
        "Opportunity" => IssueType::Opportunity,
        _ => {
            return Err((
                "type".into(),
                "type must be Issue, Warning or Opportunity".into(),
            ))
        }
    };
    let priority = match need("priority")? {
        "High" => IssuePriority::High,
        "Medium" => IssuePriority::Medium,
        "Low" => IssuePriority::Low,
        _ => {
            return Err((
                "priority".into(),
                "priority must be High, Medium or Low".into(),
            ))
        }
    };
    let type_codes: &[&str] = match issue_type {
        IssueType::Issue => &["T-I1", "T-I2", "T-I3", "T-I4"],
        IssueType::Warning => &["T-W1", "T-W2", "T-W3"],
        IssueType::Opportunity => &["T-O1", "T-O2"],
    };
    let priority_codes: &[&str] = match priority {
        IssuePriority::High => &["P-H1", "P-H2", "P-H3"],
        IssuePriority::Medium => &["P-M1", "P-M2"],
        IssuePriority::Low => &["P-L1", "P-L2"],
    };
    let code = |key: &str, allowed: &[&str]| match text(o, key)? {
        None => Ok(String::new()),
        Some(c) if allowed.contains(&c) => Ok(c.to_string()),
        Some(_) => Err((
            key.to_string(),
            format!("{key} must be one of {}", allowed.join(", ")),
        )),
    };
    Ok(IssueRule {
        filter,
        issue_type,
        priority,
        type_rule: code("type_rule", type_codes)?,
        priority_rule: code("priority_rule", priority_codes)?,
        doc_key: text(o, "doc_key")?.map(str::to_string),
    })
}

/// Liest das Feld `issues`: gültige Regeln und Fehler als (JSON-Pointer unter `/issues`, Meldung). Ein Objekt ohne
/// `filter`, `type` und `priority` ist keine Regel und wird übergangen.
pub fn read(issues: Option<&Value>) -> (Vec<IssueRule>, Vec<(String, String)>) {
    let (mut rules, mut errors) = (Vec::new(), Vec::new());
    let Some(list) = issues.and_then(Value::as_array) else {
        return (rules, errors);
    };
    for (i, item) in list.iter().enumerate() {
        let Some(o) = item.as_object() else { continue };
        if !["filter", "type", "priority"]
            .iter()
            .any(|k| o.contains_key(*k))
        {
            continue;
        }
        match rule(o) {
            Ok(r) => rules.push(r),
            Err((field, message)) => errors.push((format!("/issues/{i}/{field}"), message)),
        }
    }
    (rules, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // spec: AI-041 [M4]
    #[test]
    fn reads_rules_and_names_the_broken_field() {
        let v = json!([
            {"filter": "False", "type": "Warning", "priority": "Low"},
            {"filter": "True", "type": "Opportunity", "priority": "High", "type_rule": "T-O2", "priority_rule": "P-H1"},
            {"filter": "True", "type": "Bug", "priority": "High"},
            {"filter": "True", "type": "Issue", "priority": "High", "type_rule": "T-W1"},
            {"type": "Issue", "priority": "High"},
            {"name": "note"}
        ]);
        let (rules, errors) = read(Some(&v));
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].filter, "False");
        assert_eq!(rules[0].issue_type, IssueType::Warning);
        assert_eq!(rules[0].priority, IssuePriority::Low);
        assert_eq!(rules[1].type_rule, "T-O2");
        let fields: Vec<&str> = errors.iter().map(|(f, _)| f.as_str()).collect();
        assert_eq!(
            fields,
            ["/issues/2/type", "/issues/3/type_rule", "/issues/4/filter"]
        );
        assert_eq!(read(None), (Vec::new(), Vec::new()));
    }
}
