//! HTTP-Client für evnxt, Vertrag Version 1 (12-evnxt.md, Abschnitt F, F1 bis F7; CLOUD-001, CLOUD-012).
//!
//! Jede Methode sendet **genau eine** Anfrage und wiederholt nichts selbst; [`EvnxtError::action`] sagt dem Ablauf,
//! was zu tun ist. Ein fallen gelassenes Future bricht die Anfrage ab. Der Schlüssel steht nur im als vertraulich
//! markierten `Authorization`-Header; aus allen Texten des Dienstes wird er entfernt, bevor sie dieses Modul verlassen.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use os_ai::keys::{redact_key, ApiKeySecret};
use os_fetch::{SecretStore, SecretStoreMut};
use os_model::evnxt::{
    id_from_json, is_valid_id, AccountInfo, Endpoint, ErrorAction, ErrorCode, IdempotencyKey,
    ServiceError, UploadRequest, UploadState, UploadStatus,
};
use os_model::Timestamp;
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tokio::time::Instant;
use url::{Host, Url};

/// Feste Dienstadresse.
pub const PRODUCTION_BASE: &str = "https://evnxt.de";
/// Überschreibung der Dienstadresse nach INTEG-019 (nur Debug-/Testbuilds oder `--allow-api-override`).
pub const BASE_ENV: &str = "OPENSPIDER_API_BASE_EVNXT";
/// Konto des Schlüsselbund-Eintrags (Dienst `OpenSpider`, INTEG-002).
pub const SECRET_ID: &str = "evnxt";
/// Schlüssel für die CLI; hat Vorrang vor dem Schlüsselbund (wie OUT-201).
pub const KEY_ENV: &str = "OPENSPIDER_EVNXT_KEY";
/// Header mit der SHA-256 eines Teils (F3).
pub const PART_SHA_HEADER: &str = "X-Part-SHA256";

/// Längste übernommene Meldung des Dienstes in Zeichen.
const MAX_MESSAGE_CHARS: usize = 300;
/// Längste angenommene Adresse einer Auswertung in Bytes; eine längere gilt als nicht vorhanden.
const MAX_REPORT_URL: usize = 2048;
/// Größte gelesene Antwort.
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// Blockgröße beim Senden eines Teils; klein, damit auch eine langsame Leitung regelmäßig Fortschritt meldet.
const SEND_CHUNK: usize = 16 * 1024;

/// Der evnxt-Schlüssel; `Debug` zeigt ihn nie.
pub type EvnxtKey = ApiKeySecret;

/// Fehler einer Anfrage. Keine Variante enthält den Schlüssel.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EvnxtError {
    /// Kein Schlüssel vorhanden.
    #[error("evnxt ist nicht verbunden")]
    NotConnected,
    /// Der Schlüsselbund ist gesperrt oder nicht verfügbar.
    #[error("Schlüsselbund nicht verfügbar")]
    SecretStore,
    /// Der Schlüssel enthält Zeichen, die in keinem Header stehen dürfen.
    #[error("Der Schlüssel enthält ungültige Zeichen")]
    InvalidKey,
    /// Dienstadresse nicht zulässig (nur `https`, außer Loopback).
    #[error("Unzulässige Dienstadresse")]
    InvalidAddress,
    /// Netzwerkeinstellungen (Proxy, Zertifikate, Auflösung) nicht nutzbar.
    #[error("Netzwerkclient nicht verfügbar")]
    Network,
    /// Keine Antwort innerhalb des Zeitlimits.
    #[error("Zeitüberschreitung nach {0} s")]
    Timeout(u64),
    /// Beim Senden eines Teils floss zu lange kein Byte.
    #[error("Übertragung steht seit {0} s")]
    Stalled(u64),
    /// Verbindung nicht zustande gekommen oder abgebrochen.
    #[error("Verbindung zu evnxt fehlgeschlagen")]
    Connection,
    /// Weiterleitung; wird nie befolgt.
    #[error("{0} Weiterleitung abgelehnt")]
    Redirect(u16),
    /// Erfolgsantwort ohne die vereinbarte Form.
    #[error("Unerwartete Antwort von evnxt")]
    UnexpectedResponse,
    /// Lokale Kopie nicht lesbar oder kürzer als angemeldet.
    #[error("Lokale Kopie nicht lesbar")]
    LocalFile,
    /// Unzulässige Kennung des Aufrufers (`is_valid_id`); es wurde nichts gesendet.
    #[error("Ungültige Kennung")]
    InvalidId,
    /// Fehlerantwort des Dienstes.
    #[error("{0}")]
    Service(ServiceError),
}

