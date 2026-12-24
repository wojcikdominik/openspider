//! evnxt-Konto und „An die Cloud senden“ (`evnxt.*`, 12-evnxt.md, CLOUD-001 … 003, 010 … 014, 017, 018).
//!
//! Zustände und Gründe sind feste Codes; Fehler kommen wie überall als [`CmdError`] (`messageKey` = `err-evnxt-<code>`, der
//! Code unverändert in `args.code`). Texte des Dienstes sind englisch und stehen immer getrennt in `args.message`; die
//! Oberfläche zeigt sie nur bei `err-evnxt-rejected` und bei einem unbekannten `args.reason`. Kein Typ hat ein Feld, in dem der Kontoschlüssel zurückkäme.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::crawl::{StartRequest, StartScope};
use super::error::CmdError;

// ---------------------------------------------------------------------------------------------------------------
// Verbindung (CLOUD-001, CLOUD-003)

/// Argument von `evnxt.connect`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtConnectArgs {
    /// API-Schlüssel; nur Eingabe.
    pub key: String,
    /// „Schlüssel merken“ (INTEG-002), Standard an.
    #[serde(default)]
    pub remember: Option<bool>,
}

impl std::fmt::Debug for EvnxtConnectArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EvnxtConnectArgs")
            .field("remember", &self.remember)
            .finish_non_exhaustive()
    }
}

/// Status nach INTEG-001.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtConnectionState {
    /// Nicht verbunden.
    #[default]
    Disconnected,
    /// Verbinde….
    Connecting,
    /// Verbunden (`account.name`).
    Connected,
    /// Fehler; siehe `error`.
    Error,
}

/// Verbundenes Konto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtAccountDto {
    /// Kennung.
    pub id: String,
    /// Name; ist er in evnxt leer, die Kennung.
    pub name: String,
    /// Rechte des Schlüssels.
    pub scopes: Vec<String>,
    /// Der Schlüssel erlaubt das Senden (`crawl:write`).
    pub can_send: bool,
}

/// Kontingent einer Website, wie der Dienst es meldet; jedes Feld darf fehlen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtQuotaDto {
    /// Verbraucht.
    pub used: Option<u64>,
    /// Verfügbar insgesamt.
    pub limit: Option<u64>,
    /// Einheit; bekannt ist `uploads_per_month`, jede andere unverändert zeigen.
    pub unit: Option<String>,
    /// Nächste Erneuerung (ISO 8601 UTC).
    pub renews_at: Option<String>,
}

/// Website des Kontos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtWebsiteDto {
    /// Kennung.
    pub id: String,
    /// Name in evnxt; `null`, wenn er fehlt oder leer ist: dann die Domain zeigen.
    pub name: Option<String>,
    /// Domain.
    pub domain: String,
    /// Uploads sind freigeschaltet.
    pub uploads_allowed: bool,
    /// Kontingent; `null` = keine Angabe.
    pub quota: Option<EvnxtQuotaDto>,
}

/// Antwort von `evnxt.status`, `evnxt.connect` und `evnxt.refresh`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtStatus {
    /// Status der Anzeige.
    pub state: EvnxtConnectionState,
    /// Das Konto. Gesetzt, solange eine Verbindung besteht, auch im Status `error`: Danach richtet sich, ob die
    /// Einstiege zum Senden sichtbar sind (CLOUD-002).
    pub account: Option<EvnxtAccountDto>,
    /// Websites aus der letzten Antwort dieser Sitzung; `null` = noch nicht geladen (`evnxt.refresh`).
    pub websites: Option<Vec<EvnxtWebsiteDto>>,
    /// Grund bei `error`.
    pub error: Option<CmdError>,
    /// Der Schlüssel liegt nur in dieser Sitzung vor (nicht gemerkt oder Schlüsselbund nicht beschreibbar).
    pub session_only: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// Einwilligung (CLOUD-017)

