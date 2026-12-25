//! Lauf der Seitenvektoren gegen den ai-mock (04 INTEG-180, INTEG-184, INTEG-185, INTEG-188; 08 AI-008, AI-012, AI-013, AI-018).
#[path = "custom_support.rs"]
mod custom;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use custom::rs::*;
use custom::{base, endpoint, keys, Names};
use os_ai::catalog::{AvailableModel, TaskSettings, TaskType};
use os_ai::decisions::exec::{RunControl, RunEnd, Selection};
use os_ai::embeddings::run::{
    address_changed, embed_query, estimate_embeddings, run_embeddings, sent_fields, EmbeddingJob,
    EmbeddingJobError, EmbeddingOutcome, QueryError,
};
use os_ai::policy::{ConsentBook, ConsentGate, ConsentKey, RedactionSettings};
use os_ai::provider::Capabilities;
use os_ai::run::loss::RunLoss;
use os_ai::run::{JobConfirmation, RunEnv};
use os_model::ai::AiStatus;
use os_model::budget::{BudgetLedger, MicroUsd};
use os_model::config::{CustomBilling, EmbeddingRule, EmbeddingRuleMode};
use os_model::CrawlConfig;
use os_store::ai::embeddings as store;
use os_store::{CrawlFile, OpenMode};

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
            pages: None,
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

fn with_model(env: RunEnv, site: &mut Site, id: &str) -> RunEnv {
    with_choice(env, site, "openai", id)
}

