//! `run_decisions` (AGENT-030): aktive Decision-Fragen eines Crawls über den Laufrahmen `os_ai::run`, wie „KI-Analyse
//! starten“ in der App.
use std::collections::{BTreeSet, HashSet};

use os_ai::decisions::exec::{ActiveQuestion, Selection};
use os_ai::decisions::format::Subject;
use os_ai::policy::{ConsentRequest, TaskDataFlow};
use os_ai::run::dataflow::{env_flows, profile_question_fields, routed_question_flows};
use os_ai::run::items::active_questions;
use os_ai::run::job::SEGMENT_AFTER_CRAWL_EN;
use os_ai::run::lists::question_needs;
use os_ai::run::{
    estimate_decisions_with, run_decisions_blocking_with, DecisionsJob, JobConfirmation, JobError,
    ModelNeed, RunEnv,
};
use os_model::ai::hook::{PageAiFields, RunImages};
use os_model::config::AiAppSettings;
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::{answers, suggestions};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Map, Value};

use super::ai_common::{count_statuses, job_error, with_common_schema, AiTask, Call, Estimate};
use super::common::{internal, opt_str, reject_unknown};
use crate::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};

pub struct AiTool;

impl Tool for AiTool {
    fn name(&self) -> &'static str {
        "run_decisions"
    }
    fn class(&self) -> ToolClass {
        ToolClass::Cost
    }
    fn description(&self) -> &'static str {
        "Answer the active AI questions of a saved crawl for its pages and images with the configured AI provider. The first call returns a cost estimate and sends nothing. Repeat the same arguments with confirm: true to run it; entries that already have an answer are not sent again. question_set limits the run to some of the active question ids, segment to the URLs of one segment. The crawl must not be running."
    }
    fn input_schema(&self) -> Value {
        with_common_schema(
            json!({
                "crawl_id": {"type":"string"},
                "question_set": {"type":"array","minItems":1,"items":{"type":"string"},"description":"ids of active questions; default: all active questions"},
                "segment": {"type":"string","description":"exact name of a segment of this crawl"},
            }),
            &["crawl_id"],
        )
    }
    fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        reject_unknown(
            &args,
            &[
                "crawl_id",
                "question_set",
                "segment",
                "confirm",
                "limit",
                "cursor",
            ],
        )?;
        let wanted = question_set(&args)?;
        let segment = opt_str(&args, "segment")?;
        let call = Call::open(ctx, &args, "run_decisions", "crawl_id")?;
        let (questions, errors) = active_questions(&call.cfg, &[]);
        if questions.is_empty() {
            return Err(job_error(&call.id, JobError::NoQuestions(errors)));
        }
        let questions = select(questions, &wanted)?;
        let reads_only = args.get("cursor").is_some_and(|c| !c.is_null());
        let urls = scope(&call, &questions, segment, !reads_only)?;
        let mut pages = Vec::new();
        let mut images = None;
        if !reads_only || urls.is_some() {
            pages = os_engine::ai_input::load_pages(&call.path, &call.cfg).map_err(internal)?;
            if questions.iter().any(|q| q.def.subject == Subject::Image) {
                images = Some(
                    os_engine::ai_images::run_images(&call.path, &call.cfg, &pages)
                        .map_err(internal)?,
                );
            }
        }
        if let Some(urls) = &urls {
            if let Some(images) = &mut images {
                // Ein Bild gehört zum Segment, wenn eine seiner Seiten dazugehört.
                images
                    .entries
                    .retain(|i| i.page_ids.iter().any(|id| urls.contains(id)));
            }
            pages.retain(|p| urls.contains(&p.url_id));
        }
        let task = Decisions {
            call: &call,
            questions,
            pages,
            images,
            urls,
        };
        call.drive(&task)
    }
}

/// Fragen-IDs aus `question_set`; ohne Angabe leer.
fn question_set(args: &Value) -> Result<Vec<String>, ToolError> {
    let invalid = || {
        ToolError::InvalidArguments("question_set must be a non-empty list of question ids".into())
    };
    match args.get("question_set") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(ids)) if !ids.is_empty() => ids
            .iter()
            .map(|id| id.as_str().map(str::to_string).ok_or_else(invalid))
            .collect(),
        Some(_) => Err(invalid()),
    }
}

