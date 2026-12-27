//! Mitschnitt der gesendeten Requests für den Fragentester (AI-042). Nur während [`capture`] auf dem Thread des Testlaufs
//! aktiv; alle anderen Läufe halten nichts fest.
use std::cell::RefCell;

use serde_json::Value;

use crate::provider::Input;

/// Ein gesendeter Request: Körper und Antwort des Anbieters (ohne Header, also ohne Schlüssel).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Exchange {
    pub body: Value,
    /// `None`, wenn keine Antwort kam.
    pub reply: Option<String>,
}

/// Mitschnitt eines Eintrags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Capture {
    /// Textteil der Eingabe, wie ihn der Adapter bekommt; `None`, wenn nichts gesendet wurde.
    pub input: Option<String>,
    pub exchanges: Vec<Exchange>,
}

thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Capture)) {
    CAPTURE.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            f(c);
        }
    });
}

/// Beginnt einen Mitschnitt auf diesem Thread.
pub(super) fn start() {
    CAPTURE.with(|c| *c.borrow_mut() = Some(Capture::default()));
}

/// Beendet den Mitschnitt und liefert ihn.
pub(super) fn take() -> Capture {
    CAPTURE.with(|c| c.borrow_mut().take()).unwrap_or_default()
}

/// Eingabeteile unmittelbar vor dem Adapter.
pub(crate) fn input(parts: &[Input]) {
    with(|c| {
        let text: String = parts
            .iter()
            .filter_map(|p| match p {
                Input::Text { text } => Some(text.as_str()),
                Input::Image { .. } => None,
            })
            .collect();
        c.input = Some(text);
    });
}

/// Körper eines Requests unmittelbar vor dem Senden.
pub(crate) fn sent(body: &Value) {
    with(|c| {
        c.exchanges.push(Exchange {
            body: body.clone(),
            reply: None,
        });
    });
}

/// Körper der Antwort auf den zuletzt gesendeten Request.
pub(crate) fn reply(bytes: &[u8]) {
    with(|c| {
        if let Some(last) = c.exchanges.last_mut() {
            last.reply = Some(String::from_utf8_lossy(bytes).into_owned());
        }
    });
}
