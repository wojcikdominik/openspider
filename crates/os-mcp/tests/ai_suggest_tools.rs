//! `suggest_metadata` über MCP (10 AGENT-030) auf dem gespeicherten Crawl `tests/fixtures/ai/suggest` gegen den ai-mock.
//! Schlüssel nur erfunden, Schlüsselspeicher im Arbeitsspeicher.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use os_ai::keys::AiKeyStore;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_ai::tasks::suggest::{self as sg, Element, SuggestStore};
use os_ai::PreviewSwitch;
use os_fetch::secrets::MemorySecretStore;
use os_mcp::ai_host::Standalone;
use os_mcp::permissions::DomainPolicy;
use os_mcp::{tools, ToolContext, ToolError, ToolOutput};
use os_model::budget::MicroUsd;
use os_model::config::{
    ModelChoice, ProviderEndpoint, SegmentCondition, SegmentConfig, SegmentGroup, TaskModelConfig,
};
use os_model::{CrawlConfig, SegmentOp, SystemClock};
use os_store::ai::suggestions::{self as store, ElementRecord, ReviewStatus};
use os_store::{CrawlFile, OpenMode};
use os_testsite::fixtures_root;
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

const TOOL: &str = "suggest_metadata";
const BASE: &str = "http://ai.test:8080";
/// Seiten mit einem Titelproblem (`pages.json`: `/a/` bis `/g/`).
const TITLES: u64 = 7;

struct Bench {
    dir: tempfile::TempDir,
    home: tempfile::TempDir,
    mock: AiMock,
    _server: MockServer,
    ctx: Arc<ToolContext>,
    id: String,
}

