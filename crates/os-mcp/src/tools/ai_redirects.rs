//! `redirect_mapping` (AGENT-030): Redirect-Mapping (AI-080 bis AI-083) über `os_ai::tasks::redirects`, wie in der App. Das
//! Ergebnis steht in der Crawl-Datei der neuen Website.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use os_ai::catalog::TaskType;
use os_ai::policy::{ConsentRequest, TaskDataFlow};
use os_ai::run::dataflow::{endpoint_of, env_flows, TaskFields};
use os_ai::run::lists::task_need;
use os_ai::run::{ModelNeed, RunEnv};
use os_ai::tasks::redirects::files::Copies;
use os_ai::tasks::redirects::resolve::Hint;
use os_ai::tasks::redirects::run::{
    check_files, config_of, embedding_fields, estimate, run_blocking, stored_settings, view,
    RedirectJob, VectorChooser,
};
use os_ai::tasks::redirects::{question, RedirectSettings, SourceSpec};
use os_analyze::semantic::active_set;
use os_model::config::{AiAppSettings, PAGE_EMBEDDING_MAX_CHARS};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Map, Value};

use super::ai_common::{
    count_statuses, job_error, open_crawl_arg, with_common_schema, AiTask, Call, Estimate,
};
use super::common::{internal, reject_unknown};
use crate::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};

pub struct AiTool;

impl Tool for AiTool {
    fn name(&self) -> &'static str {
        "redirect_mapping"
    }
    fn class(&self) -> ToolClass {
        ToolClass::Cost
    }
    fn description(&self) -> &'static str {
        "Map the pages of an old crawl to the matching pages of a new crawl for a site relaunch: exact path, slug, title and embedding similarity, then confirmation by the configured AI provider. The first call returns a cost estimate and sends nothing. Repeat the same arguments with confirm: true to run it. The mapping is stored in the new crawl; targets set by hand are kept. The new crawl must not be running."
    }
    fn input_schema(&self) -> Value {
        with_common_schema(
            json!({
                "old_crawl": {"type":"string","description":"crawl id of the old site"},
                "new_crawl": {"type":"string","description":"crawl id of the new site"},
            }),
            &["old_crawl", "new_crawl"],
        )
    }
    fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        reject_unknown(
            &args,
            &["old_crawl", "new_crawl", "confirm", "limit", "cursor"],
        )?;
        let old = open_crawl_arg(ctx, &args, "old_crawl")?;
        let old = old.file.path().to_path_buf();
        let call = Call::open(ctx, &args, "redirect_mapping", "new_crawl")?;
        if old == call.path {
            return Err(ToolError::InvalidArguments(
                "old_crawl and new_crawl must be different crawls".into(),
            ));
        }
        let task = Redirects {
            settings: settings(&call.path, old)?,
            copies: copies(),
            call: &call,
        };
        check_files(&task.settings, &task.copies).map_err(internal)?;
        call.drive(&task)
    }
}

/// Gespeicherte Einstellungen des Mappings (Schwellen, Ersatzziele, Host-Umschreibungen) mit der genannten Quelle, sonst die
/// Vorgaben. Filter auf Segmente der Quelle gelten nur für dieselbe Quelle.
fn settings(new: &Path, old: PathBuf) -> Result<RedirectSettings, ToolError> {
    let file = CrawlFile::open(new, OpenMode::ReadOnly).map_err(internal)?;
    let source = SourceSpec::Crawl { path: old };
    let Some(mut settings) = stored_settings(&file).map_err(internal)? else {
        return Ok(RedirectSettings::new(source));
    };
    if settings.source != source {
        settings.source_segment = None;
        settings.source_regex = None;
        settings.source = source;
    }
    settings.target = None;
    Ok(settings)
}

/// Migrierte Kopien älterer Crawl-Dateien, gemeinsam für alle Aufrufe des Prozesses.
fn copies() -> Arc<Copies> {
    static COPIES: OnceLock<Mutex<HashMap<PathBuf, Arc<Copies>>>> = OnceLock::new();
    let dir = os_store::paths::app_paths().cache.join("ai-redirects-mcp");
    let mut known = COPIES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    known
        .entry(dir.clone())
        .or_insert_with(|| Arc::new(Copies::new(dir)))
        .clone()
}

struct Redirects<'a> {
    call: &'a Call<'a>,
    settings: RedirectSettings,
    copies: Arc<Copies>,
}

