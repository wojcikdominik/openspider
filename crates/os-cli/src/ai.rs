//! KI-Aufgaben eines Laufs der Kommandozeile und geplanter Aufgaben (08 AI-022, AI-023; 06 OUT-201).
//!
//! * [`Request::parse`] liest die Optionen, [`Request::resolve`] gleicht sie mit der Konfiguration ab. Beides läuft vor dem
//!   Crawl und ohne Netz; Fehler sind Aufruffehler (Exit-Code 2).
//! * [`run`] arbeitet die Aufgaben nach Crawl und Analyse und vor Vergleich und Exporten nacheinander ab. Jede Aufgabe ist
//!   ein KI-Lauf des Laufrahmens (`os_ai::run`): Besitz, Einwilligung, Budget, Cache und Protokoll wie in der App.
//!   Teilfehler sind Warnungen.
//!
//! Sind Aufgaben angefordert, sendet die KI-Warteschlange des Crawls nichts ([`hold_queue`]); sonst gäbe es zwei Wege mit
//! verschiedener Einwilligung. Ohne die Optionen bleibt es bei der automatischen Ausführung nach dem Profil.

pub mod query;
mod suggest;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use os_ai::cost::{EstimateTotals, RequestTaskEstimate};
use os_ai::decisions::exec::{ActiveQuestion, RunEnd, Selection};
use os_ai::decisions::format::Subject;
use os_ai::embeddings::run::{self as embeddings, EmbeddingJob, EmbeddingJobError};
use os_ai::policy::ConsentGate;
use os_ai::run::job::RunNotice;
use os_ai::run::{
    items, lists, DecisionsJob, JobConfirmation, JobError, ModelListLoader, ModelNeed, RunEnv,
};
use os_ai::sample::{self, Candidate, SampleSpec};
use os_ai::tasks::audit::run::{estimate_audit, run_audit_blocking, AuditJob};
use os_ai::tasks::prompts::run::{
    estimate_prompts_with, run_prompts_blocking, PromptsError, PromptsJob,
};
use os_ai::tasks::prompts::{active_prompts, model_need};
use os_ai::tasks::suggest::Element;
use os_model::ai::hook::{
    AiQueue, AiQueueSession, AiQueueStart, ImageLoader, PageAiFields, RunImages,
};
use os_model::ai::prompts::PromptDef;
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLimits, MicroUsd, AREA_AI};
use os_model::{Clock, CrawlConfig, CrawlState, SystemClock};
use os_store::{CrawlFile, OpenMode, StoreError};

use crate::ai_pauses::AiPauses;
use crate::args::RunArgs;
use crate::exit::CliError;
use crate::plan::Plan;
use crate::reporter::Reporter;
use crate::signals::Signals;

/// Eine KI-Aufgabe; die Reihenfolge ist die der Ausführung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AiTask {
    Decisions,
    Prompts,
    Embeddings,
    Suggest(Element),
    Audit,
}

impl AiTask {
    /// Name in der Zusammenfassung; bis auf `prompts` und `embeddings` auch der Name in `--ai-tasks`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Decisions => "decisions",
            Self::Prompts => "prompts",
            Self::Embeddings => "embeddings",
            Self::Suggest(element) => element.task().as_str(),
            Self::Audit => "audit-summary",
        }
    }

    fn selectable() -> impl Iterator<Item = AiTask> {
        [Self::Decisions, Self::Audit]
            .into_iter()
            .chain(Element::EVERY.into_iter().map(Self::Suggest))
    }

    fn sampled(self) -> bool {
        matches!(self, Self::Decisions | Self::Suggest(_))
    }
}

/// Beträge aus `--api-budget` und `--ai-budget`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BudgetFlags {
    pub crawl: Option<MicroUsd>,
    pub ai: Option<MicroUsd>,
}

impl BudgetFlags {
    /// Ein ausdrücklich genanntes Budget; es bestätigt die Kosten bis zu diesem Betrag (AI-022).
    fn given(self) -> bool {
        self.crawl.is_some() || self.ai.is_some()
    }

    fn apply(self, limits: &mut BudgetLimits) {
        if let Some(crawl) = self.crawl {
            limits.crawl = crawl;
            limits.unlimited = false;
        }
        if let Some(ai) = self.ai {
            limits.areas.insert(AREA_AI.to_string(), ai);
        }
    }
}

/// Geprüfter KI-Auftrag eines Laufs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiPlan {
    pub tasks: Vec<AiTask>,
    /// Fragen des Laufs; leer = alle aktiven.
    pub questions: Vec<String>,
    pub sample: Option<SampleSpec>,
    pub budget: BudgetFlags,
    pub reuse_cache: Option<PathBuf>,
}

/// KI-Optionen eines Aufrufs, noch ohne Abgleich mit der Konfiguration.
#[derive(Debug, Clone, Default)]
pub struct Request {
    plan: AiPlan,
    use_ai: bool,
    use_embeddings: bool,
    consent: bool,
    /// Eine Option betrifft einen KI-Lauf, nennt aber keine Aufgabe: Es gelten die Aufgaben des Profils.
    from_profile: bool,
}

/// Betrag in USD mit Punkt und höchstens sechs Nachkommastellen (ganze Mikro-USD, AI-013).
fn parse_usd(flag: &str, raw: &str) -> Result<MicroUsd, CliError> {
    let text = raw.trim();
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let valid = !whole.is_empty()
        && digits(whole)
        && digits(fraction)
        && fraction.len() <= 6
        && !text.ends_with('.');
    valid
        .then(|| format!("{whole}{fraction:0<6}").parse().ok().map(MicroUsd))
        .flatten()
        .ok_or_else(|| {
            CliError::usage(format!(
                "{flag}: '{raw}' ist kein Betrag in USD (erwartet z. B. 5 oder 0.01)"
            ))
        })
}

/// Betrag für Meldungen (05 UI-013: vier Nachkommastellen, Punkt); kleinere Beträge ungekürzt.
fn usd(value: MicroUsd) -> String {
    let text = format!("{}.{:06}", value.0 / MicroUsd::USD, value.0 % MicroUsd::USD);
    let short = text.strip_suffix("00").unwrap_or(&text);
    format!("{short} USD")
}

