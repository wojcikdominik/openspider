//! Unabhängige Abnahme M4-D04 (os-app): Fragentester – 08 AI-042 mit AI-018 (Einwilligung), AI-013/AI-014 (Budget,
//! Protokoll), AI-015 (Cache) und AI-036 (Spaltenwerte). Echter Crawl der Fixture-Site `tests/fixtures/ai/site/`, Anbieter
//! nur als ai-mock.
//!
//! Erwartungen ausschließlich aus der Spec; vom Code nur Name, Argumente und Antwortform von `ai.testerRun`. Technik (App,
//! Mock, Profil): `acceptance_d05_support`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use acceptance_d05_support::*;
use base64::Engine as _;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::FileConsentStore;
use os_app::dto::CmdError;
use os_app::App;
use os_model::budget::MicroUsd;
use os_model::config::ModelChoice;
use os_model::CrawlConfig;
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::TestSite;
use serde_json::{json, Value};

const SOFT404: &str = "soft-404";
const GONE: &str = "http://ai.test/gone";
/// Testbudget nach AI-042: 0,50 USD je Sitzung.
const DEFAULT_BUDGET: u64 = 500_000;

/// Profil mit eingeschalteter KI; der Ersatzweg der Decision-Fragen ist ein OpenAI-Modell am Mock.
fn cfg(site: &TestSite, active: &[&str]) -> CrawlConfig {
    let mut c = profile(site, &[]);
    c.ai.enabled = true;
    c.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    c.ai.auto_run.0 = false;
    for task in ["decision", "decision-vision"] {
        c.ai.tasks.entry(task.into()).or_default().fallback = vec![ModelChoice {
            provider: "openai".into(),
            model: "gpt-6-luna".into(),
            endpoint: "responses".into(),
        }];
    }
    c
}

/// ai-mock mit den gemeinsamen Antworten und denen dieser Abnahme: Für den Ersatzweg fehlt dort eine Antwort in der Form
/// aus AI-034 (`{"probability", "abstain"}`); ohne sie folgte ein Reparaturversuch (AI-021).
async fn ai_mock() -> Mock {
    let dir = tempfile::tempdir().unwrap();
    for (prefix, source) in [
        ("shared", "tests/fixtures/ai/mock-answers.d"),
        ("d04", "tests/fixtures/ai/d04-acceptance/mock-answers"),
    ] {
        for entry in std::fs::read_dir(repo_file(source)).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}-{}", entry.file_name().to_string_lossy());
            std::fs::copy(entry.path(), dir.path().join(name)).unwrap();
        }
    }
    let mut mock = Mock::start().await;
    mock.mock = AiMock::from_fragments(dir.path()).expect("Antworten lesbar");
    mock.server = MockServer::start(mock.mock.registrations())
        .await
        .expect("ai-mock startet");
    mock
}

/// Einwilligung auch für Bildfragen (die gemeinsame Hilfe erteilt nur die Aufgabe `decision`).
fn grant_vision(settings: &Path) {
    let store = FileConsentStore::new(settings.join(os_ai::run::CONSENT_FILE));
    let gate = ConsentGate::with_store(Arc::new(store)).unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    gate.grant(
        ConsentKey::new("openai", "decision-vision", fields),
        1,
        None,
    )
    .unwrap();
}

async fn crawled(h: &Home, c: &CrawlConfig) -> PathBuf {
    h.profile(c);
    crawl_to_end(&h.app, START).await;
    crawl_path(&h.app)
}

async fn tester(app: &App, args: Value) -> Result<Value, CmdError> {
    outcome(app, "ai.testerRun", args).await
}

async fn test_urls(app: &App, paths: &[&str], urls: &[&str]) -> Value {
    tester(
        app,
        json!({ "question": SOFT404, "paths": paths, "urls": urls }),
    )
    .await
    .expect("Test läuft")
}

fn results(out: &Value) -> &Vec<Value> {
    out["results"].as_array().expect("results")
}

fn column<'a>(result: &'a Value, name: &str) -> &'a Value {
    result["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["column"] == json!(name))
        .map(|c| &c["value"])
        .unwrap_or_else(|| panic!("Spalte {name}: {result}"))
}

