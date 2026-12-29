//! Fragentester (M4-D04, 08 AI-042): Command `ai.testerRun` – eine Frage der Bibliothek gegen bis zu zehn URLs des
//! Crawls oder eine eingefügte Probe, über den Weg Decisions, den Ersatzweg oder beide.
//!
//! Den Lauf macht `os_ai::decisions::tester` mit derselben Umgebung wie ein KI-Lauf ([`super::ai_run::run_env`]); hier
//! stehen Argumente, Auswahl der Elemente, das Testbudget der Sitzung und die Antwort für die Oberfläche. Antworten landen
//! nicht in den Ergebnisspalten; Protokollzeilen (Lauf „Test“) und Cache-Einträge stehen in der Crawl-Datei.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use futures_util::future::BoxFuture;
use os_ai::decisions::exec::{RunControl, RunItem};
use os_ai::decisions::format::{self, QuestionDef, Subject};
use os_ai::decisions::input::{ImageData, SubjectData};
use os_ai::decisions::library;
use os_ai::decisions::tester::{self, TestJob, TestPath, TestResult, DEFAULT_BUDGET, MAX_ITEMS};
use os_analyze::tabs::ai_decisions;
use os_model::ai::hook::RunImages;
use os_model::budget::{BudgetLedger, CrawlBudgetLedger, MicroUsd};
use os_model::CrawlConfig;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, Handler};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::{App, CallCtx, WindowId};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-ai-tester";

/// Status, wenn eine Reservierung nicht mehr in das Testbudget passt.
pub(super) const BUDGET_EXCEEDED: &str = "Budget exceeded";

/// Argumente von `ai.testerRun`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct TesterArgs {
    /// Kennung einer System- oder Benutzerfrage.
    question: String,
    /// Noch nicht gespeicherte Fassung aus dem Fragen-Editor (JSON-Text) statt `question`.
    definition: Option<String>,
    /// Nur mit `definition`: Entwurf für die Einwilligung (AI-018) vormerken, nichts senden.
    prepare: bool,
    /// `decisions`, `fallback` oder beide (Vergleich).
    paths: Vec<String>,
    /// Adressen des Crawls (Seiten bzw. Bilder), höchstens [`MAX_ITEMS`].
    urls: Vec<String>,
    /// Eingefügte Probe statt Adressen.
    sample: Option<Sample>,
    /// Testbudget der Sitzung in Mikro-USD; ohne Angabe bleibt das bisherige.
    budget_micro_usd: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct Sample {
    title: Option<String>,
    meta_description: Option<String>,
    h1: Option<String>,
    text: Option<String>,
    alt: Option<String>,
    image_base64: Option<String>,
}

/// Testbudget der Sitzung, auch für den Prompt-Tester (04 INTEG-170): ein Ledger für die Lebensdauer der App, unabhängig vom Crawl.
pub(super) struct Budget {
    pub(super) ledger: CrawlBudgetLedger,
    limit: Mutex<MicroUsd>,
    exhausted: std::sync::atomic::AtomicBool,
    /// Tests laufen nacheinander.
    pub(super) running: tokio::sync::Mutex<()>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            ledger: CrawlBudgetLedger::new(tester::budget_limits(DEFAULT_BUDGET)),
            limit: Mutex::new(DEFAULT_BUDGET),
            exhausted: false.into(),
            running: tokio::sync::Mutex::default(),
        }
    }
}

impl Budget {
    pub(super) fn set_limit(&self, limit: MicroUsd) {
        let mut current = self.limit.lock().unwrap_or_else(|p| p.into_inner());
        if *current != limit {
            self.ledger.apply_limits(tester::budget_limits(limit));
            if limit > *current {
                self.set_exhausted(false);
            }
            *current = limit;
        }
    }
    pub(super) fn set_exhausted(&self, value: bool) {
        self.exhausted
            .store(value, std::sync::atomic::Ordering::Release);
    }
    pub(super) fn is_exhausted(&self) -> bool {
        self.exhausted.load(std::sync::atomic::Ordering::Acquire)
            || self
                .ledger
                .snapshot()
                .is_ok_and(|s| s.halted || s.remaining == Some(MicroUsd(0)))
    }
    pub(super) fn json(&self) -> Value {
        let limit = self.limit.lock().unwrap_or_else(|p| p.into_inner()).0;
        let spent = self.ledger.snapshot().map_or(0, |s| s.spent.0);
        json!({
            "limitMicroUsd": limit,
            "spentMicroUsd": spent,
            "exhausted": self.is_exhausted(),
        })
    }
}

