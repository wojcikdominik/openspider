//! Gemeinsame Hilfen der App-Abnahme `fix/ai-key-echo` (`acceptance_key_echo_app.rs`, `acceptance_key_echo_app_ausgabe.rs`;
//! per `#[path]` eingebunden, ohne eigene Tests). Getrennt am 02.12.2026, damit die Volltextsuche mit Logs auf `trace` in
//! einem eigenen Prozess läuft (das Log-Abonnement des Prozesses wird nur einmal gesetzt).
// acceptance: independent
#![allow(
    dead_code,
    unused_imports,
    clippy::disallowed_types,
    clippy::disallowed_methods
)]

pub(crate) use crate::{base, echo, run, runu, sug, u03};
pub use std::io::Read;
pub use std::path::{Path, PathBuf};
pub use std::sync::atomic::{AtomicUsize, Ordering};
pub use std::sync::Arc;

pub use crate::echo::{
    decisions_reply, error_reply, redirect_loop, spec_forms, spec_leak, spec_leak_bytes,
    success_body, Echo, Endpoint, Flavor, Form, Place, Reply, Seen, KEY_ANTHROPIC, KEY_OPENAI,
    KEY_OPENROUTER, OLLAMA_PASS, OLLAMA_USER,
};
pub use os_ai::tasks::suggest::Element;
pub use os_app::{App, AppConfig};
pub use os_fetch::SecretStoreMut;
pub use os_model::budget::MicroUsd;
pub use os_model::{CrawlConfig, SystemClock};
pub use serde_json::{json, Value};

pub const KEYS: [&str; 3] = [KEY_OPENAI, KEY_ANTHROPIC, KEY_OPENROUTER];

/// Ein Weg eines Laufs in der App.
#[derive(Debug, Clone, Copy)]
pub struct AppRoute {
    pub label: &'static str,
    pub provider: &'static str,
    pub key: &'static str,
    pub flavor: Flavor,
    pub endpoint: Endpoint,
    pub post: &'static str,
    /// Modell und Endpunkt der Aufgabe `decision`; `None` = Standard (OpenAI Decisions).
    pub model: Option<(&'static str, &'static str)>,
}

pub const DECISIONS: AppRoute = AppRoute {
    label: "openai-decisions",
    provider: "openai",
    key: KEY_OPENAI,
    flavor: Flavor::OpenAi,
    endpoint: Endpoint::Decisions,
    post: "/openai/v1/decisions",
    model: None,
};
pub const RESPONSES: AppRoute = AppRoute {
    label: "openai-responses",
    provider: "openai",
    key: KEY_OPENAI,
    flavor: Flavor::OpenAi,
    endpoint: Endpoint::Responses,
    post: "/openai/v1/responses",
    model: Some(("gpt-6-luna", "responses")),
};
pub const ANTHROPIC: AppRoute = AppRoute {
    label: "anthropic",
    provider: "anthropic",
    key: KEY_ANTHROPIC,
    flavor: Flavor::Anthropic,
    endpoint: Endpoint::Messages,
    post: "/anthropic/v1/messages",
    model: Some(("mock-claude", "messages")),
};
pub const OPENROUTER: AppRoute = AppRoute {
    label: "openrouter",
    provider: "openrouter",
    key: KEY_OPENROUTER,
    flavor: Flavor::OpenRouter,
    endpoint: Endpoint::ChatCompletions,
    post: "/openrouter/api/v1/chat/completions",
    model: Some(("mock/text", "chat-completions")),
};

pub const APP_ROUTES: [AppRoute; 4] = [DECISIONS, RESPONSES, ANTHROPIC, OPENROUTER];

pub fn form(key: &str, name: &str) -> Form {
    spec_forms(key)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("Form {name}"))
}