fn with_choice(mut env: RunEnv, site: &mut Site, provider: &str, id: &str) -> RunEnv {
    let model = os_model::config::ModelChoice {
        provider: provider.into(),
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
// Nach dem Crawl gilt die Schwelle für dessen Summe: Was Fragen und Prompts schon kosten, zählt mit.
#[tokio::test]
async fn in_a_crawl_the_threshold_counts_the_earlier_parts() {
    let mock = Mock::start().await;
    let site = Site::new(&["Ein Text mit mehr als einem Token."]);
    let env = RunEnv {
        threshold: MicroUsd(1_000_000),
        ..embed_env(&mock)
    };
    let run = |earlier| {
        let mut job = site.job(Selection::Open);
        let earlier = MicroUsd(earlier);
        job.confirmation = JobConfirmation::UnconfirmedInCrawl { earlier };
        let env = &env;
        async move { run_embeddings(env, &job, RunControl::new()).await.unwrap() }
    };
    assert_eq!(run(1_000_000).await.end, RunEnd::NeedsConfirmation);
    assert_eq!(site.status(1), "Pending (confirmation)");
    assert_eq!(mock.posts(PATH).len(), 0);
    assert_eq!(run(0).await.end, RunEnd::Completed);
    assert_eq!(mock.posts(PATH).len(), 1);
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

const COMPAT: &str = "/compat/v1/embeddings";

/// OpenAI und der eigene Endpunkt `custom:test` mit dem Modell `embed-only`.
fn custom_env(mock: &Mock, billing: CustomBilling) -> RunEnv {
    let model = os_model::config::CustomModel {
        billing: Some(billing),
        ..custom::embedding_model("embed-only")
    };
    let e = endpoint("test", &base(mock, "compat.mock.test"), vec![model]);
    let mut env = custom::env(mock, &["openai"], &[e], &keys(), Names::mock());
    env.provider_states.extend(embed_env(mock).provider_states);
    env
}

// spec: INTEG-180, INTEG-161, INTEG-188
// Modellwahl auf den eigenen Endpunkt: alle Requests gehen dorthin; zurück auf OpenAI gilt der frühere Satz ohne Request.
#[tokio::test]
async fn a_custom_endpoint_gets_the_requests_and_switching_back_needs_none() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins", "Zwei"]);
    let env = custom_env(&mock, CustomBilling::Free);
    let openai = with_model(env.clone(), &mut site, "text-embedding-3-small");
    site.run(&openai).await;
    assert_eq!(mock.posts(PATH).len(), 1);
    let own = with_choice(env, &mut site, "custom:test", "embed-only");
    let run = site.run(&own).await;
    assert_eq!((run.end, run.vectors), (RunEnd::Completed, 2));
    assert_eq!((mock.posts(PATH).len(), mock.posts(COMPAT).len()), (1, 1));
    let file = site.file();
    let source = store::selected(file.conn(), "custom:test/embed-only")
        .unwrap()
        .unwrap();
    assert_eq!(source.provider, "custom:test");
    let found = embed_query(&own, &site.path, &site.cfg, &source, "Laufschuhe", false)
        .await
        .unwrap();
    assert_eq!(found.vector.len(), source.dimensions as usize);
    let back = with_model(openai, &mut site, "text-embedding-3-small");
    assert_eq!(site.run(&back).await.requests, 0);
    assert_eq!((mock.posts(PATH).len(), mock.posts(COMPAT).len()), (1, 2));
}

// spec: AI-013, AI-018
// Ohne Preis fragt jeder Lauf nach, unabhängig von der Schwelle; die Einwilligung gilt nur für die Adresse des Endpunkts.
#[tokio::test]
async fn unpriced_endpoints_always_ask_and_need_consent_for_their_address() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins"]);
    let env = custom_env(&mock, CustomBilling::Unpriced);
    let env = with_choice(env, &mut site, "custom:test", "embed-only");
    let waiting = site.run(&env).await;
    assert_eq!(
        (waiting.end, waiting.requests),
        (RunEnd::NeedsConfirmation, 0)
    );
    let mut job = site.job(Selection::Open);
    job.confirmation = JobConfirmation::Confirmed;

    let gate = ConsentGate::dialog(ConsentBook::new());
    let key = ConsentKey::new("custom:test", "embedding", sent_fields());
    gate.grant(key.clone(), 0, None).unwrap();
    let strict = RunEnv {
        consent: gate.clone(),
        ..env.clone()
    };
    let refused = run_embeddings(&strict, &job, RunControl::new())
        .await
        .unwrap();
    assert_eq!((refused.requests, mock.posts(COMPAT).len()), (0, 0));
    assert_eq!(site.status(1), "Pending (consent)");
    let origin = format!("http://compat.mock.test:{}", mock.addr().port());
    gate.grant(key.with_origin(Some(origin)), 0, None).unwrap();
    let run = run_embeddings(&strict, &job, RunControl::new())
        .await
        .unwrap();
    assert_eq!((run.requests, run.vectors), (1, 1));

    let file = site.file();
    let source = store::selected(file.conn(), "custom:test/embed-only")
        .unwrap()
        .unwrap();
    let error = embed_query(&strict, &site.path, &site.cfg, &source, "Frage", false).await;
    assert_eq!(error, Err(QueryError::NeedsConfirmation(None)));
    assert_eq!(mock.posts(COMPAT).len(), 1);
}

// spec: AI-019
// „Nur lokal“: weder Seiten noch Suchanfragen gehen an einen fremden Anbieter.
#[tokio::test]
async fn a_local_only_policy_blocks_pages_and_queries() {
    let mock = Mock::start().await;
    let site = Site::new(&["Eins"]);
    let env = embed_env(&mock);
    site.run(&env).await;
    let file = site.file();
    let source = store::selected(file.conn(), "").unwrap().unwrap();
    let mut local = env;
    local.policy.local_only = true;
    let local = local.with_policy();
    site.texts.lock().unwrap().insert(1, Some("Neu".into()));
    assert_eq!(site.run(&local).await.requests, 0);
    let error = embed_query(&local, &site.path, &site.cfg, &source, "Frage", true).await;
    assert_eq!(error, Err(QueryError::Status(AiStatus::SkippedPolicy)));
    assert_eq!(mock.posts(PATH).len(), 1);
}

// spec: INTEG-180, INTEG-161
// Neue Adresse desselben Endpunkts: Die Suche vergleicht nicht mit alten Vektoren, der nächste Lauf fordert sie neu an.
#[tokio::test]
async fn a_new_address_of_a_custom_endpoint_makes_the_vectors_outdated() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins", "Zwei"]);
    let env = |host: &str| {
        let e = endpoint(
            "test",
            &base(&mock, host),
            vec![custom::embedding_model("embed-only")],
        );
        custom::env(&mock, &[], &[e], &keys(), Names::mock())
    };
    let first = with_choice(
        env("a.compat.mock.test"),
        &mut site,
        "custom:test",
        "embed-only",
    );
    assert_eq!(site.run(&first).await.vectors, 2);
    assert_eq!(site.run(&first).await.requests, 0);
    let moved = with_choice(
        env("b.compat.mock.test"),
        &mut site,
        "custom:test",
        "embed-only",
    );
    let file = site.file();
    let source = store::selected(file.conn(), "custom:test/embed-only")
        .unwrap()
        .unwrap();
    file.set_meta("analysis_stale", "0").unwrap();
    let error = embed_query(&moved, &site.path, &site.cfg, &source, "Frage", true).await;
    assert_eq!(error, Err(QueryError::Outdated));
    assert_eq!(mock.posts(COMPAT).len(), 1);
    let run = site.run(&moved).await;
    assert_eq!((run.requests, run.vectors), (1, 2));
    assert_eq!(
        file.get_meta("analysis_stale").unwrap().unwrap(),
        "embeddings"
    );
    let found = embed_query(&moved, &site.path, &site.cfg, &source, "Frage", true).await;
    assert!(found.is_ok(), "{found:?}");
}

