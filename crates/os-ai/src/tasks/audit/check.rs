//! Zahlprüfung der Modelltexte (08 AI-106): Jede Zahl mit Maßeinheit im Klartext muss in der Faktendatei stehen, sonst weicht
//! sie „[Zahl entfernt]“. Platzhalter bleiben stehen und werden erst bei der Ausgabe aufgelöst.
//!
//! Zahlen ab vier Stellen ohne Tausendertrennung („1234 Seiten“) zählen mit; Anteile belegt nur ein Anteil, Anzahlen nur eine
//! Anzahl (Klarstellung 27.12.2026). Strenger als der Ausdruck der Spezifikation: Auch Bereiche („20–37 Seiten“) und Ziffern
//! direkt an einem Platzhalter („1{{count:…}}“) werden geprüft.
use std::collections::BTreeSet;
use std::sync::OnceLock;

use fancy_regex::Regex;
use os_model::ai::audit::{text_parts, AuditFacts, AuditLanguage, FactKind, TextPart};
use serde::Deserialize;

/// Einheiten der Zahlprüfung je Sprache; geprüft wird immer gegen beide Listen.
const UNITS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../resources/ai/rules/metric-units.json"
));

/// Zeichen, die während der Prüfung für einen Platzhalter stehen (Private Use Area).
const MARK: std::ops::RangeInclusive<char> = '\u{e000}'..='\u{f8ff}';

#[derive(Deserialize)]
struct Units {
    percent: std::collections::BTreeMap<String, Vec<String>>,
    units: std::collections::BTreeMap<String, Vec<String>>,
}

struct Patterns {
    metric: Regex,
    glued: Regex,
    braces: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let units: Units = serde_json::from_str(UNITS).expect("metric-units.json ist gültig");
        let all = |map: std::collections::BTreeMap<String, Vec<String>>| {
            map.into_values().flatten().collect::<Vec<_>>().join("|")
        };
        let (percent, metric) = (all(units.percent), all(units.units));
        const N: &str = r"(?:\d{1,3}(?:[.,\x{a0}\x{202f} ]\d{3})+|\d+)(?:[.,]\d+)?";
        // Nach `%` steht oft ein Leerzeichen; eine Wortgrenze verlangt der Ausdruck daher nur nach einem Wort.
        let metric = format!(
            r"(?i)(?<![\w-])(?:(?P<from>{N})\s?[-–]\s?)?(?P<to>{N})\s?(?:(?P<pct>%|(?:{percent})\b)|(?:{metric})\b)"
        );
        Patterns {
            metric: Regex::new(&metric).expect("Zahlmuster ist gültig"),
            glued: Regex::new(
                r"\d[\d.,]*(?=[\x{e000}-\x{f8ff}])|(?<=[\x{e000}-\x{f8ff}])[.,]?\d[\d.,]*(?<![.,])",
            )
            .expect("Muster ist gültig"),
            braces: Regex::new(r"\{\{[^{}]*\}\}|\{\{|\}\}").expect("Muster ist gültig"),
        }
    })
}

/// Fester Ersatztext (AI-106).
pub fn removed(language: AuditLanguage) -> &'static str {
    match language {
        AuditLanguage::De => "[Zahl entfernt]",
        AuditLanguage::En => "[number removed]",
    }
}

/// Zulässige Werte aus der Faktendatei.
pub struct Checker<'a> {
    facts: &'a AuditFacts,
    language: AuditLanguage,
    counts: BTreeSet<u64>,
    /// Anteile in Hundertstel Prozent.
    shares: BTreeSet<u64>,
}

/// Geprüfter Text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub text: String,
    /// Entfernte oder gekürzte Zahlen und Platzhalter.
    pub removed: usize,
}

fn hundredths(value: f64) -> u64 {
    (value * 100.0).round().max(0.0) as u64
}

impl<'a> Checker<'a> {
    pub fn new(facts: &'a AuditFacts, language: AuditLanguage) -> Self {
        let mut counts = BTreeSet::new();
        let mut shares = BTreeSet::new();
        for fact in facts.issues.values() {
            counts.extend([fact.count, fact.indexable_count]);
            counts.extend(fact.clicks);
            shares.extend(fact.pct.map(hundredths));
        }
        for row in &facts.overview {
            counts.extend(row.urls);
            shares.extend(row.pct.map(hundredths));
        }
        for segment in &facts.segments {
            counts.extend([segment.urls, segment.indexable, segment.issues]);
        }
        Self {
            facts,
            language,
            counts,
            shares,
        }
    }