/// Alle Zeichenketten eines JSON-Werts.
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Value::Object(o) => o.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// KI-Requests (Decisions und Ersatzweg) in Eingangsreihenfolge.
fn sent(mock: &Mock) -> Vec<(String, Value)> {
    mock.log()
        .iter()
        .filter(|r| {
            r.method == "POST" && (r.path.ends_with("/decisions") || r.path.ends_with("/responses"))
        })
        .map(|r| (r.path.clone(), body(r)))
        .collect()
}

/// Alle Ergebniszeilen der Crawl-Datei als Text.
fn answers(path: &Path) -> Vec<String> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT url_id || '|' || question_id || '|' || question_version || '|' || params_hash || '|' || \
             COALESCE(answer_json, '') || '|' || COALESCE(source, '') || '|' || COALESCE(model, '') || '|' || status \
             FROM ai_answers ORDER BY 1",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

fn count(path: &Path, table: &str) -> i64 {
    q_i64(path, &format!("SELECT COUNT(*) FROM {table}"))
}

/// Adressen der ersten `n` HTML-Seiten mit Status 200.
fn pages(path: &Path, n: usize) -> Vec<String> {
    let all: Vec<String> = in_scope_addresses(path).into_iter().take(n).collect();
    assert_eq!(all.len(), n);
    all
}

// spec: AI-042 [M4]
// spec: AI-036 [M4]
// acceptance: independent
// „Die angezeigte Eingabe entspricht byte-genau dem vom Mock empfangenen Textteil.“ Dazu die übrigen Angaben: Request-Body
// wie gesendet und ohne Schlüssel, Antwort, abgeleitete Spaltenwerte (0,91 → `true`), Tokens, Kosten, Quelle.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shows_the_sent_input_body_reply_values_tokens_and_cost() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    crawled(&h, &cfg(&site, &[])).await;
    assert_eq!(mock.provider_requests(), 0);
    let out = test_urls(&h.app, &["decisions"], &[GONE]).await;

    let sent = sent(&mock);
    assert_eq!(sent.len(), 1, "genau ein Request");
    let r = &results(&out)[0];
    assert_eq!(results(&out).len(), 1);
    assert_eq!(r["url"], json!(GONE));
    assert_eq!(r["status"], json!("Success"), "{r}");
    assert_eq!(r["source"], json!("decisions-api"));
    assert!(r["model"].as_str().is_some_and(|m| !m.is_empty()));

    let input = r["input"].as_str().expect("gesendete Eingabe");
    assert!(input.contains("MOCK-ID:soft-404"), "{input}");
    let mut texts = Vec::new();
    strings(&sent[0].1, &mut texts);
    assert!(
        texts.iter().any(|t| t == input),
        "angezeigt: {input:?}\nempfangen: {texts:?}"
    );
    let exchanges = r["exchanges"].as_array().unwrap();
    assert_eq!(exchanges.len(), 1);
    assert_eq!(exchanges[0]["body"], sent[0].1, "Request-Body wie gesendet");
    assert!(
        exchanges[0]["reply"].to_string().contains("0.91"),
        "Antwort des Anbieters: {}",
        exchanges[0]["reply"]
    );
    assert!(!out.to_string().contains(TEST_KEY), "Schlüssel im Ergebnis");

    let value = column(r, "AI Soft 404");
    assert!(
        *value == json!(true) || *value == json!("true"),
        "Spaltenwert nach AI-036: {value}"
    );
    let p = column(r, "AI Soft 404 Probability").as_f64().unwrap();
    assert!((p - 0.91).abs() < 1e-9, "{p}");
    assert!(r["inputTokens"].as_u64().unwrap() > 0);
    let cost = r["costMicroUsd"].as_u64().unwrap();
    assert!(cost > 0);
    assert_eq!(out["budget"]["limitMicroUsd"], json!(DEFAULT_BUDGET));
    assert_eq!(out["budget"]["spentMicroUsd"], json!(cost));
    assert_eq!(out["budget"]["exhausted"], json!(false));
}

