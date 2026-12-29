//! JSON der KI-Konten (M4-U03): Antwort von `ai.accountsList` und Ergebnis der Operation `ai.accountsTest`.
//!
//! Beide Commands sind im Katalog als `JsonValue` vereinbart (Plan M4 3.3); die Formen hier sind die Schnittstelle zur
//! Oberfläche (`apps/desktop/src/features/ai/settings/accounts/api.ts`). Kein Feld trägt je einen Schlüssel: Schlüssel
//! erscheinen nur maskiert (`••••••••abcd`, INTEG-002).
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Verbindungsstatus eines Kontos (INTEG-001): genau einer der vier Zustände.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccountState {
    /// `Nicht verbunden`.
    #[default]
    Disconnected,
    /// `Verbinde…`.
    Connecting,
    /// `Verbunden (…)`.
    Connected,
    /// `Fehler: <Meldung>`.
    Error,
}

/// Fehler des Verbindungstests; die Oberfläche setzt daraus `Fehler: <Meldung>` zusammen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AccountError {
    /// Antwort des Anbieters mit HTTP-Code (z. B. 401/403): `<HTTP-Code> <Meldung des Anbieters>`.
    Http { status: u16, message: String },
    /// Keine Antwort innerhalb der Frist: `Zeitüberschreitung nach <n> s`.
    Timeout { seconds: u64 },
    /// Ollama-Server nicht erreichbar (INTEG-160): `Server nicht erreichbar (<URL>)`.
    Unreachable { url: String },
    /// Kein Schlüssel hinterlegt (weder Umgebung, Sitzung noch Schlüsselbund).
    MissingKey,
    /// Sonstiger Fehler (Transport, ungültige Antwort) mit der Meldung des Kerns.
    Failed { message: String },
    /// Eigener Endpunkt (INTEG-161): Der Schlüssel gehört zu einer anderen Adresse.
    OriginChanged,
    /// 2xx ohne lesbares Format: `Antwort ist nicht OpenAI-kompatibel`.
    NotCompatible,
    /// 404 der Modellliste: `404 <Meldung>` mit dem Hinweis, den Pfad zu leeren.
    ModelsNotFound { message: String },
    /// Kein Pfad der Modellliste und kein Modell eingetragen.
    NoModel,
}

/// Schlüsselzustand eines Anbieters ohne Wert (AI-009, INTEG-002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyView {
    /// `present` | `missing` | `keychain-unavailable` | `not-required` (Ollama).
    pub status: String,
    /// `environment` | `session` | `keychain`; nur bei `present`.
    pub source: Option<String>,
    /// Maskierte Anzeige (`••••••••abcd`); nur bei `present`.
    pub masked: Option<String>,
    /// Umgebungsvariable mit Vorrang (`OPENSPIDER_AI_KEY_<ANBIETER>`); `None` bei Ollama.
    pub env_var: Option<String>,
    /// Meldung des Schlüsselbunds (gesperrt bzw. nicht verfügbar), ohne Wert.
    pub message: Option<String>,
}

/// Kontostand von OpenRouter aus `GET /key` (AI-005); Beträge als Text mit zwei Nachkommastellen, `None` = Feld fehlt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceView {
    pub limit: Option<String>,
    /// `limit_remaining` direkt (nicht aus Limit und Verbrauch gerechnet); `None` bei `unlimited`.
    pub limit_remaining: Option<String>,
    /// `limit = null` bzw. `limit_remaining = null` → „unbegrenzt“.
    pub unlimited: bool,
    pub limit_reset: Option<String>,
    pub usage_total: Option<String>,
    pub usage_day: Option<String>,
    pub usage_week: Option<String>,
    pub usage_month: Option<String>,
    /// Fehlertext, wenn `/key` nicht geladen werden konnte (der Verbindungsstatus bleibt davon unberührt).
    pub error: Option<String>,
}

/// Ein Konto des Bereichs „KI“ (Dialog „API-Zugriff“ und Reiter „Konten“).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    /// `anthropic` | `openai` | `openrouter` | `ollama`.
    pub provider: String,
    pub state: AccountState,
    /// Nur im Zustand `error`.
    pub error: Option<AccountError>,
    pub key: KeyView,
    /// Anzahl der Modelle der Live-Liste nach `Verbunden`.
    pub model_count: Option<u64>,
    /// Nur OpenRouter nach `Verbunden`.
    pub balance: Option<BalanceView>,
    /// Nur Ollama: eingestellte Server-URL (gemeinsames Feld `aiApp.providerEndpoints.ollama.baseUrl`).
    pub server_url: Option<String>,
    /// Nur Ollama: Standard-URL (INTEG-160).
    pub default_server_url: Option<String>,
    /// Live-Modellliste geladen (für die Meldung „nicht mehr verfügbar“, AI-010/INTEG-160).
    pub live: bool,
    /// Nur eigene Endpunkte.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomEndpointView>,
}

/// Ein eigener Endpunkt (INTEG-161) mit den daraus folgenden Angaben. Werte geheimer Header und der Schlüssel fehlen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomEndpointView {
    /// Definition aus den App-Einstellungen in der Schreibweise von `settings.get` (camelCase).
    pub definition: serde_json::Value,
    pub origin: String,
    /// Host und Port für Anzeige und Hinweise.
    pub host: String,
    pub loopback: bool,
    /// `http` außerhalb dieses Rechners.
    pub unencrypted: bool,
    /// Geltende Werte einschließlich der Vorgaben.
    pub concurrent_requests: u16,
    pub timeout_seconds: u16,
    /// Modelle der zuletzt geladenen Modellliste.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discovered: Option<Vec<String>>,
    pub models: Vec<CustomModelView>,
}

