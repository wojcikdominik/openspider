//! Lauf des Redirect-Mappings (AI-080 bis AI-082) über eine Crawl-Datei.
//!
//! Reihenfolge: alte und neue Seiten lesen, deterministische Verfahren, Ähnlichkeit für die offenen Zeilen, KI-Bestätigung über
//! [`DecisionRun`](crate::decisions::exec::DecisionRun), Ergebnis in **einer** Transaktion speichern. Einwilligung, Budget,
//! Protokoll, Cache und Wiederholungen kommen aus dem gemeinsamen Laufrahmen.
//!
//! Alte Adressen haben keine Zeile in `urls`. Ihre Elemente tragen deshalb negative Kennungen, und die Antworten des Laufs
//! bleiben auf der Verbindung ([`store::divert_answers`]); dauerhaft sind `ai_redirect_map` und `ai_cache`.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_model::ai::hook::PageAiFields;
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, MicroUsd};
use os_model::config::{AiAppSettings, PAGE_EMBEDDING_MAX_CHARS};
use os_model::CrawlConfig;
use os_store::ai::answers;
use os_store::ai::embeddings::{self as vectors, EmbeddingSource};
use os_store::ai::redirect_map::{self as store, Connection, RedirectRow};
use os_store::{CrawlFile, OpenMode, StoreError};
use serde::{Deserialize, Serialize};

use super::candidates::{add_similar, deterministic, Candidate, Targets, Vectors};
use super::files::Copies;
use super::resolve::{resolve, Hint, Mapping, Row, State};
use super::{
    normalize, question, source, NewPage, OldPage, RedirectSettings, SourceSpec, Thresholds,
    QUESTION_ID, SETTINGS_KEY,
};
use crate::catalog::{Endpoint, ModelRef, TaskType};
use crate::cost::estimate::{confirmation_required, EstimateTotals, RequestTaskEstimate};
use crate::decisions::exec::{
    ActiveQuestion, Confirmation, DecisionRun, RunControl, RunEnd, RunItem, RunOptions, Selection,
};
use crate::decisions::format::{self, ParamValue, ParamValues};
use crate::decisions::input::{truncate_chars, SubjectData};
use crate::decisions::routing::RoutingSetting;
use crate::embeddings::run::{source_need, ExtraTexts, InputContext};
use crate::policy::{FieldSet, FieldValues, InputField, PreparedInput, Redactor, TaskDataFlow};
use crate::run::dataflow::{flow_of, TaskFields};
use crate::run::env::RunEnv;
use crate::run::job::{self, JobConfirmation, JobError, Tools};
use crate::run::lists::{task_need, ModelNeed};
use crate::run_owner::RunOwner;

/// Schlüssel in `crawl_meta`: Angaben zur letzten Berechnung ([`Notes`]).
pub const NOTES_KEY: &str = "ai.redirects.notes";

/// Liest die Seiten einer Crawl-Datei mit Text (App: `os_engine::ai_input::load_pages`).
pub type PageLoader = Arc<dyn Fn(&Path) -> Result<Vec<PageAiFields>, String> + Send + Sync>;

/// Bestimmt den Embedding-Satz einer Datei (App: `os_analyze::semantic::active_set`).
pub type VectorChooser = Arc<
    dyn Fn(&Connection, &CrawlConfig) -> Result<Option<EmbeddingSource>, StoreError> + Send + Sync,
>;

/// Auftrag.
#[derive(Clone)]
pub struct RedirectJob {
    /// Crawl-Datei, in der die Zuordnung steht.
    pub crawl_path: PathBuf,
    pub config: CrawlConfig,
    pub settings: RedirectSettings,
    pub loader: PageLoader,
    /// Kopien älterer Crawl-Dateien.
    pub copies: Arc<Copies>,
    /// Wählt den Satz der Seitenvektoren in der Ziel-Datei; `None` ohne Embeddings.
    pub vectors: Option<VectorChooser>,
    /// Kosten bestätigt (AI-012).
    pub confirmed: bool,
    /// Auch verweigerte Antworten erneut anfragen (AI-015).
    pub retry_refusals: bool,
    /// Nur die Verfahren ohne KI; sendet nie etwas.
    pub without_ai: bool,
}

/// Angaben zur letzten Berechnung.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Notes {
    pub computed_at: Option<String>,
    /// Zusammengeführte Wiederholungen der Liste.
    pub duplicates: usize,
    pub invalid_lines: Vec<usize>,
    /// Liste ohne `Title`, `H1` und `Text`: Zuordnung nur über Merkmale der Adresse.
    pub url_features_only: bool,
    /// Die Suche nach ähnlichen Seiten lief nicht.
    pub no_embeddings: bool,
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectOutcome {
    pub run_id: Option<i64>,
    pub end: RunEnd,
    /// Gesendete Anfragen (ohne Treffer im Zwischenspeicher).
    pub requests: u64,
    pub counts: BTreeMap<String, u64>,
    pub commit_errors: Vec<String>,
}

