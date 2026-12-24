//! Hilfen der unabhängigen Abnahme E01/E02 (Embeddings in der App; 04 INTEG-180 bis INTEG-189, 06 OUT-052, OUT-069).
//!
//! Eine Website aus Seiten, die der Test selbst schreibt (und zwischen zwei Abrufen ändern kann), ein eigener Anbieter-Server
//! aus `os-ai/tests/acceptance_p01_support` und Vektoren nach dem ersten Wort des Seitentexts. Der Server liefert Vektoren mit
//! Länge 3, nie normiert. Gesteuert wird nur über Commands der App.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use os_app::dto::config::CrawlConfigDto;
use os_app::dto::{CmdError, OpState, StartRequest, StartScope, StartSource};
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::{
    CustomBilling, CustomEndpoint, ModelChoice, ProviderEndpoint, TaskModelConfig,
};
use os_model::settings::AppSettings;
use os_model::{CrawlConfig, CrawlState};
use os_store::ai::embeddings::EmbeddingSource;
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

use super::p01::{endpoint, model, Reply, Seen, Server};

pub const HOST: &str = "http://e.test";
pub const KEY: &str = "sk-TEST-E-acceptance";
pub const SIMILAR: &str = "Semantically Similar";
pub const LOW: &str = "Low Relevance Content";

pub fn url(path: &str) -> String {
    format!("{HOST}{path}")
}

// ---------------------------------------------------------------------------------------------------------------
// Vektoren

/// Dimensionen des Buchs.
pub const DIM: usize = 12;

/// Wort → Vektor. Laufschuhe A/B/C mit den Scores 0,970 / 0,965 / 0,960, sechs passende Seiten, Steuerrecht ohne Bezug.
pub fn shoes() -> BTreeMap<String, Vec<f64>> {
    let mut book = BTreeMap::new();
    let mut put = |word: &str, entries: &[(usize, f64)]| {
        let mut v = vec![0.0; DIM];
        for (i, x) in entries {
            v[*i] = *x;
        }
        book.insert(word.to_string(), v);
    };
    let (ab, ac, bc) = (0.970_f64, 0.965_f64, 0.960_f64);
    let b1 = (1.0 - ab * ab).sqrt();
    let c1 = (bc - ab * ac) / b1;
    let c2 = (1.0 - ac * ac - c1 * c1).sqrt();
    put("SCHUHA", &[(0, 1.0)]);
    put("SCHUHB", &[(0, ab), (1, b1)]);
    put("SCHUHC", &[(0, ac), (1, c1), (2, c2)]);
    for i in 0..6 {
        put(&format!("LAUF{i}"), &[(0, 0.7), (3 + i, 0.51_f64.sqrt())]);
    }
    put("STEUER", &[(10, 1.0)]);
    // Suchanfragen: 1 = Laufschuhe; 2 = genau 0,5 zu A.
    put("FRAGE1", &[(0, 0.98), (1, 0.12), (2, 0.1)]);
    put("FRAGE2", &[(0, 0.5), (11, 0.75_f64.sqrt())]);
    book
}

pub type Book = Arc<Mutex<BTreeMap<String, Vec<f64>>>>;

pub fn book(entries: BTreeMap<String, Vec<f64>>) -> Book {
    Arc::new(Mutex::new(entries))
}

/// Vektor eines Texts: das erste bekannte Wort zählt; ohne eines eine feste Richtung.
pub fn vector_of(book: &Book, text: &str) -> Vec<f64> {
    let book = book.lock().unwrap();
    let words = text.split(|c: char| !c.is_ascii_alphanumeric());
    let found = words.into_iter().find_map(|w| book.get(w).cloned());
    let mut v = found.unwrap_or_else(|| {
        let mut v = vec![0.0; DIM];
        v[DIM - 1] = 1.0;
        v
    });
    v.iter_mut().for_each(|x| *x *= 3.0);
    v
}

