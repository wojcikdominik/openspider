//! Hilfen der Tests zu eigenen Prompts (04 INTEG-162 ff.): Crawl-Datei mit HTML-Seiten, Leser mit festen Angaben, Umgebung gegen den
//! ai-mock. Ohne eigene Tests.
#![allow(dead_code)]
#[path = "custom_support.rs"]
pub mod cs;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cs::rs::{self, d01, Mock, TempDir};
use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::Selection;
use os_ai::provider::Capabilities;
use os_ai::run::{JobConfirmation, RunEnv};
use os_ai::tasks::prompts::run::{run_prompts, PromptsJob, PromptsOutcome};
use os_model::ai::prompts::{PromptNeeds, PromptPage, PromptPageReader, UrlDetail};
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use os_store::ai::prompt_results::{self as store, PromptResult};
use os_store::ai::requests::LoggedRequest;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

pub const MODERATIONS: &str = "/openai/v1/moderations";
pub const EMBEDDINGS: &str = "/openai/v1/embeddings";

/// Seite `id` mit Titel, Seitentext und dem Extraktor `Preis`; leere Werte fehlen.
pub fn page(id: i64, title: &str, text: &str, price: &str) -> PromptPage {
    let mut details = BTreeMap::from([(UrlDetail::Address, address(id))]);
    if !title.is_empty() {
        details.insert(UrlDetail::Title1, title.into());
    }
    PromptPage {
        url_id: id,
        details,
        page_text: Some(text.into()),
        html: Some(format!("<main>{text}</main>")),
        extractions: BTreeMap::from([("Preis".into(), price.into())]),
    }
}

pub fn address(id: i64) -> String {
    format!("http://ai.test:8080/{id}")
}

/// Drei Seiten; die dritte hat keinen Extraktionswert.
pub fn three() -> Vec<PromptPage> {
    vec![
        page(1, "Eins", "Text eins", "10 EUR"),
        page(2, "Zwei", "Text zwei", "20 EUR"),
        page(3, "Drei", "Text drei", ""),
    ]
}

pub fn reader(pages: Vec<PromptPage>) -> PromptPageReader {
    Arc::new(
        move |_: &Path, _: &CrawlConfig, _: &PromptNeeds, ids: &[i64]| {
            Ok(pages
                .iter()
                .filter(|p| ids.contains(&p.url_id))
                .cloned()
                .collect())
        },
    )
}

pub struct Bench {
    pub mock: Mock,
    pub dir: TempDir,
    pub path: PathBuf,
    pub pages: Vec<PromptPage>,
}

impl Bench {
    pub async fn new(pages: Vec<PromptPage>) -> Self {
        let dir = rs::tmp("prompts");
        let items: Vec<_> = pages
            .iter()
            .map(|p| {
                let mut item = d01::text_item(p.url_id, "");
                item.data.url = address(p.url_id);
                item
            })
            .collect();
        let (file, _) = d01::crawl_file(&dir.0, &items);
        file.conn()
            .execute_batch(
                "UPDATE urls SET content_class = 'HTML', status_code = 200;
                 UPDATE ai_runs SET ended_at = '2026-11-26T12:00:00Z';",
            )
            .unwrap();
        drop(file);
        Self {
            mock: Mock::start().await,
            path: dir.0.join("d01.ospider"),
            dir,
            pages,
        }
    }

    /// Umgebung mit OpenAI und Anthropic, Einwilligung erteilt.
    pub fn env(&self) -> RunEnv {
        let mut env = rs::env(&self.mock, &["openai", "anthropic"], rs::NO_CONFIRMATION);
        let text = d01::caps(false, false, false);
        let vectors = Capabilities {
            embeddings: true,
            ..Capabilities::default()
        };
        let extra = [
            ("openai", "gpt-6-luna", "responses", text, None),
            ("openai", "embed", "embeddings", vectors, None),
            ("anthropic", "mock-claude", "messages", text, Some(8192)),
            ("anthropic", "mock-claude-b", "messages", text, Some(4000)),
        ]
        .into_iter()
        .map(|(p, m, e, c, limit)| AvailableModel {
            model: d01::model(p, m, e, c),
            max_output_tokens: limit,
        })
        .collect();
        env.provider_states = d01::providers(&["openai", "anthropic"], extra);
        env
    }

    pub fn job(&self, cfg: &CrawlConfig) -> PromptsJob {
        PromptsJob {
            crawl_path: self.path.clone(),
            config: cfg.clone(),
            only: Vec::new(),
            pages: reader(self.pages.clone()),
            confirmation: JobConfirmation::Confirmed,
            selection: Selection::Open,
        }
    }

    pub async fn run(&self, env: &RunEnv, cfg: &CrawlConfig) -> PromptsOutcome {
        run_prompts(env, &self.job(cfg)).await.unwrap()
    }

    pub fn file(&self) -> CrawlFile {
        CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap()
    }

    pub fn results(&self, cfg: &CrawlConfig, index: usize) -> Vec<PromptResult> {
        let def = serde_json::from_value(cfg.ai.prompts[index].clone()).unwrap();
        store::list(self.file().conn(), &def_id(&def), &store::version_of(&def)).unwrap()
    }

    pub fn statuses(&self, cfg: &CrawlConfig, index: usize) -> Vec<String> {
        let rows = self.results(cfg, index);
        rows.into_iter().map(|r| r.status).collect()
    }

    /// Protokollzeilen mit gesendetem Request.
    pub fn log(&self) -> Vec<LoggedRequest> {
        d01::logged(self.file().conn())
    }
}

fn def_id(def: &os_model::ai::prompts::PromptDef) -> String {
    def.id.clone()
}

/// Prompt an OpenAI; `patch` ersetzt oder ergänzt Felder.
pub fn prompt(id: &str, patch: Value) -> Value {
    let mut p = json!({"id": id, "provider": "openai", "category": "chat", "model": "gpt-6-luna",
        "prompt": "Beschreibe:", "input": {"type": "pageText"}});
    for (k, v) in patch.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

pub fn config(prompts: &[Value]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.prompts = prompts.to_vec();
    cfg.ai.budget.crawl = MicroUsd(5_000_000);
    cfg.extraction.store_html = true;
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Preis".into(),
        ..Default::default()
    });
    cfg
}

pub fn body(r: &os_testsite::mocks::ai::RequestRecord) -> Value {
    serde_json::from_str(&r.body).unwrap()
}
