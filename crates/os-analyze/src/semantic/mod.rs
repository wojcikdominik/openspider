//! Semantische Analyse (04 Abschnitt L): Rechenkern gegen gespeicherte Vektoren, ohne Anbieteraufruf.
//!
//! Ablauf: [`SemanticAnalysis::load`] liest die Vektoren **eines** Embedding-Satzes ([`EmbeddingSource`]) und bildet die
//! Vergleichsmenge (INTEG-184); [`SemanticAnalysis::run`] rechnet nächsten Partner, Anzahl (INTEG-181) und Abstand zum
//! Schwerpunkt (INTEG-182); [`SemanticAnalysis::partners`] liefert die Detailansicht einer URL (INTEG-183). Geänderte Schwellen
//! brauchen nur einen neuen Lauf über dieselben Vektoren.
//!
//! Die Vektoren holt `os_ai::embeddings::run`. Der Teilschritt [`run`] der Crawl-Analyse rechnet mit dem Satz aus [`active_set`];
//! Tabs, Filter, Issues und Exporte lesen das gespeicherte Ergebnis.
//!
//! [`stored`] legt Ergebnisse in der Crawl-Datei ab und liest sie.
//!
//! Ergebnisse sind unabhängig von Threadzahl, URL-Kennungen und Reihenfolge der Vektoren in der Datei.
//!
//! [`cluster`] rechnet das Content-Cluster-Diagramm (INTEG-186, INTEG-189).
mod ann;
pub mod cluster;
mod relevance;
mod rules;
pub mod search;
mod similarity;
pub mod stored;
mod vectors;

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use os_model::config::{EmbeddingsConfig, PAGE_EMBEDDING_PROMPT};
use os_model::{CancelToken, Cancelled, CrawlConfig, StepState};
use os_store::ai::embeddings::{self, EmbeddingRow, EmbeddingSource};
use os_store::{CrawlFile, StoreError};

pub use relevance::is_low_relevance;
pub use rules::CompiledRules;

use ann::Index;
use similarity::Threshold;
use vectors::Corpus;

/// Bis zu dieser Zahl von URLs wird jedes Paar gerechnet, darüber genähert (INTEG-181).
pub const EXACT_LIMIT: usize = 100_000;

/// Näherung: So viele Ziele vergleicht eine Quelle mindestens, bevor sie aufhört. Gemessen am 22.12.2026 auf dem Mac mini
/// (`tests/semantic_scale.rs`): findet mindestens 99 % der Paare über der Schwelle und ist über [`EXACT_LIMIT`] schneller als die
/// exakte Rechnung. Der nächste Partner unterhalb der Schwelle kann abweichen (INTEG-181, Festlegung 23.12.2026).
pub const CANDIDATE_BUDGET: usize = 32_768;

/// Schlüssel in `crawl_meta`: Satz (`prompt_id`), dessen gespeichertes Ergebnis genähert ist; leer = exakt.
const APPROXIMATE_KEY: &str = "embeddings.approximate";

/// Ist das gespeicherte Ergebnis des Satzes eine Näherung?
pub fn stored_is_approximate(file: &CrawlFile, prompt_id: &str) -> Result<bool, StoreError> {
    Ok(file.get_meta(APPROXIMATE_KEY)?.as_deref() == Some(prompt_id))
}

/// Spielraum beim Vergleich zweier Werte. Gespeichert wird `f32`; die Rundung beider Vektoren verschiebt den Kosinus um höchstens
/// diesen Betrag. Ein Paar, dessen Vektoren auf genau 0,95 ausgelegt sind, erreicht so die Schwelle 0,95 (INTEG-181).
pub const SCORE_TOLERANCE: f64 = 2.5e-7;

