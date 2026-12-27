//! Unabhängige Abnahme M4-C02, Teil 2: KI-Werkzeuge über den MCP-Server der App (`run_decisions`, `redirect_mapping`).
//!
//! Soll nur aus `docs/spec/10-agent-interface.md` (AGENT-030 mit Nachtrag 26.11.2026 und Klarstellung 27.12.2026, AGENT-003,
//! AGENT-004, AGENT-020) und `docs/spec/08-ai.md` (AI-018, AI-020, AI-080 bis AI-083). Vom Code nur Werkzeugnamen, Schemas,
//! Command-Namen und Antwortfelder.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_c02_support;
mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acceptance_c02_support::{crawl_id, Mcp, BUILT};
use acceptance_d05_support::*;
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::config::{ModelChoice, ProviderEndpoint, TaskModelConfig};
use os_model::settings::AppSettings;
use os_model::{Clock, CrawlState, SystemClock, Timestamp};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

// ---------------------------------------------------------------------------------------------------------------
// run_decisions

// spec: AGENT-030 [M4]
// spec: AGENT-020 [M4]
// acceptance: independent
// Laufender Crawl im eigenen Prozess → `busy`; nach dem Pausieren Voranschlag, dann Lauf. Der Crawl bleibt pausiert.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_own_running_crawl_is_busy_and_a_paused_one_is_not() {
    let _s = serial().await;
    let (mock, site) = (Mock::start().await, ai_site().await);
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[question("c02-a", &["url", "title"])]);
    cfg.ai.auto_run.0 = false;
    cfg.speed.max_urls_per_sec = Some(3.0);
    h.profile(&cfg);
    let mcp = Mcp::start(&h.app).await;
    start_crawl(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until("10 gecrawlte URLs", Duration::from_secs(60), || {
        q_i64(&path, CRAWLED) >= 10
    })
    .await;
    let id = crawl_id(&path);
    for confirm in [false, true] {
        let a = mcp
            .call("run_decisions", json!({"crawl_id": id, "confirm": confirm}))
            .await;
        a.assert_busy("laufender Crawl");
    }
    assert_eq!(state(&h.app), Some(CrawlState::Running));
    assert_eq!(mock.provider_requests(), 0);
    assert_eq!(q_i64(&path, "SELECT COUNT(*) FROM ai_runs"), 0);

    call(&h.app, "crawl.pause", Value::Null).await;
    wait_state(&h.app, CrawlState::Paused, Duration::from_secs(30)).await;
    let (crawled, fetched) = (q_i64(&path, CRAWLED), page_fetches(&site));
    let scope = in_scope_addresses(&path);
    assert!(!scope.is_empty() && scope.len() < 22, "{scope:?}");

    let a = mcp.call("run_decisions", json!({"crawl_id": id})).await;
    assert_eq!(a.estimate()["requests"], scope.len());
    assert_eq!(mock.provider_requests(), 0);
    let a = mcp
        .call("run_decisions", json!({"crawl_id": id, "confirm": true}))
        .await;
    assert_eq!(a.done()["requests"], scope.len());
    let sent: BTreeSet<String> = mock.decision_urls().into_iter().collect();
    assert_eq!(sent, scope);
    assert_eq!(mock.provider_requests(), scope.len());

    let status = mcp.call("crawl_status", json!({"crawl_id": id})).await;
    assert!(!status.is_error, "{}", status.trusted);
    assert_eq!(status.envelope["summary"]["state"], "Paused");
    let _ = os_app::session::poll(&h.app).await;
    assert_eq!(state(&h.app), Some(CrawlState::Paused));
    assert_eq!(q_i64(&path, CRAWLED), crawled, "gecrawlte URLs unverändert");
    assert_eq!(page_fetches(&site), fetched, "nur KI-Requests");
}

/// Alle Antworten der Datei: Adresse, Frage, Status, Antwort, Konfidenz, Quelle, Modell.
fn answers(path: &Path) -> Vec<Vec<String>> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.question_id, a.status, COALESCE(a.answer_json, ''), COALESCE(a.raw_confidence, -1), \
             COALESCE(a.source, ''), COALESCE(a.model, '') FROM ai_answers a JOIN urls u ON u.id = a.url_id ORDER BY 1, 2",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            let confidence: f64 = r.get(4)?;
            Ok(vec![
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                confidence.to_string(),
                r.get(5)?,
                r.get(6)?,
            ])
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

