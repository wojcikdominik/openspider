//! Prompt-Tester (04 INTEG-170): ein Prompt für eine URL des Crawls, über denselben Weg wie ein Lauf ([`Session`]) – Eingabe,
//! Einwilligung, Modellwahl, Reservierung, Cache und Protokoll sind also dieselben.
//!
//! Wie der Fragentester (08 AI-042) reserviert er im Testbudget der Sitzung, das der Aufrufer übergibt, und schreibt eine
//! Protokollzeile (Lauf „Test“) und den Cache in die Crawl-Datei. Ergebnis und Vektor stehen nur in temporären Tabellen.
use std::path::Path;

use os_model::ai::hook::RunImages;
use os_model::ai::prompts::{PromptDef, PromptPageReader, SendEmptyInput};
use os_model::ai::AiStatus;
use os_model::budget::BudgetLedger;
use os_model::CrawlConfig;
use os_store::ai::prompt_results as store;
use os_store::ai::requests::LoggedRequest;
use os_store::ai::{answers, runs};
use os_store::{CrawlFile, OpenMode, StoreError};
use serde_json::Value;

use super::run::{Run, Session};
use crate::decisions::exec::{RunControl, Selection};
use crate::decisions::tester::probe::{self, Exchange};
use crate::decisions::tester::{mask, without_images};
use crate::run::job::Tools;
use crate::run::{JobError, RunEnv};

/// Ein Test.
pub struct PromptTest<'a> {
    pub env: &'a RunEnv,
    /// Testbudget der Sitzung, nicht das Crawl-Budget.
    pub ledger: &'a dyn BudgetLedger,
    pub crawl_path: &'a Path,
    pub config: &'a CrawlConfig,
    pub prompt: &'a PromptDef,
    pub pages: PromptPageReader,
    pub images: Option<&'a RunImages>,
    pub url_id: i64,
    pub control: &'a RunControl,
}

/// Umgang mit einer leeren Eingabe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyInput {
    pub sends: bool,
    /// Einstellung des Prompts, sonst die des Anbieters.
    pub by_prompt: bool,
}

/// Was der Test ergab. `Debug` fehlt absichtlich: Er enthält Seiteninhalt.
#[derive(Clone, PartialEq)]
pub struct PromptTestResult {
    /// Status wie in `<Prompt> Status`; ein Fehler des Anbieters steht dort im Klartext.
    pub status: String,
    /// Texte der Anfrage in der Reihenfolge, in der der Anbieter sie bekommt; leer, wenn nichts zu senden war.
    pub input: Vec<String>,
    /// Bei leerer Eingabe: ob der Prompt hinausgeht und welche Einstellung das bestimmt (INTEG-190).
    pub empty: Option<EmptyInput>,
    /// Gesendeter System-Prompt; leer = keiner.
    pub system: String,
    /// Die Inhaltsbegrenzung hat etwas abgeschnitten (INTEG-172).
    pub truncated: bool,
    /// Antwort wie in der Ergebnisspalte; bei Embeddings die Dimension.
    pub answer: Option<Value>,
    /// Gesendete Requests mit Antwort; Bilddaten und Geheimnisse sind ersetzt.
    pub exchanges: Vec<Exchange>,
    pub requests: Vec<LoggedRequest>,
}

/// Testet den Prompt. Ein Fehler des Anbieters ist der Status, kein `Err`.
pub async fn run(job: &PromptTest<'_>) -> Result<PromptTestResult, StoreError> {
    let env = job.env;
    let file = CrawlFile::open(job.crawl_path, OpenMode::ReadWrite)?;
    let conn = file.conn();
    runs::shadow_prompt_results(conn)?;
    let tools = Tools::new(env);
    let prompts = std::slice::from_ref(job.prompt);
    let session = Session::new(
        env,
        &tools,
        job.crawl_path,
        job.config,
        job.pages.clone(),
        prompts,
    )
    .with_images(job.images);
    let Some(planned) = session.prompts.first() else {
        return Err(StoreError::InvalidInput(
            "Kategorie des Prompts unbekannt".into(),
        ));
    };
    let (input, parts) = session.single_input(job.url_id)?;
    let mut out = PromptTestResult {
        status: String::new(),
        input: parts,
        empty: None,
        system: String::new(),
        truncated: false,
        answer: None,
        exchanges: Vec::new(),
        requests: Vec::new(),
    };
    let empty = match &input {
        Ok(input) => input.empty,
        Err(status) => *status == AiStatus::SkippedEmptyInput,
    };
    out.empty = empty.then(|| EmptyInput {
        sends: planned.send_empty,
        by_prompt: job.prompt.send_empty_input != SendEmptyInput::Inherit,
    });
    let input = match input {
        Ok(input) => input,
        Err(status) => {
            out.status = status.to_string();
            return Ok(out);
        }
    };
    out.system = input.system.clone();
    out.truncated = input.truncated;
    let budget = job.ledger.snapshot().ok().and_then(|s| s.remaining);
    let now = || env.clock.now().to_db();
    let id = &job.prompt.id;
    let run_id = runs::begin_test_run(conn, &now(), id, budget.unwrap_or_default().0)?;
    let run = Run::new(
        conn,
        job.ledger,
        run_id,
        job.control.clone(),
        Selection::Open,
    );
    probe::start();
    let sent = session.single(&run, job.url_id, input).await;
    out.exchanges = probe::take().exchanges;
    let closed = answers::finish_run(conn, run_id, &now());
    sent?;
    closed?;
    if let Some(error) = run.errors.take().pop() {
        return Err(StoreError::InvalidInput(error));
    }
    let provider = &job.prompt.provider;
    let redact = |text: String| tools.adapters.view().redact(provider, text);
    out.input = out.input.into_iter().map(redact).collect();
    for exchange in &mut out.exchanges {
        without_images(&mut exchange.body);
        mask(&mut exchange.body, &redact);
        exchange.reply = exchange.reply.take().map(redact);
    }
    let row = store::get(conn, job.url_id, id, &planned.version)?;
    out.status = row.as_ref().map_or_else(
        // Abbruch, bevor etwas gesendet wurde.
        || AiStatus::Pending.to_string(),
        |r| r.status.clone(),
    );
    out.answer = row.and_then(|r| r.result);
    out.requests = runs::requests_of(conn, run_id)?;
    Ok(out)
}

/// [`run`] auf dem Thread des Aufrufers (der Mitschnitt gilt je Thread). Aufruf aus `spawn_blocking`.
pub fn run_blocking(job: &PromptTest<'_>) -> Result<PromptTestResult, JobError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| JobError::Store(e.to_string()))?
        .block_on(run(job))
        .map_err(JobError::from)
}
