//! Fragentester (08 AI-042): eine Frage gegen einzelne URLs oder eine eingefügte Probe, über denselben Lauf wie die
//! Decision-Fragen ([`DecisionRun`]) – Eingabe, Routing, Einwilligung, Cache und Protokoll sind also dieselben.
//!
//! Der Test schreibt Protokollzeilen (Lauf „Test“) und Cache-Einträge in die Crawl-Datei, seine Antworten aber nur in
//! temporäre Tabellen der Verbindung ([`os_store::ai::runs::shadow_answers`]). Er reserviert im Ledger des Aufrufers
//! (Testbudget der Sitzung), nicht im Crawl-Budget.
pub mod probe;

use os_model::ai::hook::RunImages;
use os_model::budget::{BudgetLedger, BudgetLimits, MicroUsd};
use os_store::ai::answers::{self, AnswerRow};
use os_store::ai::cache::Connection;
use os_store::ai::requests::LoggedRequest;
use os_store::ai::runs;
use os_store::{CrawlFile, OpenMode, StoreError};
use serde_json::Value;

use super::exec::{ActiveQuestion, Confirmation, DecisionRun, RunControl, RunItem, RunOptions};
use super::format::{QuestionDef, Subject};
use super::routing::{self, RoutingSetting};
use crate::cache::CacheOptions;
use crate::catalog::{Endpoint, ModelRef};
use crate::run::job::Tools;
use crate::run::{lists::task_need, JobError, ModelNeed, RunEnv};
use probe::Capture;

/// Höchstzahl URLs je Test.
pub const MAX_ITEMS: usize = 10;

/// Testbudget je Sitzung (Standard 0,50 USD).
pub const DEFAULT_BUDGET: MicroUsd = MicroUsd(500_000);

/// Kennung der eingebauten Seitentyp-Frage: ihre gespeicherte Antwort ist Eingabe anderer Fragen (AI-032).
const PAGE_TYPE: &str = "page-type";

/// Gewählter Weg eines Tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestPath {
    Decisions,
    Fallback,
}

impl TestPath {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "decisions" => Some(Self::Decisions),
            "fallback" => Some(Self::Fallback),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Decisions => "decisions",
            Self::Fallback => "fallback",
        }
    }
}

/// Grenzen des Testbudgets: ein Betrag, keine Teilbudgets.
pub fn budget_limits(budget: MicroUsd) -> BudgetLimits {
    BudgetLimits {
        crawl: budget,
        ..BudgetLimits::default()
    }
}

/// Ergebnis für ein Element auf einem Weg.
#[derive(Debug, Clone, PartialEq)]
pub struct TestResult<D> {
    pub path: TestPath,
    pub url_id: i64,
    pub url: String,
    pub alt: Option<String>,
    /// `<Q> Status`; `None`, wenn für das Element kein Eintrag entsteht (z. B. fehlende Vorlagenparameter).
    pub answer: Option<AnswerRow>,
    /// Gesendete Eingabe, Request-Körper und Antworten; Bilddaten und Geheimnisse sind ersetzt.
    pub capture: Capture,
    pub requests: Vec<LoggedRequest>,
    /// Vom Aufrufer abgeleitete Spaltenwerte.
    pub derived: D,
}

/// Modelle für den Ersatzweg: die der Aufgabe ohne Decisions API in ihrer Reihenfolge, danach das Decisions-Modell über
/// OpenAI Responses (AI-034 nennt Responses als Ersatzweg), damit der Vergleich auch mit nur einem OpenAI-Schlüssel geht.
/// Hat der Nutzer ein Modell gewählt, zählen nur seine Angaben; auf einen anderen Anbieter wechselt nichts (AI-011).
fn fallback_candidates(env: &RunEnv, question: &QuestionDef) -> Vec<ModelRef> {
    let task = routing::task_of(question);
    let default = env.defaults.get(task);
    let models: Vec<&ModelRef> = match env.task_settings.get(&task) {
        Some(s) if s.model.is_some() => s.model.iter().chain(&s.fallback).collect(),
        _ => default.model.iter().chain(&default.fallback).collect(),
    };
    let (decisions, others): (Vec<_>, Vec<_>) = models
        .into_iter()
        .partition(|m| m.endpoint == Endpoint::Decisions);
    let over_responses = decisions
        .into_iter()
        .map(|m| ModelRef::new(&m.provider, &m.model, Endpoint::Responses));
    others.into_iter().cloned().chain(over_responses).collect()
}

