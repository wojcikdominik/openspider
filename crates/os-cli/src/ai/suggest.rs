//! Optimierungsvorschläge der Kommandozeile (08 AI-070 bis AI-075) über `os_ai::tasks::suggest`: Geltungsbereich
//! (Standard: betroffene Seiten bzw. Bilder), Stichprobe und Lauf eines Elements. Kandidatenzahl, Reparaturrunden und
//! Regeln kommen aus dem Profil.
use std::sync::Arc;

use os_ai::decisions::exec::RunEnd;
use os_ai::run::images::SharedImages;
use os_ai::run::{JobError, RunEnv};
use os_ai::tasks::suggest::job::{run_blocking, SuggestJob};
use os_ai::tasks::suggest::scope::{problem_filters, read_site, Scope};
use os_ai::tasks::suggest::Element;
use os_analyze::tabs;
use os_store::{CrawlFile, OpenMode};

use super::{failed, Context, Estimated, TaskEnd};

/// Pixelbreite nach UI-038.
fn pixels(text: &str, size_px: f64) -> u32 {
    os_parse::pixel::width_px(text, size_px, false)
}

/// Auftrag eines Elements und, bei einer Stichprobe, die Größe des Geltungsbereichs.
fn job(ctx: &Context, element: Element) -> Result<(SuggestJob, Option<u64>), JobError> {
    let cfg = &ctx.cfg;
    let crawled = os_engine::ai_input::load_pages(&ctx.path, cfg).map_err(failed)?;
    let file = CrawlFile::open(&ctx.path, OpenMode::ReadOnly).map_err(failed)?;
    let site = read_site(&file, cfg, element, &crawled, || {
        os_engine::ai_images::load_images(&ctx.path, &crawled)
    })
    .map_err(failed)?;
    let problems = |standard: &[i64]| -> Result<Vec<i64>, String> {
        let tab = match element {
            Element::MetaDescription => tabs::meta_description::tab(),
            Element::H1 => tabs::h1::tab(),
            _ => tabs::page_titles::tab(),
        };
        let found = os_analyze::views::filter_members_in(&[tab], &file, cfg, standard)
            .map_err(|e| e.to_string())?;
        Ok(found
            .into_iter()
            .filter(|m| problem_filters(element).contains(&m.filter.as_str()))
            .flat_map(|m| m.ids)
            .collect())
    };
    let affected = site
        .ids(cfg, element, &Scope::Default, problems, &|_| Ok(Vec::new()))
        .map_err(failed)?;
    let candidates: Vec<(i64, String)> = affected
        .iter()
        .filter_map(|id| Some((*id, site.input(element, *id)?.address)))
        .collect();
    let total = ctx.sample.is_some().then_some(candidates.len() as u64);
    let chosen = ctx.select(&file, candidates).map_err(failed)?;
    let job = SuggestJob {
        crawl_path: ctx.path.clone(),
        config: cfg.clone(),
        element,
        pages: chosen
            .iter()
            .filter_map(|id| site.input(element, *id))
            .collect(),
        rest: affected
            .into_iter()
            .filter(|id| !chosen.contains(id))
            .collect(),
        index: site.context.index,
        images: site.images,
        confirmation: ctx.confirmation,
    };
    Ok((job, total))
}

/// Lauf eines Elements; blockiert bis zum Ende.
pub(super) fn run(env: RunEnv, ctx: &Context, element: Element) -> Result<TaskEnd, JobError> {
    let (job, sampled_from) = job(ctx, element)?;
    let images = || Ok(Arc::new(SharedImages::new(ctx.image_loader()?)));
    let outcome = run_blocking(&env, &job, &images, &pixels)?;
    if let Some(error) = &outcome.not_released {
        tracing::warn!(%error, "Besitz des Vorschlagslaufs nicht freigegeben");
    }
    let mut end = TaskEnd {
        statuses: outcome.statuses,
        requests: outcome.requests,
        paused: matches!(
            outcome.end,
            RunEnd::Paused | RunEnd::Stopped | RunEnd::Aborted
        ),
        sampled_from,
        unconfirmed: outcome.waiting.as_ref().map(|row| Estimated::of([row])),
        ..TaskEnd::default()
    };
    end.notices(&outcome.notices);
    Ok(end)
}
