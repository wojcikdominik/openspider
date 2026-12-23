//! Typen und Fehlercodes des Vertrags mit evnxt, Version 1 (`docs/spec/12-evnxt.md`, Abschnitt F).
//!
//! Reine Datentypen ohne HTTP und ohne Schlüssel: Der Client liegt in `os_integrations::evnxt`, Verlauf und Journal in
//! `os_store::registry::evnxt`. Unbekannte Felder werden überall ignoriert. evnxt ist bewusst keine `ApiKind`
//! (Abschnitt E, „Gestaltung“).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ids::CrawlId;
use crate::time::Timestamp;

/// Recht zum Senden (F2).
pub const SCOPE_CRAWL_WRITE: &str = "crawl:write";
/// Kennung des Standardumfangs (CLOUD-011).
pub const UPLOAD_SCOPE: &str = "evnxt";
/// Kodierung der übertragenen Datei (F2).
pub const UPLOAD_ENCODING: &str = "zstd";
/// Längste Wartezeit einer Drosselung, die noch als Wiederholung gilt (F7, `rate_limit_exceeded`).
pub const MAX_RETRY_WAIT: Duration = Duration::from_secs(3600);

/// Längste zulässige Kennung des Dienstes.
pub const MAX_ID_LEN: usize = 200;

/// Ob eine Kennung des Dienstes (`upload_id`, `website_id`) als ein Pfadabschnitt verwendet werden darf: sichtbares
/// ASCII ohne `/`, `\`, `?`, `#`, `%`, nicht `.` oder `..`, höchstens [`MAX_ID_LEN`] Zeichen. Kodieren genügt nicht:
/// URL-Parser entfernen Tabulatoren und Zeilenumbrüche und lösen Punktabschnitte danach auf (`.\t.` wird zu `..`).
pub fn is_valid_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..")
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'/' | b'\\' | b'?' | b'#' | b'%'))
}

/// Kennung aus einer Antwort als Text: Zeichenkette oder nicht negative ganze Zahl (dezimal; `35` und `"35"` sind
/// dieselbe). Alles andere und jede nach [`is_valid_id`] unzulässige Zeichenkette → `None`.
pub fn id_from_json(value: &Value) -> Option<String> {
    let id = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_u64()?.to_string(),
        _ => return None,
    };
    is_valid_id(&id).then_some(id)
}

/// Liest eine Kennung. Eine unzulässige wird zur leeren Zeichenkette, die [`is_valid_id`] ablehnt: So lässt der Client
/// bei einer Website nur diese aus, statt die ganze Antwort zu verlieren.
fn lenient_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(id_from_json(&Value::deserialize(d)?).unwrap_or_default())
}

fn lenient_optional_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    lenient_id(d).map(Some)
}

// ---------------------------------------------------------------------------------------------------------------
// F1

/// Antwort auf F1 `GET /api/v1/account`, tolerant gelesen (Abschnitt F1, „Tolerantes Lesen“): Ungültig ist sie nur,
/// wenn `websites` keine Liste ist; eine fehlende oder unzulässige Konto-ID bleibt leer, und der Client lehnt sie ab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountInfo {
    /// Das Konto (Workspace).
    pub account: Account,
    /// Rechte des Schlüssels; leer, wenn der Dienst keine nennt.
    pub scopes: Vec<String>,
    /// Lesbare Websites des Kontos.
    pub websites: Vec<Website>,
    /// Zahl der ausgelassenen Websites (unzulässige Kennung oder fehlerhafte Pflichtfelder); kein Feld des Dienstes.
    #[serde(skip)]
    pub skipped_websites: usize,
    /// Grenzen eines Uploads.
    pub uploads: UploadLimits,
}

impl<'de> Deserialize<'de> for AccountInfo {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        let list = value
            .get("websites")
            .and_then(Value::as_array)
            .ok_or_else(|| serde::de::Error::custom("websites ist keine Liste"))?;
        let websites: Vec<Website> = list
            .iter()
            .filter_map(|w| Website::deserialize(w).ok())
            .filter(|w| is_valid_id(&w.id) && !w.domain.trim().is_empty())
            .collect();
        let account = value.get("account").unwrap_or(&Value::Null);
        let limit = |name: &str| {
            value
                .get("uploads")
                .and_then(|u| u.get(name))
                .and_then(Value::as_u64)
                .unwrap_or(UploadLimits::UNREPORTED)
        };
        Ok(Self {
            account: Account {
                id: account.get("id").and_then(id_from_json).unwrap_or_default(),
                name: account
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            },
            scopes: value
                .get("scopes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect(),
            skipped_websites: list.len() - websites.len(),
            websites,
            uploads: UploadLimits {
                max_bytes: limit("max_bytes"),
                max_unpacked_bytes: limit("max_unpacked_bytes"),
                part_bytes: limit("part_bytes"),
            },
        })
    }
}

impl AccountInfo {
    /// Ob der Schlüssel senden darf (CLOUD-001).
    pub fn can_send(&self) -> bool {
        self.scopes.iter().any(|s| s == SCOPE_CRAWL_WRITE)
    }
}

