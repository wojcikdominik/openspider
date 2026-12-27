//! KI-Aufgaben einer geplanten Aufgabe (08 AI-022): dieselben Angaben wie die Optionen der Kommandozeile.

use serde::{Deserialize, Serialize};

/// Abschnitt `[output.ai]` einer Aufgabe; fehlt er, führt der Lauf keine zusätzlichen KI-Aufgaben aus.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AiRun {
    /// Einwilligung (entspricht `--ai-consent`): Seiteninhalte gehen an die gewählten KI-Anbieter. Ohne sie laufen Crawl und
    /// Exporte, aber keine der hier genannten KI-Aufgaben.
    #[serde(default)]
    pub consent: bool,
    /// Aufgaben wie in `--ai-tasks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<String>,
    /// Fragen wie in `--ai-questions`; leer = die aktiven des Profils.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<String>,
    /// Prompts des Profils ausführen (`--use-ai`).
    #[serde(default)]
    pub prompts: bool,
    /// Embeddings des Profils berechnen (`--use-embeddings`).
    #[serde(default)]
    pub embeddings: bool,
    /// Budget des Crawls in USD, z. B. `"5"` (`--api-budget`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_budget: Option<String>,
    /// Teilbudget der KI in USD (`--ai-budget`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_budget: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::Output;

    // spec: AI-022 [M4]
    // Bestehende Aufgabendateien bleiben unverändert; ein Abschnitt ohne `consent` erteilt keine Einwilligung.
    #[test]
    fn a_section_without_consent_grants_none() {
        let plain = toml::to_string(&Output::default()).unwrap();
        assert!(!plain.contains("[ai]"), "{plain}");
        let output: Output =
            toml::from_str("[ai]\ntasks = [\"decisions\"]\napi_budget = \"5\"\n").unwrap();
        let ai = output.ai.unwrap();
        assert!(!ai.consent);
        assert_eq!(ai.tasks, ["decisions"]);
        assert_eq!(ai.api_budget.as_deref(), Some("5"));
    }
}
