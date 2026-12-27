//! Werte des Maßnahmenplans (08 AI-106, AI-107), gemeinsam für Erhebung und Export (`os-export`) und den KI-Lauf (`os-ai`),
//! die einander nicht kennen.
//!
//! Texte des Modells enthalten Zahlen nur als Platzhalter `{{count:<issue_id>}}` und `{{pct:<issue_id>}}`. Sie bleiben im
//! Plan stehen; [`text_parts`] löst sie erst bei der Ausgabe gegen die Faktendatei auf. So ist jede datengebundene Zahl
//! erkennbar und alle Formate zeigen dieselbe.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Schlüssel in `crawl_meta`: der gespeicherte Plan (JSON von [`ActionPlan`]).
pub const PLAN_META_KEY: &str = "ai_audit.plan";
/// Kennung der KI-Aufgabe (AI-011).
pub const AUDIT_TASK: &str = "audit-summary";
/// Höchstzahl Beispieladressen je Issue (AI-106).
pub const MAX_EXAMPLES: usize = 5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditLanguage {
    De,
    #[default]
    En,
}

/// Umfang des Plans.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditScope {
    Top10,
    #[default]
    Top20,
    All,
}

impl AuditScope {
    pub fn limit(self) -> usize {
        match self {
            Self::Top10 => 10,
            Self::Top20 => 20,
            Self::All => usize::MAX,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditAudience {
    /// Kurz, für das Management.
    Management,
    /// Ausführlich, für das Umsetzungsteam.
    #[default]
    Implementation,
}

/// Einstellungen des Plans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct AuditOptions {
    pub language: AuditLanguage,
    pub scope: AuditScope,
    pub audience: AuditAudience,
    /// Name eines Segments; `None` = ganzer Crawl.
    pub segment: Option<String>,
    /// Bis zu [`MAX_EXAMPLES`] Beispieladressen je Issue mitsenden.
    pub examples: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            language: AuditLanguage::default(),
            scope: AuditScope::default(),
            audience: AuditAudience::default(),
            segment: None,
            examples: true,
        }
    }
}

/// Zahlen eines Issues in `audit-facts.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IssueFact {
    pub count: u64,
    pub pct: Option<f64>,
    pub indexable_count: u64,
    /// `None` ohne importierte Klicks.
    pub clicks: Option<u64>,
}

/// Eine Kennzahl der Crawl Overview (OUT-080).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewFact {
    pub section: String,
    pub item: String,
    pub urls: Option<u64>,
    pub pct: Option<f64>,
}

/// Aggregate eines Segments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentFact {
    pub name: String,
    pub urls: u64,
    pub indexable: u64,
    /// URLs mit mindestens einem Eintrag vom Typ `Issue`.
    pub issues: u64,
}

/// Inhalt von `audit-facts.json`: die einzige Quelle für Zahlen im Bericht.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AuditFacts {
    pub issues: BTreeMap<String, IssueFact>,
    pub overview: Vec<OverviewFact>,
    pub segments: Vec<SegmentFact>,
}

impl AuditFacts {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("Fakten sind JSON-fähig") + "\n"
    }
}

/// Ein Issue des Plans mit den lokalen Texten des Issue-Katalogs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditIssue {
    pub id: String,
    pub name: String,
    pub issue_type: String,
    /// `High`, `Medium` oder `Low`.
    pub priority: String,
    pub description: String,
    pub how_to_fix: String,
    /// Aus der Website, nicht vertrauenswürdig.
    pub examples: Vec<String>,
}

/// Erhebung vor dem Lauf. `issues` steht in der Reihenfolge des Plans und ist auf den Umfang gekürzt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditInput {
    pub options: AuditOptions,
    /// Adresse der Website; geht nie an die KI.
    pub site: String,
    pub crawl_date: String,
    /// Issues mit Treffern vor der Kürzung.
    pub total_issues: usize,
    pub facts: AuditFacts,
    pub issues: Vec<AuditIssue>,
}

/// Aufwand einer Maßnahme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effort {
    S,
    M,
    L,
}

impl Effort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::S => "S",
            Self::M => "M",
            Self::L => "L",
        }
    }
}

/// Text eines Abschnitts nach der Zahlprüfung.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSummary {
    pub text: String,
    /// Die Zahlprüfung hat eingegriffen („Text geprüft“).
    pub checked: bool,
}

/// Eine Maßnahme; ihre Reihenfolge und ihr Haupt-Issue stehen lokal fest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanAction {
    /// Haupt-Issue zuerst, danach weitere Verweise. Nie leer.
    pub issue_ids: Vec<String>,
    pub title: String,
    pub rationale: String,
    pub steps: Vec<String>,
    pub effort: Option<Effort>,
    pub checked: bool,
    /// `false`: Texte aus dem Issue-Katalog, weil das Modell keine geliefert hat.
    pub ai: bool,
}

impl PlanAction {
    pub fn main_issue(&self) -> &str {
        self.issue_ids.first().map_or("", String::as_str)
    }
}

