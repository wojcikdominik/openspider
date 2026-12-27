//! Lauf der Vorschläge eines Elements. [`choose`] und [`run_element`] nutzen App, CLI und MCP; [`run_blocking`] ist der
//! ganze Lauf auf einer Crawl-Datei für CLI und MCP (die App schreibt über ihre Warteschlange und führt mehrere Elemente
//! in einem Lauf aus).
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use os_model::ai::AiStatus;
use os_model::budget::BudgetLedger;
use os_model::CrawlConfig;
use os_store::ai::cache::Connection;
use os_store::ai::suggestions::{self as store, ElementRecord};
use os_store::{CrawlFile, OpenMode, StoreError};

use super::alt::{AltImage, AltRun};
use super::estimate::{estimate_images, taken_over_ids, SuggestEstimate};
use super::scope::{options_from, Images};
use super::validate::PixelMeter;
use super::{
    finish_without_request, Element, ElementJob, ElementLimits, Engine, FileStore, NoStyleRules,
    PageInput, RunControl, RunError, RunSummary, SiteIndex, SuggestStore,
};
use crate::catalog::{Endpoint, ProviderLimitsFile, TaskPlan};
use crate::cost::{
    confirmation_required, Calibration, NoCache, PriceBasis, Rates, RequestTaskEstimate,
};
use crate::decisions::exec::{ControlState, RunEnd};
use crate::limits::Limiter;
use crate::policy::Redactor;
use crate::provider::AiProvider;
use crate::run::images::SharedImages;
use crate::run::job::{begin_run, confirmation_for, shared_ledger, RunNotice};
use crate::run::{controls, AdapterSet, JobConfirmation, JobError, RunEnv};
use crate::run_owner::RunOwner;

/// Modellwahl eines Elements (AI-011).
fn plan_of(env: &RunEnv, element: Element) -> Result<TaskPlan, AiStatus> {
    let settings = env.task_settings.get(&element.task()).cloned();
    crate::decisions::routing::plan_with_policy(
        element.task(),
        &settings.unwrap_or_default(),
        &env.defaults,
        &env.provider_states,
        env.policy,
    )
}

fn rates_of(env: &RunEnv, plan: &TaskPlan) -> Option<Rates> {
    let model = &plan.model;
    env.prices
        .rates(&model.provider, &model.id, &model.endpoint)
}

/// Schema-Zuschlag der Eingabeschätzung (AI-012).
fn schema_overhead(plan: &TaskPlan) -> u64 {
    let model = &plan.model_ref;
    ProviderLimitsFile::bundled().map_or(0, |l| {
        l.schema_overhead(&model.provider, model.endpoint, &model.model)
    })
}

/// Adapter der gewählten Modellzuordnung.
fn adapter<'a>(set: &'a AdapterSet, plan: &TaskPlan) -> Option<&'a dyn AiProvider> {
    fn view<T: AiProvider>(adapter: &Option<T>) -> Option<&dyn AiProvider> {
        adapter.as_ref().map(|a| a as &dyn AiProvider)
    }
    match (plan.model_ref.provider.as_str(), plan.model_ref.endpoint) {
        ("openai", Endpoint::Responses) => view(&set.responses),
        ("anthropic", _) => view(&set.anthropic),
        ("openrouter", _) => view(&set.openrouter),
        ("gemini", _) => view(&set.gemini),
        ("ollama", _) => view(&set.ollama),
        (provider, _) => set.view().custom(provider).map(|a| a as &dyn AiProvider),
    }
}

/// Ausführbare Zuordnung eines Elements: Modell, Preis und Adapter.
pub struct Chosen<'a> {
    pub plan: TaskPlan,
    pub rates: Rates,
    provider: &'a dyn AiProvider,
    base_url: String,
}

