//! Unabhängige Abnahme fix/ai037-zeitbudget (08 AI-037 mit den Nachträgen vom 01.12. und 02.12.2026, K4-103; 05 UI-018;
//! 07 PERF-004): **Korrektheit** nach einer Schwellwertänderung. Kein Zähler, keine Spalte und kein Filter der App darf
//! danach einen veralteten Wert zeigen.
//!
//! Prüfweg: Die laufende Sitzung wird geändert (Schwellwerte über `config.set`, Profil `ai.thresholds.<id>`, K4-72) und
//! danach vollständig beobachtet – alle Filterzähler aller Tabs (`catalog.filterCounts`), rechte Übersicht
//! (`sidebar.overview`), Issues (`sidebar.issues`), Segmente (`sidebar.segments`), Tab-Leiste und Spaltenkatalog, alle Zeilen
//! und Spalten des Tabs „AI Decisions“ (auch je Filter und sortiert nach einer `<Q>`-Spalte), die KI-Spalten im Tab
//! „Internal“, der Tab-Export „AI Decisions“ und der Bulk-Export „AI Decisions: All Answers“. Dieselbe Beobachtung an einer
//! **kalten** App (neuer Einstellungsordner, Kopie der Crawl-Datei per `VACUUM INTO` an einem neuen Pfad, ohne `view_cache`,
//! dasselbe Profil) ist die Referenz; beide müssen gleich sein. Zusätzlich stehen an den Grenzwerten der Fixture
//! (0,35 / 0,4999 / 0,5 / 0,6499 / 0,65; Score 1,49 / 1,5) die Zähler, die sich aus AI-037 selbst ergeben, damit die
//! Gleichheit nicht leer ist. „Ohne Request“: der ai-mock zählt bei Schwellwertänderungen keinen Request.
//!
//! Erwartungen ausschließlich aus der Spec; Produktcode nur gelesen, um Commands und DTOs zu finden. Fixture der Crawl-Datei:
//! `tests/fixtures/ai/d02a-acceptance/states.rs` (unverändert benutzt), Lauf-Varianten gegen den ai-mock mit eigenem
//! Antwortfragment (zur Laufzeit in ein temporäres Verzeichnis geschrieben, neben den Fixture-Fragmenten).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
#[path = "../../../tests/fixtures/ai/d02a-acceptance/states.rs"]
mod states;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_d05_support::{
    ai_site, crawl_path, crawl_to_end, grant_consent, profile, repo_file, ro, serial, wait_op,
    Home, START, TEST_KEY,
};
use os_app::dto::CmdError;
use os_app::{App, AppConfig, CallCtx};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

const MAIN: &str = "main";
const TAB: &str = "AI Decisions";
/// Präfixe der KI-Spalten der in diesen Tests aktiven Fragen.
const AI_PREFIXES: [&str; 3] = ["D2A ", "AI Soft 404", "Acc "];

// ---------------------------------------------------------------------------------------------------------------
// ai-mock mit eigenem Antwortfragment

struct MyMock {
    mock: AiMock,
    server: MockServer,
    _fragments: tempfile::TempDir,
    client: reqwest::Client,
}

impl MyMock {
    /// ai-mock mit allen Fixture-Fragmenten und zusätzlich `extra` (Fragmentformat aus `tests/fixtures/ai/README.md`).
    async fn start(extra: Option<Value>) -> MyMock {
        let dir = tempfile::tempdir().unwrap();
        let source = repo_file("tests/fixtures/ai/mock-answers.d");
        for e in std::fs::read_dir(&source).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "json") {
                std::fs::copy(&p, dir.path().join(p.file_name().unwrap())).unwrap();
            }
        }
        if let Some(extra) = extra {
            std::fs::write(dir.path().join("zz-acc-ai037.json"), extra.to_string()).unwrap();
        }
        let mock = AiMock::from_fragments(dir.path()).expect("Fragmente laden");
        let server = MockServer::start(mock.registrations())
            .await
            .expect("ai-mock startet");
        MyMock {
            mock,
            server,
            _fragments: dir,
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
        }
    }

    fn openai_base(&self) -> String {
        format!("{}/v1", self.server.base_url("openai"))
    }

    /// Requests an Anbieter-Routen (ohne Steueraufrufe).
    fn provider_requests(&self) -> usize {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| {
                r.method == "POST"
                    && !r.path.contains("__mock")
                    && !r.path.ends_with("/scenario")
                    && !r.path.ends_with("/release")
            })
            .count()
    }

    fn held(&self) -> usize {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path.ends_with("/v1/decisions") && r.held)
            .count()
    }

    async fn control(&self, path: &str, body: Value) {
        let url = format!("{}{path}", self.server.base_url("__mock"));
        let resp = self.client.post(&url).json(&body).send().await.unwrap();
        assert!(resp.status().is_success(), "{url}: {}", resp.status());
    }

    async fn hold(&self, count: usize) {
        self.control(
            "/scenario",
            json!({"provider": "openai", "scenario": "hold", "count": count}),
        )
        .await;
    }

    async fn release_all(&self) {
        self.control("/release", json!({"provider": "openai"}))
            .await;
    }
}

impl Drop for MyMock {
    fn drop(&mut self) {
        use std::io::{Read, Write};
        let body = r#"{"provider":"openai"}"#;
        let Ok(mut s) =
            std::net::TcpStream::connect_timeout(&self.server.addr(), Duration::from_secs(2))
        else {
            return;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let req = format!(
            "POST /__mock/release HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.server.addr(),
            body.len()
        );
        if s.write_all(req.as_bytes()).is_ok() {
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf);
        }
    }
}

/// App mit eigenem Ordner: Schalter „KI“ nach `preview`, Testschlüssel nur im Arbeitsspeicher, Einwilligung als
/// Vorbedingung, OpenAI-Endpunkt auf dem ai-mock (wie `acceptance_d05_support::home`).
fn my_home(mock: &MyMock, preview: bool) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", TEST_KEY);
    let config = AppConfig::new(dir.path());
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = preview;
    s.ai_app.confirmation_threshold = MicroUsd(1_000_000);
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            base_url: Some(mock.openai_base()),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    s.save(&config.paths.settings).unwrap();
    grant_consent(&config.paths.settings);
    let app =
        App::new(AppConfig::new(dir.path()).with_secrets(secrets.clone())).expect("App startet");
    Home { dir, secrets, app }
}

// ---------------------------------------------------------------------------------------------------------------
// Commands je Fenster

async fn cw(app: &App, w: &str, name: &str, args: Value) -> Value {
    app.dispatch(CallCtx::for_window(w), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name} ({w}): {e:?}"))
}

async fn tw(app: &App, w: &str, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(CallCtx::for_window(w), name, args).await
}

/// Ergebnis eines Commands; Operationen werden abgewartet.
async fn ow(app: &App, w: &str, name: &str, args: Value) -> Result<Value, CmdError> {
    let v = tw(app, w, name, args).await?;
    match v.get("opId").and_then(Value::as_str) {
        Some(op) => wait_op(app, op).await,
        None => Ok(v),
    }
}

async fn open_file(app: &App, w: &str, path: &Path) {
    cw(app, w, "crawl.open", json!({"kind": "path", "path": path})).await;
}

