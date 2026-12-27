//! Interne Linkvorschläge (08 AI-090 bis AI-093).
//!
//! * [`candidates`]: Ziele und Quellen aus Linkgraph und gespeicherten Vektoren; rechnet nur, sendet nie etwas.
//! * [`check`]: lokale Prüfung von Satz und Ankertext.
//! * [`run`]: Voranschlag und Lauf über die Paare.
//! * Zeilen, Ansicht und Review: `os_store::ai::link_suggestions`.
pub mod candidates;
pub mod check;
pub mod run;

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Höchstzahl der Kandidaten je Ziel.
pub const MAX_CANDIDATES: usize = 50;

/// Antwortschema (AI-021).
pub const SCHEMA_JSON: &str =
    include_str!("../../../../../resources/ai/schemas/link-anchor.schema.json");
/// Versionierte Aufgabenvorlage (AI-091).
pub const TEMPLATE_JSON: &str = include_str!("../../../../../resources/ai/tasks/link-anchor.json");

/// Aufgabenvorlage mit Platzhaltern. Website-Text steht nur in der Eingabe, nie in der Anweisung (AI-070, Nachtrag 23.12.2026);
/// deshalb liegen die Platzhalter der Zielwerte dort.
#[derive(Debug, Clone, Deserialize)]
pub struct Template {
    pub id: String,
    pub version: String,
    pub params: Vec<String>,
    pub inputs: Vec<String>,
    instructions: Vec<String>,
    input: Vec<String>,
}

/// Die mitgelieferte Vorlage.
pub fn template() -> &'static Template {
    static TEMPLATE: OnceLock<Template> = OnceLock::new();
    TEMPLATE
        .get_or_init(|| serde_json::from_str(TEMPLATE_JSON).expect("bundled link-anchor is valid"))
}

impl Template {
    pub fn instructions(&self) -> String {
        self.instructions.join("\n")
    }