/// Entwürfe, für die ein Fenster gerade die Einwilligung einholt.
#[derive(Default)]
struct Planned(Mutex<HashMap<WindowId, QuestionDef>>);

/// Merkt den Entwurf des Fensters für die Datenflussübersicht (AI-018) vor bzw. verwirft ihn. Ohne Vormerkung fragte der
/// Dialog nur nach den Feldern der aktiven Fragen, und der Entwurf bliebe auf `Pending (consent)`.
fn plan(app: &App, window: &WindowId, def: Option<QuestionDef>) {
    #[derive(Default)]
    struct Registered(std::sync::OnceLock<()>);
    app.ext::<Registered>().0.get_or_init(|| {
        super::ai_consent::register_window_flow_source(
            app,
            Arc::new(|app: &App, window: &WindowId, cfg: &CrawlConfig| {
                let settings = os_ai::catalog::choice::settings_from_profile(&cfg.ai.tasks).ok();
                let plans = app.ext::<Planned>();
                let plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
                plans
                    .get(window)
                    .map(|def| super::ai_consent::question_fields(cfg, settings.as_ref(), def))
                    .into_iter()
                    .collect()
            }),
        );
    });
    let plans = app.ext::<Planned>();
    let mut plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
    match def {
        Some(def) => plans.insert(window.clone(), def),
        None => plans.remove(window),
    };
}

/// Handler der Commands dieses Moduls.
pub fn handler(name: &str) -> Option<Handler> {
    (name == "ai.testerRun").then_some(tester_run as Handler)
}

fn invalid(key: &str) -> CmdError {
    CmdError::new(ErrorCode::InvalidInput, key)
}

