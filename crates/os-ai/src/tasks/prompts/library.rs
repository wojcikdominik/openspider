//! Prompt-Bibliothek (04 INTEG-168, INTEG-169, INTEG-190): mitgelieferte Vorlagen und das Dateiformat, in dem eigene Prompts
//! gespeichert, exportiert und importiert werden. Beide sind dieselbe Datei; ihr Schema steht in
//! `resources/ai/schemas/prompt-library.schema.json`.
//!
//! Modelle stehen nur in der Datei `resources/ai/prompt-library.json`, nie im Code.
use std::collections::{BTreeMap, BTreeSet};

use os_model::ai::prompts::{PromptDef, PromptIssue};
use os_model::CrawlConfig;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Mitgelieferte Vorlagen (Reiter „System“).
pub const BUNDLED: &str = include_str!("../../../../../resources/ai/prompt-library.json");
/// Fassung des Dateiformats.
pub const FORMAT_VERSION: u32 = 1;

/// Felder aus [`PromptDef::other`], die zum Dateiformat gehören. Alles andere bleibt beim Export weg: Ein unbekanntes Feld könnte
/// Zugangsdaten enthalten.
const EXPORTED_OTHER: [&str; 3] = ["version", "minAppVersion", "ignoreProviderSystemPrompt"];

/// Angaben eines Anbieters auf oberster Ebene der Datei.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPart {
    /// System-Prompt für alle Prompts des Anbieters (INTEG-177); wird nur mitgeführt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_system_prompt: Option<String>,
    /// „Prompts auch bei leerer Eingabe senden“ (INTEG-190).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_send_empty_input: Option<bool>,
}

/// Eine Bibliotheksdatei.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptLibrary {
    pub format_version: u32,
    /// Stand der mitgelieferten Vorlagen; fehlt in exportierten Dateien.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<String, ProviderPart>,
    pub prompts: Vec<PromptDef>,
}

impl Default for PromptLibrary {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            version: None,
            providers: BTreeMap::new(),
            prompts: Vec::new(),
        }
    }
}

/// Warum eine Datei keine Bibliothek ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryError {
    /// Kein JSON bzw. andere Form; technische Ursache.
    Unreadable(String),
    /// Format einer neueren Version.
    Format(u32),
    /// Prompt, der eine neuere Version braucht: Name und Version.
    TooNew { prompt: String, version: String },
    /// Kennung kommt bei diesem Anbieter zweimal vor.
    Duplicate { provider: String, id: String },
    /// Ein Prompt ist unzulässig.
    Prompt { prompt: String, issue: PromptIssue },
}

impl LibraryError {
    pub fn message_de(&self) -> String {
        match self {
            Self::Unreadable(e) => format!("Keine Prompt-Bibliothek: {e}"),
            Self::Format(n) => format!("Dateiformat {n} wird nicht unterstützt"),
            Self::TooNew { prompt, version } => {
                format!("„{prompt}“ braucht OpenSpider {version} oder neuer")
            }
            Self::Duplicate { provider, id } => {
                format!("Kennung {id} kommt für {provider} mehrfach vor")
            }
            Self::Prompt { prompt, issue } => format!("„{prompt}“: {}", issue.message_de()),
        }
    }
    pub fn message_en(&self) -> String {
        match self {
            Self::Unreadable(e) => format!("Not a prompt library: {e}"),
            Self::Format(n) => format!("File format {n} is not supported"),
            Self::TooNew { prompt, version } => {
                format!("\"{prompt}\" needs OpenSpider {version} or later")
            }
            Self::Duplicate { provider, id } => {
                format!("ID {id} appears more than once for {provider}")
            }
            Self::Prompt { prompt, issue } => format!("\"{prompt}\": {}", issue.message_en()),
        }
    }
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message_de())
    }
}

/// `major.minor.patch`; Vorabkennungen zählen nicht (eine Beta von 1.2.0 kann, was 1.2.0 kann).
fn release(version: &str) -> Option<[u64; 3]> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

/// Braucht `needed` eine neuere Version als `app`? Entwicklungsstände (0.x) können alles.
fn too_new(needed: &str, app: &str) -> bool {
    match (release(needed), release(app)) {
        (Some(needed), Some(app)) => app[0] > 0 && needed > app,
        _ => false,
    }
}

/// Befunde, die vom Profil abhängen, in das der Prompt erst noch kommt.
fn depends_on_profile(issue: &PromptIssue) -> bool {
    matches!(
        issue,
        PromptIssue::UnknownExtractor(_) | PromptIssue::HtmlNotStored(_)
    )
}

