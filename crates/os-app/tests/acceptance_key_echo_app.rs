//! Unabhängige Abnahme `fix/ai-key-echo` (App): K4-54 (08 AI-020, Nachtrag 01.12.2026) in der Warteschlange während des
//! Crawls, in der KI-Analyse über die App und im Vorschlagslauf (auch gemischt mit zwei Anbietern und mit 401 nur für ein
//! Modell). Die Volltextsuche über die Ausgabewege (K4-102) steht in `acceptance_key_echo_app_ausgabe.rs`.
//!
//! Gegenüber: [`echo::Echo`] reicht alle nicht gestörten Anfragen an den ai-mock weiter. Nur Testschlüssel
//! (`sk-TEST-…`), Mock-Schlüsselbund, nie der Schlüsselbund des Systems.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "../../os-ai/tests/acceptance_key_echo_support/mod.rs"]
mod echo;
#[path = "acceptance_key_echo_app_support/mod.rs"]
mod h;
#[path = "ai_run_support.rs"]
mod run;
#[path = "acceptance_u03_support/run.rs"]
mod runu;
#[path = "suggest_support.rs"]
mod sug;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use h::*;

// ---------------------------------------------------------------------------------------------------------------
// K4-54 in der App

fn reflect(route: AppRoute) -> Form {
    form(route.key, "ganz")
}

fn scoped(counts: &std::collections::BTreeMap<String, u64>) -> Vec<(String, u64)> {
    counts
        .iter()
        .filter(|(k, _)| !k.starts_with("Skipped"))
        .map(|(k, v)| (k.clone(), *v))
        .collect()
}

fn notice_texts(provider: &str) -> (String, String) {
    (
        format!("{provider} hat den API-Schlüssel abgelehnt (HTTP 401); weitere Einträge dieses Anbieters wurden in diesem Lauf nicht gesendet."),
        format!("{provider} rejected the API key (HTTP 401); further entries for this provider were not sent in this run."),
    )
}

// spec: AI-020 [M4]
// K4-54 über die App (`ai.decisionsRun`, OpenAI Decisions, 1 gleichzeitige Anfrage): genau 1 Request, 22 × `Error: 401 …`,
// kein `Pending`, Operation endet, `notices` der Command-Antwort nennen den Anbieter de/en und nicht den Schlüssel.
#[tokio::test]
async fn k4_54_ki_analyse_ueber_die_app() {
    let s = setup(1, false).await;
    let route = DECISIONS;
    let f = reflect(route);
    set_handler(
        &s.echo,
        &s.mock,
        first_posts(route.post, usize::MAX, move |_| {
            error_reply(Flavor::OpenAi, 401, &f)
        }),
    );
    std::fs::create_dir_all(s.dir.path().join("base")).unwrap();
    let base = run::crawled(&s.dir.path().join("base"), &route_cfg(route)).await;
    let path = fresh_copy(&s.app, &base, &s.dir.path().join("case"));
    let status = run_decisions(&s.app).await;
    assert_eq!(s.echo.posts(route.post), 1, "{status:?}");
    let counts = statuses(&path);
    let rows = scoped(&counts);
    assert_eq!(rows.iter().map(|(_, n)| n).sum::<u64>(), 22, "{counts:?}");
    assert!(
        rows.iter().all(|(k, _)| k.starts_with("Error: 401")),
        "{counts:?}"
    );
    assert!(
        rows.iter().all(|(k, _)| hit(k).is_none()),
        "Schlüssel im Status"
    );
    assert_eq!(status.state, os_app::dto::OpState::Done, "{status:?}");
    let result = status.result.clone().unwrap_or(Value::Null);
    let (de, en) = notice_texts("OpenAI");
    let notices = result["notices"].as_array().cloned().unwrap_or_default();
    assert!(
        notices
            .iter()
            .any(|n| n["de"] == json!(de) && n["en"] == json!(en)),
        "notices: {notices:?}"
    );
    assert!(hit(&result.to_string()).is_none());
    assert_eq!(run::logged(&path), 1, "genau 1 Protokollzeile");
}

fn crawl_deps(app: &App) -> os_engine::EngineDeps {
    let mut d = os_engine::testing::test_deps();
    d.clock = Arc::new(SystemClock);
    d.owner_kind = "app";
    d.ai_queue = os_app::commands::ai_run::app_queue(app);
    d
}