fn invalid(message: impl Into<String>) -> StoreError {
    StoreError::InvalidInput(message.into())
}

/// Dateifehler mit dem Pfad; eine fehlende Datei wird als solche gemeldet.
pub fn file_error(path: &Path, source: std::io::Error) -> StoreError {
    if source.kind() == std::io::ErrorKind::NotFound {
        return StoreError::NotFound(path.to_path_buf());
    }
    StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Alte und neue Seiten eines Auftrags.
struct Loaded {
    old: Vec<OldPage>,
    targets: Targets,
    notes: Notes,
}

fn filter(regex: &Option<String>) -> Result<impl Fn(&str) -> bool, StoreError> {
    let regex = regex
        .as_deref()
        .map(fancy_regex::Regex::new)
        .transpose()
        .map_err(|e| invalid(e.to_string()))?;
    Ok(move |address: &str| {
        regex
            .as_ref()
            .is_none_or(|r| r.is_match(address).unwrap_or(false))
    })
}

/// Gehört die URL zum gewählten Segment? Ein unbekanntes Segment ist ein Fehler, kein leeres Ergebnis.
fn in_segment(file: &CrawlFile, name: &Option<String>) -> Result<impl Fn(i64) -> bool, StoreError> {
    let members = match name {
        None => None,
        Some(name) => {
            let names = job::segment_names(file, &file.config()?)?;
            let members = store::segment_members(file.conn(), &names, name)?;
            Some(members.ok_or_else(|| invalid(format!("unknown segment {name:?}")))?)
        }
    };
    Ok(move |id: i64| members.as_ref().is_none_or(|m| m.contains(&id)))
}

/// Zielseiten nach dem Ziel-Filter (AI-080): indexierbares HTML mit 200.
pub fn targets_of(file: &CrawlFile, settings: &RedirectSettings) -> Result<Targets, StoreError> {
    let (by_segment, by_regex) = (
        in_segment(file, &settings.target_segment)?,
        filter(&settings.target_regex)?,
    );
    let pages = store::html_pages_200(file.conn())?
        .into_iter()
        .filter(|p| p.indexable && by_segment(p.url_id) && by_regex(&p.address))
        .map(|p| NewPage {
            url_id: p.url_id,
            address: p.address,
            title: p.title,
            h1: p.h1,
            text: None,
        })
        .collect();
    Ok(Targets::new(pages, store::live_addresses(file.conn())?))
}

fn load_old(
    settings: &RedirectSettings,
    copies: &Copies,
) -> Result<(Vec<OldPage>, Notes), StoreError> {
    let by_regex = filter(&settings.source_regex)?;
    let mut notes = Notes::default();
    let mut pages = match &settings.source {
        SourceSpec::List { path } => {
            let bytes = std::fs::read(path).map_err(|e| file_error(path, e))?;
            let list = source::parse_list(&source::decode(&bytes));
            notes.duplicates = list.duplicates;
            notes.invalid_lines = list.invalid_lines;
            notes.url_features_only = !list.has_content;
            list.pages
        }
        SourceSpec::Crawl { path } => {
            let file = copies.open(path)?;
            let by_segment = in_segment(&file, &settings.source_segment)?;
            store::html_pages_200(file.conn())?
                .into_iter()
                .map(|p| OldPage {
                    excluded: !by_segment(p.url_id),
                    address: p.address,
                    status_code: Some(200),
                    title: p.title,
                    h1: p.h1,
                    text: None,
                    url_id: Some(p.url_id),
                })
                .collect()
        }
    };
    for p in &mut pages {
        p.excluded |= !by_regex(&p.address);
    }
    Ok((pages, notes))
}

fn target_path(job_path: &Path, settings: &RedirectSettings) -> PathBuf {
    settings
        .target
        .clone()
        .unwrap_or_else(|| job_path.to_path_buf())
}

fn load(job: &RedirectJob) -> Result<Loaded, StoreError> {
    let (old, notes) = load_old(&job.settings, &job.copies)?;
    let file = job
        .copies
        .open(&target_path(&job.crawl_path, &job.settings))?;
    let targets = targets_of(&file, &job.settings)?;
    Ok(Loaded {
        old,
        targets,
        notes,
    })
}

/// Vektoren des Satzes `source` in einer Datei; leer, wenn sie zu einer anderen Adresse des Endpunkts gehören.
fn stored_vectors(
    copies: &Copies,
    path: &Path,
    source: &EmbeddingSource,
    context: &InputContext,
) -> Result<Vectors, StoreError> {
    let file = copies.open(path)?;
    let mut out = Vectors::new();
    if !context.matches(file.conn(), source)? {
        return Ok(out);
    }
    vectors::for_each(file.conn(), source, |row| {
        let mut vector = Vec::new();
        if row.prompt_version == source.prompt_version
            && vectors::decode_into(row.vector, source.dimensions, &mut vector)
        {
            out.insert(row.url_id, vector);
        }
        true
    })?;
    Ok(out)
}

/// Text einer alten Adresse für ihren Vektor (AI-081): Seitentext, sonst Title und H1, sonst die Wörter des Pfads.
fn embedding_text(old: &OldPage) -> (String, FieldSet) {
    if let Some(text) = old.text.as_deref().filter(|t| !t.trim().is_empty()) {
        return (text.to_string(), FieldSet::new([InputField::PageText]));
    }
    let mut fields = FieldSet::new([]);
    let mut parts = Vec::new();
    for (field, value) in [(InputField::Title, &old.title), (InputField::H1, &old.h1)] {
        if let Some(v) = value.as_deref().filter(|v| !v.trim().is_empty()) {
            fields.insert(field);
            parts.push(v.to_string());
        }
    }
    if parts.is_empty() {
        fields.insert(InputField::Url);
        parts.extend(normalize::parse(&old.address).map(|u| normalize::path_words(&u)));
    }
    (parts.join("\n"), fields)
}

/// Felder, die ein Lauf höchstens sendet, je Aufgabe `embedding` und `redirect-confirm` (Einwilligung, AI-018).
pub fn embedding_fields() -> FieldSet {
    FieldSet::new([
        InputField::Url,
        InputField::Title,
        InputField::H1,
        InputField::PageText,
    ])
}

/// Vorbereitete Zuordnung vor jeder Anfrage.
struct Prepared {
    old: Vec<OldPage>,
    targets: Targets,
    notes: Notes,
    mappings: Vec<Mapping>,
    /// Offene Zeilen, die noch einen Vektor brauchen, mit ihrem Text.
    missing: Vec<(usize, String)>,
    fields: FieldSet,
    /// Satz der Seitenvektoren, falls die Suche nach Ähnlichkeit läuft.
    source: Option<EmbeddingSource>,
    target_vectors: Vectors,
    /// Seitentexte der Ziele, gekürzt.
    excerpts: HashMap<String, String>,
}

impl Prepared {
    fn new(env: &RunEnv, job: &RedirectJob) -> Result<Self, StoreError> {
        let Loaded {
            mut old,
            targets,
            mut notes,
        } = load(job)?;
        let mut mappings: Vec<Mapping> = old
            .iter()
            .map(|p| Mapping::new(p, deterministic(p, &targets, &job.settings)))
            .collect();
        let open = |m: &Mapping| m.state == State::Open;
        let source = embedding_source(job)?;
        let mut out_vectors = Vectors::new();
        let mut missing = Vec::new();
        let mut fields = FieldSet::new([]);
        let mut excerpts = HashMap::new();
        notes.no_embeddings = source.is_none();
        if mappings.iter().any(open) && !job.without_ai {
            let load = |path: &Path| {
                let path = job.copies.readable(path)?;
                (job.loader)(&path).map_err(invalid)
            };
            if let SourceSpec::Crawl { path } = &job.settings.source {
                let mut texts: HashMap<i64, String> = load(path)?
                    .into_iter()
                    .filter_map(|p| Some((p.url_id, p.page_text?)))
                    .collect();
                for p in &mut old {
                    p.text = p.url_id.and_then(|id| texts.remove(&id));
                }
            }
            let target_file = target_path(&job.crawl_path, &job.settings);
            let redactor = env.redactor();
            for p in load(&target_file)? {
                if targets.page(&p.url).is_none() {
                    continue;
                }
                if let Some(text) = &p.page_text {
                    let excerpt = excerpt(&redactor, text, job.settings.excerpt_chars);
                    excerpts.insert(p.url, excerpt);
                }
            }
            if let Some(source) = &source {
                let adapters = env.adapters();
                let context = InputContext::of(&adapters, &source.provider, &source.model);
                out_vectors = stored_vectors(&job.copies, &target_file, source, &context)?;
                notes.no_embeddings = out_vectors.is_empty();
                let known = match &job.settings.source {
                    SourceSpec::Crawl { path } => {
                        stored_vectors(&job.copies, path, source, &context)?
                    }
                    SourceSpec::List { .. } => Vectors::new(),
                };
                for (i, m) in mappings.iter_mut().enumerate() {
                    if !open(m) || out_vectors.is_empty() {
                        continue;
                    }
                    match old[i].url_id.and_then(|id| known.get(&id)) {
                        Some(v) => {
                            add_similar(&mut m.candidates, v, &targets, &out_vectors, &job.settings)
                        }
                        None => {
                            let (text, used) = embedding_text(&old[i]);
                            used.iter().for_each(|f| {
                                fields.insert(f);
                            });
                            missing.push((i, text));
                        }
                    }
                }
            }
        }
        Ok(Self {
            old,
            targets,
            notes,
            mappings,
            missing,
            fields,
            source,
            target_vectors: out_vectors,
            excerpts,
        })
    }

    fn texts(&self) -> Vec<String> {
        self.missing.iter().map(|(_, t)| t.clone()).collect()
    }

    /// Elemente der KI-Bestätigung: je offener Zeile mit Kandidaten genau eines (AI-082).
    fn items(&self, redactor: &Redactor, excerpt_chars: u32) -> Vec<RunItem> {
        self.mappings
            .iter()
            .enumerate()
            .filter(|(_, m)| m.state == State::Open && !m.candidates.is_empty())
            .map(|(i, m)| {
                let old = &self.old[i];
                let candidates = m
                    .candidates
                    .iter()
                    .map(|c| self.candidate(redactor, c))
                    .collect();
                let values: ParamValues =
                    [("candidates".to_string(), ParamValue::Candidates(candidates))].into();
                RunItem {
                    url_id: item_id(i),
                    is_image: false,
                    content_class: "html".into(),
                    status_code: Some(200),
                    indexable: true,
                    segments: Vec::new(),
                    data: SubjectData {
                        url: old.address.clone(),
                        title: old.title.clone(),
                        h1: old.h1.iter().cloned().collect(),
                        page_text: old
                            .text
                            .as_deref()
                            .map(|t| truncate_chars(t, excerpt_chars as usize).to_string()),
                        ..SubjectData::default()
                    },
                    params: [(QUESTION_ID.to_string(), values)].into(),
                }
            })
            .collect()
    }

    fn candidate(&self, redactor: &Redactor, c: &Candidate) -> format::Candidate {
        let page = self.targets.page(&c.address);
        let text = |field: InputField, value: Option<&String>| {
            value.map_or_else(String::new, |v| redacted(redactor, field, v))
        };
        format::Candidate {
            address: c.address.clone(),
            title: text(InputField::Title, page.and_then(|p| p.title.as_ref())),
            h1: text(InputField::H1, page.and_then(|p| p.h1.as_ref())),
            excerpt: self.excerpts.get(&c.address).cloned().unwrap_or_default(),
        }
    }

    /// Für den Voranschlag: Wer noch keinen Vektor hat, bekommt vorsichtig k Kandidaten mit den längsten Texten.
    fn assume_candidates(&mut self, settings: &RedirectSettings) {
        let length = |a: &str| self.excerpts.get(a).map_or(0, String::len);
        let mut pages: Vec<&NewPage> = self.targets.pages().iter().collect();
        pages.sort_by_key(|p| std::cmp::Reverse(length(&p.address)));
        for (i, _) in &self.missing {
            let list = &mut self.mappings[*i].candidates;
            for page in &pages {
                if list.len() >= settings.max_candidates {
                    break;
                }
                if !list.iter().any(|c| c.address == page.address) {
                    list.push(Candidate {
                        address: page.address.clone(),
                        method: super::Method::Embedding,
                        similarity: None,
                    });
                }
            }
        }
    }

    /// Offene Zeilen, für die es nichts zu fragen gibt, sind entschieden; die übrigen warten auf die Antwort.
    fn close_empty(&mut self) {
        let hint = if self.notes.no_embeddings {
            Hint::NoEmbeddings
        } else {
            Hint::NoCandidate
        };
        for m in &mut self.mappings {
            if m.state != State::Open {
                continue;
            }
            if !m.candidates.is_empty() {
                m.hint = Some(Hint::Unconfirmed(AiStatus::Pending.to_string()));
            } else if m.hint.is_none() {
                m.state = State::Decided;
                m.hint = Some(hint.clone());
            }
        }
    }
}

/// Kennung eines Elements: negativ, weil die alte Adresse keine Zeile in `urls` hat.
fn item_id(index: usize) -> i64 {
    -1 - i64::try_from(index).unwrap_or(i64::MAX - 1)
}

fn redacted(redactor: &Redactor, field: InputField, text: &str) -> String {
    let values = FieldValues::new().with_text(field, text);
    PreparedInput::new(&values, &FieldSet::new([field]), redactor)
        .values
        .text(field)
        .unwrap_or_default()
        .to_string()
}

/// Erst schwärzen, dann kürzen: Eine an der Schnittstelle zerteilte Angabe würde sonst nicht erkannt.
fn excerpt(redactor: &Redactor, text: &str, chars: u32) -> String {
    truncate_chars(
        &redacted(redactor, InputField::PageText, text),
        chars as usize,
    )
    .to_string()
}

fn questions() -> [ActiveQuestion; 1] {
    [ActiveQuestion {
        def: question().clone(),
        routing: RoutingSetting::Automatic,
    }]
}

/// Datenfluss der Vektoren alter Adressen (AI-018). Sie entstehen mit Anbieter und Modell der vorhandenen Seitenvektoren, auch
/// wenn die Modellwahl der Aufgabe andere nennt (eigener Prompt, INTEG-180). `None`, wenn der Lauf keine Vektoren holt.
pub fn embedding_flow(
    job: &RedirectJob,
    app: &AiAppSettings,
) -> Result<Option<TaskDataFlow>, StoreError> {
    let fields = TaskFields {
        task: TaskType::Embedding,
        fields: embedding_fields(),
        max_chars: u32::try_from(PAGE_EMBEDDING_MAX_CHARS).ok(),
    };
    Ok(embedding_source(job)?.map(|s| {
        let model = ModelRef::new(&s.provider, &s.model, Endpoint::Embeddings);
        flow_of(&fields, model, app)
    }))
}

/// Satz der Seitenvektoren in der Ziel-Datei, falls der Lauf nach Ähnlichkeit sucht.
fn embedding_source(job: &RedirectJob) -> Result<Option<EmbeddingSource>, StoreError> {
    match &job.vectors {
        Some(choose) if job.settings.methods.embedding && !job.without_ai => {
            let path = target_path(&job.crawl_path, &job.settings);
            choose(job.copies.open(&path)?.conn(), &job.config)
        }
        _ => Ok(None),
    }
}

/// Modelle, die der Lauf braucht (AI-011). Bleibt nach den Verfahren ohne KI keine Adresse offen, braucht er keines.
pub fn model_needs(env: &RunEnv, job: &RedirectJob) -> Result<Vec<ModelNeed>, JobError> {
    if job.without_ai {
        return Ok(Vec::new());
    }
    let Loaded { old, targets, .. } = load(job)?;
    let open = |p: &OldPage| {
        Mapping::new(p, deterministic(p, &targets, &job.settings)).state == State::Open
    };
    if !old.iter().any(open) {
        return Ok(Vec::new());
    }
    let mut needs: Vec<ModelNeed> = embedding_source(job)?.iter().map(source_need).collect();
    needs.push(task_need(env, TaskType::RedirectConfirm));
    Ok(needs)
}

/// Voranschlag (AI-012): Zeilen je Aufgabe; sendet und schreibt nichts.
pub fn estimate(env: &RunEnv, job: &RedirectJob) -> Result<Vec<RequestTaskEstimate>, JobError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadOnly)?;
    let occupancy = file.occupancy(&*env.clock)?;
    if occupancy.foreign_led(std::process::id()) {
        return Err(JobError::Occupied {
            kind: occupancy.owner_kind.unwrap_or_default(),
            pid: occupancy.owner_pid.unwrap_or_default(),
        });
    }
    if file.effective_state(&*env.clock)? == os_model::CrawlState::Incomplete {
        return Err(JobError::Interrupted);
    }
    let mut prepared = Prepared::new(env, job)?;
    Ok(estimate_prepared(env, job, &file, &mut prepared)?)
}

