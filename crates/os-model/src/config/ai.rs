//! Profile-only AI configuration, containing no credentials or consent grants.
use crate::budget::{BudgetLimits, MicroUsd};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    /// Definitions remain JSON documents (AI-030); validation belongs to M4-D01.
    pub questions: Vec<serde_json::Value>,
    pub active_questions: Vec<String>,
    pub prompts: Vec<serde_json::Value>,
    pub tasks: BTreeMap<String, TaskModelConfig>,
    pub suggestions: SuggestionConfig,
    pub policy: AiPolicy,
    pub budget: BudgetLimits,
    /// Bilder für KI-Läufe (08 AI-026).
    pub images: super::AiImagesConfig,
    /// Automatische Ausführung der aktiven Fragen während des Crawls (08 AI-039, Nutzerentscheidung E-6 a; M4-D05):
    /// Standard an – wirkt, sobald Fragen aktiv sind; aus = erst „KI-Analyse starten“.
    pub auto_run: DefaultOn,
    /// Option „KI-Eingaben speichern“ (08 AI-032, Nachtrag K4-24; M4-D05): Standard an, wirkt nur mit Schalter
    /// „KI (Vorschau)“; die Engine legt dann je interner HTML-Seite mit Status 200 die aufbereiteten Eingaben ab.
    pub store_inputs: DefaultOn,
    /// Schwellwerte je Frage-`id` (08 AI-037 „Teil von Profil und Crawl-Datei“, Klärung K4-72; M4-D02a): Vorrang vor
    /// `thresholds` der Definition, auch für Systemfragen (deren Definition nicht im Profil steht). Fehlende Felder
    /// gelten aus der Definition bzw. den Standardwerten aus AI-037. Leer wird nicht geschrieben.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub thresholds: BTreeMap<String, QuestionThresholds>,
    /// Im Profil gespeicherte Abfragen von „Frag den Crawl“ (08 AI-105), auf jeden Crawl anwendbar. Leer wird nicht
    /// geschrieben.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub queries: Vec<SavedQuery>,
    /// Ausführung je Frage-`id` (08 AI-035, Dropdown „Ausführung“; M4-D06b): steht im Profil und nicht in der Fragendatei,
    /// weil Fragen geteilt und exportiert werden. Gilt auch für Systemfragen. Ohne Eintrag gilt „automatisch“; Einträge
    /// ohne zugehörige aktive Frage bleiben ohne Wirkung. Leer wird nicht geschrieben.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub routing: BTreeMap<String, QuestionRouting>,
    /// Einstellungen für alle Prompts eines Anbieters (04 INTEG-190), je Anbieterkennung. Leer wird nicht geschrieben.
    /// Fehlt noch im erzeugten Schema (`docs/spec/schemas/osconfig.schema.json`), weil Pakete `docs/spec` nicht ändern.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(skip)]
    pub prompt_providers: BTreeMap<String, PromptProvider>,
    /// „Lokale Vorprüfung“ der Seitensprache (08 AI-057).
    pub language_check: LanguageCheck,
}

/// Einstellungen für alle Prompts eines Anbieters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PromptProvider {
    /// „Prompts auch bei leerer Eingabe senden“ (04 INTEG-190).
    pub send_empty_input: bool,
}

/// „Lokale Vorprüfung“ (08 AI-057): Bestätigt der Sprachdetektor die deklarierte Sprache, wird kein Request gesendet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct LanguageCheck {
    pub enabled: bool,
    /// Mindestkonfidenz des Detektors, 0 bis 1.
    pub min_confidence: f64,
}

impl Default for LanguageCheck {
    fn default() -> Self {
        Self {
            enabled: true,
            min_confidence: 0.95,
        }
    }
}

impl LanguageCheck {
    /// Mindestkonfidenz, wenn die Vorprüfung an ist.
    pub fn active(&self) -> Option<f64> {
        self.enabled.then_some(self.min_confidence)
    }