impl PromptLibrary {
    /// Liest und prüft eine Datei für die Version `app`.
    pub fn parse(text: &str, app: &str) -> Result<Self, LibraryError> {
        let value: Value =
            serde_json::from_str(text).map_err(|e| LibraryError::Unreadable(e.to_string()))?;
        if let Some(n) = value.get("formatVersion").and_then(Value::as_u64) {
            if n != u64::from(FORMAT_VERSION) {
                return Err(LibraryError::Format(u32::try_from(n).unwrap_or(u32::MAX)));
            }
        }
        let library: Self =
            serde_json::from_value(value).map_err(|e| LibraryError::Unreadable(e.to_string()))?;
        let profile = CrawlConfig::default();
        let mut seen = BTreeSet::new();
        for def in &library.prompts {
            let prompt = title(def);
            let needed = def.other.get("minAppVersion").and_then(Value::as_str);
            if let Some(version) = needed.filter(|v| too_new(v, app)) {
                return Err(LibraryError::TooNew {
                    prompt,
                    version: version.to_string(),
                });
            }
            if !seen.insert((&def.provider, &def.id)) {
                return Err(LibraryError::Duplicate {
                    provider: def.provider.clone(),
                    id: def.id.clone(),
                });
            }
            let mut issues = def.issues(&profile).into_iter();
            if let Some(issue) = issues.find(|i| i.blocks() && !depends_on_profile(i)) {
                return Err(LibraryError::Prompt { prompt, issue });
            }
        }
        Ok(library)
    }

    /// Mitgelieferte Vorlagen.
    pub fn bundled() -> Result<Self, LibraryError> {
        Self::parse(BUNDLED, "0.0.0")
    }

    /// Vorlage bzw. gespeicherter Prompt.
    pub fn find(&self, provider: &str, id: &str) -> Option<&PromptDef> {
        self.prompts
            .iter()
            .find(|p| p.provider == provider && p.id == id)
    }

    /// Legt einen Prompt ab. Gleiche Kennung beim selben Anbieter: Derselbe Prompt bleibt, wie er ist, ein anderer erhält eine neue
    /// Kennung, damit nichts überschrieben wird. Liefert die Kennung und ob etwas hinzukam.
    pub fn add(&mut self, def: &PromptDef) -> (String, bool) {
        let mut def = exported(def);
        let mut same = self
            .prompts
            .iter()
            .filter(|p| p.provider == def.provider)
            .filter(|p| {
                let renamed = PromptDef {
                    id: p.id.clone(),
                    ..def.clone()
                };
                **p == renamed
            });
        if let Some(known) = same.next() {
            return (known.id.clone(), false);
        }
        let taken: BTreeSet<&str> = self
            .prompts
            .iter()
            .filter(|p| p.provider == def.provider)
            .map(|p| p.id.as_str())
            .collect();
        def.id = free_id(&def.id, |id| taken.contains(id));
        let id = def.id.clone();
        self.prompts.push(def);
        (id, true)
    }

    /// Entfernt einen Prompt.
    pub fn remove(&mut self, provider: &str, id: &str) -> bool {
        let before = self.prompts.len();
        self.prompts
            .retain(|p| !(p.provider == provider && p.id == id));
        self.prompts.len() < before
    }

    /// Dateiinhalt. Zugangsdaten stehen nie in einem Prompt; Felder und Parameter, die welche tragen könnten, fehlen.
    pub fn to_json(&self) -> String {
        let clean = Self {
            prompts: self.prompts.iter().map(exported).collect(),
            ..self.clone()
        };
        serde_json::to_string_pretty(&clean).unwrap_or_default() + "\n"
    }
}

fn title(def: &PromptDef) -> String {
    match def.name.trim() {
        "" => def.id.clone(),
        name => name.to_string(),
    }
}

/// Klingt der Name eines Parameters nach Zugangsdaten?
fn names_a_secret(name: &str) -> bool {
    let plain: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    ["apikey", "authorization", "secret", "password", "headers"]
        .iter()
        .any(|s| plain.contains(s))
}

/// Ein Prompt mit genau den Feldern des Dateiformats.
fn exported(def: &PromptDef) -> PromptDef {
    let mut def = def.clone();
    def.other
        .retain(|key, _| EXPORTED_OTHER.contains(&key.as_str()));
    def.parameters.retain(|p| !names_a_secret(&p.name));
    def
}

/// Freie Kennung: `base`, sonst `base-2`, `base-3` …, höchstens 64 Zeichen.
fn free_id(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut id = base.to_string();
    let mut n = 1;
    while taken(&id) {
        n += 1;
        let suffix = format!("-{n}");
        let short: String = base.chars().take(64 - suffix.len()).collect();
        id = format!("{}{suffix}", short.trim_end_matches('-'));
    }
    id
}