fn split(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

impl Request {
    /// Liest die KI-Optionen; `None` ohne eine einzige.
    pub fn parse(
        args: &RunArgs,
        preview: os_ai::PreviewSwitch,
    ) -> Result<Option<Request>, CliError> {
        let given = args.ai_options();
        if given.is_empty() {
            return Ok(None);
        }
        if !preview.is_on() {
            return Err(CliError::usage(format!(
                "{}: Die KI-Funktionen sind in den Einstellungen ausgeschaltet (Schalter „KI“)",
                given.join(", ")
            )));
        }
        if args.ai_batch.as_deref() == Some("on") {
            return Err(CliError::usage(
                "--ai-batch on: Sammelaufträge werden in dieser Version noch nicht unterstützt",
            ));
        }
        let mut tasks = BTreeSet::new();
        if let Some(list) = &args.ai_tasks {
            let names = split(list);
            for name in &names {
                match AiTask::selectable().find(|t| t.name() == name) {
                    Some(task) => tasks.insert(task),
                    None => {
                        let known: Vec<_> = AiTask::selectable().map(AiTask::name).collect();
                        return Err(CliError::usage(format!(
                            "--ai-tasks: unbekannte Aufgabe '{name}' – gültig: {}",
                            known.join(", ")
                        )));
                    }
                };
            }
            if names.is_empty() {
                return Err(CliError::usage("--ai-tasks: keine Aufgabe angegeben"));
            }
        }
        let questions = args.ai_questions.as_deref().map(split).unwrap_or_default();
        if args.ai_questions.is_some() {
            if questions.is_empty() {
                return Err(CliError::usage("--ai-questions: keine Frage angegeben"));
            }
            tasks.insert(AiTask::Decisions);
        }
        let sample = args
            .ai_sample
            .map(|size| {
                if !sample::SIZES.contains(&size) {
                    return Err(CliError::usage(format!(
                        "--ai-sample: {size} liegt nicht zwischen {} und {}",
                        sample::SIZES.start(),
                        sample::SIZES.end()
                    )));
                }
                Ok(SampleSpec {
                    size,
                    seed: args.ai_sample_seed.unwrap_or_default(),
                    stratified: args.ai_sample_by_segment,
                })
            })
            .transpose()?;
        if sample.is_none() && (args.ai_sample_seed.is_some() || args.ai_sample_by_segment) {
            return Err(CliError::usage(
                "--ai-sample-seed und --ai-sample-by-segment brauchen --ai-sample",
            ));
        }
        if let Some(path) = args.ai_reuse_cache.as_ref().filter(|p| !p.is_file()) {
            return Err(CliError::usage(format!(
                "--ai-reuse-cache: Crawl-Datei '{}' nicht gefunden",
                path.display()
            )));
        }
        let amount = |flag, value: &Option<String>| {
            value.as_deref().map(|raw| parse_usd(flag, raw)).transpose()
        };
        let concerns_run = args.ai_consent
            || args.ai_budget.is_some()
            || args.ai_batch.is_some()
            || args.ai_reuse_cache.is_some()
            || sample.is_some();
        Ok(Some(Request {
            use_ai: args.use_ai,
            use_embeddings: args.use_embeddings,
            consent: args.ai_consent,
            from_profile: concerns_run && tasks.is_empty() && !args.use_ai && !args.use_embeddings,
            plan: AiPlan {
                tasks: tasks.into_iter().collect(),
                questions,
                sample,
                budget: BudgetFlags {
                    crawl: amount("--api-budget", &args.api_budget)?,
                    ai: amount("--ai-budget", &args.ai_budget)?,
                },
                reuse_cache: args.ai_reuse_cache.clone(),
            },
        }))
    }

    /// Der Aufruf kann einen KI-Lauf auslösen (nicht nur ein Budget setzen).
    pub fn may_send(&self) -> bool {
        self.use_ai || self.use_embeddings || self.from_profile || !self.plan.tasks.is_empty()
    }

    /// Gleicht den Auftrag mit der Konfiguration des Laufs ab und trägt Budget und gewählte Fragen dort ein.
    /// `budget_known`: Im Profil bzw. in der geladenen Crawl-Datei steht ein Budget.
    pub fn resolve(
        self,
        cfg: &mut CrawlConfig,
        budget_known: bool,
        require_apis: bool,
        rep: &Reporter,
    ) -> Result<AiPlan, CliError> {
        let mut plan = self.plan;
        let mut tasks: BTreeSet<AiTask> = plan.tasks.iter().copied().collect();
        let missing = |what: &str| {
            if require_apis {
                return Err(CliError::usage(format!("{what} konfiguriert")));
            }
            rep.warn(format!("{what} konfiguriert"));
            Ok(())
        };
        if self.from_profile {
            tasks = profile_tasks(cfg);
            if tasks.is_empty() {
                rep.warn("Das Profil enthält keine eingeschalteten KI-Aufgaben");
            }
        }
        if self.use_ai {
            let mut enabled = cfg.clone();
            enabled.ai.enabled = true;
            if active_prompts(&enabled, &[]).prompts.is_empty() {
                missing("keine KI-Prompts")?;
            } else {
                tasks.insert(AiTask::Prompts);
            }
        }
        if self.use_embeddings {
            match embeddings::check(cfg) {
                Ok(_) => {
                    tasks.insert(AiTask::Embeddings);
                }
                Err(EmbeddingJobError::Disabled) => missing("keine Embeddings")?,
                Err(e) => return Err(CliError::usage(format!("--use-embeddings: {e}"))),
            }
        }
        cfg.ai.enabled |= tasks.iter().any(|t| *t != AiTask::Embeddings);
        plan.budget.apply(&mut cfg.ai.budget);
        if tasks.contains(&AiTask::Decisions) {
            for id in &plan.questions {
                if !cfg.ai.active_questions.contains(id) {
                    cfg.ai.active_questions.push(id.clone());
                }
            }
            let active = items::resolve_active_questions(cfg, &plan.questions);
            if !plan.questions.is_empty() && !active.errors.is_empty() {
                return Err(CliError::usage(format!(
                    "--ai-questions: {}",
                    active.errors.join("; ")
                )));
            }
            if active.questions.is_empty() {
                return Err(CliError::usage(
                    "decisions: Das Profil enthält keine aktiven Fragen – mit --ai-questions <ids> auswählen",
                ));
            }
        }
        if plan.sample.is_some() {
            if let Some(task) = tasks.iter().find(|t| !t.sampled()) {
                return Err(CliError::usage(format!(
                    "--ai-sample gilt für decisions und Vorschläge (suggest-…), nicht für {}",
                    task.name()
                )));
            }
        }
        if !tasks.is_empty() {
            if !budget_known && !plan.budget.given() {
                return Err(CliError::usage(
                    "KI-Aufgaben brauchen ein Budget: --api-budget <usd>, --ai-budget <usd> oder ein Budget im Profil",
                ));
            }
            if !self.consent {
                return Err(CliError::usage(
                    "KI-Aufgaben senden Seiteninhalte an die gewählten KI-Anbieter; dafür fehlt die Einwilligung (--ai-consent)",
                ));
            }
        }
        plan.tasks = tasks.into_iter().collect();
        Ok(plan)
    }
}

/// Im Profil eingeschaltete Aufgaben.
fn profile_tasks(cfg: &CrawlConfig) -> BTreeSet<AiTask> {
    let mut tasks = BTreeSet::new();
    if cfg.ai.enabled {
        if !items::active_questions(cfg, &[]).0.is_empty() {
            tasks.insert(AiTask::Decisions);
        }
        if !active_prompts(cfg, &[]).prompts.is_empty() {
            tasks.insert(AiTask::Prompts);
        }
        let s = &cfg.ai.suggestions;
        let on = [s.title, s.meta, s.h1, s.alt];
        tasks.extend(
            Element::EVERY
                .into_iter()
                .zip(on)
                .filter(|(_, on)| *on)
                .map(|(e, _)| AiTask::Suggest(e)),
        );
    }
    if embeddings::check(cfg).is_ok() {
        tasks.insert(AiTask::Embeddings);
    }
    tasks
}

/// Kein KI-Lauf auf einem unterbrochenen Crawl (AI-020). Nur lesend und vor jedem schreibenden Öffnen, damit die Datei
/// byte-gleich bleibt.
pub fn refuse_interrupted(path: &Path) -> Result<(), CliError> {
    let state = CrawlFile::open(path, OpenMode::ReadOnly)
        .and_then(|file| file.effective_state(&SystemClock))
        .map_err(|e| CliError::usage(format!("Crawl-Datei nicht ladbar: {e}")))?;
    if state == CrawlState::Incomplete {
        return Err(CliError::usage(os_ai::run::INTERRUPTED_DE));
    }
    Ok(())
}

/// Steht in der Crawl-Datei ein Budget?
pub fn budget_in_file(path: &Path) -> bool {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .and_then(|file| os_store::ai::budget::load_limits(file.conn()))
        .is_ok_and(|limits| limits.is_some())
}

/// Warteschlange des Crawls, die Eingaben speichert, aber nichts sendet.
struct HeldQueue(Arc<dyn AiQueue>);

impl AiQueue for HeldQueue {
    fn begin(&self, mut start: AiQueueStart) -> Option<Arc<dyn AiQueueSession>> {
        start.config.ai.auto_run = os_model::config::DefaultOn(false);
        self.0.begin(start)
    }
}

/// Die Warteschlange des Crawls; sendet nicht, wenn [`run`] die Aufgaben nach dem Crawl ausführt.
pub fn hold_queue(plan: &Plan, queue: Option<Arc<dyn AiQueue>>) -> Option<Arc<dyn AiQueue>> {
    if plan.ai.as_ref().is_none_or(|ai| ai.tasks.is_empty()) {
        return queue;
    }
    queue.map(|q| Arc::new(HeldQueue(q)) as Arc<dyn AiQueue>)
}

/// Ergebnis einer Aufgabe.
#[derive(Debug, Default)]
struct TaskEnd {
    statuses: BTreeMap<String, u64>,
    requests: u64,
    paused: bool,
    warnings: Vec<String>,
    notes: Vec<String>,
    /// Zahl der Einträge, aus denen die Stichprobe stammt.
    sampled_from: Option<u64>,
    /// Der Lauf wartet auf die Kostenbestätigung und hat nichts gesendet (AI-012).
    unconfirmed: Option<Estimated>,
}

/// Erwartete Kosten eines wartenden Laufs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Estimated {
    Cost(MicroUsd),
    /// Der Preis mindestens eines Modells ist unbekannt.
    Unknown,
}