    /// Prüfung beim Speichern: Feldpfad und Meldung (deutsch).
    pub fn issues(&self) -> Vec<(&'static str, String)> {
        let v = self.min_confidence;
        if (0.0..=1.0).contains(&v) {
            return Vec::new();
        }
        vec![(
            "ai.language_check.min_confidence",
            format!("muss zwischen 0 und 1 liegen (ist {v})"),
        )]
    }
}

/// Eine im Profil gespeicherte Abfrage (08 AI-105); der Name ist innerhalb des Profils eindeutig.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SavedQuery {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub question: String,
    pub sql: String,
}

/// Ausführung einer Frage im Profil (08 AI-035; M4-D06b).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct QuestionRouting {
    pub mode: QuestionRoutingMode,
    /// Modell X bei `structured-output`; sonst ohne Bedeutung.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
}

/// Wert des Dropdowns „Ausführung“ (08 AI-035).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum QuestionRoutingMode {
    /// „automatisch“.
    #[default]
    Automatic,
    /// „immer Decisions API“.
    DecisionsApi,
    /// „immer strukturierte Ausgabe mit Modell X“.
    StructuredOutput,
}

/// Schwellwerte einer Frage im Profil (08 AI-037; M4-D02a). Jedes Feld ist optional; ein fehlendes Feld lässt den Wert
/// der Definition bzw. den Standardwert gelten.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct QuestionThresholds {
    /// `predicate`: `<Q> = true` bei Wahrscheinlichkeit ≥ `true_at` (Standard 0,5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub true_at: Option<f64>,
    /// `predicate`: Unsicherheitsband `[von, bis)` (Standard `[0.35, 0.65]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertain: Option<[f64; 2]>,
    /// `choice` (und `score`): `Low Confidence` bei Konfidenz < Wert (Standard 0,6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_confidence_below: Option<f64>,
    /// `score`: Filter `Below Threshold` bei Score < Wert (ohne Wert kein Filter).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub below: Option<f64>,
}

impl AiConfig {
    /// Prüfung der Ausführung je Frage (08 AI-035; M4-D06b): „strukturierte Ausgabe“ braucht ein Modell. Geprüft werden nur
    /// aktive Fragen; ein übrig gebliebener Eintrag einer gelöschten Frage hält das Speichern nicht auf.
    pub fn routing_issues(&self) -> Vec<(String, String)> {
        self.routing
            .iter()
            .filter(|(id, r)| {
                r.mode == QuestionRoutingMode::StructuredOutput
                    && r.model.is_none()
                    && self.active_questions.contains(id)
            })
            .map(|(id, _)| {
                (
                    format!("ai.routing.{id}.model"),
                    "fehlt: „strukturierte Ausgabe“ braucht ein Modell".to_string(),
                )
            })
            .collect()
    }

    /// Prüfung der Schwellwerte je Frage (08 AI-037; Klärung K4-103, Entscheidung des Orchestrators 01.12.2026; M4-D02a-N2
    /// B-6): `true_at`, die Grenzen von `uncertain` und `low_confidence_below` sind Zahlen von 0 bis 1 (einschließlich), das
    /// Band braucht `von ≤ bis`; `below` ist eine Score-Grenze (Level-Index, AI-052 z. B. 1,5) und muss eine endliche Zahl
    /// ≥ 0 sein. Je Verstoß Feldpfad (`ai.thresholds.<id>.<feld>`) und Meldung (deutsch).
    pub fn threshold_issues(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let unit = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
        for (id, t) in &self.thresholds {
            let path = |field: &str| format!("ai.thresholds.{id}.{field}");
            if let Some(v) = t.true_at {
                if !unit(v) {
                    out.push((
                        path("true_at"),
                        format!("muss zwischen 0 und 1 liegen (ist {v})"),
                    ));
                }
            }
            if let Some([lo, hi]) = t.uncertain {
                if !unit(lo) || !unit(hi) {
                    out.push((
                        path("uncertain"),
                        format!("Grenzen müssen zwischen 0 und 1 liegen (ist [{lo}, {hi}])"),
                    ));
                } else if lo > hi {
                    out.push((
                        path("uncertain"),
                        format!("„von“ darf nicht größer als „bis“ sein (ist [{lo}, {hi}])"),
                    ));
                }
            }
            if let Some(v) = t.low_confidence_below {
                if !unit(v) {
                    out.push((
                        path("low_confidence_below"),
                        format!("muss zwischen 0 und 1 liegen (ist {v})"),
                    ));
                }
            }
            if let Some(v) = t.below {
                if !(v.is_finite() && v >= 0.0) {
                    out.push((path("below"), format!("muss eine Zahl ≥ 0 sein (ist {v})")));
                }
            }
        }
        out
    }
}

