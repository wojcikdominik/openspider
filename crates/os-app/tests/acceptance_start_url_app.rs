// acceptance: independent
//! Unabhängige Abnahme CRAWL-001, Klarstellung vom 29.12.2026 „Zugangsdaten in der Start-URL“: App-Befehle
//! `crawl.validateStartUrl` und `crawl.start`, UI-Zustand, Crawl-Verwaltung und Protokoll im Datenordner.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "session_common.rs"]
mod common;
#[path = "../../os-cli/tests/acceptance_start_url_support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{call, cfg, completed, ctx, open, window};
use os_app::commands::tasks::TasksState;
use os_app::App;
use os_model::CrawlState;
use os_sched::planner::{self, Backend};
use os_sched::tasks::TaskStore;
use os_testsite::{fixtures_root, TestSite};
use serde_json::{json, Value};
use support::{
    columns_with, crawled, files_below, files_with, make_old, start_url, with_credentials, FIXTURE,
    NEEDLES, SECRET,
};

struct World {
    home: tempfile::TempDir,
    app: App,
    site: TestSite,
}

async fn world() -> World {
    let home = tempfile::tempdir().unwrap();
    let app = common::app(home.path());
    let mut config = cfg();
    config.robots.retries = 0;
    config.save_default(&app.config().paths.settings).unwrap();
    World {
        home,
        app,
        site: TestSite::start_dir(fixtures_root().join(FIXTURE), 0)
            .await
            .unwrap(),
    }
}

/// Was die App während eines Starts meldet: Codes der Meldungen in den Ticks und Zusatzangaben in den Antworten.
#[derive(Default)]
struct Reported {
    notices: Vec<String>,
    extras: Vec<String>,
    all: String,
}

impl Reported {
    /// Merkt sich gesetzte Felder der Antwort, die nicht zu `known` gehören.
    fn reply(&mut self, reply: &Value, known: &[&str]) {
        self.all.push_str(&reply.to_string());
        for (key, value) in reply.as_object().unwrap() {
            let empty = match value {
                Value::Null | Value::Bool(false) => true,
                Value::Array(a) => a.is_empty(),
                _ => false,
            };
            if !known.contains(&key.as_str()) && !empty {
                self.extras.push(key.clone());
            }
        }
    }

    /// Meldungen, die es nur mit Zugangsdaten gibt. Der Code der Meldung steht nicht in der Spec; er ergibt sich aus dem
    /// Vergleich mit demselben Start ohne Zugangsdaten.
    fn hints(&self, plain: &Reported) -> Vec<String> {
        let notices = self.notices.iter().filter(|n| !plain.notices.contains(n));
        let extras = self.extras.iter().filter(|e| !plain.extras.contains(e));
        notices.chain(extras).cloned().collect()
    }
}

