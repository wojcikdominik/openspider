//! Unabhängige Abnahme M4-R01 (os-app): Redirect-Mapping mit echten Crawls einer alten und einer neuen Website, ai-mock und
//! den Commands der Ansicht. Erwartungen nur aus `docs/spec/08-ai.md` (AI-080 bis AI-084 und worauf sie verweisen: AI-012,
//! AI-013, AI-015, AI-018, AI-037); der Code wurde nur für Command-Namen und Typen gelesen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acceptance_d05_support::{
    body, call, crawl_path, input_text, outcome, profile, q_i64, repo_file, ro, serial,
    start_crawl, try_call, wait_op, wait_state,
};
use os_app::dto::OpState;
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::settings::AppSettings;
use os_model::{CrawlConfig, CrawlState};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const OLD: &str = "http://www.alt.example";
const NEW: &str = "http://www.neu.example";
/// Dimensionen des ai-mock ohne Angabe in der Anfrage.
const DIMS: usize = 768;

// ---------------------------------------------------------------------------------------------------------------
// Websites

struct Page {
    path: &'static str,
    title: String,
    h1: String,
    text: String,
    noindex: bool,
}

fn page(path: &'static str, title: &str, text: &str) -> Page {
    Page {
        path,
        title: title.into(),
        h1: format!("Kopf {title}"),
        text: text.into(),
        noindex: false,
    }
}

fn noindex(mut p: Page) -> Page {
    p.noindex = true;
    p
}

/// Text mit einem Merkmal am Anfang und einem weit hinter den ersten 600 Zeichen.
fn long(id: &str) -> String {
    format!(
        "MOCK-ID:{id} MARK-ANFANG-{id} {} MARK-ENDE-{id}",
        "Ein Satz über das alte Angebot der Seite. ".repeat(40)
    )
}

fn old_pages() -> Vec<Page> {
    vec![
        page("/kontakt.html", "Kontakt alt", "Kontakt"),
        page("/produkte/Gruene_Jacke.html", "Jacke", "Jacke"),
        page("/p/77.html", "Zelt Nordwind kaufen", "Zelt"),
        page("/mode/sneaker.html", "Mode Schuhe", &long("r01t-mode")),
        page("/sport/sneaker.html", "Sport Schuhe", &long("r01t-sport")),
        page("/alt/sneaker.html", "Alte Schuhe", &long("r01t-alt")),
        page("/alt/geheim.html", "Geheimes", "Geheim"),
        page("/alt/schuhe/modell-x.html", "Modell X", "Modell"),
        noindex(page("/verborgen/lampe.html", "Alte Lampe", "Lampe")),
    ]
}

fn new_pages() -> Vec<Page> {
    vec![
        page("/kontakt.html", "Kontakt neu", "Kontakt"),
        page("/shop/gruene-jacke/", "Grüne Jacke", "Jacke"),
        page("/shop/lampe/", "Lampe", "Lampe"),
        page("/ausruestung/zelt/", "Zelt Nordwind  kaufen", "Zelt"),
        page("/damen/sneaker/", "Damen", "MARK-ZIEL-DAMEN"),
        page("/herren/sneaker/", "Herren", "MARK-ZIEL-HERREN"),
        noindex(page("/intern/geheim.html", "Intern", "Geheim")),
        page("/schuhe/", "Alle Schuhe", "Schuhe"),
    ]
}

fn write_host(root: &Path, host: &str, pages: &[Page]) {
    let base = root.join("hosts").join(host);
    let put = |path: &str, html: String| {
        let mut file = base.clone();
        path.split('/')
            .filter(|s| !s.is_empty())
            .for_each(|s| file.push(s));
        if path.ends_with('/') {
            file.push("index.html");
        }
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, html).unwrap();
    };
    let links: String = pages
        .iter()
        .map(|p| format!("<a href=\"{}\">x</a> ", p.path))
        .collect();
    put(
        "/",
        format!("<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Start {host}</title></head><body>{links}</body></html>"),
    );
    for p in pages {
        let robots = if p.noindex {
            "<meta name=\"robots\" content=\"noindex\">"
        } else {
            ""
        };
        put(
            p.path,
            format!(
                "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{}</title>{robots}</head>\
                 <body><main><h1>{}</h1><p>{}</p></main></body></html>",
                p.title, p.h1, p.text
            ),
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Aufbau

struct Bench {
    mock: AiMock,
    server: MockServer,
    _site: TestSite,
    _site_dir: tempfile::TempDir,
    dir: tempfile::TempDir,
    app: App,
    old: PathBuf,
    new: PathBuf,
}

fn choice(of: usize, value: &str, p: f64) -> Value {
    let values: Vec<String> = (1..=of)
        .map(|i| format!("c{i}"))
        .chain(["none".to_string()])
        .collect();
    let rest = (1.0 - p) / of as f64;
    let probabilities: Vec<Value> = values
        .iter()
        .map(|v| json!({ "value": v, "probability": if v == value { p } else { rest } }))
        .collect();
    json!({ "default": { "type": "choice", "choice": value, "probabilities": probabilities, "confidence": p } })
}

fn answers() -> Value {
    json!({
        "r01t-mode": choice(2, "c2", 0.93),
        "r01t-sport": choice(2, "c1", 0.6),
        "r01t-alt": choice(2, "none", 0.9),
    })
}

struct Setup {
    old: Vec<Page>,
    new: Vec<Page>,
    answers: Value,
    threshold: u64,
    embeddings: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            old: old_pages(),
            new: new_pages(),
            answers: answers(),
            threshold: 1_000_000,
            embeddings: false,
        }
    }
}

fn openai(model: &str, endpoint: &str) -> TaskModelConfig {
    TaskModelConfig {
        model: Some(ModelChoice {
            provider: "openai".into(),
            model: model.into(),
            endpoint: endpoint.into(),
        }),
        ..TaskModelConfig::default()
    }
}