// spec: AI-042 [M4]
// acceptance: independent
// „Die Vergleichsansicht zeigt für dieselbe URL beide Wege nebeneinander mit `Source`-Kennzeichnung“: je Weg ein Ergebnis zu
// derselben Adresse, `decisions-api` und `self-reported` (AI-036), je ein Request auf dem passenden Endpunkt, Eingabe je Weg
// wie gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn compares_both_paths_for_the_same_url() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    crawled(&h, &cfg(&site, &[])).await;
    let out = test_urls(&h.app, &["decisions", "fallback"], &[GONE]).await;
    let sent = sent(&mock);
    for (path, source, endpoint) in [
        ("decisions", "decisions-api", "/decisions"),
        ("fallback", "self-reported", "/responses"),
    ] {
        let r = results(&out)
            .iter()
            .find(|r| r["path"] == json!(path))
            .unwrap_or_else(|| panic!("{path}: {out}"));
        assert_eq!(r["url"], json!(GONE), "{path}");
        assert_eq!(r["status"], json!("Success"), "{path}: {r}");
        assert_eq!(r["source"], json!(source), "{path}: {r}");
        let requests: Vec<_> = sent.iter().filter(|s| s.0.ends_with(endpoint)).collect();
        assert_eq!(requests.len(), 1, "{path}");
        let mut texts = Vec::new();
        strings(&requests[0].1, &mut texts);
        let input = r["input"].as_str().unwrap_or_default();
        assert!(
            input.contains("MOCK-ID:soft-404") && texts.iter().any(|t| t == input),
            "{path}: {input:?} / {texts:?}"
        );
    }
    assert_eq!(results(&out).len(), 2);
}

// spec: AI-042 [M4]
// acceptance: independent
// „URL-Auswahl (bis 10)“: elf Adressen werden abgelehnt, ohne dass etwas gesendet wird; zehn ergeben zehn Ergebnisse in
// zehn Requests. Eine Adresse, die nicht zum Crawl gehört, wird nicht gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn at_most_ten_urls_of_the_crawl() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    let path = crawled(&h, &cfg(&site, &[])).await;
    let args =
        |urls: &[String]| json!({ "question": SOFT404, "paths": ["decisions"], "urls": urls });
    assert!(tester(&h.app, args(&pages(&path, 11))).await.is_err());
    assert!(tester(&h.app, args(&["http://ai.test/not-crawled".into()]))
        .await
        .is_err());
    assert!(tester(&h.app, args(&["http://other.test/".into()]))
        .await
        .is_err());
    assert_eq!(mock.provider_requests(), 0, "nichts gesendet");
    assert_eq!(count(&path, "ai_requests"), 0);

    let ten = pages(&path, 10);
    let out = tester(&h.app, args(&ten)).await.unwrap();
    let mut have: Vec<&str> = results(&out)
        .iter()
        .map(|r| r["url"].as_str().unwrap())
        .collect();
    have.sort_unstable();
    assert_eq!(have, ten.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(sent(&mock).len(), 10);
}

// spec: AI-042 [M4]
// spec: AI-018 [M4]
// acceptance: independent
// „Ohne Bestätigung wird für die Aufgabe kein Request gesendet“ – auch nicht vom Fragentester, auf keinem Weg und nicht für
// eine eingefügte Probe; der Status ist `Pending (consent)`, nichts kostet etwas oder liegt im Cache.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_consent_nothing_is_sent() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    std::fs::remove_file(h.settings_dir().join(os_ai::run::CONSENT_FILE)).unwrap();
    let h = h.restart();
    let path = crawled(&h, &cfg(&site, &[])).await;
    let paths = json!(["decisions", "fallback"]);
    for args in [
        json!({ "question": SOFT404, "paths": paths, "urls": [GONE] }),
        json!({ "question": SOFT404, "paths": paths, "sample": { "text": "Eingefügte Probe" } }),
    ] {
        let out = tester(&h.app, args).await.unwrap();
        assert_eq!(results(&out).len(), 2);
        for r in results(&out) {
            assert_eq!(r["status"], json!("Pending (consent)"), "{r}");
            assert_eq!(r["costMicroUsd"], json!(0));
        }
        assert_eq!(out["budget"]["spentMicroUsd"], json!(0));
    }
    assert_eq!(mock.provider_requests(), 0);
    assert_eq!(count(&path, "ai_cache"), 0);
    assert_eq!(answers(&path), Vec::<String>::new());
}

