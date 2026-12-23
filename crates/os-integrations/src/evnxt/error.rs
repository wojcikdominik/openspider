//! Fehler eines Vorgangs. Keine Variante enthält einen Schlüssel, ein Geheimnis oder Dateiinhalt.
use os_model::evnxt::{ErrorCode, FailReason};
use os_model::Timestamp;
use os_store::share::{NotSendable, ShareError};
use os_store::StoreError;

use super::{Confirmation, EvnxtError, Halt, HaltReason};

/// Warum ein Vorgang endete.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// Durch den Nutzer abgebrochen; alle Zwischendateien sind entfernt.
    #[error("abgebrochen")]
    Cancelled,
    /// `angehalten`: Kopie und Journal bleiben, `Evnxt::resume` setzt fort (vor der Anmeldung: neu senden).
    #[error("angehalten: {}", halt_text(.0))]
    Halted(Halt),
    /// Die Einwilligung fehlt oder wurde zurückgenommen (CLOUD-017).
    #[error("Einwilligung fehlt")]
    ConsentMissing,
    /// Eine eigene Bestätigung fehlt (CLOUD-010, CLOUD-011).
    #[error("Bestätigung fehlt")]
    ConfirmationMissing(Vec<Confirmation>),
    /// Dieser Crawl wird gerade gesendet, hier oder in einem anderen Prozess.
    #[error("Der Crawl wird bereits gesendet")]
    AlreadySending,
    /// Eine andere Übertragung desselben Kontos wurde innerhalb von `max_halt` nicht fertig.
    #[error("Für dieses evnxt-Konto läuft noch eine andere Übertragung")]
    AccountBusy,
    /// Es gibt nichts fortzusetzen.
    #[error("Kein angefangener Upload vorhanden")]
    NothingToResume,
    /// Verbunden ist ein anderes Konto.
    #[error("Es ist ein anderes evnxt-Konto verbunden")]
    OtherAccount,
    /// Dem Schlüssel fehlt `crawl:write`.
    #[error("Der Schlüssel erlaubt kein Senden")]
    ScopeMissing,
    /// Der Dienst ist abgeschaltet (404 auf F1).
    #[error("evnxt ist nicht verfügbar")]
    ServiceUnavailable,
    /// Das Konto kennt die Website nicht; Websites neu laden.
    #[error("Website in evnxt nicht gefunden")]
    WebsiteUnknown,
    /// Die Website passt nicht zur Start-URL; Websites neu laden.
    #[error("Die Website passt nicht zur Start-URL des Crawls")]
    WebsiteMismatch,
    /// `uploads_allowed = false` bzw. `not_available`.
    #[error("Für diese Website in evnxt nicht freigeschaltet")]
    WebsiteLocked,
    /// Kontingent verbraucht.
    #[error("Kontingent verbraucht")]
    QuotaExhausted {
        /// Zeitpunkt der Erneuerung, soweit gemeldet.
        renews_at: Option<Timestamp>,
    },
    /// Crawl nicht sendbar.
    #[error("Crawl ist nicht sendbar: {0}")]
    NotSendable(NotSendable),
    /// Zu wenig Speicherplatz; nichts wurde gebaut.
    #[error("Speicherplatz reicht nicht: benötigt {needed} Bytes, frei {free} Bytes")]
    NoSpace {
        /// Benötigt.
        needed: u64,
        /// Frei.
        free: u64,
    },
    /// Der Datenordner liegt in einem Sync-Dienst; dort entsteht keine Kopie.
    #[error("Der Datenordner liegt in {0}; dort wird keine Kopie angelegt")]
    SyncedFolder(&'static str),
    /// Kopie größer als die Grenze des Dienstes.
    #[error("Die Kopie ist zu groß: {size} Bytes, erlaubt {}", limit_text(.limit))]
    TooLarge {
        /// Größe.
        size: u64,
        /// Grenze.
        limit: Option<u64>,
    },
    /// Ein Eintrag im Schlüsselbund ist nicht lesbar; ohne ihn lässt sich die Kopie nicht prüfen.
    #[error("Schlüsselbund nicht lesbar: {0}")]
    SecretUnreadable(String),
    /// Kopie nicht gebaut oder vom Nachweis verweigert.
    #[error(transparent)]
    Copy(ShareError),
    /// Die lokale Kopie fehlt oder wurde verändert; neu senden.
    #[error("Die lokale Kopie fehlt oder wurde verändert")]
    CopyLost,
    /// Die Prüfsumme stimmt beim Dienst nicht; erneutes Senden ist möglich.
    #[error("Die Datei kam bei evnxt nicht unverändert an; bitte erneut senden")]
    ChecksumMismatch,
    /// Verarbeitung in evnxt gescheitert.
    #[error("In evnxt fehlgeschlagen: {}", failure_text(.reason, .message))]
    Failed {
        /// Grund.
        reason: Option<FailReason>,
        /// Meldung des Dienstes.
        message: Option<String>,
    },
    /// Der Upload ist beim Dienst wiederholt verfallen oder widersprüchlich.
    #[error("evnxt hat den Upload wiederholt nicht angenommen")]
    Unstable,
    /// Endgültige Ablehnung bzw. unerwartete Antwort.
    #[error("{}", request_text(.0))]
    Request(Box<EvnxtError>),
    /// Verwaltungsdaten oder Crawl-Datei nicht lesbar.
    #[error(transparent)]
    Store(StoreError),
    /// Dateifehler im Datenordner.
    #[error("Dateifehler im Datenordner: {0}")]
    Io(#[from] std::io::Error),
    /// Interner Fehler.
    #[error("Interner Fehler: {0}")]
    Internal(&'static str),
}

impl SendError {
    /// Stabiler Fehlercode, z. B. für `evnxt.error` (CLOUD-015): der Code des Dienstes (F7), sonst ein eigener.
    pub fn code(&self) -> &str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Halted(h) => match h.reason {
                HaltReason::Connection => "connection_failed",
                HaltReason::Throttled => "rate_limit_exceeded",
                HaltReason::ServiceError => "temporarily_unavailable",
                HaltReason::ServiceOff => "service_unavailable",
                HaltReason::KeyInvalid => "unauthenticated",
                HaltReason::ScopeMissing => "insufficient_scope",
            },
            Self::ConsentMissing => "consent_missing",
            Self::ConfirmationMissing(_) => "confirmation_missing",
            Self::AlreadySending => "already_sending",
            Self::AccountBusy => "account_busy",
            Self::NothingToResume => "nothing_to_resume",
            Self::OtherAccount => "other_account",
            Self::ScopeMissing => "insufficient_scope",
            Self::ServiceUnavailable => "service_unavailable",
            Self::WebsiteUnknown => "website_unknown",
            Self::WebsiteMismatch => "domain_mismatch",
            Self::WebsiteLocked => "not_available",
            Self::QuotaExhausted { .. } => "quota_exhausted",
            Self::NotSendable(
                NotSendable::SourceNotStored
                | NotSendable::HeadersNotStored
                | NotSendable::NoHtmlPages,
            ) => "source_not_stored",
            Self::NotSendable(NotSendable::Occupied) | Self::Copy(ShareError::Busy) => "file_busy",
            Self::NotSendable(_) => "crawl_not_finished",
            Self::NoSpace { .. } | Self::Copy(ShareError::DiskFull) => "disk_full",
            Self::SyncedFolder(_) => "synced_folder",
            Self::TooLarge { .. } => "too_large",
            Self::SecretUnreadable(_) => "secret_unreadable",
            Self::Copy(ShareError::Refused(_)) => "secrets_found",
            Self::Copy(_) => "copy_failed",
            Self::CopyLost => "copy_lost",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::Failed { reason, .. } => {
                reason.as_ref().map_or("processing_failed", |r| r.as_str())
            }
            Self::Unstable => "invalid_state",
            Self::Request(e) => match e.code() {
                Some(code) if *code != ErrorCode::Missing => code.as_str(),
                _ => "unexpected_response",
            },
            Self::Store(_) | Self::Io(_) => "storage_error",
            Self::Internal(_) => "internal_error",
        }
    }
}