fn crawl_config(site: &TestSite, embeddings: bool) -> CrawlConfig {
    let mut c = profile(site, &[]);
    c.network.resolve = vec![format!("*.example=127.0.0.1:{}", site.port())];
    c.ai.enabled = true;
    c.extraction.store_html = true;
    c.embeddings.enabled = embeddings;
    // Die Decisions API liefert die Wahrscheinlichkeiten der Wahl.
    c.ai.tasks
        .insert("redirect-confirm".into(), openai("gpt-6-luna", "decisions"));
    c.ai.tasks.insert(
        "embedding".into(),
        openai("text-embedding-3-small", "embeddings"),
    );
    c
}

impl Bench {
    /// Crawlt die alte und danach die neue Website; die neue bleibt geöffnet.
    async fn new(s: Setup) -> Self {
        let site_dir = tempfile::tempdir().unwrap();
        write_host(site_dir.path(), "www.alt.example", &s.old);
        write_host(site_dir.path(), "www.neu.example", &s.new);
        let site = TestSite::start_dir_with(
            site_dir.path(),
            SiteOptions {
                port: 0,
                log_requests: true,
            },
        )
        .await
        .unwrap();
        let book = tempfile::tempdir().unwrap();
        std::fs::write(book.path().join("r01t.json"), s.answers.to_string()).unwrap();
        let mock = AiMock::from_fragments(book.path()).unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();

        let dir = tempfile::tempdir().unwrap();
        let mut settings = AppSettings::default();
        settings.ai_app.preview_enabled = true;
        settings.ai_app.confirmation_threshold = MicroUsd(s.threshold);
        settings.ai_app.provider_endpoints.insert(
            "openai".into(),
            ProviderEndpoint {
                base_url: Some(format!("{}/v1", server.base_url("openai"))),
                concurrent_requests: 1,
                ..ProviderEndpoint::default()
            },
        );
        let secrets = Arc::new(MemorySecretStore::new());
        secrets.set("ai.openai", "sk-TEST-R01-acceptance-0000000000");
        let config = AppConfig::new(dir.path());
        settings.save(&config.paths.settings).unwrap();
        crawl_config(&site, s.embeddings)
            .save_default(&config.paths.settings)
            .unwrap();
        let app = App::new(config.with_secrets(secrets)).unwrap();
        let mut paths = Vec::new();
        for start in [OLD, NEW] {
            start_crawl(&app, &format!("{start}/")).await;
            wait_state(&app, CrawlState::Completed, Duration::from_secs(90)).await;
            paths.push(crawl_path(&app));
        }
        assert_ne!(paths[0], paths[1]);
        let new = paths.pop().unwrap();
        let old = paths.pop().unwrap();
        Bench {
            mock,
            server,
            _site: site,
            _site_dir: site_dir,
            dir,
            app,
            old,
            new,
        }
    }

    fn settings(&self) -> Value {
        json!({
            "source": { "kind": "crawl", "path": self.old },
            "hostRewrites": [{ "from": "www.alt.example", "to": "www.neu.example" }],
        })
    }
    fn list(&self, name: &str, text: &str) -> Value {
        let path = self.dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        json!({
            "source": { "kind": "list", "path": path },
            "hostRewrites": [{ "from": "www.alt.example", "to": "www.neu.example" }],
        })
    }
    async fn plan(&self, settings: Value) {
        call(&self.app, "ai.redirectsPlan", settings).await;
    }
    async fn consent(&self) -> Value {
        let view = call(&self.app, "ai.consentStatus", Value::Null).await;
        let keys: Vec<Value> = view["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        call(&self.app, "ai.consentGrant", json!({ "grant": keys })).await;
        view
    }
    async fn run(&self) -> Value {
        outcome(&self.app, "ai.redirectsRun", json!({ "confirmed": true }))
            .await
            .expect("Lauf")
    }
    /// Planung, Einwilligung und Lauf wie in der Ansicht.
    async fn map(&self, settings: Value) -> Value {
        self.plan(settings).await;
        self.consent().await;
        self.run().await
    }
    async fn view(&self) -> Value {
        call(&self.app, "ai.redirectsList", json!({ "limit": 1000 })).await
    }
    async fn rows(&self) -> BTreeMap<String, Value> {
        let view = self.view().await;
        let rows = view["rows"].as_array().unwrap();
        let out: BTreeMap<String, Value> = rows
            .iter()
            .map(|r| (r["oldAddress"].as_str().unwrap().to_string(), r.clone()))
            .collect();
        assert_eq!(out.len(), rows.len(), "jede alte Adresse genau einmal");
        out
    }
    async fn row(&self, path: &str) -> Value {
        self.rows()
            .await
            .remove(&format!("{OLD}{path}"))
            .unwrap_or_else(|| panic!("{path} fehlt"))
    }
    async fn set_budget(&self, micro: u64) {
        let mut dto = call(&self.app, "config.get", Value::Null).await;
        dto["config"]["ai"]["budget"]["crawl"] = json!(micro);
        call(&self.app, "config.set", dto).await;
    }
    async fn export(&self, options: Value) -> (Value, String) {
        let path = self.dir.path().join("ausgabe.txt");
        let mut args = options;
        args["path"] = json!(path);
        let out = call(&self.app, "ai.redirectsExport", args).await;
        (out, std::fs::read_to_string(path).unwrap())
    }
    fn posts(&self, end: &str) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path.ends_with(end))
            .collect()
    }
    fn decisions(&self) -> Vec<Value> {
        self.posts("/v1/decisions").iter().map(body).collect()
    }
    /// Alle Anfragen an Anbieter.
    fn sent(&self) -> usize {
        self.posts("/v1/decisions").len()
            + self.posts("/v1/responses").len()
            + self.posts("/v1/embeddings").len()
    }
    async fn control(&self, path: &str, body: Value) {
        let url = format!("{}{path}", self.server.base_url("__mock"));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let r = client.post(url).json(&body).send().await.unwrap();
        assert!(r.status().is_success());
    }
}