fn select(
    active: Vec<ActiveQuestion>,
    wanted: &[String],
) -> Result<Vec<ActiveQuestion>, ToolError> {
    let known: Vec<&str> = active.iter().map(|q| q.def.id.as_str()).collect();
    let unknown: Vec<&str> = wanted
        .iter()
        .map(String::as_str)
        .filter(|id| !known.contains(id))
        .collect();
    if !unknown.is_empty() {
        return Err(ToolError::InvalidArguments(format!(
            "question_set: {} not active in this crawl. Active questions: {}.",
            unknown.join(", "),
            known.join(", ")
        )));
    }
    Ok(active
        .into_iter()
        .filter(|q| wanted.is_empty() || wanted.contains(&q.def.id))
        .collect())
}

/// URLs des Segments `segment`; `None` ohne Einschränkung. Mit `refresh` wird eine veraltete Zuordnung zuerst neu berechnet,
/// auch für Fragen mit eigenem Segment-Bereich (08 AI-020, Nachtrag 28.11.2026).
fn scope(
    call: &Call<'_>,
    questions: &[ActiveQuestion],
    segment: Option<&str>,
    refresh: bool,
) -> Result<Option<HashSet<i64>>, ToolError> {
    let list = &call.cfg.segments.list;
    let index = segment
        .map(|name| {
            list.iter().position(|s| s.name == name).ok_or_else(|| {
                let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
                ToolError::InvalidArguments(format!(
                    "unknown segment. Segments of this crawl: {}.",
                    if names.is_empty() {
                        "none".into()
                    } else {
                        names.join(", ")
                    }
                ))
            })
        })
        .transpose()?;
    if refresh && (index.is_some() || questions.iter().any(|q| q.def.scope().segment.is_some())) {
        let file = CrawlFile::open(&call.path, OpenMode::ReadWrite).map_err(internal)?;
        os_analyze::segments::refresh_current(&file, &CancelToken::new()).map_err(internal)?;
    }
    let Some(index) = index else {
        return Ok(None);
    };
    let file = CrawlFile::open(&call.path, OpenMode::ReadOnly).map_err(internal)?;
    let analysed = file
        .get_meta("analysis_state")
        .map_err(internal)?
        .as_deref()
        == Some("completed");
    if !analysed
        && os_analyze::segments::pending_segments(&file, &call.cfg)
            .map_err(internal)?
            .contains(&list[index].name)
    {
        return Err(ToolError::InvalidArguments(SEGMENT_AFTER_CRAWL_EN.into()));
    }
    let ids = suggestions::segment_url_ids(file.conn(), index as i64).map_err(internal)?;
    Ok(Some(ids.into_iter().collect()))
}

struct Decisions<'a> {
    call: &'a Call<'a>,
    questions: Vec<ActiveQuestion>,
    pages: Vec<PageAiFields>,
    images: Option<RunImages>,
    urls: Option<HashSet<i64>>,
}

impl Decisions<'_> {
    fn job(&self, questions: Vec<String>) -> DecisionsJob {
        DecisionsJob {
            crawl_path: self.call.path.clone(),
            config: self.call.cfg.clone(),
            questions,
            pages: self.pages.clone(),
            confirmation: JobConfirmation::Confirmed,
            selection: Selection::Open,
        }
    }

    fn ids(&self) -> Vec<String> {
        self.questions.iter().map(|q| q.def.id.clone()).collect()
    }

    /// Datenfluss einer Frage: feste Ausführung oder die Modellwahl ihrer Aufgabe (AI-035).
    fn question_flows(
        &self,
        id: &str,
        env: &RunEnv,
        settings: &AiAppSettings,
    ) -> Vec<TaskDataFlow> {
        let mut cfg: CrawlConfig = self.call.cfg.clone();
        cfg.ai.active_questions.retain(|q| q == id);
        let mut flows = env_flows(env, settings, &profile_question_fields(&cfg));
        flows.extend(routed_question_flows(&cfg, settings, &env.defaults));
        flows
    }
}