/// Ändert die Konfiguration der Crawl-Datei des Fensters (`config.get` → `f` → `config.set`).
async fn try_patch(app: &App, w: &str, f: impl FnOnce(&mut Value)) -> Result<Value, CmdError> {
    let mut dto = cw(app, w, "config.get", Value::Null).await;
    f(&mut dto["config"]);
    tw(app, w, "config.set", dto).await
}

async fn patch(app: &App, w: &str, f: impl FnOnce(&mut Value)) {
    try_patch(app, w, f)
        .await
        .unwrap_or_else(|e| panic!("config.set ({w}): {e:?}"));
}

/// Setzt ein Feld `field` des Profileintrags `ai.thresholds.<id>` (`Value::Null` entfernt es).
async fn set_threshold(app: &App, w: &str, id: &str, field: &str, value: Value) {
    patch(app, w, |c| threshold_into(c, id, field, value)).await;
}

fn threshold_into(c: &mut Value, id: &str, field: &str, value: Value) {
    if !c["ai"]["thresholds"].is_object() {
        c["ai"]["thresholds"] = json!({});
    }
    if !c["ai"]["thresholds"][id].is_object() {
        c["ai"]["thresholds"][id] = json!({});
    }
    let entry = c["ai"]["thresholds"][id].as_object_mut().unwrap();
    if value.is_null() {
        entry.remove(field);
    } else {
        entry.insert(field.to_string(), value);
    }
}

async fn set_switch(app: &App, on: bool) {
    cw(
        app,
        MAIN,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": on}}}),
    )
    .await;
}

// ---------------------------------------------------------------------------------------------------------------
// Beobachtung einer Sitzung

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn strip(v: &mut Value, keys: &[&str]) {
    match v {
        Value::Object(m) => {
            for k in keys {
                m.remove(*k);
            }
            for (_, x) in m.iter_mut() {
                strip(x, keys);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| strip(x, keys)),
        _ => {}
    }
}

fn keys_of(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap_or_else(|| panic!("Liste erwartet: {v}"))
        .iter()
        .filter_map(|e| e["key"].as_str().map(str::to_string))
        .collect()
}

/// Öffnet eine Ansicht und liefert den fertigen Griff (ein Aufbau als Operation wird abgewartet).
async fn open_view(app: &App, w: &str, spec: Value, cols: &[String]) -> Value {
    let args = json!({"spec": spec, "columns": cols});
    let mut h = cw(app, w, "view.open", args.clone()).await;
    for _ in 0..5 {
        if h["state"] != "building" {
            return h;
        }
        if let Some(op) = h["op"]["opId"].as_str() {
            if let Ok(v) = wait_op(app, op).await {
                if v.get("viewId").is_some() && v["state"] != "building" {
                    return v;
                }
            }
        }
        h = cw(app, w, "view.open", args.clone()).await;
    }
    panic!("view.open bleibt im Aufbau: {h}");
}

fn tab_spec(tab: &str, filter: &str, sort: Value) -> Value {
    json!({"kind": "tab", "tab": tab, "filter": filter, "search": null, "sort": sort, "segment": null, "compare": null})
}

/// Alle Zeilen einer Ansicht (Seiten zu 500).
async fn all_rows(app: &App, w: &str, h: &Value, cols: &[String]) -> Value {
    let total = h["total"].as_u64().unwrap_or(0);
    let (mut keys, mut cells, mut columns) = (Vec::new(), Vec::new(), Value::Null);
    let mut offset = 0;
    while offset < total {
        let r = cw(
            app,
            w,
            "view.rows",
            json!({"viewId": h["viewId"], "version": h["version"], "offset": offset, "limit": 500, "columns": cols}),
        )
        .await;
        columns = r["columns"].clone();
        keys.extend(r["rowKeys"].as_array().cloned().unwrap_or_default());
        cells.extend(r["cells"].as_array().cloned().unwrap_or_default());
        offset += 500;
    }
    json!({"total": total, "columns": columns, "rowKeys": keys, "cells": cells})
}

fn csv_text(p: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(p).unwrap())
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
}

fn find_csv(dir: &Path) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()? {
        let p = e.ok()?.path();
        if p.is_dir() {
            if let Some(f) = find_csv(&p) {
                return Some(f);
            }
        } else if p.extension().is_some_and(|x| x == "csv") {
            return Some(p);
        }
    }
    None
}

type Observation = BTreeMap<String, Value>;

