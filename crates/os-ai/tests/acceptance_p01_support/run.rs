//! KI-Läufe der Abnahme P01: Seitentyp-Frage der Fixture-Site über einen eigenen Endpunkt. Seiten, Crawl-Datei und
//! Grundumgebung aus `run_support.rs` (nur Aufbau, kein Soll); Anbieterzustand, Preise und Schlüssel entstehen wie in
//! CLI und MCP aus App-Einstellungen und Schlüsselspeicher.
// acceptance: independent
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use os_ai::catalog::PriceTable;
use os_ai::custom::{is_custom, CustomSetup};
use os_ai::decisions::exec::Selection;
use os_ai::decisions::routing::RoutingPolicy;
use os_ai::keys::AiKeyStore;
use os_ai::run::env::with_custom_prices;
use os_ai::run::{run_decisions, JobConfirmation, JobOutcome, RunEnv, TablePrices};
use os_fetch::MemorySecretStore;
use os_model::ai::hook::PageAiFields;
use os_model::config::{AiAppSettings, AiPolicy, CustomEndpoint, ModelChoice, TaskModelConfig};
use os_model::CrawlConfig;
use os_store::ai::requests::LoggedRequest;

use crate::p01::*;
use crate::rs::{self, *};

pub const QUESTION: &str = "t-page-type";

/// Modellwahl der Decision-Fragen.
pub fn choice(provider: &str, model: &str) -> TaskModelConfig {
    TaskModelConfig {
        model: Some(ModelChoice {
            provider: provider.into(),
            model: model.into(),
            endpoint: "chat-completions".into(),
        }),
        ..Default::default()
    }
}

/// Schlüsselspeicher im Speicher ohne Umgebungsvariablen.
pub fn key_store() -> Arc<AiKeyStore> {
    Arc::new(AiKeyStore::with_env(
        Arc::new(MemorySecretStore::new()),
        Arc::new(|_: &str| None),
    ))
}

pub struct Bench {
    pub mock: Mock,
    pub dir: TempDir,
    pub path: PathBuf,
    pub pages: Vec<PageAiFields>,
    pub config: CrawlConfig,
    pub settings: AiAppSettings,
    pub keys: Arc<AiKeyStore>,
    pub resolver: Arc<TestResolver>,
}

impl Bench {
    /// Crawl-Datei mit den ersten `pages` Seiten im Geltungsbereich (höchstens 22); Modell `m` von `endpoints[0]`.
    pub async fn new(endpoints: Vec<CustomEndpoint>, pages: usize) -> Self {
        let dir = tmp("p01");
        let all: Vec<PageAiFields> = site_pages("site")
            .into_iter()
            .filter(|p| p.indexable && p.status_code == Some(200))
            .take(pages)
            .collect();
        assert_eq!(all.len(), pages, "Seiten im Geltungsbereich");
        let path = crawl_file(&dir.0, &all);
        let mut config = rs::config(&[t_page_type()], 5_000_000);
        config.ai.tasks.insert(
            "decision".into(),
            choice(&endpoints[0].provider_id(), &endpoints[0].models[0].name),
        );
        Self {
            mock: Mock::start().await,
            dir,
            path,
            pages: all,
            config,
            settings: AiAppSettings {
                custom_endpoints: endpoints,
                ..AiAppSettings::default()
            },
            keys: key_store(),
            resolver: TestResolver::new(&[]),
        }
    }

    pub fn endpoint(&mut self) -> &mut CustomEndpoint {
        &mut self.settings.custom_endpoints[0]
    }

    /// Hinterlegt Schlüssel und geheimen Header für die aktuelle Adresse des ersten Endpunkts.
    pub fn enter_secrets(&self) {
        self.keys
            .save_custom(
                &self.settings.custom_endpoints[0],
                Some(KEY),
                &secret_headers(),
                true,
            )
            .unwrap();
    }

    /// Umgebung eines Laufs aus dem aktuellen Stand der Einstellungen und Schlüssel; Backoff in Millisekunden.
    pub fn env(&self) -> RunEnv {
        let mut env = rs::env(&self.mock, &[], NO_CONFIRMATION);
        env.providers.custom = CustomSetup {
            endpoints: os_ai::custom::usable(&self.settings)
                .0
                .into_iter()
                .map(|e| (e.clone(), self.keys.resolve_custom(e)))
                .collect(),
            resolver: self.resolver.clone(),
            local_only: false,
        };
        env.provider_states =
            RunEnv::catalog_states(&PriceTable::bundled().unwrap(), &env.providers);
        env.task_settings =
            os_ai::catalog::choice::settings_from_profile(&self.config.ai.tasks).unwrap();
        env.prices = with_custom_prices(Arc::new(TablePrices::load().unwrap()), &self.settings);
        env
    }

    /// Wie [`Bench::env`] unter einer Richtlinie (AI-019).
    pub fn env_with_policy(&self, policy: AiPolicy) -> RunEnv {
        let mut env = self.env();
        env.policy = RoutingPolicy::from_config(&policy);
        env.with_policy()
    }

    pub async fn run_as(
        &self,
        env: &RunEnv,
        selection: Selection,
        confirmation: JobConfirmation,
    ) -> JobOutcome {
        let mut job = job(&self.path, &self.config, &self.pages, confirmation);
        job.selection = selection;
        let outcome = tokio::time::timeout(Duration::from_secs(60), run_decisions(env, job))
            .await
            .expect("der Lauf hängt")
            .expect("KI-Lauf");
        assert_eq!(self.mock.log().len(), 0, "kein fester Anbieter gefragt");
        outcome
    }

    /// Neuer, bestätigter Lauf über die offenen Einträge.
    pub async fn run(&self) -> JobOutcome {
        self.run_as(&self.env(), Selection::Open, JobConfirmation::Confirmed)
            .await
    }

    pub fn statuses(&self) -> BTreeMap<String, u64> {
        counts(&self.path, QUESTION)
    }

    pub fn rows(&self) -> Vec<LoggedRequest> {
        let file = os_store::CrawlFile::open(&self.path, os_store::OpenMode::ReadOnly).unwrap();
        let rows = d01::logged(file.conn());
        assert!(rows.iter().all(|r| is_custom(&r.record.provider)));
        rows
    }

    /// Protokollierte Requests einschließlich der Wiederholungen.
    pub fn logged_requests(&self) -> u64 {
        self.rows()
            .iter()
            .map(|r| 1 + u64::from(r.record.retries))
            .sum()
    }

    pub fn assert_no_secret(&self, what: &str, outcome: &JobOutcome) {
        assert_eq!(leaking_files(&self.dir.0), Vec::<String>::new(), "{what}");
        assert_eq!(leak(&format!("{outcome:?}")), None, "{what}");
        for n in &outcome.notices {
            assert_eq!(leak(&n.message_de()), None, "{what}");
            assert_eq!(leak(&n.message_en()), None, "{what}");
        }
    }
}

pub fn all(status: &str, n: u64) -> BTreeMap<String, u64> {
    BTreeMap::from([(status.to_string(), n)])
}

pub fn of(map: &BTreeMap<String, u64>, status: &str) -> u64 {
    map.get(status).copied().unwrap_or(0)
}
