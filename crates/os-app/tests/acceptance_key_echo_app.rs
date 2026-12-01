//! Unabhängige Abnahme `fix/ai-key-echo` (App): Ausgabewege und Laufarten.
//!
//! - K4-102 (08 AI-020, Nachtrag 01.12.2026; AI-009, AI-014, INTEG-002): Der Gegenüber auf Loopback spiegelt den
//!   Schlüssel bei 401, 403, 429 und 500 (sowie in Refusal-Text und Antwort-`id` bei 200) in jeder Form nach K4-102 –
//!   KI-Analyse über OpenAI Decisions, OpenAI Responses (Ersatzweg), Anthropic und OpenRouter, Vorschlagslauf über
//!   OpenAI Responses. Volltextsuche (byteweise, jedes Teilstück ab 8 Zeichen und die URL-kodierte Form) über: Crawl-Datei
//!   samt `-wal`/`-shm` (vor und nach Checkpoint und Schließen), alle KI-Tabellen der Crawl-Datei, Einstellungsordner
//!   und Logs auf Stufe `trace`, Exporte `AI:Request Log`, `AI Decisions:All Answers`, `AI Suggestions:All
//!   Suggestions`, Command-Antworten (`ai.decisionsRun`, `ai.suggestRun`, `ai.costEstimate`, `ai.costBudget`,
//!   `ai.accountsList`, `ai.accountsTest`, `api.status`) und Diagnosepaket (`diag.bundle`).
//! - K4-54: Warteschlange während des Crawls, KI-Analyse über die App, Vorschlagslauf (auch gemischt mit zwei Anbietern
//!   und mit 401 nur für ein Modell).
//!
//! Gegenüber: [`echo::Echo`] reicht alle nicht gestörten Anfragen an den ai-mock weiter. Nur Testschlüssel
//! (`sk-TEST-…`), Mock-Schlüsselbund, nie der Schlüsselbund des Systems.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "../../os-ai/tests/acceptance_key_echo_support/mod.rs"]
mod echo;
#[path = "ai_run_support.rs"]
mod run;
#[path = "acceptance_u03_support/run.rs"]
mod runu;
#[path = "suggest_support.rs"]
mod sug;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use echo::{
    decisions_reply, error_reply, redirect_loop, spec_forms, spec_leak, spec_leak_bytes,
    success_body, Echo, Endpoint, Flavor, Form, Place, Reply, Seen, KEY_ANTHROPIC, KEY_OPENAI,
    KEY_OPENROUTER,
};
use os_ai::tasks::suggest::Element;
use os_app::{App, AppConfig};
use os_fetch::SecretStoreMut;
use os_model::budget::MicroUsd;
use os_model::{CrawlConfig, SystemClock};
use serde_json::{json, Value};

const KEYS: [&str; 3] = [KEY_OPENAI, KEY_ANTHROPIC, KEY_OPENROUTER];

/// Ein Weg eines Laufs in der App.
#[derive(Debug, Clone, Copy)]
struct AppRoute {
    label: &'static str,
    provider: &'static str,
    key: &'static str,
    flavor: Flavor,
    endpoint: Endpoint,
    post: &'static str,
    /// Modell und Endpunkt der Aufgabe `decision`; `None` = Standard (OpenAI Decisions).
    model: Option<(&'static str, &'static str)>,
}

const DECISIONS: AppRoute = AppRoute {
    label: "openai-decisions",
    provider: "openai",
    key: KEY_OPENAI,
    flavor: Flavor::OpenAi,
    endpoint: Endpoint::Decisions,
    post: "/openai/v1/decisions",
    model: None,
};
const RESPONSES: AppRoute = AppRoute {
    label: "openai-responses",
    provider: "openai",
    key: KEY_OPENAI,
    flavor: Flavor::OpenAi,
    endpoint: Endpoint::Responses,
    post: "/openai/v1/responses",
    model: Some(("gpt-6-luna", "responses")),
};
const ANTHROPIC: AppRoute = AppRoute {
    label: "anthropic",
    provider: "anthropic",
    key: KEY_ANTHROPIC,
    flavor: Flavor::Anthropic,
    endpoint: Endpoint::Messages,
    post: "/anthropic/v1/messages",
    model: Some(("mock-claude", "messages")),
};
const OPENROUTER: AppRoute = AppRoute {
    label: "openrouter",
    provider: "openrouter",
    key: KEY_OPENROUTER,
    flavor: Flavor::OpenRouter,
    endpoint: Endpoint::ChatCompletions,
    post: "/openrouter/api/v1/chat/completions",
    model: Some(("mock/text", "chat-completions")),
};

