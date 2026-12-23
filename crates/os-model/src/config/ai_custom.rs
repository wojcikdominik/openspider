//! Eigene, OpenAI-kompatible KI-Endpunkte (04 INTEG-161, Nachtrag 22.12.2026). Die Definition steht **nur** in den
//! App-Einstellungen, nie in Profil, Crawl-Datei oder Projekt; dort heißt ein Endpunkt höchstens `custom:<kennung>`.
//! Schlüssel und Werte geheimer Header stehen im Schlüsselbund und nie hier. Prüfung, Schlüssel und Versand: `os-ai`,
//! Modul `custom`.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Vorsatz der Anbieterkennung eines eigenen Endpunkts (`custom:<kennung>`).
pub const CUSTOM_PREFIX: &str = "custom:";

/// Definition eines eigenen Endpunkts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CustomEndpoint {
    /// Kennung `[a-z0-9-]`, 1–32 Zeichen, eindeutig, nach dem Anlegen unveränderlich.
    pub id: String,
    /// Anzeigename, 1–40 Zeichen.
    pub name: String,
    /// Schema, Host, optional Port und Pfad.
    pub base_url: String,
    /// Pfad der Modellliste; leer = der Server hat keine.
    pub models_path: String,
    pub chat_path: String,
    pub embeddings_path: String,
    /// Der Endpunkt verlangt einen Schlüssel (er liegt im Schlüsselbund). Aus = Anfragen gehen ohne Schlüssel hinaus.
    pub uses_key: bool,
    /// Header des Schlüssels; leer = `Authorization: Bearer`.
    pub key_header: String,
    /// Bis zu zehn weitere Header.
    pub headers: Vec<CustomHeader>,
    pub models: Vec<CustomModel>,
    /// Gleichzeitige Anfragen (1–32); ohne Angabe 1 bei Loopback, sonst 2.
    pub concurrent_requests: Option<u16>,
    /// Request-Timeout in Sekunden (10–3.600); ohne Angabe 300 bei `http` und Loopback, sonst 120.
    pub timeout_seconds: Option<u16>,
    /// Angabe des Nutzers „Der Betreiber verarbeitet und speichert in der EU“ (08 AI-019), nicht geprüft.
    pub eu_statement: bool,
    /// Obergrenze der Requests ohne Preis je KI-Lauf (08 AI-013).
    pub unpriced_request_limit: u32,
}

impl CustomEndpoint {
    /// Standard der Obergrenze ohne Preis (Entscheidung des Nutzers vom 22.12.2026).
    pub const UNPRICED_LIMIT_DEFAULT: u32 = 1_000;

    /// Anbieterkennung in Profil, Protokoll, Cache und Einwilligung.
    pub fn provider_id(&self) -> String {
        format!("{CUSTOM_PREFIX}{}", self.id)
    }

    /// Modell mit diesem Namen.
    pub fn model(&self, name: &str) -> Option<&CustomModel> {
        self.models.iter().find(|m| m.name == name)
    }
}

impl Default for CustomEndpoint {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            base_url: String::new(),
            models_path: "/models".into(),
            chat_path: "/chat/completions".into(),
            embeddings_path: "/embeddings".into(),
            uses_key: false,
            key_header: String::new(),
            headers: Vec::new(),
            models: Vec::new(),
            concurrent_requests: None,
            timeout_seconds: None,
            eu_statement: false,
            unpriced_request_limit: Self::UNPRICED_LIMIT_DEFAULT,
        }
    }
}

/// Zusätzlicher Header; bei `secret` ist `value` leer und der Wert liegt im Schlüsselbund.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CustomHeader {
    pub name: String,
    pub value: String,
    pub secret: bool,
}

/// Modell eines eigenen Endpunkts (bei Azure der Name des Deployments).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CustomModel {
    pub name: String,
    /// Eigene Angaben; sie gelten vor dem Ergebnis der Prüfung.
    pub stated: CustomCapabilities,
    /// Ergebnis von „Fähigkeiten prüfen“.
    pub checked: CustomCapabilities,
    /// Zeitpunkt der letzten Prüfung (RFC 3339, UTC).
    pub checked_at: Option<String>,
    pub max_output_tokens: Option<u64>,
    pub context_length: Option<u64>,
    pub limit_param: CustomLimitParam,
    /// Preiswahl (08 AI-010); ohne Wahl kostenlos bei Loopback, sonst „Preis unbekannt“.
    pub billing: Option<CustomBilling>,
    /// Anfragen je Minute (INTEG-171); ohne Angabe unbegrenzt.
    pub rpm: Option<u32>,
}

impl CustomModel {
    /// Geltende Fähigkeiten: eigene Angabe vor Prüfung vor „nur Text, `none`“. Nichts wird aus dem Namen geschlossen.
    pub fn effective(&self) -> EffectiveCapabilities {
        let pick = |a: Option<bool>, b: Option<bool>, d: bool| a.or(b).unwrap_or(d);
        EffectiveCapabilities {
            text: pick(self.stated.text, self.checked.text, true),
            structured: self
                .stated
                .structured
                .or(self.checked.structured)
                .unwrap_or_default(),
            vision: pick(self.stated.vision, self.checked.vision, false),
            embeddings: pick(self.stated.embeddings, self.checked.embeddings, false),
        }
    }
}

/// Fähigkeiten aus einer Quelle; `None` = keine Aussage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CustomCapabilities {
    pub text: Option<bool>,
    pub structured: Option<StructuredMode>,
    pub vision: Option<bool>,
    pub embeddings: Option<bool>,
}

/// Geltende Fähigkeiten eines Modells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveCapabilities {
    pub text: bool,
    pub structured: StructuredMode,
    pub vision: bool,
    pub embeddings: bool,
}

/// `Structured Output` eines Modells (08 AI-021).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum StructuredMode {
    /// `response_format` mit `json_schema`.
    Schema,
    /// `response_format` mit `json_object`, Schema als Text.
    Json,
    /// Kein `response_format`, Schema als Text.
    #[default]
    None,
}

impl StructuredMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::Json => "json",
            Self::None => "none",
        }
    }
}

/// Name des Parameters der Ausgabegrenze.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CustomLimitParam {
    #[default]
    MaxTokens,
    MaxCompletionTokens,
}

impl CustomLimitParam {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MaxTokens => "max_tokens",
            Self::MaxCompletionTokens => "max_completion_tokens",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::MaxTokens => Self::MaxCompletionTokens,
            Self::MaxCompletionTokens => Self::MaxTokens,
        }
    }
}

/// Preiswahl je Modell (08 AI-010, Nachtrag 22.12.2026).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CustomBilling {
    /// (a) Preis in USD je 1 Mio. Tokens (Dezimaltext mit Punkt).
    Price {
        input_per_million: String,
        output_per_million: String,
    },
    /// (b) kostenlos.
    Free,
    /// (c) ohne Preis ausführen: immer mit Bestätigung und mit Obergrenze der Requests.
    Unpriced,
}