const UNCLEAR: [&str; 3] = [
    "/mode/sneaker.html",
    "/sport/sneaker.html",
    "/alt/sneaker.html",
];

fn new(path: &str) -> Value {
    json!(format!("{NEW}{path}"))
}

// ---------------------------------------------------------------------------------------------------------------
// Ganzer Lauf

// spec: AI-080
// spec: AI-081
// spec: AI-082
// spec: AI-083
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relaunch_is_mapped_as_specified() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let rows = b.rows().await;

    // AI-080: alle 200er-HTML-URLs der Quelle, auch die nicht indexierbare, genau einmal.
    let mut want: BTreeSet<String> = old_pages()
        .iter()
        .map(|p| format!("{OLD}{}", p.path))
        .collect();
    want.insert(format!("{OLD}/"));
    assert_eq!(rows.keys().cloned().collect::<BTreeSet<_>>(), want);

    let expect = [
        ("/", "Still Live", Value::Null, Value::Null, Value::Null),
        (
            "/kontakt.html",
            "Still Live",
            Value::Null,
            Value::Null,
            Value::Null,
        ),
        (
            "/produkte/Gruene_Jacke.html",
            "Mapped",
            new("/shop/gruene-jacke/"),
            json!("slug"),
            json!(0.95),
        ),
        (
            "/verborgen/lampe.html",
            "Mapped",
            new("/shop/lampe/"),
            json!("slug"),
            json!(0.95),
        ),
        (
            "/p/77.html",
            "Mapped",
            new("/ausruestung/zelt/"),
            json!("title"),
            json!(0.9),
        ),
        (
            "/mode/sneaker.html",
            "Mapped",
            Value::Null,
            json!("llm"),
            json!(0.93),
        ),
        (
            "/sport/sneaker.html",
            "Review",
            Value::Null,
            json!("llm"),
            json!(0.6),
        ),
        (
            "/alt/sneaker.html",
            "Unmapped",
            Value::Null,
            Value::Null,
            Value::Null,
        ),
        // Der einzige passende Slug ist im Ziel nicht indexierbar.
        (
            "/alt/geheim.html",
            "Unmapped",
            Value::Null,
            Value::Null,
            Value::Null,
        ),
        (
            "/alt/schuhe/modell-x.html",
            "Unmapped",
            Value::Null,
            Value::Null,
            Value::Null,
        ),
    ];
    for (path, status, target, method, confidence) in expect {
        let r = &rows[&format!("{OLD}{path}")];
        assert_eq!(r["mappingStatus"], status, "{path}: {r}");
        assert_eq!(r["oldStatusCode"], 200, "{path}");
        if !target.is_null() || status == "Unmapped" || status == "Still Live" {
            assert_eq!(r["newAddress"], target, "{path}: {r}");
        }
        if !method.is_null() {
            assert_eq!(r["method"], method, "{path}: {r}");
            assert!(
                (r["confidence"].as_f64().unwrap() - confidence.as_f64().unwrap()).abs() < 1e-9,
                "{path}: {r}"
            );
        }
    }
    // AI-082: `c2` ist der zweite Kandidat, `c1` der erste.
    for (path, index) in [("/mode/sneaker.html", 1), ("/sport/sneaker.html", 0)] {
        let r = &rows[&format!("{OLD}{path}")];
        assert_eq!(r["newAddress"], r["candidates"][index]["address"], "{r}");
        assert_eq!(r["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(r["probabilitySource"], "decisions-api", "{r}");
    }
    let view = b.view().await;
    assert_eq!(view["counts"]["Still Live"], 2);
    assert_eq!(view["counts"]["Mapped"], 4);
    assert_eq!(view["counts"]["Review"], 1);
    assert_eq!(view["counts"]["Unmapped"], 3);
}

// spec: AI-081
// spec: AI-082
// acceptance: independent
// Je unklarer Adresse genau eine Anfrage; Werte `c1`…`ck` und `none`, Adressen nur in `description`, Reihenfolge wie in der
// Ansicht; Auszug höchstens 600 Zeichen; kein Seitentext in der Anweisung.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_request_per_unclear_page_with_neutral_values() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    let out = b.map(b.settings()).await;
    assert_eq!(out["requests"], 3, "{out}");
    let bodies = b.decisions();
    assert_eq!(b.sent(), 3);
    let mut seen = BTreeSet::new();
    for body in &bodies {
        let input = input_text(body);
        let path = UNCLEAR
            .iter()
            .find(|p| input.contains(&format!("{OLD}{p}")))
            .unwrap_or_else(|| panic!("unerwartete Anfrage: {input}"));
        assert!(seen.insert(*path), "{path} doppelt");
        let row = b.row(path).await;
        let questions = body["questions"].as_array().unwrap();
        assert_eq!(questions.len(), 1);
        let q = &questions[0];
        let choices = q["choices"].as_array().unwrap();
        let values: Vec<&str> = choices
            .iter()
            .map(|c| c["value"].as_str().unwrap())
            .collect();
        assert_eq!(values, ["c1", "c2", "none"]);
        for (i, candidate) in row["candidates"].as_array().unwrap().iter().enumerate() {
            let d = choices[i]["description"].as_str().unwrap();
            assert!(d.contains(candidate["address"].as_str().unwrap()), "{d}");
            let (title, mark) = if d.contains("/damen/") {
                ("Damen", "MARK-ZIEL-DAMEN")
            } else {
                ("Herren", "MARK-ZIEL-HERREN")
            };
            for part in [title, &format!("Kopf {title}"), mark] {
                assert!(d.contains(part), "{part} fehlt: {d}");
            }
        }
        assert!(input.contains("MARK-ANFANG-"), "{input}");
        assert!(!input.contains("MARK-ENDE-"), "Auszug zu lang: {input}");
        assert!(input.contains("Schuhe"), "Title fehlt: {input}");
        let mut rest = body.clone();
        rest.as_object_mut().unwrap().remove("input");
        rest["questions"][0]["choices"] = Value::Null;
        let rest = rest.to_string();
        assert!(
            !rest.contains("MARK-") && !rest.contains(".example"),
            "{rest}"
        );
    }
}