const APP_ROUTES: [AppRoute; 4] = [DECISIONS, RESPONSES, ANTHROPIC, OPENROUTER];

/// Formen nach K4-102 für die App-Läufe (die vollständige Formenmenge prüft die Adapter-Abnahme in os-ai).
const APP_FORMS: [&str; 8] = [
    "ganz",
    "leerraum",
    "bearer",
    "url-kodiert",
    "teil8-mid",
    "teil12-end",
    "zwei-haelften-zeilenumbruch",
    "json-escape",
];

fn form(key: &str, name: &str) -> Form {
    spec_forms(key)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("Form {name}"))
}

/// Preistabelle des Prozesses (einmalig): die Modelle der Routen dieser Abnahme.
fn pricing() {
    runu::pricing_once(|| {
        let (y, m, d) = runu::today();
        let v = u03::days_before(y, m, d, 5);
        json!([
            u03::price_entry("anthropic", "mock-claude", "messages", 1.0, 5.0, &v),
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna",
                "decisions",
                0.1,
                0.0,
                &v,
                u03::openai_caps("decisions")
            ),
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna",
                "responses",
                0.1,
                0.5,
                &v,
                u03::openai_caps("responses")
            ),
            u03::price_entry_caps(
                "openai",
                "gpt-6-luna-echo2",
                "responses",
                0.1,
                0.5,
                &v,
                u03::openai_caps("responses")
            ),
        ])
    });
}

/// Modellliste von OpenAI am Gegenüber (mit dem zweiten Responses-Modell für „401 nur für ein Modell“).
fn openai_models() -> Reply {
    Reply::json(
        200,
        &json!({"object": "list", "data": [
            {"id": "gpt-6-luna", "object": "model", "owned_by": "openai"},
            {"id": "gpt-6-luna-echo2", "object": "model", "owned_by": "openai"}
        ]})
        .to_string(),
    )
}

/// Regel des Gegenübers: Weiterleitungsschleife, gestörte Anfragen nach `inject`, OpenAI-Modellliste, sonst weiter an den
/// ai-mock.
fn set_handler(
    echo: &Echo,
    mock: &run::Mock,
    inject: impl Fn(&Seen) -> Option<Reply> + Send + Sync + 'static,
) {
    let fwd = mock.url("");
    echo.set(move |s, _| {
        if let Some(r) = redirect_loop(s) {
            return r;
        }
        if let Some(r) = inject(s) {
            return r;
        }
        if s.method == "GET" && s.path.starts_with("/openai/v1/models") {
            return openai_models();
        }
        Reply::Forward(fwd.clone())
    });
}

/// Die ersten `budget` POST-Anfragen an `post` erhalten `reply(seen)`.
fn first_posts(
    post: &'static str,
    budget: usize,
    reply: impl Fn(&Seen) -> Reply + Send + Sync + 'static,
) -> impl Fn(&Seen) -> Option<Reply> + Send + Sync + 'static {
    let n = Arc::new(AtomicUsize::new(0));
    move |s: &Seen| {
        if s.is_post() && s.path.starts_with(post) && n.fetch_add(1, Ordering::SeqCst) < budget {
            Some(reply(s))
        } else {
            None
        }
    }
}