    fn known_count(&self, text: &str) -> bool {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        let separators: Vec<&str> = text.split(|c: char| c.is_ascii_digit()).collect();
        let groups: Vec<&str> = text.split(|c: char| !c.is_ascii_digit()).collect();
        // Ein Trennzeichen vor genau drei Ziffern trennt Tausender, sonst Nachkommastellen: Anzahlen haben keine.
        let grouped = groups.iter().skip(1).all(|g| g.len() == 3);
        separators.iter().all(|s| s.chars().count() <= 1)
            && grouped
            && digits.parse().is_ok_and(|n| self.counts.contains(&n))
    }

    fn known_share(&self, text: &str) -> bool {
        let text = text.replace(',', ".");
        // Mehr als zwei Nachkommastellen hat kein Anteil der Faktendatei.
        let short = text.split_once('.').is_none_or(|(_, d)| d.len() <= 2);
        short
            && text
                .parse::<f64>()
                .is_ok_and(|v| self.shares.contains(&hundredths(v)))
    }

    /// Prüft `text`. Zeilenumbrüche, Steuer- und unsichtbare Zeichen werden vorher zu einem Leerzeichen bzw. entfallen.
    pub fn check(&self, text: &str) -> Checked {
        let p = patterns();
        let mut removed_count = 0;
        let clean = clean(text);
        let mut marks: Vec<String> = Vec::new();
        let mut marked = String::new();
        for part in text_parts(&clean) {
            match part {
                TextPart::Text(plain) => {
                    let found = p.braces.find_iter(plain).count();
                    removed_count += found;
                    marked.push_str(&p.braces.replace_all(plain, removed(self.language)));
                }
                TextPart::Fact { kind, issue } => {
                    let mark = MARK.clone().nth(marks.len());
                    let known = self.facts.resolve(kind, issue, self.language).is_some();
                    match mark.filter(|_| known) {
                        Some(mark) => {
                            let kind = match kind {
                                FactKind::Count => "count",
                                FactKind::Pct => "pct",
                            };
                            marks.push(format!("{{{{{kind}:{issue}}}}}"));
                            marked.push(mark);
                        }
                        None => {
                            removed_count += 1;
                            marked.push_str(removed(self.language));
                        }
                    }
                }
            }
        }
        let glued = p
            .glued
            .replace_all(&marked, |_: &fancy_regex::Captures<'_, str>| {
                removed_count += 1;
                String::new()
            });
        let checked = p
            .metric
            .replace_all(&glued, |c: &fancy_regex::Captures<'_, str>| {
                let whole = c.get(0).map_or("", |m| m.as_str());
                let share = c.name("pct").is_some();
                let known = ["from", "to"].iter().all(|name| {
                    c.name(name).is_none_or(|n| {
                        if share {
                            self.known_share(n.as_str())
                        } else {
                            self.known_count(n.as_str())
                        }
                    })
                });
                if known {
                    whole.to_string()
                } else {
                    removed_count += 1;
                    removed(self.language).to_string()
                }
            });
        let mut out = String::new();
        for c in checked.chars() {
            match MARK
                .contains(&c)
                .then(|| marks.get(c as usize - *MARK.start() as usize))
            {
                Some(Some(placeholder)) => out.push_str(placeholder),
                Some(None) => {}
                None => out.push(c),
            }
        }
        Checked {
            text: out.trim().to_string(),
            removed: removed_count,
        }
    }
}