/// Konto in evnxt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Stabile Kennung; beim Dienst eine Zahl, hier Text. Leer, wenn unzulässig (der Client lehnt sie ab).
    #[serde(default, deserialize_with = "lenient_id")]
    pub id: String,
    /// Name; darf leer sein, siehe [`Account::display_name`].
    pub name: String,
}

impl Account {
    /// Anzeigename: der Name in evnxt, bei leerem Namen die Konto-ID.
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

/// Website des Kontos. Paket und Kontingent hängen an ihr, nicht am Konto (CLOUD-003).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Website {
    /// Kennung; beim Dienst eine Zahl, hier Text. Leer, wenn unzulässig (der Client lässt die Website aus).
    #[serde(default, deserialize_with = "lenient_id")]
    pub id: String,
    /// Name in evnxt; darf leer sein, siehe [`Website::display_name`].
    #[serde(default, deserialize_with = "lenient_text")]
    pub name: Option<String>,
    /// Domain.
    pub domain: String,
    /// Ob Uploads freigeschaltet sind. Fehlt die Angabe, entscheidet die Anmeldung (`not_available`).
    #[serde(default = "allowed", deserialize_with = "allowed_unless_stated")]
    pub uploads_allowed: bool,
    /// Kontingent; `None`, wenn der Dienst keine oder keine lesbare Angabe zu Verbrauch und Grenze macht.
    #[serde(default, deserialize_with = "lenient_quota")]
    pub quota: Option<Quota>,
}

fn allowed() -> bool {
    true
}

fn allowed_unless_stated<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or(true))
}

fn lenient_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => Some(s),
        _ => None,
    })
}

/// Ohne lesbaren Verbrauch oder lesbare Grenze gibt es keine Angabe; eine unlesbare Einheit oder Erneuerung entfällt
/// für sich.
fn lenient_quota<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Quota>, D::Error> {
    let value = Value::deserialize(d)?;
    let number = |name: &str| value.get(name).and_then(Value::as_u64);
    let text = |name: &str| value.get(name).and_then(Value::as_str);
    let (Some(used), Some(limit)) = (number("used"), number("limit")) else {
        return Ok(None);
    };
    Ok(Some(Quota {
        used: Some(used),
        limit: Some(limit),
        unit: text("unit").map(str::to_string),
        renews_at: text("renews_at").and_then(|t| Timestamp::from_db(t).ok()),
    }))
}

impl Website {
    /// Anzeigename: der Name in evnxt, bei leerem Namen die Domain.
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(&self.domain)
    }

    /// Ob das gemeldete Kontingent verbraucht ist; ohne vollständige Angabe `false` (die Anmeldung entscheidet).
    pub fn quota_exhausted(&self) -> bool {
        self.quota
            .as_ref()
            .and_then(|q| Some(q.used? >= q.limit?))
            .unwrap_or(false)
    }
}

/// Einheit „Uploads pro Monat“; jede andere zeigt die App unverändert (CLOUD-003).
pub const UNIT_UPLOADS_PER_MONTH: &str = "uploads_per_month";

/// Kontingent; jedes Feld darf fehlen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    /// Verbraucht.
    #[serde(default)]
    pub used: Option<u64>,
    /// Verfügbar insgesamt.
    #[serde(default)]
    pub limit: Option<u64>,
    /// Einheit, z. B. [`UNIT_UPLOADS_PER_MONTH`].
    #[serde(default)]
    pub unit: Option<String>,
    /// Nächste Erneuerung.
    #[serde(default)]
    pub renews_at: Option<Timestamp>,
}

/// Technische Grenzen eines Uploads. Eine nicht gemeldete steht auf [`UploadLimits::UNREPORTED`] und begrenzt nichts;
/// zur Anzeige [`UploadLimits::reported`] verwenden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadLimits {
    /// Größte gepackte Datei in Bytes.
    pub max_bytes: u64,
    /// Größte entpackte Datei in Bytes.
    pub max_unpacked_bytes: u64,
    /// Teilgröße in Bytes; verbindlich ist die Angabe aus F2.
    pub part_bytes: u64,
}

impl UploadLimits {
    /// Wert einer Grenze, die der Dienst nicht oder unlesbar meldet.
    pub const UNREPORTED: u64 = u64::MAX;

    /// Die Grenze, wenn der Dienst sie gemeldet hat.
    pub fn reported(limit: u64) -> Option<u64> {
        (limit != Self::UNREPORTED).then_some(limit)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// F2

/// Wiederholungsschlüssel der Anmeldung (Header `Idempotency-Key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdempotencyKey(pub uuid::Uuid);

impl IdempotencyKey {
    /// Neuer, eindeutiger Schlüssel.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl std::fmt::Display for IdempotencyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.hyphenated())
    }
}

impl std::str::FromStr for IdempotencyKey {
    type Err = crate::ModelError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        uuid::Uuid::parse_str(s.trim())
            .map(Self)
            .map_err(|_| crate::ModelError::UnknownValue {
                kind: "IdempotencyKey",
                value: s.to_string(),
            })
    }
}

