//! Eigene, OpenAI-kompatible Endpunkte für alle KI-Funktionen (04 INTEG-161, Nachtrag 22.12.2026; 08 AI-001, AI-010,
//! AI-013, AI-018, AI-019, AI-021).
//!
//! * Hier: Prüfung der Definition, Ursprung, Modelle mit Fähigkeiten, Preiswahl und die Vorgaben je Endpunkt.
//! * [`net`]: Netzregel (`http` nur lokal, „Nur lokal“). Schlüssel: [`crate::keys::custom`]. Versand:
//!   [`crate::adapters::custom`]. „Verbinden“ und „Fähigkeiten prüfen“: [`probe`].
//!
//! Die Definition kommt ausschließlich aus den App-Einstellungen (`AiAppSettings::custom_endpoints`).
pub mod net;
pub mod probe;

use std::collections::BTreeSet;
use std::sync::Arc;

use os_model::config::{AiAppSettings, CustomBilling, CustomEndpoint, CustomModel, CUSTOM_PREFIX};
use reqwest::header::HeaderName;
use reqwest::Url;

use crate::adapters::custom::{CustomAdapter, CustomConfig};
use crate::catalog::{AvailableModel, Endpoint, ProviderState};
use crate::cost::{PriceSource, Rates};
use crate::keys::custom::CustomSecrets;
use crate::provider::{Capabilities, CapabilitySource, Model};
use net::{names_loopback, HostResolver, NetGuard, SystemResolver};

/// Höchstzahl eigener Endpunkte.
pub const MAX_ENDPOINTS: usize = 5;
/// Höchstzahl zusätzlicher Header je Endpunkt.
pub const MAX_HEADERS: usize = 10;
/// Bereich „gleichzeitige Anfragen“.
pub const CONCURRENCY_RANGE: std::ops::RangeInclusive<u16> = 1..=32;
/// Bereich des Request-Timeouts in Sekunden (INTEG-179).
pub const TIMEOUT_RANGE: std::ops::RangeInclusive<u16> = 10..=3_600;
/// Bereich der Obergrenze ohne Preis (AI-013).
pub const UNPRICED_LIMIT_RANGE: std::ops::RangeInclusive<u32> = 1..=1_000_000;
/// Region eines Endpunkts auf diesem Rechner (AI-018).
pub const REGION_LOCAL: &str = "local";
/// Region mit der Angabe des Nutzers (AI-019).
pub const REGION_EU_STATED: &str = "EU (user statement)";

const FORBIDDEN_HEADERS: [&str; 6] = [
    "host",
    "content-length",
    "content-type",
    "transfer-encoding",
    "connection",
    "cookie",
];

/// Ist `provider` ein eigener Endpunkt?
pub fn is_custom(provider: &str) -> bool {
    provider.starts_with(CUSTOM_PREFIX)
}

/// Ein abgelehntes Feld. `field` ist der Name im Formular (`id`, `name`, `baseUrl`, `modelsPath`, `chatPath`,
/// `embeddingsPath`, `keyHeader`, `headers.<n>`, `models.<n>`, `concurrentRequests`, `timeoutSeconds`,
/// `unpricedRequestLimit`), `code` der Grund (Übersetzung in der Oberfläche).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: String,
    pub code: &'static str,
}

fn error(field: impl Into<String>, code: &'static str) -> FieldError {
    FieldError {
        field: field.into(),
        code,
    }
}

/// Kennung `[a-z0-9-]`, 1–32 Zeichen.
pub fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Prüft die Basis-URL: `http`/`https`, Host, keine Zugangsdaten, kein Query, kein Fragment.
pub fn parse_base(text: &str) -> Result<Url, &'static str> {
    let url = Url::parse(text.trim()).map_err(|_| "url-invalid")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("url-scheme");
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("url-invalid");
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || crate::adapters::shared::strip_userinfo(text) != text
    {
        return Err("url-userinfo");
    }
    if url.query().is_some() {
        return Err("url-query");
    }
    if url.fragment().is_some() {
        return Err("url-fragment");
    }
    Ok(url)
}

/// Ursprung einer Adresse (Schema, Host, Port) in einer festen Schreibweise; leer, wenn sie ungültig ist.
pub fn origin_of(url: &str) -> String {
    Url::parse(url.trim())
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default()
}