/// Frage der Systembibliothek bzw. des Profils (Systemfragen haben Vorrang wie im Lauf, 08 AI-020 Nachtrag (d)).
fn question(cfg: &CrawlConfig, id: &str) -> Result<QuestionDef, CmdError> {
    let system = library::bundled().map_err(|e| internal("ai tester", e.to_string()))?;
    if let Some(def) = system.into_iter().find(|q| q.id == id) {
        return Ok(def);
    }
    let json = cfg
        .ai
        .questions
        .iter()
        .find(|q| q.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| invalid("err-ai-tester-question"))?;
    format::parse(&json.to_string()).map_err(|e| {
        invalid("err-ai-tester-question").with_detail(
            e.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })
}

/// Eingefügte Probe als Element ohne URL (Kennung 0).
fn sample_item(sample: Sample, image: bool) -> Result<RunItem, CmdError> {
    let text = |v: Option<String>| v.filter(|t| !t.trim().is_empty());
    let bytes = sample
        .image_base64
        .filter(|b| !b.is_empty())
        .map(|b| base64::engine::general_purpose::STANDARD.decode(b))
        .transpose()
        .map_err(|_| invalid("err-ai-tester-sample"))?;
    if image && bytes.is_none() {
        return Err(invalid("err-ai-tester-sample"));
    }
    let data = SubjectData {
        title: text(sample.title),
        meta_description: text(sample.meta_description),
        h1: text(sample.h1).into_iter().collect(),
        page_text: text(sample.text),
        // Leeres Alt-Attribut ist eine Angabe (AI-030); nur Bildfragen lesen es.
        alt: sample.alt,
        image: bytes.map(|bytes| ImageData {
            media_type: None,
            bytes,
        }),
        ..SubjectData::default()
    };
    Ok(RunItem {
        url_id: 0,
        is_image: image,
        content_class: if image { "image" } else { "html" }.into(),
        status_code: Some(200),
        indexable: true,
        data,
        ..RunItem::default()
    })
}

/// Gewählte Adressen des Crawls als Elemente, in der Reihenfolge der Eingabe; Bilder mit ihren Angaben zum Laden.
fn url_items(
    app: &App,
    path: &std::path::Path,
    cfg: &CrawlConfig,
    urls: &[String],
    image: bool,
) -> Result<(Vec<RunItem>, Option<RunImages>), CmdError> {
    let mut pages = os_engine::ai_input::load_pages(path, cfg).map_err(|e| store_error(&e))?;
    let mut images = None;
    let found: Vec<RunItem> = if image {
        let mut all =
            os_engine::ai_images::run_images(path, cfg, &pages).map_err(|e| store_error(&e))?;
        all.entries.retain(|e| urls.contains(&e.url));
        all.loader = Some(crate::session::protection::shared_images(app, path, cfg)?);
        let items = os_ai::run::images::run_items(&all, &Default::default());
        images = Some(all);
        items
    } else {
        pages.retain(|p| urls.contains(&p.url));
        pages.iter().map(os_ai::run::items::run_item).collect()
    };
    let mut items = Vec::new();
    for url in urls {
        // Ein Bild mit mehreren Alt-Texten: das erste Paar.
        let item = found
            .iter()
            .find(|i| i.data.url == *url)
            .ok_or_else(|| invalid("err-ai-tester-url").with_detail(os_fetch::redact::url(url)))?;
        items.push(item.clone());
    }
    Ok((items, images))
}

fn result_json(r: TestResult<Vec<(&'static str, Value)>>) -> Value {
    let sum = |f: fn(&os_store::ai::requests::RequestRecord) -> Option<u64>| {
        r.requests.iter().filter_map(|q| f(&q.record)).sum::<u64>()
    };
    let answer = r.answer.as_ref();
    let mut out = Map::new();
    out.insert("path".into(), json!(r.path.as_str()));
    out.insert("url".into(), json!(r.url));
    out.insert("alt".into(), json!(r.alt));
    out.insert("status".into(), json!(answer.map(|a| &a.status)));
    out.insert(
        "source".into(),
        json!(answer.and_then(|a| a.source.as_ref())),
    );
    out.insert("model".into(), json!(answer.and_then(|a| a.model.as_ref())));
    out.insert("input".into(), json!(r.capture.input));
    out.insert(
        "exchanges".into(),
        r.capture
            .exchanges
            .iter()
            .map(|e| json!({"body": e.body, "reply": e.reply}))
            .collect(),
    );
    out.insert(
        "columns".into(),
        r.derived
            .into_iter()
            .map(|(column, value)| json!({"column": column, "value": value}))
            .collect(),
    );
    out.insert(
        "cacheHit".into(),
        json!(!r.requests.is_empty() && r.requests.iter().all(|q| q.record.cache_hit)),
    );
    out.insert("inputTokens".into(), json!(sum(|q| q.input_tokens)));
    out.insert("outputTokens".into(), json!(sum(|q| q.output_tokens)));
    out.insert("costMicroUsd".into(), json!(sum(|q| Some(q.cost.0))));
    out.insert(
        "priceUnknown".into(),
        json!(r
            .requests
            .iter()
            .any(|q| q.record.price_source == os_store::ai::requests::PriceSource::Unpriced)),
    );
    Value::Object(out)
}

/// `ai.testerRun` → Operation; Ergebnis `{question, results, budget}` (`results`: je Element und Weg `path`, `url`, `alt`,
/// `status`, `source`, `model`, `input`, `exchanges` (`body`, `reply`), `columns`, `cacheHit`, `inputTokens`,
/// `outputTokens`, `costMicroUsd`, `priceUnknown`; `budget`: `limitMicroUsd`, `spentMicroUsd`, `exhausted`). Ohne Frage
/// liefert die Operation nur den Stand des Testbudgets. `definition` testet den Entwurf des Fragen-Editors; mit `prepare`
/// wird er nur für die Einwilligung vorgemerkt, jeder andere Aufruf des Fensters verwirft die Vormerkung.
fn tester_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        super::ai_run::preview_required(app)?;
        let args: TesterArgs = parse_args(args)?;
        let budget = app.ext::<Budget>();
        if let Some(limit) = args.budget_micro_usd {
            budget.set_limit(MicroUsd(limit));
        }
        plan(app, &ctx.window, None);
        let budget_only = args.question.is_empty() && args.definition.is_none();
        let report = |budget: Arc<Budget>| {
            let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
                Box::pin(async move { Ok(json!({"results": [], "budget": budget.json()})) })
            });
            to_json(&handle)
        };
        if budget_only {
            return report(budget);
        }
        let s = app
            .sessions()
            .current(&ctx.window)
            .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))?;
        super::ai_run::guard_ai_action(app, &s).await?;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
        }
        let mut cfg = (*s.config).clone();
        let (question, draft) = match &args.definition {
            Some(text) => super::ai_questions::draft(&cfg.ai.questions, text)?,
            None => (question(&cfg, &args.question)?, false),
        };
        if args.prepare {
            plan(app, &ctx.window, Some(question));
            return report(budget);
        }
        if draft {
            // Die Spaltenwerte lesen Name, Typ und Schwellwerte aus dem Profil: dort steht für den Test der Entwurf.
            let id = Some(question.id.as_str());
            cfg.ai
                .questions
                .retain(|q| q.get("id").and_then(Value::as_str) != id);
            cfg.ai.questions.push(
                serde_json::to_value(&question)
                    .map_err(|e| internal("ai tester", e.to_string()))?,
            );
        }
        let paths: Vec<TestPath> = args
            .paths
            .iter()
            .map(|p| TestPath::parse(p))
            .collect::<Option<_>>()
            .filter(|p: &Vec<_>| !p.is_empty() && p.len() <= 2)
            .ok_or_else(|| invalid("err-ai-tester-path"))?;
        let mut urls: Vec<String> = Vec::new();
        for url in args.urls.iter().map(|u| u.trim()).filter(|u| !u.is_empty()) {
            if !urls.iter().any(|u| u == url) {
                urls.push(url.to_string());
            }
        }
        if args.sample.is_none() && (urls.is_empty() || urls.len() > MAX_ITEMS) {
            return Err(invalid("err-ai-tester-count").with_arg("max", MAX_ITEMS.to_string()));
        }
        let env = super::ai_run::run_env(app, &cfg).map_err(|e| internal("ai run env", e))?;
        let owned = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let _one = budget.running.lock().await;
                if budget.is_exhausted() {
                    return Err(invalid("err-ai-tester-budget"));
                }
                let control = RunControl::new();
                let abort = control.clone();
                let cancelled = Arc::new(tokio::sync::Notify::new());
                let notify = cancelled.clone();
                let _cancel = token.on_cancel(move || {
                    abort.abort();
                    notify.notify_one();
                });
                let ledger = budget.clone();
                let id = question.id.clone();
                // Erst die Eingabe: Ein ungültiger Test sendet nichts, auch keinen Abruf einer Modellliste.
                let image = question.subject == Subject::Image;
                let (app, path) = (owned.clone(), s.path.clone());
                let (items, images, cfg) = tokio::task::spawn_blocking(move || {
                    let (items, images) = match args.sample {
                        Some(sample) => (vec![sample_item(sample, image)?], None),
                        None => url_items(&app, &path, &cfg, &urls, image)?,
                    };
                    Ok::<_, CmdError>((items, images, cfg))
                })
                .await
                .map_err(|e| internal("ai tester", e.to_string()))??;
                // Einen Voranschlag mit Bestätigung hat der Tester nicht, ihn begrenzt das Testbudget (AI-042). Ein erst
                // jetzt bekannter Preis hebt deshalb nichts auf; er gilt schon für die Reservierung.
                let needs = tester::model_needs(&env, &question, &paths);
                let prepared = tokio::select! {
                    prepared = super::ai_models::prepare(&owned, env, &needs, &s.path) => prepared?,
                    _ = cancelled.notified() => {
                        return Err(CmdError::new(ErrorCode::Cancelled, "err-cancelled"));
                    }
                };
                let env = prepared.env;
                let results = tokio::task::spawn_blocking(move || {
                    // Die Verbindung öffnet os-ai wie für jeden KI-Lauf; das SQL der Spaltenwerte steht in os-analyze.
                    let job = TestJob {
                        env: &env,
                        ledger: &ledger.ledger,
                        question: &question,
                        draft,
                        paths: &paths,
                        items: &items,
                        images: images.as_ref(),
                        control: &control,
                    };
                    let results = tester::run_blocking(&job, &s.path, &|conn, url_id| {
                        ai_decisions::answer_values(conn, &cfg, &question.id, url_id)
                    })
                    .map_err(super::ai_run::job_error)?;
                    Ok::<_, CmdError>(results.into_iter().map(result_json).collect::<Vec<_>>())
                })
                .await
                .map_err(|e| internal("ai tester", e.to_string()))??;
                if results.iter().any(|r| r["status"] == BUDGET_EXCEEDED) {
                    budget.set_exhausted(true);
                }
                Ok(json!({"question": id, "results": results, "budget": budget.json()}))
            })
        });
        to_json(&handle)
    })
}