impl Estimated {
    fn of<'a>(tasks: impl IntoIterator<Item = &'a RequestTaskEstimate>) -> Self {
        let rows: Vec<_> = tasks.into_iter().map(|t| t.estimate.clone()).collect();
        match rows.iter().any(|t| t.runs_unpriced()) {
            true => Self::Unknown,
            false => Self::Cost(EstimateTotals::of_tasks(&rows).expected),
        }
    }

    fn warning(self) -> String {
        let cost = match self {
            Self::Cost(cost) => format!("erwartete Kosten {}", usd(cost)),
            Self::Unknown => "Preis unbekannt".to_string(),
        };
        format!(
            "{cost} – ohne Bestätigung wurde nichts gesendet; mit --api-budget <usd> bestätigen Sie die Kosten bis zu diesem Betrag"
        )
    }
}

impl TaskEnd {
    fn new(end: &RunEnd, requests: u64, statuses: BTreeMap<String, u64>) -> Self {
        Self {
            statuses,
            requests,
            paused: matches!(end, RunEnd::Paused | RunEnd::Aborted),
            ..Self::default()
        }
    }

    fn notices(&mut self, notices: &[RunNotice]) {
        for notice in notices {
            let text = notice.message_de();
            let harmless = matches!(
                notice,
                RunNotice::ProfileEntryShadowed { .. } | RunNotice::ImagesLoaded { .. }
            );
            let list = if harmless {
                &mut self.notes
            } else {
                &mut self.warnings
            };
            if !list.contains(&text) {
                list.push(text);
            }
        }
    }
}

/// Ein Status, der als Teilfehler zählt (AI-022). `Pending` gehört bei einer Stichprobe zum Ergebnis.
fn is_problem(status: &str, sampled: bool) -> bool {
    status.starts_with("Error")
        || matches!(
            status,
            "Budget exceeded"
                | "Quota exceeded"
                | "Skipped (no capable model)"
                | "Skipped (price unknown)"
        )
        || (status.starts_with("Pending") && !sampled)
}

/// Ende der KI-Phase.
#[derive(Debug, Default)]
pub struct AiEnd {
    /// Zeilen für das Ende des Laufs.
    pub summary: Vec<String>,
    pub interrupted: bool,
}

