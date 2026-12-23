//! Hilfen der unabhängigen Abnahme M4-V02 (os-app): eigene Site mit Bildern, eigener ai-mock, App mit Einwilligung über die
//! Commands des Dialogs. Alles auf 127.0.0.1, Schlüssel erfunden und nur im Arbeitsspeicher.
//!
//! Antworten des ai-mock hängen an der ersten `MOCK-ID:` der Eingabe. Bilder tragen sie in der Adresse
//! (`zelt.png?m=MOCK-ID:v02t-zelt`), Seiten im Text.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_store::ai::suggestions::{self as store, ElementRecord};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

use crate::acceptance_d05_support::{call, crawl_to_end, input_text, outcome, profile, ro, START};

pub const KEY: &str = "sk-TEST-V02-acceptance-0000000000";

// ---------------------------------------------------------------------------------------------------------------
// Bilder

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for b in data {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// Gültiges, unkomprimiertes PNG (48 × 32), dessen Bildpunkte mit `MARK-V02-<name>` beginnen.
pub fn png(name: &str) -> Vec<u8> {
    let (w, h) = (48usize, 32usize);
    let mark = format!("MARK-V02-{name}");
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0);
        let mut row: Vec<u8> = (0..w * 3).map(|x| ((x * 7 + y * 13) % 251) as u8).collect();
        if y == 0 {
            row[..mark.len()].copy_from_slice(mark.as_bytes());
        }
        raw.extend_from_slice(&row);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + u32::from(*v)) % 65_521;
        b = (b + a) % 65_521;
    }
    let len = u16::try_from(raw.len()).unwrap();
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&len.to_le_bytes());
    z.extend_from_slice(&(!len).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Adresse eines Bildes der Site im HTML (mit `MOCK-ID`).
pub fn src(name: &str) -> String {
    format!("/images/{name}.png?m=MOCK-ID:v02t-{name}")
}

/// `<img>`; `alt` `None` = kein Attribut.
pub fn img(src: &str, alt: Option<&str>) -> String {
    match alt {
        Some(a) => format!("<img src=\"{src}\" alt=\"{a}\">"),
        None => format!("<img src=\"{src}\">"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Site

pub struct Site {
    root: tempfile::TempDir,
    pub site: TestSite,
}

/// Seiten als (Pfad, HTML).
pub type Pages = Vec<(String, String)>;

/// Seite mit Title, H1 und Inhalt. Vor dem Inhalt steht Text, der nur zur Seite gehört, nicht zu einem Bild.
pub fn page(title: &str, h1: &str, content: &str) -> String {
    let filler = "Dieser Absatz gehört nur zur Seite und nicht zu einem ihrer Bilder. ".repeat(12);
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{title}</title>\
         <meta name=\"description\" content=\"BESCHREIBUNG-NUR-SEITE\"></head><body><main>{h1}\
         <p>SEITENTEXT-GEHEIM MOCK-ID:v02t-seite {filler}</p>{content}</main></body></html>"
    )
}

fn write_site(root: &Path, pages: &[(String, String)], images: &[&str], external: &[&str]) {
    let host = root.join("hosts").join("ai.test");
    let _ = std::fs::remove_dir_all(&host);
    let links: String = pages
        .iter()
        .map(|(p, _)| format!("<a href=\"{p}\">{p}</a> "))
        .collect();
    let index = format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Startseite der Abnahme</title></head>\
         <body><main><h1>Abnahme der Vorschläge</h1><p>{links}</p></main></body></html>"
    );
    let mut files = vec![("/".to_string(), index)];
    files.extend(pages.iter().cloned());
    for (path, html) in files {
        let mut dir = host.clone();
        path.split('/')
            .filter(|s| !s.is_empty())
            .for_each(|s| dir.push(s));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), html).unwrap();
    }
    let put = |dir: PathBuf, names: &[&str]| {
        std::fs::create_dir_all(&dir).unwrap();
        for n in names {
            std::fs::write(dir.join(format!("{n}.png")), png(n)).unwrap();
        }
    };
    put(host.join("images"), images);
    std::fs::write(
        host.join("images").join("logo.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"><rect width=\"40\" height=\"40\"/></svg>",
    )
    .unwrap();
    put(
        root.join("hosts").join("cdn-extern.test").join("images"),
        external,
    );
}

impl Site {
    pub async fn start(pages: &[(String, String)], images: &[&str], external: &[&str]) -> Self {
        let root = tempfile::tempdir().unwrap();
        write_site(root.path(), pages, images, external);
        let options = SiteOptions {
            port: 0,
            log_requests: true,
        };
        let site = TestSite::start_dir_with(root.path(), options)
            .await
            .expect("Abnahme-Site startet");
        Self { root, site }
    }
    /// Ersetzt die Seiten (Stand vor dem zweiten Crawl).
    pub fn replace(&self, pages: &[(String, String)], images: &[&str]) {
        write_site(self.root.path(), pages, images, &[]);
    }
    /// Abrufe außer robots.txt seit dem letzten Zurücksetzen, als `Host/Pfad`.
    pub fn fetched(&self) -> Vec<String> {
        self.site
            .requests()
            .into_iter()
            .filter(|r| r.path_and_query != "/robots.txt")
            .map(|r| {
                let path = r
                    .path_and_query
                    .split('?')
                    .next()
                    .unwrap_or_default()
                    .to_string();
                format!("{}{path}", r.host.split(':').next().unwrap_or_default())
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// ai-mock und App

pub struct Ai {
    pub mock: AiMock,
    pub server: MockServer,
}

impl Ai {
    /// `answers`: MOCK-ID (ohne Vorsatz `v02t-`) → Antwort.
    pub async fn start(answers: &[(&str, Value)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = serde_json::Map::new();
        for (id, answer) in answers {
            doc.insert(format!("v02t-{id}"), json!({ "default": answer }));
        }
        std::fs::write(dir.path().join("v02t.json"), Value::Object(doc).to_string()).unwrap();
        let mock = AiMock::from_fragments(dir.path()).unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        Self { mock, server }
    }
    /// Vorschlags-Requests an OpenAI Responses.
    pub fn requests(&self) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path.ends_with("/responses"))
            .collect()
    }
    pub fn bodies(&self) -> Vec<Value> {
        self.requests()
            .iter()
            .map(|r| serde_json::from_str(&r.body).unwrap())
            .collect()
    }
    /// Alle Requests an Anbieter.
    pub fn posts(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method == "POST")
            .count()
    }
}

/// Base64-Teil jedes Bildes im Request.
pub fn images_of(body: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if s.starts_with("data:image/") => {
                out.push(s.split_once(',').unwrap().1.to_string());
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            Value::Object(o) => o.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out);
    out
}

/// Der eine Request, dessen Eingabe `needle` enthält.
pub fn request_with(ai: &Ai, needle: &str) -> Value {
    let hits: Vec<Value> = ai
        .bodies()
        .into_iter()
        .filter(|b| input_text(b).contains(needle))
        .collect();
    assert_eq!(hits.len(), 1, "genau ein Request mit {needle}");
    hits.into_iter().next().unwrap()
}

pub struct Home {
    pub dir: tempfile::TempDir,
    pub app: App,
}

/// App mit Testschlüssel und dem ai-mock als OpenAI, ohne Einwilligung.
pub fn home(ai: &Ai, change: impl FnOnce(&mut AppSettings)) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let mut s = AppSettings::default();
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(1_000_000);
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            base_url: Some(format!("{}/v1", ai.server.base_url("openai"))),
            concurrent_requests: 2,
            ..ProviderEndpoint::default()
        },
    );
    change(&mut s);
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", KEY);
    let config = AppConfig::new(dir.path());
    s.save(&config.paths.settings).unwrap();
    let app = App::new(AppConfig::new(dir.path()).with_secrets(secrets)).expect("App startet");
    Home { dir, app }
}

