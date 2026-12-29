//! „Frag den Crawl“ (08 AI-100 bis AI-104): Frage in natürlicher Sprache → eine SQL-Abfrage über die `q_`-Sichten.
//!
//! * [`ask`] sendet genau einen Request je Frage (Einwilligung, Budget, Cache und Protokoll wie jede KI-Aufgabe, `ask-sql`).
//!   Es führt nichts aus.
//! * [`converse`] verbindet Fragen und Ausführen: ohne „Vor Ausführung bestätigen“ läuft die Abfrage sofort, nach einem Fehler
//!   folgen höchstens [`AskOptions::rounds`] Korrekturrunden. Nach einer Ablehnung durch den Sandkasten läuft keine weitere
//!   Abfrage ohne Bestätigung.
//!
//! Die Ausführung selbst gibt der Aufrufer hinein; der Sandkasten liegt in `os_store::readonly_sql` (AI-102). Ergebniszeilen
//! gehen nie an das Modell.
mod outgoing;
mod prompt;
mod run;
mod schema;

use os_model::ai::AiStatus;
use os_model::budget::MicroUsd;
use os_store::readonly_sql::AiQueryError;
use os_store::StoreError;

pub use prompt::{answer_schema, PROMPT_VERSION};
pub use run::{ask, converse, converse_blocking, estimate_ask, valid_question};
pub use schema::{describe, sent_fields, SAMPLE_COLUMNS, TEMPLATE};

use crate::run::JobError;

/// Korrekturrunden: Standard und größter Wert (AI-104).
pub const ROUNDS: (u8, u8) = (1, 2);
/// Größte Länge einer Frage in Zeichen.
pub const MAX_QUESTION_CHARS: usize = 2_000;

/// Eine gescheiterte Abfrage, die das Modell korrigieren soll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedQuery {
    pub sql: String,
    pub error: AiQueryError,
}

/// Lässt sich `error` durch eine andere Abfrage beheben? Zeit- und Speichergrenze entscheidet der Nutzer (AI-104).
pub fn correctable(error: &AiQueryError) -> bool {
    matches!(error, AiQueryError::Sql(_) | AiQueryError::Rejected(_))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskOptions {
    /// „Beispielwerte mitsenden“ (Standard aus).
    pub samples: bool,
    /// „Vor Ausführung bestätigen“ (Standard an).
    pub confirm: bool,
    /// Korrekturrunden 0 bis 2.
    pub rounds: u8,
    /// Kosten über der Schwelle hat der Nutzer bestätigt (AI-012).
    pub cost_confirmed: bool,
}

impl Default for AskOptions {
    fn default() -> Self {
        Self {
            samples: false,
            confirm: true,
            rounds: ROUNDS.0,
            cost_confirmed: false,
        }
    }
}

/// Antwort des Modells. Die SQL ist nicht geprüft; das tut der Sandkasten beim Ausführen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskAnswer {
    pub sql: String,
    pub explanation: String,
    pub assumptions: Vec<String>,
    pub model: String,
    pub cost: MicroUsd,
    /// Aus dem Cache, ohne Request (AI-015).
    pub cached: bool,
}

/// Warum es keine Antwort gibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskError {
    /// Leere oder zu lange Frage.
    Question,
    /// Die Korrekturrunden sind verbraucht.
    RoundsUsed,
    /// Über der Bestätigungsschwelle; erwartete Kosten, `None` ohne bekannten Preis.
    NeedsConfirmation(Option<MicroUsd>),
    /// Status nach AI-020.
    Status(AiStatus),
    Job(JobError),
}

impl From<StoreError> for AskError {
    fn from(e: StoreError) -> Self {
        Self::Job(e.into())
    }
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Question => f.write_str("the question is empty or too long"),
            Self::RoundsUsed => f.write_str("no correction rounds left"),
            Self::NeedsConfirmation(_) => f.write_str("the cost needs confirmation"),
            Self::Status(status) => write!(f, "{status}"),
            Self::Job(e) => write!(f, "{e}"),
        }
    }
}

/// Eine Version der Abfrage im Verlauf; `error` ist gesetzt, wenn sie gescheitert ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub answer: AskAnswer,
    pub error: Option<AiQueryError>,
}

/// Verlauf einer Frage.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversation<T> {
    /// Abfragen dieses Aufrufs in Reihenfolge.
    pub attempts: Vec<Attempt>,
    /// Ergebnis der letzten Abfrage, wenn sie gelaufen ist.
    pub result: Option<T>,
    /// Die letzte Abfrage wartet auf „Ausführen“.
    pub waits: bool,
    /// Warum eine Korrektur keine Antwort brachte.
    pub stopped: Option<AskError>,
}
