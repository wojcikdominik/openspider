//! Modelle in Ollamas Cloud (08 AI-006, Nachtrag 28.12.2026): eigener Empfänger, eigene Einwilligung, unbekannter Preis und
//! unter „Nur lokal“ und „EU-Verarbeitung erzwingen“ kein Request. Das Embedding-Modell rechnet wahlweise lokal, in der Cloud
//! laut Name oder in der Cloud laut Modellliste. Alles gegen den ai-mock.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acceptance_d05_support::*;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::{AiPolicy, DefaultOn, ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::CrawlConfig;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const LOCAL: &str = "vektor-lokal";
/// Nur der Tag verrät die Cloud.
const NAMED: &str = "vektor:cloud";
/// Nur die Modellliste verrät die Cloud.
const ALIAS: &str = "vektor-alias";
/// Textmodell in der Cloud.
const TEXT: &str = "text:20b-cloud";
const EMBED: &str = "/ollama/api/embed";
const CHAT: &str = "/ollama/api/chat";

fn models() -> Value {
    json!({"models": [
        {"name": LOCAL, "model": LOCAL, "capabilities": ["embedding"]},
        {"name": NAMED, "model": NAMED, "capabilities": ["embedding"]},
        {"name": ALIAS, "model": ALIAS, "capabilities": ["embedding"],
         "remote_host": "https://gpu.example.com:443", "remote_model": "vektor"},
        {"name": TEXT, "model": TEXT, "capabilities": ["completion"]},
    ]})
}