/// Anmeldung eines Uploads (F2). Größe und Prüfsumme gelten für die gepackte Datei.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadRequest {
    /// Immer [`UPLOAD_ENCODING`].
    pub encoding: String,
    /// Größe der entpackten Datei.
    pub unpacked_bytes: u64,
    /// Größe der gepackten Datei.
    pub size_bytes: u64,
    /// SHA-256 der gepackten Datei (hex, klein).
    pub sha256: String,
    /// Inhaltskennung (CLOUD-014).
    pub content_sha256: String,
    /// Immer [`UPLOAD_SCOPE`].
    pub scope: String,
    /// Angaben aus dem Manifest der Datei.
    pub manifest: UploadManifest,
}

/// Manifest-Angaben der Anmeldung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadManifest {
    /// `format` des Manifests (OUT-233).
    pub format: String,
    /// `read_api_version`.
    pub read_api_version: u32,
    /// `schema_version`.
    pub schema_version: u32,
    /// Version der sendenden App.
    pub app_version: String,
    /// Kennung des Crawls.
    pub crawl_id: CrawlId,
    /// Start-URL.
    pub start_url: String,
    /// Adresse am Ende der Weiterleitung der Start-URL, sonst `None` (wird als `null` gesendet).
    pub final_url: Option<String>,
    /// Beginn.
    pub started_at: Timestamp,
    /// Ende (`ended_at` des Manifests).
    pub finished_at: Timestamp,
    /// `urls_total`.
    pub url_count: u64,
    /// Zustand des Crawls, wie ihn das Manifest nennt (`Completed`).
    pub state: String,
}

/// Anzahl der Teile einer Datei.
pub fn part_count(size_bytes: u64, part_bytes: u64) -> u64 {
    size_bytes.div_ceil(part_bytes.max(1))
}

/// Lage des Teils `part` (ab 1) in der Datei als `(Beginn, Länge)`; `None` außerhalb.
pub fn part_range(size_bytes: u64, part_bytes: u64, part: u32) -> Option<(u64, u64)> {
    let start = u64::from(part.checked_sub(1)?).checked_mul(part_bytes)?;
    (start < size_bytes).then(|| (start, part_bytes.min(size_bytes - start)))
}

// ---------------------------------------------------------------------------------------------------------------
// F4, F5

/// Zeichenkette des Dienstes mit bekannten Werten; unbekannte bleiben als `Unknown` erhalten.
macro_rules! open_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident => $text:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
            /// Der App unbekannter Wert.
            Unknown(String),
        }

        impl $name {
            /// Alle bekannten Werte.
            pub const KNOWN: &'static [$name] = &[ $( $name::$variant ),+ ];

            /// Wert des Vertrags.
            pub fn as_str(&self) -> &str {
                match self {
                    $( $name::$variant => $text, )+
                    $name::Unknown(s) => s,
                }
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                match s {
                    $( $text => $name::$variant, )+
                    other => $name::Unknown(other.to_string()),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(Self::from(String::deserialize(d)?.as_str()))
            }
        }
    };
}

open_enum! {
    /// Zustand eines Uploads. Ein unbekannter gilt als „wird verarbeitet“ (CLOUD-013).
    pub enum UploadState {
        /// Angemeldet, noch nicht abgeschlossen.
        Announced => "announced",
        /// Abschluss bestätigt, „Wartet auf Auswertung“; kann Stunden dauern und ist kein Fehler.
        Received => "received",
        /// Wird verarbeitet.
        Processing => "processing",
        /// Auswertung bereit.
        Ready => "ready",
        /// Verarbeitung fehlgeschlagen.
        Failed => "failed",
        /// Vor dem Abschluss abgebrochen.
        Aborted => "aborted",
        /// Vor dem Abschluss verfallen.
        Expired => "expired",
    }
}

open_enum! {
    /// Grund bei `failed`. Einen unbekannten zeigt die App mit `message` an.
    pub enum FailReason {
        /// Quelltext oder Antwort-Header fehlen.
        SourceNotStored => "source_not_stored",
        /// Website passt nicht zur Datei.
        DomainMismatch => "domain_mismatch",
        /// Crawl nicht abgeschlossen.
        CrawlNotFinished => "crawl_not_finished",
        /// Datei nicht lesbar für evnxt.
        UnsupportedFile => "unsupported_file",
        /// Datei zu groß.
        TooLarge => "too_large",
        /// Prüfsumme falsch.
        ChecksumMismatch => "checksum_mismatch",
        /// Keine Seiten in der Datei.
        NoPages => "no_pages",
        /// Website nicht öffentlich.
        WebsiteNotPublic => "website_not_public",
        /// Verarbeitung gescheitert.
        ProcessingFailed => "processing_failed",
    }
}

impl UploadState {
    /// Endzustand: Danach fragt die App nicht mehr ab (CLOUD-013).
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Self::Ready | Self::Failed | Self::Aborted | Self::Expired
        )
    }

    /// Ob der Dienst den Abschluss bestätigt hat (CLOUD-012: Der Upload gilt als übertragen).
    pub fn is_transferred(&self) -> bool {
        !matches!(self, Self::Announced | Self::Aborted | Self::Expired)
    }
}