impl Bench {
    /// Crawl ohne Vorschläge; Seitentexte mit MOCK-ID, wie sie „KI-Eingaben speichern“ ablegt.
    async fn new(change: impl FnOnce(&mut CrawlConfig)) -> Self {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let (dir, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut settings = os_model::settings::AppSettings::default();
        settings.ai_app.preview_enabled = true;
        settings.ai_app.redact_personal_data = false;
        for provider in ["openai", "anthropic", "ollama"] {
            let base = server.base_url(provider);
            settings.ai_app.provider_endpoints.insert(
                provider.into(),
                ProviderEndpoint {
                    timeout_seconds: 20,
                    concurrent_requests: 1,
                    base_url: Some(match provider {
                        "openai" => format!("{base}/v1"),
                        _ => base,
                    }),
                    ..Default::default()
                },
            );
        }
        settings.save(home.path()).unwrap();

        let source = fixtures_root().join("ai/suggest/e2e/suggest.ospider");
        let raw = dir.path().join("raw.ospider");
        std::fs::copy(source, &raw).unwrap();
        let file = CrawlFile::open(&raw, OpenMode::ReadWrite).unwrap();
        let id = file.meta().unwrap().crawl_id.to_string();
        let conn = file.conn();
        conn.execute("DELETE FROM ai_suggestions", []).unwrap();
        let pages = std::fs::read(fixtures_root().join("ai/suggest/pages.json")).unwrap();
        let pages: Value = serde_json::from_slice(&pages).unwrap();
        for (i, page) in pages["pages"].as_array().unwrap().iter().enumerate() {
            let text = |key: &str| page[key].as_str().map(str::to_string);
            let inputs = os_store::ai::inputs::StoredInputs {
                page_text: text("text"),
                html_lang: text("lang"),
                ..Default::default()
            };
            os_store::ai::inputs::write(conn, i as i64 + 1, &inputs).unwrap();
        }
        let mut cfg = file.config().unwrap();
        cfg.ai.enabled = true;
        change(&mut cfg);
        file.set_config(&cfg).unwrap();
        file.checkpoint_and_truncate().unwrap();
        drop(file);
        std::fs::rename(&raw, dir.path().join(format!("{id}.ospider"))).unwrap();
        let ctx = Arc::new(Self::context(dir.path().into(), home.path().into()));
        Self {
            dir,
            home,
            mock,
            _server: server,
            ctx,
            id,
        }
    }

    fn context(crawls: PathBuf, home: PathBuf) -> ToolContext {
        let mut ctx = ToolContext::new(crawls);
        ctx.settings_dir = home.clone();
        let keys = AiKeyStore::with_env(
            Arc::new(MemorySecretStore::new()),
            Arc::new(|name| {
                let known = ["OPENSPIDER_AI_KEY_OPENAI", "OPENSPIDER_AI_KEY_ANTHROPIC"];
                known.contains(&name).then(|| "sk-TEST-C02B".into())
            }),
        );
        ctx.ai_host = Some(Arc::new(
            Standalone::new(home, Arc::new(SystemClock), DomainPolicy::default())
                .with_keys(Arc::new(keys)),
        ));
        ctx
    }

    fn grant(&self, provider: &str, element: Element) {
        self.grant_fields(provider, element, element.fields());
    }

    fn grant_fields(&self, provider: &str, element: Element, fields: FieldSet) {
        let store = FileConsentStore::new(self.home.path().join(CONSENT_FILE));
        let gate = ConsentGate::with_store(Arc::new(store)).unwrap();
        let key = ConsentKey::new(provider, element.task().as_str(), fields);
        gate.grant(key, 1_764_000_000_000, None).unwrap();
    }

    /// Ruft das Werkzeug mit `extra` auf dem Crawl auf.
    async fn call(&self, extra: Value) -> Result<ToolOutput, ToolError> {
        let mut args = json!({"crawl_id": self.id, "element": "title"});
        for (key, value) in extra.as_object().unwrap() {
            args[key] = value.clone();
        }
        let ctx = self.ctx.clone();
        // Wie im Server: Werkzeuge laufen in `spawn_blocking`.
        tokio::task::spawn_blocking(move || {
            let all = tools::all();
            let tool = all.iter().find(|t| t.name() == TOOL).unwrap();
            tool.call(&ctx, args)
        })
        .await
        .unwrap()
    }

    fn sent(&self, method: &str) -> usize {
        let log = self.mock.requests();
        log.iter()
            .filter(|r| r.method == method && !r.path.starts_with("/__mock"))
            .count()
    }

    fn file(&self, mode: OpenMode) -> CrawlFile {
        CrawlFile::open(&self.dir.path().join(format!("{}.ospider", self.id)), mode).unwrap()
    }

    fn records(&self, element: Element) -> BTreeMap<i64, ElementRecord> {
        let file = self.file(OpenMode::ReadOnly);
        let rows = store::load_all(file.conn(), element.id()).unwrap();
        rows.into_iter().map(|r| (r.url_id, r)).collect()
    }

    /// Bezahlte Requests des Crawls in µUSD.
    fn paid(&self) -> i64 {
        let sum = "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests";
        let file = self.file(OpenMode::ReadOnly);
        file.conn().query_row(sum, [], |r| r.get(0)).unwrap()
    }

    fn statuses(&self, element: Element) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for r in self.records(element).values() {
            *out.entry(r.status.clone()).or_default() += 1;
        }
        out
    }
}

fn micro(usd: &Value) -> i64 {
    (usd.as_f64().unwrap() * 1e6).round() as i64
}

fn rows(output: &ToolOutput) -> &Vec<Value> {
    let block = output.untrusted.as_ref().unwrap();
    block["results"].as_array().unwrap()
}

fn model(provider: &str, model: &str, endpoint: &str) -> TaskModelConfig {
    TaskModelConfig {
        model: Some(ModelChoice {
            provider: provider.into(),
            model: model.into(),
            endpoint: endpoint.into(),
        }),
        ..Default::default()
    }
}

