//! Tab „AI Decisions“ (08 AI-036 … AI-039; M4-D02a): eine Zeile je URL der Grundmenge G (08 Konventionen), Basisspalten
//! `Address`, `Content Type`, `Status Code`, `Indexability` (`Segment` kommt mit den Segmenten, CRAWL-134) und die
//! Spalten aller aktiven Seitenfragen samt Filtern.
//!
//! * **Aktive Fragen:** `ai.active_questions` bei `ai.enabled` (wie `os_ai::run::items::active_questions`): jede `id`
//!   zuerst gegen die mitgelieferte Bibliothek (`resources/ai/questions/library/`, dieselben Dateien, die os-ai einbettet;
//!   Systemfrage gewinnt, 08 AI-031 Nachtrag K4-63), dann gegen `ai.questions` des Profils. Bildfragen (`subject = image`)
//!   erzeugen hier keine Spalten; ihre Spalten und Filter stehen im Tab „Images“ ([`image_column_source`], AI-056).
//! * **Spalten (AI-036):** je Typ genau die Spalten aus AI-036 und `<Q> Refusal Reason` (AI-038); `<Q> Version` ist nur für
//!   den Export gedacht und in der Ansicht ausgeblendet. Wertespalten sind nur bei `Success`/`Success (cached)` gefüllt.
//!   `<Q> Probabilities` ist kompaktes JSON mit den Schlüsseln in Definitionsreihenfolge (`choices` bzw. `levels`), nicht
//!   in der gespeicherten Reihenfolge der Antwort (AI-033, Befund B2 der Abnahme D03).
//! * **Zeile je (URL, Frage):** Es gilt die Antwort der aktuellen Version der Frage; fehlt sie, die neueste gespeicherte
//!   Version (08 AI-031: ein Crawl behält die Version, mit der er analysiert wurde, bis neu analysiert wird).
//! * **Schwellwerte (AI-037):** je Feld Profil `ai.thresholds.<id>` vor `thresholds` der Definition vor Standard ([`resolve`],
//!   gleiche Regel wie `os_ai::decisions::results::resolve`, K4-72). Sie stehen als Zahlen im SQL der Spalten und Filter;
//!   eine Änderung wirkt ohne Request mit der nächsten Abfrage.
//! * **Hinweise (K4-38):** Die Statusspalten tragen dieselbe Zuordnung Statuswert → Hinweis-ID wie „AI Suggestions“.
//!
//! Dieselben Spalten erscheinen im Tab „Internal“ ([`question_columns`], Quelle in `internal.rs`), mit identischen Werten
//! (AI-036). Der Tab ist nur mit eingeschaltetem Schalter „KI (Vorschau)“ sichtbar (os-app `commands::ai_preview`,
//! `tabs::without_ai`).
use os_model::config::QuestionThresholds;
use os_model::CrawlConfig;
use serde_json::Value;

use crate::defs::{
    intern, ColumnDef, ColumnKind, ColumnSource, ColumnSql, FilterDef, FilterKind, TabDef,
};

/// Kennung des Tabs.
pub const ID: &str = "AI Decisions";

/// Grundmenge G seitenbezogener KI-Aufgaben (08 Konventionen): interne Seiten-URLs mit Antwort, ohne Ressourcen (robots.txt
/// und URLs, auf die nur Ressourcenverweise zeigen) – dieselbe Bedingung wie die Eingabefelder der KI-Warteschlange
/// (`os_engine::ai_input::load_pages`). Zwei gleichwertige Formen (05 UI-145, Nachtrag 11.12.2026 mit Ergänzung); welche
/// gilt, entscheidet [`population`] nach dem Index `links_target` der geöffneten Datei.
///
/// Mit `links_target` (fertiger Crawl): Suche je URL über den Index, wie vor dem Nachtrag.
pub const POPULATION_WITH_LINK_INDEX: &str = "u.is_internal = 1 AND u.status_code IS NOT NULL \
     AND u.discovered_via <> 'robots_txt' \
     AND NOT (EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id AND l.link_type IN ('Image','CSS','JavaScript','Media')) \
          AND NOT EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id \
                          AND l.link_type NOT IN ('Image','CSS','JavaScript','Media'))) \
     AND NOT EXISTS (SELECT 1 FROM image_instances i WHERE i.image_id = u.id)";

/// Ohne `links_target` (laufender oder pausierter Crawl, K-74), auch wenn die Datei unbekannt ist: „nur
/// Ressourcenverweise“ als unkorrelierte Gruppierung über `links`, höchstens ein Durchlauf je Abfrage statt eines Laufs
/// je URL. Dieselbe Menge: Jede Gruppe hat mindestens einen Verweis, `link_type` ist `NOT NULL`, und `MAX(…) = 0` heißt
/// „kein Verweis eines anderen Typs“.
pub const POPULATION_WITHOUT_LINK_INDEX: &str = "u.is_internal = 1 AND u.status_code IS NOT NULL \
     AND u.discovered_via <> 'robots_txt' \
     AND u.id NOT IN (SELECT l.target_id FROM links l WHERE l.target_id IS NOT NULL GROUP BY l.target_id \
                      HAVING MAX(l.link_type NOT IN ('Image','CSS','JavaScript','Media')) = 0) \
     AND NOT EXISTS (SELECT 1 FROM image_instances i WHERE i.image_id = u.id)";

/// Die Form der Grundmenge für diese Verbindung: mit `links_target` die Suche je URL, sonst (auch wenn die Prüfung
/// scheitert) die Gruppierung. Verschwindet der Index danach (ein Writer öffnet die Datei), bleibt das Ergebnis richtig;
/// die Suche je URL läuft dann langsam, bis die Grundmenge neu bestimmt wird.
pub fn population(conn: &rusqlite::Connection) -> &'static str {
    match os_store::link_index::present(conn) {
        Ok(true) => POPULATION_WITH_LINK_INDEX,
        _ => POPULATION_WITHOUT_LINK_INDEX,
    }
}

/// Statuswerte mit Ergebnis (AI-036).
const OK: &str = "a.status IN ('Success', 'Success (cached)')";

/// Reihenfolge der Paare eines Bildes: beantwortete zuerst, die kleinste Wahrscheinlichkeit für „passt“ vorn – sonst
/// verdeckte ein passender Alt-Text den unpassenden auf einer anderen Seite.
const WORST_PAIR: &str = ", (a.answer_json IS NULL), json_extract(a.answer_json, '$.probability')";

/// Nachkommastellen der Wahrscheinlichkeiten, Konfidenzen und Scores: Export mindestens 4 (08 Konventionen).
pub const DECIMALS: u8 = 4;

/// Mitgelieferte Systemfragen (dieselben Dateien wie `os_ai::decisions::library::bundled`).
const LIBRARY: [&str; 10] = [
    include_str!(
        "../../../../resources/ai/questions/library/alt-text-describes-image.question.json"
    ),
    include_str!("../../../../resources/ai/questions/library/page-type.question.json"),
    include_str!("../../../../resources/ai/questions/library/search-intent.question.json"),
    include_str!("../../../../resources/ai/questions/library/soft-404.question.json"),
    include_str!("../../../../resources/ai/questions/library/title-matches-content.question.json"),
    include_str!(
        "../../../../resources/ai/questions/library/meta-description-matches-content.question.json"
    ),
    include_str!("../../../../resources/ai/questions/library/content-quality.question.json"),
    include_str!(
        "../../../../resources/ai/questions/library/language-matches-hreflang.question.json"
    ),
    include_str!(
        "../../../../resources/ai/questions/library/language-matches-html-lang.question.json"
    ),
    include_str!("../../../../resources/ai/questions/library/ymyl.question.json"),
];

/// Kennung der Systemfrage AI-056 (Filter [`ALT_TEXT_FILTER`]).
pub const ALT_TEXT_MATCHES: &str = "alt-text-describes-image";
/// Filter im Tab „Images“ zu AI-056: mindestens ein Paar (Bild, Alt-Text) mit der Antwort `false`.
pub const ALT_TEXT_FILTER: &str = "Alt Text Not Describing Image (AI)";

/// Kennung der Systemfrage AI-053 (Filter `Disagrees With Heuristic`).
pub const SOFT_404: &str = "soft-404";

/// Typ einer Frage (AI-030).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Predicate,
    Choice,
    Score,
}

impl Kind {
    /// Kanonischer Name (`Type` im Langformat).
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Predicate => "predicate",
            Kind::Choice => "choice",
            Kind::Score => "score",
        }
    }
}

/// Aufgelöste Schwellwerte (AI-037).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    pub true_at: f64,
    pub uncertain: [f64; 2],
    pub low_confidence_below: f64,
    pub below: Option<f64>,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            true_at: 0.5,
            uncertain: [0.35, 0.65],
            low_confidence_below: 0.6,
            below: None,
        }
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|f| f.is_finite())
}

/// Schwellwerte aus Profileintrag und `thresholds` der Definition (je Feld Profil vor Definition vor Standard; K4-72).
pub fn resolve(profile: Option<&QuestionThresholds>, definition: Option<&Value>) -> Thresholds {
    let d = Thresholds::default();
    let def = |key: &str| definition.and_then(|t| t.get(key));
    let finite = |v: Option<f64>| v.filter(|f| f.is_finite());
    let band = def("uncertain")
        .and_then(Value::as_array)
        .and_then(|a| match a.as_slice() {
            [lo, hi] => Some([number(Some(lo))?, number(Some(hi))?]),
            _ => None,
        });
    Thresholds {
        true_at: finite(profile.and_then(|p| p.true_at))
            .or_else(|| number(def("true_at")))
            .unwrap_or(d.true_at),
        uncertain: profile
            .and_then(|p| p.uncertain)
            .filter(|b| b.iter().all(|f| f.is_finite()))
            .or(band)
            .unwrap_or(d.uncertain),
        low_confidence_below: finite(profile.and_then(|p| p.low_confidence_below))
            .or_else(|| number(def("low_confidence_below")))
            .unwrap_or(d.low_confidence_below),
        below: finite(profile.and_then(|p| p.below)).or_else(|| number(def("below"))),
    }
}