impl EvnxtError {
    /// Was der Ablauf tut (CLOUD-012, F7).
    pub fn action(&self) -> ErrorAction {
        match self {
            Self::Timeout(_) | Self::Stalled(_) | Self::Connection => {
                ErrorAction::Retry { after: None }
            }
            Self::NotConnected | Self::SecretStore | Self::InvalidKey => {
                ErrorAction::HaltUntilReconnect
            }
            Self::Service(e) => e.action(),
            _ => ErrorAction::Reject,
        }
    }

    /// Fehlercode des Dienstes, falls es eine Fehlerantwort ist.
    pub fn code(&self) -> Option<&ErrorCode> {
        match self {
            Self::Service(e) => Some(&e.code),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüssel

/// Schlüssel im Schlüsselbund oder, ohne „Schlüssel merken“ bzw. bei gesperrtem Schlüsselbund, nur in dieser Sitzung.
pub struct EvnxtCredentials {
    store: Arc<dyn SecretStoreMut>,
    session: Mutex<Option<EvnxtKey>>,
}

impl EvnxtCredentials {
    /// Über dem Schlüsselbund bzw. dem Speicher-Store.
    pub fn new(store: Arc<dyn SecretStoreMut>) -> Self {
        Self {
            store,
            session: Mutex::default(),
        }
    }

    /// Legt den Schlüssel ab und ersetzt einen vorhandenen. `false`: Er gilt nur für diese Sitzung.
    pub fn connect(&self, key: EvnxtKey, remember: bool) -> Result<bool, EvnxtError> {
        let mut session = self.session.lock().unwrap_or_else(|p| p.into_inner());
        if remember && self.store.set(SECRET_ID, key.expose()).is_ok() {
            *session = None;
            return Ok(true);
        }
        *session = Some(key);
        if !remember {
            // Ein früher gemerkter Schlüssel darf nach einem Neustart nicht wieder auftauchen.
            self.store
                .delete(SECRET_ID)
                .map_err(|_| EvnxtError::SecretStore)?;
        }
        Ok(false)
    }

    /// „Trennen“: entfernt den Schlüssel aus Sitzung und Schlüsselbund.
    pub fn disconnect(&self) -> Result<(), EvnxtError> {
        *self.session.lock().unwrap_or_else(|p| p.into_inner()) = None;
        self.store
            .delete(SECRET_ID)
            .map_err(|_| EvnxtError::SecretStore)
    }

    /// Der verbundene Schlüssel.
    pub fn key(&self) -> Result<Option<EvnxtKey>, EvnxtError> {
        if let Some(key) = &*self.session.lock().unwrap_or_else(|p| p.into_inner()) {
            return Ok(Some(key.clone()));
        }
        stored_key(self.store.as_ref())
    }
}

/// Der Schlüssel aus dem Schlüsselbund.
pub fn stored_key(store: &dyn SecretStore) -> Result<Option<EvnxtKey>, EvnxtError> {
    Ok(store
        .try_get(SECRET_ID)
        .map_err(|_| EvnxtError::SecretStore)?
        .and_then(|v| EvnxtKey::new(&v)))
}

/// Der Schlüssel für CLI und geplante Läufe: [`KEY_ENV`] vor dem Schlüsselbund.
pub fn headless_key(store: &dyn SecretStore) -> Result<EvnxtKey, EvnxtError> {
    resolve_key(std::env::var(KEY_ENV).ok().as_deref(), store)
}

fn resolve_key(environment: Option<&str>, store: &dyn SecretStore) -> Result<EvnxtKey, EvnxtError> {
    match environment.and_then(EvnxtKey::new) {
        Some(key) => Ok(key),
        None => stored_key(store)?.ok_or(EvnxtError::NotConnected),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Dienstadresse

/// Wirksame Dienstadresse: [`PRODUCTION_BASE`], überschreibbar nur nach INTEG-019.
pub fn service_base(allow_override: bool) -> Result<Url, EvnxtError> {
    resolve_service_base(
        std::env::var(BASE_ENV).ok().as_deref(),
        cfg!(debug_assertions),
        allow_override,
    )
}

fn resolve_service_base(
    environment: Option<&str>,
    debug: bool,
    allow: bool,
) -> Result<Url, EvnxtError> {
    checked_base(&crate::http::resolve_base(
        None,
        environment,
        PRODUCTION_BASE,
        debug,
        allow,
    ))
}

/// Nur `https`, `http` allein für Loopback; ohne Zugangsdaten, Query und Fragment.
fn checked_base(address: &str) -> Result<Url, EvnxtError> {
    let url = Url::parse(address).map_err(|_| EvnxtError::InvalidAddress)?;
    let loopback = match url.host() {
        Some(Host::Domain(d)) => d == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    let scheme = url.scheme() == "https" || (url.scheme() == "http" && loopback);
    if !scheme
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(EvnxtError::InvalidAddress);
    }
    Ok(url)
}

// ---------------------------------------------------------------------------------------------------------------
// Client

/// Zeitlimits (CLOUD-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Gesamtdauer einer Anfrage ohne Crawl-Daten.
    pub request: Duration,
    /// Längste Zeit ohne Bytefluss beim Senden eines Teils.
    pub stall: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            request: Duration::from_secs(30),
            stall: Duration::from_secs(60),
        }
    }
}

/// Ein Teil der gepackten Datei auf der Platte. Lage und Länge liefert `os_model::evnxt::part_range`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePart {
    /// Die gepackte Datei.
    pub path: PathBuf,
    /// Beginn des Teils.
    pub offset: u64,
    /// Länge des Teils.
    pub len: u64,
}

/// Client für ein Konto. Klonen ist billig und teilt die Verbindungen.
#[derive(Clone)]
pub struct EvnxtClient {
    http: reqwest::Client,
    base: Url,
    key: EvnxtKey,
    authorization: HeaderValue,
    limits: Limits,
}

impl std::fmt::Debug for EvnxtClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EvnxtClient")
            .field("base", &self.base.as_str())
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl EvnxtClient {
    /// Client an der Dienstadresse. Proxy, Zertifikate und Host-Auflösung gelten wie für die übrigen Integrationen.
    /// Sendet nichts.
    pub fn new(ctx: &crate::ApiCtx, key: EvnxtKey) -> Result<Self, EvnxtError> {
        Self::at(ctx, key, service_base(ctx.allow_api_override)?)
    }

    /// Client an einer ausdrücklich gegebenen Adresse; dieselbe Freigabe nach INTEG-019 wie die Umgebungsvariable:
    /// Ohne sie gilt die feste Dienstadresse.
    pub fn with_base(ctx: &crate::ApiCtx, key: EvnxtKey, base: &str) -> Result<Self, EvnxtError> {
        let base =
            resolve_service_base(Some(base), cfg!(debug_assertions), ctx.allow_api_override)?;
        Self::at(ctx, key, base)
    }

    fn at(ctx: &crate::ApiCtx, key: EvnxtKey, base: Url) -> Result<Self, EvnxtError> {
        let mut authorization = HeaderValue::from_str(&format!("Bearer {}", key.expose()))
            .map_err(|_| EvnxtError::InvalidKey)?;
        authorization.set_sensitive(true);
        let http = crate::http::client_builder(
            &ctx.network,
            &ctx.cfg.network.resolve,
            cfg!(debug_assertions),
            ctx.allow_api_override,
            Some(ctx.secrets.as_ref()),
        )
        .and_then(|b| {
            b.redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| crate::ApiError::Transport(String::new()))
        })
        .map_err(|_| EvnxtError::Network)?;
        Ok(Self {
            http,
            base,
            key,
            authorization,
            limits: Limits::default(),
        })
    }

