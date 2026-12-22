//! Embedding-Filterregeln (INTEG-184): Vergleichsmenge und zulässige Paare.
//!
//! Die Muster gelten als Teiltreffer auf `Address` und werden je URL genau einmal ausgewertet; für ein Paar genügt danach der
//! Vergleich zweier Bitfelder.
use fancy_regex::{Regex, RegexBuilder};
use os_model::config::{EmbeddingRuleMode, EmbeddingsConfig};

use super::SemanticError;

const BACKTRACK_LIMIT: usize = 1_000_000;

/// Übersetzte Regeln.
#[derive(Debug)]
pub struct CompiledRules {
    include: Vec<Regex>,
    exclude: Vec<Regex>,
    pairs: Vec<(Regex, Regex)>,
    within_rule: bool,
}

fn compile(key: &str, pattern: &str) -> Result<Regex, SemanticError> {
    RegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .map_err(|e| SemanticError::InvalidRule {
            key: key.into(),
            message: e.to_string(),
        })
}

/// Erreicht ein Muster die Schrittgrenze, ist das Ergebnis unbekannt: Fehler statt stillschweigend „kein Treffer“.
fn matches(regex: &Regex, address: &str) -> Result<bool, SemanticError> {
    regex
        .is_match(address)
        .map_err(|e| SemanticError::RuleEvaluation {
            address: address.into(),
            message: e.to_string(),
        })
}

impl CompiledRules {
    /// Übersetzt die Regeln; die erste ungültige bricht mit ihrem Konfigurationsschlüssel ab.
    pub fn compile(cfg: &EmbeddingsConfig) -> Result<Self, SemanticError> {
        let (mut include, mut exclude) = (Vec::new(), Vec::new());
        for (i, rule) in cfg.rules.iter().enumerate() {
            let regex = compile(&format!("embeddings.rules[{i}].regex"), &rule.regex)?;
            match rule.mode {
                EmbeddingRuleMode::Include => include.push(regex),
                EmbeddingRuleMode::Exclude => exclude.push(regex),
            }
        }
        let pairs = cfg
            .pair_rules
            .iter()
            .enumerate()
            .map(|(i, rule)| {
                let key = |field: &str| format!("embeddings.pair_rules[{i}].{field}");
                Ok((
                    compile(&key("source_regex"), &rule.source_regex)?,
                    compile(&key("target_regex"), &rule.target_regex)?,
                ))
            })
            .collect::<Result<_, SemanticError>>()?;
        Ok(Self {
            include,
            exclude,
            pairs,
            within_rule: cfg.compare_within_rule,
        })
    }

    /// Gehört die Adresse nach den Ein- und Ausschlussregeln zur Vergleichsmenge? Ausschluss hat Vorrang.
    pub fn in_scope(&self, address: &str) -> Result<bool, SemanticError> {
        for regex in &self.exclude {
            if matches(regex, address)? {
                return Ok(false);
            }
        }
        for regex in &self.include {
            if matches(regex, address)? {
                return Ok(true);
            }
        }
        Ok(self.include.is_empty())
    }

    /// Wertet die Paarbedingungen für die Vergleichsmenge aus.
    pub(super) fn pair_filter<'a>(
        &self,
        addresses: impl Iterator<Item = &'a str>,
    ) -> Result<PairFilter, SemanticError> {
        let mut filter = PairFilter {
            groups: self
                .within_rule
                .then(|| BitRows::new(self.include.len().max(1))),
            pairs: (!self.pairs.is_empty()).then(|| {
                (
                    BitRows::new(self.pairs.len()),
                    BitRows::new(self.pairs.len()),
                )
            }),
        };
        for address in addresses {
            if let Some(groups) = &mut filter.groups {
                groups.push(self.include.iter().map(|r| matches(r, address)))?;
            }
            if let Some((source, target)) = &mut filter.pairs {
                source.push(self.pairs.iter().map(|(s, _)| matches(s, address)))?;
                target.push(self.pairs.iter().map(|(_, t)| matches(t, address)))?;
            }
        }
        Ok(filter)
    }
}

/// Bitfeld fester Breite je URL.
#[derive(Debug)]
struct BitRows {
    words: usize,
    bits: Vec<u64>,
}

impl BitRows {
    fn new(columns: usize) -> Self {
        Self {
            words: columns.div_ceil(64),
            bits: Vec::new(),
        }
    }
    fn push(
        &mut self,
        values: impl Iterator<Item = Result<bool, SemanticError>>,
    ) -> Result<(), SemanticError> {
        let start = self.bits.len();
        self.bits.resize(start + self.words, 0);
        for (i, value) in values.enumerate() {
            if value? {
                self.bits[start + i / 64] |= 1 << (i % 64);
            }
        }
        Ok(())
    }
    fn row(&self, i: usize) -> &[u64] {
        &self.bits[i * self.words..(i + 1) * self.words]
    }
    fn any(&self, i: usize) -> bool {
        self.row(i).iter().any(|w| *w != 0)
    }
}

fn overlap(a: &[u64], b: &[u64]) -> bool {
    a.iter().zip(b).any(|(a, b)| a & b != 0)
}

/// Zulässige gerichtete Paare der Vergleichsmenge (Positionen in ihrer Reihenfolge).
#[derive(Debug)]
pub(super) struct PairFilter {
    groups: Option<BitRows>,
    pairs: Option<(BitRows, BitRows)>,
}

impl PairFilter {
    /// Darf `target` Partner von `source` sein?
    pub(super) fn allows(&self, source: usize, target: usize) -> bool {
        self.groups
            .as_ref()
            .is_none_or(|g| overlap(g.row(source), g.row(target)))
            && self
                .pairs
                .as_ref()
                .is_none_or(|(s, t)| overlap(s.row(source), t.row(target)))
    }
    /// Kann die URL überhaupt Quelle sein?
    pub(super) fn is_source(&self, i: usize) -> bool {
        self.groups.as_ref().is_none_or(|g| g.any(i))
            && self.pairs.as_ref().is_none_or(|(s, _)| s.any(i))
    }
    /// Kann die URL überhaupt Ziel sein?
    pub(super) fn is_target(&self, i: usize) -> bool {
        self.groups.as_ref().is_none_or(|g| g.any(i))
            && self.pairs.as_ref().is_none_or(|(_, t)| t.any(i))
    }
}