impl From<ShareError> for SendError {
    fn from(e: ShareError) -> Self {
        match e {
            ShareError::Cancelled => Self::Cancelled,
            ShareError::NotSendable(reason) => Self::NotSendable(reason),
            other => Self::Copy(other),
        }
    }
}

impl From<StoreError> for SendError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<EvnxtError> for SendError {
    fn from(e: EvnxtError) -> Self {
        match (&e, e.code()) {
            (EvnxtError::LocalFile, _) => Self::CopyLost,
            (_, Some(ErrorCode::NotAvailable)) => Self::WebsiteLocked,
            (_, Some(ErrorCode::DomainMismatch)) => Self::WebsiteMismatch,
            (_, Some(ErrorCode::ChecksumMismatch)) => Self::ChecksumMismatch,
            _ => Self::Request(Box::new(e)),
        }
    }
}

fn halt_text(halt: &Halt) -> &'static str {
    match halt.reason {
        HaltReason::Connection => "keine Verbindung zu evnxt",
        HaltReason::Throttled => "zu viele Anfragen",
        HaltReason::ServiceError => "evnxt ist vorübergehend nicht verfügbar",
        HaltReason::ServiceOff => "evnxt ist nicht verfügbar",
        HaltReason::KeyInvalid => "der Schlüssel ist ungültig oder widerrufen",
        HaltReason::ScopeMissing => "der Schlüssel erlaubt kein Senden",
    }
}

