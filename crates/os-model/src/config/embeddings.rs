//! Regeln und Voraussetzungen der Embedding-Analysen (04 INTEG-180, INTEG-184). Hier, weil der Anbieterlauf (`os-ai`), die Analyse
//! (`os-analyze`) und die Prüfung beim Speichern dieselbe Vergleichsmenge und dieselben Bedingungen brauchen.
use fancy_regex::{Regex, RegexBuilder};

use super::{CrawlConfig, EmbeddingRuleMode, EmbeddingsConfig};
use crate::enums::RenderingMode;

/// Kennung des mitgelieferten Embedding-Prompts (INTEG-180, Nachtrag 22.12.2026).
pub const PAGE_EMBEDDING_PROMPT: &str = "system:page-embedding";
/// Version des mitgelieferten Prompts. Sie steigt, wenn sich Eingabe oder Begrenzung ändern.
pub const PAGE_EMBEDDING_VERSION: &str = "1";
/// Inhaltsbegrenzung des mitgelieferten Prompts in Zeichen (Codepoints).
pub const PAGE_EMBEDDING_MAX_CHARS: usize = 5_000;

const BACKTRACK_LIMIT: usize = 1_000_000;

/// Übersetzt ein Muster; der Fehlertext nennt nur die Ursache.
pub fn compile_embedding_rule(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .map_err(|e| e.to_string())
}

/// Ein- und Ausschlussregeln (INTEG-184), Teiltreffer auf `Address`.
#[derive(Debug, Clone)]
pub struct EmbeddingScope {
    pub include: Vec<Regex>,
    exclude: Vec<Regex>,
}

impl EmbeddingScope {
    /// Übersetzt die Regeln; der Fehler nennt Konfigurationsschlüssel und Ursache.
    pub fn compile(cfg: &EmbeddingsConfig) -> Result<Self, (String, String)> {
        let (mut include, mut exclude) = (Vec::new(), Vec::new());
        for (i, rule) in cfg.rules.iter().enumerate() {
            let regex = compile_embedding_rule(&rule.regex)
                .map_err(|e| (format!("embeddings.rules[{i}].regex"), e))?;
            match rule.mode {
                EmbeddingRuleMode::Include => include.push(regex),
                EmbeddingRuleMode::Exclude => exclude.push(regex),
            }
        }
        Ok(Self { include, exclude })
    }

    /// Gehört die Adresse zur Vergleichsmenge? Ausschluss hat Vorrang. Ein Fehler heißt, dass ein Muster für diese Adresse die
    /// Schrittgrenze erreicht hat: Das Ergebnis ist unbekannt, nicht „kein Treffer“.
    pub fn contains(&self, address: &str) -> Result<bool, String> {
        for regex in &self.exclude {
            if regex.is_match(address).map_err(|e| e.to_string())? {
                return Ok(false);
            }
        }
        for regex in &self.include {
            if regex.is_match(address).map_err(|e| e.to_string())? {
                return Ok(true);
            }
        }
        Ok(self.include.is_empty())
    }
}

impl EmbeddingsConfig {
    /// Kennung der Embedding-Quelle; leer oder fehlend = mitgelieferter Prompt.
    pub fn prompt_id(&self) -> &str {
        match self.source_prompt.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => id,
            _ => PAGE_EMBEDDING_PROMPT,
        }
    }

    /// Prüfung der Regeln beim Speichern (INTEG-184): Feldpfad und Meldung je ungültigem Muster.
    pub(crate) fn rule_issues(&self) -> Vec<(String, String)> {
        let rules = self
            .rules
            .iter()
            .enumerate()
            .map(|(i, r)| (format!("embeddings.rules[{i}].regex"), &r.regex));
        let pairs = self.pair_rules.iter().enumerate().flat_map(|(i, r)| {
            let key = |field: &str| format!("embeddings.pair_rules[{i}].{field}");
            [
                (key("source_regex"), &r.source_regex),
                (key("target_regex"), &r.target_regex),
            ]
        });
        rules
            .chain(pairs)
            .filter_map(|(path, pattern)| {
                let error = compile_embedding_rule(pattern).err()?;
                Some((path, format!("ungültiger regulärer Ausdruck: {error}")))
            })
            .collect()
    }
}