/// Crawlt die Site und leert danach ihr Request-Log.
pub async fn crawl(h: &Home, site: &Site) -> PathBuf {
    let cfg = {
        let mut c = profile(&site.site, &[]);
        c.ai.enabled = true;
        c
    };
    cfg.save_default(&h.app.config().paths.settings).unwrap();
    crawl_to_end(&h.app, START).await;
    site.site.reset_request_log();
    crate::acceptance_d05_support::crawl_path(&h.app)
}

pub async fn patch(app: &App, f: impl FnOnce(&mut Value)) {
    let mut dto = call(app, "config.get", Value::Null).await;
    f(&mut dto["config"]);
    call(app, "config.set", dto).await;
}

pub fn args(elements: &[&str], scope: &Value) -> Value {
    json!({ "elements": elements, "scope": scope })
}

pub async fn plan(app: &App, elements: &[&str], scope: &Value) -> Value {
    call(app, "ai.suggestPlan", args(elements, scope)).await
}

/// Einträge eines Elements der Planung.
pub fn planned<'a>(plan: &'a Value, element: &str) -> &'a Value {
    plan["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["element"] == json!(element))
        .unwrap_or_else(|| panic!("{element} fehlt: {plan}"))
}

pub async fn start(app: &App, elements: &[&str], scope: &Value) -> Value {
    let mut a = args(elements, scope);
    a["confirmed"] = json!(true);
    outcome(app, "ai.suggestRun", a)
        .await
        .expect("Vorschlagslauf")
}