// spec: AGENT-030 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Gleiches Ergebnis wie „KI-Analyse starten“ in der App; die Antwort des Werkzeugs nennt dieselben Werte.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn decisions_equal_the_run_of_the_app() {
    let _s = serial().await;
    let site = ai_site().await;
    let mut runs = Vec::new();
    for over_mcp in [false, true] {
        let mock = Mock::start().await;
        let h = home(&mock, Opts::default());
        let mut cfg = profile(
            &site,
            &[
                question("c02-a", &["url", "title"]),
                question("c02-b", &["url", "title", "h1", "page_text"]),
            ],
        );
        cfg.ai.auto_run.0 = false;
        cfg.extraction.store_html = true;
        h.profile(&cfg);
        crawl_to_end(&h.app, START).await;
        let path = crawl_path(&h.app);
        let mut listed = BTreeMap::new();
        if over_mcp {
            let mcp = Mcp::start(&h.app).await;
            let args = json!({"crawl_id": crawl_id(&path), "confirm": true, "limit": 500});
            let a = mcp.call("run_decisions", args).await;
            a.done();
            for r in a.results() {
                let key = (r["url"].to_string(), r["question"].to_string());
                listed.insert(key, r);
            }
        } else {
            run_ai(&h.app, true).await.expect("KI-Lauf der App");
        }
        let stored = answers(&path);
        for row in stored.iter().filter(|_| over_mcp) {
            let r = &listed[&(json!(row[0]).to_string(), json!(row[1]).to_string())];
            assert_eq!(r["status"], row[2].as_str(), "{r}");
            assert_eq!(r["source"].as_str().unwrap_or(""), row[5], "{r}");
            assert_eq!(r["model"].as_str().unwrap_or(""), row[6], "{r}");
        }
        if over_mcp {
            assert_eq!(listed.len(), stored.len());
        }
        let mut sent: Vec<String> = mock.decisions().into_iter().map(|r| r.body).collect();
        sent.sort();
        runs.push((stored, sent));
    }
    assert_eq!(runs[0].0.len(), 50, "25 Seiten, 2 Fragen");
    assert_eq!(runs[0].0, runs[1].0, "Antworten");
    assert_eq!(runs[0].1, runs[1].1, "Requests");
}

