//! Lauf der Seitenvektoren gegen den ai-mock (04 INTEG-180, INTEG-184, INTEG-185, INTEG-188; 08 AI-008, AI-012, AI-013, AI-018).
#[path = "run_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use os_ai::catalog::{AvailableModel, TaskSettings, TaskType};
use os_ai::decisions::exec::{RunControl, RunEnd, Selection};
use os_ai::embeddings::run::{
    embed_query, estimate_embeddings, run_embeddings, EmbeddingJob, EmbeddingJobError,
    EmbeddingOutcome, QueryError,
};
use os_ai::policy::{ConsentGate, RedactionSettings};
use os_ai::provider::Capabilities;
use os_ai::run::{JobConfirmation, RunEnv};
use os_model::ai::AiStatus;
use os_model::budget::MicroUsd;
use os_model::config::{EmbeddingRule, EmbeddingRuleMode};
use os_model::CrawlConfig;
use os_store::ai::embeddings as store;
use os_store::{CrawlFile, OpenMode};
use support::*;

const PATH: &str = "/openai/v1/embeddings";

/// Seiten einer Crawl-Datei; `None` = Text nicht gespeichert.
type Texts = Arc<Mutex<BTreeMap<i64, Option<String>>>>;

struct Site {
    _dir: TempDir,
    path: PathBuf,
    texts: Texts,
    cfg: CrawlConfig,
}

impl Site {
    fn new(texts: &[&str]) -> Self {
        let dir = tmp("embeddings");
        let items: Vec<_> = (1_i64..)
            .zip(texts)
            .map(|(id, text)| d01::text_item(id, text))
            .collect();
        let (file, _) = d01::crawl_file(&dir.0, &items);
        file.conn()
            .execute(
                "UPDATE urls SET in_tables = 1, content_class = 'HTML', status_code = 200, indexability = 'Indexable'",
                [],
            )
            .unwrap();
        drop(file);
        let path = dir.0.join("d01.ospider");
        let mut cfg = CrawlConfig::default();
        cfg.embeddings.enabled = true;
        cfg.ai.budget.crawl = MicroUsd(1_000_000);
        let texts = (1_i64..)
            .zip(texts.iter().map(|t| Some(t.to_string())))
            .collect();
        Self {
            _dir: dir,
            path,
            texts: Arc::new(Mutex::new(texts)),
            cfg,
        }
    }
    fn job(&self, selection: Selection) -> EmbeddingJob {
        let texts = self.texts.clone();
        EmbeddingJob {
            crawl_path: self.path.clone(),
            config: self.cfg.clone(),
            texts: Arc::new(move |_, _, ids| {
                let texts = texts.lock().unwrap();
                Ok(ids
                    .iter()
                    .map(|id| (*id, texts.get(id).cloned().flatten()))
                    .collect())
            }),
            confirmation: JobConfirmation::Unconfirmed,
            selection,
        }
    }
    async fn run(&self, env: &RunEnv) -> EmbeddingOutcome {
        run_embeddings(env, &self.job(Selection::Open), RunControl::new())
            .await
            .unwrap()
    }
    fn file(&self) -> CrawlFile {
        CrawlFile::open(&self.path, OpenMode::ReadWrite).unwrap()
    }
    fn vectors(&self) -> Vec<(String, u64)> {
        store::sets(self.file().conn())
            .unwrap()
            .into_iter()
            .map(|s| (s.source.model, s.vectors))
            .collect()
    }
    fn status(&self, url_id: i64) -> String {
        self.file()
            .conn()
            .query_row(
                "SELECT v_text FROM url_ext WHERE url_id = ?1 AND key = ?2",
                (url_id, store::STATUS_KEY),
                |r| r.get(0),
            )
            .unwrap()
    }
}

fn embedding_model(id: &str) -> AvailableModel {
    AvailableModel {
        model: d01::model(
            "openai",
            id,
            "embeddings",
            Capabilities {
                embeddings: true,
                ..Capabilities::default()
            },
        ),
        max_output_tokens: None,
    }
}

fn embed_env(mock: &Mock) -> RunEnv {
    let models = ["text-embedding-3-small", "text-embedding-3-large"].map(embedding_model);
    RunEnv {
        provider_states: d01::providers(&["openai"], models.to_vec()),
        ..env(mock, &["openai"], NO_CONFIRMATION)
    }
}

fn with_model(mut env: RunEnv, site: &mut Site, id: &str) -> RunEnv {
    let model = os_model::config::ModelChoice {
        provider: "openai".into(),
        model: id.into(),
        endpoint: "embeddings".into(),
    };
    let task = os_model::config::TaskModelConfig {
        model: Some(model),
        ..Default::default()
    };
    env.task_settings.insert(
        TaskType::Embedding,
        TaskSettings::from_config(&task).unwrap(),
    );
    site.cfg.ai.tasks.insert("embedding".into(), task);
    env
}