// spec: AI-042 [M4]
// acceptance: independent
// Testbudget: Ist es erreicht (Grenze = bisheriger Verbrauch), nimmt der Kern keinen weiteren Test an und sendet nichts; nach
// dem Anheben geht es weiter. Ein Test über mehrere Seiten hält die Grenze ein: Der Verbrauch bleibt darunter, der Rest
// meldet `Budget exceeded` (AI-020).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_test_budget_is_never_exceeded() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    let path = crawled(&h, &cfg(&site, &[])).await;
    let first = test_urls(&h.app, &["decisions"], &[GONE]).await;
    let spent = first["budget"]["spentMicroUsd"].as_u64().unwrap();
    assert!(spent > 0);

    let state = tester(&h.app, json!({ "budgetMicroUsd": spent }))
        .await
        .unwrap();
    assert_eq!(state["budget"]["limitMicroUsd"], json!(spent));
    assert_eq!(state["budget"]["exhausted"], json!(true), "{state}");
    let next = json!({
        "question": SOFT404, "paths": ["decisions"], "urls": ["http://ai.test/placeholder"]
    });
    assert!(tester(&h.app, next.clone()).await.is_err());
    assert_eq!(sent(&mock).len(), 1, "kein weiterer Request");

    let limit = spent * 4;
    let mut args = next.clone();
    args["budgetMicroUsd"] = json!(limit);
    args["urls"] = json!(pages(&path, 10));
    let out = tester(&h.app, args).await.expect("nach dem Anheben");
    let total = out["budget"]["spentMicroUsd"].as_u64().unwrap();
    assert!(total <= limit, "{total} > {limit}");
    let status = |s: &str| {
        results(&out)
            .iter()
            .filter(|r| r["status"] == json!(s))
            .count()
    };
    let requests = sent(&mock).len() - 1;
    assert!(requests < 10, "{requests}");
    assert_eq!(status("Success") + status("Success (cached)"), {
        let cached = results(&out)
            .iter()
            .filter(|r| r["cacheHit"] == json!(true))
            .count();
        requests + cached
    });
    assert!(status("Budget exceeded") > 0, "{out}");
    assert_eq!(count(&path, "ai_answers"), 0);

    let out = tester(&h.app, {
        let mut a = next;
        a["budgetMicroUsd"] = json!(DEFAULT_BUDGET);
        a
    })
    .await
    .expect("nach dem Anheben");
    assert_eq!(out["budget"]["exhausted"], json!(false));
}

// spec: AI-042 [M4]
// spec: AI-013 [M4]
// spec: AI-014 [M4]
// acceptance: independent
// „Testaufrufe zählen ins Kostenprotokoll (Lauf „Test“), aber nicht ins Crawl-Budget“: Mit einem Crawl-Budget von 1 µUSD
// läuft der Test, der KI-Lauf nicht. Der Verbrauch des Crawl-Budgets bleibt 0, die Kosten stehen im Protokoll und im Export
// `AI:Request Log` mit `Run = Test`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tests_are_logged_but_do_not_use_the_crawl_budget() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    let mut c = cfg(&site, &[SOFT404]);
    c.ai.budget.crawl = MicroUsd(1);
    let path = crawled(&h, &c).await;
    let out = test_urls(&h.app, &["decisions"], &[GONE]).await;
    let r = &results(&out)[0];
    assert_eq!(r["status"], json!("Success"), "{r}");
    let cost = r["costMicroUsd"].as_u64().unwrap();

    let (consumed, reserved, logged) = budget_on_open(&path);
    assert_eq!(logged, cost, "Kosten im Protokoll");
    assert_eq!((consumed, reserved), (0, 0), "Crawl-Budget unberührt");

    let dir = tempfile::tempdir().unwrap();
    let files = os_export::export_bulk(
        &ro(&path),
        &c,
        "AI:Request Log",
        dir.path(),
        os_export::Format::Csv,
    )
    .unwrap();
    let text = std::fs::read_to_string(&files[0].path).unwrap();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let run = lines
        .next()
        .unwrap()
        .split(',')
        .position(|h| h.trim_matches('"') == "Run")
        .expect("Spalte Run");
    let rows: Vec<&str> = lines.collect();
    assert_eq!(rows.len(), 1, "{text}");
    assert_eq!(
        rows[0].split(',').nth(run).map(|v| v.trim_matches('"')),
        Some("Test"),
        "{text}"
    );

    let before = sent(&mock).len();
    let _ = run_ai(&h.app, true).await;
    assert_eq!(sent(&mock).len(), before, "Crawl-Budget von 1 µUSD");
    assert!(count_status(&path, SOFT404, "Budget exceeded") > 0);
}