/// Wahrheitswert mit Standard „an“ (für additive Profiloptionen, deren Standard nicht `false` ist; M4-D05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct DefaultOn(pub bool);

impl Default for DefaultOn {
    fn default() -> Self {
        Self(true)
    }
}

impl DefaultOn {
    /// Der Wert.
    pub fn get(self) -> bool {
        self.0
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModelChoice {
    pub provider: String,
    pub model: String,
    pub endpoint: String,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TaskModelConfig {
    pub model: Option<ModelChoice>,
    pub fallback: Vec<ModelChoice>,
    pub max_tokens: Option<u64>,
    pub temperature: Option<f64>,
    pub effort: Option<String>,
    pub max_input_chars: Option<u64>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AiPolicy {
    #[default]
    Unrestricted,
    EuOnly,
    LocalOnly,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SuggestionConfig {
    pub title: bool,
    pub meta: bool,
    pub h1: bool,
    pub alt: bool,
    /// „H1 darf Title gleichen“ (08 AI-074), Standard an.
    pub h1_may_equal_title: DefaultOn,
    pub style: StyleRules,
    pub segment_styles: BTreeMap<String, StyleRules>,
    /// Kandidaten je URL und Element (08 AI-070, Nachtrag K4-35): Bereich 1–5, Standard 3.
    pub candidates: u8,
    /// Reparaturrunden der Validierungsschleife (08 AI-075; AI-070, Nachtrag K4-35): Bereich 0–3, Standard 2.
    pub repair_rounds: u8,
    /// Schalter der Regeln (1)–(6) aus 08 AI-075 (AI-070, Nachtrag K4-35); Regel (2) ist nicht abschaltbar.
    pub rules: SuggestionRules,
}

impl Default for SuggestionConfig {
    fn default() -> Self {
        Self {
            title: false,
            meta: false,
            h1: false,
            alt: false,
            h1_may_equal_title: DefaultOn::default(),
            style: StyleRules::default(),
            segment_styles: BTreeMap::new(),
            candidates: Self::CANDIDATES_DEFAULT,
            repair_rounds: Self::REPAIR_ROUNDS_DEFAULT,
            rules: SuggestionRules::default(),
        }
    }
}

impl SuggestionConfig {
    /// Bereich der Kandidatenzahl (08 AI-070).
    pub const CANDIDATES_RANGE: std::ops::RangeInclusive<u8> = 1..=5;
    /// Standard der Kandidatenzahl (08 AI-070).
    pub const CANDIDATES_DEFAULT: u8 = 3;
    /// Bereich der Reparaturrunden (08 AI-075).
    pub const REPAIR_ROUNDS_RANGE: std::ops::RangeInclusive<u8> = 0..=3;
    /// Standard der Reparaturrunden (08 AI-075).
    pub const REPAIR_ROUNDS_DEFAULT: u8 = 2;

    /// Bereichsprüfung der Optionen (08 AI-070, Nachtrag K4-35): je Verstoß Feldpfad und Meldung (deutsch).
    pub fn issues(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let (lo, hi) = (
            *Self::CANDIDATES_RANGE.start(),
            *Self::CANDIDATES_RANGE.end(),
        );
        if !Self::CANDIDATES_RANGE.contains(&self.candidates) {
            out.push((
                "ai.suggestions.candidates",
                format!(
                    "muss zwischen {lo} und {hi} liegen (ist {})",
                    self.candidates
                ),
            ));
        }
        let (lo, hi) = (
            *Self::REPAIR_ROUNDS_RANGE.start(),
            *Self::REPAIR_ROUNDS_RANGE.end(),
        );
        if !Self::REPAIR_ROUNDS_RANGE.contains(&self.repair_rounds) {
            out.push((
                "ai.suggestions.repair_rounds",
                format!(
                    "muss zwischen {lo} und {hi} liegen (ist {})",
                    self.repair_rounds
                ),
            ));
        }
        if !self.rules.pixel_width.get() {
            out.push((
                "ai.suggestions.rules.pixel_width",
                "Regel (2) Pixelbreite ist nicht abschaltbar".to_string(),
            ));
        }
        out
    }
}

/// Schalter der Regeln aus 08 AI-075, je Regel Standard „an“.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SuggestionRules {
    /// (1) Zeichenlänge.
    pub length: DefaultOn,
    /// (2) Pixelbreite nach UI-038 – nicht abschaltbar; `false` ist ein Speicherfehler.
    pub pixel_width: DefaultOn,
    /// (3) Dubletten.
    pub duplicates: DefaultOn,
    /// (4) Platzhalter, Zeilenumbrüche, umschließende Anführungszeichen.
    pub format: DefaultOn,
    /// (5) Sprache gleich Seitensprache.
    pub language: DefaultOn,
    /// (6) Stil- und Markenregeln (AI-077).
    pub style: DefaultOn,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StyleRules {
    pub brand: String,
    pub separator: String,
    pub brand_position: BrandPosition,
    pub tone: String,
    pub forbidden: Vec<String>,
    pub required: Vec<String>,
    pub casing: Casing,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BrandPosition {
    Start,
    End,
    #[default]
    None,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Casing {
    Sentence,
    Title,
    #[default]
    Unchanged,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct EmbeddingsConfig {
    pub enabled: bool,
    pub source_prompt: Option<String>,
    pub similarity_enabled: bool,
    pub similarity_threshold: f64,
    pub low_relevance_enabled: bool,
    pub low_relevance_threshold: f64,
    pub only_indexable: bool,
    pub rules: Vec<EmbeddingRule>,
    pub compare_within_rule: bool,
    pub pair_rules: Vec<EmbeddingPairRule>,
}
impl Default for EmbeddingsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source_prompt: None,
            // INTEG-180, Nachtrag 22.12.2026: Der Hauptschalter allein genügt für beide Teilfunktionen.
            similarity_enabled: true,
            similarity_threshold: 0.95,
            low_relevance_enabled: true,
            low_relevance_threshold: 0.4,
            only_indexable: true,
            rules: Vec::new(),
            compare_within_rule: false,
            pair_rules: Vec::new(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingRuleMode {
    Include,
    Exclude,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EmbeddingRule {
    pub mode: EmbeddingRuleMode,
    pub regex: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EmbeddingPairRule {
    pub source_regex: String,
    pub target_regex: String,
}
/// Aufgaben (Kennungen wie im Profil `ai.tasks.<aufgabe>`) mit Funktion in Release 1.1 (05 UI-004, Nachtrag 01.12.2026,
/// K4-106 – keine Platzhalter). **Die eine Stelle** für „Aufgabe in 1.1 angeboten“: Modellwahl und Teilbudgets der App
/// (`TaskRow::offered`) und die Element-Filter des Tabs „AI Suggestions“ (K4-106-N2) richten sich danach. Mit dem Bau
/// einer Aufgabe kommt sie hier hinzu; gespeicherte Profilwerte anderer Aufgaben bleiben unverändert.
/// Seit 1.2 auch `decision-vision` (Bildfragen, 08 AI-030, Nachtrag 22.12.2026), `suggest-h1` (AI-074) und `suggest-alt`
/// (AI-073) sowie die Embeddings (04 INTEG-180), das Redirect-Mapping `redirect-confirm` (AI-082),
/// die internen Linkvorschläge `link-anchor` (AI-091), „Frag den Crawl“ `ask-sql` (AI-101) und der Maßnahmenplan
/// `audit-summary` (AI-106).
pub const TASKS_OFFERED_1_1: [&str; 11] = [
    "decision",
    "decision-vision",
    "suggest-title",
    "suggest-meta",
    "suggest-h1",
    "suggest-alt",
    "redirect-confirm",
    "link-anchor",
    "ask-sql",
    "audit-summary",
    "embedding",
];

/// Ist die Aufgabe (`decision`, `suggest-h1`, …) in Release 1.1 angeboten ([`TASKS_OFFERED_1_1`])?
pub fn task_offered(task: &str) -> bool {
    TASKS_OFFERED_1_1.contains(&task)
}

/// App-level preferences are deliberately separate from portable crawl profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct AiAppSettings {
    /// Schalter „KI“ (05 UI-004, Nachtrag 01.12.2026, K4-19; bis 1.0.x „KI (Vorschau)“, Plan M4 E-2 b): Standard an,
    /// auch wenn die Datei den Schlüssel nicht nennt; eine gespeicherte Einstellung „aus“ bleibt aus. Aus = nichts von der
    /// KI sichtbar, kein KI-Request, kein KI-Schritt. Der Name bleibt, damit vorhandene Einstellungsdateien gültig bleiben.
    pub preview_enabled: bool,
    pub confirmation_threshold: MicroUsd,
    pub count_token_sample: bool,
    pub redact_personal_data: bool,
    pub redaction_patterns: Vec<String>,
    pub system_prompt: String,
    pub provider_endpoints: BTreeMap<String, ProviderEndpoint>,
    /// Eigene Endpunkte (04 INTEG-161), höchstens fünf. Ohne eigenen Endpunkt fehlt der Schlüssel in der Datei.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_endpoints: Vec<super::ai_custom::CustomEndpoint>,
}
impl Default for AiAppSettings {
    fn default() -> Self {
        Self {
            preview_enabled: Self::SWITCH_DEFAULT,
            confirmation_threshold: MicroUsd(1_000_000),
            count_token_sample: false,
            redact_personal_data: true,
            redaction_patterns: Vec::new(),
            system_prompt: String::new(),
            provider_endpoints: BTreeMap::from([(
                String::from("ollama"),
                ProviderEndpoint {
                    timeout_seconds: 300,
                    concurrent_requests: 1,
                    ..ProviderEndpoint::default()
                },
            )]),
            custom_endpoints: Vec::new(),
        }
    }
}
impl AiAppSettings {
    /// Standard des Schalters „KI“ (05 UI-004, Nachtrag 01.12.2026, K4-19): an. Einzige Quelle des Standards; alle
    /// Leser (App, CLI, MCP, Benachrichtigung) gehen über [`AiAppSettings::default`] bzw. das Laden der Einstellungen.
    pub const SWITCH_DEFAULT: bool = true;

    /// Nennt der Text einer `settings.toml` den Schalter ausdrücklich (`[ai_app] preview_enabled`)? Fehlt er, gilt
    /// [`Self::SWITCH_DEFAULT`]. Unlesbarer Text: `false`. Für Testumgebungen, die den Schalter nur dann ausdrücklich
    /// auf „aus“ setzen, wenn ein Test ihn nicht selbst gespeichert hat (K4-19).
    pub fn switch_stored_in(settings_toml: &str) -> bool {
        #[derive(Deserialize)]
        struct Probe {
            ai_app: Option<ProbeAi>,
        }
        #[derive(Deserialize)]
        struct ProbeAi {
            preview_enabled: Option<bool>,
        }
        toml::from_str::<Probe>(
            settings_toml
                .strip_prefix('\u{feff}')
                .unwrap_or(settings_toml),
        )
        .ok()
        .and_then(|p| p.ai_app)
        .and_then(|a| a.preview_enabled)
        .is_some()
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ProviderEndpoint {
    pub timeout_seconds: u16,
    pub concurrent_requests: u16,
    pub base_url: Option<String>,
    pub use_eu_endpoint: bool,
    pub eu_account_confirmed: bool,
}
impl Default for ProviderEndpoint {
    fn default() -> Self {
        Self {
            timeout_seconds: 120,
            concurrent_requests: 4,
            base_url: None,
            use_eu_endpoint: false,
            eu_account_confirmed: false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::CrawlConfig;
    // spec: AI-001
    // spec: AI-013
    // spec: INTEG-180 [M4]
    #[test]
    fn profile_fixture_preserves_task_fallback_questions_and_embedding_rules() {
        let fixture = r#"schema_version = 2
[ai]
enabled = true
active_questions = ["page-type"]
questions = [{ id = "page-type", version = "1.0.0", name = "Page Type", type = "predicate", instructions = "Is this a product?" }]
[ai.tasks.decision]
model = { provider = "openai", model = "mock", endpoint = "decisions" }
fallback = [{ provider = "anthropic", model = "mock", endpoint = "messages" }]
[ai.budget]
crawl = 10000
[embeddings]
enabled = true
source_prompt = "embedding-prompt"
rules = [{ mode = "include", regex = "shop" }]
pair_rules = [{ source_regex = "guide", target_regex = "shop" }]
"#;
        let config = CrawlConfig::load_str(fixture).unwrap().config;
        let encoded = config.to_osconfig_string().unwrap();
        assert_eq!(CrawlConfig::load_str(&encoded).unwrap().config, config);
        assert_eq!(config.ai.tasks["decision"].fallback[0].endpoint, "messages");
        assert_eq!(config.ai.budget.crawl, MicroUsd(10000));
        assert!(config.embeddings.only_indexable);
        assert_eq!(config.embeddings.similarity_threshold, 0.95);
        assert_eq!(config.embeddings.low_relevance_threshold, 0.4);
        let value = serde_json::to_value(&config.embeddings).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 10);
        assert!(value.get("model").is_none());
        assert!(AiAppSettings::default().redact_personal_data);
    }
    // spec: AI-001
    // spec: UI-004 [M4]
    // 05 UI-004, Nachtrag 01.12.2026 (K4-19; vorher Plan M4 E-2 b „Standard aus“): Schalter „KI“ ist Standard an, auch in
    // einer Datei von 1.0.x ohne den Schlüssel, und bleibt beim Speichern erhalten.
    #[test]
    fn preview_switch_defaults_on_and_roundtrips_in_app_settings() {
        use crate::settings::AppSettings;
        let defaults = AppSettings::default();
        assert!(defaults.ai_app.preview_enabled);
        let legacy = AppSettings::from_toml_str("[general]\nlanguage = \"en\"\n").unwrap();
        assert!(legacy.ai_app.preview_enabled);
        let mut off = AppSettings::default();
        off.ai_app.preview_enabled = false;
        let text = off.to_toml_string().unwrap();
        assert!(text.contains("preview_enabled = false"));
        assert!(
            !AppSettings::from_toml_str(&text)
                .unwrap()
                .ai_app
                .preview_enabled
        );
    }
    // spec: UI-004 [M4]
    // 05 UI-004, Nachtrag 01.12.2026 (K4-19), zweites Kriterium: Fixtures `tests/fixtures/ai/k4-19/` – Einstellungsdatei
    // einer 1.0.x-Installation ohne den Schlüssel → an; Datei mit gespeichertem „aus“ → aus; der interne Name bleibt.
    #[test]
    fn a_1_0_settings_file_without_the_key_turns_the_switch_on_and_a_stored_off_stays_off() {
        use crate::settings::AppSettings;
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ai/k4-19");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let legacy = read("settings-1.0.x.toml");
        let stored_off = read("settings-stored-off.toml");
        assert!(!legacy.contains("preview_enabled"), "{legacy}");
        assert!(!AiAppSettings::switch_stored_in(&legacy));
        let upgraded = AppSettings::from_toml_str(&legacy).unwrap();
        assert!(upgraded.ai_app.preview_enabled);
        assert_eq!(upgraded.general.language, crate::UiLanguage::De);
        assert!(AiAppSettings::switch_stored_in(&stored_off));
        let off = AppSettings::from_toml_str(&stored_off).unwrap();
        assert!(!off.ai_app.preview_enabled);
        // Speichern einer aktualisierten Datei schreibt den Schalter unter demselben Namen; „aus“ bleibt aus.
        let again = AppSettings::from_toml_str(&off.to_toml_string().unwrap()).unwrap();
        assert!(!again.ai_app.preview_enabled);
        assert!(upgraded
            .to_toml_string()
            .unwrap()
            .contains("preview_enabled = true"));
        assert!(!AiAppSettings::switch_stored_in("das ist [ kein TOML"));
        assert!(!AiAppSettings::switch_stored_in(
            "[ai_app]\nsystem_prompt = \"x\"\n"
        ));
        assert!(AiAppSettings::switch_stored_in(
            "\u{feff}[ai_app]\npreview_enabled = true\n"
        ));
    }
    // spec: UI-004 [M4]
    // Nachtrag 01.12.2026 (Entscheidung des Orchestrators, SCHALTER-N2): Liegt neben der fehlenden `settings.toml` eine
    // beiseitegelegte `settings.toml.broken`, ist der Schalter „KI“ aus (alles andere Standard); sobald wieder eine
    // lesbare `settings.toml` existiert, gilt deren Wert. Ohne `.broken` gilt der Standard (an).
    #[test]
    fn a_settings_file_set_aside_as_broken_turns_the_switch_off_until_a_readable_file_names_it() {
        use crate::settings::AppSettings;
        let dir =
            std::env::temp_dir().join(format!("os-model-k4-19-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(AppSettings::load(&dir).unwrap().ai_app.preview_enabled);
        std::fs::write(dir.join("settings.toml.broken"), "[ai_app\n").unwrap();
        let aside = AppSettings::load(&dir).unwrap();
        assert!(!aside.ai_app.preview_enabled);
        let mut expected = AppSettings::default();
        expected.ai_app.preview_enabled = false;
        assert_eq!(aside, expected, "alles andere Standard");
        std::fs::write(dir.join("settings.toml"), "[general]\nlanguage = \"de\"\n").unwrap();
        assert!(
            AppSettings::load(&dir).unwrap().ai_app.preview_enabled,
            "lesbare Datei ohne Schlüssel"
        );
        std::fs::write(
            dir.join("settings.toml"),
            "[ai_app]\npreview_enabled = false\n",
        )
        .unwrap();
        assert!(!AppSettings::load(&dir).unwrap().ai_app.preview_enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }
    // spec: AI-013
    #[test]
    fn unlimited_is_explicit_and_survives_a_profile_roundtrip() {
        let mut cfg = CrawlConfig::default();
        cfg.ai.budget.unlimited = true;
        cfg.ai.budget.crawl = MicroUsd(0);
        let text = cfg.to_osconfig_string().unwrap();
        let restored = CrawlConfig::load_str(&text).unwrap().config;
        assert_eq!(restored.ai.budget, cfg.ai.budget);
        assert!(!CrawlConfig::default().ai.budget.unlimited);
    }
    // spec: AI-001
    #[test]
    fn legacy_profile_fixture_gains_disabled_ai_without_changing_existing_values() {
        let fixture = "schema_version = 2\n[speed]\nthreads = 7\n";
        let old = CrawlConfig::load_str(fixture).unwrap().config;
        assert!(!old.ai.enabled);
        assert!(!old.embeddings.enabled);
        assert_eq!(old.speed.threads, 7);
        let upgraded = old.to_osconfig_string().unwrap();
        assert!(upgraded.contains("[ai]"));
        assert!(upgraded.contains("[embeddings]"));
        assert_eq!(CrawlConfig::load_str(&upgraded).unwrap().config, old);
    }

    // spec: AI-057
    #[test]
    fn local_language_check_is_on_by_default_and_checks_its_range() {
        let default = CrawlConfig::default();
        assert_eq!(default.ai.language_check.active(), Some(0.95));

        let fixture = "schema_version = 2\n[ai.language_check]\nenabled = false\n";
        let mut cfg = CrawlConfig::load_str(fixture).unwrap().config;
        assert_eq!(cfg.ai.language_check.active(), None);
        assert_eq!(cfg.ai.language_check.min_confidence, 0.95);
        let text = cfg.to_osconfig_string().unwrap();
        assert_eq!(CrawlConfig::load_str(&text).unwrap().config, cfg);

        for (value, valid) in [
            (0.0, true),
            (1.0, true),
            (-0.1, false),
            (1.1, false),
            (f64::NAN, false),
        ] {
            cfg.ai.language_check.min_confidence = value;
            let reported = cfg
                .validate()
                .errors
                .iter()
                .any(|e| e.path == "ai.language_check.min_confidence");
            assert_eq!(reported, !valid, "{value}");
        }
    }

    // spec: AI-035 [M4]
    // Ausführung je Frage im Profil: Rundreise über die Datei, ohne Eintrag kein Schlüssel in der Datei; fehlendes Modell
    // ist nur bei einer aktiven Frage ein Fehler.
    #[test]
    fn routing_per_question_roundtrips_and_leftover_entries_do_not_block_saving() {
        let fixture = r#"schema_version = 2
[ai]
active_questions = ["page-type"]
[ai.routing.page-type]
mode = "decisions-api"
[ai.routing.own-question]
mode = "structured-output"
model = { provider = "anthropic", model = "mock", endpoint = "messages" }
[ai.routing.deleted-question]
mode = "structured-output"
"#;
        let mut cfg = CrawlConfig::load_str(fixture).unwrap().config;
        assert_eq!(
            cfg.ai.routing["page-type"].mode,
            QuestionRoutingMode::DecisionsApi
        );
        assert_eq!(
            cfg.ai.routing["own-question"]
                .model
                .as_ref()
                .unwrap()
                .provider,
            "anthropic"
        );
        let text = cfg.to_osconfig_string().unwrap();
        assert_eq!(CrawlConfig::load_str(&text).unwrap().config, cfg);
        let routing_errors = |cfg: &CrawlConfig| {
            cfg.validate()
                .errors
                .into_iter()
                .filter(|e| e.path.starts_with("ai.routing"))
                .map(|e| e.path)
                .collect::<Vec<_>>()
        };
        assert!(routing_errors(&cfg).is_empty());
        cfg.ai.active_questions.push("deleted-question".into());
        assert_eq!(routing_errors(&cfg), ["ai.routing.deleted-question.model"]);
        let empty = CrawlConfig::default().to_osconfig_string().unwrap();
        assert!(!empty.contains("ai.routing"));
    }

    // spec: AI-037 [M4]
    // K4-103 (M4-D02a-N2): Schwellwerte 0–1 einschließlich, Band „von ≤ bis“; ungültige Werte → Feldfehler am Feld,
    // gültige Grenzwerte (0, 1, gleiches Band) ohne Fehler.
    #[test]
    fn invalid_thresholds_are_field_errors() {
        let mut cfg = CrawlConfig::default();
        let set = |cfg: &mut CrawlConfig, t: QuestionThresholds| {
            cfg.ai.thresholds.insert("q".into(), t);
        };
        set(
            &mut cfg,
            QuestionThresholds {
                true_at: Some(1.0),
                uncertain: Some([0.0, 0.0]),
                low_confidence_below: Some(0.0),
                below: Some(1.5),
            },
        );
        assert!(cfg.ai.threshold_issues().is_empty());
        assert!(!cfg
            .validate()
            .errors
            .iter()
            .any(|e| e.path.starts_with("ai.thresholds")));
        for (t, field) in [
            (
                QuestionThresholds {
                    true_at: Some(1.5),
                    ..Default::default()
                },
                "true_at",
            ),
            (
                QuestionThresholds {
                    true_at: Some(-0.1),
                    ..Default::default()
                },
                "true_at",
            ),
            (
                QuestionThresholds {
                    uncertain: Some([0.7, 0.3]),
                    ..Default::default()
                },
                "uncertain",
            ),
            (
                QuestionThresholds {
                    uncertain: Some([0.2, 1.2]),
                    ..Default::default()
                },
                "uncertain",
            ),
            (
                QuestionThresholds {
                    low_confidence_below: Some(2.0),
                    ..Default::default()
                },
                "low_confidence_below",
            ),
            (
                QuestionThresholds {
                    below: Some(-1.0),
                    ..Default::default()
                },
                "below",
            ),
        ] {
            set(&mut cfg, t);
            let report = cfg.validate();
            assert!(
                report
                    .errors
                    .iter()
                    .any(|e| e.path == format!("ai.thresholds.q.{field}")),
                "{field}: {:?}",
                report.errors
            );
        }
    }
}