/// Zustandsantwort, gleich für F2 bis F6. Nach F2 sind `part_bytes` und `upload_id` immer gültig (der Client prüft das).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadStatus {
    /// Kennung des Uploads.
    #[serde(deserialize_with = "lenient_id")]
    pub upload_id: String,
    /// Website, zu der er gehört; beim Dienst eine Zahl.
    #[serde(default, deserialize_with = "lenient_optional_id")]
    pub website_id: Option<String>,
    /// Zustand.
    pub state: UploadState,
    /// Verbindliche Teilgröße in Bytes.
    #[serde(default)]
    pub part_bytes: Option<u64>,
    /// Anzahl der Teile.
    #[serde(default)]
    pub parts: Option<u64>,
    /// Bestätigte Teile (Nummern ab 1).
    #[serde(default, deserialize_with = "null_as_empty")]
    pub confirmed_parts: Vec<u32>,
    /// Nächster fehlender Teil. Die Reihenfolge ist frei.
    #[serde(default)]
    pub next_part: Option<u32>,
    /// Verfall des nicht abgeschlossenen Uploads.
    #[serde(default)]
    pub expires_at: Option<Timestamp>,
    /// Grund bei `failed`.
    #[serde(default)]
    pub reason: Option<FailReason>,
    /// Meldung des Dienstes dazu; vom Client bereinigt und gekürzt.
    #[serde(default)]
    pub message: Option<String>,
    /// Adresse der Auswertung bei `ready`; vor dem Öffnen nach CLOUD-013 zu prüfen.
    #[serde(default)]
    pub report_url: Option<String>,
}

fn null_as_empty<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

// ---------------------------------------------------------------------------------------------------------------
// F7

/// Fehlercode des Dienstes (F7 und die in F2 bis F6 genannten Codes).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// Schlüssel ungültig.
    Unauthenticated,
    /// Schlüssel widerrufen.
    KeyRevoked,
    /// Dem Schlüssel fehlt ein Recht.
    InsufficientScope,
    /// Kontingent verbraucht.
    QuotaExhausted,
    /// Drosselung.
    RateLimitExceeded,
    /// Eingabe abgelehnt.
    ValidationFailed,
    /// Website nicht für Uploads freigeschaltet.
    NotAvailable,
    /// Der Zustand des Uploads lässt die Anfrage nicht zu.
    InvalidState,
    /// Dienst vorübergehend nicht verfügbar.
    TemporarilyUnavailable,
    /// Nicht gefunden; Bedeutung je Endpunkt.
    NotFound,
    /// Datei zu groß.
    TooLarge,
    /// Inhalt schon vorhanden.
    AlreadyExists,
    /// Datei nicht lesbar für evnxt.
    UnsupportedFile,
    /// Quelltext oder Header fehlen.
    SourceNotStored,
    /// Crawl nicht abgeschlossen.
    CrawlNotFinished,
    /// Website passt nicht zur Start-URL.
    DomainMismatch,
    /// Gleicher Wiederholungsschlüssel, anderer Inhalt (F2).
    IdempotencyMismatch,
    /// Prüfsumme eines Teils falsch (F3).
    PartChecksumMismatch,
    /// Beim Abschluss fehlen Teile (F5).
    PartsMissing,
    /// Prüfsumme der Datei falsch (F5).
    ChecksumMismatch,
    /// Abbruch nach dem Abschluss (F6).
    AlreadyCompleted,
    /// Der App unbekannter Code; das Verhalten folgt dem Status.
    Unknown(String),
    /// Antwort ohne Fehlercode (z. B. von einem Zwischensystem); das Verhalten folgt dem Status.
    Missing,
}

impl ErrorCode {
    /// Alle benannten Codes des Vertrags.
    pub const KNOWN: &'static [ErrorCode] = &[
        Self::Unauthenticated,
        Self::KeyRevoked,
        Self::InsufficientScope,
        Self::QuotaExhausted,
        Self::RateLimitExceeded,
        Self::ValidationFailed,
        Self::NotAvailable,
        Self::InvalidState,
        Self::TemporarilyUnavailable,
        Self::NotFound,
        Self::TooLarge,
        Self::AlreadyExists,
        Self::UnsupportedFile,
        Self::SourceNotStored,
        Self::CrawlNotFinished,
        Self::DomainMismatch,
        Self::IdempotencyMismatch,
        Self::PartChecksumMismatch,
        Self::PartsMissing,
        Self::ChecksumMismatch,
        Self::AlreadyCompleted,
    ];

    /// Wert des Vertrags; leer bei [`ErrorCode::Missing`].
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unauthenticated => "unauthenticated",
            Self::KeyRevoked => "key_revoked",
            Self::InsufficientScope => "insufficient_scope",
            Self::QuotaExhausted => "quota_exhausted",
            Self::RateLimitExceeded => "rate_limit_exceeded",
            Self::ValidationFailed => "validation_failed",
            Self::NotAvailable => "not_available",
            Self::InvalidState => "invalid_state",
            Self::TemporarilyUnavailable => "temporarily_unavailable",
            Self::NotFound => "not_found",
            Self::TooLarge => "too_large",
            Self::AlreadyExists => "already_exists",
            Self::UnsupportedFile => "unsupported_file",
            Self::SourceNotStored => "source_not_stored",
            Self::CrawlNotFinished => "crawl_not_finished",
            Self::DomainMismatch => "domain_mismatch",
            Self::IdempotencyMismatch => "idempotency_mismatch",
            Self::PartChecksumMismatch => "part_checksum_mismatch",
            Self::PartsMissing => "parts_missing",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::AlreadyCompleted => "already_completed",
            Self::Unknown(s) => s,
            Self::Missing => "",
        }
    }
}