/// Zuordnung eines Elements; `Err` ist der Status, mit dem die Einträge ohne Request enden ([`without_request`]).
pub fn choose<'a>(
    env: &RunEnv,
    adapters: &'a AdapterSet,
    element: Element,
) -> Result<Chosen<'a>, AiStatus> {
    let plan = plan_of(env, element)?;
    let name = plan.model.provider.as_str();
    let rates = rates_of(env, &plan).ok_or(match crate::custom::is_custom(name) {
        true => AiStatus::SkippedPriceUnknown,
        false => AiStatus::SkippedNoCapableModel,
    })?;
    let provider = adapter(adapters, &plan).ok_or(AiStatus::MissingApiKey)?;
    let base_url = adapters
        .view()
        .custom(name)
        .map(|a| a.cache_endpoint())
        .or_else(|| env.providers.base_urls.get(name).cloned())
        .unwrap_or_else(|| crate::run::dataflow::default_base_url(name).to_string());
    Ok(Chosen {
        rates,
        provider,
        base_url,
        plan,
    })
}

/// Was die Elemente eines Laufs gemeinsam haben.
pub struct Parts<'a> {
    pub env: &'a RunEnv,
    pub config: &'a CrawlConfig,
    pub store: &'a dyn SuggestStore,
    pub ledger: &'a dyn BudgetLedger,
    pub limiter: &'a Limiter,
    pub redactor: &'a Redactor,
    pub stop: &'a RunControl,
    pub run_id: i64,
    pub index: &'a SiteIndex,
    pub images: &'a Images,
    /// Pixelbreite nach UI-038.
    pub meter: &'a dyn PixelMeter,
}

/// Schließt die Einträge ohne Request mit `status` ab; übernommene bleiben unverändert.
pub async fn without_request(
    parts: &Parts<'_>,
    element: Element,
    pages: &[PageInput],
    status: &AiStatus,
) -> Result<RunSummary, String> {
    let open = open_pages(&parts.store.load_all(element).await?, pages);
    finish_without_request(parts.store, element, &open, status, parts.run_id).await?;
    let ids: Vec<i64> = open.iter().map(|p| p.url_id).collect();
    if element == Element::Alt {
        super::run::store_subjects(parts.store, parts.images, &ids).await?;
    }
    Ok(RunSummary {
        entries: open.len(),
        statuses: BTreeMap::from([(status.to_string(), open.len())]),
        url_ids: ids,
        ..RunSummary::default()
    })
}

/// Führt ein Element aus; `shared` ist der Bildspeicher und nur bei Alt-Texten nötig.
pub async fn run_element(
    parts: &Parts<'_>,
    chosen: &Chosen<'_>,
    element: Element,
    pages: &[PageInput],
    shared: Option<&SharedImages>,
) -> Result<RunSummary, RunError> {
    let (env, plan) = (parts.env, &chosen.plan);
    let name = plan.model.provider.as_str();
    let engine = Engine {
        switch: env.switch,
        consent: &env.consent,
        redactor: parts.redactor,
        provider: chosen.provider,
        limiter: parts.limiter,
        ledger: parts.ledger,
        plan,
        price: PriceBasis::Rates(&chosen.rates),
        store: parts.store,
        meter: parts.meter,
        style: &NoStyleRules,
        clock: &*env.clock,
        control: parts.stop,
        run_id: parts.run_id,
        base_url: chosen.base_url.clone(),
        cache: crate::cache::CacheOptions::default(),
        schema_overhead_tokens: schema_overhead(plan),
        workers: env.workers(name),
    };
    let job = ElementJob {
        element,
        pages,
        index: parts.index,
        limits: ElementLimits::from_config(element, parts.config),
        options: options_from(parts.config),
    };
    let Some(shared) = shared else {
        return engine.run(&job).await;
    };
    let images = AltRun {
        images: parts.images,
        shared,
        include_external: parts.config.ai.images.include_external,
        image_tokens: env
            .prices
            .image_tokens(name, &plan.model.id, &plan.model.endpoint),
        max_base64: ProviderLimitsFile::bundled().map_or(
            crate::catalog::limits::DEFAULT_MAX_IMAGE_BASE64_BYTES,
            |l| l.max_image_base64(name),
        ),
    };
    engine.run_images(&job, &images).await
}