// spec: AI-082
// spec: AI-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn second_run_sends_nothing_and_new_parameters_send_again() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let before = b.rows().await;
    assert_eq!(b.sent(), 3);
    let out = b.map(b.settings()).await;
    assert_eq!((b.sent(), &out["requests"]), (3, &json!(0)));
    assert_eq!(b.rows().await, before);
    // Ein kürzerer Auszug ändert die Kandidatenparameter und die Eingabe.
    let mut s = b.settings();
    s["excerptChars"] = json!(100);
    b.map(s).await;
    assert_eq!(b.sent(), 6);
}

// spec: AI-037
// spec: AI-082
// acceptance: independent
// Klarstellung 27.12.2026: Ergebnis, Wahrscheinlichkeit und Status stehen im gespeicherten Mapping, nicht in `ai_answers`;
// Protokoll und Vorlage (`ai_questions`, AI-037) wie bei jeder Entscheidung.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn result_of_the_confirmation_is_stored_in_the_mapping() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let one = "SELECT COUNT(*) FROM ai_questions WHERE id = 'redirect-target'";
    assert_eq!(q_i64(&b.new, "SELECT COUNT(*) FROM ai_requests"), 3);
    assert_eq!(q_i64(&b.new, one), 1);
    assert_eq!(q_i64(&b.new, "SELECT COUNT(*) FROM ai_answers"), 0);
    let stored = os_store::ai::redirect_map::all(ro(&b.new).conn()).unwrap();
    for (path, status, p) in [
        ("/mode/sneaker.html", "Mapped", 0.93),
        ("/sport/sneaker.html", "Review", 0.6),
        ("/alt/sneaker.html", "Unmapped", 0.9),
    ] {
        let hits: Vec<_> = stored
            .iter()
            .filter(|r| r.source_address == format!("{OLD}{path}"))
            .collect();
        assert_eq!(hits.len(), 1, "{path}");
        assert_eq!(hits[0].status, status, "{path}");
        let confidence = hits[0].confidence.unwrap();
        assert!((confidence - p).abs() < 1e-9, "{path}: {confidence}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Refusal, Schwellen, manuelle Zuordnung

// spec: AI-082
// spec: AI-083
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refusal_is_review_with_hint() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.control(
        "/scenario",
        json!({ "provider": "openai", "scenario": "refusal", "count": 100 }),
    )
    .await;
    b.map(b.settings()).await;
    for path in UNCLEAR {
        let r = b.row(path).await;
        assert_eq!(r["mappingStatus"], "Review", "{r}");
        assert_eq!(r["hint"]["kind"], "refusal", "{r}");
    }
}

// spec: AI-083
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thresholds_and_fallback_work_without_requests() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let sent = b.sent();
    let set = |accept: f64, review: f64, fallback: &str, page: Value| json!({ "thresholds": { "accept": accept, "review": review, "fallback": fallback, "defaultPage": page } });
    for (accept, review, want) in [
        (0.6, 0.5, "Mapped"),
        (0.61, 0.6, "Review"),
        (0.9, 0.61, "Unmapped"),
    ] {
        call(
            &b.app,
            "ai.redirectsSet",
            set(accept, review, "none", Value::Null),
        )
        .await;
        assert_eq!(b.row("/sport/sneaker.html").await["mappingStatus"], want);
    }
    call(
        &b.app,
        "ai.redirectsSet",
        set(0.85, 0.5, "parent", new("/kontakt.html")),
    )
    .await;
    let r = b.row("/alt/schuhe/modell-x.html").await;
    assert_eq!(r["newAddress"], new("/schuhe/"), "{r}");
    assert_eq!(r["method"], "fallback-parent");
    // Ungültig: Prüfschwelle über Annahmeschwelle, Werte außerhalb 0–1, Standardseite fehlt.
    for bad in [
        set(0.5, 0.6, "none", Value::Null),
        set(1.1, 0.5, "none", Value::Null),
        set(0.85, -0.1, "none", Value::Null),
        set(0.85, 0.5, "default", Value::Null),
    ] {
        assert!(try_call(&b.app, "ai.redirectsSet", bad).await.is_err());
    }
    assert_eq!(b.sent(), sent);
}