async fn start(w: &World, source: Value, out: &mut Reported) {
    let reply = call(
        &w.app,
        "crawl.start",
        json!({"source": source, "scope": "domain", "profile": null}),
    )
    .await;
    out.reply(&reply, &["crawlId", "file"]);
    tokio::time::timeout(Duration::from_secs(60), async {
        let mut after_end = 0;
        while after_end < 5 {
            os_app::session::poll(&w.app).await.unwrap();
            if let Some(tick) = w.app.assemble_tick() {
                out.all.push_str(&format!("{tick:?}"));
                out.notices.extend(tick.notices.into_iter().map(|n| n.code));
            }
            let state = w.app.sessions().current(&window()).map(|s| s.state);
            if state == Some(CrawlState::Completed) {
                after_end += 1;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Crawl endet");
}

/// Der Weg der Oberfläche: erst prüfen, dann mit der Antwort starten.
async fn checked_start(w: &World, input: &str) -> Reported {
    let mut out = Reported::default();
    let reply = call(&w.app, "crawl.validateStartUrl", json!({ "input": input })).await;
    out.reply(&reply, &["normalized"]);
    let source = json!({"kind": "spider", "url": reply["normalized"]});
    start(w, source, &mut out).await;
    out
}

async fn direct_start(w: &World, url: &str) -> Reported {
    let mut out = Reported::default();
    start(w, json!({"kind": "spider", "url": url}), &mut out).await;
    out
}

fn crawl_file(home: &Path) -> PathBuf {
    let mut files: Vec<PathBuf> = files_below(home)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "ospider"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files.remove(0)
}

// spec: CRAWL-001
#[tokio::test]
async fn the_check_of_the_address_returns_it_without_the_login() {
    let w = world().await;
    for (input, clean) in [
        ("https://nutzer:kennwort@site.test/a", "https://site.test/a"),
        ("https://nutzer@site.test/a", "https://site.test/a"),
        ("https://nutzer:@site.test/a", "https://site.test/a"),
        ("https://:kennwort@site.test/a", "https://site.test/a"),
        (
            "https://n%40me:ge%3Aheim@site.test/a",
            "https://site.test/a",
        ),
        ("https://nutzer:kennwort@site.test", "https://site.test/"),
        (
            "https://site.test/@profil/a@b",
            "https://site.test/@profil/a@b",
        ),
    ] {
        let reply = call(&w.app, "crawl.validateStartUrl", json!({ "input": input })).await;
        assert_eq!(reply["normalized"], clean, "{input}");
        assert!(!reply.to_string().contains("kennwort"), "{reply}");
    }
    for input in [
        format!("ftp://nutzer:{SECRET}@site.test/"),
        format!("http://nutzer:{SECRET}@/a"),
        format!("http://nutzer:{SECRET}@si te.test/"),
    ] {
        let e = w
            .app
            .dispatch(ctx(), "crawl.validateStartUrl", json!({ "input": input }))
            .await
            .unwrap_err();
        assert!(!format!("{e:?}").contains(SECRET), "{e:?}");
    }
}

// spec: CRAWL-001
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starting_in_the_app_leaves_no_login_anywhere_and_reports_it_once() {
    let plain_world = world().await;
    let url = plain_world.site.url("/");
    let plain = checked_start(&plain_world, &url).await;
    let plain_direct_world = world().await;
    let plain_direct = direct_start(&plain_direct_world, &plain_direct_world.site.url("/")).await;

    for direct in [false, true] {
        let w = world().await;
        let clean = w.site.url("/");
        let dirty = with_credentials(&clean);
        let (seen, hints) = if direct {
            let seen = direct_start(&w, &dirty).await;
            let hints = seen.hints(&plain_direct);
            (seen, hints)
        } else {
            let seen = checked_start(&w, &dirty).await;
            let hints = seen.hints(&plain);
            (seen, hints)
        };
        assert_eq!(hints.len(), 1, "direkt: {direct}, Hinweise: {hints:?}");

        // Zuletzt verwendet, UI-Zustand, Crawl-Verwaltung und die Zusammenfassung des offenen Crawls.
        let mut shown = seen.all;
        for (command, args) in [
            ("uistate.load", Value::Null),
            ("crawls.list", json!({"show": "all"})),
        ] {
            shown.push_str(&call(&w.app, command, args).await.to_string());
        }
        for needle in NEEDLES {
            assert!(!shown.contains(needle), "direkt: {direct}: {shown}");
        }
        for r in w.site.requests() {
            assert!(r.header_values("authorization").is_empty(), "{r:?}");
        }
        call(&w.app, "crawl.clear", Value::Null).await;
        drop(w.app);
        let file = crawl_file(w.home.path());
        assert_eq!(start_url(&file), clean, "direkt: {direct}");
        assert!(crawled(&file).len() > 3, "{:?}", crawled(&file));
        assert_eq!(columns_with(&file, &NEEDLES), Vec::<String>::new());
        assert_eq!(
            files_with(w.home.path(), &NEEDLES),
            Vec::<String>::new(),
            "direkt: {direct}"
        );
    }
}

// spec: CRAWL-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_mode_keeps_the_entry_and_reports_nothing() {
    let list = |url: String| json!({"kind": "list", "items": [url], "label": "liste.txt"});
    let plain_world = world().await;
    let mut plain = Reported::default();
    let url = plain_world.site.url("/a.html");
    start(&plain_world, list(url), &mut plain).await;

    let w = world().await;
    let entry = with_credentials(&w.site.url("/a.html"));
    let mut seen = Reported::default();
    start(&w, list(entry.clone()), &mut seen).await;
    assert_eq!(seen.hints(&plain), Vec::<String>::new());
    call(&w.app, "crawl.clear", Value::Null).await;
    drop(w.app);
    let found = columns_with(&crawl_file(w.home.path()), &[entry.as_str()]);
    assert!(
        found.iter().any(|c| c.starts_with("urls.")),
        "Eintrag der Liste verändert: {found:?}"
    );
}

// Eine Datei von vor der Festlegung, deren Start-URL noch Zugangsdaten trägt, wird geöffnet und zu Ende gecrawlt.
// spec: CRAWL-001
// spec: CRAWL-128
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_crawl_with_a_login_in_the_start_url_opens_and_resumes() {
    let w = world().await;
    let mut config = cfg();
    config.robots.retries = 0;
    config.limits.max_urls = 2;
    config.save_default(&w.app.config().paths.settings).unwrap();
    let clean = w.site.url("/");
    direct_start(&w, &clean).await;
    call(&w.app, "crawl.clear", Value::Null).await;
    drop(w.app);
    let file = crawl_file(w.home.path());
    let last = w.site.url("/c.html");
    assert!(!crawled(&file).contains(&last), "{:?}", crawled(&file));
    make_old(&file, &clean, &with_credentials(&clean));
    {
        let raw = os_store::CrawlFile::open(&file, os_store::OpenMode::ReadWrite).unwrap();
        let mut stored = raw.config().unwrap();
        stored.limits.max_urls = 1_000;
        raw.set_config(&stored).unwrap();
    }

    let app = common::app(w.home.path());
    open(&app, &file).await;
    call(&app, "crawl.resume", Value::Null).await;
    completed(&app).await;
    call(&app, "crawl.clear", Value::Null).await;
    drop(app);
    let pages = crawled(&file);
    for page in ["/a.html", "/b.html", "/c.html"] {
        assert!(pages.contains(&w.site.url(page)), "{page}: {pages:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Aufgaben

/// Aufgabe aus dem Dialog; `source` ist die Crawl-Quelle.
fn task(name: &str, source: Value, out: &Path) -> Value {
    json!({
        "id": null, "name": name, "project": null, "enabled": true,
        "schedule": {"kind": "daily", "time": "03:00"},
        "crawl": {"source": source, "profile": null, "authProfile": null, "overrides": {}},
        "execution": {"headless": true, "runIfMissed": true, "autoCompare": false},
        "apis": [], "exports": [],
        "notify": {"onSuccess": false, "onFailure": false, "account": null, "to": []},
        "exportOptions": {
            "items": [{"kind": "tab", "name": "Internal:All"}],
            "format": "csv", "dir": out, "singleWorkbook": false, "skipEmpty": true
        },
        "exportPreset": null, "customSummary": null
    })
}

fn task_app(home: &Path) -> App {
    let app = common::app(home);
    // Nie den Planer des Betriebssystems ansprechen.
    app.ext::<TasksState>()
        .set_planner(planner::dry_run(Backend::Launchd, &home.join("planner")));
    app
}

// spec: CRAWL-001
// spec: OUT-225
#[tokio::test]
async fn new_and_changed_tasks_store_the_address_without_the_login() {
    let home = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let app = task_app(home.path());
    let clean_url = "http://site.test/a";
    let clean_map = "http://site.test/karte.xml";
    let mut ids = Vec::new();
    for (name, source, key, clean) in [
        (
            "Seite",
            json!({"kind": "spider", "url": with_credentials(clean_url)}),
            "url",
            clean_url,
        ),
        (
            "Karte",
            json!({"kind": "list", "path": with_credentials(clean_map)}),
            "path",
            clean_map,
        ),
    ] {
        let def = task(name, source, out.path());
        let info = call(&app, "tasks.save", json!({ "task": def })).await;
        let id = info["id"].as_str().unwrap().to_string();
        let stored = call(&app, "tasks.get", json!({ "id": id })).await;
        assert_eq!(stored["crawl"]["source"][key], clean, "{name}: {stored}");
        ids.push(id);
    }
    assert_eq!(files_with(home.path(), &NEEDLES), Vec::<String>::new());

    // Ändern: Die Adresse einer bereinigten Aufgabe wird durch eine mit Zugangsdaten ersetzt.
    let mut def = call(&app, "tasks.get", json!({ "id": ids[0] })).await;
    def["crawl"]["source"]["url"] = json!(with_credentials("http://site.test/b"));
    call(&app, "tasks.save", json!({ "task": def })).await;
    let stored = call(&app, "tasks.get", json!({ "id": ids[0] })).await;
    assert_eq!(stored["crawl"]["source"]["url"], "http://site.test/b");
    assert_eq!(files_with(home.path(), &NEEDLES), Vec::<String>::new());
}

// spec: CRAWL-001
#[tokio::test]
async fn an_existing_task_is_not_rewritten_until_it_is_changed() {
    let home = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let app = task_app(home.path());
    let clean = "http://site.test/a";
    let def = task("Alt", json!({"kind": "spider", "url": clean}), out.path());
    let info = call(&app, "tasks.save", json!({ "task": def })).await;
    let id = info["id"].as_str().unwrap().to_string();
    let path = TaskStore::in_settings(&app.config().paths.settings)
        .path(&id)
        .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let old = text.replace(clean, &with_credentials(clean));
    assert_ne!(old, text, "Voraussetzung: Adresse in der Aufgabe");
    std::fs::write(&path, &old).unwrap();

    drop(app);
    let app = task_app(home.path());
    let list = call(&app, "tasks.list", Value::Null).await;
    assert_eq!(
        list.as_array().unwrap().len(),
        1,
        "Aufgabe unlesbar: {list}"
    );
    let mut def = call(&app, "tasks.get", json!({ "id": id })).await;
    let issues = call(&app, "tasks.validate", json!({ "task": def })).await;
    assert!(!issues.to_string().contains(SECRET), "{issues}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), old);

    def["name"] = json!("Alt, umbenannt");
    call(&app, "tasks.save", json!({ "task": def })).await;
    let stored = call(&app, "tasks.get", json!({ "id": id })).await;
    assert_eq!(stored["crawl"]["source"]["url"], clean);
    assert_eq!(files_with(home.path(), &NEEDLES), Vec::<String>::new());
}