/// Was alle Aufgaben eines Laufs gemeinsam haben.
pub(crate) struct Context {
    pub path: PathBuf,
    pub cfg: CrawlConfig,
    pub sample: Option<SampleSpec>,
    pub questions: Vec<String>,
    pub confirmation: JobConfirmation,
    protected: Option<os_fetch::guard::GuardRule>,
    test_network: Option<os_fetch::guard::TestNetwork>,
    secrets: Arc<dyn os_fetch::SecretStore>,
    network: os_model::settings::NetworkSettings,
    clock: Arc<dyn Clock>,
}

impl Context {
    /// Bildlader nach AI-026: Abrufregeln des Crawls, bei geschützten Crawls mit Zielschutz (OUT-275).
    pub(crate) fn image_loader(&self) -> Result<Arc<dyn ImageLoader>, String> {
        use os_engine::ai_images::{needs_protection, CrawlImageLoader, ImageFetchPlan};
        use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher};
        use os_fetch::{Fetch, FetchConfig, HttpFetcher};
        let text = |e: &dyn std::fmt::Display| e.to_string();
        let plan = ImageFetchPlan::new(&self.cfg, &*self.secrets, self.clock.clone())
            .map_err(|e| text(&e))?;
        let password = self
            .secrets
            .try_get(os_fetch::net::PROXY_PASSWORD)
            .map_err(|e| text(&e))?;
        let rule = match &self.protected {
            Some(rule) => Some(rule.clone()),
            None => needs_protection(&self.path)
                .map_err(|e| text(&e))?
                .then(|| GuardRule::new(PrivateTargets::Block)),
        };
        let build = |cfg: &FetchConfig| -> Result<Arc<dyn Fetch>, String> {
            let mut cfg = cfg.clone().with_network(&self.network);
            cfg.proxy_password = password.clone();
            let inner = HttpFetcher::new(cfg)
                .map_err(|e| text(&e))?
                .refusing_declared_oversize();
            let Some(rule) = rule.clone() else {
                return Ok(Arc::new(inner));
            };
            let guarded = match self.test_network.clone() {
                Some(test) => ProtectedFetcher::with_test_network(inner, rule, test),
                None => ProtectedFetcher::from_fetcher(inner, rule),
            };
            Ok(Arc::new(guarded.map_err(|e| text(&e))?))
        };
        let (internal, external) = (build(&plan.internal)?, build(&plan.external)?);
        let loader = CrawlImageLoader::new(
            &self.path,
            &self.cfg,
            plan,
            internal,
            external,
            self.clock.clone(),
        )
        .map_err(|e| text(&e))?;
        Ok(Arc::new(os_ai::run::images::SharedImages::new(Arc::new(
            loader,
        ))))
    }

    /// Bilder eines Laufs mit Lader; `None`, wenn keine Aufgabe welche braucht.
    fn images(&self, needed: bool, pages: &[PageAiFields]) -> Result<Option<RunImages>, String> {
        if !needed {
            return Ok(None);
        }
        let mut images = os_engine::ai_images::run_images(&self.path, &self.cfg, pages)
            .map_err(|e| e.to_string())?;
        images.loader = Some(self.image_loader()?);
        Ok(Some(images))
    }

    /// Stichprobe aus `pages` (Kennung, Adresse); ohne Stichprobe alle.
    pub(crate) fn select(
        &self,
        file: &CrawlFile,
        pages: Vec<(i64, String)>,
    ) -> Result<BTreeSet<i64>, String> {
        let Some(spec) = &self.sample else {
            return Ok(pages.into_iter().map(|(id, _)| id).collect());
        };
        let segments = if spec.stratified {
            memberships(file).map_err(|e| e.to_string())?
        } else {
            BTreeMap::new()
        };
        let candidates: Vec<Candidate> = pages
            .into_iter()
            .map(|(url_id, url)| Candidate {
                url_id,
                url,
                segments: segments.get(&url_id).cloned().unwrap_or_default(),
            })
            .collect();
        Ok(sample::select(spec, &candidates).into_iter().collect())
    }
}

fn memberships(file: &CrawlFile) -> Result<BTreeMap<i64, Vec<i64>>, StoreError> {
    let mut out: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    let mut stmt = file
        .conn()
        .prepare("SELECT url_id, segment_id FROM url_segments")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    for row in rows {
        let (url, segment) = row?;
        out.entry(url).or_default().push(segment);
    }
    Ok(out)
}