// spec: AGENT-030
// spec: AGENT-003
// spec: AI-070 [M4]
// Voranschlag ohne Request und ohne Schreibzugriff, danach der Lauf über dieselben Einträge; Vorschläge bleiben offen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_call_estimates_and_confirm_stores_open_suggestions() {
    let b = Bench::new(|_| ()).await;
    b.grant("openai", Element::Title);
    // Die Fixture enthält schon einen bezahlten Lauf; er zählt für das Budget, nicht für die Kosten dieses Laufs.
    let paid = b.paid();
    let first = b.call(json!({})).await.unwrap();
    let estimate = &first.summary["estimate"];
    assert_eq!(first.summary["confirmation_required"], true);
    assert_eq!(estimate["requests"], TITLES, "{estimate}");
    let amount = |key: &str| estimate[key].as_f64().unwrap();
    assert!(amount("low") > 0.0 && amount("low") <= amount("high"));
    assert!(first.untrusted.is_none());
    assert_eq!(b.mock.requests().len(), 0, "der Voranschlag sendet nichts");
    assert!(b.records(Element::Title).is_empty(), "und schreibt nichts");

    let run = b.call(json!({"confirm": true, "limit": 3})).await.unwrap();
    let summary = &run.summary;
    assert_eq!(summary["end"], "Completed", "{summary}");
    assert_eq!(summary["requests"], b.sent("POST"));
    assert_eq!(
        summary["statuses"],
        json!(b.statuses(Element::Title)),
        "{summary}"
    );
    assert!(summary["cost"].as_f64().unwrap() > 0.0, "{summary}");
    assert_eq!(micro(&summary["cost"]), b.paid() - paid, "{summary}");
    assert_eq!(micro(&summary["budget"]["spent"]), b.paid(), "{summary}");
    assert!(summary["budget"]["remaining"].is_number(), "{summary}");
    // Adressen und Texte stehen nur im nicht vertrauenswürdigen Teil.
    assert!(!summary.to_string().contains("ai.test"), "{summary}");
    assert!(!summary.to_string().contains("Wanderschuhe"), "{summary}");
    assert_eq!((rows(&run).len(), run.total), (3, Some(TITLES)));
    assert_eq!(rows(&run)[0]["url"], format!("{BASE}/a/"));
    assert_eq!(rows(&run)[0]["current"], "Wanderschuhe");
    assert_eq!(
        rows(&run)[0]["suggestions"][0]["text"],
        "Leichte Wanderschuhe für Damen und Herren"
    );
    for r in b.records(Element::Title).values() {
        assert_eq!(r.review, ReviewStatus::Open, "nie automatisch übernommen");
        assert!(r.accepted.is_none() && !r.provisional, "{r:?}");
    }
    let file = b.file(OpenMode::ReadOnly);
    let owner = file.get_meta("owner_pid").unwrap().unwrap_or_default();
    assert_eq!(owner, "", "Besitz frei");

    // Weiterblättern liest nur; ein zweiter Lauf nimmt die Antworten aus dem Cache.
    let sent = b.sent("POST");
    let cursor = json!({"confirm": true, "limit": 500, "cursor": run.next_cursor.unwrap()});
    let rest = b.call(cursor).await.unwrap();
    assert_eq!(rows(&rest).len() as u64, TITLES - 3);
    assert!(rest.next_cursor.is_none());
    let again = b.call(json!({"confirm": true})).await.unwrap();
    assert_eq!(again.summary["requests"], 0, "{}", again.summary);
    assert_eq!(b.sent("POST"), sent);
}