/// Lauf eines Elements auf einer Crawl-Datei.
pub struct SuggestJob {
    pub crawl_path: PathBuf,
    pub config: CrawlConfig,
    pub element: Element,
    pub pages: Vec<PageInput>,
    /// Einträge außerhalb der Stichprobe; noch unbekannte werden `Pending`.
    pub rest: Vec<i64>,
    pub index: SiteIndex,
    pub images: Images,
    pub confirmation: JobConfirmation,
}

/// Ergebnis von [`run_blocking`].
#[derive(Debug)]
pub struct SuggestOutcome {
    pub run_id: i64,
    pub end: RunEnd,
    pub requests: u64,
    pub statuses: BTreeMap<String, u64>,
    pub notices: Vec<RunNotice>,
    /// Einträge, die die Crawl-Datei nicht annahm.
    pub unsaved: usize,
    /// Voranschlag eines Laufs, der auf die Kostenbestätigung wartet ([`RunEnd::NeedsConfirmation`]).
    pub waiting: Option<RequestTaskEstimate>,
    /// Fehler beim Freigeben der Crawl-Datei; das Ergebnis des Laufs gilt trotzdem.
    pub not_released: Option<String>,
}

/// Liefert den Bildspeicher; nur aufgerufen, wenn Alt-Texte wirklich laufen.
pub type ImageSource<'a> = &'a (dyn Fn() -> Result<Arc<SharedImages>, String> + Sync);

/// Einträge ohne die übernommenen (AI-071, Nachtrag K4-33).
fn open_pages(records: &[ElementRecord], pages: &[PageInput]) -> Vec<PageInput> {
    let skip = taken_over_ids(records);
    pages
        .iter()
        .filter(|p| !skip.contains(&p.url_id))
        .cloned()
        .collect()
}

/// Voranschlag (AI-012) der noch nicht übernommenen Einträge; sendet und schreibt nichts. `None` ohne Einträge und ohne
/// geeignetes Modell. Ohne Preis steht die Zeile auf „Preis unbekannt“.
pub fn estimate(
    env: &RunEnv,
    job: &SuggestJob,
    records: &[ElementRecord],
) -> Option<RequestTaskEstimate> {
    let element = job.element;
    let open = open_pages(records, &job.pages);
    if open.is_empty() {
        return None;
    }
    let plan = match plan_of(env, element) {
        Ok(plan) => plan,
        Err(AiStatus::MissingApiKey) => {
            let task = element.task();
            let chosen = env.task_settings.get(&task).and_then(|s| s.model.as_ref());
            let model = chosen.or(env.defaults.get(task).model.as_ref());
            return Some(RequestTaskEstimate::missing_key(
                task.as_str().to_string(),
                model.map_or_else(String::new, |m| m.model.clone()),
                open.len() as u64,
            ));
        }
        Err(_) => return None,
    };
    let rates = rates_of(env, &plan);
    let redactor = env.redactor();
    let input = SuggestEstimate {
        element,
        pages: &open,
        limits: ElementLimits::from_config(element, &job.config),
        options: options_from(&job.config),
        plan: &plan,
        basis: rates.as_ref().map(PriceBasis::Rates),
        api_key_present: true,
        schema_overhead_tokens: schema_overhead(&plan),
        calibration: Calibration::UNCALIBRATED,
        output_calibration: Calibration::UNCALIBRATED,
        redactor: &redactor,
        style: &NoStyleRules,
    };
    if element != Element::Alt {
        return Some(super::estimate::estimate(&input, &NoCache));
    }
    let model = &plan.model;
    let tokens = env
        .prices
        .image_tokens(&model.provider, &model.id, &model.endpoint);
    let images: Vec<&AltImage> = open
        .iter()
        .filter_map(|p| job.images.get(&p.url_id))
        .filter(|i| i.excluded().is_none())
        .collect();
    Some(estimate_images(&input, &images, tokens.as_ref(), &NoCache))
}

