//! Optimierungsvorschläge der Kommandozeile (08 AI-070 bis AI-075): Geltungsbereich, Kontext und Lauf eines Elements über
//! `os_ai::tasks::suggest`. Einträge sind die betroffenen Seiten bzw. Bilder (Standard-Geltungsbereich); Kandidatenzahl,
//! Reparaturrunden und Regeln kommen aus dem Profil.
use std::collections::{BTreeMap, BTreeSet};

use os_ai::catalog::{Endpoint, ProviderLimitsFile, TaskPlan};
use os_ai::cost::{confirmation_required, Calibration, NoCache, PriceBasis};
use os_ai::decisions::exec::{ControlState, RunControl};
use os_ai::provider::AiProvider;
use os_ai::run::images::SharedImages;
use os_ai::run::{AdapterSet, JobConfirmation, JobError, RunEnv};
use os_ai::tasks::suggest::alt::{alt_images, AltImage, AltRun};
use os_ai::tasks::suggest::estimate::SuggestEstimate;
use os_ai::tasks::suggest::{
    self as sg, Element, ElementLimits, NoStyleRules, PageInput, RuleSet, SiteIndex,
    SuggestOptions, SuggestStore,
};
use os_analyze::tabs;
use os_model::ai::AiStatus;
use os_model::budget::BudgetLedger;
use os_model::CrawlConfig;
use os_store::ai::suggestions as store;
use os_store::{CrawlFile, OpenMode};
use serde_json::Value;

use super::{failed, Context, Estimated, TaskEnd};

/// Höchstlänge des Seitentext-Auszugs im Kontext (Zeichen, AI-070).
const EXCERPT_CHARS: usize = 2_000;

/// Problemfilter des Standard-Geltungsbereichs (AI-071, AI-072, AI-074).
const TITLE_FILTERS: &[&str] = &[
    "Missing",
    "Duplicate",
    "Over {title.max_chars} Characters",
    "Below {title.min_chars} Characters",
    "Over {title.max_px} Pixels",
    "Below {title.min_px} Pixels",
    "Same as H1",
];
const META_FILTERS: &[&str] = &[
    "Missing",
    "Duplicate",
    "Over {meta_description.max_chars} Characters",
    "Below {meta_description.min_chars} Characters",
    "Over {meta_description.max_px} Pixels",
    "Below {meta_description.min_px} Pixels",
];
const H1_FILTERS: &[&str] = &[
    "Missing",
    "Duplicate",
    "Over {h1.max_chars} Characters",
    "Multiple",
];

/// Pixelbreite nach UI-038.
fn pixels(text: &str, size_px: f64) -> u32 {
    os_parse::pixel::width_px(text, size_px, false)
}

fn options(cfg: &CrawlConfig) -> SuggestOptions {
    let s = &cfg.ai.suggestions;
    SuggestOptions {
        candidates: s.candidates,
        repair_rounds: s.repair_rounds,
        rules: RuleSet {
            length: s.rules.length.get(),
            duplicates: s.rules.duplicates.get(),
            format: s.rules.format.get(),
            language: s.rules.language.get(),
            style: s.rules.style.get(),
        },
        ..SuggestOptions::default()
    }
}

fn excerpt(text: &str) -> Option<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = collapsed.chars().take(EXCERPT_CHARS).collect();
    (!short.is_empty()).then_some(short)
}

fn answer_text(v: &Value) -> Option<String> {
    v.get("choice")
        .or_else(|| v.get("value"))
        .and_then(Value::as_str)
        .or_else(|| v.as_str())
        .map(str::to_string)
}

/// Antwort einer Prüffrage ist nach AI-037 `false`.
fn answer_false(v: &Value, true_at: f64) -> bool {
    [Some(v), v.get("value"), v.get("answer")].contains(&Some(&Value::Bool(false)))
        || (v.get("type").and_then(Value::as_str) == Some("predicate")
            && v.get("probability")
                .and_then(Value::as_f64)
                .is_some_and(|p| p < true_at))
}