// spec: AI-020 [M4]
// K4-54 in der Warteschlange während des Crawls (automatische Ausführung): genau 1 Request, 22 × `Error: 401 …`, kein
// `Pending`, der Crawl und die Warteschlange enden; Diagnosemeldung nennt den Anbieter, nicht den Schlüssel.
#[tokio::test]
async fn k4_54_warteschlange_waehrend_des_crawls() {
    let s = setup(1, false).await;
    let route = DECISIONS;
    let f = reflect(route);
    set_handler(
        &s.echo,
        &s.mock,
        first_posts(route.post, usize::MAX, move |_| {
            error_reply(Flavor::OpenAi, 401, &f)
        }),
    );
    let mut cfg = CrawlConfig::default();
    run::with_questions(&mut cfg, &[run::page_type()]);
    let fx = os_engine::testing::crawl_fixture_with(
        "ai/site",
        "http://ai.test/",
        cfg,
        crawl_deps(&s.app),
    )
    .await;
    let path = fx.dir.path().join("crawl.ospider");
    let counts = statuses(&path);
    assert_eq!(s.echo.posts(route.post), 1, "{counts:?}");
    let rows = scoped(&counts);
    assert_eq!(rows.iter().map(|(_, n)| n).sum::<u64>(), 22, "{counts:?}");
    assert!(
        rows.iter().all(|(k, _)| k.starts_with("Error: 401")),
        "{counts:?}"
    );
    let notes = os_ai::run::notes();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("OpenAI hat den API-Schlüssel abgelehnt")),
        "Diagnosemeldungen: {} Einträge",
        notes.len()
    );
    assert!(
        notes.iter().all(|n| hit(n).is_none()),
        "Schlüssel in einer Diagnosemeldung"
    );
    let bytes: Vec<u8> = ["", "-wal", "-shm"]
        .iter()
        .filter_map(|x| std::fs::read(format!("{}{x}", path.display())).ok())
        .flatten()
        .collect();
    assert!(hit_bytes(&bytes).is_none(), "Schlüssel in der Crawl-Datei");
}

/// Vorschlags-Crawl mit Aufgabenwahl: `suggest-title` bzw. `suggest-meta` auf (Anbieter, Modell, Endpunkt).
fn suggest_file(
    dir: &Path,
    title: Option<(&str, &str, &str)>,
    meta: Option<(&str, &str, &str)>,
) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("suggest.ospider");
    sug::crawl(&path, sug::Inputs::Stored);
    let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
    let mut cfg = f.config().unwrap();
    for (task, choice) in [("suggest-title", title), ("suggest-meta", meta)] {
        if let Some((provider, model, endpoint)) = choice {
            cfg.ai.tasks.insert(
                task.into(),
                os_model::config::TaskModelConfig {
                    model: Some(os_model::config::ModelChoice {
                        provider: provider.into(),
                        model: model.into(),
                        endpoint: endpoint.into(),
                    }),
                    ..Default::default()
                },
            );
        }
    }
    f.set_config(&cfg).unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    path
}

fn grant_suggest(app: &App, provider: &str, element: Element) {
    let gate = os_app::commands::ai_consent::consent_gate(app).unwrap();
    gate.grant(
        os_ai::policy::ConsentKey::new(provider, element.task().as_str(), element.fields()),
        1_764_000_000_000,
        None,
    )
    .unwrap();
}

async fn suggest(app: &App, path: &Path) -> Value {
    open_case(app, path);
    let op = run::call(
        app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title", "suggest-meta"], "confirmed": true}),
    )
    .await
    .expect("ai.suggestRun angenommen");
    let st = run::wait_op(app, &op).await;
    assert_eq!(st.state, os_app::dto::OpState::Done, "{st:?}");
    st.result.unwrap_or(Value::Null)
}