fn inputs(mock: &Mock) -> Vec<String> {
    mock.bodies(PATH)
        .iter()
        .flat_map(|b| b["input"].as_array().unwrap().clone())
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

// spec: INTEG-180, AI-008, AI-014
#[tokio::test]
async fn every_page_gets_one_vector_and_a_second_run_sends_nothing() {
    let mock = Mock::start().await;
    let site = Site::new(&["Laufschuhe A", "Laufschuhe B", "Steuerrecht"]);
    let env = embed_env(&mock);
    let first = site.run(&env).await;
    assert_eq!(
        (first.end.clone(), first.requests, first.vectors),
        (RunEnd::Completed, 1, 3)
    );
    assert_eq!(
        inputs(&mock),
        ["Laufschuhe A", "Laufschuhe B", "Steuerrecht"]
    );
    assert_eq!(site.vectors(), [("text-embedding-3-small".to_string(), 3)]);
    assert_eq!(site.status(1), "Success");
    let conn = site.file();
    let (task, cost, tokens): (String, i64, i64) = conn
        .conn()
        .query_row(
            "SELECT task, cost_microusd, input_tokens FROM ai_requests",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(task, "embedding");
    assert!(cost > 0 && tokens > 0);

    let second = site.run(&env).await;
    assert_eq!(
        (second.run_id, second.requests, second.vectors),
        (None, 0, 0)
    );
    assert_eq!(second.estimate.estimate.cached, 3);
    assert_eq!(mock.posts(PATH).len(), 1);
}

// spec: INTEG-180, INTEG-188
#[tokio::test]
async fn changing_the_model_and_back_needs_no_new_request() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins", "Zwei"]);
    let env = embed_env(&mock);
    site.run(&env).await;
    let selected = |site: &Site| {
        store::selected(site.file().conn(), &site.cfg.embedding_choice())
            .unwrap()
            .unwrap()
            .model
    };
    assert_eq!(selected(&site), "text-embedding-3-small");
    let large = with_model(env.clone(), &mut site, "text-embedding-3-large");
    assert_eq!(site.run(&large).await.requests, 1);
    assert_eq!(selected(&site), "text-embedding-3-large");
    assert_eq!(site.vectors().len(), 2);
    site.cfg.ai.tasks.clear();
    assert_eq!(site.run(&env).await.requests, 0);
    assert_eq!(selected(&site), "text-embedding-3-small");
    assert_eq!(mock.posts(PATH).len(), 2);
}

// spec: INTEG-180, INTEG-181
// Nur die geänderte Seite wird neu angefragt; ihr alter Vektor passt nicht mehr zum heutigen Text.
#[tokio::test]
async fn a_changed_text_is_requested_again_and_marks_the_analysis_stale() {
    let mock = Mock::start().await;
    let site = Site::new(&["Eins", "Zwei"]);
    let env = embed_env(&mock);
    site.run(&env).await;
    site.file().set_meta("analysis_stale", "0").unwrap();
    site.texts
        .lock()
        .unwrap()
        .insert(2, Some("Zwei neu".into()));
    let run = site.run(&env).await;
    assert_eq!((run.requests, run.vectors), (1, 1));
    assert_eq!(inputs(&mock).last().unwrap(), "Zwei neu");
    let file = site.file();
    let source = store::selected(file.conn(), "").unwrap().unwrap();
    assert_eq!(
        store::input_hashes(file.conn(), &source).unwrap(),
        store::current_inputs(file.conn()).unwrap()
    );
    assert_eq!(
        file.get_meta("analysis_stale").unwrap().unwrap(),
        "embeddings"
    );
}

// spec: AI-008, INTEG-180
#[tokio::test]
async fn equal_texts_are_sent_once_and_empty_or_missing_texts_never() {
    let mock = Mock::start().await;
    let site = Site::new(&["Gleich", "Gleich", "  \n", "Weg"]);
    site.texts.lock().unwrap().insert(4, None);
    let run = site.run(&embed_env(&mock)).await;
    assert_eq!(inputs(&mock), ["Gleich"]);
    assert_eq!(run.vectors, 2);
    let statuses: Vec<_> = (1..=4).map(|id| site.status(id)).collect();
    assert_eq!(
        statuses,
        [
            "Success",
            "Success (cached)",
            "Skipped (empty input)",
            "Skipped (input unavailable)"
        ]
    );
}

// spec: INTEG-180
// Der mitgelieferte Prompt kürzt auf genau 5.000 Codepoints, auch bei Mehrbyte-Zeichen; kürzere Texte bleiben unverändert.
#[tokio::test]
async fn long_texts_are_cut_to_5000_codepoints() {
    let mock = Mock::start().await;
    let long: String = "Größenmaß ".repeat(1_200);
    let short: String = "kurz ".repeat(600);
    let site = Site::new(&[&long, &short]);
    site.run(&embed_env(&mock)).await;
    let expected: String = long.chars().take(5_000).collect();
    assert_eq!(inputs(&mock), [expected, short]);
    let file = site.file();
    let source = store::selected(file.conn(), "").unwrap().unwrap();
    let sent = |id| {
        store::sent_text(file.conn(), &source, id)
            .unwrap()
            .unwrap()
            .1
            .unwrap()
    };
    assert_eq!((sent(1).chars, sent(1).truncated), (5_000, true));
    assert_eq!((sent(2).chars, sent(2).truncated), (3_000, false));
}

// spec: INTEG-184
#[tokio::test]
async fn excluded_and_non_indexable_pages_are_not_sent() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins", "Zwei", "Drei"]);
    let file = site.file();
    file.conn()
        .execute(
            "UPDATE urls SET indexability = 'Non-Indexable' WHERE id = 1",
            [],
        )
        .unwrap();
    file.conn()
        .execute(
            "UPDATE urls SET address = 'http://ai.test/tag/x' WHERE id = 2",
            [],
        )
        .unwrap();
    drop(file);
    site.cfg.embeddings.rules = vec![EmbeddingRule {
        mode: EmbeddingRuleMode::Exclude,
        regex: "/tag/".into(),
    }];
    let env = embed_env(&mock);
    site.run(&env).await;
    assert_eq!(inputs(&mock), ["Drei"]);
    assert_eq!(site.status(1), "Skipped (scope)");
    site.cfg.embeddings.only_indexable = false;
    site.run(&env).await;
    assert_eq!(inputs(&mock), ["Drei", "Eins"]);
}