/// Fehler der semantischen Analyse.
#[derive(Debug, thiserror::Error)]
pub enum SemanticError {
    /// Fehler der Crawl-Datei.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// SQL-Fehler.
    #[error("SQLite-Fehler: {0}")]
    Sql(#[from] rusqlite::Error),
    /// Ungültiges Muster (INTEG-184); `key` ist der Konfigurationsschlüssel.
    #[error("{key}: ungültiger regulärer Ausdruck: {message}")]
    InvalidRule { key: String, message: String },
    /// Ein Muster ließ sich für diese Adresse nicht auswerten (Schrittgrenze).
    #[error("Regel für {address} nicht auswertbar: {message}")]
    RuleEvaluation { address: String, message: String },
    /// Schwelle außerhalb des erlaubten Bereichs.
    #[error("{key}: {value} liegt nicht zwischen {min} und {max}")]
    InvalidThreshold {
        key: &'static str,
        value: f64,
        min: f64,
        max: f64,
    },
    /// Gespeicherte Konfiguration nicht lesbar.
    #[error("semantic_runs.config_json: {0}")]
    Config(#[from] serde_json::Error),
    /// Abgebrochen; es gibt kein Teilergebnis.
    #[error(transparent)]
    Cancelled(#[from] Cancelled),
}

/// Rechenoptionen; die Standardwerte gelten für das Produkt, Tests erzwingen damit Näherung und Threadzahl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub exact_limit: usize,
    pub candidate_budget: usize,
    /// `0` = alle CPU-Kerne.
    pub threads: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            exact_limit: EXACT_LIMIT,
            candidate_budget: CANDIDATE_BUDGET,
            threads: 0,
        }
    }
}

/// Was mit den Seiten und Vektoren beim Laden geschah.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Coverage {
    /// URLs der Vergleichsmenge mit brauchbarem Vektor.
    pub usable: usize,
    /// Interne HTML-Seiten (2xx), die zur Vergleichsmenge gehörten, aber keinen Vektor dieses Satzes haben.
    pub missing: usize,
    /// Vektor eines anderen Stands des Satzes oder zu einem inzwischen geänderten Text.
    pub outdated: usize,
    /// Nur ein Vektor eines anderen Anbieters oder Modells oder mit anderer Dimension.
    pub other_model: usize,
    /// Vektor ohne Richtung oder mit nicht endlichen Werten.
    pub invalid: usize,
}

/// Geladene Vergleichsmenge eines Embedding-Satzes.
#[derive(Debug)]
pub struct SemanticAnalysis {
    corpus: Corpus,
    /// `(url_id, Address)` je Position, aufsteigend nach Adresse.
    urls: Vec<(i64, String)>,
    coverage: Coverage,
    options: SearchOptions,
    index: OnceLock<Index>,
}

/// Nächster Partner einer URL.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Partner<'a> {
    pub url_id: i64,
    pub address: &'a str,
    /// Ungerundeter Wert.
    pub score: f64,
}

/// Werte einer URL der Vergleichsmenge. Alle übrigen URLs haben keine Zeile und damit leere Zellen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticRow<'a> {
    pub url_id: i64,
    pub address: &'a str,
    /// `Closest Semantically Similar Address` und `Semantic Similarity Score`, auch unterhalb der Schwelle; `None` ohne
    /// zulässigen Partner oder bei ausgeschalteter Teilfunktion.
    pub closest: Option<Partner<'a>>,
    /// `No. Semantically Similar`; `None` bei ausgeschalteter Teilfunktion. Filter „Semantically Similar“: größer 0.
    pub similar: Option<u32>,
    /// `Semantic Relevance Score`; `None` bei ausgeschalteter Teilfunktion oder Schwerpunkt ohne Richtung.
    pub relevance: Option<f64>,
    /// Filter „Low Relevance Content“.
    pub low_relevance: bool,
}