// spec: AI-083
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn manual_target_survives_a_new_run() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let before = b.row("/mode/sneaker.html").await;
    let manual = |path: &str, target: Value| json!({ "manual": { "source": format!("{OLD}{path}"), "target": target } });
    for path in ["/mode/sneaker.html", "/alt/geheim.html"] {
        call(&b.app, "ai.redirectsSet", manual(path, new("/schuhe/"))).await;
    }
    b.map(b.settings()).await;
    for path in ["/mode/sneaker.html", "/alt/geheim.html"] {
        let r = b.row(path).await;
        assert_eq!(r["newAddress"], new("/schuhe/"), "{r}");
        assert_eq!(r["method"], "manual");
        assert_eq!(r["confidence"], 1.0);
        assert_eq!(r["mappingStatus"], "Mapped");
        assert_eq!(r["newTitle"], "Alle Schuhe");
    }
    call(
        &b.app,
        "ai.redirectsSet",
        manual("/mode/sneaker.html", Value::Null),
    )
    .await;
    assert_eq!(b.row("/mode/sneaker.html").await, before);
    for bad in ["javascript:alert(1)", "kein ziel"] {
        assert!(
            try_call(&b.app, "ai.redirectsSet", manual("/p/77.html", json!(bad)))
                .await
                .is_err()
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Einwilligung, Kosten, Budget, Abbruch

/// Die offenen Zeilen nennen `status`; alles Deterministische steht fest.
async fn assert_waiting(b: &Bench, status: &str) {
    for path in UNCLEAR {
        let r = b.row(path).await;
        assert_ne!(r["mappingStatus"], "Mapped", "{r}");
        assert_eq!(r["hint"]["status"], status, "{r}");
    }
    assert_eq!(b.row("/p/77.html").await["mappingStatus"], "Mapped");
    assert_eq!(
        b.row("/produkte/Gruene_Jacke.html").await["mappingStatus"],
        "Mapped"
    );
}

// spec: AI-018
// spec: AI-082
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_sent_before_consent() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.plan(b.settings()).await;
    b.run().await;
    assert_eq!(b.sent(), 0);
    assert_waiting(&b, "Pending (consent)").await;
    let view = b.consent().await;
    let asked: Vec<&Value> = view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["row"]["key"]["task"] == "redirect-confirm")
        .collect();
    assert_eq!(asked.len(), 1, "{view}");
    let fields: BTreeSet<&str> = asked[0]["row"]["key"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(fields, BTreeSet::from(["url", "title", "h1", "page_text"]));
    b.run().await;
    assert_eq!(b.sent(), 3);
    assert_eq!(b.row("/mode/sneaker.html").await["mappingStatus"], "Mapped");
    // Widerruf: ein geänderter Auftrag sendet nichts mehr.
    call(
        &b.app,
        "ai.consentGrant",
        json!({ "revokeProvider": "openai" }),
    )
    .await;
    let mut s = b.settings();
    s["excerptChars"] = json!(50);
    b.plan(s).await;
    b.run().await;
    assert_eq!(b.sent(), 3);
}

// spec: AI-012
// spec: AI-082
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn estimate_counts_the_unclear_pages_and_confirmation_is_required() {
    let _s = serial().await;
    let b = Bench::new(Setup {
        threshold: 0,
        ..Setup::default()
    })
    .await;
    b.plan(b.settings()).await;
    b.consent().await;
    let e = call(
        &b.app,
        "ai.costEstimate",
        json!({ "tasks": ["redirect-confirm"] }),
    )
    .await;
    let row = e["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["rows"].as_array().unwrap())
        .find(|r| r["task"] == "redirect-confirm")
        .unwrap_or_else(|| panic!("{e}"));
    assert_eq!(row["items"], 3, "{e}");
    // Der Kostenvoranschlag ist offen: kein Request und keine Zuordnung, bis der Nutzer bestätigt.
    let out = outcome(&b.app, "ai.redirectsRun", json!({ "confirmed": false }))
        .await
        .unwrap();
    assert_eq!((b.sent(), &out["end"]), (0, &json!("NeedsConfirmation")));
    b.run().await;
    assert_eq!(b.sent(), 3);
}

// spec: AI-013
// spec: AI-082
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn budget_is_never_exceeded_and_only_open_pages_follow() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.set_budget(0).await;
    b.map(b.settings()).await;
    assert_eq!(b.sent(), 0);
    assert_waiting(&b, "Budget exceeded").await;
    let mut last = 0;
    for budget in [100_u64, 200, 300, 400, 600] {
        b.set_budget(budget).await;
        b.map(b.settings()).await;
        let spent = q_i64(
            &b.new,
            "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests",
        );
        assert!(
            spent <= i64::try_from(budget).unwrap(),
            "{spent} > {budget}"
        );
        assert!(b.sent() >= last && b.sent() <= 3, "{}", b.sent());
        last = b.sent();
        let open = b
            .rows()
            .await
            .values()
            .filter(|r| r["hint"]["status"] == "Budget exceeded")
            .count();
        assert_eq!(open + last, 3, "Budget {budget}");
    }
    b.set_budget(1_000_000).await;
    b.map(b.settings()).await;
    assert_eq!(
        b.sent(),
        3,
        "erfolgreiche Seiten werden nicht erneut angefragt"
    );
    assert_eq!(b.row("/mode/sneaker.html").await["mappingStatus"], "Mapped");
}

// spec: AI-082
// spec: AI-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_stops_requests_and_the_next_run_completes_the_mapping() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.plan(b.settings()).await;
    b.consent().await;
    b.control(
        "/scenario",
        json!({ "provider": "openai", "scenario": "hold", "count": 1 }),
    )
    .await;
    let op = call(&b.app, "ai.redirectsRun", json!({ "confirmed": true })).await;
    let op = op["opId"].as_str().unwrap().to_string();
    acceptance_d05_support::wait_until("gehaltene Anfrage", Duration::from_secs(60), || {
        b.mock.requests().iter().any(|r| r.held)
    })
    .await;
    call(&b.app, "op.cancel", json!({ "opId": op })).await;
    let status = tokio::time::timeout(Duration::from_secs(60), b.app.ops().wait(&op))
        .await
        .expect("Abbruch endet, obwohl der Anbieter nicht antwortet")
        .unwrap();
    assert_ne!(status.state, OpState::Running);
    b.control("/release", json!({ "provider": "openai" })).await;
    assert_eq!(b.sent(), 1);
    // Kein halbes Ergebnis: Die unklaren Seiten sind nicht zugeordnet.
    let view = b.view().await;
    for r in view["rows"].as_array().unwrap() {
        if UNCLEAR
            .iter()
            .any(|p| r["oldAddress"] == json!(format!("{OLD}{p}")))
        {
            assert!(r["newAddress"].is_null(), "{r}");
            assert_ne!(r["mappingStatus"], "Mapped", "{r}");
        }
    }
    b.run().await;
    assert_eq!(b.sent(), 4);
    assert_eq!(b.row("/mode/sneaker.html").await["mappingStatus"], "Mapped");
    assert_eq!(
        b.row("/sport/sneaker.html").await["mappingStatus"],
        "Review"
    );
}

// spec: AI-081
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_ai_only_the_first_three_methods_run() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.plan(b.settings()).await;
    outcome(&b.app, "ai.redirectsRun", json!({ "withoutAi": true }))
        .await
        .unwrap();
    assert_eq!(b.sent(), 0);
    let r = b.row("/alt/geheim.html").await;
    assert_eq!(r["mappingStatus"], "Unmapped");
    assert_eq!(r["hint"]["kind"], "no-embeddings", "{r}");
    assert_eq!(b.view().await["notes"]["noEmbeddings"], true);
    assert_eq!(b.row("/p/77.html").await["method"], "title");
}