/// Alles, was die App nach einer Änderung zeigen kann (siehe Moduldokumentation). `sort_by`: `<Q>`-Spalten, nach denen
/// zusätzlich sortiert wird.
async fn observe(app: &App, w: &str, work: &Path, sort_by: &[&str]) -> Observation {
    let mut o = Observation::new();
    let mut counts = cw(app, w, "catalog.filterCounts", json!({})).await;
    strip(&mut counts, &["version"]);
    let filters = counts["filters"].as_array().cloned().unwrap_or_default();
    o.insert("filterCounts".into(), counts);
    let mut overview = cw(
        app,
        w,
        "sidebar.overview",
        json!({"segment": null, "compare": null}),
    )
    .await;
    strip(&mut overview, &["ageMs"]);
    o.insert("overview".into(), overview);
    o.insert(
        "issues".into(),
        cw(app, w, "sidebar.issues", json!({})).await,
    );
    o.insert(
        "segments".into(),
        cw(app, w, "sidebar.segments", json!({"view": "indexability"})).await,
    );
    let tabs = cw(app, w, "catalog.tabs", Value::Null).await;
    let tab_ids: Vec<String> = tabs
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["id"].as_str().map(str::to_string))
        .collect();
    o.insert("tabs".into(), json!(tab_ids));
    let internal_cols = keys_of(&cw(app, w, "catalog.columns", json!({"tab": "Internal"})).await);
    let mut internal: Vec<String> = vec!["Address".into()];
    internal.extend(
        internal_cols
            .iter()
            .filter(|k| AI_PREFIXES.iter().any(|p| k.starts_with(p)))
            .cloned(),
    );
    o.insert("columns:Internal(KI)".into(), json!(internal));
    let h = open_view(app, w, tab_spec("Internal", "All", json!([])), &internal).await;
    o.insert(
        "rows:Internal:All".into(),
        all_rows(app, w, &h, &internal).await,
    );
    cw(app, w, "view.close", json!({"viewId": h["viewId"]})).await;

    if !tab_ids.iter().any(|t| t == TAB) {
        return o;
    }
    let cols = keys_of(&cw(app, w, "catalog.columns", json!({"tab": TAB})).await);
    o.insert(format!("columns:{TAB}"), json!(cols));
    let h = open_view(app, w, tab_spec(TAB, "All", json!([])), &cols).await;
    o.insert(format!("rows:{TAB}:All"), all_rows(app, w, &h, &cols).await);
    // Tab-Export „AI Decisions“ (alle Spalten).
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let view_csv = work.join(format!("view-{n}.csv"));
    ow(
        app,
        w,
        "export.view",
        json!({"viewId": h["viewId"], "version": h["version"], "path": view_csv, "format": "csv", "allColumns": true}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.view: {e:?}"));
    o.insert("export:view".into(), json!(csv_text(&view_csv)));
    cw(app, w, "view.close", json!({"viewId": h["viewId"]})).await;
    // Zeilen je Filter des Tabs.
    for f in filters.iter().filter(|f| f["tab"] == TAB) {
        let id = f["filter"]["id"].as_str().unwrap().to_string();
        let address = vec!["Address".to_string()];
        let h = open_view(app, w, tab_spec(TAB, &id, json!([])), &address).await;
        let rows = all_rows(app, w, &h, &address).await;
        cw(app, w, "view.close", json!({"viewId": h["viewId"]})).await;
        o.insert(
            format!("rows:{TAB}:{id}"),
            json!({"total": rows["total"], "rowKeys": rows["rowKeys"]}),
        );
    }
    // Sortiert nach `<Q>` (AI-036: `false` < `true` < leer).
    for q in sort_by.iter().filter(|q| cols.iter().any(|c| c == *q)) {
        let c = vec!["Address".to_string(), q.to_string()];
        let h = open_view(
            app,
            w,
            tab_spec(TAB, "All", json!([{"column": q, "dir": "asc"}])),
            &c,
        )
        .await;
        o.insert(format!("sorted:{q}"), all_rows(app, w, &h, &c).await);
        cw(app, w, "view.close", json!({"viewId": h["viewId"]})).await;
    }
    // Bulk-Export „AI Decisions: All Answers“.
    let dir = work.join(format!("bulk-{n}"));
    std::fs::create_dir_all(&dir).unwrap();
    ow(
        app,
        w,
        "export.bulk",
        json!({"name": "AI Decisions:All Answers", "dir": dir, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.bulk: {e:?}"));
    let csv = find_csv(&dir).expect("CSV des Bulk-Exports");
    o.insert("export:bulk".into(), json!(csv_text(&csv)));
    o
}

/// Zähler eines Filters aus einer Beobachtung.
fn count(o: &Observation, tab: &str, filter: &str) -> Option<u64> {
    o["filterCounts"]["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["tab"] == tab && f["filter"]["id"] == filter)
        .and_then(|f| f["filter"]["count"].as_u64())
}

fn has_filter(o: &Observation, tab: &str, filter: &str) -> bool {
    o["filterCounts"]["filters"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|f| f["tab"] == tab && f["filter"]["id"] == filter)
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 900 {
        format!("{}…", &s[..900])
    } else {
        s
    }
}

/// Unterschiede zweier Beobachtungen (Schlüssel und gekürzte Werte).
fn diff(running: &Observation, cold: &Observation) -> Vec<String> {
    let mut out = Vec::new();
    let keys: std::collections::BTreeSet<&String> = running.keys().chain(cold.keys()).collect();
    for k in keys {
        match (running.get(k), cold.get(k)) {
            (Some(a), Some(b)) if a == b => {}
            (a, b) => {
                let detail = match (a, b) {
                    (Some(x), Some(y)) if k == "filterCounts" => filter_count_diff(x, y),
                    _ => format!(
                        "laufend: {}\n    kalt:    {}",
                        a.map(short).unwrap_or_else(|| "–".into()),
                        b.map(short).unwrap_or_else(|| "–".into())
                    ),
                };
                out.push(format!("  [{k}]\n    {detail}"));
            }
        }
    }
    out
}

fn filter_count_diff(a: &Value, b: &Value) -> String {
    let rows = |v: &Value| -> BTreeMap<String, Value> {
        v["filters"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| {
                (
                    format!(
                        "{} / {}",
                        f["tab"].as_str().unwrap_or(""),
                        f["filter"]["id"].as_str().unwrap_or("")
                    ),
                    f.clone(),
                )
            })
            .collect()
    };
    let (ra, rb) = (rows(a), rows(b));
    let mut out = Vec::new();
    let keys: std::collections::BTreeSet<&String> = ra.keys().chain(rb.keys()).collect();
    for k in keys {
        if ra.get(k) != rb.get(k) {
            out.push(format!(
                "{k}: laufend {} | kalt {}",
                ra.get(k)
                    .map(|f| short(&f["filter"]))
                    .unwrap_or_else(|| "–".into()),
                rb.get(k)
                    .map(|f| short(&f["filter"]))
                    .unwrap_or_else(|| "–".into())
            ));
        }
    }
    out.join("\n    ")
}

/// Konsistente Kopie der Crawl-Datei (`VACUUM INTO`) an einem neuen Pfad, ohne abgeleitete Ansichtsdaten (`view_cache`).
fn cold_copy(path: &Path, work: &Path) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let dest = work.join(format!("kalt-{n}.ospider"));
    let src = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    src.conn()
        .execute("VACUUM INTO ?1", [dest.to_string_lossy().to_string()])
        .unwrap_or_else(|e| panic!("VACUUM INTO: {e}"));
    drop(src);
    let f = CrawlFile::open(&dest, OpenMode::ReadWrite).unwrap();
    os_store::view_cache::clear(&f).unwrap();
    // Ein laufender KI-Lauf dieser Sitzung ist Besitzer der Originaldatei; die Kopie hat keinen (die kalte App soll sie wie
    // eine gespeicherte Datei öffnen, nicht als fremd geführten Crawl).
    f.conn()
        .execute(
            "DELETE FROM crawl_meta WHERE key IN ('owner_pid', 'owner_kind', 'heartbeat_at')",
            [],
        )
        .unwrap();
    drop(f);
    dest
}

/// Beobachtung einer frisch geöffneten App (kalter Zustand) mit derselben Datei und demselben Profil.
async fn cold_observation(
    mock: &MyMock,
    running: &App,
    w: &str,
    work: &Path,
    preview: bool,
    sort_by: &[&str],
) -> Observation {
    let path = running
        .sessions()
        .current(&os_app::WindowId(w.into()))
        .expect("Crawl geöffnet")
        .path;
    let copy = cold_copy(&path, work);
    let cold = my_home(mock, preview);
    open_file(&cold.app, MAIN, &copy).await;
    let want = cw(running, w, "config.get", Value::Null).await;
    let have = cw(&cold.app, MAIN, "config.get", Value::Null).await;
    if want["config"] != have["config"] {
        let mut dto = have.clone();
        dto["config"] = want["config"].clone();
        cw(&cold.app, MAIN, "config.set", dto).await;
    }
    observe(&cold.app, MAIN, work, sort_by).await
}

/// Wie [`assert_like_cold`], aber die laufende Sitzung darf bis zu `limit` nachziehen (Wartepunkt; AI-039 verlangt
/// „live (≤ 1 s nach Eingang)“). Die kalte Referenz wird einmal genommen, die laufende Sitzung so lange erneut beobachtet.
#[allow(clippy::too_many_arguments)]
async fn assert_like_cold_within(
    what: &str,
    limit: Duration,
    mock: &MyMock,
    app: &App,
    w: &str,
    work: &Path,
    preview: bool,
    sort_by: &[&str],
) -> Observation {
    let cold = cold_observation(mock, app, w, work, preview, sort_by).await;
    let start = Instant::now();
    loop {
        let running = observe(app, w, work, sort_by).await;
        let d = diff(&running, &cold);
        if d.is_empty() {
            return running;
        }
        assert!(
            start.elapsed() < limit,
            "{what}: laufende Sitzung weicht auch nach {limit:?} vom kalten Neustart ab ({} Teile):\n{}",
            d.len(),
            d.join("\n")
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Laufende Sitzung gegen kalten Neustart; gibt die Beobachtung der laufenden Sitzung zurück.
async fn assert_like_cold(
    what: &str,
    mock: &MyMock,
    app: &App,
    w: &str,
    work: &Path,
    preview: bool,
    sort_by: &[&str],
) -> Observation {
    let running = observe(app, w, work, sort_by).await;
    let cold = cold_observation(mock, app, w, work, preview, sort_by).await;
    let d = diff(&running, &cold);
    assert!(
        d.is_empty(),
        "{what}: laufende Sitzung weicht vom kalten Neustart ab ({} Teile):\n{}",
        d.len(),
        d.join("\n")
    );
    running
}

// ---------------------------------------------------------------------------------------------------------------
// Fixture-Datei

const ALL_ACTIVE: [&str; 5] = [
    states::PRED,
    states::CHOICE,
    states::SCORE,
    states::VER,
    states::SOFT404,
];
const SORT: [&str; 3] = [states::PRED_NAME, states::VER_NAME, states::SOFT404_NAME];

fn pred(f: &str) -> String {
    format!("{}: {f}", states::PRED_NAME)
}

/// Fixture-Datei (Zustand „Completed“) mit allen fünf Fragen aktiv in `work`, geöffnet im Fenster `w`. Die Tests
/// beobachten sie zuerst einmal, damit alle Stücke der Zählung und die Ansichten mit den Ausgangswerten in den
/// Zwischenspeichern liegen, bevor sich ein Schwellwert ändert.
async fn opened_fixture(app: &App, w: &str, work: &Path, name: &str) -> PathBuf {
    let f = states::create(work, name, states::config_with(&ALL_ACTIVE));
    let path = f.path().to_path_buf();
    drop(f);
    open_file(app, w, &path).await;
    path
}

/// Prüfwerte der Fixture für `d2a-pred` aus AI-037 (Success und Success (cached): 0,9; 0,35; 0,4999; 0,5; 0,6499; 0,65;
/// 0,08; 0,7).
fn pred_expected(true_at: f64, band: [f64; 2]) -> (u64, u64, u64) {
    let ps = [0.9, 0.35, 0.4999, 0.5, 0.6499, 0.65, 0.08, 0.7];
    let t = ps.iter().filter(|p| **p >= true_at).count() as u64;
    let u = ps
        .iter()
        .filter(|p| **p >= band[0] && **p < band[1])
        .count() as u64;
    (t, ps.len() as u64 - t, u)
}

fn assert_pred(o: &Observation, true_at: f64, band: [f64; 2]) {
    let (t, f, u) = pred_expected(true_at, band);
    assert_eq!(
        (
            count(o, TAB, &pred("True")),
            count(o, TAB, &pred("False")),
            count(o, TAB, &pred("Uncertain"))
        ),
        (Some(t), Some(f), Some(u)),
        "AI-037 Prüfwerte D2A Pred bei true_at {true_at}, Band {band:?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Jedes Schwellwertfeld einzeln (`true_at`, Unsicherheitsband, `low_confidence_below`, `below`; auch für die Systemfrage
// `soft-404` und die Frage mit zwei gespeicherten Versionen): nach jeder Änderung zeigt die laufende Sitzung überall
// dasselbe wie ein kalter Neustart, die Grenzwerte ergeben die Zähler aus AI-037, und der ai-mock zählt keinen Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_threshold_field_matches_a_cold_start() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "felder.ospider").await;
    let o = assert_like_cold("Ausgangszustand", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.5, [0.35, 0.65]);
    let choice_lc = format!("{}: Low Confidence", states::CHOICE_NAME);
    let below = format!("{}: Below Threshold", states::SCORE_NAME);
    let ver_true = format!("{}: True", states::VER_NAME);
    let soft_true = format!("{}: True", states::SOFT404_NAME);
    assert_eq!(
        count(&o, TAB, &choice_lc),
        Some(1),
        "Konfidenz 0,5999 < 0,6"
    );
    assert_eq!(
        count(&o, TAB, &below),
        Some(1),
        "Score 1,49 < 1,5, nicht 1,5"
    );
    assert_eq!(count(&o, TAB, &ver_true), Some(1));
    assert_eq!(count(&o, TAB, &soft_true), Some(0));

    // true_at
    for t in [0.6499, 0.35, 0.65] {
        set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(t)).await;
        let o = assert_like_cold(
            &format!("D2A Pred true_at {t}"),
            &mock,
            &h.app,
            MAIN,
            w,
            true,
            &SORT,
        )
        .await;
        assert_pred(&o, t, [0.35, 0.65]);
    }
    // Unsicherheitsband
    for band in [[0.4999, 0.6499], [0.0, 1.0]] {
        set_threshold(&h.app, MAIN, states::PRED, "uncertain", json!(band)).await;
        let o = assert_like_cold(
            &format!("D2A Pred Band {band:?}"),
            &mock,
            &h.app,
            MAIN,
            w,
            true,
            &SORT,
        )
        .await;
        assert_pred(&o, 0.65, band);
    }
    // low_confidence_below
    for (v, want) in [(0.5999, 0), (0.61, 2), (0.9001, 15)] {
        set_threshold(
            &h.app,
            MAIN,
            states::CHOICE,
            "low_confidence_below",
            json!(v),
        )
        .await;
        let o = assert_like_cold(
            &format!("D2A Choice low_confidence_below {v}"),
            &mock,
            &h.app,
            MAIN,
            w,
            true,
            &SORT,
        )
        .await;
        assert_eq!(
            count(&o, TAB, &choice_lc),
            Some(want),
            "Low Confidence bei {v}"
        );
    }
    // below (Profil vor Definition; ohne Profilwert gilt wieder die Definition 1,5)
    for (v, want) in [
        (json!(1.49), Some(0)),
        (json!(3.0), Some(2)),
        (json!(3.0001), Some(15)),
        (Value::Null, Some(1)),
    ] {
        set_threshold(&h.app, MAIN, states::SCORE, "below", v.clone()).await;
        let o = assert_like_cold(
            &format!("D2A Score below {v}"),
            &mock,
            &h.app,
            MAIN,
            w,
            true,
            &SORT,
        )
        .await;
        assert_eq!(count(&o, TAB, &below), want, "Below Threshold bei {v}");
    }
    // Frage mit zwei gespeicherten Versionen und Systemfrage soft-404 (Filter „Disagrees With Heuristic“).
    for (id, t, filter, want) in [
        (states::VER, 0.15, ver_true.clone(), 14),
        (states::VER, 0.1, ver_true.clone(), 15),
        (states::SOFT404, 0.05, soft_true.clone(), 1),
    ] {
        set_threshold(&h.app, MAIN, id, "true_at", json!(t)).await;
        let o = assert_like_cold(
            &format!("{id} true_at {t}"),
            &mock,
            &h.app,
            MAIN,
            w,
            true,
            &SORT,
        )
        .await;
        assert_eq!(count(&o, TAB, &filter), Some(want), "{filter} bei {t}");
    }
    assert_eq!(
        mock.provider_requests(),
        0,
        "Schwellwertänderung ohne Request"
    );
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Mehrere Änderungen hintereinander ohne Beobachtung dazwischen, danach zurück auf schon einmal gezählte Werte (A → B →
// C → A → B'): jeder Zwischenstand und der Endstand gleichen dem kalten Neustart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_changes_in_a_row_and_back_match_a_cold_start() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "folge.ospider").await;
    assert_like_cold("Ausgangszustand", &mock, &h.app, MAIN, w, true, &SORT).await;
    // Schnell hintereinander, nur der Zähler wird jeweils abgefragt (wie die Oberfläche nach jedem Übernehmen).
    for t in [0.6, 0.4, 0.6499, 0.5] {
        set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(t)).await;
        cw(&h.app, MAIN, "catalog.filterCounts", json!({})).await;
    }
    set_threshold(
        &h.app,
        MAIN,
        states::CHOICE,
        "low_confidence_below",
        json!(0.61),
    )
    .await;
    set_threshold(&h.app, MAIN, states::SCORE, "below", json!(3.0)).await;
    let o = assert_like_cold("nach fünf Änderungen", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.5, [0.35, 0.65]);
    // Zurück auf die Ausgangswerte (dort liegen schon gezählte Stücke) und weiter auf einen neuen Wert.
    patch(&h.app, MAIN, |c| c["ai"]["thresholds"] = json!({})).await;
    let o = assert_like_cold("zurück auf Standard", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.5, [0.35, 0.65]);
    assert_eq!(
        count(&o, TAB, &format!("{}: Below Threshold", states::SCORE_NAME)),
        Some(1)
    );
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.6)).await;
    set_threshold(&h.app, MAIN, states::PRED, "uncertain", json!([0.5, 0.65])).await;
    let o = assert_like_cold("danach neuer Wert", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.6, [0.5, 0.65]);
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Schwellwert und eine andere Profileinstellung im selben Schritt (`url.max_chars`, Filter „Over X Characters“ im Tab
// „URL“): beides wirkt; alle Tabs gleichen dem kalten Neustart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threshold_and_other_setting_in_one_step() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "beides.ospider").await;
    let before = assert_like_cold("Ausgangszustand", &mock, &h.app, MAIN, w, true, &SORT).await;
    patch(&h.app, MAIN, |c| {
        threshold_into(c, states::PRED, "true_at", json!(0.6499));
        c["url"]["max_chars"] = json!(20);
    })
    .await;
    let o = assert_like_cold(
        "true_at + url.max_chars",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &SORT,
    )
    .await;
    assert_pred(&o, 0.6499, [0.35, 0.65]);
    let longer = states::PAGES
        .iter()
        .filter(|p| states::address(p.0).chars().count() > 20)
        .count() as u64;
    assert_eq!(
        count(&o, "URL", "Over 20 Characters"),
        Some(longer),
        "andere Einstellung wirkt im selben Schritt"
    );
    assert_ne!(
        before["filterCounts"], o["filterCounts"],
        "Vorbedingung: die Zähler ändern sich"
    );
    // Und umgekehrt: nur die andere Einstellung zurück, Schwellwert bleibt.
    patch(&h.app, MAIN, |c| c["url"]["max_chars"] = json!(115)).await;
    let o = assert_like_cold(
        "nur url.max_chars zurück",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &SORT,
    )
    .await;
    assert_pred(&o, 0.6499, [0.35, 0.65]);
    assert!(!has_filter(&o, "URL", "Over 20 Characters"));
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Frage aktivieren/deaktivieren zwischen zwei Schwellwertänderungen: Spalten, Filter und Zähler folgen; der Schwellwert
// der wieder aktivierten Frage gilt weiter.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn activate_and_deactivate_between_changes() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "aktiv.ospider").await;
    assert_like_cold("Ausgangszustand", &mock, &h.app, MAIN, w, true, &SORT).await;
    let below = format!("{}: Below Threshold", states::SCORE_NAME);
    set_threshold(&h.app, MAIN, states::SCORE, "below", json!(3.0)).await;
    assert_like_cold("below 3,0", &mock, &h.app, MAIN, w, true, &SORT).await;
    patch(&h.app, MAIN, |c| {
        c["ai"]["active_questions"] =
            json!([states::PRED, states::CHOICE, states::VER, states::SOFT404]);
    })
    .await;
    let o = assert_like_cold("D2A Score deaktiviert", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert!(
        !has_filter(&o, TAB, &below),
        "deaktivierte Frage ohne Filter"
    );
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.35)).await;
    let o = assert_like_cold("true_at 0,35", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.35, [0.35, 0.65]);
    patch(&h.app, MAIN, |c| {
        c["ai"]["active_questions"] = json!(ALL_ACTIVE)
    })
    .await;
    let o = assert_like_cold(
        "D2A Score wieder aktiv",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &SORT,
    )
    .await;
    assert_eq!(
        count(&o, TAB, &below),
        Some(2),
        "Profilwert below 3,0 gilt weiter"
    );
    set_threshold(&h.app, MAIN, states::SCORE, "below", json!(1.49)).await;
    let o = assert_like_cold("below 1,49", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_eq!(count(&o, TAB, &below), Some(0));
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// K4-103: ungültige Werte (`true_at = 1.5`, Band 0,7 … 0,3, `below = -1`) → Feldfehler an `ai.thresholds.<id>.<feld>`,
// nichts gespeichert, nichts ändert sich; `below = 1.5` ist gültig. Danach wirkt ein gültiger Wert normal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_threshold_changes_nothing() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "ungueltig.ospider").await;
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.6499)).await;
    let before = assert_like_cold("gültiger Ausgang", &mock, &h.app, MAIN, w, true, &SORT).await;
    let config_before = cw(&h.app, MAIN, "config.get", Value::Null).await;
    for (id, field, value) in [
        (states::PRED, "true_at", json!(1.5)),
        (states::PRED, "uncertain", json!([0.7, 0.3])),
        (states::SCORE, "below", json!(-1.0)),
        (states::CHOICE, "low_confidence_below", json!(-0.1)),
    ] {
        let e = try_patch(&h.app, MAIN, |c| {
            threshold_into(c, id, field, value.clone())
        })
        .await
        .expect_err(&format!("{id}.{field} = {value} muss abgelehnt werden"));
        let text = format!("{e:?}");
        assert!(
            text.contains(&format!("ai.thresholds.{id}.{field}")),
            "Feldfehler am Feld: {text}"
        );
        assert_eq!(
            cw(&h.app, MAIN, "config.get", Value::Null).await,
            config_before,
            "nichts gespeichert ({id}.{field})"
        );
    }
    let after = observe(&h.app, MAIN, w, &SORT).await;
    let d = diff(&after, &before);
    assert!(
        d.is_empty(),
        "ungültiger Schwellwert hat etwas verändert:\n{}",
        d.join("\n")
    );
    try_patch(&h.app, MAIN, |c| {
        threshold_into(c, states::SCORE, "below", json!(1.5))
    })
    .await
    .expect("below = 1.5 ist gültig");
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.35)).await;
    let o = assert_like_cold("danach gültig", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.35, [0.35, 0.65]);
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// spec: UI-004 [M4]
// acceptance: independent
// Schalter „KI“ aus/an zwischen den Änderungen, auch eine Änderung bei ausgeschaltetem Schalter: im ausgeschalteten
// Zustand gleich einem kalten Neustart mit Schalter aus, nach dem Einschalten gleich einem kalten Neustart mit Schalter an
// (mit dem zuletzt gesetzten Schwellwert).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_switch_off_and_on_between_changes() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "schalter.ospider").await;
    assert_like_cold("Ausgangszustand", &mock, &h.app, MAIN, w, true, &SORT).await;
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.6499)).await;
    set_switch(&h.app, false).await;
    let off = assert_like_cold("Schalter aus", &mock, &h.app, MAIN, w, false, &SORT).await;
    assert!(
        !off["tabs"].as_array().unwrap().iter().any(|t| t == TAB),
        "Schalter aus: kein Tab „AI Decisions“"
    );
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.35)).await;
    assert_like_cold(
        "Änderung bei Schalter aus",
        &mock,
        &h.app,
        MAIN,
        w,
        false,
        &SORT,
    )
    .await;
    set_switch(&h.app, true).await;
    let o = assert_like_cold("Schalter wieder an", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert_pred(&o, 0.35, [0.35, 0.65]);
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.65)).await;
    let o = assert_like_cold(
        "Änderung nach dem Einschalten",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &SORT,
    )
    .await;
    assert_pred(&o, 0.65, [0.35, 0.65]);
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// spec: CRAWL-134
// acceptance: independent
// Schwellwertänderung nach einer Segment-Neuzuordnung: Segmente anlegen, neu zuordnen, beobachten, Schwellwert ändern →
// Segmentspalte, Segmentzähler und alle übrigen Werte gleich dem kalten Neustart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threshold_change_after_segment_reassignment() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "segmente.ospider").await;
    assert_like_cold("Ausgangszustand", &mock, &h.app, MAIN, w, true, &SORT).await;
    cw(
        &h.app,
        MAIN,
        "segment.save",
        json!({"segments": [
            {"id": "s-null", "name": "Null", "color": "#336699", "order": 0,
             "rules": {"kind": "cond", "column": "Address", "op": "endsWith", "value": "0"}},
            {"id": "s-neun", "name": "Neun", "color": "#993366", "order": 1,
             "rules": {"kind": "cond", "column": "Address", "op": "contains", "value": "9"}}
        ]}),
    )
    .await;
    ow(&h.app, MAIN, "segment.reassign", Value::Null)
        .await
        .unwrap_or_else(|e| panic!("segment.reassign: {e:?}"));
    let o = assert_like_cold("nach Neuzuordnung", &mock, &h.app, MAIN, w, true, &SORT).await;
    assert!(
        o["segments"].as_array().is_some_and(|a| !a.is_empty()),
        "Vorbedingung: Segmente vorhanden: {}",
        o["segments"]
    );
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.6499)).await;
    let o = assert_like_cold(
        "Schwellwert nach Neuzuordnung",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &SORT,
    )
    .await;
    assert_pred(&o, 0.6499, [0.35, 0.65]);
    // Noch eine Neuzuordnung (neuer Datenstand der Zuordnung), dann wieder ein Schwellwert.
    ow(&h.app, MAIN, "segment.reassign", Value::Null)
        .await
        .unwrap_or_else(|e| panic!("segment.reassign: {e:?}"));
    set_threshold(&h.app, MAIN, states::PRED, "uncertain", json!([0.5, 0.65])).await;
    let o = assert_like_cold(
        "Band nach zweiter Neuzuordnung",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &SORT,
    )
    .await;
    assert_pred(&o, 0.6499, [0.5, 0.65]);
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Zwei Fenster auf verschiedenen Crawl-Dateien (eigene Crawl-Kennung, abweichende Antworten): Änderungen in einem Fenster
// sprechen nicht ins andere über; jedes gleicht seinem eigenen kalten Neustart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_windows_on_different_files_do_not_cross_talk() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    const W2: &str = "zweites";
    opened_fixture(&h.app, MAIN, w, "fenster-a.ospider").await;
    // Datei B: andere Crawl-Kennung, /p0080 mit 0,55 statt 0,08 und /p0350 mit 0,55 statt 0,35.
    let f = states::create(w, "fenster-b.ospider", states::config_with(&ALL_ACTIVE));
    let created = os_model::Timestamp::from_db("2026-12-01T03:00:00.000Z").unwrap();
    let other = <os_model::SeededIds as os_model::IdSource>::new_crawl_id(
        &os_model::SeededIds::new(4711),
        created,
    );
    f.set_meta("crawl_id", &other.to_string()).unwrap();
    for (path, p) in [("/p0080", 0.55), ("/p0350", 0.55)] {
        f.conn()
            .execute(
                "UPDATE ai_answers SET answer_json = json_set(answer_json, '$.probability', ?1) \
                 WHERE question_id = 'd2a-pred' AND url_id = ?2",
                rusqlite::params![p, states::id(path)],
            )
            .unwrap();
    }
    let path_b = f.path().to_path_buf();
    drop(f);
    open_file(&h.app, W2, &path_b).await;
    let a0 = assert_like_cold("A Ausgang", &mock, &h.app, MAIN, w, true, &SORT).await;
    let b0 = assert_like_cold("B Ausgang", &mock, &h.app, W2, w, true, &SORT).await;
    assert_ne!(
        count(&a0, TAB, &pred("True")),
        count(&b0, TAB, &pred("True")),
        "Vorbedingung: die Dateien unterscheiden sich"
    );
    // Änderung in A; B unverändert.
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.5)).await;
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.6499)).await;
    let b1 = observe(&h.app, W2, w, &SORT).await;
    let d = diff(&b1, &b0);
    assert!(d.is_empty(), "Änderung in A ändert B:\n{}", d.join("\n"));
    assert_like_cold("A nach Änderung", &mock, &h.app, MAIN, w, true, &SORT).await;
    // Änderung in B mit einem anderen Wert; A bleibt.
    let a1 = observe(&h.app, MAIN, w, &SORT).await;
    set_threshold(&h.app, W2, states::PRED, "true_at", json!(0.45)).await;
    let b2 = assert_like_cold("B nach Änderung", &mock, &h.app, W2, w, true, &SORT).await;
    // Datei B: 0,9; 0,55; 0,4999; 0,5; 0,6499; 0,65; 0,55; 0,7 → ≥ 0,45: alle acht.
    let b_ps = [0.9, 0.55, 0.4999, 0.5, 0.6499, 0.65, 0.55, 0.7];
    assert_eq!(
        count(&b2, TAB, &pred("True")),
        Some(b_ps.iter().filter(|p| **p >= 0.45).count() as u64),
        "B: true_at 0,45"
    );
    let a2 = observe(&h.app, MAIN, w, &SORT).await;
    let d = diff(&a2, &a1);
    assert!(d.is_empty(), "Änderung in B ändert A:\n{}", d.join("\n"));
    assert_eq!(mock.provider_requests(), 0);
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Eine vor der Änderung geöffnete Ansicht liefert danach keine Zeilen mit dem alten Schwellwert: Entweder meldet sie sich
// als veraltet (`Stale`), oder ihre Zeilen haben schon die neuen Werte. Eine danach geöffnete Ansicht zeigt die neuen
// Werte (auch wenn die Sitzung derselben Ansicht wiederverwendet werden könnte).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn open_view_does_not_serve_old_threshold_values() {
    let _s = serial().await;
    let mock = MyMock::start(None).await;
    let h = my_home(&mock, true);
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    opened_fixture(&h.app, MAIN, w, "offen.ospider").await;
    let cols = vec!["Address".to_string(), states::PRED_NAME.to_string()];
    let spec = tab_spec(
        TAB,
        "All",
        json!([{"column": states::PRED_NAME, "dir": "asc"}]),
    );
    let h1 = open_view(&h.app, MAIN, spec.clone(), &cols).await;
    let before = all_rows(&h.app, MAIN, &h1, &cols).await;
    // Eine zweite, geschlossene Ansicht mit gleicher Beschreibung liegt zur Wiederverwendung bereit.
    let h2 = open_view(&h.app, MAIN, spec.clone(), &cols).await;
    cw(&h.app, MAIN, "view.close", json!({"viewId": h2["viewId"]})).await;
    set_threshold(&h.app, MAIN, states::PRED, "true_at", json!(0.6499)).await;
    let fresh = {
        let h3 = open_view(&h.app, MAIN, spec.clone(), &cols).await;
        let r = all_rows(&h.app, MAIN, &h3, &cols).await;
        cw(&h.app, MAIN, "view.close", json!({"viewId": h3["viewId"]})).await;
        r
    };
    assert_ne!(
        before["cells"], fresh["cells"],
        "Vorbedingung: Werte ändern sich"
    );
    let cold = cold_observation(&mock, &h.app, MAIN, w, true, &[states::PRED_NAME]).await;
    assert_eq!(
        fresh,
        cold[&format!("sorted:{}", states::PRED_NAME)],
        "neu geöffnete Ansicht gleich kaltem Neustart"
    );
    match tw(
        &h.app,
        MAIN,
        "view.rows",
        json!({"viewId": h1["viewId"], "version": h1["version"], "offset": 0, "limit": 500, "columns": cols}),
    )
    .await
    {
        Err(_) => {}
        Ok(r) => {
            let mut keys = Vec::new();
            keys.extend(r["rowKeys"].as_array().cloned().unwrap_or_default());
            assert_eq!(
                json!({"rowKeys": keys, "cells": r["cells"]}),
                json!({"rowKeys": fresh["rowKeys"], "cells": fresh["cells"]}),
                "offene Ansicht liefert ohne Fehler Zeilen mit dem alten Schwellwert"
            );
        }
    }
    assert_eq!(mock.provider_requests(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Lauf gegen den ai-mock

const RUN: &str = "acc-run";
const RUN_NAME: &str = "Acc Run";
const PICK: &str = "acc-pick";
const PICK_NAME: &str = "Acc Pick";

fn run_def() -> Value {
    json!({
        "id": RUN, "version": "1.0.0", "name": RUN_NAME, "type": "predicate",
        "instructions": "Abnahmefrage AI-037: trifft die Aussage auf die Seite zu?",
        "subject": "page", "inputs": ["url", "title"]
    })
}

fn pick_def() -> Value {
    json!({
        "id": PICK, "version": "1.0.0", "name": PICK_NAME, "type": "choice",
        "instructions": "Abnahmefrage AI-037: welcher Wert passt?",
        "subject": "page", "inputs": ["url", "title"],
        "choices": [
            {"value": "x", "description": "erster"},
            {"value": "y", "description": "zweiter"},
            {"value": "z", "description": "dritter"}
        ]
    })
}

/// Antworten des ai-mock je MOCK-ID der Fixture-Site: Grenzwerte für `acc-run` und Konfidenzen um 0,6 für `acc-pick`
/// (Fragenname im Request: `id` mit `_`).
fn fragment() -> Value {
    let p = |v: f64| json!({"type": "predicate", "probability": v});
    let c = |choice: &str, conf: f64| {
        let rest = (1.0 - conf) / 2.0;
        let others: Vec<&str> = ["x", "y", "z"]
            .into_iter()
            .filter(|v| *v != choice)
            .collect();
        json!({"type": "choice", "choice": choice, "confidence": conf, "probabilities": [
            {"value": choice, "probability": conf},
            {"value": others[0], "probability": rest},
            {"value": others[1], "probability": rest}
        ]})
    };
    json!({
        "home": {"acc_run": p(0.35), "acc_pick": c("y", 0.6)},
        "product-1": {"acc_run": p(0.4999), "acc_pick": c("z", 0.5999)},
        "product-2": {"acc_run": p(0.5), "acc_pick": c("y", 0.61)},
        "product-3": {"acc_run": p(0.6499)},
        "product-4": {"acc_run": p(0.65)},
        "product-5": {"acc_run": p(0.08)},
        "category-1": {"acc_run": p(0.7), "acc_pick": c("z", 0.7)}
    })
}

/// Prüfwerte aus den gespeicherten Antworten (AI-037 auf die Wahrscheinlichkeiten in `ai_answers` angewandt).
fn stored_probabilities(path: &Path, qid: &str, field: &str) -> Vec<f64> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(&format!(
            "SELECT json_extract(answer_json, '$.{field}') FROM ai_answers \
             WHERE question_id = ?1 AND status IN ('Success', 'Success (cached)')"
        ))
        .unwrap();
    let rows = stmt
        .query_map([qid], |r| r.get::<_, Option<f64>>(0))
        .unwrap()
        .filter_map(|r| r.unwrap())
        .collect();
    rows
}

fn run_true(path: &Path, t: f64) -> u64 {
    stored_probabilities(path, RUN, "probability")
        .iter()
        .filter(|p| **p >= t)
        .count() as u64
}

fn pick_low(path: &Path, below: f64) -> u64 {
    stored_probabilities(path, PICK, "confidence")
        .iter()
        .filter(|p| **p < below)
        .count() as u64
}

const RUN_SORT: [&str; 1] = [RUN_NAME];

/// Crawl der Fixture-Site mit `acc-run` (aktiv) und `acc-pick` (definiert, inaktiv), danach „KI-Analyse starten“.
async fn crawled_and_answered(mock: &MyMock) -> (Home, os_testsite::TestSite) {
    let site = ai_site().await;
    let h = my_home(mock, true);
    let mut cfg = profile(&site, &[run_def()]);
    cfg.ai.questions.push(pick_def());
    cfg.ai.auto_run.0 = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    ow(&h.app, MAIN, "ai.decisionsRun", json!({"confirmed": true}))
        .await
        .expect("KI-Lauf");
    let path = crawl_path(&h.app);
    assert!(
        !stored_probabilities(&path, RUN, "probability").is_empty(),
        "Vorbedingung: Antworten von acc-run"
    );
    (h, site)
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Schwellwertänderungen, zwischen denen ein KI-Lauf gegen den ai-mock neue Antworten liefert (zweite Frage aktiviert):
// nach jeder Änderung und nach dem Lauf gleich dem kalten Neustart; Schwellwertänderungen selbst ohne Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threshold_changes_around_a_run_with_new_answers() {
    let _s = serial().await;
    let mock = MyMock::start(Some(fragment())).await;
    let (h, _site) = crawled_and_answered(&mock).await;
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    let path = crawl_path(&h.app);
    let true_f = format!("{RUN_NAME}: True");
    let low_f = format!("{PICK_NAME}: Low Confidence");
    let o = assert_like_cold(
        "nach dem ersten Lauf",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &RUN_SORT,
    )
    .await;
    assert_eq!(count(&o, TAB, &true_f), Some(run_true(&path, 0.5)));
    let requests = mock.provider_requests();

    set_threshold(&h.app, MAIN, RUN, "true_at", json!(0.6499)).await;
    let o = assert_like_cold("true_at 0,6499", &mock, &h.app, MAIN, w, true, &RUN_SORT).await;
    assert_eq!(count(&o, TAB, &true_f), Some(run_true(&path, 0.6499)));
    assert_eq!(mock.provider_requests(), requests, "ohne Request");

    // Zweite Frage aktivieren und laufen lassen: neue Antworten kommen dazu.
    patch(&h.app, MAIN, |c| {
        c["ai"]["active_questions"] = json!([RUN, PICK])
    })
    .await;
    ow(&h.app, MAIN, "ai.decisionsRun", json!({"confirmed": true}))
        .await
        .expect("zweiter KI-Lauf");
    assert!(
        mock.provider_requests() > requests,
        "Vorbedingung: der Lauf sendet Requests"
    );
    assert!(!stored_probabilities(&path, PICK, "confidence").is_empty());
    let o = assert_like_cold(
        "nach dem zweiten Lauf",
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &RUN_SORT,
    )
    .await;
    assert_eq!(count(&o, TAB, &true_f), Some(run_true(&path, 0.6499)));
    assert_eq!(count(&o, TAB, &low_f), Some(pick_low(&path, 0.6)));
    let requests = mock.provider_requests();

    for (t, lc) in [(0.35, 0.5999), (0.5, 0.61)] {
        set_threshold(&h.app, MAIN, RUN, "true_at", json!(t)).await;
        set_threshold(&h.app, MAIN, PICK, "low_confidence_below", json!(lc)).await;
        let o = assert_like_cold(
            &format!("true_at {t}, low_confidence_below {lc}"),
            &mock,
            &h.app,
            MAIN,
            w,
            true,
            &RUN_SORT,
        )
        .await;
        assert_eq!(count(&o, TAB, &true_f), Some(run_true(&path, t)));
        assert_eq!(count(&o, TAB, &low_f), Some(pick_low(&path, lc)));
    }
    assert_eq!(mock.provider_requests(), requests, "ohne Request");
}

// spec: AI-037 [M4]
// spec: UI-018
// acceptance: independent
// Schwellwertänderung, **während** ein KI-Lauf Antworten schreibt (ein Request im ai-mock gehalten): Zustand mitten im
// Lauf und nach dem Lauf gleich dem kalten Neustart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn threshold_change_while_answers_arrive() {
    let _s = serial().await;
    let mock = MyMock::start(Some(fragment())).await;
    let (h, _site) = crawled_and_answered(&mock).await;
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    let path = crawl_path(&h.app);
    let true_f = format!("{RUN_NAME}: True");
    assert_like_cold("Ausgang", &mock, &h.app, MAIN, w, true, &RUN_SORT).await;
    patch(&h.app, MAIN, |c| {
        c["ai"]["active_questions"] = json!([RUN, PICK])
    })
    .await;
    mock.hold(1).await;
    let v = cw(&h.app, MAIN, "ai.decisionsRun", json!({"confirmed": true})).await;
    let op = v["opId"].as_str().expect("Lauf als Operation").to_string();
    let start = Instant::now();
    while mock.held() == 0 {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "kein gehaltener Request"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let changed = try_patch(&h.app, MAIN, |c| {
        threshold_into(c, RUN, "true_at", json!(0.6499))
    })
    .await;
    if changed.is_ok() {
        // Mitten im Lauf: Zähler aus dem Stand der Datei, wie ihn ein kalter Neustart in diesem Moment sieht.
        assert_like_cold("mitten im Lauf", &mock, &h.app, MAIN, w, true, &RUN_SORT).await;
    }
    // Freigeben, bis der Lauf endet (ein Request, der erst nach der Freigabe eintrifft, wird nicht gehalten; sicherheitshalber
    // wiederholt freigeben).
    let start = Instant::now();
    loop {
        mock.release_all().await;
        let state = h.app.ops().status(&op).map(|s| s.state);
        if state != Some(os_app::dto::OpState::Running) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "Lauf endet nicht"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    wait_op(&h.app, &op).await.expect("Lauf endet");
    assert!(
        changed.is_ok(),
        "Schwellwertänderung während eines KI-Laufs abgelehnt (AI-037: „wirken sofort“): {changed:?}"
    );
    let o = assert_like_cold_within(
        "nach dem Lauf",
        Duration::from_secs(10),
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &RUN_SORT,
    )
    .await;
    assert_eq!(count(&o, TAB, &true_f), Some(run_true(&path, 0.6499)));
    assert_eq!(
        count(&o, TAB, &format!("{PICK_NAME}: Low Confidence")),
        Some(pick_low(&path, 0.6))
    );
}

/// Startet einen KI-Lauf mit einem gehaltenen Request, wartet auf ihn und gibt die Operation zurück.
async fn run_with_hold(mock: &MyMock, app: &App) -> String {
    mock.hold(1).await;
    let v = cw(app, MAIN, "ai.decisionsRun", json!({"confirmed": true})).await;
    let op = v["opId"].as_str().expect("Lauf als Operation").to_string();
    let start = Instant::now();
    while mock.held() == 0 {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "kein gehaltener Request"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    op
}

async fn release_until_done(mock: &MyMock, app: &App, op: &str) {
    let start = Instant::now();
    loop {
        mock.release_all().await;
        if app.ops().status(op).map(|s| s.state) != Some(os_app::dto::OpState::Running) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "Lauf endet nicht"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    wait_op(app, op).await.expect("Lauf endet");
}

// spec: AI-037 [M4]
// spec: UI-018
// spec: AI-039 [M4]
// acceptance: independent
// Gegenstück ohne Schwellwertänderung (zur Zuordnung eines Befunds): Beobachtung mitten im KI-Lauf (Einträge `Pending`),
// danach endet der Lauf → Zähler, Filterzeilen und Exporte zeigen die neuen Antworten wie ein kalter Neustart (Wartepunkt
// 10 s; AI-039 „live (≤ 1 s nach Eingang)“).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answers_after_a_mid_run_observation_without_threshold_change() {
    let _s = serial().await;
    let mock = MyMock::start(Some(fragment())).await;
    let (h, _site) = crawled_and_answered(&mock).await;
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    patch(&h.app, MAIN, |c| {
        c["ai"]["active_questions"] = json!([RUN, PICK])
    })
    .await;
    assert_like_cold("vor dem Lauf", &mock, &h.app, MAIN, w, true, &RUN_SORT).await;
    let op = run_with_hold(&mock, &h.app).await;
    assert_like_cold("mitten im Lauf", &mock, &h.app, MAIN, w, true, &RUN_SORT).await;
    release_until_done(&mock, &h.app, &op).await;
    assert_like_cold_within(
        "nach dem Lauf (ohne Schwellwertänderung)",
        Duration::from_secs(10),
        &mock,
        &h.app,
        MAIN,
        w,
        true,
        &RUN_SORT,
    )
    .await;
}