/// Eine aktive Seitenfrage mit allem, was Spalten, Filter und Export brauchen.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// `id` (AI-030).
    pub id: String,
    /// Aktuelle Version der Definition.
    pub version: String,
    /// Anzeige- und Spaltenname `<Q>`.
    pub name: String,
    pub kind: Kind,
    /// `choices[].value` bzw. `levels[].label` in Definitionsreihenfolge (leer bei `predicate`).
    pub values: Vec<String>,
    pub thresholds: Thresholds,
    /// Gespeicherte Versionen in der Crawl-Datei, aktuelle zuerst, danach absteigend (leer ohne Datei).
    pub stored_versions: Vec<String>,
    /// Die Crawl-Datei enthält höchstens eine Version dieser Frage, und es ist die aktuelle (oder keine): Grundlage des
    /// direkten Lesewegs in [`Question::pick`].
    pub stored_once: bool,
    /// Bildfrage: je Bild-URL eine Zeile je Alt-Text; maßgeblich ist das schlechteste Paar ([`Question::pick`]).
    pub image: bool,
    /// Frage zur deklarierten Sprache der Seite (AI-057): Es gilt nur die Antwort zur aktuellen Angabe ([`Question::current`]).
    pub language: Option<LanguageParam>,
}

/// Parameter einer Vorlage, der aus der deklarierten Sprache der Seite stammt.
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageParam {
    /// Name des Parameters in `ai_answers.params_json`.
    pub name: String,
    pub source: LanguageSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageSource {
    /// `<html lang>` (`page_ai_inputs.html_lang`).
    HtmlLang,
    /// Selbstverweisende hreflang-Angabe.
    HreflangSelf,
}

/// Sprachparameter einer Definition; `None` bei Fragen ohne Parameter und bei Vorlagen, die der Aufrufer selbst füllt.
fn language_param(v: &Value) -> Option<LanguageParam> {
    let [param] = v.get("params")?.as_array()?.as_slice() else {
        return None;
    };
    let source = match param.get("source")?.as_str()? {
        "html_lang" => LanguageSource::HtmlLang,
        "hreflang_self" => LanguageSource::HreflangSelf,
        _ => return None,
    };
    let name = param.get("name")?.as_str()?;
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
        .then(|| LanguageParam {
            name: name.to_string(),
            source,
        })
}

/// Ohne gespeicherte hreflang-Angaben (Einstellung des Crawls) lässt sich die aktuelle Angabe nicht nachlesen.
fn readable(mut q: Question, cfg: &CrawlConfig) -> Question {
    if !cfg.spider.hreflang.store {
        q.language = q
            .language
            .filter(|l| l.source != LanguageSource::HreflangSelf);
    }
    q
}

/// Zeichen einer Version, die unverändert im SQL stehen dürfen (SemVer).
fn plain(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

pub(crate) fn id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && id.len() <= 48
}

/// SQL-Textliteral.
fn lit(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Liest eine Definition (Dateiform AI-030) als [`Question`]; `None` bei Bildfragen, Vorlagen
/// mit Kandidaten (AI-082, mehrere Einträge je URL) und unlesbaren Einträgen. Vorlagen mit einem Wert der Seite (AI-057) haben
/// je URL einen Eintrag und damit Spalten wie jede andere Frage.
pub fn parse_definition(v: &Value, profile: Option<&QuestionThresholds>) -> Option<Question> {
    parse_subject(v, profile, "page")
}

/// [`parse_definition`] für Fragen mit `subject` (`page` bzw. `image`).
fn parse_subject(
    v: &Value,
    profile: Option<&QuestionThresholds>,
    subject: &str,
) -> Option<Question> {
    let id = v.get("id")?.as_str()?;
    let version = v.get("version")?.as_str()?;
    let name = v.get("name")?.as_str()?;
    if !id_ok(id) || !plain(version) || name.is_empty() {
        return None;
    }
    if v.get("subject").and_then(Value::as_str) != Some(subject) {
        return None;
    }
    if v.get("params").and_then(Value::as_array).is_some_and(|p| {
        p.iter()
            .any(|p| p.get("type").and_then(Value::as_str) != Some("string"))
    }) {
        return None;
    }
    let (kind, values) = match v.get("type")?.as_str()? {
        "predicate" => (Kind::Predicate, Vec::new()),
        "choice" => (
            Kind::Choice,
            v.get("choices")?
                .as_array()?
                .iter()
                .map(|c| c.get("value").and_then(Value::as_str).map(str::to_string))
                .collect::<Option<Vec<_>>>()?,
        ),
        "score" => (
            Kind::Score,
            v.get("levels")?
                .as_array()?
                .iter()
                .map(|c| c.get("label").and_then(Value::as_str).map(str::to_string))
                .collect::<Option<Vec<_>>>()?,
        ),
        _ => return None,
    };
    Some(Question {
        id: id.to_string(),
        version: version.to_string(),
        name: name.to_string(),
        kind,
        values,
        thresholds: resolve(profile, v.get("thresholds")),
        stored_versions: Vec::new(),
        stored_once: false,
        image: subject == "image",
        language: language_param(v),
    })
}

fn bundled() -> &'static [Value] {
    static BUNDLED: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    BUNDLED.get_or_init(|| {
        LIBRARY
            .iter()
            .filter_map(|text| serde_json::from_str(text).ok())
            .collect()
    })
}

/// Kennungen der mitgelieferten Systemfragen (für den Gleichheitstest gegen `os_ai::decisions::library::bundled`).
pub fn bundled_ids() -> Vec<String> {
    bundled()
        .iter()
        .filter_map(|v| v.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// Aktive Seitenfragen in der Reihenfolge von `ai.active_questions` (ohne Datei: ohne gespeicherte Versionen).
pub fn active(cfg: &CrawlConfig) -> Vec<Question> {
    active_subject(cfg, "page")
}

/// Aktive Bildfragen (Tab „Images“, AI-039).
pub fn active_images(cfg: &CrawlConfig) -> Vec<Question> {
    active_subject(cfg, "image")
}

fn active_subject(cfg: &CrawlConfig, subject: &str) -> Vec<Question> {
    if !cfg.ai.enabled {
        return Vec::new();
    }
    let system = bundled();
    let mut out: Vec<Question> = Vec::new();
    for id in &cfg.ai.active_questions {
        if out.iter().any(|q| &q.id == id) {
            continue;
        }
        let by_id = |v: &&Value| v.get("id").and_then(Value::as_str) == Some(id.as_str());
        let def = system
            .iter()
            .find(by_id)
            .or_else(|| cfg.ai.questions.iter().find(by_id));
        if let Some(q) = def.and_then(|d| parse_subject(d, cfg.ai.thresholds.get(id), subject)) {
            if out.iter().all(|o| o.name != q.name) {
                out.push(readable(q, cfg));
            }
        }
    }
    out
}

/// Alle bekannten Fragen für Segmentregeln: aktive zuerst, dahinter die übrigen Systemfragen und eigenen Fragen. Eine
/// Regel auf die Spalte einer abgewählten Frage bleibt damit gültig (08 AI-040).
fn known(cfg: &CrawlConfig, file: Option<&os_store::CrawlFile>) -> Vec<Question> {
    let mut out = active(cfg);
    out.extend(active_images(cfg));
    for def in bundled().iter().chain(&cfg.ai.questions) {
        for subject in ["page", "image"] {
            let id = def.get("id").and_then(Value::as_str).unwrap_or_default();
            if let Some(q) = parse_subject(def, cfg.ai.thresholds.get(id), subject) {
                if out.iter().all(|o| o.id != q.id && o.name != q.name) {
                    out.push(readable(q, cfg));
                }
            }
        }
    }
    match file {
        Some(file) => with_versions(out, file),
        None => out,
    }
}

/// Spalten aller bekannten Fragen ([`known`]).
pub(crate) fn known_columns(
    cfg: &CrawlConfig,
    file: Option<&os_store::CrawlFile>,
) -> Vec<ColumnDef> {
    known(cfg, file)
        .iter()
        .flat_map(|q| question_columns(q, false))
        .collect()
}

/// Ergebnisspalten der Frage `id`, auch wenn sie nicht aktiv ist (Fragentester, 08 AI-042). Der Tester hält je Eintrag nur
/// seine eigene Antwort; eine Probe hat keine gespeicherte Sprache, mit der sich vergleichen ließe.
pub fn columns_of(cfg: &CrawlConfig, id: &str) -> Vec<ColumnDef> {
    known(cfg, None)
        .into_iter()
        .find(|q| q.id == id)
        .map(|q| {
            question_columns(
                &Question {
                    language: None,
                    ..q
                },
                false,
            )
        })
        .unwrap_or_default()
}

/// Werte der Ergebnisspalten (AI-036) der Frage `id` für einen Eintrag aus den Antworttabellen der Verbindung
/// (Fragentester, 08 AI-042). Eine eingefügte Probe (Kennung 0) hat keine Zeile in `urls`.
pub fn answer_values(
    conn: &os_store::ai::cache::Connection,
    cfg: &CrawlConfig,
    id: &str,
    url_id: i64,
) -> Result<Vec<(&'static str, Value)>, os_store::StoreError> {
    use rusqlite::types::ValueRef;
    let mut out = Vec::new();
    for column in columns_of(cfg, id) {
        let crate::defs::ColumnSql::Expr(expr) = column.sql else {
            continue;
        };
        // Die Spalten einer Frage lesen von der URL nur die Kennung.
        let sql = format!("SELECT {expr} FROM (SELECT ?1 AS id) u");
        let value = conn.query_row(&sql, [url_id], |r| {
            Ok(match r.get_ref(0)? {
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                ValueRef::Integer(v) if column.kind == ColumnKind::Bool => Value::from(v != 0),
                ValueRef::Integer(v) => Value::from(v),
                ValueRef::Real(v) => Value::from(v),
                ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t)),
            })
        })?;
        out.push((column.key, value));
    }
    Ok(out)
}

/// Kennung der Frage, zu der die KI-Spalte `column` gehört.
pub(crate) fn question_of_column(cfg: &CrawlConfig, column: &str) -> Option<String> {
    known(cfg, None)
        .into_iter()
        .find(|q| {
            question_columns(q, false)
                .iter()
                .any(|c| c.key.eq_ignore_ascii_case(column))
        })
        .map(|q| q.id)
}

/// SQL über `u`: Stand der Frage für die URL – 0 beantwortet (auch `Refusal`, Fehler, übersprungen), 1 ohne Eintrag,
/// 2 offen (`Pending …`). Grundlage für „ausstehend“ in Segmentregeln (08 AI-040).
pub(crate) fn answer_state_sql(
    cfg: &CrawlConfig,
    file: &os_store::CrawlFile,
    id: &str,
) -> Option<String> {
    known(cfg, Some(file)).iter().find(|q| q.id == id).map(|q| {
        format!(
            "COALESCE({}, 1)",
            q.pick("CASE WHEN a.status LIKE 'Pending%' THEN 2 ELSE 0 END")
        )
    })
}

fn semver_key(v: &str) -> Vec<u64> {
    v.split(['.', '-', '+'])
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

/// Aktive Seitenfragen mit den Versionen, die in der Crawl-Datei gespeichert sind (`ai_questions`).
pub fn active_for_file(cfg: &CrawlConfig, file: &os_store::CrawlFile) -> Vec<Question> {
    with_versions(active(cfg), file)
}

fn with_versions(mut out: Vec<Question>, file: &os_store::CrawlFile) -> Vec<Question> {
    for q in &mut out {
        let mut versions: Vec<String> = file
            .conn()
            .prepare("SELECT version FROM ai_questions WHERE id = ?1")
            .and_then(|mut s| {
                let rows = s
                    .query_map([&q.id], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>();
                rows
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|v| plain(v))
            .collect();
        versions.sort_by_key(|v| std::cmp::Reverse(semver_key(v)));
        versions.retain(|v| v != &q.version);
        // Keine andere gespeicherte Version als die aktuelle: direkter Leseweg in `pick`.
        q.stored_once = versions.is_empty();
        versions.insert(0, q.version.clone());
        q.stored_versions = versions;
    }
    out
}

impl Question {
    /// Reihenfolge der Zeilen einer URL: aktuelle Version zuerst, dann die gespeicherten absteigend.
    fn rank(&self) -> String {
        let versions: Vec<&String> = if self.stored_versions.is_empty() {
            vec![&self.version]
        } else {
            self.stored_versions.iter().collect()
        };
        let arms: String = versions
            .iter()
            .enumerate()
            .map(|(i, v)| format!(" WHEN {} THEN {i}", lit(v)))
            .collect();
        format!(
            "CASE a.question_version{arms} ELSE {} END, a.question_version DESC{}, a.params_hash",
            versions.len(),
            if self.image { WORST_PAIR } else { "" }
        )
    }

    /// SQL-Bedingung über `ai_answers a`: Der Eintrag gehört zur aktuell deklarierten Sprache der Seite (AI-057, Nachtrag
    /// 27.12.2026); nach einem Sprachwechsel ist die Seite damit offen, bis es die neue Antwort gibt. Ohne deklarierte
    /// Sprache gilt der Eintrag ohne Code. Ohne gespeicherte KI-Eingaben ist `<html lang>` hier unbekannt; dann gilt jeder
    /// Eintrag, und der nächste KI-Lauf entfernt den alten. `None` bei allen anderen Fragen.
    pub fn current(&self) -> Option<String> {
        let language = self.language.as_ref()?;
        let code = format!(
            "COALESCE(json_extract(a.params_json, '$.{}'), '')",
            language.name
        );
        Some(match language.source {
            LanguageSource::HtmlLang => format!(
                "{code} = COALESCE((SELECT COALESCE(os_declared_language(i.html_lang), '') FROM page_ai_inputs i \
                 WHERE i.url_id = a.url_id), {code})"
            ),
            LanguageSource::HreflangSelf => format!(
                "{code} = COALESCE((SELECT os_declared_language(h.code_raw) FROM hreflang h WHERE h.url_id = a.url_id \
                 AND (h.target_id = h.url_id OR h.url = (SELECT s.address FROM urls s WHERE s.id = h.url_id)) \
                 AND os_declared_language(h.code_raw) IS NOT NULL ORDER BY h.source, h.position LIMIT 1), '')"
            ),
        })
    }

    /// SQL des Werts `expr` der maßgeblichen Zeile dieser Frage für die URL `u`.
    ///
    /// Liegt in der Crawl-Datei genau eine Version der Frage (`ai_questions`), ist sie die maßgebliche: Jede Zeile in
    /// `ai_answers` gehört über den Fremdschlüssel zu einer gespeicherten Version, also kann keine andere vorkommen. Dann
    /// liest die Abfrage direkt über den Primärschlüssel (`url_id, question_id, question_version, params_hash`) statt die
    /// Zeilen der URL nach Version zu sortieren (fix-ai037-zeitbudget; Ergebnis gleich). Mit mehreren Versionen oder ohne
    /// Datei gilt die Reihenfolge aus [`Question::rank`].
    pub fn pick(&self, expr: &str) -> String {
        let current = self
            .current()
            .map_or_else(String::new, |c| format!(" AND {c}"));
        if let [only] = self.stored_versions.as_slice() {
            if self.stored_once && !self.image {
                return format!(
                    "(SELECT {expr} FROM ai_answers a WHERE a.url_id = u.id AND a.question_id = {} \
                     AND a.question_version = {}{current} ORDER BY a.params_hash LIMIT 1)",
                    lit(&self.id),
                    lit(only)
                );
            }
        }
        format!(
            "(SELECT {expr} FROM ai_answers a WHERE a.url_id = u.id AND a.question_id = {}{current} ORDER BY {} LIMIT 1)",
            lit(&self.id),
            self.rank()
        )
    }

    /// Bedingung über die maßgebliche Zeile (`1`, wenn `cond` gilt).
    fn holds(&self, cond: &str) -> String {
        format!(
            "COALESCE({}, 0) = 1",
            self.pick(&format!("CASE WHEN {cond} THEN 1 ELSE 0 END"))
        )
    }

    fn valued(&self, expr: &str) -> String {
        format!("CASE WHEN {OK} THEN {expr} END")
    }

    /// `<Q> Probabilities`: kompaktes JSON in Definitionsreihenfolge.
    fn probabilities_expr(&self) -> String {
        let key = if self.kind == Kind::Score {
            "label"
        } else {
            "value"
        };
        let pairs: Vec<String> = self
            .values
            .iter()
            .map(|v| {
                format!(
                    "{}, (SELECT json_extract(p.value, '$.probability') FROM json_each(a.answer_json, '$.probabilities') p \
                     WHERE json_extract(p.value, '$.{key}') = {} LIMIT 1)",
                    lit(v),
                    lit(v)
                )
            })
            .collect();
        if pairs.is_empty() {
            "NULL".to_string()
        } else {
            self.valued(&format!("json_object({})", pairs.join(", ")))
        }
    }

    /// `<Q>` einer `predicate`-Frage nach `true_at` (0/1/leer).
    fn predicate_expr(&self) -> String {
        self.valued(&format!(
            "(json_extract(a.answer_json, '$.probability') >= {})",
            self.thresholds.true_at
        ))
    }
}

fn float(key: &str, sql: &str, visible: bool) -> ColumnDef {
    ColumnDef::dynamic(key, sql, ColumnKind::Float { decimals: DECIMALS }, visible)
}

/// Spalten einer Frage (AI-036, AI-038). `internal`: Spalten für den Tab „Internal“ (gleiche Werte, weniger sichtbar).
pub fn question_columns(q: &Question, internal: bool) -> Vec<ColumnDef> {
    let n = &q.name;
    let p = |e: &str| q.pick(e);
    let shown = !internal;
    let mut out = Vec::new();
    match q.kind {
        Kind::Predicate => {
            out.push(ColumnDef::dynamic(
                n,
                &p(&q.predicate_expr()),
                ColumnKind::Bool,
                true,
            ));
            out.push(float(
                &format!("{n} Probability"),
                &p(&q.valued("json_extract(a.answer_json, '$.probability')")),
                true,
            ));
        }
        Kind::Choice => {
            out.push(ColumnDef::dynamic(
                n,
                &p(&q.valued("json_extract(a.answer_json, '$.choice')")),
                ColumnKind::Text,
                true,
            ));
            out.push(float(
                &format!("{n} Confidence"),
                &p(&q.valued("json_extract(a.answer_json, '$.confidence')")),
                true,
            ));
            out.push(ColumnDef::dynamic(
                &format!("{n} Probabilities"),
                &p(&q.probabilities_expr()),
                ColumnKind::Text,
                shown,
            ));
        }
        Kind::Score => {
            out.push(float(
                &format!("{n} Score"),
                &p(&q.valued("json_extract(a.answer_json, '$.score')")),
                true,
            ));
            out.push(ColumnDef::dynamic(
                &format!("{n} Level"),
                &p(&q.valued("json_extract(a.answer_json, '$.level')")),
                ColumnKind::Text,
                true,
            ));
            out.push(float(
                &format!("{n} Confidence"),
                &p(&q.valued("json_extract(a.answer_json, '$.confidence')")),
                true,
            ));
            out.push(ColumnDef::dynamic(
                &format!("{n} Probabilities"),
                &p(&q.probabilities_expr()),
                ColumnKind::Text,
                shown,
            ));
        }
    }
    out.push(ColumnDef {
        status_hints: super::ai_suggestions::AI_STATUS_HINTS,
        ..ColumnDef::dynamic(
            &format!("{n} Status"),
            &p("a.status"),
            ColumnKind::Text,
            true,
        )
    });
    out.push(ColumnDef::dynamic(
        &format!("{n} Source"),
        &p("a.source"),
        ColumnKind::Text,
        shown,
    ));
    out.push(ColumnDef::dynamic(
        &format!("{n} Model"),
        &p("a.model"),
        ColumnKind::Text,
        shown,
    ));
    // AI-038: Kategorie bzw. gekürzter Text, falls geliefert.
    out.push(ColumnDef::dynamic(
        &format!("{n} Refusal Reason"),
        &p("CASE WHEN a.status = 'Refusal' THEN json_extract(a.answer_json, '$.refusal_reason') END"),
        ColumnKind::Text,
        shown,
    ));
    // AI-036: `<Q> Version` nur im Export (in der Ansicht ausgeblendet).
    out.push(ColumnDef::dynamic(
        &format!("{n} Version"),
        &p("a.question_version"),
        ColumnKind::Text,
        false,
    ));
    out
}

fn filter(id: &str, predicate: &str) -> FilterDef {
    FilterDef {
        predicate: intern(predicate),
        ..FilterDef::placeholder(intern(id), FilterKind::Live, &[])
    }
}

/// Filter je Frage (AI-037; AI-053 `Disagrees With Heuristic`).
pub fn question_filters(q: &Question) -> Vec<FilterDef> {
    let n = &q.name;
    let t = &q.thresholds;
    let prob = "json_extract(a.answer_json, '$.probability')";
    let mut out = Vec::new();
    match q.kind {
        Kind::Predicate => {
            out.push(filter(
                &format!("{n}: True"),
                &q.holds(&format!("{OK} AND {prob} >= {}", t.true_at)),
            ));
            out.push(filter(
                &format!("{n}: False"),
                &q.holds(&format!("{OK} AND {prob} < {}", t.true_at)),
            ));
            out.push(filter(
                &format!("{n}: Uncertain"),
                &q.holds(&format!(
                    "{OK} AND {prob} >= {} AND {prob} < {}",
                    t.uncertain[0], t.uncertain[1]
                )),
            ));
            if q.id == SOFT_404 {
                // AI-053: KI `true` und nicht in ONPAGE-147 oder umgekehrt (KI `false` und in ONPAGE-147).
                let ai_true = q.holds(&format!("{OK} AND {prob} >= {}", t.true_at));
                let ai_false = q.holds(&format!("{OK} AND {prob} < {}", t.true_at));
                let heuristic = super::content::SOFT404;
                out.push(filter(
                    &format!("{n}: Disagrees With Heuristic"),
                    &format!(
                        "(({ai_true}) AND NOT ({heuristic})) OR (({ai_false}) AND ({heuristic}))"
                    ),
                ));
            }
        }
        Kind::Choice => {
            for v in &q.values {
                out.push(filter(
                    &format!("{n}: {v}"),
                    &q.holds(&format!(
                        "{OK} AND json_extract(a.answer_json, '$.choice') = {}",
                        lit(v)
                    )),
                ));
            }
            out.push(filter(
                &format!("{n}: Low Confidence"),
                &q.holds(&format!(
                    "{OK} AND json_extract(a.answer_json, '$.confidence') < {}",
                    t.low_confidence_below
                )),
            ));
        }
        Kind::Score => {
            for v in &q.values {
                out.push(filter(
                    &format!("{n}: {v}"),
                    &q.holds(&format!(
                        "{OK} AND json_extract(a.answer_json, '$.level') = {}",
                        lit(v)
                    )),
                ));
            }
            if let Some(below) = t.below {
                out.push(filter(
                    &format!("{n}: Below Threshold"),
                    &q.holds(&format!(
                        "{OK} AND json_extract(a.answer_json, '$.score') < {below}"
                    )),
                ));
            }
        }
    }
    out
}

/// Issue-Filter mitgelieferter Fragen im Tab „AI Decisions“ (AI-041), in der Reihenfolge der Spec.
pub const ISSUE_FILTERS: [&str; 6] = [
    "Soft 404 / Placeholder (AI)",
    "Title Not Matching Content (AI)",
    "Meta Description Not Matching Content (AI)",
    "Language Mismatch (AI)",
    "Low Content Quality (AI)",
    "YMYL With Low Content Quality (AI)",
];

/// Bietet das Register den Issue-Filter `id` mit dieser Konfiguration an? Ohne aktive Frage kennt ihn kein Ausgabeweg
/// (AI-041; `tabs::prepared` führt ihn nur als vorbereitet).
pub(crate) fn offers_issue_filter(cfg: &CrawlConfig, id: &str) -> bool {
    if id == ALT_TEXT_FILTER {
        active_images(cfg).iter().any(|q| q.id == ALT_TEXT_MATCHES)
    } else {
        issue_filters(&active(cfg)).iter().any(|f| f.id == id)
    }
}

/// Bedingung eines Issue-Filters über die aktiven Systemfragen; `None`, wenn eine nötige Frage nicht aktiv ist.
fn issue_predicate(id: &str, questions: &[Question]) -> Option<String> {
    let find = |id: &str| questions.iter().find(|q| q.id == id);
    let answer = |id: &str, value: bool| {
        find(id).map(|q| {
            q.holds(&format!(
                "{OK} AND json_extract(a.answer_json, '$.probability') {} {}",
                if value { ">=" } else { "<" },
                q.thresholds.true_at
            ))
        })
    };
    let low_quality = || {
        let q = find("content-quality")?;
        let below = q.thresholds.below?;
        Some(q.holds(&format!(
            "{OK} AND json_extract(a.answer_json, '$.score') < {below}"
        )))
    };
    match id {
        "Soft 404 / Placeholder (AI)" => answer(SOFT_404, true),
        "Title Not Matching Content (AI)" => answer("title-matches-content", false),
        "Meta Description Not Matching Content (AI)" => {
            answer("meta-description-matches-content", false)
        }
        "Language Mismatch (AI)" => {
            let parts: Vec<String> = ["language-matches-html-lang", "language-matches-hreflang"]
                .iter()
                .filter_map(|id| answer(id, false))
                .map(|sql| format!("({sql})"))
                .collect();
            (!parts.is_empty()).then(|| parts.join(" OR "))
        }
        "Low Content Quality (AI)" => low_quality(),
        "YMYL With Low Content Quality (AI)" => Some(format!(
            "({}) AND ({})",
            answer("ymyl", true)?,
            low_quality()?
        )),
        _ => None,
    }
}

/// Issue-Filter der aktiven Systemfragen. Eine eigene Frage mit der `id` einer Systemfrage, die es (noch) nicht gibt, zählt
/// nicht.
fn issue_filters(questions: &[Question]) -> Vec<FilterDef> {
    let system: Vec<Question> = questions
        .iter()
        .filter(|q| {
            bundled()
                .iter()
                .any(|v| v.get("id").and_then(Value::as_str) == Some(q.id.as_str()))
        })
        .cloned()
        .collect();
    ISSUE_FILTERS
        .iter()
        .filter_map(|id| Some(filter(id, &issue_predicate(id, &system)?)))
        .collect()
}

/// Bedingung „mindestens eine aktive Frage erfüllt `cond`“; ohne bekannte Fragen (Tab ohne Konfiguration) über alle
/// gespeicherten Einträge der URL.
fn any(questions: &[Question], cond: &str) -> String {
    if questions.is_empty() {
        return format!("EXISTS (SELECT 1 FROM ai_answers a WHERE a.url_id = u.id AND {cond})");
    }
    questions
        .iter()
        .map(|q| format!("({})", q.holds(cond)))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// Statusbedingung des Filters `Errors` (AI-020): `Error: …`, `Quota exceeded`, `Budget exceeded`.
pub const ERRORS: &str =
    "(a.status LIKE 'Error: %' OR a.status IN ('Quota exceeded', 'Budget exceeded'))";

/// Übergreifende Filter (AI-037) über die aktiven Fragen.
fn shared_filters(questions: &[Question]) -> Vec<FilterDef> {
    vec![
        filter("Refusals", &any(questions, "a.status = 'Refusal'")),
        filter("Errors", &any(questions, ERRORS)),
        filter("Pending", &any(questions, "a.status LIKE 'Pending%'")),
        filter(
            "Self-reported Probabilities",
            &any(questions, &format!("{OK} AND a.source = 'self-reported'")),
        ),
    ]
}

/// Definition des Tabs (ohne Konfiguration: keine Fragenspalten; die übergreifenden Filter über alle Einträge).
pub fn tab() -> TabDef {
    let mut tab = super::stub_tab(ID);
    // Ohne Datei die Form, die nie je URL über `links` läuft; `tabs::configured_for_file` setzt [`population`].
    tab.population = POPULATION_WITHOUT_LINK_INDEX;
    tab.columns.extend([
        ColumnDef::new("Content Type", "u.content_type", ColumnKind::Text, true),
        ColumnDef::new("Status Code", "u.status_code", ColumnKind::Int, true),
        ColumnDef::new("Indexability", "u.indexability", ColumnKind::Text, true),
    ]);
    let mut filters = vec![FilterDef::placeholder("All", FilterKind::Live, &[])];
    filters.extend(shared_filters(&[]));
    tab.filters = filters;
    // AI-053: `Disagrees With Heuristic` vergleicht mit ONPAGE-147 (Phrasen aus `content.soft404_phrases`).
    tab.params = |cfg| (super::content::tab().params)(cfg);
    tab
}

struct Source;

impl ColumnSource for Source {
    fn columns(&self, cfg: &CrawlConfig) -> Vec<ColumnDef> {
        active(cfg)
            .iter()
            .flat_map(|q| question_columns(q, false))
            .collect()
    }
    fn columns_for_file(&self, cfg: &CrawlConfig, file: &os_store::CrawlFile) -> Vec<ColumnDef> {
        active_for_file(cfg, file)
            .iter()
            .flat_map(|q| question_columns(q, false))
            .collect()
    }
    fn filters(&self, cfg: &CrawlConfig) -> Vec<FilterDef> {
        let questions = active(cfg);
        let mut out = shared_filters(&questions);
        out.extend(issue_filters(&questions));
        out.extend(questions.iter().flat_map(question_filters));
        out
    }
    fn file_filters(&self, cfg: &CrawlConfig, file: &os_store::CrawlFile) -> Vec<FilterDef> {
        let questions = active_for_file(cfg, file);
        let mut out = shared_filters(&questions);
        out.extend(issue_filters(&questions));
        out.extend(questions.iter().flat_map(question_filters));
        out
    }
}

/// Quelle der Fragenspalten und -filter des Tabs (`tabs::column_sources`).
pub fn column_source() -> Option<Box<dyn ColumnSource>> {
    Some(Box::new(Source))
}

struct ImageSource;

fn image_columns(questions: &[Question]) -> Vec<ColumnDef> {
    questions
        .iter()
        .flat_map(|q| {
            let mut out = question_columns(q, false);
            let at = out
                .iter()
                .position(|c| c.key.ends_with(" Status"))
                .map_or(out.len(), |i| i + 1);
            // AI-020, Nachtrag 22.12.2026: Detailgrund zu `Skipped (image unavailable)`.
            out.insert(
                at,
                ColumnDef::dynamic(
                    &format!("{} Status Detail", q.name),
                    &q.pick("a.status_detail"),
                    ColumnKind::Text,
                    true,
                ),
            );
            // Der bewertete Alt-Text: ein Bild kann mehrere haben.
            out.insert(
                0,
                ColumnDef::dynamic(
                    &format!("{} Alt Text", q.name),
                    &q.pick("json_extract(a.params_json, '$.alt')"),
                    ColumnKind::Text,
                    true,
                ),
            );
            out
        })
        .collect()
}

fn image_filters(questions: &[Question]) -> Vec<FilterDef> {
    let mut out: Vec<FilterDef> = questions.iter().flat_map(question_filters).collect();
    if let Some(q) = questions.iter().find(|q| q.id == ALT_TEXT_MATCHES) {
        out.push(filter(
            ALT_TEXT_FILTER,
            &q.holds(&format!(
                "{OK} AND json_extract(a.answer_json, '$.probability') < {}",
                q.thresholds.true_at
            )),
        ));
    }
    out
}

/// Spalten der Bildfragen, dahinter die der Alt-Text-Vorschläge (AI-073): bei eingeschaltetem Profil einblendbar, sichtbar
/// erst, wenn die Crawl-Datei Vorschläge enthält.
fn with_suggestions(
    mut columns: Vec<ColumnDef>,
    cfg: &CrawlConfig,
    file: Option<&os_store::CrawlFile>,
) -> Vec<ColumnDef> {
    use super::ai_suggestions::{alt_active, has_alt, image_columns};
    let present = file.is_some_and(has_alt);
    if present || alt_active(cfg, None) {
        columns.extend(image_columns(present));
    }
    columns
}

impl ColumnSource for ImageSource {
    fn columns(&self, cfg: &CrawlConfig) -> Vec<ColumnDef> {
        with_suggestions(image_columns(&active_images(cfg)), cfg, None)
    }
    fn columns_for_file(&self, cfg: &CrawlConfig, file: &os_store::CrawlFile) -> Vec<ColumnDef> {
        with_suggestions(
            image_columns(&with_versions(active_images(cfg), file)),
            cfg,
            Some(file),
        )
    }
    fn filters(&self, cfg: &CrawlConfig) -> Vec<FilterDef> {
        let mut filters = image_filters(&active_images(cfg));
        if super::ai_suggestions::alt_active(cfg, None) {
            filters.push(super::ai_suggestions::image_filter());
        }
        filters
    }
    fn file_filters(&self, cfg: &CrawlConfig, file: &os_store::CrawlFile) -> Vec<FilterDef> {
        let mut filters = image_filters(&with_versions(active_images(cfg), file));
        if super::ai_suggestions::alt_active(cfg, Some(file)) {
            filters.push(super::ai_suggestions::image_filter());
        }
        filters
    }
}

/// Quelle der Spalten und Filter aktiver Bildfragen und der Alt-Text-Vorschläge im Tab „Images“ (AI-039, AI-056, AI-073).
pub fn image_column_source() -> Option<Box<dyn ColumnSource>> {
    Some(Box::new(ImageSource))
}

/// Ist `c` eine KI-Spalte (Antworten der Decision-Fragen, Ergebnisse eigener Prompts oder Sperren je AI-Crawler-Kategorie,
/// AI-121)? Erkannt an der Datenquelle des SQL-Ausdrucks; gilt in jedem Tab.
pub fn is_ai_column(c: &ColumnDef) -> bool {
    super::ai::is_prompt_column(c)
        || matches!(c.sql, ColumnSql::Expr(sql)
        if sql.contains("FROM ai_answers a WHERE")
            || sql.contains("f.flag = 'ai_blocked_")
            || super::ai_suggestions::is_suggestion_sql(sql))
}

/// Namen der KI-Spalten, die das Register für `cfg` in Tabs außerhalb der KI-Tabs führen kann (Fragenspalten der aktiven
/// Fragen, Sperren je AI-Crawler-Kategorie, AI-121). Für Aufrufer, die gespeicherte Spaltenauswahlen oder Sortierungen
/// bei ausgeschaltetem Schalter bereinigen (os-app, Raster; 05 UI-004, K4-101).
pub fn ai_column_keys(cfg: &CrawlConfig) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = active(cfg)
        .iter()
        .flat_map(|q| question_columns(q, true))
        .chain(image_columns(&active_images(cfg)))
        .map(|c| c.key)
        .collect();
    keys.extend(
        crate::ai_search::access::INTERNAL_COLUMN_SQL
            .iter()
            .map(|(k, _)| *k),
    );
    keys.extend(
        super::ai_suggestions::image_columns(false)
            .iter()
            .map(|c| c.key),
    );
    keys.extend(
        super::dynamic_columns(super::ai::ID, cfg)
            .iter()
            .map(|c| c.key),
    );
    keys
}

/// Standardspalten des **Exports** des Tabs „AI Decisions“ (08 AI-036 „`<Q> Version` (nur Export)“, AI-031; M4-D02a-N2
/// B-5): die sichtbaren Standardspalten der Ansicht und dazu je Frage `<Q> Version`, in Tab-Reihenfolge. `None` für alle
/// anderen Tabs (deren Export nimmt unverändert die Standardspalten der Ansicht).
pub fn default_export_columns(tab: &TabDef) -> Option<Vec<String>> {
    if tab.id != ID {
        return None;
    }
    Some(
        tab.columns
            .iter()
            .filter(|c| c.default_visible || (is_ai_column(c) && c.key.ends_with(" Version")))
            .map(|c| c.key.to_string())
            .collect(),
    )
}

/// Entfernt die KI-Spalten aus allen Tabs (Schalter „KI (Vorschau)“ aus; 05 UI-004, Plan M4 E1 (E-2 b)). Aufgerufen von
/// den gemeinsamen Filtern (`tabs::without_ai`, os-app `ai_preview::visible_tabs`).
pub fn strip_ai_columns(tabs: &mut [TabDef]) {
    for tab in tabs {
        tab.columns.retain(|c| !is_ai_column(c));
        // Filter der Bildfragen (AI-056) und der Alt-Text-Vorschläge (AI-073) im Tab „Images“.
        tab.filters.retain(|f| {
            !f.predicate.contains("FROM ai_answers a WHERE")
                && !super::ai_suggestions::is_suggestion_sql(f.predicate)
        });
        super::content::strip_semantic(tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg_with(ids: &[&str]) -> CrawlConfig {
        let mut cfg = CrawlConfig::default();
        cfg.ai.enabled = true;
        cfg.ai.active_questions = ids.iter().map(|s| s.to_string()).collect();
        cfg
    }

    // spec: AI-036 [M4]
    // Für jede aktive Frage genau die Spalten ihres Typs; deaktivierte Fragen erzeugen keine Spalten.
    #[test]
    fn active_questions_produce_exactly_the_columns_of_their_type() {
        let cfg = cfg_with(&["page-type", "soft-404"]);
        let keys: Vec<&str> = Source.columns(&cfg).iter().map(|c| c.key).collect();
        assert_eq!(
            keys,
            [
                "AI Page Type",
                "AI Page Type Confidence",
                "AI Page Type Probabilities",
                "AI Page Type Status",
                "AI Page Type Source",
                "AI Page Type Model",
                "AI Page Type Refusal Reason",
                "AI Page Type Version",
                "AI Soft 404",
                "AI Soft 404 Probability",
                "AI Soft 404 Status",
                "AI Soft 404 Source",
                "AI Soft 404 Model",
                "AI Soft 404 Refusal Reason",
                "AI Soft 404 Version",
            ]
        );
        assert!(Source.columns(&cfg_with(&[])).is_empty());
        let mut off = cfg_with(&["page-type"]);
        off.ai.enabled = false;
        assert!(Source.columns(&off).is_empty());
        let version = Source
            .columns(&cfg)
            .into_iter()
            .find(|c| c.key == "AI Page Type Version")
            .unwrap();
        assert!(!version.default_visible);
    }

    // spec: AI-036 [M4]
    // `score`: Score, Level, Confidence, Probabilities; Bildfragen erzeugen keine Spalten (08 AI-030, Nachtrag 28.11.2026).
    #[test]
    fn score_and_image_questions() {
        let mut cfg = cfg_with(&["q-score", "q-image"]);
        cfg.ai.questions = vec![
            json!({"id": "q-score", "version": "1.0.0", "name": "Q Score", "type": "score", "subject": "page",
                   "instructions": "x", "inputs": ["url"], "levels": [{"label": "low", "description": "a"},
                   {"label": "high", "description": "b"}], "thresholds": {"below": 1.5}}),
            json!({"id": "q-image", "version": "1.0.0", "name": "Q Image", "type": "predicate", "subject": "image",
                   "instructions": "x", "inputs": ["image"]}),
        ];
        let keys: Vec<&str> = Source.columns(&cfg).iter().map(|c| c.key).collect();
        assert_eq!(
            &keys[..4],
            [
                "Q Score Score",
                "Q Score Level",
                "Q Score Confidence",
                "Q Score Probabilities"
            ]
        );
        assert!(!keys.iter().any(|k| k.starts_with("Q Image")));
        let filters: Vec<&str> = Source.filters(&cfg).iter().map(|f| f.id).collect();
        assert!(filters.contains(&"Q Score: low"));
        assert!(filters.contains(&"Q Score: Below Threshold"));
    }

    // spec: AI-037 [M4]
    // Filter je Typ und die übergreifenden Filter; Systemfrage gewinnt bei gleicher `id` (K4-63).
    #[test]
    fn filters_per_type_and_shared_filters() {
        let mut cfg = cfg_with(&["search-intent", "title-matches-content", "soft-404"]);
        cfg.ai.questions = vec![
            json!({"id": "soft-404", "version": "9.0.0", "name": "Other", "type": "predicate",
            "subject": "page", "instructions": "x", "inputs": ["url"]}),
        ];
        let ids: Vec<&str> = Source.filters(&cfg).iter().map(|f| f.id).collect();
        for id in [
            "Refusals",
            "Errors",
            "Pending",
            "Self-reported Probabilities",
            "AI Search Intent: informational",
            "AI Search Intent: navigational",
            "AI Search Intent: commercial",
            "AI Search Intent: transactional",
            "AI Search Intent: unclear",
            "AI Search Intent: Low Confidence",
            "AI Title Matches Content: True",
            "AI Title Matches Content: False",
            "AI Title Matches Content: Uncertain",
            "AI Soft 404: Disagrees With Heuristic",
        ] {
            assert!(ids.contains(&id), "{id} fehlt: {ids:?}");
        }
        assert!(!ids.contains(&"AI Title Matches Content: Disagrees With Heuristic"));
        assert!(!ids.iter().any(|i| i.starts_with("Other")));
        assert!(Source.filters(&cfg).iter().all(|f| !f.is_stub()));
    }

    // spec: AI-037 [M4]
    // K4-72: Profil vor Definition vor Standard; die Werte stehen im SQL der Spalte und der Filter.
    #[test]
    fn thresholds_reach_columns_and_filters() {
        let mut cfg = cfg_with(&["title-matches-content"]);
        cfg.ai.thresholds.insert(
            "title-matches-content".into(),
            QuestionThresholds {
                true_at: Some(0.05),
                uncertain: Some([0.1, 0.2]),
                ..Default::default()
            },
        );
        let q = &active(&cfg)[0];
        assert_eq!(q.thresholds.true_at, 0.05);
        let col = question_columns(q, false).remove(0);
        match col.sql {
            crate::defs::ColumnSql::Expr(sql) => assert!(sql.contains(">= 0.05"), "{sql}"),
            _ => panic!("Ausdruck erwartet"),
        }
        let uncertain = question_filters(q)
            .into_iter()
            .find(|f| f.id.ends_with("Uncertain"))
            .unwrap();
        assert!(uncertain.predicate.contains(">= 0.1") && uncertain.predicate.contains("< 0.2"));
        assert_eq!(resolve(None, Some(&json!({"true_at": 0.7}))).true_at, 0.7);
    }

    // spec: AI-020 [M4]
    // K4-38: Die Statusspalten tragen die Hinweis-IDs (`Skipped (input unavailable)`, `Error: Output limit reached`).
    #[test]
    fn status_columns_carry_the_hint_ids() {
        let cfg = cfg_with(&["page-type"]);
        for c in Source.columns(&cfg) {
            let hints: std::collections::BTreeMap<&str, &str> =
                c.status_hints.iter().copied().collect();
            if c.key.ends_with(" Status") {
                assert_eq!(
                    hints.get("Skipped (input unavailable)"),
                    Some(&"status-hint-input-unavailable")
                );
                assert_eq!(
                    hints.get("Error: Output limit reached"),
                    Some(&"status-hint-output-limit-reached")
                );
            } else {
                assert!(hints.is_empty(), "{}", c.key);
            }
        }
    }

    /// Synthetische Crawl-Datei: 10 Seiten-URLs, drei Benutzerfragen (predicate, choice, score) mit Grenzwerten
    /// (AI-037 Testfixture: 0,35; 0,4999; 0,5; 0,6499; 0,65; Score 1,49/1,5) und Statuswerten aus AI-020.
    struct Synthetic {
        _dir: tempfile::TempDir,
        file: os_store::CrawlFile,
        cfg: CrawlConfig,
    }

    fn synthetic() -> Synthetic {
        use os_model::{IdSource, SeededIds, Timestamp};
        let questions = vec![
            json!({"id": "q-pred", "version": "1.0.0", "name": "Q Pred", "type": "predicate", "subject": "page",
                   "instructions": "x", "inputs": ["url"]}),
            json!({"id": "q-choice", "version": "1.0.0", "name": "Q Choice", "type": "choice", "subject": "page",
                   "instructions": "x", "inputs": ["url"], "choices": [{"value": "a", "description": "A"},
                   {"value": "b", "description": "B"}, {"value": "c", "description": "C"}]}),
            json!({"id": "q-score", "version": "1.0.0", "name": "Q Score", "type": "score", "subject": "page",
                   "instructions": "x", "inputs": ["url"], "levels": [{"label": "low", "description": "L"},
                   {"label": "mid", "description": "M"}, {"label": "high", "description": "H"}],
                   "thresholds": {"below": 1.5}}),
        ];
        let mut cfg = cfg_with(&["q-pred", "q-choice", "q-score"]);
        cfg.ai.questions = questions.clone();
        let dir = tempfile::tempdir().unwrap();
        let at = Timestamp::UNIX_EPOCH;
        let file = os_store::CrawlFile::create(
            &dir.path().join("d02a.ospider"),
            &os_store::CrawlInit {
                config: cfg.clone(),
                crawl_id: SeededIds::new(7).new_crawl_id(at),
                mode: os_model::CrawlMode::Spider,
                start_url: Some("https://site.test/".into()),
                list_source: None,
                project: "fixture".into(),
                name: "d02a".into(),
                created_at: at,
            },
            os_store::StorageProfile::Balanced,
        )
        .unwrap();
        let c = file.conn();
        for id in 1..=10 {
            c.execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,\
                 url_length,status_code,content_class,indexability) VALUES(?1,?2,?2,'https://site.test',1,1,'done',\
                 'link',0,20,200,'HTML','Indexable')",
                rusqlite::params![id, format!("https://site.test/p{id:02}")],
            )
            .unwrap();
        }
        for q in &questions {
            c.execute(
                "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', ?2)",
                rusqlite::params![q["id"].as_str().unwrap(), q.to_string()],
            )
            .unwrap();
        }
        let answer = |url: i64, q: &str, status: &str, answer: Option<Value>, source: &str| {
            c.execute(
                "INSERT INTO ai_answers(url_id, question_id, question_version, answer_json, source, model, status) \
                 VALUES(?1, ?2, '1.0.0', ?3, ?4, 'mock-model', ?5)",
                rusqlite::params![url, q, answer.map(|a| a.to_string()), source, status],
            )
            .unwrap();
        };
        for (url, p) in [(1, 0.35), (2, 0.4999), (3, 0.5), (4, 0.6499), (5, 0.65)] {
            answer(
                url,
                "q-pred",
                "Success",
                Some(json!({"type": "predicate", "probability": p})),
                "decisions-api",
            );
        }
        answer(
            6,
            "q-pred",
            "Refusal",
            Some(json!({"refusal_reason": "policy"})),
            "decisions-api",
        );
        answer(
            7,
            "q-pred",
            "Error: 500 Internal Server Error",
            None,
            "decisions-api",
        );
        answer(8, "q-pred", "Pending", None, "decisions-api");
        answer(9, "q-pred", "Skipped (scope)", None, "decisions-api");
        answer(10, "q-pred", "Quota exceeded", None, "decisions-api");
        // Antwort in Anbieterreihenfolge (c, b, a), Definitionsreihenfolge a, b, c (Befund B2 der Abnahme D03).
        answer(
            1,
            "q-choice",
            "Success (cached)",
            Some(json!({"type": "choice", "choice": "b", "confidence": 0.41,
            "probabilities": [{"value": "c", "probability": 0.25}, {"value": "b", "probability": 0.41},
            {"value": "a", "probability": 0.34}]})),
            "self-reported",
        );
        answer(
            2,
            "q-choice",
            "Refusal",
            Some(json!({"refusal_reason": null})),
            "self-reported",
        );
        answer(
            1,
            "q-score",
            "Success",
            Some(
                json!({"type": "score", "score": 1.49, "level_index": 1, "level": "mid",
            "confidence": 0.7, "probabilities": [{"value": 0, "label": "low", "probability": 0.2},
            {"value": 1, "label": "mid", "probability": 0.7}, {"value": 2, "label": "high", "probability": 0.1}]}),
            ),
            "decisions-api",
        );
        answer(
            2,
            "q-score",
            "Success",
            Some(
                json!({"type": "score", "score": 1.5, "level_index": 2, "level": "high",
            "confidence": 0.6, "probabilities": [{"value": 0, "label": "low", "probability": 0.1},
            {"value": 1, "label": "mid", "probability": 0.3}, {"value": 2, "label": "high", "probability": 0.6}]}),
            ),
            "decisions-api",
        );
        Synthetic {
            _dir: dir,
            file,
            cfg,
        }
    }

    fn registry(s: &Synthetic) -> Vec<TabDef> {
        crate::tabs::configured_for_file(&s.cfg, &s.file)
    }

    fn count(s: &Synthetic, filter: &str) -> u64 {
        let tabs = registry(s);
        crate::views::query_view_in(
            &tabs,
            &s.file,
            &s.cfg,
            &crate::views::ViewQuery::new(ID, filter),
        )
        .unwrap_or_else(|e| panic!("{filter}: {e:?}"))
        .total
    }

    fn rows(
        s: &Synthetic,
        tab: &str,
        columns: &[&str],
        sort: Option<&str>,
    ) -> Vec<Vec<os_model::Value>> {
        let tabs = registry(s);
        let mut q = crate::views::ViewQuery::new(tab, "All");
        q.columns =
            crate::views::ColumnSelection::Named(columns.iter().map(|c| c.to_string()).collect());
        q.limit = 500;
        if let Some(col) = sort {
            q.sort = vec![crate::defs::SortKey {
                column: col.to_string(),
                descending: false,
            }];
        }
        crate::views::query_view_in(&tabs, &s.file, &s.cfg, &q)
            .unwrap_or_else(|e| panic!("{tab}: {e:?}"))
            .rows
    }

    // spec: AI-037 [M4]
    // Grenzwerte (synthetische Antworten): 0,50 → true, 0,4999 → false; Band [0,35; 0,65): 0,35 und 0,6499 Uncertain,
    // 0,65 nicht, überschneidet sich mit True/False; `Below Threshold` mit 1,5 enthält 1,49, nicht 1,5; Score-Level-Filter
    // nach dem Label aus `<Q> Level`; Low Confidence bei 0,41.
    #[test]
    fn filters_follow_the_boundaries_on_a_fixture_file() {
        let s = synthetic();
        assert_eq!(count(&s, "All"), 10);
        assert_eq!(count(&s, "Q Pred: True"), 3);
        assert_eq!(count(&s, "Q Pred: False"), 2);
        assert_eq!(count(&s, "Q Pred: Uncertain"), 4);
        assert_eq!(count(&s, "Q Score: Below Threshold"), 1);
        assert_eq!(count(&s, "Q Score: mid"), 1);
        assert_eq!(count(&s, "Q Score: high"), 1);
        assert_eq!(count(&s, "Q Score: low"), 0);
        assert_eq!(count(&s, "Q Choice: b"), 1);
        assert_eq!(count(&s, "Q Choice: Low Confidence"), 1);
        let values = rows(&s, ID, &["Address", "Q Pred", "Q Pred Probability"], None);
        assert_eq!(values[1][1], os_model::Value::Bool(false), "0,4999");
        assert_eq!(values[2][1], os_model::Value::Bool(true), "0,5");
    }

    // spec: AI-038 [M4]
    // spec: AI-020 [M4]
    // Refusals im Filter `Refusals`, nicht in `Errors`; `Errors` = `Error: …`, `Quota exceeded`, `Budget exceeded`;
    // Pending und Self-reported; Wertespalten bei Refusal leer, `<Q> Refusal Reason` gefüllt (falls geliefert).
    #[test]
    fn refusals_errors_pending_and_self_reported() {
        let s = synthetic();
        assert_eq!(count(&s, "Refusals"), 2);
        assert_eq!(count(&s, "Errors"), 2);
        assert_eq!(count(&s, "Pending"), 1);
        assert_eq!(count(&s, "Self-reported Probabilities"), 1);
        let r = rows(
            &s,
            ID,
            &[
                "Q Pred",
                "Q Pred Probability",
                "Q Pred Status",
                "Q Pred Refusal Reason",
                "Q Pred Model",
            ],
            None,
        );
        assert_eq!(
            r[5],
            vec![
                os_model::Value::Null,
                os_model::Value::Null,
                os_model::Value::Text("Refusal".into()),
                os_model::Value::Text("policy".into()),
                os_model::Value::Text("mock-model".into()),
            ]
        );
        for row in &r[6..] {
            assert_eq!(row[0], os_model::Value::Null, "{row:?}");
            assert_eq!(row[1], os_model::Value::Null, "{row:?}");
            assert_eq!(row[3], os_model::Value::Null, "{row:?}");
        }
    }

    // spec: AI-036 [M4]
    // `<Q> Probabilities` ist JSON mit Schlüsseln in Definitionsreihenfolge (Antwort in anderer Reihenfolge);
    // Wertespalten bei Status ≠ Success leer; `<Q>` (predicate) sortiert false < true < leer; Internal und „AI Decisions“
    // zeigen für dieselbe URL identische Werte.
    #[test]
    fn values_order_sorting_and_internal_parity() {
        let s = synthetic();
        let r = rows(
            &s,
            ID,
            &["Q Choice", "Q Choice Confidence", "Q Choice Probabilities"],
            None,
        );
        assert_eq!(r[0][0], os_model::Value::Text("b".into()));
        assert_eq!(r[0][1], os_model::Value::Float(0.41));
        let os_model::Value::Text(json) = &r[0][2] else {
            panic!("JSON erwartet: {:?}", r[0][2]);
        };
        assert_eq!(json, r#"{"a":0.34,"b":0.41,"c":0.25}"#);
        let parsed: Value = serde_json::from_str(json).unwrap();
        assert_eq!(
            parsed.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(
            r[1],
            vec![os_model::Value::Null; 3],
            "Refusal: Wertespalten leer"
        );
        let sorted = rows(&s, ID, &["Q Pred"], Some("Q Pred"));
        let kinds: Vec<&os_model::Value> = sorted.iter().map(|r| &r[0]).collect();
        let first_true = kinds
            .iter()
            .position(|v| **v == os_model::Value::Bool(true))
            .unwrap();
        let first_null = kinds
            .iter()
            .position(|v| **v == os_model::Value::Null)
            .unwrap();
        assert!(kinds[..first_true]
            .iter()
            .all(|v| **v == os_model::Value::Bool(false)));
        assert!(kinds[first_true..first_null]
            .iter()
            .all(|v| **v == os_model::Value::Bool(true)));
        assert!(kinds[first_null..]
            .iter()
            .all(|v| **v == os_model::Value::Null));
        let all: Vec<&str> = registry(&s)
            .iter()
            .find(|t| t.id == ID)
            .unwrap()
            .columns
            .iter()
            .map(|c| c.key)
            .filter(|k| k.starts_with("Q "))
            .collect();
        assert_eq!(rows(&s, ID, &all, None), rows(&s, "Internal", &all, None));
    }

    // spec: AI-037 [M4]
    // Schwellwertänderung im Profil (K4-72) wirkt auf Spalten und Filterzähler ohne Änderung der Datei.
    #[test]
    fn threshold_change_updates_columns_and_counts() {
        let mut s = synthetic();
        assert_eq!(count(&s, "Q Pred: True"), 3);
        s.cfg.ai.thresholds.insert(
            "q-pred".into(),
            QuestionThresholds {
                true_at: Some(0.36),
                ..Default::default()
            },
        );
        assert_eq!(count(&s, "Q Pred: True"), 4);
        assert_eq!(count(&s, "Q Pred: False"), 1);
        let r = rows(&s, ID, &["Q Pred"], None);
        assert_eq!(r[1][0], os_model::Value::Bool(true));
        let counts = crate::views::filter_counts_in(&registry(&s), &s.file, &s.cfg).unwrap();
        let c = counts
            .iter()
            .find(|c| c.tab == ID && c.filter == "Q Pred: True")
            .expect("Zähler in der Übersicht");
        assert_eq!(c.count, Some(4));
    }

    // spec: UI-004 [M4]
    // Schalter aus: die gemeinsame Filterfunktion entfernt den Tab und die KI-Spalten in Internal (E-2 b).
    #[test]
    fn without_ai_drops_the_tab_and_the_internal_ai_columns() {
        let s = synthetic();
        let tabs = crate::tabs::without_ai(registry(&s));
        assert!(!tabs.iter().any(|t| t.id == ID));
        let internal = tabs.iter().find(|t| t.id == "Internal").unwrap();
        assert!(!internal.columns.iter().any(|c| c.key.starts_with("Q ")));
        assert!(!internal.columns.iter().any(is_ai_column));
        let full = registry(&s);
        let internal = full.iter().find(|t| t.id == "Internal").unwrap();
        assert!(internal.columns.iter().any(|c| c.key == "Q Pred Status"));
    }

    // spec: AI-036 [M4]
    // M4-D02a-N2 (B-5): Der Export des Tabs mit Standardspalten enthält `<Q> Version`; die Ansicht nicht.
    #[test]
    fn default_export_columns_add_the_version_column() {
        let s = synthetic();
        let tabs = registry(&s);
        let tab = tabs.iter().find(|t| t.id == ID).unwrap();
        let cols = default_export_columns(tab).unwrap();
        for q in ["Q Pred", "Q Choice", "Q Score"] {
            assert!(cols.contains(&format!("{q} Version")), "{cols:?}");
            assert!(cols.contains(&format!("{q} Status")), "{cols:?}");
        }
        assert!(!tab
            .columns
            .iter()
            .any(|c| c.key == "Q Pred Version" && c.default_visible));
        let internal = tabs.iter().find(|t| t.id == "Internal").unwrap();
        assert!(default_export_columns(internal).is_none());
    }

    // spec: UI-004 [M4]
    // M4-D02a-N2: die gemeinsame Stelle liefert bei Schalter aus keine KI-Tabs und keine KI-Spalten, an das volle Register.
    #[test]
    fn configured_for_switch_is_the_single_source() {
        let s = synthetic();
        let off = crate::tabs::configured_for_switch(&s.cfg, Some(&s.file), false);
        assert!(!off.iter().any(|t| t.id == ID));
        assert!(off.iter().all(|t| !t.columns.iter().any(is_ai_column)));
        let on = crate::tabs::configured_for_switch(&s.cfg, Some(&s.file), true);
        let internal = on.iter().find(|t| t.id == "Internal").unwrap();
        assert!(internal.columns.iter().any(|c| c.key == "Q Pred"));
        assert!(on.iter().any(|t| t.id == ID));
    }

    /// Werte des Ausdrucks `expr` der maßgeblichen Zeile je URL (aufsteigend nach `urls.id`), über `q.pick`.
    fn picked(s: &Synthetic, q: &Question, expr: &str) -> Vec<Option<String>> {
        let sql = format!(
            "SELECT CAST({} AS TEXT) FROM urls u ORDER BY u.id",
            q.pick(expr)
        );
        let mut stmt = s.file.conn().prepare(&sql).unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, Option<String>>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    }

    // spec: AI-037 [M4]
    // fix-ai037-zeitbudget (b): Mit genau einer gespeicherten Version liest `pick` direkt über den Primärschlüssel; die Werte
    // jeder Spalte und jedes Filters sind dieselben wie über die Sortierung nach Version.
    #[test]
    fn direct_pick_equals_the_ordered_pick_with_one_version() {
        let s = synthetic();
        for q in active_for_file(&s.cfg, &s.file) {
            assert!(q.stored_once, "{}", q.id);
            let ordered = Question {
                stored_once: false,
                ..q.clone()
            };
            assert_ne!(q.pick("a.status"), ordered.pick("a.status"));
            let mut exprs: Vec<String> = vec!["a.status".into(), "a.answer_json".into()];
            exprs.push(q.predicate_expr());
            exprs.push(q.probabilities_expr());
            for c in question_columns(&q, false) {
                if let ColumnSql::Expr(sql) = c.sql {
                    exprs.push(format!("({sql})"));
                }
            }
            for e in &exprs[..4] {
                assert_eq!(picked(&s, &q, e), picked(&s, &ordered, e), "{} {e}", q.id);
            }
            for f in question_filters(&q) {
                let count = |pred: &str| -> i64 {
                    s.file
                        .conn()
                        .query_row(
                            &format!("SELECT COUNT(*) FROM urls u WHERE {pred}"),
                            [],
                            |r| r.get(0),
                        )
                        .unwrap()
                };
                let ordered_filter = question_filters(&ordered)
                    .into_iter()
                    .find(|o| o.id == f.id)
                    .unwrap();
                if f.id.ends_with("Disagrees With Heuristic") {
                    continue;
                }
                assert_eq!(
                    count(f.predicate),
                    count(ordered_filter.predicate),
                    "{}",
                    f.id
                );
            }
        }
    }

    // spec: AI-037 [M4]
    // spec: AI-031 [M4]
    // fix-ai037-zeitbudget (b): Mit zwei gespeicherten Versionen bleibt der Weg über die Sortierung: die aktuelle Version gilt,
    // fehlt sie für eine URL, die ältere.
    #[test]
    fn two_versions_keep_the_ordered_pick() {
        let s = synthetic();
        let c = s.file.conn();
        let old = json!({"id": "q-choice", "version": "0.9.0", "name": "Q Choice", "type": "choice", "subject": "page",
            "instructions": "x", "inputs": ["url"], "choices": [{"value": "a", "description": "A"},
            {"value": "b", "description": "B"}, {"value": "c", "description": "C"}]});
        c.execute(
            "INSERT INTO ai_questions(id, version, definition_json) VALUES('q-choice', '0.9.0', ?1)",
            [old.to_string()],
        )
        .unwrap();
        for url in [1, 3] {
            c.execute(
                "INSERT INTO ai_answers(url_id, question_id, question_version, answer_json, source, model, status) \
                 VALUES(?1, 'q-choice', '0.9.0', ?2, 'decisions-api', 'old-model', 'Success')",
                rusqlite::params![
                    url,
                    json!({"type": "choice", "choice": "c", "confidence": 0.9,
                           "probabilities": [{"value": "c", "probability": 0.9}]})
                    .to_string()
                ],
            )
            .unwrap();
        }
        let q = active_for_file(&s.cfg, &s.file)
            .into_iter()
            .find(|q| q.id == "q-choice")
            .unwrap();
        assert!(!q.stored_once);
        assert_eq!(q.stored_versions, ["1.0.0", "0.9.0"]);
        let r = rows(
            &s,
            ID,
            &["Q Choice", "Q Choice Model", "Q Choice Version"],
            None,
        );
        assert_eq!(
            r[0][0],
            os_model::Value::Text("b".into()),
            "aktuelle Version gilt"
        );
        assert_eq!(
            r[2][0],
            os_model::Value::Text("c".into()),
            "ohne aktuelle Version die ältere"
        );
        assert_eq!(r[2][2], os_model::Value::Text("0.9.0".into()));
        assert_eq!(count(&s, "Q Choice: c"), 1);
    }

    /// Wie viele Tab-Stücke der Übersicht für `cfg` schon vorliegen (ohne zu zählen).
    fn pieces(s: &Synthetic, cfg: &CrawlConfig) -> crate::views::OverviewProgress {
        crate::views::overview_progress(&s.file, cfg, &os_model::CancelToken::new(), 0).unwrap()
    }

    // spec: AI-037 [M4]
    // fix-ai037-zeitbudget (a): Nach einer reinen Schwellwertänderung bleiben die gezählten Stücke aller übrigen Tabs gültig,
    // nur „AI Decisions“ wird neu gezählt; die Zähler sind dieselben wie bei einer vollständigen Neuzählung.
    #[test]
    fn threshold_change_recounts_only_the_ai_decisions_tab() {
        let s = synthetic();
        let cancel = os_model::CancelToken::new();
        let (before, _) = crate::views::overview_facts(&s.file, &s.cfg, &cancel).unwrap();
        assert!(pieces(&s, &s.cfg).complete());
        let mut changed = s.cfg.clone();
        changed.ai.thresholds.insert(
            "q-pred".into(),
            QuestionThresholds {
                true_at: Some(0.36),
                ..Default::default()
            },
        );
        let p = pieces(&s, &changed);
        assert_eq!(p.done + 1, p.total, "nur ein Tab fehlt: {p:?}");
        let (after, _) = crate::views::overview_facts(&s.file, &changed, &cancel).unwrap();
        let full =
            crate::views::filter_counts_in(&registry_for(&s, &changed), &s.file, &changed).unwrap();
        let key = |c: &crate::views::FilterCount| (c.tab.clone(), c.filter.clone(), c.count);
        assert_eq!(
            after.counts.iter().map(key).collect::<Vec<_>>(),
            full.iter().map(key).collect::<Vec<_>>(),
            "gleich einer vollständigen Zählung"
        );
        let true_count = |f: &crate::views::OverviewFacts| {
            f.counts
                .iter()
                .find(|c| c.tab == ID && c.filter == "Q Pred: True")
                .and_then(|c| c.count)
        };
        assert_eq!(true_count(&before), Some(3));
        assert_eq!(true_count(&after), Some(4));
    }

    // spec: AI-037 [M4]
    // fix-ai037-zeitbudget (a): Jede andere Änderung des Profils verwirft weiter alle Stücke.
    #[test]
    fn any_other_profile_change_still_recounts_every_tab() {
        let s = synthetic();
        let cancel = os_model::CancelToken::new();
        crate::views::overview_facts(&s.file, &s.cfg, &cancel).unwrap();
        let mut changed = s.cfg.clone();
        changed.content.low_word_count += 1;
        assert_eq!(pieces(&s, &changed).done, 0);
        let mut changed = s.cfg.clone();
        changed.ai.active_questions.retain(|q| q != "q-score");
        assert_eq!(pieces(&s, &changed).done, 0);
    }

    // spec: AI-037 [M4]
    // fix-ai037-zeitbudget (a): Ein neuer Datenstand der Crawl-Datei (laufender Crawl, neuer KI-Lauf, Segment-Neuzuordnung –
    // jeder schreibt eine neue Änderungsnummer) verwirft die behaltenen Stücke; die Schwellwertänderung zählt dann alles neu.
    #[test]
    fn a_new_data_version_discards_the_kept_counts() {
        let s = synthetic();
        let cancel = os_model::CancelToken::new();
        crate::views::overview_facts(&s.file, &s.cfg, &cancel).unwrap();
        let seq = os_store::queries::change_seq(s.file.conn()).unwrap() + 1;
        s.file
            .conn()
            .execute(
                "UPDATE urls SET status_code = 404, change_seq = ?1 WHERE id = 10",
                [seq as i64],
            )
            .unwrap();
        s.file
            .conn()
            .execute(
                "INSERT OR REPLACE INTO crawl_meta(key, value) VALUES('change_seq', ?1)",
                [seq.to_string()],
            )
            .unwrap();
        let mut changed = s.cfg.clone();
        changed.ai.thresholds.insert(
            "q-pred".into(),
            QuestionThresholds {
                true_at: Some(0.36),
                ..Default::default()
            },
        );
        assert_eq!(
            pieces(&s, &changed).done,
            0,
            "neuer Datenstand: nichts behalten"
        );
        let (after, _) = crate::views::overview_facts(&s.file, &changed, &cancel).unwrap();
        let ok200 = after
            .counts
            .iter()
            .find(|c| c.tab == "Response Codes" && c.filter == "Client Error (4XX)")
            .and_then(|c| c.count);
        assert_eq!(ok200, Some(1), "Zähler aus dem neuen Datenstand");
    }

    fn registry_for(s: &Synthetic, cfg: &CrawlConfig) -> Vec<TabDef> {
        crate::tabs::configured_for_file(cfg, &s.file)
    }
}