/// Texte einer Anfrage an OpenAI-kompatible, Ollama- oder Gemini-Pfade.
pub fn inputs(seen: &Seen) -> Vec<String> {
    let body = seen.json();
    if let Some(requests) = body["requests"].as_array() {
        return requests
            .iter()
            .map(|r| {
                r["content"]["parts"][0]["text"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
    }
    super::p01::embed_inputs(seen)
}

pub fn is_embedding(seen: &Seen) -> bool {
    seen.method == "POST" && (seen.target.contains("mbed"))
}

/// Antwort mit den Vektoren des Buchs; `dimensions` der Anfrage kürzt.
pub fn answer(book: &Book, seen: &Seen) -> Reply {
    if !is_embedding(seen) {
        return Reply::json(200, json!({"object": "list", "data": [], "models": []}));
    }
    let texts = inputs(seen);
    let cut = seen.json()["dimensions"]
        .as_u64()
        .map_or(DIM, |d| d as usize);
    let vectors: Vec<Vec<f64>> = texts
        .iter()
        .map(|t| {
            // Verkürzt durch Zusammenlegen, damit nie ein Nullvektor entsteht.
            let mut v = vec![0.0; cut];
            vector_of(book, t)
                .iter()
                .enumerate()
                .for_each(|(i, x)| v[i % cut] += x);
            v
        })
        .collect();
    if seen.target.contains("batchEmbedContents") {
        return Reply::json(
            200,
            json!({"embeddings": vectors.iter().map(|v| json!({"values": v})).collect::<Vec<_>>()}),
        );
    }
    Reply::json(
        200,
        json!({
            "object": "list", "model": "e",
            "data": vectors.iter().enumerate().map(|(i, v)| json!({"object": "embedding", "index": i, "embedding": v})).collect::<Vec<_>>(),
            "usage": {"prompt_tokens": texts.len(), "total_tokens": texts.len()},
        }),
    )
}

pub async fn provider(book: &Book) -> Server {
    let book = book.clone();
    Server::start(move |seen, _| answer(&book, seen)).await
}

/// Embedding-Anfragen eines Servers.
pub fn requests(server: &Server) -> Vec<Seen> {
    server.seen().into_iter().filter(is_embedding).collect()
}

/// Alle gesendeten Texte, sortiert.
pub fn sent(server: &Server) -> Vec<String> {
    let mut out: Vec<String> = requests(server).iter().flat_map(inputs).collect();
    out.sort();
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Website

/// Seite der Test-Website; der Text ist der ganze Inhaltsbereich.
#[derive(Clone, Debug)]
pub struct Page {
    pub path: String,
    pub title: String,
    pub text: String,
    pub head: String,
    pub links: Vec<String>,
}

pub fn page(path: &str, text: &str) -> Page {
    Page {
        path: path.into(),
        title: format!("Titel {path}"),
        text: text.into(),
        head: String::new(),
        links: Vec::new(),
    }
}

impl Page {
    pub fn noindex(mut self) -> Self {
        self.head = "<meta name=\"robots\" content=\"noindex\">".into();
        self
    }
    pub fn title(mut self, title: &str) -> Self {
        self.title = title.into();
        self
    }
    pub fn links(mut self, links: &[&str]) -> Self {
        self.links = links.iter().map(|l| l.to_string()).collect();
        self
    }
}

pub struct Site {
    pub dir: tempfile::TempDir,
    pub site: TestSite,
}

fn nav(links: &[String]) -> String {
    let items: String = links
        .iter()
        .map(|l| {
            format!(
                "<a href=\"{}\">x</a> ",
                l.replace('&', "&amp;").replace('"', "&quot;")
            )
        })
        .collect();
    format!("<nav>{items}</nav>")
}

impl Site {
    /// Startseite `/` ohne Inhaltstext mit Links auf alle Seiten.
    pub async fn new(pages: &[Page]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("hosts/e.test")).unwrap();
        std::fs::write(
            dir.path().join("index.html"),
            "<!doctype html><title>Wurzel</title>\n",
        )
        .unwrap();
        let links: Vec<String> = pages.iter().map(|p| p.path.clone()).collect();
        std::fs::write(
            dir.path().join("hosts/e.test/index.html"),
            format!(
                "<!doctype html><html><head><title>Start</title></head><body>{}</body></html>",
                nav(&links)
            ),
        )
        .unwrap();
        let site = TestSite::start_dir_with(
            dir.path(),
            SiteOptions {
                port: 0,
                log_requests: true,
            },
        )
        .await
        .expect("Website startet");
        let out = Self { dir, site };
        pages.iter().for_each(|p| out.write(p));
        out
    }
    pub fn write(&self, p: &Page) {
        let mut file = self.dir.path().join("hosts").join("e.test");
        for part in p.path.trim_start_matches('/').split('/') {
            file.push(part);
        }
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let html = format!(
            "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{}</title>{}</head><body>{}<p>{}</p></body></html>",
            p.title, p.head, nav(&p.links), p.text
        );
        std::fs::write(file, html).unwrap();
    }
}

pub fn shoe_pages() -> Vec<Page> {
    let mut out = vec![
        page(
            "/schuh-a.html",
            "SCHUHA Leichte Laufschuhe für lange Strecken",
        ),
        page("/schuh-b.html", "SCHUHB Laufschuhe mit viel Dämpfung"),
        page("/schuh-c.html", "SCHUHC Laufschuhe für den Wettkampf"),
        page("/steuer.html", "STEUER Fristen im Steuerrecht"),
    ];
    for i in 0..6 {
        out.push(page(
            &format!("/lauf-{i}.html"),
            &format!("LAUF{i} Training Teil {i}"),
        ));
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// App

pub struct Bench {
    pub home: tempfile::TempDir,
    pub app: App,
}

/// App-Einstellungen: Schalter „KI“ an, Schwärzung wie ausgeliefert (an).
pub fn settings(change: impl FnOnce(&mut AppSettings)) -> AppSettings {
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = true;
    change(&mut s);
    s
}

/// Anbieter `provider` auf dem Testserver, eine gleichzeitige Anfrage.
pub fn at(s: &mut AppSettings, provider: &str, base: String) {
    s.ai_app.provider_endpoints.insert(
        provider.into(),
        ProviderEndpoint {
            base_url: Some(base),
            concurrent_requests: 1,
            timeout_seconds: 20,
            ..ProviderEndpoint::default()
        },
    );
}

/// Eigener Endpunkt `id` mit dem kostenlosen Embedding-Modell `e`.
pub fn custom(id: &str, server: &Server) -> CustomEndpoint {
    CustomEndpoint {
        models: vec![model("e", Some(CustomBilling::Free))],
        ..endpoint(id, &server.base())
    }
}

/// Schreibt die eigenen Endpunkte wie das Einstellungsfenster.
pub async fn set_endpoint(app: &App, id: &str, base_url: &str) {
    let e = json!({
        "id": id, "name": format!("Gateway {id}"), "baseUrl": base_url, "usesKey": false, "headers": [],
        "models": [{
            "name": "e",
            "stated": {"text": true, "structured": "schema", "vision": null, "embeddings": true},
            "billing": {"mode": "free"},
        }],
    });
    call(
        app,
        "settings.set",
        json!({"patch": {"aiApp": {"customEndpoints": [e]}}}),
    )
    .await;
}

pub fn openai(server: &Server) -> AppSettings {
    settings(|s| at(s, "openai", server.base()))
}

pub fn start(settings: &AppSettings, keys: &[&str]) -> Bench {
    let home = tempfile::tempdir().unwrap();
    let app = start_in(home.path(), settings, keys);
    Bench { home, app }
}

pub fn start_in(home: &Path, settings: &AppSettings, keys: &[&str]) -> App {
    let secrets = Arc::new(MemorySecretStore::new());
    for k in keys {
        secrets.set(&format!("ai.{k}"), KEY);
    }
    let config = AppConfig::new(home);
    settings.save(&config.paths.settings).unwrap();
    App::new(config.with_secrets(secrets)).expect("App startet")
}

/// Profil: „HTML speichern“ und Embeddings an, sonst Standard.
pub fn config(site: &Site) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.site.port())];
    c.robots.retries = 0;
    c.analysis.auto_at_end = false;
    c.extraction.store_html = true;
    c.embeddings.enabled = true;
    c
}

pub fn choose(c: &mut CrawlConfig, provider: &str, model: &str) {
    c.ai.tasks.insert(
        "embedding".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: provider.into(),
                model: model.into(),
                endpoint: "embeddings".into(),
            }),
            ..TaskModelConfig::default()
        },
    );
}

