//! Host-Pause bei Nichtantwort (CRAWL-149).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Ein Host, der nicht antwortet und deshalb pausiert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PausedHostDto {
    /// Hostname, mit Port, wenn die Adressen einen nennen.
    pub host: String,
    /// Sekunden ohne Antwort.
    pub since_s: u64,
    /// Sekunden bis zum nächsten Prüfabruf; `null` ohne automatische Wiederaufnahme oder während einer Prüfung.
    pub next_check_s: Option<u64>,
    /// Ein Prüfabruf läuft gerade.
    pub checking: bool,
    /// Zurückgestellte URLs.
    pub waiting: u64,
}

impl From<&os_model::PausedHost> for PausedHostDto {
    fn from(h: &os_model::PausedHost) -> Self {
        PausedHostDto {
            host: h.host.clone(),
            since_s: h.since_s,
            next_check_s: h.next_check_s,
            checking: h.checking,
            waiting: h.waiting,
        }
    }
}

/// Eingriff bei einem pausierten Host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum HostActionDto {
    /// „Jetzt prüfen“.
    Check,
    /// „Fortsetzen“.
    Resume,
    /// „Host aufgeben“.
    GiveUp,
}

/// Argumente von `crawl.hostAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HostActionArgs {
    /// Host wie in `PausedHostDto`.
    pub host: String,
    /// Eingriff.
    pub action: HostActionDto,
}