    /// Andere Zeitlimits (Tests).
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Dienstadresse, u. a. für die Prüfung von `report_url` (CLOUD-013).
    pub fn base(&self) -> &Url {
        &self.base
    }

    /// F1: Konto, Rechte, Websites mit Kontingent und Grenzen; zugleich der Test-Request beim Verbinden.
    /// Websites mit unzulässiger Kennung oder fehlerhaften Pflichtfeldern fehlen; ihre Zahl steht in `skipped_websites` und im Protokoll, ihr Wert nie.
    pub async fn account(&self) -> Result<AccountInfo, EvnxtError> {
        let request = self.request(Method::GET, &["account"])?;
        let info: AccountInfo = parse(self.exchange(Endpoint::Account, request).await?)?;
        if !is_valid_id(&info.account.id) {
            return Err(EvnxtError::UnexpectedResponse);
        }
        if info.skipped_websites > 0 {
            tracing::warn!(
                count = info.skipped_websites,
                "evnxt: unlesbare Websites ausgelassen"
            );
        }
        Ok(info)
    }

    /// F2: Upload anmelden. Mit demselben Schlüssel und demselben Inhalt gefahrlos wiederholbar; die Antwort nennt dann
    /// den aktuellen Zustand. `part_bytes` ist immer gesetzt und größer als 0.
    pub async fn announce(
        &self,
        website_id: &str,
        key: &IdempotencyKey,
        upload: &UploadRequest,
    ) -> Result<UploadStatus, EvnxtError> {
        let body = serde_json::to_vec(upload).map_err(|_| EvnxtError::InvalidId)?;
        let request = self
            .request(Method::POST, &["websites", website_id, "crawl-uploads"])?
            .header("Idempotency-Key", key.to_string())
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        let status = self.parse_status(self.exchange(Endpoint::Announce, request).await?)?;
        if status.part_bytes.unwrap_or(0) == 0 {
            return Err(EvnxtError::UnexpectedResponse);
        }
        Ok(status)
    }