fn limit_text(limit: &Option<u64>) -> String {
    limit.map_or_else(|| "weniger".into(), |n| format!("{n} Bytes"))
}

/// Zu jedem bekannten Grund ein eigener Text; die Meldung des Dienstes (derzeit nur Englisch) nur bei unbekannten (Abschnitt F).
fn failure_text(reason: &Option<FailReason>, message: &Option<String>) -> String {
    let known = reason.as_ref().and_then(|r| {
        Some(match r {
            FailReason::SourceNotStored => "Quelltext oder Antwort-Header fehlen",
            FailReason::DomainMismatch => "die Website passt nicht zur Start-URL",
            FailReason::CrawlNotFinished => "der Crawl ist nicht abgeschlossen",
            FailReason::UnsupportedFile => "evnxt kann diese Datei noch nicht lesen",
            FailReason::TooLarge => "die Datei ist zu groß",
            FailReason::ChecksumMismatch => "die Datei kam nicht unverändert an",
            FailReason::NoPages => "die Datei enthält keine Seiten",
            FailReason::WebsiteNotPublic => "die Website ist nicht öffentlich erreichbar",
            FailReason::ProcessingFailed => "die Verarbeitung ist gescheitert",
            FailReason::Unknown(_) => return None,
        })
    });
    match (known, message, reason) {
        (Some(text), _, _) => text.into(),
        (_, Some(m), _) if !m.is_empty() => m.clone(),
        (_, _, Some(r)) => r.to_string(),
        _ => "ohne Angabe".into(),
    }
}

/// Wie [`failure_text`] für den Fehlercode einer Ablehnung.
fn request_text(error: &EvnxtError) -> String {
    use ErrorCode as C;
    let own = match error.code() {
        None | Some(C::Unknown(_) | C::Missing) => return error.to_string(),
        Some(code) => match code {
            C::Unauthenticated | C::KeyRevoked => "der Schlüssel ist ungültig oder widerrufen",
            C::InsufficientScope => "der Schlüssel erlaubt kein Senden",
            C::QuotaExhausted => "Kontingent verbraucht",
            C::RateLimitExceeded => "zu viele Anfragen",
            C::ValidationFailed => "evnxt lehnt die Angaben zum Upload ab",
            C::NotAvailable => "Für diese Website in evnxt nicht freigeschaltet",
            C::TemporarilyUnavailable => "evnxt ist vorübergehend nicht verfügbar",
            C::NotFound => "in evnxt nicht gefunden",
            C::TooLarge => "die Datei ist zu groß",
            C::AlreadyExists => "der Inhalt ist in evnxt schon vorhanden",
            C::UnsupportedFile => "evnxt kann diese Datei noch nicht lesen",
            C::SourceNotStored => "Quelltext oder Antwort-Header fehlen",
            C::CrawlNotFinished => "der Crawl ist nicht abgeschlossen",
            C::DomainMismatch => "die Website passt nicht zur Start-URL",
            C::PartChecksumMismatch | C::ChecksumMismatch => {
                "die Datei kam bei evnxt nicht unverändert an"
            }
            C::InvalidState | C::IdempotencyMismatch | C::PartsMissing | C::AlreadyCompleted => {
                "der Stand des Uploads in evnxt lässt das nicht zu"
            }
            C::Unknown(_) | C::Missing => unreachable!("oben behandelt"),
        },
    };
    format!("Von evnxt abgelehnt: {own}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::evnxt::{Endpoint, ServiceError};

    // spec: CLOUD-012
    // spec: CLOUD-013
    #[test]
    fn known_reasons_and_codes_have_their_own_text_and_unknown_ones_the_message() {
        let english = "The crawl contains no page source";
        let failed = |reason| SendError::Failed {
            reason: Some(reason),
            message: Some(english.into()),
        };
        for reason in FailReason::KNOWN {
            let text = failed(reason.clone()).to_string();
            assert!(!text.contains(english), "{text}");
        }
        let text = failed(FailReason::Unknown("neu".into())).to_string();
        assert!(text.contains(english), "{text}");

        let rejected = |code: ErrorCode| {
            SendError::Request(Box::new(EvnxtError::Service(ServiceError {
                endpoint: Endpoint::Announce,
                status: 422,
                code,
                message: english.into(),
                fields: Default::default(),
                retry_after: None,
            })))
        };
        for code in ErrorCode::KNOWN {
            let text = rejected(code.clone()).to_string();
            assert!(!text.contains(english), "{text}");
        }
        let text = rejected(ErrorCode::Unknown("neu".into())).to_string();
        assert!(text.contains(english), "{text}");
    }
}
