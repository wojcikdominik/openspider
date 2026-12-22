//! Vorbereitete Schlüssel des Bündelpakets R0a (docs/plan/M4.md 4.7.1): Sie werden geladen, gespeichert und geprüft, haben
//! aber noch keine Wirkung und keinen Eintrag in Oberfläche oder CLI-Hilfe (05 UI-004, K4-106).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::enums::string_enum;

/// Abschnitte und Schlüssel, die noch kein Paket freigeschaltet hat. `--help set`, Vorschläge bei Tippfehlern und
/// Schlüssellisten nennen sie nicht; ein Profil oder `--set` darf sie setzen. Das Fachpaket streicht seine Zeile hier.
pub const PREPARED_KEYS: &[&str] = &[
    // Social-Tab (03 TECH-320, TECH-323)
    "extraction.social",
    "extraction.social_images",
    "social",
    // BILD (08 AI-026)
    "ai.images",
    // DataForSEO (09): B01 und die übrigen Pakete
    "link_metrics",
    "dataforseo",
];

/// Ob `key` ein noch nicht freigeschalteter Schlüssel ist oder in einem solchen Abschnitt liegt.
pub fn is_prepared_key(key: &str) -> bool {
    PREPARED_KEYS.iter().any(|p| {
        key.strip_prefix(p)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

/// Grenzwerte der Social-Bilder (03 TECH-323).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SocialConfig {
    /// Kleinste Kantenlänge in Pixeln.
    pub image_min_px: u32,
    /// Empfohlene Mindestbreite für große Vorschauen.
    pub image_recommended_width: u32,
    /// Empfohlene Mindesthöhe für große Vorschauen.
    pub image_recommended_height: u32,
    /// Höchste Dateigröße in Bytes.
    pub image_max_bytes: u64,
}

impl Default for SocialConfig {
    fn default() -> Self {
        SocialConfig {
            image_min_px: 200,
            image_recommended_width: 1200,
            image_recommended_height: 630,
            image_max_bytes: 5 * 1024 * 1024,
        }
    }
}

/// Bilder für KI-Läufe (08 AI-026).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct AiImagesConfig {
    /// Externe Bilder einbeziehen, sofern der Crawl sie mit 200 geprüft hat.
    pub include_external: bool,
}

string_enum! {
    /// Anbieter der neutralen Linkspalten (09 D4S-033).
    pub enum PrimaryLinkProvider {
        DataForSeo => "dataforseo",
        Ahrefs => "ahrefs",
        Majestic => "majestic",
        Moz => "moz",
    }
}

/// Neutrale Linkspalten (09 D4S-033).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct NeutralLinkMetricsConfig {
    /// Primärer Linkanbieter; nicht gesetzt = der erste verbundene.
    pub primary_provider: Option<PrimaryLinkProvider>,
}

string_enum! {
    /// Umgang mit URLs, die einen Query-String haben (09 D4S-010).
    #[derive(Default)]
    pub enum DfsQueryStrings {
        #[default]
        Skip => "skip",
        Allowed => "allowed",
        All => "all",
    }
}

string_enum! {
    /// Abrufstrategie der Ranked Keywords (09 D4S-023).
    #[derive(Default)]
    pub enum DfsLabsStrategy {
        #[default]
        Auto => "auto",
        Url => "url",
        Domain => "domain",
    }
}

string_enum! {
    /// Ebene der Backlink-Kennzahlen (09 D4S-030, D4S-031).
    pub enum DfsBacklinkLevel {
        Url => "url",
        Subdomain => "subdomain",
        Domain => "domain",
    }
}

string_enum! {
    /// Rank-Skala (09 D4S-030).
    #[derive(Default)]
    pub enum DfsRankScale {
        #[default]
        OneHundred => "one_hundred",
        OneThousand => "one_thousand",
    }
}

string_enum! {
    /// Gerät der SERP-Abfrage (09 D4S-041).
    #[derive(Default)]
    pub enum DfsDevice {
        #[default]
        Desktop => "desktop",
        Mobile => "mobile",
    }
}

string_enum! {
    /// SERP-Modus (09 D4S-044).
    #[derive(Default)]
    pub enum DfsSerpMode {
        #[default]
        Auto => "auto",
        Live => "live",
        Standard => "standard",
        Priority => "priority",
    }
}

string_enum! {
    /// Betriebssystem der SERP-Abfrage (09 D4S-045).
    pub enum DfsOs {
        Windows => "windows",
        MacOs => "macos",
        Android => "android",
        Ios => "ios",
    }
}

string_enum! {
    /// Quelle der Keywords für die LLM-Analyse (09 D4S-052).
    #[derive(Default)]
    pub enum DfsKeywordSource {
        #[default]
        Labs => "labs",
        List => "list",
    }
}