/// Prüft die Schwellen (INTEG-181: 0,50–1,00; INTEG-182: 0–1).
pub fn validate_thresholds(cfg: &EmbeddingsConfig) -> Result<(), SemanticError> {
    for (key, value, min, max) in [
        (
            "embeddings.similarity_threshold",
            cfg.similarity_threshold,
            0.5,
            1.0,
        ),
        (
            "embeddings.low_relevance_threshold",
            cfg.low_relevance_threshold,
            0.0,
            1.0,
        ),
    ] {
        if !(min..=max).contains(&value) {
            return Err(SemanticError::InvalidThreshold {
                key,
                value,
                min,
                max,
            });
        }
    }
    Ok(())
}

struct Page {
    address: String,
    expects_vector: bool,
}

/// Interne Seiten der Vergleichsmenge (INTEG-184), noch ohne Blick auf die Vektoren.
fn pages(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    rules: &CompiledRules,
    cancel: &CancelToken,
) -> Result<HashMap<i64, Page>, SemanticError> {
    let mut stmt = file.conn().prepare(
        "SELECT id, address, content_class = 'HTML' AND COALESCE(status_code BETWEEN 200 AND 299, 0) \
         FROM urls WHERE is_internal = 1 AND in_tables = 1 \
         AND (?1 = 0 OR COALESCE(indexability, '') <> 'Non-Indexable')",
    )?;
    let mut rows = stmt.query([cfg.embeddings.only_indexable])?;
    let mut pages = HashMap::new();
    while let Some(row) = rows.next()? {
        cancel.checkpoint()?;
        let address: String = row.get(1)?;
        if !rules.in_scope(&address)? {
            continue;
        }
        let page = Page {
            address,
            expects_vector: row.get(2)?,
        };
        pages.insert(row.get(0)?, page);
    }
    Ok(pages)
}

/// Eignung des Vektors einer Seite; ein höherer Wert setzt sich durch, wenn mehrere Stände gespeichert sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Outdated,
    Invalid,
    Usable,
}

fn fit(
    row: &EmbeddingRow<'_>,
    source: &EmbeddingSource,
    current_inputs: Option<&BTreeMap<i64, String>>,
    data: &mut Vec<f32>,
) -> Fit {
    let current = current_inputs
        .is_none_or(|inputs| inputs.get(&row.url_id).map(String::as_str) == Some(row.input_hash));
    if row.prompt_version != source.prompt_version || !current {
        return Fit::Outdated;
    }
    if embeddings::decode_into(row.vector, row.dimensions, data) {
        Fit::Usable
    } else {
        Fit::Invalid
    }
}

