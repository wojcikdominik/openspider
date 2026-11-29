//! `segment.reassign` und `sidebar.segments` direkt nach einer Regeländerung (CRAWL-134; Auslegung wie für Voranschlag
//! und Lauf, 08 AI-020 [M4], Nachtrag 28.11.2026: es gilt die zum Aufruf in der Crawl-Datei gespeicherte Regel). Vor der
//! Korrektur ordnete `segment.reassign` mit den Definitionen der letzten Zuordnung zu und schrieb die alte Regel in die
//! Konfiguration zurück; `sidebar.segments` zeigte bis zur Live-Zuordnung die Statistik der alten Definitionen.
//!
//! Damit die Live-Zuordnung der App (Takt 250 ms) den Zustand nicht vorher bereinigt, hält ein eigener Auftrag die
//! Schreibwarteschlange an: Die Live-Zuordnung schreibt nur über die Warteschlange und kommt deshalb erst danach dran.
//! Fixture: `tests/fixtures/ai/site/` (Host `ai.test`).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use os_analyze::search::FilterSource;
use os_analyze::segments::SegmentFilter;
use os_app::pool::CrawlKey;
use os_app::App;
use os_model::config::{SegmentCondition, SegmentConfig, SegmentGroup};
use os_model::{CrawlConfig, SegmentOp};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

/// Schlüssel der Sitzung aus `support::open_in`.
fn key() -> CrawlKey {
    CrawlKey("d05".into())
}

fn rule(name: &str, contains: &str) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.segments.list = vec![SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: contains.into(),
            }],
        }],
    }];
    cfg
}

fn meta(path: &Path, key: &str) -> Option<String> {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .get_meta(key)
        .unwrap()
}

/// Interne URLs, deren Adresse `part` enthält.
fn internal_containing(path: &Path, part: &str) -> u64 {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    f.conn()
        .query_row(
            "SELECT COUNT(*) FROM urls WHERE is_internal=1 AND instr(address, ?1) > 0",
            [part],
            |r| r.get(0),
        )
        .unwrap()
}

/// Gecrawlte Fixture-Site mit der Regel „Produkte“ (`/products/`), in der App geöffnet; wartet, bis die Live-Zuordnung
/// die Datei einmal zugeordnet hat (danach hat sie bis zur nächsten Änderung nichts zu tun).
async fn opened(app: &App, dir: &Path) -> std::path::PathBuf {
    let mut cfg = rule("Produkte", "/products/");
    cfg.analysis.auto_at_end = false;
    let path = crawled(dir, &cfg).await;
    set_meta(&path, &[("segments.assignment_seq", "stale".into())]);
    open_in(app, &path);
    let start = Instant::now();
    while meta(&path, "segments.assignment_seq").as_deref() == Some("stale") {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Live-Zuordnung hat die Datei nicht zugeordnet"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        SegmentFilter::new("Produkte")
            .bitmap(&CrawlFile::open(&path, OpenMode::ReadOnly).unwrap())
            .unwrap()
            .len(),
        internal_containing(&path, "/products/"),
        "Vorbedingung: Zuordnung mit der Regel „Produkte“"
    );
    path
}

/// Hält die Schreibwarteschlange an. Mit `commit_first` wird die neue Regel vorher gespeichert (sichtbar für Leser),
/// sonst erst bei der Freigabe (bis dahin sieht die Live-Zuordnung nur die alte Regel).
struct Gate {
    release: mpsc::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}
async fn gate(app: &App, changed: CrawlConfig, commit_first: bool) -> Gate {
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let queue = app.clone();
    let task = tokio::spawn(async move {
        queue
            .write_queue()
            .submit_file(&key(), move |f| {
                if !commit_first {
                    f.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
                }
                f.set_config(&changed).unwrap();
                started_tx.send(()).unwrap();
                let _ = release_rx.recv();
                if !commit_first {
                    f.conn().execute_batch("COMMIT").unwrap();
                }
                Ok(())
            })
            .await
            .unwrap();
    });
    tokio::task::spawn_blocking(move || started_rx.recv().unwrap())
        .await
        .unwrap();
    Gate {
        release: release_tx,
        task,
    }
}
impl Gate {
    async fn open(self) {
        let _ = self.release.send(());
        self.task.await.unwrap();
    }
}

// spec: CRAWL-134
// spec: AI-020 [M4]
// `config.set` ändert die Regel auf „Ratgeber“ (`/guides/`), direkt danach `segment.reassign`: zugeordnet wird nach der
// neuen Regel, und sie bleibt in der Konfiguration der Datei.
#[tokio::test]
async fn segment_reassign_right_after_a_rule_change_uses_the_rule_stored_now() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"));
    let path = opened(&app, dir.path()).await;
    let changed = rule("Ratgeber", "/guides/");

    let gate = gate(&app, changed.clone(), false).await;
    let handle = call(&app, "segment.reassign", Value::Null).await.unwrap();
    gate.open().await;
    let status = wait_op(&app, &handle).await;
    assert!(status.result.is_some(), "{status:?}");

    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert_eq!(
        f.config().unwrap().segments,
        changed.segments,
        "die neue Regel bleibt in der Datei"
    );
    let guides = internal_containing(&path, "/guides/");
    assert!(guides > 0, "Vorbedingung: Ratgeberseiten gecrawlt");
    assert_eq!(
        SegmentFilter::new("Ratgeber").bitmap(&f).unwrap().len(),
        guides
    );
    assert!(SegmentFilter::new("Produkte")
        .bitmap(&f)
        .unwrap()
        .is_empty());
}

// spec: CRAWL-134
// spec: AI-020 [M4]
// Direkt nach der Regeländerung zeigt `sidebar.segments` die Statistik der neuen Regel, nicht die der letzten Zuordnung.
#[tokio::test]
async fn sidebar_right_after_a_rule_change_shows_the_rule_stored_now() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"));
    let path = opened(&app, dir.path()).await;
    let changed = rule("Ratgeber", "/guides/");

    // Die Regel ist gespeichert; die Live-Zuordnung kann sie aber erst nach der Freigabe zuordnen.
    let gate = gate(&app, changed, true).await;
    let sidebar_app = app.clone();
    let mut sidebar = tokio::spawn(async move {
        call(
            &sidebar_app,
            "sidebar.segments",
            json!({ "view": "indexability" }),
        )
        .await
    });
    // Ein Ergebnis, solange die Warteschlange steht, stammt aus der alten Zuordnung; die zum Aufruf gültige Regel braucht
    // eine Neuzuordnung über die Warteschlange und kommt erst nach der Freigabe.
    let rows = match tokio::time::timeout(Duration::from_secs(2), &mut sidebar).await {
        Ok(rows) => {
            gate.open().await;
            rows
        }
        Err(_) => {
            gate.open().await;
            sidebar.await
        }
    }
    .unwrap()
    .unwrap();

    let named: Vec<(Value, Value)> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["name"].clone(), r["urls"].clone()))
        .collect();
    let guides = internal_containing(&path, "/guides/");
    assert!(guides > 0, "Vorbedingung: Ratgeberseiten gecrawlt");
    assert!(
        named.contains(&(json!("Ratgeber"), json!(guides))),
        "Statistik der zum Aufruf gespeicherten Regel: {named:?}"
    );
    assert!(
        !named.iter().any(|(name, _)| name == "Produkte"),
        "keine Zeile der alten Definitionen: {named:?}"
    );
}