/// DataForSEO (09): Module und gemeinsame Optionen. Zugangsdaten und Teilbudgets stehen nicht hier.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DataForSeoConfig {
    /// Sandbox statt Produktiv-API (D4S-003).
    pub sandbox: bool,
    /// Markt (D4S-007).
    pub market: DfsMarketConfig,
    /// Senderegeln (D4S-010, D4S-040).
    pub send: DfsSendConfig,
    /// Standard-Tasks (D4S-008).
    pub tasks: DfsTasksConfig,
    /// Ergebnis-Cache (D4S-015, D4S-016).
    pub cache: DfsCacheConfig,
    /// Modul Labs.
    pub labs: DfsLabsConfig,
    /// Modul Backlinks.
    pub backlinks: DfsBacklinksConfig,
    /// Modul SERP.
    pub serp: DfsSerpConfig,
    /// Modul LLM Mentions.
    pub llm: DfsLlmConfig,
}

/// Markt aus Land und Sprache (09 D4S-007).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsMarketConfig {
    /// Land (`location_code`).
    pub location_code: Option<u32>,
    /// Sprache (`language_code`).
    pub language_code: Option<String>,
}

/// Senderegeln (09 D4S-010, D4S-040).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsSendConfig {
    /// URLs mit Query-String.
    pub query_strings: DfsQueryStrings,
    /// Erlaubte Parameternamen (`query_strings = "allowed"`).
    pub allowed_params: Vec<String>,
    /// Keywords mit Suchoperatoren senden.
    pub allow_operators: bool,
}

/// Standard-Tasks (09 D4S-008).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsTasksConfig {
    /// Maximale Wartezeit auf Ergebnisse in Minuten.
    pub max_wait_minutes: u32,
}

impl Default for DfsTasksConfig {
    fn default() -> Self {
        DfsTasksConfig {
            max_wait_minutes: 60,
        }
    }
}

/// Ergebnis-Cache (09 D4S-015, D4S-016); Alter in Tagen, 0 = Cache nie verwenden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsCacheConfig {
    /// Höchstalter Labs.
    pub labs_max_age_days: u32,
    /// Höchstalter Backlinks.
    pub backlinks_max_age_days: u32,
    /// Höchstalter SERP.
    pub serp_max_age_days: u32,
    /// Höchstalter LLM Mentions.
    pub llm_max_age_days: u32,
    /// Cache übernehmen aus: `previous`, `none` oder eine Crawl-Kennung.
    pub reuse_from: String,
}

impl DfsCacheConfig {
    /// Letzter Crawl desselben Projekts.
    pub const REUSE_PREVIOUS: &'static str = "previous";
    /// Keine Übernahme.
    pub const REUSE_NONE: &'static str = "none";
}

impl Default for DfsCacheConfig {
    fn default() -> Self {
        DfsCacheConfig {
            labs_max_age_days: 30,
            backlinks_max_age_days: 7,
            serp_max_age_days: 1,
            llm_max_age_days: 30,
            reuse_from: Self::REUSE_PREVIOUS.into(),
        }
    }
}

/// Abfrageumfang eines Moduls (09 D4S-017).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsScopeConfig {
    /// Auch nicht indexierbare URLs.
    pub include_non_indexable: bool,
    /// Auch Nicht-200-URLs.
    pub include_non_200: bool,
    /// Nur URLs dieses Segments.
    pub segment: Option<String>,
    /// Höchstzahl der URLs.
    pub max_urls: u32,
}

impl Default for DfsScopeConfig {
    fn default() -> Self {
        DfsScopeConfig {
            include_non_indexable: false,
            include_non_200: false,
            segment: None,
            max_urls: 10_000,
        }
    }
}

/// Modul Labs (09 D4S-020 bis D4S-025).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsLabsConfig {
    /// Modul einschalten.
    pub enabled: bool,
    /// Abfrageumfang.
    pub scope: DfsScopeConfig,
    /// Abrufstrategie.
    pub strategy: DfsLabsStrategy,
    /// Höchstzahl der Keywords beim Domain-Abzug.
    pub domain_max_keywords: u32,
    /// Keywords je URL.
    pub limit: u32,
    /// Maximale Position; nicht gesetzt = kein Filter.
    pub max_position: Option<u32>,
    /// Mindest-Suchvolumen; nicht gesetzt = kein Filter.
    pub min_search_volume: Option<u32>,
    /// Synonyme zusammenfassen.
    pub ignore_synonyms: bool,
    /// AI-Overview-Referenzen zählen.
    pub ai_overview_references: bool,
    /// Verlorene Keywords abfragen.
    pub lost_keywords: bool,
    /// Clickstream-Daten abfragen.
    pub clickstream: bool,
    /// Vorab per Bulk-Schätzung filtern.
    pub bulk_prefilter: bool,
    /// Rankende Seiten der Domain abrufen.
    pub relevant_pages: bool,
    /// Höchstzahl rankender Seiten.
    pub relevant_pages_max: u32,
    /// In DataForSEO entdeckte neue URLs crawlen.
    pub crawl_new_urls: bool,
}

