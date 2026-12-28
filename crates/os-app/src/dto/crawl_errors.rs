//! „Fehler erneut prüfen“ (`crawl.errorRecheckPreview`, `crawl.errorRecheck`; CRAWL-131 und UI-114, Nachtrag 27.12.2026).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Verlinkende Seiten je Fehlerseite, die mit abgerufen werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum LinkingPages {
    /// Keine.
    None,
    /// Höchstens 10 (Standard).
    #[default]
    Ten,
    /// Höchstens 50.
    Fifty,
    /// Alle.
    All,
}

impl LinkingPages {
    /// Höchstzahl je Fehlerseite; `None` = alle.
    pub fn max(self) -> Option<u32> {
        match self {
            LinkingPages::None => Some(0),
            LinkingPages::Ten => Some(10),
            LinkingPages::Fifty => Some(50),
            LinkingPages::All => None,
        }
    }
}

/// Auswahl des Dialogs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ErrorRecheckArgs {
    /// Crawl, für den der Dialog offen ist; ist es nicht der Crawl der Sitzung, lehnt der Kern ab
    /// (`err-selection-other-crawl`), ohne etwas abzurufen.
    pub crawl_id: String,
    /// Fehlerseiten mit Statuscode 4xx.
    pub client_errors: bool,
    /// Fehlerseiten mit Statuscode 5xx.
    pub server_errors: bool,
    /// Fehlerseiten ohne Antwort.
    pub no_response: bool,
    /// Verlinkende Seiten je Fehlerseite.
    pub linking_pages: LinkingPages,
}

/// Zahlen für den Dialog. Die drei Gruppen zählen unabhängig von der Auswahl.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ErrorRecheckPreview {
    /// Fehlerseiten mit Statuscode 4xx.
    pub client_errors: u64,
    /// Fehlerseiten mit Statuscode 5xx.
    pub server_errors: u64,
    /// Fehlerseiten ohne Antwort.
    pub no_response: u64,
    /// URLs, die mit dieser Auswahl abgerufen werden (Fehlerseiten und verlinkende Seiten, jede einmal).
    pub urls: u64,
}

/// Zusammenfassung; `fixed + unlinked + failing == checked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ErrorRecheckResult {
    /// Geprüfte (abgerufene) Fehlerseiten.
    pub checked: u64,
    /// Behoben: Statuscode jetzt 2xx oder 3xx.
    pub fixed: u64,
    /// Weiterhin Fehler, aber nicht mehr verlinkt.
    pub unlinked: u64,
    /// Weiterhin Fehler.
    pub failing: u64,
    /// Geprüfte Fehlerseiten, bei denen wegen der Höchstzahl nicht alle verlinkenden Seiten abgerufen wurden.
    pub incomplete_links: u64,
    /// Nach einem Abbruch nicht geprüfte Fehlerseiten.
    pub unchecked: u64,
    /// Der Nutzer hat abgebrochen.
    pub cancelled: bool,
}
