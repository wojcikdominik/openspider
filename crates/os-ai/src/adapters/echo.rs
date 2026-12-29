//! Fehlermeldungen der Anbieter ohne Seiteninhalt (AI-014, Nachtrag 23.12.2026). [`hide_input`] ersetzt Stellen, die Text der
//! gesendeten Eingabe wiederholen, bevor der Fehler ausgewertet wird; [`shorten`] macht jede Meldung nach der Schwärzung der
//! Schlüssel einzeilig und begrenzt ihre Länge.
use std::collections::HashSet;

use serde_json::Value;

/// Ersatz für eine Stelle aus der Eingabe.
pub(crate) const HIDDEN: &str = "[…]";
/// So viele übereinstimmende Zeichen in Folge gelten als Wiederholung der Eingabe.
const MIN_RUN: usize = 20;
/// Höchstlänge einer Anbietermeldung in Zeichen.
const MAX_MESSAGE: usize = 300;
/// Von einem Bild (Base64) genügt der Anfang.
const MAX_IMAGE: usize = 4_096;
/// Mehr Zeichen einer Meldung werden nicht untersucht; [`shorten`] kürzt sie ohnehin.
const MAX_SCAN: usize = 16_384;

/// Felder eines Request-Körpers mit der Eingabe (alle Anbieter und Endpunkte).
const INPUT_FIELDS: [&str; 6] = [
    "input", "messages", "contents", "content", "requests", "prompt",
];
/// Felder innerhalb der Eingabe, die nur die Form beschreiben.
const FORM_FIELDS: [&str; 7] = [
    "type",
    "role",
    "model",
    "detail",
    "mimeType",
    "media_type",
    "taskType",
];

/// Ersetzt in den Meldungen einer Fehlerantwort (`message` und `error`) alles, was aus der Eingabe des Requests `sent` stammt.
/// Codes und Typen bleiben unverändert: Sie entscheiden über Wiederholung und Kontingent.
pub(crate) fn hide_input(mut reply: Value, sent: &Value) -> Value {
    let mut texts = Vec::new();
    for field in INPUT_FIELDS {
        if let Some(value) = sent.get(field) {
            collect(value, &mut texts);
        }
    }
    let echo = Echo::new(&texts);
    if !echo.0.is_empty() {
        clean(&mut reply, &echo);
    }
    reply
}

fn collect(value: &Value, out: &mut Vec<Vec<char>>) {
    match value {
        Value::String(text) => {
            let image = !text.contains(char::is_whitespace) && text.len() > MAX_IMAGE;
            let limit = if image { MAX_IMAGE } else { usize::MAX };
            out.push(folded(text, limit).0);
        }
        Value::Array(items) => items.iter().for_each(|v| collect(v, out)),
        Value::Object(map) => map
            .iter()
            .filter(|(k, _)| !FORM_FIELDS.contains(&k.as_str()))
            .for_each(|(_, v)| collect(v, out)),
        _ => {}
    }
}

fn clean(value: &mut Value, echo: &Echo) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                match value {
                    Value::String(text) if key == "message" || key == "error" => {
                        *text = echo.hide(text);
                    }
                    other => clean(other, echo),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| clean(v, echo)),
        _ => {}
    }
}

/// Text mit zusammengefassten Leerräumen, dazu je Zeichen seine Stelle (in Zeichen) im Original.
fn folded(text: &str, limit: usize) -> (Vec<char>, Vec<usize>) {
    let (mut chars, mut origin) = (Vec::new(), Vec::new());
    for (i, c) in text.chars().take(limit).enumerate() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c == ' ' && chars.last().is_none_or(|l| *l == ' ') {
            continue;
        }
        chars.push(c);
        origin.push(i);
    }
    while chars.last() == Some(&' ') {
        chars.pop();
        origin.pop();
    }
    (chars, origin)
}

/// Alle Abschnitte der Eingabe mit [`MIN_RUN`] Zeichen.
struct Echo<'a>(HashSet<&'a [char]>);

impl<'a> Echo<'a> {
    fn new(texts: &'a [Vec<char>]) -> Self {
        Self(texts.iter().flat_map(|t| t.windows(MIN_RUN)).collect())
    }

