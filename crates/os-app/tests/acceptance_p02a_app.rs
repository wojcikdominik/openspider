//! Unabhängige Abnahme M4-P02a: eigene Prompts in der App mit echtem Crawl gegen Testsite und ai-mock (04 INTEG-162, -163, -166,
//! -172, -173; 08 AI-009, AI-018, AI-020). Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use os_app::App;
use os_engine::testing::test_deps;
use os_model::ai::prompts::read_prompts;
use os_model::{CrawlConfig, SystemClock};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const KEY: &str = "sk-TEST-D05";

fn prompts() -> Vec<Value> {
    let base = |id: &str, category: &str, model: &str| {
        json!({"id": id, "name": format!("Prompt {id}"), "provider": "openai", "category": category,
               "model": model, "input": {"type": "pageText"}})
    };
    let mut chat = base("chat", "chat", "gpt-6-luna");
    chat["prompt"] = json!("Titel {{title}}, Adresse {{url}}");
    let mut price = base("preis", "chat", "gpt-6-luna");
    price["prompt"] = json!("Preis?");
    price["input"] = json!({"type": "customExtraction", "extractor": "Preis"});
    vec![
        chat,
        price,
        base("mod", "moderation", "omni-moderation-latest"),
    ]
}

fn config(prompts: Vec<Value>, auto: bool) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.prompts = prompts;
    cfg.ai.auto_run = os_model::config::DefaultOn(auto);
    cfg.extraction.store_html = true;
    cfg.custom_extraction.extractors = vec![os_model::Extractor {
        name: "Preis".into(),
        mode: os_model::ExtractorMode::Css,
        expression: ".preis".into(),
        ..Default::default()
    }];
    cfg
}

fn app_for(mock: &Mock, home: &Path) -> App {
    let app = app_with(home, mock, true, NO_CONFIRMATION);
    let gate = os_app::commands::ai_consent::consent_gate(&app).unwrap();
    for task in ["prompt", "moderation", "embedding"] {
        let fields =
            os_ai::policy::FieldSet::from_ids(["url", "title", "page_text", "custom_extraction"])
                .unwrap();
        gate.grant(
            os_ai::policy::ConsentKey::new("openai", task, fields),
            1,
            None,
        )
        .unwrap();
    }
    app
}

struct Crawl {
    _dir: tempfile::TempDir,
    site: os_testsite::TestSite,
    path: PathBuf,
    handle: os_engine::CrawlHandle,
}

/// Startet einen Crawl der Seiten unter `scenario`; `app` liefert die KI-Warteschlange.
async fn start(app: Option<&App>, scenario: &Path, mut cfg: CrawlConfig) -> Crawl {
    let site = os_testsite::TestSite::start_dir(scenario, 0).await.unwrap();
    // Fester Host, damit zwei Crawls dieselben Adressen haben.
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let mut deps = test_deps();
    deps.clock = Arc::new(SystemClock);
    deps.owner_kind = "app";
    deps.ai_queue = app.and_then(os_app::commands::ai_run::app_queue);
    let fetch =
        os_fetch::FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let handle = os_engine::start_crawl(
        Arc::new(os_fetch::HttpFetcher::new(fetch).unwrap()),
        os_engine::CrawlRequest {
            config: cfg,
            source: os_engine::CrawlSource::Spider {
                start_url: "http://shop.test/".into(),
            },
            file: path.clone(),
            project: "p02a".into(),
            name: "p02a".into(),
        },
        deps,
    )
    .await
    .unwrap();
    Crawl {
        _dir: dir,
        site,
        path,
        handle,
    }
}

fn shop() -> PathBuf {
    os_testsite::fixtures_root().join("integ-ai/site")
}

fn state(path: &Path) -> Option<String> {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .ok()?
        .get_meta("state")
        .ok()?
}

/// Adresse → (Status, Ergebnis) je Prompt.
fn found(path: &Path, cfg: &CrawlConfig) -> BTreeMap<(String, String), (String, Option<Value>)> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut out = BTreeMap::new();
    for entry in read_prompts(cfg, &cfg.ai.prompts) {
        let version = os_store::ai::prompt_results::version_of(entry.def.as_ref().unwrap());
        for r in os_store::ai::prompt_results::list(file.conn(), &entry.id, &version).unwrap() {
            let address: String = file
                .conn()
                .query_row("SELECT address FROM urls WHERE id = ?1", [r.url_id], |r| {
                    r.get(0)
                })
                .unwrap();
            out.insert((entry.id.clone(), address), (r.status, r.result));
        }
    }
    out
}