/// Prompt für ein Profil mit den Kennungen `taken`: eigene Kennung, sonst wie in der Bibliothek.
pub fn instantiate(def: &PromptDef, taken: &BTreeSet<String>) -> PromptDef {
    let mut out = def.clone();
    out.id = free_id(&def.id, |id| taken.contains(id));
    out.enabled = true;
    // Angaben zur Datei, nicht zum Prompt.
    out.other.remove("minAppVersion");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn def(id: &str, patch: Value) -> PromptDef {
        let mut p = json!({"id": id, "name": "N", "provider": "openai", "category": "chat", "model": "m", "prompt": "Text"});
        for (k, v) in patch.as_object().unwrap() {
            p[k] = v.clone();
        }
        serde_json::from_value(p).unwrap()
    }

    // spec: INTEG-168
    #[test]
    fn a_template_gets_a_free_id_and_keeps_its_content() {
        let template = def(
            "alt-text",
            json!({"minAppVersion": "1.2.0", "version": "1.0.0"}),
        );
        let first = instantiate(&template, &BTreeSet::new());
        assert_eq!(first.id, "alt-text");
        assert!(!first.other.contains_key("minAppVersion"));
        let taken = BTreeSet::from(["alt-text".to_string(), "alt-text-2".to_string()]);
        let third = instantiate(&template, &taken);
        assert_eq!(third.id, "alt-text-3");
        assert_eq!((&third.model, &third.prompt), (&first.model, &first.prompt));
        let long = "a".repeat(64);
        assert_eq!(free_id(&long, |id| id == long).len(), 64);
    }

    // spec: INTEG-168
    #[test]
    fn a_template_for_a_later_version_is_refused() {
        let file = |version: &str| {
            json!({"formatVersion": 1, "prompts": [def("a", json!({"minAppVersion": version}))]})
                .to_string()
        };
        assert!(PromptLibrary::parse(&file("1.2.0"), "1.2.0-beta.1").is_ok());
        assert!(PromptLibrary::parse(&file("9.0.0"), "0.1.0").is_ok());
        let error = PromptLibrary::parse(&file("1.3.0"), "1.2.9").unwrap_err();
        assert_eq!(
            error.message_de(),
            "„N“ braucht OpenSpider 1.3.0 oder neuer"
        );
    }

    // spec: INTEG-169
    #[test]
    fn broken_files_name_the_reason() {
        let parse = |v: Value| PromptLibrary::parse(&v.to_string(), "1.2.0").unwrap_err();
        assert!(matches!(
            PromptLibrary::parse("{", "1.2.0"),
            Err(LibraryError::Unreadable(_))
        ));
        assert_eq!(
            parse(json!({"formatVersion": 2, "prompts": "anders"})),
            LibraryError::Format(2)
        );
        let twice = json!({"formatVersion": 1, "prompts": [def("a", json!({})), def("a", json!({"model": "x"}))]});
        assert!(matches!(parse(twice), LibraryError::Duplicate { .. }));
        let image = def(
            "a",
            json!({"category": "embeddings", "input": {"type": "image"}}),
        );
        assert!(matches!(
            parse(json!({"formatVersion": 1, "prompts": [image]})),
            LibraryError::Prompt {
                issue: PromptIssue::ImageInputUnavailable,
                ..
            }
        ));
    }

    // spec: INTEG-169
    #[test]
    fn adding_never_replaces_another_prompt() {
        let mut library = PromptLibrary::default();
        assert_eq!(library.add(&def("a", json!({}))), ("a".into(), true));
        assert_eq!(library.add(&def("a", json!({}))), ("a".into(), false));
        let other = def("a", json!({"prompt": "Anders"}));
        assert_eq!(library.add(&other), ("a-2".into(), true));
        assert_eq!(library.add(&other), ("a-2".into(), false));
        let gemini = def("a", json!({"provider": "gemini"}));
        assert_eq!(library.add(&gemini), ("a".into(), true));
        assert!(library.remove("openai", "a"));
        assert!(!library.remove("openai", "a"));
        assert_eq!(library.prompts.len(), 2);
    }

    // spec: INTEG-169
    // Eine exportierte Datei enthält weder Schlüssel noch geheime Header, auch wenn jemand sie in ein Profil geschrieben hat.
    #[test]
    fn an_export_has_no_credentials() {
        let mut library = PromptLibrary::default();
        library.prompts.push(def(
            "a",
            json!({
                "apiKey": "sk-example-1", "headers": {"X-Auth": "geheim-1"}, "version": "1.0.0",
                "parameters": [{"name": "temperature", "value": 0.2}, {"name": "api_key", "value": "sk-example-2"},
                               {"name": "extra_headers", "value": {"Authorization": "geheim-2"}}],
            }),
        ));
        let text = library.to_json();
        for secret in ["sk-example", "geheim", "apiKey", "api_key"] {
            assert!(!text.contains(secret), "{text}");
        }
        let read = PromptLibrary::parse(&text, "1.2.0").unwrap();
        assert_eq!(read.prompts[0].parameters.len(), 1);
        assert_eq!(read.prompts[0].other["version"], "1.0.0");
    }
}