/// Einträge eines Laufs.
struct Scope {
    /// Zu bearbeitende Einträge.
    pages: Vec<PageInput>,
    /// Einträge außerhalb der Stichprobe.
    rest: Vec<i64>,
    /// Größe des Geltungsbereichs, wenn eine Stichprobe gezogen wurde.
    total: Option<u64>,
    index: SiteIndex,
    images: BTreeMap<i64, AltImage>,
}

fn scope(ctx: &Context, element: Element) -> Result<Scope, JobError> {
    let cfg = &ctx.cfg;
    let crawled = os_engine::ai_input::load_pages(&ctx.path, cfg).map_err(failed)?;
    let file = CrawlFile::open(&ctx.path, OpenMode::ReadOnly).map_err(failed)?;
    let data = store::site_data(&file, false).map_err(failed)?;
    let mut index = SiteIndex::from_pages(&data.pages);
    if !cfg.ai.suggestions.h1_may_equal_title.get() {
        let titles = store::load_all(file.conn(), Element::Title.id()).map_err(failed)?;
        for row in &data.pages {
            let accepted = titles
                .iter()
                .find(|r| r.url_id == row.url_id)
                .and_then(|r| r.accepted.as_ref())
                .map(|a| a.value.clone());
            let titles: Vec<String> = row.title.clone().into_iter().chain(accepted).collect();
            if !titles.is_empty() {
                index.forbid_titles(row.url_id, titles);
            }
        }
    }
    let true_at = os_ai::decisions::results::true_at(cfg, element.mismatch_question());
    let mut images = BTreeMap::new();
    let mut inputs: BTreeMap<i64, PageInput> = BTreeMap::new();
    let affected: BTreeSet<i64>;
    if element == Element::Alt {
        let unfit = store::image_answers(file.conn(), element.mismatch_question())
            .map_err(failed)?
            .into_iter()
            .filter(|(_, _, p)| *p < true_at)
            .map(|(id, alt, _)| (id, alt))
            .collect();
        let pairs = os_engine::ai_images::load_images(&ctx.path, &crawled).map_err(failed)?;
        images = alt_images(
            &pairs,
            &unfit,
            cfg.image.alt_max_chars,
            cfg.ai.images.include_external,
        );
        let hit = images.iter().filter(|(_, i)| i.affected);
        affected = hit.map(|(id, _)| *id).collect();
        inputs.extend(images.iter().map(|(id, i)| (*id, i.input())));
    } else {
        let crawled: BTreeMap<i64, _> = crawled.iter().map(|p| (p.url_id, p)).collect();
        let context = |question: &str| -> BTreeMap<i64, String> {
            data.answers
                .get(question)
                .into_iter()
                .flatten()
                .filter_map(|(id, v)| answer_text(v).map(|t| (*id, t)))
                .collect()
        };
        let (types, intents) = (context("page-type"), context("search-intent"));
        for row in &data.pages {
            let page = crawled.get(&row.url_id);
            let text = page.and_then(|p| excerpt(p.page_text.as_deref()?));
            let sample = [&text, &row.title, &row.h1, &row.meta_description];
            let sample: Vec<&str> = sample.into_iter().flatten().map(String::as_str).collect();
            let declared = page.and_then(|p| p.html_lang.as_deref());
            let language = os_ai::prompt_text::page_language(declared, &sample.join(" "));
            inputs.insert(
                row.url_id,
                PageInput {
                    url_id: row.url_id,
                    address: row.address.clone(),
                    title: row.title.clone(),
                    meta_description: row.meta_description.clone(),
                    h1: row.h1.clone(),
                    text,
                    language,
                    page_type: types.get(&row.url_id).cloned(),
                    search_intent: intents.get(&row.url_id).cloned(),
                    focus: data.focus.get(&row.url_id).cloned(),
                },
            );
        }
        let (tab, wanted) = match element {
            Element::MetaDescription => (tabs::meta_description::tab(), META_FILTERS),
            Element::H1 => (tabs::h1::tab(), H1_FILTERS),
            _ => (tabs::page_titles::tab(), TITLE_FILTERS),
        };
        let standard: Vec<i64> = data
            .pages
            .iter()
            .filter(|r| r.in_standard_scope)
            .map(|r| r.url_id)
            .collect();
        let mut hits: BTreeSet<i64> =
            os_analyze::views::filter_members_in(&[tab], &file, cfg, &standard)
                .map_err(failed)?
                .into_iter()
                .filter(|m| wanted.contains(&m.filter.as_str()))
                .flat_map(|m| m.ids)
                .collect();
        let answers = data.answers.get(element.mismatch_question());
        hits.extend(
            answers
                .into_iter()
                .flatten()
                .filter(|(id, v)| answer_false(v, true_at) && standard.contains(id))
                .map(|(id, _)| *id),
        );
        affected = hits;
    }
    let candidates: Vec<(i64, String)> = affected
        .iter()
        .filter_map(|id| Some((*id, inputs.get(id)?.address.clone())))
        .collect();
    let total = ctx.sample.is_some().then_some(candidates.len() as u64);
    let chosen = ctx.select(&file, candidates).map_err(failed)?;
    Ok(Scope {
        rest: affected.difference(&chosen).copied().collect(),
        pages: chosen
            .iter()
            .filter_map(|id| inputs.get(id).cloned())
            .collect(),
        total,
        index,
        images,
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

fn default_base_url(provider: &str) -> &'static str {
    use os_ai::adapters as a;
    match provider {
        "anthropic" => a::anthropic::DEFAULT_BASE_URL,
        "openai" => a::openai_responses::client::DEFAULT_BASE_URL,
        "openrouter" => a::openrouter::DEFAULT_BASE_URL,
        "ollama" => a::ollama::DEFAULT_BASE_URL,
        "gemini" => a::gemini::DEFAULT_BASE_URL,
        _ => "",
    }
}

/// Lauf eines Elements; blockiert bis zum Ende.
pub(super) fn run(env: RunEnv, ctx: &Context, element: Element) -> Result<TaskEnd, JobError> {
    let scope = scope(ctx, element)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed)?;
    // Eigener Thread: `block_on` ist auf einem Thread der laufenden Laufzeit nicht erlaubt.
    std::thread::scope(|threads| {
        threads
            .spawn(|| rt.block_on(owned(&env, ctx, element, &scope)))
            .join()
            .map_err(|_| failed("Vorschlagslauf abgestürzt"))?
    })
}

/// Besitz der Crawl-Datei für die Dauer des Laufs.
async fn owned(
    env: &RunEnv,
    ctx: &Context,
    element: Element,
    scope: &Scope,
) -> Result<TaskEnd, JobError> {
    let owner = os_ai::run_owner::RunOwner::start(&ctx.path, env.owner_kind, env.clock.clone())?;
    let result = send(env, ctx, element, scope).await;
    if let Err(e) = owner.finish() {
        tracing::warn!(error = %e, "Besitz des Vorschlagslaufs nicht freigegeben");
    }
    result
}

async fn send(
    env: &RunEnv,
    ctx: &Context,
    element: Element,
    scope: &Scope,
) -> Result<TaskEnd, JobError> {
    let control = RunControl::new();
    let _registered = os_ai::run::controls().register(&ctx.path, control.clone());
    let file = CrawlFile::open(&ctx.path, OpenMode::ReadWrite).map_err(failed)?;
    let conn = file.conn();
    let ledger = os_ai::run::job::shared_ledger(&ctx.path, conn, &ctx.cfg.ai.budget)?;
    let run_id = os_ai::run::job::begin_run(conn, env, &ctx.cfg, &*ledger)?;
    os_ai::run::job::confirmation_for(conn, env, run_id, ctx.confirmation)?;
    let known: BTreeSet<i64> = store::load_all(conn, element.id())?
        .iter()
        .map(|r| r.url_id)
        .collect();
    let fresh: Vec<i64> = scope
        .rest
        .iter()
        .copied()
        .filter(|id| !known.contains(id))
        .collect();
    store::mark_pending(conn, element.id(), &fresh, Some(run_id))?;
    let files = sg::FileStore::new(file);

    let adapters = env.adapters();
    let limiter = std::sync::Arc::new(env.limiter());
    let _limiter = os_ai::run::controls().register_limiter(&ctx.path, limiter.clone());
    let redactor = env.redactor();
    let stop = sg::RunControl::default();
    let options = options(&ctx.cfg);
    let settings = env.task_settings.get(&element.task()).cloned();
    let planned = os_ai::decisions::routing::plan_with_policy(
        element.task(),
        &settings.unwrap_or_default(),
        &env.defaults,
        &env.provider_states,
        env.policy,
    );
    let ready = planned.and_then(|plan| {
        let model = &plan.model;
        let rates = env
            .prices
            .rates(&model.provider, &model.id, &model.endpoint)
            .ok_or_else(|| match os_ai::custom::is_custom(&model.provider) {
                true => AiStatus::SkippedPriceUnknown,
                false => AiStatus::SkippedNoCapableModel,
            })?;
        adapter(&adapters, &plan).ok_or(AiStatus::MissingApiKey)?;
        Ok((plan, rates))
    });
    let mut end = TaskEnd {
        sampled_from: scope.total,
        ..TaskEnd::default()
    };
    let finish = |files: &sg::FileStore| {
        let at = env.clock.now().to_db();
        files.with(|f| os_store::ai::answers::finish_run(f.conn(), run_id, &at))
    };
    let (plan, rates) = match ready {
        Ok(ready) => ready,
        Err(status) => {
            let records = files.load_all(element).await.map_err(failed)?;
            let skip = sg::estimate::taken_over_ids(&records);
            let open: Vec<PageInput> = scope
                .pages
                .iter()
                .filter(|p| !skip.contains(&p.url_id))
                .cloned()
                .collect();
            sg::finish_without_request(&files, element, &open, &status, run_id)
                .await
                .map_err(failed)?;
            if element == Element::Alt {
                let ids: Vec<i64> = open.iter().map(|p| p.url_id).collect();
                sg::run::store_subjects(&files, &scope.images, &ids)
                    .await
                    .map_err(failed)?;
            }
            if !open.is_empty() {
                end.statuses.insert(status.to_string(), open.len() as u64);
            }
            finish(&files)?;
            return Ok(end);
        }
    };
    let provider = adapter(&adapters, &plan).expect("oben geprüft");
    let name = plan.model.provider.as_str();
    let base_url = adapters
        .view()
        .custom(name)
        .map(|a| a.cache_endpoint())
        .or_else(|| env.providers.base_urls.get(name).cloned())
        .unwrap_or_else(|| default_base_url(name).to_string());
    let limits = ProviderLimitsFile::bundled().ok();
    let model = &plan.model_ref;
    let schema_overhead_tokens = limits.as_ref().map_or(0, |l| {
        l.schema_overhead(&model.provider, model.endpoint, &model.model)
    });
    if ctx.confirmation != JobConfirmation::Confirmed {
        let records = files.load_all(element).await.map_err(failed)?;
        let skip = sg::estimate::taken_over_ids(&records);
        let open = scope.pages.iter().filter(|p| !skip.contains(&p.url_id));
        let open: Vec<PageInput> = open.cloned().collect();
        let input = SuggestEstimate {
            element,
            pages: &open,
            limits: ElementLimits::from_config(element, &ctx.cfg),
            options: options.clone(),
            plan: &plan,
            basis: Some(PriceBasis::Rates(&rates)),
            api_key_present: true,
            schema_overhead_tokens,
            calibration: Calibration::UNCALIBRATED,
            output_calibration: Calibration::UNCALIBRATED,
            redactor: &redactor,
            style: &NoStyleRules,
        };
        let estimate = if element == Element::Alt {
            let tokens = env
                .prices
                .image_tokens(name, &plan.model.id, &plan.model.endpoint);
            let images: Vec<&AltImage> = open
                .iter()
                .filter_map(|p| scope.images.get(&p.url_id))
                .filter(|i| i.excluded().is_none())
                .collect();
            sg::estimate::estimate_images(&input, &images, tokens.as_ref(), &NoCache)
        } else {
            sg::estimate::estimate(&input, &NoCache)
        };
        let expected = Estimated::of([&estimate]);
        let remaining = ledger.snapshot().map_err(failed)?.remaining;
        let waits = match expected {
            Estimated::Unknown => true,
            Estimated::Cost(cost) => confirmation_required(cost, env.threshold, remaining),
        };
        if estimate.requests > 0 && waits {
            // Vorhandene Ergebnisse bleiben stehen; ohne Bestätigung ändert sich an ihnen nichts.
            let status = AiStatus::PendingConfirmation.to_string();
            let waiting = |r: &&store::ElementRecord| r.status.starts_with("Pending");
            let known: BTreeSet<i64> = records.iter().map(|r| r.url_id).collect();
            let mut ids: Vec<i64> = open.iter().map(|p| p.url_id).collect();
            ids.retain(|id| !known.contains(id));
            files.with(|f| store::mark_pending(f.conn(), element.id(), &ids, Some(run_id)))?;
            let mut marked: Vec<_> = records.iter().filter(waiting).cloned().collect();
            for id in &ids {
                marked.extend(files.with(|f| store::load(f.conn(), *id, element.id()))?);
            }
            marked.retain(|r| open.iter().any(|p| p.url_id == r.url_id));
            for record in &mut marked {
                record.status.clone_from(&status);
            }
            files.with(|f| store::save_all(f.conn(), &marked))?;
            end.statuses.insert(status, open.len() as u64);
            end.unconfirmed = Some(expected);
            finish(&files)?;
            return Ok(end);
        }
    }
    let engine = sg::Engine {
        switch: env.switch,
        consent: &env.consent,
        redactor: &redactor,
        provider,
        limiter: &limiter,
        ledger: &*ledger,
        plan: &plan,
        price: PriceBasis::Rates(&rates),
        store: &files,
        meter: &pixels,
        style: &NoStyleRules,
        clock: &*env.clock,
        control: &stop,
        run_id,
        base_url,
        cache: os_ai::cache::CacheOptions::default(),
        schema_overhead_tokens,
        workers: env.workers(name),
    };
    let job = sg::ElementJob {
        element,
        pages: &scope.pages,
        index: &scope.index,
        limits: ElementLimits::from_config(element, &ctx.cfg),
        options,
    };
    let work = async {
        if element != Element::Alt {
            return engine.run(&job).await.map_err(failed);
        }
        let shared = SharedImages::new(ctx.image_loader().map_err(failed)?);
        let images = AltRun {
            images: &scope.images,
            shared: &shared,
            include_external: ctx.cfg.ai.images.include_external,
            image_tokens: env
                .prices
                .image_tokens(name, &plan.model.id, &plan.model.endpoint),
            max_base64: limits.as_ref().map_or(
                os_ai::catalog::limits::DEFAULT_MAX_IMAGE_BASE64_BYTES,
                |l| l.max_image_base64(name),
            ),
        };
        engine.run_images(&job, &images).await.map_err(failed)
    };
    let watch = async {
        loop {
            match control.state() {
                ControlState::Aborted => return,
                ControlState::Stopped | ControlState::Paused => stop.stop(),
                ControlState::Running => {}
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    let summary = tokio::select! {
        summary = work => summary?,
        () = watch => {
            end.paused = true;
            return Ok(end);
        }
    };
    end.paused = control.state() != ControlState::Running;
    end.requests = summary.requests as u64;
    end.statuses = summary
        .statuses
        .iter()
        .map(|(status, n)| (status.clone(), *n as u64))
        .collect();
    end.notices(&summary.notices);
    if limiter.saves_exhausted() {
        end.warnings
            .push(os_ai::run::job::RunNotice::SaveFailed.message_de());
    }
    if !end.paused {
        if summary.stopped {
            let duplicates = options.rules.duplicates;
            let _ =
                sg::run::finish_run(&files, element, &summary.url_ids, &scope.index, duplicates)
                    .await;
        }
        finish(&files)?;
    }
    Ok(end)
}
