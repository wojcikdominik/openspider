//! Embeddings in der App von Crawl bis Export (04 INTEG-180 bis INTEG-185, INTEG-188; OUT-052, UI-044): Fixture
//! `integ-embed/crawl` mit den vorgegebenen Vektoren aus `integ-embed/site/vectors.json`, eigener Endpunkt mit Request-Log.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::budget::MicroUsd;
use os_model::{AnalysisStep, CrawlConfig, FilterState, SystemClock};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Embedding-Endpunkt: Vektor nach dem Wort `Marke <seite>` im Text, sonst der der Laufschuh-Seite A.
struct Embedder {
    url: String,
    log: Arc<Mutex<Vec<Value>>>,
}

fn vectors() -> Vec<(String, Value)> {
    let doc: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("tests/fixtures/integ-embed/site/vectors.json")).unwrap(),
    )
    .unwrap();
    doc["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let name = p["address"].as_str().unwrap().rsplit('/').next().unwrap();
            (format!("Marke {name}."), p["vector"].clone())
        })
        .collect()
}

impl Embedder {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let vectors = Arc::new(vectors());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (seen, vectors) = (seen.clone(), vectors.clone());
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buffer = [0_u8; 16_384];
                    let (head, length) = loop {
                        let n = stream.read(&mut buffer).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&buffer[..n]);
                        let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
                        let length = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (end + 4, length);
                    };
                    while data.len() < head + length {
                        let n = stream.read(&mut buffer).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&buffer[..n]);
                    }
                    let body: Value =
                        serde_json::from_slice(&data[head..head + length]).unwrap_or(Value::Null);
                    let texts = body["input"].as_array().cloned().unwrap_or_default();
                    let rows: Vec<Value> = texts
                        .iter()
                        .enumerate()
                        .map(|(index, text)| {
                            let text = text.as_str().unwrap_or_default();
                            let vector = vectors
                                .iter()
                                .find(|(mark, _)| text.contains(mark))
                                .unwrap_or(&vectors[0]);
                            json!({"object": "embedding", "index": index, "embedding": vector.1})
                        })
                        .collect();
                    if !texts.is_empty() {
                        seen.lock().unwrap().push(body.clone());
                    }
                    let answer = json!({"object": "list", "data": rows, "model": body["model"],
                        "usage": {"prompt_tokens": 7 * texts.len(), "total_tokens": 7 * texts.len()}})
                    .to_string();
                    let _ = stream
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                                answer.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        Self { url, log }
    }
    fn texts(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .flat_map(|b| b["input"].as_array().unwrap().clone())
            .map(|t| t.as_str().unwrap().to_string())
            .collect()
    }
    fn requests(&self) -> usize {
        self.log.lock().unwrap().len()
    }
}

fn app_for(home: &Path, server: &Embedder) -> App {
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        os_model::config::ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: 1,
            base_url: Some(server.url.clone()),
            ..Default::default()
        },
    );
    s.save(home).unwrap();
    app(home)
}

fn consent(app: &App) {
    os_app::commands::ai_consent::consent_gate(app)
        .unwrap()
        .grant(
            os_ai::policy::ConsentKey::new(
                "openai",
                "embedding",
                os_ai::embeddings::run::sent_fields(),
            ),
            1_764_000_000_000,
            None,
        )
        .unwrap();
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg
}

/// Crawl mit der KI-Warteschlange der App; die Datei liegt danach in `dir`.
async fn crawl(app: &App, dir: &Path, cfg: CrawlConfig) -> PathBuf {
    let mut deps = test_deps();
    deps.clock = Arc::new(SystemClock);
    deps.owner_kind = "app";
    deps.ai_queue = os_app::commands::ai_run::app_queue(app);
    let fx = crawl_fixture_with("integ-embed/crawl", "http://embed.test/", cfg, deps).await;
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    let target = dir.join("crawl.ospider");
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &target).unwrap();
    target
}

fn analyse(path: &Path) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let cfg = file.config().unwrap();
    os_analyze::analysis::runner::run_only(
        &file,
        &cfg,
        &os_model::CancelToken::new(),
        &|_, _| {},
        &[AnalysisStep::Embeddings],
    )
    .unwrap();
}

fn url_id(path: &Path, name: &str) -> i64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE address LIKE '%/' || ?1 || '.html'",
            [name],
            |r| r.get(0),
        )
        .unwrap()
}