impl SemanticAnalysis {
    /// Liest die Vergleichsmenge des Satzes `source`.
    ///
    /// Nur Vektoren mit genau diesem Stand, Anbieter, Modell und dieser Dimension zählen; alle anderen werden übergangen und in
    /// [`Coverage`] gezählt. `current_inputs` nennt je URL den Hash ihres heutigen Eingabetexts: Weicht er ab oder fehlt er, gilt
    /// der Vektor als veraltet. `None` prüft den Text nicht.
    pub fn load(
        file: &CrawlFile,
        cfg: &CrawlConfig,
        source: &EmbeddingSource,
        current_inputs: Option<&BTreeMap<i64, String>>,
        options: SearchOptions,
        cancel: &CancelToken,
    ) -> Result<Self, SemanticError> {
        cancel.checkpoint()?;
        cancel.set_progress(0.0);
        let rules = CompiledRules::compile(&cfg.embeddings)?;
        let mut pages = pages(file, cfg, &rules, cancel)?;

        let mut data = Vec::new();
        let mut fits: HashMap<i64, Fit> = HashMap::new();
        // Kennungen in der Reihenfolge ihrer Vektoren in `data`.
        let mut ids: Vec<i64> = Vec::new();
        let mut cancelled = Ok(());
        embeddings::for_each(file.conn(), source, |row| {
            cancelled = cancel.checkpoint();
            if cancelled.is_ok() && pages.contains_key(&row.url_id) {
                let fit = fit(&row, source, current_inputs, &mut data);
                if fit == Fit::Usable {
                    ids.push(row.url_id);
                }
                let best = fits.entry(row.url_id).or_insert(fit);
                *best = (*best).max(fit);
            }
            cancelled.is_ok()
        })?;
        cancelled?;

        // Seiten ohne Vektor dieses Satzes, zu denen es einen eines anderen gibt.
        let other: Vec<i64> = embeddings::urls_in_other_sets(file.conn(), source)?
            .into_iter()
            .filter(|id| pages.contains_key(id) && !fits.contains_key(id))
            .collect();

        let count = |fit: Fit| fits.values().filter(|f| **f == fit).count();
        let coverage = Coverage {
            usable: ids.len(),
            missing: pages
                .iter()
                .filter(|(id, page)| {
                    page.expects_vector
                        && !fits.contains_key(id)
                        && other.binary_search(id).is_err()
                })
                .count(),
            outdated: count(Fit::Outdated),
            other_model: other.len(),
            invalid: count(Fit::Invalid),
        };

        let mut entries: Vec<(String, i64, u32)> = ids
            .into_iter()
            .zip(0_u32..)
            .filter_map(|(id, slot)| pages.remove(&id).map(|p| (p.address, id, slot)))
            .collect();
        drop(pages);
        entries.sort_unstable();
        let filter = rules.pair_filter(entries.iter().map(|e| e.0.as_str()))?;
        // Mit `crawl_fragments` sind Adressen mit verschiedenem Fragment eigene URLs (CRAWL-004).
        let page_numbers = if cfg.advanced.crawl_fragments {
            Vec::new()
        } else {
            page_numbers(&entries)
        };
        let slots = entries.iter().map(|e| e.2).collect();
        let dimensions = usize::try_from(source.dimensions).unwrap_or(0);
        cancel.set_progress(0.05);
        Ok(Self {
            corpus: Corpus::new(dimensions, data, slots, page_numbers, filter),
            urls: entries.into_iter().map(|e| (e.1, e.0)).collect(),
            coverage,
            options,
            index: OnceLock::new(),
        })
    }

    /// Zählung aus [`SemanticAnalysis::load`].
    pub fn coverage(&self) -> Coverage {
        self.coverage
    }

    /// Wird genähert statt jedes Paar gerechnet? Mengen mit Fragment-Varianten rechnen immer genau.
    pub fn is_approximate(&self) -> bool {
        self.corpus.len() > self.options.exact_limit && !self.corpus.has_page_variants()
    }

    fn threads(&self) -> usize {
        match self.options.threads {
            0 => std::thread::available_parallelism().map_or(1, usize::from),
            n => n,
        }
    }

