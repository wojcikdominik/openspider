//! Unabhängige Abnahme M4-U02 (os-app) mit echten Läufen gegen den ai-mock: Ansicht „KI-Protokoll“ (`ai.costLog`) nach
//! einem KI-Lauf (`ai.decisionsRun`, Seitentyp-Frage auf der KI-Fixture-Site, 22 Requests), Abgleich mit dem KI-Anteil der
//! Budgetanzeige (`ai.costBudget`), Volltextsuche nach dem Testschlüssel, Cache übernehmen (`ai.cacheImport`) mit Wirkung
//! im nächsten Lauf und Cache leeren (`ai.cacheClear`) ohne Verlust der Ergebnisse.
//!
//! Soll aus 08 AI-009 (kein Schlüssel im Protokoll, in Exporten, Logs), AI-014 (Kriterien Cache-Treffer und Summen = KI-Anteil
//! der Budgetanzeige auf 1 µUSD), AI-015 (übernommener Cache, Kriterium „Recrawl mit übernommenem Cache → nur geänderte
//! Seiten kosten“, Nachtrag 28.11.2026). Nie echte Anbieter; der Schlüssel ist ein erfundener Testwert im Arbeitsspeicher.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod ai_log_support;
mod ai_run_support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ai_run_support::{call, counts, crawled, grant, page_type, wait_op, with_questions, Mock};
use os_app::dto::OpState;
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, WindowId};
use os_fetch::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::{CrawlConfig, CrawlState};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};

/// Erfundener Testschlüssel (AI-009: Volltextsuche → 0 Treffer außerhalb des Requests an den Mock).
const KEY: &str = "sk-TEST-U02-ACCEPT-7f3a9c";

/// Läufe dieses Binaries nacheinander (KI-Lauf-Register des Prozesses).
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn cfg() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    with_questions(&mut cfg, &[page_type()]);
    cfg
}

/// App mit Schalter an, OpenAI auf den Mock (eine gleichzeitige Anfrage), ohne Bestätigungsschwelle, Schwärzung aus und dem
/// Testschlüssel [`KEY`] im Arbeitsspeicher.
fn app_with_key(home: &Path, mock: &Mock) -> App {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(ai_run_support::NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        os_model::config::ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: 1,
            base_url: Some(mock.url("/openai/v1")),
            ..Default::default()
        },
    );
    s.save(home).unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", KEY);
    App::new(AppConfig::new(home).with_secrets(secrets)).expect("App startet")
}

fn open_as(app: &App, path: &Path, key: &str) {
    let cfg = CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let key = CrawlKey(key.into());
    app.register_crawl(key.clone(), path.to_path_buf());
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path: path.to_path_buf(),
            config: Arc::new(cfg),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

async fn run(app: &App) {
    let op = call(
        app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await
    .unwrap_or_else(|e| panic!("ai.decisionsRun: {e:?}"));
    let st = wait_op(app, &op).await;
    assert_eq!(st.state, OpState::Done, "KI-Lauf: {st:?}");
}

async fn crawl_into(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    crawled(dir, &cfg()).await
}

/// Summe `cost_microusd`, Summe `input_tokens` und Zeilenzahl von `ai_requests` direkt aus der Datei.
fn sql_sums(path: &Path) -> (u64, u64, u64) {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    f.conn()
        .query_row(
            "SELECT coalesce(sum(cost_microusd),0), coalesce(sum(input_tokens),0), count(*) FROM ai_requests",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, i64>(2)? as u64,
                ))
            },
        )
        .unwrap()
}

fn col(view: &Value, name: &str) -> usize {
    view["columns"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| c == name)
        .unwrap_or_else(|| panic!("Spalte {name}"))
}

