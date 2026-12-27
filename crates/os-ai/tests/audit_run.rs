//! Lauf des Maßnahmenplans (08 AI-106; AI-012, AI-013, AI-015, AI-018) gegen den ai-mock. Antwort `m01-plan` aus
//! `mock-answers.d/m01.json`: andere Reihenfolge, eine erfundene Issue-ID, zwei erfundene Zahlen, ein fehlendes Issue.
#[path = "run_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use os_ai::catalog::{AvailableModel, TaskType};
use os_ai::decisions::exec::RunEnd;
use os_ai::policy::{ConsentBook, ConsentGate};
use os_ai::run::{JobConfirmation, RunEnv};
use os_ai::tasks::audit::run::{estimate_audit, load_plan, run_audit, AuditJob, AuditOutcome};
use os_model::ai::audit::{AuditInput, Effort};
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use support::d01::{self, RESPONSES};
use support::{config, crawl_file, env, tmp, Mock, TempDir, NO_CONFIRMATION};

struct Bench {
    mock: Mock,
    _dir: TempDir,
    path: PathBuf,
    config: CrawlConfig,
}

impl Bench {
    async fn new() -> Self {
        let mock = Mock::start().await;
        let dir = tmp("audit");
        let path = crawl_file(&dir.0, &support::site_pages("site"));
        Self {
            mock,
            _dir: dir,
            path,
            config: config(&[], 5_000_000),
        }
    }

    fn env(&self, threshold: MicroUsd) -> RunEnv {
        let mut env = env(&self.mock, &["openai"], threshold);
        let model = AvailableModel {
            model: d01::model(
                "openai",
                "gpt-6-luna",
                "responses",
                d01::caps(false, false, false),
            ),
            max_output_tokens: None,
        };
        env.provider_states = d01::providers(&["openai"], vec![model]);
        let settings = os_ai::catalog::TaskSettings {
            model: Some(os_ai::catalog::ModelRef::new(
                "openai",
                "gpt-6-luna",
                os_ai::catalog::Endpoint::Responses,
            )),
            ..Default::default()
        };
        env.task_settings = BTreeMap::from([(TaskType::AuditSummary, settings)]);
        env
    }

    fn job(&self, input: AuditInput, confirmation: JobConfirmation) -> AuditJob {
        AuditJob {
            crawl_path: self.path.clone(),
            config: self.config.clone(),
            input,
            confirmation,
        }
    }

    async fn run(&self, env: &RunEnv, input: AuditInput) -> AuditOutcome {
        run_audit(env, &self.job(input, JobConfirmation::Confirmed))
            .await
            .unwrap()
    }

    fn sent(&self) -> usize {
        self.mock.posts(RESPONSES).len()
    }

    fn stored(&self) -> Option<os_model::ai::audit::ActionPlan> {
        load_plan(&CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap()).unwrap()
    }
}