fn addresses(path: &Path) -> Vec<String> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT address || ' ' || COALESCE(status_code, 0) FROM urls ORDER BY address")
        .unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

fn sent(mock: &Mock) -> Vec<(String, String)> {
    let mut all: Vec<_> = mock.log().into_iter().map(|r| (r.path, r.body)).collect();
    all.sort();
    all
}

fn files_with(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            hits.extend(files_with(&path, needle));
        } else if std::fs::read(&path)
            .unwrap()
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
        {
            hits.push(path);
        }
    }
    hits
}

// spec: INTEG-162
// spec: INTEG-163
// spec: INTEG-173
// acceptance: independent
// Ein echter Crawl mit Prompts und derselbe Crawl mit „Prompts starten“ danach: gleiche Requests, gleiche Ergebnisse. Der Extraktor
// hat auf drei von fünf Seiten keinen Wert → zwei Requests; Navigation und Fußzeile gehen nicht hinaus; danach kein Seitenabruf.
#[tokio::test]
async fn a_crawl_with_prompts_equals_a_run_after_the_crawl() {
    let mut seen = Vec::new();
    for auto in [true, false] {
        let mock = Mock::start().await;
        let home = tempfile::tempdir().unwrap();
        let app = app_for(&mock, home.path());
        let cfg = config(prompts(), auto);
        let crawl = start(Some(&app), &shop(), cfg.clone()).await;
        crawl.handle.wait().await.unwrap();
        if !auto {
            assert_eq!(mock.log().len(), 0, "automatische Ausführung aus");
            let fetched = crawl.site.requests().len();
            open_in(&app, &crawl.path);
            let op = call(
                &app,
                "ai.promptsRun",
                json!({"tasks": [], "confirmed": true}),
            )
            .await
            .unwrap();
            let status = wait_op(&app, &op).await;
            assert_eq!(status.result.unwrap()["end"], "Completed");
            assert_eq!(crawl.site.requests().len(), fetched, "kein Seitenabruf");
        }
        let results = found(&crawl.path, &cfg);
        assert_eq!(results.len(), 15, "{results:?}; {:?}", os_ai::run::notes());
        seen.push((sent(&mock), results));
        assert_eq!(files_with(home.path(), KEY), Vec::<PathBuf>::new());
        assert_eq!(
            files_with(crawl.path.parent().unwrap(), KEY),
            Vec::<PathBuf>::new()
        );
    }
    assert_eq!(seen[0], seen[1]);

    let (requests, results) = &seen[0];
    let price: Vec<&String> = requests
        .iter()
        .map(|(_, b)| b)
        .filter(|b| b.contains("Preis?"))
        .collect();
    assert_eq!(price.len(), 2);
    assert!(
        price.iter().any(|b| b.contains("199 EUR\\n219 EUR")),
        "{price:?}"
    );
    assert!(requests
        .iter()
        .all(|(_, b)| !b.contains("NAV-TEXT") && !b.contains("FOOTER-TEXT")));
    let status = |id: &str, page: &str| {
        results[&(id.to_string(), format!("http://shop.test/{page}"))]
            .0
            .clone()
    };
    assert_eq!(status("chat", "leer"), "Skipped (empty input)");
    assert_eq!(status("mod", "leer"), "Skipped (empty input)");
    assert_eq!(status("preis", "rucksack"), "Skipped (empty input)");
    assert_eq!(status("chat", "zelt"), "Success");
}

