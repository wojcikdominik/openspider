//! Audit-Zusammenfassung als priorisierter Maßnahmenplan (08 AI-106).
//!
//! Reihenfolge, Zahlen und Issue-Verweise stehen vor dem Lauf lokal fest ([`AuditInput`]). Das Modell formuliert nur Titel,
//! Begründung, Schritte und Aufwand; Zahlen schreibt es als Platzhalter. Jeder Text läuft durch [`check::Checker`]. Fehlt zu
//! einem Issue eine brauchbare Antwort, stehen dort die Texte des Issue-Katalogs (`PlanAction::ai` = `false`).
pub mod check;
pub mod run;

use os_model::ai::audit::{
    ActionPlan, AuditAudience, AuditInput, AuditIssue, AuditLanguage, AuditOptions, Effort,
    PlanAction, PlanSummary, AUDIT_TASK, MAX_EXAMPLES,
};
use os_model::config::AiPolicy;
use serde_json::{json, Value};

use crate::policy::{FieldSet, InputField};
use check::Checker;

/// Fassung der Anweisung und des Antwortschemas (Teil des Cache-Schlüssels).
pub const PROMPT_VERSION: &str = "1.0.0";
/// Kennung der Aufgabe.
pub const TASK: &str = AUDIT_TASK;
/// Issues je Request.
pub const CHUNK: usize = 20;

const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 3000;
const MAX_STEPS: usize = 12;

/// Abschnitte der Crawl Overview, die mitgehen; die übrigen wiederholen die Zahlen der Issues je Tab.
const OVERVIEW_SECTIONS: [&str; 5] = [
    "Summary",
    "Response Codes \u{2013} Internal",
    "Response Codes \u{2013} External",
    "Crawl Depth",
    "Issues",
];

/// Gesendete Felder: Zahlen des Crawls und, nur mit eingeschalteten Beispieladressen, Adressen.
pub fn fields(options: &AuditOptions) -> FieldSet {
    let mut fields = FieldSet::new([InputField::CrawlFacts]);
    if options.examples {
        fields.insert(InputField::Url);
    }
    fields
}

/// Antwortschema (strikter Modus, AI-021).
pub fn schema() -> Value {
    let text = json!({"type": "string"});
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "actions"],
        "properties": {
            "summary": text,
            "actions": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["issue_ids", "title", "rationale", "steps", "effort"],
                    "properties": {
                        "issue_ids": {"type": "array", "items": text},
                        "title": text,
                        "rationale": text,
                        "steps": {"type": "array", "items": text},
                        "effort": {"type": "string", "enum": ["S", "M", "L"]}
                    }
                }
            }
        }
    })
}

/// Anweisung; enthält nur feste Texte.
pub fn instructions(options: &AuditOptions) -> String {
    let language = match options.language {
        AuditLanguage::De => "German",
        AuditLanguage::En => "English",
    };
    let audience = match options.audience {
        AuditAudience::Management => {
            "The readers are managers without technical background: short, plain sentences, at most 3 steps per action."
        }
        AuditAudience::Implementation => {
            "The readers are the developers and editors who fix the issues: concrete, complete steps in the order of work, at most 8 steps per action."
        }
    };
    format!(
        "You write the wording of an SEO action plan. The input is JSON with the statistics of one website crawl. \
         Return exactly one action per entry of \"issues\", in the same order, with the id of that entry first in issue_ids. \
         Add further ids only when the same work also fixes those issues. Never invent an id.\n\
         For each action write a title (an instruction), a rationale (why it matters for this website), steps and the effort: \
         S (up to one day), M (up to one week) or L (more).\n\
         summary: 3 to 5 sentences on the overall state and what to do first.\n\
         Numbers: never write the number of affected URLs or a percentage yourself. Write the placeholder \
         {{{{count:<issue_id>}}}} for the number of affected URLs and {{{{pct:<issue_id>}}}} for the share including the percent \
         sign, with an id from the input. Do not estimate traffic, rankings or revenue.\n\
         Plain text only: no Markdown, no HTML, no links. Write in {language}. {audience}\n\
         {}",
        crate::prompt_text::CONTENT_ONLY
    )
}