// spec: INTEG-180
// `gemini-embedding-2` erhält die Aufgabe im Text, für Seite und Anfrage gleich; die Grenze von 5.000 Zeichen gilt dem Seitentext.
#[tokio::test]
async fn gemini_embedding_2_gets_the_task_as_a_prefix() {
    let mock = Mock::start().await;
    let mut site = Site::new(&[&"x".repeat(6_000)]);
    let mut model = embedding_model("gemini-embedding-2");
    model.model.provider = "gemini".into();
    let mut env = RunEnv {
        provider_states: d01::providers(&["gemini"], vec![model]),
        ..env(&mock, &["gemini"], NO_CONFIRMATION)
    };
    env.providers
        .keys
        .insert("gemini".into(), "TEST-E01-gemini".into());
    env.providers
        .base_urls
        .insert("gemini".into(), mock.url("/gemini/v1beta"));
    let env = with_choice(env, &mut site, "gemini", "gemini-embedding-2");
    let estimate = estimate_embeddings(&env, &site.job(Selection::Open)).unwrap();
    let run = site.run(&env).await;
    assert_eq!(run.vectors, 1, "{:?}", run.statuses);
    // 5.000 Zeichen und die 35 des Vorspanns.
    assert_eq!(
        estimate.estimate.est_input_tokens,
        os_ai::cost::tokens::text_tokens(5_035)
    );
    let file = site.file();
    let source = store::selected(file.conn(), "gemini/gemini-embedding-2")
        .unwrap()
        .unwrap();
    embed_query(&env, &site.path, &site.cfg, &source, "Laufschuhe", true)
        .await
        .unwrap();
    let bodies = mock.bodies("/gemini/v1beta/models/gemini-embedding-2:batchEmbedContents");
    let text = |i: usize| bodies[i]["requests"][0]["content"]["parts"][0]["text"].clone();
    let prefix = "task: sentence similarity | query: ";
    assert_eq!(prefix.len(), 35);
    assert_eq!(text(0), format!("{prefix}{}", "x".repeat(5_000)));
    assert_eq!(text(1), format!("{prefix}Laufschuhe"));
    let expected = store::expected_inputs(file.conn(), &source).unwrap();
    assert_eq!(store::input_hashes(file.conn(), &source).unwrap(), expected);
    assert!(expected[&1].contains('+'));
}