impl AiTask for Decisions<'_> {
    fn needs(&self, env: &RunEnv) -> Vec<ModelNeed> {
        question_needs(env, &self.questions)
    }

    fn estimate(&self, env: &RunEnv) -> Result<Estimate, ToolError> {
        let found = estimate_decisions_with(env, &self.job(self.ids()), self.images.as_ref())
            .map_err(|e| job_error(&self.call.id, e))?;
        let mut estimate = Estimate::from(found.tasks);
        if let Some(reload) = found.images.filter(|r| r.images > 0) {
            estimate
                .extra
                .insert("images_to_load".into(), json!(reload.images));
        }
        Ok(estimate)
    }

    fn flows(
        &self,
        env: &RunEnv,
        settings: &AiAppSettings,
    ) -> Result<Vec<TaskDataFlow>, ToolError> {
        Ok(self
            .questions
            .iter()
            .flat_map(|q| self.question_flows(&q.def.id, env, settings))
            .collect())
    }

    fn hold(&self, env: RunEnv, missing: &[ConsentRequest]) -> Result<(), ToolError> {
        let settings = self.call.host.settings().map_err(internal)?;
        let concerned: Vec<String> = self
            .ids()
            .into_iter()
            .filter(|id| {
                self.question_flows(id, &env, &settings).iter().any(|f| {
                    missing
                        .iter()
                        .any(|m| m.row.task == f.task && m.row.provider == f.provider)
                })
            })
            .collect();
        if concerned.is_empty() {
            return Ok(());
        }
        run_decisions_blocking_with(env, self.job(concerned), self.images.clone())
            .map(drop)
            .map_err(|e| job_error(&self.call.id, e))
    }

    fn run(&self, env: RunEnv) -> Result<Map<String, Value>, ToolError> {
        let mut images = self.images.clone();
        if let Some(images) = &mut images {
            let loader = self.call.host.images(&self.call.path, &self.call.cfg);
            images.loader = Some(loader.map_err(internal)?);
        }
        let outcome = run_decisions_blocking_with(env, self.job(self.ids()), images)
            .map_err(|e| job_error(&self.call.id, e))?;
        let statuses: Map<String, Value> = outcome
            .statuses
            .iter()
            .map(|(question, counts)| (question.clone(), count_statuses(counts)))
            .collect();
        let notices: BTreeSet<String> = outcome
            .notices
            .iter()
            .map(|n| match n.question() {
                "" => n.message_en(),
                question => format!("{question}: {}", n.message_en()),
            })
            .collect();
        let Value::Object(summary) = json!({
            "run_id": outcome.run_id,
            "end": format!("{:?}", outcome.end),
            "requests": outcome.requests,
            "statuses": statuses,
            "notices": notices,
            "unsaved_answers": outcome.commit_errors.len(),
        }) else {
            unreachable!("object literal")
        };
        Ok(summary)
    }

    fn results(&self, offset: usize, limit: usize) -> Result<(Vec<Value>, usize), ToolError> {
        let file = CrawlFile::open(&self.call.path, OpenMode::ReadOnly).map_err(internal)?;
        let conn = file.conn();
        let mut rows = Vec::new();
        for q in &self.questions {
            let version = q.def.version.to_string();
            let found = answers::list_for_question(conn, &q.def.id, Some(&version));
            rows.extend(found.map_err(internal)?);
        }
        if let Some(urls) = &self.urls {
            let images: HashSet<i64> = self
                .images
                .iter()
                .flat_map(|i| i.entries.iter().map(|e| e.url_id))
                .collect();
            rows.retain(|r| urls.contains(&r.url_id) || images.contains(&r.url_id));
        }
        let total = rows.len();
        let mut address = conn
            .prepare("SELECT address FROM urls WHERE id = ?1")
            .map_err(internal)?;
        let page = rows
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|r| {
                let url: String = address
                    .query_row([r.url_id], |row| row.get(0))
                    .map_err(internal)?;
                let answer = r
                    .answer_json
                    .as_deref()
                    .and_then(|a| serde_json::from_str::<Value>(a).ok());
                Ok(json!({
                    "url": url,
                    "question": r.question_id,
                    "status": r.status,
                    "answer": answer,
                    "raw_confidence": r.raw_confidence,
                    "source": r.source,
                    "model": r.model,
                }))
            })
            .collect::<Result<_, ToolError>>()?;
        Ok((page, total))
    }
}