/// Eingabe eines Requests: Aggregate und, falls eingeschaltet, Beispieladressen; nie die Adresse der Website.
pub fn input_text(input: &AuditInput, issues: &[AuditIssue]) -> String {
    let issues: Vec<Value> = issues
        .iter()
        .map(|issue| {
            let fact = input
                .facts
                .issues
                .get(&issue.id)
                .cloned()
                .unwrap_or_default();
            let mut entry = json!({
                "id": issue.id,
                "name": issue.name,
                "type": issue.issue_type,
                "priority": issue.priority,
                "count": fact.count,
                "pct": fact.pct,
                "indexable_count": fact.indexable_count,
                "meaning": issue.description,
                "how_to_fix": issue.how_to_fix,
            });
            if let Some(clicks) = fact.clicks {
                entry["clicks"] = clicks.into();
            }
            if input.options.examples && !issue.examples.is_empty() {
                let examples: Vec<String> = issue
                    .examples
                    .iter()
                    .take(MAX_EXAMPLES)
                    .map(|url| crate::prompt_text::single_line(url, 500))
                    .collect();
                entry["example_urls"] = json!(examples);
            }
            entry
        })
        .collect();
    let overview: Vec<Value> = input
        .facts
        .overview
        .iter()
        .filter(|row| OVERVIEW_SECTIONS.contains(&row.section.as_str()))
        .filter(|row| row.urls.is_some_and(|n| n > 0))
        .map(|row| json!([row.section, row.item, row.urls, row.pct]))
        .collect();
    let segments: Vec<Value> = input
        .facts
        .segments
        .iter()
        .map(|s| json!({"name": crate::prompt_text::single_line(&s.name, 200), "urls": s.urls, "indexable": s.indexable, "issues": s.issues}))
        .collect();
    json!({
        "segment": input.options.segment.as_deref().map(|s| crate::prompt_text::single_line(s, 200)),
        "issues": issues,
        "overview": overview,
        "segments": segments,
    })
    .to_string()
}

