//! `suggest_metadata` (AGENT-030): Vorschläge für Titel, Beschreibung, H1 oder Alt-Text (AI-070 bis AI-076) über
//! `os_ai::tasks::suggest`, wie „Vorschläge erzeugen“ in der App. Der Lauf speichert Vorschläge; übernehmen kann sie nur
//! der Nutzer, und übernommene oder bearbeitete bleiben unberührt.
use std::collections::BTreeSet;

use os_ai::policy::{ConsentRequest, TaskDataFlow};
use os_ai::run::dataflow::env_flows;
use os_ai::run::lists::task_need;
use os_ai::run::{JobConfirmation, ModelNeed, RunEnv};
use os_ai::tasks::suggest::job::{self, SuggestJob};
use os_ai::tasks::suggest::scope::{flow_fields, problem_filters, read_site, Scope};
use os_ai::tasks::suggest::Element;
use os_analyze::tabs;
use os_model::budget::MicroUsd;
use os_model::config::AiAppSettings;
use os_store::ai::suggestions as store;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Map, Value};

use super::ai_common::{
    budget_summary, count_statuses, job_error, segment_urls, usd, with_common_schema, AiTask, Call,
    Estimate,
};
use super::common::{internal, opt_str, reject_unknown, req_str};
use crate::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};

pub struct AiTool;

impl Tool for AiTool {
    fn name(&self) -> &'static str {
        "suggest_metadata"
    }
    fn class(&self) -> ToolClass {
        ToolClass::Cost
    }
    fn description(&self) -> &'static str {
        "Suggest page titles, meta descriptions, H1 headings or image alt texts with the configured AI provider and check them against the length and duplicate rules of the crawl configuration. The first call returns a cost estimate and sends nothing. Repeat the same arguments with confirm: true to run it. Without segment and urls it covers the pages or images whose element has a problem, for example a missing or duplicate title. Suggestions are only stored for review in the OpenSpider app and never applied; accepted and edited ones stay unchanged. The crawl must not be running."
    }
    fn input_schema(&self) -> Value {
        with_common_schema(
            json!({
                "crawl_id": {"type":"string"},
                "element": {"type":"string","enum":Element::EVERY.map(Element::id),"description":"what to suggest"},
                "segment": {"type":"string","description":"only URLs of this segment, with or without a problem; exact name; not together with urls"},
                "urls": {"type":"array","minItems":1,"items":{"type":"string"},"description":"only these addresses of the crawl, with or without a problem; image addresses for alt; not together with segment"},
            }),
            &["crawl_id", "element"],
        )
    }
    fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        let known = [
            "crawl_id", "element", "segment", "urls", "confirm", "limit", "cursor",
        ];
        reject_unknown(&args, &known)?;
        let element = element(&args)?;
        let segment = opt_str(&args, "segment")?;
        let urls = urls(&args)?;
        if segment.is_some() && urls.is_some() {
            return Err(ToolError::InvalidArguments(
                "use either segment or urls, not both".into(),
            ));
        }
        let call = Call::open(ctx, &args, "suggest_metadata", "crawl_id")?;
        let reads_only = args.get("cursor").is_some_and(|c| !c.is_null());
        let selected = match &urls {
            Some(urls) => Some(url_ids(&call, urls)?),
            None => segment_urls(&call, segment, !reads_only && segment.is_some())?
                .map(|ids| ids.into_iter().collect()),
        };
        let mut task = Suggestions {
            call: &call,
            element,
            selected,
            job: None,
            out_of_scope: 0,
        };
        if !reads_only {
            let job = task.prepare()?;
            if urls.is_some() {
                let asked = task.selected.as_ref().map_or(0, BTreeSet::len);
                task.out_of_scope = asked.saturating_sub(job.pages.len());
            }
            task.job = Some(job);
        }
        call.drive(&task)
    }
}

fn element(args: &Value) -> Result<Element, ToolError> {
    Element::from_id(req_str(args, "element")?).ok_or_else(|| {
        ToolError::InvalidArguments(format!(
            "element must be one of: {}",
            Element::EVERY.map(Element::id).join(", ")
        ))
    })
}