// ---------------------------------------------------------------------------------------------------------------
// Embeddings

fn vector(x: f64, axis: usize) -> Value {
    let mut v = vec![0.0; DIMS];
    v[0] = x;
    v[axis] = (1.0 - x * x).sqrt();
    json!(v)
}

// spec: AI-081
// spec: AI-082
// acceptance: independent
// Alte Seite ohne deterministischen Treffer: Kandidaten nach Ähnlichkeit, Gleichstand nach Adresse, unter 0,5 keiner; diese
// Reihenfolge steht in der Anfrage.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn embedding_candidates_reach_the_request_in_order() {
    let _s = serial().await;
    let mut answer = choice(4, "c2", 0.88);
    answer["embedding"] = vector(1.0, 1);
    let mut book = json!({ "r01t-quelle": answer });
    let mut targets = Vec::new();
    for (id, path, x, axis) in [
        ("r01t-z1", "/n/zwei/", 0.8, 2),
        ("r01t-z2", "/n/drei/", 0.8, 3),
        ("r01t-z3", "/n/eins/", 0.9, 4),
        ("r01t-z4", "/n/vier/", 0.6, 5),
        ("r01t-z5", "/n/fuenf/", 0.4, 6),
    ] {
        book[id] = json!({ "embedding": vector(x, axis) });
        targets.push(page(
            path,
            &format!("Titel {id}"),
            &format!("MOCK-ID:{id} Text"),
        ));
    }
    let b = Bench::new(Setup {
        old: vec![page("/p/1.html", "Etwas Altes", "MOCK-ID:r01t-quelle Text")],
        new: targets,
        answers: book,
        embeddings: true,
        ..Setup::default()
    })
    .await;
    // Die Vektoren der neuen Website stammen aus der Embedding-Funktion (INTEG-180).
    b.consent().await;
    let out = outcome(
        &b.app,
        "ai.semanticRun",
        json!({ "tasks": ["embedding"], "selection": "open", "confirmed": true }),
    )
    .await
    .unwrap();
    if let Some(op) = out["analysis"]["opId"].as_str() {
        wait_op(&b.app, op).await.unwrap();
    }
    b.map(b.settings()).await;
    let r = b.row("/p/1.html").await;
    let got: Vec<&str> = r["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["similarity"].as_f64().is_some_and(|s| s > 0.55))
        .map(|c| c["address"].as_str().unwrap())
        .collect();
    let want = ["/n/eins/", "/n/drei/", "/n/zwei/", "/n/vier/"].map(|p| format!("{NEW}{p}"));
    assert_eq!(got, want, "{r}");
    assert!(!r["candidates"].to_string().contains("/n/fuenf/"), "{r}");
    assert_eq!(r["newAddress"], new("/n/drei/"));
    assert_eq!(r["method"], "llm");
    assert!(
        (r["similarity"].as_f64().unwrap() - 0.8).abs() < 1e-4,
        "{r}"
    );
    assert_eq!(b.view().await["notes"]["noEmbeddings"], false);
    let bodies = b.decisions();
    assert_eq!(bodies.len(), 1);
    let choices = bodies[0]["questions"][0]["choices"].as_array().unwrap();
    for (i, address) in want.iter().enumerate() {
        assert!(choices[i]["description"]
            .as_str()
            .unwrap()
            .contains(address));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Listen und ältere Crawl-Dateien

// spec: AI-080
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_without_content_uses_the_address_only_and_says_so() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    let text = format!(
        "{OLD}/kontakt.html\n{OLD}/x/gruene-jacke.html\n{OLD}/x/gruene-jacke.html\n{OLD}/p/77.html\n"
    );
    b.map(b.list("alt.txt", &text)).await;
    let view = b.view().await;
    assert_eq!(view["rows"].as_array().unwrap().len(), 3, "{view}");
    assert_eq!(view["notes"]["urlFeaturesOnly"], true);
    assert_eq!(view["notes"]["duplicates"], 1);
    assert_eq!(b.row("/kontakt.html").await["mappingStatus"], "Still Live");
    assert_eq!(b.row("/x/gruene-jacke.html").await["method"], "slug");
    assert_eq!(b.row("/p/77.html").await["mappingStatus"], "Unmapped");
    // Mit der Spalte Title greift das Verfahren `title`.
    let text = format!("Address,Title\n{OLD}/p/77.html,Zelt Nordwind kaufen\n");
    b.map(b.list("alt.csv", &text)).await;
    assert_eq!(b.view().await["notes"]["urlFeaturesOnly"], false);
    let r = b.row("/p/77.html").await;
    assert_eq!(
        (&r["method"], &r["newAddress"]),
        (&json!("title"), &new("/ausruestung/zelt/"))
    );
}

// spec: AI-080
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn source_and_target_filters_restrict_the_mapping() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    let mut s = b.settings();
    s["sourceRegex"] = json!("/(p|mode|produkte)/");
    s["targetRegex"] = json!("/(herren|ausruestung)/");
    b.map(s).await;
    // Vom Filter ausgenommene Quellen stehen auf `Excluded`; Ziele außerhalb des Filters werden nie Kandidat.
    assert_eq!(
        b.row("/verborgen/lampe.html").await["mappingStatus"],
        "Excluded"
    );
    assert_eq!(b.row("/p/77.html").await["mappingStatus"], "Mapped");
    assert_eq!(
        b.row("/produkte/Gruene_Jacke.html").await["mappingStatus"],
        "Unmapped"
    );
    let r = b.row("/mode/sneaker.html").await;
    assert_eq!(
        (&r["method"], &r["newAddress"]),
        (&json!("slug"), &new("/herren/sneaker/"))
    );
    assert_eq!(b.sent(), 0);
}