fn estimate_prepared(
    env: &RunEnv,
    job: &RedirectJob,
    file: &CrawlFile,
    prepared: &mut Prepared,
) -> Result<Vec<RequestTaskEstimate>, StoreError> {
    let conn = file.conn();
    let tools = Tools::new(env);
    let mut rows = Vec::new();
    if let Some(source) = prepared
        .source
        .clone()
        .filter(|_| !prepared.missing.is_empty())
    {
        let extra = ExtraTexts {
            env,
            adapters: &tools.adapters,
            conn,
            config: &job.config,
            source: &source,
            fields: prepared.fields.clone(),
        };
        let (found, row) = extra.estimate(file, &prepared.texts())?;
        rows.extend(row);
        let missing = std::mem::take(&mut prepared.missing);
        for ((i, text), vector) in missing.into_iter().zip(found) {
            match vector {
                Some(v) => add_similar(
                    &mut prepared.mappings[i].candidates,
                    &v,
                    &prepared.targets,
                    &prepared.target_vectors,
                    &job.settings,
                ),
                None => prepared.missing.push((i, text)),
            }
        }
        prepared.assume_candidates(&job.settings);
    }
    let items = prepared.items(&tools.redactor, job.settings.excerpt_chars);
    if items.is_empty() {
        return Ok(rows);
    }
    let ledger = os_store::ai::budget::open_ledger(conn, job.config.ai.budget.clone(), &[])?;
    let now = || env.clock.now();
    let questions = questions();
    let run = DecisionRun {
        conn,
        run_id: 0,
        questions: &questions,
        items: &items,
        routing: env.routing(),
        adapters: tools.adapters.view(),
        limiter: &tools.limiter,
        ledger: &ledger,
        consent: &env.consent,
        switch: env.switch,
        redactor: &tools.redactor,
        prices: &*env.prices,
        control: RunControl::new(),
        options: RunOptions {
            cache: job::cache_options(selection(job)),
            confirmation: Confirmation::AskAbove(MicroUsd(u64::MAX)),
            ..RunOptions::default()
        },
        now: &now,
        owner: None,
        before_commit: None,
    };
    rows.extend(run.estimate()?.tasks);
    Ok(rows)
}