/// Setzt einen Pfad an die Basis-URL; `{model}` wird prozentkodiert ersetzt. Schema, Host und Port der Basis bleiben.
fn join(base: &Url, path: &str, model: &str) -> Result<Url, &'static str> {
    let path = path.trim();
    if path.starts_with("//")
        || path.starts_with('\\')
        || path.contains("://")
        || path.contains('\\')
        || path.contains(char::is_whitespace)
    {
        return Err("path-host");
    }
    if path.contains('#') {
        return Err("url-fragment");
    }
    let path = path.replace("{model}", &crate::keys::percent_encode(model));
    let base_text = base.as_str().trim_end_matches('/');
    let url = Url::parse(&format!("{base_text}/{}", path.trim_start_matches('/')))
        .map_err(|_| "url-invalid")?;
    if url.origin() != base.origin() || !url.username().is_empty() {
        return Err("path-host");
    }
    Ok(url)
}

fn price_ok(text: &str) -> bool {
    crate::cost::rates::usd_per_million_to_pico(text.trim()).is_some()
}

/// Prüft eine Definition für sich (ohne Eindeutigkeit und Anzahl).
pub fn validate(e: &CustomEndpoint) -> Vec<FieldError> {
    let mut out = Vec::new();
    if !valid_id(&e.id) {
        out.push(error("id", "id-invalid"));
    }
    if !(1..=40).contains(&e.name.trim().chars().count()) {
        out.push(error("name", "name-length"));
    }
    let base = match parse_base(&e.base_url) {
        Ok(url) => Some(url),
        Err(code) => {
            out.push(error("baseUrl", code));
            None
        }
    };
    let fallback = Url::parse("https://base.invalid/").expect("feste URL");
    let base = base.as_ref().unwrap_or(&fallback);
    for (field, path, required) in [
        ("modelsPath", &e.models_path, false),
        ("chatPath", &e.chat_path, true),
        ("embeddingsPath", &e.embeddings_path, true),
    ] {
        if path.trim().is_empty() {
            if required {
                out.push(error(field, "path-empty"));
            }
        } else if let Err(code) = join(base, path, "m") {
            out.push(error(field, code));
        }
    }
    let key_header = if e.key_header.trim().is_empty() {
        "authorization".to_string()
    } else {
        e.key_header.trim().to_ascii_lowercase()
    };
    if HeaderName::from_bytes(key_header.as_bytes()).is_err()
        || FORBIDDEN_HEADERS.contains(&key_header.as_str())
    {
        out.push(error("keyHeader", "header-invalid"));
    }
    if e.headers.len() > MAX_HEADERS {
        out.push(error("headers", "headers-count"));
    }
    let mut seen = BTreeSet::from([key_header]);
    for (i, h) in e.headers.iter().enumerate() {
        let name = h.name.trim().to_ascii_lowercase();
        let field = format!("headers.{i}");
        if name.is_empty()
            || HeaderName::from_bytes(name.as_bytes()).is_err()
            || FORBIDDEN_HEADERS.contains(&name.as_str())
            || reqwest::header::HeaderValue::from_str(&h.value).is_err()
        {
            out.push(error(field, "header-invalid"));
        } else if h.secret && !h.value.is_empty() {
            // Geheime Werte gehören in den Schlüsselbund.
            out.push(error(field, "header-secret"));
        } else if !seen.insert(name) {
            out.push(error(field, "header-duplicate"));
        }
    }
    let mut names = BTreeSet::new();
    for (i, m) in e.models.iter().enumerate() {
        let field = format!("models.{i}");
        if m.name.trim().is_empty() || m.name.trim() != m.name || m.name.chars().count() > 200 {
            out.push(error(&field, "model-name"));
        } else if !names.insert(m.name.as_str()) {
            out.push(error(&field, "model-duplicate"));
        }
        if m.max_output_tokens == Some(0) || m.context_length == Some(0) || m.rpm == Some(0) {
            out.push(error(&field, "model-number"));
        }
        if let Some(CustomBilling::Price {
            input_per_million,
            output_per_million,
        }) = &m.billing
        {
            if !price_ok(input_per_million) || !price_ok(output_per_million) {
                out.push(error(&field, "model-price"));
            }
        }
    }
    if e.concurrent_requests
        .is_some_and(|n| !CONCURRENCY_RANGE.contains(&n))
    {
        out.push(error("concurrentRequests", "range"));
    }
    if e.timeout_seconds
        .is_some_and(|n| !TIMEOUT_RANGE.contains(&n))
    {
        out.push(error("timeoutSeconds", "range"));
    }
    if !UNPRICED_LIMIT_RANGE.contains(&e.unpriced_request_limit) {
        out.push(error("unpricedRequestLimit", "range"));
    }
    out
}