impl Default for DfsLabsConfig {
    fn default() -> Self {
        DfsLabsConfig {
            enabled: false,
            scope: DfsScopeConfig::default(),
            strategy: DfsLabsStrategy::Auto,
            domain_max_keywords: 100_000,
            limit: 100,
            max_position: None,
            min_search_volume: None,
            ignore_synonyms: false,
            ai_overview_references: false,
            lost_keywords: false,
            clickstream: false,
            bulk_prefilter: true,
            relevant_pages: false,
            relevant_pages_max: 1_000,
            crawl_new_urls: false,
        }
    }
}

/// Modul Backlinks (09 D4S-030 bis D4S-032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsBacklinksConfig {
    /// Modul einschalten.
    pub enabled: bool,
    /// Abfrageumfang.
    pub scope: DfsScopeConfig,
    /// Ebenen.
    pub levels: Vec<DfsBacklinkLevel>,
    /// Rank-Skala.
    pub rank_scale: DfsRankScale,
    /// Interne Backlinks ausschließen.
    pub exclude_internal: bool,
    /// Indirekte Links einbeziehen.
    pub include_indirect: bool,
    /// Neue und verlorene Links abfragen.
    pub new_lost: bool,
    /// Zeitraum neuer und verlorener Links in Tagen.
    pub new_lost_days: u32,
    /// Filter „Lost Backlinks“: mindestens verlorene Backlinks.
    pub lost_min: u32,
    /// Filter „Lost Backlinks“: mehr verloren als gewonnen.
    pub lost_more_than_gained: bool,
}

impl Default for DfsBacklinksConfig {
    fn default() -> Self {
        DfsBacklinksConfig {
            enabled: false,
            scope: DfsScopeConfig::default(),
            levels: vec![DfsBacklinkLevel::Url],
            rank_scale: DfsRankScale::OneHundred,
            exclude_internal: true,
            include_indirect: true,
            new_lost: false,
            new_lost_days: 30,
            lost_min: 5,
            lost_more_than_gained: true,
        }
    }
}

/// Modul SERP (09 D4S-041 bis D4S-048).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsSerpConfig {
    /// Modul einschalten.
    pub enabled: bool,
    /// Abfrageumfang.
    pub scope: DfsScopeConfig,
    /// Gerät.
    pub device: DfsDevice,
    /// Ergebnistiefe in Zehnerschritten.
    pub depth: u32,
    /// Asynchrone AI Overviews laden.
    pub async_ai_overview: bool,
    /// Ausführungsmodus.
    pub mode: DfsSerpMode,
    /// SERP-Ort (`location_code`) statt des Lands des Markts.
    pub location_override: Option<u32>,
    /// Koordinate „Breite,Länge,Radius“ statt des Lands des Markts.
    pub coordinate: Option<String>,
    /// Betriebssystem.
    pub os: Option<DfsOs>,
    /// Google-Domain; nicht gesetzt = automatisch.
    pub se_domain: Option<String>,
    /// Keywords je Seite.
    pub keywords_per_page: u32,
    /// AI Mode prüfen.
    pub ai_mode: bool,
}

impl Default for DfsSerpConfig {
    fn default() -> Self {
        DfsSerpConfig {
            enabled: false,
            scope: DfsScopeConfig::default(),
            device: DfsDevice::Desktop,
            depth: 20,
            async_ai_overview: true,
            mode: DfsSerpMode::Auto,
            location_override: None,
            coordinate: None,
            os: None,
            se_domain: None,
            keywords_per_page: 1,
            ai_mode: false,
        }
    }
}

/// Modul LLM Mentions (09 D4S-050 bis D4S-054).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DfsLlmConfig {
    /// Modul einschalten.
    pub enabled: bool,
    /// Abfrageumfang.
    pub scope: DfsScopeConfig,
    /// Domain-Kennzahlen.
    pub domain_metrics: bool,
    /// Zusätzlich nur Quellenzitate.
    pub sources_only: bool,
    /// Seiten-Erwähnungen.
    pub page_mentions: bool,
    /// Höchstzahl der Seiten.
    pub max_pages: u32,
    /// Mitzitierte fremde Seiten laden.
    pub co_cited_pages: bool,
    /// Keyword-Analyse.
    pub keyword_analysis: bool,
    /// Keyword-Quelle.
    pub keyword_source: DfsKeywordSource,
    /// Zahl der Keywords aus Labs.
    pub top_n: u32,
    /// Ergebnisse je Keyword.
    pub results_per_keyword: u32,
    /// Wettbewerber-Domains.
    pub competitors: Vec<String>,
    /// Thema (Keyword) des Wettbewerbervergleichs.
    pub topic: Option<String>,
    /// Verlauf abrufen.
    pub history: bool,
}