// spec: AI-080
// acceptance: independent
// Eine frühere Crawl-Datei ist fast immer älter als das Programm: Sie wird gelesen und bleibt Byte für Byte unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn older_crawl_files_are_read_and_never_changed() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    let folder = b.dir.path().join("alte-crawls");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["schema-v1", "schema-v2", "schema-v5-html", "schema-v6-html"] {
        let path = folder.join(format!("{name}.ospider"));
        std::fs::copy(
            repo_file(&format!("tests/fixtures/crawl-files/{name}.ospider")),
            &path,
        )
        .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let settings = json!({ "source": { "kind": "crawl", "path": path } });
        b.plan(settings).await;
        outcome(&b.app, "ai.redirectsRun", json!({ "withoutAi": true }))
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name} verändert");
        let want = {
            let c = os_store::ai::redirect_map::Connection::open(&path).unwrap();
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM urls WHERE is_internal = 1 AND content_class = 'HTML' AND status_code = 200",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            n
        };
        assert!(want > 0, "{name} ohne Seiten");
        assert_eq!(
            b.rows().await.len(),
            usize::try_from(want).unwrap(),
            "{name}"
        );
    }
}

// spec: AI-080
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn older_crawl_file_can_be_the_target() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    let path = b.dir.path().join("ziel.ospider");
    std::fs::copy(
        repo_file("tests/fixtures/crawl-files/schema-v5-html.ospider"),
        &path,
    )
    .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut s = b.list("alt.txt", &format!("{OLD}/seiten/about.php\n"));
    s["target"] = json!(path);
    b.map(s).await;
    let r = b.row("/seiten/about.php").await;
    assert_eq!(r["newAddress"], "http://html.test/about.html", "{r}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let (_, csv) = b.export(json!({ "format": "csv" })).await;
    assert!(csv.contains("http://html.test/about.html"), "{csv}");
}

// spec: AI-080
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unreadable_sources_are_refused_and_keep_the_mapping() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let before = b.rows().await;
    for name in ["schema-v99", "corrupt", "not-a-crawl", "gibt-es-nicht"] {
        let path = repo_file(&format!("tests/fixtures/crawl-files/{name}.ospider"));
        let s = json!({ "source": { "kind": "crawl", "path": path } });
        let r = try_call(&b.app, "ai.redirectsPlan", s).await;
        assert!(r.is_err(), "{name}");
    }
    for bad in [
        json!({ "maxCandidates": 0 }),
        json!({ "maxCandidates": 11 }),
        json!({ "minSimilarity": 1.5 }),
        json!({ "sourceRegex": "(" }),
    ] {
        let mut s = b.settings();
        for (k, v) in bad.as_object().unwrap() {
            s[k] = v.clone();
        }
        assert!(
            try_call(&b.app, "ai.redirectsPlan", s).await.is_err(),
            "{bad}"
        );
    }
    assert_eq!(b.rows().await, before);
}

// ---------------------------------------------------------------------------------------------------------------
// Export

// spec: AI-084
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn export_holds_exactly_the_chosen_rows() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let mapped = [
        "/mode/sneaker.html",
        "/p/77.html",
        "/produkte/Gruene_Jacke.html",
        "/verborgen/lampe.html",
    ];
    for (review, want) in [(false, 4), (true, 5)] {
        let (out, csv) = b
            .export(json!({ "format": "csv", "includeReview": review, "statusCode": 308 }))
            .await;
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').lines().collect();
        assert_eq!(lines[0], "Source,Target,Status Code");
        assert_eq!(
            (lines.len() - 1, &out["written"]),
            (want, &json!(want)),
            "{csv}"
        );
        assert!(mapped.iter().all(|p| csv.contains(p)), "{csv}");
        assert_eq!(csv.contains("/sport/sneaker.html"), review);
        assert!(lines[1..].iter().all(|l| l.contains("308")));
        assert!(!csv.contains("/kontakt.html") && !csv.contains("/alt/geheim.html"));
    }
    for bad in [200, 302, 404] {
        let r = try_call(
            &b.app,
            "ai.redirectsExport",
            json!({ "format": "csv", "statusCode": bad, "path": b.dir.path().join("x.csv") }),
        )
        .await;
        assert!(r.is_err(), "{bad}");
    }
    assert!(!b.dir.path().join("x.csv").exists());
}

// spec: AI-084
// acceptance: independent
// Manuelle Ziele, die Kette, Schleife und ein nicht indexierbares Ziel ergeben: Prüfung, Bericht und Datei stimmen überein.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn checks_cover_manual_targets_and_the_report_file() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let set = |from: &str, to: &str| json!({ "manual": { "source": format!("{OLD}{from}"), "target": format!("{NEW}{to}") } });
    for (from, to) in [
        // Kette: Ziel ist nach dem Umzug selbst Quelle.
        ("/alt/geheim.html", "/p/77.html"),
        // Schleife.
        ("/mode/sneaker.html", "/sport/sneaker.html"),
        ("/sport/sneaker.html", "/mode/sneaker.html"),
        // Nicht indexierbar bzw. im Ziel unbekannt.
        ("/alt/schuhe/modell-x.html", "/intern/geheim.html"),
        ("/alt/sneaker.html", "/gibt-es-nicht"),
    ] {
        call(&b.app, "ai.redirectsSet", set(from, to)).await;
    }
    let check = call(&b.app, "ai.redirectsCheck", json!({ "format": "csv" })).await;
    let has = |issue: &str, path: &str| {
        check["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["issue"] == issue && i["oldAddress"] == json!(format!("{OLD}{path}")))
    };
    assert!(has("chain", "/alt/geheim.html"), "{check}");
    assert!(
        has("loop", "/mode/sneaker.html") && has("loop", "/sport/sneaker.html"),
        "{check}"
    );
    assert!(
        has("target-not-indexable", "/alt/schuhe/modell-x.html"),
        "{check}"
    );
    assert!(has("target-not-indexable", "/alt/sneaker.html"), "{check}");
    let report = b.dir.path().join("bericht.csv");
    let (out, csv) = b
        .export(json!({ "format": "csv", "resolveChains": true, "reportPath": report }))
        .await;
    assert!(!csv.contains("/mode/sneaker.html"), "{csv}");
    let line = csv
        .lines()
        .find(|l| l.contains("/alt/geheim.html"))
        .unwrap();
    assert!(line.contains("/ausruestung/zelt/"), "{line}");
    let report = std::fs::read_to_string(report).unwrap();
    assert!(report
        .trim_start_matches('\u{feff}')
        .starts_with("Issue,Old Address,New Address"));
    assert_eq!(
        report.lines().count() - 1,
        out["issues"].as_array().unwrap().len()
    );
}