impl From<&str> for ErrorCode {
    fn from(s: &str) -> Self {
        if s.is_empty() {
            return Self::Missing;
        }
        Self::KNOWN
            .iter()
            .find(|c| c.as_str() == s)
            .cloned()
            .unwrap_or_else(|| Self::Unknown(s.to_string()))
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Endpunkt des Vertrags; bestimmt u. a. die Bedeutung von `not_found`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// F1.
    Account,
    /// F2.
    Announce,
    /// F3.
    Part,
    /// F4.
    Status,
    /// F5.
    Complete,
    /// F6.
    Abort,
}

/// Was der Ablauf nach einem Fehler tut (F7, CLOUD-012). Texte und Zählung der Versuche liegen beim Aufrufer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAction {
    /// Warten (Angabe des Dienstes oder Backoff nach INTEG-005) und wiederholen.
    Retry {
        /// Wartezeit laut `Retry-After`.
        after: Option<Duration>,
    },
    /// Teil erneut senden (höchstens fünfmal).
    ResendPart,
    /// `angehalten` bis zu diesem Zeitpunkt (Tageslimit).
    HaltFor(Duration),
    /// `angehalten` bis zum neuen Verbinden mit demselben Konto.
    HaltUntilReconnect,
    /// Dienst nicht verfügbar (404 auf F1).
    ServiceUnavailable,
    /// Upload verfallen oder unbekannt: neu anmelden bzw. „nicht mehr in evnxt“.
    UploadUnknown,
    /// Zustand über F4 abfragen und danach richten (`invalid_state`, `parts_missing`,
    /// `already_completed`).
    QueryStatus,
    /// Auf den vorhandenen Upload verweisen (CLOUD-014).
    UseExisting,
    /// Kontingent verbraucht: Meldung, keine Wiederholung.
    QuotaExhausted,
    /// Websites neu laden (CLOUD-010): passt nicht oder ist unbekannt.
    ReloadWebsites,
    /// Endgültige Ablehnung mit Meldung.
    Reject,
}

/// Fehlerantwort des Dienstes. Texte sind bereits bereinigt (ohne Schlüssel, gekürzt); [`ErrorCode`] entscheidet.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceError {
    /// Endpunkt der Anfrage.
    pub endpoint: Endpoint,
    /// HTTP-Status.
    pub status: u16,
    /// Fehlercode.
    pub code: ErrorCode,
    /// Meldung des Dienstes als reiner Text; leer, wenn keine kam.
    pub message: String,
    /// Zusatzwerte aus `error.fields`.
    pub fields: Map<String, Value>,
    /// Wartezeit aus `Retry-After`.
    pub retry_after: Option<Duration>,
}

impl ServiceError {
    /// Verhalten der App (F7, CLOUD-012).
    pub fn action(&self) -> ErrorAction {
        use ErrorCode as C;
        match &self.code {
            C::Unauthenticated | C::KeyRevoked | C::InsufficientScope => {
                ErrorAction::HaltUntilReconnect
            }
            C::QuotaExhausted => ErrorAction::QuotaExhausted,
            C::RateLimitExceeded => self.throttled(),
            C::NotFound => self.not_found(),
            C::AlreadyExists => ErrorAction::UseExisting,
            C::DomainMismatch => ErrorAction::ReloadWebsites,
            C::PartChecksumMismatch => ErrorAction::ResendPart,
            C::InvalidState | C::PartsMissing | C::AlreadyCompleted => ErrorAction::QueryStatus,
            C::TemporarilyUnavailable => ErrorAction::Retry {
                after: self.retry_after,
            },
            C::ValidationFailed
            | C::NotAvailable
            | C::TooLarge
            | C::UnsupportedFile
            | C::SourceNotStored
            | C::CrawlNotFinished
            | C::IdempotencyMismatch
            | C::ChecksumMismatch => ErrorAction::Reject,
            C::Unknown(_) | C::Missing if self.status >= 500 => ErrorAction::Retry {
                after: self.retry_after,
            },
            C::Unknown(_) => ErrorAction::Reject,
            // Ohne Code stammt die Antwort nicht vom Vertrag; es gilt die Tabelle aus CLOUD-012 nach Status.
            C::Missing => match self.status {
                401 | 403 => ErrorAction::HaltUntilReconnect,
                429 => self.throttled(),
                404 => self.not_found(),
                _ => ErrorAction::Reject,
            },
        }
    }

    /// 404 auf F2 kann auch „Dienst abgeschaltet“ heißen; das Neuladen der Websites (F1) klärt es.
    fn not_found(&self) -> ErrorAction {
        match self.endpoint {
            Endpoint::Account => ErrorAction::ServiceUnavailable,
            Endpoint::Announce => ErrorAction::ReloadWebsites,
            _ => ErrorAction::UploadUnknown,
        }
    }