impl DfsLlmConfig {
    /// Höchstzahl der Wettbewerber (D4S-053).
    pub const MAX_COMPETITORS: usize = 9;
}

impl Default for DfsLlmConfig {
    fn default() -> Self {
        DfsLlmConfig {
            enabled: false,
            scope: DfsScopeConfig::default(),
            domain_metrics: true,
            sources_only: false,
            page_mentions: false,
            max_pages: 1_000,
            co_cited_pages: false,
            keyword_analysis: false,
            keyword_source: DfsKeywordSource::Labs,
            top_n: 20,
            results_per_keyword: 10,
            competitors: Vec::new(),
            topic: None,
            history: false,
        }
    }
}

/// `Breite,Länge,Radius` als Dezimalzahlen im gültigen Bereich (09 D4S-045).
fn is_coordinate(text: &str) -> bool {
    let parts: Option<Vec<f64>> = text.split(',').map(|p| p.trim().parse().ok()).collect();
    matches!(parts.as_deref(), Some([lat, lng, radius])
        if lat.abs() <= 90.0 && lng.abs() <= 180.0 && radius.is_finite() && *radius > 0.0)
}

impl DataForSeoConfig {
    /// Verstöße, die kein Ganzzahlbereich ausdrückt: Feldpfad und Meldung (deutsch).
    pub fn issues(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut bad = |path: String, message: &str| out.push((path, message.to_string()));
        for (path, value) in [
            (
                "dataforseo.market.language_code",
                &self.market.language_code,
            ),
            ("dataforseo.labs.scope.segment", &self.labs.scope.segment),
            (
                "dataforseo.backlinks.scope.segment",
                &self.backlinks.scope.segment,
            ),
            ("dataforseo.serp.scope.segment", &self.serp.scope.segment),
            ("dataforseo.llm.scope.segment", &self.llm.scope.segment),
            ("dataforseo.serp.se_domain", &self.serp.se_domain),
            ("dataforseo.llm.topic", &self.llm.topic),
        ] {
            if value.as_ref().is_some_and(|v| v.trim().is_empty()) {
                bad(path.into(), "darf nicht leer sein");
            }
        }
        for (path, list) in [
            ("dataforseo.send.allowed_params", &self.send.allowed_params),
            ("dataforseo.llm.competitors", &self.llm.competitors),
        ] {
            for (i, entry) in list.iter().enumerate() {
                if entry.trim().is_empty() {
                    bad(format!("{path}[{i}]"), "darf nicht leer sein");
                }
            }
        }
        if self.llm.competitors.len() > DfsLlmConfig::MAX_COMPETITORS {
            bad(
                "dataforseo.llm.competitors".into(),
                "höchstens 9 Wettbewerber-Domains",
            );
        }
        let reuse = self.cache.reuse_from.as_str();
        if ![DfsCacheConfig::REUSE_PREVIOUS, DfsCacheConfig::REUSE_NONE].contains(&reuse)
            && reuse.parse::<crate::ids::CrawlId>().is_err()
        {
            bad(
                "dataforseo.cache.reuse_from".into(),
                "muss \"previous\", \"none\" oder eine Crawl-Kennung sein",
            );
        }
        if !self.serp.depth.is_multiple_of(10) {
            bad(
                "dataforseo.serp.depth".into(),
                "muss ein Vielfaches von 10 sein",
            );
        }
        if self
            .serp
            .coordinate
            .as_ref()
            .is_some_and(|c| !is_coordinate(c))
        {
            bad(
                "dataforseo.serp.coordinate".into(),
                "muss die Form Breite,Länge,Radius haben (z. B. 52.52,13.40,10)",
            );
        }
        let fits = match (self.serp.device, self.serp.os) {
            (_, None) => true,
            (DfsDevice::Desktop, Some(os)) => matches!(os, DfsOs::Windows | DfsOs::MacOs),
            (DfsDevice::Mobile, Some(os)) => matches!(os, DfsOs::Android | DfsOs::Ios),
        };
        if !fits {
            bad(
                "dataforseo.serp.os".into(),
                "passt nicht zum Gerät (desktop: windows, macos; mobile: android, ios)",
            );
        }
        out
    }
}