// spec: AI-080
// spec: AI-084
// acceptance: independent
// Klarstellung 27.12.2026: Eine Verzeichnisregel nimmt weder eine Seite mit `Still Live` mit (auch nicht, wenn sie im Ziel nicht
// indexierbar ist oder nicht zum Ziel-Filter gehört) noch eine nicht zugeordnete Unterseite.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn directory_rule_never_catches_another_page() {
    let _s = serial().await;
    let b = Bench::new(Setup {
        old: vec![
            page("/galerie/", "Alle Bilder", "Bilder"),
            page("/galerie/archiv.html", "Archiv", "Archiv"),
            page("/team/", "Unser Team", "Team"),
            page("/team/chronik.html", "Chronik", "Chronik"),
            page("/team/ohne-ziel.html", "Ohne Ziel", "Ohne Ziel"),
        ],
        new: vec![
            page("/bilder/", "Alle Bilder", "Bilder"),
            noindex(page("/galerie/archiv.html", "Archiv", "Archiv")),
            page("/menschen/", "Unser Team", "Team"),
            page("/team/chronik.html", "Chronik", "Chronik"),
        ],
        ..Setup::default()
    })
    .await;
    let mut s = b.settings();
    s["targetRegex"] = json!("/(bilder|galerie|menschen)/");
    b.map(s).await;
    let live = ["/galerie/archiv.html", "/team/chronik.html"];
    for path in live {
        assert_eq!(b.row(path).await["mappingStatus"], "Still Live");
    }
    for path in ["/galerie/", "/team/"] {
        assert_eq!(b.row(path).await["mappingStatus"], "Mapped");
    }
    let (_, text) = b.export(json!({ "format": "htaccess" })).await;
    assert_eq!(
        b.row("/team/ohne-ziel.html").await["mappingStatus"],
        "Unmapped"
    );
    let others = [live[0], live[1], "/team/ohne-ziel.html"];
    let mut caught: Vec<&str> = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace().map(|w| w.trim_matches('"'));
        match words.next() {
            Some("Redirect") => {
                let source = words.nth(1).unwrap();
                caught.extend(others.iter().copied().filter(|p| p.starts_with(source)));
            }
            Some("RedirectMatch") => {
                let pattern = words.nth(1).unwrap();
                assert!(pattern.starts_with('^') && pattern.ends_with('$'), "{line}");
                assert!(
                    ["^/galerie/$", "^/team/$"].contains(&&*pattern.replace('\\', "")),
                    "{line}"
                );
            }
            _ => {}
        }
    }
    assert!(
        text.contains("/galerie/") && text.contains("/team/"),
        "{text}"
    );
    assert!(caught.is_empty(), "weitergeleitet: {caught:?}\n{text}");
}

// spec: AI-084
// acceptance: independent
// Klarstellung 27.12.2026: `/kontakt.html` ist `Still Live`, `/Kontakt.html` wird umgeleitet. Im `map`-Block (ab 500 Einträgen)
// darf die alte Schreibweise kein Schlüssel ohne regulären Ausdruck sein: nginx leitete sonst die neue Seite auf sich selbst um.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nginx_map_from_the_app_spares_the_live_spelling() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    let mut list = format!("{OLD}/Kontakt.html\n{OLD}/kontakt.html\n");
    for i in 0..500 {
        list += &format!("{OLD}/ablage/{i}.html\n");
    }
    let mut s = b.list("gross.txt", &list);
    s["thresholds"] = json!({ "fallback": "default", "defaultPage": new("/schuhe/") });
    b.plan(s).await;
    outcome(&b.app, "ai.redirectsRun", json!({ "withoutAi": true }))
        .await
        .unwrap();
    assert_eq!(b.row("/kontakt.html").await["mappingStatus"], "Still Live");
    let r = b.row("/Kontakt.html").await;
    assert_eq!(r["mappingStatus"], "Mapped", "{r}");
    assert_eq!(r["newAddress"], new("/kontakt.html"));
    let (out, text) = b
        .export(json!({ "format": "nginx", "includeFallback": true }))
        .await;
    assert_eq!(out["written"], 501, "{}", out["issues"]);
    assert!(text.lines().any(|l| l.starts_with("map ")));
    assert!(text.contains("Kontakt"), "Regel fehlt");
    for line in text.lines() {
        let key = line.split_whitespace().next().unwrap_or("");
        let key = key.trim_matches('"');
        assert!(!key.eq_ignore_ascii_case("/kontakt.html"), "{line}");
    }
}

// spec: AI-080
// acceptance: independent
// Das Ergebnis steht in der Crawl-Datei und ist nach erneutem Öffnen da.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mapping_is_kept_in_the_crawl_file() {
    let _s = serial().await;
    let b = Bench::new(Setup::default()).await;
    b.map(b.settings()).await;
    let before = b.rows().await;
    call(&b.app, "crawl.clear", Value::Null).await;
    call(
        &b.app,
        "crawl.open",
        json!({ "kind": "path", "path": b.new }),
    )
    .await;
    assert_eq!(b.rows().await, before);
    assert_eq!(
        os_store::ai::redirect_map::all(ro(&b.new).conn())
            .unwrap()
            .len(),
        before.len()
    );
    // Die alte Datei enthält davon nichts.
    assert_eq!(q_i64(&b.old, "SELECT COUNT(*) FROM ai_redirect_map"), 0);
}