    /// Rechnet die eingeschalteten Teilfunktionen (`similarity_enabled`, `low_relevance_enabled`) mit den Schwellen aus `cfg`.
    ///
    /// Zeilen aufsteigend nach Adresse. Der Fortschritt steht im `CancelToken`; ein Abbruch liefert [`SemanticError::Cancelled`].
    /// Vergleichsmenge und Paarregeln stehen seit dem Laden fest, Änderungen daran brauchen ein neues [`SemanticAnalysis::load`].
    pub fn run(
        &self,
        cfg: &EmbeddingsConfig,
        cancel: &CancelToken,
    ) -> Result<Vec<SemanticRow<'_>>, SemanticError> {
        validate_thresholds(cfg)?;
        cancel.checkpoint()?;
        let relevance = if cfg.low_relevance_enabled {
            relevance::scores(&self.corpus, cancel)?
        } else {
            vec![None; self.corpus.len()]
        };
        cancel.set_progress(0.1);
        let similar = if cfg.similarity_enabled {
            let threads = self.threads();
            let threshold = Threshold::new(cfg.similarity_threshold, &self.corpus);
            let rows = if self.corpus.has_page_variants() {
                similarity::exact_by_page(&self.corpus, threshold, threads, cancel, (0.1, 1.0))?
            } else if self.is_approximate() {
                let index = self.index(cancel)?;
                index.search_all(&self.corpus, threshold, threads, cancel, (0.3, 1.0))?
            } else {
                similarity::exact(&self.corpus, threshold, threads, cancel, (0.1, 1.0))?
            };
            Some(rows)
        } else {
            None
        };
        cancel.checkpoint()?;
        cancel.set_progress(1.0);
        let rows = self.urls.iter().zip(relevance).enumerate();
        Ok(rows
            .map(|(i, ((url_id, address), relevance))| {
                let similar = similar.as_ref().map(|rows| rows[i]);
                SemanticRow {
                    url_id: *url_id,
                    address,
                    closest: similar.and_then(|s| s.closest).map(|p| self.partner(p)),
                    similar: similar.map(|s| s.count),
                    relevance,
                    low_relevance: relevance
                        .is_some_and(|score| is_low_relevance(score, cfg.low_relevance_threshold)),
                }
            })
            .collect())
    }

    /// Die Partner aller `rows` mit mindestens einem Partner, je URL höchstens `limit`, in der Reihenfolge von
    /// [`SemanticAnalysis::partners`]; verteilt auf alle Kerne.
    pub fn partners_of(
        &self,
        rows: &[SemanticRow<'_>],
        limit: usize,
        cfg: &EmbeddingsConfig,
        cancel: &CancelToken,
    ) -> Result<HashMap<i64, Vec<Partner<'_>>>, SemanticError> {
        validate_thresholds(cfg)?;
        let positions: HashMap<i64, usize> = self.urls.iter().map(|(id, _)| *id).zip(0..).collect();
        let sources: Vec<(i64, usize)> = rows
            .iter()
            .filter(|r| r.similar.is_some_and(|n| n > 0))
            .filter_map(|r| Some((r.url_id, *positions.get(&r.url_id)?)))
            .collect();
        if sources.is_empty() {
            return Ok(HashMap::new());
        }
        let index = if self.is_approximate() {
            Some(self.index(cancel)?)
        } else {
            None
        };
        let threshold = Threshold::new(cfg.similarity_threshold, &self.corpus);
        let found = similarity::parallel(
            sources.len(),
            self.threads(),
            cancel,
            (0.0, 1.0),
            Vec::new,
            |task, out| {
                let (url_id, source) = sources[task];
                let mut hits = similarity::partners(&self.corpus, index, threshold, source);
                hits.truncate(limit);
                out.push((url_id, hits));
            },
        )?;
        Ok(found
            .into_iter()
            .flatten()
            .map(|(id, hits)| (id, hits.into_iter().map(|p| self.partner(p)).collect()))
            .collect())
    }

    /// Alle Partner einer URL ab der Schwelle, absteigend nach Wert, bei Gleichstand nach Adresse (INTEG-183). Die Zahl entspricht
    /// immer [`SemanticRow::similar`]. Leer für URLs außerhalb der Vergleichsmenge.
    pub fn partners(
        &self,
        url_id: i64,
        cfg: &EmbeddingsConfig,
        cancel: &CancelToken,
    ) -> Result<Vec<Partner<'_>>, SemanticError> {
        validate_thresholds(cfg)?;
        cancel.checkpoint()?;
        let Some(source) = self.urls.iter().position(|(id, _)| *id == url_id) else {
            return Ok(Vec::new());
        };
        let index = if self.is_approximate() {
            Some(self.index(cancel)?)
        } else {
            None
        };
        let threshold = Threshold::new(cfg.similarity_threshold, &self.corpus);
        Ok(similarity::partners(&self.corpus, index, threshold, source)
            .into_iter()
            .map(|p| self.partner(p))
            .collect())
    }

    fn partner(&self, (position, score): (usize, f64)) -> Partner<'_> {
        let (url_id, address) = &self.urls[position];
        Partner {
            url_id: *url_id,
            address,
            score,
        }
    }

    /// Der Index hängt nicht von der Schwelle ab und bleibt für weitere Läufe erhalten.
    fn index(&self, cancel: &CancelToken) -> Result<&Index, SemanticError> {
        if let Some(index) = self.index.get() {
            return Ok(index);
        }
        let budget = self.options.candidate_budget;
        let index = Index::build(&self.corpus, budget, self.threads(), cancel, (0.1, 0.3))?;
        Ok(self.index.get_or_init(|| index))
    }
}