    fn throttled(&self) -> ErrorAction {
        match self.retry_after {
            Some(wait) if wait > MAX_RETRY_WAIT => ErrorAction::HaltFor(wait),
            after => ErrorAction::Retry { after },
        }
    }

    /// Textwert aus `fields`.
    pub fn field_str(&self, name: &str) -> Option<&str> {
        self.fields.get(name).and_then(Value::as_str)
    }

    /// `renews_at` bei `quota_exhausted`.
    pub fn renews_at(&self) -> Option<Timestamp> {
        Timestamp::from_db(self.field_str("renews_at")?).ok()
    }

    /// `max_bytes` bei `too_large`.
    pub fn max_bytes(&self) -> Option<u64> {
        self.fields.get("max_bytes").and_then(Value::as_u64)
    }

    /// `expected_bytes` bei `validation_failed` wegen falscher Teilgröße oder Teilnummer.
    pub fn expected_bytes(&self) -> Option<u64> {
        self.fields.get("expected_bytes").and_then(Value::as_u64)
    }

    /// Zustand bei `invalid_state` bzw. des vorhandenen Uploads bei `already_exists`.
    pub fn state(&self) -> Option<UploadState> {
        self.field_str("state").map(UploadState::from)
    }

    /// `required_scope` bei `insufficient_scope`.
    pub fn required_scope(&self) -> Option<&str> {
        self.field_str("required_scope")
    }

    /// Auswertung des vorhandenen Uploads bei `already_exists`; `None`, solange er nicht `ready` ist. Vor dem Öffnen
    /// nach CLOUD-013 zu prüfen.
    pub fn report_url(&self) -> Option<&str> {
        self.field_str("report_url")
    }

    /// Verweis auf den vorhandenen Upload bei `already_exists` (Feld `upload_id`).
    pub fn existing_upload(&self) -> Option<&str> {
        self.field_str("upload_id")
    }
}

