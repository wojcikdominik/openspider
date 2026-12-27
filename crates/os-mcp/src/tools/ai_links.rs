//! `internal_link_suggestions` (AGENT-030): interne Linkvorschläge (AI-090 bis AI-093) über `os_ai::tasks::links`, wie in der
//! App.
use std::path::Path;
use std::sync::Arc;

use os_ai::catalog::TaskType;
use os_ai::policy::{ConsentRequest, TaskDataFlow};
use os_ai::run::dataflow::{env_flows, TaskFields};
use os_ai::run::lists::task_need;
use os_ai::run::{ModelNeed, RunEnv};
use os_ai::tasks::links::run::{
    estimate, fields, run_blocking, segments, LinksError, LinksJob, SearchHooks, VectorChooser,
};
use os_ai::tasks::links::LinkSettings;
use os_model::config::AiAppSettings;
use os_store::ai::link_suggestions as store;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Map, Value};

use super::ai_common::{count_statuses, job_error, with_common_schema, AiTask, Call, Estimate};
use super::common::{internal, opt_str, reject_unknown};
use crate::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};

pub struct AiTool;

impl Tool for AiTool {
    fn name(&self) -> &'static str {
        "internal_link_suggestions"
    }
    fn class(&self) -> ToolClass {
        ToolClass::Cost
    }
    fn description(&self) -> &'static str {
        "Suggest internal links with source sentence and anchor text for pages that few pages link to. Candidates come from the embeddings stored in the crawl, the anchor text from the configured AI provider. The first call returns a cost estimate and sends nothing. Repeat the same arguments with confirm: true to run it. segment limits the target pages to one segment. The crawl must contain embeddings and must not be running."
    }
    fn input_schema(&self) -> Value {
        with_common_schema(
            json!({
                "crawl_id": {"type":"string"},
                "segment": {"type":"string","description":"target pages from this segment; exact name"},
            }),
            &["crawl_id"],
        )
    }
    fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        reject_unknown(
            &args,
            &["crawl_id", "segment", "confirm", "limit", "cursor"],
        )?;
        let segment = opt_str(&args, "segment")?;
        let call = Call::open(ctx, &args, "internal_link_suggestions", "crawl_id")?;
        let file = CrawlFile::open(&call.path, OpenMode::ReadOnly).map_err(internal)?;
        // Gespeicherte Einstellungen wie in der App; eine neuere Version kann Werte schreiben, die diese nicht kennt.
        let mut settings: LinkSettings = store::settings(file.conn())
            .map_err(internal)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        if let Some(name) = segment {
            let known = segments(&file, &call.cfg).map_err(internal)?;
            if !known.iter().any(|k| k == name) {
                return Err(ToolError::InvalidArguments(format!(
                    "unknown segment. Segments of this crawl: {}.",
                    if known.is_empty() {
                        "none".into()
                    } else {
                        known.join(", ")
                    }
                )));
            }
            settings.segment = Some(name.to_string());
        }
        drop(file);
        call.drive(&Links {
            settings,
            call: &call,
        })
    }
}

struct Links<'a> {
    call: &'a Call<'a>,
    settings: LinkSettings,
}

impl Links<'_> {
    fn job(&self) -> LinksJob {
        let (pages, linked) = (self.call.cfg.clone(), self.call.cfg.clone());
        LinksJob {
            crawl_path: self.call.path.clone(),
            config: self.call.cfg.clone(),
            settings: self.settings.clone(),
            loader: Arc::new(move |path: &Path| {
                os_engine::ai_input::load_pages(path, &pages).map_err(|e| e.to_string())
            }),
            linked_text: Arc::new(move |path: &Path, id| {
                os_engine::ai_input::linked_text(path, &linked, id).map_err(|e| e.to_string())
            }),
            vectors: self
                .call
                .cfg
                .embeddings
                .enabled
                .then(|| Arc::new(os_analyze::semantic::active_set) as VectorChooser),
            confirmed: true,
            retry_refusals: false,
            search: SearchHooks::default(),
        }
    }

    fn error(&self, e: LinksError) -> ToolError {
        match e {
            LinksError::NoEmbeddings => ToolError::InvalidArguments(
                "this crawl contains no usable embeddings; compute them in the OpenSpider app first"
                    .into(),
            ),
            LinksError::Settings(detail) => {
                ToolError::InvalidArguments(format!("link suggestion settings: {detail}"))
            }
            LinksError::Job(e) => job_error(&self.call.id, e),
            LinksError::Cancelled => ToolError::InvalidArguments("the AI task was cancelled".into()),
        }
    }
}

impl AiTask for Links<'_> {
    fn needs(&self, env: &RunEnv) -> Vec<ModelNeed> {
        vec![task_need(env, TaskType::LinkAnchor)]
    }

    fn estimate(&self, env: &RunEnv) -> Result<Estimate, ToolError> {
        estimate(env, &self.job())
            .map(Estimate::from)
            .map_err(|e| self.error(e))
    }

    fn flows(
        &self,
        env: &RunEnv,
        settings: &AiAppSettings,
    ) -> Result<Vec<TaskDataFlow>, ToolError> {
        Ok(env_flows(
            env,
            settings,
            &[TaskFields {
                task: TaskType::LinkAnchor,
                fields: fields(),
                max_chars: u32::try_from(self.settings.max_source_chars).ok(),
            }],
        ))
    }

    fn hold(&self, env: RunEnv, _: &[ConsentRequest]) -> Result<(), ToolError> {
        run_blocking(env, self.job())
            .map(drop)
            .map_err(|e| self.error(e))
    }

    fn run(&self, env: RunEnv) -> Result<Map<String, Value>, ToolError> {
        let outcome = run_blocking(env, self.job()).map_err(|e| self.error(e))?;
        let Value::Object(summary) = json!({
            "run_id": outcome.run_id,
            "end": format!("{:?}", outcome.end),
            "requests": outcome.requests,
            "pairs": outcome.pairs,
            "statuses": count_statuses(&outcome.statuses),
            "notices": outcome.notices.iter().map(|n| n.message_en()).collect::<Vec<_>>(),
            "unsaved_answers": outcome.commit_errors.len(),
        }) else {
            unreachable!("object literal")
        };
        Ok(summary)
    }

    /// Wie die Ansicht ohne Filter: alle Vorschläge ab der Mindestpassung.
    fn results(&self, offset: usize, limit: usize) -> Result<(Vec<Value>, usize), ToolError> {
        let file = CrawlFile::open(&self.call.path, OpenMode::ReadOnly).map_err(internal)?;
        let mut rows = store::view(file.conn()).map_err(internal)?;
        rows.retain(|r| !r.low_fit);
        let total = rows.len();
        let page = rows
            .iter()
            .skip(offset)
            .take(limit)
            .map(|r| {
                json!({
                    "source": r.source_address,
                    "target": r.target_address,
                    "anchor": r.anchor,
                    "sentence": r.sentence,
                    "similarity": r.similarity,
                    "fit": r.fit,
                    "source_link_score": r.source_link_score,
                    "target_link_score": r.target_link_score,
                    "target_unique_inlinks": r.target_unique_inlinks,
                    "review": r.review.label(),
                    "model": r.model,
                })
            })
            .collect();
        Ok((page, total))
    }
}