// spec: AI-018
#[tokio::test]
async fn without_consent_nothing_is_sent() {
    let mock = Mock::start().await;
    let site = Site::new(&["Eins"]);
    let env = RunEnv {
        consent: ConsentGate::cli(false),
        ..embed_env(&mock)
    };
    let run = site.run(&env).await;
    assert_eq!((run.requests, mock.posts(PATH).len()), (0, 0));
    assert_eq!(site.status(1), "Pending (consent)");
}

// spec: AI-012, AI-013
#[tokio::test]
async fn costs_above_the_threshold_wait_and_the_budget_stops_the_run() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Ein Text mit mehr als einem Token."]);
    let env = RunEnv {
        threshold: MicroUsd(1),
        ..embed_env(&mock)
    };
    let waiting = site.run(&env).await;
    assert_eq!(waiting.end, RunEnd::NeedsConfirmation);
    assert_eq!(site.status(1), "Pending (confirmation)");
    assert_eq!(mock.posts(PATH).len(), 0);

    site.cfg.ai.budget.crawl = MicroUsd(1);
    let file = site.file();
    os_store::ai::budget::save_limits(file.conn(), &site.cfg.ai.budget).unwrap();
    drop(file);
    let mut job = site.job(Selection::Open);
    job.confirmation = JobConfirmation::Confirmed;
    let stopped = run_embeddings(&env, &job, RunControl::new()).await.unwrap();
    assert_eq!((stopped.requests, mock.posts(PATH).len()), (0, 0));
    assert_eq!(site.status(1), "Budget exceeded");
}