fn urls(args: &Value) -> Result<Option<Vec<&str>>, ToolError> {
    let invalid =
        || ToolError::InvalidArguments("urls must be a non-empty list of addresses".into());
    match args.get("urls") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(urls)) if !urls.is_empty() => urls
            .iter()
            .map(|u| u.as_str().map(str::trim).ok_or_else(invalid))
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err(invalid()),
    }
}

/// Kennungen der Adressen; unbekannte lehnt das Werkzeug ab.
fn url_ids(call: &Call<'_>, urls: &[&str]) -> Result<BTreeSet<i64>, ToolError> {
    let file = CrawlFile::open(&call.path, OpenMode::ReadOnly).map_err(internal)?;
    let mut ids = BTreeSet::new();
    let mut unknown = Vec::new();
    for url in urls {
        match store::url_id_of(file.conn(), url).map_err(internal)? {
            Some(id) => {
                ids.insert(id);
            }
            None => unknown.push(*url),
        }
    }
    if unknown.is_empty() {
        return Ok(ids);
    }
    let more = match unknown.len() {
        0..=10 => String::new(),
        n => format!(" and {} more", n - 10),
    };
    unknown.truncate(10);
    Err(ToolError::InvalidArguments(format!(
        "urls: not in this crawl: {}{more}",
        unknown.join(", ")
    )))
}

struct Suggestions<'a> {
    call: &'a Call<'a>,
    element: Element,
    /// URLs aus `segment` oder `urls`; `None` = Standard-Geltungsbereich.
    selected: Option<BTreeSet<i64>>,
    /// Fehlt beim Weiterblättern.
    job: Option<SuggestJob>,
    /// Genannte URLs, für die es keine Vorschläge gibt (z. B. nicht indexierbar).
    out_of_scope: usize,
}

impl Suggestions<'_> {
    /// Einträge und Kontext wie in der App (AI-070).
    fn prepare(&self) -> Result<SuggestJob, ToolError> {
        let (path, cfg, element) = (&self.call.path, &self.call.cfg, self.element);
        let pages = os_engine::ai_input::load_pages(path, cfg).map_err(internal)?;
        let file = CrawlFile::open(path, OpenMode::ReadOnly).map_err(internal)?;
        let site = read_site(&file, cfg, element, &pages, || {
            os_engine::ai_images::load_images(path, &pages)
        })
        .map_err(internal)?;
        let problems = |standard: &[i64]| -> Result<Vec<i64>, ToolError> {
            let tab = match element {
                Element::MetaDescription => tabs::meta_description::tab(),
                Element::H1 => tabs::h1::tab(),
                _ => tabs::page_titles::tab(),
            };
            let found = os_analyze::views::filter_members_in(&[tab], &file, cfg, standard)
                .map_err(internal)?;
            Ok(found
                .into_iter()
                .filter(|m| problem_filters(element).contains(&m.filter.as_str()))
                .flat_map(|m| m.ids)
                .collect())
        };
        let scope = match &self.selected {
            Some(ids) => Scope::Selected {
                url_ids: ids.iter().copied().collect(),
            },
            None => Scope::Default,
        };
        let ids = site.ids(cfg, element, &scope, problems, &|_| Ok(Vec::new()))?;
        Ok(SuggestJob {
            crawl_path: path.clone(),
            config: cfg.clone(),
            element,
            pages: ids
                .into_iter()
                .filter_map(|id| site.input(element, id))
                .collect(),
            rest: Vec::new(),
            index: site.context.index,
            images: site.images,
            confirmation: JobConfirmation::Confirmed,
        })
    }

    fn job(&self) -> Result<&SuggestJob, ToolError> {
        self.job.as_ref().ok_or_else(|| internal("no job"))
    }
}