/// Nummer der Seite je Eintrag, gleich für Adressen, die sich nur im Fragment unterscheiden. Leer, solange keine Adresse ein
/// Fragment trägt (der Normalfall, weil die Normalisierung sie entfernt).
fn page_numbers(entries: &[(String, i64, u32)]) -> Vec<u32> {
    if entries.iter().all(|e| !e.0.contains('#')) {
        return Vec::new();
    }
    let mut numbers: HashMap<&str, u32> = HashMap::new();
    entries
        .iter()
        .zip(0_u32..)
        .map(|(entry, next)| {
            let page = entry.0.split_once('#').map_or(&*entry.0, |(page, _)| page);
            *numbers.entry(page).or_insert(next)
        })
        .collect()
}

/// Der Satz, mit dem die Analyse dieser Datei rechnet; `None` ohne passende Vektoren.
///
/// Rangfolge: der zur heutigen Quelle und Modellwahl gewählte Satz (letzter Lauf oder Auswahl in der Oberfläche, auch der eines
/// anderen Prompts, INTEG-188), sonst der größte Satz der eingestellten Quelle mit dem ausdrücklich gewählten Modell. Ist kein Modell
/// gewählt und keine Wahl gespeichert, zählt ein Satz nur, wenn er der einzige ist: Welches Modell der Standard ist, weiß diese
/// Schicht nicht. Ein eigener Prompt nennt sein Modell selbst.
pub fn active_set(
    conn: &embeddings::Connection,
    cfg: &CrawlConfig,
) -> Result<Option<EmbeddingSource>, StoreError> {
    let prompt = cfg.embeddings.prompt_id();
    let mut sets = embeddings::current_sets(conn, cfg)?;
    let choice = cfg.embedding_choice();
    if let Some(selected) = embeddings::selected(conn, &choice)? {
        if sets.iter().any(|s| s.source == selected) {
            return Ok(Some(selected));
        }
    }
    sets.retain(|s| s.source.prompt_id == prompt);
    if choice.is_empty() {
        return Ok((sets.len() == 1).then(|| sets.remove(0).source));
    }
    Ok(sets
        .into_iter()
        .filter(|s| {
            prompt != PAGE_EMBEDDING_PROMPT
                || format!("{}/{}", s.source.provider, s.source.model) == choice
        })
        .max_by_key(|s| (s.vectors, s.source.dimensions))
        .map(|s| s.source))
}

/// `prompt_id` der gespeicherten Ergebnisse, die Tabs, Filter, Detailansicht und Exporte zeigen: der des gewählten Satzes.
pub fn result_prompt(file: &CrawlFile, cfg: &CrawlConfig) -> Result<String, StoreError> {
    Ok(active_set(file.conn(), cfg)?
        .map_or_else(|| cfg.embeddings.prompt_id().to_string(), |s| s.prompt_id))
}

/// Name der Voraussetzung „Vektoren vorhanden“ in [`os_model::FilterState::NeedsConfig`]. Kein Schlüssel der Konfiguration: Es
/// fehlt ein Anbieterlauf, nicht eine Einstellung. Die Ausgabewege übersetzen ihn in eine Anleitung.
pub const VECTORS_MISSING: &str = "embeddings.vectors";

/// Was der Anleitung nach fehlt, wenn [`VECTORS_MISSING`] gemeldet wird (Export, CLI, MCP).
pub const VECTORS_MISSING_HINT: &str = "Embeddings berechnen: KI-Anbieter verbinden, ein Modell für Embeddings wählen, der Datenübertragung zustimmen und „Embeddings berechnen“ starten";