impl Redirects<'_> {
    fn job(&self) -> RedirectJob {
        RedirectJob {
            crawl_path: self.call.path.clone(),
            config: self.call.cfg.clone(),
            settings: self.settings.clone(),
            loader: Arc::new(|path: &Path| {
                let cfg = config_of(path).map_err(|e| e.to_string())?;
                os_engine::ai_input::load_pages(path, &cfg).map_err(|e| e.to_string())
            }),
            copies: self.copies.clone(),
            vectors: self
                .call
                .cfg
                .embeddings
                .enabled
                .then(|| Arc::new(active_set) as VectorChooser),
            confirmed: true,
            retry_refusals: false,
            without_ai: false,
        }
    }
}

impl AiTask for Redirects<'_> {
    fn needs(&self, env: &RunEnv) -> Vec<ModelNeed> {
        vec![task_need(env, TaskType::RedirectConfirm)]
    }

    fn estimate(&self, env: &RunEnv) -> Result<Estimate, ToolError> {
        estimate(env, &self.job())
            .map(Estimate::from)
            .map_err(|e| job_error(&self.call.id, e))
    }

    fn flows(
        &self,
        env: &RunEnv,
        settings: &AiAppSettings,
    ) -> Result<Vec<TaskDataFlow>, ToolError> {
        let mut flows = env_flows(
            env,
            settings,
            &[TaskFields {
                task: TaskType::RedirectConfirm,
                fields: question().field_set(),
                max_chars: Some(self.settings.excerpt_chars),
            }],
        );
        if self.settings.methods.embedding && self.call.cfg.embeddings.enabled {
            let file = CrawlFile::open(&self.call.path, OpenMode::ReadOnly).map_err(internal)?;
            // Neue Vektoren entstehen mit dem Modell der vorhandenen, nicht mit der Modellwahl der Aufgabe.
            if let Some(set) = active_set(file.conn(), &self.call.cfg).map_err(internal)? {
                let (endpoint, region) = endpoint_of(&set.provider, settings);
                flows.push(TaskDataFlow {
                    task: TaskType::Embedding.as_str().into(),
                    provider: set.provider,
                    model: set.model,
                    endpoint,
                    region,
                    fields: embedding_fields(),
                    max_chars: u32::try_from(PAGE_EMBEDDING_MAX_CHARS).ok(),
                    api: Some("embeddings".into()),
                });
            }
        }
        Ok(flows)
    }

    fn hold(&self, env: RunEnv, _: &[ConsentRequest]) -> Result<(), ToolError> {
        run_blocking(env, self.job())
            .map(drop)
            .map_err(|e| job_error(&self.call.id, e))
    }

    fn run(&self, env: RunEnv) -> Result<Map<String, Value>, ToolError> {
        let outcome = run_blocking(env, self.job()).map_err(|e| job_error(&self.call.id, e))?;
        let mut unconfirmed: BTreeMap<String, u64> = BTreeMap::new();
        for row in self.rows()? {
            if let Some(Hint::Unconfirmed(status)) = row.hint {
                *unconfirmed.entry(status).or_default() += 1;
            }
        }
        let Value::Object(summary) = json!({
            "run_id": outcome.run_id,
            "end": format!("{:?}", outcome.end),
            "requests": outcome.requests,
            "mapping_statuses": outcome.counts,
            "unconfirmed": count_statuses(&unconfirmed),
            "unsaved_answers": outcome.commit_errors.len(),
        }) else {
            unreachable!("object literal")
        };
        Ok(summary)
    }

    fn results(&self, offset: usize, limit: usize) -> Result<(Vec<Value>, usize), ToolError> {
        let rows = self.rows()?;
        let total = rows.len();
        let page = rows
            .iter()
            .skip(offset)
            .take(limit)
            .map(|r| serde_json::to_value(r).map_err(internal))
            .collect::<Result<_, _>>()?;
        Ok((page, total))
    }
}

impl Redirects<'_> {
    fn rows(&self) -> Result<Vec<os_ai::tasks::redirects::resolve::Row>, ToolError> {
        let file = CrawlFile::open(&self.call.path, OpenMode::ReadOnly).map_err(internal)?;
        let stored = view(&file, &self.copies).map_err(internal)?;
        Ok(stored.map(|v| v.rows).unwrap_or_default())
    }
}