/// Vermerkt `status` an neuen und an schon wartenden Einträgen; vorhandene Ergebnisse bleiben stehen.
fn mark_waiting(
    conn: &Connection,
    job: &SuggestJob,
    status: &AiStatus,
    run_id: Option<i64>,
) -> Result<usize, StoreError> {
    let element = job.element.id();
    let records = store::load_all(conn, element)?;
    let open = open_pages(&records, &job.pages);
    let known: BTreeSet<i64> = records.iter().map(|r| r.url_id).collect();
    let ids: BTreeSet<i64> = open.iter().map(|p| p.url_id).collect();
    let new: Vec<i64> = ids.difference(&known).copied().collect();
    store::mark_pending(conn, element, &new, run_id)?;
    let mut marked: Vec<ElementRecord> = records
        .into_iter()
        .filter(|r| ids.contains(&r.url_id) && r.status.starts_with("Pending"))
        .collect();
    for id in new {
        marked.extend(store::load(conn, id, element)?);
    }
    for record in &mut marked {
        record.status = status.to_string();
        if job.element == Element::Alt {
            let image = job.images.get(&record.url_id);
            record.subject = image.map(|i| i.subject.clone());
        }
    }
    store::save_all(conn, &marked)?;
    Ok(open.len())
}

/// Ein Lauf ohne Einwilligung (AI-018): vermerkt `Pending (consent)`, sendet nichts und lässt Vorschläge stehen.
pub fn hold(env: &RunEnv, job: &SuggestJob) -> Result<(), JobError> {
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let marked = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)
        .and_then(|file| mark_waiting(file.conn(), job, &AiStatus::PendingConsent, None));
    owner.finish()?;
    marked?;
    Ok(())
}

/// Führt den Lauf auf einem eigenen Thread mit eigener Laufzeit aus; blockiert bis zum Ende.
pub fn run_blocking(
    env: &RunEnv,
    job: &SuggestJob,
    images: ImageSource<'_>,
    meter: &dyn PixelMeter,
) -> Result<SuggestOutcome, JobError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| JobError::Store(e.to_string()))?;
    // `block_on` ist auf einem Thread der laufenden Laufzeit nicht erlaubt.
    std::thread::scope(|threads| {
        threads
            .spawn(|| rt.block_on(owned(env, job, images, meter)))
            .join()
            .map_err(|_| JobError::Store("Vorschlagslauf abgestürzt".into()))?
    })
}

/// Besitz der Crawl-Datei für die Dauer des Laufs (AI-020).
async fn owned(
    env: &RunEnv,
    job: &SuggestJob,
    images: ImageSource<'_>,
    meter: &dyn PixelMeter,
) -> Result<SuggestOutcome, JobError> {
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let mut result = send(env, job, images, meter).await;
    if let (Err(e), Ok(outcome)) = (owner.finish(), &mut result) {
        outcome.not_released = Some(e.to_string());
    }
    result
}