async fn site(dir: &Path) -> TestSite {
    let page = "<!doctype html><html lang=\"en\"><head><title>Boots</title></head>\
        <body><main><h1>Boots</h1><p>One pair of boots.</p></main></body></html>";
    std::fs::write(
        dir.join("scenario.toml"),
        format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{page}'''\n"
        ),
    )
    .unwrap();
    let options = SiteOptions {
        port: 0,
        log_requests: true,
    };
    TestSite::start_dir_with(dir, options)
        .await
        .expect("Site startet")
}

struct Bench {
    home: Home,
    path: PathBuf,
    mock: Mock,
    _site: TestSite,
    _dir: tempfile::TempDir,
}

/// Gecrawlte Site; das Embedding-Modell ist `model`, eingewilligt ist nur für das lokale Ollama.
async fn bench(model: &str, change: impl FnOnce(&mut CrawlConfig)) -> Bench {
    let site_dir = tempfile::tempdir().unwrap();
    let site = site(site_dir.path()).await;
    let mock = Mock::start().await;
    mock.mock.set_models("ollama", models());

    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let config = AppConfig::new(dir.path());
    let mut settings = app_settings(&mock, Opts::default());
    settings.ai_app.provider_endpoints.insert(
        "ollama".into(),
        ProviderEndpoint {
            base_url: Some(mock.server.base_url("ollama")),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    settings.save(&config.paths.settings).unwrap();
    let store = FileConsentStore::new(config.paths.settings.join(CONSENT_FILE));
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    ConsentGate::with_store(Arc::new(store))
        .unwrap()
        .grant(ConsentKey::new("ollama", "embedding", fields), 1, None)
        .unwrap();

    let mut cfg = profile(&site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.auto_run = DefaultOn(false);
    let choice = TaskModelConfig {
        model: Some(ModelChoice {
            provider: "ollama".into(),
            model: model.into(),
            endpoint: "embeddings".into(),
        }),
        ..TaskModelConfig::default()
    };
    cfg.ai.tasks.insert("embedding".into(), choice);
    cfg.extraction.store_html = true;
    cfg.embeddings.enabled = true;
    change(&mut cfg);

    let app = App::new(config.with_secrets(secrets.clone())).expect("App startet");
    let home = Home { dir, secrets, app };
    home.profile(&cfg);
    crawl_to_end(&home.app, START).await;
    let path = crawl_path(&home.app);
    Bench {
        home,
        path,
        mock,
        _site: site,
        _dir: site_dir,
    }
}

impl Bench {
    async fn connect(&self) {
        let args = json!({"action": "connect", "provider": "ollama"});
        outcome(&self.home.app, "ai.accountsTest", args)
            .await
            .expect("Verbinden");
    }

    /// Embedding-Lauf; das Ergebnis oder der Fehler, jeweils als Text.
    async fn embed(&self) -> String {
        let args = json!({"tasks": ["embedding"], "confirmed": true});
        match outcome(&self.home.app, "ai.semanticRun", args).await {
            Ok(r) => {
                if let Some(op) = r["analysis"]["opId"].as_str() {
                    wait_op(&self.home.app, op).await.expect("Analyse");
                }
                r.to_string()
            }
            Err(e) => format!("{e:?}"),
        }
    }

    fn sent(&self) -> usize {
        self.count(EMBED)
    }

    fn count(&self, path: &str) -> usize {
        self.mock.log().iter().filter(|r| r.path == path).count()
    }

    fn server(&self) -> String {
        self.mock.server.addr().to_string()
    }

    /// Zeile der Datenflusstabelle für die Embeddings und ihr Einwilligungsschlüssel.
    async fn flow(&self) -> (Value, Value) {
        let view = call(&self.home.app, "ai.consentStatus", Value::Null).await;
        let columns = view["columns"].as_array().expect("Spalten").clone();
        let rows = view["rows"].as_array().expect("Zeilen");
        let row = rows
            .iter()
            .find(|r| r["key"]["task"] == "embedding")
            .unwrap_or_else(|| panic!("keine Embeddings: {view}"));
        let cells = columns
            .iter()
            .zip(row["cells"].as_array().unwrap())
            .map(|(c, v)| (c.as_str().unwrap().to_string(), v.clone()))
            .collect();
        (Value::Object(cells), row["key"].clone())
    }

    async fn grant(&self, key: Value) {
        call(&self.home.app, "ai.consentGrant", json!({"grant": [key]})).await;
    }

    async fn log(&self) -> Value {
        call(&self.home.app, "ai.costLog", json!({})).await
    }
}

fn cell<'a>(log: &'a Value, column: &str) -> &'a Value {
    let columns = log["columns"].as_array().unwrap();
    let i = columns.iter().position(|c| c == column).unwrap();
    &log["rows"][0][i]
}

// spec: AI-006 [M4]
// spec: AI-013 [M4]
// spec: AI-018 [M4]
// Die Einwilligung für das lokale Ollama gilt nicht für die Cloud. Danach läuft es mit unbekanntem Preis und wirklichem
// Empfänger, einmal am Namen und einmal nur an der Modellliste erkannt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cloud_model_asks_again_and_logs_an_unknown_price() {
    let _s = serial().await;
    for (model, host) in [(NAMED, None), (ALIAS, Some("gpu.example.com"))] {
        let b = bench(model, |_| {}).await;
        let r = b.embed().await;
        assert_eq!(b.sent(), 0, "{model}: {r}");
        assert!(r.contains("Pending (consent)"), "{model}: {r}");

        b.connect().await;
        let (cells, key) = b.flow().await;
        let provider = match host {
            Some(h) => format!("Ollama Cloud ({h} via {})", b.server()),
            None => format!("Ollama Cloud (via {})", b.server()),
        };
        assert_eq!(cells["Provider"], provider.as_str(), "{cells}");
        assert_eq!(cells["Host"], host.unwrap_or("ollama.com"), "{cells}");
        let training = &cells["Training Use (per provider policy)"];
        assert_eq!(training, "unknown", "{cells}");
        assert_eq!(cells["Stored by Provider"], "unknown", "{cells}");
        b.grant(key).await;

        let r = b.embed().await;
        assert_eq!(b.sent(), 1, "{model}: {r}");
        assert_eq!(
            q_i64(&b.path, "SELECT SUM(cost_microusd) FROM ai_requests"),
            0
        );
        let log = b.log().await;
        assert_eq!(cell(&log, "Provider"), "Ollama Cloud", "{log}");
        assert_eq!(cell(&log, "Cost (USD)"), "", "{log}");
        assert_eq!(cell(&log, "Flags"), "price_unknown", "{log}");
        assert_eq!(log["totals"][0]["provider"], "Ollama Cloud", "{log}");
        assert_eq!(log["totals"][0]["priceUnknown"], 1, "{log}");
    }
}

// spec: AI-006 [M4]
// spec: AI-018 [M4]
// Gegenprobe: Das lokale Modell desselben Servers läuft mit der alten Einwilligung und kostet 0.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_local_model_stays_local_and_free() {
    let _s = serial().await;
    let b = bench(LOCAL, |_| {}).await;
    let r = b.embed().await;
    assert_eq!(b.sent(), 1, "{r}");
    let (cells, key) = b.flow().await;
    assert_eq!(cells["Provider"], "ollama", "{cells}");
    assert_eq!(cells["Host"], b.server().as_str(), "{cells}");
    assert_eq!(key["origin"], Value::Null, "{key}");
    let log = b.log().await;
    assert_eq!(cell(&log, "Provider"), "ollama", "{log}");
    assert_eq!(cell(&log, "Cost (USD)"), "0.000000", "{log}");
    assert_eq!(cell(&log, "Flags"), "", "{log}");
}

// spec: AI-006 [M4]
// spec: AI-013 [M4]
// Budget 0: Das lokale Modell läuft, das Cloud-Modell nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn budget_zero_stops_cloud_models_only() {
    let _s = serial().await;
    for (model, sent) in [(LOCAL, 1), (NAMED, 0), (ALIAS, 0)] {
        let b = bench(model, |cfg| cfg.ai.budget.crawl = MicroUsd(0)).await;
        b.connect().await;
        let (_, key) = b.flow().await;
        b.grant(key).await;
        let r = b.embed().await;
        assert_eq!(b.sent(), sent, "{model}: {r}");
        assert_eq!(r.contains("Budget exceeded"), sent == 0, "{model}: {r}");
    }
}

// spec: AI-019 [M4]
// Unter beiden Richtlinien geht nichts an ein Cloud-Modell, auch nicht mit Einwilligung; das lokale Modell läuft.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn policies_send_nothing_to_cloud_models() {
    let _s = serial().await;
    for policy in [AiPolicy::LocalOnly, AiPolicy::EuOnly] {
        for (model, sent) in [(LOCAL, 1), (NAMED, 0), (ALIAS, 0)] {
            let b = bench(model, |cfg| cfg.ai.policy = policy.clone()).await;
            b.connect().await;
            let (_, key) = b.flow().await;
            b.grant(key).await;
            let r = b.embed().await;
            assert_eq!(b.sent(), sent, "{policy:?} {model}: {r}");
            assert_eq!(
                r.contains("Skipped (policy)"),
                sent == 0,
                "{policy:?} {model}: {r}"
            );
        }
    }
}

// spec: AI-006 [M4]
// spec: AI-011 [M4]
// Modellwahl und Preisliste kennzeichnen Cloud-Modelle; unter „Nur lokal“ sind sie nicht wählbar.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lists_mark_cloud_models() {
    let _s = serial().await;
    for policy in [AiPolicy::Unrestricted, AiPolicy::LocalOnly] {
        let restricted = policy != AiPolicy::Unrestricted;
        let b = bench(LOCAL, |cfg| cfg.ai.policy = policy).await;
        b.connect().await;
        let view = call(&b.home.app, "ai.settingsGet", Value::Null).await;
        let rows = view["tasks"].as_array().unwrap();
        let row = rows.iter().find(|r| r["task"] == "embedding").unwrap();
        for m in row["models"].as_array().unwrap() {
            if m["provider"] != "ollama" {
                continue;
            }
            let cloud = m["model"] != LOCAL;
            assert_eq!(m["cloud"] == true, cloud, "{m}");
            assert_eq!(m["assignable"] == true, !(cloud && restricted), "{m}");
        }
        let accounts = call(&b.home.app, "ai.accountsList", Value::Null).await;
        let listed = accounts["models"].as_array().unwrap().iter();
        let marked: BTreeSet<&str> = listed
            .filter(|m| m["cloud"] == true)
            .map(|m| m["model"].as_str().unwrap())
            .collect();
        assert_eq!(marked, BTreeSet::from([NAMED, ALIAS, TEXT]));
    }
}

// spec: AI-006 [M4]
// spec: AI-018 [M4]
// spec: INTEG-162 [M4]
// Eigene Prompts sind ein eigener Weg: ohne neue Einwilligung kein Request, danach unbekannter Preis; unter „Nur lokal“ keiner.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn own_prompts_follow_the_same_rules() {
    let _s = serial().await;
    let prompt = json!({"id": "ton", "name": "Ton", "provider": "ollama", "category": "chat", "model": TEXT,
        "input": {"type": "pageText"}, "prompt": "Welcher Ton?", "version": "1.0.0"});
    for policy in [AiPolicy::Unrestricted, AiPolicy::LocalOnly] {
        let restricted = policy != AiPolicy::Unrestricted;
        let b = bench(LOCAL, |cfg| {
            cfg.ai.policy = policy;
            cfg.ai.prompts = vec![prompt.clone()];
        })
        .await;
        b.connect().await;
        let args = json!({"confirmed": true});
        let run = outcome(&b.home.app, "ai.promptsRun", args.clone()).await;
        assert_eq!(b.count(CHAT), 0, "{run:?}");

        let view = call(&b.home.app, "ai.consentStatus", Value::Null).await;
        let requests = view["requests"].as_array().unwrap();
        let key = &requests
            .iter()
            .find(|r| r["row"]["key"]["origin"] == "ollama-cloud")
            .unwrap_or_else(|| panic!("{view}"))["row"]["key"];
        b.grant(key.clone()).await;
        let run = outcome(&b.home.app, "ai.promptsRun", args).await;
        assert_eq!(b.count(CHAT), usize::from(!restricted), "{run:?}");
        if !restricted {
            let log = b.log().await;
            assert_eq!(cell(&log, "Provider"), "Ollama Cloud", "{log}");
            assert_eq!(cell(&log, "Cost (USD)"), "", "{log}");
        }
    }
}