impl AiTask for Suggestions<'_> {
    fn needs(&self, env: &RunEnv) -> Vec<ModelNeed> {
        vec![task_need(env, self.element.task())]
    }

    fn estimate(&self, env: &RunEnv) -> Result<Estimate, ToolError> {
        let job = self.job()?;
        let file = CrawlFile::open(&self.call.path, OpenMode::ReadOnly).map_err(internal)?;
        let records = store::load_all(file.conn(), self.element.id()).map_err(internal)?;
        let rows: Vec<_> = job::estimate(env, job, &records).into_iter().collect();
        let mut estimate = Estimate::from(rows);
        if self.element == Element::Alt {
            let images: u64 = estimate.rows.iter().map(|r| r.requests).sum();
            if images > 0 {
                estimate
                    .extra
                    .insert("images_to_load".into(), json!(images));
            }
        }
        if self.out_of_scope > 0 {
            let skipped = json!(self.out_of_scope);
            estimate.extra.insert("urls_out_of_scope".into(), skipped);
        }
        Ok(estimate)
    }

    fn flows(
        &self,
        env: &RunEnv,
        settings: &AiAppSettings,
    ) -> Result<Vec<TaskDataFlow>, ToolError> {
        let fields = flow_fields(self.element, &self.call.cfg);
        Ok(env_flows(env, settings, &[fields]))
    }

    fn hold(&self, env: RunEnv, _: &[ConsentRequest]) -> Result<(), ToolError> {
        job::hold(&env, self.job()?).map_err(|e| job_error(&self.call.id, e))
    }

    fn run(&self, env: RunEnv) -> Result<Map<String, Value>, ToolError> {
        let (path, cfg) = (&self.call.path, &self.call.cfg);
        let host = &self.call.host;
        let images = || host.images(path, cfg);
        let width = os_engine::serp_input::pixel_width;
        let outcome = job::run_blocking(&env, self.job()?, &images, &width)
            .map_err(|e| job_error(&self.call.id, e))?;
        let file = CrawlFile::open(path, OpenMode::ReadOnly).map_err(internal)?;
        let cost: i64 = file
            .conn()
            .query_row(
                "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests WHERE run_id = ?1",
                [outcome.run_id],
                |r| r.get(0),
            )
            .map_err(internal)?;
        let mut summary = Map::new();
        summary.insert("run_id".into(), json!(outcome.run_id));
        summary.insert("end".into(), json!(format!("{:?}", outcome.end)));
        summary.insert("requests".into(), json!(outcome.requests));
        summary.insert("statuses".into(), count_statuses(&outcome.statuses));
        summary.insert("currency".into(), json!("USD"));
        summary.insert(
            "cost".into(),
            usd(MicroUsd(u64::try_from(cost).unwrap_or_default())),
        );
        summary.insert("budget".into(), budget_summary(&file, cfg)?);
        let notices: Vec<String> = outcome.notices.iter().map(|n| n.message_en()).collect();
        summary.insert("notices".into(), json!(notices));
        summary.insert("unsaved_answers".into(), json!(outcome.unsaved));
        if self.out_of_scope > 0 {
            summary.insert("urls_out_of_scope".into(), json!(self.out_of_scope));
        }
        Ok(summary)
    }

    /// Gespeicherte Vorschläge des Elements nach Adresse, bei `segment` und `urls` nur deren Einträge.
    fn results(&self, offset: usize, limit: usize) -> Result<(Vec<Value>, usize), ToolError> {
        let file = CrawlFile::open(&self.call.path, OpenMode::ReadOnly).map_err(internal)?;
        let mut rows = store::export_records(file.conn(), self.element.id()).map_err(internal)?;
        if let Some(selected) = &self.selected {
            rows.retain(|r| selected.contains(&r.record.url_id));
        }
        let total = rows.len();
        let page = rows
            .iter()
            .skip(offset)
            .take(limit)
            .map(|row| {
                let r = &row.record;
                let suggestions: Vec<Value> = r
                    .displayed()
                    .into_iter()
                    .map(|c| {
                        json!({
                            "text": c.value,
                            "length": c.length,
                            "pixel_width": c.pixel_width,
                            "valid": c.valid,
                            "violations": c.violations,
                        })
                    })
                    .collect();
                json!({
                    "url": row.address,
                    "element": r.element,
                    "status": r.status,
                    "current": row.current_value,
                    "suggestions": suggestions,
                    "decorative": r.decorative,
                    "review": r.review.label(),
                    "accepted": r.accepted.as_ref().map(|a| &a.value),
                    "model": r.model,
                })
            })
            .collect();
        Ok((page, total))
    }
}