async fn send(
    env: &RunEnv,
    job: &SuggestJob,
    images: ImageSource<'_>,
    meter: &dyn PixelMeter,
) -> Result<SuggestOutcome, JobError> {
    let element = job.element;
    let control = crate::decisions::exec::RunControl::new();
    let _registered = controls().register(&job.crawl_path, control.clone());
    let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    let ledger = shared_ledger(&job.crawl_path, conn, &job.config.ai.budget)?;
    let run_id = begin_run(conn, env, &job.config, &*ledger)?;
    confirmation_for(conn, env, run_id, job.confirmation)?;
    let records = store::load_all(conn, element.id())?;
    let known: BTreeSet<i64> = records.iter().map(|r| r.url_id).collect();
    let mut rest = job.rest.clone();
    rest.retain(|id| !known.contains(id));
    store::mark_pending(conn, element.id(), &rest, Some(run_id))?;
    let files = FileStore::new(file);

    let adapters = env.adapters();
    let limiter = Arc::new(env.limiter());
    let _limiter = controls().register_limiter(&job.crawl_path, limiter.clone());
    let redactor = env.redactor();
    let stop = RunControl::default();
    let parts = Parts {
        env,
        config: &job.config,
        store: &files,
        ledger: &*ledger,
        limiter: &limiter,
        redactor: &redactor,
        stop: &stop,
        run_id,
        index: &job.index,
        images: &job.images,
        meter,
    };
    let outcome = |end, summary: RunSummary| SuggestOutcome {
        run_id,
        end,
        requests: summary.requests as u64,
        statuses: summary
            .statuses
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(status, n)| (status, n as u64))
            .collect(),
        notices: summary.notices,
        unsaved: files.unsaved(),
        waiting: None,
        not_released: None,
    };
    let finish = || {
        let at = env.clock.now().to_db();
        files.with(|f| os_store::ai::answers::finish_run(f.conn(), run_id, &at))
    };
    let chosen = match choose(env, &adapters, element) {
        Ok(chosen) => chosen,
        Err(status) => {
            let summary = without_request(&parts, element, &job.pages, &status)
                .await
                .map_err(JobError::Store)?;
            finish()?;
            return Ok(outcome(RunEnd::Completed, summary));
        }
    };
    if job.confirmation != JobConfirmation::Confirmed {
        let budget = ledger.snapshot();
        let remaining = budget
            .map_err(|e| JobError::Store(e.to_string()))?
            .remaining;
        let waits = |row: &RequestTaskEstimate| {
            let cost = row.estimate.expected.unwrap_or_default();
            row.requests > 0
                && (row.estimate.runs_unpriced()
                    || confirmation_required(cost, env.threshold, remaining))
        };
        if let Some(row) = estimate(env, job, &records).filter(waits) {
            let status = AiStatus::PendingConfirmation;
            let entries = files.with(|f| mark_waiting(f.conn(), job, &status, Some(run_id)))?;
            finish()?;
            let summary = RunSummary {
                statuses: BTreeMap::from([(status.to_string(), entries)]),
                ..RunSummary::default()
            };
            let mut outcome = outcome(RunEnd::NeedsConfirmation, summary);
            outcome.waiting = Some(row);
            return Ok(outcome);
        }
    }
    let shared = match element {
        Element::Alt => Some(images().map_err(JobError::Store)?),
        _ => None,
    };
    let work = run_element(&parts, &chosen, element, &job.pages, shared.as_deref());
    let watch = async {
        loop {
            match control.state() {
                ControlState::Aborted => return,
                ControlState::Stopped | ControlState::Paused => stop.stop(),
                ControlState::Running => {}
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let summary = tokio::select! {
        summary = work => summary.map_err(|e| JobError::Store(e.to_string()))?,
        // Laufende Requests sind verworfen; kein Nachlauf (AI-071, Nachtrag K4-32).
        () = watch => return Ok(outcome(RunEnd::Aborted, RunSummary::default())),
    };
    let failed = limiter.saves_exhausted();
    let end = match control.state() {
        _ if failed => RunEnd::SaveFailed,
        ControlState::Running => RunEnd::Completed,
        ControlState::Stopped => RunEnd::Stopped,
        ControlState::Paused => RunEnd::Paused,
        ControlState::Aborted => RunEnd::Aborted,
    };
    if !matches!(end, RunEnd::Paused | RunEnd::Aborted) {
        if summary.stopped {
            let duplicates = options_from(&job.config).rules.duplicates;
            let ids = &summary.url_ids;
            let done = super::run::finish_run(&files, element, ids, &job.index, duplicates).await;
            if !failed {
                done.map_err(JobError::Store)?;
            }
        }
        let closed = finish();
        if !failed {
            closed?;
        }
    }
    Ok(outcome(end, summary))
}
