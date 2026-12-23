//! Warum ein Lauf Seiten oder Antworten trotz Auftrag ohne Ergebnis ließ: Meldungen für die Oberfläche, deutsch und englisch.
use os_store::StoreError;

/// Ein Grund. Der technische Wortlaut (`detail`) ist für die Diagnose; er steht nie in der Meldung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunLoss {
    /// Der Text hat sich zwischen Vorbereiten und Senden geändert.
    TextChanged { pages: usize },
    /// Die Texte ließen sich vor dem Senden nicht lesen.
    NotRead { pages: usize, detail: String },
    /// Die Crawl-Datei nahm Ergebnisse nicht an.
    NotSaved { detail: String },
}

impl RunLoss {
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::TextChanged { .. } => None,
            Self::NotRead { detail, .. } | Self::NotSaved { detail } => Some(detail),
        }
    }

    /// SQLite meldet eine Sperre immer englisch („database is locked“, „database table is locked“).
    fn locked(&self) -> bool {
        self.detail().is_some_and(|d| d.contains("is locked"))
    }

    pub fn message_de(&self) -> String {
        let why = if self.locked() {
            " (die Crawl-Datei war gesperrt)"
        } else {
            ""
        };
        match self {
            Self::TextChanged { pages: 1 } => {
                "1 Seite nicht gesendet, weil sich ihr Text während des Laufs geändert hat".into()
            }
            Self::TextChanged { pages } => format!(
                "{pages} Seiten nicht gesendet, weil sich ihr Text während des Laufs geändert hat"
            ),
            Self::NotRead { pages: 1, .. } => format!("Text von 1 Seite nicht lesbar{why}"),
            Self::NotRead { pages, .. } => format!("Texte von {pages} Seiten nicht lesbar{why}"),
            Self::NotSaved { .. } => format!("Ergebnisse nicht gespeichert{why}"),
        }
    }

    pub fn message_en(&self) -> String {
        let why = if self.locked() {
            " (the crawl file was locked)"
        } else {
            ""
        };
        match self {
            Self::TextChanged { pages: 1 } => {
                "1 page not sent because its text changed during the run".into()
            }
            Self::TextChanged { pages } => {
                format!("{pages} pages not sent because their text changed during the run")
            }
            Self::NotRead { pages: 1, .. } => format!("text of 1 page could not be read{why}"),
            Self::NotRead { pages, .. } => format!("text of {pages} pages could not be read{why}"),
            Self::NotSaved { .. } => format!("results could not be saved{why}"),
        }
    }

    /// Diagnosezeile (deutsch) mit technischem Wortlaut.
    pub fn diagnostic_de(&self) -> String {
        match self.detail() {
            Some(detail) => format!("{}: {detail}", self.message_de()),
            None => self.message_de(),
        }
    }
}

impl From<StoreError> for RunLoss {
    fn from(e: StoreError) -> Self {
        Self::NotSaved {
            detail: e.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-180
    // Die Meldung ist übersetzt und enthält den deutschen Wortlaut von `StoreError` in keiner Sprache.
    #[test]
    fn messages_are_translated_and_keep_the_technical_text_apart() {
        let loss = RunLoss::from(StoreError::InvalidInput("database is locked".into()));
        assert_eq!(
            (loss.message_de().as_str(), loss.message_en().as_str()),
            (
                "Ergebnisse nicht gespeichert (die Crawl-Datei war gesperrt)",
                "results could not be saved (the crawl file was locked)"
            )
        );
        assert!(loss.diagnostic_de().contains("database is locked"));
        let other = RunLoss::NotRead {
            pages: 3,
            detail: "Datei beschädigt".into(),
        };
        assert_eq!(other.message_en(), "text of 3 pages could not be read");
    }
}