/// Die Antworttabelle ist je Lauf leer, deshalb wählen beide Auswahlen alle Elemente; sie unterscheiden sich im Cache.
fn selection(job: &RedirectJob) -> Selection {
    if job.retry_refusals {
        Selection::Refusals
    } else {
        Selection::Open
    }
}

/// Führt das Mapping aus. Braucht eine tokio-Laufzeit; App: [`run_blocking`].
pub async fn run(env: &RunEnv, job: &RedirectJob) -> Result<RedirectOutcome, JobError> {
    let mut prepared = Prepared::new(env, job)?;
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let mut owner = Some(owner);
    let result = run_owned(env, job, &mut prepared, &mut owner).await;
    if let Some(owner) = owner {
        let finished = owner.finish();
        if result.is_ok() {
            finished?;
        }
    }
    Ok(result?)
}

async fn run_owned(
    env: &RunEnv,
    job: &RedirectJob,
    prepared: &mut Prepared,
    owner: &mut Option<RunOwner>,
) -> Result<RedirectOutcome, StoreError> {
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let needs_ai = prepared.mappings.iter().any(|m| m.state == State::Open) && !job.without_ai;
    let nothing_to_ask =
        prepared.missing.is_empty() && prepared.items(&env.redactor(), 1).is_empty();
    if !needs_ai || nothing_to_ask {
        prepared.close_empty();
        let counts = save(env, job, prepared, &BTreeMap::new(), conn)?;
        return Ok(RedirectOutcome {
            run_id: None,
            end: RunEnd::Completed,
            requests: 0,
            counts,
            commit_errors: Vec::new(),
        });
    }
    if !job.confirmed && over_threshold(env, job, &file)? {
        return Ok(RedirectOutcome {
            run_id: None,
            end: RunEnd::NeedsConfirmation,
            requests: 0,
            counts: store::status_counts(conn)?,
            commit_errors: Vec::new(),
        });
    }
    let control = RunControl::new();
    let _registered = crate::run::controls().register(&job.crawl_path, control.clone());
    let lock = crate::run::queue::file_lock(&job.crawl_path);
    let _turn = lock.lock().await;
    let ledger = job::shared_ledger(&job.crawl_path, conn, &job.config.ai.budget)?;
    let run_id = job::begin_run(conn, env, &job.config, &*ledger)?;
    let confirmation = if job.confirmed {
        JobConfirmation::Confirmed
    } else {
        JobConfirmation::Unconfirmed
    };
    let confirmation = job::confirmation_for(conn, env, run_id, confirmation)?;
    let tools = Tools::new(env);
    let _limiter = crate::run::controls().register_limiter(&job.crawl_path, tools.limiter.clone());
    let mut requests = 0;
    if let Some(source) = prepared
        .source
        .clone()
        .filter(|_| !prepared.missing.is_empty())
    {
        let extra = ExtraTexts {
            env,
            adapters: &tools.adapters,
            conn,
            config: &job.config,
            source: &source,
            fields: prepared.fields.clone(),
        };
        let ledger: &dyn BudgetLedger = &*ledger;
        let (found, sent) = extra
            .embed(ledger, run_id, &control, &tools.limiter, &prepared.texts())
            .await?;
        requests += sent;
        for ((i, _), vector) in std::mem::take(&mut prepared.missing).into_iter().zip(found) {
            let m = &mut prepared.mappings[i];
            match vector {
                Ok(v) => add_similar(
                    &mut m.candidates,
                    &v,
                    &prepared.targets,
                    &prepared.target_vectors,
                    &job.settings,
                ),
                // Ohne Vektor bleibt die Zeile offen; der Status sagt, warum.
                Err(AiStatus::SkippedEmptyInput) => {}
                Err(status) => m.hint = Some(Hint::Unconfirmed(status.to_string())),
            }
        }
    }
    let items = prepared.items(&tools.redactor, job.settings.excerpt_chars);
    let mut end = match control.state() {
        crate::decisions::exec::ControlState::Running => RunEnd::Completed,
        crate::decisions::exec::ControlState::Paused => RunEnd::Paused,
        crate::decisions::exec::ControlState::Stopped => RunEnd::Stopped,
        crate::decisions::exec::ControlState::Aborted => RunEnd::Aborted,
    };
    let mut commit_errors = Vec::new();
    let mut request_ids = BTreeMap::new();
    prepared.close_empty();
    if !items.is_empty() && end == RunEnd::Completed {
        store::divert_answers(conn)?;
        let questions = questions();
        let report = job::run_chunk_with_cache(
            env,
            &tools,
            conn,
            &*ledger,
            run_id,
            &questions,
            &items,
            Selection::Open,
            job::cache_options(selection(job)),
            confirmation,
            control,
            owner.take().map(job::owner_of),
            false,
            None,
        )
        .await?;
        end = report.end;
        requests += report.requests_logged;
        commit_errors = report.commit_errors;
        let version = question().version.to_string();
        for answer in answers::list_for_question(conn, QUESTION_ID, Some(&version))? {
            let index = usize::try_from(-1 - answer.url_id).unwrap_or(usize::MAX);
            let Some(m) = prepared.mappings.get_mut(index) else {
                continue;
            };
            apply(m, &answer);
            if let Some(id) = answer.request_id {
                request_ids.insert(index, id);
            }
        }
    }
    let counts = save(env, job, prepared, &request_ids, conn)?;
    if matches!(
        end,
        RunEnd::Completed | RunEnd::Stopped | RunEnd::SaveFailed
    ) {
        answers::finish_run(conn, run_id, &env.clock.now().to_db())?;
    }
    Ok(RedirectOutcome {
        run_id: Some(run_id),
        end,
        requests,
        counts,
        commit_errors,
    })
}