/// Datenart, die gesendet wird; die Übersicht nennt jede.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtDataKind {
    /// Seitendaten.
    Pages,
    /// Links samt Ankertexten.
    Links,
    /// Canonicals.
    Canonicals,
    /// Sitemaps.
    Sitemaps,
    /// robots.txt der Website.
    RobotsFiles,
    /// Quelltext der Seiten.
    PageSource,
    /// Ausgewählte Antwort-Header.
    ResponseHeaders,
    /// Teile der Konfiguration.
    Configuration,
    /// Angaben zum Crawl.
    CrawlFacts,
}

/// Antwort von `evnxt.consentStatus`: Datenflussübersicht und Stand der Einwilligung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtConsentStatus {
    /// Konto, für das sie gilt; `null` ohne Verbindung.
    pub account_id: Option<String>,
    /// Version der Inhaltsliste.
    pub content_version: u32,
    /// Erteilt für dieses Konto und diese Version.
    pub granted: bool,
    /// Was gesendet wird.
    pub data_kinds: Vec<EvnxtDataKind>,
    /// Namen der Aufgaben mit eigener, gültiger Einwilligung für dieses Konto, auch ausgeschalteter: Sie senden nach dem
    /// Zurücknehmen weiter (CLOUD-015, Nachtrag Punkt 7).
    pub own_consent_tasks: Vec<String>,
}

/// Argument von `evnxt.consentGrant`: genau das, was die Übersicht gezeigt hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtConsentArgs {
    /// Konto.
    pub account_id: String,
    /// Version der Inhaltsliste.
    pub content_version: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// Senden (CLOUD-010, CLOUD-012)

/// Bestätigung, die der Nutzer bei jedem Senden eigens gibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtConfirmation {
    /// Der Crawl lief mit Anmeldung.
    Login,
    /// Private oder lokale Start-Adresse.
    PrivateAddress,
    /// Cookie-Wert der Website im Quelltext (erst nach dem Bau der Kopie bekannt).
    SiteCookies,
    /// Wert eines eigenen, harmlosen Request-Headers im Quelltext (erst nach dem Bau der Kopie bekannt).
    OwnHeaders,
}

/// Warum ein Crawl nicht sendbar ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtNotSendable {
    /// Listen-Crawl.
    ListMode,
    /// Keine Start-URL.
    NoStartUrl,
    /// Läuft.
    Running,
    /// Pausiert.
    Paused,
    /// Unterbrochen.
    Incomplete,
    /// Fehlgeschlagen.
    Failed,
    /// Ein anderer Vorgang führt die Datei gerade.
    Occupied,
    /// Quelltext nicht gespeichert.
    SourceNotStored,
    /// Speichern war an, aber es gab keine HTML-Seite.
    NoHtmlPages,
    /// Antwort-Header nicht gespeichert.
    HeadersNotStored,
}

/// Passende Website im Sendedialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtCandidateDto {
    /// Die Website.
    pub website: EvnxtWebsiteDto,
    /// Das Kontingent ist verbraucht und sperrt das Senden (nicht bei einem schon gezählten Crawl).
    pub quota_blocked: bool,
}