/// App-Einstellungen: Schalter an, alle Schlüssel-Anbieter auf den Gegenüber, `concurrency` gleichzeitige Anfragen,
/// keine Bestätigung, Schwärzung aus, Log-Stufe `trace`.
fn settings(home: &Path, echo: &Echo, concurrency: u16) {
    std::fs::create_dir_all(home).unwrap();
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(run::NO_CONFIRMATION);
    s.ai_app.redact_personal_data = false;
    for (p, path) in [
        ("openai", "/openai/v1"),
        ("anthropic", "/anthropic"),
        ("openrouter", "/openrouter/api/v1"),
    ] {
        s.ai_app.provider_endpoints.insert(
            p.into(),
            os_model::config::ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: concurrency,
                base_url: Some(echo.url(path)),
                ..Default::default()
            },
        );
    }
    s.logging.level = "trace".into();
    s.save(home).unwrap();
}

struct Setup {
    dir: tempfile::TempDir,
    home: PathBuf,
    mock: run::Mock,
    echo: Echo,
    app: App,
}

async fn setup(concurrency: u16, logging: bool) -> Setup {
    pricing();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mock = run::Mock::start().await;
    let echo = Echo::start().await;
    set_handler(&echo, &mock, |_| None);
    settings(&home, &echo, concurrency);
    let kc = Arc::new(base::Keychain::default());
    for (account, key) in [
        ("ai.openai", KEY_OPENAI),
        ("ai.anthropic", KEY_ANTHROPIC),
        ("ai.openrouter", KEY_OPENROUTER),
    ] {
        SecretStoreMut::set(&kc.inner, account, key).unwrap();
    }
    let app = App::new(AppConfig::new(&home).with_secrets(kc)).expect("App startet");
    if logging {
        os_app::logging::init_for_app(&app);
    }
    for p in ["openai", "anthropic", "openrouter"] {
        let view = base::act(&app, json!({"action": "connect", "provider": p}))
            .await
            .unwrap();
        assert_eq!(
            base::account(&view, p)["state"],
            json!("connected"),
            "{p}: {view}"
        );
    }
    run::grant(&app, &[run::page_type()]);
    runu::grant_for(&app, "anthropic");
    runu::grant_for(&app, "openrouter");
    Setup {
        dir,
        home,
        mock,
        echo,
        app,
    }
}

fn route_cfg(route: AppRoute) -> CrawlConfig {
    match route.model {
        Some((model, endpoint)) => runu::cfg_with_model(route.provider, model, endpoint),
        None => runu::cfg(),
    }
}