// spec: AGENT-030
// spec: AI-018 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_consent_nothing_is_sent_and_stored_suggestions_stay() {
    let b = Bench::new(|_| ()).await;
    let error = b.call(json!({})).await.unwrap_err();
    assert_eq!(error.code(), "consent_required", "{error}");
    assert!(b.records(Element::Title).is_empty());
    let kept = {
        let mut r = ElementRecord::pending(1, "title");
        r.status = "Valid".into();
        let file = b.file(OpenMode::ReadWrite);
        store::save(file.conn(), &r).unwrap();
        store::load(file.conn(), 1, "title").unwrap().unwrap()
    };
    let error = b.call(json!({"confirm": true})).await.unwrap_err();
    assert_eq!(error.code(), "consent_required", "{error}");
    let text = error.to_string();
    for part in ["openai", "suggest-title", "page_text"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(b.mock.requests().len(), 0);
    assert_eq!(b.records(Element::Title)[&1], kept);
    let want = BTreeMap::from([
        ("Pending (consent)".to_string(), TITLES - 1),
        ("Valid".to_string(), 1),
    ]);
    assert_eq!(b.statuses(Element::Title), want);

    // Die Einwilligung gilt je Element.
    b.grant("openai", Element::MetaDescription);
    let error = b.call(json!({"confirm": true})).await.unwrap_err();
    assert_eq!(error.code(), "consent_required", "{error}");
    assert_eq!(b.mock.requests().len(), 0);
}

// spec: AGENT-030
// spec: UI-004 [M4]
#[test]
fn the_tool_is_offered_only_with_the_switch_on() {
    let offered = |switch| tools::offered(switch).iter().any(|t| t.name() == TOOL);
    assert!(offered(PreviewSwitch::ON));
    assert!(!offered(PreviewSwitch::OFF));
}

// spec: AGENT-030
// spec: AI-071 [M4]
// spec: AI-076 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accepted_and_edited_suggestions_stay_untouched() {
    let b = Bench::new(|_| ()).await;
    b.grant("openai", Element::Title);
    b.call(json!({"confirm": true})).await.unwrap();
    {
        let files = sg::FileStore::new(b.file(OpenMode::ReadWrite));
        let mut records = files.load_all(Element::Title).await.unwrap();
        for (r, review) in records
            .iter_mut()
            .zip([ReviewStatus::Accepted, ReviewStatus::Edited])
        {
            r.review = review;
            r.accepted = Some(store::AcceptedValue {
                value: "Von Hand".into(),
                length: 8,
                pixel_width: Some(80),
                violations: Vec::new(),
                origin: store::Origin::Edited,
                candidate: None,
                at: "2026-12-27T10:00:00.000Z".into(),
            });
        }
        records.truncate(2);
        files.save_all(records).await.unwrap();
        // Ohne Cache ginge für jede bearbeitete Seite wieder ein Request hinaus.
        files.with(|f| f.conn().execute("DELETE FROM ai_cache", []).unwrap());
    }
    let taken = |b: &Bench| {
        let mut rows = b.records(Element::Title);
        rows.retain(|_, r| r.review != ReviewStatus::Open);
        rows
    };
    let before = taken(&b);
    assert_eq!(before.len(), 2);
    let first = b.call(json!({})).await.unwrap();
    assert_eq!(first.summary["estimate"]["requests"], TITLES - 2);
    let run = b.call(json!({"confirm": true})).await.unwrap();
    let done = run.summary["statuses"].as_object().unwrap().values();
    assert_eq!(done.filter_map(Value::as_u64).sum::<u64>(), TITLES - 2);
    assert_eq!(taken(&b), before);
}

// spec: AGENT-030
// spec: AI-013 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_budget_of_the_crawl_stops_the_run() {
    let b = Bench::new(|cfg| cfg.ai.budget.crawl = MicroUsd(1)).await;
    b.grant("openai", Element::Title);
    let run = b.call(json!({"confirm": true})).await.unwrap();
    assert_eq!(
        run.summary["statuses"],
        json!({ "Budget exceeded": TITLES }),
        "{}",
        run.summary
    );
    assert_eq!(b.sent("POST"), 0);
}