// spec: AI-012
// Der Voranschlag nennt dieselben Requests wie der Lauf und schreibt nichts.
#[tokio::test]
async fn the_estimate_matches_the_run_and_writes_nothing() {
    let mock = Mock::start().await;
    let texts: Vec<String> = (0..130).map(|i| format!("Seite Nummer {i}")).collect();
    let site = Site::new(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    let env = embed_env(&mock);
    let before = std::fs::read(&site.path).unwrap();
    let estimate = estimate_embeddings(&env, &site.job(Selection::Open)).unwrap();
    assert_eq!(std::fs::read(&site.path).unwrap(), before);
    assert_eq!(mock.posts(PATH).len(), 0);
    assert_eq!((estimate.requests, estimate.estimate.items), (3, 130));
    assert_eq!(estimate.reasoning, None);
    let run = site.run(&env).await;
    assert_eq!(run.requests, 3);
    let sizes: Vec<_> = mock
        .bodies(PATH)
        .iter()
        .map(|b| b["input"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, [64, 64, 2]);
}

// spec: INTEG-180, AI-020
// Ein Fehler betrifft nur seine Seiten; „Fehlgeschlagene neu anfordern“ sendet genau diese.
#[tokio::test]
async fn failed_pages_are_requested_again_only_on_demand() {
    let mock = Mock::start().await;
    let site = Site::new(&["Eins"]);
    let env = embed_env(&mock);
    scenario(&mock, "openai", "context-length", 1).await;
    site.run(&env).await;
    assert!(site.status(1).starts_with("Error: "), "{}", site.status(1));
    let sent = mock.posts(PATH).len();
    assert_eq!(
        site.run(&env).await.requests,
        0,
        "offene Auswahl lässt sie aus"
    );
    assert_eq!(mock.posts(PATH).len(), sent);
    let retry = run_embeddings(&env, &site.job(Selection::Failed), RunControl::new())
        .await
        .unwrap();
    assert_eq!(retry.vectors, 1);
    assert_eq!(site.status(1), "Success");
}

// spec: INTEG-180
#[tokio::test]
async fn an_unknown_prompt_missing_text_or_provider_never_sends() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins"]);
    let env = embed_env(&mock);
    site.cfg.embeddings.source_prompt = Some("eigener".into());
    let error = run_embeddings(&env, &site.job(Selection::Open), RunControl::new())
        .await
        .unwrap_err();
    assert_eq!(error, EmbeddingJobError::UnknownPrompt("eigener".into()));
    site.cfg.embeddings.source_prompt = None;
    site.cfg.ai.store_inputs.0 = false;
    let error = run_embeddings(&env, &site.job(Selection::Open), RunControl::new())
        .await
        .unwrap_err();
    assert!(matches!(error, EmbeddingJobError::MissingText(_)));
    site.cfg.ai.store_inputs.0 = true;
    let none = RunEnv {
        provider_states: d01::providers(&[], Vec::new()),
        ..env
    };
    let run = site.run(&none).await;
    assert_eq!((run.requests, run.run_id), (0, None));
    assert_eq!(site.status(1), "Error: Missing API key");
    assert_eq!(mock.posts(PATH).len(), 0);
}

// spec: AI-024
#[tokio::test]
async fn personal_data_is_redacted_before_cutting() {
    let mock = Mock::start().await;
    let mail = "vorname.nachname@example.org";
    let site = Site::new(&[&format!("{}{mail} Ende", "x".repeat(4_990))]);
    let settings = os_model::config::AiAppSettings {
        redact_personal_data: true,
        ..Default::default()
    };
    let env = RunEnv {
        redaction: RedactionSettings::from_app_settings(&settings).unwrap(),
        ..embed_env(&mock)
    };
    site.run(&env).await;
    let sent = inputs(&mock).remove(0);
    assert!(
        !sent.contains("vorname"),
        "Rest der Adresse an der Schnittstelle: {}",
        &sent[4_980..]
    );
}

// spec: INTEG-185, INTEG-188
#[tokio::test]
async fn a_search_query_is_exactly_one_request_with_the_model_of_the_set() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins"]);
    let env = embed_env(&mock);
    let large = with_model(env.clone(), &mut site, "text-embedding-3-large");
    site.run(&large).await;
    let source = store::selected(site.file().conn(), &site.cfg.embedding_choice())
        .unwrap()
        .unwrap();
    site.cfg.ai.tasks.clear();
    let found = embed_query(&env, &site.path, &site.cfg, &source, "Laufschuhe", false)
        .await
        .unwrap();
    assert_eq!(found.vector.len(), source.dimensions as usize);
    let bodies = mock.bodies(PATH);
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[1]["model"], "text-embedding-3-large");
    assert_eq!(logged(&site.path), 2, "die Anfrage steht im Protokoll");

    let strict = RunEnv {
        threshold: MicroUsd(1),
        ..env.clone()
    };
    let error = embed_query(&strict, &site.path, &site.cfg, &source, "Noch eine", false).await;
    assert!(matches!(error, Err(QueryError::NeedsConfirmation(_))));
    let refused = RunEnv {
        consent: ConsentGate::cli(false),
        ..env
    };
    let error = embed_query(&refused, &site.path, &site.cfg, &source, "Noch eine", true).await;
    assert_eq!(error, Err(QueryError::Status(AiStatus::PendingConsent)));
    assert_eq!(mock.posts(PATH).len(), 2);
}

// spec: AI-020
// Nach „Stoppen“ geht nichts mehr hinaus; die Seiten bleiben offen und ein späterer Lauf nimmt sie auf.
#[tokio::test]
async fn a_stopped_run_leaves_the_pages_open() {
    let mock = Mock::start().await;
    let site = Site::new(&["Eins"]);
    let env = embed_env(&mock);
    let control = RunControl::new();
    control.stop();
    let run = run_embeddings(&env, &site.job(Selection::Open), control)
        .await
        .unwrap();
    assert_eq!((run.end, run.requests), (RunEnd::Stopped, 0));
    assert_eq!(site.status(1), "Pending");
    assert_eq!(site.run(&env).await.vectors, 1);
}
