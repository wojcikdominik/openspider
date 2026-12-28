//! Unabhängige Abnahmetests OUT-287 für die App: „Projekt löschen“ als Hintergrundauftrag mit denselben Regeln wie die
//! Kommandozeile und das Erkennen von Änderungen am gemeinsamen Index. Erwartungen nur aus der Spec (OUT-287 mit Klarstellung
//! vom 29.12.2026, OUT-228). Die Anzeige im Fenster prüft `apps/desktop/e2e/alpha/acceptance-fernpause.spec.ts`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;

use common::*;
use os_app::dto::{OpState, OpStatus};
use os_model::{Clock, SystemClock};
use os_store::registry::Manager;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

fn managed(app: &os_app::App, n: u32, project: &str, meta: &[(&str, &str)]) -> (String, PathBuf) {
    let id = format!("0199f000-0000-7000-8000-0000002870{n:02}");
    let dir = &app.config().paths.crawls;
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{id}.ospider"));
    let f = create(&path, cfg());
    f.set_meta("crawl_id", &id).unwrap();
    f.set_meta("project", project).unwrap();
    f.set_meta("state", "Completed").unwrap();
    for (key, value) in meta {
        f.set_meta(key, value).unwrap();
    }
    (id, path)
}

async fn project(app: &os_app::App, name: &str) -> String {
    call(app, "projects.create", json!({ "name": name })).await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn names(app: &os_app::App) -> BTreeSet<String> {
    call(app, "projects.list", Value::Null)
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn delete(app: &os_app::App, id: &str, with_crawls: bool) -> OpStatus {
    let handle = app
        .dispatch(
            ctx(),
            "projects.delete",
            json!({"id": id, "withCrawls": with_crawls}),
        )
        .await
        .expect("Hintergrundauftrag");
    tokio::time::timeout(
        Duration::from_secs(60),
        app.ops().wait(handle["opId"].as_str().expect("OpHandle")),
    )
    .await
    .unwrap()
    .unwrap()
}

// spec: OUT-287
// spec: OUT-228
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_a_project_in_the_app_follows_the_same_rules() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let now = SystemClock.now().to_db();
    let empty = project(&app, "Leer").await;
    let full = project(&app, "Voll").await;
    let locked = project(&app, "Gesperrt").await;
    let busy = project(&app, "Belegt").await;
    let kept = project(&app, "Mit gesperrtem Crawl").await;
    let (_, a) = managed(&app, 1, "Voll", &[]);
    let (_, b) = managed(&app, 2, "Voll", &[]);
    let (_, guarded) = managed(&app, 3, "Gesperrt", &[]);
    let (_, neighbour) = managed(&app, 4, "Belegt", &[]);
    let (_, waiting) = managed(
        &app,
        5,
        "Belegt",
        &[
            ("state", "Paused"),
            ("owner_kind", "cli"),
            ("owner_pid", "4294967294"),
            ("control", "1"),
            ("heartbeat_at", "2099-01-01T00:00:00.000Z"),
        ],
    );
    let (_, sealed) = managed(&app, 6, "Mit gesperrtem Crawl", &[("locked", "1")]);
    let (_, free) = managed(&app, 7, "", &[("ended_at", &now)]);
    call(&app, "projects.lock", json!({"id":locked,"locked":true})).await;

    for (what, id, with_crawls) in [
        ("voll ohne Zustimmung", &full, false),
        ("gesperrtes Projekt", &locked, true),
        ("gesperrtes Projekt ohne Crawls", &locked, false),
        ("wartender Crawl", &busy, true),
        ("gesperrter Crawl", &kept, true),
    ] {
        let status = delete(&app, id, with_crawls).await;
        assert_ne!(status.state, OpState::Done, "{what}");
        assert!(status.error.is_some(), "{what}");
    }
    for path in [&a, &b, &guarded, &neighbour, &waiting, &sealed, &free] {
        assert!(path.exists(), "{}", path.display());
    }
    assert_eq!(names(&app).await.len(), 5);

    let status = delete(&app, &empty, false).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    let status = delete(&app, &full, true).await;
    assert_eq!(status.state, OpState::Done, "{:?}", status.error);
    assert!(!a.exists() && !b.exists());
    for path in [&guarded, &neighbour, &waiting, &sealed, &free] {
        assert!(path.exists(), "{}", path.display());
    }
    let left = names(&app).await;
    assert_eq!(
        left,
        ["Belegt", "Gesperrt", "Mit gesperrtem Crawl"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
}

/// Ein anderer Prozess ändert über den gemeinsamen Index: Die App merkt es ohne Neustart, die Liste zeigt den neuen Stand.
// spec: OUT-287
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changes_of_another_process_are_visible_through_the_shared_index() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let (a, _) = managed(&app, 1, "", &[]);
    let (b, _) = managed(&app, 2, "", &[]);
    let list = call(&app, "crawls.list", json!({"show":"all"})).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    let mut last = call(&app, "crawls.generation", Value::Null).await;
    // Ohne Änderung bleibt der Stand gleich, sonst lüde das Fenster ständig neu.
    assert_eq!(call(&app, "crawls.generation", Value::Null).await, last);

    // Eigene Verbindung wie ein zweiter Prozess.
    let mut other = Manager::open(&app.config().paths.crawls).unwrap();
    type Change<'a> = (&'a str, Box<dyn Fn(&mut Manager) + 'a>);
    let changes: Vec<Change> = vec![
        (
            "umbenannt",
            Box::new(|m| {
                m.rename(&a.parse().unwrap(), "Von außen", SystemClock.now())
                    .unwrap();
            }),
        ),
        (
            "Projekt angelegt",
            Box::new(|m| {
                m.create_project("p-aussen", "Außen").unwrap();
            }),
        ),
        (
            "verschoben",
            Box::new(|m| {
                m.move_project(&a.parse().unwrap(), Some("p-aussen"), SystemClock.now())
                    .unwrap();
            }),
        ),
        (
            "gelöscht",
            Box::new(|m| m.delete(&b.parse().unwrap(), SystemClock.now()).unwrap()),
        ),
    ];
    for (what, change) in changes {
        change(&mut other);
        let generation = call(&app, "crawls.generation", Value::Null).await;
        assert_ne!(generation, last, "{what} bleibt unbemerkt");
        last = generation;
    }
    let list = call(&app, "crawls.list", json!({"show":"all"})).await;
    let rows = list.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["crawl"]["name"], "Von außen");
    assert_eq!(rows[0]["project"], "Außen");
}