impl CrawlConfig {
    /// Ausdrückliche Modellwahl der Aufgabe `embedding` als `anbieter/modell`; leer = Standardmodell (08 AI-011). Ein eigener
    /// Prompt als Quelle nennt sein Modell selbst; dann steht hier `prompt:<Kennung>`.
    pub fn embedding_choice(&self) -> String {
        let prompt = self.embeddings.prompt_id();
        if prompt != PAGE_EMBEDDING_PROMPT {
            return format!("prompt:{prompt}");
        }
        self.ai
            .tasks
            .get("embedding")
            .and_then(|t| t.model.as_ref())
            .map(|m| format!("{}/{}", m.provider, m.model))
            .unwrap_or_default()
    }

    /// Stehen die Seitentexte für Embeddings in der Crawl-Datei (INTEG-180, Klärung K4-111)? Entweder über die gespeicherten
    /// KI-Eingaben (08 AI-032) oder über das gespeicherte HTML, im Rendering-Modus auch das gerenderte. `None` = ja, sonst die
    /// fehlenden Einstellungen, von denen eine genügt.
    pub fn missing_embedding_text(&self) -> Option<&'static str> {
        let rendering = self.rendering.mode == RenderingMode::JavaScript;
        if self.ai.store_inputs.get()
            || (self.extraction.store_html && (!rendering || self.extraction.store_rendered_html))
        {
            return None;
        }
        Some(
            match (
                rendering,
                self.extraction.store_html,
                self.extraction.store_rendered_html,
            ) {
                (true, false, false) => {
                    "extraction.store_html + extraction.store_rendered_html | ai.store_inputs"
                }
                (true, true, false) => "extraction.store_rendered_html | ai.store_inputs",
                _ => "extraction.store_html | ai.store_inputs",
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{EmbeddingPairRule, EmbeddingRule};

    // spec: INTEG-180
    #[test]
    fn stored_inputs_or_stored_html_provide_the_page_text() {
        let mut cfg = CrawlConfig::default();
        assert_eq!(cfg.missing_embedding_text(), None);
        cfg.ai.store_inputs.0 = false;
        assert_eq!(
            cfg.missing_embedding_text(),
            Some("extraction.store_html | ai.store_inputs")
        );
        cfg.extraction.store_html = true;
        assert_eq!(cfg.missing_embedding_text(), None);
        cfg.rendering.mode = RenderingMode::JavaScript;
        assert_eq!(
            cfg.missing_embedding_text(),
            Some("extraction.store_rendered_html | ai.store_inputs")
        );
        cfg.extraction.store_html = false;
        assert_eq!(
            cfg.missing_embedding_text(),
            Some("extraction.store_html + extraction.store_rendered_html | ai.store_inputs")
        );
        cfg.extraction.store_html = true;
        cfg.extraction.store_rendered_html = true;
        assert_eq!(cfg.missing_embedding_text(), None);
    }

    // spec: INTEG-181, INTEG-182, INTEG-184
    #[test]
    fn saving_rejects_invalid_patterns_and_thresholds() {
        let mut cfg = CrawlConfig::default();
        cfg.embeddings.rules = vec![EmbeddingRule {
            mode: EmbeddingRuleMode::Exclude,
            regex: "(".into(),
        }];
        cfg.embeddings.pair_rules = vec![EmbeddingPairRule {
            source_regex: "/alt/".into(),
            target_regex: "[".into(),
        }];
        cfg.embeddings.similarity_threshold = 0.49;
        cfg.embeddings.low_relevance_threshold = 1.01;
        let paths: Vec<_> = cfg.validate().errors.into_iter().map(|e| e.path).collect();
        for path in [
            "embeddings.rules[0].regex",
            "embeddings.pair_rules[0].target_regex",
            "embeddings.similarity_threshold",
            "embeddings.low_relevance_threshold",
        ] {
            assert!(paths.iter().any(|p| p == path), "{path}: {paths:?}");
        }
        assert_eq!(paths.len(), 4);
    }

    // spec: INTEG-180
    #[test]
    fn an_empty_source_means_the_bundled_prompt() {
        let mut cfg = EmbeddingsConfig::default();
        assert_eq!(cfg.prompt_id(), PAGE_EMBEDDING_PROMPT);
        cfg.source_prompt = Some("  ".into());
        assert_eq!(cfg.prompt_id(), PAGE_EMBEDDING_PROMPT);
        cfg.source_prompt = Some("eigener".into());
        assert_eq!(cfg.prompt_id(), "eigener");
    }
}