/// Geltende Fähigkeiten und Preiswahl eines Modells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomModelView {
    pub name: String,
    pub text: bool,
    /// `schema` | `json` | `none`.
    pub structured: String,
    pub vision: bool,
    pub embeddings: bool,
    /// `price` | `free` | `unpriced` | `unknown`.
    pub billing: String,
}

/// Preise eines Modells für Preistabelle und Modellauswahl (AI-005, AI-010). Preise in USD als Dezimaltext mit Punkt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceView {
    pub input_per_million: String,
    pub output_per_million: String,
    pub cache_read_per_million: String,
    pub cache_write_per_million: String,
    /// Anteil in Prozent (z. B. `50`), `None` ohne Batch-Rabatt.
    pub batch_discount_percent: Option<String>,
    pub long_context_from: Option<u64>,
    /// Regionalzuschlag der EU-Basis-URL in Prozent (AI-019), `None` ohne Zuschlag.
    pub regional_uplift_percent: Option<String>,
    pub per_request: String,
    pub per_image: String,
    /// `api` | `table` | `user`.
    pub source: String,
    pub verified_at: Option<String>,
    /// Tabellenpreis mit `verified_at` älter als 120 Tage (AI-010).
    pub stale: bool,
}

/// Fähigkeiten eines Modells (Spalten der Fähigkeitsmatrix, AI-001).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitiesView {
    pub text: bool,
    pub structured_output: bool,
    pub vision: bool,
    pub embeddings: bool,
    pub decisions: bool,
    pub batch: bool,
    pub prices_via_api: bool,
    pub local: bool,
}

/// Ein Modell aus Live-Liste, Preistabelle oder Nutzerüberschreibung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub provider: String,
    pub model: String,
    pub endpoint: String,
    /// Anzeigename laut Anbieter, falls vorhanden.
    pub name: Option<String>,
    /// Kontextlänge (OpenRouter `context_length`, Anthropic `max_input_tokens`).
    pub context: Option<u64>,
    /// In der Live-Liste des verbundenen Kontos.
    pub live: bool,
    pub capabilities: CapabilitiesView,
    /// Fähigkeiten bekannt (Anthropic ohne `capabilities` bzw. OpenAI ohne Katalogeintrag: nein).
    pub capabilities_known: bool,
    /// Herkunft der Fähigkeiten: `live` (Anthropic `capabilities`, OpenRouter `supported_parameters`) | `catalog`.
    pub capability_source: String,
    /// `None` = „Preis unbekannt“ (weder API, Tabelle noch Nutzer).
    pub price: Option<PriceView>,
    /// Eine Nutzerüberschreibung liegt vor.
    pub overridden: bool,
    /// Eigener Endpunkt: Weg der strukturierten Ausgabe (`schema` | `json` | `none`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured_mode: Option<String>,
    /// Rechnet in Ollamas Cloud statt auf diesem Rechner (08 AI-006).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
}

/// Antwort von `ai.accountsList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsView {
    pub accounts: Vec<AccountView>,
    /// Alle bekannten Modelle (Fähigkeitsmatrix, Preise, Modellauswahl), sortiert nach Anbieter, Modell, Endpunkt.
    pub models: Vec<ModelView>,
    /// Anbieter → Live-Liste geladen.
    pub live: BTreeMap<String, bool>,
}

/// Argumente von `ai.accountsTest` (eine Aktion je Aufruf; ohne `action` gilt `connect`). `Debug` zeigt den Schlüssel
/// nie (nur, ob einer übergeben wurde).
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountsTestArgs {
    /// `connect` | `disconnect` | `saveKey` | `removeKey` | `setPrice` | `removePrice` | `resetPrices`; eigene Endpunkte
    /// (INTEG-161): `saveEndpoint` | `removeEndpoint` | `checkCapabilities`.
    pub action: Option<String>,
    pub provider: Option<String>,
    /// Nur `saveKey`; wird nie zurückgegeben, gespeichert außer im Schlüsselbund bzw. in der Sitzung, oder protokolliert.
    pub key: Option<String>,
    /// „Schlüssel merken“ (Standard an, INTEG-002).
    pub remember: Option<bool>,
    /// Nur `setPrice`/`removePrice`.
    pub model: Option<String>,
    pub endpoint: Option<String>,
    /// Nur `setPrice`: USD je 1 Mio. Tokens bzw. USD je Request/Bild als Dezimaltext; leer = Preis aus Tabelle/API.
    pub price: Option<PriceInput>,
    /// Nur `saveEndpoint`: Definition (camelCase, wie `aiApp.customEndpoints[]`). Der Schlüssel steht in `key`.
    pub endpoint_definition: Option<serde_json::Value>,
    /// Nur `saveEndpoint`: neu anlegen (Kennung muss frei sein) statt ändern.
    pub create: bool,
    /// Nur `saveEndpoint`: eingegebene Werte geheimer Header (Name → Wert); nie zurückgegeben oder protokolliert.
    pub secret_headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for AccountsTestArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountsTestArgs")
            .field("action", &self.action)
            .field("provider", &self.provider)
            .field("key", &self.key.as_ref().map(|_| "[REDACTED]"))
            .field("remember", &self.remember)
            .field("model", &self.model)
            .field("endpoint", &self.endpoint)
            .field("price", &self.price)
            .field(
                "secret_headers",
                &self.secret_headers.keys().collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// Eingabe einer Preisüberschreibung (Dialog „KI-Anbieter › Preise“).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PriceInput {
    pub input_per_million: Option<String>,
    pub output_per_million: Option<String>,
    pub cache_read_per_million: Option<String>,
    pub cache_write_per_million: Option<String>,
    pub per_request: Option<String>,
    pub per_image: Option<String>,
}
