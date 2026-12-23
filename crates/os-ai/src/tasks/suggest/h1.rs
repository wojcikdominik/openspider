//! H1-Vorschläge (AI-074): Regel „H1 darf Title gleichen“.
use super::dedupe::normalized;

/// Verstoß, wenn „H1 darf Title gleichen“ aus ist und der Kandidat dem aktuellen oder übernommenen Title gleicht.
pub const SAME_AS_TITLE: &str = "same_as_title";

/// Gleicht `candidate` (ohne Groß-/Kleinschreibung, Leerraum normalisiert) einem der Titles?
pub fn same_as_title(titles: &[String], candidate: &str) -> bool {
    let candidate = normalized(candidate);
    titles.iter().any(|t| normalized(t) == candidate)
}