/// Der fertige Plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionPlan {
    pub input: AuditInput,
    pub summary: PlanSummary,
    pub actions: Vec<PlanAction>,
    /// `<Anbieter>/<Modell>`.
    pub model: String,
    /// KI-Richtlinie des Laufs (AI-019), wie in der Konfiguration.
    pub policy: String,
    pub created_at: String,
}

impl ActionPlan {
    pub fn issue(&self, id: &str) -> Option<&AuditIssue> {
        self.input.issues.iter().find(|i| i.id == id)
    }
}

/// Art eines Platzhalters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactKind {
    Count,
    Pct,
}

/// Stück eines Textes: Klartext oder datengebundene Zahl.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextPart<'a> {
    Text(&'a str),
    Fact { kind: FactKind, issue: &'a str },
}

/// Zerlegt `text` an den Platzhaltern. Unvollständige oder unbekannte Klammern bleiben Klartext.
pub fn text_parts(text: &str) -> Vec<TextPart<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut plain = 0;
    while let Some(open) = rest[plain..].find("{{").map(|i| i + plain) {
        let inner = &rest[open + 2..];
        let found = inner.find("}}").and_then(|close| {
            let (kind, issue) = inner[..close].split_once(':')?;
            let kind = match kind.trim() {
                "count" => FactKind::Count,
                "pct" => FactKind::Pct,
                _ => return None,
            };
            let issue = issue.trim();
            let known = !issue.is_empty()
                && issue
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            known.then_some((kind, issue, open + 2 + close + 2))
        });
        let Some((kind, issue, end)) = found else {
            plain = open + 2;
            continue;
        };
        if open > 0 {
            out.push(TextPart::Text(&rest[..open]));
        }
        out.push(TextPart::Fact { kind, issue });
        rest = &rest[end..];
        plain = 0;
    }
    if !rest.is_empty() {
        out.push(TextPart::Text(rest));
    }
    out
}

/// Zahl mit Tausendertrennung der Sprache: `1.234` bzw. `1,234`.
pub fn format_count(value: u64, language: AuditLanguage) -> String {
    let digits = value.to_string();
    let separator = match language {
        AuditLanguage::De => '.',
        AuditLanguage::En => ',',
    };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

/// Prozentwert ohne überflüssige Nullen: `12,5 %` (geschütztes Leerzeichen) bzw. `12.5%`.
pub fn format_pct(value: f64, language: AuditLanguage) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match language {
        AuditLanguage::De => format!("{}\u{a0}%", text.replace('.', ",")),
        AuditLanguage::En => format!("{text}%"),
    }
}

impl AuditFacts {
    /// Ausgabetext eines Platzhalters; `None`, wenn das Issue oder sein Wert fehlt.
    pub fn resolve(&self, kind: FactKind, issue: &str, language: AuditLanguage) -> Option<String> {
        let fact = self.issues.get(issue)?;
        match kind {
            FactKind::Count => Some(format_count(fact.count, language)),
            FactKind::Pct => fact.pct.map(|p| format_pct(p, language)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-106
    #[test]
    fn placeholders_split_and_resolve_per_language() {
        let text = "Es fehlen {{count:h1-missing}} H1 ({{ pct : h1-missing }}) {{x}} {{count:";
        assert_eq!(
            text_parts(text),
            [
                TextPart::Text("Es fehlen "),
                TextPart::Fact {
                    kind: FactKind::Count,
                    issue: "h1-missing"
                },
                TextPart::Text(" H1 ("),
                TextPart::Fact {
                    kind: FactKind::Pct,
                    issue: "h1-missing"
                },
                TextPart::Text(") {{x}} {{count:"),
            ]
        );
        assert!(text_parts("").is_empty());
        let facts = AuditFacts {
            issues: BTreeMap::from([(
                "h1-missing".into(),
                IssueFact {
                    count: 1234,
                    pct: Some(12.5),
                    ..IssueFact::default()
                },
            )]),
            ..AuditFacts::default()
        };
        let get = |kind, language| facts.resolve(kind, "h1-missing", language).unwrap();
        assert_eq!(get(FactKind::Count, AuditLanguage::De), "1.234");
        assert_eq!(get(FactKind::Count, AuditLanguage::En), "1,234");
        assert_eq!(get(FactKind::Pct, AuditLanguage::De), "12,5\u{a0}%");
        assert_eq!(get(FactKind::Pct, AuditLanguage::En), "12.5%");
        assert_eq!(format_pct(100.0, AuditLanguage::En), "100%");
        assert_eq!(format_count(999, AuditLanguage::De), "999");
        assert_eq!(facts.resolve(FactKind::Count, "x", AuditLanguage::De), None);
    }

    // spec: AI-106
    #[test]
    fn options_default_to_top_20_with_examples() {
        let options: AuditOptions = serde_json::from_str("{}").unwrap();
        assert!(options.examples && options.scope.limit() == 20);
        assert_eq!(options, AuditOptions::default());
        assert!(serde_json::from_str::<AuditOptions>(r#"{"unknown":1}"#).is_err());
    }
}