/// Voraussetzungen der Embedding-Filter, die von der Datei abhängen (INTEG-180). `None` = nichts fehlt. Die Schalter selbst prüft
/// [`crate::state::filter_state`] vorher.
pub fn missing_prerequisite(
    file: &CrawlFile,
    cfg: &CrawlConfig,
) -> Result<Option<String>, StoreError> {
    if active_set(file.conn(), cfg)?.is_some() {
        return Ok(None);
    }
    // Ein eigener Prompt braucht nicht unbedingt einen Seitentext.
    let text = (cfg.embeddings.prompt_id() == PAGE_EMBEDDING_PROMPT)
        .then(|| cfg.missing_embedding_text())
        .flatten();
    Ok(Some(text.unwrap_or(VECTORS_MISSING).to_string()))
}

/// Teilschritt „Embeddings“ der Crawl-Analyse: rechnet mit den gespeicherten Vektoren des gewählten Satzes und speichert das
/// Ergebnis. Keine Anfrage an einen Anbieter. „Nicht anwendbar“ bei ausgeschalteter Funktion und ohne Vektoren.
pub fn run(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    cancel: &CancelToken,
) -> Result<StepState, crate::AnalyzeError> {
    run_with(file, cfg, SearchOptions::default(), cancel)
}

/// Wie [`run`] mit eigenen Rechenoptionen.
pub fn run_with(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    options: SearchOptions,
    cancel: &CancelToken,
) -> Result<StepState, crate::AnalyzeError> {
    let e = &cfg.embeddings;
    if !e.enabled || !(e.similarity_enabled || e.low_relevance_enabled) {
        return Ok(StepState::NotApplicable);
    }
    let Some(source) = active_set(file.conn(), cfg)? else {
        return Ok(StepState::NotApplicable);
    };
    match compute(file, cfg, &source, options, cancel) {
        Ok(()) => Ok(StepState::Done),
        Err(SemanticError::Cancelled(_)) => Ok(StepState::Pending),
        Err(error) => Err(match error {
            SemanticError::Store(e) => e.into(),
            SemanticError::Sql(e) => e.into(),
            other => StoreError::InvalidInput(other.to_string()).into(),
        }),
    }
}

/// Rechnet und speichert die Ergebnisse von `source`. Ein Abbruch lässt das frühere Ergebnis stehen.
fn compute(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    source: &EmbeddingSource,
    options: SearchOptions,
    cancel: &CancelToken,
) -> Result<(), SemanticError> {
    let inputs = embeddings::expected_inputs(file.conn(), source)?;
    // Der Fortschritt der Crawl-Analyse zählt Teilschritte; der eigene bliebe sonst in deren Anzeige stehen.
    let own = CancelToken::new();
    let _linked = cancel.on_cancel({
        let own = own.clone();
        move || own.cancel()
    });
    let analysis = SemanticAnalysis::load(file, cfg, source, Some(&inputs), options, &own)?;
    let rows = analysis.run(&cfg.embeddings, &own)?;
    let mut partners = analysis.partners_of(&rows, stored::MAX_PARTNERS, &cfg.embeddings, &own)?;
    own.checkpoint()?;
    stored::save(
        file.conn(),
        source,
        &cfg.embeddings,
        &rows,
        |row| Ok(partners.remove(&row.url_id).unwrap_or_default()),
        os_model::Clock::now(&os_model::SystemClock),
    )?;
    let approximate = cfg.embeddings.similarity_enabled && analysis.is_approximate();
    file.set_meta(
        APPROXIMATE_KEY,
        if approximate { &source.prompt_id } else { "" },
    )?;
    let changed: Vec<i64> = rows.iter().map(|r| r.url_id).collect();
    os_store::ai::suggestions::mark_changed(file.conn(), &changed)?;
    Ok(())
}