/// Bestätigt jede offene Anfrage des Dialogs „Datenfluss bestätigen“; liefert die Sicht davor.
pub async fn consent(app: &App) -> Value {
    let view = call(app, "ai.consentStatus", Value::Null).await;
    let keys: Vec<Value> = view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["row"]["key"].clone())
        .collect();
    call(app, "ai.consentGrant", json!({ "grant": keys })).await;
    view
}

/// Planung → Einwilligung → Lauf, wie im Dialog.
pub async fn suggest(app: &App, elements: &[&str], scope: &Value) -> Value {
    plan(app, elements, scope).await;
    consent(app).await;
    start(app, elements, scope).await
}

pub fn default_scope() -> Value {
    json!({ "kind": "default" })
}

/// URL-ID, deren Adresse `needle` enthält (genau eine).
pub fn id_of(path: &Path, needle: &str) -> i64 {
    let f = ro(path);
    let ids: Vec<i64> = f
        .conn()
        .prepare("SELECT id FROM urls WHERE instr(address, ?1) > 0")
        .unwrap()
        .query_map([needle], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(ids.len(), 1, "{needle}: {ids:?}");
    ids[0]
}

pub fn record(path: &Path, needle: &str, element: &str) -> Option<ElementRecord> {
    store::load(ro(path).conn(), id_of(path, needle), element).unwrap()
}

pub fn values(r: &ElementRecord) -> Vec<String> {
    r.displayed().iter().map(|c| c.value.clone()).collect()
}

pub async fn review(app: &App, ids: &[i64], element: &str, action: &str, extra: Value) -> Value {
    let mut a = json!({ "urlIds": ids, "element": element, "action": action });
    for (k, v) in extra.as_object().into_iter().flatten() {
        a[k] = v.clone();
    }
    call(app, "ai.suggestReview", a).await
}

/// Zeilen eines Bulk-Exports als CSV-Text.
pub async fn bulk_csv(app: &App, name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    outcome(
        app,
        "export.bulk",
        json!({ "name": name, "dir": dir.path(), "format": "csv", "singleWorkbook": false }),
    )
    .await
    .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let file = std::fs::read_dir(dir.path())
        .unwrap()
        .next()
        .expect("Datei")
        .unwrap();
    std::fs::read_to_string(file.path())
        .unwrap()
        .trim_start_matches('\u{feff}')
        .to_string()
}

/// Zeilen eines Tabs mit den Spalten `columns`.
pub async fn table(app: &App, tab: &str, filter: &str, columns: &[&str]) -> Vec<Vec<Value>> {
    let spec = json!({"kind": "tab", "tab": tab, "filter": filter, "search": null, "sort": [], "segment": null, "compare": null});
    let open = json!({ "spec": spec, "columns": columns });
    let mut h = call(app, "view.open", open.clone()).await;
    for _ in 0..5 {
        if h["state"] != "building" {
            break;
        }
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = crate::acceptance_d05_support::wait_op(app, op).await;
        }
        h = call(app, "view.open", open.clone()).await;
    }
    let rows = call(
        app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 500, "columns": columns}),
    )
    .await;
    rows["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_array().unwrap().clone())
        .collect()
}

/// Dateien unter `dir`, die eine der Bytefolgen enthalten.
pub fn files_with(dir: &Path, needles: &[Vec<u8>]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_with(&path, needles));
        } else if std::fs::read(&path).is_ok_and(|b| {
            needles
                .iter()
                .any(|n| b.windows(n.len()).any(|w| w == n.as_slice()))
        }) {
            out.push(path);
        }
    }
    out
}