// spec: AGENT-030 [M4]
// acceptance: independent
// Der Server der App folgt dem Schalter „KI“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_server_of_the_app_follows_the_switch() {
    let _s = serial().await;
    let (mock, site) = (Mock::start().await, ai_site().await);
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[question("c02-a", &["url", "title"])]);
    cfg.ai.auto_run.0 = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let id = crawl_id(&crawl_path(&h.app));
    let mcp = Mcp::start(&h.app).await;
    let on = mcp.tools().await;
    assert!(BUILT.iter().all(|t| on.contains(*t)), "{on:?}");
    call(
        &h.app,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": false}}}),
    )
    .await;
    let off = mcp.tools().await;
    let expected: BTreeSet<String> = on
        .iter()
        .filter(|t| !BUILT.contains(&t.as_str()))
        .cloned()
        .collect();
    assert_eq!(off, expected);
    let args = json!({"crawl_id": id, "confirm": true});
    let unknown = mcp.call("c02_gibt_es_nicht", args.clone()).await;
    let a = mcp.call("run_decisions", args).await;
    assert!(a.is_error && unknown.is_error);
    assert_eq!(
        a.trusted.replace("run_decisions", "c02_gibt_es_nicht"),
        unknown.trusted
    );
    assert_eq!(mock.provider_requests(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// redirect_mapping

const OLD: &str = "http://www.alt.example";
const NEW: &str = "http://www.neu.example";

/// Pfad, Title, Text.
type Page = (&'static str, &'static str, &'static str);

const OLD_PAGES: [Page; 6] = [
    ("/kontakt.html", "Kontakt alt", "Kontakt"),
    ("/p/77.html", "Zelt Nordwind kaufen", "Zelt"),
    ("/mode/sneaker.html", "Mode Schuhe", "MOCK-ID:c02t-mode"),
    ("/sport/sneaker.html", "Sport Schuhe", "MOCK-ID:c02t-sport"),
    ("/alt/sneaker.html", "Alte Schuhe", "MOCK-ID:c02t-alt"),
    ("/alt/schuhe/modell-x.html", "Modell X", "Modell"),
];
const NEW_PAGES: [Page; 6] = [
    ("/kontakt.html", "Kontakt neu", "Kontakt"),
    ("/ausruestung/zelt/", "Zelt Nordwind kaufen", "Zelt"),
    ("/shop/lampe/", "Lampe", "Lampe"),
    ("/damen/sneaker/", "Damen", "Damen"),
    ("/herren/sneaker/", "Herren", "Herren"),
    ("/schuhe/", "Alle Schuhe", "Schuhe"),
];

fn write_host(root: &Path, host: &str, pages: &[Page]) {
    let base = root.join("hosts").join(host);
    let links: String = pages
        .iter()
        .map(|p| format!("<a href=\"{}\">x</a> ", p.0))
        .collect();
    let index = format!("Start {host}");
    let all = std::iter::once(("/", index.as_str(), links.as_str())).chain(pages.iter().copied());
    for (path, title, body) in all {
        let mut file = base.clone();
        file.extend(path.split('/').filter(|s| !s.is_empty()));
        if path.ends_with('/') {
            file.push("index.html");
        }
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            file,
            format!(
                "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{title}</title></head>\
                 <body><main><h1>Kopf {title}</h1><p>{body}</p></main></body></html>"
            ),
        )
        .unwrap();
    }
}

fn choice(value: &str, p: f64) -> Value {
    let probabilities: Vec<Value> = ["c1", "c2", "none"]
        .iter()
        .map(|v| json!({"value": v, "probability": if *v == value { p } else { (1.0 - p) / 2.0 }}))
        .collect();
    json!({"default": {"type": "choice", "choice": value, "probabilities": probabilities, "confidence": p}})
}

struct Relaunch {
    mock: AiMock,
    _server: MockServer,
    _site: TestSite,
    _dirs: [tempfile::TempDir; 3],
    app: App,
    /// Erster und zweiter Crawl der alten Website, Crawl der neuen (geöffnet).
    paths: Vec<PathBuf>,
}

/// Im zweiten Crawl der alten Website fehlt `/p/77.html`, und `/extra/lampe.html` ist dazugekommen.
async fn relaunch() -> Relaunch {
    let root = tempfile::tempdir().unwrap();
    write_host(root.path(), "www.alt.example", &OLD_PAGES);
    write_host(root.path(), "www.neu.example", &NEW_PAGES);
    let options = SiteOptions {
        port: 0,
        log_requests: true,
    };
    let site = TestSite::start_dir_with(root.path(), options)
        .await
        .unwrap();
    let book = tempfile::tempdir().unwrap();
    let answers = json!({
        "c02t-mode": choice("c2", 0.93),
        "c02t-sport": choice("c1", 0.6),
        "c02t-alt": choice("none", 0.9),
    });
    std::fs::write(book.path().join("c02t.json"), answers.to_string()).unwrap();
    let mock = AiMock::from_fragments(book.path()).unwrap();
    let server = MockServer::start(mock.registrations()).await.unwrap();

    let home = tempfile::tempdir().unwrap();
    let mut settings = AppSettings::default();
    settings.ai_app.preview_enabled = true;
    settings.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            base_url: Some(format!("{}/v1", server.base_url("openai"))),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    let mut cfg = profile(&site, &[]);
    cfg.network.resolve = vec![format!("*.example=127.0.0.1:{}", site.port())];
    cfg.ai.enabled = true;
    cfg.extraction.store_html = true;
    cfg.embeddings.enabled = false;
    cfg.ai.tasks.insert(
        "redirect-confirm".into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: "openai".into(),
                model: "gpt-6-luna".into(),
                endpoint: "decisions".into(),
            }),
            ..TaskModelConfig::default()
        },
    );
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", TEST_KEY);
    let config = AppConfig::new(home.path());
    settings.save(&config.paths.settings).unwrap();
    cfg.save_default(&config.paths.settings).unwrap();
    let app = App::new(config.with_secrets(secrets)).unwrap();

    let mut paths = Vec::new();
    for (i, start) in [OLD, OLD, NEW].into_iter().enumerate() {
        if i == 1 {
            let mut pages: Vec<Page> = OLD_PAGES
                .into_iter()
                .filter(|p| p.0 != "/p/77.html")
                .collect();
            pages.push(("/extra/lampe.html", "Zusatz", "Zusatz"));
            write_host(root.path(), "www.alt.example", &pages);
        }
        start_crawl(&app, &format!("{start}/")).await;
        wait_state(&app, CrawlState::Completed, Duration::from_secs(90)).await;
        paths.push(crawl_path(&app));
    }
    assert_eq!(paths.iter().collect::<BTreeSet<_>>().len(), 3);
    Relaunch {
        mock,
        _server: server,
        _site: site,
        _dirs: [root, book, home],
        app,
        paths,
    }
}