fn cells(view: &Value, name: &str) -> Vec<String> {
    let i = col(view, name);
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[i].as_str().unwrap().to_string())
        .collect()
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            files_below(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

async fn export_log(app: &App, out: &Path) -> String {
    std::fs::create_dir_all(out).unwrap();
    let op = call(
        app,
        "export.bulk",
        json!({"name": "AI:Request Log", "dir": out, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.bulk: {e:?}"));
    if let Some(id) = op["opId"].as_str() {
        let st = app.ops().wait(id).await.expect("Operation bekannt");
        assert!(st.error.is_none(), "Export: {:?}", st.error);
    }
    std::fs::read_to_string(out.join("ai_request_log.csv")).expect("ai_request_log.csv")
}

// spec: AI-014 [M4]
// spec: AI-009 [M4]
// acceptance: independent
// Echter Lauf (22 Requests an den ai-mock): Die Ansicht zeigt genau die Protokollzeilen der Datei; ihre Summe (Kosten,
// Eingabe-Tokens) stimmt auf 1 µUSD mit der Datei und mit dem KI-Anteil der Budgetanzeige (`ai.costBudget`, Quelle des
// Tooltips im Statusleistenfeld `Kosten`) überein. Der Testschlüssel ging an den Mock, steht aber in keiner Antwort der
// Ansicht, keiner Zeile, keinem Export und keiner Datei unter dem Testverzeichnis (Crawl-Dateien mit WAL, Home, Logs).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_log_view_matches_budget_and_holds_no_key() {
    let _s = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let a = crawl_into(&dir.path().join("Crawl A – Ä ö ß")).await;
    let app = app_with_key(&dir.path().join("home"), &mock);
    open_as(&app, &a, "u02-run-a");
    grant(&app, &[page_type()]);
    run(&app).await;
    assert_eq!(mock.decisions(), 22, "22 Requests");
    // Der Mock protokolliert `authorization` nur geschwärzt; dass ein Schlüssel gesendet wurde, zeigt der Kopf.
    assert!(
        mock.log()
            .iter()
            .all(|r| r.headers.contains_key("authorization")),
        "jeder Request trägt einen Schlüssel"
    );
    let v = call(&app, "ai.costLog", Value::Null).await.unwrap();
    let budget = call(&app, "ai.costBudget", Value::Null).await.unwrap();
    let (cost, input, n) = sql_sums(&a);
    assert_eq!(n, 22, "eine Protokollzeile je Request");
    assert_eq!(v["rowCount"], n);
    assert_eq!(v["rows"].as_array().unwrap().len() as u64, n);
    assert!(input > 0, "Tokens protokolliert");
    assert_eq!(v["total"]["costMicroUsd"], cost, "Ansicht = Datei");
    assert_eq!(v["total"]["inputTokens"], input);
    assert_eq!(
        budget["aiMicroUsd"], v["total"]["costMicroUsd"],
        "KI-Anteil der Budgetanzeige = Summe der Ansicht: {budget}"
    );
    let group_sum: u64 = v["totals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["costMicroUsd"].as_u64().unwrap())
        .sum();
    assert_eq!(group_sum, cost, "Summenzeilen ergeben die Gesamtsumme");
    assert!(cells(&v, "Cache Hit").iter().all(|c| c == "false"));

    let csv = export_log(&app, &dir.path().join("export")).await;
    assert_eq!(
        csv.trim_start_matches('\u{feff}')
            .lines()
            .filter(|l| !l.is_empty())
            .count(),
        23,
        "Kopf + 22 Zeilen"
    );
    for (what, text) in [
        ("ai.costLog", v.to_string()),
        ("ai.costBudget", budget.to_string()),
        ("Export", csv),
    ] {
        assert!(!text.contains(KEY), "{what} enthält den Schlüssel");
        assert!(
            !text.contains("sk-TEST"),
            "{what} enthält ein Schlüsselpräfix"
        );
    }
    drop(app);
    let mut files = Vec::new();
    files_below(dir.path(), &mut files);
    assert!(files.iter().any(|p| p.starts_with(dir.path().join("home"))));
    let hits: Vec<&PathBuf> = files
        .iter()
        .filter(|p| contains(&std::fs::read(p).unwrap_or_default(), KEY.as_bytes()))
        .collect();
    assert!(hits.is_empty(), "Schlüssel in Dateien: {hits:?}");
}

// spec: AI-015 [M4]
// spec: AI-014 [M4]
// acceptance: independent
// „KI-Cache aus anderer Crawl-Datei übernehmen…“ wirkt: Crawl A wird analysiert (22 Requests), Crawl B derselben Site
// übernimmt den Cache von A (Pfad mit Leerzeichen und Umlauten, A bleibt byte-identisch) und wird danach analysiert → 0
// weitere Requests, 22 × `Success (cached)`. Die Ansicht von B zeigt 22 Zeilen mit `Cache Hit = true`, `Cost = 0`, ohne
// HTTP-Status, Summe 0, Cache-Statistik 22 Treffer und 22 Einträge; der KI-Anteil der Budgetanzeige ist 0.
// Zweites Übernehmen: keine Dubletten.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn imported_cache_turns_the_next_run_into_cache_hits() {
    let _s = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let a = crawl_into(&dir.path().join("Ältere Crawls mit Leerzeichen")).await;
    let b = crawl_into(&dir.path().join("B")).await;
    let app = app_with_key(&dir.path().join("home"), &mock);
    open_as(&app, &a, "u02-imp-a");
    grant(&app, &[page_type()]);
    run(&app).await;
    assert_eq!(mock.decisions(), 22);

    open_as(&app, &b, "u02-imp-b");
    let a_before = std::fs::read(&a).unwrap();
    let r = call(&app, "ai.cacheImport", json!({"path": a}))
        .await
        .unwrap_or_else(|e| panic!("Übernehmen: {e:?}"));
    assert_eq!(r["imported"], 22, "{r}");
    assert!(
        std::fs::read(&a).unwrap() == a_before,
        "Quelle byte-identisch"
    );
    let again = call(&app, "ai.cacheImport", json!({"path": a}))
        .await
        .unwrap();
    assert_eq!(again["imported"], 0, "{again}");
    assert_eq!(again["keptExisting"], 22);

    run(&app).await;
    assert_eq!(
        mock.decisions(),
        22,
        "0 Requests für die übernommenen Einträge"
    );
    assert_eq!(
        counts(&b).get("Success (cached)"),
        Some(&22),
        "{:?}",
        counts(&b)
    );
    let v = call(&app, "ai.costLog", Value::Null).await.unwrap();
    assert_eq!(v["rowCount"], 22);
    assert!(cells(&v, "Cache Hit").iter().all(|c| c == "true"));
    assert!(cells(&v, "Cost (USD)").iter().all(|c| c == "0.000000"));
    assert!(cells(&v, "HTTP Status").iter().all(|c| c.is_empty()));
    assert_eq!(v["total"]["costMicroUsd"], 0);
    assert_eq!(v["cache"]["hits"], 22);
    assert_eq!(v["cache"]["entries"], 22);
    let budget = call(&app, "ai.costBudget", Value::Null).await.unwrap();
    assert_eq!(budget["aiMicroUsd"], 0, "{budget}");
}

// spec: AI-015 [M4]
// acceptance: independent
// „Cache für Aufgabe/Frage leeren“ nach einem echten Lauf: Nur die gewählte Frage verliert ihre Einträge, die übrigen bleiben;
// die Ergebnisse (`ai_answers`, 22 × `Success`) und das Protokoll bleiben erhalten; die Statistik stimmt danach.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clear_keeps_results_and_other_definitions() {
    let _s = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let a = crawl_into(&dir.path().join("A")).await;
    // Zweite Frage im Cache (Fixture der Testhilfe: 3 × `t-page-type`, 2 × `title`, eigene Schlüssel).
    std::fs::create_dir_all(dir.path().join("fx")).unwrap();
    let extra = ai_log_support::crawl(&dir.path().join("fx"), "fx.ospider", "three", true);
    let app = app_with_key(&dir.path().join("home"), &mock);
    open_as(&app, &a, "u02-clear-a");
    grant(&app, &[page_type()]);
    run(&app).await;
    let results = counts(&a);
    assert_eq!(results.get("Success"), Some(&22), "{results:?}");
    let r = call(&app, "ai.cacheImport", json!({"path": extra}))
        .await
        .unwrap();
    assert_eq!(r["imported"], 5, "{r}");
    let v0 = call(&app, "ai.costLog", Value::Null).await.unwrap();
    assert_eq!(
        v0["cache"]["definitions"],
        json!([{"id": "t-page-type", "entries": 25}, {"id": "title", "entries": 2}])
    );
    let r = call(&app, "ai.cacheClear", json!({"definitionId": "title"}))
        .await
        .unwrap();
    assert_eq!(r["removed"], 2);
    let v1 = call(
        &app,
        "ai.cacheClear",
        json!({"definitionId": "t-page-type"}),
    )
    .await
    .unwrap();
    assert_eq!(v1["removed"], 25);
    let v2 = call(&app, "ai.costLog", Value::Null).await.unwrap();
    assert_eq!(v2["cache"]["entries"], 0);
    assert_eq!(v2["cache"]["sizeBytes"], 0);
    assert_eq!(v2["cache"]["definitions"], json!([]));
    assert_eq!(v2["rowCount"], v0["rowCount"], "Protokoll unverändert");
    assert_eq!(v2["total"], v0["total"]);
    assert_eq!(counts(&a), results, "Ergebnisse bleiben erhalten");
    assert_eq!(mock.decisions(), 22, "Leeren sendet nichts");
}