    fn hide(&self, text: &str) -> String {
        let (chars, origin) = folded(text, MAX_SCAN);
        let mut marked = vec![false; chars.len()];
        for (i, window) in chars.windows(MIN_RUN).enumerate() {
            if self.0.contains(window) {
                marked[i..i + MIN_RUN].fill(true);
            }
        }
        // Leerraum am Rand einer Stelle gehört zum Text des Anbieters.
        for i in 0..chars.len() {
            let edge = i == 0 || !marked[i - 1] || i + 1 == chars.len() || !marked[i + 1];
            if chars[i] == ' ' && edge {
                marked[i] = false;
            }
        }
        if !marked.contains(&true) {
            return text.chars().take(MAX_SCAN).collect();
        }
        let source: Vec<char> = text.chars().take(MAX_SCAN).collect();
        let mut out = String::new();
        let mut next = 0;
        let mut hidden = false;
        for (at, mark) in origin.into_iter().zip(marked) {
            if mark {
                if !hidden {
                    out.extend(&source[next..at]);
                    out.push_str(HIDDEN);
                }
                next = at + 1;
            } else if hidden {
                next = at;
            }
            hidden = mark;
        }
        out.extend(&source[next..]);
        out
    }
}

/// Meldung in einer Zeile, höchstens [`MAX_MESSAGE`] Zeichen.
pub(crate) fn shorten(message: &str) -> String {
    shorten_to(message, MAX_MESSAGE)
}

fn shorten_to(message: &str, max: usize) -> String {
    let line = message
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let start: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", start.trim_end())
}

/// Meldung mit einem Hinweis von OpenSpider am Ende, der beim Kürzen erhalten bleibt.
pub(crate) fn shorten_with_hint(message: &str, hint: &str) -> String {
    let hint = format!(" ({hint})");
    let max = MAX_MESSAGE.saturating_sub(hint.chars().count());
    shorten_to(message, max) + &hint
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hide(message: &str, input: &str) -> String {
        let body = hide_input(
            json!({"error": {"message": message, "code": "insufficient_quota"}}),
            &json!({"model": "anbieter/langer-modellname-4", "messages": [{"role": "user", "content": input}]}),
        );
        assert_eq!(body["error"]["code"], "insufficient_quota");
        body["error"]["message"].as_str().unwrap().to_string()
    }

    // spec: AI-014
    #[test]
    fn repeated_input_is_replaced_and_the_reason_stays() {
        let page =
            "Erste Zeile der Seite\n\n  mit   Umbruch und weiteren Worten. insufficient_quota";
        assert_eq!(
            hide(&format!("Bad input \"{page}\": too long"), page),
            "Bad input \"[…]\": too long"
        );
        // Ausschnitt mit anderem Leerraum.
        assert_eq!(
            hide("near 'der Seite mit Umbruch und' (400)", page),
            "near '[…]' (400)"
        );
        // Zwei Stellen, dazwischen Text des Anbieters.
        assert_eq!(
            hide(
                "A Erste Zeile der Seite mit B Umbruch und weiteren Worten C",
                page
            ),
            "A […] B […] C"
        );
    }

    // spec: AI-014
    #[test]
    fn fewer_than_twenty_characters_in_a_row_stay() {
        let page = "0123456789abcdefghij und weiter";
        assert_eq!(hide("x 0123456789abcdefghij y", page), "x […] y");
        assert_eq!(
            hide("x 0123456789abcdefghi y", page),
            "x 0123456789abcdefghi y"
        );
        let other = "Model anbieter/langer-modellname-4 does not exist";
        assert_eq!(hide(other, "Ein ganz anderer Seitentext ohne Bezug"), other);
        assert_eq!(hide(other, ""), other);
    }

    // spec: AI-014
    #[test]
    fn embedding_and_nested_inputs_are_found() {
        let page = "Seitentext mit mehr als sechzehn Zeichen";
        for sent in [
            json!({"input": [page, "zweiter Text"]}),
            json!({"requests": [{"model": "m", "content": {"parts": [{"text": page}]}}]}),
            json!({"contents": [{"parts": [{"text": page}]}]}),
        ] {
            let out = hide_input(json!({"error": format!("no: {page}")}), &sent);
            assert_eq!(out["error"], "no: […]");
        }
    }

    // spec: AI-014
    #[test]
    fn messages_are_one_line_with_at_most_300_characters() {
        let long = shorten(&"ä".repeat(301));
        assert_eq!(long.chars().count(), 300);
        assert!(long.ends_with('…'));
        assert_eq!(shorten(&"ä".repeat(300)), "ä".repeat(300));
        assert_eq!(shorten(" a\r\n\tb\u{0}c  d "), "a b c d");
        let hint = shorten_with_hint(&"ä".repeat(400), "Hinweis");
        assert_eq!(hint.chars().count(), 300);
        assert!(hint.ends_with("… (Hinweis)"), "{hint}");
    }
}