impl Relaunch {
    fn sent(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method == "POST")
            .count()
    }

    fn args(&self, old: usize, confirm: bool) -> Value {
        json!({
            "old_crawl": crawl_id(&self.paths[old]), "new_crawl": crawl_id(&self.paths[2]),
            "confirm": confirm, "limit": 500,
        })
    }

    /// Einstellungen der Ansicht für den ersten Crawl der alten Website.
    async fn plan(&self, rewrites: Value) {
        call(
            &self.app,
            "ai.redirectsPlan",
            json!({
                "source": {"kind": "crawl", "path": self.paths[0]},
                "hostRewrites": rewrites,
            }),
        )
        .await;
    }

    async fn consent(&self) {
        let view = call(&self.app, "ai.consentStatus", Value::Null).await;
        let keys: Vec<Value> = view["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        assert!(!keys.is_empty(), "{view}");
        call(&self.app, "ai.consentGrant", json!({"grant": keys})).await;
    }

    async fn view(&self) -> BTreeMap<String, Value> {
        let v = call(&self.app, "ai.redirectsList", json!({"limit": 1000})).await;
        by_path(v["rows"].as_array().unwrap())
    }
}

const COLUMNS: [&str; 9] = [
    "oldAddress",
    "oldStatusCode",
    "oldTitle",
    "newAddress",
    "newTitle",
    "method",
    "confidence",
    "mappingStatus",
    "alternatives",
];

/// Zeilen nach altem Pfad, nur die Spalten aus AI-083.
fn by_path(rows: &[Value]) -> BTreeMap<String, Value> {
    rows.iter()
        .map(|r| {
            let path = r["oldAddress"].as_str().unwrap().strip_prefix(OLD).unwrap();
            let row: BTreeMap<&str, Value> = COLUMNS.iter().map(|c| (*c, r[*c].clone())).collect();
            (path.to_string(), json!(row))
        })
        .collect()
}

fn assert_row(
    rows: &BTreeMap<String, Value>,
    path: &str,
    status: &str,
    method: Option<&str>,
    target: Option<&str>,
) {
    let r = rows.get(path).unwrap_or_else(|| panic!("{path} fehlt"));
    assert_eq!(r["mappingStatus"], status, "{path}: {r}");
    assert_eq!(r["method"], json!(method), "{path}: {r}");
    if let Some(t) = target {
        assert_eq!(r["newAddress"], json!(format!("{NEW}{t}")), "{path}: {r}");
    }
}