/// Öffnet `path` im Fenster `main` unter einer eigenen Kennung (jeder Fall seine eigene Sitzung).
fn open_case(app: &App, path: &Path) {
    static N: AtomicUsize = AtomicUsize::new(0);
    let cfg = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let key = os_app::pool::CrawlKey(format!("key-echo-{}", N.fetch_add(1, Ordering::SeqCst)));
    app.register_crawl(key.clone(), path.to_path_buf());
    app.sessions().set_current(
        os_app::WindowId("main".into()),
        os_app::runtime::sessions::SessionInfo {
            key,
            path: path.to_path_buf(),
            config: Arc::new(cfg),
            state: os_model::CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

/// Kopie der Crawl-Datei `base` unter `dir`, in der App geöffnet.
fn fresh_copy(app: &App, base: &Path, dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("crawl.ospider");
    std::fs::copy(base, &path).unwrap();
    open_case(app, &path);
    path
}

async fn run_decisions(app: &App) -> os_app::dto::OpStatus {
    let op = run::call(
        app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await
    .expect("ai.decisionsRun angenommen");
    run::wait_op(app, &op).await
}

/// Ergebnis eines Commands (bei einer Operation deren Ende).
async fn command(app: &App, name: &str, args: Value) -> String {
    match run::call(app, name, args).await {
        Ok(v) if v.get("opId").is_some() => format!("{:?}", run::wait_op(app, &v).await),
        Ok(v) => v.to_string(),
        Err(e) => format!("{e:?}"),
    }
}

async fn export(app: &App, name: &str, out: &Path) -> String {
    std::fs::create_dir_all(out).unwrap();
    command(
        app,
        "export.bulk",
        json!({"name": name, "dir": out, "format": "csv", "singleWorkbook": false}),
    )
    .await
}

/// Position eines Teilstücks im Schlüssel (statt des Teilstücks selbst, damit keine Meldung den Schlüssel enthält).
fn hit(text: &str) -> Option<String> {
    KEYS.iter().find_map(|k| {
        spec_leak(text, k).map(|w| format!("Teilstück ab Stelle {:?}", k.find(w.as_str())))
    })
}

fn hit_bytes(bytes: &[u8]) -> Option<String> {
    KEYS.iter().find_map(|k| {
        spec_leak_bytes(bytes, k).map(|w| format!("Teilstück ab Stelle {:?}", k.find(w.as_str())))
    })
}

/// Alle Dateien unter `dir` (auch ZIP-Inhalte: Diagnosepaket, XLSX) mit dem Schlüssel in einer Form nach K4-102.
fn scan_dir(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            if let Some(h) = hit_bytes(&bytes) {
                out.push(format!("{}: {h}", p.display()));
            }
            if bytes.starts_with(b"PK") {
                if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
                    for i in 0..zip.len() {
                        let Ok(mut f) = zip.by_index(i) else { continue };
                        let mut content = Vec::new();
                        let _ = f.read_to_end(&mut content);
                        if let Some(h) = hit_bytes(&content) {
                            let name = f.name().map(|n| n.to_string()).unwrap_or_default();
                            out.push(format!("{}!{name}: {h}", p.display()));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Alle Werte aller Tabellen `ai_%` der Crawl-Datei mit dem Schlüssel.
fn scan_db(path: &Path) -> Vec<String> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    let conn = f.conn();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'ai%'")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    let mut out = Vec::new();
    for t in tables {
        let Ok(mut stmt) = conn.prepare(&format!("SELECT * FROM \"{t}\"")) else {
            continue;
        };
        let names: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
        let Ok(mut rows) = stmt.query([]) else {
            continue;
        };
        while let Ok(Some(row)) = rows.next() {
            for (i, name) in names.iter().enumerate() {
                let text = match row.get_ref(i) {
                    Ok(rusqlite::types::ValueRef::Text(b))
                    | Ok(rusqlite::types::ValueRef::Blob(b)) => {
                        String::from_utf8_lossy(b).into_owned()
                    }
                    _ => continue,
                };
                if let Some(h) = hit(&text) {
                    out.push(format!("{t}.{name}: {h}"));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Statuswerte aller Einträge der Seitentyp-Frage.
fn statuses(path: &Path) -> std::collections::BTreeMap<String, u64> {
    run::counts(path)
}

fn record(failures: &mut Vec<String>, label: &str, found: Vec<String>) {
    for f in found {
        failures.push(format!("{label}: {f}"));
    }
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// spec: AI-014 [M4]
// K4-102, Kriterium: „Mock spiegelt den Schlüssel bei 401, 403, 429 und 500 in jeder der genannten Formen zurück,
// Decisions- und Vorschlagslauf je Anbieter → Volltextsuche über Crawl-Datei samt -wal/-shm, Profil,
// Einstellungsordner, Logs, die Exporte „AI:Request Log“ und „AI Decisions: All Answers“ und das Diagnosepaket findet den
// Schlüssel in keiner Form.“ Zusätzlich: alle KI-Tabellen, Command-Antworten, `ai.accountsTest` mit gespiegeltem
// Schlüssel, Refusal-Text und Antwort-`id` bei 200.
#[tokio::test]
async fn k4_102_kein_ausgabeweg_der_app_enthaelt_den_schluessel() {
    let s = setup(1, true).await;
    let app = &s.app;
    let mut failures: Vec<String> = Vec::new();
    let mut cases = 0usize;
    let mut paths: Vec<PathBuf> = Vec::new();

    // KI-Analyse je Weg, Status und Form.
    for route in APP_ROUTES {
        let base_dir = s.dir.path().join(format!("base-{}", route.label));
        std::fs::create_dir_all(&base_dir).unwrap();
        let base = run::crawled(&base_dir, &route_cfg(route)).await;
        let mut variants: Vec<(String, u16, Place, Form)> = Vec::new();
        for status in [401u16, 403, 429, 500] {
            for name in APP_FORMS {
                variants.push((
                    format!("{status}"),
                    status,
                    Place::Message,
                    form(route.key, name),
                ));
            }
        }
        for name in ["ganz", "url-kodiert"] {
            variants.push((
                "200-refusal".into(),
                200,
                Place::Refusal,
                form(route.key, name),
            ));
            variants.push((
                "200-body-id".into(),
                200,
                Place::BodyId,
                form(route.key, name),
            ));
        }
        for (i, (tag, status, place, f)) in variants.into_iter().enumerate() {
            let label = format!("{} {tag} {}", route.label, f.name);
            let budget = match status {
                429 | 500 => 12,
                _ => 2,
            };
            let ff = f.clone();
            let (flavor, endpoint) = (route.flavor, route.endpoint);
            set_handler(
                &s.echo,
                &s.mock,
                first_posts(route.post, budget, move |seen| {
                    if status != 200 {
                        error_reply(flavor, status, &ff)
                    } else if endpoint == Endpoint::Decisions {
                        decisions_reply(seen, place, &ff)
                    } else {
                        Reply::json(200, &success_body(endpoint, &ff, place))
                    }
                }),
            );
            let case_dir = s.dir.path().join(format!("case-{}-{i}", route.label));
            let path = fresh_copy(app, &base, &case_dir);
            let before = s.echo.posts(route.post);
            let started = std::time::Instant::now();
            let status_op = run_decisions(app).await;
            eprintln!("KEY-ECHO-APP-FALL {label}: Lauf {:?}", started.elapsed());
            cases += 1;
            if s.echo.posts(route.post) == before {
                failures.push(format!(
                    "{label}: kein Request an {} (Lauf: {status_op:?})",
                    route.post
                ));
            }
            let st = statuses(&path);
            if !st
                .keys()
                .any(|k| k.starts_with("Error") || k == "Refusal" || k == "Success")
            {
                failures.push(format!("{label}: unerwartete Statuswerte {st:?}"));
            }
            if let Some(h) = hit(&format!("{status_op:?}")) {
                failures.push(format!("{label}: ai.decisionsRun-Antwort: {h}"));
            }
            for k in st.keys() {
                if let Some(h) = hit(k) {
                    failures.push(format!("{label}: Status: {h}"));
                }
            }
            record(&mut failures, &label, scan_db(&path));
            let out = case_dir.join("export");
            for name in ["AI:Request Log", "AI Decisions:All Answers"] {
                let r = export(app, name, &out).await;
                if let Some(h) = hit(&r) {
                    failures.push(format!("{label}: export.bulk {name}: {h}"));
                }
            }
            record(&mut failures, &label, scan_dir(&case_dir));
            eprintln!("KEY-ECHO-APP-FALL {label}: fertig {:?}", started.elapsed());
            paths.push(path);
        }
        // Command-Antworten nach den Läufen dieses Wegs.
        for (name, args) in [
            (
                "ai.costEstimate",
                json!({"tasks": [], "sample": null, "budgetMicroUsd": null}),
            ),
            ("ai.costBudget", Value::Null),
            ("ai.costLog", Value::Null),
            ("ai.accountsList", Value::Null),
            ("api.status", Value::Null),
        ] {
            let r = command(app, name, args).await;
            if let Some(h) = hit(&r) {
                failures.push(format!("{} {name}: {h}", route.label));
            }
        }
    }

    // „Verbinden“ (ai.accountsTest) mit gespiegeltem Schlüssel in der Modellliste.
    for (provider, key, flavor) in [
        ("openai", KEY_OPENAI, Flavor::OpenAi),
        ("anthropic", KEY_ANTHROPIC, Flavor::Anthropic),
        ("openrouter", KEY_OPENROUTER, Flavor::OpenRouter),
    ] {
        for status in [401u16, 403, 429, 500] {
            for name in ["ganz", "bearer", "url-kodiert", "teil8-mid"] {
                let f = form(key, name);
                let prefix = format!("/{provider}/");
                set_handler(&s.echo, &s.mock, move |seen| {
                    (seen.method == "GET" && seen.path.starts_with(&prefix))
                        .then(|| error_reply(flavor, status, &f))
                });
                let r = command(
                    app,
                    "ai.accountsTest",
                    json!({"action": "connect", "provider": provider}),
                )
                .await;
                let l = command(app, "ai.accountsList", Value::Null).await;
                cases += 1;
                for (what, text) in [("ai.accountsTest", r), ("ai.accountsList", l)] {
                    if let Some(h) = hit(&text) {
                        failures.push(format!("{provider} {status} {name}: {what}: {h}"));
                    }
                }
            }
        }
    }
    set_handler(&s.echo, &s.mock, |_| None);
    for p in ["openai", "anthropic", "openrouter"] {
        let _ = command(
            app,
            "ai.accountsTest",
            json!({"action": "connect", "provider": p}),
        )
        .await;
    }

    // Vorschlagslauf (OpenAI Responses) je Status und Form.
    for status in [401u16, 403, 429, 500] {
        for name in ["ganz", "url-kodiert", "teil8-mid", "json-escape"] {
            let f = form(KEY_OPENAI, name);
            let budget = if matches!(status, 429 | 500) { 12 } else { 2 };
            set_handler(
                &s.echo,
                &s.mock,
                first_posts("/openai/v1/responses", budget, move |_| {
                    error_reply(Flavor::OpenAi, status, &f)
                }),
            );
            let case_dir = s.dir.path().join(format!("suggest-{status}-{name}"));
            std::fs::create_dir_all(&case_dir).unwrap();
            let path = case_dir.join("suggest.ospider");
            sug::crawl(&path, sug::Inputs::Stored);
            open_case(app, &path);
            sug::grant(app, &Element::ALL);
            let r = command(
                app,
                "ai.suggestRun",
                json!({"tasks": ["suggest-title", "suggest-meta"], "confirmed": true}),
            )
            .await;
            cases += 1;
            let label = format!("vorschlag {status} {name}");
            if let Some(h) = hit(&r) {
                failures.push(format!("{label}: ai.suggestRun-Antwort: {h}"));
            }
            record(&mut failures, &label, scan_db(&path));
            let out = case_dir.join("export");
            for e in ["AI:Request Log", "AI Suggestions:All Suggestions"] {
                let _ = export(app, e, &out).await;
            }
            record(&mut failures, &label, scan_dir(&case_dir));
            paths.push(path);
        }
    }

    // Diagnosepaket.
    let zip = s.dir.path().join("diag").join("openspider-diagnostics.zip");
    std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
    let r = command(app, "diag.bundle", json!({"dest": zip})).await;
    if let Some(h) = hit(&r) {
        failures.push(format!("diag.bundle-Antwort: {h}"));
    }
    if !zip.is_file() {
        failures.push(format!("Diagnosepaket nicht erzeugt: {r}"));
    }
    record(
        &mut failures,
        "Diagnosepaket",
        scan_dir(zip.parent().unwrap()),
    );

    // Einstellungsordner und Logs (Stufe trace) im laufenden Betrieb.
    record(&mut failures, "Einstellungsordner/Logs", scan_dir(&s.home));

    // Nach Checkpoint und Schließen: App beenden, jede Crawl-Datei schreiben und schließen, alles erneut durchsuchen.
    drop(s.app);
    for p in &paths {
        if let Ok(f) = os_store::CrawlFile::open(p, os_store::OpenMode::ReadWrite) {
            let _ = f.checkpoint_and_truncate();
        }
    }
    record(&mut failures, "nach Checkpoint", scan_dir(s.dir.path()));

    eprintln!(
        "KEY-ECHO-APP: {cases} Fälle, {} Crawl-Dateien, {} Funde",
        paths.len(),
        failures.len()
    );
    failures.sort();
    failures.dedup();
    assert!(
        failures.is_empty(),
        "Schlüssel in Ausgabewegen der App ({} Funde):\n{}",
        failures.len(),
        failures
            .iter()
            .take(80)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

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