// spec: AI-020
// spec: INTEG-162
// acceptance: independent
// Der Anbieter antwortet nicht: Der Crawl läuft trotzdem durch und trägt den Endzustand, mit denselben Seiten wie ohne KI. Danach
// laufen die offenen Einträge zu Ende, keiner fehlt.
#[tokio::test]
async fn a_silent_provider_does_not_hold_up_the_crawl_or_lose_a_page() {
    let plain = start(None, &shop(), config(Vec::new(), false)).await;
    plain.handle.wait().await.unwrap();
    let expected = addresses(&plain.path);

    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_for(&mock, home.path());
    let cfg = config(prompts(), true);
    mock.hold(1_000).await;
    let crawl = start(Some(&app), &shop(), cfg.clone()).await;
    let mut done = false;
    for _ in 0..3000 {
        if state(&crawl.path).as_deref() == Some("Completed") {
            done = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(done, "der Crawl wartet auf den KI-Anbieter");
    assert_eq!(addresses(&crawl.path), expected);
    mock.until("ein gehaltener Request", |m| m.held() == 1)
        .await;
    assert_eq!(logged(&crawl.path), 0);
    mock.hold(0).await;
    mock.release(1_000).await;
    crawl.handle.wait().await.unwrap();
    let results = found(&crawl.path, &cfg);
    assert_eq!(results.len(), 15);
    assert!(
        results
            .values()
            .all(|(s, _)| s == "Success" || s == "Skipped (empty input)"),
        "{results:?}"
    );
    assert_eq!(addresses(&crawl.path), expected);
}

// spec: INTEG-172
// spec: INTEG-163
// acceptance: independent
// Seite mit 20.000 Zeichen Text, Umlaute an der Grenze → genau die ersten 5.000 Zeichen; ohne „HTML speichern“ kein Request.
#[tokio::test]
async fn a_long_page_is_cut_to_5000_characters() {
    let word = "Größeüß ";
    let text: String = word.repeat(2_500).trim_end().to_string();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        format!(
            "[[route]]\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''<!doctype html>\
             <html lang=\"de\"><head><title>Lang</title></head><body><main>{text}</main></body></html>'''\n"
        ),
    )
    .unwrap();
    for stored in [true, false] {
        let mock = Mock::start().await;
        let home = tempfile::tempdir().unwrap();
        let app = app_for(&mock, home.path());
        let mut cfg = config(vec![prompts().pop().unwrap()], true);
        cfg.extraction.store_html = stored;
        let crawl = start(Some(&app), dir.path(), cfg.clone()).await;
        crawl.handle.wait().await.unwrap();
        let requests = sent(&mock);
        let statuses: Vec<String> = found(&crawl.path, &cfg)
            .into_values()
            .map(|r| r.0)
            .collect();
        if stored {
            let body: Value = serde_json::from_str(&requests[0].1).unwrap();
            let expected: String = text.chars().take(5_000).collect();
            assert_eq!(body["input"], json!(expected));
            assert_eq!((requests.len(), statuses), (1, vec!["Success".to_string()]));
        } else {
            assert_eq!(requests.len(), 0);
            assert_eq!(statuses, ["Skipped (input unavailable)"]);
        }
    }
}

// spec: INTEG-162
// spec: INTEG-166
// acceptance: independent
// Prüfung eines Entwurfs: 100 Prompts gehen, 101 nicht; die Liste nennt die Kategorien je Anbieter.
#[tokio::test]
async fn the_app_rejects_the_101st_prompt() {
    let mock = Mock::start().await;
    let home = tempfile::tempdir().unwrap();
    let app = app_for(&mock, home.path());
    let many = |n: usize| {
        let list: Vec<Value> = (0..n)
            .map(|i| {
                json!({"id": format!("p{i}"), "provider": "openai", "category": "chat", "model": "m", "prompt": "x"})
            })
            .collect();
        json!({"prompts": list})
    };
    let ok = call(&app, "ai.promptsCheck", many(100)).await.unwrap();
    assert_eq!(ok["prompts"].as_array().unwrap().len(), 100);
    assert_eq!(ok["prompts"][0]["displayName"], "OpenAI: 1");
    assert!(call(&app, "ai.promptsCheck", many(101)).await.is_err());
    let list = call(&app, "ai.promptsList", Value::Null).await.unwrap();
    for (provider, n) in [
        ("openai", 3),
        ("gemini", 2),
        ("ollama", 2),
        ("openrouter", 2),
        ("anthropic", 1),
    ] {
        assert_eq!(
            list["categories"][provider].as_array().unwrap().len(),
            n,
            "{provider}"
        );
    }
    assert_eq!(mock.log().len(), 0);
}
