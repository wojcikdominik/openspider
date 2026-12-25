//! Redirect-Mapping für Relaunches (08 AI-080 bis AI-084): alte Adressen, passende neue Adressen, Prüfung und Export.
//!
//! * [`files`]: Quelle und Ziel aus älteren Crawl-Dateien.
//! * [`normalize`]: Host-Umschreibung und Vergleichsformen von Pfad, Slug und Title.
//! * [`source`]: alte Adressen aus einer Liste (TXT/CSV).
//! * [`candidates`]: Kandidaten in der Reihenfolge `exact-path`, `slug`, `title`, `embedding` (AI-081).
//! * [`resolve`]: Schwellen, Ersatzziele, Alternativen (AI-083); rechnet nur und braucht nie eine Anfrage.
//! * [`export`]: Prüfungen und Ausgabe als `.htaccess`, nginx und CSV (AI-084).
//! * [`run`]: Lauf mit Embeddings und KI-Bestätigung über die Decision-Engine (AI-082).
pub mod candidates;
pub mod export;
pub mod files;
pub mod normalize;
pub mod resolve;
pub mod run;
pub mod source;

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::decisions::format::QuestionDef;

/// Höchstzahl der Kandidaten je alter Adresse (AI-081).
pub const MAX_CANDIDATES: usize = 10;
/// Kennung der Vorlage der KI-Bestätigung (AI-082).
pub const QUESTION_ID: &str = "redirect-target";
const QUESTION_JSON: &str =
    include_str!("../../../../../resources/ai/questions/system/redirect-target.json");

/// Die mitgelieferte Vorlage der KI-Bestätigung. Sie steht nicht in der Fragenbibliothek, weil sie nur mit Kandidaten läuft.
pub fn question() -> &'static QuestionDef {
    static QUESTION: OnceLock<QuestionDef> = OnceLock::new();
    QUESTION.get_or_init(|| {
        crate::decisions::format::parse(QUESTION_JSON).expect("bundled redirect-target is valid")
    })
}

/// Ist `question` die mitgelieferte Vorlage?
pub fn is_question(other: &QuestionDef) -> bool {
    other.id == QUESTION_ID && other == question()
}

/// Schlüssel in `crawl_meta`: Einstellungen des Mappings ([`RedirectSettings`]).
pub const SETTINGS_KEY: &str = "ai.redirects.settings";

/// Woher die alten Adressen kommen (AI-080).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SourceSpec {
    /// Frühere Crawl-Datei.
    Crawl { path: PathBuf },
    /// URL-Liste (TXT/CSV).
    List { path: PathBuf },
}

/// Umschreibung eines Hosts, z. B. `www.alt.de` → `www.neu.de`; Schema und Port dürfen dabeistehen.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HostRewrite {
    pub from: String,
    pub to: String,
}

/// Verfahren (AI-081, AI-083).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    ExactPath,
    Slug,
    Title,
    Embedding,
    Llm,
    FallbackParent,
    FallbackDefault,
    Manual,
}

impl Method {
    /// Wert der Spalte `Method`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExactPath => "exact-path",
            Self::Slug => "slug",
            Self::Title => "title",
            Self::Embedding => "embedding",
            Self::Llm => "llm",
            Self::FallbackParent => "fallback-parent",
            Self::FallbackDefault => "fallback-default",
            Self::Manual => "manual",
        }
    }
    pub fn is_fallback(self) -> bool {
        matches!(self, Self::FallbackParent | Self::FallbackDefault)
    }
}

/// Einzeln abschaltbare Verfahren (AI-081).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Methods {
    pub exact_path: bool,
    pub slug: bool,
    pub title: bool,
    pub embedding: bool,
}

impl Default for Methods {
    fn default() -> Self {
        Self {
            exact_path: true,
            slug: true,
            title: true,
            embedding: true,
        }
    }
}

/// Ersatzziel für `Unmapped` (AI-083).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fallback {
    #[default]
    None,
    /// Nächsthöhere Verzeichnisebene, sonst die Standardseite (falls gesetzt).
    Parent,
    /// Immer die Standardseite.
    Default,
}

/// Einstellungen, die ohne neue Zuordnung wirken (AI-083: „ohne Requests“).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Thresholds {
    pub accept: f64,
    pub review: f64,
    pub fallback: Fallback,
    pub default_page: Option<String>,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            accept: 0.85,
            review: 0.5,
            fallback: Fallback::None,
            default_page: None,
        }
    }
}