/// Prüft das Anlegen bzw. Ändern von `e` gegen die vorhandenen Endpunkte (`existing` ohne `e` beim Ändern): Kennung
/// eindeutig – auch als Umgebungsvariable (`a-b` und `a_b` können nicht kollidieren, `_` ist unzulässig) –, höchstens fünf.
pub fn validate_among(e: &CustomEndpoint, others: &[&CustomEndpoint]) -> Vec<FieldError> {
    let mut out = validate(e);
    if others.iter().any(|o| o.id == e.id) {
        out.push(error("id", "id-duplicate"));
    }
    if others.len() >= MAX_ENDPOINTS {
        out.push(error("id", "endpoint-count"));
    }
    out
}

/// Die verwendbaren Endpunkte der Einstellungen in Reihenfolge und je verworfenem (von Hand geänderte Datei) eine
/// Meldung ohne Adresse und Header.
pub fn usable(settings: &AiAppSettings) -> (Vec<&CustomEndpoint>, Vec<String>) {
    let mut ok: Vec<&CustomEndpoint> = Vec::new();
    let mut notes = Vec::new();
    for e in &settings.custom_endpoints {
        let errors = validate_among(e, &ok);
        if errors.is_empty() {
            ok.push(e);
        } else {
            let list: Vec<String> = errors
                .iter()
                .map(|x| format!("{} ({})", x.field, x.code))
                .collect();
            let id = if valid_id(&e.id) { &e.id } else { "?" };
            notes.push(format!(
                "Eigener Endpunkt {id} verworfen: {}",
                list.join(", ")
            ));
        }
    }
    (ok, notes)
}

/// Definition zu einer Anbieterkennung.
pub fn find<'a>(settings: &'a AiAppSettings, provider: &str) -> Option<&'a CustomEndpoint> {
    let id = provider.strip_prefix(CUSTOM_PREFIX)?;
    usable(settings).0.into_iter().find(|e| e.id == id)
}

/// Eigenschaften eines Endpunkts, die aus der Adresse folgen.
pub trait EndpointExt {
    fn url(&self) -> Option<Url>;
    /// Adresse zeigt auf diesen Rechner ([`names_loopback`]).
    fn is_loopback(&self) -> bool;
    /// `http` in ein privates Netz: Schlüssel und Inhalte sind dort lesbar.
    fn is_unencrypted_remote(&self) -> bool;
    fn origin(&self) -> String;
    fn effective_concurrency(&self) -> u16;
    fn effective_timeout(&self) -> u16;
    fn path_url(&self, path: &str, model: &str) -> Option<Url>;
    /// `local`, `EU (user statement)` oder `unknown` (AI-018).
    fn region(&self) -> &'static str;
    /// Preissätze eines Modells (AI-010): `None` = Preis unbekannt; [`PriceSource::Unpriced`] = ohne Preis ausführen.
    fn rates(&self, model: &str) -> Option<Rates>;
    /// Modelle mit Fähigkeiten für die Modellwahl.
    fn available(&self) -> Vec<AvailableModel>;
}

impl EndpointExt for CustomEndpoint {
    fn url(&self) -> Option<Url> {
        parse_base(&self.base_url).ok()
    }

    fn is_loopback(&self) -> bool {
        self.url().is_some_and(|u| names_loopback(&u))
    }

    fn is_unencrypted_remote(&self) -> bool {
        self.url()
            .is_some_and(|u| u.scheme() == "http" && !names_loopback(&u))
    }

    fn origin(&self) -> String {
        origin_of(&self.base_url)
    }

    fn effective_concurrency(&self) -> u16 {
        self.concurrent_requests
            .unwrap_or(if self.is_loopback() { 1 } else { 2 })
    }

    fn effective_timeout(&self) -> u16 {
        let slow = self.is_loopback() || self.url().is_some_and(|u| u.scheme() == "http");
        self.timeout_seconds.unwrap_or(if slow { 300 } else { 120 })
    }

    fn path_url(&self, path: &str, model: &str) -> Option<Url> {
        join(&self.url()?, path, model).ok()
    }

    fn region(&self) -> &'static str {
        if self.is_loopback() {
            REGION_LOCAL
        } else if self.eu_statement {
            REGION_EU_STATED
        } else {
            "unknown"
        }
    }

    fn rates(&self, model: &str) -> Option<Rates> {
        match &self.model(model)?.billing {
            Some(CustomBilling::Price {
                input_per_million,
                output_per_million,
            }) => Rates::per_million(
                input_per_million.trim(),
                output_per_million.trim(),
                PriceSource::User,
            ),
            Some(CustomBilling::Free) => Some(Rates::free(PriceSource::User)),
            Some(CustomBilling::Unpriced) => Some(Rates::free(PriceSource::Unpriced)),
            None => self.is_loopback().then(|| Rates::free(PriceSource::User)),
        }
    }

    fn available(&self) -> Vec<AvailableModel> {
        self.models
            .iter()
            .flat_map(|m| models_of(self, m))
            .collect()
    }
}