/// Antwort von `evnxt.prepare`: alles für den Sendedialog. Die Angaben zum Crawl kommen auch ohne Verbindung zum Dienst.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtSendPreview {
    /// Crawl.
    pub crawl_id: String,
    /// Name.
    pub name: String,
    /// Start-URL.
    pub start_url: Option<String>,
    /// Adresse am Ende der Weiterleitung der Start-URL.
    pub final_url: Option<String>,
    /// Beginn (ISO 8601 UTC).
    pub started_at: Option<String>,
    /// Ende (ISO 8601 UTC).
    pub ended_at: Option<String>,
    /// Gefundene URLs (`urls_total`).
    pub urls: u64,
    /// Davon gecrawlt (`urls_crawled`); nur diese wertet evnxt aus.
    pub urls_crawled: u64,
    /// Unvollständig (Grenze, „Stopp“, Einschränkungen): sendbar mit Hinweis.
    pub incomplete: bool,
    /// URLs mit sensiblen Query-Parametern (nur Hinweis).
    pub sensitive_urls: u64,
    /// Geschätzte Größe der Übertragung in Byte („ca.“).
    pub estimated_bytes: u64,
    /// `null` = sendbar.
    pub not_sendable: Option<EvnxtNotSendable>,
    /// „Als Cloud-Crawl neu starten…“ anbieten.
    pub offers_restart: bool,
    /// Bestätigungen, die beim Senden mitzugeben sind.
    pub confirmations: Vec<EvnxtConfirmation>,
    /// Konto aus der gerade geholten Antwort.
    pub account: Option<EvnxtAccountDto>,
    /// Größte gepackte Datei in Byte laut Dienst; `null`, wenn er keine Grenze meldet.
    pub max_bytes: Option<u64>,
    /// Passende Websites, längste Domain zuerst; leer = in evnxt anlegen.
    pub websites: Vec<EvnxtCandidateDto>,
    /// Vorausgewählte Website.
    pub preselected: Option<String>,
    /// Einwilligung liegt vor.
    pub consent_granted: bool,
    /// Warum Konto und Websites fehlen (Dienst nicht erreichbar, Schlüssel ungültig …).
    pub account_error: Option<CmdError>,
}

/// Argument mit einem Crawl.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtCrawlArgs {
    /// Crawl.
    pub crawl_id: String,
}

/// Argument von `evnxt.send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtSendArgs {
    /// Crawl.
    pub crawl_id: String,
    /// Konto, das der Dialog als Empfänger genannt hat.
    pub account_id: String,
    /// Website.
    pub website_id: String,
    /// Gegebene Bestätigungen.
    pub confirmed: Vec<EvnxtConfirmation>,
}

/// Argument von `evnxt.discard`: Verlauf und Stand gelten je Crawl und Website.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtDiscardArgs {
    /// Crawl.
    pub crawl_id: String,
    /// Website.
    pub website_id: String,
}

/// Argument von `evnxt.resume`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtResumeArgs {
    /// Crawl.
    pub crawl_id: String,
    /// Website.
    pub website_id: String,
    /// Bestätigungen für einen neuen Bau, falls die lokale Kopie fehlt oder verändert ist.
    #[serde(default)]
    pub confirmed: Option<Vec<EvnxtConfirmation>>,
}

/// Argument von `evnxt.answer`: Antwort auf `EvnxtSendDto.question`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtAnswerArgs {
    /// Crawl.
    pub crawl_id: String,
    /// `true` = trotzdem senden, `false` = abbrechen.
    pub send: bool,
}

/// Phase eines Vorgangs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtPhase {
    /// Vorprüfung.
    Preflight,
    /// Kopie.
    Copy,
    /// Prüfsumme.
    Checksum,
    /// Anmeldung.
    Announce,
    /// Übertragung.
    Transfer,
    /// Abschluss.
    Complete,
}

/// Warum ein Vorgang angehalten ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtHaltReason {
    /// Keine Verbindung.
    Connection,
    /// Drosselung.
    Throttled,
    /// Fehler des Dienstes.
    ServiceError,
    /// Dienst abgeschaltet.
    ServiceOff,
    /// Schlüssel ungültig oder widerrufen.
    KeyInvalid,
    /// Recht zum Senden fehlt.
    ScopeMissing,
}

/// Zustand `angehalten`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtHalt {
    /// Grund.
    pub reason: EvnxtHaltReason,
    /// Nächster Versuch (ISO 8601 UTC); `null` = erst nach neuem Verbinden mit demselben Konto.
    pub until: Option<String>,
}

/// Art eines Funds in der Kopie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtFindingKind {
    /// Zugangsdaten in einer Adresse.
    Userinfo,
    /// Bekanntes Geheimnis; `label` nennt die Herkunft.
    Secret,
    /// Cookie-Wert der Website.
    SiteCookie,
    /// Wert eines eigenen Request-Headers; `label` nennt den Header.
    OwnHeader,
}