/// Einstellungen eines Mappings (AI-080 bis AI-083).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedirectSettings {
    pub source: SourceSpec,
    /// Crawl-Datei der neuen Website; ohne = die geöffnete.
    #[serde(default)]
    pub target: Option<PathBuf>,
    #[serde(default)]
    pub host_rewrites: Vec<HostRewrite>,
    #[serde(default)]
    pub source_segment: Option<String>,
    #[serde(default)]
    pub source_regex: Option<String>,
    #[serde(default)]
    pub target_segment: Option<String>,
    #[serde(default)]
    pub target_regex: Option<String>,
    #[serde(default)]
    pub methods: Methods,
    #[serde(default = "default_candidates")]
    pub max_candidates: usize,
    #[serde(default = "default_similarity")]
    pub min_similarity: f64,
    #[serde(default = "default_excerpt")]
    pub excerpt_chars: u32,
    #[serde(default)]
    pub thresholds: Thresholds,
}

fn default_candidates() -> usize {
    5
}
fn default_similarity() -> f64 {
    0.5
}
fn default_excerpt() -> u32 {
    600
}

impl RedirectSettings {
    pub fn new(source: SourceSpec) -> Self {
        Self {
            source,
            target: None,
            host_rewrites: Vec::new(),
            source_segment: None,
            source_regex: None,
            target_segment: None,
            target_regex: None,
            methods: Methods::default(),
            max_candidates: default_candidates(),
            min_similarity: default_similarity(),
            excerpt_chars: default_excerpt(),
            thresholds: Thresholds::default(),
        }
    }

    /// Name des ersten ungültigen Felds (wie im JSON).
    pub fn invalid_field(&self) -> Option<&'static str> {
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        let t = &self.thresholds;
        let regex_ok = |r: &Option<String>| {
            r.as_deref()
                .is_none_or(|r| fancy_regex::Regex::new(r).is_ok())
        };
        let page_ok = t
            .default_page
            .as_deref()
            .is_none_or(|p| normalize::parse(p).is_some());
        let checks = [
            (
                (1..=MAX_CANDIDATES).contains(&self.max_candidates),
                "maxCandidates",
            ),
            (unit(self.min_similarity), "minSimilarity"),
            ((1..=10_000).contains(&self.excerpt_chars), "excerptChars"),
            (unit(t.accept), "accept"),
            (unit(t.review) && t.review <= t.accept, "review"),
            (page_ok, "defaultPage"),
            (
                t.fallback != Fallback::Default || t.default_page.is_some(),
                "defaultPage",
            ),
            (regex_ok(&self.source_regex), "sourceRegex"),
            (regex_ok(&self.target_regex), "targetRegex"),
            (
                self.host_rewrites.iter().all(normalize::rewrite_is_valid),
                "hostRewrites",
            ),
        ];
        checks.into_iter().find(|(ok, _)| !ok).map(|(_, name)| name)
    }
}

/// Alte Seite.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OldPage {
    pub address: String,
    pub status_code: Option<u16>,
    pub title: Option<String>,
    pub h1: Option<String>,
    pub text: Option<String>,
    /// Kennung in der alten Crawl-Datei (für deren Seitenvektoren).
    #[serde(default)]
    pub url_id: Option<i64>,
    /// Vom Quell-Filter ausgeschlossen.
    #[serde(default)]
    pub excluded: bool,
}

/// Seite der neuen Website.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewPage {
    pub url_id: i64,
    pub address: String,
    pub title: Option<String>,
    pub h1: Option<String>,
    pub text: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-082
    #[test]
    fn bundled_template_has_ten_candidates_and_its_own_task() {
        let q = question();
        let values: Vec<_> = q.choices.iter().flatten().map(|c| &*c.value).collect();
        assert_eq!(values.len(), MAX_CANDIDATES + 1);
        assert_eq!((values[0], values[9], values[10]), ("c1", "c10", "none"));
        assert_eq!(
            crate::decisions::routing::task_of(q),
            crate::catalog::TaskType::RedirectConfirm
        );
    }

    // spec: AI-081, AI-083
    #[test]
    fn settings_have_the_documented_defaults_and_limits() {
        let base = RedirectSettings::new(SourceSpec::List { path: "x".into() });
        let json = r#"{"source":{"kind":"list","path":"x"}}"#;
        assert_eq!(
            serde_json::from_str::<RedirectSettings>(json).unwrap(),
            base
        );
        assert_eq!((base.max_candidates, base.min_similarity), (5, 0.5));
        assert_eq!(
            (base.thresholds.accept, base.thresholds.review),
            (0.85, 0.5)
        );
        assert_eq!(base.excerpt_chars, 600);
        assert_eq!(base.invalid_field(), None);
        let wrong = |change: fn(&mut RedirectSettings)| {
            let mut s = base.clone();
            change(&mut s);
            s.invalid_field()
        };
        assert_eq!(wrong(|s| s.max_candidates = 11), Some("maxCandidates"));
        assert_eq!(wrong(|s| s.max_candidates = 0), Some("maxCandidates"));
        assert_eq!(wrong(|s| s.thresholds.review = 0.9), Some("review"));
        assert_eq!(
            wrong(|s| s.source_regex = Some("(".into())),
            Some("sourceRegex")
        );
        assert_eq!(
            wrong(|s| s.thresholds.fallback = Fallback::Default),
            Some("defaultPage")
        );
    }
}