    /// F3: einen Teil (ab 1) senden, blockweise von der Platte. Wiederholbar, Reihenfolge frei. `sent` erhält die Zahl der bisher an die
    /// Verbindung übergebenen Bytes dieses Teils.
    pub async fn upload_part(
        &self,
        upload_id: &str,
        part: u32,
        source: &FilePart,
        sent: impl Fn(u64) + Send + Sync + 'static,
    ) -> Result<UploadStatus, EvnxtError> {
        let request = self.request(
            Method::PUT,
            &["crawl-uploads", upload_id, "parts", &part.to_string()],
        )?;
        let sha = {
            let s = source.clone();
            tokio::task::spawn_blocking(move || {
                os_store::meta::sha256_range(&s.path, s.offset, s.len)
            })
            .await
            .map_err(|_| EvnxtError::LocalFile)?
            .map_err(|_| EvnxtError::LocalFile)?
        };
        let activity = Activity::new();
        let file_failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sent = Arc::new(sent);
        let progress = sent.clone();
        let body = file_body(source, activity.clone(), file_failed.clone(), move |n| {
            progress(n)
        });
        let request = request
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, source.len)
            .header(PART_SHA_HEADER, sha)
            .body(body);
        let limit = self.limits.stall;
        let result = with_stall_limit(
            self.send(Endpoint::Part, request, Some(&activity)),
            &activity,
            limit,
        )
        .await
        .unwrap_or(Err(EvnxtError::Stalled(limit.as_secs())));
        match result {
            Err(_) if file_failed.load(std::sync::atomic::Ordering::Acquire) => {
                Err(EvnxtError::LocalFile)
            }
            other => {
                let status = self.parse_status(other?)?;
                sent(source.len);
                Ok(status)
            }
        }
    }

    /// F4: Stand eines Uploads. Den Abstand von 30 s hält der Aufrufer ein.
    pub async fn status(&self, upload_id: &str) -> Result<UploadStatus, EvnxtError> {
        let request = self.request(Method::GET, &["crawl-uploads", upload_id])?;
        self.parse_status(self.exchange(Endpoint::Status, request).await?)
    }

    /// F5: Abschluss. Wiederholbar; danach liefert der Aufruf wieder den Zustand.
    pub async fn complete(&self, upload_id: &str) -> Result<UploadStatus, EvnxtError> {
        let request = self
            .request(Method::POST, &["crawl-uploads", upload_id, "complete"])?
            .header(CONTENT_LENGTH, 0);
        self.parse_status(self.exchange(Endpoint::Complete, request).await?)
    }

    /// F6: Abbruch vor dem Abschluss. Wiederholbar; nach dem Abschluss `already_completed`. Eine Bestätigung ohne Rumpf (204)
    /// gilt als abgebrochen.
    pub async fn abort(&self, upload_id: &str) -> Result<UploadStatus, EvnxtError> {
        let request = self.request(Method::DELETE, &["crawl-uploads", upload_id])?;
        let reply = self.exchange(Endpoint::Abort, request).await?;
        if reply.status == 204 {
            return Ok(UploadStatus {
                upload_id: upload_id.to_string(),
                website_id: None,
                state: UploadState::Aborted,
                part_bytes: None,
                parts: None,
                confirmed_parts: Vec::new(),
                next_part: None,
                expires_at: None,
                reason: None,
                message: None,
                report_url: None,
            });
        }
        self.parse_status(reply)
    }

    fn request(
        &self,
        method: Method,
        segments: &[&str],
    ) -> Result<reqwest::RequestBuilder, EvnxtError> {
        if !segments.iter().all(|s| is_valid_id(s)) {
            return Err(EvnxtError::InvalidId);
        }
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| EvnxtError::InvalidAddress)?
            .pop_if_empty()
            .extend(["api", "v1"])
            .extend(segments);
        Ok(self
            .http
            .request(method, url)
            .header(AUTHORIZATION, self.authorization.clone()))
    }

    /// Anfrage ohne Crawl-Daten: eine Gesamtdauer für Verbindung, Antwort und Rumpf.
    async fn exchange(
        &self,
        endpoint: Endpoint,
        request: reqwest::RequestBuilder,
    ) -> Result<Reply, EvnxtError> {
        let limit = self.limits.request;
        tokio::time::timeout(limit, self.send(endpoint, request, None))
            .await
            .unwrap_or(Err(EvnxtError::Timeout(limit.as_secs())))
    }

    /// Liefert eine Erfolgsantwort. Der Rumpf wird immer ganz gelesen: Eine abgerissene Antwort ist keine
    /// Bestätigung.
    async fn send(
        &self,
        endpoint: Endpoint,
        request: reqwest::RequestBuilder,
        activity: Option<&Activity>,
    ) -> Result<Reply, EvnxtError> {
        let response = request.send().await.map_err(|_| EvnxtError::Connection)?;
        let status = response.status();
        if status.is_redirection() {
            return Err(EvnxtError::Redirect(status.as_u16()));
        }
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| crate::http::retry_after(v, Timestamp::now_utc()));
        let mut body = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| EvnxtError::Connection)?;
            if let Some(a) = activity {
                a.touch();
            }
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(EvnxtError::UnexpectedResponse);
            }
            body.extend_from_slice(&chunk);
        }
        if status.is_success() {
            return Ok(Reply {
                status: status.as_u16(),
                body: self.without_key(body),
            });
        }
        Err(EvnxtError::Service(self.service_error(
            endpoint,
            status.as_u16(),
            retry_after,
            &body,
        )))
    }

    /// Zustandsantwort mit geprüften Kennungen; die Meldung wird wie eine Fehlermeldung bereinigt.
    fn parse_status(&self, reply: Reply) -> Result<UploadStatus, EvnxtError> {
        let mut status: UploadStatus = parse(reply)?;
        if !is_valid_id(&status.upload_id)
            || status
                .website_id
                .as_deref()
                .is_some_and(|w| !is_valid_id(w))
        {
            return Err(EvnxtError::UnexpectedResponse);
        }
        status.message = status.message.map(|m| self.plain_text(&m));
        status.report_url = status.report_url.filter(|u| self.usable_address(u));
        Ok(status)
    }

    /// Eine Adresse wird nie verändert: Ist sie zu lang, ungültig oder enthält sie den Schlüssel (auch schon maskiert),
    /// gilt sie als nicht vorhanden. Host und Schema prüft der Ablauf (CLOUD-013).
    fn usable_address(&self, address: &str) -> bool {
        address.len() <= MAX_REPORT_URL
            && !address.contains(|c: char| c.is_control() || c.is_whitespace())
            && !address.contains(self.key.expose())
            && !address.contains(&self.key.masked())
            && Url::parse(address).is_ok()
    }

    /// Entfernt den ganzen Schlüssel aus Texten einer Erfolgsantwort (z. B. dem Kontonamen). Teilstücke bleiben stehen:
    /// Kennungen dürfen dieselbe Vorsilbe tragen wie der Schlüssel.
    fn without_key(&self, body: Vec<u8>) -> Vec<u8> {
        let Ok(mut value) = serde_json::from_slice::<Value>(&body) else {
            return body;
        };
        map_strings(&mut value, &|s| {
            s.replace(self.key.expose(), &self.key.masked())
        });
        serde_json::to_vec(&value).unwrap_or(body)
    }

    fn service_error(
        &self,
        endpoint: Endpoint,
        status: u16,
        retry_after: Option<Duration>,
        body: &[u8],
    ) -> ServiceError {
        let value = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
        let error = value.get("error").unwrap_or(&Value::Null);
        let mut fields = error.get("fields").cloned().unwrap_or(Value::Null);
        // Der Verweis bei `already_exists` ist eine Kennung: unverändert oder gar nicht.
        let reference = fields
            .get("upload_id")
            .and_then(id_from_json)
            .filter(|id| !id.contains(self.key.expose()));
        let report_url = fields
            .get("report_url")
            .and_then(Value::as_str)
            .filter(|u| self.usable_address(u))
            .map(str::to_string);
        map_strings(&mut fields, &|s| self.plain_text(s));
        if let Some(map) = fields.as_object_mut() {
            if let Some(id) = map.get_mut("upload_id") {
                *id = reference.into();
            }
            if let Some(address) = map.get_mut("report_url") {
                *address = report_url.into();
            }
        }
        let text = |name: &str| error.get(name).and_then(Value::as_str).unwrap_or_default();
        ServiceError {
            endpoint,
            status,
            code: ErrorCode::from(self.plain_text(text("code")).as_str()),
            message: self.plain_text(text("message")),
            fields: match fields {
                Value::Object(map) => map,
                _ => Map::new(),
            },
            retry_after,
        }
    }

    /// Text des Dienstes: ohne Schlüssel, ohne Steuerzeichen, gekürzt. Erst bereinigen, dann kürzen.
    fn plain_text(&self, text: &str) -> String {
        // Die Suche kostet Textlänge mal Schlüssellänge; mehr als das Zehnfache der Anzeige wird nie gebraucht.
        let head: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_MESSAGE_CHARS * 10)
            .collect();
        redact_key(&head, self.key.expose())
            .chars()
            .take(MAX_MESSAGE_CHARS)
            .collect()
    }
}