/// Geprüfte Antwort zu einem Block von Issues.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reviewed {
    pub summary: PlanSummary,
    pub actions: Vec<PlanAction>,
    /// Eingriffe der Zahlprüfung.
    pub removed: usize,
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Prüft eine schemagültige Antwort zu `chunk`: unbekannte Issue-IDs entfallen, jede Maßnahme gehört zu genau einem Issue des
/// Blocks, jede Zahl steht in den Fakten.
pub fn review(input: &AuditInput, chunk: &[AuditIssue], answer: &Value) -> Reviewed {
    let checker = Checker::new(&input.facts, input.options.language);
    let mut out = Reviewed::default();
    let text = |value: &Value, max: usize| checker.check(&cut(value.as_str().unwrap_or(""), max));
    let summary = text(&answer["summary"], MAX_TEXT);
    out.removed += summary.removed;
    out.summary = PlanSummary {
        text: summary.text,
        checked: summary.removed > 0,
    };
    for action in answer["actions"].as_array().into_iter().flatten() {
        let mut ids: Vec<String> = Vec::new();
        for id in action["issue_ids"].as_array().into_iter().flatten() {
            let id = id.as_str().unwrap_or("").trim();
            if input.issues.iter().any(|i| i.id == id) && !ids.iter().any(|k| k == id) {
                ids.push(id.to_string());
            }
        }
        let free = |id: &String| {
            chunk.iter().any(|i| i.id == *id) && !out.actions.iter().any(|a| a.main_issue() == id)
        };
        let Some(main) = ids.iter().position(free) else {
            continue;
        };
        ids[..=main].rotate_right(1);
        let title = text(&action["title"], MAX_TITLE);
        let rationale = text(&action["rationale"], MAX_TEXT);
        let steps: Vec<_> = action["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_STEPS)
            .map(|s| text(s, MAX_TEXT))
            .collect();
        let removed =
            title.removed + rationale.removed + steps.iter().map(|s| s.removed).sum::<usize>();
        if title.text.is_empty() || rationale.text.is_empty() {
            continue;
        }
        out.removed += removed;
        out.actions.push(PlanAction {
            issue_ids: ids,
            title: title.text,
            rationale: rationale.text,
            steps: steps
                .into_iter()
                .map(|s| s.text)
                .filter(|s| !s.is_empty())
                .collect(),
            effort: match action["effort"].as_str() {
                Some("S") => Some(Effort::S),
                Some("M") => Some(Effort::M),
                Some("L") => Some(Effort::L),
                _ => None,
            },
            checked: removed > 0,
            ai: true,
        });
    }
    // Die Reihenfolge der Antwort zählt nicht (AI-106).
    out.actions
        .sort_by_key(|a| input.issues.iter().position(|i| i.id == a.main_issue()));
    out
}

/// Maßnahme aus den Texten des Issue-Katalogs.
fn local_action(issue: &AuditIssue) -> PlanAction {
    PlanAction {
        issue_ids: vec![issue.id.clone()],
        title: issue.name.clone(),
        rationale: issue.description.clone(),
        steps: vec![issue.how_to_fix.clone()],
        effort: None,
        checked: false,
        ai: false,
    }
}

/// Setzt den Plan zusammen: eine Maßnahme je Issue in der lokal festgelegten Reihenfolge.
pub fn assemble(
    input: &AuditInput,
    reviewed: Vec<Reviewed>,
    model: String,
    policy: &AiPolicy,
    created_at: String,
) -> ActionPlan {
    let summary = reviewed
        .iter()
        .map(|r| r.summary.clone())
        .find(|s| !s.text.is_empty())
        .unwrap_or_default();
    let mut answers: std::collections::BTreeMap<String, PlanAction> = reviewed
        .into_iter()
        .flat_map(|r| r.actions)
        .map(|a| (a.main_issue().to_string(), a))
        .collect();
    let actions = input
        .issues
        .iter()
        .map(|issue| {
            answers
                .remove(&issue.id)
                .unwrap_or_else(|| local_action(issue))
        })
        .collect();
    ActionPlan {
        actions,
        summary,
        model,
        policy: serde_json::to_value(policy)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
        created_at,
        input: input.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::ai::audit::IssueFact;

    fn issue(id: &str) -> AuditIssue {
        AuditIssue {
            id: id.into(),
            name: format!("Name {id}"),
            issue_type: "Issue".into(),
            priority: "High".into(),
            description: format!("Bedeutung {id}"),
            how_to_fix: format!("Behebung {id}"),
            examples: vec![format!("https://www.example.com/{id}")],
        }
    }

    fn input() -> AuditInput {
        let issues = vec![issue("a"), issue("b"), issue("c")];
        let mut input = AuditInput {
            options: AuditOptions {
                language: AuditLanguage::De,
                ..AuditOptions::default()
            },
            site: "https://www.example.com/".into(),
            crawl_date: "2026-12-20".into(),
            total_issues: 3,
            facts: Default::default(),
            issues,
        };
        for (id, count) in [("a", 37), ("b", 12), ("c", 5)] {
            input.facts.issues.insert(
                id.into(),
                IssueFact {
                    count,
                    pct: Some(12.5),
                    ..IssueFact::default()
                },
            );
        }
        input
    }

    fn action(ids: &[&str], title: &str) -> Value {
        json!({"issue_ids": ids, "title": title, "rationale": "Weil.", "steps": ["Schritt"], "effort": "M"})
    }

    // spec: AI-106
    #[test]
    fn order_is_local_unknown_ids_vanish_and_gaps_use_catalog_texts() {
        let input = input();
        let answers = [
            json!({"summary": "S", "actions": [action(&["c"], "C"), action(&["fremd", "a", "c"], "A"), action(&["fremd"], "X"), action(&["a"], "Doppelt")]}),
            json!({"summary": "S", "actions": [action(&["a", "fremd", "c"], "A"), action(&["c"], "C")]}),
        ];
        let plans = answers.map(|a| {
            let reviewed = review(&input, &input.issues, &a);
            assemble(
                &input,
                vec![reviewed],
                "m".into(),
                &AiPolicy::EuOnly,
                "t".into(),
            )
        });
        for plan in &plans {
            let ids: Vec<_> = plan.actions.iter().map(PlanAction::main_issue).collect();
            assert_eq!(ids, ["a", "b", "c"]);
            assert_eq!(plan.actions[0].issue_ids, ["a", "c"]);
            assert!(!plan.actions[1].ai && plan.actions[1].title == "Name b");
            assert_eq!(plan.policy, "eu-only");
        }
        assert_eq!(plans[0], plans[1]);
    }

    // spec: AI-106
    #[test]
    fn invented_numbers_mark_only_their_action() {
        let input = input();
        let mut wrong = action(&["a"], "Betrifft 1.234 Seiten");
        wrong["steps"] = json!(["37 Seiten ändern", "rund 40 % der URLs"]);
        let answer =
            json!({"summary": "{{count:a}} Seiten", "actions": [wrong, action(&["b"], "B")]});
        let got = review(&input, &input.issues, &answer);
        assert_eq!(got.removed, 2);
        assert_eq!(got.actions[0].title, "Betrifft [Zahl entfernt]");
        assert_eq!(
            got.actions[0].steps,
            ["37 Seiten ändern", "rund [Zahl entfernt] der URLs"]
        );
        assert!(got.actions[0].checked && !got.actions[1].checked && !got.summary.checked);
    }

    // spec: AI-106, AI-018
    #[test]
    fn addresses_are_sent_only_with_examples() {
        let mut input = input();
        let with = input_text(&input, &input.issues);
        assert!(with.contains("https://www.example.com/a"));
        assert!(fields(&input.options).contains(InputField::Url));
        input.options.examples = false;
        let without = input_text(&input, &input.issues);
        assert!(!without.contains("example.com"), "{without}");
        assert_eq!(fields(&input.options).ids(), ["crawl_facts"]);
    }

    // spec: AI-106, AI-021
    #[test]
    fn schema_is_strict_and_instructions_name_the_placeholders() {
        assert!(crate::schema::strict_violations(&schema()).is_empty());
        let text = instructions(&AuditOptions::default());
        assert!(text.contains("{{count:<issue_id>}}") && text.contains("{{pct:<issue_id>}}"));
        assert!(text.contains("in English"));
    }
}