/// Preistabelle des Prozesses (einmalig): die Modelle der Routen dieser Abnahme.
pub fn pricing() {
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
pub fn openai_models() -> Reply {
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
pub fn set_handler(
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
pub fn first_posts(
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
pub fn settings(home: &Path, echo: &Echo, concurrency: u16) {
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
    // Ollama-Server-URL mit Zugangsdaten (Soll nach KEY-N5: nur in der Einstellung selbst).
    s.ai_app.provider_endpoints.insert(
        "ollama".into(),
        os_model::config::ProviderEndpoint {
            timeout_seconds: 20,
            concurrent_requests: 1,
            base_url: Some(format!(
                "http://{OLLAMA_USER}:{OLLAMA_PASS}@{}/ollama",
                echo.addr
            )),
            ..Default::default()
        },
    );
    s.logging.level = "trace".into();
    s.save(home).unwrap();
}

pub struct Setup {
    pub dir: tempfile::TempDir,
    pub home: PathBuf,
    pub mock: run::Mock,
    pub echo: Echo,
    pub app: App,
}

pub async fn setup(concurrency: u16, logging: bool) -> Setup {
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

pub fn route_cfg(route: AppRoute) -> CrawlConfig {
    match route.model {
        Some((model, endpoint)) => runu::cfg_with_model(route.provider, model, endpoint),
        None => runu::cfg(),
    }
}

/// Öffnet `path` im Fenster `main` unter einer eigenen Kennung (jeder Fall seine eigene Sitzung).
pub fn open_case(app: &App, path: &Path) {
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
pub fn fresh_copy(app: &App, base: &Path, dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("crawl.ospider");
    std::fs::copy(base, &path).unwrap();
    open_case(app, &path);
    path
}

pub async fn run_decisions(app: &App) -> os_app::dto::OpStatus {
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
pub async fn command(app: &App, name: &str, args: Value) -> String {
    match run::call(app, name, args).await {
        Ok(v) if v.get("opId").is_some() => format!("{:?}", run::wait_op(app, &v).await),
        Ok(v) => v.to_string(),
        Err(e) => format!("{e:?}"),
    }
}

/// Position eines Teilstücks im Schlüssel (statt des Teilstücks selbst, damit keine Meldung den Schlüssel enthält).
pub fn hit(text: &str) -> Option<String> {
    KEYS.iter().find_map(|k| {
        spec_leak(text, k).map(|w| format!("Teilstück ab Stelle {:?}", k.find(w.as_str())))
    })
}

/// Mischfunktion für 8-Byte-Fenster als `u64` (schneller als SipHash; Verschlankung 02.12.2026).
#[derive(Default)]
pub struct Mix(u64);
impl std::hash::Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = x.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// Fenster → (Quelle, Stelle): Quelle 0–2 = Schlüssel aus [`KEYS`] (auch URL-kodiert), 100/101 = Ollama-Benutzer/-Kennwort.
type Table = std::collections::HashMap<u64, (usize, usize), std::hash::BuildHasherDefault<Mix>>;

fn table() -> &'static Table {
    static T: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = Table::default();
        let mut add = |src: usize, text: &str| {
            let b = text.as_bytes();
            for i in 0..=b.len().saturating_sub(8) {
                if i + 8 <= b.len() {
                    let v = u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
                    t.entry(v).or_insert((src, i));
                }
            }
        };
        for (i, k) in KEYS.iter().enumerate() {
            add(i, k);
            add(i, &echo::percent_encode(k));
        }
        add(100, OLLAMA_USER);
        add(101, OLLAMA_PASS);
        t
    })
}

/// Erstes Fenster aus [`table`] in `bytes` (Schlüssel bzw. Ollama-Zugangsdaten), in einem Durchlauf.
fn first_hit(bytes: &[u8], ollama: bool) -> Option<(usize, usize)> {
    let t = table();
    bytes.windows(8).find_map(|w| {
        let v = u64::from_le_bytes(w.try_into().unwrap());
        t.get(&v)
            .copied()
            .filter(|(src, _)| (*src >= 100) == ollama)
    })
}

pub fn hit_bytes(bytes: &[u8]) -> Option<String> {
    first_hit(bytes, false).map(|(k, pos)| format!("Schlüssel {k}, Teilstück ab Stelle {pos}"))
}

/// Benutzer oder Kennwort der Ollama-URL (Teilstück ab 8 Zeichen) in `bytes`.
pub fn ollama_bytes(bytes: &[u8]) -> bool {
    first_hit(bytes, true).is_some()
}

/// Alle Dateien unter `dir` (auch ZIP-Inhalte: Diagnosepaket, XLSX) mit dem Schlüssel in einer Form nach K4-102.
pub fn scan_dir(dir: &Path) -> Vec<String> {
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
pub fn scan_db(path: &Path) -> Vec<String> {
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
pub fn statuses(path: &Path) -> std::collections::BTreeMap<String, u64> {
    run::counts(path)
}

pub fn record(failures: &mut Vec<String>, label: &str, found: Vec<String>) {
    for f in found {
        failures.push(format!("{label}: {f}"));
    }
}

/// Alle Formen nach K4-102 des Schlüssels `key` in einer Form (Körper) bzw. nur die kopfzeilentauglichen (Header).
pub fn all_forms(key: &str) -> (Form, Form) {
    let forms = spec_forms(key);
    (
        echo::combined("alle-K4-102", &forms),
        echo::combined_header("alle-kopfzeile", &forms),
    )
}

/// Request-ID-Header und `www-authenticate` mit der Kopfzeilen-Form.
pub fn reflect_headers(header: &Form) -> Vec<(String, String)> {
    let h = header.raw();
    vec![
        ("request-id".into(), h.clone()),
        ("x-request-id".into(), h.clone()),
        ("x-generation-id".into(), h.clone()),
        (
            "www-authenticate".into(),
            format!("Bearer error=\"invalid_token\", error_description=\"{h}\""),
        ),
    ]
}

/// Folge gestörter Antworten eines Laufs (je POST an den Weg, gleichzeitige Anfragen = 1): Refusal mit Request-ID-Headern,
/// Antwort-`id` ohne Header, 403, 429 × 6, 500 × 6, 502-HTML × 6, zuletzt 401 (beendet den Lauf, K4-54). Überall alle
/// Formen nach K4-102; Fehlerantworten mit `retry-after: 0`.
pub fn reflect_sequence(
    flavor: Flavor,
    endpoint: Endpoint,
    key: &'static str,
) -> impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static {
    let (full, header) = all_forms(key);
    move |seen: &Seen, i: usize| {
        let err =
            |status: u16| error_reply(flavor, status, &full).with_headers(reflect_headers(&header));
        match i {
            0 => {
                let r = if endpoint == Endpoint::Decisions {
                    decisions_reply(seen, Place::Refusal, &full)
                } else {
                    Reply::json(200, &success_body(endpoint, &full, Place::Refusal))
                };
                r.with_headers(reflect_headers(&header))
            }
            1 => {
                if endpoint == Endpoint::Decisions {
                    decisions_reply(seen, Place::BodyId, &full)
                } else {
                    Reply::json(200, &success_body(endpoint, &full, Place::BodyId))
                }
            }
            2 => err(403),
            3..=8 => err(429),
            9..=14 => err(500),
            15..=20 => echo::reply_for(flavor, endpoint, 502, Place::Html, &full)
                .with_headers(vec![("retry-after".into(), "0".into())]),
            _ => err(401),
        }
    }
}

/// Kurze Folge für den Vorschlagslauf: Refusal mit Request-ID-Headern, Antwort-`id` ohne Header, 403, dann 401.
pub fn reflect_sequence_short(
    flavor: Flavor,
    endpoint: Endpoint,
    key: &'static str,
) -> impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static {
    let full = reflect_sequence(flavor, endpoint, key);
    move |seen: &Seen, i: usize| match i {
        0..=2 => full(seen, i),
        _ => full(seen, 21),
    }
}

/// Modellliste je Anbieter mit einem gültigen Modell und einem Eintrag, dessen ID und Anzeigename den Schlüssel in allen
/// Formen tragen (KEY-N3: verwerfen).
pub fn models_with_key(provider: &str, key: &str) -> Reply {
    let (full, _) = all_forms(key);
    let k: Value = serde_json::from_str(&full.json_literal()).unwrap();
    let body = match provider {
        "anthropic" => json!({"data": [
            {"id": "mock-claude", "display_name": "Mock", "type": "model", "max_input_tokens": 200000,
             "max_tokens": 8192, "capabilities": {"structured_outputs": {"supported": true},
             "image_input": {"supported": true}, "batch": {"supported": false}}},
            {"id": k, "display_name": k, "type": "model", "max_input_tokens": 1000, "max_tokens": 100,
             "capabilities": {"structured_outputs": {"supported": true}}}], "has_more": false}),
        "openrouter" => json!({"data": [
            {"id": "mock/text", "name": "Mock text", "context_length": 200000,
             "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
             "supported_parameters": ["response_format", "structured_outputs"],
             "pricing": {"prompt": "0.000001", "completion": "0.000005", "request": "0", "image": "0"}},
            {"id": k, "name": k, "context_length": 1000,
             "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
             "supported_parameters": ["response_format"],
             "pricing": {"prompt": "0.000001", "completion": "0.000005"}}]}),
        _ => json!({"object": "list", "data": [
            {"id": "gpt-6-luna", "object": "model", "owned_by": "openai"},
            {"id": "gpt-6-luna-echo2", "object": "model", "owned_by": "openai"},
            {"id": k, "object": "model", "owned_by": k}]}),
    };
    Reply::json(200, &body.to_string())
}

/// Trennt das Konto (Fehler bei schon getrenntem Konto sind ohne Bedeutung).
pub async fn disconnect(app: &App, provider: &str) {
    let _ = base::act(app, json!({"action": "disconnect", "provider": provider})).await;
}

/// Pfadpräfix der Anbieter am Gegenüber.
pub fn prefix_of(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "/anthropic/",
        "openrouter" => "/openrouter/",
        _ => "/openai/",
    }
}

pub fn ollama_creds_in(text: &str) -> bool {
    text.contains(OLLAMA_USER) || text.contains(OLLAMA_PASS)
}

/// Dateien unter `dir` (auch ZIP-Inhalte) mit Benutzer oder Kennwort der Ollama-URL, außer der Einstellungsdatei selbst.
pub fn scan_dir_ollama(dir: &Path, settings_file: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    let found = ollama_bytes;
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
            if p == settings_file {
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            if found(&bytes) {
                out.push(format!("{}: Ollama-Zugangsdaten", p.display()));
            }
            if bytes.starts_with(b"PK") {
                if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
                    for i in 0..zip.len() {
                        let Ok(mut f) = zip.by_index(i) else { continue };
                        let mut content = Vec::new();
                        let _ = f.read_to_end(&mut content);
                        if found(&content) {
                            let name = f.name().map(|n| n.to_string()).unwrap_or_default();
                            out.push(format!("{}!{name}: Ollama-Zugangsdaten", p.display()));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Konten-Sicht ohne das Eingabefeld `serverUrl` (Eingabewert der Einstellung, vom Orchestrator ausgenommen).
pub fn without_server_url(mut v: Value) -> String {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.remove("serverUrl");
                m.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    v.to_string()
}

pub async fn exports(app: &App, names: &[&str], out: &Path) -> Vec<String> {
    let mut texts = Vec::new();
    for name in names {
        for format in ["csv", "xlsx"] {
            let dir = out.join(format);
            std::fs::create_dir_all(&dir).unwrap();
            let r = command(
                app,
                "export.bulk",
                json!({"name": name, "dir": dir, "format": format, "singleWorkbook": false}),
            )
            .await;
            texts.push(format!("export.bulk {name} {format}: {r}"));
        }
    }
    texts
}