/// Bisherige Kosten der Datei und die letzte Protokollzeile.
fn spent(file: &CrawlFile) -> Result<(MicroUsd, i64), StoreError> {
    let (sum, last): (i64, i64) = file.conn().query_row(
        "SELECT COALESCE(SUM(cost_microusd), 0), COALESCE(MAX(id), 0) FROM ai_requests",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((MicroUsd(u64::try_from(sum).unwrap_or_default()), last))
}

/// Kostenstand für `--json-progress` (05 UI-013).
pub fn report_cost(path: &Path, rep: &Reporter) {
    let read = || -> Result<_, StoreError> {
        let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
        let limits = os_store::ai::budget::load_limits(file.conn())?;
        Ok((spent(&file)?.0, limits))
    };
    if let Ok((cost, Some(limits))) = read() {
        rep.cost(cost, (!limits.unlimited).then_some(limits.crawl));
    }
}

fn store_text(e: StoreError) -> CliError {
    CliError::crawl(format!("KI-Aufgaben: {e}"))
}

/// Vor den Aufgaben: Budget des Aufrufs, übernommener Cache, Segmente und Analyse.
fn prepare(
    plan: &Plan,
    ai: &AiPlan,
    ctx: &Context,
    signals: &Signals,
) -> Result<Vec<String>, CliError> {
    let file = CrawlFile::open(&ctx.path, OpenMode::ReadWrite).map_err(store_text)?;
    let mut notes = Vec::new();
    if ai.budget.given() {
        // `raise_limits` schreibt in einer eigenen Transaktion und hebt eine Sperre nach Überschreitung auf, wenn das
        // neue Budget höher ist („Budget erhöhen und fortsetzen“, AI-013).
        use os_store::ai::budget as store;
        let mut limits = store::load_limits(file.conn())
            .map_err(store_text)?
            .unwrap_or_else(|| plan.config.ai.budget.clone());
        store::open_ledger(file.conn(), limits.clone(), &[])
            .and_then(|ledger| {
                ai.budget.apply(&mut limits);
                store::raise_limits(file.conn(), &ledger, limits)
            })
            .map_err(store_text)?;
    }
    if let Some(source) = &ai.reuse_cache {
        let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if same(source, &ctx.path) {
            return Err(CliError::usage(
                "--ai-reuse-cache: Quelle und Crawl sind dieselbe Datei",
            ));
        }
        let taken = os_store::ai::cache::import_checked(file.conn(), source).and_then(|cache| {
            let vectors = os_store::ai::embeddings::import_from(file.conn(), source)?;
            Ok(cache.imported + vectors)
        });
        let taken = taken.map_err(|e| CliError::usage(format!("--ai-reuse-cache: {e}")))?;
        notes.push(format!("KI-Cache übernommen: {taken} Einträge"));
    }
    let cancel = signals.cancel_token();
    if !ctx.cfg.segments.list.is_empty() {
        os_analyze::segments::refresh_current(&file, &cancel)
            .map_err(|e| CliError::crawl(format!("Segmentzuordnung: {e}")))?;
    }
    let needs_analysis = |t: &AiTask| matches!(t, AiTask::Suggest(_) | AiTask::Audit);
    if ai.tasks.iter().any(needs_analysis) {
        os_analyze::analysis::ensure_analysis(&file, &ctx.cfg, &cancel)
            .map_err(|e| CliError::crawl(format!("Crawl-Analyse: {e}")))?;
    }
    Ok(notes)
}

/// Führt die angeforderten Aufgaben auf der Crawl-Datei aus.
pub async fn run(
    plan: &Plan,
    path: &Path,
    secrets: Arc<dyn os_fetch::SecretStore>,
    clock: Arc<dyn Clock>,
    rep: &Reporter,
    signals: &Signals,
) -> Result<AiEnd, CliError> {
    let mut end = AiEnd::default();
    let Some(ai) = plan.ai.as_ref() else {
        return Ok(end);
    };
    if ai.tasks.is_empty() && ai.reuse_cache.is_none() && !ai.budget.given() {
        return Ok(end);
    }
    let settings = os_model::settings::AppSettings::load(&plan.paths.settings)
        .map_err(|e| CliError::usage(format!("Einstellungen: {e}")))?;
    let ctx = Arc::new(Context {
        path: path.to_path_buf(),
        cfg: plan.config.clone(),
        sample: ai.sample,
        questions: ai.questions.clone(),
        confirmation: match ai.budget.given() {
            true => JobConfirmation::Confirmed,
            false => JobConfirmation::Unconfirmed,
        },
        protected: plan.protection.blocks().then(|| plan.protection.rule()),
        test_network: plan.test_network.clone(),
        secrets,
        network: settings.network.clone(),
        clock: clock.clone(),
    });
    for note in prepare(plan, ai, &ctx, signals)? {
        rep.info(note);
    }
    if ai.tasks.is_empty() {
        return Ok(end);
    }
    rep.phase("ai");
    install_segment_gate();
    let keys = os_ai::keys::AiKeyStore::new(os_fetch::secret_store_from_env());
    let env = RunEnv::from_settings(
        &settings.ai_app,
        &ctx.cfg,
        &keys,
        ConsentGate::cli(true),
        clock,
        "cli",
    )
    .map_err(|e| CliError::crawl(format!("KI-Aufgaben: {e}")))?;
    static LISTS: OnceLock<Arc<lists::ModelListCache>> = OnceLock::new();
    let loader = ModelListLoader::new(
        LISTS.get_or_init(Default::default).clone(),
        lists::LIST_TIMEOUT,
    );
    let mut pauses = AiPauses::default();
    let read = |path: &Path| {
        CrawlFile::open(path, OpenMode::ReadOnly)
            .and_then(|f| spent(&f))
            .map_err(store_text)
    };
    let start = read(path)?.0;
    for &task in &ai.tasks {
        if signals.is_interrupted() {
            end.interrupted = true;
            break;
        }
        let before = read(path)?;
        let needs = needs(&env, &ctx, task);
        let prepared = tokio::select! {
            prepared = loader.prepare_for(env.clone(), &needs, path) => prepared,
            () = interrupted(signals) => None,
        };
        let Some(prepared) = prepared else {
            end.interrupted = true;
            break;
        };
        let (job_ctx, mut job_env, cancel) = (ctx.clone(), prepared.env, signals.cancel_token());
        if job_env.threshold.0 > 0 {
            // Die Schwelle gilt für den ganzen Lauf, nicht je Aufgabe: Schon Ausgegebenes zählt mit (AI-012).
            let rest = job_env
                .threshold
                .saturating_sub(before.0.saturating_sub(start));
            job_env.threshold = rest.max(MicroUsd(1));
        }
        let work = tokio::task::spawn_blocking(move || match task {
            AiTask::Decisions => decisions(job_env, &job_ctx),
            AiTask::Prompts => prompts(job_env, &job_ctx),
            AiTask::Embeddings => vectors(job_env, &job_ctx),
            AiTask::Suggest(element) => suggest::run(job_env, &job_ctx, element),
            AiTask::Audit => audit(job_env, &job_ctx, &cancel),
        });
        let result = drive(work, path, rep, signals, &mut pauses).await;
        report_cost(path, rep);
        match result {
            Err(JobError::Interrupted) => return Err(CliError::usage(os_ai::run::INTERRUPTED_DE)),
            Err(e) => {
                rep.warn(format!("KI-Aufgabe {}: {e}", task.name()));
                end.summary
                    .push(format!("KI {}: nicht ausgeführt", task.name()));
            }
            Ok(done) => {
                end.interrupted |= done.paused;
                end.summary.push(summary_line(task, &done));
                for note in &done.notes {
                    rep.info(format!("Hinweis: {note}"));
                }
                let unconfirmed = done.unconfirmed.map(Estimated::warning);
                for warning in done.warnings.iter().chain(&unconfirmed) {
                    rep.warn(format!("KI-Aufgabe {}: {warning}", task.name()));
                }
                if !done.paused {
                    for (status, n) in &done.statuses {
                        if is_problem(status, ctx.sample.is_some()) {
                            rep.warn(format!(
                                "KI-Aufgabe {}: {n} Einträge mit Status '{status}'",
                                task.name()
                            ));
                        }
                    }
                }
                if let Some(line) = projection(path, task, done.sampled_from, before.1)? {
                    end.summary.push(line);
                }
            }
        }
        if signals.is_interrupted() {
            end.interrupted = true;
        }
        if end.interrupted {
            break;
        }
    }
    end.summary
        .push(cost_line(path, start).map_err(store_text)?);
    Ok(end)
}

async fn interrupted(signals: &Signals) {
    let mut first = signals.first_signal();
    if first.wait_for(|hit| *hit).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Wartet auf einen Lauf: meldet Pausen der Anbieter und hält ihn beim ersten Abbruchsignal an (laufende Requests werden
/// übernommen, offene Einträge bleiben `Pending`).
async fn drive(
    mut work: tokio::task::JoinHandle<Result<TaskEnd, JobError>>,
    path: &Path,
    rep: &Reporter,
    signals: &Signals,
    pauses: &mut AiPauses,
) -> Result<TaskEnd, JobError> {
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    loop {
        tokio::select! {
            done = &mut work => {
                return done.unwrap_or_else(|e| Err(JobError::Store(e.to_string())));
            }
            _ = tick.tick() => {
                pauses.report(path, rep);
                if signals.is_interrupted() {
                    os_ai::run::controls().pause(path);
                }
            }
        }
    }
}

fn summary_line(task: AiTask, done: &TaskEnd) -> String {
    let counts: Vec<String> = done
        .statuses
        .iter()
        .map(|(status, n)| format!("{n} {status}"))
        .collect();
    let counts = if counts.is_empty() {
        "keine Einträge".to_string()
    } else {
        counts.join(", ")
    };
    format!("KI {}: {counts} ({} Anfragen)", task.name(), done.requests)
}

fn cost_line(path: &Path, start: MicroUsd) -> Result<String, StoreError> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
    let total = spent(&file)?.0;
    let mut line = format!("KI-Kosten: {}", usd(total.saturating_sub(start)));
    let limits = os_store::ai::budget::load_limits(file.conn())?.unwrap_or_default();
    let area = limits.areas.get(AREA_AI).copied();
    let crawl = (!limits.unlimited).then_some(limits.crawl);
    // Solange nur KI Kosten verursacht, ist der Verbrauch des Crawls der des Bereichs.
    match crawl.into_iter().chain(area).min() {
        Some(limit) => line.push_str(&format!(
            "; Budgetrest: {}",
            usd(limit.saturating_sub(total))
        )),
        None => line.push_str("; Budget unbegrenzt"),
    }
    Ok(line)
}

/// Hochrechnung einer Stichprobe auf alle Einträge (AI-023); Grundlage sind die Seiten, für die ein Request hinausging.
fn projection(
    path: &Path,
    task: AiTask,
    total: Option<u64>,
    after: i64,
) -> Result<Option<String>, CliError> {
    let Some(total) = total else {
        return Ok(None);
    };
    let file = CrawlFile::open(path, OpenMode::ReadOnly).map_err(store_text)?;
    let (cost, pages): (i64, i64) = file
        .conn()
        .query_row(
            "SELECT COALESCE(SUM(cost_microusd), 0), COUNT(DISTINCT url_id) FROM ai_requests \
             WHERE id > ?1 AND cache_hit = 0",
            [after],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| store_text(e.into()))?;
    let unsigned = |n: i64| u64::try_from(n).unwrap_or_default();
    Ok(
        sample::extrapolate(MicroUsd(unsigned(cost)), unsigned(pages), total).map(|all| {
            format!(
                "KI {}: Stichprobe mit {pages} von {total} Seiten; Hochrechnung für alle: {}",
                task.name(),
                usd(all)
            )
        }),
    )
}

/// Modelle, deren Liste die Aufgabe braucht (AI-011).
fn needs(env: &RunEnv, ctx: &Context, task: AiTask) -> Vec<ModelNeed> {
    match task {
        AiTask::Decisions => {
            lists::question_needs(env, &items::active_questions(&ctx.cfg, &ctx.questions).0)
        }
        AiTask::Prompts => active_prompts(&ctx.cfg, &[])
            .prompts
            .iter()
            .filter_map(model_need)
            .collect(),
        AiTask::Embeddings => embeddings::model_need(env, &ctx.cfg).into_iter().collect(),
        AiTask::Suggest(element) => vec![lists::task_need(env, element.task())],
        AiTask::Audit => vec![lists::task_need(
            env,
            os_ai::catalog::TaskType::AuditSummary,
        )],
    }
}

/// Leser der ausstehenden Segmentbedingungen für den Laufrahmen (AI-020, Nachtrag 28.11.2026).
fn install_segment_gate() {
    let gate: os_ai::run::job::SegmentGateFn = Arc::new(|file, cfg| {
        os_export::ai_report::pending_segments(file, cfg).map_err(|e| e.to_string())
    });
    os_ai::run::job::set_segment_gate(Some(gate));
}

/// Schreibt den Maßnahmenplan des letzten Laufs als Markdown (AI-107, OUT-194); `None`, wenn die Crawl-Datei keinen hat.
pub fn export_action_plan(file: &CrawlFile, out: &Path) -> Result<Option<PathBuf>, String> {
    use os_ai::tasks::audit::run::load_plan;
    use os_export::ai_report;
    let Some(plan) = load_plan(file).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let path = out.join(ai_report::file_name(&plan, "md"));
    std::fs::write(&path, ai_report::to_markdown(&plan))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(path))
}

fn failed(e: impl std::fmt::Display) -> JobError {
    JobError::Store(e.to_string())
}

/// Gehört die Seite zur Grundmenge mindestens einer Frage?
fn asked(
    questions: &[ActiveQuestion],
    page: &PageAiFields,
    in_segment: &dyn Fn(&str, i64) -> bool,
) -> bool {
    let item = items::run_item(page);
    questions.iter().any(|q| {
        if q.def.subject == Subject::Image {
            return page.content_class == "html" && page.status_code == Some(200);
        }
        let mut def = q.def.clone();
        let segment = def.scope.segment.take();
        items::in_scope(&def, &item) && segment.is_none_or(|name| in_segment(&name, page.url_id))
    })
}

fn decisions(env: RunEnv, ctx: &Context) -> Result<TaskEnd, JobError> {
    let active = items::active_questions(&ctx.cfg, &ctx.questions).0;
    let mut pages = os_engine::ai_input::load_pages(&ctx.path, &ctx.cfg).map_err(failed)?;
    let mut rest = Vec::new();
    let mut sampled_from = None;
    if ctx.sample.is_some() {
        let file = CrawlFile::open(&ctx.path, OpenMode::ReadOnly).map_err(failed)?;
        let members = memberships(&file).map_err(failed)?;
        let names = segment_ids(&file).map_err(failed)?;
        let in_segment = |name: &str, url: i64| {
            names
                .get(name)
                .zip(members.get(&url))
                .is_some_and(|(id, of_url)| of_url.contains(id))
        };
        let candidates: Vec<(i64, String)> = pages
            .iter()
            .filter(|p| asked(&active, p, &in_segment))
            .map(|p| (p.url_id, p.url.clone()))
            .collect();
        sampled_from = Some(candidates.len() as u64);
        let chosen = ctx.select(&file, candidates).map_err(failed)?;
        (pages, rest) = pages.into_iter().partition(|p| chosen.contains(&p.url_id));
    }
    let with_images = active.iter().any(|q| q.def.subject == Subject::Image);
    let images = ctx.images(with_images, &pages).map_err(failed)?;
    let job = DecisionsJob {
        crawl_path: ctx.path.clone(),
        config: ctx.cfg.clone(),
        questions: ctx.questions.clone(),
        pages,
        confirmation: ctx.confirmation,
        selection: Selection::OpenAndBudget,
    };
    let outcome = os_ai::run::run_decisions_blocking_with(env, job, images)?;
    if !rest.is_empty() {
        let file = CrawlFile::open(&ctx.path, OpenMode::ReadWrite).map_err(failed)?;
        // Schreibt in eigenen Transaktionen; vorhandene Antworten bleiben.
        items::mark_open(file.conn(), &active, &rest).map_err(failed)?;
    }
    let mut end = TaskEnd::new(&outcome.end, outcome.requests, merged(&outcome.statuses));
    end.sampled_from = sampled_from;
    if outcome.end == RunEnd::NeedsConfirmation {
        let estimate = outcome.estimate.as_ref();
        end.unconfirmed = estimate.map(|e| Estimated::of(&e.tasks));
    }
    end.notices(&outcome.notices);
    end.warnings.extend(outcome.commit_errors);
    Ok(end)
}

/// Segmentname → Kennung in `url_segments`.
fn segment_ids(file: &CrawlFile) -> Result<BTreeMap<String, i64>, StoreError> {
    let mut stmt = file.conn().prepare(
        "SELECT json_extract(d.value, '$.name'), CAST(d.key AS INTEGER) FROM json_each(\
         (SELECT value FROM crawl_meta WHERE key = 'segments.definitions'), '$.list') d",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn merged(statuses: &BTreeMap<String, BTreeMap<String, u64>>) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for (status, n) in statuses.values().flatten() {
        *out.entry(status.clone()).or_default() += n;
    }
    out
}

fn prompts(env: RunEnv, ctx: &Context) -> Result<TaskEnd, JobError> {
    let with_images = active_prompts(&ctx.cfg, &[])
        .prompts
        .iter()
        .any(PromptDef::takes_image);
    let images = ctx.images(with_images, &[]).map_err(failed)?;
    let job = PromptsJob {
        crawl_path: ctx.path.clone(),
        config: ctx.cfg.clone(),
        only: Vec::new(),
        pages: os_engine::prompt_input::reader(),
        confirmation: ctx.confirmation,
        selection: Selection::OpenAndBudget,
    };
    let text = |e| match e {
        PromptsError::Job(e) => e,
        other => failed(other),
    };
    let outcome = run_prompts_blocking(env.clone(), job.clone(), images).map_err(text)?;
    let mut end = TaskEnd::new(&outcome.end, outcome.requests, merged(&outcome.statuses));
    if outcome.end == RunEnd::NeedsConfirmation {
        let images = ctx.images(with_images, &[]).map_err(failed)?;
        let rows = estimate_prompts_with(&env, &job, images.as_ref()).map_err(text)?;
        end.unconfirmed = Some(Estimated::of(&rows.0));
    }
    end.notices(&outcome.rejected);
    end.warnings
        .extend(outcome.notices.iter().map(|n| n.message_de()));
    end.warnings.extend(outcome.commit_errors);
    Ok(end)
}

fn vectors(env: RunEnv, ctx: &Context) -> Result<TaskEnd, JobError> {
    let job = EmbeddingJob {
        crawl_path: ctx.path.clone(),
        config: ctx.cfg.clone(),
        texts: os_engine::ai_input::page_text_reader(),
        pages: Some(os_engine::prompt_input::reader()),
        confirmation: ctx.confirmation,
        selection: Selection::OpenAndBudget,
    };
    let outcome = embeddings::run_embeddings_blocking(env, job).map_err(|e| match e {
        EmbeddingJobError::Job(e) => e,
        other => failed(other),
    })?;
    let mut end = TaskEnd::new(&outcome.end, outcome.requests, outcome.statuses);
    if outcome.end == RunEnd::NeedsConfirmation {
        end.unconfirmed = Some(Estimated::of([&outcome.estimate]));
    }
    end.notices(&outcome.notices);
    end.warnings
        .extend(outcome.commit_errors.iter().map(|l| l.message_de()));
    if !end.paused {
        // Semantische Auswertungen (04 INTEG-181 ff.): Der Lauf hat den Analyseschritt als veraltet markiert.
        let file = CrawlFile::open(&ctx.path, OpenMode::ReadWrite).map_err(failed)?;
        os_analyze::analysis::ensure_analysis(&file, &ctx.cfg, &Default::default())
            .map_err(failed)?;
    }
    Ok(end)
}

fn audit(env: RunEnv, ctx: &Context, cancel: &os_model::CancelToken) -> Result<TaskEnd, JobError> {
    let input = {
        let file = CrawlFile::open(&ctx.path, OpenMode::ReadOnly).map_err(failed)?;
        let options = os_model::ai::audit::AuditOptions::default();
        os_export::ai_report::collect(&file, &ctx.cfg, &options, &|tabs| tabs, cancel)
            .map_err(failed)?
    };
    let estimate_env = (ctx.confirmation != JobConfirmation::Confirmed).then(|| env.clone());
    let job = AuditJob {
        crawl_path: ctx.path.clone(),
        config: ctx.cfg.clone(),
        input,
        confirmation: ctx.confirmation,
    };
    let estimate = estimate_env
        .map(|env| estimate_audit(&env, &job))
        .transpose()?;
    let outcome = run_audit_blocking(env, job)?;
    let waiting = outcome.end == RunEnd::NeedsConfirmation;
    let mut end = TaskEnd::new(&outcome.end, outcome.requests, outcome.statuses);
    if let Some(estimate) = estimate.filter(|_| waiting) {
        let status = AiStatus::PendingConfirmation.to_string();
        end.statuses.insert(status, estimate.estimate.items);
        end.unconfirmed = Some(Estimated::of([&estimate]));
    }
    end.notices(&outcome.notices);
    end.warnings.extend(outcome.commit_errors);
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exit::Exit;
    use clap::Parser;

    fn request(list: &[&str]) -> Result<Option<Request>, CliError> {
        let args = crate::args::Cli::try_parse_from([&["openspider"], list].concat())
            .unwrap()
            .run;
        Request::parse(&args, os_ai::PreviewSwitch::ON)
    }

    fn resolve(list: &[&str], cfg: &mut CrawlConfig) -> Result<AiPlan, CliError> {
        let rep = Reporter::new(false);
        request(list)?.unwrap().resolve(cfg, false, false, &rep)
    }

    // spec: AI-013 [M4]
    #[test]
    fn amounts_are_exact_micro_usd() {
        for (raw, micro) in [
            ("5", 5_000_000),
            ("0.01", 10_000),
            ("0.000001", 1),
            ("0", 0),
        ] {
            assert_eq!(parse_usd("--api-budget", raw).unwrap(), MicroUsd(micro));
        }
        for raw in [
            "",
            "-1",
            "0,01",
            "1.",
            ".5",
            "1e3",
            "0.0000001",
            "99999999999999999999",
        ] {
            let err = parse_usd("--api-budget", raw).unwrap_err();
            assert_eq!(err.exit, Exit::Usage, "{raw}");
        }
        assert_eq!(usd(MicroUsd(8_000)), "0.0080 USD");
        assert_eq!(usd(MicroUsd(123)), "0.000123 USD");
    }

    // spec: AI-022 [M4]
    // Fehlendes Budget, fehlende Einwilligung, unbekannte Aufgabe oder Frage: Aufruffehler vor dem Crawl.
    #[test]
    fn missing_budget_consent_or_unknown_names_are_usage_errors() {
        let ask = ["--ai-questions", "page-type"];
        for (extra, expected) in [
            (&["--ai-consent"][..], "Budget"),
            (&["--api-budget", "1"][..], "--ai-consent"),
        ] {
            let list = [&ask[..], extra].concat();
            let err = resolve(&list, &mut CrawlConfig::default()).unwrap_err();
            assert_eq!(err.exit, Exit::Usage);
            assert!(err.message.contains(expected), "{}", err.message);
        }
        let all = ["--ai-consent", "--ai-budget", "1"];
        let mut cfg = CrawlConfig::default();
        let plan = resolve(&[&ask[..], &all].concat(), &mut cfg).unwrap();
        assert_eq!(plan.tasks, vec![AiTask::Decisions]);
        assert!(cfg.ai.enabled);
        assert_eq!(cfg.ai.active_questions, vec!["page-type"]);
        assert_eq!(cfg.ai.budget.areas[AREA_AI], MicroUsd(1_000_000));

        let list = [&["--ai-questions", "gibt-es-nicht"][..], &all].concat();
        let err = resolve(&list, &mut CrawlConfig::default()).unwrap_err();
        assert!(err.message.contains("gibt-es-nicht"), "{}", err.message);
        let err = request(&["--ai-tasks", "decisions,zaubern"]).unwrap_err();
        assert!(err.message.contains("zaubern") && err.message.contains("suggest-title"));
    }

    // spec: AI-023 [M4]
    #[test]
    fn a_sample_has_a_size_a_seed_and_strata() {
        let plan = |list: &[&str]| request(list).unwrap().unwrap().plan;
        let spec = plan(&["--ai-sample"]).sample.unwrap();
        assert_eq!((spec.size, spec.seed, spec.stratified), (25, 0, false));
        let list = [
            "--ai-sample",
            "5",
            "--ai-sample-seed",
            "9",
            "--ai-sample-by-segment",
        ];
        let spec = plan(&list).sample.unwrap();
        assert_eq!((spec.size, spec.seed, spec.stratified), (5, 9, true));
        for list in [
            &["--ai-sample", "4"][..],
            &["--ai-sample", "501"],
            &["--ai-sample-seed", "1"],
        ] {
            assert_eq!(request(list).unwrap_err().exit, Exit::Usage);
        }
        // Aufgaben, die keine Stichprobe kennen, liefen sonst über den ganzen Crawl.
        let all = [
            "--ai-sample",
            "--ai-consent",
            "--api-budget",
            "1",
            "--ai-tasks",
            "audit-summary",
        ];
        let err = resolve(&all, &mut CrawlConfig::default()).unwrap_err();
        assert!(err.message.contains("audit-summary"), "{}", err.message);
    }

    // spec: OUT-201 [M4]
    // Ohne eingerichtete Prompts bzw. Embeddings: Warnung, mit `--require-apis` Aufruffehler.
    #[test]
    fn missing_setup_warns_or_fails_with_require_apis() {
        for (flag, what) in [
            ("--use-ai", "KI-Prompts"),
            ("--use-embeddings", "Embeddings"),
        ] {
            let rep = Reporter::new(false);
            let mut cfg = CrawlConfig::default();
            let plan = request(&[flag]).unwrap().unwrap();
            let plan = plan.resolve(&mut cfg, false, false, &rep).unwrap();
            assert!(plan.tasks.is_empty());
            assert_eq!(
                rep.warning_messages(),
                vec![format!("keine {what} konfiguriert")]
            );
            let strict = request(&[flag]).unwrap().unwrap();
            let err = strict.resolve(&mut cfg, false, true, &rep).unwrap_err();
            assert_eq!(err.exit, Exit::Usage);
        }
    }

    // spec: AI-022
    #[test]
    fn the_switch_and_unbuilt_batches_reject_the_options() {
        let parse = |list: &[&str]| crate::args::Cli::try_parse_from(list).unwrap().run;
        let args = parse(&["openspider", "--ai-tasks", "decisions"]);
        let err = Request::parse(&args, os_ai::PreviewSwitch::OFF).unwrap_err();
        assert!(err.message.contains("--ai-tasks"), "{}", err.message);
        assert_eq!(
            request(&["--ai-batch", "on"]).unwrap_err().exit,
            Exit::Usage
        );
        assert!(request(&["--ai-batch", "off"]).is_ok());
        let none = parse(&["openspider", "--crawl", "http://site.test/"]);
        assert!(Request::parse(&none, os_ai::PreviewSwitch::OFF)
            .unwrap()
            .is_none());
    }
}