/// Die Schwelle gilt für die Summe aus Embeddings und Bestätigung, nicht je Teil.
fn over_threshold(env: &RunEnv, job: &RedirectJob, file: &CrawlFile) -> Result<bool, StoreError> {
    let rows = estimate_prepared(env, job, file, &mut Prepared::new(env, job)?)?;
    let tasks: Vec<_> = rows.into_iter().map(|r| r.estimate).collect();
    let expected = EstimateTotals::of_tasks(&tasks).expected;
    let unpriced = tasks
        .iter()
        .any(|t| t.executable.is_yes() && t.expected.is_none());
    let ledger = os_store::ai::budget::open_ledger(file.conn(), job.config.ai.budget.clone(), &[])?;
    let remaining = ledger.snapshot().ok().and_then(|s| s.remaining);
    Ok(unpriced || expected.0 > 0 && confirmation_required(expected, env.threshold, remaining))
}

fn apply(m: &mut Mapping, answer: &answers::AnswerRow) {
    let result: Option<serde_json::Value> = answer
        .answer_json
        .as_deref()
        .and_then(|j| serde_json::from_str(j).ok());
    let choice = result
        .as_ref()
        .filter(|_| answer.status.starts_with("Success"))
        .and_then(|r| Some((r, r["choice"].as_str()?)));
    if let Some((result, choice)) = choice {
        // Konfidenz ist die Wahrscheinlichkeit der gewählten Antwort (AI-082).
        let probability = result["probabilities"]
            .as_array()
            .and_then(|p| p.iter().find(|p| p["value"] == choice))
            .and_then(|p| p["probability"].as_f64())
            .or(answer.raw_confidence)
            .or(result["confidence"].as_f64())
            .unwrap_or_default();
        m.confirm(choice, probability, answer.source.clone());
    } else if answer.status == AiStatus::Refusal.to_string() {
        m.refuse();
    } else {
        m.hint = Some(Hint::Unconfirmed(answer.status.clone()));
    }
}