// spec: AI-042 [M4]
// spec: AI-015 [M4]
// acceptance: independent
// „Testergebnisse werden nicht in die Ergebnisspalten des Crawls übernommen, aber im Cache abgelegt“: Nach dem Test gibt es
// keine Antwort und kein KI-Issue; der folgende KI-Lauf fragt die getestete Seite nicht noch einmal ab.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn results_go_to_the_cache_and_not_to_the_columns() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    let path = crawled(&h, &cfg(&site, &[SOFT404])).await;
    let before = answers(&path);
    test_urls(&h.app, &["decisions", "fallback"], &[GONE]).await;
    assert_eq!(answers(&path), before, "Ergebnisspalten nach dem Test");
    assert_eq!(count(&path, "ai_cache"), 2, "je Weg ein Cache-Eintrag");
    let issues = call(&h.app, "sidebar.issues", json!({})).await;
    assert!(
        issues
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r.get("detection").is_none_or(Value::is_null)),
        "kein Issue aus einem Test: {issues}"
    );

    let requests = sent(&mock).len();
    let again = test_urls(&h.app, &["decisions"], &[GONE]).await;
    assert_eq!(results(&again)[0]["cacheHit"], json!(true));
    assert_eq!(results(&again)[0]["costMicroUsd"], json!(0));
    assert_eq!(sent(&mock).len(), requests, "zweiter Test aus dem Cache");

    run_ai(&h.app, true).await.expect("KI-Lauf");
    assert_eq!(
        status_of(&path, GONE, SOFT404).as_deref(),
        Some("Success (cached)")
    );
    let gone = mock.decision_urls().iter().filter(|u| *u == GONE).count();
    assert_eq!(gone, 1, "nur der Request des Tests");
}

// spec: AI-042 [M4]
// acceptance: independent
// Ein Test nach dem KI-Lauf lässt die vorhandenen Ergebnisse unverändert, auch wenn er einen anderen Weg nimmt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn existing_results_survive_a_test() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    let path = crawled(&h, &cfg(&site, &[SOFT404])).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let before = answers(&path);
    assert!(!before.is_empty());
    let out = test_urls(&h.app, &["fallback"], &[GONE, "http://ai.test/placeholder"]).await;
    assert!(results(&out)
        .iter()
        .all(|r| r["source"] == json!("self-reported")));
    assert_eq!(answers(&path), before);
}

// spec: AI-042 [M4]
// acceptance: independent
// „eine eingefügte Text-/Bildprobe“: Der Text geht wie angezeigt hinaus, das Bild genau einmal; weder Antworten noch
// Adressen des Crawls entstehen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pasted_text_or_image_can_be_tested() {
    let _s = serial().await;
    let (site, mock) = (ai_site().await, ai_mock().await);
    let h = home(&mock, Opts::default());
    grant_vision(&h.settings_dir());
    let h = h.restart();
    let path = crawled(&h, &cfg(&site, &[])).await;
    let urls = count(&path, "urls");
    let probe = "Eingefügte Probe – „Größe“ 42 € für D04";
    let out = tester(
        &h.app,
        json!({ "question": SOFT404, "paths": ["decisions"], "sample": { "title": "Probentitel", "text": probe } }),
    )
    .await
    .unwrap();
    let r = &results(&out)[0];
    assert_eq!(r["status"], json!("Success"), "{r}");
    let input = r["input"].as_str().unwrap();
    assert!(
        input.contains(probe) && input.contains("Probentitel"),
        "{input}"
    );
    let first = sent(&mock);
    let mut texts = Vec::new();
    strings(&first[0].1, &mut texts);
    assert!(texts.iter().any(|t| t == input));

    let png = std::fs::read(repo_file("tests/fixtures/ai/site/images/pack.png")).unwrap();
    let image = base64::engine::general_purpose::STANDARD.encode(&png);
    let out = tester(
        &h.app,
        json!({
            "question": "alt-text-describes-image", "paths": ["decisions"],
            "sample": { "alt": "Alt-Text der Probe D04", "imageBase64": image }
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        results(&out)[0]["status"],
        json!("Success"),
        "{}",
        results(&out)[0]
    );
    let all = sent(&mock);
    assert_eq!(all.len(), 2);
    let mut texts = Vec::new();
    strings(&all[1].1, &mut texts);
    let images = texts
        .iter()
        .filter(|t| t.starts_with("data:image/"))
        .count();
    assert_eq!(images, 1, "genau ein Bild (AI-033)");
    assert!(texts.iter().any(|t| t.contains("Alt-Text der Probe D04")));

    assert_eq!(answers(&path), Vec::<String>::new());
    assert_eq!(count(&path, "urls"), urls);
}