// spec: INTEG-180, INTEG-185
// Neue Adresse, Lauf ohne Einwilligung, danach Einwilligung: Die alten Vektoren bleiben veraltet, die Suche sendet nichts. Zurück an
// der alten Adresse gelten sie wieder, ohne eine Anfrage.
#[tokio::test]
async fn a_run_without_consent_does_not_hide_the_new_address() {
    let mock = Mock::start().await;
    let mut site = Site::new(&["Eins", "Zwei"]);
    let env = |host: &str| {
        let e = endpoint(
            "test",
            &base(&mock, host),
            vec![custom::embedding_model("embed-only")],
        );
        custom::env(&mock, &[], &[e], &keys(), Names::mock())
    };
    let mut choose = |host: &str| with_choice(env(host), &mut site, "custom:test", "embed-only");
    let first = choose("a.compat.mock.test");
    let moved = choose("b.compat.mock.test");
    assert_eq!(site.run(&first).await.vectors, 2);
    let refused = RunEnv {
        consent: ConsentGate::dialog(ConsentBook::new()),
        ..moved.clone()
    };
    assert_eq!(site.run(&refused).await.requests, 0);
    assert_eq!(site.status(1), "Pending (consent)");
    let file = site.file();
    let source = store::selected(file.conn(), "custom:test/embed-only")
        .unwrap()
        .unwrap();
    let error = embed_query(&moved, &site.path, &site.cfg, &source, "Frage", true).await;
    assert_eq!(error, Err(QueryError::Outdated));
    assert!(address_changed(&moved, &site.path, &source).unwrap());
    assert_eq!(mock.posts(COMPAT).len(), 1);

    let back = site.run(&first).await;
    assert_eq!((back.requests, back.vectors), (0, 0));
    assert!(!address_changed(&first, &site.path, &source).unwrap());
    let found = embed_query(&first, &site.path, &site.cfg, &source, "Frage", true).await;
    assert!(found.is_ok(), "{found:?}");
}

/// Auftrag, dessen Textleser beim ersten Aufruf (Vorbereiten) antwortet und danach `failures`-mal scheitert.
fn unreadable(site: &Site, failures: usize) -> EmbeddingJob {
    let job = site.job(Selection::Open);
    let (read, calls) = (job.texts.clone(), std::sync::atomic::AtomicUsize::new(0));
    EmbeddingJob {
        texts: Arc::new(move |path, cfg, ids| {
            match calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                n if n >= 1 && n <= failures => Err("database is locked".into()),
                _ => read(path, cfg, ids),
            }
        }),
        ..job
    }
}

// spec: INTEG-180, AI-020
// Direkt nach dem Crawl kann die Datei kurz gesperrt sein: Der Lauf liest die Texte erneut. Bleibt sie gesperrt oder ändert sich ein
// Text im Lauf, nennt das Ergebnis den Grund und die Seiten bleiben offen.
#[tokio::test]
async fn a_bundle_that_cannot_be_read_is_retried_and_never_lost_silently() {
    let mock = Mock::start().await;
    let env = embed_env(&mock);
    let site = Site::new(&["Eins", "Zwei"]);
    let run = run_embeddings(&env, &unreadable(&site, 1), RunControl::new())
        .await
        .unwrap();
    assert_eq!((run.requests, run.vectors), (1, 2));
    assert!(run.commit_errors.is_empty(), "{:?}", run.commit_errors);

    let site = Site::new(&["Drei", "Vier"]);
    let run = run_embeddings(&env, &unreadable(&site, usize::MAX), RunControl::new())
        .await
        .unwrap();
    assert_eq!((run.requests, run.vectors), (0, 0));
    let lost = |run: &os_ai::embeddings::run::EmbeddingOutcome| {
        let text = |l: &RunLoss| (l.message_de(), l.message_en());
        run.commit_errors.iter().map(text).collect::<Vec<_>>()
    };
    let locked = (
        "Texte von 2 Seiten nicht lesbar (die Crawl-Datei war gesperrt)".to_string(),
        "text of 2 pages could not be read (the crawl file was locked)".to_string(),
    );
    assert_eq!(lost(&run), [locked]);
    assert_eq!(run.commit_errors[0].detail(), Some("database is locked"));
    assert_eq!(site.status(1), "Pending");
    assert_eq!(site.run(&env).await.vectors, 2);

    let site = Site::new(&["Fünf"]);
    let job = site.job(Selection::Open);
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let job = EmbeddingJob {
        texts: Arc::new(move |_, _, ids| {
            let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ids
                .iter()
                .map(|id| (*id, Some(format!("Text {n}"))))
                .collect())
        }),
        ..job
    };
    let run = run_embeddings(&env, &job, RunControl::new()).await.unwrap();
    assert_eq!(run.requests, 0);
    let changed = (
        "1 Seite nicht gesendet, weil sich ihr Text während des Laufs geändert hat".to_string(),
        "1 page not sent because its text changed during the run".to_string(),
    );
    assert_eq!(lost(&run), [changed]);
}