fn row_of(
    address: &str,
    m: &Mapping,
    row: &Row,
    request_id: Option<i64>,
) -> Result<RedirectRow, StoreError> {
    Ok(RedirectRow {
        source_address: address.to_string(),
        target_address: row.new_address.clone(),
        confidence: row.confidence,
        details_json: serde_json::to_string(m).map_err(|e| invalid(e.to_string()))?,
        review_status: if m.manual.is_some() {
            store::REVIEW_MANUAL
        } else {
            store::REVIEW_NONE
        }
        .into(),
        status: row.mapping_status.as_str().into(),
        request_id,
    })
}

fn mapping_of(row: &RedirectRow) -> Result<Mapping, StoreError> {
    serde_json::from_str(&row.details_json)
        .map_err(|e| invalid(format!("ai_redirect_map.candidates_json: {e}")))
}

fn put_json(conn: &Connection, key: &str, value: &impl Serialize) -> Result<(), StoreError> {
    let json = serde_json::to_string(value).map_err(|e| invalid(e.to_string()))?;
    os_store::meta::set_meta(conn, key, &json)
}

/// Speichert die Zuordnung; manuelle Ziele bleiben (AI-083).
fn save(
    env: &RunEnv,
    job: &RedirectJob,
    prepared: &mut Prepared,
    request_ids: &BTreeMap<usize, i64>,
    conn: &Connection,
) -> Result<BTreeMap<String, u64>, StoreError> {
    let tx = os_store::owner::immediate(conn)?;
    let mut manual: HashMap<String, String> = HashMap::new();
    for row in store::all(&tx)? {
        if let Some(target) = mapping_of(&row).ok().and_then(|m| m.manual) {
            manual.insert(row.source_address, target);
        }
    }
    let s = &job.settings;
    let mut rows = Vec::with_capacity(prepared.old.len());
    for (i, (old, m)) in prepared.old.iter().zip(&mut prepared.mappings).enumerate() {
        m.manual = manual.remove(&old.address);
        let row = resolve(
            &old.address,
            m,
            &prepared.targets,
            &s.host_rewrites,
            &s.thresholds,
        );
        rows.push(row_of(&old.address, m, &row, request_ids.get(&i).copied())?);
    }
    store::replace_all(&tx, &rows)?;
    put_json(&tx, SETTINGS_KEY, s)?;
    prepared.notes.computed_at = Some(env.clock.now().to_db());
    put_json(&tx, NOTES_KEY, &prepared.notes)?;
    let counts = store::status_counts(&tx)?;
    tx.commit()?;
    Ok(counts)
}