fn input() -> AuditInput {
    let path = d01::repo_root().join("tests/fixtures/ai/audit/input.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

// spec: AI-106, AI-012, AI-015
#[tokio::test]
async fn order_ids_and_numbers_come_from_the_crawl_not_from_the_model() {
    let b = Bench::new().await;
    let env = b.env(NO_CONFIRMATION);
    let estimate = estimate_audit(&env, &b.job(input(), JobConfirmation::Unconfirmed)).unwrap();
    assert_eq!((estimate.requests, b.sent()), (1, 0));
    let outcome = b.run(&env, input()).await;
    assert_eq!(
        (&outcome.end, outcome.requests),
        (&RunEnd::Completed, 1),
        "{outcome:?}"
    );
    assert_eq!(outcome.removed_numbers, 2);
    let plan = outcome.plan.unwrap();
    assert_eq!(b.stored().as_ref(), Some(&plan));
    let ids: Vec<_> = plan.actions.iter().map(|a| a.issue_ids.clone()).collect();
    assert_eq!(
        ids,
        [["page-titles-missing"], ["h1-missing"], ["images-large"]]
    );
    assert!(plan.summary.checked);
    assert!(
        plan.summary.text.contains("[Zahl entfernt]"),
        "{:?}",
        plan.summary
    );
    let [titles, h1, images] = &plan.actions[..] else {
        panic!("{:?}", plan.actions)
    };
    // 37 steht in den Fakten, 85 % nicht.
    assert!(titles.rationale.starts_with("37 Seiten"), "{titles:?}");
    assert!(
        titles.checked && !titles.rationale.contains("85"),
        "{titles:?}"
    );
    assert_eq!(titles.effort, Some(Effort::M));
    assert!(h1.ai && !h1.checked);
    // Ohne Antwort stehen dort die Texte des Issue-Katalogs.
    assert_eq!((images.ai, images.effort), (false, None));
    assert_eq!(images.steps, ["Bilder verkleinern."]);
    let text = serde_json::to_string(&plan).unwrap();
    assert!(!text.contains("4711") && !text.contains("Erfundene"));
    assert_eq!(plan.model, "openai/gpt-6-luna");

    // Protokoll nennt den Eingriff.
    let file = CrawlFile::open(&b.path, OpenMode::ReadOnly).unwrap();
    let note: String = file
        .conn()
        .query_row(
            "SELECT error_message FROM ai_requests WHERE task = 'audit-summary'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(note, "fact check removed 2 numbers");
    drop(file);

    // Der zweite Lauf kommt aus dem Cache.
    let again = b.run(&env, input()).await;
    assert_eq!((again.requests, b.sent()), (0, 1));
    assert_eq!(again.plan.unwrap().actions, plan.actions);
}

// spec: AI-106, AI-017
#[tokio::test]
async fn without_examples_no_address_of_the_crawl_is_sent() {
    let b = Bench::new().await;
    let env = b.env(NO_CONFIRMATION);
    b.run(&env, input()).await;
    let mut silent = input();
    silent.options.examples = false;
    b.run(&env, silent).await;
    let bodies = b.mock.posts(RESPONSES);
    assert_eq!(bodies.len(), 2);
    assert!(bodies[0].body.contains("https://www.example.com/a"));
    assert!(
        !bodies[1].body.contains("example.com"),
        "{}",
        bodies[1].body
    );
}

// spec: AI-106, AI-018, AI-012, AI-013
#[tokio::test]
async fn nothing_is_sent_without_consent_confirmation_or_budget() {
    let b = Bench::new().await;
    let mut env = b.env(NO_CONFIRMATION);
    env.consent = ConsentGate::dialog(ConsentBook::new());
    let outcome = b.run(&env, input()).await;
    assert_eq!((outcome.plan, b.sent()), (None, 0));

    let asks = b.env(MicroUsd(0));
    let outcome = run_audit(&asks, &b.job(input(), JobConfirmation::Unconfirmed))
        .await
        .unwrap();
    assert_eq!((outcome.end, b.sent()), (RunEnd::NeedsConfirmation, 0));

    // Der erste Lauf speichert die Grenzen in der Crawl-Datei, danach gelten diese (`shared_ledger`). Jede Grenze braucht
    // deshalb eine eigene Datei: erst das Budget des Crawls, dann nur das Teilbudget der Aufgabe.
    let whole = config(&[], 1);
    let mut task = config(&[], 5_000_000);
    let part = BTreeMap::from([("audit-summary".to_string(), MicroUsd(1))]);
    task.ai.budget.tasks.insert("ai".into(), part);
    for limited in [whole, task] {
        let mut b = Bench::new().await;
        b.config = limited;
        // Zwei Blöcke: Nach dem ersten Treffer auf die Grenze versucht der Lauf den zweiten nicht mehr zu bezahlen.
        let mut long = input();
        for i in 0..20 {
            let mut issue = long.issues[2].clone();
            issue.id = format!("weiteres-{i}");
            long.issues.push(issue);
        }
        let outcome = b.run(&b.env(NO_CONFIRMATION), long).await;
        assert_eq!((outcome.plan, b.sent()), (None, 0));
        assert_eq!(outcome.requests, 0);
        assert!(
            outcome
                .statuses
                .keys()
                .all(|s| s.starts_with("Budget exceeded")),
            "{:?}",
            outcome.statuses
        );
        assert_eq!(outcome.statuses.values().sum::<u64>(), 2);
        assert_eq!(b.stored(), None);
    }
}

// spec: AI-106, AI-013
// Der erste Block passt nicht ins Budget, der zweite allein schon: Nach der Ablehnung wird trotzdem nichts gesendet.
#[tokio::test]
async fn a_smaller_block_is_not_sent_after_the_budget_rejected_a_larger_one() {
    let template = input().issues[2].clone();
    let issues = |count: usize, text: &str| -> Vec<_> {
        (0..count)
            .map(|i| {
                let mut issue = template.clone();
                issue.id = format!("block-{}-{i}", text.len());
                issue.description = text.into();
                issue
            })
            .collect()
    };
    let with = |issues| AuditInput { issues, ..input() };
    let large = issues(20, &"Text ".repeat(20_000));
    let small = issues(1, "Text");
    let mut both = large.clone();
    both.extend(small.clone());

    // Grenze: der niedrigste Voranschlag des großen Blocks, seine Reservierung liegt darüber.
    let mut b = Bench::new().await;
    let job = b.job(with(large), JobConfirmation::Unconfirmed);
    let limit = estimate_audit(&b.env(NO_CONFIRMATION), &job)
        .unwrap()
        .estimate
        .low
        .unwrap();
    b.config.ai.budget.crawl = limit;
    let outcome = b.run(&b.env(NO_CONFIRMATION), with(both)).await;
    assert_eq!((outcome.plan, outcome.requests, b.sent()), (None, 0, 0));
    assert_eq!(
        outcome.statuses.get("Budget exceeded"),
        Some(&2),
        "{:?}",
        outcome.statuses
    );

    // Gegenprobe: Mit derselben Grenze auf einer frischen Datei geht der kleine Block allein hinaus.
    let mut alone = Bench::new().await;
    alone.config = b.config.clone();
    alone.run(&alone.env(NO_CONFIRMATION), with(small)).await;
    assert_eq!(alone.sent(), 1);
}

// spec: AI-106, AI-020
#[tokio::test]
async fn a_refusal_keeps_the_previous_plan() {
    let b = Bench::new().await;
    let env = b.env(NO_CONFIRMATION);
    let first = b.run(&env, input()).await.plan.unwrap();
    b.mock.scenario("openai", "refusal", 10).await;
    let mut other = input();
    other.options.examples = false;
    let outcome = b.run(&env, other).await;
    assert_eq!(outcome.plan, None);
    assert_eq!(outcome.statuses.get("Refusal"), Some(&1), "{outcome:?}");
    assert_eq!(b.stored(), Some(first));
}