/// Fundstelle; nie der Wert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtFinding {
    /// Art.
    pub kind: EvnxtFindingKind,
    /// Herkunft: Name der Integration bzw. des Profils, bei `ownHeader` der Name des Headers, bei `userinfo` die verweisende Seite.
    pub label: Option<String>,
    /// Tabelle.
    pub table: String,
    /// Spalte.
    pub column: String,
    /// Zeilen.
    pub count: u64,
}

/// Lage eines Vorgangs dieser Sitzung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtSendState {
    /// Läuft (auch wartend oder angehalten mit nächstem Versuch).
    Running,
    /// Übertragen.
    Sent,
    /// Unverändert: Verweis auf den vorhandenen Upload, nichts übertragen, nichts gezählt.
    AlreadyThere,
    /// Abgebrochen.
    Cancelled,
    /// Angehalten bis zu einem neuen Verbinden mit demselben Konto (`halted`, `error`); weiter mit `evnxt.resume`.
    Halted,
    /// Mit `error` beendet.
    Failed,
}

/// Ein Vorgang dieser Sitzung (laufend oder zuletzt beendet, höchstens einer je Crawl).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtSendDto {
    /// Crawl.
    pub crawl_id: String,
    /// Website, an die gesendet wird.
    pub website_id: String,
    /// Lage.
    pub state: EvnxtSendState,
    /// Phase.
    pub phase: EvnxtPhase,
    /// Erledigte Bytes der Phase.
    pub done_bytes: u64,
    /// Gesamtzahl der Phase, soweit bekannt.
    pub total_bytes: Option<u64>,
    /// Angehalten.
    pub halted: Option<EvnxtHalt>,
    /// Wartet auf eine andere Übertragung des Kontos oder eine belegte Crawl-Datei.
    pub waiting: bool,
    /// Offene Rückfrage zu Cookie- und Header-Werten im Quelltext (`evnxt.answer` gilt für alle); leer = keine.
    pub question: Vec<EvnxtFinding>,
    /// Fehler bei `failed` und `halted`.
    pub error: Option<CmdError>,
}

// ---------------------------------------------------------------------------------------------------------------
// Verlauf (CLOUD-013, CLOUD-014)

/// Anzeige in der Crawl-Verwaltung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EvnxtStanding {
    /// „Senden ausstehend“.
    Pending,
    /// „wird übertragen“.
    Transferring,
    /// „angehalten“.
    Halted,
    /// „Übertragen, wartet auf Auswertung“.
    Transferred,
    /// „wird verarbeitet“.
    Processing,
    /// „bereit“.
    Ready,
    /// „fehlgeschlagen“.
    Failed,
    /// „abgebrochen“.
    Aborted,
    /// „verfallen“.
    Expired,
    /// „nicht mehr in evnxt“.
    Gone,
}

/// Vermerk „Senden ausstehend“ (CLOUD-015, Nachtrag 22.12.2026).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtPendingDto {
    /// Zeitpunkt des Wunsches (ISO 8601 UTC).
    pub requested_at: String,
    /// Code des letzten Fehlers; `null` = unterbrochen.
    pub error_code: Option<String>,
}