async fn finished(app: &App, handle: &Value) -> Value {
    let id = handle["opId"].as_str().unwrap().to_string();
    for _ in 0..2_000 {
        if let Some(op) = app.ops().status(&id) {
            if op.state != os_app::dto::OpState::Running {
                return serde_json::to_value(op).unwrap();
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("Operation {id} nicht beendet");
}

// spec: INTEG-180, INTEG-181, INTEG-182, INTEG-183, OUT-052, UI-044
// Frische Installation, OpenAI-Schlüssel, Embedding-Funktion an, sonst nichts eingestellt: nach dem Crawl zehn Vektoren unter dem
// mitgelieferten Prompt; nach der Analyse drei Laufschuh-Seiten im Filter, dieselben Paare in Detailansicht und Export.
#[tokio::test]
async fn a_crawl_with_embeddings_ends_in_filters_details_and_exports() {
    let server = Embedder::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_for(home.path(), &server);
    consent(&app);
    let path = crawl(&app, home.path(), config()).await;
    assert_eq!(server.texts().len(), 10, "{:?}", os_ai::run::notes());
    assert!(!server.texts().iter().any(|t| t.contains("Übersicht")));
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let sets = os_store::ai::embeddings::sets(file.conn()).unwrap();
    assert_eq!(sets.len(), 1);
    assert_eq!(
        (sets[0].source.prompt_id.as_str(), sets[0].vectors),
        ("system:page-embedding", 10)
    );
    let cfg = file.config().unwrap();
    let state = |file: &CrawlFile, filter| {
        os_analyze::views::state_of(file, &cfg, "Content", filter).unwrap()
    };
    assert_eq!(
        state(&file, "Semantically Similar"),
        FilterState::NeedsCrawlAnalysis
    );
    analyse(&path);
    assert_eq!(state(&file, "Semantically Similar"), FilterState::Ready);

    let out = tempfile::tempdir().unwrap();
    let export = |name: &str| {
        let files =
            os_export::export_bulk(&file, &cfg, name, out.path(), os_export::Format::Csv).unwrap();
        std::fs::read_to_string(&files[0].path).unwrap()
    };
    let similar = export("Content:Semantically Similar");
    let lines: Vec<&str> = similar.lines().collect();
    assert_eq!(lines.len(), 7, "{similar}");
    assert!(lines[0].contains("Closest Semantically Similar Address"));
    assert!(lines[1].contains("laufschuhe-a.html") && lines[1].contains("laufschuhe-b.html"));
    let score: f64 = lines[1]
        .rsplit(',')
        .next()
        .unwrap()
        .trim_matches('"')
        .parse()
        .unwrap();
    assert!((score - 0.97).abs() < 1e-6);
    let low = export("Content:Low Relevance Content");
    assert_eq!(low.lines().count(), 2);
    assert!(low.contains("steuerrecht.html"));

    open_in(&app, &path);
    let a = url_id(&path, "laufschuhe-a");
    let detail = call(
        &app,
        "detail.duplicates",
        json!({"urlId": a, "kind": "semantic"}),
    )
    .await
    .unwrap();
    let partners = detail["partners"].as_array().unwrap();
    assert_eq!(partners.len(), 2);
    assert!(partners[0]["address"]
        .as_str()
        .unwrap()
        .contains("laufschuhe-b"));
    assert_eq!(detail["similarTotal"], 2);
    let sent = server.texts();
    let text = detail["text"].as_str().unwrap();
    assert!(sent.iter().any(|t| t == text), "byte-gleich: {text}");
    assert!(detail["truncatedChars"].is_null() && detail["textOutdated"].is_null());
}

// spec: INTEG-180, INTEG-185, INTEG-188, AI-012, AI-018
#[tokio::test]
async fn the_commands_run_select_and_search_with_one_request_per_query() {
    let server = Embedder::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_for(home.path(), &server);
    let mut cfg = config();
    cfg.ai.auto_run = os_model::config::DefaultOn(false);
    let path = crawl(&app, home.path(), cfg).await;
    assert_eq!(server.requests(), 0, "automatische Ausführung aus");
    open_in(&app, &path);

    let status = call(&app, "ai.semanticStatus", Value::Null).await.unwrap();
    assert_eq!(status["missing"], "embeddings.vectors");
    let flows = call(&app, "ai.consentStatus", Value::Null).await.unwrap();
    let request = &flows["requests"].as_array().unwrap()[0]["row"];
    assert!(request.to_string().contains("embedding"), "{request}");
    let estimate = call(&app, "ai.costEstimate", json!({"tasks": ["embedding"]}))
        .await
        .unwrap();
    let row = &estimate["sections"][0]["rows"][0];
    assert_eq!((&row["items"], &row["requests"]), (&json!(10), &json!(1)));
    let other = call(&app, "ai.costEstimate", json!({"tasks": []}))
        .await
        .unwrap();
    assert!(other["sections"][0]["rows"].as_array().unwrap().is_empty());

    consent(&app);
    let handle = call(
        &app,
        "ai.semanticRun",
        json!({"tasks": ["embedding"], "confirmed": true}),
    )
    .await
    .unwrap();
    let done = finished(&app, &handle).await;
    assert_eq!(done["result"]["vectors"], 10, "{done}");
    if !done["result"]["analysis"].is_null() {
        finished(&app, &done["result"]["analysis"]).await;
    }
    let status = call(&app, "ai.semanticStatus", Value::Null).await.unwrap();
    assert_eq!(
        (&status["missing"], &status["similarState"]),
        (&Value::Null, &json!("ready"))
    );
    let set = status["sets"][0].clone();
    assert_eq!(set["selected"], true);

    let sent = server.requests();
    let found = call(
        &app,
        "ai.semanticSearch",
        json!({"query": "Laufschuhe für Marathon", "minScore": 0.5}),
    )
    .await
    .unwrap();
    assert_eq!(server.requests(), sent + 1);
    let names: Vec<&str> = found["hits"]
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .map(|h| h["address"].as_str().unwrap())
        .collect();
    assert!(names.iter().all(|n| n.contains("laufschuhe")), "{names:?}");
    let far = call(&app, "ai.semanticSearch", json!({"view": "farthest"}))
        .await
        .unwrap();
    assert!(far["hits"][0]["address"]
        .as_str()
        .unwrap()
        .contains("steuerrecht"));
    assert_eq!(server.requests(), sent + 1, "Zentroid ohne Anfrage");
    let handle = call(&app, "ai.semanticSelect", set).await.unwrap();
    finished(&app, &handle).await;
    assert_eq!(server.requests(), sent + 1, "Satzwahl ohne Anfrage");
}

// spec: INTEG-180, AI-020
// Schalter an, aber kein Anbieter: der Crawl läuft durch, jede Seite nennt den Grund, nichts wird gesendet.
#[tokio::test]
async fn without_a_provider_the_pages_say_why() {
    let server = Embedder::start().await;
    let home = tempfile::tempdir().unwrap();
    let mut s = os_model::settings::AppSettings::load(home.path()).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.save(home.path()).unwrap();
    let app = App::new(
        os_app::AppConfig::new(home.path())
            .with_secrets(Arc::new(os_fetch::MemorySecretStore::new())),
    )
    .unwrap();
    let path = crawl(&app, home.path(), config()).await;
    assert_eq!(server.requests(), 0);
    open_in(&app, &path);
    let status = call(&app, "ai.semanticStatus", Value::Null).await.unwrap();
    assert_eq!(status["missing"], "embeddings.vectors");
    assert_eq!(status["statuses"]["Error: Missing API key"], 10);
}

async fn run(app: &App) -> Value {
    let args = json!({"tasks": ["embedding"], "confirmed": true});
    let handle = call(app, "ai.semanticRun", args).await.unwrap();
    let done = finished(app, &handle).await;
    if !done["result"]["analysis"].is_null() {
        finished(app, &done["result"]["analysis"]).await;
    }
    done["result"].clone()
}

/// Ändert die Konfiguration des offenen Crawls wie der Konfigurationsdialog.
async fn configure(app: &App, change: impl FnOnce(&mut CrawlConfig)) {
    let mut dto = call(app, "config.get", Value::Null).await.unwrap();
    let mut cfg: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
    change(&mut cfg);
    dto["config"] = serde_json::to_value(&cfg).unwrap();
    call(app, "config.set", dto).await.unwrap();
}

// spec: INTEG-184, INTEG-185, UI-072
// „Nur indexierbare Seiten“ und Ausschlussregeln gelten zum Zeitpunkt der Suche, auch für `total` und `searched`. Bleibt keine Seite
// übrig, kommt ein Hinweis ohne Anfrage.
#[tokio::test]
async fn the_search_covers_only_the_comparison_set_of_today() {
    let server = Embedder::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_for(home.path(), &server);
    consent(&app);
    let path = crawl(&app, home.path(), config()).await;
    analyse(&path);
    {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        file.conn()
            .execute(
                "UPDATE urls SET indexability = 'Non-Indexable' WHERE address LIKE '%laufschuhe-a.html'",
                [],
            )
            .unwrap();
    }
    open_in(&app, &path);
    let search = || {
        let args = json!({"query": "Laufschuhe", "minScore": 0.0, "confirmed": true});
        call(&app, "ai.semanticSearch", args)
    };
    let listed = |found: &Value, page: &str| {
        let hits = found["hits"].as_array().unwrap();
        assert_eq!(found["total"], hits.len());
        assert_eq!(found["searched"], hits.len());
        (
            hits.len(),
            hits.iter()
                .any(|h| h["address"].as_str().unwrap().contains(page)),
        )
    };
    assert_eq!(listed(&search().await.unwrap(), "laufschuhe-a"), (9, false));
    configure(&app, |c| c.embeddings.only_indexable = false).await;
    assert_eq!(listed(&search().await.unwrap(), "laufschuhe-a"), (10, true));
    let exclude = |regex: &str| {
        vec![os_model::config::EmbeddingRule {
            mode: os_model::config::EmbeddingRuleMode::Exclude,
            regex: regex.into(),
        }]
    };
    configure(&app, |c| c.embeddings.rules = exclude("steuerrecht")).await;
    assert_eq!(listed(&search().await.unwrap(), "steuerrecht"), (9, false));
    let view = call(&app, "ai.semanticSearch", json!({"view": "farthest"})).await;
    assert_eq!(view.unwrap_err().message_key, "err-embeddings-no-relevance");

    configure(&app, |c| c.embeddings.rules = exclude(".")).await;
    let sent = server.requests();
    let error = search().await.unwrap_err();
    assert_eq!(error.message_key, "err-embeddings-no-current");
    assert_eq!(server.requests(), sent);
}

// spec: OUT-052, INTEG-180
// Ohne Vektoren nennen beide Exporte die Embeddings, nicht die Crawl-Analyse. Mit Vektoren und fertigem Schritt „Embeddings“ sperrt
// sie kein offener Schritt, aus dem sie nichts lesen.
#[tokio::test]
async fn the_semantic_exports_depend_only_on_their_own_step() {
    let server = Embedder::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_for(home.path(), &server);
    let mut cfg = config();
    cfg.analysis.auto_at_end = false;
    let path = crawl(&app, home.path(), cfg).await;
    let state = |name: &str| {
        let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
        let entry = os_export::catalog::bulk_content::entries()
            .iter()
            .find(|e| e.aliases.contains(&name))
            .unwrap();
        let cfg = file.config().unwrap();
        let pending = os_export::reports::prereq::pending_analysis_for_file(&file, &cfg).unwrap();
        assert!(!pending.is_empty(), "andere Schritte sind offen");
        os_export::reports::prereq::availability(entry.name, entry.requires, &file, &cfg)
    };
    let names = [
        "Content:Semantically Similar",
        "Content:Low Relevance Content",
    ];
    for name in names {
        let reason = state(name).reason.unwrap();
        assert!(reason.contains("requires embeddings"), "{reason}");
        assert!(!reason.contains("crawl analysis"), "{reason}");
    }
    open_in(&app, &path);
    consent(&app);
    assert_eq!(run(&app).await["vectors"], 10);
    for name in names {
        let state = state(name);
        assert!(state.enabled, "{state:?}");
    }
    configure(&app, |c| c.embeddings.similarity_threshold = 0.9).await;
    let reason = state(names[0]).reason.unwrap();
    assert!(reason.contains("run the crawl analysis first"), "{reason}");
}

// spec: INTEG-185, INTEG-161
// Neue Adresse des eigenen Endpunkts, Lauf ohne Einwilligung, danach Einwilligung: Die Suche nennt die Adresse und sendet nichts.
#[tokio::test]
async fn a_new_address_is_named_even_after_a_run_without_consent() {
    let (old, new) = (Embedder::start().await, Embedder::start().await);
    let home = tempfile::tempdir().unwrap();
    let app = app_for(home.path(), &old);
    let endpoint = |url: &str| {
        json!({"patch": {"aiApp": {"customEndpoints": [{
            "id": "eigen", "name": "Eigen", "baseUrl": url, "usesKey": false, "headers": [],
            "models": [{
                "name": "e",
                "stated": {"text": true, "structured": "schema", "vision": null, "embeddings": true},
                "billing": {"mode": "free"},
            }],
        }]}}})
    };
    let grant = |url: &str| {
        let fields = os_ai::embeddings::run::sent_fields();
        let key = os_ai::policy::ConsentKey::new("custom:eigen", "embedding", fields)
            .with_origin(Some(url.trim_end_matches("/v1").to_string()));
        os_app::commands::ai_consent::consent_gate(&app)
            .unwrap()
            .grant(key, 1_764_000_000_000, None)
            .unwrap();
    };
    call(&app, "settings.set", endpoint(&old.url))
        .await
        .unwrap();
    let mut cfg = config();
    cfg.ai.tasks.insert(
        "embedding".into(),
        os_model::config::TaskModelConfig {
            model: Some(os_model::config::ModelChoice {
                provider: "custom:eigen".into(),
                model: "e".into(),
                endpoint: "embeddings".into(),
            }),
            ..Default::default()
        },
    );
    let path = crawl(&app, home.path(), cfg).await;
    open_in(&app, &path);
    grant(&old.url);
    assert_eq!(run(&app).await["vectors"], 10);

    call(&app, "settings.set", endpoint(&new.url))
        .await
        .unwrap();
    let refused = run(&app).await;
    assert_eq!(refused["requests"], 0);
    assert!(refused["commitErrors"].as_array().unwrap().is_empty());
    assert!(refused["notices"][0]["de"]
        .as_str()
        .unwrap()
        .contains("Pending (consent)"));
    grant(&new.url);
    let sent = old.requests();
    let query = || {
        let args = json!({"query": "Laufschuhe", "confirmed": true});
        call(&app, "ai.semanticSearch", args)
    };
    assert_eq!(
        query().await.unwrap_err().message_key,
        "err-embeddings-address"
    );
    let status = call(&app, "ai.semanticStatus", Value::Null).await.unwrap();
    assert_eq!(status["addressChanged"], true);
    assert_eq!((old.requests(), new.requests()), (sent, 0));
    assert_eq!(run(&app).await["vectors"], 10);
    assert!(!query().await.unwrap()["hits"]
        .as_array()
        .unwrap()
        .is_empty());
}

// spec: INTEG-180, AI-020
// „Embeddings berechnen“ unmittelbar nach dem Crawl-Ende, während die App noch nacharbeitet: Entweder haben danach alle Seiten einen
// Vektor, oder das Ergebnis nennt den Grund. Ein Lauf geht nie still verloren.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_right_after_the_crawl_is_never_lost_silently() {
    use os_app::dto::{StartRequest, StartScope, StartSource};
    let site = os_testsite::TestSite::start_dir(repo("tests/fixtures/integ-embed/crawl"), 0)
        .await
        .unwrap();
    for round in 0..8 {
        let server = Embedder::start().await;
        let home = tempfile::tempdir().unwrap();
        let app = app_for(home.path(), &server);
        let mut cfg = config();
        cfg.robots.retries = 0;
        cfg.save_default(&app.config().paths.settings).unwrap();
        let start = StartRequest {
            source: StartSource::Spider {
                url: format!("http://{}/", site.addr()),
            },
            scope: StartScope::Domain,
            profile: None,
        };
        call(&app, "crawl.start", serde_json::to_value(start).unwrap())
            .await
            .unwrap();
        let window = os_app::WindowId("main".into());
        let begin = std::time::Instant::now();
        loop {
            let _ = os_app::session::poll(&app).await;
            let state = app.sessions().current(&window).map(|s| s.state);
            if state == Some(os_model::CrawlState::Completed) {
                break;
            }
            assert!(begin.elapsed() < Duration::from_secs(120), "{state:?}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        consent(&app);
        let args = json!({"tasks": ["embedding"], "confirmed": true});
        // Eine Absage („gesperrt“, „läuft schon“) ist eine Meldung, kein stiller Verlust.
        let handle = match call(&app, "ai.semanticRun", args).await {
            Ok(handle) => handle,
            Err(e) => {
                eprintln!("Runde {round}: {e:?}");
                continue;
            }
        };
        let done = finished(&app, &handle).await;
        let result = &done["result"];
        let told = !done["error"].is_null()
            || [&result["notices"], &result["commitErrors"]]
                .iter()
                .any(|list| list.as_array().is_some_and(|l| !l.is_empty()));
        assert!(
            told || result["statuses"]["Success"] == 10,
            "Runde {round}: still verloren: {done}"
        );
    }
}