fn element_statuses(result: &Value, element: &str) -> Value {
    result["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["element"] == element)
        .map(|e| e["statuses"].clone())
        .unwrap_or(Value::Null)
}

fn only_401(statuses: &Value) -> bool {
    statuses
        .as_object()
        .is_some_and(|m| !m.is_empty() && m.keys().all(|k| k.starts_with("Error: 401")))
}

// spec: AI-020 [M4]
// K4-54 im Vorschlagslauf (Title und Meta Description über OpenAI Responses): genau 1 Request, alle Einträge beider
// Elemente `Error: 401 …`, Lauf endet, `notices` de/en nennen den Anbieter und nicht den Schlüssel.
#[tokio::test]
async fn k4_54_vorschlagslauf() {
    let s = setup(1, false).await;
    let f = form(KEY_OPENAI, "ganz");
    set_handler(
        &s.echo,
        &s.mock,
        first_posts("/openai/v1/responses", usize::MAX, move |_| {
            error_reply(Flavor::OpenAi, 401, &f)
        }),
    );
    let path = suggest_file(&s.dir.path().join("s"), None, None);
    sug::grant(&s.app, &Element::ALL);
    let result = suggest(&s.app, &path).await;
    assert_eq!(s.echo.posts("/openai/v1/responses"), 1, "{result}");
    for element in ["title", "meta_description"] {
        let st = element_statuses(&result, element);
        assert!(only_401(&st), "{element}: {st}");
    }
    let (de, en) = notice_texts("OpenAI");
    let notices = result["notices"].as_array().cloned().unwrap_or_default();
    assert!(
        notices
            .iter()
            .any(|n| n["de"] == json!(de) && n["en"] == json!(en)),
        "notices: {notices:?}"
    );
    assert!(
        hit(&result.to_string()).is_none(),
        "Schlüssel in ai.suggestRun"
    );
    assert_eq!(result["end"], json!("Completed"), "{result}");
}

// spec: AI-020 [M4]
// K4-54, „Einträge anderer Anbieter laufen weiter“: Title über OpenAI (401), Meta Description über Anthropic → OpenAI
// genau 1 Request, Title-Einträge `Error: 401 …`; Anthropic erhält Requests, Meta-Einträge ohne `Error: 401`.
#[tokio::test]
async fn k4_54_gemischter_vorschlagslauf_anderer_anbieter_laeuft_weiter() {
    let s = setup(1, false).await;
    let f = form(KEY_OPENAI, "ganz");
    set_handler(
        &s.echo,
        &s.mock,
        first_posts("/openai/v1/responses", usize::MAX, move |_| {
            error_reply(Flavor::OpenAi, 401, &f)
        }),
    );
    let path = suggest_file(
        &s.dir.path().join("s"),
        Some(("openai", "gpt-6-luna", "responses")),
        Some(("anthropic", "mock-claude", "messages")),
    );
    grant_suggest(&s.app, "openai", Element::Title);
    grant_suggest(&s.app, "anthropic", Element::MetaDescription);
    let result = suggest(&s.app, &path).await;
    assert_eq!(s.echo.posts("/openai/v1/responses"), 1, "{result}");
    assert!(only_401(&element_statuses(&result, "title")), "{result}");
    assert!(
        s.echo.posts("/anthropic/v1/messages") > 0,
        "Anthropic läuft weiter: {result}"
    );
    let meta = element_statuses(&result, "meta_description");
    assert!(
        meta.as_object()
            .is_some_and(|m| m.keys().all(|k| !k.starts_with("Error: 401"))),
        "Meta über Anthropic: {meta}"
    );
}

// spec: AI-020 [M4]
// K4-54, 401 nur für ein Modell: Title über `gpt-6-luna` (Gegenüber antwortet 401), Meta Description über
// `gpt-6-luna-echo2` desselben Anbieters (würde angenommen) → der Lauf sendet nach der Ablehnung keinen Request mehr an
// OpenAI („kein weiterer Request an diesen Anbieter“): genau 1 Request, beide Elemente `Error: 401 …`.
#[tokio::test]
async fn k4_54_401_nur_fuer_ein_modell_sperrt_den_anbieter() {
    let s = setup(1, false).await;
    let f = form(KEY_OPENAI, "ganz");
    set_handler(&s.echo, &s.mock, move |seen| {
        let body: Value = serde_json::from_str(&seen.body).unwrap_or(Value::Null);
        (seen.is_post()
            && seen.path.starts_with("/openai/v1/responses")
            && body["model"] == json!("gpt-6-luna"))
        .then(|| error_reply(Flavor::OpenAi, 401, &f))
    });
    let path = suggest_file(
        &s.dir.path().join("s"),
        Some(("openai", "gpt-6-luna", "responses")),
        Some(("openai", "gpt-6-luna-echo2", "responses")),
    );
    sug::grant(&s.app, &Element::ALL);
    let result = suggest(&s.app, &path).await;
    assert_eq!(
        s.echo.posts("/openai/v1/responses"),
        1,
        "nach der Ablehnung kein Request mehr an OpenAI: {result}"
    );
    assert!(only_401(&element_statuses(&result, "title")), "{result}");
    assert!(
        only_401(&element_statuses(&result, "meta_description")),
        "{result}"
    );
}