/// Stand eines Crawls bei einer Website (`evnxt.uploads`); derselbe Crawl kann mehrfach vorkommen (CLOUD-013).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtUploadDto {
    /// Crawl.
    pub crawl_id: String,
    /// Anzeige.
    pub standing: EvnxtStanding,
    /// Kontoname des Uploads.
    pub account_name: Option<String>,
    /// Der Upload gehört zum verbundenen Konto.
    pub own_account: bool,
    /// Website-ID; bei einem Vermerk aus der CLI auch deren Angabe (Domain).
    pub website_id: String,
    /// Domain der Website.
    pub website_domain: Option<String>,
    /// Gesendet am (ISO 8601 UTC).
    pub sent_at: Option<String>,
    /// Zuletzt geändert (ISO 8601 UTC).
    pub updated_at: Option<String>,
    /// Grund des Dienstes bei `failed` (F7), unverändert, auch wenn die App ihn nicht kennt.
    pub reason: Option<String>,
    /// Rohe Meldung des Dienstes zu `reason` (englisch, reiner Text, gekürzt); nur bei unbekanntem `reason` zeigen.
    pub message: Option<String>,
    /// Technische Ursache für Einzelheiten; der Grund für die Anzeige steht als Code in `pending.errorCode`.
    pub detail: Option<String>,
    /// „Senden fortsetzen“ ist möglich (`evnxt.resume`).
    pub can_resume: bool,
    /// „Verwerfen“ ist möglich (`evnxt.discard`).
    pub can_discard: bool,
    /// „In evnxt öffnen“ ist möglich (`evnxt.openReport`).
    pub has_report: bool,
    /// Eine frühere Auswertung ist noch erreichbar (`evnxt.openReport` mit `previous`).
    pub has_previous_report: bool,
    /// Vermerk „Senden ausstehend“, auch neben einem früheren Upload.
    pub pending: Option<EvnxtPendingDto>,
}

/// Argument von `evnxt.openReport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtReportArgs {
    /// Crawl.
    pub crawl_id: String,
    /// Website.
    pub website_id: String,
    /// Die frühere Auswertung statt der jüngsten.
    #[serde(default)]
    pub previous: Option<bool>,
}

/// Antwort von `evnxt.discard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtDiscardResult {
    /// Der Dienst hatte den Abschluss schon bestätigt: Der Upload ist übertragen.
    pub already_transferred: bool,
}

/// Beitrag zum Tick; fehlt, solange sich nichts geändert hat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtTick {
    /// Steigt, wenn Verbindung, Einwilligung oder Verlauf neu zu lesen sind (`evnxt.status`, `evnxt.uploads`).
    pub version: u64,
    /// Vorgänge dieser Sitzung.
    pub sends: Vec<EvnxtSendDto>,
}

// ---------------------------------------------------------------------------------------------------------------
// Cloud-Crawl (CLOUD-018)

/// Argument von `crawl.start`: die bisherige Anfrage, dazu die Auswahl „Cloud-Crawl“.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct CrawlStartArgs {
    /// Quelle, Bereich, Profil.
    #[serde(flatten)]
    #[ts(flatten)]
    pub request: StartRequest,
    /// „Cloud-Crawl“: setzt die Einstellungen aus CLOUD-018 nur für diesen Crawl.
    #[serde(default)]
    pub cloud_crawl: Option<bool>,
    /// Konfiguration dieses gespeicherten Crawls verwenden („Als Cloud-Crawl neu starten…“) statt Profil bzw. Sitzung.
    #[serde(default)]
    pub config_from_crawl: Option<String>,
}

/// Argument von `evnxt.cloudCrawlPreview`; ohne Angaben gilt die Konfiguration, mit der das Fenster starten würde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtCloudCrawlArgs {
    /// Profil.
    #[serde(default)]
    pub profile: Option<String>,
    /// Gespeicherter Crawl, dessen Konfiguration gilt.
    #[serde(default)]
    pub config_from_crawl: Option<String>,
}

/// Einstellung, die „Cloud-Crawl“ für diesen Crawl ändert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EvnxtSettingChange {
    /// TOML-Pfad, z. B. `extraction.store_html`.
    pub path: String,
    /// Wert der gewählten Konfiguration.
    pub from: serde_json::Value,
    /// Wert für diesen Crawl.
    pub to: serde_json::Value,
}

/// Antwort von `evnxt.cloudCrawlPreview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct EvnxtCloudCrawlPreview {
    /// Nur die abweichenden Einstellungen.
    pub changes: Vec<EvnxtSettingChange>,
    /// `robots.mode` steht nicht auf „Respektieren“: Befunde zu robots.txt können fehlen.
    pub robots_not_respected: bool,
    /// Start-URL des alten Crawls (nur mit `configFromCrawl`).
    pub start_url: Option<String>,
    /// Bereich laut Konfiguration, für `crawl.start`.
    pub scope: StartScope,
}