/// Wie [`run`] auf einem eigenen Thread mit eigener Laufzeit; Aufruf aus `spawn_blocking`.
pub fn run_blocking(env: RunEnv, job: RedirectJob) -> Result<RedirectOutcome, JobError> {
    std::thread::Builder::new()
        .name("os-ai-redirects".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| JobError::Store(e.to_string()))?;
            rt.block_on(run(&env, &job))
        })
        .map_err(|e| JobError::Store(e.to_string()))?
        .join()
        .map_err(|_| JobError::Store("Redirect-Mapping abgestürzt".into()))?
}

/// Konfiguration einer Crawl-Datei.
pub fn config_of(path: &Path) -> Result<CrawlConfig, StoreError> {
    CrawlFile::open(path, OpenMode::ReadOnly)?.config()
}

/// Lassen sich Quelle und Ziel lesen? Ältere Crawl-Dateien werden dabei als Kopie migriert.
pub fn check_files(settings: &RedirectSettings, copies: &Copies) -> Result<(), StoreError> {
    let crawl = |path: &Path| {
        let file = copies.open(path)?;
        file.config()
            .and_then(|_| store::html_pages_200(file.conn()))
            .map(drop)
            .map_err(|e| store::read_error(path, e))
    };
    match &settings.source {
        SourceSpec::Crawl { path } => crawl(path)?,
        SourceSpec::List { path } => {
            std::fs::File::open(path).map_err(|e| file_error(path, e))?;
        }
    }
    settings.target.as_deref().map_or(Ok(()), crawl)
}