// spec: AI-020, INTEG-180
// Klarstellung 23.12.2026: Nach drei nicht gespeicherten Antworten in Folge sendet der Lauf nichts mehr und nennt den Grund; bei vier
// gleichzeitigen Anfragen gehen höchstens die drei schon laufenden zusätzlich hinaus. Die Seiten bleiben offen.
#[tokio::test]
async fn a_run_ends_after_three_answers_the_file_did_not_take() {
    for parallel in [1_usize, 4] {
        let mock = Mock::start().await;
        let texts: Vec<String> = (0..64 * 9).map(|i| format!("Text {i}")).collect();
        let site = Site::new(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        let mut env = embed_env(&mock);
        env.concurrency = parallel;
        for limits in env.limits.providers.values_mut() {
            limits.concurrent_requests = u32::try_from(parallel).unwrap();
        }
        site.file()
            .conn()
            .execute_batch(
                "CREATE TRIGGER full BEFORE INSERT ON ai_requests
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;
                 CREATE TRIGGER full_run BEFORE UPDATE OF ended_at ON ai_runs
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;",
            )
            .unwrap();
        let lost = site.run(&env).await;
        let sent = mock.posts(PATH).len();
        assert!((3..3 + parallel).contains(&sent), "{parallel}: {sent}");
        assert_eq!(format!("{:?}", lost.end), "SaveFailed");
        assert_eq!((lost.vectors, lost.commit_errors.len()), (0, sent));
        assert!(
            lost.notices
                .iter()
                .any(|n| n.message_de().starts_with("Lauf beendet")
                    && n.message_en().starts_with("Run ended")),
            "{:?}",
            lost.notices
        );

        site.file()
            .conn()
            .execute_batch("DROP TRIGGER full; DROP TRIGGER full_run;")
            .unwrap();
        let next = site.run(&env).await;
        assert_eq!((next.end, next.vectors), (RunEnd::Completed, 64 * 9));
    }
}

// spec: AI-013, INTEG-180
// Klarstellung 23.12.2026: Auch nicht gespeicherte Vektoren sind bezahlt und zählen, solange das Budget der Datei offen ist.
#[tokio::test]
async fn unsaved_vectors_count_towards_the_budget() {
    let mock = Mock::start().await;
    let site = Site::new(&["Ein Text mit mehr als einem Token."]);
    let env = embed_env(&mock);
    let file = site.file();
    let open =
        || os_ai::run::job::shared_ledger(&site.path, file.conn(), &site.cfg.ai.budget).unwrap();
    let ledger = open();
    file.conn()
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON ai_requests
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;",
        )
        .unwrap();
    assert_eq!(site.run(&env).await.commit_errors.len(), 1);
    assert_eq!(mock.posts(PATH).len(), 1);
    let now = ledger.snapshot().unwrap();
    assert!(now.spent > MicroUsd(0));
    assert_eq!(now.reserved, MicroUsd(0));
    drop(ledger);
    assert_eq!(open().snapshot().unwrap().spent, MicroUsd(0));
}