    /// Setzt Werte ein. Jeder Platzhalter der Vorlage wird genau einmal gelesen; Platzhalter in den Werten bleiben Text.
    pub fn render_input(&self, value: impl Fn(&str) -> Option<String>) -> String {
        let text = self.input.join("\n");
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            let tail = &rest[start + 1..];
            match tail
                .find('}')
                .and_then(|end| Some((end, value(&tail[..end])?)))
            {
                Some((end, v)) => {
                    out.push_str(&v);
                    rest = &tail[end + 1..];
                }
                None => {
                    out.push('{');
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// Inhalt der unveränderlichen Kopie in `ai_questions`: nur die Vorlage, nie eingesetzte Werte.
    pub fn stored_json() -> String {
        let value: Value =
            serde_json::from_str(TEMPLATE_JSON).expect("bundled link-anchor is valid");
        crate::cache::canonical_json(&value)
    }
}

/// Welche Segmente sich verlinken dürfen (AI-093).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SegmentRule {
    #[default]
    Any,
    /// Quelle und Ziel haben ein gemeinsames Segment.
    Same,
    /// Nur diese Paare, je Quelle → Ziel.
    Pairs { pairs: Vec<SegmentPair> },
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SegmentPair {
    pub from: String,
    pub to: String,
}

/// Einstellungen eines Laufs (AI-090, AI-091, AI-093).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LinkSettings {
    /// Zielseiten aus diesem Segment; `None` = automatisch nach den drei folgenden Merkmalen.
    pub segment: Option<String>,
    pub max_link_score: i64,
    pub max_inlinks: i64,
    pub orphans: bool,
    /// Kandidaten je Ziel vor der Ankertextprüfung.
    pub candidates: usize,
    pub min_similarity: f64,
    /// Höchstlänge des gesendeten Quelltexts (Zeichen).
    pub max_source_chars: usize,
    pub min_fit: f64,
    pub max_per_target: usize,
    pub max_per_source: usize,
    pub segment_rule: SegmentRule,
    /// Reguläre Ausdrücke; passende Adressen sind weder Quelle noch Ziel.
    pub exclude: Vec<String>,
}

impl Default for LinkSettings {
    fn default() -> Self {
        Self {
            segment: None,
            max_link_score: 20,
            max_inlinks: 3,
            orphans: true,
            candidates: 10,
            min_similarity: 0.6,
            max_source_chars: 8_000,
            min_fit: 0.6,
            max_per_target: 5,
            max_per_source: 3,
            segment_rule: SegmentRule::Any,
            exclude: Vec::new(),
        }
    }
}

impl LinkSettings {
    /// Name des ersten ungültigen Felds (wie im JSON).
    pub fn invalid_field(&self) -> Option<&'static str> {
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        let pairs_ok = match &self.segment_rule {
            SegmentRule::Pairs { pairs } => {
                !pairs.is_empty() && pairs.iter().all(|p| !p.from.is_empty() && !p.to.is_empty())
            }
            _ => true,
        };
        let checks = [
            ((0..=100).contains(&self.max_link_score), "maxLinkScore"),
            ((0..=1_000_000).contains(&self.max_inlinks), "maxInlinks"),
            (
                (1..=MAX_CANDIDATES).contains(&self.candidates),
                "candidates",
            ),
            (unit(self.min_similarity), "minSimilarity"),
            (
                (200..=100_000).contains(&self.max_source_chars),
                "maxSourceChars",
            ),
            (unit(self.min_fit), "minFit"),
            (
                (1..=MAX_CANDIDATES).contains(&self.max_per_target),
                "maxPerTarget",
            ),
            ((1..=1_000).contains(&self.max_per_source), "maxPerSource"),
            (pairs_ok, "segmentRule"),
            (
                self.exclude
                    .iter()
                    .all(|r| fancy_regex::Regex::new(r).is_ok()),
                "exclude",
            ),
        ];
        checks.into_iter().find(|(ok, _)| !ok).map(|(_, name)| name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-091
    #[test]
    fn the_template_fills_each_placeholder_once_and_keeps_values_as_text() {
        let t = template();
        assert_eq!(
            (t.id.as_str(), t.version.as_str()),
            ("link-anchor", "1.0.0")
        );
        let text = t.render_input(|name| match name {
            "target_title" => Some("Zelte {page_text}".into()),
            "target_h1" => Some("Zelte".into()),
            "target_description" => Some(String::new()),
            "page_text" => Some("Ein {target_h1} am See.".into()),
            _ => None,
        });
        assert!(
            text.contains("Title: Zelte {page_text}\nH1: Zelte\n"),
            "{text}"
        );
        assert!(
            text.ends_with("Source page\nEin {target_h1} am See."),
            "{text}"
        );
        assert!(t.instructions().contains(crate::prompt_text::CONTENT_ONLY));
        for p in t.params.iter().chain(&t.inputs) {
            assert!(!t.instructions().contains(&format!("{{{p}}}")), "{p}");
            assert_eq!(t.input.join("\n").matches(&format!("{{{p}}}")).count(), 1);
        }
        assert!(
            crate::schema::ResponseSchema::new(serde_json::from_str(SCHEMA_JSON).unwrap()).is_ok()
        );
    }

    // spec: AI-090, AI-091, AI-093
    #[test]
    fn defaults_follow_the_spec_and_wrong_values_are_named() {
        let s: LinkSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, LinkSettings::default());
        assert_eq!(s.invalid_field(), None);
        let limits = os_store::ai::link_suggestions::Limits::from_settings(Some(
            &serde_json::to_string(&s).unwrap(),
        ));
        assert_eq!(limits, Default::default());
        for (json, field) in [
            (r#"{"candidates":0}"#, "candidates"),
            (r#"{"minSimilarity":1.5}"#, "minSimilarity"),
            (r#"{"exclude":["("]}"#, "exclude"),
            (
                r#"{"segmentRule":{"kind":"pairs","pairs":[]}}"#,
                "segmentRule",
            ),
        ] {
            let s: LinkSettings = serde_json::from_str(json).unwrap();
            assert_eq!(s.invalid_field(), Some(field), "{json}");
        }
    }
}