/// `<Status> <Meldung>` (CLOUD-001: `Fehler: <Code> <Meldung>`).
impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = if self.message.is_empty() {
            self.code.as_str()
        } else {
            &self.message
        };
        write!(f, "{} {text}", self.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(endpoint: Endpoint, status: u16, code: &str) -> ServiceError {
        ServiceError {
            endpoint,
            status,
            code: ErrorCode::from(code),
            message: String::new(),
            fields: Map::new(),
            retry_after: None,
        }
    }

    // spec: CLOUD-012
    #[test]
    fn known_codes_round_trip_and_unknown_ones_follow_the_status() {
        for code in ErrorCode::KNOWN {
            assert_eq!(&ErrorCode::from(code.as_str()), code);
            assert!(!matches!(code, ErrorCode::Unknown(_) | ErrorCode::Missing));
        }
        let new = |status| error(Endpoint::Part, status, "brand_new").action();
        assert_eq!(new(503), ErrorAction::Retry { after: None });
        assert_eq!(new(422), ErrorAction::Reject);
        assert_eq!(new(429), ErrorAction::Reject);
        let bare = |status| error(Endpoint::Part, status, "").action();
        assert_eq!(bare(502), ErrorAction::Retry { after: None });
        assert_eq!(bare(429), ErrorAction::Retry { after: None });
        assert_eq!(bare(401), ErrorAction::HaltUntilReconnect);
        assert_eq!(bare(400), ErrorAction::Reject);
        for code in ["", "not_found"] {
            for (endpoint, action) in [
                (Endpoint::Account, ErrorAction::ServiceUnavailable),
                (Endpoint::Announce, ErrorAction::ReloadWebsites),
                (Endpoint::Part, ErrorAction::UploadUnknown),
                (Endpoint::Status, ErrorAction::UploadUnknown),
                (Endpoint::Complete, ErrorAction::UploadUnknown),
                (Endpoint::Abort, ErrorAction::UploadUnknown),
            ] {
                assert_eq!(error(endpoint, 404, code).action(), action);
            }
        }
    }

    // spec: CLOUD-012
    #[test]
    fn ids_are_single_harmless_path_segments() {
        let longest = "a".repeat(MAX_ID_LEN);
        for ok in ["upl-0001", "a.b", "...", "A_b~c:1", longest.as_str()] {
            assert!(is_valid_id(ok), "{ok:?}");
        }
        let too_long = "a".repeat(MAX_ID_LEN + 1);
        for bad in [
            "",
            ".",
            "..",
            ".\t.",
            ".\n.",
            "\r..",
            "a b",
            "a/b",
            "a\\b",
            "a?b",
            "a#b",
            "%2e%2e",
            "ü",
            "a\u{0}",
            "a\u{7f}",
            too_long.as_str(),
        ] {
            assert!(!is_valid_id(bad), "{bad:?}");
        }
    }

    fn account(edit: impl FnOnce(&mut Value)) -> Result<AccountInfo, serde_json::Error> {
        let mut v = serde_json::json!({
            "account": {"id": 17, "name": "Muster"},
            "scopes": ["crawl:write"],
            "websites": [
                {"id": 35, "name": "A", "domain": "a.test", "uploads_allowed": true,
                 "quota": {"used": 1, "limit": 4, "unit": "uploads_per_month", "renews_at": "2027-01-01T00:00:00+01:00"}},
                {"id": 36, "name": "B", "domain": "b.test", "uploads_allowed": true}
            ],
            "uploads": {"max_bytes": 10, "max_unpacked_bytes": 20, "part_bytes": 5}
        });
        edit(&mut v);
        serde_json::from_value(v)
    }

    // spec: CLOUD-003
    #[test]
    fn an_unreadable_quota_is_no_statement() {
        let quota = |q: Value| {
            let info = account(|v| v["websites"][0]["quota"] = q).unwrap();
            assert_eq!((info.websites.len(), info.skipped_websites), (2, 0));
            info.websites[0].quota.clone()
        };
        let json = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        for bad in [
            "null",
            "[]",
            "\"viel\"",
            r#"{"used":1}"#,
            r#"{"limit":4}"#,
            r#"{"used":-1,"limit":4}"#,
            r#"{"used":1.5,"limit":4}"#,
            r#"{"used":"1","limit":4}"#,
            r#"{"used":1,"limit":null}"#,
        ] {
            assert_eq!(quota(json(bad)), None, "{bad}");
        }
        for renews in ["null", "5", "\"2027-01-01\"", "\"2027-01-01 00:00:00\""] {
            let q = quota(json(&format!(
                r#"{{"used":1,"limit":4,"unit":7,"renews_at":{renews}}}"#
            )))
            .unwrap();
            assert_eq!((q.used, q.limit), (Some(1), Some(4)), "{renews}");
            assert_eq!((q.unit, q.renews_at), (None, None), "{renews}");
        }
    }

    // spec: CLOUD-001
    #[test]
    fn a_broken_website_is_left_out_alone() {
        for (field, bad) in [
            ("id", Value::Null),
            ("domain", Value::Null),
            ("domain", serde_json::json!("")),
            ("domain", serde_json::json!(5)),
            ("uploads_allowed", serde_json::json!("ja")),
        ] {
            let info = account(|v| v["websites"][0][field] = bad.clone()).unwrap();
            assert_eq!(info.skipped_websites, 1, "{field} {bad}");
            assert_eq!(info.websites.len(), 1);
            assert_eq!(info.websites[0].id, "36");
        }
        let info = account(|v| v["websites"][0] = Value::Null).unwrap();
        assert_eq!((info.websites.len(), info.skipped_websites), (1, 1));
        // Kein Pflichtfeld: Name und nicht genannte Freischaltung.
        let info = account(|v| {
            v["websites"][0]["name"] = serde_json::json!(5);
            v["websites"][0]["uploads_allowed"] = Value::Null;
        })
        .unwrap();
        assert_eq!(info.skipped_websites, 0);
        assert_eq!(info.websites[0].display_name(), "a.test");
        assert!(info.websites[0].uploads_allowed);
    }

    // spec: CLOUD-001
    #[test]
    fn only_the_account_id_and_the_website_list_are_indispensable() {
        for name in [None, Some(Value::Null), Some(serde_json::json!(" "))] {
            let info = account(|v| match name {
                Some(n) => v["account"]["name"] = n,
                None => {
                    v["account"].as_object_mut().unwrap().remove("name");
                }
            })
            .unwrap();
            assert_eq!(info.account.display_name(), "17");
        }
        assert_eq!(account(|_| {}).unwrap().account.display_name(), "Muster");
        for scopes in [None, Some(Value::Null), Some(serde_json::json!([5]))] {
            let info = account(|v| match scopes {
                Some(s) => v["scopes"] = s,
                None => {
                    v.as_object_mut().unwrap().remove("scopes");
                }
            })
            .unwrap();
            assert!(info.scopes.is_empty() && !info.can_send());
        }
        let info =
            account(|v| v["uploads"] = serde_json::json!({"max_bytes": 10, "part_bytes": "5"}))
                .unwrap();
        let reported = [
            info.uploads.max_bytes,
            info.uploads.max_unpacked_bytes,
            info.uploads.part_bytes,
        ]
        .map(UploadLimits::reported);
        assert_eq!(reported, [Some(10), None, None]);
        assert!(account(|v| v["uploads"] = Value::Null).is_ok());

        for bad in [Value::Null, serde_json::json!({}), serde_json::json!("x")] {
            assert!(account(|v| v["websites"] = bad.clone()).is_err(), "{bad}");
        }
        assert!(account(|v| {
            v.as_object_mut().unwrap().remove("websites");
        })
        .is_err());
        // Ohne lesbare Konto-ID lehnt der Client ab.
        for bad in [Value::Null, serde_json::json!(1.5)] {
            let info = account(|v| v["account"]["id"] = bad).unwrap();
            assert!(!is_valid_id(&info.account.id));
        }
    }

    // spec: CLOUD-001
    #[test]
    fn ids_are_text_or_non_negative_integers() {
        for (json, id) in [
            ("35", Some("35")),
            ("\"35\"", Some("35")),
            ("0", Some("0")),
            ("18446744073709551615", Some("18446744073709551615")),
            ("\"a-1\"", Some("a-1")),
            ("3.5", None),
            ("35.0", None),
            ("1e3", None),
            ("-1", None),
            ("18446744073709551616", None),
            ("null", None),
            ("true", None),
            ("[35]", None),
            ("{}", None),
            ("\"\"", None),
            ("\"a/b\"", None),
        ] {
            let value: Value = serde_json::from_str(json).unwrap();
            assert_eq!(id_from_json(&value).as_deref(), id, "{json}");
            let website: Website =
                serde_json::from_str(&format!(r#"{{"id":{json},"domain":"example.org"}}"#))
                    .unwrap();
            assert_eq!(website.id, id.unwrap_or(""), "{json}");
            let status: UploadStatus = serde_json::from_str(&format!(
                r#"{{"upload_id":"u","website_id":{json},"state":"ready"}}"#
            ))
            .unwrap();
            assert_eq!(status.website_id.as_deref(), Some(id.unwrap_or("")));
        }
        let missing: UploadStatus =
            serde_json::from_str(r#"{"upload_id":"u","state":"ready"}"#).unwrap();
        assert_eq!(missing.website_id, None);
    }

    // spec: CLOUD-003
    #[test]
    fn a_website_without_a_name_is_shown_by_its_domain() {
        for (name, shown) in [
            ("", "xn--mller-kva.test"),
            ("  ", "xn--mller-kva.test"),
            ("Müller & Söhne", "Müller & Söhne"),
        ] {
            let site: Website = serde_json::from_value(
                serde_json::json!({"id": 35, "name": name, "domain": "xn--mller-kva.test"}),
            )
            .unwrap();
            assert_eq!(site.display_name(), shown);
        }
    }

    // spec: CLOUD-012
    #[test]
    fn long_throttling_halts_instead_of_waiting() {
        let mut e = error(Endpoint::Status, 429, "rate_limit_exceeded");
        e.retry_after = Some(Duration::from_secs(3600));
        assert_eq!(
            e.action(),
            ErrorAction::Retry {
                after: Some(Duration::from_secs(3600))
            }
        );
        e.retry_after = Some(Duration::from_secs(3601));
        assert_eq!(e.action(), ErrorAction::HaltFor(Duration::from_secs(3601)));
    }

    // spec: CLOUD-003
    #[test]
    fn quota_object_and_every_field_may_be_missing_or_null() {
        let parse = |rest: &str| {
            serde_json::from_str::<AccountInfo>(&format!(
                r#"{{"account":{{"id":"a","name":"A","neu":1}},"scopes":[],
                "websites":[{{"id":"w","domain":"example.org"{rest}}}],
                "uploads":{{"max_bytes":1,"max_unpacked_bytes":2,"part_bytes":3}}}}"#
            ))
            .map(|mut a| a.websites.remove(0))
            .unwrap()
        };
        let bare = parse("");
        assert_eq!((&bare.quota, &bare.name), (&None, &None));
        assert!(bare.uploads_allowed && !bare.quota_exhausted());
        assert!(!parse(r#","uploads_allowed":false"#).uploads_allowed);
        assert_eq!(parse(r#","quota":null"#).quota, None);
        assert_eq!(parse(r#","quota":{}"#).quota, None);
        let q = parse(
            r#","quota":{"used":5,"limit":5,"unit":"seiten_je_woche","renews_at":"2027-01-01T00:00:00+01:00"}"#,
        );
        assert!(q.quota_exhausted());
        let q = q.quota.unwrap();
        assert_eq!(q.unit.as_deref(), Some("seiten_je_woche"));
        assert_eq!(q.renews_at.unwrap().to_db(), "2026-12-31T23:00:00.000Z");
        assert!(!parse(r#","quota":{"used":5}"#).quota_exhausted());
    }

    // spec: CLOUD-013
    #[test]
    fn unknown_upload_states_are_kept_and_polled_further() {
        let s: UploadStatus = serde_json::from_str(
            r#"{"upload_id":"u","state":"queued","reason":"mondphase","confirmed_parts":null,"extra":[1]}"#,
        )
        .unwrap();
        assert_eq!(s.reason, Some(FailReason::Unknown("mondphase".into())));
        for reason in FailReason::KNOWN {
            assert_eq!(&FailReason::from(reason.as_str()), reason);
        }
        assert_eq!(s.state, UploadState::Unknown("queued".into()));
        assert!(!s.state.is_final());
        assert!(s.state.is_transferred());
        assert_eq!(serde_json::to_value(&s).unwrap()["state"], "queued");
        for state in ["announced", "received", "processing"] {
            assert!(!UploadState::from(state).is_final());
        }
        for state in ["ready", "failed", "aborted", "expired"] {
            assert!(UploadState::from(state).is_final());
        }
    }

    // spec: CLOUD-012
    #[test]
    fn parts_count_from_one_and_only_the_last_is_shorter() {
        assert_eq!(part_count(10, 4), 3);
        assert_eq!(part_count(8, 4), 2);
        assert_eq!(part_range(10, 4, 0), None);
        assert_eq!(part_range(10, 4, 1), Some((0, 4)));
        assert_eq!(part_range(10, 4, 3), Some((8, 2)));
        assert_eq!(part_range(10, 4, 4), None);
        assert_eq!(part_range(8, 4, 3), None);
    }
}
