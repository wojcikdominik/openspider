//! Lokale Prüfung einer Antwort (AI-091): Satz wörtlich im Quelltext, Anker wörtlich im Satz und brauchbar.
use std::collections::BTreeSet;
use std::ops::Range;

use os_store::queries::anchors::{normalize, phrase};
use serde_json::Value;

use crate::prompt_text;

/// Höchstzahl der Wörter eines Ankertexts.
pub const MAX_ANCHOR_WORDS: usize = 8;

/// Verstoß: Passung außerhalb von 0 bis 1. Die Antwort ist dann ungültig, nicht nur der Vorschlag.
pub const FIT_RANGE: &str = "fit_range";

/// Quellseite, gegen die geprüft wird.
#[derive(Debug, Clone, Default)]
pub struct Source {
    /// Seitentext mit zusammengefasstem Leerraum.
    text: String,
    /// Stellen vorhandener Links in `text`.
    links: Vec<Range<usize>>,
}

/// Vorhandene Links einer Quellseite.
#[derive(Debug, Clone)]
pub enum Links {
    /// Stellen im Seitentext (Bytes), aus dem gespeicherten HTML.
    Spans(Vec<Range<usize>>),
    /// Nur die Ankertexte: Ohne HTML ist nicht bekannt, welches Vorkommen verlinkt ist. Vorsichtshalber gilt jedes als verlinkt.
    Texts(BTreeSet<String>),
}

/// [`normalize`] mit den Stellen `spans` im Ergebnis.
fn normalize_spans(text: &str, spans: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    // Wortanfänge im Eingabetext und im Ergebnis.
    let mut words: Vec<(usize, usize, usize)> = Vec::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        let at = word.as_ptr() as usize - text.as_ptr() as usize;
        words.push((at, at + word.len(), out.len()));
        out.push_str(word);
    }
    let spans = spans
        .iter()
        .filter_map(|s| {
            let first = words.partition_point(|w| w.1 <= s.start);
            let last = words.partition_point(|w| w.0 < s.end);
            let (a, b) = (words.get(first)?, words.get(last.checked_sub(1)?)?);
            let start = a.2 + s.start.saturating_sub(a.0);
            let end = b.2 + s.end.min(b.1) - b.0;
            (start < end).then_some(start..end)
        })
        .collect();
    (out, spans)
}

impl Source {
    pub fn new(page_text: &str, links: &Links) -> Self {
        let (text, links) = match links {
            Links::Spans(spans) => normalize_spans(page_text, spans),
            Links::Texts(texts) => {
                let text = normalize(page_text);
                let spans = texts.iter().flat_map(|l| occurrences(&text, l)).collect();
                (text, spans)
            }
        };
        Self { text, links }
    }

    /// Liegt der Anker in diesem Satz ganz oder teilweise in einem vorhandenen Link? Kommt derselbe Satz mehrmals vor, genügt
    /// eine Stelle, an der der Anker frei ist.
    fn is_linked(&self, sentence: &str, anchor: &str) -> bool {
        occurrences(&self.text, sentence).all(|s| {
            occurrences(sentence, anchor).any(|a| {
                let (start, end) = (s.start + a.start, s.start + a.end);
                self.links.iter().any(|l| start < l.end && l.start < end)
            })
        })
    }
}

/// Liste nicht aussagekräftiger Ankertexte in der Vergleichsform von TECH-136.
pub fn non_descriptive(list: &[String]) -> BTreeSet<String> {
    list.iter().map(|t| phrase(t)).collect()
}

/// Bewertung einer schemagültigen Antwort.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Valid {
        sentence: String,
        anchor: String,
        fit: f64,
    },
    /// Das Modell fand keine Stelle.
    Abstained,
    /// Kennungen der Verstöße.
    Invalid(Vec<&'static str>),
}

/// Vorkommen von `needle` in `text`, die nicht mitten in einem Wort beginnen oder enden.
fn occurrences<'t>(text: &'t str, needle: &'t str) -> impl Iterator<Item = Range<usize>> + 't {
    let edge = |outer: Option<char>, inner: Option<char>| {
        !(outer.is_some_and(char::is_alphanumeric) && inner.is_some_and(char::is_alphanumeric))
    };
    text.match_indices(needle)
        .filter(move |(at, hit)| {
            !hit.is_empty()
                && edge(text[..*at].chars().next_back(), hit.chars().next())
                && edge(
                    text[at + hit.len()..].chars().next(),
                    hit.chars().next_back(),
                )
        })
        .map(|(at, hit)| at..at + hit.len())
}

fn contains(text: &str, needle: &str) -> bool {
    occurrences(text, needle).next().is_some()
}