pub fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

pub async fn try_call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(ctx(), name, args).await
}

pub async fn call(app: &App, name: &str, args: Value) -> Value {
    try_call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

pub async fn wait_op(app: &App, op: &str) -> Result<Value, CmdError> {
    let status = tokio::time::timeout(Duration::from_secs(180), app.ops().wait(op))
        .await
        .expect("Operation hängt")
        .expect("Operation bekannt");
    match status.error {
        Some(e) => Err(e),
        None => {
            assert_eq!(status.state, OpState::Done, "{op}");
            Ok(status.result.unwrap_or(Value::Null))
        }
    }
}

/// Command samt Operation abwarten.
pub async fn outcome(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let v = try_call(app, name, args).await?;
    match v["opId"].as_str() {
        Some(op) => wait_op(app, op).await,
        None => Ok(v),
    }
}

impl Bench {
    /// Startseite crawlen, bis der Crawl fertig ist.
    pub async fn crawl(&self, cfg: &CrawlConfig) {
        cfg.save_default(&self.app.config().paths.settings).unwrap();
        let req = StartRequest {
            source: StartSource::Spider {
                url: format!("{HOST}/"),
            },
            scope: StartScope::Domain,
            profile: None,
        };
        call(&self.app, "crawl.start", serde_json::to_value(req).unwrap()).await;
        let begin = Instant::now();
        loop {
            let _ = os_app::session::poll(&self.app).await;
            let state = self
                .app
                .sessions()
                .current(&WindowId("main".into()))
                .map(|s| s.state);
            if state == Some(CrawlState::Completed) {
                self.resting().await;
                return self.complete();
            }
            assert!(
                begin.elapsed() < Duration::from_secs(120),
                "Crawl endet nicht: {state:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Jede interne Adresse des Crawls hat eine Antwort. Sonst fehlten im Embedding-Lauf Seiten, und der Test meldete nur
    /// die Folge.
    fn complete(&self) {
        let f = self.file();
        let mut stmt = f
            .conn()
            .prepare("SELECT address, state, status_code, status, no_response_reason FROM urls WHERE is_internal = 1 ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                let code: Option<i64> = r.get(2)?;
                let line = format!(
                    "{} {} {code:?} {:?} {:?}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?
                );
                Ok((code.is_some(), line))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let open: Vec<&String> = rows.iter().filter(|r| !r.0).map(|r| &r.1).collect();
        println!(
            "Crawl: {} interne Adressen, {} ohne Antwort",
            rows.len(),
            open.len()
        );
        assert!(open.is_empty(), "Crawl unvollständig: {open:#?}");
    }

    /// Wartet, bis die App ihre Nacharbeit am Crawl-Ende beendet hat; bis dahin ist die Datei zeitweise gesperrt.
    async fn resting(&self) {
        let file = self.path();
        let wal = PathBuf::from(format!("{}-wal", file.display()));
        let begin = Instant::now();
        let stamp = || {
            let of = |p: &Path| {
                std::fs::metadata(p)
                    .ok()
                    .map(|m| (m.len(), m.modified().ok()))
            };
            (of(&file), of(&wal))
        };
        let (mut last, mut since) = (stamp(), Instant::now());
        while since.elapsed() < Duration::from_millis(500) {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if stamp() != last {
                (last, since) = (stamp(), Instant::now());
            }
            assert!(
                begin.elapsed() < Duration::from_secs(60),
                "Datei kommt nicht zur Ruhe"
            );
        }
    }

    pub fn path(&self) -> PathBuf {
        self.app
            .sessions()
            .current(&WindowId("main".into()))
            .expect("Crawl offen")
            .path
    }

    pub fn file(&self) -> CrawlFile {
        CrawlFile::open(&self.path(), OpenMode::ReadOnly).unwrap()
    }

    /// Ändert die Konfiguration des offenen Crawls wie der Konfigurationsdialog.
    pub async fn edit(&self, change: impl FnOnce(&mut CrawlConfig)) {
        self.try_edit(change)
            .await
            .unwrap_or_else(|e| panic!("config.set: {e:?}"));
    }

    pub async fn try_edit(&self, change: impl FnOnce(&mut CrawlConfig)) -> Result<Value, CmdError> {
        let dto = call(&self.app, "config.get", Value::Null).await;
        let mut cfg: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
        change(&mut cfg);
        let dto = CrawlConfigDto {
            schema_version: cfg.schema_version,
            generator: cfg.generator.clone(),
            config: serde_json::to_value(&cfg).unwrap(),
        };
        try_call(&self.app, "config.set", serde_json::to_value(dto).unwrap()).await
    }

    /// „Datenfluss bestätigen“: erteilt genau die Einwilligungen, die der Dialog zeigt. Rückgabe: seine Antwort davor.
    pub async fn consent(&self) -> Value {
        // Die Quellen der Datenflusstabelle melden sich mit dem ersten Voranschlag an.
        call(
            &self.app,
            "ai.costEstimate",
            json!({"tasks": ["embedding"], "sample": null, "budgetMicroUsd": null}),
        )
        .await;
        let view = call(&self.app, "ai.consentStatus", Value::Null).await;
        let provider = {
            let cfg = self
                .app
                .sessions()
                .current(&WindowId("main".into()))
                .unwrap()
                .config;
            cfg.ai
                .tasks
                .get("embedding")
                .and_then(|t| t.model.as_ref())
                .map_or("openai".to_string(), |m| m.provider.clone())
        };
        self.grant(&provider);
        view
    }

    /// Einwilligung für Seitentexte der Aufgabe `embedding` bei `provider`.
    pub fn grant(&self, provider: &str) {
        let origin = self
            .app
            .settings_snapshot()
            .ai_app
            .custom_endpoints
            .iter()
            .find(|e| e.provider_id() == provider)
            .map(|e| e.base_url.trim_end_matches("/v1").to_string());
        let gate = os_app::commands::ai_consent::consent_gate(&self.app).unwrap();
        let fields = os_ai::policy::FieldSet::new([os_ai::policy::InputField::PageText]);
        let key = os_ai::policy::ConsentKey::new(provider, "embedding", fields).with_origin(origin);
        gate.grant(key, 1_764_000_000_000, None).unwrap();
    }

    pub fn revoke(&self, provider: &str) {
        os_app::commands::ai_consent::consent_gate(&self.app)
            .unwrap()
            .revoke_provider(provider)
            .unwrap();
    }

    /// „Embeddings berechnen“ samt Crawl-Analyse.
    pub async fn try_run(&self, selection: &str) -> Result<Value, CmdError> {
        let r = outcome(
            &self.app,
            "ai.semanticRun",
            json!({"tasks": ["embedding"], "selection": selection, "confirmed": true}),
        )
        .await?;
        if r["end"] == "Completed" {
            let op = r["analysis"]["opId"].as_str();
            wait_op(&self.app, op.unwrap_or_else(|| panic!("ohne Analyse: {r}"))).await?;
        }
        Ok(r)
    }

    /// Der Lauf endet vollständig, und die Datei hat jede Antwort übernommen; Seiten- und Statuszahlen stehen in der Ausgabe.
    pub async fn run(&self) -> Value {
        let r = self
            .try_run("open")
            .await
            .unwrap_or_else(|e| panic!("ai.semanticRun: {e:?}"));
        println!("Embedding-Lauf: {r}");
        assert_eq!(r["end"], "Completed", "{r}");
        assert_eq!(r["commitErrors"], json!([]), "{r}");
        r
    }

    /// Crawl-Analyse, nur der Teilschritt der Embeddings.
    pub async fn analyse(&self) {
        outcome(
            &self.app,
            "analysis.start",
            json!({"steps": ["embeddings"]}),
        )
        .await
        .unwrap_or_else(|e| panic!("analysis.start: {e:?}"));
    }

    pub async fn status(&self) -> Value {
        call(&self.app, "ai.semanticStatus", Value::Null).await
    }

    pub async fn try_search(&self, args: Value) -> Result<Value, CmdError> {
        try_call(&self.app, "ai.semanticSearch", args).await
    }

    pub async fn search(&self, query: &str, min_score: Option<f64>) -> Vec<(String, f64)> {
        let mut args = json!({"query": query, "confirmed": true});
        if let Some(m) = min_score {
            args["minScore"] = json!(m);
        }
        hits(
            &self
                .try_search(args)
                .await
                .unwrap_or_else(|e| panic!("ai.semanticSearch: {e:?}")),
        )
    }

    /// Kennung einer Adresse.
    pub fn id(&self, path: &str) -> i64 {
        self.file()
            .conn()
            .query_row("SELECT id FROM urls WHERE address = ?1", [url(path)], |r| {
                r.get(0)
            })
            .unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    pub async fn recrawl(&self, path: &str) {
        outcome(
            &self.app,
            "crawl.recrawl",
            json!({"selection": {"kind": "ids", "ids": [self.id(path)]}}),
        )
        .await
        .unwrap_or_else(|e| panic!("crawl.recrawl: {e:?}"));
    }

    /// Zeilen einer Ansicht des Tabs „Content“ als Spalte → Wert.
    pub async fn rows(&self, filter: &str, columns: &[&str]) -> Vec<BTreeMap<String, Value>> {
        let spec = json!({"kind": "tab", "tab": "Content", "filter": filter, "search": null, "sort": [], "segment": null, "compare": null});
        let open = json!({"spec": spec, "columns": columns});
        let mut h = call(&self.app, "view.open", open.clone()).await;
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = wait_op(&self.app, op).await;
            h = call(&self.app, "view.open", open).await;
        }
        let rows = call(
            &self.app,
            "view.rows",
            json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 500, "columns": columns}),
        )
        .await;
        let out: Vec<BTreeMap<String, Value>> = rows["cells"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                columns
                    .iter()
                    .map(|c| c.to_string())
                    .zip(r.as_array().unwrap().iter().cloned())
                    .collect()
            })
            .collect();
        let _ = try_call(&self.app, "view.close", json!({"viewId": h["viewId"]})).await;
        out
    }

    /// Adressen eines Filters des Tabs „Content“, sortiert.
    pub async fn addresses(&self, filter: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .rows(filter, &["Address"])
            .await
            .iter()
            .map(|r| text(&r["Address"]))
            .collect();
        out.sort();
        out
    }

    /// Werte der semantischen Spalten je Adresse.
    pub async fn scores(&self) -> BTreeMap<String, Scores> {
        const C: [&str; 6] = [
            "Address",
            "Closest Semantically Similar Address",
            "Semantic Similarity Score",
            "No. Semantically Similar",
            "Semantic Relevance Score",
            "Embedding Status",
        ];
        self.rows("All", &C)
            .await
            .into_iter()
            .map(|r| {
                let s = Scores {
                    closest: text(&r[C[1]]),
                    score: number(&r[C[2]]),
                    similar: number(&r[C[3]]).map(|n| n as u64),
                    relevance: number(&r[C[4]]),
                    status: text(&r[C[5]]),
                };
                (text(&r[C[0]]), s)
            })
            .collect()
    }

    /// Eintrag eines Filters aus `catalog.filterCounts`.
    pub async fn filter(&self, filter: &str) -> Value {
        let counts = call(&self.app, "catalog.filterCounts", json!({})).await;
        counts["filters"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|f| f["tab"] == "Content" && f["filter"]["id"] == filter)
            .unwrap_or_else(|| panic!("Filter {filter} fehlt"))["filter"]
            .clone()
    }

    /// Bulk-Export als CSV: Kopfzeile und Zeilen. Vorher läuft die ganze Crawl-Analyse, die OUT-052 voraussetzt.
    pub async fn bulk(&self, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
        outcome(&self.app, "analysis.start", json!({"steps": null}))
            .await
            .unwrap_or_else(|e| panic!("analysis.start: {e:?}"));
        let dir = tempfile::tempdir().unwrap();
        let r = self
            .try_bulk(name, dir.path(), "csv")
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        table(&std::fs::read_to_string(r["path"].as_str().unwrap()).unwrap())
    }

    pub async fn try_bulk(&self, name: &str, dir: &Path, format: &str) -> Result<Value, CmdError> {
        outcome(
            &self.app,
            "export.bulk",
            json!({"name": name, "dir": dir, "format": format, "singleWorkbook": false}),
        )
        .await
    }

    /// Gespeicherte Sätze.
    pub fn sets(&self) -> Vec<(EmbeddingSource, u64)> {
        let sets = os_store::ai::embeddings::sets(self.file().conn()).unwrap();
        sets.into_iter().map(|s| (s.source, s.vectors)).collect()
    }

    /// Protokollzeilen der Aufgabe `embedding`: (Anbieter, Modell, Status, Cache-Treffer, Kosten, Schwärzungen, Text der Zeile).
    pub fn log(&self) -> Vec<LogRow> {
        let f = self.file();
        let mut stmt = f
            .conn()
            .prepare("SELECT provider, model, status, cache_hit, cost_microusd, redactions FROM ai_requests WHERE task = 'embedding' ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok(LogRow {
                    provider: r.get(0)?,
                    model: r.get(1)?,
                    status: r.get(2)?,
                    cache_hit: r.get(3)?,
                    cost: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    redactions: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                })
            })
            .unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogRow {
    pub provider: String,
    pub model: String,
    pub status: String,
    pub cache_hit: bool,
    pub cost: i64,
    pub redactions: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scores {
    pub closest: String,
    pub score: Option<f64>,
    pub similar: Option<u64>,
    pub relevance: Option<f64>,
    pub status: String,
}

pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Zahl einer Zelle, gleich ob als Zahl oder Text geliefert.
pub fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

pub fn hits(v: &Value) -> Vec<(String, f64)> {
    v["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| (text(&h["address"]), h["score"].as_f64().unwrap()))
        .collect()
}

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Vergleich mit einem Wert der Tabelle, die drei Nachkommastellen zeigt (INTEG-181).
pub fn shown(table: f64, exact: f64) -> bool {
    (table - exact).abs() <= 0.000_501
}

pub fn budget(c: &mut CrawlConfig, micro: u64) {
    c.ai.budget.crawl = MicroUsd(micro);
}

/// CSV nach RFC 4180.
pub fn table(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let (mut rows, mut row, mut field, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    let header = if rows.is_empty() {
        Vec::new()
    } else {
        rows.remove(0)
    };
    (header, rows)
}