/// Modelllisten, die ein Test braucht (AI-011): im Ersatzweg die für alle Modelle aus [`fallback_candidates`]. Der Weg
/// Decisions nutzt nur OpenAI-Modelle, die der Katalog kennt; für ihn wird keine Liste geladen.
pub fn model_needs(env: &RunEnv, question: &QuestionDef, paths: &[TestPath]) -> Vec<ModelNeed> {
    if !paths.contains(&TestPath::Fallback) {
        return Vec::new();
    }
    vec![ModelNeed {
        candidates: fallback_candidates(env, question),
        ..task_need(env, routing::task_of(question))
    }]
}

/// Ausführungseinstellung zum gewählten Weg: im Ersatzweg das erste nutzbare Modell aus [`fallback_candidates`].
fn setting(env: &RunEnv, question: &QuestionDef, path: TestPath) -> RoutingSetting {
    if path == TestPath::Decisions {
        return RoutingSetting::DecisionsApi;
    }
    let candidates = fallback_candidates(env, question);
    let usable = candidates.iter().find(|m| {
        let setting = RoutingSetting::StructuredOutput {
            model: (*m).clone(),
        };
        routing::route(question, &setting, &env.routing()).is_ok()
    });
    match usable.or(candidates.first()) {
        Some(model) => RoutingSetting::StructuredOutput {
            model: model.clone(),
        },
        // Ohne Kandidaten meldet das Routing „kein geeignetes Modell“.
        None => RoutingSetting::StructuredOutput {
            model: ModelRef::new("", "", Endpoint::Decisions),
        },
    }
}

/// Ersetzt Bilddaten im angezeigten Körper durch ihre Größe.
pub(crate) fn without_images(value: &mut Value) {
    match value {
        Value::String(s) => {
            let data = s
                .strip_prefix("data:image/")
                .and_then(|r| r.split_once(','));
            let base64 = data.map_or(s.as_str(), |(_, b)| b);
            let encoded = base64
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
            if encoded && (data.is_some() || base64.len() >= 1024) {
                *s = format!("[image data, {} base64 characters]", base64.len());
            }
        }
        Value::Array(items) => items.iter_mut().for_each(without_images),
        Value::Object(map) => map.values_mut().for_each(without_images),
        _ => {}
    }
}

/// Ersetzt Geheimnisse des Anbieters in allen Texten des angezeigten Körpers (Seiteninhalt kann sie enthalten).
pub(crate) fn mask(value: &mut Value, redact: &dyn Fn(String) -> String) {
    match value {
        Value::String(s) => *s = redact(std::mem::take(s)),
        Value::Array(items) => items.iter_mut().for_each(|v| mask(v, redact)),
        Value::Object(map) => map.values_mut().for_each(|v| mask(v, redact)),
        _ => {}
    }
}

/// Ein Test: Frage, Wege und Elemente mit der Umgebung eines KI-Laufs.
pub struct TestJob<'a> {
    pub env: &'a RunEnv,
    /// Testbudget der Sitzung, nicht das Crawl-Budget.
    pub ledger: &'a dyn BudgetLedger,
    pub question: &'a QuestionDef,
    /// Die Frage ist ein noch nicht gespeicherter Entwurf: Ihre Cache-Einträge gelten nur für genau diese Fassung.
    pub draft: bool,
    pub paths: &'a [TestPath],
    pub items: &'a [RunItem],
    pub images: Option<&'a RunImages>,
    pub control: &'a RunControl,
}

