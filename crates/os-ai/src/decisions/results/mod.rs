//! Ergebnisse der Decision-Fragen (08 AI-036 … AI-039; M4-D02a): Schwellwerte je Frage und ihre Auswertung.
//!
//! **Schwellwertquelle (08 AI-037 „Teil von Profil und Crawl-Datei“, Klärung K4-72):** je Feld gilt zuerst der Eintrag
//! des Profils `ai.thresholds.<id>` (auch für Systemfragen, deren Definition nicht im Profil steht; 08 AI-031,
//! Nachtrag 29.11.2026), dann `thresholds` der **aktiven** Definition (Systemfrage bzw. Profilfrage nach
//! [`crate::run::items::active_questions`]; nicht die unveränderliche Kopie in `ai_questions`, weil
//! Schwellwertänderungen die Version nicht erhöhen, AI-031), sonst der Standardwert aus AI-037. Die Lesefunktion
//! [`for_question`] nutzt auch der Standard-Geltungsbereich der Vorschläge (08 AI-070, Nachtrag 29.11.2026, K4-61).
//!
//! Spalten, Filter und Tab bildet `os_analyze::tabs::ai_decisions` (os-analyze hängt nicht an os-ai, E10) mit
//! derselben Regel [`resolve`]; die Gleichheit beider prüft ein Test in os-app (`commands::ai_decisions`).
use os_model::config::QuestionThresholds;
use os_model::CrawlConfig;
use serde_json::Value;

/// `predicate`: Standard von `true_at` (AI-037).
pub const DEFAULT_TRUE_AT: f64 = 0.5;
/// `predicate`: Standard des Unsicherheitsbands `[von, bis)` (AI-037).
pub const DEFAULT_UNCERTAIN: [f64; 2] = [0.35, 0.65];
/// `choice`/`score`: Standard von `low_confidence_below` (AI-037).
pub const DEFAULT_LOW_CONFIDENCE_BELOW: f64 = 0.6;

/// Aufgelöste Schwellwerte einer Frage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// `<Q> = true` bei Wahrscheinlichkeit ≥ `true_at`.
    pub true_at: f64,
    /// `Uncertain` bei Wahrscheinlichkeit in `[uncertain[0], uncertain[1])`.
    pub uncertain: [f64; 2],
    /// `Low Confidence` bei Konfidenz < Wert.
    pub low_confidence_below: f64,
    /// `Below Threshold` bei Score < Wert; `None` = kein Filter.
    pub below: Option<f64>,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            true_at: DEFAULT_TRUE_AT,
            uncertain: DEFAULT_UNCERTAIN,
            low_confidence_below: DEFAULT_LOW_CONFIDENCE_BELOW,
            below: None,
        }
    }
}

impl Thresholds {
    /// `<Q>` einer `predicate`-Frage (AI-037): `true` bei `p ≥ true_at`.
    pub fn is_true(&self, probability: f64) -> bool {
        probability >= self.true_at
    }
    /// `<Q>: Uncertain` (AI-037): `p` im Band `[von, bis)`; überschneidet sich mit `True`/`False`.
    pub fn is_uncertain(&self, probability: f64) -> bool {
        probability >= self.uncertain[0] && probability < self.uncertain[1]
    }
    /// `<Q>: Low Confidence` (AI-037).
    pub fn is_low_confidence(&self, confidence: f64) -> bool {
        confidence < self.low_confidence_below
    }
    /// `<Q>: Below Threshold` (AI-037); ohne `below` nie.
    pub fn is_below(&self, score: f64) -> bool {
        self.below.is_some_and(|b| score < b)
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|f| f.is_finite())
}

fn band(v: Option<&Value>) -> Option<[f64; 2]> {
    let a = v?.as_array()?;
    match a.as_slice() {
        [lo, hi] => Some([number(Some(lo))?, number(Some(hi))?]),
        _ => None,
    }
}

/// Schwellwerte aus dem Profileintrag `profile` und `thresholds` der Definition `definition` (je Feld; Vorrang Profil
/// vor Definition vor Standard, K4-72). Felder der Definition: `true_at`, `uncertain` (`[von, bis]`),
/// `low_confidence_below`, `below`; unbekannte oder ungültige Werte gelten als nicht gesetzt.
pub fn resolve(profile: Option<&QuestionThresholds>, definition: Option<&Value>) -> Thresholds {
    let d = Thresholds::default();
    let def = |key: &str| definition.and_then(|t| t.get(key));
    let finite = |v: Option<f64>| v.filter(|f| f.is_finite());
    Thresholds {
        true_at: finite(profile.and_then(|p| p.true_at))
            .or_else(|| number(def("true_at")))
            .unwrap_or(d.true_at),
        uncertain: profile
            .and_then(|p| p.uncertain)
            .filter(|b| b.iter().all(|f| f.is_finite()))
            .or_else(|| band(def("uncertain")))
            .unwrap_or(d.uncertain),
        low_confidence_below: finite(profile.and_then(|p| p.low_confidence_below))
            .or_else(|| number(def("low_confidence_below")))
            .unwrap_or(d.low_confidence_below),
        below: finite(profile.and_then(|p| p.below)).or_else(|| number(def("below"))),
    }
}