/// Ohne unsichtbare Zeichen, Richtungszeichen und Private Use Area; Leerraum wird zu einem Leerzeichen, geschützte Leerzeichen
/// bleiben.
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.chars() {
        let invisible = matches!(c,
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            || MARK.contains(&c);
        if invisible {
            continue;
        }
        let blank = c.is_control() || (c.is_whitespace() && c != '\u{a0}' && c != '\u{202f}');
        if blank {
            space = !out.is_empty();
            continue;
        }
        if std::mem::take(&mut space) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::ai::audit::{IssueFact, OverviewFact};

    fn facts() -> AuditFacts {
        AuditFacts {
            issues: [
                (
                    "h1-missing".to_string(),
                    IssueFact {
                        count: 37,
                        pct: Some(12.5),
                        indexable_count: 30,
                        clicks: Some(1200),
                    },
                ),
                ("url-underscores".to_string(), IssueFact::default()),
            ]
            .into(),
            overview: vec![OverviewFact {
                section: "Summary".into(),
                item: "Total".into(),
                urls: Some(12_345),
                pct: Some(100.0),
            }],
            segments: Vec::new(),
        }
    }

    fn check(text: &str) -> Checked {
        Checker::new(&facts(), AuditLanguage::De).check(text)
    }

    fn unchanged(text: &str) {
        assert_eq!(
            check(text),
            Checked {
                text: text.into(),
                removed: 0
            }
        );
    }

    // spec: AI-106
    #[test]
    fn invented_numbers_with_a_unit_are_removed() {
        for (text, expected) in [
            ("Betrifft 1.234 Seiten.", "Betrifft [Zahl entfernt]."),
            ("Betrifft 1234 Seiten.", "Betrifft [Zahl entfernt]."),
            ("Betrifft 1\u{a0}234 Seiten.", "Betrifft [Zahl entfernt]."),
            ("rund 40 % der URLs", "rund [Zahl entfernt] der URLs"),
            ("rund 40% der URLs", "rund [Zahl entfernt] der URLs"),
            ("40 Prozent", "[Zahl entfernt]"),
            ("37,5 Klicks", "[Zahl entfernt]"),
            ("37 %", "[Zahl entfernt]"),
            ("20–37 Seiten", "[Zahl entfernt]"),
            ("99 errors", "[Zahl entfernt]"),
            ("9\u{200b}9 Seiten", "[Zahl entfernt]"),
        ] {
            let got = check(text);
            assert_eq!((got.text.as_str(), got.removed), (expected, 1), "{text}");
        }
    }

    // spec: AI-106
    #[test]
    fn facts_and_other_numbers_stay() {
        for text in [
            "Betrifft 37 Seiten",
            "12,5 % der Seiten",
            "12.50 percent",
            "30–37 Seiten",
            "1.200 Klicks",
            "12.345 URLs",
            "12345 URLs",
            "301-Weiterleitung",
            "H1",
            "Zeile 3 der robots.txt",
            "Schritt 2: Weiterleitung setzen",
            "seit 2024",
            "Fehler 404",
        ] {
            unchanged(text);
        }
    }

    // spec: AI-106 (Klarstellung 27.12.2026)
    #[test]
    fn plain_long_numbers_are_checked_and_shares_never_prove_counts() {
        for (text, expected) in [
            ("Betrifft 1234 Seiten", "Betrifft [Zahl entfernt]"),
            ("Betrifft 123456 URLs.", "Betrifft [Zahl entfernt]."),
            ("Betrifft 1234,5 Seiten", "Betrifft [Zahl entfernt]"),
            ("Betrifft 1.2345 Seiten", "Betrifft [Zahl entfernt]"),
            // `count` = 37 belegt keinen Anteil, `pct` = 100 keine Anzahl.
            ("37 % der Seiten", "[Zahl entfernt] der Seiten"),
            ("37 Prozent der Seiten", "[Zahl entfernt] der Seiten"),
            ("37 percent", "[Zahl entfernt]"),
            ("100 Seiten", "[Zahl entfernt]"),
            ("12,5 Seiten", "[Zahl entfernt]"),
        ] {
            let got = check(text);
            assert_eq!((got.text.as_str(), got.removed), (expected, 1), "{text}");
        }
        for text in [
            "seit 2024",
            "Status 404",
            "Betrifft 1200 Klicks",
            "100 % der Seiten",
        ] {
            unchanged(text);
        }
    }

    // spec: AI-106
    #[test]
    fn placeholders_survive_only_for_known_values() {
        unchanged("{{count:h1-missing}} Seiten ({{pct:h1-missing}}).");
        let got =
            check("{{count:unknown}} Seiten, {{pct:url-underscores}}, {{sum:h1-missing}}, {{");
        assert_eq!(got.removed, 4);
        assert!(!got.text.contains("{{"), "{}", got.text);
        // Angehängte Ziffern veränderten die Zahl im fertigen Text.
        let got = check("1{{count:h1-missing}}, {{count:h1-missing}}00, {{count:h1-missing}}.");
        assert_eq!(
            got.text,
            "{{count:h1-missing}}, {{count:h1-missing}}, {{count:h1-missing}}."
        );
        assert_eq!(got.removed, 2);
        assert_eq!(check("a\u{e000}b\u{202e}c\n d").text, "abc d");
    }
}