/// Prüft eine Antwort `{"sentence", "anchor", "fit", "abstain"}`.
pub fn check(answer: &Value, source: &Source, non_descriptive: &BTreeSet<String>) -> Verdict {
    if answer["abstain"].as_bool() == Some(true) {
        return Verdict::Abstained;
    }
    let text = |key: &str| normalize(answer[key].as_str().unwrap_or_default());
    let (sentence, anchor) = (text("sentence"), text("anchor"));
    let fit = answer["fit"].as_f64().unwrap_or(f64::NAN);
    let mut violations = Vec::new();
    let known = contains(&source.text, &sentence);
    if !known {
        violations.push("sentence_not_in_source");
    }
    let words = anchor.split(' ').filter(|w| !w.is_empty()).count();
    if !(1..=MAX_ANCHOR_WORDS).contains(&words) {
        violations.push("anchor_words");
    }
    if !contains(&sentence, &anchor) {
        violations.push("anchor_not_in_sentence");
    } else if known && source.is_linked(&sentence, &anchor) {
        violations.push("anchor_already_linked");
    }
    if non_descriptive.contains(&phrase(&anchor)) {
        violations.push("anchor_not_descriptive");
    }
    if !(0.0..=1.0).contains(&fit) {
        violations.push(FIT_RANGE);
    }
    if violations.is_empty() {
        Verdict::Valid {
            sentence,
            anchor,
            fit,
        }
    } else {
        Verdict::Invalid(violations)
    }
}