/// Gespeicherte Zuordnung.
pub struct View {
    pub settings: RedirectSettings,
    pub notes: Notes,
    pub rows: Vec<Row>,
    pub targets: Targets,
}

/// Gespeicherte Einstellungen; `None` vor dem ersten Mapping.
pub fn stored_settings(file: &CrawlFile) -> Result<Option<RedirectSettings>, StoreError> {
    Ok(file
        .get_meta(SETTINGS_KEY)?
        .and_then(|j| serde_json::from_str(&j).ok()))
}

fn targets_for(
    file: &CrawlFile,
    settings: &RedirectSettings,
    copies: &Copies,
) -> Result<Targets, StoreError> {
    match &settings.target {
        None => targets_of(file, settings),
        Some(path) => targets_of(&copies.open(path)?, settings),
    }
}

/// Liest die Zuordnung der Datei. `None` vor dem ersten Mapping.
pub fn view(file: &CrawlFile, copies: &Copies) -> Result<Option<View>, StoreError> {
    let Some(settings) = stored_settings(file)? else {
        return Ok(None);
    };
    let targets = targets_for(file, &settings, copies)?;
    let rows = store::all(file.conn())?
        .iter()
        .map(|row| {
            Ok(resolve(
                &row.source_address,
                &mapping_of(row)?,
                &targets,
                &settings.host_rewrites,
                &settings.thresholds,
            ))
        })
        .collect::<Result<_, StoreError>>()?;
    let notes = file
        .get_meta(NOTES_KEY)?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    Ok(Some(View {
        settings,
        notes,
        rows,
        targets,
    }))
}

/// Änderung ohne neue Berechnung (AI-083); nie eine Anfrage.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Thresholds(Thresholds),
    /// Manuelles Ziel einer Zeile; `None` nimmt die manuelle Zuordnung zurück.
    Manual {
        source: String,
        target: Option<String>,
    },
}

/// Wendet eine Änderung an. `false` ohne Mapping bzw. ohne diese Zeile.
pub fn change(path: &Path, change: &Change, copies: &Copies) -> Result<bool, StoreError> {
    let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let Some(mut settings) = stored_settings(&file)? else {
        return Ok(false);
    };
    let targets = targets_for(&file, &settings, copies)?;
    if let Change::Thresholds(t) = change {
        settings.thresholds = t.clone();
    }
    let tx = os_store::owner::immediate(conn)?;
    let mut found = matches!(change, Change::Thresholds(_));
    let mut rows = store::all(&tx)?;
    for row in &mut rows {
        let mut m = mapping_of(row)?;
        if let Change::Manual { source, target } = change {
            if *source == row.source_address {
                m.manual = target.as_deref().map(|t| match targets.page(t) {
                    Some(page) => page.address.clone(),
                    None => normalize::key(t),
                });
                found = true;
            }
        }
        let shown = resolve(
            &row.source_address,
            &m,
            &targets,
            &settings.host_rewrites,
            &settings.thresholds,
        );
        *row = row_of(&row.source_address, &m, &shown, row.request_id)?;
    }
    if found {
        store::replace_all(&tx, &rows)?;
        put_json(&tx, SETTINGS_KEY, &settings)?;
        tx.commit()?;
    }
    Ok(found)
}
