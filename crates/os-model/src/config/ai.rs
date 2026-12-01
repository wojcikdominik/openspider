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
    /// Automatische Ausführung der aktiven Fragen während des Crawls (08 AI-039, Nutzerentscheidung E-6 a; M4-D05):
    /// Standard an – wirkt, sobald Fragen aktiv sind; aus = erst „KI-Analyse starten“.
    pub auto_run: DefaultOn,
    /// Option „KI-Eingaben speichern“ (08 AI-032, Nachtrag K4-24; M4-D05): Standard an, wirkt nur mit Schalter
    /// „KI (Vorschau)“; die Engine legt dann je interner HTML-Seite mit Status 200 die aufbereiteten Eingaben ab.
    pub store_inputs: DefaultOn,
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
            similarity_enabled: false,
            similarity_threshold: 0.95,
            low_relevance_enabled: false,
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
}