/// Lesefunktion der Schwellwerte der Frage `question_id` (K4-72): Profileintrag `ai.thresholds.<id>` vor `thresholds`
/// der aktiven Definition vor den Standardwerten. Ist die Frage nicht aktiv, gelten Profileintrag und Standardwerte.
pub fn for_question(cfg: &CrawlConfig, question_id: &str) -> Thresholds {
    let (active, _) = crate::run::items::active_questions(cfg, &[question_id.to_string()]);
    let definition = active
        .iter()
        .find(|q| q.def.id == question_id)
        .and_then(|q| q.def.thresholds.clone());
    resolve(cfg.ai.thresholds.get(question_id), definition.as_ref())
}

/// `true_at` der Frage `question_id` nach [`for_question`].
pub fn true_at(cfg: &CrawlConfig, question_id: &str) -> f64 {
    for_question(cfg, question_id).true_at
}

/// Statuswerte mit Ergebnis (AI-036: nur dann sind Wertespalten gefüllt).
pub const VALUE_STATUSES: [&str; 2] = ["Success", "Success (cached)"];

/// Ob eine gespeicherte `predicate`-Antwort (`{"type": "predicate", "probability": p}`, `decisions::exec`) mit Status
/// `status` nach AI-037 `false` ist; ohne Ergebnis `false` (keine Aussage).
pub fn predicate_false(status: &str, answer: &Value, thresholds: &Thresholds) -> bool {
    VALUE_STATUSES.contains(&status)
        && answer.get("type").and_then(Value::as_str) == Some("predicate")
        && number(answer.get("probability")).is_some_and(|p| !thresholds.is_true(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // spec: AI-037 [M4]
    // Grenzwerte: 0,50 bei `true_at` 0,5 → true, 0,4999 → false; Band [0,35; 0,65): 0,35 und 0,6499 Uncertain, 0,65 nicht;
    // `below` 1,5 enthält 1,49, nicht 1,5.
    #[test]
    fn boundaries_follow_ai_037() {
        let t = Thresholds {
            below: Some(1.5),
            ..Thresholds::default()
        };
        assert!(t.is_true(0.5));
        assert!(!t.is_true(0.4999));
        assert!(t.is_uncertain(0.35));
        assert!(t.is_uncertain(0.6499));
        assert!(!t.is_uncertain(0.65));
        assert!(!t.is_uncertain(0.3499));
        assert!(t.is_below(1.49));
        assert!(!t.is_below(1.5));
        assert!(!Thresholds::default().is_below(0.0));
        assert!(t.is_low_confidence(0.41));
        assert!(!t.is_low_confidence(0.6));
    }

    // spec: AI-037 [M4]
    // K4-72: Profil vor Definition vor Standard, je Feld.
    #[test]
    fn profile_wins_over_definition_wins_over_default() {
        let def = json!({"true_at": 0.7, "uncertain": [0.2, 0.4], "low_confidence_below": 0.5, "below": 2});
        let profile = QuestionThresholds {
            true_at: Some(0.05),
            ..Default::default()
        };
        let t = resolve(Some(&profile), Some(&def));
        assert_eq!(t.true_at, 0.05);
        assert_eq!(t.uncertain, [0.2, 0.4]);
        assert_eq!(t.low_confidence_below, 0.5);
        assert_eq!(t.below, Some(2.0));
        assert_eq!(resolve(None, None), Thresholds::default());
        let bad = json!({"true_at": "x", "uncertain": [0.1]});
        assert_eq!(resolve(None, Some(&bad)), Thresholds::default());
    }

    // spec: AI-037 [M4]
    // K4-72: auch für eine Systemfrage (nicht im Profil) gilt der Profileintrag; ohne Eintrag der Standard.
    #[test]
    fn system_question_reads_the_profile_entry() {
        let mut cfg = CrawlConfig::default();
        cfg.ai.enabled = true;
        cfg.ai.active_questions = vec!["title-matches-content".into()];
        assert_eq!(true_at(&cfg, "title-matches-content"), DEFAULT_TRUE_AT);
        cfg.ai.thresholds.insert(
            "title-matches-content".into(),
            QuestionThresholds {
                true_at: Some(0.05),
                ..Default::default()
            },
        );
        assert_eq!(true_at(&cfg, "title-matches-content"), 0.05);
        let answer = json!({"type": "predicate", "probability": 0.08});
        let t = for_question(&cfg, "title-matches-content");
        assert!(!predicate_false("Success", &answer, &t));
        assert!(predicate_false(
            "Success (cached)",
            &answer,
            &Thresholds::default()
        ));
        assert!(!predicate_false("Refusal", &answer, &Thresholds::default()));
    }
}