// spec: AGENT-030
// spec: AI-070 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segment_and_urls_select_pages_with_or_without_a_problem() {
    let b = Bench::new(|cfg| {
        cfg.segments.list = vec![SegmentConfig {
            name: "Meta".into(),
            color: "#336699".into(),
            groups: vec![SegmentGroup {
                conditions: vec![SegmentCondition {
                    field: "Address".into(),
                    op: SegmentOp::Contains,
                    value: "/m".into(),
                }],
            }],
        }];
    })
    .await;
    b.grant("openai", Element::Title);
    for (args, part) in [
        (json!({"element": "h2"}), "meta_description"),
        (json!({"urls": []}), "urls"),
        (json!({"urls": [format!("{BASE}/fehlt/")]}), "/fehlt/"),
        (json!({"segment": "Nope"}), "Meta"),
        (
            json!({"segment": "Meta", "urls": [format!("{BASE}/a/")]}),
            "either",
        ),
    ] {
        let error = b.call(args).await.unwrap_err();
        assert_eq!(error.code(), "invalid_arguments", "{error}");
        assert!(error.to_string().contains(part), "{part}: {error}");
    }
    let segment = b.call(json!({"segment": "Meta"})).await.unwrap();
    assert_eq!(segment.summary["estimate"]["requests"], 5);
    let mut args = json!({"urls": [format!("{BASE}/a/"), format!("{BASE}/noindex/")]});
    let urls = b.call(args.clone()).await.unwrap();
    let estimate = &urls.summary["estimate"];
    assert_eq!(estimate["requests"], 1, "{estimate}");
    assert_eq!(estimate["urls_out_of_scope"], 1, "{estimate}");
    assert_eq!(b.mock.requests().len(), 0);
    args["confirm"] = true.into();
    let run = b.call(args).await.unwrap();
    assert_eq!(run.total, Some(1), "{}", run.summary);
    assert_eq!(
        b.records(Element::Title).keys().collect::<Vec<_>>(),
        [&1],
        "nur /a/"
    );
}

// spec: AGENT-030
// spec: AI-006 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_models_cost_nothing() {
    let b = Bench::new(|cfg| {
        let choice = model("ollama", "lokal-a", "chat-completions");
        cfg.ai.tasks.insert("suggest-title".into(), choice);
    })
    .await;
    let models = json!({"models": [{"name": "lokal-a", "model": "lokal-a", "capabilities": ["completion"]}]});
    b.mock.set_models("ollama", models);
    b.grant("ollama", Element::Title);
    let first = b.call(json!({})).await.unwrap();
    let estimate = &first.summary["estimate"];
    assert_eq!(estimate["requests"], TITLES, "{estimate}");
    assert_eq!(estimate["high"], 0.0, "{estimate}");
    assert_eq!(estimate["price_unknown"], false, "{estimate}");
    assert_eq!(b.mock.requests().len(), 0);
    let run = b.call(json!({"confirm": true})).await.unwrap();
    assert_eq!(run.summary["cost"], 0.0, "{}", run.summary);
    assert!(b.sent("POST") > 0, "{}", run.summary);
}

// spec: AGENT-030
// spec: AI-011 [M4]
// Frisch gestarteter Server, niemand hat „Verbinden“ gedrückt: Der bestätigte Lauf lädt die Modellliste selbst.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fresh_server_loads_the_missing_model_list_after_confirmation() {
    let b = Bench::new(|cfg| {
        let choice = model("anthropic", "claude-haiku-5-5", "messages");
        cfg.ai.tasks.insert("suggest-title".into(), choice);
    })
    .await;
    let list = fixtures_root().join("ai/k4-20-acceptance/anthropic-models.json");
    let list = serde_json::from_slice(&std::fs::read(list).unwrap()).unwrap();
    b.mock.set_models("anthropic", list);
    b.grant("anthropic", Element::Title);
    let first = b.call(json!({})).await.unwrap();
    assert_eq!(first.summary["estimate"]["requests"], TITLES);
    assert_eq!(b.mock.requests().len(), 0, "der Voranschlag lädt nichts");
    let run = b.call(json!({"confirm": true})).await.unwrap();
    assert_eq!(run.summary["end"], "Completed", "{}", run.summary);
    assert_eq!(b.sent("GET"), 1, "eine Modellliste");
    assert!(b.sent("POST") as u64 >= TITLES, "{}", run.summary);
    assert!(b.statuses(Element::Title).contains_key("Valid"));
}