/// Erfolgsantwort, Rumpf schon ohne Schlüssel.
struct Reply {
    status: u16,
    body: Vec<u8>,
}

/// `data` einer Erfolgsantwort.
fn parse<T: DeserializeOwned>(reply: Reply) -> Result<T, EvnxtError> {
    #[derive(serde::Deserialize)]
    struct Envelope<T> {
        data: T,
    }
    serde_json::from_slice::<Envelope<T>>(&reply.body)
        .map(|e| e.data)
        .map_err(|_| EvnxtError::UnexpectedResponse)
}

fn map_strings(value: &mut Value, map: &dyn Fn(&str) -> String) {
    match value {
        Value::String(s) => *s = map(s),
        Value::Array(items) => items.iter_mut().for_each(|v| map_strings(v, map)),
        Value::Object(fields) => {
            *fields = std::mem::take(fields)
                .into_iter()
                .map(|(k, mut v)| {
                    map_strings(&mut v, map);
                    (map(&k), v)
                })
                .collect();
        }
        _ => {}
    }
}

/// Zeitpunkt des letzten Byteflusses.
#[derive(Clone)]
struct Activity(Arc<Mutex<Instant>>);

impl Activity {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }
    fn touch(&self) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
    }
    fn last(&self) -> Instant {
        *self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Führt `future` aus, solange zwischen zwei Aktivitäten höchstens `limit` vergeht; sonst `None`.
async fn with_stall_limit<T>(
    future: impl std::future::Future<Output = T>,
    activity: &Activity,
    limit: Duration,
) -> Option<T> {
    tokio::pin!(future);
    loop {
        let deadline = activity.last() + limit;
        tokio::select! {
            biased;
            result = &mut future => return Some(result),
            () = tokio::time::sleep_until(deadline) => {
                if activity.last() + limit <= Instant::now() {
                    return None;
                }
            }
        }
    }
}

/// Rumpf eines Teils: Blöcke zu [`SEND_CHUNK`], erst gelesen, wenn die Verbindung sie abnimmt.
fn file_body(
    source: &FilePart,
    activity: Activity,
    failed: Arc<std::sync::atomic::AtomicBool>,
    sent: impl Fn(u64) + Send + Sync + 'static,
) -> reqwest::Body {
    struct Reader {
        file: Option<std::fs::File>,
        left: u64,
    }
    let start = Reader {
        file: None,
        left: source.len,
    };
    let (path, offset, len) = (source.path.clone(), source.offset, source.len);
    let stream = futures_util::stream::try_unfold(start, move |reader| {
        let path = path.clone();
        activity.touch();
        sent(len - reader.left);
        let failed = failed.clone();
        async move {
            if reader.left == 0 {
                return Ok(None);
            }
            tokio::task::spawn_blocking(move || read_chunk(&path, offset, reader.file, reader.left))
                .await
                .map_err(std::io::Error::other)
                .and_then(|r| r)
                .map(|(file, chunk)| {
                    let left = reader.left - chunk.len() as u64;
                    let next = Reader {
                        file: Some(file),
                        left,
                    };
                    Some((chunk, next))
                })
                .inspect_err(|_| failed.store(true, std::sync::atomic::Ordering::Release))
        }
    });
    reqwest::Body::wrap_stream(stream)
}

fn read_chunk(
    path: &Path,
    offset: u64,
    file: Option<std::fs::File>,
    left: u64,
) -> std::io::Result<(std::fs::File, Vec<u8>)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = match file {
        Some(file) => file,
        None => {
            let mut file = std::fs::File::open(path)?;
            file.seek(SeekFrom::Start(offset))?;
            file
        }
    };
    let mut chunk = vec![0; left.min(SEND_CHUNK as u64) as usize];
    file.read_exact(&mut chunk)?;
    Ok((file, chunk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_fetch::{MemorySecretStore, SecretBackend, SecretError};

    fn key(s: &str) -> EvnxtKey {
        EvnxtKey::new(s).unwrap()
    }

    // spec: CLOUD-001
    // spec: INTEG-019
    #[test]
    fn the_address_is_fixed_unless_released_and_never_plain_http_outside_loopback() {
        let other = Some("https://staging.example.test/evnxt/");
        assert_eq!(
            resolve_service_base(other, false, false).unwrap().as_str(),
            "https://evnxt.de/"
        );
        for (debug, allow) in [(true, false), (false, true)] {
            assert_eq!(
                resolve_service_base(other, debug, allow).unwrap().as_str(),
                "https://staging.example.test/evnxt/"
            );
        }
        assert_eq!(
            resolve_service_base(None, true, true).unwrap().as_str(),
            "https://evnxt.de/"
        );
        for ok in [
            "http://127.0.0.1:81/x",
            "http://[::1]:81",
            "http://localhost:81",
        ] {
            assert!(checked_base(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://evnxt.de",
            "http://127.0.0.1.example.test",
            "http://localhost.example.test",
            "http://10.0.0.1",
            "ftp://127.0.0.1",
            "https://user:pass@evnxt.de",
            "https://evnxt.de/?a=1",
            "https://evnxt.de/#a",
            "evnxt.de",
            "",
        ] {
            assert_eq!(checked_base(bad), Err(EvnxtError::InvalidAddress), "{bad}");
        }
    }

    struct Locked;
    impl SecretStore for Locked {
        fn get(&self, _: &str) -> Option<String> {
            None
        }
        fn try_get(&self, _: &str) -> Result<Option<String>, SecretError> {
            Err(SecretError::new("gesperrt"))
        }
    }
    impl SecretStoreMut for Locked {
        fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
            Err(SecretError::new("gesperrt"))
        }
        fn delete(&self, _: &str) -> Result<(), SecretError> {
            Err(SecretError::new("gesperrt"))
        }
        fn backend(&self) -> SecretBackend {
            SecretBackend::Memory
        }
    }

    // spec: CLOUD-001
    // spec: INTEG-002
    #[test]
    fn the_key_lives_under_account_evnxt_or_only_in_the_session() {
        let store = Arc::new(MemorySecretStore::new());
        let c = EvnxtCredentials::new(store.clone());
        assert_eq!(c.key().unwrap(), None);
        assert!(c.connect(key(" evx-eins-12345 "), true).unwrap());
        assert_eq!(store.get("evnxt").as_deref(), Some("evx-eins-12345"));
        assert_eq!(
            EvnxtCredentials::new(store.clone()).key().unwrap(),
            Some(key("evx-eins-12345"))
        );

        assert!(!c.connect(key("evx-zwei-12345"), false).unwrap());
        assert_eq!(c.key().unwrap(), Some(key("evx-zwei-12345")));
        assert_eq!(store.get("evnxt"), None, "nicht merken: nichts abgelegt");
        assert_eq!(EvnxtCredentials::new(store.clone()).key().unwrap(), None);

        c.connect(key("evx-drei-12345"), true).unwrap();
        assert_eq!(c.key().unwrap(), Some(key("evx-drei-12345")));
        c.disconnect().unwrap();
        assert_eq!(c.key().unwrap(), None);
        assert_eq!(store.get("evnxt"), None);

        let locked = EvnxtCredentials::new(Arc::new(Locked));
        assert_eq!(locked.key(), Err(EvnxtError::SecretStore));
        assert!(!locked.connect(key("evx-vier-12345"), true).unwrap());
        assert_eq!(locked.key().unwrap(), Some(key("evx-vier-12345")));
    }

    // spec: CLOUD-001
    // spec: OUT-201
    #[test]
    fn the_environment_key_wins_over_the_secret_store() {
        let store = MemorySecretStore::new();
        assert_eq!(resolve_key(None, &store), Err(EvnxtError::NotConnected));
        store.set(SECRET_ID, "aus-dem-bund");
        assert_eq!(resolve_key(None, &store).unwrap(), key("aus-dem-bund"));
        assert_eq!(
            resolve_key(Some("  "), &store).unwrap(),
            key("aus-dem-bund")
        );
        assert_eq!(
            resolve_key(Some("umgebung"), &Locked).unwrap(),
            key("umgebung")
        );
        assert_eq!(resolve_key(None, &Locked), Err(EvnxtError::SecretStore));
    }

    // Simulierte Zeit: 200 s mit stetigem Fluss gelingen, 60 s ohne Byte brechen ab.
    // spec: CLOUD-012
    #[tokio::test(start_paused = true)]
    async fn a_part_is_limited_by_silence_not_by_total_duration() {
        let limit = Limits::default().stall;
        assert_eq!(limit, Duration::from_secs(60));
        let activity = Activity::new();
        let slow = async {
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_secs(40)).await;
                activity.touch();
            }
        };
        assert!(with_stall_limit(slow, &activity, limit).await.is_some());

        let activity = Activity::new();
        let start = Instant::now();
        let stalled = async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            activity.touch();
            std::future::pending::<()>().await
        };
        assert!(with_stall_limit(stalled, &activity, limit).await.is_none());
        assert_eq!(start.elapsed(), Duration::from_secs(70));
    }
}