// spec: AGENT-030 [M4]
// spec: AI-018 [M4]
// spec: AI-080 [M4]
// spec: AI-081 [M4]
// spec: AI-082 [M4]
// spec: AI-083 [M4]
// acceptance: independent
// Klarstellung 27.12.2026: Ein zweiter Lauf behält gespeicherte Einstellungen und von Hand gesetzte Zuordnungen und rechnet
// alles andere neu; hier gegen einen neueren Crawl der alten Website.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn redirect_mapping_runs_like_the_app_and_keeps_manual_targets() {
    let _s = serial().await;
    let b = relaunch().await;
    let mcp = Mcp::start(&b.app).await;
    b.plan(json!([])).await;

    // Ohne Einwilligung: Datenfluss statt Lauf.
    let a = mcp.call("redirect_mapping", b.args(0, true)).await;
    let text = a.assert_plain_error("ohne Einwilligung").to_lowercase();
    for part in ["openai", "gpt-6-luna", "127.0.0.1"] {
        assert!(text.contains(part), "{part} fehlt: {text}");
    }
    assert_eq!(b.sent(), 0);
    b.consent().await;

    let a = mcp.call("redirect_mapping", b.args(0, false)).await;
    assert_eq!(a.estimate()["requests"], 3, "je unklarer Adresse einer");
    assert_eq!(b.sent(), 0);
    let a = mcp.call("redirect_mapping", b.args(0, true)).await;
    a.done();
    assert_eq!(b.sent(), 3);
    let rows = by_path(&a.results());
    assert_eq!(rows, b.view().await, "dieselben Zeilen wie die Ansicht");
    assert_eq!(rows.len(), OLD_PAGES.len() + 1);
    // Ohne Host-Umschreibung liegt derselbe Pfad auf einem anderen Host und braucht eine Weiterleitung.
    for path in ["/", "/kontakt.html"] {
        assert_row(&rows, path, "Mapped", Some("exact-path"), Some(path));
    }
    assert_row(
        &rows,
        "/p/77.html",
        "Mapped",
        Some("title"),
        Some("/ausruestung/zelt/"),
    );
    assert_row(&rows, "/mode/sneaker.html", "Mapped", Some("llm"), None);
    assert_row(&rows, "/sport/sneaker.html", "Review", Some("llm"), None);
    assert_eq!(rows["/alt/sneaker.html"]["mappingStatus"], "Unmapped");
    for part in ["alt.example", "neu.example", "Nordwind"] {
        assert!(!a.trusted.contains(part), "{part} außerhalb: {}", a.trusted);
    }

    // Der Nutzer stellt in der App die Host-Umschreibung ein und lässt laufen, dann Annahmeschwelle, Ersatzziel und eine
    // Zuordnung von Hand.
    b.plan(json!([{"from": "www.alt.example", "to": "www.neu.example"}]))
        .await;
    outcome(&b.app, "ai.redirectsRun", json!({"confirmed": true}))
        .await
        .expect("Lauf der App");
    assert_row(&b.view().await, "/kontakt.html", "Still Live", None, None);
    let sent = b.sent();
    call(
        &b.app,
        "ai.redirectsSet",
        json!({"thresholds": {"accept": 0.6, "review": 0.5, "fallback": "parent", "defaultPage": null}}),
    )
    .await;
    call(
        &b.app,
        "ai.redirectsSet",
        json!({"manual": {"source": format!("{OLD}/mode/sneaker.html"), "target": format!("{NEW}/schuhe/")}}),
    )
    .await;

    mcp.call("redirect_mapping", b.args(1, false))
        .await
        .estimate();
    let a = mcp.call("redirect_mapping", b.args(1, true)).await;
    a.done();
    assert_eq!(b.sent(), sent, "gleiche Seiten und Kandidaten: 0 Requests");
    let rows = by_path(&a.results());
    assert_eq!(rows, b.view().await);
    assert!(!rows.contains_key("/p/77.html"), "neu berechnet: {rows:?}");
    assert_row(
        &rows,
        "/extra/lampe.html",
        "Mapped",
        Some("slug"),
        Some("/shop/lampe/"),
    );
    assert_row(
        &rows,
        "/mode/sneaker.html",
        "Mapped",
        Some("manual"),
        Some("/schuhe/"),
    );
    assert_eq!(rows["/mode/sneaker.html"]["confidence"], 1.0);
    // Host-Umschreibung, Annahmeschwelle und Ersatzziel gelten weiter.
    assert_row(&rows, "/kontakt.html", "Still Live", None, None);
    assert_row(&rows, "/sport/sneaker.html", "Mapped", Some("llm"), None);
    let fallback = &rows["/alt/schuhe/modell-x.html"];
    assert_eq!(fallback["method"], "fallback-parent", "{fallback}");
    assert_eq!(fallback["newAddress"], json!(format!("{NEW}/schuhe/")));
}

// spec: AGENT-030 [M4]
// spec: AGENT-020 [M4]
// acceptance: independent
// Den neuen Crawl führt ein anderer Prozess: `busy` mit Besitzer, vor Voranschlag und Einwilligung.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn redirect_mapping_respects_a_foreign_owner() {
    let _s = serial().await;
    let b = relaunch().await;
    close(&b.app).await;
    let heartbeat = Timestamp::from_unix_millis(SystemClock.now().unix_millis() + 120_000).to_db();
    {
        let f = CrawlFile::open(&b.paths[2], OpenMode::ReadWrite).unwrap();
        for (k, v) in [
            ("owner_kind", "cli"),
            ("owner_pid", "4194303"),
            ("heartbeat_at", heartbeat.as_str()),
        ] {
            f.set_meta(k, v).unwrap();
        }
    }
    let mcp = Mcp::start(&b.app).await;
    for confirm in [false, true] {
        let a = mcp.call("redirect_mapping", b.args(0, confirm)).await;
        a.assert_busy("fremder Besitzer");
        assert!(
            a.trusted.contains("cli") && a.trusted.contains("4194303"),
            "{}",
            a.trusted
        );
    }
    assert_eq!(b.sent(), 0);
}