/// Testet die Frage auf jedem Element über jeden Weg. `conn` ist eine eigene schreibende Verbindung zur Crawl-Datei, deren
/// Antworttabellen dieser Aufruf verdeckt; `derive` liest darauf die Spaltenwerte des Elements. Ein Fehler je Element ist
/// sein Status, kein Abbruch.
pub async fn run<D>(
    job: &TestJob<'_>,
    conn: &Connection,
    derive: &dyn Fn(&Connection, i64) -> Result<D, StoreError>,
) -> Result<Vec<TestResult<D>>, StoreError> {
    let TestJob {
        env,
        ledger,
        question,
        draft,
        paths,
        items,
        images,
        control,
    } = *job;
    let draft = draft.then(|| {
        let json = serde_json::to_value(question).unwrap_or_default();
        crate::cache::params_hash(&json)
    });
    runs::shadow_answers(conn, (question.id != PAGE_TYPE).then_some(PAGE_TYPE))?;
    let budget = ledger
        .snapshot()
        .ok()
        .and_then(|s| s.remaining)
        .unwrap_or_default();
    let now = || env.clock.now();
    let run_id = runs::begin_test_run(conn, &now().to_db(), &question.id, budget.0)?;
    let tools = Tools::new(env);
    let mut out = Vec::new();
    for item in items.iter().take(MAX_ITEMS) {
        for path in paths {
            let questions = [ActiveQuestion {
                def: question.clone(),
                routing: setting(env, question, *path),
            }];
            let provider = routing::route(question, &questions[0].routing, &env.routing())
                .map(|r| r.provider().to_string())
                .unwrap_or_default();
            // Der Geltungsbereich „Segment“ gilt für den Crawl, nicht für eine ausdrücklich gewählte URL.
            let mut item = item.clone();
            item.segments.extend(question.scope().segment);
            let url_id = item.url_id;
            let one = [item];
            let seen = runs::requests_of(conn, run_id)?.len();
            runs::forget_answers(conn, &question.id)?;
            probe::start();
            let report = DecisionRun {
                conn,
                run_id,
                questions: &questions,
                items: &one,
                routing: env.routing(),
                adapters: tools.adapters.view(),
                limiter: &tools.limiter,
                ledger,
                consent: &env.consent,
                switch: env.switch,
                redactor: &tools.redactor,
                prices: &*env.prices,
                control: control.clone(),
                options: RunOptions {
                    concurrency: 1,
                    cache: CacheOptions::default(),
                    // Das Testbudget begrenzt die Kosten; eine Rückfrage je Test gibt es nicht.
                    confirmation: Confirmation::Granted,
                    keep_latches: true,
                    images: images
                        .filter(|_| question.subject == Subject::Image)
                        .map(|i| crate::run::images::image_run(i, true)),
                    // Der Test vergleicht gewählte Wege; die lokale Vorprüfung (AI-057) käme ihnen zuvor.
                    local_language: None,
                    draft: draft.clone(),
                    ..RunOptions::default()
                },
                now: &now,
                owner: None,
                before_commit: None,
            }
            .run()
            .await;
            let mut capture = probe::take();
            report?;
            let redact = |text: String| tools.adapters.view().redact(&provider, text);
            for exchange in &mut capture.exchanges {
                without_images(&mut exchange.body);
                mask(&mut exchange.body, &redact);
                exchange.reply = exchange.reply.take().map(redact);
            }
            let [item] = one;
            out.push(TestResult {
                path: *path,
                url_id,
                url: item.data.url,
                alt: item.data.alt,
                answer: runs::answer_of(conn, url_id, &question.id)?,
                capture,
                requests: runs::requests_of(conn, run_id)?.split_off(seen),
                derived: derive(conn, url_id)?,
            });
        }
    }
    answers::finish_run(conn, run_id, &now().to_db())?;
    Ok(out)
}

/// [`run`] auf einer eigenen Verbindung zur Crawl-Datei und dem Thread des Aufrufers (der Mitschnitt gilt je Thread).
pub fn run_blocking<D>(
    job: &TestJob<'_>,
    path: &std::path::Path,
    derive: &dyn Fn(&Connection, i64) -> Result<D, StoreError>,
) -> Result<Vec<TestResult<D>>, JobError> {
    let store = |e: StoreError| JobError::Store(e.to_string());
    let file = CrawlFile::open(path, OpenMode::ReadWrite).map_err(store)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| JobError::Store(e.to_string()))?
        .block_on(run(job, file.conn(), derive))
        .map_err(store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // spec: AI-042 [M4]
    #[test]
    fn the_shown_body_has_no_image_data_and_no_secret() {
        let mut body = json!({
            "input": [{"text": "Seite mit sk-example-123"},
                      {"image_url": format!("data:image/png;base64,{}", "A".repeat(40))},
                      {"data": "B".repeat(2048)}],
            "model": "m"
        });
        without_images(&mut body);
        mask(&mut body, &|t| t.replace("sk-example-123", "***"));
        assert_eq!(body["input"][0]["text"], "Seite mit ***");
        assert_eq!(
            body["input"][1]["image_url"],
            "[image data, 40 base64 characters]"
        );
        assert_eq!(
            body["input"][2]["data"],
            "[image data, 2048 base64 characters]"
        );
        assert_eq!(body["model"], "m");
    }

    // spec: AI-042 [M4]
    #[test]
    fn nothing_is_captured_outside_a_test() {
        probe::sent(&json!({"a": 1}));
        assert_eq!(probe::take(), Capture::default());
        probe::start();
        probe::sent(&json!({"a": 1}));
        probe::reply(b"{}");
        assert_eq!(probe::take().exchanges.len(), 1);
    }
}