/// Rückmeldung der Reparaturrunde: die Verstöße und die abgelehnte Antwort.
pub fn repair_feedback(answer: &Value, violations: &[&str]) -> String {
    let mut lines = vec!["Your previous answer was rejected by the local checks:".to_string()];
    for v in violations {
        lines.push(format!(
            "- {}",
            match *v {
                "sentence_not_in_source" =>
                    "the sentence does not appear in the source text word for word",
                "anchor_words" => "the anchor must have 1 to 8 words",
                "anchor_not_in_sentence" =>
                    "the anchor does not appear in the sentence word for word",
                "anchor_already_linked" => "the anchor is already part of a link in this sentence",
                "anchor_not_descriptive" => "the anchor is a generic phrase",
                _ => "\"fit\" must be a number from 0 to 1",
            }
        ));
    }
    let quoted =
        |key: &str, max| prompt_text::quoted(answer[key].as_str().unwrap_or_default(), max);
    lines.push(format!(
        "Rejected sentence: \"{}\". Rejected anchor: \"{}\".",
        quoted("sentence", 400),
        quoted("anchor", 100)
    ));
    lines.push("Choose again, or abstain if no sentence fits.".to_string());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEXT: &str = "Zelten am See\nWer im Frühling zeltet, braucht ein\n  dichtes Zelt.\n\nMehr dazu im Ratgeber für Schlafsäcke – hier klicken.";

    fn source(links: &[&str]) -> Source {
        Source::new(
            TEXT,
            &Links::Texts(links.iter().map(|l| (*l).to_string()).collect()),
        )
    }

    fn verdict(sentence: &str, anchor: &str, links: &[&str]) -> Verdict {
        let list = non_descriptive(&["Hier klicken".into(), "mehr".into()]);
        check(
            &json!({"sentence": sentence, "anchor": anchor, "fit": 0.8, "abstain": false}),
            &source(links),
            &list,
        )
    }

    fn invalid(of: &[&'static str]) -> Verdict {
        Verdict::Invalid(of.to_vec())
    }

    // spec: AI-091, AI-092
    #[test]
    fn the_sentence_is_kept_as_in_the_source_with_collapsed_whitespace() {
        let wanted = "Wer im Frühling zeltet, braucht ein dichtes Zelt.";
        for sent in [
            wanted,
            "Wer im Frühling zeltet,  braucht ein\n dichtes Zelt.",
        ] {
            assert_eq!(
                verdict(sent, "dichtes Zelt", &[]),
                Verdict::Valid {
                    sentence: wanted.into(),
                    anchor: "dichtes Zelt".into(),
                    fit: 0.8
                }
            );
        }
    }

    // spec: AI-091
    #[test]
    fn sentences_and_anchors_outside_the_text_are_rejected() {
        let s = "Wer im Frühling zeltet, braucht ein dichtes Zelt.";
        assert_eq!(
            verdict("Wer im Sommer zeltet, braucht ein Zelt.", "Zelt", &[]),
            invalid(&["sentence_not_in_source"])
        );
        assert_eq!(
            verdict(s, "wasserdichtes Zelt", &[]),
            invalid(&["anchor_not_in_sentence"])
        );
        // Mitten im Wort ist kein wörtliches Vorkommen.
        assert_eq!(
            verdict(s, "zelt", &[]),
            invalid(&["anchor_not_in_sentence"])
        );
        assert_eq!(
            verdict("", "", &[]),
            invalid(&[
                "sentence_not_in_source",
                "anchor_words",
                "anchor_not_in_sentence"
            ])
        );
        let long = "Wer im Frühling zeltet, braucht ein dichtes Zelt. Mehr";
        assert_eq!(verdict(long, long, &[]), invalid(&["anchor_words"]));
    }

    // spec: AI-091, TECH-136
    #[test]
    fn generic_anchors_and_existing_links_are_rejected() {
        let s = "Mehr dazu im Ratgeber für Schlafsäcke – hier klicken.";
        assert_eq!(
            verdict(s, "hier klicken.", &[]),
            invalid(&["anchor_not_descriptive"])
        );
        assert_eq!(
            verdict(s, "Ratgeber für Schlafsäcke", &["Schlafsäcke"]),
            invalid(&["anchor_already_linked"])
        );
        assert!(matches!(
            verdict(s, "Ratgeber für Schlafsäcke", &["Zelte", "hier klicken"]),
            Verdict::Valid { .. }
        ));
        assert_eq!(
            verdict(s, "Schlafsäcke", &[s]),
            invalid(&["anchor_already_linked"])
        );
    }

    /// `[…]` markiert Links.
    fn marked(text: &str) -> Source {
        let (mut plain, mut spans, mut start) = (String::new(), Vec::new(), 0);
        for c in text.chars() {
            match c {
                '[' => start = plain.len(),
                ']' => spans.push(start..plain.len()),
                c => plain.push(c),
            }
        }
        Source::new(&plain, &Links::Spans(spans))
    }

    // spec: AI-091
    // Es zählt der Satz: Dasselbe Wort ist im ersten verlinkt, im zweiten frei. Überlappt der Anker einen Link des Satzes nur
    // teilweise, ist er verbraucht; daneben ist er frei.
    #[test]
    fn only_links_inside_the_chosen_sentence_block_an_anchor() {
        let page =
            marked("Ein  [Zelt]\nschützt.\nJedes Zelt braucht [Heringe für\n Sand] und Schnüre.");
        let of = |sentence: &str, anchor: &str| {
            check(
                &json!({"sentence": sentence, "anchor": anchor, "fit": 0.8, "abstain": false}),
                &page,
                &BTreeSet::new(),
            )
        };
        let linked = invalid(&["anchor_already_linked"]);
        let (first, second) = (
            "Ein Zelt schützt.",
            "Jedes Zelt braucht Heringe für Sand und Schnüre.",
        );
        assert_eq!(of(first, "Zelt"), linked);
        assert_eq!(of(first, "Ein Zelt"), linked);
        assert!(matches!(of(second, "Jedes Zelt"), Verdict::Valid { .. }));
        for anchor in [
            "braucht Heringe",
            "Heringe",
            "Sand und Schnüre",
            "Heringe für Sand",
        ] {
            assert_eq!(of(second, anchor), linked, "{anchor}");
        }
        assert!(matches!(of(second, "und Schnüre"), Verdict::Valid { .. }));
        // Wortteile sind kein Anker.
        assert_eq!(of(second, "Hering"), invalid(&["anchor_not_in_sentence"]));
    }

    // spec: AI-091
    // Eine Passung außerhalb von 0 bis 1 wird nicht gekappt.
    #[test]
    fn a_fit_outside_zero_to_one_is_invalid() {
        let of = |fit: f64| {
            let answer = json!({"sentence": "Ein Zelt schützt.", "anchor": "Zelt", "fit": fit, "abstain": false});
            check(&answer, &marked("Ein Zelt schützt."), &BTreeSet::new())
        };
        for fit in [-0.01, 1.01, 85.0] {
            assert_eq!(of(fit), invalid(&[FIT_RANGE]));
        }
        for fit in [0.0, 1.0] {
            assert!(matches!(of(fit), Verdict::Valid { fit: f, .. } if f == fit));
        }
    }

    // spec: AI-091
    #[test]
    fn abstaining_is_no_violation_and_feedback_stays_on_its_lines() {
        let answer = json!({"sentence": "", "anchor": "", "fit": 0, "abstain": true});
        assert_eq!(
            check(&answer, &source(&[]), &BTreeSet::new()),
            Verdict::Abstained
        );
        let answer = json!({"sentence": "a\n\"b", "anchor": "x", "fit": 2, "abstain": false});
        let text = repair_feedback(&answer, &["fit_range"]);
        assert!(text.contains(r#"Rejected sentence: "a \"b"."#), "{text}");
    }
}