/// Chat- und Embedding-Eintrag eines Modells. Schema-Aufgaben verlangen bei eigenen Endpunkten nur `Text` (AI-011,
/// AI-021): die Antwort prüft `os-ai` in jedem Modus selbst.
fn models_of(e: &CustomEndpoint, m: &CustomModel) -> Vec<AvailableModel> {
    let caps = m.effective();
    let base = Capabilities {
        local: e.is_loopback(),
        ..Capabilities::default()
    };
    let entry = |endpoint: Endpoint, capabilities| AvailableModel {
        model: Model {
            provider: e.provider_id(),
            id: m.name.clone(),
            endpoint: endpoint.as_str().to_string(),
            capabilities,
            capability_source: CapabilitySource::CustomEndpoint { eu: e.eu_statement },
            reasoning_levels: Vec::new(),
        },
        max_output_tokens: m.max_output_tokens,
    };
    let mut out = Vec::new();
    if caps.text {
        out.push(entry(
            Endpoint::ChatCompletions,
            Capabilities {
                text: true,
                structured_output: true,
                vision: caps.vision,
                ..base
            },
        ));
    }
    if caps.embeddings {
        out.push(entry(
            Endpoint::Embeddings,
            Capabilities {
                embeddings: true,
                ..base
            },
        ));
    }
    out
}

/// Preissätze für (Anbieter, Modell) eines eigenen Endpunkts; `None` bei festen Anbietern und unbekanntem Preis. Die
/// mitgelieferte Preistabelle gilt für eigene Endpunkte nie.
pub fn rates(settings: &AiAppSettings, provider: &str, model: &str) -> Option<Rates> {
    find(settings, provider)?.rates(model)
}

/// Zustände der eigenen Endpunkte für die Modellwahl (Schlüssel nutzbar, Modelle).
pub fn provider_states(
    settings: &AiAppSettings,
    ready: impl Fn(&CustomEndpoint) -> bool,
) -> Vec<(String, ProviderState)> {
    usable(settings)
        .0
        .into_iter()
        .map(|e| {
            (
                e.provider_id(),
                ProviderState {
                    has_key: ready(e),
                    models: e.available(),
                },
            )
        })
        .collect()
}

/// Eigene Endpunkte eines KI-Laufs mit ihren Schlüsseln.
#[derive(Clone)]
pub struct CustomSetup {
    pub endpoints: Vec<(CustomEndpoint, CustomSecrets)>,
    pub resolver: Arc<dyn HostResolver>,
    /// Richtlinie „Nur lokal“ (AI-019): verbinden nur mit Loopback.
    pub local_only: bool,
}

impl Default for CustomSetup {
    fn default() -> Self {
        Self {
            endpoints: Vec::new(),
            resolver: Arc::new(SystemResolver),
            local_only: false,
        }
    }
}

impl std::fmt::Debug for CustomSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ids: Vec<&str> = self.endpoints.iter().map(|(e, _)| e.id.as_str()).collect();
        f.debug_struct("CustomSetup")
            .field("endpoints", &ids)
            .field("local_only", &self.local_only)
            .finish_non_exhaustive()
    }
}

impl CustomSetup {
    /// Schlüssel des Endpunkts nutzbar bzw. nicht nötig; `None` = hier nicht eingerichtet.
    pub fn ready(&self, provider: &str) -> Option<bool> {
        self.endpoints
            .iter()
            .find(|(e, _)| e.provider_id() == provider)
            .map(|(_, s)| s.is_ready())
    }

    /// Neue Adapter für **einen** KI-Lauf: eigene Sperren und eigene Zählung der Requests ohne Preis.
    pub fn adapters(&self) -> Vec<CustomAdapter> {
        self.endpoints
            .iter()
            .filter_map(|(e, secrets)| {
                let url = e.url()?;
                let guard = NetGuard::for_url(&url, self.local_only, self.resolver.clone());
                Some(CustomAdapter::new(CustomConfig {
                    endpoint: e.clone(),
                    secrets: secrets.clone(),
                    guard,
                }))
            })
            .collect()
    }
}
