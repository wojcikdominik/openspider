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
    #[error("{0}")]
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

fn failure_text(reason: &Option<FailReason>, message: &Option<String>) -> String {
    match (message, reason) {
        (Some(m), _) if !m.is_empty() => m.clone(),
        (_, Some(r)) => r.to_string(),
        _ => "ohne Angabe".into(),
    }
}
